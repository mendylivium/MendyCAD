//! The languages of the providers: Claude's Messages API, and the chat
//! completions of OpenAI, which the others speak too.

use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Claude,
    OpenAi,
}

/// Whom to ask, and how. No Debug, because of the key.
#[derive(Clone)]
pub struct Way {
    pub kind: Kind,
    pub url: String,
    pub key: String,
    pub model: String,
    pub effort: String,
    pub ask_first: bool,
    pub pictures: bool,
    /// Only the main tools, and a way to ask for more.
    pub light: bool,
}

pub struct Call {
    pub id: String,
    pub name: String,
    /// What to answer instead, if they make no sense.
    pub args: Result<Value, String>,
}

/// A model that can be chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub id: String,
    /// Not every provider tells.
    pub sees: Option<bool>,
    pub free: bool,
}

/// Models that turned out, or are known, not to understand pictures.
static BLIND: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(vec![]);

fn blind(way: &Way) -> bool {
    BLIND.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|b| b.0 == way.url && b.1 == way.model)
}

fn set_blind(url: &str, model: &str) {
    let mut b = BLIND.lock().unwrap_or_else(|e| e.into_inner());
    if !b.iter().any(|x| x.0 == url && x.1 == model) {
        b.push((url.into(), model.into()));
    }
}

#[derive(Default)]
pub struct Answer {
    /// For the history.
    pub message: Option<Value>,
    pub calls: Vec<Call>,
    pub note: Option<String>,
    /// It wants to go on.
    pub again: bool,
    pub sent: u64,
    pub received: u64,
}

const VERSION: &str = "2026-10-21";
const MOST_LINE: u64 = 32 << 20;

fn agent(wait: u64) -> ureq::Agent {
    let s = |n| Some(Duration::from_secs(n));
    // No redirects: they would take the key along.
    ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).max_redirects_will_error(false).timeout_connect(s(20)).timeout_per_read(s(wait)).timeout_per_write(s(60)).user_agent("mendy-cad").build().new_agent()
}

/// Models of before this API was as it is now do not know all of it.
fn modern(model: &str) -> bool {
    ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2", "claude-fable-5-1"].iter().any(|m| model.starts_with(m))
}

fn tools(way: &Way) -> Vec<Value> {
    let mut list: Vec<Value> = crate::mcp::tool_list().into_iter().filter(|t| way.pictures && !blind(way) || t["name"] != "render_view").filter(|t| super::useful(t["name"].as_str().unwrap_or_default())).collect();
    if way.light {
        let more = super::chat().more_tools.clone();
        let (main, rest): (Vec<Value>, Vec<Value>) = list.into_iter().partition(|t| {
            let n = t["name"].as_str().unwrap_or_default();
            super::MAIN_TOOLS.contains(&n) || more.iter().any(|m| m == n)
        });
        list = main;
        if !rest.is_empty() {
            let names: Vec<&str> = rest.iter().filter_map(|t| t["name"].as_str()).collect();
            list.push(json!({ "name": "more_tools", "description": format!("Only the main tools are here, to save tokens. These others can be added: {}. Ask for the ones you need; they are there from your next reply on.", names.join(", ")), "inputSchema": { "type": "object", "properties": { "names": { "type": "array", "items": { "type": "string" } } }, "required": ["names"] } }));
        }
    }
    list
}

