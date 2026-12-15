//! Plugin commands as tools of the AI assistant and of MCP: each command of
//! a plugin the user allowed is `plugin_<plugin>_<command>`, its inputs the
//! arguments (checked as the dialog checks them). It runs as from its menu,
//! without the dialog, and the AI waits for its answer: a part it makes is
//! opened, a change to the open part made as one step to undo, and the
//! files it wrote are named.

use serde_json::{Map, Value, json};

use super::{Input, Plugin, PluginCommand};
use crate::state::Cad;

/// How long the AI waits for a plugin.
const WAIT: std::time::Duration = std::time::Duration::from_secs(300);

fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    t.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_")
}

/// The tool's name: letters, digits and _ only, at most 64 of them.
pub fn name(p: &Plugin, c: &PluginCommand) -> String {
    let mut n = format!("plugin_{}_{}", slug(&p.manifest.name), slug(&c.id));
    n.truncate(64);
    n
}

/// The plugin commands the AI may run.
fn offered() -> Vec<(Plugin, PluginCommand)> {
    super::plugins().into_iter().filter(super::grants::ai).flat_map(|p| p.manifest.commands.iter().filter(|c| c.ai).cloned().map(|c| (p.clone(), c)).collect::<Vec<_>>()).collect()
}

pub fn find(tool: &str) -> Option<(Plugin, PluginCommand)> {
    if !tool.starts_with("plugin_") {
        return None;
    }
    offered().into_iter().find(|(p, c)| name(p, c) == tool)
}

fn about(p: &Plugin, c: &PluginCommand) -> String {
    let does = if c.edits {
        "It changes the open part (one step to undo)."
    } else if c.format().ok().flatten().is_some() {
        "It is sent the open model and answers with files or a new part."
    } else {
        "It makes a new part, opened in a tab of its own."
    };
    let what = if c.about.is_empty() { c.title.clone() } else { format!("{}: {}", c.title, c.about) };
    format!("{what} {does} (Plugin {}.)", p.manifest.name)
}

/// One input as a JSON schema.
fn schema(i: &Input) -> Value {
    let mut words = if i.label.is_empty() { i.id.clone() } else { i.label.clone() };
    if !i.unit.is_empty() {
        words = format!("{words} ({})", i.unit);
    }
    if !i.about.is_empty() {
        words = format!("{words}. {}", i.about);
    }
    if !i.show.is_empty() {
        let when: Vec<String> = i.show.iter().map(|(k, v)| format!("{k} is {}", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" or "))).collect();
        words = format!("{words}. Used only when {}.", when.join(" and "));
    }
    let mut s = match i.kind.as_str() {
        "integer" => json!({"type": "integer"}),
        "choice" => json!({"type": "string", "enum": i.options}),
        "bool" => json!({"type": "boolean"}),
        "text" | "file" => json!({"type": "string"}),
        "font" => json!({"type": "string", "description": "A font's name"}),
        "color" => json!({"type": "string", "pattern": "^#[0-9a-fA-F]{6}$"}),
        "selection" => {
            let what = if i.filters.is_empty() { "faces or edges".to_string() } else { i.filters.join(", ") };
            words = format!("{words}. Picks ({what}): a point [x, y, z] on each face or edge (from list_faces or list_edges), or the name of a feature, body or plane.");
            json!({"type": "array", "items": {}})
        }
        _ => json!({"type": "number"}),
    };
    if let Some(m) = i.min {
        s[if i.kind == "selection" { "minItems" } else { "minimum" }] = json!(m);
    }
    if let Some(m) = i.max {
        s[if i.kind == "selection" { "maxItems" } else { "maximum" }] = json!(m);
    }
    if !i.default.is_null() && i.kind != "selection" {
        s["default"] = i.default.clone();
    }
    if s.get("description").is_none() {
        s["description"] = words.into();
    } else {
        s["description"] = format!("{}. {}", words, s["description"].as_str().unwrap_or_default()).into();
    }
    s
}

