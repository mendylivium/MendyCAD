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
/// This long the window waits with it; then it goes on drawing, and looks
/// again in each frame (`later`).
pub const SOON: std::time::Duration = std::time::Duration::from_millis(250);

/// Instead of an answer, where `may_wait` allows it: ask `later` for it.
pub const LATER: &str = "(later)";

/// A plugin that is still working for the AI.
struct Waiting {
    running: super::Running,
    title: String,
    start: std::time::Instant,
    /// Cancel in the window that shows it.
    watch: mendy_kernel::import::Watch,
    /// The document it works on.
    doc: Front,
    rest: Rest,
}

/// What is needed to go on with its answer.
struct Rest {
    plugin: Plugin,
    cmd: PluginCommand,
    feature: Option<u32>,
    inputs: Map<String, Value>,
    /// It reads a file for open_document: may unsaved work be lost for it?
    open: Option<bool>,
}

type Front = (Option<std::path::PathBuf>, String, bool);

fn front(cad: &Cad) -> Front {
    (cad.path.clone(), cad.asm.as_ref().filter(|_| cad.in_assembly()).map_or(&cad.doc.name, |a| &a.a.name).clone(), cad.in_assembly())
}

thread_local! {
    static WAITING: std::cell::RefCell<Option<Waiting>> = const { std::cell::RefCell::new(None) };
    static MAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a plugin that takes long may be answered `LATER`: not within a
/// batch, whose next steps build on it.
pub fn may_wait(yes: bool) {
    MAY.set(yes);
}

/// May the answer come `LATER`?
pub fn waits() -> bool {
    MAY.get()
}

/// The answer of the plugin that is waited for, when it is there.
pub fn later(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel) -> Option<Result<Value, String>> {
    let w = WAITING.with(|w| w.borrow_mut().take())?;
    // (The window that shows it is no reason to leave its questions.)
    let shown = cad.loading.take();
    w.running.pump(cad, kernel);
    let said = w.running.said();
    if w.watch.stopped() {
        w.running.cancel();
        return Some(Err(format!("The user stopped {}. Nothing was changed.", w.title)));
    }
    if let Some(done) = said.done {
        if front(cad) != w.doc {
            return Some(Err(format!("Another document is in front than when {} started. Nothing was changed.", w.title)));
        }
        return Some(finish(cad, kernel, w.rest, done));
    }
    if w.start.elapsed() > WAIT {
        w.running.cancel();
        return Some(Err(too_long(&w.title)));
    }
    let step = match (said.message.is_empty(), said.progress) {
        (false, _) => said.message,
        (true, Some(p)) => format!("{:.0} %", p.clamp(0.0, 1.0) * 100.0),
        _ => "Asked for by the AI.".into(),
    };
    cad.loading = Some(shown.map(|l| crate::state::Loading { step: if w.watch.stopped() { l.step.clone() } else { step.clone() }, ..l }).unwrap_or_else(|| crate::state::Loading { title: w.title.clone(), step, since: Some(bevy::platform::time::Instant::now()), watch: Some(w.watch.clone()), ..Default::default() }));
    WAITING.with(|x| *x.borrow_mut() = Some(w));
    None
}

fn too_long(title: &str) -> String {
    format!("{title} did not answer in {} minutes and was stopped.", WAIT.as_secs() / 60)
}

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

/// Its inputs that are texts.
pub fn texts(tool: &str) -> Vec<String> {
    find(tool).map_or(vec![], |(_, c)| c.inputs.iter().filter(|i| matches!(i.kind.as_str(), "text" | "file" | "font")).map(|i| i.id.clone()).collect())
}

fn about(p: &Plugin, c: &PluginCommand) -> String {
    let does = if c.is_feature() {
        "It makes a feature in the tree (one step to undo), or changes one: give its name as \"feature\" and only the inputs that are to be others."
    } else if c.edits.any() {
        match (c.edits.part, c.edits.assembly) {
            (true, true) => "It changes the open part or assembly (one step to undo).",
            (_, true) => "It changes the open assembly (one step to undo).",
            _ => "It changes the open part (one step to undo).",
        }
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
            words = format!("{words}. Picks ({what}): a point [x, y, z] on each face or edge (from list_faces or list_edges), or the name of a feature, body, plane or component.");
            json!({"type": "array", "items": {}})
        }
        "points" => {
            words = format!("{words}. Points [x, y, z] in mm{}; one at the middle of a round edge, at a corner or on a face is known to be on it.", if i.path { ", in order along a path" } else { "" });
            json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3}})
        }
        _ => json!({"type": "number"}),
    };
    if let Some(m) = i.min {
        s[if i.picked() { "minItems" } else { "minimum" }] = json!(m);
    }
    if let Some(m) = i.max {
        s[if i.picked() { "maxItems" } else { "maximum" }] = json!(m);
    }
    if !i.default.is_null() && !i.picked() {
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
    let mut props: Map<String, Value> = c.inputs.iter().filter(|i| !i.group() && !i.id.is_empty()).map(|i| (i.id.clone(), schema(i))).collect();
    let need: Vec<&str> = c.inputs.iter().filter(|i| i.picked() && i.min.is_some_and(|m| m > 0.0) && i.show.is_empty()).map(|i| i.id.as_str()).collect();
    if c.is_feature() {
        props.insert("feature".into(), json!({"type": "string", "description": format!("Name of the feature to change, like {}1. Leave it out to make a new one.", c.feature)}));
    }
    let need = if c.is_feature() { vec![] } else { need };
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

/// The skills the plugins bring: plugin-<file>, and the text.
pub fn skills() -> Vec<(String, String)> {
    let mut out = vec![];
    for p in super::plugins().iter().filter(|p| super::grants::ai(p)) {
        for f in &p.manifest.skills {
            let path = std::path::Path::new(f);
            if path.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                continue;
            }
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if let Some(t) = std::fs::read_to_string(p.dir.join(path)).ok().filter(|t| t.len() < 200_000) {
                out.push((format!("plugin-{}", slug(&stem).replace('_', "-")), t));
            }
        }
    }
    out
}