/// The request: the rest of the address, headers, and what is sent.
fn request(way: &Way, history: &[Value]) -> (&'static str, Vec<(&'static str, String)>, Value) {
    let mut head = vec![("content-type", "application/json".to_string())];
    match way.kind {
        Kind::Claude => {
            head.push(("x-api-key", way.key.clone()));
            head.push(("anthropic-version", VERSION.into()));
            let list: Vec<Value> = tools(way).into_iter().map(|t| json!({ "name": t["name"], "description": t["description"], "input_schema": t["inputSchema"], "eager_input_streaming": true })).collect();
            let mut b = json!({ "model": way.model, "max_tokens": 32000, "stream": true, "system": super::instructions(), "tools": list, "messages": history, "cache_control": { "type": "ephemeral" } });
            if modern(&way.model) {
                let haiku = way.model.contains("haiku");
                b["thinking"] = json!({ "type": "adaptive" });
                b["output_config"] = json!({ "effort": way.effort });
                if !haiku {
                    // What it says between the tools; and another model if
                    // this one declines by mistake.
                    b["thinking"]["display"] = "updates".into();
                    b["fallbacks"] = "default".into();
                    head.push(("anthropic-beta", "thinking-display-updates-2026-08-18,server-side-fallback-2026-07-01".into()));
                }
            }
            ("/messages", head, b)
        }
        Kind::OpenAi => {
            if !way.key.is_empty() {
                head.push(("authorization", format!("Bearer {}", way.key)));
            }
            let list: Vec<Value> = tools(way).into_iter().map(|t| json!({ "type": "function", "function": { "name": t["name"], "description": t["description"], "parameters": t["inputSchema"] } })).collect();
            let mut messages = vec![json!({ "role": "system", "content": super::instructions() })];
            // Claude through OpenRouter keeps the tools and the instructions,
            // which come first each time, if asked to.
            if way.model.contains("claude") || way.model.starts_with("anthropic/") {
                messages[0]["content"] = json!([{ "type": "text", "text": super::instructions(), "cache_control": { "type": "ephemeral" } }]);
            }
            messages.extend_from_slice(history);
            if blind(way) {
                messages.iter_mut().for_each(without_pictures);
            }
            ("/chat/completions", head, json!({ "model": way.model, "stream": true, "stream_options": { "include_usage": true }, "tools": list, "messages": messages }))
        }
    }
}

/// The same without anything that a provider might not know.
fn plainer(head: &mut Vec<(&'static str, String)>, body: &mut Value) {
    head.retain(|h| h.0 != "anthropic-beta");
    for h in head.iter_mut().filter(|h| h.0 == "anthropic-version") {
        h.1 = "2023-06-01".into();
    }
    if let Some(b) = body.as_object_mut() {
        for k in ["thinking", "output_config", "fallbacks", "cache_control", "stream_options"] {
            b.remove(k);
        }
        // The instructions as plain text again.
        if let Some(first) = b.get_mut("messages").and_then(|m| m.get_mut(0)).filter(|m| m["role"] == "system" && m["content"].is_array()) {
            let text = first["content"][0]["text"].as_str().unwrap_or_default().to_string();
            first["content"] = text.into();
        }
    }
    for t in body["tools"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        t.remove("eager_input_streaming");
    }
}

/// For a model that does not understand pictures.
fn without_pictures(m: &mut Value) {
    if let Some(parts) = m["content"].as_array_mut() {
        let n = parts.len();
        parts.retain(|p| p["type"] != "image_url");
        if parts.len() < n {
            parts.push(json!({ "type": "text", "text": "(There was a picture here, but you cannot see pictures.)" }));
        }
    }
}

/// What went wrong, for people.
fn complaint(status: u16, text: &str) -> String {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let v = if v.is_array() { v[0].clone() } else { v };
    let said = v["error"]["message"].as_str().or(v["message"].as_str()).or(v["error"].as_str()).unwrap_or_default();
    // OpenRouter tells only here what its own provider said.
    let raw = v["error"]["metadata"]["raw"].as_str().unwrap_or_default();
    let said = if raw.is_empty() || raw.starts_with(['{', '<']) { said } else { raw };
    if said.contains("support tool use") {
        return "This model cannot use tools, so it cannot build anything. Choose another one in the settings: press Load models, and only those that can are listed.".into();
    }
    let said: String = said.chars().take(400).collect();
    let what = match status {
        401 => "The provider does not accept the API key. Check it in the settings.",
        403 => "The key may not be used for this.",
        404 => "The provider does not know this model or address. Check it in the settings.",
        402 => "There is no credit left on the provider's account.",
        413 => "The conversation has become too long. Start a new one.",
        429 => "The provider's limit is reached. Wait a little, or check the account's credit.",
        500.. => "The provider has a problem at the moment. Try again later.",
        300..=399 => "The address leads somewhere else. Check it in the settings.",
        _ => "The provider did not accept the request.",
    };
    if said.is_empty() { format!("{what} ({status})") } else { format!("{what} ({status}: {said})") }
}

fn failed(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "The provider did not answer in time.".into(),
        ureq::Error::HostNotFound => "The provider cannot be reached. Is this computer online?".into(),
        ureq::Error::BadUri(_) => "The address in the settings is wrong.".into(),
        e => format!("The provider cannot be reached: {e}"),
    }
}

