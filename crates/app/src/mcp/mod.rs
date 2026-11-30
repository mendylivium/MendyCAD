//! Access for AI programs, by the Model Context Protocol.
//!
//! The AI starts `mendy-cad --mcp` (see `bridge`), which speaks the protocol
//! on its standard input and output and passes every tool call on to the
//! window that is open. That one listens on this computer only, only while it
//! is allowed to, and only to who can read the key in the user's own folder.

mod bridge;
mod png;
mod tools;
mod window;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::winit::{EventLoopProxyWrapper, WinitUserEvent};
use winit::event_loop::EventLoopProxy;
use serde_json::{Value, json};

use crate::commands::KernelRes;
use crate::state::Cad;

pub use bridge::run as bridge;
pub use window::{badge, window};

/// Longest request that is read.
const MOST: u64 = 16 << 20;
const ADDRESS: &str = "127.0.0.1";

struct Request {
    tool: String,
    args: Value,
    reply: Sender<Value>,
}

#[derive(Default)]
struct Server {
    /// Why it does not run, if it should.
    error: Option<String>,
    token: String,
    /// What was done last, and when.
    last: Option<(String, Instant)>,
    queue: VecDeque<Request>,
}

static SERVER: Mutex<Server> = Mutex::new(Server { error: None, token: String::new(), last: None, queue: VecDeque::new() });
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Counts the times it was started, so that an old listener knows to stop.
static ROUND: AtomicU64 = AtomicU64::new(0);

fn server() -> MutexGuard<'static, Server> {
    SERVER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a running program says how it can be reached.
fn endpoint() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("mcp.json"))
}

fn setting() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("mcp-allowed"))
}

/// A key that cannot be guessed.
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Every RandomState is seeded by the system's random numbers.
    (0..4).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

/// Write a file that only this user can read.
pub(crate) fn write_private(path: &PathBuf, text: &str) -> std::io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())
}

fn start(wake: Option<Wake>) {
    if RUNNING.load(Ordering::SeqCst) {
        return;
    }
    let made = (|| {
        let path = endpoint().ok_or("there is no folder for settings")?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let listener = TcpListener::bind((ADDRESS, 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = new_token();
        write_private(&path, &json!({ "port": port, "token": token, "pid": std::process::id() }).to_string()).map_err(|e| e.to_string())?;
        Ok::<_, String>((listener, token))
    })();
    let mut s = server();
    match made {
        Ok((listener, token)) => {
            s.error = None;
            s.token = token;
            drop(s);
            RUNNING.store(true, Ordering::SeqCst);
            let round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
            std::thread::spawn(move || listen(listener, round, wake));
        }
        Err(e) => s.error = Some(e),
    }
}

fn stop() {
    if !RUNNING.swap(false, Ordering::SeqCst) {
        return;
    }
    ROUND.fetch_add(1, Ordering::SeqCst);
    let Some(path) = endpoint() else { return };
    // Wake the listener, which then sees that its time is over.
    if let Some((port, _)) = bridge::read_endpoint() {
        let _ = TcpStream::connect((ADDRESS, port));
    }
    // Not that of another window.
    let own = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_some_and(|v| v["pid"] == std::process::id());
    if own {
        let _ = std::fs::remove_file(path);
    }
    let mut s = server();
    s.token.clear();
    s.queue.clear();
}

type Wake = EventLoopProxy<WinitUserEvent>;

fn listen(listener: TcpListener, round: u64, wake: Option<Wake>) {
    let wake = std::sync::Arc::new(Mutex::new(wake));
    for c in listener.incoming() {
        if ROUND.load(Ordering::SeqCst) != round {
            return;
        }
        let Ok(c) = c else { continue };
        let wake = wake.clone();
        std::thread::spawn(move || {
            let _ = serve_client(c, round, &wake);
        });
    }
}

fn serve_client(stream: TcpStream, round: u64, wake: &Mutex<Option<Wake>>) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut input = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if (&mut input).take(MOST).read_line(&mut line)? == 0 || ROUND.load(Ordering::SeqCst) != round {
            return Ok(());
        }
        let mut v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let known = {
            let s = server();
            !s.token.is_empty() && v["token"].as_str().is_some_and(|t| same(t, &s.token))
        };
        if !known {
            // Whoever does not know the key gets no second try.
            return out.write_all(format!("{}\n", failure("The key is wrong.")).as_bytes());
        }
        let (tx, rx): (Sender<Value>, Receiver<Value>) = channel();
        server().queue.push_back(Request { tool: v["tool"].as_str().unwrap_or_default().to_string(), args: v["args"].take(), reply: tx });
        if let Some(w) = &*wake.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = w.send_event(WinitUserEvent::WakeUp);
        }
        let answer = rx.recv_timeout(Duration::from_secs(180)).unwrap_or_else(|_| failure("Mendy CAD did not answer in time. A dialog may be open in it."));
        // At once: pictures are large.
        out.write_all(format!("{answer}\n").as_bytes())?;
    }
}