fn tool(p: &Plugin, c: &PluginCommand) -> Value {
    let props: Map<String, Value> = c.inputs.iter().filter(|i| !i.group() && !i.id.is_empty()).map(|i| (i.id.clone(), schema(i))).collect();
    let need: Vec<&str> = c.inputs.iter().filter(|i| i.kind == "selection" && i.min.is_some_and(|m| m > 0.0) && i.show.is_empty()).map(|i| i.id.as_str()).collect();
    json!({
        "name": name(p, c),
        "description": about(p, c),
        "inputSchema": {"type": "object", "properties": props, "required": need},
        "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": true},
    })
}

/// The tools, for the full list.
pub fn list() -> Vec<Value> {
    offered().iter().map(|(p, c)| tool(p, c)).collect()
}

/// One line each, for list_commands: those with a word of `want` (all if empty).
pub fn lines(hit: impl Fn(&str, &str) -> bool) -> Vec<String> {
    offered()
        .iter()
        .map(|(p, c)| (name(p, c), about(p, c)))
        .filter(|(n, a)| hit(n, a))
        .map(|(n, a)| format!("{n}: {a}"))
        .collect()
}

/// A value the AI gave, as the dialog would have it, or why it is not one.
fn checked(cad: &Cad, i: &Input, v: &Value) -> Result<Value, String> {
    let bad = |want: &str| format!("{} must be {want}, not {v}.", i.id);
    let range = |x: f64| -> Result<f64, String> {
        if i.min.is_some_and(|m| x < m) || i.max.is_some_and(|m| x > m) {
            return Err(format!("{} is {x}; it must be from {} to {}.", i.id, i.min.map_or("any".into(), |m| m.to_string()), i.max.map_or("any".into(), |m| m.to_string())));
        }
        Ok(x)
    };
    Ok(match i.kind.as_str() {
        "group" => Value::Null,
        "choice" => {
            let s = v.as_str().ok_or_else(|| bad("one of its choices"))?;
            let o = i.options.iter().find(|o| o.eq_ignore_ascii_case(s)).ok_or_else(|| format!("{} is \"{s}\"; it must be one of: {}.", i.id, i.options.join(", ")))?;
            o.clone().into()
        }
        "bool" => v.as_bool().ok_or_else(|| bad("true or false"))?.into(),
        "integer" => {
            let x = v.as_f64().filter(|x| x.fract() == 0.0).ok_or_else(|| bad("a whole number"))?;
            (range(x)? as i64).into()
        }
        "text" | "file" | "font" => v.as_str().ok_or_else(|| bad("text"))?.into(),
        "color" => {
            let s = v.as_str().filter(|s| super::color_of(s).is_some()).ok_or_else(|| bad("a color #rrggbb"))?;
            s.into()
        }
        "selection" => {
            let list = match v {
                Value::Array(a) if a.len() == 3 && a.iter().all(Value::is_number) => vec![v.clone()],
                Value::Array(a) => a.clone(),
                other => vec![other.clone()],
            };
            let picks = list.iter().map(|x| super::edit::resolve(cad, &i.filters, x).map(|s| super::edit::value(cad, &s))).collect::<Result<Vec<_>, _>>()?;
            range(picks.len() as f64).map_err(|_| format!("{} has {} picks; it takes from {} to {}.", i.id, picks.len(), i.min.unwrap_or(0.0), i.max.map_or("any".into(), |m| m.to_string())))?;
            picks.into()
        }
        _ => range(v.as_f64().ok_or_else(|| bad("a number"))?)?.into(),
    })
}

fn text(s: String) -> Value {
    json!({"content": [{"type": "text", "text": s}]})
}

/// Runs the plugin command named `tool`, if it is one.
pub fn call(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, tool: &str, args: &Value) -> Option<Result<Value, String>> {
    let (plugin, cmd) = find(tool)?;
    Some(run(cad, kernel, &plugin, &cmd, args))
}