pub fn models(way: &Way) -> Result<Vec<Model>, String> {
    let (_, head, _) = request(way, &[]);
    let path = if way.kind == Kind::Claude { "/models?limit=100" } else { "/models" };
    let mut r = agent(30).get(format!("{}{path}", way.url));
    for (k, v) in head.iter().filter(|h| h.0 != "content-type" && h.0 != "anthropic-beta") {
        r = r.header(*k, v);
    }
    let mut r = r.call().map_err(failed)?;
    let text = r.body_mut().read_to_string().map_err(failed)?;
    if r.status().as_u16() != 200 {
        return Err(complaint(r.status().as_u16(), &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "This is not the answer of an AI provider. Check the address.")?;
    let has = |v: &Value, what: &str| v.as_array().map(|l| l.iter().any(|x| x == what));
    let mut l: Vec<Model> = vec![];
    for m in v["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        // Without tools it can do nothing here; batches take hours.
        if has(&m["supported_parameters"], "tools") == Some(false) || id.ends_with(":batch") {
            continue;
        }
        let sees = has(&m["architecture"]["input_modalities"], "image");
        let id = id.trim_start_matches("models/").to_string();
        if sees == Some(false) {
            set_blind(&way.url, &id);
        }
        let zero = |k: &str| m["pricing"][k].as_str().and_then(|p| p.parse::<f64>().ok()) == Some(0.0);
        l.push(Model { free: zero("prompt") && zero("completion"), id, sees });
    }
    if way.kind != Kind::Claude {
        l.sort_by(|a, b| a.id.cmp(&b.id));
    }
    Ok(l)
}

/// Ask, and tell what it says while it says it. `go` is false once nobody
/// wants the answer.
pub fn ask(way: &Way, history: &[Value], go: &mut dyn FnMut() -> bool, say: &mut dyn FnMut(&str)) -> Result<Answer, String> {
    let (path, mut head, mut body) = request(way, history);
    let mut plain = false;
    let agent = agent(300);
    let mut tries = 0;
    loop {
        tries += 1;
        let mut r = agent.post(format!("{}{path}", way.url));
        for (k, v) in &head {
            r = r.header(*k, v);
        }
        let (wait, error) = match r.send(body.to_string().as_bytes()) {
            Ok(r) if r.status().as_u16() == 200 => {
                let mut said = false;
                let mut reader = r.into_body().into_reader();
                match read(way.kind, &mut reader, go, &mut |t| {
                    said = true;
                    say(t)
                }) {
                    // Nothing was shown yet: as if it had not been asked.
                    Err((e, true)) if !said && tries < 3 => (2, e),
                    Err((e, _)) => return Err(e),
                    Ok(a) => return Ok(a),
                }
            }
            Ok(mut r) => {
                let status = r.status().as_u16();
                let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(2 << tries);
                let text = r.body_mut().read_to_string().unwrap_or_default();
                let error = complaint(status, &text);
                // It cannot see: again, without pictures, and so from now on.
                if matches!(status, 400 | 404 | 422) && way.kind == Kind::OpenAi && !blind(way) && text.to_lowercase().contains("image") && body.to_string().contains("image_url") {
                    set_blind(&way.url, &way.model);
                    (_, head, body) = request(way, history);
                    tries = 0;
                    continue;
                }
                if status == 400 && !plain && !error.contains("credit") {
                    plain = true;
                    tries = 0;
                    plainer(&mut head, &mut body);
                    continue;
                }
                if !(matches!(status, 408 | 429) || status >= 500) || wait > 30 {
                    return Err(error);
                }
                (wait, error)
            }
            Err(e @ (ureq::Error::Io(_) | ureq::Error::Timeout(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed)) => (2, failed(e)),
            Err(e) => return Err(failed(e)),
        };
        if tries >= 3 {
            return Err(error);
        }
        for _ in 0..wait * 5 {
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 1 } else { 200 }));
            if !go() {
                return Err("Stopped.".into());
            }
        }
    }
}

