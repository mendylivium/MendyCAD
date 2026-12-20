use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

/// There is one chat.
static ONE: Mutex<()> = Mutex::new(());

/// A provider that gives these answers, one after another, and tells what it
/// was asked.
fn provider(answers: Vec<(u16, String)>) -> (String, std::sync::mpsc::Receiver<(String, Value)>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in answers {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut head, mut len) = (String::new(), 0);
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    len = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
                head += &line;
            }
            let mut b = vec![0; len];
            r.read_exact(&mut b).unwrap();
            let _ = tx.send((head, serde_json::from_slice(&b).unwrap_or_default()));
            let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}", body.len());
        }
    });
    (url, rx)
}

fn sse(events: &[Value]) -> String {
    events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect()
}

fn claude(blocks: &[Value], reason: &str) -> (u16, String) {
    let mut ev = vec![json!({ "type": "message_start", "message": { "usage": { "input_tokens": 10, "cache_read_input_tokens": 90 } } }), json!({ "type": "ping" })];
    for (i, b) in blocks.iter().enumerate() {
        let mut start = b.clone();
        let mut deltas = vec![];
        match b["type"].as_str().unwrap() {
            "text" => {
                start["text"] = "".into();
                deltas.push(json!({ "type": "text_delta", "text": b["text"] }));
            }
            "thinking" => {
                start["thinking"] = "".into();
                deltas.push(json!({ "type": "thinking_delta", "thinking": b["thinking"] }));
                deltas.push(json!({ "type": "signature_delta", "signature": "sig" }));
            }
            _ => {
                let t = b["input"].as_str().map_or_else(|| b["input"].to_string(), String::from);
                start["input"] = json!({});
                let cut = t.len() / 2;
                deltas.push(json!({ "type": "input_json_delta", "partial_json": t[..cut] }));
                deltas.push(json!({ "type": "input_json_delta", "partial_json": t[cut..] }));
            }
        }
        ev.push(json!({ "type": "content_block_start", "index": i, "content_block": start }));
        ev.extend(deltas.into_iter().map(|d| json!({ "type": "content_block_delta", "index": i, "delta": d })));
        ev.push(json!({ "type": "content_block_stop", "index": i }));
    }
    ev.push(json!({ "type": "message_delta", "delta": { "stop_reason": reason }, "usage": { "output_tokens": 7 } }));
    ev.push(json!({ "type": "message_stop" }));
    (200, sse(&ev))
}

