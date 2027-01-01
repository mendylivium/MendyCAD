//! `mendy-cad --mcp`: the protocol, on standard input and output.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ADDRESS, allowed, failure, text, tools, window_file, windows_folder};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Started by the chat's own agent (`--mcp-chat`): only the window that
/// started it is reached, AI access for other programs need not be on, and
/// the tools are the compact few.
static FOR_CHAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the program that asks calls itself.
static WHO: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn for_chat() -> bool {
    FOR_CHAT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The window asked for (list_windows, or that of the chat): its process.
static WANTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn wanted() -> u32 {
    WANTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A window of Mendy CAD that says it can be reached.
#[derive(Clone, Debug, PartialEq)]
struct Window {
    pid: u32,
    port: u16,
    token: String,
    document: String,
    used: u64,
}

fn read_window(path: &std::path::Path) -> Option<Window> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some(Window {
        pid: u32::try_from(v["pid"].as_u64()?).ok()?,
        port: u16::try_from(v["port"].as_u64()?).ok()?,
        token: v["token"].as_str()?.to_string(),
        document: v["document"].as_str().unwrap_or_default().to_string(),
        used: v["used"].as_u64().unwrap_or(0),
    })
}

/// The windows in a folder, the one used last first.
fn windows_in(folder: &std::path::Path) -> Vec<Window> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json"));
    let mut all: Vec<Window> = files.filter_map(|p| read_window(&p)).collect();
    all.sort_by_key(|w| std::cmp::Reverse(w.used));
    all
}

fn windows() -> Vec<Window> {
    windows_folder().map_or(vec![], |f| windows_in(&f))
}

struct Link {
    input: BufReader<TcpStream>,
    out: TcpStream,
    token: String,
    pid: u32,
}

fn connect_to(w: &Window) -> Option<Link> {
    match TcpStream::connect((ADDRESS, w.port)) {
        Ok(out) => Some(Link { input: BufReader::new(out.try_clone().ok()?), out, token: w.token.clone(), pid: w.pid }),
        Err(e) => {
            // It ended without taking its file away.
            if e.kind() == std::io::ErrorKind::ConnectionRefused
                && let Some(p) = window_file(w.pid)
            {
                let _ = std::fs::remove_file(p);
            }
            None
        }
    }
}

/// The window that was asked for, or else the one used last.
fn connect() -> Option<Link> {
    let all = windows();
    if let Some(l) = all.iter().find(|w| w.pid == wanted()).and_then(connect_to) {
        return Some(l);
    }
    if for_chat() {
        return None;
    }
    all.iter().find_map(connect_to)
}

/// The tool that this side answers itself: which windows are open, and which
/// of them the next calls go to.
fn list_windows(link: &mut Option<Link>, args: &Value) -> Value {
    if !allowed() {
        return failure("AI access is turned off. The user can turn it on in Mendy CAD: Tools > AI Access (MCP). Ask them to.");
    }
    let open: Vec<Window> = windows().into_iter().filter(|w| link.as_ref().is_some_and(|l| l.pid == w.pid) || connect_to(w).is_some()).collect();
    if let Some(id) = args["use"].as_u64() {
        let Some(l) = open.iter().find(|w| u64::from(w.pid) == id).and_then(connect_to) else {
            return failure(format!("There is no window {id}. Open: {:?}.", open.iter().map(|w| w.pid).collect::<Vec<_>>()));
        };
        WANTED.store(l.pid, std::sync::atomic::Ordering::Relaxed);
        *link = Some(l);
    }
    let now = link.as_ref().map(|l| l.pid).or(open.first().map(|w| w.pid));
    let list: Vec<Value> = open.iter().map(|w| json!({ "window": w.pid, "document": if w.document.is_empty() { Value::Null } else { json!(w.document) }, "in_use": Some(w.pid) == now })).collect();
    text(json!({ "windows": list }).to_string())
}