type Fail = (String, bool);

/// The events of a stream. An error tells whether trying again makes sense.
fn read(kind: Kind, r: &mut dyn Read, go: &mut dyn FnMut() -> bool, say: &mut dyn FnMut(&str)) -> Result<Answer, Fail> {
    let mut r = BufReader::new(r);
    let mut claude = Claude::default();
    let mut open = OpenAi::default();
    let mut data = String::new();
    loop {
        if !go() {
            return Err(("Stopped.".into(), false));
        }
        let mut line = vec![];
        let n = (&mut r).take(MOST_LINE).read_until(b'\n', &mut line).map_err(|e| (format!("The connection to the provider was lost: {e}"), true))?;
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches(['\n', '\r']);
        if let Some(d) = line.strip_prefix("data:") {
            data.push_str(d.trim_start());
            if data.len() as u64 > MOST_LINE {
                return Err(("The answer is too long.".into(), false));
            }
            if n > 0 {
                continue;
            }
        }
        if n > 0 && !line.is_empty() {
            continue;
        }
        if !data.is_empty() {
            let d = std::mem::take(&mut data);
            let done = if d == "[DONE]" {
                true
            } else {
                let v: Value = serde_json::from_str(&d).unwrap_or_default();
                if v.get("error").is_some_and(|e| !e.is_null()) {
                    let busy = matches!(v["error"]["type"].as_str(), Some("overloaded_error" | "api_error" | "rate_limit_error"));
                    return Err((complaint(if busy { 529 } else { 400 }, &d), busy));
                }
                match kind {
                    Kind::Claude => claude.event(&v, say),
                    Kind::OpenAi => {
                        open.event(&v, say);
                        false
                    }
                }
            };
            if done {
                return match kind {
                    Kind::Claude => Ok(claude.finish()),
                    Kind::OpenAi => Ok(open.finish()),
                };
            }
        }
        if n == 0 {
            // Some leave out the end mark.
            if kind == Kind::OpenAi && !open.reason.is_empty() {
                return Ok(open.finish());
            }
            return Err(("The connection to the provider was lost.".into(), true));
        }
    }
}

/// The arguments of a tool.
fn arguments(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => Ok(v),
        _ => Err(json!({ "INVALID_JSON": text }).to_string()),
    }
}

const CUT: &str = "The answer was cut off before these arguments were complete. Nothing was done. Use smaller steps.";

#[derive(Default)]
struct Claude {
    blocks: Vec<Value>,
    partial: Vec<String>,
    reason: String,
    sent: u64,
    received: u64,
    refused: String,
}