fn tool(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

fn way(kind: api::Kind, url: &str) -> api::Way {
    api::Way { kind, url: url.into(), key: "sk-test".into(), model: "claude-opus-5-5".into(), effort: "medium".into(), approval: EDITS, who: "claude".into(), pictures: true, light: false }
}

/// Ask, and run the tools, until it is done. Questions get this answer.
fn talk(w: &api::Way, text: &str, cad: &mut crate::state::Cad, kernel: &mut mendy_kernel::Kernel, leave: bool) -> Result<(), String> {
    let round = {
        let mut c = chat();
        c.settings = Some(Settings::default());
        c.kind = Some(w.kind);
        c.history.push(json!({ "role": "user", "content": text }));
        c.round += 1;
        c.round
    };
    let w = w.clone();
    let t = std::thread::spawn(move || work(&w, round));
    while !t.is_finished() {
        if let Some(call) = next_call() {
            let _ = call.reply.send(crate::mcp::perform(cad, kernel, &call.name, &call.args));
        }
        let mut c = chat();
        if c.answer.is_some() {
            c.reply(leave);
        }
        drop(c);
        std::thread::sleep(Duration::from_millis(2));
    }
    t.join().unwrap()
}

fn fresh() -> (MutexGuard<'static, ()>, crate::state::Cad, mendy_kernel::Kernel) {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = chat();
    c.busy = false;
    c.clear();
    (g, crate::state::Cad { home: false, ..Default::default() }, mendy_kernel::Kernel::new())
}

#[test]
fn claude_builds_a_part() {
    let (_g, mut cad, mut kernel) = fresh();
    let (url, asked) = provider(vec![
        claude(&[json!({ "type": "thinking", "thinking": "I draw it first." }), tool("t1", "create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 30, "height": 20 }] })), tool("t2", "extrude", json!({ "sketch": "Sketch1", "depth": 5 }))], "tool_use"),
        // Trouble in between, then broken arguments, and a picture.
        (529, r#"{"type":"error","error":{"type":"overloaded_error","message":"busy"}}"#.into()),
        claude(&[tool("t3", "extrude", json!("{\"sketch\": \"Sk")), tool("t4", "render_view", json!({ "width": 64, "height": 64 })), tool("t5", "bash", json!({}))], "tool_use"),
        claude(&[json!({ "type": "text", "text": "**Tapos na.**" })], "end_turn"),
    ]);
    cad.home = false;
    set_mode(&cad);
    talk(&way(api::Kind::Claude, &url), "Gawa ka ng plate", &mut cad, &mut kernel, true).unwrap();
    assert!((cad.out.volume - 3000.0).abs() < 1e-6, "{}", cad.out.volume);
    let (head, first) = asked.recv().unwrap();
    assert!(head.starts_with("POST /messages") && head.contains("x-api-key: sk-test"), "{head}");
    assert_eq!((&first["model"], &first["thinking"]["type"]), (&json!("claude-opus-5-5"), &json!("adaptive")));
    // A part is open: its tools, and not those of assemblies.
    let names: Vec<&str> = first["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"extrude") && !names.contains(&"add_mate") && first["system"].as_str().unwrap().contains("get_state"), "{names:?}");
    let (_, second) = asked.recv().unwrap();
    // What it said comes back as it was, then both results in one message.
    let m = second["messages"].as_array().unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(m[1]["content"][0], json!({ "type": "thinking", "thinking": "I draw it first.", "signature": "sig" }));
    assert_eq!(m[1]["content"][1]["input"]["plane"], "front");
    assert_eq!(m[2]["content"].as_array().unwrap().iter().map(|r| r["tool_use_id"].as_str().unwrap()).collect::<Vec<_>>(), ["t1", "t2"]);
    assert_eq!(asked.recv().unwrap().1, second, "asked again");
    let (_, last) = asked.recv().unwrap();
    let r = &last["messages"][4]["content"];
    assert!(r[0]["is_error"] == true && r[0].to_string().contains("INVALID_JSON"), "{r}");
    assert_eq!(r[1]["content"][0]["source"]["media_type"], "image/png");
    assert!(r[2]["is_error"] == true);
    // The history only grows.
    assert_eq!(last["messages"].as_array().unwrap()[..3], second["messages"].as_array().unwrap()[..]);
    let c = chat();
    assert_eq!(c.items[0], Item::Ai("I draw it first.".into()));
    assert!(matches!(c.items.last(), Some(Item::Ai(t)) if t == "**Tapos na.**"), "{:?}", c.items);
    assert_eq!(c.used, (300, 21, 100));
}

#[test]
fn others_build_a_part() {
    let (_g, mut cad, mut kernel) = fresh();
    let call = |v: Value| json!({ "choices": [{ "delta": { "tool_calls": [v] } }] });
    let end = |r: &str| json!({ "choices": [{ "delta": {}, "finish_reason": r }] });
    let sketch = json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 10 }] }).to_string();
    let (url, asked) = provider(vec![
        // In pieces, numbered.
        (200, sse(&[call(json!({ "index": 0, "id": "a", "type": "function", "function": { "name": "create_sketch", "arguments": "" } })), call(json!({ "index": 0, "function": { "arguments": sketch[..9] } })), call(json!({ "index": 0, "function": { "arguments": sketch[9..] } })), end("tool_calls"), json!({ "choices": [], "usage": { "prompt_tokens": 50, "completion_tokens": 5 } })]) + "data: [DONE]\n\n"),
        // Whole, not numbered, with something of its own, and without an end mark.
        (200, sse(&[json!({ "choices": [{ "delta": { "tool_calls": [{ "id": "b", "function": { "name": "extrude", "arguments": "{\"sketch\":\"Sketch1\",\"depth\":4}" }, "extra_content": { "google": { "thought_signature": "x" } } }, { "id": "c", "function": { "name": "render_view", "arguments": "{\"width\":64}" } }] } }] }), end("stop")])),
        (200, sse(&[json!({ "choices": [{ "delta": { "content": "Done" } }] }), json!({ "choices": [{ "delta": { "content": "." } }] }), end("stop")]) + "data: [DONE]\n\n"),
    ]);
    talk(&way(api::Kind::OpenAi, &url), "A disk", &mut cad, &mut kernel, true).unwrap();
    assert!((cad.out.volume - std::f64::consts::PI * 100.0).abs() < 1e-3, "{}", cad.out.volume);
    let (head, first) = asked.recv().unwrap();
    assert!(head.starts_with("POST /chat/completions") && head.contains("Bearer sk-test"), "{head}");
    assert_eq!(first["messages"][0]["role"], "system");
    let (_, second) = asked.recv().unwrap();
    assert_eq!(second["messages"][2]["tool_calls"][0]["function"]["arguments"], sketch);
    assert_eq!((&second["messages"][3]["role"], &second["messages"][3]["tool_call_id"]), (&json!("tool"), &json!("a")));
    let (_, third) = asked.recv().unwrap();
    let m = third["messages"].as_array().unwrap();
    assert_eq!(m[4]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "x");
    assert_eq!((&m[5]["tool_call_id"], &m[6]["tool_call_id"]), (&json!("b"), &json!("c")));
    assert!(m[7]["content"][1]["image_url"]["url"].as_str().unwrap().starts_with("data:image/png;base64,iVBOR"));
    assert_eq!(chat().items.last(), Some(&Item::Ai("Done.".into())));
}

#[test]
fn it_asks_before_it_writes() {
    let (_g, mut cad, mut kernel) = fresh();
    let file = std::env::temp_dir().join(format!("mendy-ai-{}.step", std::process::id()));
    let script = || {
        provider(vec![
            claude(&[tool("a", "create_sketch", json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 10 }] })), tool("b", "extrude", json!({ "sketch": "Sketch1", "depth": 4 })), tool("c", "export", json!({ "path": file, "overwrite": true }))], "tool_use"),
            claude(&[json!({ "type": "text", "text": "ok" })], "end_turn"),
        ])
    };
    let (url, asked) = script();
    talk(&way(api::Kind::Claude, &url), "x", &mut cad, &mut kernel, false).unwrap();
    assert!(!file.exists());
    asked.recv().unwrap();
    assert!(asked.recv().unwrap().1.to_string().contains("does not allow"));
    assert!(chat().items.iter().any(|i| matches!(i, Item::Ask { answer: Some(false), .. })));
    drop(_g);
    let (_g, mut cad, mut kernel) = fresh();
    let (url, _a) = script();
    talk(&way(api::Kind::Claude, &url), "x", &mut cad, &mut kernel, true).unwrap();
    assert!(file.exists());
    let _ = std::fs::remove_file(file);
}

