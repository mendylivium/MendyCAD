//! Access for AI programs, by the Model Context Protocol.
//!
//! The AI starts `mendy-cad --mcp` (see `bridge`), which speaks the protocol
//! on its standard input and output and passes every tool call on to the
//! window that is open. That one listens on this computer only, only while it
//! is allowed to, and only to who can read the key in the user's own folder.

mod bridge;
mod args;
mod pick;
mod slow;
pub mod png;
pub mod skills;
pub mod tools;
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
pub use bridge::run_for_chat as bridge_for_chat;
pub use window::{badge, window};

/// Longest request that is read.
const MOST: u64 = 16 << 20;
const ADDRESS: &str = "127.0.0.1";

pub struct Request {
    pub tool: String,
    pub args: Value,
    pub reply: Sender<Value>,
    /// From the coding agent of the chat panel, or the name another program
    /// gave itself.
    pub chat: bool,
    pub who: String,
    pub since: Instant,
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

/// Where every window that is open says how it can be reached, one file each.
fn windows_folder() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("mcp-windows"))
}

fn window_file(pid: u32) -> Option<PathBuf> {
    Some(windows_folder()?.join(format!("{pid}.json")))
}

/// How this window is reached (its port), and what its file says of it: the
/// document and when it was last used.
static OWN: Mutex<Option<(u16, String, u64)>> = Mutex::new(None);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The file of this window, written again when its document is another one or
/// when it is `used`: a client that is new takes the window used last.
fn tell(document: Option<&str>, used: bool) {
    let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some((port, name, last)) = own.as_mut() else { return };
    let other = document.is_some_and(|d| d != name);
    // (Every call of an AI is a use: once in some seconds is enough.)
    let again = used && now_ms().saturating_sub(*last) > 3000;
    if !other && !again && *last != 0 {
        return;
    }
    if let Some(d) = document {
        *name = d.to_string();
    }
    if used || *last == 0 {
        *last = now_ms();
    }
    let token = server().token.clone();
    if let Some(path) = window_file(std::process::id()) {
        let _ = write_private(&path, &json!({ "port": port, "token": token, "pid": std::process::id(), "document": name, "used": last }).to_string());
    }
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
        let folder = windows_folder().ok_or("there is no folder for settings")?;
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind((ADDRESS, 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        Ok::<_, String>((listener, port, new_token()))
    })();
    let mut s = server();
    match made {
        Ok((listener, port, token)) => {
            s.error = None;
            s.token = token;
            drop(s);
            *OWN.lock().unwrap_or_else(|e| e.into_inner()) = Some((port, String::new(), 0));
            tell(None, true);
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
    // Wake the listener, which then sees that its time is over.
    if let Some((port, ..)) = OWN.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = TcpStream::connect((ADDRESS, port));
    }
    // (Only that of this window: others go on.)
    if let Some(path) = window_file(std::process::id()) {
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
        server().queue.push_back(Request { tool: v["tool"].as_str().unwrap_or_default().to_string(), args: v["args"].take(), reply: tx, chat: v["chat"] == true, who: v["who"].as_str().unwrap_or_default().chars().take(60).collect(), since: Instant::now() });
        if let Some(w) = &*wake.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = w.send_event(WinitUserEvent::WakeUp);
        }
        let answer = rx.recv_timeout(Duration::from_secs(320)).unwrap_or_else(|_| failure("Mendy CAD did not answer in time. A dialog may be open in it."));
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

pub fn failure(s: impl Into<String>) -> Value {
    let mut v = text(s);
    v["isError"] = true.into();
    v
}

/// For the assistant, which needs no door.
pub fn has_tool(name: &str) -> bool {
    tools::exists(name)
}

/// Does the tool or command only look, and change nothing?
pub fn only_reads(name: &str) -> bool {
    tools::only_reads(name)
}

pub fn describe(cad: &Cad, s: &crate::state::Sel) -> (String, Value) {
    tools::describe(cad, s)
}

/// The open document as get_state gives it.
pub fn model_state(cad: &Cad) -> Value {
    tools::state(cad)
}

/// A face by a point on it [x, y, z], or its index.
pub fn pick_face(cad: &Cad, v: &Value) -> Result<usize, String> {
    pick::face(cad, v)
}

/// An edge by a point on it [x, y, z], or its index.
pub fn pick_edge(cad: &Cad, v: &Value) -> Result<usize, String> {
    pick::edge(cad, v)
}

/// How far each face is from a point (as drawn).
pub fn face_distances(cad: &Cad, p: bevy::math::DVec3) -> Vec<f64> {
    pick::face_distances(cad, p)
}

/// A point inside a face.
pub fn point_on_face(cad: &Cad, face: usize) -> Option<bevy::math::DVec3> {
    pick::point_on_face(cad, face)
}

/// What Interference Detection found, as check_interference tells it.
pub fn overlaps(cad: &Cad, v: &[mendy_kernel::extra::Clash]) -> Value {
    tools::overlaps(cad, v)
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

/// The few tools of the compact way: the rest are commands (see `tools`).
pub fn compact_tool_list() -> Vec<Value> {
    tools::compact_list()
}

/// For the chat's own agent: listen, without turning AI access on for
/// other programs.
pub fn start_for_chat(wake: Option<EventLoopProxy<WinitUserEvent>>) {
    start(wake);
}

/// What every AI is told first: how to work, and the skills there are.
pub fn instructions() -> String {
    format!("{}\n\nSkills (read the one for the work with the skill tool before starting it):\n{}", tools::INSTRUCTIONS, skills::index())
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
    app.add_plugins(crate::ai::pointer::plugin);
    app.add_systems(Startup, begin).add_systems(Update, (serve.after(crate::commands::rebuild_system), finish.after(serve)));
}

fn begin(proxy: Option<Res<EventLoopProxyWrapper>>) {
    crate::ai::begin(proxy.as_ref().map(|p| (***p).clone()));
    crate::platform::set_waker(proxy.as_ref().map(|p| (***p).clone()));
    if allowed() {
        start(proxy.map(|p| (**p).clone()));
    }
}

/// One call per frame, so that the user sees what is done.
pub fn serve(
    mut cad: ResMut<Cad>,
    mut kernel: NonSendMut<KernelRes>,
    proxy: Option<Res<EventLoopProxyWrapper>>,
    mut redraw: MessageWriter<bevy::window::RequestRedraw>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut front: Local<bool>,
    mut pilot: ResMut<crate::ai::pointer::Pilot>,
    (time, vi): (Res<Time>, Res<crate::view::ViewInfo>),
) {
    let focused = window.single().is_ok_and(|w| w.focused);
    if RUNNING.load(Ordering::Relaxed) {
        let name = if cad.home { "" } else { cad.doc.name.as_str() };
        tell(Some(name), focused && !*front);
    }
    *front = focused;
    if let Some(on) = cad.mcp_switch.take() {
        allow(on, proxy.map(|p| (**p).clone()));
    }
    // The kernel is lent for a long build: calls wait for it.
    if cad.lent {
        return;
    }
    // A plugin that takes long for one: the others wait for it, the window
    // does not.
    if let Some(answer) = AWAITED.with(|a| a.borrow().is_some().then(|| slow::later(&mut cad, &mut kernel.0))) {
        redraw.write(bevy::window::RequestRedraw);
        if let Some(r) = answer
            && let Some((reply, tool, before)) = AWAITED.with(|a| a.borrow_mut().take())
        {
            let v = settle(&mut cad, &mut kernel.0, &tool, before, r);
            pilot.arrived(&mut cad, reply, v, &vi);
        }
        return;
    }
    // What is being acted out goes on, and the others wait for it.
    pilot.configure(focused);
    let acting = pilot.tick(time.delta_secs(), &mut cad, &mut kernel.0, &vi);
    if acting || pilot.showing() {
        redraw.write(bevy::window::RequestRedraw);
    }
    if acting {
        late(&pilot);
        return;
    }
    if let Some(call) = crate::ai::next_call() {
        let (who, chat) = (crate::ai::assistant(), Some(Some(call.round)));
        let Some((reply, tool, args)) = pilot.take(&cad, who, chat, call.name, call.args, call.reply) else { return };
        serve_one(&mut cad, &mut kernel.0, &tool, &args, reply);
        redraw.write(bevy::window::RequestRedraw);
        return;
    }
    // Nobody waits while something is running.
    let Some(r) = server().queue.pop_front() else { return };
    tell(None, true);
    server().last = Some((r.tool.replace('_', " "), Instant::now()));
    redraw.write(bevy::window::RequestRedraw);
    let (who, chat) = if r.chat { (crate::ai::assistant(), Some(None)) } else { (crate::ai::pointer::short(&r.who), None) };
    let Some((reply, tool, args)) = pilot.take(&cad, who, chat, r.tool, r.args, r.reply) else { return };
    serve_one(&mut cad, &mut kernel.0, &tool, &args, reply);
    redraw.write(bevy::window::RequestRedraw);
}

/// While the user has the AI paused, who waits too long is told so, before
/// it gives up by itself.
fn late(pilot: &crate::ai::pointer::Pilot) {
    if !pilot.paused {
        return;
    }
    if pilot.paused_for() > crate::ai::pointer::PATIENCE as f64
        && let Some(c) = crate::ai::next_call()
    {
        let _ = c.reply.send(failure(crate::ai::pointer::PAUSED));
    }
    let mut s = server();
    while s.queue.front().is_some_and(|r| r.since.elapsed() > Duration::from_secs(crate::ai::pointer::PATIENCE)) {
        if let Some(r) = s.queue.pop_front() {
            let _ = r.reply.send(failure(crate::ai::pointer::PAUSED));
        }
    }
}

/// Everyone who waits is told that the user stopped it.
pub fn refuse_waiting(why: &str) {
    for r in server().queue.drain(..) {
        let _ = r.reply.send(failure(why));
    }
}

thread_local! {
    /// Who waits for the plugin that is at work, for which tool, and how the
    /// document was before.
    static AWAITED: std::cell::RefCell<Option<(Sender<Value>, String, Before)>> = const { std::cell::RefCell::new(None) };
}

/// Run a tool and answer, or note who is to be answered later.
fn serve_one(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value, reply: Sender<Value>) {
    crate::plugins::tools::may_wait(tool != "batch");
    let r = attempt(cad, kernel, tool, args);
    crate::plugins::tools::may_wait(false);
    match r {
        Ok(answer) => drop(reply.send(answer)),
        Err(before) => AWAITED.with(|a| *a.borrow_mut() = Some((reply, tool.to_string(), before))),
    }
}

/// The document before a tool, to go back to.
pub struct Before {
    doc: mendy_document::Document,
    undo: usize,
    dirty: bool,
    asm: Option<mendy_document::assembly::Assembly>,
    asm_undo: usize,
    name: Option<PathBuf>,
}

impl Before {
    pub fn of(cad: &Cad) -> Before {
        let (asm, asm_undo) = cad.asm.as_ref().map_or((None, 0), |a| (Some(a.a.clone()), a.undo_len()));
        Before { doc: cad.doc.clone(), undo: cad.undo.len(), dirty: cad.dirty_file, asm, asm_undo, name: cad.path.clone() }
    }
}

/// Some put what should be an object or a list into quotes. What is a text in
/// the command of a plugin stays one.
pub fn unquoted(tool: &str, args: &Value) -> Value {
    let mut args = args.clone();
    let texts = crate::plugins::tools::texts(tool);
    for (k, v) in args.as_object_mut().into_iter().flatten() {
        let inner = v.as_str().filter(|s| s.trim_start().starts_with(['{', '[']) && !matches!(k.as_str(), "path" | "name" | "new_name") && !texts.contains(k));
        if let Some(x) = inner.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
            *v = x;
        }
    }
    args
}

/// Run a tool whose answer goes to `reply`; None: a plugin is at work on it,
/// and answers later.
pub fn run_held(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value, reply: &Sender<Value>) -> Option<Value> {
    crate::plugins::tools::may_wait(true);
    let r = attempt(cad, kernel, tool, args);
    crate::plugins::tools::may_wait(false);
    match r {
        Ok(v) => Some(v),
        Err(before) => {
            AWAITED.with(|a| *a.borrow_mut() = Some((reply.clone(), tool.to_string(), before)));
            None
        }
    }
}

/// Run a tool. If it fails, the document is as it was.
pub fn perform(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value) -> Value {
    attempt(cad, kernel, tool, args).unwrap_or_else(|_| failure("It is still being worked on."))
}

/// The same. Err: a plugin is still at work on it (`plugins::tools::later`),
/// and `settle` ends it.
fn attempt(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value) -> Result<Value, Before> {
    let args = unquoted(tool, args);
    let args = &args;
    // This must not touch what the user is in the middle of.
    if let Some(e) = tools::blocked(cad, tool) {
        return Ok(failure(e));
    }
    let before = Before::of(cad);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tools::call(cad, kernel, tool, args))).unwrap_or_else(|_| Err("This is something Mendy CAD cannot do (internal error). Nothing was changed.".into()));
    if result.as_ref().is_err_and(|e| e == crate::plugins::tools::LATER) {
        return Err(before);
    }
    Ok(settle(cad, kernel, tool, before, result))
}