impl Claude {
    fn event(&mut self, v: &Value, say: &mut dyn FnMut(&str)) -> bool {
        let i = v["index"].as_u64().unwrap_or(0) as usize;
        let usage = |u: &Value| ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().map(|k| u[k].as_u64().unwrap_or(0)).sum::<u64>();
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.sent = usage(&v["message"]["usage"]);
            }
            "content_block_start" if i < 4096 => {
                while self.blocks.len() <= i {
                    self.blocks.push(Value::Null);
                    self.partial.push(String::new());
                }
                self.blocks[i] = v["content_block"].clone();
                // Two texts are two paragraphs.
                if matches!(self.blocks[i]["type"].as_str(), Some("text" | "thinking")) {
                    let t = self.blocks[i]["text"].as_str().or(self.blocks[i]["thinking"].as_str()).unwrap_or_default();
                    if !t.is_empty() {
                        say(t);
                    }
                }
            }
            "content_block_delta" if i < self.blocks.len() => {
                let d = &v["delta"];
                let (field, t) = match d["type"].as_str().unwrap_or_default() {
                    "text_delta" => ("text", &d["text"]),
                    "thinking_delta" => ("thinking", &d["thinking"]),
                    "signature_delta" => ("signature", &d["signature"]),
                    "input_json_delta" => {
                        self.partial[i].push_str(d["partial_json"].as_str().unwrap_or_default());
                        return false;
                    }
                    _ => return false,
                };
                let t = t.as_str().unwrap_or_default();
                let b = &mut self.blocks[i];
                let old = b[field].as_str().unwrap_or_default().to_string();
                if field != "signature" && !t.is_empty() {
                    if old.is_empty() && i > 0 {
                        say("\n\n");
                    }
                    say(t);
                }
                b[field] = (old + t).into();
            }
            "message_delta" => {
                if let Some(r) = v["delta"]["stop_reason"].as_str() {
                    self.reason = r.into();
                }
                if let Some(c) = v["delta"]["stop_details"]["explanation"].as_str() {
                    self.refused = c.into();
                }
                self.received = v["usage"]["output_tokens"].as_u64().unwrap_or(self.received);
                let n = usage(&v["usage"]);
                if n > 0 {
                    self.sent = n;
                }
            }
            "message_stop" => return true,
            _ => {}
        }
        false
    }

    fn finish(mut self) -> Answer {
        let mut a = Answer { sent: self.sent, received: self.received, ..Default::default() };
        if self.reason == "refusal" {
            a.note = Some(format!("The AI declined this. {}", self.refused).trim().to_string());
            return a;
        }
        for (b, p) in self.blocks.iter_mut().zip(&self.partial) {
            if b["type"] == "tool_use" {
                let args = arguments(p);
                b["input"] = args.clone().unwrap_or_else(|_| json!({}));
                let args = if self.reason == "tool_use" { args } else { Err(CUT.into()) };
                a.calls.push(Call { id: b["id"].as_str().unwrap_or_default().into(), name: b["name"].as_str().unwrap_or_default().into(), args });
            }
        }
        // Empty texts are not accepted back.
        self.blocks.retain(|b| !b.is_null() && !(b["type"] == "text" && b["text"].as_str().is_none_or(|t| t.trim().is_empty())));
        a.again = self.reason == "pause_turn";
        a.note = match self.reason.as_str() {
            "max_tokens" if a.calls.is_empty() => Some("The answer was too long and was cut off.".into()),
            "model_context_window_exceeded" => Some("The conversation has become too long. Start a new one.".into()),
            _ => None,
        };
        if !self.blocks.is_empty() {
            a.message = Some(json!({ "role": "assistant", "content": self.blocks }));
        }
        a
    }
}

#[derive(Default)]
struct OpenAi {
    text: String,
    calls: Vec<Map<String, Value>>,
    args: Vec<String>,
    reason: String,
    sent: u64,
    received: u64,
}

impl OpenAi {
    fn event(&mut self, v: &Value, say: &mut dyn FnMut(&str)) {
        if v["usage"].is_object() {
            self.sent = v["usage"]["prompt_tokens"].as_u64().unwrap_or(self.sent);
            self.received = v["usage"]["completion_tokens"].as_u64().unwrap_or(self.received);
        }
        let c = &v["choices"][0];
        if let Some(r) = c["finish_reason"].as_str() {
            self.reason = r.into();
        }
        if let Some(t) = c["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(t);
            say(t);
        }
        for t in c["delta"]["tool_calls"].as_array().into_iter().flatten() {
            let id = t["id"].as_str().unwrap_or_default();
            // Not all of them number their calls; a new id is a new call.
            let known = self.calls.iter().position(|c| !id.is_empty() && c["id"] == id);
            let i = match (t["index"].as_u64(), known) {
                (_, Some(k)) => k,
                (Some(n), _) if (n as usize) < self.calls.len() && (id.is_empty() || self.calls[n as usize]["id"] == "") => n as usize,
                (_, _) if id.is_empty() && t["function"]["name"].as_str().unwrap_or_default().is_empty() && !self.calls.is_empty() => self.calls.len() - 1,
                _ => {
                    if self.calls.len() >= 256 {
                        continue;
                    }
                    self.calls.push(Map::from_iter([("id".into(), json!("")), ("type".into(), json!("function")), ("function".into(), json!({ "name": "" }))]));
                    self.args.push(String::new());
                    self.calls.len() - 1
                }
            };
            for (k, x) in t.as_object().into_iter().flatten() {
                match k.as_str() {
                    "index" | "type" => {}
                    "id" if id.is_empty() => {}
                    "function" => {
                        if let Some(n) = x["name"].as_str().filter(|n| !n.is_empty()) {
                            self.calls[i]["function"]["name"] = n.into();
                        }
                        self.args[i].push_str(x["arguments"].as_str().unwrap_or_default());
                    }
                    // Whatever else it wants back (Gemini's signatures).
                    _ => {
                        self.calls[i].insert(k.clone(), x.clone());
                    }
                }
            }
        }
    }