/// Compared in full, whatever the first difference is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn text(s: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": s.into() }] })
}

fn failure(s: impl Into<String>) -> Value {
    let mut v = text(s);
    v["isError"] = true.into();
    v
}

/// For the assistant, which needs no door.
pub fn has_tool(name: &str) -> bool {
    tools::exists(name)
}

pub fn describe(cad: &Cad, s: &crate::state::Sel) -> (String, Value) {
    tools::describe(cad, s)
}

/// A picture as text, with its kind.
pub fn png_of(w: usize, h: usize, rgb: &[u8]) -> (String, String) {
    ("image/png".into(), png::base64(&png::encode(w, h, rgb)))
}

#[cfg(test)]
pub fn png_bytes(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    png::encode(w, h, rgb)
}

pub fn base64(bytes: &[u8]) -> String {
    png::base64(bytes)
}

pub fn tool_list() -> Vec<Value> {
    tools::list()
}

pub fn instructions() -> &'static str {
    tools::INSTRUCTIONS
}

pub fn allowed() -> bool {
    setting().is_some_and(|p| p.exists())
}

/// Turn it on or off, for now and for the next time.
fn allow(on: bool, wake: Option<Wake>) {
    if let Some(p) = setting() {
        if on {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, "");
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    if on { start(wake) } else { stop() }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, begin).add_systems(Update, (serve.after(crate::commands::rebuild_system), finish.after(serve)));
}

fn begin(proxy: Option<Res<EventLoopProxyWrapper>>) {
    crate::ai::begin(proxy.as_ref().map(|p| (***p).clone()));
    if allowed() {
        start(proxy.map(|p| (**p).clone()));
    }
}

/// One call per frame, so that the user sees what is done.
fn serve(mut cad: ResMut<Cad>, mut kernel: NonSendMut<KernelRes>, proxy: Option<Res<EventLoopProxyWrapper>>, mut redraw: MessageWriter<bevy::window::RequestRedraw>) {
    if let Some(on) = cad.mcp_switch.take() {
        allow(on, proxy.map(|p| (**p).clone()));
    }
    if let Some(call) = crate::ai::next_call() {
        let answer = perform(&mut cad, &mut kernel.0, &call.name, &call.args);
        let _ = call.reply.send(answer);
        redraw.write(bevy::window::RequestRedraw);
        return;
    }
    // Nobody waits while something is running.
    let Some(r) = server().queue.pop_front() else { return };
    let answer = perform(&mut cad, &mut kernel.0, &r.tool, &r.args);
    {
        let mut s = server();
        s.last = Some((r.tool.replace('_', " "), Instant::now()));
    }
    let _ = r.reply.send(answer);
    redraw.write(bevy::window::RequestRedraw);
}

/// Run a tool. If it fails, the document is as it was.
pub fn perform(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value) -> Value {
    // Some put what should be an object or a list into quotes.
    let mut args = args.clone();
    for (k, v) in args.as_object_mut().into_iter().flatten() {
        let inner = v.as_str().filter(|s| s.trim_start().starts_with(['{', '[']) && !matches!(k.as_str(), "path" | "name" | "new_name"));
        if let Some(x) = inner.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
            *v = x;
        }
    }
    let args = &args;
    // This must not touch what the user is in the middle of.
    if let Some(e) = tools::blocked(cad, tool) {
        return failure(e);
    }
    let (doc, undo, dirty) = (cad.doc.clone(), cad.undo.len(), cad.dirty_file);
    let (asm, asm_undo) = cad.asm.as_ref().map_or((None, 0), |a| (Some(a.a.clone()), a.undo_len()));
    let name = cad.path.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tools::call(cad, kernel, tool, args))).unwrap_or_else(|_| Err("This is something Mendy CAD cannot do (internal error). Nothing was changed.".into()));
    match result {
        Ok(v) => v,
        Err(e) => {
            // Only if it is still the same document.
            if cad.path == name && cad.doc.name == doc.name && cad.asm.is_some() == asm.is_some() {
                cad.pm = None;
                cad.sketch = None;
                if cad.undo.len() >= undo && cad.doc != doc {
                    cad.undo.truncate(undo);
                    cad.doc = doc;
                    cad.dirty_file = dirty;
                    cad.needs_rebuild = true;
                }
                if let (Some(a), Some(now)) = (asm, &mut cad.asm) {
                    if now.a != a {
                        now.restore(a, asm_undo);
                        cad.dirty_file = dirty;
                        cad.needs_rebuild = true;
                    }
                }
                crate::commands::rebuild(cad, kernel);
            }
            failure(e)
        }
    }
}