#[test]
fn failures() {
    let (_g, mut cad, mut kernel) = fresh();
    let mut cad2 = crate::state::Cad { home: false, ..Default::default() };
    let mut kernel2 = mendy_kernel::Kernel::new();
    let mut say = |answers: Vec<(u16, String)>| {
        let (url, _a) = provider(answers);
        chat().clear();
        let r = talk(&way(api::Kind::Claude, &url), "x", &mut cad2, &mut kernel2, true);
        let c = chat();
        (r, c.items.clone(), c.history.len())
    };
    let e = say(vec![(401, r#"{"error":{"message":"invalid x-api-key"}}"#.into())]).0.unwrap_err();
    assert!(e.contains("API key") && e.contains("invalid x-api-key") && !e.contains("sk-test"), "{e}");
    assert!(say(vec![(307, String::new())]).0.unwrap_err().contains("somewhere else"));
    // Cut off in the middle: nothing of it is kept, three times.
    let (_, half) = claude(&[tool("a", "undo", json!({}))], "tool_use");
    let half = half[..half.len() / 2].to_string();
    let (r, _, n) = say(vec![(200, half.clone()), (200, half.clone()), (200, half)]);
    assert!(r.unwrap_err().contains("lost") && n == 1);
    // Declined, or too long for its tools: none of them runs.
    let (r, i, n) = say(vec![claude(&[tool("a", "undo", json!({}))], "refusal")]);
    assert!(r.is_ok() && n == 1 && matches!(&i[..], [Item::Note(t)] if t.contains("declined")), "{i:?}");
    let (r, i, n) = say(vec![claude(&[tool("a", "undo", json!({}))], "max_tokens"), claude(&[json!({ "type": "text", "text": "ok" })], "end_turn")]);
    assert!(r.is_ok() && n == 4 && !i.iter().any(|i| matches!(i, Item::Tool { .. })), "{i:?}");
    // What it does not know is left out; what is wrong anyway is told.
    let bad = || (400, r#"{"error":{"message":"fallbacks: unknown field"}}"#.to_string());
    let (url, asked) = provider(vec![bad(), claude(&[json!({ "type": "text", "text": "ok" })], "end_turn"), bad(), bad()]);
    chat().clear();
    talk(&way(api::Kind::Claude, &url), "x", &mut cad, &mut kernel, true).unwrap();
    assert!(asked.recv().unwrap().1.get("fallbacks").is_some());
    let (head, b) = asked.recv().unwrap();
    assert!(b.get("fallbacks").is_none() && !head.contains("anthropic-beta") && b["messages"][0]["content"] == "x");
    assert!(talk(&way(api::Kind::Claude, &url), "x", &mut cad, &mut kernel, true).unwrap_err().contains("unknown field"));
    // Nobody there.
    let mut w = way(api::Kind::Claude, "http://127.0.0.1:9");
    w.model = "x".into();
    assert!(talk(&w, "x", &mut cad, &mut kernel, true).unwrap_err().contains("cannot be reached"));
}

#[test]
fn stopped_in_the_middle() {
    let (_g, ..) = fresh();
    let mut c = chat();
    c.settings = Some(Settings::default());
    c.kind = Some(api::Kind::Claude);
    c.history = vec![json!({ "role": "user", "content": "x" }), json!({ "role": "assistant", "content": [tool("a", "undo", json!({})), tool("b", "redo", json!({}))] })];
    c.done = vec![("a".into(), json!({ "content": [{ "type": "text", "text": "done" }] }))];
    c.items = vec![Item::Tool { id: String::new(), name: "redo".into(), about: "".into(), detail: String::new(), done: None }];
    c.busy = true;
    let old = c.round;
    c.stop();
    // Every tool has its answer.
    let r = &c.history[2]["content"];
    assert!(r[0]["content"][0]["text"] == "done" && r[1]["is_error"] == true && !c.busy);
    drop(c);
    assert!(current(old).is_err());
}

#[test]
fn settings() {
    let mut s = Settings::default();
    // Claude Code needs no key.
    assert!(s.agent() && s.ready());
    s.provider = settings::PROVIDERS.iter().position(|p| p.name.starts_with("Claude (")).unwrap();
    assert!(!s.ready() && s.way().is_err());
    s.keys[s.provider] = " sk-ant-1 ".into();
    assert_eq!(s.way().map_err(|_| ()).unwrap().key, "sk-ant-1");
    assert!(Settings::read(&s.write()) == s && s.ready());
    assert!(Settings::read(&Value::Null) == Settings::default());
    // Other addresses: never a key where others can read it.
    s.provider = settings::PROVIDERS.len() - 1;
    for (u, key, ok) in [("http://localhost:11434/v1", "k", true), ("http://localhost.evil.com/v1", "k", false), ("http://192.168.1.5:11434/v1", "", true), ("http://192.168.1.5/v1", "k", false), ("https://x.com/v1", "k", true), ("https://u@x.com", "k", false), ("file:///etc", "", false)] {
        s.url = u.into();
        *s.keys.last_mut().unwrap() = key.into();
        assert_eq!(s.way().is_ok(), ok, "{u}");
    }
    *s.keys.last_mut().unwrap() = "a b".into();
    s.url = "https://x.com".into();
    assert!(s.way().is_err());
}

#[test]
fn models_of_a_provider() {
    let (url, asked) = provider(vec![(200, r#"{"data":[{"id":"models/b"},{"id":"a"}]}"#.into()), (200, "<html>".into())]);
    assert_eq!(api::models(&way(api::Kind::OpenAi, &url)).unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>(), ["a", "b"]);
    assert!(asked.recv().unwrap().0.starts_with("GET /models"));
    assert!(api::models(&way(api::Kind::OpenAi, &url)).is_err());
}

#[test]
fn markdown_text() {
    let j = panel::markdown("# Head\n**bold** and `code`\n- one\n```\nx\n```", 13.0, 300.0);
    assert_eq!(j.text, "Head\nbold and code\n•  one\nx");
}

fn view() -> crate::view::ViewInfo {
    use bevy::prelude::*;
    crate::view::ViewInfo { target: Vec3::ZERO, rot: Quat::IDENTITY, scale: 0.1, eye: None, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 }
}

fn png_size(b64: &str) -> bool {
    b64.starts_with("iVBORw0KGgo") && b64.len() > 2000
}

#[test]
fn comments_on_the_model() {
    use crate::state::Sel;
    let (_g, mut cad, mut kernel) = fresh();
    chat().settings = Some(Settings::default());
    for (t, a) in [("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 30, "height": 20 }] })), ("extrude", json!({ "sketch": "Sketch1", "depth": 5 }))] {
        assert!(crate::mcp::perform(&mut cad, &mut kernel, t, &a).get("isError").is_none());
    }
    let vi = view();
    // On the face that is under the mouse, at that place.
    let p = bevy::math::DVec3::new(8., 6., 5.);
    let at = vi.to_screen_d(p);
    let hit = crate::view::pick_part(&cad, &vi, at, false);
    let Some(Sel::Face(f)) = hit else { panic!("{hit:?}") };
    attach::start(&mut cad, &vi, at, hit);
    let mut c = cad.ai_comment.take().unwrap();
    assert!(c.on == [Sel::Face(f)] && c.point.unwrap().distance(p) < 1e-3, "{c:?}");
    c.text = "Put a hole here".into();
    attach::attach(&mut cad, &vi, c, "Face".into());
    // On several things that are selected.
    cad.selection = vec![Sel::Edge(0), Sel::Edge(1)];
    attach::start(&mut cad, &vi, at, Some(Sel::Edge(1)));
    let mut c = cad.ai_comment.take().unwrap();
    assert_eq!(c.on.len(), 2);
    c.text = "Round these".into();
    attach::attach(&mut cad, &vi, c, "Edges".into());
    // On a feature of the tree.
    let id = cad.doc.features[1].id;
    attach::start_on(&mut cad, Sel::Feature(id), at);
    let mut c = cad.ai_comment.take().unwrap();
    c.text = "Thicker".into();
    attach::attach(&mut cad, &vi, c, "Boss-Extrude1".into());
    let all = chat().attached.clone();
    assert_eq!(all.iter().map(|a| a.number).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(all[0].text.contains("Put a hole here") && all[0].text.contains(&format!("\"index\":{f}")) && all[0].text.contains("\"clicked_at\":[8.0,6.0,5.0]"), "{}", all[0].text);
    assert!(all[1].text.matches("\"edge\"").count() == 2 && all[2].text.contains("Boss-Extrude1"), "{}", all[1].text);
    assert!(all.iter().all(|a| png_size(&a.image.as_ref().unwrap().1)));
    assert_eq!(all[0].pin.as_ref().unwrap().1, cad.doc.name);
    // The marks are really in the picture.
    let plain = crate::recent::model(&cad, vi.rot, 200, 150);
    let count = |px: &[u8]| px.chunks(3).filter(|c| c[0] > 190 && c[1] < 70 && c[2] < 70).count();
    let marked = crate::recent::marked(&cad, vi.rot, 200, 150, &[Sel::Face(f)], Some((p, 1)));
    assert!(count(&plain) == 0 && count(&marked) > 40, "{}", count(&marked));
    // Sent in the words of each provider, and only once.
    for (kind, image) in [(api::Kind::Claude, "image"), (api::Kind::OpenAi, "image_url")] {
        let m = attach::message(kind, "", &all, true);
        let c = m["content"].as_array().unwrap();
        assert_eq!(c.iter().filter(|p| p["type"] == image).count(), 3);
        assert!(c.last().unwrap()["text"].as_str().unwrap().contains("comments"));
        let blind = attach::message(kind, "x", &all, false);
        assert!(!blind.to_string().contains("base64") && blind.to_string().contains("cannot see"));
    }
    let (url, asked) = provider(vec![claude(&[json!({ "type": "text", "text": "ok" })], "end_turn")]);
    {
        let mut c = chat();
        let mut s = Settings::default();
        s.provider = settings::PROVIDERS.len() - 1;
        s.url = url;
        s.models[s.provider] = "m".into();
        c.settings = Some(s);
        c.send("");
        assert!(c.attached.is_empty() && c.busy());
        assert!(matches!(&c.items[0], Item::User(t, w) if t.is_empty() && w.len() == 3 && w[0].starts_with("1  Face: Put")));
    }
    let sent = asked.recv().unwrap().1;
    assert_eq!(sent["messages"][1]["content"].as_array().unwrap().len(), 7);
    chat().stop();
}

#[test]
fn files_as_attachments() {
    let t = attach::file("a.csv", b"x,y\n1,2".to_vec()).unwrap();
    assert!(t.image.is_none() && t.text.ends_with("1,2"));
    assert!(attach::file("a.txt", vec![0xff, 0xfe, 0, 1]).is_err());
    let big = attach::file("a.txt", vec![b'x'; 300_000]);
    assert!(big.unwrap_err().contains("long"));
    let png = crate::mcp::png_bytes(8, 8, &[100; 192]);
    assert_eq!(attach::file("a.png", png).unwrap().image.unwrap().0, "image/png");
    // A photo that is too large is made smaller.
    let (w, h) = (1600, 1200);
    let mut seed = 1u32;
    let noise: Vec<u8> = (0..w * h * 3).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
    let png = crate::mcp::png_bytes(w, h, &noise);
    assert!(png.len() > 3_500_000);
    let a = attach::file("photo.png", png).unwrap().image.unwrap();
    assert!(a.1.len() / 4 * 3 <= 3_500_000);
    assert!(attach::file("bad.png", [&[0x89, b'P', b'N', b'G'][..], &vec![0; 4_000_000]].concat()).is_err());
}

#[test]
fn models_that_cannot_build_are_left_out() {
    let list = r#"{"data":[{"id":"x/no-tools","supported_parameters":["seed"],"architecture":{"input_modalities":["text"]}},{"id":"x/blind:free","supported_parameters":["tools"],"architecture":{"input_modalities":["text"]},"pricing":{"prompt":"0","completion":"0"}},{"id":"x/all","supported_parameters":["tools"],"architecture":{"input_modalities":["text","image"]},"pricing":{"prompt":"0.1","completion":"0.2"}},{"id":"x/all:batch","supported_parameters":["tools"]}]}"#;
    let (url, _a) = provider(vec![(200, list.into())]);
    let l = api::models(&way(api::Kind::OpenAi, &url)).unwrap();
    assert_eq!(l, [api::Model { id: "x/all".into(), sees: Some(true), free: false }, api::Model { id: "x/blind:free".into(), sees: Some(false), free: true }]);
    let ids = |t: &str| settings::fitting(&l, t).into_iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(""), ["x/all", "x/blind:free"]);
    assert_eq!((ids("ALL"), ids("free x"), ids("b x/")), (vec!["x/all".to_string()], vec!["x/blind:free".into()], vec!["x/blind:free".into()]));
    assert!(ids("nothing").is_empty());
}

#[test]
fn a_model_without_eyes_is_asked_again_without_pictures() {
    let (_g, mut cad, mut kernel) = fresh();
    let call = json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "render_view", "arguments": "{\"width\":64}" } }] }, "finish_reason": "tool_calls" }] });
    let refuse = (404, r#"{"error":{"message":"No endpoints found that support image input","code":404}}"#.to_string());
    let (url, asked) = provider(vec![(200, sse(&[call])), refuse, (200, sse(&[json!({ "choices": [{ "delta": { "content": "ok" }, "finish_reason": "stop" }] })]))]);
    crate::mcp::perform(&mut cad, &mut kernel, "new_document", &json!({ "kind": "part" }));
    talk(&way(api::Kind::OpenAi, &url), "x", &mut cad, &mut kernel, true).unwrap();
    let named = |v: &Value| v["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "render_view");
    let a: Vec<Value> = (0..3).map(|_| asked.recv().unwrap().1).collect();
    assert!(named(&a[0]) && a[1].to_string().contains("image_url"));
    assert!(!named(&a[2]) && !a[2].to_string().contains("image_url") && a[2].to_string().contains("cannot see pictures"));
    assert_eq!(a[1]["messages"].as_array().unwrap().len(), a[2]["messages"].as_array().unwrap().len());
    // Without tools there is nothing it could do.
    let (url, _a) = provider(vec![(404, r#"{"error":{"message":"No endpoints found that support tool use. Try disabling x.","code":404}}"#.into())]);
    let e = talk(&way(api::Kind::OpenAi, &url), "x", &mut cad, &mut kernel, true).unwrap_err();
    assert!(e.contains("cannot use tools"), "{e}");
}

#[test]
fn answers_of_tools_are_slimmed() {
    let long: Vec<Value> = (0..200).map(|i| json!({ "index": i, "center": [0.123456789, 2.0000001, -1e-9] })).collect();
    let text = json!({ "name": "Part1", "nothing": null, "none": [], "faces": long, "volume": 1234.56789 }).to_string();
    let s: Value = serde_json::from_str(&api::slim(&text)).unwrap();
    assert_eq!(s["volume"], json!(1234.568));
    assert_eq!(s["faces"][0]["center"], json!([0.123, 2, 0]));
    assert!(s.get("nothing").is_none() && s.get("none").is_none());
    assert_eq!(s["faces"].as_array().unwrap().len(), 120);
    assert!(s["faces_not_shown"].as_str().unwrap().starts_with("80 more"));
    // Not JSON: as it was.
    assert_eq!(api::slim("Error: no such face"), "Error: no such face");
}

#[test]
fn old_answers_and_pictures_are_shortened() {
    let big = "x".repeat(2000);
    let mut h = vec![
        json!({ "role": "tool", "tool_call_id": "a", "content": big }),
        json!({ "role": "user", "content": [{ "type": "text", "text": "The picture from render_view:" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }] }),
        json!({ "role": "tool", "tool_call_id": "b", "content": "short" }),
    ];
    api::shorten_old(api::Kind::OpenAi, &mut h);
    assert!(h[0]["content"].as_str().unwrap().len() < 500);
    assert!(h[1]["content"].as_str().unwrap().contains("picture"));
    assert_eq!(h[2]["content"], "short");
    let mut c = vec![json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "a", "content": [{ "type": "image", "source": {} }, { "type": "text", "text": big }] }] })];
    api::shorten_old(api::Kind::Claude, &mut c);
    let parts = &c[0]["content"][0]["content"];
    assert_eq!(parts[0]["type"], "text");
    assert!(parts[1]["text"].as_str().unwrap().len() < 500);
}

#[test]
fn only_tools_that_fit_are_sent() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut cad = crate::state::Cad::default();
    cad.home = false;
    set_mode(&cad);
    assert!(useful("extrude") && !useful("add_mate") && useful("get_state"));
    cad.asm = Some(Box::new(crate::assembly::Asm::empty_for_tests()));
    set_mode(&cad);
    assert!(!useful("extrude") && useful("add_mate"));
    cad.home = true;
    cad.asm = None;
    set_mode(&cad);
    assert!(useful("new_document") && !useful("extrude") && !useful("add_mate"));
    MODE.store(0, std::sync::atomic::Ordering::Relaxed);
}