    fn finish(mut self) -> Answer {
        let mut a = Answer { sent: self.sent, received: self.received, ..Default::default() };
        for (i, c) in self.calls.iter_mut().enumerate() {
            if c["id"] == "" {
                c["id"] = format!("call_{}_{i}", self.sent + self.received).into();
            }
            let args = arguments(&self.args[i]);
            c["function"]["arguments"] = if args.is_ok() && !self.args[i].trim().is_empty() { self.args[i].clone().into() } else { "{}".into() };
            let cut = matches!(self.reason.as_str(), "length" | "content_filter");
            a.calls.push(Call { id: c["id"].as_str().unwrap_or_default().into(), name: c["function"]["name"].as_str().unwrap_or_default().into(), args: if cut { Err(CUT.into()) } else { args } });
        }
        a.note = match self.reason.as_str() {
            "length" if a.calls.is_empty() => Some("The answer was too long and was cut off.".into()),
            "content_filter" => Some("The provider held back a part of the answer.".into()),
            _ => None,
        };
        if !self.text.is_empty() || !self.calls.is_empty() {
            let mut m = json!({ "role": "assistant", "content": self.text });
            if !self.calls.is_empty() {
                m["tool_calls"] = self.calls.into_iter().map(Value::Object).collect::<Vec<_>>().into();
            }
            a.message = Some(m);
        }
        a
    }
}

pub struct Wanted {
    pub id: String,
}

/// The tools a message asks for.
pub fn calls(kind: Kind, m: &Value) -> Vec<Wanted> {
    if m["role"] != "assistant" {
        return vec![];
    }
    let list = match kind {
        Kind::Claude => m["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use").collect::<Vec<_>>(),
        Kind::OpenAi => m["tool_calls"].as_array().into_iter().flatten().collect(),
    };
    list.into_iter().map(|b| Wanted { id: b["id"].as_str().unwrap_or_default().into() }).collect()
}

/// Longest list in an answer of a tool; the rest can be asked for, narrowed.
const MOST_ITEMS: usize = 120;

/// An answer of a tool, as short as it can be without losing anything that
/// counts: numbers to a thousandth of a millimeter, nothing empty, and long
/// lists cut, saying so.
pub fn slim(text: &str) -> String {
    fn go(v: Value) -> Value {
        match v {
            Value::Number(n) if !n.is_i64() && !n.is_u64() => {
                let x = n.as_f64().unwrap_or(0.0);
                let r = (x * 1000.0).round() / 1000.0;
                if r == r.trunc() && r.abs() < 1e15 { json!(r as i64) } else { json!(r) }
            }
            Value::Array(a) => Value::Array(a.into_iter().map(go).collect()),
            Value::Object(o) => {
                let mut out = serde_json::Map::new();
                for (k, v) in o {
                    let empty = v.is_null() || v.as_array().is_some_and(|a| a.is_empty()) || v.as_str() == Some("") || v.as_object().is_some_and(|o| o.is_empty());
                    if empty {
                        continue;
                    }
                    match go(v) {
                        Value::Array(mut a) if a.len() > MOST_ITEMS => {
                            let more = a.len() - MOST_ITEMS;
                            a.truncate(MOST_ITEMS);
                            out.insert(format!("{k}_not_shown"), json!(format!("{more} more; ask with a body or face to narrow it")));
                            out.insert(k, Value::Array(a));
                        }
                        v => {
                            out.insert(k, v);
                        }
                    }
                }
                Value::Object(out)
            }
            v => v,
        }
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v @ (Value::Object(_) | Value::Array(_))) => go(v).to_string(),
        _ => text.to_string(),
    }
}