fn finish(mut exit: MessageReader<AppExit>) {
    if exit.read().count() > 0 {
        stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ai(Cad, mendy_kernel::Kernel);

    impl Ai {
        fn new() -> Ai {
            Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new())
        }
        fn raw(&mut self, tool: &str, args: Value) -> Value {
            perform(&mut self.0, &mut self.1, tool, &args)
        }
        #[track_caller]
        fn ok(&mut self, tool: &str, args: Value) -> Value {
            let v = self.raw(tool, args);
            assert!(v.get("isError").is_none(), "{tool}: {v}");
            serde_json::from_str(v["content"][0]["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null)
        }
        #[track_caller]
        fn fails(&mut self, tool: &str, args: Value) -> String {
            let v = self.raw(tool, args);
            assert_eq!(v["isError"], true, "{tool}: {v}");
            v["content"][0]["text"].as_str().unwrap_or_default().to_string()
        }
        fn volume(&mut self) -> f64 {
            self.ok("mass_properties", json!({}))["volume_mm3"].as_f64().unwrap()
        }
    }

    fn plate(ai: &mut Ai) {
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 60, "height": 40 }, { "type": "circle", "center": [30, 20], "diameter": 16 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 10 }));
    }

    #[test]
    fn plate_with_a_hole() {
        let mut ai = Ai::new();
        plate(&mut ai);
        let full = 24000.0 - std::f64::consts::PI * 64.0 * 10.0;
        assert!((ai.volume() - full).abs() < 1e-3);
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["features"].as_array().unwrap().len(), 2, "{s}");
        // Its dimensions can be changed.
        let d = ai.ok("list_dimensions", json!({}));
        let width = d["dimensions"].as_array().unwrap().iter().find(|d| d["value"] == 60.0).unwrap()["name"].clone();
        ai.ok("set_dimension", json!({ "name": width, "value": 80 }));
        assert!((ai.volume() - full - 8000.0).abs() < 1e-3, "{}", ai.volume());
        ai.ok("undo", json!({}));
        assert!((ai.volume() - full).abs() < 1e-3);
        // Round an upright edge.
        let e = ai.ok("list_edges", json!({}));
        let i = e["edges"].as_array().unwrap().iter().find(|e| e["kind"] == "line" && (e["length"].as_f64().unwrap() - 10.0).abs() < 1e-6).unwrap()["index"].clone();
        ai.ok("fillet", json!({ "edges": [i], "radius": 5 }));
        assert!((ai.volume() - full + (25.0 - std::f64::consts::PI * 25.0 / 4.0) * 10.0).abs() < 1e-3);
        // Pictures are PNG files.
        let v = ai.raw("render_view", json!({ "view": "isometric", "width": 200, "height": 150 }));
        assert!(v["content"][0]["data"].as_str().unwrap().starts_with("iVBORw0KGgo"), "{v}");
    }

    #[test]
    fn failures_leave_nothing_behind() {
        let mut ai = Ai::new();
        plate(&mut ai);
        let before = ai.0.doc.clone();
        ai.fails("fillet", json!({ "edges": [0], "radius": 500 }));
        ai.fails("extrude", json!({ "sketch": "Nothing", "depth": 10 }));
        ai.fails("add_feature", json!({ "kind": { "Fillet": { "radius": "x" } } }));
        ai.fails("add_relations", json!({ "sketch": "Sketch1", "relations": [{ "Horizontal": 999 }] }));
        ai.fails("no_such_tool", json!({}));
        assert!(ai.0.doc == before);
        let full = ai.volume();
        assert!(full > 20000.0);
        // Unsaved work is not thrown away without being told to.
        assert!(ai.fails("new_document", json!({ "kind": "part" })).contains("discard"));
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        // Nor is a command of the user's disturbed.
        crate::commands::start_command(&mut ai.0, crate::state::CadCmd::ExtrudeBoss);
        assert!(ai.fails("create_sketch", json!({ "plane": "top", "entities": [] })).contains("command"));
    }

    #[test]
    fn sketch_on_a_face_and_patterns() {
        let mut ai = Ai::new();
        plate(&mut ai);
        let f = ai.ok("list_faces", json!({}));
        let top = f["faces"].as_array().unwrap().iter().find(|f| f["kind"] == "plane" && f["normal"] == json!([0.0, 0.0, 1.0])).unwrap()["index"].clone();
        let quoted = ai.ok("create_sketch", json!({ "plane": json!({ "face": top }).to_string(), "entities": "[{\"type\": \"circle\", \"center\": [1, 1], \"diameter\": 1}]" }));
        assert!(!quoted.is_null());
        ai.ok("undo", json!({}));
        ai.ok("create_sketch", json!({ "plane": { "face": top }, "entities": [{ "type": "circle", "center": [8, 8], "diameter": 4 }] }));
        let before = ai.volume();
        ai.ok("extrude", json!({ "sketch": "Sketch2", "cut": true, "end": "through_all" }));
        let hole = before - ai.volume();
        assert!((hole - std::f64::consts::PI * 4.0 * 10.0).abs() < 1e-3, "{hole}");
        ai.ok("linear_pattern", json!({ "features": ["Cut-Extrude1"], "direction": "x", "spacing": 10, "count": 3 }));
        assert!((before - ai.volume() - 3.0 * hole).abs() < 1e-3);
        ai.ok("suppress_feature", json!({ "name": "LPattern1", "suppressed": true }));
        assert!((before - ai.volume() - hole).abs() < 1e-3);
        ai.ok("delete_feature", json!({ "name": "Cut-Extrude1" }));
        assert!((before - ai.volume()).abs() < 1e-3);
    }

    #[test]
    fn files_and_assemblies() {
        let dir = std::env::temp_dir().join(format!("mendy-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        plate(&mut ai);
        ai.fails("save_document", json!({}));
        ai.fails("save_document", json!({ "path": file("plate.exe") }));
        ai.fails("save_document", json!({ "path": "relative.mendy" }));
        ai.ok("save_document", json!({ "path": file("Plate.mendy") }));
        ai.ok("export", json!({ "path": file("Plate.step") }));
        assert!(ai.fails("export", json!({ "path": file("Plate.step") })).contains("overwrite"));
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 16 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 40 }));
        ai.ok("save_document", json!({ "path": file("Pin.mendy") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mendy") }));
        ai.ok("insert_component", json!({ "path": file("Pin.mendy"), "position": [100, 20, 0] }));
        let f = ai.ok("list_faces", json!({}));
        let round = |c: &str| f["faces"].as_array().unwrap().iter().find(|f| f["component"] == c && f["kind"] == "cylinder").unwrap()["index"].clone();
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": round("Plate<1>") }, "b": { "face": round("Pin<1>") } }));
        let s = ai.ok("get_state", json!({}));
        let at = s["components"][1]["position"].clone();
        assert!((at[0].as_f64().unwrap() - 30.0).abs() < 1e-6 && (at[1].as_f64().unwrap() - 20.0).abs() < 1e-6, "{at}");
        ai.ok("save_document", json!({ "path": file("Asm.mendyasm") }));
        ai.ok("make_drawing", json!({}));
        ai.ok("export", json!({ "path": file("Asm.pdf") }));
        assert!(std::fs::read(dir.join("Asm.pdf")).unwrap().starts_with(b"%PDF"));
        ai.ok("open_document", json!({ "path": file("Asm.mendyasm"), "discard_changes": true }));
        assert_eq!(ai.ok("get_state", json!({}))["mates"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn looks() {
        let mut ai = Ai::new();
        plate(&mut ai);
        ai.ok("set_appearance", json!({ "appearance": "Polished Brass" }));
        ai.ok("set_appearance", json!({ "appearance": "matte rubber", "faces": [0, 1] }));
        ai.ok("set_appearance", json!({ "scene": "night" }));
        assert_eq!((ai.0.doc.look.as_ref().unwrap().name.as_str(), ai.0.doc.paints.len(), ai.0.doc.scene.as_ref().unwrap().name.as_str()), ("polished brass", 2, "Night"));
        ai.ok("undo", json!({}));
        assert!(ai.0.doc.scene.is_none());
        assert!(ai.fails("set_appearance", json!({ "appearance": "x" })).contains("chrome") && ai.fails("set_appearance", json!({ "scene": "x" })).contains("Rooftop"));
        ai.fails("set_appearance", json!({ "appearance": "gold", "faces": [999] }));
        // A color for a body leaves the rest of the part alone.
        let before = ai.0.doc.color;
        ai.ok("set_appearance", json!({ "body": 0, "color": [1, 0, 0] }));
        ai.fails("set_appearance", json!({ "body": 0 }));
        assert_eq!((ai.0.doc.color, ai.0.doc.paints.last().unwrap().look.color), (before, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn colors_go_along_with_moved_bodies() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        let block = |ai: &mut Ai, x: f64| {
            let s = ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "center": [x, 0], "width": 20, "height": 20 }] }));
            // The id a new sketch has is told.
            let f = ai.ok("get_feature", json!({ "name": s["created"] }));
            assert_eq!(f["id"], s["id"]);
            ai.ok("extrude", json!({ "sketch": s["created"], "depth": 20, "merge": false }));
        };
        block(&mut ai, 0.0);
        block(&mut ai, 40.0);
        let red = |ai: &mut Ai| {
            crate::looks::resolve(&mut ai.0);
            let f = (0..ai.0.out.faces.len()).find(|f| ai.0.looks.of(*f).is_some_and(|l| l.color == [1.0, 0.0, 0.0])).unwrap();
            let b = ai.0.out.faces[f].solid;
            ai.0.out.bodies[b].center.x
        };
        let mark = |ai: &Ai, b: usize| json!({ "center": ai.0.out.bodies[b].center, "volume": ai.0.out.bodies[b].volume });
        ai.ok("set_appearance", json!({ "body": 0, "color": [1, 0, 0] }));
        assert!((red(&mut ai) - 0.0).abs() < 1e-6);
        // Beyond the other one, which is just as large and now nearer.
        let m = mark(&ai, 0);
        let moved = |x: f64| json!({ "CopyBody": { "bodies": [m], "copy": false, "count": 1, "delta": [x, 0, 0], "origin": [0, 0, 0], "angles_deg": [0, 0, 0] } });
        let f = ai.ok("add_feature", json!({ "kind": moved(90.0) }));
        assert!((red(&mut ai) - 90.0).abs() < 1e-6);
        // Painted where it is now, and then moved elsewhere.
        ai.ok("set_appearance", json!({ "body": 0, "color": [1, 0, 0] }));
        assert_eq!(ai.0.doc.paints.len(), 1);
        for x in [300.0, 5.0, 90.0] {
            ai.ok("edit_feature", json!({ "name": f["created"], "changes": { "CopyBody": { "delta": [x, 0, 0] } } }));
            assert!((red(&mut ai) - x).abs() < 1e-6);
        }
    }

    #[test]
    fn gaps() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "polyline", "points": [[10, 10], [30, 10], [30, 20], [10, 20], [10.1, 10.2]] }] }));
        ai.fails("extrude", json!({ "sketch": "Sketch1", "depth": 5 }));
        assert_eq!(ai.ok("check_sketch", json!({ "sketch": "Sketch1" }))["count"], 1);
        let r = ai.ok("repair_sketch", json!({ "sketch": "Sketch1" }));
        assert_eq!((&r["fixed"], &r["left"]["count"]), (&json!(1), &json!(0)), "{r}");
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 5 }));
    }

    #[test]
    fn every_tool_is_described() {
        let list = tools::list();
        let names: Vec<&str> = list.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for t in &list {
            assert_eq!(t["inputSchema"]["type"], "object", "{t}");
            assert!(t["description"].as_str().unwrap().len() > 15);
            // Known to `call`: it may fail, but not for that.
            let e = Ai::new().raw(t["name"].as_str().unwrap(), json!({}));
            assert!(!e.to_string().contains("There is no tool"), "{t}");
        }
        let mut once = names.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), names.len());
    }

    #[test]
    fn keys() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        let (a, b) = (new_token(), new_token());
        assert!(a.len() == 64 && a != b);
    }
}