#[test]
fn compact_tools_are_few_and_reach_every_command() {
    let (_g, mut cad, mut kernel) = fresh();
    cad.home = false;
    set_mode(&cad);
    let (url, asked) = provider(vec![
        claude(&[tool("c1", "list_commands", json!({ "filter": "shell" })), tool("c2", "batch", json!({ "commands": [{ "command": "new_document", "params": { "kind": "part", "discard_changes": true } }, { "command": "create_sketch", "params": { "plane": "front", "entities": [{ "type": "rectangle", "center": [0, 0], "width": 10, "height": 10 }] } }, { "command": "extrude", "params": { "sketch": "Sketch1", "depth": 10 } }], "expect": { "volume_mm3": 1000 } }))], "tool_use"),
        claude(&[json!({ "type": "text", "text": "Done." })], "end_turn"),
    ]);
    let mut w = way(api::Kind::Claude, &url);
    w.light = true;
    talk(&w, "A cube", &mut cad, &mut kernel, true).unwrap();
    let names = |v: &Value| v["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str().map(String::from)).collect::<Vec<_>>();
    let (_, first) = asked.recv().unwrap();
    let (_, second) = asked.recv().unwrap();
    let a = names(&first);
    assert!(a.contains(&"batch".to_string()) && a.contains(&"list_commands".to_string()) && !a.contains(&"extrude".to_string()) && a.len() <= 12, "{a:?}");
    // The batch built the cube, and said so.
    let answers = second["messages"].to_string();
    assert!(answers.contains("shell") && answers.contains("volume_mm3") && !answers.contains("is_error\":true"), "{answers}");
    chat().clear();
    MODE.store(0, std::sync::atomic::Ordering::Relaxed);
}

#[test]
fn agent_tools_and_permission_modes() {
    // Claude Code titles a tool "mendy: x" and names it in its _meta; a
    // title with other words is never one of ours.
    assert_eq!(agent::our_tool(&json!({ "title": "mendy: get_state", "_meta": { "claudeCode": { "toolName": "mcp__mendy__get_state" } } })).as_deref(), Some("get_state"));
    assert_eq!(agent::our_tool(&json!({ "title": "mcp__mendy__batch" })).as_deref(), Some("batch"));
    assert_eq!(agent::our_tool(&json!({ "title": "mendy: rm -rf /" })), None);
    assert_eq!(agent::our_tool(&json!({ "title": "Read /etc/passwd", "_meta": { "claudeCode": { "toolName": "Read" } } })), None);
    // Edits: files ask, even inside a batch; All: nothing asks; Ask: every change, never a look.
    let batch = json!({ "commands": [{ "command": "extrude", "params": {} }, { "command": "save_document", "params": { "path": "/x.mendy" } }] });
    assert!(question(EDITS, &[], "claude", "batch", &batch).unwrap().0.contains("/x.mendy"));
    assert!(question(ALL, &[], "claude", "batch", &batch).is_none());
    assert!(question(ASK, &[], "claude", "get_state", &json!({})).is_none());
    assert!(question(EDITS, &[], "claude", "execute", &json!({ "command": "extrude", "params": {} })).is_none());
    let (what, key) = question(ASK, &[], "claude", "execute", &json!({ "command": "extrude", "params": {} })).unwrap();
    assert!(what.contains("extrude") && key == "claude:extrude", "{what} {key}");
    // Always allowed, for this agent only.
    assert!(question(ASK, &["claude:extrude".into()], "claude", "execute", &json!({ "command": "extrude" })).is_none());
    assert!(question(ASK, &["claude:extrude".into()], "codex", "execute", &json!({ "command": "extrude" })).is_some());
}

/// The AI panel draws its items: thinking, a plan, and a tool row that opens.
#[test] fn ai_panel_shows_what_it_does() {
    let (_g, mut cad, _) = fresh();
    cad.ai_open = true;
    cad.home = false;
    {
        let mut c = chat();
        c.settings = Some(Settings::default());
        c.items = vec![
            Item::User("A cube".into(), vec![]),
            Item::Thought("Work out the volume first".into()),
            Item::Plan(vec![("Sketch".into(), "completed".into()), ("Extrude".into(), "in_progress".into())]),
            Item::Tool { id: "1".into(), name: "batch".into(), about: "create sketch, extrude".into(), detail: "Input:\n{}".into(), done: Some(Ok(())) },
            Item::Ask { what: "Save the document".into(), key: "claude:save_document".into(), answer: None },
        ];
    }
    let w = crate::tests::draw(&mut cad, |ui, cad| panel(ui, cad));
    chat().clear();
    assert!(w.contains("Thinking") && w.contains("Plan") && w.contains("Batch: create sketch, extrude") && w.contains("Always allow") && w.contains("Edits"), "{w}");
}