/// Before a new question: what the tools answered for the ones before is
/// shortened, and their pictures go. It is still there to be asked for again,
/// and the same messages stay the same, so that what providers keep of a
/// conversation still fits.
pub fn shorten_old(kind: Kind, history: &mut [Value]) {
    const KEEP: usize = 600;
    let cut = |t: &str| -> Option<String> { (t.chars().count() > KEEP).then(|| format!("{}… (shortened: call the tool again for all of it)", t.chars().take(400).collect::<String>())) };
    for m in history.iter_mut() {
        match kind {
            Kind::Claude => {
                for block in m["content"].as_array_mut().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                    for c in block["content"].as_array_mut().into_iter().flatten() {
                        if c["type"] == "image" {
                            *c = json!({ "type": "text", "text": "(A picture was here.)" });
                        } else if let Some(t) = c["text"].as_str().and_then(cut) {
                            c["text"] = t.into();
                        }
                    }
                }
            }
            Kind::OpenAi => {
                if m["role"] == "tool" {
                    if let Some(t) = m["content"].as_str().and_then(cut) {
                        m["content"] = t.into();
                    }
                } else if is_picture_message(m) {
                    m["content"] = "(A picture from render_view was here.)".into();
                }
            }
        }
    }
}

fn is_picture_message(m: &Value) -> bool {
    m["role"] == "user" && m["content"].as_array().is_some_and(|c| c.iter().any(|p| p["type"] == "image_url"))
}

/// Only the newest picture is worth sending again.
fn drop_pictures(kind: Kind, history: &mut [Value]) {
    for m in history.iter_mut() {
        match kind {
            Kind::Claude => {
                for block in m["content"].as_array_mut().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                    for c in block["content"].as_array_mut().into_iter().flatten().filter(|c| c["type"] == "image") {
                        *c = json!({ "type": "text", "text": "(An earlier picture was here.)" });
                    }
                }
            }
            Kind::OpenAi if is_picture_message(m) => m["content"] = "(An earlier picture from render_view was here.)".into(),
            Kind::OpenAi => {}
        }
    }
}

/// Tell the results of tools, as `mcp` gives them.
pub fn give_results(kind: Kind, history: &mut Vec<Value>, results: Vec<(String, Value)>, pictures: bool) {
    let text = |v: &Value| slim(&v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"));
    let images = |v: &Value| v["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "image").cloned().collect::<Vec<_>>();
    if results.iter().any(|(_, v)| !images(v).is_empty()) {
        drop_pictures(kind, history);
    }
    match kind {
        Kind::Claude => {
            let blocks: Vec<Value> = results
                .iter()
                .map(|(id, v)| {
                    let mut c: Vec<Value> = images(v).iter().map(|i| json!({ "type": "image", "source": { "type": "base64", "media_type": i["mimeType"], "data": i["data"] } })).collect();
                    let t = text(v);
                    if !t.is_empty() || c.is_empty() {
                        c.push(json!({ "type": "text", "text": if t.is_empty() { "Done." } else { &t } }));
                    }
                    json!({ "type": "tool_result", "tool_use_id": id, "content": c, "is_error": v["isError"] == true })
                })
                .collect();
            history.push(json!({ "role": "user", "content": blocks }));
        }
        Kind::OpenAi => {
            let mut seen = vec![];
            for (id, v) in &results {
                let i = images(v);
                let t = text(v);
                let t = if !t.is_empty() { t } else if i.is_empty() { "Done.".into() } else { "The picture follows.".into() };
                history.push(json!({ "role": "tool", "tool_call_id": id, "content": if v["isError"] == true { format!("Error: {t}") } else { t } }));
                seen.extend(i);
            }
            // Pictures fit into messages of the user only.
            if pictures && !seen.is_empty() {
                let mut c = vec![json!({ "type": "text", "text": "The picture from render_view:" })];
                c.extend(seen.iter().map(|i| json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{}", i["data"].as_str().unwrap_or_default()) } })));
                history.push(json!({ "role": "user", "content": c }));
            }
        }
    }
}
