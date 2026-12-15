//! `mendy-cad --mcp`: the protocol, on standard input and output.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ADDRESS, allowed, endpoint, failure, tools};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Started by the chat's own agent (`--mcp-chat`): only the window that
/// started it is reached, AI access for other programs need not be on, and
/// the tools are the compact few.
static FOR_CHAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn for_chat() -> bool {
    FOR_CHAT.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn read_endpoint() -> Option<(u16, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(endpoint()?).ok()?).ok()?;
    Some((u16::try_from(v["port"].as_u64()?).ok()?, v["token"].as_str()?.to_string()))
}

struct Link {
    input: BufReader<TcpStream>,
    out: TcpStream,
    token: String,
}

fn connect() -> Option<Link> {
    let (port, token) = read_endpoint()?;
    let out = TcpStream::connect((ADDRESS, port)).ok()?;
    Some(Link { input: BufReader::new(out.try_clone().ok()?), out, token })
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
    let line = format!("{}\n", json!({ "token": link.token, "tool": tool, "args": args }));
    link.out.write_all(line.as_bytes()).ok()?;
    let mut line = String::new();
    link.input.read_line(&mut line).ok().filter(|n| *n > 0)?;
    serde_json::from_str(&line).ok()
}

fn call(link: &mut Option<Link>, tool: &str, args: &Value) -> Value {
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
        "tools/list" => json!({ "tools": if for_chat() { tools::compact_list() } else { tools::list() } }),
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