/// The first assistant cannot start: the next one in the list takes the
/// message, which shows once.
#[test]
fn falls_back_to_the_next_assistant() {
    let (_g, ..) = fresh();
    let (url, asked) = provider(vec![(200, sse(&[json!({ "choices": [{ "delta": { "content": "ok" }, "finish_reason": "stop" }] })]))]);
    let mut s = Settings::default();
    let other = settings::PROVIDERS.len() - 1;
    s.agent_id = "custom".into();
    s.agent_cmd = "mendy-no-such-agent-here".into();
    s.url = url;
    s.models[other] = "m".into();
    s.light = true;
    s.profiles = vec![settings::Profile { provider: "claude-code".into(), model: String::new(), agent: "custom".into() }, settings::Profile { provider: settings::PROVIDERS[other].id.into(), model: "m".into(), agent: "custom".into() }];
    s.apply_profile(0);
    {
        let mut c = chat();
        c.settings = Some(s);
        c.send("Hello");
    }
    let began = std::time::Instant::now();
    while chat().busy() && began.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = asked.recv_timeout(Duration::from_secs(5)).expect("the second assistant was asked");
    let items = chat().items.clone();
    let users = items.iter().filter(|i| matches!(i, Item::User(..))).count();
    assert!(users == 1 && items.iter().any(|i| matches!(i, Item::Note(n) if n.contains("Trying the next"))) && items.iter().any(|i| matches!(i, Item::Ai(t) if t == "ok")), "{items:?}");
    assert_eq!(chat().settings().active, Some(1));
    chat().clear();
}