fn run(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, plugin: &Plugin, cmd: &PluginCommand, args: &Value) -> Result<Value, String> {
    if crate::platform::WEB {
        return Err("Plugins run only in the desktop program.".into());
    }
    if super::busy() {
        return Err("Another plugin is running in the window. Try again when it is done.".into());
    }
    let format = cmd.format()?;
    if (format.is_some() || cmd.edits) && cad.home {
        return Err("It needs a part: open or make one first.".into());
    }
    if cad.needs_rebuild {
        crate::commands::rebuild(cad, kernel);
    }
    // The plugin's values, and over them those given.
    let mut values: Map<String, Value> = cmd.inputs.iter().filter(|i| !i.group() && !i.id.is_empty()).map(|i| (i.id.clone(), i.first())).collect();
    let given = args.as_object().cloned().unwrap_or_default();
    for (k, v) in &given {
        let i = cmd.inputs.iter().find(|i| i.id == *k && !i.group()).ok_or_else(|| {
            let ids: Vec<&str> = cmd.inputs.iter().filter(|i| !i.group()).map(|i| i.id.as_str()).collect();
            format!("{k} is not one of its inputs: {}.", ids.join(", "))
        })?;
        values.insert(k.clone(), checked(cad, i, v)?);
    }
    if let Some(i) = cmd.inputs.iter().find(|i| i.kind == "selection" && i.shown(&values) && i.min.is_some_and(|m| values.get(&i.id).and_then(Value::as_array).map_or(0, Vec::len) < m as usize)) {
        return Err(format!("Give {}: {}.", i.id, schema(i)["description"].as_str().unwrap_or_default()));
    }
    let work = super::work_dir()?;
    let mut request = super::request(cad, kernel, plugin, &cmd.id, format, &work, cmd.edits)?;
    request["inputs"] = Value::Object(super::sent(cmd, &values));
    request["ai"] = true.into();
    let running = super::start(plugin, &request, &work)?;
    let start = std::time::Instant::now();
    let said = loop {
        let s = running.said();
        if s.done.is_some() {
            break s;
        }
        if start.elapsed() > WAIT {
            running.cancel();
            return Err(format!("{} did not answer in {} minutes and was stopped.", cmd.title, WAIT.as_secs() / 60));
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };
    let done = match said.done {
        Some(Ok(d)) => d,
        Some(Err(e)) => return Err(format!("{}: {e}", cmd.title)),
        None => unreachable!(),
    };
    let mut reply = json!({"plugin": plugin.manifest.name, "command": cmd.title});
    if !done.message.is_empty() {
        reply["message"] = done.message.clone().into();
    }
    if let Some(edit) = &done.edit {
        if !cmd.edits {
            return Err(format!("{} answered with changes to the part, which its plugin.json does not allow (\"edits\": true). Nothing was changed.", cmd.title));
        }
        let steps = edit["steps"].as_array().cloned().unwrap_or_default();
        let n = super::edit::apply(cad, kernel, &steps)?;
        reply["changed"] = format!("{}, one step to undo", super::steps(n)).into();
    }
    if let Some(part) = &done.part {
        let name = part["name"].as_str().unwrap_or("Part").to_string();
        let steps = part["steps"].as_array().cloned().unwrap_or_default();
        let doc = super::build_now(name.clone(), steps)?;
        super::open_part(cad, doc)?;
        crate::commands::rebuild(cad, kernel);
        reply["opened"] = format!("the new part {name}, in front").into();
    }
    if !done.files.is_empty() {
        reply["files"] = done.files.iter().map(|f| f.to_string_lossy().to_string()).collect::<Vec<_>>().into();
    }
    Ok(text(reply.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> Plugin {
        let m = serde_json::from_value(json!({
            "name": "Gear Maker", "run": ["gear"],
            "commands": [{"id": "spur-gear", "title": "Spur Gear", "about": "A spur gear.", "inputs": [
                {"kind": "group", "label": "Size"},
                {"id": "teeth", "label": "Teeth", "kind": "integer", "min": 6, "max": 200, "default": 20},
                {"id": "module", "label": "Module", "unit": "mm", "default": 2},
                {"id": "type", "kind": "choice", "options": ["Spur", "Helical"]},
                {"id": "helix", "label": "Helix angle", "unit": "°", "show": {"type": ["Helical"]}},
                {"id": "faces", "kind": "selection", "filters": ["face"], "min": 1}
            ]}]
        }))
        .unwrap();
        Plugin { dir: "/plugins/gear".into(), manifest: m }
    }

    #[test]
    fn a_command_is_a_tool_with_its_inputs() {
        let p = plugin();
        let c = &p.manifest.commands[0];
        assert_eq!(name(&p, c), "plugin_gear_maker_spur_gear");
        let t = tool(&p, c);
        let props = &t["inputSchema"]["properties"];
        assert_eq!(props["teeth"]["type"], "integer");
        assert_eq!(props["teeth"]["minimum"], 6.0);
        assert_eq!(props["type"]["enum"], json!(["Spur", "Helical"]));
        assert!(props["helix"]["description"].as_str().unwrap().contains("Used only when type is \"Helical\""), "{}", props["helix"]);
        assert_eq!(props["faces"]["minItems"], 1.0);
        assert_eq!(t["inputSchema"]["required"], json!(["faces"]));
        assert_eq!(props.as_object().unwrap().len(), 5);
    }

    #[test]
    fn values_given_are_checked() {
        let p = plugin();
        let c = &p.manifest.commands[0];
        let cad = Cad { home: false, ..Cad::default() };
        let i = |id: &str| c.inputs.iter().find(|i| i.id == id).unwrap();
        assert_eq!(checked(&cad, i("teeth"), &json!(24)), Ok(json!(24)));
        assert!(checked(&cad, i("teeth"), &json!(3)).unwrap_err().contains("from 6 to 200"));
        assert!(checked(&cad, i("teeth"), &json!(2.5)).is_err());
        assert_eq!(checked(&cad, i("type"), &json!("helical")), Ok(json!("Helical")));
        assert!(checked(&cad, i("type"), &json!("Worm")).unwrap_err().contains("Spur, Helical"));
        assert!(checked(&cad, i("module"), &json!("big")).is_err());
    }

    /// The AI runs Round Edges of the Workshop Kit example: the part is
    /// changed, as one step to undo, and told so.
    #[cfg(unix)]
    #[test]
    fn the_ai_runs_a_plugin_command() {
        if std::process::Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let (found, _) = super::super::read_folder(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"));
        let kit = found.into_iter().find(|p| p.manifest.name == "Workshop Kit").unwrap();
        let round = kit.manifest.commands.iter().find(|c| c.id == "round").unwrap().clone();
        assert_eq!(name(&kit, &round), "plugin_workshop_kit_round");
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [40, 30, 10]}));
        let undo = cad.undo.len();
        let features = cad.doc.features.len();
        let r = run(&mut cad, &mut k, &kit, &round, &json!({"edges": [[20, 0, 10], [20, 30, 10]], "radius": 2})).unwrap();
        let said = r["content"][0]["text"].as_str().unwrap();
        assert!(said.contains("2 edges rounded") && said.contains("one step to undo"), "{said}");
        assert_eq!(cad.doc.features.len(), features + 1);
        assert_eq!(cad.undo.len(), undo + 1);
        // Checked as the dialog checks: too small a radius, a face for an edge, none at all.
        assert!(run(&mut cad, &mut k, &kit, &round, &json!({"edges": [[20, 0, 10]], "radius": 0})).unwrap_err().contains("from 0.1"));
        assert!(run(&mut cad, &mut k, &kit, &round, &json!({"edges": [[20, 15, 10]]})).is_err());
        assert!(run(&mut cad, &mut k, &kit, &round, &json!({})).unwrap_err().starts_with("Give edges"));
        assert!(run(&mut cad, &mut k, &kit, &round, &json!({"size": 3, "edges": [[0, 0, 5]]})).unwrap_err().contains("not one of its inputs"));
        assert_eq!(cad.doc.features.len(), features + 1);
    }
}