fn list_windows_tool() -> Value {
    json!({
        "name": "list_windows",
        "description": "The windows of Mendy CAD that are open, each with its document, and the one your calls go to (in_use). Give `use` with the number of a window to work in that one from now on. Only needed when more than one is open; without it, calls go to the window used last.",
        "inputSchema": { "type": "object", "properties": { "use": { "type": "integer", "description": "The number (window) of the one to work in." } } },
        "annotations": { "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false },
    })
}

/// The window that is open, or a new one.
fn reach() -> Result<Link, String> {
    if for_chat() {
        return connect().ok_or_else(|| "Mendy CAD's chat cannot be reached: it was closed, or its chat was stopped.".to_string());
    }
    // Off is off: no window of its own either.
    if !allowed() {
        return Err("AI access is turned off. The user can turn it on in Mendy CAD: Tools > AI Access (MCP). Ask them to.".into());
    }
    if let Some(l) = connect() {
        return Ok(l);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let nothing = std::process::Stdio::null;
    std::process::Command::new(exe).stdin(nothing()).stdout(nothing()).stderr(nothing()).spawn().map_err(|e| format!("Mendy CAD could not be started: {e}"))?;
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(40) {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(l) = connect() {
            return Ok(l);
        }
    }
    Err("Mendy CAD was started, but cannot be reached.".into())
}

fn ask(link: &mut Link, tool: &str, args: &Value) -> Option<Value> {
    let line = format!("{}\n", json!({ "token": link.token, "tool": tool, "args": args, "chat": for_chat(), "who": *WHO.lock().unwrap_or_else(|e| e.into_inner()) }));
    link.out.write_all(line.as_bytes()).ok()?;
    let mut line = String::new();
    link.input.read_line(&mut line).ok().filter(|n| *n > 0)?;
    serde_json::from_str(&line).ok()
}

fn call(link: &mut Option<Link>, tool: &str, args: &Value) -> Value {
    if tool == "list_windows" && !for_chat() {
        return list_windows(link, args);
    }
    if !tools::exists(tool) {
        return failure(format!("There is no tool {tool}."));
    }
    let old = link.is_some();
    if link.is_none() {
        match reach() {
            Ok(l) => *link = Some(l),
            Err(e) => return failure(e),
        }
    }
    if let Some(v) = link.as_mut().and_then(|l| ask(l, tool, args)) {
        return v;
    }
    *link = None;
    // It was closed since. What only looks can simply be asked again; what
    // changes something may have been done.
    if old && tools::only_reads(tool) {
        return call(link, tool, args);
    }
    failure("The connection to Mendy CAD was lost. Look at its state before going on.")
}

/// The answer to a message, if it wants one.
fn answer(m: &Value, mut run: impl FnMut(&str, &Value) -> Value) -> Option<Value> {
    let id = m.get("id").filter(|i| !i.is_null())?;
    // Our own questions would be answered by these; there are none.
    let method = m["method"].as_str()?;
    let result = match method {
        "initialize" => {
            let who = &m["params"]["clientInfo"];
            *WHO.lock().unwrap_or_else(|e| e.into_inner()) = who["title"].as_str().or(who["name"].as_str()).unwrap_or_default().into();
            let asked = m["params"]["protocolVersion"].as_str().unwrap_or_default();
            let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "mendy-cad", "title": "Mendy CAD", "version": env!("CARGO_PKG_VERSION") },
                "instructions": super::instructions(),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": if for_chat() { tools::compact_list() } else { tools::list().into_iter().chain([list_windows_tool()]).collect() } }),
        "tools/call" => match m["params"]["name"].as_str() {
            Some(t) => run(t, m["params"].get("arguments").unwrap_or(&Value::Null)),
            None => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": "The name of the tool is missing." } })),
        },
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Method not found: {method}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// `mendy-cad --mcp-chat`, for the agent of the chat panel.
pub fn run_for_chat() {
    FOR_CHAT.store(true, std::sync::atomic::Ordering::Relaxed);
    let pid = std::env::args().nth(2).and_then(|a| a.parse().ok()).unwrap_or(0);
    WANTED.store(pid, std::sync::atomic::Ordering::Relaxed);
    run();
}

pub fn run() {
    let mut link = None;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(m) if m.is_object() => answer(&m, |t, a| call(&mut link, t, a)),
            Ok(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32600, "message": "Invalid request" } })),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(r) = reply {
            if out.write_all(format!("{r}\n").as_bytes()).and_then(|_| out.flush()).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(m: Value) -> Option<Value> {
        answer(&m, |t, a| json!({ "ran": t, "with": a }))
    }

    #[test]
    fn the_window_used_last_comes_first() {
        let dir = std::env::temp_dir().join(format!("mendy-windows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |pid: u32, used: u64| std::fs::write(dir.join(format!("{pid}.json")), json!({ "port": 1, "token": "t", "pid": pid, "document": format!("Part{pid}"), "used": used }).to_string()).unwrap();
        put(10, 5);
        put(11, 9);
        put(12, 7);
        std::fs::write(dir.join("13.json"), "{").unwrap();
        let pids = |d: &std::path::Path| windows_in(d).iter().map(|w| w.pid).collect::<Vec<_>>();
        assert_eq!(pids(&dir), [11, 12, 10]);
        // One closes: the others are still there.
        std::fs::remove_file(dir.join("11.json")).unwrap();
        assert_eq!(pids(&dir), [12, 10]);
        assert_eq!(windows_in(&dir)[0].document, "Part12");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(windows_in(&dir).is_empty());
    }

    #[test]
    fn protocol() {
        let r = say(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } })).unwrap();
        assert_eq!((&r["id"], &r["result"]["protocolVersion"]), (&json!(0), &json!("2025-03-26")));
        let r = say(json!({ "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } })).unwrap();
        assert_eq!(r["result"]["protocolVersion"], VERSIONS[0]);
        // Notifications, and answers, want no answer.
        assert!(say(json!({ "method": "notifications/initialized" })).is_none());
        assert!(say(json!({ "id": 5, "result": {} })).is_none());
        assert_eq!(say(json!({ "id": "a", "method": "nonsense" })).unwrap()["error"]["code"], -32601);
        let r = say(json!({ "id": 2, "method": "tools/call", "params": { "name": "undo", "arguments": { "x": 1 } } })).unwrap();
        assert_eq!(r["result"], json!({ "ran": "undo", "with": { "x": 1 } }));
        assert!(say(json!({ "id": 3, "method": "tools/list" })).unwrap()["result"]["tools"].as_array().unwrap().len() > 20);
    }
}