/// A chat is kept as JSON and opened again as it was, and an assistant that
/// starts afresh is told what was said.
#[test]
fn chats_are_kept_and_opened_again() {
    let (_g, ..) = fresh();
    let mut c = chat();
    c.items = vec![Item::User("A plate".into(), vec![]), Item::Ai("Made it.".into()), Item::Tool { id: "1".into(), name: "batch".into(), about: String::new(), detail: String::new(), done: None }];
    c.history = vec![json!({ "role": "user", "content": "A plate" })];
    c.kind = Some(api::Kind::Claude);
    let v = chat_json(&c);
    c.clear();
    c.load(&v);
    assert_eq!(c.items.len(), 3);
    assert!(matches!(&c.items[2], Item::Tool { done: Some(Err(_)), .. }), "nothing waits any more");
    assert_eq!(c.history.len(), 1);
    assert!(c.resume.as_deref().is_some_and(|r| r.contains("User: A plate") && r.contains("You: Made it.")));
    c.clear();
}

/// Whatever the answer holds, the panel stays as wide as it was: it must
/// never push the model out of the window.
#[test]
fn the_panel_keeps_its_width() {
    use bevy_egui::egui;
    let (_g, mut cad, _kernel) = fresh();
    cad.ai_open = true;
    let word = "wide".repeat(800);
    let code = format!("Here:\n```rust\nfn {word}() {{ {} }}\n```\n| a | b |\n|---|---|\n| {word} | {} |\n# {word}\n- `{word}`", "let x = 1; ".repeat(300), "c ".repeat(400));
    let long = || [word.clone(), code.clone(), "many words ".repeat(400), "/home/someone/".repeat(100)];
    let kinds: [(&str, fn(&str) -> Item); 8] = [
        ("what the user said", |t| Item::User(t.into(), vec![t.into()])),
        ("an answer", |t| Item::Ai(t.into())),
        ("a thought", |t| Item::Thought(t.into())),
        ("a tool", |t| Item::Tool { id: "1".into(), name: t.into(), about: t.into(), detail: t.into(), done: Some(Err(t.into())) }),
        ("a plan", |t| Item::Plan(vec![(t.into(), "in_progress".into())])),
        ("a question", |t| Item::Ask { what: t.into(), key: t.into(), answer: None }),
        ("a note", |t| Item::Note(t.into())),
        ("an error", |t| Item::Error(t.into())),
    ];
    let mut wrong = vec![];
    for k in 0..kinds.len() + 3 {
        let mut c = chat();
        c.clear();
        let mut s = Settings::default();
        s.provider = super::settings::PROVIDERS.iter().position(|p| p.id == "claude").unwrap();
        s.keys[s.provider] = "sk-test".into();
        c.settings = Some(s);
        let mut name = kinds.get(k).map_or("", |x| x.0);
        for t in long() {
            if let Some(x) = kinds.get(k) {
                c.items.push(x.1(&t));
            } else if k == kinds.len() {
                name = "what is attached";
                c.attached.push(super::attach::Attachment { title: t, text: String::new(), image: None, pin: None, number: 1, path: None });
            }
        }
        if k == kinds.len() + 1 {
            name = "the tokens";
            c.used = (12_345_678, 2_345_678, 50_000);
        }
        drop(c);
        cad.ai_text.clear();
        if k == kinds.len() + 2 {
            name = "what is written";
            cad.ai_text = word.clone();
        }
        let ctx = egui::Context::default();
        // Every row opened, as by clicks.
        for i in 0..4 {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new(("ai_tool", i as usize)), true);
                d.insert_temp(egui::Id::new(("ai_thought", i as usize)), true);
            });
        }
        let mut width = 0.0;
        for _ in 0..30 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                super::panel(ui, &mut cad);
                width = 1600.0 - ui.available_rect_before_wrap().width();
            });
            out.textures_delta.clear();
        }
        if (width - 360.0f32).abs() > 1.0 {
            wrong.push((name, width));
        }
    }
    let mut c = chat();
    c.clear();
    c.attached.clear();
    c.used = (0, 0, 0);
    c.settings = Some(Settings::default());
    assert!(wrong.is_empty(), "{wrong:?}");
}