/// What a skill is for: its description, or its first line of text.
pub fn skill_about(text: &str) -> String {
    let said = text.lines().find_map(|l| l.strip_prefix("description:"));
    let line = said.or_else(|| text.lines().find(|l| !l.trim().is_empty() && !l.starts_with(['#', '-']))).unwrap_or_default();
    line.trim().chars().take(400).collect()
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
        "points" => {
            let list = v.as_array().ok_or_else(|| bad("a list of points [x, y, z]"))?;
            let spots = list
                .iter()
                .map(|p| {
                    let (p, item) = if p.is_object() { (&p["point"], Some(p["item"].clone()).filter(Value::is_object)) } else { (p, None) };
                    let n: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|x| x.is_finite() && x.abs() < 1e7).collect();
                    if n.len() == 3 { Ok(super::points::Spot { item, ..super::points::known(cad, bevy::math::DVec3::new(n[0], n[1], n[2])) }.value(cad)) } else { Err(bad("a list of points [x, y, z]")) }
                })
                .collect::<Result<Vec<_>, _>>()?;
            range(spots.len() as f64).map_err(|_| format!("{} has {} points; it takes from {} to {}.", i.id, spots.len(), i.min.unwrap_or(0.0), i.max.map_or("any".into(), |m| m.to_string())))?;
            spots.into()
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

pub(super) fn run(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, plugin: &Plugin, cmd: &PluginCommand, args: &Value) -> Result<Value, String> {
    if crate::platform::WEB {
        return Err("Plugins run only in the desktop program.".into());
    }
    if super::busy() || super::feature::open() || WAITING.with(|w| w.borrow().is_some()) {
        return Err("Another plugin is running in the window. Try again when it is done.".into());
    }
    let format = cmd.format()?;
    if format.is_some() && cad.home {
        return Err("It needs a part: open or make one first.".into());
    }
    if cmd.edits.any() && !cmd.edits.fits(cad) {
        return Err(format!("It needs {} in front: open or make one first.", cmd.edits.what()));
    }
    if cad.needs_rebuild {
        crate::commands::rebuild(cad, kernel);
    }
    // The plugin's values, and over them those given.
    let mut values: Map<String, Value> = cmd.inputs.iter().filter(|i| !i.group() && !i.id.is_empty()).map(|i| (i.id.clone(), i.first())).collect();
    let mut given = args.as_object().cloned().unwrap_or_default();
    let mut feature = None;
    if cmd.is_feature() && let Some(n) = given.remove("feature") {
        let n = n.as_str().unwrap_or_default();
        let id = super::feature::named(cad, n).filter(|id| super::feature::get(cad, *id).is_some_and(|f| f.plugin == plugin.manifest.name && f.command == cmd.id));
        let id = id.ok_or_else(|| format!("There is no {} named {n}. See plugin_features in get_state.", cmd.feature))?;
        if let Some(o) = super::feature::get(cad, id).and_then(|f| f.inputs.as_object()) {
            values.extend(cmd.inputs.iter().filter(|i| !i.before.is_null() && values.contains_key(&i.id)).map(|i| (i.id.clone(), i.absent())).collect::<Vec<_>>());
            values.extend(super::feature::anchored(cad, cmd, id, o).0);
        }
        feature = Some(id);
    }
    for (k, v) in &given {
        let i = cmd.inputs.iter().find(|i| i.id == *k && !i.group()).ok_or_else(|| {
            let ids: Vec<&str> = cmd.inputs.iter().filter(|i| !i.group()).map(|i| i.id.as_str()).collect();
            format!("{k} is not one of its inputs: {}.", ids.join(", "))
        })?;
        // A point the feature goes through is a place, not a port of what it
        // made there itself.
        values.insert(k.clone(), super::feature::as_open(feature, || checked(cad, i, v))?);
    }
    if let Some(i) = cmd.inputs.iter().find(|i| i.picked() && i.shown(&values) && i.min.is_some_and(|m| values.get(&i.id).and_then(Value::as_array).map_or(0, Vec::len) < m as usize)) {
        return Err(format!("Give {}: {}.", i.id, schema(i)["description"].as_str().unwrap_or_default()));
    }
    let work = super::work_dir()?;
    let inputs = super::sent(cmd, &values);
    let mut request = super::feature::request(cad, kernel, plugin, cmd, feature, &inputs, &work)?;
    request["ai"] = true.into();
    let running = super::start_asking(plugin, &request, &work, cmd.asks)?;
    answer(cad, kernel, running, Rest { plugin: plugin.clone(), cmd: cmd.clone(), feature, inputs, open: None })
}

/// open_document for a kind of file a plugin opens. None: no plugin does.
pub fn open(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, path: &std::path::Path, discard: bool) -> Option<Result<Value, String>> {
    let (plugin, format) = super::formats::importer(&path.to_string_lossy())?;
    if !super::grants::ai(&plugin) {
        return Some(Err(format!("The plugin {} opens {} files, but the user has not allowed the AI to run it: Tools > Options > Plugins.", plugin.manifest.name, format.name)));
    }
    Some(open_with(cad, kernel, &plugin, &format, path, discard))
}

fn open_with(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, plugin: &Plugin, format: &super::formats::FileFormat, path: &std::path::Path, discard: bool) -> Result<Value, String> {
    if crate::platform::WEB {
        return Err("Plugins run only in the desktop program.".into());
    }
    if super::busy() || super::feature::open() || WAITING.with(|w| w.borrow().is_some()) {
        return Err("Another plugin is running in the window. Try again when it is done.".into());
    }
    if !path.is_file() {
        return Err(format!("There is no file {}.", path.display()));
    }
    let work = super::work_dir()?;
    let mut request = super::formats::import_request(cad, kernel, plugin, format, path, &work)?;
    request["ai"] = true.into();
    let running = super::start(plugin, &request, &work)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let cmd = serde_json::from_value(json!({"id": format.id, "title": format!("Opening {name}")})).map_err(|e| e.to_string())?;
    answer(cad, kernel, running, Rest { plugin: plugin.clone(), cmd, feature: None, inputs: Map::new(), open: Some(discard) })
}

/// Waits for its answer, or says that it comes later.
fn answer(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, running: super::Running, rest: Rest) -> Result<Value, String> {
    let start = std::time::Instant::now();
    loop {
        running.pump(cad, kernel);
        if let Some(done) = running.said().done {
            return finish(cad, kernel, rest, done);
        }
        if start.elapsed() > SOON && MAY.get() {
            let w = Waiting { running, title: format!("{} ({})", rest.cmd.title, rest.plugin.manifest.name), start, watch: Default::default(), doc: front(cad), rest };
            WAITING.with(|x| *x.borrow_mut() = Some(w));
            return Err(LATER.into());
        }
        if start.elapsed() > WAIT {
            running.cancel();
            return Err(too_long(&rest.cmd.title));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// What it answered, done to the model and told.
fn finish(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, rest: Rest, done: Result<super::Done, String>) -> Result<Value, String> {
    let Rest { plugin, cmd, feature, inputs, open } = rest;
    let done = done.map_err(|e| format!("{}: {e}", cmd.title))?;
    let mut reply = json!({"plugin": plugin.manifest.name, "command": cmd.title});
    if !done.message.is_empty() {
        reply["message"] = done.message.clone().into();
    }
    if let Some(discard) = open {
        // The user may have gone on working while it read the file.
        let unsaved = super::mcp::tools::unsaved(cad);
        if unsaved && !discard {
            return Err(format!("{}: there is unsaved work now. Save it, or ask the user and give discard_changes: true.", cmd.title));
        }
        if done.part.is_none() {
            let file = done.files.first().ok_or_else(|| format!("{}: {} answered without a file or a part.", cmd.title, plugin.manifest.name))?;
            if !file.extension().is_some_and(|e| super::formats::ours(&e.to_string_lossy().to_lowercase())) {
                return Err(format!("{}: {} answered with {}, which Mendy cannot open.", cmd.title, plugin.manifest.name, file.display()));
            }
            let mut v = super::mcp::perform(cad, kernel, "open_document", &json!({"path": file, "discard_changes": true}));
            if v["isError"] == true {
                return Err(v["content"][0]["text"].as_str().unwrap_or("It could not be opened.").to_string());
            }
            if let Some(list) = v["content"].as_array_mut() {
                list.push(json!({"type": "text", "text": reply.to_string()}));
            }
            return Ok(v);
        }
    }
    if let Some(edit) = &done.edit {
        if !cmd.edits.any() {
            return Err(format!("{} answered with changes to the model, which its plugin.json does not allow (\"edits\"). Nothing was changed.", cmd.title));
        }
        let by = super::edit::By::new(&plugin.manifest.name, &plugin.dir, cmd.edits);
        let n = if cmd.is_feature() {
            let want = super::edit::Want { id: feature, command: &cmd.id, base: &cmd.feature, inputs: &inputs };
            let (id, n) = super::edit::apply_feature(cad, kernel, &by, edit, &want, false)?;
            reply["feature"] = super::feature::get(cad, id).map(|f| f.name.clone()).into();
            n
        } else {
            super::edit::apply(cad, kernel, &by, edit, false)?
        };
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
    if let Some(d) = &done.drawing {
        if !cmd.draws {
            return Err(format!("{}: {}", cmd.title, super::draw::NOT_ALLOWED));
        }
        if cad.needs_rebuild {
            crate::commands::rebuild(cad, kernel);
        }
        reply["drawn"] = super::draw::apply(cad, kernel, &plugin.manifest.name, &cmd.id, d)?.into();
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

    /// A file of another program, read by a plugin that answers with a STEP
    /// file; or with nothing of use.
    #[cfg(unix)]
    #[test]
    fn a_file_is_opened_by_a_plugin() {
        let dir = super::super::work_dir().unwrap();
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let mut ask = |cad: &mut Cad, tool: &str, a: Value| {
            let v = crate::mcp::perform(cad, &mut k, tool, &a);
            assert!(v["isError"] != true, "{tool}: {v}");
            v.to_string()
        };
        ask(&mut cad, "box", json!({"corner": [0, 0, 0], "size": [40, 30, 10]}));
        ask(&mut cad, "export", json!({"path": dir.join("made.step")}));
        std::fs::write(dir.join("Bracket.sldprt"), "not read here").unwrap();
        let mut p = plugin();
        p.dir = dir.clone();
        p.manifest.formats = serde_json::from_value(json!([{"id": "other", "name": "Other CAD", "extensions": ["sldprt"], "import": true}])).unwrap();
        assert_eq!(super::super::formats::check(&p.manifest), None);
        let open = |cad: &mut Cad, says: Value, discard: bool| {
            let mut p = p.clone();
            p.manifest.run = vec!["sh".into(), "-c".into(), format!("read x; echo \"$x\" > asked.json; echo '{says}'")];
            let f = p.manifest.formats[0].clone();
            open_with(cad, &mut mendy_kernel::Kernel::new(), &p, &f, &dir.join("Bracket.sldprt"), discard)
        };
        let good = json!({"ok": true, "message": "read by Other", "files": [dir.join("made.step")]});
        // The box is not saved: it stays.
        cad.dirty_file = true;
        assert!(open(&mut cad, good.clone(), false).unwrap_err().contains("unsaved work"));
        let r = open(&mut cad, good, true).unwrap().to_string();
        assert!(r.contains("read by Other") && r.contains("new part"), "{r}");
        assert!((cad.out.volume - 12000.0).abs() < 1e-3 && cad.doc.features.iter().any(|f| matches!(f.kind, mendy_document::FeatureKind::Extra(_))));
        let asked: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("asked.json")).unwrap()).unwrap();
        assert_eq!((asked["action"].as_str(), asked["format"].as_str(), asked["input"].as_str()), (Some("import"), Some("sldprt"), dir.join("Bracket.sldprt").to_str()));
        assert!(open(&mut cad, json!({"ok": true, "files": [dir.join("Bracket.sldprt")]}), true).unwrap_err().contains("cannot open"));
        assert!(open(&mut cad, json!({"ok": true}), true).is_err());
        assert!((cad.out.volume - 12000.0).abs() < 1e-3);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A slow plugin: the window goes on, and its answer comes later.
    #[cfg(unix)]
    #[test]
    fn a_slow_plugin_does_not_hold_the_window() {
        let dir = super::super::work_dir().unwrap();
        let make = |secs: &str| {
            let mut p = plugin();
            p.dir = dir.clone();
            p.manifest.run = vec!["sh".into(), "-c".into(), format!("read x; sleep {secs}; echo '{{\"ok\": true, \"message\": \"made it\"}}'")];
            p
        };
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let slow = make("0.9");
        let mut cmd = slow.manifest.commands[0].clone();
        cmd.inputs.retain(|i| !i.picked());
        may_wait(true);
        let t = std::time::Instant::now();
        assert_eq!(run(&mut cad, &mut k, &slow, &cmd, &json!({})).unwrap_err(), LATER);
        assert!(t.elapsed().as_millis() < 800, "{:?}", t.elapsed());
        // One at a time; and it is shown.
        assert!(run(&mut cad, &mut k, &slow, &cmd, &json!({})).unwrap_err().contains("Another plugin"));
        assert!(later(&mut cad, &mut k).is_none() && cad.loading.is_some());
        let r = loop {
            match later(&mut cad, &mut k) {
                Some(r) => break r.unwrap(),
                None => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        };
        assert!(r.to_string().contains("made it") && cad.loading.is_none() && later(&mut cad, &mut k).is_none());
        // Cancel.
        let long = make("30");
        assert_eq!(run(&mut cad, &mut k, &long, &cmd, &json!({})).unwrap_err(), LATER);
        assert!(later(&mut cad, &mut k).is_none());
        cad.loading.as_ref().unwrap().watch.as_ref().unwrap().stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(later(&mut cad, &mut k).unwrap().unwrap_err().contains("stopped") && cad.loading.is_none());
        // Where it may not wait, the answer comes at once.
        may_wait(false);
        assert!(run(&mut cad, &mut k, &slow, &cmd, &json!({})).unwrap().to_string().contains("made it"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