/// The answer; what failed is undone.
pub fn settle(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, before: Before, result: Result<Value, String>) -> Value {
    let Before { doc, undo, dirty, asm, asm_undo, name } = before;
    match result {
        Ok(mut v) => {
            note_selection(cad, tool, &mut v);
            v
        }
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

/// What the user has selected, at the end of every answer, so that "this"
/// and "the selected" can be followed without asking.
fn note_selection(cad: &Cad, tool: &str, v: &mut Value) {
    if cad.selection.is_empty() || tool == "get_state" {
        return;
    }
    let Some(list) = v["content"].as_array_mut() else { return };
    let mut items: Vec<String> = cad.selection.iter().take(8).map(|s| {
        let (name, what) = tools::describe(cad, s);
        if what.is_null() { name } else { format!("{name} {what}") }
    }).collect();
    if cad.selection.len() > 8 {
        items.push(format!("and {} more", cad.selection.len() - 8));
    }
    list.push(json!({ "type": "text", "text": format!("[Selected in Mendy CAD now: {}]", items.join("; ")) }));
}

fn finish(mut exit: MessageReader<AppExit>) {
    if exit.read().count() > 0 {
        stop();
    }
}

// Showcase scripts: models built through the AI tools, run by hand as
// ignored tests. They live in crates/app/showcases, outside the app source.
#[cfg(test)]
#[path = "../../showcases/jeepney.rs"]
mod jeepney;
#[cfg(test)]
#[path = "../../showcases/jeepney_asm.rs"]
mod jeepney_asm;
#[cfg(test)]
#[path = "../../showcases/jeepney_chassis.rs"]
mod jeepney_chassis;
#[cfg(test)]
#[path = "../../showcases/jeepney_body.rs"]
mod jeepney_body;
#[cfg(test)]
#[path = "../../showcases/rotary.rs"]
mod rotary;
#[cfg(test)]
#[path = "../../showcases/transmission.rs"]
mod transmission;
#[cfg(test)]
#[path = "../../showcases/mini4wd.rs"]
mod mini4wd;
#[cfg(test)]
#[path = "../../showcases/watering_can.rs"]
mod watering_can;
#[cfg(test)]
#[path = "../../showcases/planetary.rs"]
mod planetary;
#[cfg(test)]
#[path = "../../showcases/housing.rs"]
mod housing;
#[cfg(test)]
#[path = "../../showcases/pump.rs"]
mod pump;
#[cfg(test)]
#[path = "../../showcases/pump_housing.rs"]
mod pump_housing;
#[cfg(test)]
#[path = "../../showcases/ebike_hub.rs"]
mod ebike_hub;
#[cfg(test)]
#[path = "../../showcases/drone_parts.rs"]
mod drone_parts;
#[cfg(test)]
#[path = "../../showcases/suspension.rs"]
mod suspension;
#[cfg(test)]
#[path = "../../showcases/showcase.rs"]
mod showcase;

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

    /// The worked example of the guide builds as it says, and follows its variables.
    #[test]
    fn guide_example_builds_as_documented() {
        let g = tools::guide();
        let start = g.find("```json").unwrap() + 7;
        let end = start + g[start..].find("```").unwrap();
        let batch: Value = serde_json::from_str(&g[start..end]).unwrap();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        let r = ai.ok("batch", batch);
        assert!((r["volume_mm3"].as_f64().unwrap() - 23335.15).abs() < 0.5, "{r}");
        let s = ai.ok("get_state", json!({}));
        let names: Vec<&str> = s["features"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
        for n in ["Plate", "Corners", "HolePoint", "Hole", "Holes"] {
            assert!(names.contains(&n), "{n} in {names:?}");
        }
        ai.ok("set_equations", json!({ "globals": [{ "name": "L", "value": "120" }] }));
        assert!((ai.volume() - 35335.15).abs() < 0.5, "{}", ai.volume());
        // The holes moved with the corners: one is 8 mm in from x = -60.
        let f = ai.ok("list_faces", json!({ "kind": "cylinder" }));
        let near = f["faces"].as_array().unwrap().iter().filter(|f| f["radius"] == 1.7).any(|f| (f["axis_point"][0].as_f64().unwrap() + 52.0).abs() < 1e-6);
        assert!(near, "{f}");
    }

    /// Every command the guide shows exists.
    #[test]
    fn guide_names_only_real_commands() {
        let g = tools::guide();
        let mut names = vec![];
        for part in g.split("\"command\":\"").skip(1) {
            names.push(part.split('"').next().unwrap().to_string());
        }
        for span in g.split('`').skip(1).step_by(2) {
            if let Some((w, _)) = span.split_once(" {").filter(|(w, _)| w.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
                names.push(w.to_string());
            }
        }
        assert!(names.len() > 20, "{names:?}");
        for n in names {
            assert!(tools::exists(&n), "the guide names {n}, which is no command");
        }
    }

    #[test]
    fn faces_and_edges_picked_by_points() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("box", json!({ "center": [0, 0, 5], "size": [40, 20, 10] }));
        assert!((ai.volume() - 8000.0).abs() < 1e-3);
        // An upright corner edge, by its middle.
        ai.ok("fillet", json!({ "edges": [[20, 10, 5]], "radius": 2 }));
        let one = 8000.0 - (4.0 - std::f64::consts::PI) * 10.0;
        assert!((ai.volume() - one).abs() < 1e-3, "{}", ai.volume());
        // A corner, and a point far from everything, are refused.
        assert!(ai.fails("chamfer", json!({ "edges": [[-20, -10, 0]], "distance": 1 })).contains("meet"));
        assert!(ai.fails("chamfer", json!({ "edges": [[0, 0, 60]], "distance": 1 })).contains("nearest"));
        // A face by a point inside it: shell with the top open.
        ai.ok("shell", json!({ "faces": [[0, 0, 10]], "thickness": 1 }));
        assert!(ai.volume() < one * 0.5);
        ai.ok("undo", json!({}));
        // A border between two faces is refused.
        assert!(ai.fails("shell", json!({ "faces": [[0, 10, 10]], "thickness": 1 })).contains("boundary"));
        // A sketch on a face given by a point.
        ai.ok("create_sketch", json!({ "plane": { "face": [5, 5, 10] }, "entities": [{ "type": "circle", "center": [0, 0], "diameter": 4 }] }));
    }

    #[test]
    fn shapes_without_sketches() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [30, 20, 10], "name": "Block" }));
        assert!((ai.volume() - 6000.0).abs() < 1e-3);
        // A round cut down through it, and a pin along x on its side.
        ai.ok("cylinder", json!({ "base": [15, 10, -1], "diameter": 6, "height": 12, "cut": true }));
        let hole = std::f64::consts::PI * 9.0 * 10.0;
        assert!((ai.volume() - 6000.0 + hole).abs() < 1e-3, "{}", ai.volume());
        ai.ok("cylinder", json!({ "base": [30, 10, 5], "axis": "x", "diameter": 4, "height": 5 }));
        let pin = std::f64::consts::PI * 4.0 * 5.0;
        assert!((ai.volume() - 6000.0 + hole - pin).abs() < 1e-3, "{}", ai.volume());
        let s = ai.ok("get_state", json!({}));
        let bb = &s["bounding_box"];
        assert_eq!(bb[1][0], 35.0, "{s}");
        // Along y, from the front face.
        ai.ok("cylinder", json!({ "base": [5, 20, 5], "axis": "y", "diameter": 4, "height": 3 }));
        assert_eq!(ai.ok("get_state", json!({}))["bounding_box"][1][1], 23.0);
        // A box cut away, and holes by positions on the top face.
        ai.ok("box", json!({ "center": [0, 0, 10], "size": [10, 10, 4], "cut": true }));
        let before = ai.volume();
        ai.ok("hole", json!({ "positions": [[25, 5, 10], [25, 15, 10]], "diameter": 2, "depth": 4 }));
        assert!((before - ai.volume() - 2.0 * std::f64::consts::PI * 4.0).abs() < 0.05, "{}", before - ai.volume());
        assert!(ai.fails("hole", json!({ "positions": [[25, 5, 10], [30, 5, 5]], "diameter": 2 })).contains("one face"));
    }

    #[test]
    fn expressions_link_and_follow() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("set_equations", json!({ "globals": [{ "name": "w", "value": "40" }, { "name": "t", "value": "5" }, { "name": "d", "value": "6" }] }));
        // Bare names, quoted names and units.
        let r = ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "center": [0, 0], "width": "w", "height": "\"w\" / 2" }, { "type": "circle", "center": ["w/4", 0], "diameter": "d mm" }] }));
        assert_eq!(r["linked"].as_array().unwrap().len(), 4, "{r}");
        let r = ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": "2*t" }));
        assert_eq!(r["linked"][0]["dimension"], "D1@Boss-Extrude1", "{r}");
        let area = |w: f64, d: f64| w * w / 2.0 - std::f64::consts::PI * d * d / 4.0;
        assert!((ai.volume() - area(40.0, 6.0) * 10.0).abs() < 1e-3);
        // Everything follows, and the centre rectangle stays centred.
        ai.ok("set_equations", json!({ "globals": [{ "name": "w", "value": "60" }, { "name": "t", "value": "4" }, { "name": "d", "value": "8" }] }));
        assert!((ai.volume() - area(60.0, 8.0) * 8.0).abs() < 1e-3, "{}", ai.volume());
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["bounding_box"][0][0], -30.0, "{s}");
        // The hole moved to x = w/4 = 15.
        let f = ai.ok("list_faces", json!({ "kind": "cylinder" }));
        assert_eq!(f["faces"][0]["axis_point"][0], 15.0, "{f}");
        // An unknown name says what there is.
        assert!(ai.fails("extrude", json!({ "sketch": "Sketch1", "depth": "depth" })).contains("Global variables: w, t, d"));
    }

    #[test]
    fn arguments_by_other_names() {
        let mut ai = Ai::new();
        // type for kind, radius for diameter, distance for depth, edge for edges.
        ai.ok("new_document", json!({ "type": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 10 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "distance": 5 }));
        ai.ok("fillet", json!({ "edge": [5, 0, 5], "r": 1 }));
        // An argument it cannot place lists the real ones.
        let e = ai.fails("extrude", json!({ "sketch": "Sketch1", "deepness": 5 }));
        assert!(e.contains("has no argument deepness") && e.contains("depth"), "{e}");
        let e = ai.fails("hole", json!({ "position": [0, 0, 5] }));
        assert!(e.contains("diameter is missing") && e.contains("head_depth"), "{e}");
        // Relations by names, angles in degrees.
        let r = ai.ok("create_sketch", json!({ "plane": "right", "entities": [{ "type": "line", "from": [0, 0], "to": [10, 0] }, { "type": "line", "from": [0, 0], "to": [8, 6] }] }));
        let (l1, l2) = (r["drawn"][0]["entities"][0].clone(), r["drawn"][1]["entities"][0].clone());
        ai.ok("add_relations", json!({ "sketch": "Sketch2", "relations": [{ "Angle": { "l1": format!("e{l1}"), "l2": format!("e{l2}"), "value": 30 } }, { "Horizontal": format!("e{l1}") }] }));
        let f = ai.ok("get_feature", json!({ "name": "Sketch2" }));
        let angle = f["kind"]["Sketch"]["sketch"]["constraints"].as_array().unwrap().iter().find_map(|c| c["kind"]["Angle"]["value"].as_f64()).unwrap();
        assert!((angle - 30f64.to_radians()).abs() < 1e-9, "{angle}");
    }

    /// Two plates: on top a through hole, a counterbore and a countersink;
    /// below, through holes and a tapped blind hole under the counterbore.
    fn plates(ai: &mut Ai, dir: &std::path::Path) {
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "center": [0, 0, 4], "size": [60, 40, 8] }));
        ai.ok("hole", json!({ "position": [-20, 0, 8], "diameter": 5.5 }));
        ai.ok("hole", json!({ "position": [0, 0, 8], "diameter": 5.5, "kind": "counterbore", "head_diameter": 10, "head_depth": 5 }));
        ai.ok("hole", json!({ "position": [20, 0, 8], "diameter": 5.5, "kind": "countersink", "head_diameter": 10.4, "head_angle_deg": 90 }));
        ai.ok("save_document", json!({ "path": file("Top.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
        ai.ok("hole", json!({ "positions": [[-20, 0, 10], [20, 0, 10]], "diameter": 5.5 }));
        ai.ok("hole", json!({ "position": [0, 0, 10], "diameter": 4.2, "depth": 8 }));
        ai.ok("save_document", json!({ "path": file("Base.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ai.ok("insert_component", json!({ "path": file("Base.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Top.mcpart"), "position": [0, 0, 10], "fixed": true }));
    }

    /// The plates of `hardware_in_holes`, as an assembly in MENDY_PLATES, to try by hand.
    #[test]
    #[ignore]
    fn plates_for_hardware() {
        let dir = std::path::PathBuf::from(std::env::var("MENDY_PLATES").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let mut ai = Ai::new();
        plates(&mut ai, &dir);
        ai.ok("save_document", json!({ "path": dir.join("Plates.mcasm").to_string_lossy() }));
    }

    #[test]
    fn hardware_of_the_size_asked_for() {
        let dir = std::env::temp_dir().join(format!("mendy-hw-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ai = Ai::new();
        plates(&mut ai, &dir);
        // The hole is for an M5; an M4 is asked for, its length found for it.
        let r = ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [0, 8, 18], "size": "M4" }));
        assert!(r["added"][0].as_str().unwrap().contains("M4 x"), "{r}");
        assert!(ai.fails("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [0, 8, 18], "size": "M7" })).contains("not made in size M7"));
    }

    /// Issue #77: the file of the document in front, opened again.
    #[test]
    fn open_document_reads_the_open_file_again() {
        let mut ai = Ai::new();
        let dir = std::env::temp_dir().join(format!("mendy-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Test.mcpart").to_string_lossy().into_owned();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [10, 10, 10] }));
        ai.ok("save_document", json!({ "path": file }));
        ai.ok("box", json!({ "corner": [50, 0, 0], "size": [10, 10, 10] }));
        let tabs = ai.0.tabs.len();
        ai.fails("open_document", json!({ "path": file }));
        // A kind nothing here reads: a plugin may.
        let told = ai.fails("open_document", json!({ "path": "/a/Bracket.sldprt", "discard_changes": true }));
        assert!(told.contains("A plugin can open"), "{told}");
        let s = ai.ok("open_document", json!({ "path": file, "discard_changes": true }));
        assert_eq!(s["unsaved_changes"], false, "{s}");
        assert_eq!((ai.0.out.bodies.len(), ai.0.tabs.len(), ai.0.home), (1, tabs, false));
        assert!((ai.0.out.bodies[0].volume - 1000.0).abs() < 1e-3);
        // An assembly, too.
        let asm = dir.join("Two.mcasm").to_string_lossy().into_owned();
        ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ai.ok("insert_component", json!({ "path": file }));
        ai.ok("save_document", json!({ "path": asm }));
        ai.ok("insert_component", json!({ "path": file }));
        let s = ai.ok("open_document", json!({ "path": asm, "discard_changes": true }));
        assert_eq!(s["components"].as_array().unwrap().len(), 1, "{s}");
        // A file that cannot be read leaves all as it is.
        std::fs::write(&asm, "no assembly").unwrap();
        ai.fails("open_document", json!({ "path": asm, "discard_changes": true }));
        assert!(!ai.0.home && ai.0.asm.as_ref().unwrap().a.comps.len() == 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hardware_in_holes() {
        let dir = std::env::temp_dir().join(format!("mendy-hw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ai = Ai::new();
        plates(&mut ai, &dir);
        // In the counterbore, down into the tapped hole: M5, 10 long, flush.
        let r = ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [0, 8, 18] }));
        assert_eq!(r["added"][0], "Socket Head Cap Screw ISO 4762 M5 x 10", "{r}");
        assert_eq!(r["hole"]["counterbore"], true, "{r}");
        assert!((r["hole"]["blind_depth"].as_f64().unwrap() - 11.0).abs() < 0.01, "{r}");
        let s = ai.ok("get_state", json!({}));
        let screw = s["components"].as_array().unwrap().iter().find(|c| c["name"].as_str().unwrap().starts_with("Socket")).unwrap().clone();
        let at = screw["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        assert!(at[0].abs() < 1e-6 && at[1].abs() < 1e-6 && (at[2] - 13.0).abs() < 1e-6, "{screw}");
        assert_eq!(s["mates"].as_array().unwrap().len(), 2, "{s}");
        // The rest: a hex screw with washers and a nut through the plain
        // holes, a countersunk one with a nut.
        let r = ai.ok("smart_fasteners", json!({ "top_washer": "plain washer", "bottom_washer": "plain washer", "nut": "hex nut" }));
        assert_eq!(r["holes_filled"], 2, "{r}");
        let s = ai.ok("get_state", json!({}));
        let names: Vec<String> = s["components"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(r["components_added"], 7, "{r} {names:?}");
        assert!(names.iter().any(|n| n.starts_with("Hex Screw ISO 4017 M5 x 28")), "{names:?}");
        assert!(names.iter().any(|n| n.starts_with("Countersunk Screw ISO 10642 M5 x 28")), "{names:?}");
        assert_eq!(names.iter().filter(|n| n.starts_with("Hex Nut")).count(), 2, "{names:?}");
        assert_eq!(names.iter().filter(|n| n.starts_with("Plain Washer")).count(), 3, "{names:?}");
        // Nothing overlaps but the thread in the tapped hole, in the
        // fasteners folder.
        let c = ai.ok("check_interference", json!({}));
        assert!(c["overlaps"].as_array().unwrap().is_empty(), "{c}");
        for o in c["fasteners"].as_array().unwrap() {
            let pair = format!("{} {}", o["a"], o["b"]);
            assert!(pair.contains("Socket") && pair.contains("Base"), "{c}");
        }
        // Mates hold: the plates do not move, the screws are where they were.
        let again = ai.ok("get_state", json!({}));
        assert_eq!(again["components"], s["components"]);
        // Saved and opened again, the hardware is still hardware.
        ai.ok("save_document", json!({ "path": dir.join("Bolted.mcasm").to_string_lossy() }));
        ai.ok("open_document", json!({ "path": dir.join("Bolted.mcasm").to_string_lossy(), "discard_changes": true }));
        assert_eq!(ai.ok("get_state", json!({}))["components"].as_array().unwrap().len(), 10);
        assert!(ai.0.asm.as_ref().unwrap().a.parts.iter().filter(|p| p.hardware.is_some()).count() >= 5);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Inch plates, 1/2 in thick, drilled for 1/4-20: ANSI hardware fills them.
    #[test]
    fn inch_hardware() {
        let dir = std::env::temp_dir().join(format!("mendy-hw3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        let (t, clear, tap) = (12.7, 0.266 * 25.4, 0.201 * 25.4);
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "center": [0, 0, t / 2.0], "size": [80, 40, t] }));
        ai.ok("hole", json!({ "position": [-25, 0, t], "diameter": clear }));
        ai.ok("hole", json!({ "position": [0, 0, t], "diameter": clear, "kind": "counterbore", "head_diameter": 0.4375 * 25.4, "head_depth": 0.27 * 25.4 }));
        ai.ok("hole", json!({ "position": [25, 0, t], "diameter": clear, "kind": "countersink", "head_diameter": 0.53 * 25.4, "head_angle_deg": 82 }));
        ai.ok("save_document", json!({ "path": file("Top.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "center": [0, 0, t / 2.0], "size": [80, 40, t] }));
        ai.ok("hole", json!({ "positions": [[-25, 0, t], [25, 0, t]], "diameter": clear }));
        ai.ok("hole", json!({ "position": [0, 0, t], "diameter": tap, "depth": 10 }));
        ai.ok("save_document", json!({ "path": file("Base.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ai.ok("insert_component", json!({ "path": file("Base.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Top.mcpart"), "position": [0, 0, t], "fixed": true }));
        let r = ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [0, 8, 2.0 * t], "standard": "ansi" }));
        let name = r["added"][0].as_str().unwrap().to_string();
        assert!(name.starts_with("Socket Head Cap Screw ASME B18.3 1/4-20 x "), "{r}");
        let r = ai.ok("smart_fasteners", json!({ "standard": "ansi", "top_washer": "plain washer", "bottom_washer": "plain washer", "nut": "hex nut" }));
        assert_eq!(r["holes_filled"], 2, "{r}");
        let s = ai.ok("get_state", json!({}));
        let names: Vec<String> = s["components"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
        assert!(names.iter().any(|n| n.starts_with("Hex Screw ASME B18.2.1 1/4-20 x ")), "{names:?}");
        assert!(names.iter().any(|n| n.starts_with("Countersunk Screw ASME B18.3 1/4-20 x ")), "{names:?}");
        assert_eq!(names.iter().filter(|n| n.starts_with("Hex Nut ASME B18.2.2 1/4-20")).count(), 2, "{names:?}");
        assert!(names.iter().filter(|n| n.starts_with("Plain Washer")).all(|n| n.contains("ASME")), "{names:?}");
        // Nothing overlaps but the thread in the tapped hole, in the
        // fasteners folder.
        let c = ai.ok("check_interference", json!({}));
        assert!(c["overlaps"].as_array().unwrap().is_empty(), "{c}");
        for o in c["fasteners"].as_array().unwrap() {
            let pair = format!("{} {}", o["a"], o["b"]);
            assert!(pair.contains("Socket") && pair.contains("Base"), "{c}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bearings_and_pins() {
        let dir = std::env::temp_dir().join(format!("mendy-hw2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("box", json!({ "center": [0, 0, 6], "size": [60, 40, 12] }));
        // A pocket for a 608 bearing over a smaller bore, and a blind hole for a pin.
        ai.ok("hole", json!({ "position": [0, 0, 12], "diameter": 12, "kind": "counterbore", "head_diameter": 22, "head_depth": 7 }));
        ai.ok("hole", json!({ "position": [20, 0, 12], "diameter": 6, "depth": 10 }));
        ai.ok("save_document", json!({ "path": file("Housing.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Housing.mcpart") }));
        let r = ai.ok("insert_hardware", json!({ "kind": "bearing", "hole": [11, 0, 8] }));
        assert_eq!(r["added"][0], "Deep Groove Ball Bearing ISO 15 608", "{r}");
        let r = ai.ok("insert_hardware", json!({ "kind": "dowel pin", "hole": [24, 6, 12] }));
        assert_eq!(r["added"][0], "Dowel Pin ISO 8734 6 x 16", "{r}");
        let s = ai.ok("get_state", json!({}));
        let pos = |name: &str| s["components"].as_array().unwrap().iter().find(|c| c["name"].as_str().unwrap().starts_with(name)).unwrap()["position"].clone();
        // On the shoulder, 7 down; the pin's top 6 above the face.
        assert_eq!(pos("Deep Groove"), json!([0.0, 0.0, 5.0]), "{s}");
        assert_eq!(pos("Dowel Pin"), json!([20.0, 0.0, 18.0]), "{s}");
        assert!(ai.ok("check_interference", json!({}))["overlaps"].as_array().unwrap().is_empty());
        // Another size: the mates follow.
        let comp = ai.0.asm.as_ref().unwrap().a.comps.iter().find(|c| crate::assembly::fasten::spec_of(&ai.0, c.id).is_some_and(|s| s.kind == mendy_document::hardware::Kind::DowelPin)).unwrap().id;
        let spec = mendy_document::hardware::Spec::new(mendy_document::hardware::Kind::DowelPin, "6", 20.0);
        crate::assembly::fasten::change_spec(&mut ai.0, &mut ai.1, comp, spec).unwrap();
        let s = ai.ok("get_state", json!({}));
        let pin = s["components"].as_array().unwrap().iter().find(|c| c["name"].as_str().unwrap().starts_with("Dowel")).unwrap().clone();
        assert!(pin["name"].as_str().unwrap().contains("6 x 20"), "{pin}");
        assert_eq!(pin["position"], json!([20.0, 0.0, 22.0]), "{pin}");
        // Not a hole: refused with a reason.
        assert!(ai.fails("insert_hardware", json!({ "kind": "hex nut", "hole": [-25, 15, 12] })).contains("no round hole"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn global_variables_drive_the_design() {
        let mut ai = Ai::new();
        plate(&mut ai);
        let d = ai.ok("list_dimensions", json!({}));
        let dims = d["dimensions"].as_array().unwrap().clone();
        let width = dims.iter().find(|d| d["value"] == 60.0).unwrap()["name"].clone();
        let depth = dims.iter().find(|d| d["value"] == 10.0 && d["name"].as_str().unwrap().contains("Extrude")).unwrap()["name"].clone();
        let r = ai.ok("set_equations", json!({ "globals": [{ "name": "width", "value": "80" }, { "name": "thick", "value": 12, "comment": "plate" }], "dimensions": [{ "name": width, "equation": "\"width\"" }, { "name": depth, "equation": "=\"thick\"" }] }));
        let hole = std::f64::consts::PI * 64.0;
        assert!((ai.volume() - (80.0 * 40.0 - hole) * 12.0).abs() < 1e-3, "{r}");
        let t = ai.ok("list_equations", json!({}));
        assert_eq!(t["globals"].as_array().unwrap().len(), 2, "{t}");
        assert_eq!(t["globals"][0]["value"], "80", "{t}");
        assert_eq!(t["dimensions"].as_array().unwrap().len(), 2, "{t}");
        // Changing the variable changes the part.
        ai.ok("set_equations", json!({ "globals": [{ "name": "width", "value": "\"thick\" * 5" }] }));
        assert!((ai.volume() - (60.0 * 40.0 - hole) * 12.0).abs() < 1e-3);
        // A bad one changes nothing.
        let before = ai.0.doc.clone();
        ai.fails("set_equations", json!({ "globals": [{ "name": "width", "value": "\"nothing\" + 1" }] }));
        ai.fails("set_equations", json!({ "dimensions": [{ "name": "D9@Nothing", "equation": "1" }] }));
        assert!(ai.0.doc.globals == before.globals);
        // Removed, the dimension keeps no equation that cannot be worked out.
        ai.ok("set_equations", json!({ "dimensions": [{ "name": width, "equation": "" }], "remove": ["width"] }));
        assert_eq!(ai.ok("list_equations", json!({}))["globals"].as_array().unwrap().len(), 1);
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
    fn coordinate_systems_bring_components_together() {
        use bevy::math::DVec3;
        let dir = std::env::temp_dir().join(format!("mendy-systems-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let system = |at: [i32; 3], x: &str, z: &str, name: &str| json!({ "kind": { "Extra": { "CoordSys": { "origin": { "At": at }, "x": x, "z": z, "flip_x": false, "flip_z": false } } }, "name": name });
        let mut ai = Ai::new();
        plate(&mut ai);
        ai.ok("add_feature", system([40, 20, 10], "Y", "X", "Joint"));
        ai.ok("save_document", json!({ "path": file("Plate.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 6, "height": 30 }));
        ai.ok("add_feature", system([0, 0, 0], "X", "Z", "Foot"));
        ai.ok("save_document", json!({ "path": file("Pin.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Pin.mcpart"), "positions": [[100, 60, 0], { "position": [-50, 0, 0], "rotation_deg": [30, 40, 50] }, [0, 90, 0]] }));
        // Three equal pins share one mesh.
        assert_eq!(crate::scene::pieces::counted(&ai.0), Some((4, 2)));
        assert!(ai.fails("add_mate", json!({ "kind": "coincident", "a": { "component": "Plate<1>", "coordinate_system": "None" }, "b": { "component": "Pin<1>", "plane": "top" } })).contains("no coordinate system"));
        for (pin, align) in [("Pin<1>", true), ("Pin<2>", false)] {
            ai.ok("add_mate", json!({ "kind": "coincident", "a": { "component": "Plate<1>", "coordinate_system": "Joint" }, "b": { "component": pin, "coordinate_system": "Foot" }, "align": align }));
        }
        let a = &ai.0.asm.as_ref().unwrap().a;
        let pose = |n: usize| a.comps[n].pose;
        for (n, z) in [(1, 1.0), (2, -1.0)] {
            // Its Z along the plate's X, its X along the plate's Y.
            assert!(pose(n).t.distance(DVec3::new(40.0, 20.0, 10.0)) < 1e-6, "{:?}", pose(n));
            assert!(pose(n).dir(DVec3::Z).distance(DVec3::X * z) < 1e-6 && pose(n).dir(DVec3::X).distance(DVec3::Y) < 1e-6, "{:?}", pose(n));
        }
        let s = ai.ok("get_state", json!({}));
        assert!(s["components"].as_array().unwrap().iter().take(3).all(|c| c["fixed"] == true || c["fully_defined"] == true), "{}", s["components"]);
        // As it was after it is read again.
        ai.ok("save_document", json!({ "path": file("Asm.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Asm.mcasm"), "discard_changes": true }));
        assert_eq!(ai.ok("get_state", json!({}))["mates"].as_array().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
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
        ai.fails("save_document", json!({ "path": "relative.mcpart" }));
        ai.ok("save_document", json!({ "path": file("Plate.mcpart") }));
        ai.ok("export", json!({ "path": file("Plate.step") }));
        assert!(ai.fails("export", json!({ "path": file("Plate.step") })).contains("overwrite"));
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 16 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 40 }));
        ai.ok("save_document", json!({ "path": file("Pin.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Pin.mcpart"), "position": [100, 20, 0] }));
        let f = ai.ok("list_faces", json!({}));
        let round = |c: &str| f["faces"].as_array().unwrap().iter().find(|f| f["component"] == c && f["kind"] == "cylinder").unwrap()["index"].clone();
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": round("Plate<1>") }, "b": { "face": round("Pin<1>") }, "lock_rotation": true }));
        // Lock rotation keeps how the pin was turned.
        assert!(ai.0.asm.as_ref().unwrap().a.mates[0].held.is_some());
        let s = ai.ok("get_state", json!({}));
        let at = s["components"][1]["position"].clone();
        assert!((at[0].as_f64().unwrap() - 30.0).abs() < 1e-6 && (at[1].as_f64().unwrap() - 20.0).abs() < 1e-6, "{at}");
        ai.ok("save_document", json!({ "path": file("Asm.mcasm") }));
        ai.ok("make_drawing", json!({}));
        ai.ok("export", json!({ "path": file("Asm.pdf") }));
        assert!(std::fs::read(dir.join("Asm.pdf")).unwrap().starts_with(b"%PDF"));
        ai.ok("open_document", json!({ "path": file("Asm.mcasm"), "discard_changes": true }));
        assert_eq!(ai.ok("get_state", json!({}))["mates"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An answer that comes later: a drawing of a large model shows how far
    /// it is, and can be stopped; what is asked for again is made.
    #[test]
    fn a_long_drawing_is_made_bit_by_bit() {
        let mut ai = Ai::new();
        plate(&mut ai);
        slow::quick(0);
        let ask = |ai: &mut Ai| {
            crate::plugins::tools::may_wait(true);
            let r = attempt(&mut ai.0, &mut ai.1, "make_drawing", &json!({ "bill_of_materials": true }));
            crate::plugins::tools::may_wait(false);
            r.err().expect("it comes later")
        };
        let before = ask(&mut ai);
        // Cancel: an error, and no drawing half made.
        slow::cancel();
        let e = slow::later(&mut ai.0, &mut ai.1).unwrap();
        assert!(e.as_ref().unwrap_err().contains("stopped"));
        let v = settle(&mut ai.0, &mut ai.1, "make_drawing", before, e);
        assert_eq!(v["isError"], true);
        assert!(ai.0.drawing.is_none() && !ai.0.in_drawing && ai.0.loading.is_none());
        let before = ask(&mut ai);
        // The views on a thread, as those of a large model are.
        crate::drawing::large(0);
        let first = slow::later(&mut ai.0, &mut ai.1);
        assert!(first.is_none() && ai.0.loading.as_ref().unwrap().total == 4);
        let r = (0..2000).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            slow::later(&mut ai.0, &mut ai.1)
        });
        crate::drawing::large(50_000);
        let r = r.expect("done");
        let v = settle(&mut ai.0, &mut ai.1, "make_drawing", before, r);
        let told: Value = serde_json::from_str(v["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(told["ok"] == true && told["dimensions_added"].as_u64().unwrap() > 0, "{told}");
        assert!(ai.0.in_drawing && ai.0.loading.is_none() && ai.0.drawing.is_some());
        slow::quick(150_000);
        // Interference, asked for so, too.
        ai.ok("back_to_model", json!({}));
        crate::plugins::tools::may_wait(true);
        let v = match attempt(&mut ai.0, &mut ai.1, "check_interference", &json!({})) {
            Ok(v) => v,
            Err(_) => loop {
                if let Some(r) = slow::later(&mut ai.0, &mut ai.1) {
                    break r.unwrap();
                }
            },
        };
        crate::plugins::tools::may_wait(false);
        assert!(v["content"][0]["text"].as_str().unwrap().contains("\"overlaps\":[]"), "{v}");
    }

    /// Issue #102: the shading of a detail went on past its circle.
    #[test]
    fn a_shaded_detail_keeps_to_its_circle() {
        use crate::drawing::layout::Owner;
        use mendy_document::drawing::ViewKind;
        use mendy_document::plot::Prim;
        let mut ai = Ai::new();
        ai.ok("box", json!({ "center": [0, 0, 0], "size": [1000, 500, 20] }));
        ai.ok("make_drawing", json!({ "paper": "A3" }));
        ai.ok("drawing_view", json!({ "kind": "front", "at": [90, 200], "scale": [1, 20], "style": "shaded_edges", "label": "P" }));
        let parent = ai.0.drawing.as_ref().unwrap().d.sheet().views.last().unwrap().name.clone();
        ai.ok("drawing_view", json!({ "kind": "detail", "parent": parent, "at": [280, 200], "center": [0, 0, 0], "radius": 200, "scale": [1, 5], "style": "shaded_edges" }));
        let Ai(cad, kernel, ..) = &mut ai;
        let mut dwg = cad.drawing.take().unwrap();
        dwg.refresh(cad, kernel);
        let laid = dwg.laid(cad, kernel);
        let sheet = dwg.d.sheet();
        let w = sheet.views.last().unwrap();
        let ViewKind::Detail { region, .. } = &w.kind else { panic!() };
        let (k, mid) = (sheet.scale_of(w), w.to_sheet(region.center, sheet.scale_of(w)));
        let mut area = 0.0;
        for (o, p) in &laid.prims {
            if let (Owner::View(id), Prim::Fill { polys, .. }) = (*o, p) {
                if id == w.id {
                    for l in polys {
                        assert!(l.iter().all(|q| q.distance(mid) < region.radius * k + 1e-6), "{l:?}");
                        area += (0..l.len()).map(|i| l[i].perp_dot(l[(i + 1) % l.len()])).sum::<f64>().abs() / 2.0;
                    }
                }
            }
        }
        // And it fills all of it.
        let whole = std::f64::consts::PI * (region.radius * k).powi(2);
        assert!((area / whole - 1.0).abs() < 0.01, "{area} of {whole}");
    }

    /// Issue #59: numbers, projection and the column of a name, by language.
    #[test]
    fn a_sheet_in_french() {
        use crate::drawing::layout;
        let dir = std::env::temp_dir().join(format!("mendy-french-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
        ai.ok("save_document", json!({ "path": file("Plate.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart"), "position": [0, 0, 50] }));
        ai.ok("make_drawing", json!({}));
        assert!(ai.0.drawing.as_ref().unwrap().d.sheet().third_angle);
        // The second is a pipe that a plugin made.
        {
            let a = &mut ai.0.asm.as_mut().unwrap().a;
            let mut slot = a.parts[0].clone();
            slot.id = 77;
            slot.path = None;
            std::sync::Arc::make_mut(&mut slot.doc).name = "Tube PVC-U d63 x 4.7 L440.8".into();
            a.parts.push(slot);
            a.comps[1].part = 77;
            a.comps[1].tag = Some(mendy_document::assembly::PluginTag { plugin: "Routing".into(), tag: "pipe1".into(), recipe: 0, feature: None, color: None });
        }
        ai.0.out.labels[1].part = 77;
        ai.ok("drawing_sheet", json!({ "language": "fr", "scale": [1, 2.5] }));
        let dwg = ai.0.drawing.as_ref().unwrap();
        let src = layout::Source { d: &dwg.d, views: &dwg.views, doc: &ai.0.doc, out: &ai.0.out, asm: crate::drawing::live_asm(&ai.0), mass: 0.0, format: false, models: &dwg.models };
        let rows = layout::body_rows(&src);
        assert_eq!(rows[0][1], "RÉFÉRENCE");
        assert_eq!((rows[1][1].as_str(), rows[1][2].as_str()), ("Plate", ""));
        assert_eq!((rows[2][1].as_str(), rows[2][2].as_str()), ("", "Tube PVC-U d63 x 4,7 L440,8"));
        assert_eq!(layout::property(&src, dwg.d.sheet(), "SW-Sheet Scale").as_deref(), Some("1:2,5"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A sketch of the assembly itself lays out where components go: mated
    /// to it, they follow its dimensions.
    #[test]
    fn a_layout_sketch_in_an_assembly() {
        use crate::assembly::layout;
        use crate::state::Sel;
        let dir = std::env::temp_dir().join(format!("mendy-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        plate(&mut ai);
        ai.ok("save_document", json!({ "path": file("Plate.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 16 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 40 }));
        ai.ok("save_document", json!({ "path": file("Pin.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Pin.mcpart"), "position": [100, 20, 0] }));
        ai.ok("save_document", json!({ "path": file("Asm.mcasm") }));
        // Solid features stay in parts.
        assert!(ai.fails("extrude", json!({ "sketch": "Sketch1", "depth": 5 })).contains("parts only"));
        let made = ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [200, 30], "diameter": 20 }, { "type": "line", "from": [0, 90], "to": [50, 90] }] }));
        // (Nothing is said of bodies, which are of a part.)
        assert!(made["ok"] == true && made.get("bodies").is_none() && made.get("volume_mm3").is_none(), "{made}");
        assert!(ai.0.in_assembly() && ai.0.dirty_file && !layout::active(&ai.0));
        assert_eq!(ai.ok("get_state", json!({}))["features"][0]["name"], "Sketch1");
        let center = |ai: &Ai| {
            let s = ai.0.doc.sketch(ai.0.doc.features[0].id).unwrap();
            s.live_entities().find_map(|(_, e)| if let mendy_document::sketch::EntityKind::Circle { center, .. } = e.kind { Some(center) } else { None }).unwrap()
        };
        let c = center(&ai);
        ai.ok("add_relations", json!({ "sketch": "Sketch1", "relations": [{ "Distance": { "a": "origin", "b": format!("p{c}"), "value": 200, "orient": "Horizontal" } }] }));
        // The pin to the circle, and its end to the line's plane.
        let f = ai.ok("list_faces", json!({}));
        let round = f["faces"].as_array().unwrap().iter().find(|f| f["component"] == "Pin<1>" && f["kind"] == "cylinder").unwrap()["index"].clone();
        ai.fails("add_mate", json!({ "kind": "concentric", "a": { "face": round }, "b": { "sketch": "Sketch1", "entity": "e77" } }));
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": round }, "b": { "sketch": "Sketch1", "entity": "e0" } }));
        let x = |ai: &Ai| ai.0.asm.as_ref().unwrap().a.comps[1].pose.t;
        assert!(x(&ai).truncate().distance(mendy_document::DVec2::new(200.0, 30.0)) < 1e-6, "{}", x(&ai));
        // The sketch drives it.
        let d = ai.ok("list_dimensions", json!({}));
        let name = d["dimensions"].as_array().unwrap().iter().find(|d| d["value"] == 200.0).unwrap()["name"].clone();
        ai.ok("set_dimension", json!({ "name": name, "value": 120 }));
        assert!((x(&ai).x - 120.0).abs() < 1e-6, "{}", x(&ai));
        ai.ok("undo", json!({}));
        assert!((x(&ai).x - 200.0).abs() < 1e-6, "{}", x(&ai));
        ai.ok("redo", json!({}));
        ai.ok("save_document", json!({}));
        ai.ok("open_document", json!({ "path": file("Asm.mcasm"), "discard_changes": true }));
        assert!((x(&ai).x - 120.0).abs() < 1e-6 && ai.0.doc.features.len() == 1);
        // What fails changes nothing.
        let steps = ai.0.asm.as_ref().unwrap().undo_len();
        ai.fails("create_sketch", json!({ "plane": { "component": "Pin<1>", "plane": "top" }, "entities": [] }));
        assert!(ai.0.in_assembly() && ai.0.asm.as_ref().unwrap().undo_len() == steps && ai.0.doc.features.len() == 1);

        // By hand: on a flat face of the plate.
        let (cad, kernel) = (&mut ai.0, &mut ai.1);
        let top = cad.out.faces.iter().position(|f| f.planar && f.center.z > 9.0 && f.normal.z > 0.9).unwrap();
        cad.selection = vec![Sel::Face(top)];
        layout::sketch(cad);
        assert!(layout::active(cad) && cad.ghost.is_some() && cad.out.faces.is_empty());
        let s = cad.sketch.as_ref().unwrap();
        assert!((s.frame.origin.z - 10.0).abs() < 1e-9 && s.frame.normal().z > 0.999);
        crate::commands::rebuild(cad, kernel);
        // Neither solids nor tools while it is open.
        crate::commands::start_command(cad, crate::state::CadCmd::ExtrudeBoss);
        assert!(cad.pm.is_none() && cad.sketch.is_some() && tools::blocked(cad, "add_mate").is_some());
        cad.checkpoint();
        let sk = cad.active_sketch_mut().unwrap();
        let (p, q) = (sk.add_point(mendy_document::DVec2::ZERO), sk.add_point(mendy_document::DVec2::new(9.0, 4.0)));
        sk.add_line(p, q, false);
        layout::settle(cad);
        assert!(layout::active(cad), "it is still being drawn");
        crate::commands::exit_sketch(cad, true);
        layout::settle(cad);
        crate::commands::rebuild(cad, kernel);
        assert!(cad.in_assembly() && cad.ghost.is_none() && cad.out.bodies.len() == 2 && cad.dirty_file);
        assert_eq!(cad.doc.features.len(), 3);
        let id = cad.doc.features[2].id;
        assert!((cad.out.frames[&id].origin.z - 10.0).abs() < 1e-9);
        assert_eq!(cad.selection, [Sel::Feature(id)]);
        // The plane it lies on is not shown.
        assert!(cad.doc.visible(id) && !cad.doc.visible(cad.doc.features[1].id));
        // One step back, and it is gone with its plane.
        cad.undo();
        crate::commands::rebuild(cad, kernel);
        assert_eq!(cad.doc.features.len(), 1);
        cad.redo();
        crate::commands::rebuild(cad, kernel);
        // Opened and closed again with nothing done: no step, no plane left.
        let steps = cad.asm.as_ref().unwrap().undo_len();
        cad.selection = vec![Sel::Plane(mendy_document::StdPlane::Top)];
        layout::sketch(cad);
        assert!(cad.sketch.is_some());
        crate::commands::exit_sketch(cad, true);
        layout::settle(cad);
        crate::commands::rebuild(cad, kernel);
        layout::edit(cad, id);
        assert_eq!(cad.sketch.as_ref().unwrap().feature, id);
        layout::close(cad);
        crate::commands::rebuild(cad, kernel);
        assert!(cad.in_assembly() && cad.asm.as_ref().unwrap().undo_len() == steps && cad.doc.features.len() == 3);
        // Nothing selected: it asks for a plane, and Esc gives up.
        cad.selection.clear();
        layout::sketch(cad);
        assert!(cad.awaiting_sketch_plane && layout::active(cad));
        cad.awaiting_sketch_plane = false;
        layout::settle(cad);
        crate::commands::rebuild(cad, kernel);
        assert!(cad.in_assembly());
        // Saved while one is drawn: with it.
        layout::edit(cad, id);
        cad.checkpoint();
        let sk = cad.active_sketch_mut().unwrap();
        sk.add_line(0, q, false);
        assert!(layout::so_far(cad).unwrap().sketches.is_some());
        crate::commands::save_doc(cad, false);
        assert!(cad.in_assembly() && !cad.dirty_file);
        crate::commands::rebuild(cad, kernel);
        // A part edited in its place can convert the lines around it.
        let plate = cad.asm.as_ref().unwrap().a.comps[0].id;
        crate::assembly::open_comp(cad, plate, true);
        assert!(cad.ghost.as_ref().unwrap().edges.iter().filter(|e| e.solid == usize::MAX).count() >= 3);
        assert!(crate::assembly::back(cad));
        crate::commands::rebuild(cad, kernel);
        // Deleted, its mates go too.
        ai.ok("delete_feature", json!({ "name": "Sketch1" }));
        let a = &ai.0.asm.as_ref().unwrap().a;
        assert!(a.mates.is_empty() && a.sketches.as_ref().unwrap().features.len() == 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A fillet takes material away: the box stays as it was (issue 81).
    #[test]
    fn a_fillet_keeps_the_box() {
        let mut ai = Ai::new();
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 20, "height": 30 }));
        let r = ai.ok("fillet", json!({ "edges": [[10, 0, 30]], "radius": 4 }));
        assert_eq!(r["bounding_box"], json!([[-10.0, -10.0, 0.0], [10.0, 10.0, 30.0]]), "{r}");
        let r = ai.ok("mass_properties", json!({}));
        assert_eq!(r["bounding_box"], json!([[-10.0, -10.0, 0.0], [10.0, 10.0, 30.0]]), "{r}");
    }

    /// The picture in a file shows what was painted just before it was
    /// saved, and so does one made for a file without any.
    #[test]
    fn a_saved_picture_is_painted() {
        let red = |p: &str| {
            let raw = crate::plugins::shelf::pixels_for_tests(p).unwrap();
            raw.chunks_exact(4).filter(|c| c[0] > 120 && c[1] < 80 && c[2] < 80).count() * 400 / raw.len()
        };
        let mut ai = Ai::new();
        ai.ok("box", json!({ "center": [0, 0, 0], "size": [20, 20, 20] }));
        ai.ok("set_appearance", json!({ "faces": [[10, 0, 0], [0, 10, 0], [0, 0, 10]], "appearance": "red high gloss plastic" }));
        let path = std::env::temp_dir().join(format!("mendy-painted-{}.mcpart", std::process::id()));
        ai.ok("save_document", json!({ "path": path, "overwrite": true }));
        let text = std::fs::read_to_string(&path).unwrap();
        let kept = text.lines().nth(1).unwrap().split('"').nth(3).unwrap().to_string();
        assert!(red(&kept) > 10, "the picture kept in the file");
        let made = crate::preview::of_file(&path).unwrap();
        assert!(red(&made) > 10, "the picture made from the file");
        std::fs::remove_file(&path).unwrap();
    }

    /// Issue 80: another paper, with a drawing there already.
    #[test]
    fn a_drawing_on_other_paper() {
        let mut ai = Ai::new();
        ai.ok("box", json!({ "center": [450, 31.5, 31.5], "size": [900, 63, 63] }));
        let front = |v: &Value| {
            let d = &v["drawing"];
            (d["sheets"].as_array().unwrap().len(), d["paper"].as_str().unwrap().to_string(), d["views"].as_array().unwrap().len(), d["scale"].clone())
        };
        let a3 = ai.ok("make_drawing", json!({ "paper": "A3" }));
        let one = front(&a3);
        assert!(a3["note"].is_null() && one.0 == 1 && one.1 == "A3" && one.2 > 2, "{a3}");
        let a1 = ai.ok("make_drawing", json!({ "paper": "A1" }));
        let two = front(&a1);
        assert!(two.0 == 2 && two.1 == "A1" && two.2 == one.2 && two.3 != one.3, "{a1}");
        assert!(a1["note"].as_str().unwrap().contains("Sheet2") && a1["dimensions_added"].as_u64().unwrap() > 0, "{a1}");
        // The same again, or none: the one there is.
        for args in [json!({ "paper": "A1" }), json!({})] {
            let v = ai.ok("make_drawing", args);
            assert!(front(&v) == two && v["note"].is_null(), "{v}");
        }
        // The sheet that was there keeps its views.
        let old = &ai.0.drawing.as_ref().unwrap().d.sheets[0];
        assert_eq!((old.paper.label(), old.views.len()), ("A3", one.2));
        ai.fails("make_drawing", json!({ "paper": "A9" }));
    }

    /// Files of versions before 0.17.9 (.mendy, .mendyasm, .mendydrw) open,
    /// are saved to as they are, and go together with new ones.
    #[test]
    fn files_of_older_versions() {
        let dir = std::env::temp_dir().join(format!("mendy-mcp-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        plate(&mut ai);
        ai.ok("save_document", json!({ "path": file("Old.mendy") }));
        ai.fails("save_document", json!({ "path": file("Old.mcasm") }));
        ai.ok("save_document", json!({ "path": file("New.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        for (n, x) in [("Old.mendy", 0), ("New.mcpart", 200)] {
            ai.ok("insert_component", json!({ "path": file(n), "position": [x, 0, 0] }));
        }
        ai.ok("save_document", json!({ "path": file("Both.mendyasm") }));
        ai.ok("make_drawing", json!({}));
        ai.ok("save_document", json!({ "path": file("Both.mendydrw") }));
        for n in ["Both.mendydrw", "Both.mendyasm", "Old.mendy", "New.mcpart"] {
            ai.ok("open_document", json!({ "path": file(n), "discard_changes": true }));
        }
        ai.ok("open_document", json!({ "path": file("Both.mendyasm"), "discard_changes": true }));
        let asm = &ai.0.asm.as_ref().unwrap().a;
        assert_eq!((asm.name.as_str(), asm.comps.len()), ("Both", 2));
        assert_eq!(asm.parts.iter().map(|p| p.doc.name.as_str()).collect::<Vec<_>>(), ["Old", "New"]);
        // Saved again: to the file it came from.
        ai.ok("save_document", json!({}));
        let mut there: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
        there.sort();
        assert_eq!(there, ["Both.mendyasm", "Both.mendydrw", "New.mcpart", "Old.mendy"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A cut that does not reach the model is an error, not a silent
    /// success; turned around, it cuts.
    #[test]
    fn cut_that_misses_is_an_error() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "rectangle", "center": [0, 0], "width": 40, "height": 40 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 3 }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 10 }] }));
        assert!(ai.fails("extrude", json!({ "sketch": "Sketch2", "cut": true, "end": "through_all" })).contains("Reverse Direction"));
        ai.ok("extrude", json!({ "sketch": "Sketch2", "cut": true, "end": "through_all", "reverse": true }));
        assert!((ai.volume() - (4800.0 - std::f64::consts::PI * 25.0 * 3.0)).abs() < 1e-3);
    }

    /// A ring with engraved letters, found the way an AI finds them.
    #[test]
    fn engraved_ring() {
        let mut ai = Ai::new();
        let found = ai.raw("list_commands", json!({ "filter": "engrave" }));
        let found = found["content"][0]["text"].as_str().unwrap_or_default().to_string();
        assert!(found.contains("feature:Wrap") && found.contains("create_sketch"), "{found}");
        let all = ai.raw("list_commands", json!({}));
        assert!(all["content"][0]["text"].as_str().unwrap().contains("Wrap, "), "{all}");
        let d = ai.raw("describe_command", json!({ "commands": ["feature:Wrap"] }));
        let d = d["content"][0]["text"].as_str().unwrap().to_string();
        assert!(d.contains("deboss"), "{d}");
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 20 }, { "type": "circle", "center": [0, 0], "diameter": 16 }] }));
        ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 6 }));
        let ring = ai.volume();
        // Letters on a plane that touches the ring.
        ai.ok("reference_plane", json!({ "base": "right", "offset": 10 }));
        ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": [{ "type": "text", "text": "MENDY", "at": [-3, 0], "height": 2.5, "angle_deg": 90, "align": "center" }] }));
        let faces = ai.ok("list_faces", json!({}));
        let outer = faces["faces"].as_array().unwrap().iter().find(|f| f["kind"] == "cylinder" && (f["radius"].as_f64().unwrap() - 10.0).abs() < 1e-6).unwrap()["index"].clone();
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Wrap": { "sketch": "Sketch2", "face": outer, "thickness": 0.4, "deboss": true } } } }));
        let s = ai.ok("get_state", json!({}));
        assert!(s.to_string().contains("Wrap") && !s.to_string().contains("\"error\":\""), "{s}");
        let after = ai.volume();
        assert!(after < ring - 0.5, "{ring} -> {after}");
        // Unknown fonts are told, not taken.
        assert!(ai.fails("create_sketch", json!({ "plane": "front", "entities": [{ "type": "text", "text": "A", "font": "No Such Font" }] })).contains("font"));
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
    fn plastic_housing() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [100, 60, 40], "name": "Housing" }));
        ai.ok("shell", json!({ "thickness": 2, "faces": [[50, 30, 40]], "name": "Shell1" }));
        let base = ai.volume();
        ai.ok("add_feature", json!({ "kind": { "Extra": { "MountingBoss": { "face": [50, 30, 2], "at": [20, 20, 2], "diameter": 8, "height": 12, "hole": 2.5, "hole_depth": 10, "fins": 4, "fin_length": 4, "fin_height": 7, "fin_thickness": 1.2 } } }, "name": "Boss1" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "SnapHook": { "face": [50, 30, 2], "at": [80, 30, 2], "angle_deg": 0, "height": 12, "thickness": 1.5, "width": 6, "overhang": 1, "lip": 2 } } }, "name": "Hook1" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Vent": { "face": [0, 30, 20], "at": [0, 30, 20], "angle_deg": 90, "width": 30, "length": 20, "slot": 2, "rib": 2, "depth": 0 } } }, "name": "Vent1" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "LipGroove": { "face": [1, 30, 40], "lip": true, "height": 1.5, "width": 1, "clearance": 0.1 } } }, "name": "Lip1" }));
        assert!(ai.0.out.errors.is_empty(), "{:?}", ai.0.out.errors);
        let lip = (98.0 * 58.0 - 96.0 * 56.0) * 1.5;
        let hook = (1.5 * 12.0 + 0.5 * 2.0) * 6.0;
        let vent = 8.0 * 2.0 * 20.0 * 2.0;
        let got = ai.volume() - base;
        // The boss adds about 560 (with fins); the rest is known.
        assert!(got - lip - hook + vent > 450.0 && got - lip - hook + vent < 700.0, "{got}");
        // For printing: one closed mesh, read back.
        let dir = std::env::temp_dir().join(format!("mendy-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["3mf", "obj"] {
            let to = dir.join(format!("Housing.{ext}"));
            ai.ok("export", json!({ "path": to.to_string_lossy(), "overwrite": true }));
            let m = mendy_document::import::mesh::read(ext, &std::fs::read(&to).unwrap()).unwrap();
            assert!(m.triangles.len() > 100, "{ext}");
        }
        // For Revit: an IFC with the body in it.
        let to = dir.join("Housing.ifc");
        ai.ok("export", json!({ "path": to.to_string_lossy(), "overwrite": true }));
        let ifc = std::fs::read_to_string(&to).unwrap();
        assert!(ifc.contains("FILE_SCHEMA(('IFC4'))") && ifc.contains("IFCBUILDINGELEMENTPROXY(") && ifc.contains("IFCTRIANGULATEDFACESET("), "{}", &ifc[..ifc.len().min(2000)]);
        if let Ok(dir) = std::env::var("MENDY_KEEP") {
            ai.ok("save_document", json!({ "path": format!("{dir}/Housing.mcpart"), "overwrite": true }));
            ai.ok("export", json!({ "path": format!("{dir}/Housing.3mf"), "overwrite": true }));
        }
    }

    /// Connection points: ports that follow the part.
    #[test]
    fn connection_points_follow_the_part() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        // A valve body: a socket for a 63 mm pipe at each end.
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 80, "height": 100 }));
        ai.ok("cylinder", json!({ "base": [0, 0, -1], "diameter": 40, "height": 102, "cut": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 70], "diameter": 63.2, "height": 30, "cut": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 63.2, "height": 30, "cut": true }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Face": [31.6, 0, 85] }, "both": true } } }, "name": "Inlet" }));
        let ports = |ai: &Ai| ai.0.doc.ports.iter().map(|p| (p.name.clone(), p.at.map(|x| x.round() as i32), p.direction[2].round(), p.size.clone(), p.kind.clone(), p.depth)).collect::<Vec<_>>();
        let one = |name: &str, z: i32, out: f64| (name.to_string(), [0, 0, z], out, "d63".to_string(), "socket".to_string(), 30.0);
        assert_eq!(ports(&ai), [one("Inlet", 100, 1.0), one("Inlet 2", 0, -1.0)]);
        // The same by the edge of its mouth, and by that of the other one.
        for (z, out) in [(100, 1.0), (0, -1.0)] {
            ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Edge": [31.6, 0, z] } } } }, "name": "Mouth" }));
            assert_eq!(ports(&ai)[2..], [one("Mouth", z, out)]);
            ai.ok("undo", json!({}));
        }
        // Its outside is no socket, and what goes right through is a pipe's.
        ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Edge": [40, 0, 100] } } } }, "name": "Outside" }));
        assert_eq!(ports(&ai)[2].4, "pipe");
        ai.ok("undo", json!({}));
        // A name of its own, and it goes with the feature.
        ai.ok("rename_feature", json!({ "name": "Inlet", "new_name": "A" }));
        assert_eq!(ports(&ai), [one("A", 100, 1.0), one("A 2", 0, -1.0)]);
        ai.ok("set_ports", json!({ "ports": [{ "name": "drain", "at": [0, 0, 50], "direction": [1, 0, 0] }] }));
        assert_eq!(ai.0.doc.ports.len(), 3);
        ai.ok("suppress_feature", json!({ "name": "A", "suppressed": true }));
        assert_eq!(ai.0.doc.ports.len(), 1);
        ai.ok("undo", json!({}));
        assert_eq!(ai.0.doc.ports.len(), 3);
        ai.ok("delete_feature", json!({ "name": "A" }));
        assert_eq!(ai.0.doc.ports.len(), 1);

        // A cap, a stepped rod, and a tube: one of them takes a pipe.
        for (cuts, edge, kind) in [
            (&[(32.2, 20, 40)][..], [16.1, 0.0, 40.0], "socket"),
            (&[(32.2, 20, 40), (28.0, 5, 15)][..], [16.1, 0.0, 40.0], "socket"),
            (&[(32.2, 0, 40)][..], [16.1, 0.0, 40.0], "pipe"),
            (&[][..], [20.0, 0.0, 40.0], "pipe"),
            (&[][..], [10.0, 0.0, 60.0], "pipe"),
        ] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 40, "height": 40 }));
            if cuts.is_empty() {
                ai.ok("cylinder", json!({ "base": [0, 0, 40], "diameter": 20, "height": 20 }));
            }
            for (d, z, h) in cuts {
                ai.ok("cylinder", json!({ "base": [0, 0, z], "diameter": d, "height": h, "cut": true }));
            }
            ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Edge": edge } } } } }));
            let p = &ai.0.doc.ports[0];
            assert_eq!(p.kind, kind, "{cuts:?} {edge:?}");
            if kind == "socket" {
                assert_eq!((p.size.as_str(), p.depth, p.direction[2].round()), ("d32", 20.0, 1.0), "{cuts:?}");
            }
        }

        // The end of a pipe: its edge moves when the pipe is made longer.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 60.3, "height": 100 }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Edge": [30.15, 0, 100] } } } } }));
        let of = |ai: &Ai| { let p = &ai.0.doc.ports[0]; (p.at[2].round(), p.size.clone(), p.kind.clone()) };
        assert_eq!(of(&ai), (100.0, "DN50".into(), "pipe".into()));
        let d = ai.ok("list_dimensions", json!({}));
        let long = d.to_string();
        let name = d["dimensions"].as_array().unwrap_or_else(|| panic!("{long}")).iter().find(|d| d["value"] == 100.0).unwrap_or_else(|| panic!("{long}"))["name"].as_str().unwrap().to_string();
        ai.ok("set_dimension", json!({ "name": name, "value": 140 }));
        assert_eq!(of(&ai).0, 140.0);
        // Kept with the file.
        let back = mendy_document::Document::from_json(&ai.0.doc.to_json()).unwrap();
        assert_eq!(back.ports, ai.0.doc.ports);

        // A flange is known by its bolts.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 165, "height": 18 }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "diameter": 54.5, "height": 18, "cut": true }));
        let h = 62.5 / 2f64.sqrt();
        for (x, y) in [(h, h), (-h, h), (-h, -h), (h, -h)] {
            ai.ok("cylinder", json!({ "base": [x, y, 0], "diameter": 18, "height": 18, "cut": true }));
        }
        ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Face": [70, 0, 18] } } } }, "name": "Face" }));
        assert_eq!(of(&ai), (18.0, "DN50".into(), "flange".into()));
        // The rim has one like it on the other side.
        ai.ok("add_feature", json!({ "kind": { "Extra": { "ConnectPoint": { "at": { "Edge": [82.5, 0, 18] }, "both": true } } }, "name": "Rim" }));
        assert_eq!(ai.0.doc.ports.iter().skip(1).map(|p| (p.name.as_str(), p.at[2].round(), p.direction[2].round())).collect::<Vec<_>>(), [("Rim", 18.0, 1.0), ("Rim 2", 0.0, -1.0)]);
        // By hand: what it is follows the clicks, until it is chosen.
        use mendy_document::connect::{Connect, ConnectKind};
        let cad = &ai.0;
        let hole = crate::state::Sel::Edge(cad.out.edges.iter().position(|e| mendy_document::connect::ring(&e.fine).is_some_and(|r| (r.radius - 9.0).abs() < 0.01)).unwrap());
        let face = crate::state::Sel::Face(cad.out.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap());
        let mut c = Connect::default();
        for (s, kind) in [(&hole, ConnectKind::Pipe), (&face, ConnectKind::Flange), (&hole, ConnectKind::Pipe)] {
            assert!(crate::connect_ui::pick(cad, &mut c, crate::connect_ui::at(cad, s)));
            assert_eq!(c.kind, kind);
        }
        c.kind = ConnectKind::Saddle;
        crate::connect_ui::pick(cad, &mut c, crate::connect_ui::at(cad, &face));
        assert_eq!(c.kind, ConnectKind::Saddle);
    }

    /// A frame of a section drawn in the part, and a pan with a mitered lip.
    #[test]
    fn a_drawn_profile_and_a_mitered_lip() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("create_sketch", json!({ "plane": "right", "entities": [{ "type": "polyline", "points": [[0, 0], [30, 0], [30, 5], [5, 5], [5, 20], [0, 20]], "closed": true }], "name": "Section" }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polyline", "points": [[0, 0], [300, 0], [300, -200], [0, -200]], "closed": true }], "name": "Line" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Member": { "sketches": ["Line"], "profile": { "sketch": "Section", "type": "Ell", "size": "30 x 20", "centered": true }, "corner": "Miter", "angle_deg": 0, "mirror": false } } }, "name": "Frame" }));
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["cut_list"][0]["description"], "Ell 30 x 20", "{s}");
        // (The middle of its area is 4.17 inside the line, all the way round.)
        assert!((ai.volume() - 225.0 * (1000.0 - 8.0 * 25.0 / 6.0)).abs() < 1.0, "{}", ai.volume());
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "polyline", "points": [[0, 0], [100, 0], [100, 60], [0, 60]], "closed": true }], "name": "Plate" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "SheetBase": { "sketch": "Plate", "thickness": 2, "radius": 3, "k": 0.5, "depth": 10, "mid_plane": false, "reverse": false } } } }));
        // On the right plane at x = 0, from the lower edge: up, then out.
        ai.ok("create_sketch", json!({ "plane": "right", "entities": [{ "type": "polyline", "points": [[0, 0], [-20, 0], [-20, -12]], "closed": false }], "name": "Lip" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "MiterFlange": { "sketch": "Lip", "edges": [[50, 0, 0], [100, 30, 0], [50, 60, 0], [0, 30, 0]], "radius": null, "place": "MaterialInside", "gap": 0.5, "start": 0, "end": 0, "relief": true } } }, "name": "Rim" }));
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["bodies"].as_array().unwrap().len(), 1, "{s}");
        let b = |i: usize, k: usize| s["bounding_box"][i][k].as_f64().unwrap();
        assert!((b(1, 0) - b(0, 0) - 124.0).abs() < 0.01 && (b(1, 2) - b(0, 2) - 22.0).abs() < 0.01, "{}", s["bounding_box"]);
        if let Ok(dir) = std::env::var("MENDY_KEEP") {
            ai.ok("save_document", json!({ "path": format!("{dir}/Rim.mcpart"), "overwrite": true }));
        }
    }

    #[test]
    fn weldment_table() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        // A table: a top frame 600 × 400 and four legs 700 long.
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polyline", "points": [[0, 0], [600, 0], [600, -400], [0, -400]], "closed": true }], "name": "Top frame" }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "line", "from": [0, 0], "to": [0, -700] }, { "type": "line", "from": [600, 0], "to": [600, -700] }], "name": "Front legs" }));
        ai.ok("reference_plane", json!({ "base": "front", "offset": 400, "name": "Back" }));
        ai.ok("create_sketch", json!({ "plane": "Back", "entities": [{ "type": "line", "from": [0, 0], "to": [0, -700] }, { "type": "line", "from": [600, 0], "to": [600, -700] }], "name": "Back legs" }));
        let tube = json!({ "shape": "SquareTube", "size": "40 x 40 x 3" });
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Member": { "sketches": ["Top frame"], "profile": tube, "corner": "Miter", "angle_deg": 0, "mirror": false } } }, "name": "Frame" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Member": { "sketches": ["Front legs", "Back legs"], "profile": tube, "corner": "None", "angle_deg": 0, "mirror": false } } }, "name": "Legs" }));
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["bodies"].as_array().unwrap().len(), 8, "{s}");
        let cut = s["cut_list"].as_array().unwrap();
        let qty = |len: f64| cut.iter().find(|c| c["length_mm"].as_f64().is_some_and(|l| (l - len).abs() < 0.5)).map_or(0, |c| c["qty"].as_u64().unwrap());
        // Mitered rails are their line plus a half width at each end, on the outside.
        assert_eq!((qty(640.0), qty(440.0)), (2, 2), "{cut:?}");
        assert_eq!(qty(700.0), 4, "{cut:?}");
        assert!(cut.iter().all(|c| c["description"] == "SHS 40 x 40 x 3"));
        // A gusset between the first leg and a rail, under the frame.
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Gusset": { "faces": [[300, -20, 0], [20, -300, 0]], "d1": 60, "d2": 60, "thickness": 5 } } }, "name": "Gusset1" }));
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["bodies"].as_array().unwrap().len(), 9, "{s}");
        // An end cap at the foot of a leg.
        let before = ai.volume();
        ai.ok("add_feature", json!({ "kind": { "Extra": { "EndCap": { "face": [0, -700, -18.5], "thickness": 4, "inset": 0, "inward": false } } }, "name": "Foot" }));
        let s = ai.ok("get_state", json!({}));
        assert_eq!(s["bodies"].as_array().unwrap().len(), 10, "{s}");
        // 40 × 40 less the round corners, 4 thick, below the leg.
        let cap = ai.volume() - before;
        assert!((cap - 4.0 * (1600.0 - (4.0 - std::f64::consts::PI) * 36.0)).abs() < 20.0, "{cap}");
        assert!(s["bounding_box"][0][1].as_f64().unwrap() < -703.9);
        // The cap is not a piece of tube.
        assert_eq!(s["cut_list"].as_array().unwrap().iter().filter(|c| c["description"] == "SHS 40 x 40 x 3").map(|c| c["qty"].as_u64().unwrap()).sum::<u64>(), 8, "{}", s["cut_list"]);
        assert!(ai.0.out.errors.is_empty(), "{:?}", ai.0.out.errors);
        if let Ok(dir) = std::env::var("MENDY_KEEP") {
            ai.ok("save_document", json!({ "path": format!("{dir}/Table.mcpart"), "overwrite": true }));
        }
    }

    #[test]
    fn draft_split_line_and_references() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [40, 20, 10], "name": "Block" }));
        // Draft the four sides 3° about the bottom.
        let sides = json!([[0, 10, 5], [40, 10, 5], [20, 0, 5], [20, 20, 5]]);
        let r = ai.ok("add_feature", json!({ "kind": { "Extra": { "Draft": { "neutral": "front", "faces": sides, "angle_deg": 3, "reverse": false } } }, "name": "Draft1" }));
        let v = r["volume_mm3"].as_f64().unwrap();
        assert!((v - 8000.0).abs() > 100.0 && (v - 8000.0).abs() < 600.0, "{r}");
        // A line across the top, projected: the top face is split.
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "line", "from": [20, -5], "to": [20, 25] }], "name": "Cut line" }));
        let faces = ai.ok("list_faces", json!({}))["faces"].as_array().unwrap().len();
        ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Cut line", "faces": [] } } }, "name": "Split Line1" }));
        assert!(ai.ok("list_faces", json!({}))["faces"].as_array().unwrap().len() >= faces + 4);
        // Reference geometry, and a sketch on a plane through three points.
        ai.ok("add_feature", json!({ "kind": { "Extra": { "RefPoint": { "at": { "At": [5, 5, 30] }, "offset": [0, 0, 0] } } }, "name": "P1" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "PlaneThrough": { "refs": [{ "Point": { "At": [0, 0, 30] } }, { "Point": { "At": [10, 0, 30] } }, { "Point": { "At": [0, 10, 30] } }], "offset": 0, "flip": false } } }, "name": "High" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "PlaneThrough": { "refs": [{ "Edge": [10, 0, 0] }, { "Plane": "front" }], "offset": 0, "flip": false } } }, "name": "Square" }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "CoordSys": { "origin": { "At": [40, 0, 0] }, "x": "X", "z": null, "flip_x": false, "flip_z": false } } }, "name": "CS1" }));
        let before = ai.volume();
        ai.ok("create_sketch", json!({ "plane": "High", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 5, "height": 5 }] }));
        let s = ai.ok("get_state", json!({}));
        let last = s["features"].as_array().unwrap().last().unwrap()["name"].as_str().unwrap().to_string();
        ai.ok("extrude", json!({ "sketch": last, "depth": 2, "merge": false }));
        assert!((ai.volume() - before - 50.0).abs() < 1e-3);
        let errors = &ai.0.out.errors;
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((ai.0.out.points.len(), ai.0.out.triads.len()), (1, 1));
        // To look at it in the app.
        if let Ok(dir) = std::env::var("MENDY_KEEP") {
            ai.ok("save_document", json!({ "path": format!("{dir}/Mold.mcpart"), "overwrite": true }));
        }
    }

    /// Rows of parts, whose balloons would come down on the title block or the
    /// view's name: beside the model then, not on it.
    #[test]
    fn balloons_stay_off_the_model() {
        let dir = std::env::temp_dir().join(format!("mendy-balloons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        let names = ["A.mcpart", "B.mcpart", "C.mcpart"];
        for n in names {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("box", json!({ "corner": [-38, -57, -57], "size": [180, 160, 115] }));
            ai.ok("save_document", json!({ "path": file(n) }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        for (r, n) in names.iter().enumerate() {
            let at: Vec<_> = (0..6).map(|k| json!([r * 300, 0, -150 * k])).collect();
            ai.ok("insert_component", json!({ "path": file(n), "positions": at }));
        }
        for paper in ["A3", "A4", "A2"] {
            ai.ok("make_drawing", json!({ "paper": paper, "bill_of_materials": true }));
            let d = ai.0.drawing.as_ref().unwrap();
            let sheet = d.d.sheet();
            let mut seen = 0;
            for i in &sheet.items {
                let (mendy_document::drawing::Kind::Balloon { .. }, Some(w)) = (&i.kind, i.view.and_then(|v| sheet.view(v))) else { continue };
                let k = sheet.scale_of(w);
                let lines = d.views[&w.id].p.pieces.iter().filter(|x| !x.hidden).flat_map(|x| x.pts.windows(2));
                let near = lines.map(|s| {
                    let (a, b) = (s[0], s[1] - s[0]);
                    let t = if b.length_squared() > 0.0 { ((i.pos - a).dot(b) / b.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                    i.pos.distance(a + b * t) * k
                });
                assert!(near.fold(f64::INFINITY, f64::min) > 3.9, "{paper}: {:?}", i.kind);
                seen += 1;
            }
            assert_eq!(seen, 3, "{paper}");
            ai.ok("back_to_model", json!({}));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Many different parts: every balloon is on the sheet and off the other
    /// views, no two leaders cross; where there is no room there are none,
    /// and the answer says so (issue 98).
    #[test]
    fn many_balloons_are_clear_or_left_out() {
        let dir = std::env::temp_dir().join(format!("mendy-many-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ai = Ai::new();
        let files: Vec<String> = (0..60).map(|n| dir.join(format!("P{n}.mcpart")).to_string_lossy().into_owned()).collect();
        for (n, f) in files.iter().enumerate() {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("box", json!({ "corner": [0, 0, 0], "size": [20 + n % 7, 10 + n % 5 * 4, 20] }));
            ai.ok("save_document", json!({ "path": f }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        for (n, f) in files.iter().enumerate() {
            ai.ok("insert_component", json!({ "path": f, "position": [(n % 10) * 50, 0, (n / 10) * 50] }));
        }
        for (paper, balloons) in [("A1", true), ("A2", true), ("A4", true), ("A1", false)] {
            let r = ai.ok("make_drawing", json!({ "paper": paper, "bill_of_materials": true, "balloons": balloons }));
            assert_eq!(r["bill_of_materials"].as_array().unwrap().len(), 60);
            let sheet = ai.0.drawing.as_ref().unwrap().d.sheet();
            let size = sheet.paper.size();
            let mut leaders = vec![];
            for i in &sheet.items {
                let (mendy_document::drawing::Kind::Balloon { to: mendy_document::drawing::Anchor::Free(q), .. }, Some(w)) = (&i.kind, i.view.and_then(|v| sheet.view(v))) else { continue };
                let k = sheet.scale_of(w);
                let (p, q) = (w.to_sheet(i.pos, k), w.to_sheet(*q, k));
                assert!(p.x > 14.0 && p.y > 14.0 && p.x < size.x - 14.0 && p.y < size.y - 14.0, "{paper}: {p}");
                leaders.push((p, q));
            }
            eprintln!("{paper} {balloons}: {} balloons, {}", leaders.len(), r["balloons"]);
            assert!(leaders.len() == 60 && balloons && r["balloons"].is_null() || leaders.is_empty() && (!balloons || r["balloons"].as_str().is_some_and(|t| t.contains("60"))) || leaders.is_empty() && r["balloons"].is_string(), "{paper}: {}", leaders.len());
            if paper == "A1" && balloons {
                assert_eq!(leaders.len(), 60);
            }
            let side = |a: mendy_document::DVec2, b: mendy_document::DVec2, c: mendy_document::DVec2| (b - a).perp_dot(c - a);
            for (n, a) in leaders.iter().enumerate() {
                for b in &leaders[..n] {
                    assert!(a.0.distance(b.0) > 8.0, "{paper}: {} {}", a.0, b.0);
                    assert!(!(side(a.0, a.1, b.0) * side(a.0, a.1, b.1) < 0.0 && side(b.0, b.1, a.0) * side(b.0, b.1, a.1) < 0.0), "{paper}: leaders cross: {a:?} {b:?}");
                }
            }
            ai.ok("back_to_model", json!({}));
            ai.0.drawing = None;
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A feature pointed at or selected in the tree lights the faces it made
    /// (issue 101).
    #[test]
    fn a_feature_lights_its_faces() {
        use crate::state::Sel;
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [60, 10, 40] }));
        let first = ai.0.doc.features.last().unwrap().id;
        ai.ok("box", json!({ "corner": [20, 10, 10], "size": [10, 15, 10] }));
        let second = ai.0.doc.features.last().unwrap().id;
        assert_eq!(ai.0.out.faces.len(), 11);
        let lit = |ai: &mut Ai| {
            crate::select::light_features(&mut ai.0, &ai.1);
            ai.0.feature_faces.clone()
        };
        ai.0.selection.clear();
        ai.0.hover = Some(Sel::Feature(first));
        let all = lit(&mut ai);
        assert!(all.len() == 6 && all.iter().all(|f| f.1), "{all:?}");
        ai.0.selection = vec![Sel::Feature(second)];
        let both = lit(&mut ai);
        assert_eq!((both.iter().filter(|f| f.1).count(), both.iter().filter(|f| !f.1).count()), (6, 5));
        ai.0.hover = None;
        assert_eq!(lit(&mut ai).len(), 5);
        ai.0.selection.clear();
        assert!(lit(&mut ai).is_empty());
    }

    /// What the balloons of the sheet say, sorted.
    fn balloons(cad: &Cad) -> Vec<String> {
        use crate::drawing::layout::{lay_out, Owner, Source};
        let dwg = cad.drawing.as_ref().unwrap();
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        let laid = lay_out(&src);
        let of = |id: u32| laid.prims.iter().find_map(|p| match p {
            (o, mendy_document::plot::Prim::Text { text, .. }) if *o == Owner::Item(id) => Some(text.clone()),
            _ => None,
        });
        let mut all: Vec<String> = dwg.d.sheet().items.iter().filter(|i| matches!(i.kind, mendy_document::drawing::Kind::Balloon { .. })).filter_map(|i| of(i.id)).collect();
        all.sort();
        all
    }

    /// Issue #68: a component deleted takes its balloon away, and those of
    /// the parts after it say their new numbers.
    #[test]
    fn balloons_follow_their_parts() {
        let dir = std::env::temp_dir().join(format!("mendy-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        for (n, size) in [("A", 20), ("B", 30), ("C", 40)] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("box", json!({ "corner": [0, 0, 0], "size": [size, 20, 20] }));
            ai.ok("save_document", json!({ "path": file(&format!("{n}.mcpart")) }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        for (i, n) in ["A", "B", "C", "A"].iter().enumerate() {
            ai.ok("insert_component", json!({ "path": file(&format!("{n}.mcpart")), "position": [i * 80, 0, 0] }));
        }
        ai.ok("make_drawing", json!({ "bill_of_materials": true }));
        assert_eq!(balloons(&ai.0), ["1", "2", "3"]);
        let count = |ai: &Ai| ai.0.drawing.as_ref().unwrap().d.sheet().items.iter().filter(|i| matches!(i.kind, mendy_document::drawing::Kind::Balloon { .. })).count();
        let delete = |ai: &mut Ai, n: &str| {
            ai.ok("back_to_model", json!({}));
            ai.ok("delete_component", json!({ "name": n }));
            ai.ok("make_drawing", json!({}));
        };
        // The part itself is still there: the balloon goes to the other one.
        delete(&mut ai, "A<1>");
        assert_eq!(balloons(&ai.0).len(), 3);
        delete(&mut ai, "B<1>");
        assert_eq!(balloons(&ai.0), ["1", "2"]);
        // Saved and read, they still do.
        let d = &ai.0.drawing.as_ref().unwrap().d;
        let back: mendy_document::drawing::Drawing = serde_json::from_value(serde_json::to_value(d).unwrap()).unwrap();
        assert_eq!(back.sheets, d.sheets);
        // Asked for again: one each, and the ones without a part are gone.
        ai.ok("make_drawing", json!({ "bill_of_materials": true }));
        assert_eq!((balloons(&ai.0), count(&ai)), (vec!["1".to_string(), "2".to_string()], 2));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Issue #64: a logo on the title block, on the paper, in the PDF, in a
    /// saved sheet format and on the sheets that take that.
    #[test]
    fn a_logo_on_the_title_block() {
        use mendy_document::drawing::{format_to_json, Kind};
        let dir = std::env::temp_dir().join(format!("mendy-logo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let logos = |cad: &Cad| -> Vec<(u32, bevy::math::DVec2, bevy::math::DVec2)> {
            let s = cad.drawing.as_ref().unwrap().d.sheet();
            s.format.iter().flatten().filter_map(|i| if let Kind::Picture { image, size } = i.kind { Some((image, i.pos, size)) } else { None }).collect()
        };
        let mut ai = Ai::new();
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [40, 30, 10] }));
        ai.ok("make_drawing", json!({ "paper": "A4" }));
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 50"><rect width="50" height="50" fill="#c00"/><circle cx="100" cy="25" r="20" fill="#00f" fill-opacity="0.5"/></svg>"##;
        let dwg = ai.0.drawing.as_mut().unwrap();
        crate::drawing::pictures::add(dwg, "logo.svg", svg).unwrap();
        assert!(crate::drawing::pictures::add(dwg, "bad.png", b"not a picture").is_err());
        assert!(dwg.format);
        let step = dwg.undo.len();
        dwg.format = false;
        let was = logos(&ai.0);
        assert_eq!(was.len(), 1);
        assert!((was[0].2.x / was[0].2.y - 4.0).abs() < 1e-6 && step > 0, "{was:?}");
        let paper = ai.0.drawing.as_ref().unwrap().d.sheet().paper.size();
        assert!(was[0].1.min_element() > 0.0 && was[0].1.x + was[0].2.x < paper.x && was[0].1.y + was[0].2.y < paper.y);
        ai.ok("export", json!({ "path": file("Sheet.pdf") }));
        let pdf = std::fs::read(dir.join("Sheet.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.windows(9).any(|w| w == b"ExtGState"));
        // On larger paper it stays at the title block's corner (whose border is
        // 5 mm further in there).
        ai.ok("drawing_sheet", json!({ "paper": "A2" }));
        let large = ai.0.drawing.as_ref().unwrap().d.sheet().paper.size();
        let there = logos(&ai.0);
        assert!((there[0].1 - was[0].1 - bevy::math::DVec2::new(large.x - paper.x - 5.0, 5.0)).length() < 1e-6, "{was:?} {there:?}");
        // A new sheet has it too.
        ai.ok("drawing_sheet", json!({ "new": true, "name": "Two" }));
        assert_eq!(logos(&ai.0), there);
        // Kept in a file, and put on the drawing of another part.
        std::fs::write(dir.join("ours.mcfmt"), format_to_json(&ai.0.drawing.as_ref().unwrap().d)).unwrap();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [20, 30, 10] }));
        ai.ok("make_drawing", json!({ "paper": "A4" }));
        assert!(logos(&ai.0).is_empty());
        assert!(ai.fails("drawing_sheet", json!({ "format": file("Sheet.pdf") })).contains("sheet format"));
        ai.ok("drawing_sheet", json!({ "format": file("ours.mcfmt") }));
        let now = logos(&ai.0);
        assert!(now.len() == 1 && (now[0].1 - was[0].1).length() < 1e-6 && now[0].2 == was[0].2, "{was:?} {now:?}");
        let d = &ai.0.drawing.as_ref().unwrap().d;
        assert_eq!((d.pictures.len(), d.pictures[0].id, d.sheet().paper), (1, now[0].0, mendy_document::drawing::Paper::A4));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn configurations_and_bill_of_materials() {
        let dir = std::env::temp_dir().join(format!("mendy-configs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [-20, -10, 0], "size": [40, 20, 10], "name": "Block" }));
        ai.ok("cylinder", json!({ "base": [10, 0, 0], "axis": "z", "diameter": 6, "height": 10, "cut": true, "name": "Hole" }));
        let short = 8000.0 - std::f64::consts::PI * 9.0 * 10.0;
        assert!((ai.volume() - short).abs() < 1.0);
        let dims = ai.ok("list_dimensions", json!({}));
        let depth = dims["dimensions"].as_array().unwrap().iter().find(|d| d["name"].as_str().unwrap().ends_with("@Block") && d["value"] == 10.0).unwrap()["name"].as_str().unwrap().to_string();
        ai.ok("set_configurations", json!({ "add": ["Long"], "values": { "Long": { depth.clone(): "3 * 10", "$STATE@Hole": "S" } }, "configuration_properties": { "Long": { "part_number": "BLK-30", "description": "Long block" } }, "properties": { "Description": "Spacer block", "Vendor": "Mendy" } }));
        // Adding one shows it.
        assert!((ai.volume() - 24000.0).abs() < 1.0, "{}", ai.volume());
        ai.ok("set_configurations", json!({ "show": "Default" }));
        assert!((ai.volume() - short).abs() < 1.0);
        let l = ai.ok("list_configurations", json!({}));
        assert_eq!((l["shown"].as_str(), l["configurations"].as_array().unwrap().len(), l["columns"].as_array().unwrap().len()), (Some("Default"), 2, 2));
        assert_eq!(l["configurations"][1]["values"][&depth], "3 * 10");
        assert!(ai.fails("set_configurations", json!({ "delete": ["Default"] })).contains("active"));
        assert!(ai.fails("set_configurations", json!({ "configure": ["D9@Nothing"] })).contains("no dimension"));
        // A change of what is not configured is in every configuration.
        ai.ok("set_configurations", json!({ "show": "Long" }));
        ai.ok("save_document", json!({ "path": file("Block.mcpart") }));
        let saved = mendy_document::Document::from_json(&std::fs::read_to_string(dir.join("Block.mcpart")).unwrap()).unwrap();
        assert_eq!((saved.config_name(), saved.configs.list.len(), saved.props.len()), ("Long", 2, 2));
        // An assembly with one of each.
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Block.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Block.mcpart"), "position": [0, 60, 0] }));
        ai.ok("insert_component", json!({ "path": file("Block.mcpart"), "position": [0, -60, 0] }));
        assert!((ai.volume() - 3.0 * 24000.0).abs() < 3.0, "{}", ai.volume());
        ai.ok("move_component", json!({ "component": "Block<1>", "configuration": "Default" }));
        assert!((ai.volume() - 2.0 * 24000.0 - short).abs() < 3.0, "{}", ai.volume());
        assert!(ai.fails("move_component", json!({ "component": "Block<2>", "configuration": "Huge" })).contains("Long"));
        ai.ok("save_document", json!({ "path": file("Pair.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Pair.mcasm"), "discard_changes": true }));
        assert!((ai.volume() - 2.0 * 24000.0 - short).abs() < 3.0, "{}", ai.volume());
        // The Bill of Materials: a row for each configuration.
        let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
        let rows = d["bill_of_materials"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{d}");
        let find = |n: &str| rows.iter().find(|r| r["part_number"] == n).unwrap_or_else(|| panic!("{n}: {d}")).clone();
        let (a, b) = (find("Block"), find("BLK-30"));
        assert_eq!((a["description"].as_str(), a["quantity"].as_str()), (Some("Spacer block"), Some("1")));
        assert_eq!((b["description"].as_str(), b["quantity"].as_str()), (Some("Long block"), Some("2")));
        let sheet = &ai.0.drawing.as_ref().unwrap().d.sheets[0];
        assert!(sheet.items.iter().any(|i| i.kind == mendy_document::drawing::Kind::BodyTable));
        assert_eq!(sheet.items.iter().filter(|i| matches!(i.kind, mendy_document::drawing::Kind::Balloon { .. })).count(), 2);
    }

    /// Issue #12: holes 30 mm apart on one plate, 30.4 on the other. The
    /// second concentric mate cannot hold until it is misaligned; then the
    /// difference is split, or goes to the one asked.
    #[test]
    fn misaligned_concentric_mates() {
        // MENDY_KEEP_MISALIGNED=<folder>: the parts and the assembly stay there.
        let keep = std::env::var("MENDY_KEEP_MISALIGNED").ok();
        let dir = keep.as_ref().map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("mendy-misaligned-{}", std::process::id())));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        for (name, apart) in [("A", 30.0), ("B", 30.4)] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("box", json!({ "corner": [-10, -10, 0], "size": [50, 20, 5] }));
            for x in [0.0, apart] {
                ai.ok("cylinder", json!({ "base": [x, 0, 0], "axis": "z", "diameter": 6, "height": 5, "cut": true }));
            }
            ai.ok("save_document", json!({ "path": file(&format!("{name}.mcpart")) }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("A.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("B.mcpart"), "position": [0, 0, 20] }));
        let wall = |x: f64, z: f64| json!({ "face": [x + 3.0, 0, z + 2.5] });
        ai.ok("add_mate", json!({ "kind": "concentric", "a": wall(0.0, 0.0), "b": wall(0.0, 20.0) }));
        let second = json!({ "kind": "concentric", "a": wall(30.0, 0.0), "b": wall(30.4, 20.0) });
        ai.fails("add_mate", second.clone());
        let b_x = |ai: &mut Ai| {
            let s = ai.ok("get_state", json!({}));
            s["components"].as_array().unwrap().iter().find(|c| c["name"] == "B<1>").unwrap()["position"][0].as_f64().unwrap()
        };
        let mut misaligned = second.clone();
        misaligned["misaligned"] = json!({ "linked": "Concentric1" });
        ai.ok("add_mate", misaligned);
        assert!((b_x(&mut ai) + 0.2).abs() < 1e-4, "{}", b_x(&mut ai));
        // Saved and read again, it holds the same.
        ai.ok("save_document", json!({ "path": file("Asm.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Asm.mcasm"), "discard_changes": true }));
        assert!(ai.0.asm.as_ref().unwrap().a.mates.iter().any(|m| m.misaligned.is_some()));
        assert!((b_x(&mut ai) + 0.2).abs() < 1e-4);
        // This mate exact: the first one takes all of it.
        ai.ok("delete_mate", json!({ "name": "Concentric2" }));
        let mut exact = second.clone();
        exact["misaligned"] = json!({ "split": "this" });
        ai.ok("add_mate", exact);
        assert!((b_x(&mut ai) + 0.4).abs() < 1e-4, "{}", b_x(&mut ai));
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn cam_mate_by_its_side_face() {
        let dir = std::env::temp_dir().join(format!("mendy-cam-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        // A cam: an egg of splines, its nose up, 19 from the axis.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        let pts: Vec<[f64; 2]> = (0..24).map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 24.0;
            let r = 13.0 + 6.0 * (a - std::f64::consts::FRAC_PI_2).cos().max(0.0).powi(2);
            [r * a.cos(), r * a.sin()]
        }).collect();
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "spline", "points": pts, "closed": true }], "name": "Lobe" }));
        ai.ok("extrude", json!({ "sketch": "Lobe", "depth": 10, "name": "Cam" }));
        ai.ok("save_document", json!({ "path": file("Cam.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [-5, 0, 0], "size": [10, 10, 10] }));
        ai.ok("save_document", json!({ "path": file("Tappet.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Cam.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Tappet.mcpart"), "position": [0, 40, 0] }));
        // The tappet slides up and down only.
        for p in ["front", "right"] {
            ai.ok("add_mate", json!({ "kind": "coincident", "a": { "component": "Tappet<1>", "plane": p }, "b": { "plane": p } }));
        }
        let faces = ai.ok("list_faces", json!({}));
        let all = faces["faces"].as_array().unwrap();
        let side = all.iter().find(|f| f["component"] == "Cam<1>" && f["kind"] != "plane").unwrap();
        let foot = all.iter().find(|f| f["component"] == "Tappet<1>" && f["kind"] == "plane" && f["normal"][1].as_f64().unwrap() < -0.5).unwrap();
        let r = ai.ok("add_mate", json!({ "kind": "cam", "a": { "face": side["index"] }, "b": { "face": foot["index"] } }));
        assert!(r["created"].as_str().unwrap().starts_with("Cam"), "{r}");
        // The tappet came down onto the nose.
        let s = ai.ok("get_state", json!({}));
        let y = s["components"].as_array().unwrap().iter().find(|c| c["name"] == "Tappet<1>").unwrap()["position"][1].as_f64().unwrap();
        assert!((y - 19.0).abs() < 0.2, "{y}");
        // A mate picked or pointed at in the tree lights what it holds (#10).
        use crate::state::Sel;
        use mendy_document::StdPlane;
        let asm = ai.0.asm.as_ref().unwrap();
        let cam = asm.a.mates.iter().find(|m| m.kind == mendy_document::assembly::MateKind::Cam).unwrap().id;
        let face = |v: &Value| Sel::Face(v["index"].as_u64().unwrap() as usize);
        let lit = asm.mates_lit(&[Sel::Mate(cam)], None);
        assert_eq!(lit, vec![(face(side), false), (face(foot), false)]);
        let plane = asm.a.mates[0].id;
        let tappet = asm.a.comps.iter().find(|c| asm.a.comp_name(c.id) == "Tappet<1>").unwrap().id;
        // View Mates lists the mates of one component (#23).
        let of: Vec<u32> = asm.mates_of(tappet).iter().map(|m| m.id).collect();
        assert!(of.contains(&cam) && of.contains(&plane) && of.len() < asm.a.mates.len() + 1, "{of:?}");
        assert!(asm.mates_of(9999).is_empty());
        let hot = asm.mates_lit(&[], Some(Sel::Mate(plane)));
        assert_eq!(hot, vec![(Sel::CompPlane(tappet, StdPlane::Front), true), (Sel::Plane(StdPlane::Front), true)]);
    }

    #[test]
    fn motion_study_of_an_assembly_opened_again() {
        let dir = std::env::temp_dir().join(format!("mendy-study-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "axis": "z", "diameter": 20, "height": 5 }));
        ai.ok("save_document", json!({ "path": file("Disc.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Disc.mcpart"), "fixed": false }));
        let faces = ai.ok("list_faces", json!({ "kind": "cylinder" }));
        let rim = faces["faces"][0]["index"].clone();
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": rim }, "value": 60 }));
        ai.ok("run_motion", json!({ "duration": 1 }));
        ai.ok("save_document", json!({ "path": file("Spin.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Spin.mcasm"), "discard_changes": true }));
        // Its study is there to run, and a motor goes into it rather than a new one.
        let r = ai.ok("run_motion", json!({ "times": [0.5] }));
        assert!(r["stopped"].is_null(), "{r}");
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": rim }, "value": 30 }));
        assert_eq!(ai.0.asm.as_ref().unwrap().a.studies.len(), 1);
    }

    #[test]
    fn material_keeps_the_appearance_chosen() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [10, 10, 10] }));
        ai.ok("set_appearance", json!({ "appearance": "matte rubber" }));
        let black = ai.0.doc.color;
        ai.ok("set_appearance", json!({ "material": "Nylon" }));
        assert_eq!(ai.0.doc.material.as_deref(), Some("Nylon"));
        assert_eq!(ai.0.doc.color, black, "the rubber look stays");
        // Without an appearance the material gives the color.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [10, 10, 10] }));
        ai.ok("set_appearance", json!({ "material": "Copper" }));
        assert_ne!(ai.0.doc.color, black);
    }

    #[test]
    fn faces_of_big_parts_are_found_by_radius_and_place() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        // A ring of 100 teeth: more faces than one answer lists.
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "axis": "z", "diameter": 100, "height": 10 }));
        ai.ok("box", json!({ "corner": [49, -1, 0], "size": [6, 2, 10], "name": "Tooth" }));
        ai.ok("circular_pattern", json!({ "features": ["Tooth"], "axis": "z", "count": 100 }));
        // Two pins on one axis, far apart: the second comes after the first 400.
        ai.ok("cylinder", json!({ "base": [0, 30, 10], "axis": "z", "diameter": 12, "height": 20 }));
        ai.ok("cylinder", json!({ "base": [0, 30, 40], "axis": "z", "diameter": 8, "height": 20 }));
        ai.ok("cylinder", json!({ "base": [0, 30, 60], "axis": "z", "diameter": 12, "height": 20 }));
        let all = ai.ok("list_faces", json!({}));
        assert!(all["count"].as_u64().unwrap() > 400, "{}", all["count"]);
        assert!(all["note"].as_str().unwrap().contains("radius"));
        let pins = ai.ok("list_faces", json!({ "radius": 6 }));
        let z: Vec<f64> = pins["faces"].as_array().unwrap().iter().map(|f| f["center"][2].as_f64().unwrap()).collect();
        assert_eq!(z.len(), 2, "{pins}");
        assert!(z.iter().any(|z| (z - 70.0).abs() < 0.1), "{z:?}");
        let near = ai.ok("list_faces", json!({ "radius": 6, "near": [0, 30, 75] }));
        assert!((near["faces"][0]["center"][2].as_f64().unwrap() - 70.0).abs() < 0.1, "{near}");
    }

    #[test]
    fn an_stl_is_converted_to_round_faces() {
        let dir = std::env::temp_dir().join(format!("mendy-mesh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stl = dir.join("Block.stl").to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [40, 30, 10] }));
        ai.ok("cylinder", json!({ "base": [20, 15, 10], "axis": "z", "diameter": 12, "height": 20 }));
        let solid = ai.ok("mass_properties", json!({}))["volume_mm3"].as_f64().unwrap();
        ai.ok("export", json!({ "path": stl, "overwrite": true }));
        ai.ok("open_document", json!({ "path": stl, "discard_changes": true }));
        // As triangles: no round face.
        assert!(ai.ok("list_faces", json!({ "radius": 6 }))["faces"].as_array().unwrap().is_empty());
        ai.fails("convert_mesh", json!({ "tolerance": -1 }));
        let told = ai.ok("convert_mesh", json!({ "tolerance": 0.05 }));
        assert!(told["converted"].as_str().unwrap_or_default().contains("1 of 1"), "{told}");
        let round = ai.ok("list_faces", json!({ "radius": 6 }));
        assert_eq!(round["faces"].as_array().unwrap().len(), 1, "{round}");
        let all = ai.ok("list_faces", json!({}));
        assert!(all["count"].as_u64().unwrap() <= 12, "{all}");
        let v = ai.ok("mass_properties", json!({}))["volume_mm3"].as_f64().unwrap();
        assert!((v - solid).abs() < 0.005 * solid, "{v} vs {solid}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A red base of 40 x 20 x 3 with two round "letters" 2 high on it, bodies of their own.
    fn base_and_letters(ai: &mut Ai) {
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polyline", "points": [[0, 0], [40, 0], [40, 20], [0, 20]], "closed": true }], "name": "Base Sketch" }));
        ai.ok("extrude", json!({ "sketch": "Base Sketch", "depth": 3, "name": "Base" }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "circle", "center": [10, 10], "diameter": 8 }, { "type": "circle", "center": [30, 10], "diameter": 8 }], "name": "Text Sketch" }));
        ai.ok("extrude", json!({ "sketch": "Text Sketch", "depth": 2, "start_offset": 3, "merge": false, "name": "Text" }));
        ai.ok("set_appearance", json!({ "color": [1, 0, 0], "body": 0 }));
    }

    /// The size and the number of points of a 3MF, read back.
    fn printed(ai: &Ai, sources: &[crate::print::Source]) -> (String, mendy_document::DVec3) {
        let (name, bytes) = crate::print::three_mf(&ai.0, &ai.1, sources).unwrap();
        let m = mendy_document::import::mesh::read("3mf", &bytes).unwrap();
        let (lo, hi) = m.points.iter().fold((mendy_document::DVec3::INFINITY, mendy_document::DVec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
        // In the middle of the bed, and on it.
        assert!(lo.z.abs() < 1e-4 && (lo.x + hi.x).abs() < 1e-4 && (lo.y + hi.y).abs() < 1e-4, "{lo} {hi}");
        (name, hi - lo)
    }

    /// A part of several bodies (a keychain: a base and its letters) is
    /// printed whole, or only the bodies asked for, as they are to each other.
    #[test]
    fn a_part_of_several_bodies_is_printed_whole_or_by_body() {
        use crate::print::{self, Source};
        let mut ai = Ai::new();
        base_and_letters(&mut ai);
        let near = |a: mendy_document::DVec3, b: [f64; 3]| (a - mendy_document::DVec3::from_array(b)).length() < 1e-3;
        // What is up in the model is up on the bed.
        let (name, size) = printed(&ai, &[Source::Part]);
        assert!(name == ai.0.doc.name && near(size, [40.0, 20.0, 5.0]), "{name} {size}");
        let (_, size) = printed(&ai, &[Source::Body(1), Source::Body(2)]);
        assert!(near(size, [28.0, 8.0, 2.0]), "{size}");
        let (name, size) = printed(&ai, &[Source::Body(1)]);
        assert!(name == ai.0.body_name(1) && near(size, [8.0, 8.0, 2.0]), "{name} {size}");
        // Asked for in a menu: the window opens; nothing said is the whole part.
        print::request(&mut ai.0, vec![]);
        let what = ai.0.print_req.take().unwrap();
        print::open(&mut ai.0, what);
        assert_eq!(ai.0.slicer.as_ref().unwrap().sources, [Source::Part]);
        // With nothing to print it does not.
        let mut empty = Ai::new();
        empty.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        print::open(&mut empty.0, vec![Source::Part]);
        assert!(empty.0.slicer.is_none());
        // Files that still have the plate of older versions open.
        let mut v: Value = serde_json::from_str(&ai.0.doc.to_json()).unwrap();
        v["plate"] = json!({ "printer": "X", "filament": "", "process": "", "items": [] });
        assert!(mendy_document::Document::from_json(&v.to_string()).unwrap() == ai.0.doc);
    }

    /// An assembly is printed whole, as it is assembled, without its screws;
    /// or the components asked for.
    #[test]
    fn an_assembly_is_printed_whole_without_its_hardware() {
        use crate::print::{Source, bodies_of};
        use crate::state::Sel;
        let dir = std::env::temp_dir().join(format!("mendy-asm-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ai = Ai::new();
        plates(&mut ai, &dir);
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [0, 8, 18] }));
        let comps: Vec<u32> = ai.0.asm.as_ref().unwrap().a.comps.iter().map(|c| c.id).collect();
        assert_eq!(comps.len(), 3, "two plates and a screw");
        // Faces of both plates picked in the model (Ctrl+click): both are printed.
        {
            let a = ai.0.asm.as_ref().unwrap();
            let face_of = |c: u32| ai.0.out.faces.iter().position(|f| a.bodies_of(c).contains(&f.solid)).unwrap();
            let picked = vec![Sel::Face(face_of(comps[0])), Sel::Face(face_of(comps[1]))];
            assert_eq!(a.print_picks(&picked, comps[1]), [comps[0], comps[1]]);
            assert_eq!(a.print_picks(&picked, comps[2]), [comps[2]], "the screw, not among them, alone");
        }
        assert_eq!(bodies_of(&ai.0, &[Source::Part]).len(), 2);
        let (_, size) = printed(&ai, &[Source::Part]);
        assert!((size - mendy_document::DVec3::new(60.0, 18.0, 40.0)).length() < 1e-3, "{size}");
        assert_eq!(bodies_of(&ai.0, &[Source::Component(comps[2]), Source::Component(comps[1])]).len(), 2);
        assert_eq!(bodies_of(&ai.0, &[Source::Component(comps[2])]).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparent_component_is_seen_and_clicked_through() {
        let dir = std::env::temp_dir().join(format!("mendy-see-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [-20, -20, -20], "size": [40, 40, 40] }));
        ai.ok("save_document", json!({ "path": file("Case.mcpart") }));
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [-5, -5, -5], "size": [10, 10, 10] }));
        ai.ok("save_document", json!({ "path": file("Core.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Case.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Core.mcpart"), "position": [0, 0, 0] }));
        assert!(!ai.0.see_through.contains(&true));
        // Change Transparency on the case: its body is seen through, the core is not.
        let case = ai.0.asm.as_ref().unwrap().a.comps[0].id;
        ai.0.asm.as_mut().unwrap().a.comp_mut(case).unwrap().transparent = true;
        ai.0.needs_rebuild = true;
        crate::commands::rebuild(&mut ai.0, &mut ai.1);
        let case_body = ai.0.out.labels.iter().position(|l| l.comp == case).unwrap();
        assert!(ai.0.body_see_through(case_body));
        assert_eq!(ai.0.see_through.iter().filter(|x| **x).count(), 1);
        // Saved with it, and off again.
        let json = ai.0.asm.as_ref().unwrap().a.to_json();
        assert!(json.contains("\"transparent\": true"));
        ai.0.asm.as_mut().unwrap().a.comp_mut(case).unwrap().transparent = false;
        ai.0.needs_rebuild = true;
        crate::commands::rebuild(&mut ai.0, &mut ai.1);
        assert!(!ai.0.see_through.contains(&true));
    }

    #[test]
    fn mechanical_mates() {
        let dir = std::env::temp_dir().join(format!("mendy-mates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        // A plate 60 × 20 × 5 with a hole 6 at x = 10, and a slot 6 wide from x = 30 to 50.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("box", json!({ "corner": [0, 0, 0], "size": [60, 20, 5] }));
        ai.ok("cylinder", json!({ "base": [10, 10, 0], "axis": "z", "diameter": 6, "height": 5, "cut": true }));
        ai.ok("box", json!({ "corner": [30, 7, 0], "size": [20, 6, 5], "cut": true }));
        ai.ok("save_document", json!({ "path": file("Plate.mcpart") }));
        // A pin 6 × 30.
        ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
        ai.ok("cylinder", json!({ "base": [0, 0, 0], "axis": "z", "diameter": 6, "height": 30 }));
        ai.ok("save_document", json!({ "path": file("Pin.mcpart") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Pin.mcpart"), "position": [12, 30, 4] }));
        ai.ok("insert_component", json!({ "path": file("Pin.mcpart"), "position": [45, -30, 4] }));
        ai.ok("insert_component", json!({ "path": file("Plate.mcpart"), "position": [0, 0, 40] }));
        let faces = ai.ok("list_faces", json!({}));
        let find = |comp: &str, want: &dyn Fn(&Value) -> bool| faces["faces"].as_array().unwrap().iter().find(|f| f["component"] == comp && want(f)).unwrap_or_else(|| panic!("{comp}")).clone();
        let round = |f: &Value| f["kind"] == "cylinder";
        let pin1 = find("Pin<1>", &round);
        let pin2 = find("Pin<2>", &round);
        let hole = find("Plate<1>", &|f: &Value| round(f) && (f["center"][0].as_f64().unwrap() - 10.0).abs() < 1.0);
        // Hinge: the pin in the hole, its end against the plate's top.
        let pin_end = find("Pin<1>", &|f: &Value| f["kind"] == "plane" && f["normal"][2].as_f64().unwrap() < -0.5);
        let top = find("Plate<1>", &|f: &Value| f["kind"] == "plane" && f["normal"][2].as_f64().unwrap() > 0.5 && f["area"].as_f64().unwrap() > 500.0);
        let r = ai.ok("add_mate", json!({ "kind": "hinge", "a": { "face": hole["index"] }, "b": { "face": pin1["index"] }, "c": { "face": top["index"] }, "d": { "face": pin_end["index"] } }));
        assert!(r["created"].as_str().unwrap().starts_with("Hinge"), "{r}");
        let s = ai.ok("get_state", json!({}));
        let p = &s["components"][1]["position"];
        assert!((p[0].as_f64().unwrap() - 10.0).abs() < 1e-3 && (p[1].as_f64().unwrap() - 10.0).abs() < 1e-3 && (p[2].as_f64().unwrap() - 5.0).abs() < 1e-3, "{p}");
        // Slot: the second pin between the slot's two sides.
        let side = |y: f64| find("Plate<1>", &|f: &Value| f["kind"] == "plane" && (f["center"][1].as_f64().unwrap() - y).abs() < 1e-3 && f["center"][0].as_f64().unwrap() > 29.0);
        let (s1, s2) = (side(7.0), side(13.0));
        ai.ok("add_mate", json!({ "kind": "slot", "a": { "face": s1["index"] }, "c": { "face": s2["index"] }, "b": { "face": pin2["index"] } }));
        let s = ai.ok("get_state", json!({}));
        let p = &s["components"][2]["position"];
        assert!((p[1].as_f64().unwrap() - 10.0).abs() < 1e-3, "{p}");
        // Screw and rack pinion are accepted between suitable faces.
        let hole2 = faces["faces"].as_array().unwrap().iter().find(|f| f["component"] == "Plate<2>" && round(f)).unwrap().clone();
        ai.ok("add_mate", json!({ "kind": "screw", "a": { "face": hole2["index"] }, "b": { "face": pin1["index"] }, "value": 1.5 }));
        let edge = ai.ok("list_edges", json!({ "component": "Plate<2>" }));
        let straight = edge["edges"].as_array().unwrap().iter().find(|e| e["kind"] == "line").unwrap().clone();
        ai.ok("add_mate", json!({ "kind": "rack and pinion", "a": { "edge": straight["index"] }, "b": { "face": pin2["index"] }, "value": 6 }));
        let s = ai.ok("get_state", json!({}));
        assert!(s["mates"].as_array().unwrap().iter().all(|m| m["error"].is_null()), "{}", s["mates"]);
        assert_eq!(s["mates"].as_array().unwrap().iter().map(|m| m["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["Hinge", "Slot", "Screw", "Rack Pinion"]);
    }

    #[test]
    fn flexible_subassemblies() {
        let dir = std::env::temp_dir().join(format!("mendy-flex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        // Two arms on one pin: a hinge.
        for n in ["A", "B"] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-5, -5], "width": 60, "height": 10 }, { "type": "circle", "center": [0, 0], "diameter": 4 }] }));
            ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 5 }));
            ai.ok("save_document", json!({ "path": file(&format!("{n}.mcpart")) }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("A.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("B.mcpart"), "position": [3, 2, 20] }));
        let face = |ai: &mut Ai, want: &dyn Fn(&Value) -> bool| ai.ok("list_faces", json!({}))["faces"].as_array().unwrap().iter().find(|f| want(f)).unwrap()["index"].clone();
        let hole = |c: &'static str| move |f: &Value| f["component"] == c && f["kind"] == "cylinder";
        let side = |c: &'static str, z: f64| move |f: &Value| f["component"] == c && f["normal"][2].as_f64().is_some_and(|n| (n - z).abs() < 1e-6);
        let (a, b) = (face(&mut ai, &hole("A<1>")), face(&mut ai, &hole("B<1>")));
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": a }, "b": { "face": b } }));
        let (a, b) = (face(&mut ai, &side("A<1>", 1.0)), face(&mut ai, &side("B<1>", -1.0)));
        ai.ok("add_mate", json!({ "kind": "coincident", "a": { "face": a }, "b": { "face": b } }));
        ai.ok("save_document", json!({ "path": file("Hinge.mcasm") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Hinge.mcasm") }));
        // The long side of the upper arm, in the order it has in the picture.
        let long = |ai: &mut Ai| {
            let f = ai.ok("list_faces", json!({}));
            f["faces"].as_array().unwrap().iter().filter(|f| f["area"].as_f64().unwrap() > 290.0 && f["area"].as_f64().unwrap() < 310.0).map(|f| (f["index"].clone(), f["center"][2].as_f64().unwrap(), f["normal"].clone())).filter(|f| f.1 > 5.0).next().unwrap()
        };
        let angle = |n: &Value| n[0].as_f64().unwrap().atan2(n[1].as_f64().unwrap()).to_degrees();
        let f = long(&mut ai);
        let mate = |ai: &mut Ai, f: &Value, v: f64| ai.0.in_assembly().then(|| json!({ "kind": "angle", "a": { "plane": "top" }, "b": { "face": f }, "value": v })).unwrap();
        let m = mate(&mut ai, &f.0, 40.0);
        ai.fails("add_mate", m.clone());
        let s = ai.ok("get_state", json!({}));
        let name = s["components"][0]["name"].clone();
        ai.ok("move_component", json!({ "component": name, "flexible": true }));
        ai.ok("add_mate", m);
        let g = long(&mut ai);
        let turned = angle(&g.2).abs() % 180.0;
        assert!((turned - 40.0).abs() < 0.1 || (turned - 140.0).abs() < 0.1, "{turned}");
        // Both arms still hang together, and the lower one stays.
        let h = ai.ok("list_faces", json!({}));
        let holes: Vec<&Value> = h["faces"].as_array().unwrap().iter().filter(|f| f["kind"] == "cylinder").collect();
        assert_eq!(holes.len(), 2);
        assert!((holes[0]["center"][0].as_f64().unwrap() - holes[1]["center"][0].as_f64().unwrap()).abs() < 1e-3);
        assert!(ai.ok("check_interference", json!({}))["overlaps"].as_array().unwrap().is_empty());
        // It is kept in the file, and the subassembly itself is as it was.
        ai.ok("save_document", json!({ "path": file("Outer.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Outer.mcasm"), "discard_changes": true }));
        assert!((angle(&long(&mut ai).2).abs() % 180.0 - turned).abs() < 0.1);
        let inner = mendy_document::assembly::Assembly::from_json(&std::fs::read_to_string(dir.join("Hinge.mcasm")).unwrap()).unwrap();
        assert!(inner.comps.iter().all(|c| !c.flexible && c.flex.is_empty()));
        // And one level deeper: a flexible one in a flexible one.
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Hinge.mcasm") }));
        let s = ai.ok("get_state", json!({}));
        ai.ok("move_component", json!({ "component": s["components"][0]["name"], "flexible": true }));
        ai.ok("save_document", json!({ "path": file("Middle.mcasm") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Middle.mcasm") }));
        let s = ai.ok("get_state", json!({}));
        let f = long(&mut ai);
        let m = mate(&mut ai, &f.0, 25.0);
        ai.fails("add_mate", m.clone());
        ai.ok("move_component", json!({ "component": s["components"][0]["name"], "flexible": true }));
        ai.ok("add_mate", m);
        let turned = angle(&long(&mut ai).2).abs() % 180.0;
        assert!((turned - 25.0).abs() < 0.1 || (turned - 155.0).abs() < 0.1, "{turned}");
        let h = ai.ok("list_faces", json!({}));
        let holes: Vec<&Value> = h["faces"].as_array().unwrap().iter().filter(|f| f["kind"] == "cylinder").collect();
        assert!((holes[0]["center"][0].as_f64().unwrap() - holes[1]["center"][0].as_f64().unwrap()).abs() < 1e-3);
        assert!(ai.ok("check_interference", json!({}))["overlaps"].as_array().unwrap().is_empty());
        ai.ok("save_document", json!({ "path": file("Deep.mcasm") }));
        ai.ok("open_document", json!({ "path": file("Deep.mcasm"), "discard_changes": true }));
        assert!((angle(&long(&mut ai).2).abs() % 180.0 - turned).abs() < 0.1);
        ai.ok("open_document", json!({ "path": file("Outer.mcasm"), "discard_changes": true }));
        // Rigid again: the mate cannot hold.
        ai.ok("move_component", json!({ "component": name, "flexible": false }));
        let z = ai.ok("get_state", json!({}));
        assert!(z["mates"].to_string().contains("cannot hold"), "{}", z["mates"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A motor on a part inside a flexible subassembly turns it.
    #[test]
    fn motor_inside_a_flexible_subassembly() {
        let dir = std::env::temp_dir().join(format!("mendy-flexmotor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        for n in ["A", "B"] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-5, -5], "width": 60, "height": 10 }, { "type": "circle", "center": [0, 0], "diameter": 4 }] }));
            ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 5 }));
            ai.ok("save_document", json!({ "path": file(&format!("{n}.mcpart")) }));
        }
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("A.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("B.mcpart"), "position": [0, 0, 5] }));
        let face = |ai: &mut Ai, want: &dyn Fn(&Value) -> bool| ai.ok("list_faces", json!({}))["faces"].as_array().unwrap().iter().find(|f| want(f)).unwrap()["index"].clone();
        let hole = |c: &'static str| move |f: &Value| f["component"] == c && f["kind"] == "cylinder";
        let side = |c: &'static str, z: f64| move |f: &Value| f["component"] == c && f["normal"][2].as_f64().is_some_and(|n| (n - z).abs() < 1e-6);
        let (a, b) = (face(&mut ai, &hole("A<1>")), face(&mut ai, &hole("B<1>")));
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": a }, "b": { "face": b } }));
        let (a, b) = (face(&mut ai, &side("A<1>", 1.0)), face(&mut ai, &side("B<1>", -1.0)));
        ai.ok("add_mate", json!({ "kind": "coincident", "a": { "face": a }, "b": { "face": b } }));
        ai.ok("save_document", json!({ "path": file("Hinge.mcasm") }));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Hinge.mcasm") }));
        let s = ai.ok("get_state", json!({}));
        ai.ok("move_component", json!({ "component": s["components"][0]["name"], "flexible": true }));
        // The upper arm's long side, before and after a quarter turn.
        // The far end of the upper arm, wherever it is.
        let tip = |ai: &mut Ai| -> [f64; 3] {
            let f = ai.ok("list_faces", json!({ "kind": "plane" }));
            let r = |c: &Value| c[0].as_f64().unwrap().hypot(c[1].as_f64().unwrap());
            let c = &f["faces"].as_array().unwrap().iter().filter(|f| f["center"][2].as_f64().unwrap() > 5.0 && f["area"].as_f64().unwrap() < 60.0).max_by(|a, b| r(&a["center"]).total_cmp(&r(&b["center"]))).unwrap()["center"];
            [0, 1, 2].map(|i| c[i].as_f64().unwrap())
        };
        let before = tip(&mut ai);
        let pin = face(&mut ai, &|f: &Value| f["kind"] == "cylinder" && f["center"][2].as_f64().unwrap() > 5.0);
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": pin }, "profile": "distance", "value": 90, "duration": 1 }));
        let m = ai.ok("run_motion", json!({ "duration": 1, "fps": 10, "show_at": 1 }));
        assert!(m["stopped"].is_null(), "{m}");
        let after = tip(&mut ai);
        let r = |p: [f64; 3]| (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!((r(before) - r(after)).abs() < 0.5 && (before[0] - after[0]).abs() > 30.0, "{before:?} {after:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_spring_is_compressed_as_a_motor_moves_its_end() {
        let dir = std::env::temp_dir().join(format!("mendy-spring-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let mut ai = Ai::new();
        for (name, size) in [("Base.mcpart", [60, 20, 10]), ("Slider.mcpart", [10, 20, 10])] {
            ai.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
            ai.ok("box", json!({ "corner": [0, -10, 0], "size": size }));
            ai.ok("save_document", json!({ "path": file(name), "overwrite": true }));
        }
        ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ai.ok("insert_component", json!({ "path": file("Base.mcpart") }));
        ai.ok("insert_component", json!({ "path": file("Slider.mcpart"), "position": [80, 0, 0] }));
        // Ends: the base's right side (x 60) and the slider's left side (x 80).
        ai.fails("add_spring", json!({ "a": { "face": [60, 0, 5] }, "b": { "face": [60, 0, 5] } }));
        let made = ai.ok("add_spring", json!({ "a": { "face": [60, 0, 5] }, "b": { "face": [80, 0, 5] }, "diameter": 12, "wire": 1.5, "stiffness": 2 }));
        assert_eq!(made["created"], "Spring1", "{made}");
        let l0 = made["springs"][0]["length"].as_f64().unwrap();
        assert!((l0 - 20.0).abs() < 1e-6 && made["springs"][0]["force_n"].as_f64().unwrap().abs() < 1e-6, "{made}");
        // Its picture: a coil between them.
        let mesh = ai.0.springs.clone().expect("a spring is drawn");
        let xs: Vec<f32> = mesh.positions.iter().map(|p| p[0]).collect();
        let (lo, hi) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
        assert!((lo - 60.0).abs() < 0.1 && (hi - 80.0).abs() < 0.1, "{lo} {hi}");
        // The motor pushes the slider 8 mm toward the base.
        ai.ok("add_motor", json!({ "kind": "linear", "on": { "face": [80, 0, 5] }, "profile": "distance", "value": 8, "duration": 1 }));
        let m = ai.ok("run_motion", json!({ "duration": 1, "fps": 10, "times": [0, 1], "show_at": 1 }));
        assert!(m["stopped"].is_null(), "{m}");
        let at = |i: usize| (m["at"][i]["springs"][0]["length"].as_f64().unwrap(), m["at"][i]["springs"][0]["force_n"].as_f64().unwrap());
        let ((a, fa), (b, fb)) = (at(0), at(1));
        assert!((a - 20.0).abs() < 1e-3 && fa.abs() < 1e-3, "{m}");
        assert!(((a - b).abs() - 8.0).abs() < 0.01, "{m}");
        assert!((fb - 2.0 * (20.0 - b)).abs() < 1e-6, "{m}");
        // Shown at 1 s: the coil is as long as the spring is then.
        let mesh = ai.0.springs.clone().unwrap();
        let hi = mesh.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!((hi as f64 - (60.0 + b)).abs() < 0.1, "{hi} {b}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sheet_metal() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        let s = ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "rectangle", "center": [0, 0], "width": 100, "height": 60 }] }));
        ai.ok("add_feature", json!({ "kind": { "Extra": { "SheetBase": { "sketch": s["id"], "thickness": 2, "radius": 2, "k": 0.5, "depth": 10, "mid_plane": false, "reverse": false } } } }));
        let e: Vec<_> = ai.0.out.edges.iter().map(|e| e.edge_ref()).filter(|e| e.mid.y > 1.9 && (e.mid.x.abs() - 50.0).abs() < 1e-6).collect();
        assert_eq!(e.len(), 2);
        ai.ok("add_feature", json!({ "kind": { "Extra": { "EdgeFlange": { "edges": e, "length": 25, "angle_deg": 90, "radius": null, "place": "MaterialInside", "start": 0, "end": 0, "reverse": false } } } }));
        let height = |ai: &Ai| ai.0.out.bbox.map(|(a, b)| b.y - a.y).unwrap();
        assert!((height(&ai) - 25.0).abs() < 0.01);
        for flat in [true, false, true] {
            crate::commands::toggle_flat(&mut ai.0);
            ai.ok("get_state", json!({}));
            assert!(ai.0.out.errors.is_empty(), "{:?}", ai.0.out.errors);
            assert_eq!(crate::commands::flat_pattern(&ai.0).is_some_and(|f| f.1), flat);
            assert!((height(&ai) - if flat { 2.0 } else { 25.0 }).abs() < 0.01, "{}", height(&ai));
        }
        crate::commands::toggle_flat(&mut ai.0);
        ai.ok("get_state", json!({}));
        let p = ai.1.flat_pattern().unwrap();
        let dxf = crate::commands::flat_dxf(&p);
        assert!(dxf.contains("CENTER") && dxf.contains("VISIBLE") && p.bends.len() == 2);
        // As wide as the sheet is when it is cut.
        let read = mendy_document::import::dxf::read(dxf.as_bytes());
        assert!(read.is_ok());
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

    // ---- skills ----

    /// The ```json blocks of a skill's file, with `<folder>` made `dir`.
    fn skill_blocks(skill: &str, file: &str, dir: &std::path::Path) -> Vec<Value> {
        let text = skills::file_of(skill, file).unwrap_or_else(|| panic!("{skill}/{file}"));
        let folder = dir.to_string_lossy().replace('\\', "/");
        text.split("```json").skip(1).map(|b| {
            let body = b.split("```").next().unwrap().replace("<folder>", &folder);
            serde_json::from_str(&body).unwrap_or_else(|e| panic!("{skill}/{file}: {e}\n{body}"))
        }).collect()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mendy-skill-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The plate of the modeling skill, built as it shows.
    fn skill_plate(ai: &mut Ai) {
        let dir = scratch("plate");
        ai.ok("new_document", json!({ "kind": "part" }));
        for b in skill_blocks("mendy-modeling", "reference.md", &dir) {
            ai.ok("batch", b);
        }
    }

    /// Each folder of the skills is built in, with its name and when to
    /// read it, and the README lists them all.
    #[test]
    fn skills_are_all_built_in_and_described() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
        let mut on_disk: Vec<String> = std::fs::read_dir(&root).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        on_disk.sort();
        let mut built: Vec<String> = skills::SKILLS.iter().map(|s| s.name.to_string()).collect();
        built.sort();
        assert_eq!(on_disk, built);
        let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
        for s in skills::SKILLS {
            let files: Vec<String> = std::fs::read_dir(root.join(s.name)).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert_eq!(files.len(), s.files.len(), "{}: {files:?}", s.name);
            assert_eq!(s.files[0].0, "SKILL.md");
            let head = s.files[0].1.split("\n---").next().unwrap();
            assert!(head.contains(&format!("name: {}", s.name)), "{}", s.name);
            let d = skills::description(s);
            assert!(d.starts_with("Use when") || d.starts_with("Use together"), "{}: {d}", s.name);
            assert!(readme.contains(&format!("`{}`", s.name)), "README: {}", s.name);
            assert!(skills::index().contains(s.name));
            // Written in our own words, about this program only.
            for f in s.files {
                for other in ["SolidWorks", "SOLIDWORKS", "SolidCraft"] {
                    assert!(!f.1.contains(other), "{}/{} names {other}", s.name, f.0);
                }
            }
        }
    }

    /// Every command the skills show exists.
    #[test]
    fn skills_name_only_real_commands() {
        let mut names = vec![];
        for s in skills::SKILLS {
            for (_, g) in s.files {
                for part in g.split("\"command\":\"").skip(1) {
                    names.push(part.split('"').next().unwrap().to_string());
                }
                for span in g.split('`').skip(1).step_by(2) {
                    if let Some((w, _)) = span.split_once(" {").filter(|(w, _)| w.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
                        names.push(w.to_string());
                    }
                }
            }
        }
        assert!(names.len() > 60, "{names:?}");
        // Keys of batch, not commands.
        names.retain(|n| n != "expect");
        for n in names {
            assert!(tools::exists(&n), "a skill names {n}, which is no command");
        }
    }

    #[test]
    fn skill_tool_lists_and_reads() {
        let mut ai = Ai::new();
        let text = |v: Value| v["content"][0]["text"].as_str().unwrap_or_default().to_string();
        let all = text(ai.raw("skill", json!({})));
        for s in skills::SKILLS {
            assert!(all.contains(s.name), "{all}");
        }
        let m = text(ai.raw("skill", json!({ "name": "modeling" })));
        assert!(m.contains("# Modeling a part") && m.contains("# Mendy CAD modeling: reference"), "both files");
        assert_eq!(text(ai.raw("guide", json!({}))), m);
        assert!(text(ai.raw("skill", json!({ "name": "mendy-modeling", "file": "reference.md" }))).starts_with("# Mendy CAD modeling"));
        assert!(text(ai.raw("skill", json!({ "name": "welding" }))).contains("mendy-assembly"));
        assert!(instructions().contains("mendy-sheetmetal"));
    }

    #[test]
    fn skill_editing_example() {
        let mut ai = Ai::new();
        skill_plate(&mut ai);
        for b in skill_blocks("mendy-editing", "SKILL.md", &scratch("editing")) {
            ai.ok("batch", b);
        }
        ai.ok("suppress_feature", json!({ "name": "Holes", "suppressed": false }));
        assert!((ai.volume() - 30951.79).abs() < 0.5, "{}", ai.volume());
    }

    #[test]
    fn skill_checking_example() {
        let mut ai = Ai::new();
        skill_plate(&mut ai);
        let b = skill_blocks("mendy-checking", "SKILL.md", &scratch("checking")).remove(0);
        let r = ai.ok("batch", b);
        let step = |i: usize| r["steps"][i]["result"].clone();
        assert_eq!(step(0)["a"]["diameter"], 3.4, "{r}");
        assert_eq!(step(1)["axis_distance"], 64.0, "{r}");
        assert_eq!(step(2)["normal_distance"], 6.0, "{r}");
        assert_eq!(step(3)["faces"].as_array().unwrap().len(), 4, "{r}");
        assert_eq!(step(4)["bounding_box"], json!([[-40.0, -25.0, 0.0], [40.0, 25.0, 6.0]]), "{r}");
        // Two points, and two faces at right angles.
        let p = ai.ok("measure", json!({ "a": { "point": [0, 0, 0] }, "b": { "point": [3, 4, 0] } }));
        assert_eq!((p["center_distance"].clone(), p["delta"].clone()), (json!(5.0), json!([3.0, 4.0, 0.0])), "{p}");
        let a = ai.ok("measure", json!({ "a": { "face": [0, 0, 6] }, "b": { "face": [0, -25, 3] } }));
        assert_eq!(a["angle_deg"], 90.0, "{a}");
        assert!(a["distance"].as_f64().unwrap() < 1e-6, "they touch: {a}");
    }

    #[test]
    fn skill_simulation_example() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        let r = ai.ok("batch", skill_blocks("mendy-simulation", "SKILL.md", &scratch("simulation")).remove(0));
        let done = |ai: &mut Ai, mut v: Value| {
            for _ in 0..60 {
                if v["running"].is_null() {
                    break;
                }
                v = ai.ok("simulation_results", json!({}));
            }
            v
        };
        let v = done(&mut ai, r["steps"][2]["result"].clone());
        assert_eq!((v["kind"].clone(), v["up_to_date"].clone()), (json!("Static"), json!(true)), "{v}");
        let top = v["highest_stress"][0]["von_mises_mpa"].as_f64().unwrap();
        assert!((27.0..45.0).contains(&top), "{v}");
        assert!(v["highest_stress"][0]["at"][0].as_f64().unwrap() < 12.0, "where it is held: {v}");
        // Half the load, the same study.
        let again = ai.ok("simulate", json!({ "study": "Static 1", "loads": [{ "type": "force", "value": 50, "direction": "-z", "faces": [[100, 0, 0]] }] }));
        let again = done(&mut ai, again);
        assert!((again["highest_stress"][0]["von_mises_mpa"].as_f64().unwrap() / top - 0.5).abs() < 0.01, "{again}");
        let f = ai.ok("simulate", json!({ "kind": "frequency", "fixtures": [{ "type": "fixed", "faces": [[0, 0, 0]] }], "modes": 2 }));
        let f = done(&mut ai, f);
        // 0.1615 h / L2 sqrt(E / rho)
        let first = f["frequencies_hz"][0].as_f64().unwrap();
        assert!((790.0..860.0).contains(&first), "{f}");
        assert!(ai.raw("simulate", json!({ "loads": [{ "type": "force", "value": 5 }] }))["isError"] == true);
    }

    #[test]
    fn skill_cam_example() {
        let dir = scratch("cam");
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        let r = ai.ok("batch", skill_blocks("mendy-cam", "SKILL.md", &dir).remove(0));
        let done = |ai: &mut Ai, mut v: Value| {
            for _ in 0..60 {
                if v["running"].is_null() {
                    break;
                }
                v = ai.ok("cam_results", json!({}));
            }
            v
        };
        let v = r["steps"].as_array().unwrap().last().unwrap()["result"].clone();
        let v = done(&mut ai, v);
        println!("{v:#}");
        assert_eq!((v["may_be_written"].clone(), v["toolpaths"].as_array().unwrap().len()), (json!(true), 4), "{v}");
        assert!(v["cut_into_the_part_mm"].as_f64().unwrap() < 0.03, "{v}");
        // Square corners: they stand as high as the pocket is deep.
        assert!((5.5..6.5).contains(&v["left_over_the_part_mm"].as_f64().unwrap()), "{v}");
        let file = dir.join("plate.nc");
        let p = ai.ok("cam_program", json!({ "save": file.to_string_lossy() }));
        let files = p["saved"].as_array().unwrap();
        // Grbl does not change tools: end mill, drill, end mill again.
        assert_eq!(files.len(), 3, "{p}");
        for f in files {
            let t = std::fs::read_to_string(f.as_str().unwrap()).unwrap();
            assert!(t.to_uppercase().contains("EXPERIMENTAL") && t.contains("G21") && t.contains("M30") || t.contains("M2"), "{t}");
        }
        // Changed by name; a mistake changes nothing.
        let half = ai.ok("cam", json!({ "operations": [{ "name": "Pocket1", "step_down": 1 }] }));
        let half = done(&mut ai, half);
        assert!(half["minutes"].as_f64() > v["minutes"].as_f64(), "{half}");
        for wrong in [json!({ "operations": [{ "name": "Pocket1", "stepdown": 1 }] }), json!({ "operations": [{ "type": "Polish" }] }), json!({ "operations": [{ "type": "Turn Rough" }] }), json!({ "operations": [{ "type": "V-Carve", "tool": 1 }] })] {
            assert!(ai.raw("cam", wrong.clone())["isError"] == true, "{wrong}");
        }
        let after = ai.ok("cam_results", json!({}));
        assert_eq!((&after["setups"], after["up_to_date"].clone()), (&half["setups"], json!(true)));
        // The other side is a setup of its own.
        // Nothing more stands on it, and it says so; a block of its own has more.
        let under = ai.ok("cam", json!({ "setup": { "up": "-y" }, "operations": [{ "type": "Face Mill" }] }));
        let under = done(&mut ai, under);
        assert!(under["left_out"][0]["why"].as_str().unwrap().contains("leaves nothing"), "{under}");
        assert!(ai.raw("cam", json!({ "setup": { "name": "Mill Setup 2", "stock": "after" } }))["isError"] == true);
        let under = ai.ok("cam", json!({ "setup": { "name": "Mill Setup 2", "stock": { "block": [2, 2, 2, 2, 0, 1] } } }));
        let under = done(&mut ai, under);
        assert_eq!((under["setups"].as_array().unwrap().len(), under["may_be_written"].clone()), (2, json!(true)), "{under}");
        assert!(ai.ok("cam_program", json!({ "setup": "Mill Setup 1" }))["programs"][0]["lines"].as_u64() > Some(20));
    }

    /// A shaft with a groove, turned from a bar and cut off.
    #[test]
    fn cam_on_a_lathe() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("batch", json!({ "commands": [
            { "command": "cylinder", "params": { "diameter": 30, "height": 20, "base": [0, 0, 0], "axis": "x" } },
            { "command": "cylinder", "params": { "diameter": 20, "height": 30, "base": [20, 0, 0], "axis": "x" } },
            { "command": "cylinder", "params": { "diameter": 8, "height": 25, "base": [25, 0, 0], "axis": "x", "cut": true } },
        ] }));
        let mut v = ai.ok("cam", json!({
            "machine": { "post": "Fanuc", "max_rpm": 3000 },
            "setup": { "type": "lathe", "up": "x", "face": [35, 10, 0] },
            "operations": [{ "type": "Turn Face" }, { "type": "Turn Rough" }, { "type": "Turn Finish" }, { "type": "Drill", "tool": { "kind": "Drill", "diameter": 8 } }, { "type": "Cut Off" }],
        }));
        for _ in 0..30 {
            if v["running"].is_null() { break; }
            v = ai.ok("cam_results", json!({}));
        }
        println!("{v:#}");
        assert_eq!((v["may_be_written"].clone(), v["toolpaths"].as_array().unwrap().len()), (json!(true), 5), "{v}");
        assert!(v["cut_into_the_part_mm"].as_f64().unwrap() < 0.03, "{v}");
        let p = ai.ok("cam_program", json!({}));
        println!("{p:#}");
        assert!(p.to_string().to_uppercase().contains("EXPERIMENTAL"));
    }

    /// The program of the open setup, all of it.
    fn written(ai: &mut Ai) -> String {
        let to = std::env::temp_dir().join(format!("mendy-cam-{}-{:?}.nc", std::process::id(), std::thread::current().id()));
        let v = ai.ok("cam_program", json!({ "save": to }));
        let files: Vec<String> = v["saved"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
        files.iter().map(|f| { let t = std::fs::read_to_string(f).unwrap(); std::fs::remove_file(f).unwrap(); t }).collect()
    }

    fn cut(ai: &mut Ai, a: Value) -> Value {
        let begin = std::time::Instant::now();
        let mut v = ai.ok("cam", a);
        for _ in 0..60 {
            if v["running"].is_null() { break; }
            v = ai.ok("cam_results", json!({}));
        }
        println!("cut in {:.1?}", begin.elapsed());
        v
    }

    /// A shaft in a rotary axis: a groove all round, a hole from its side, a
    /// line wrapped around it; one tool out of the library.
    #[test]
    fn cam_about_a_rotary_axis() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("batch", json!({ "commands": [
            { "command": "cylinder", "params": { "diameter": 40, "height": 25, "base": [0, 0, 0], "axis": "x" } },
            { "command": "cylinder", "params": { "diameter": 30, "height": 15, "base": [25, 0, 0], "axis": "x" } },
            { "command": "cylinder", "params": { "diameter": 40, "height": 40, "base": [40, 0, 0], "axis": "x" } },
            { "command": "cylinder", "params": { "diameter": 6, "height": 30, "base": [60, 0, 0], "axis": "y", "cut": true } },
        ] }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "line", "from": [5, -20], "to": [15, 20] }], "name": "Mark" }));
        let v = cut(&mut ai, json!({
            "machine": { "post": "LinuxCnc", "rotary": "A", "max_rpm": 12000 },
            "setup": { "type": "rotary", "up": "x" },
            "operations": [
                { "type": "Face Mill", "tool": { "kind": "EndMill", "diameter": 8 }, "step_down": 1 },
                { "type": "Pocket", "tool": { "kind": "EndMill", "diameter": 6 }, "faces": [[32, 15, 0]], "step_down": 2.5 },
                { "type": "Drill", "tool": { "library": "6 mm Drill" }, "faces": [[60, 10, 3]] },
                { "type": "Engrave", "tool": { "kind": "VBit", "diameter": 6 }, "sketches": ["Mark"], "depth": 0.3 },
            ],
        }));
        println!("{v:#}");
        assert_eq!((v["may_be_written"].clone(), v["toolpaths"].as_array().unwrap().len()), (json!(true), 4), "{v}");
        assert!(v["cut_into_the_part_mm"].as_f64().unwrap() < 0.4, "{v}");
        // The hole is drilled down to the axis.
        assert!(v["left_over_the_part_mm"].as_f64().unwrap() < 2.0, "{v}");
        // (For a look at it in the app.)
        if let Ok(d) = std::env::var("MENDY_KEEP") { ai.ok("save_document", json!({ "path": format!("{d}/ROTARY.mcpart"), "overwrite": true })); }
        let p = written(&mut ai);
        assert!(p.contains(" A") && p.contains("G93") && p.contains("G94"), "{}", &p[..3000]);
        // What is not for it, and a machine without the axis.
        assert!(ai.raw("cam", json!({ "operations": [{ "type": "Swarf Mill" }] }))["isError"] == true);
        assert!(ai.fails("cam", json!({ "operations": [{ "type": "Drill", "tool": { "library": "99 mm Drill" } }] })).contains("tool library"));
        cut(&mut ai, json!({ "machine": { "rotary": "None" } }));
        assert!(ai.fails("cam_program", json!({})).contains("rotary"));
        // The report draws it as it lies.
        let to = std::env::temp_dir().join(format!("mendy-cam-round-{}.pdf", std::process::id()));
        cut(&mut ai, json!({ "machine": { "rotary": "B" } }));
        ai.ok("cam_program", json!({ "report": to }));
        if std::env::var("MENDY_KEEP").is_err() { std::fs::remove_file(to).unwrap(); }
    }

    /// Leaning walls with the side of the tool, and a ball that leans along a
    /// round edge; a slot in loops, and its mirror image.
    #[test]
    fn cam_that_leans_and_loops() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("batch", json!({ "commands": [
            { "command": "box", "params": { "size": [100, 60, 10], "center": [0, 0, 5] } },
            { "command": "box", "params": { "size": [10, 30, 6], "center": [-35, 0, 7], "cut": true } },
            { "command": "box", "params": { "size": [10, 30, 6], "center": [35, 0, 7], "cut": true } },
        ] }));
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [
            { "type": "line", "from": [-20, -10], "to": [20, -10] }, { "type": "line", "from": [20, -10], "to": [16, -30] },
            { "type": "line", "from": [16, -30], "to": [-16, -30] }, { "type": "line", "from": [-16, -30], "to": [-20, -10] },
        ], "name": "Wedge" }));
        ai.ok("extrude", json!({ "sketch": "Wedge", "depth": 20, "depth2": 20 }));
        let v = cut(&mut ai, json!({
            "machine": { "post": "Fanuc", "rotary": "Ac", "tcp": true, "max_rpm": 12000 },
            "setup": { "type": "mill", "up": "z", "stock": { "block": [2, 2, 2, 2, 0, 1] }, "origin": { "x": 0, "y": 0 } },
            "operations": [
                { "type": "Area Clearance", "tool": { "kind": "EndMill", "diameter": 10, "length": 45, "flute": 30 }, "leave_floor": 0, "depth": 20.0 },
                { "type": "Swarf Mill", "tool": { "kind": "EndMill", "diameter": 10 }, "faces": [[18, 0, 20], [-18, 0, 20]] },
                { "type": "Slot Mill", "tool": { "kind": "EndMill", "diameter": 6 }, "faces": [[-35, 0, 4]], "pattern": "Adaptive", "step_down": 6, "again": true, "corner_feed": 60, "copies": { "Mirror": { "y": false, "at": 0, "alone": false } } },
            ],
        }));
        println!("{v:#}");
        assert_eq!((v["may_be_written"].clone(), v["toolpaths"].as_array().unwrap().len()), (json!(true), 3), "{v}");
        if let Ok(d) = std::env::var("MENDY_KEEP") { ai.ok("save_document", json!({ "path": format!("{d}/LEAN.mcpart"), "overwrite": true })); }
        let p = written(&mut ai);
        assert!(p.contains("G43.4") && p.contains(" C"), "{}", &p[..2000]);
        // Kept, and read again as they were.
        let c = ai.ok("cam", json!({ "generate": false }));
        assert_eq!(c["setups"][0]["operations"][2]["type"], json!("Slot Mill"), "{c}");
    }

    /// Each operation takes what those before it left, in the usual order; the
    /// tool stays out of a sketch, and does a hole at two places.
    #[test]
    fn cam_goes_on_with_what_is_left() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("batch", json!({ "commands": [
            { "command": "box", "params": { "size": [80, 50, 20], "center": [0, 0, 10] } },
            { "command": "box", "params": { "size": [40, 30, 8], "center": [-10, 0, 16], "cut": true } },
            { "command": "cylinder", "params": { "diameter": 12, "height": 20, "base": [30, -15, 0], "axis": "z", "cut": true } },
            { "command": "cylinder", "params": { "diameter": 12, "height": 20, "base": [30, 15, 0], "axis": "z", "cut": true } },
        ] }));
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-60, -40], "width": 40, "height": 80 }], "name": "Keep Out" }));
        let done = |ai: &mut Ai, a: Value| {
            let mut v = ai.ok("cam", a);
            for _ in 0..60 {
                if v["running"].is_null() { break; }
                v = ai.ok("cam_results", json!({}));
            }
            v
        };
        let v = done(&mut ai, json!({
            "machine": { "post": "Haas", "max_rpm": 12000 },
            "setup": { "type": "mill", "up": "z", "stock": { "block": [2, 2, 2, 2, 0, 1] } },
            "operations": [
                { "type": "Contour", "tool": { "kind": "EndMill", "diameter": 8 }, "name": "Outline", "wear": true, "spring": 1 },
                { "type": "Helical Bore", "tool": { "kind": "EndMill", "diameter": 8 }, "faces": [[36, -15, 10]], "copies": { "Linear": { "count": [1, 2], "step": [0, 30] } }, "name": "Holes" },
                { "type": "Pocket", "tool": { "kind": "EndMill", "diameter": 4 }, "name": "Corners" },
                { "type": "Area Clearance", "tool": { "kind": "EndMill", "diameter": 8 }, "depth": 8, "leave": 0, "leave_floor": 0, "name": "Rough" },
                { "type": "Pocket", "tool": { "kind": "EndMill", "diameter": 4 }, "name": "Once more" },
                { "type": "Face Mill", "tool": { "kind": "EndMill", "diameter": 8 }, "name": "Top" },
            ],
            "sort": true,
        }));
        println!("{v:#}");
        assert_eq!(v["may_be_written"], json!(true), "{v}");
        let names: Vec<&str> = v["toolpaths"].as_array().unwrap().iter().map(|t| t["operation"].as_str().unwrap()).collect();
        assert_eq!(names, ["Top", "Rough", "Corners", "Holes", "Outline"], "{v}");
        assert!(v.to_string().contains("leaves nothing for this one"), "{v}");
        let min = |v: &Value, n: &str| v["toolpaths"].as_array().unwrap().iter().find(|t| t["operation"] == n).unwrap()["minutes"].as_f64().unwrap();
        let some = min(&v, "Corners");
        let p = written(&mut ai);
        assert!(p.contains("G41 D") && p.contains("G40"), "{}", &p[..2000]);
        let all = done(&mut ai, json!({ "operations": [{ "name": "Corners", "again": true }] }));
        assert!(some < 0.6 * min(&all, "Corners"), "{some} of {}", min(&all, "Corners"));
        // Less of it, for it stays out of the sketch.
        let part = done(&mut ai, json!({ "operations": [{ "name": "Corners", "avoid": "Keep Out" }] }));
        assert!(min(&part, "Corners") < 0.8 * min(&all, "Corners"), "{part}");
        let r = ai.fails("cam", json!({ "operations": [{ "name": "Corners", "avoid": "Nothing" }] }));
        assert!(r.contains("no sketch"));
    }

    /// Two setups: the first in clamps, the second turned over in a vise, going
    /// on with what the first left.
    #[test]
    fn cam_in_a_vise_and_turned_over() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("batch", json!({ "commands": [
            { "command": "box", "params": { "size": [80, 20, 50], "center": [0, 10, 0] } },
            { "command": "box", "params": { "size": [50, 6, 25], "center": [0, 17, 0], "cut": true } },
            { "command": "box", "params": { "size": [30, 5, 20], "center": [0, 2.5, 0], "cut": true } },
        ] }));
        let wait = |ai: &mut Ai, mut v: Value| {
            for _ in 0..60 {
                if v["running"].is_null() { break; }
                v = ai.ok("cam_results", json!({}));
            }
            v
        };
        let mill = json!({ "kind": "EndMill", "diameter": 8, "length": 40 });
        let v = ai.ok("cam", json!({
            "setup": { "type": "mill", "up": "y", "stock": { "block": [3, 3, 3, 3, 2, 1] } },
            "fixtures": [{ "type": "Vise", "grip": 4 }],
            "operations": [{ "type": "Face Mill", "tool": mill }, { "type": "Area Clearance", "tool": mill, "pattern": "Adaptive", "leave": 0, "leave_floor": 0, "depth": 15 }],
        }));
        let v = wait(&mut ai, v);
        assert_eq!(v["may_be_written"], true, "{v:#}");
        // Turned over, held at its finished sides; the first is not made again.
        let v = ai.ok("cam", json!({
            "setup": { "opposite": "Mill Setup 1" },
            "fixtures": [{ "type": "Vise", "grip": 10 }, { "type": "Clamp" }, { "name": "Clamp1", "delete": true }],
            "operations": [{ "type": "Area Clearance", "tool": mill, "pattern": "Adaptive", "leave": 0, "leave_floor": 0, "depth": 5 }],
        }));
        let v = wait(&mut ai, v);
        println!("{v:#}");
        assert_eq!((v["setup"].clone(), v["may_be_written"].clone()), (json!("Mill Setup 2"), json!(true)), "{v:#}");
        assert_eq!(v["setups"][1]["fixtures"], json!(["Vise1"]));
        assert!(v["left_over_the_part_mm"].as_f64().unwrap() < 5.5 && v["cut_into_the_part_mm"].as_f64().unwrap() < 0.05, "{v:#}");
        let p = ai.ok("cam_program", json!({})).to_string();
        assert!(p.contains("VISE1 UP TO Z"), "{p}");
        // The job report: a sheet or more for each setup, with its pictures.
        let to = scratch("cam-report").join("job.pdf");
        let p = ai.ok("cam_program", json!({ "report": to.to_string_lossy() }));
        assert_eq!(p["report"], json!(to.to_string_lossy()));
        let b = std::fs::read(&to).unwrap();
        let count = |w: &[u8]| b.windows(w.len()).filter(|x| *x == w).count();
        assert!(count(b"/Type /Page ") >= 2 && count(b"/Subtype /Image") == 6, "{} {}", count(b"/Type /Page "), count(b"/Subtype /Image"));
        if let Ok(keep) = std::env::var("MENDY_CAM_REPORT") {
            std::fs::copy(&to, keep).unwrap();
        }
        // A strap in the middle of the pocket: gone around, and never touched.
        let v = ai.ok("cam", json!({ "setup": { "name": "Mill Setup 2" }, "fixtures": [{ "type": "Clamp", "at": [0, 0], "turned": 0 }] }));
        let v = wait(&mut ai, v);
        assert!(!v["problems"].to_string().contains("runs into"), "{v:#}");
        assert!(v["left_over_the_part_mm"].as_f64().unwrap() > 4.9, "{v:#}");
        assert!(ai.fails("cam", json!({ "fixtures": [{ "type": "Chuck" }] })).contains("does not go"));
    }

    /// Studies as a user makes them, with the usual mesh, against what the
    /// books say.
    #[test]
    fn simulation_against_the_books() {
        let steel = json!({ "command": "set_appearance", "params": { "material": "Plain Carbon Steel" } });
        let bx = |a: [f64; 3], b: [f64; 3], cut: bool| json!({ "command": "box", "params": { "corner": a, "size": b, "cut": cut } });
        let cy = |base: [f64; 3], axis: &str, d: f64, h: f64, cut: bool| json!({ "command": "cylinder", "params": { "base": base, "axis": axis, "diameter": d, "height": h, "cut": cut } });
        let run = |name: &str, parts: Vec<Value>, study: Value| -> Value {
            let mut ai = Ai::new();
            ai.ok("new_document", json!({ "kind": "part" }));
            ai.ok("batch", json!({ "commands": parts.into_iter().chain([steel.clone()]).collect::<Vec<_>>() }));
            let clock = std::time::Instant::now();
            let mut v = ai.ok("simulate", study);
            while !v["running"].is_null() {
                assert!(clock.elapsed().as_secs() < 300, "{name}: {v}");
                v = ai.ok("simulation_results", json!({}));
            }
            println!("== {name}, {:.1?}: {}\n   {} error {}", clock.elapsed(), v["result"], v["notes"][0], v["stress_error_percent"]);
            v
        };
        let far = |v: &Value| v["result"].as_array().unwrap().iter().filter_map(|r| r.as_str()?.strip_prefix("It moves ")?.split(' ').next()?.parse::<f64>().ok()).next().unwrap();
        // The highest of the places listed where `at` says.
        let high = |v: &Value, at: &dyn Fn(f64, f64, f64) -> bool| v["highest_stress"].as_array().unwrap().iter().filter(|h| at(h["at"][0].as_f64().unwrap(), h["at"][1].as_f64().unwrap(), h["at"][2].as_f64().unwrap())).map(|h| h["von_mises_mpa"].as_f64().unwrap()).fold(0.0, f64::max);
        let bad = std::cell::RefCell::new(vec![]);
        let near = |what: &str, is: f64, book: f64, by: f64| {
            let off = (is / book - 1.0) * 100.0;
            println!("   {what}: {is:.5} against {book:.5} ({off:+.1} %)");
            if off.abs() > by { bad.borrow_mut().push(format!("{what}: {is:.5} against {book:.5} ({off:+.1} %)")) }
        };
        let (e, nu, rho) = (210e3, 0.28, 7.8e-9);
        let g = e / 2.0 / (1.0 + nu);
        let fixed = |p: [f64; 3]| json!([{ "type": "fixed", "faces": [p] }]);
        let force = |n: f64, d: &str, p: [f64; 3]| json!([{ "type": "force", "value": n, "direction": d, "faces": [p] }]);

        let v = run("beam", vec![bx([0.0; 3], [100.0, 10.0, 10.0], false)], json!({ "kind": "static", "fixtures": fixed([0.0, 5.0, 5.0]), "loads": force(100.0, "-z", [100.0, 5.0, 5.0]) }));
        near("beam bends", far(&v), 1e8 / (3.0 * e * 1e4 / 12.0) + 1.2 * 1e4 / (g * 100.0), 2.0);
        let v = run("thin plate", vec![bx([0.0; 3], [100.0, 20.0, 1.0], false)], json!({ "kind": "static", "fixtures": fixed([0.0, 10.0, 0.5]), "loads": force(1.0, "-z", [100.0, 10.0, 0.5]) }));
        near("thin plate bends", far(&v), 1e6 / (3.0 * e * 20.0 / 12.0), 5.0);
        let v = run("square tube", vec![bx([0.0; 3], [300.0, 40.0, 40.0], false), bx([-1.0, 3.0, 3.0], [302.0, 34.0, 34.0], true)], json!({ "kind": "static", "fixtures": fixed([0.0, 1.0, 20.0]), "loads": force(1000.0, "-z", [300.0, 1.0, 20.0]) }));
        let i = (40f64.powi(4) - 34f64.powi(4)) / 12.0;
        near("square tube bends", far(&v), 2.7e10 / (3.0 * e * i) + 1000.0 * 300.0 / (g * 0.436 * 444.0), 4.0);
        // Three times at a hole (Heywood, for a plate so wide).
        let v = run("plate with a hole", vec![bx([0.0, -25.0, 0.0], [160.0, 50.0, 5.0], false), cy([80.0, 0.0, -1.0], "z", 10.0, 7.0, true)], json!({ "kind": "static", "fixtures": fixed([0.0, 0.0, 2.5]), "loads": force(2500.0, "x", [160.0, 0.0, 2.5]) }));
        near("beside the hole", high(&v, &|x, _, _| (x - 80.0).abs() < 8.0), 10.0 * (2.0 + 0.8f64.powi(3)) / 0.8, 4.0);
        // A round shaft with a shoulder, pulled (Peterson).
        let v = run("shoulder", vec![cy([0.0; 3], "x", 30.0, 50.0, false), cy([50.0, 0.0, 0.0], "x", 20.0, 60.0, false), json!({ "command": "fillet", "params": { "edges": [[50.0, 10.0, 0.0]], "radius": 4 } })], json!({ "kind": "static", "fixtures": fixed([0.0, 0.0, 0.0]), "loads": force(31416.0, "x", [110.0, 0.0, 0.0]) }));
        near("shoulder", high(&v, &|x, _, _| (45.0..65.0).contains(&x)), 155.5, 4.0);
        // Twisted: 16 T / pi d3, and how far its rim goes.
        let v = run("shaft", vec![cy([0.0; 3], "x", 16.0, 80.0, false)], json!({ "kind": "static", "fixtures": fixed([0.0, 0.0, 0.0]), "loads": [{ "type": "torque", "value": 20, "faces": [[60.0, 8.0, 0.0]] }] }));
        // (On its round side: half of it is taken up on the way.)
        near("shaft", v["highest_stress"][0]["von_mises_mpa"].as_f64().unwrap(), 3f64.sqrt() * 16.0 * 20e3 / (std::f64::consts::PI * 4096.0), 6.0);
        near("shaft turns", far(&v), 20e3 * 80.0 / 2.0 / (g * std::f64::consts::PI * 4096.0 / 2.0) * 8.0, 4.0);
        // A thick pipe under pressure (Lame), its ends free.
        let v = run("pipe", vec![cy([0.0; 3], "x", 40.0, 60.0, false), cy([-1.0, 0.0, 0.0], "x", 20.0, 62.0, true)], json!({ "kind": "static", "fixtures": [{ "type": "roller", "faces": [[0.0, 15.0, 0.0]] }, { "type": "cylinder", "radial": false, "around": true, "faces": [[30.0, 20.0, 0.0]] }], "loads": [{ "type": "pressure", "value": 50, "faces": [[30.0, 10.0, 0.0]] }] }));
        let (h, r) = (50.0 * 100.0 / 300.0 * 5.0, -50.0);
        near("pipe", v["highest_stress"][0]["von_mises_mpa"].as_f64().unwrap(), ((h - r) * (h - r) / 2.0 + h * h / 2.0 + r * r / 2.0f64).sqrt(), 4.0);
        // Its own weight, lying.
        let v = run("weight", vec![bx([0.0; 3], [200.0, 20.0, 5.0], false)], json!({ "kind": "static", "fixtures": fixed([0.0, 10.0, 2.5]), "loads": [{ "type": "gravity", "value": 1, "direction": "-z" }] }));
        near("weight", far(&v), rho * 9806.65 * 100.0 * 1.6e9 / (8.0 * e * 20.0 * 125.0 / 12.0), 4.0);
        let v = run("rings", vec![bx([0.0; 3], [100.0, 10.0, 5.0], false)], json!({ "kind": "frequency", "modes": 3, "fixtures": fixed([0.0, 5.0, 2.5]) }));
        near("rings", v["frequencies_hz"][0].as_f64().unwrap(), 1.8751f64.powi(2) / std::f64::consts::TAU / 1e4 * (e * 25.0 / 12.0 / rho).sqrt(), 2.0);
        let v = run("column", vec![bx([0.0; 3], [200.0, 10.0, 10.0], false)], json!({ "kind": "buckling", "modes": 2, "fixtures": fixed([0.0, 5.0, 5.0]), "loads": force(1000.0, "-x", [200.0, 5.0, 5.0]) }));
        near("column", v["load_factors"][0].as_f64().unwrap(), std::f64::consts::PI.powi(2) * e * 1e4 / 12.0 / 1.6e5 / 1000.0, 2.0);
        let v = run("heat", vec![bx([0.0; 3], [100.0, 10.0, 10.0], false)], json!({ "kind": "thermal", "loads": [{ "type": "temperature", "value": 100, "faces": [[0.0, 5.0, 5.0]] }, { "type": "temperature", "value": 0, "faces": [[100.0, 5.0, 5.0]] }] }));
        let w = v["result"][1].as_str().unwrap().split_whitespace().filter_map(|x| x.parse::<f64>().ok()).next().unwrap();
        near("heat", w, 43.0 * 100.0 * 1e-4 / 0.1, 1.0);
        assert!(bad.borrow().is_empty(), "{:#?}", bad.borrow());
    }

    /// The same bracket falls, stands in the wind and gets lighter.
    #[test]
    fn simulation_of_a_fall_wind_and_less_material() {
        let mut ai = Ai::new();
        ai.ok("batch", json!({ "commands": [
            { "command": "new_document", "params": { "kind": "part" } },
            { "command": "box", "params": { "center": [0, 0, 10], "size": [80, 10, 20] } },
            { "command": "set_appearance", "params": { "material": "Plain Carbon Steel" } },
        ] }));
        let go = |ai: &mut Ai, a: Value| {
            let clock = std::time::Instant::now();
            let mut v = ai.ok("simulate", a);
            while !v["running"].is_null() {
                assert!(clock.elapsed().as_secs() < 400, "{v}");
                v = ai.ok("simulation_results", json!({}));
            }
            println!("{:?}: {v:#}", clock.elapsed());
            v
        };
        let v = go(&mut ai, json!({ "kind": "drop", "fineness": 0.5, "drop": { "height": 500, "direction": "-z" } }));
        assert_eq!(v["kind"], "Drop Test");
        assert!(v["result"].to_string().contains("3.13"), "sqrt(2 g h): {v}");
        // A stop at once is density x speed of sound x speed: 128 MPa.
        assert!((60.0..500.0).contains(&v["highest_stress"][0]["von_mises_mpa"].as_f64().unwrap()), "{v}");
        let v = go(&mut ai, json!({ "kind": "airflow", "fineness": 0.6, "wind": { "speed": 20, "direction": "y" } }));
        // A plate across the wind: 1.1 to 1.4.
        assert!((v["front_area_mm2"].as_f64().unwrap() - 1600.0).abs() < 1.0, "{v}");
        assert!((0.8..1.7).contains(&v["drag_coefficient"].as_f64().unwrap()), "{v}");
        assert!(v["force_n"][1].as_f64().unwrap() > 0.2, "{v}");
        let v = go(&mut ai, json!({ "kind": "topology", "keep": 40, "fixtures": [{ "type": "fixed", "faces": [[-40, 0, 10]] }], "loads": [{ "type": "force", "value": 200, "direction": "-z", "faces": [[40, 0, 10]] }], "alike_across": ["y"] }));
        assert!(v["result"][0].as_str().unwrap().starts_with("4") || v["result"][0].as_str().unwrap().starts_with("3"), "{v}");
        // A bar loses less with its middle than with its sides.
        let far: f64 = v["result"][1].as_str().unwrap().split(' ').find_map(|w| w.parse().ok()).unwrap();
        assert!(far < 3.0, "{v}");
        let file = scratch("lighter").join("lighter.stl");
        let r = ai.ok("simulate", json!({ "study": "Topology 1", "save_stl": file }));
        assert_eq!(std::fs::metadata(&file).unwrap().len(), 84 + 50 * r["triangles"].as_u64().unwrap());
    }

    /// A block falls on a plate and stays there; a motor turns an arm against
    /// its weight.
    #[test]
    fn motion_analysis_of_an_assembly() {
        let dir = scratch("falling");
        let file = |n: &str| dir.join(format!("{n}.mcpart")).to_string_lossy().replace('\\', "/");
        let mut ai = Ai::new();
        let part = |n: &str, center: Value, size: Value, hole: bool| {
            let mut c = vec![json!({ "command": "new_document", "params": { "kind": "part" } }), json!({ "command": "box", "params": { "center": center, "size": size } })];
            if hole {
                c.push(json!({ "command": "cylinder", "params": { "base": [0, 0, 0], "diameter": 9, "height": 10, "cut": true } }));
            }
            c.push(json!({ "command": "set_appearance", "params": { "material": "Plain Carbon Steel" } }));
            c.push(json!({ "command": "save_document", "params": { "path": file(n) } }));
            json!({ "commands": c })
        };
        ai.ok("batch", part("Base", json!([0, 0, 5]), json!([200, 60, 10]), true));
        ai.ok("batch", part("Block", json!([0, 0, 10]), json!([20, 20, 20]), false));
        ai.ok("batch", part("Arm", json!([50, 0, 5]), json!([100, 20, 10]), true));
        ai.ok("new_document", json!({ "kind": "assembly" }));
        ai.ok("insert_component", json!({ "path": file("Base") }));
        ai.ok("insert_component", json!({ "path": file("Block"), "position": [-70, 0, 60] }));
        ai.ok("motion_analysis", json!({ "down": "-z", "bounce": 0.0 }));
        let clock = std::time::Instant::now();
        let r = ai.ok("run_motion", json!({ "duration": 0.5, "times": [0.1, 0.5] }));
        println!("fell in {:?}: {r:#}", clock.elapsed());
        assert!(r["stopped"].is_null(), "{r}");
        let z = |i: usize| r["at"][i]["components"][1]["position"][2].as_f64().unwrap();
        assert!((z(0) - (60.0 - 4903.3 * 0.01)).abs() < 0.3, "{r}");
        assert!((z(1) - 10.0).abs() < 0.05, "{r}");
        let of = |r: &Value, n: &str| r["analysis"].as_array().unwrap().iter().find(|x| x["name"] == n).unwrap().clone();
        // At rest it presses with its weight.
        let weight = 8000.0 * 7800e-9 * 9.80665;
        let press = of(&r, "Contact force")["at_times"][1].as_f64().unwrap();
        assert!((press / weight - 1.0).abs() < 0.01, "{press} against {weight}");

        ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ai.ok("insert_component", json!({ "path": file("Base") }));
        ai.ok("insert_component", json!({ "path": file("Arm"), "position": [0, 0, 30] }));
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": [4.5, 0, 5] }, "b": { "face": [4.5, 0, 35] } }));
        ai.ok("add_mate", json!({ "kind": "coincident", "a": { "face": [90, 20, 10] }, "b": { "face": [90, 5, 30] } }));
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": [4.5, 0, 15] }, "value": 30 }));
        ai.ok("motion_analysis", json!({ "down": "-y" }));
        let clock = std::time::Instant::now();
        let r = ai.ok("run_motion", json!({ "duration": 2, "times": [0.02, 0.5, 1] }));
        println!("turned in {:?}: {:#}", clock.elapsed(), r["analysis"]);
        assert!(r["stopped"].is_null(), "{r}");
        let t = of(&r, "RotaryMotor1: torque");
        let want = 7.8e-6 * 20_000.0 * 9.80665 * 0.05;
        assert!((t["most"].as_f64().unwrap().abs() / want - 1.0).abs() < 0.02, "{t} against {want}");
        assert!(t["at_times"][1].as_f64().unwrap().abs() < 0.1 * want, "upright it takes nothing: {t}");
    }

    /// Two plates of an assembly that only touch, held together by a bolt.
    #[test]
    fn simulation_of_a_bolted_assembly() {
        let dir = scratch("bolted");
        let file = dir.join("Plate.mcpart").to_string_lossy().replace('\\', "/");
        let mut ai = Ai::new();
        ai.ok("batch", json!({ "commands": [
            { "command": "new_document", "params": { "kind": "part" } },
            { "command": "box", "params": { "center": [0, 0, 5], "size": [60, 40, 10] } },
            { "command": "cylinder", "params": { "base": [0, 0, 0], "diameter": 9, "height": 10, "cut": true } },
            { "command": "set_appearance", "params": { "material": "Plain Carbon Steel" } },
            { "command": "save_document", "params": { "path": file } },
            { "command": "new_document", "params": { "kind": "assembly" } },
            { "command": "insert_component", "params": { "path": file } },
            { "command": "insert_component", "params": { "path": file, "position": [0, 0, 10] } },
        ] }));
        let done = |ai: &mut Ai, mut v: Value| {
            for _ in 0..60 {
                if v["running"].is_null() {
                    break;
                }
                v = ai.ok("simulation_results", json!({}));
            }
            v
        };
        let v = ai.ok("simulate", json!({ "kind": "static", "touching": "contact", "element_size": 6,
            "fixtures": [{ "type": "fixed", "faces": [[-30, 0, 5]] }],
            "loads": [{ "type": "force", "value": 1000, "direction": "z", "faces": [[30, 5, 15]] }],
            "bolts": [{ "faces": [[4.5, 0, 5], [4.5, 0, 15]], "diameter": 8 }] }));
        let v = done(&mut ai, v);
        println!("{v:#}");
        let notes = v["notes"].to_string();
        assert!(notes.contains("Bolt-1 (M8) pulls with") && notes.contains("Contact: 1 pair") && (notes.contains("Fixed-1 pushes back with 1000 N") || notes.contains("Fixed-1 pushes back with 999.")), "{notes}");
        assert_eq!(v["up_to_date"], true);
        // The entries stay on their components when these are moved.
        ai.ok("move_component", json!({ "component": "Plate<2>", "position": [100, 0, 10] }));
        let i = crate::sim::studies(&ai.0)[0].items.iter().find(|i| i.name == "Force-1").unwrap().clone();
        let f = crate::sim::faces_of(&ai.0, &i);
        assert_eq!(f.len(), 1);
        assert!((ai.0.out.faces[f[0]].center.x - 130.0).abs() < 1e-6);
    }

    #[test]
    fn skill_assembly_example() {
        let dir = scratch("assembly");
        let mut ai = Ai::new();
        for b in skill_blocks("mendy-assembly", "SKILL.md", &dir) {
            ai.ok("batch", b);
        }
        let s = ai.ok("get_state", json!({}));
        let pin = s["components"].as_array().unwrap().iter().find(|c| c["name"] == "Pin<1>").unwrap().clone();
        assert_eq!(pin["position"], json!([0.0, 0.0, -14.0]), "{s}");
        assert!(s["components"].as_array().unwrap().iter().all(|c| c["fully_defined"] == true), "{s}");
        let i = ai.ok("check_interference", json!({}));
        assert!(i["overlaps"].as_array().is_some_and(|o| o.is_empty()), "{i}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn skill_drawings_example() {
        let dir = scratch("drawings");
        let mut ai = Ai::new();
        skill_plate(&mut ai);
        for b in skill_blocks("mendy-drawings", "SKILL.md", &dir) {
            ai.ok("batch", b);
        }
        assert!(std::fs::read(dir.join("Plate.pdf")).unwrap().starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// How long a drawing of the assembly MENDY_FILE takes, step by step.
    #[test]
    #[ignore]
    fn time_a_drawing() {
        let Ok(file) = std::env::var("MENDY_FILE") else { return };
        let mut ai = Ai::new();
        let start = std::time::Instant::now();
        let step = |ai: &mut Ai, tool: &str, args: Value| {
            let t = std::time::Instant::now();
            let r = ai.raw(tool, args.clone());
            let made = t.elapsed().as_millis();
            if ai.0.in_drawing {
                // All that is shown, laid out.
                ai.ok("export", json!({ "path": std::env::temp_dir().join("timed.pdf"), "overwrite": true }));
            }
            print!("{made:>7} +");
            println!("{:>7} ms  {tool} {args} {}", t.elapsed().as_millis(), if r["isError"] == true { r["content"][0]["text"].to_string() } else { String::new() });
        };
        step(&mut ai, "open_document", json!({ "path": file }));
        step(&mut ai, "make_drawing", json!({ "bill_of_materials": true, "paper": "A2" }));
        let views: Vec<String> = ai.0.drawing.as_ref().unwrap().d.sheet().views.iter().map(|v| v.name.clone()).collect();
        println!("{views:?}");
        step(&mut ai, "drawing_view", json!({ "kind": "isometric", "at": [450, 300], "style": "hidden_visible" }));
        step(&mut ai, "drawing_view", json!({ "kind": "exploded", "at": [450, 200], "explode": 1.0 }));
        step(&mut ai, "drawing_view", json!({ "kind": "section", "parent": views[0], "through": [0, 0, 0], "cut": "vertical", "at": [300, 100] }));
        step(&mut ai, "drawing_view", json!({ "kind": "detail", "parent": views[0], "center": [0, 100, 0], "radius": 100, "at": [350, 100] }));
        println!("{:>7} ms in all", start.elapsed().as_millis());
    }

    #[test]
    fn skill_sheetmetal_example() {
        let dir = scratch("sheetmetal");
        let mut ai = Ai::new();
        let r = ai.ok("batch", skill_blocks("mendy-sheetmetal", "SKILL.md", &dir).remove(0));
        let bbox = r["steps"][4]["result"]["bounding_box"].clone();
        assert_eq!(bbox, json!([[-50.0, 0.0, -30.0], [50.0, 25.0, 30.0]]), "{r}");
        let dxf = std::fs::read_to_string(dir.join("Channel.dxf")).unwrap();
        assert!(dxf.contains("CENTER") || dxf.contains("BEND"), "bend lines");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Every answer ends with what the user has selected.
    #[test]
    fn answers_tell_the_selection() {
        let mut ai = Ai::new();
        ai.ok("new_document", json!({ "kind": "part" }));
        ai.ok("box", json!({ "center": [0, 0, 5], "size": [40, 20, 10] }));
        let top = (0..ai.0.out.faces.len()).find(|f| ai.0.out.faces[*f].center.z > 9.9).unwrap();
        ai.0.selection = vec![crate::state::Sel::Face(top)];
        let v = ai.raw("mass_properties", json!({}));
        let last = v["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
        assert!(last.starts_with("[Selected in Mendy CAD now: Face<") && last.contains("plane"), "{last}");
        // Not twice in get_state, which has it already.
        assert_eq!(ai.raw("get_state", json!({}))["content"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn skills_are_installed_into_a_folder() {
        let dir = scratch("install");
        let done = skills::install(&dir).unwrap();
        assert_eq!(done.len(), skills::SKILLS.len());
        assert!(std::fs::read_to_string(dir.join("mendy-modeling/reference.md")).unwrap().contains("Worked example"));
        let _ = std::fs::remove_dir_all(dir);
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
