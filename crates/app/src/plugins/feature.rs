//! Plugin commands as PropertyManagers, and the features they make.
//!
//! A command that changes the model is asked for at the left, where Mendy's
//! own commands are. With `"feature": "Route"` what it makes is a feature:
//! "Route1" in the tree, with Edit Feature, Suppress, Rename and Delete. It
//! is a function of its inputs: Mendy keeps them, and asks the plugin again
//! when they are edited, or when a component they were picked on has moved.
//! The request has `"feature": {"id", "name", "new"}` and, in `"data"`, what
//! the plugin kept with it; `"edit"` answers the whole feature: a component
//! it made before (known by its tag) and does not make now is removed.
//!
//! In an assembly the model shows what the values make while they are set;
//! Cancel leaves everything as it was, OK is one step to undo. In a part it
//! is made on OK, and when edited, the part is rolled back to it meanwhile.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::math::DVec3;
use bevy_egui::egui;
use mendy_document::plugin::PluginFeature;
use serde_json::{Map, Value, json};

use super::{Input, Picks, Plugin, PluginCommand, Running, edit, points};
use crate::commands::KernelRes;
use crate::state::Cad;

/// How long the values must rest before the model follows them.
const REST: Duration = Duration::from_millis(250);
const LONGEST: Duration = Duration::from_secs(120);

/// A part as it was before a feature in it was opened to be edited.
pub struct Held {
    doc: mendy_document::Document,
    dirty: bool,
}

struct Run {
    running: Running,
    work: PathBuf,
    /// The inputs it was asked with.
    sent: Map<String, Value>,
    start: Instant,
}

/// An open PropertyManager of a plugin.
struct Session {
    plugin: Plugin,
    cmd: PluginCommand,
    /// The feature being made or edited, once there is one.
    id: Option<u32>,
    editing: bool,
    title: String,
    values: Map<String, Value>,
    picks: Picks,
    run: Option<Run>,
    /// The inputs asked with last, and whether the model has them.
    tried: Option<Map<String, Value>>,
    made: bool,
    /// What the inputs were at the last look, and since when.
    last: Map<String, Value>,
    since: Instant,
    message: String,
    error: Option<String>,
    ok: bool,
    cancel: bool,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// The feature the open one makes: its own components are not picked.
    static CURRENT: Cell<Option<u32>> = const { Cell::new(None) };
    static IS_OPEN: Cell<bool> = const { Cell::new(false) };
    /// The feature to be edited, and a point to put in an input of it.
    static EDIT: RefCell<Option<(u32, More)>> = const { RefCell::new(None) };
}

/// A point more for one of its inputs.
type More = Option<(String, Value)>;

/// Is a plugin's PropertyManager open?
pub fn open() -> bool {
    IS_OPEN.get()
}

/// Is this component made by the feature that is open?
pub fn makes(cad: &Cad, comp: u32) -> bool {
    let Some(id) = CURRENT.get() else { return false };
    cad.asm.as_ref().is_some_and(|a| a.a.comp(comp).is_some_and(|c| c.tag.as_ref().is_some_and(|t| t.feature == Some(id))))
}

/// With this feature as the open one: what it made is not there to be picked.
pub fn as_open<T>(id: Option<u32>, f: impl FnOnce() -> T) -> T {
    let was = CURRENT.replace(id.or(CURRENT.get()));
    let out = f();
    CURRENT.set(was);
    out
}

/// Edit Feature, from the tree.
pub fn ask_edit(id: u32) {
    EDIT.set(Some((id, None)));
}

/// Edit Feature with a point more in one of its inputs: a part from the
/// library was dropped on what it made.
pub fn ask_more(id: u32, input: &str, point: Value) {
    EDIT.set(Some((id, Some((input.into(), point)))));
}

/// The point a component was made for, by the `makes` of an input: the
/// feature, the input, and which of its points.
fn stands_for(cad: &Cad, comp: u32) -> Option<(u32, PluginCommand, String, usize)> {
    let t = cad.asm.as_ref()?.a.comp(comp)?.tag.as_ref()?;
    let id = t.feature?;
    let f = get(cad, id)?;
    let (_, cmd) = command_of(f)?;
    let hit = cmd.inputs.iter().filter(|i| i.kind == "points" && !i.makes.is_empty()).find_map(|i| {
        let (n, _) = numbered(&t.tag, &i.makes)?;
        f.inputs[&i.id].as_array().is_some_and(|a| n < a.len()).then(|| (i.id.clone(), n))
    });
    hit.map(|(i, n)| (id, cmd, i, n))
}

/// Which number the points of an input have now, by the start of the tags
/// of what is made for them: none for those that are no longer there.
pub type Numbers = Vec<(String, Vec<Option<usize>>)>;

/// What a feature made for the points that stay keeps its component when
/// the list of them is another one: the plugin numbers its tags by the
/// place in that list. Without this the second tee of a route would come
/// back as a new one when the first is taken out, and all that is joined to
/// it would hold on to nothing.
pub fn renumber(a: &mut mendy_document::assembly::Assembly, id: u32, numbers: &Numbers) {
    for t in a.comps.iter_mut().filter_map(|c| c.tag.as_mut()).filter(|t| t.feature == Some(id)) {
        let new = numbers.iter().find_map(|(start, to)| {
            let (n, rest) = numbered(&t.tag, start)?;
            // Those that go stand aside until the plugin has answered.
            let new = (*to.get(n)?).unwrap_or(1_000_000 + n);
            Some(format!("{start}{}{rest}", new + 1))
        });
        if let Some(new) = new {
            t.tag = new;
        }
    }
}

/// The place in the list, from 0, and what follows it, in a tag as `valve2in`.
fn numbered<'a>(tag: &'a str, start: &str) -> Option<(usize, &'a str)> {
    let rest = tag.strip_prefix(start)?;
    let (n, rest) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len()));
    Some((n.parse::<usize>().ok()?.checked_sub(1)?, rest))
}

/// How the points of a feature that is edited are numbered with new inputs:
/// one at the same place is the same, then one with the same number, then
/// the nearest.
pub fn numbers_of(cad: &Cad, id: u32, inputs: &Map<String, Value>) -> Numbers {
    let Some((f, (_, cmd))) = get(cad, id).and_then(|f| Some((f, command_of(f)?))) else { return vec![] };
    let places = |v: Option<&Value>| -> Vec<Option<DVec3>> { v.and_then(Value::as_array).into_iter().flatten().map(|v| numbers(&v["point"]).or_else(|| numbers(v))).collect() };
    let one = |i: &Input| {
        let to = paired(&places(f.inputs.get(&i.id)), &places(inputs.get(&i.id)));
        to.iter().enumerate().any(|(n, t)| *t != Some(n)).then(|| (i.makes.clone(), to))
    };
    cmd.inputs.iter().filter(|i| i.kind == "points" && !i.makes.is_empty()).filter_map(one).collect()
}

/// The new place in the list of each that was in it.
fn paired(was: &[Option<DVec3>], now: &[Option<DVec3>]) -> Vec<Option<usize>> {
    let apart = |a: usize, b: usize| was[a].zip(now[b]).map_or(f64::INFINITY, |(a, b)| a.distance(b));
    let mut to = vec![None; was.len()];
    let mut free: Vec<usize> = (0..now.len()).collect();
    for n in 0..was.len() {
        if let Some(k) = free.iter().position(|b| apart(n, *b) < 1e-3) {
            to[n] = Some(free.remove(k));
        }
    }
    for n in 0..was.len() {
        if let Some(k) = free.iter().position(|b| *b == n).filter(|_| to[n].is_none()) {
            to[n] = Some(free.remove(k));
        }
    }
    for b in free {
        let left = (0..was.len()).filter(|n| to[*n].is_none()).min_by(|x, y| apart(*x, b).total_cmp(&apart(*y, b)));
        if let Some(n) = left {
            to[n] = Some(b);
        }
    }
    to
}

/// The inputs of the features that made these components, without the
/// points they were made for; and the numbers of those that stay.
pub fn without(cad: &Cad, comps: &[u32]) -> Vec<(u32, Value, Numbers)> {
    let mut gone: std::collections::BTreeMap<u32, (PluginCommand, std::collections::BTreeSet<(String, usize)>)> = Default::default();
    for (id, cmd, i, n) in comps.iter().filter_map(|c| stands_for(cad, *c)) {
        gone.entry(id).or_insert_with(|| (cmd, Default::default())).1.insert((i, n));
    }
    let one = |(id, (cmd, points)): (u32, (PluginCommand, std::collections::BTreeSet<(String, usize)>))| {
        let mut inputs = get(cad, id)?.inputs.clone();
        let stay = |i: &Input| {
            let mut left = 0..;
            let many = inputs[&i.id].as_array().map_or(0, Vec::len);
            (i.makes.clone(), (0..many).map(|n| if points.contains(&(i.id.clone(), n)) { None } else { left.next() }).collect())
        };
        let numbers = cmd.inputs.iter().filter(|i| points.iter().any(|p| p.0 == i.id)).map(stay).collect();
        // From the last on, so that the numbers of the others hold.
        for (key, n) in points.iter().rev() {
            if let Some(a) = inputs[key].as_array_mut().filter(|a| *n < a.len()) {
                a.remove(*n);
            }
            for i in cmd.inputs.iter().filter(|i| i.each == *key) {
                let mut list: Vec<&str> = inputs[&i.id].as_str().unwrap_or_default().split([',', ';']).collect();
                if *n < list.len() {
                    list.remove(*n);
                    let left = list.join(",");
                    inputs[&i.id] = left.trim().into();
                }
            }
        }
        Some((id, inputs, numbers))
    };
    gone.into_iter().filter_map(one).collect()
}

/// Set by the check and the cross over the view.
pub fn answer(ok: bool) {
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            (s.ok, s.cancel) = (ok, !ok);
        }
    });
}

/// Whether a command is asked for at the left rather than in a window.
pub fn docked(cmd: &PluginCommand) -> bool {
    cmd.edits.any() && cmd.batch.is_empty() && !cmd.preview && (!cmd.inputs.is_empty() || cmd.is_feature())
}

fn features(cad: &Cad) -> &[PluginFeature] {
    match &cad.asm {
        Some(a) if cad.in_assembly() => &a.a.plugin_features,
        _ => &cad.doc.plugin_features,
    }
}

fn features_mut(cad: &mut Cad) -> &mut Vec<PluginFeature> {
    if cad.in_assembly() && let Some(a) = &mut cad.asm {
        return &mut a.a.plugin_features;
    }
    &mut cad.doc.plugin_features
}

pub fn get(cad: &Cad, id: u32) -> Option<&PluginFeature> {
    features(cad).iter().find(|f| f.id == id)
}

pub fn named(cad: &Cad, name: &str) -> Option<u32> {
    features(cad).iter().find(|f| f.name.eq_ignore_ascii_case(name.trim())).map(|f| f.id)
}

/// What to tell of a feature with a pick on a component that was deleted,
/// as a pipe that began at a tee: it is where it was, but follows nothing.
/// Edited and accepted, it is as it says, and this is no longer told.
pub fn let_go(a: &mendy_document::assembly::Assembly, f: &PluginFeature) -> Option<String> {
    let lost = |v: &&Value| v["on"]["id"].as_u64().is_some_and(|id| a.comp(id as u32).is_none());
    let mut gone: Vec<(&String, &Value)> = f.inputs.as_object()?.iter().filter_map(|(k, v)| Some((k, v.as_array()?))).flat_map(|(k, l)| l.iter().filter(lost).map(move |v| (k, v))).collect();
    if gone.is_empty() {
        return None;
    }
    // Points of what it makes itself are on its own pieces, which come and go.
    if let Some((_, c)) = command_of(f) {
        gone.retain(|(k, _)| c.inputs.iter().all(|i| i.id != **k || i.makes.is_empty()));
    }
    let mut names: Vec<&str> = gone.iter().map(|g| g.1).map(|v| v["component"].as_str().unwrap_or("A component")).collect();
    names.dedup();
    (!names.is_empty()).then(|| format!("No longer connected to {}, which was deleted. Edit the feature to connect it again, or click OK in it to keep it as it is.", names.join(" and ")))
}

/// The same for the feature `id` of the open assembly.
pub fn let_go_of(cad: &Cad, id: u32) -> Option<String> {
    let a = &cad.asm.as_ref().filter(|_| cad.in_assembly())?.a;
    let_go(a, a.plugin_feature(id)?)
}

/// The plugins' features, as get_state tells the AI.
pub fn told(cad: &Cad) -> Vec<Value> {
    let part = !cad.in_assembly();
    let one = |f: &PluginFeature| {
        let tool = command_of(f).map(|(p, c)| super::tools::name(&p, &c));
        let made: Vec<String> = if part { cad.doc.made_by_plugin(f.id).iter().map(|x| cad.feature_name(*x)).collect() } else { cad.asm.as_ref().map(|a| a.a.made_by_plugin(f.id).iter().map(|c| a.a.comp_name(*c)).collect()).unwrap_or_default() };
        json!({"name": f.name, "plugin": f.plugin, "command": tool, "inputs": f.inputs, "suppressed": f.suppressed, "error": f.error, "warning": let_go_of(cad, f.id), "made": made})
    };
    features(cad).iter().map(one).collect()
}

/// The command that makes a feature, if its plugin is installed.
pub fn command_of(f: &PluginFeature) -> Option<(Plugin, PluginCommand)> {
    super::with_found(|all| {
        let p = all.plugins.iter().find(|p| p.manifest.name == f.plugin)?;
        let c = p.manifest.commands.iter().find(|c| c.id == f.command && c.is_feature())?;
        Some((p.clone(), c.clone()))
    })
}

// ---- from the tree ----

pub fn suppress(cad: &mut Cad, id: u32) {
    let Some(on) = get(cad, id).map(|f| !f.suppressed) else { return };
    cad.checkpoint();
    if cad.in_assembly() && let Some(a) = &mut cad.asm {
        a.a.suppress_plugin_feature(id, on);
    } else {
        for f in cad.doc.made_by_plugin(id) {
            if let Some(f) = cad.doc.get_mut(f) {
                f.suppressed = on;
            }
        }
        if let Some(f) = cad.doc.plugin_features.iter_mut().find(|f| f.id == id) {
            f.suppressed = on;
        }
    }
    cad.selection.clear();
    cad.hover = None;
    cad.needs_rebuild = true;
}

pub fn rename(cad: &mut Cad, id: u32, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || get(cad, id).is_none_or(|f| f.name == name) {
        return Ok(());
    }
    if features(cad).iter().any(|f| f.id != id && f.name.eq_ignore_ascii_case(name)) {
        return Err(format!("There is already a {name}."));
    }
    cad.checkpoint();
    if let Some(f) = features_mut(cad).iter_mut().find(|f| f.id == id) {
        f.name = name.into();
    }
    if !cad.in_assembly() && let Some(f) = cad.doc.folders.iter_mut().find(|f| f.plugin == Some(id)) {
        f.name = name.into();
    }
    Ok(())
}

pub fn delete(cad: &mut Cad, id: u32) {
    if cad.in_assembly() {
        cad.checkpoint();
        if let Some(a) = &mut cad.asm {
            a.a.delete_plugin_feature(id);
            a.a.clean_studies();
        }
        cad.selection.clear();
        cad.hover = None;
        cad.needs_rebuild = true;
    } else {
        let made = cad.doc.made_by_plugin(id);
        crate::commands::delete_features_with(cad, &made, true, false);
        cad.doc.tidy_folders();
    }
}

// ---- inputs kept ----

fn numbers(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    (a.len() == 3).then(|| Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))).flatten()
}

/// The component a pick is on, if the feature `id` does not make it itself.
fn elsewhere<'a>(cad: &'a Cad, id: u32, v: &Value) -> Option<&'a mendy_document::assembly::Component> {
    let c = cad.asm.as_ref().filter(|_| cad.in_assembly())?.a.comp(v["on"]["id"].as_u64()? as u32)?;
    c.tag.as_ref().is_none_or(|t| t.feature != Some(id)).then_some(c)
}

/// The inputs to keep: where the plugin's answer has the points that went
/// along with what it made (`"inputs"` of an `"edit"`: as many places as
/// there are points), they are there now. Those on other components are not
/// the plugin's to move. One that only follows (`follows`) still says what
/// it was on when that is gone, for `let_go`.
pub fn kept(cad: &Cad, id: u32, inputs: &Map<String, Value>, edit: &Value, follows: bool) -> Map<String, Value> {
    let mut out = inputs.clone();
    for (k, now) in edit["inputs"].as_object().into_iter().flatten() {
        let (Some(Value::Array(list)), Some(now)) = (out.get_mut(k), now.as_array()) else { continue };
        if list.len() != now.len() {
            continue;
        }
        for (v, at) in list.iter_mut().zip(now) {
            // On this port of that component, which was not said.
            if let (Some(on), Some(name)) = (at["on"]["id"].as_u64(), at["on"]["port"].as_str()) {
                if let Some(s) = points::port(cad, on as u32, name).filter(|s| s.comp.is_some_and(|c| !as_open(Some(id), || makes(cad, c)))) {
                    *v = s.value(cad);
                }
                continue;
            }
            if v["point"].is_array() && numbers(at).is_some() && elsewhere(cad, id, v).is_none() {
                v["point"] = at.clone();
                let gone = v["on"]["id"].as_u64().is_some_and(|c| cad.asm.as_ref().is_some_and(|a| a.a.comp(c as u32).is_none()));
                if !(follows && gone) {
                    v.as_object_mut().map(|o| o.remove("on"));
                }
            }
        }
    }
    // Accepted as it is, a point is no longer on what was deleted.
    if let Some(a) = cad.asm.as_ref().filter(|_| !follows && cad.in_assembly()) {
        for v in out.values_mut().filter_map(Value::as_array_mut).flatten() {
            if v["point"].is_array() && v["on"]["id"].as_u64().is_some_and(|c| a.a.comp(c as u32).is_none()) {
                v.as_object_mut().map(|o| ["on", "component", "port"].map(|k| o.remove(k)));
            }
        }
    }
    out
}

/// The inputs of a feature where the components they were picked on are
/// now, and whether that is elsewhere. The corners of a path in the open go
/// along, so that its lines keep their directions. What is on a component the
/// feature `id` makes itself stays: that one follows it, not it that one.
pub fn anchored(cad: &Cad, cmd: &PluginCommand, id: u32, inputs: &Map<String, Value>) -> (Map<String, Value>, bool) {
    let mut out = inputs.clone();
    let mut moved = false;
    for i in cmd.inputs.iter().filter(|i| i.picked()) {
        let Some(Value::Array(list)) = out.get_mut(&i.id) else { continue };
        let old: Vec<Option<DVec3>> = list.iter().map(|v| numbers(&v["point"])).collect();
        let on = |v: &Value| elsewhere(cad, id, v);
        let mut new = old.clone();
        let mut held = vec![false; list.len()];
        for (n, v) in list.iter().enumerate() {
            if let (Some(_), Some(at)) = (on(v), edit::place(cad, v)) {
                (new[n], held[n]) = (Some(at), true);
            }
        }
        if i.kind == "points" && i.path && old.iter().all(Option::is_some) {
            let old: Vec<DVec3> = old.iter().flatten().copied().collect();
            let first = held.iter().position(|h| *h);
            let last = held.iter().rposition(|h| *h);
            for (from, back) in [(first, false), (last, true)] {
                let Some(mut n) = from else { continue };
                let mut by = new[n].unwrap_or_default() - old[n];
                loop {
                    let Some(k) = (if back { n.checked_sub(1) } else { Some(n + 1) }).filter(|k| *k < old.len() && !held[*k]) else { break };
                    // What the line's length does not take up.
                    let along = (old[k] - old[n]).try_normalize().unwrap_or_default();
                    by -= along * by.dot(along);
                    new[k] = new[k].map(|p| p + by);
                    n = k;
                }
            }
        }
        for (n, v) in list.iter_mut().enumerate() {
            let (Some(a), Some(b)) = (old[n], new[n]) else { continue };
            let turn = on(v).and_then(|_| edit::facing(cad, v));
            if a.distance(b) > 1e-4 {
                moved = true;
                v["point"] = points::xyz(b);
            }
            if let Some(now) = turn {
                if numbers(&v["direction"]).is_none_or(|was| was.distance(now) > 1e-5) {
                    moved = true;
                    v["direction"] = points::xyz(now);
                }
            }
        }
    }
    (out, moved)
}

/// The same request to the plugin? Where things are is compared to a
/// hundredth: what was built again is the same to the last digits only.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() < 1e-6,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| if p["kind"].is_string() { same_pick(p, q) } else { same(p, q) }),
        (Value::Object(x), Value::Object(y)) => same_map(x, y),
        _ => a == b,
    }
}

fn same_pick(a: &Value, b: &Value) -> bool {
    let near = |x: &Value, y: &Value| match (numbers(x), numbers(y)) {
        (Some(p), Some(q)) => p.distance(q) < 1e-2,
        (None, None) => true,
        _ => false,
    };
    a["kind"] == b["kind"] && a["item"] == b["item"] && a["on"]["id"] == b["on"]["id"] && near(&a["point"], &b["point"]) && near(&a["direction"], &b["direction"]) && (a["point"].is_array() || a["name"] == b["name"])
}

fn same_map(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
}

// ---- the PropertyManager ----

/// The request for a feature: what every one carries, its inputs, and what
/// the plugin kept with it.
pub fn request(cad: &Cad, kernel: &mendy_kernel::Kernel, plugin: &Plugin, cmd: &PluginCommand, id: Option<u32>, inputs: &Map<String, Value>, work: &std::path::Path) -> Result<Value, String> {
    let mut r = super::request(cad, kernel, plugin, &cmd.id, cmd.format()?, work, cmd.edits)?;
    r["inputs"] = Value::Object(inputs.clone());
    if cmd.is_feature() {
        let f = id.and_then(|id| get(cad, id));
        r["feature"] = match f {
            Some(f) => json!({"id": f.id, "name": f.name, "new": false}),
            None => json!({"name": mendy_document::plugin::free_name(features(cad), &cmd.feature), "new": true}),
        };
        r["data"] = f.map(|f| f.data.clone()).unwrap_or_default();
    }
    Ok(r)
}

fn blocked(cad: &Cad) -> bool {
    cad.lent || cad.loading.is_some() || cad.sketch.is_some() || cad.pm.is_some() || crate::sketch3d::active(cad) || cad.asm.as_ref().is_some_and(|a| cad.in_assembly() && (a.busy() || a.dragging() || a.in_motion()))
}

/// Opens the PropertyManager of a command: for a new feature, or for one
/// that is there.
pub(super) fn begin(cad: &mut Cad, plugin: &Plugin, cmd: &PluginCommand, given: Option<Map<String, Value>>, id: Option<u32>, more: More) {
    if open() || blocked(cad) || super::busy() {
        cad.set_status("Finish the current sketch or command first.");
        return;
    }
    if !cmd.edits.fits(cad) {
        cad.set_status(format!("{}: open {} in front first.", cmd.title, cmd.edits.what()));
        return;
    }
    for i in &cmd.inputs {
        for (name, file) in &i.option_files {
            mendy_document::text::add_font(name, plugin.dir.join(file));
        }
    }
    let feature = id.and_then(|id| get(cad, id)).cloned();
    let mut values = given.unwrap_or_default();
    if let Some(f) = &feature {
        values = f.inputs.as_object().map(|o| anchored(cad, cmd, f.id, o).0).unwrap_or_default();
    }
    if let Some((i, point)) = &more {
        if let Value::Array(a) = values.entry(i.clone()).or_insert_with(|| json!([])) {
            a.push(point.clone());
        }
    }
    for i in cmd.inputs.iter().filter(|i| !i.group()) {
        values.entry(i.id.clone()).or_insert_with(|| if feature.is_some() { i.absent() } else { i.first() });
    }
    if cmd.is_feature() {
        let dirty = cad.dirty_file;
        if cad.in_assembly() {
            if let Some(a) = &mut cad.asm {
                let held = a.hold();
                a.outside = Some((held, dirty));
            }
        } else {
            cad.plugin_hold = Some(Box::new(Held { doc: cad.doc.clone(), dirty }));
            // As it was before the feature: what it was picked on is there.
            if let Some(at) = id.and_then(|id| cad.doc.made_by_plugin(id).iter().filter_map(|f| cad.doc.index_of(*f)).min()) {
                cad.doc.rollback = Some(at);
                cad.needs_rebuild = true;
            }
        }
    }
    let mut picks = Picks::default();
    let first = cmd.inputs.iter().find(|i| i.picked() && i.shown(&values));
    if let Some(i) = first.filter(|_| feature.is_none()) {
        // What is given already is found again as the picks of a kept one are.
        let given = values.get(&i.id).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        if i.kind == "selection" && !given {
            let now = cad.selection.iter().filter_map(|s| edit::taken(cad, &i.filters, s)).collect();
            picks.sels.insert(i.id.clone(), now);
        }
    }
    picks.unfold = if more.is_some() { 3 } else { 0 };
    picks.active = more.map(|m| m.0).or(first.map(|i| i.id.clone()));
    if feature.is_some() {
        cad.selection.clear();
    }
    let title = feature.as_ref().map_or(cmd.title.clone(), |f| f.name.clone());
    let sent = super::sent(cmd, &values);
    // One opened to be edited is there already, as it says.
    let lost = feature.as_ref().and_then(|f| let_go_of(cad, f.id));
    let there = cad.in_assembly() && lost.is_none() && feature.as_ref().is_some_and(|f| f.error.is_none() && f.inputs.as_object().is_some_and(|o| same_map(o, &sent)));
    let s = Session {
        plugin: plugin.clone(),
        cmd: cmd.clone(),
        id,
        editing: feature.is_some(),
        title,
        values,
        picks,
        run: None,
        tried: there.then(|| sent.clone()),
        made: there,
        last: sent,
        since: Instant::now(),
        message: String::new(),
        error: feature.and_then(|f| f.error).or(lost),
        ok: false,
        cancel: false,
    };
    CURRENT.set(id);
    IS_OPEN.set(true);
    cad.left_tree = false;
    // Picks are found again once the model is as it is shown.
    if s.editing {
        cad.needs_rebuild = true;
    }
    SESSION.with(|x| *x.borrow_mut() = Some(s));
}

/// A part being edited by a plugin's PropertyManager is as it was before:
/// something else was started.
pub fn leave(cad: &mut Cad) {
    if let Some(h) = cad.plugin_hold.take() {
        (cad.doc, cad.dirty_file) = (h.doc, h.dirty);
        cad.needs_rebuild = true;
    }
}

pub fn system(cad: &mut Cad, kernel: &mut KernelRes) {
    if let Some((id, more)) = EDIT.take() {
        match get(cad, id).cloned() {
            Some(f) => match command_of(&f) {
                Some((p, c)) if super::grants::ensure(&p, super::grants::Then::Edit { id }) => begin(cad, &p, &c, None, Some(id), more),
                Some(_) => {}
                None => cad.set_status(format!("{} was made by the plugin {}, which is not installed. What it made stays as it is.", f.name, f.plugin)),
            },
            None => {}
        }
    }
    let Some(mut s) = SESSION.with(|x| x.borrow_mut().take()) else { return };
    if step(&mut s, cad, kernel) {
        SESSION.with(|x| *x.borrow_mut() = Some(s));
        return;
    }
    if let Some(r) = s.run.take() {
        r.running.cancel();
        let _ = std::fs::remove_dir_all(&r.work);
    }
    CURRENT.set(None);
    IS_OPEN.set(false);
    cad.points = None;
    cad.selection.clear();
    crate::platform::wake();
}

/// One look at the open one. False: it closes.
fn step(s: &mut Session, cad: &mut Cad, kernel: &mut KernelRes) -> bool {
    let feature = s.cmd.is_feature();
    let asm = cad.in_assembly();
    // Something else took its place: what it held was given back.
    let held = !feature || if asm { cad.asm.as_ref().is_some_and(|a| a.outside.is_some()) } else { cad.plugin_hold.is_some() };
    if !held || cad.home || cad.in_drawing || cad.pm.is_some() || cad.sketch.is_some() || !s.cmd.edits.fits(cad) {
        leave(cad);
        return false;
    }
    if s.cancel {
        if asm {
            crate::assembly::cancel(cad);
        }
        leave(cad);
        cad.set_status("");
        return false;
    }
    if cad.lent || cad.loading.is_some() || cad.needs_rebuild {
        return true;
    }
    s.find_picks(cad);
    if s.picks.missing(&s.cmd.inputs, &s.values).is_some() {
        s.ok = false;
        return true;
    }
    let mut now = super::sent(&s.cmd, &s.values);
    if !feature {
        if s.ok {
            super::finish_docked(&s.plugin, &s.cmd, s.values.clone(), now);
            return false;
        }
        return true;
    }
    let mut answered = None;
    if let Some(r) = &s.run {
        r.running.pump(cad, &mut kernel.0);
        answered = match r.running.said().done {
            Some(d) => Some(d),
            None if r.start.elapsed() > LONGEST => Some(Err("It did not answer.".into())),
            None => None,
        };
        if answered.is_none() {
            return true;
        }
    }
    if let (Some(d), Some(r)) = (answered, s.run.take()) {
        r.running.cancel();
        let _ = std::fs::remove_dir_all(&r.work);
        // Changed meanwhile: only the answer to the present values counts.
        if same_map(&r.sent, &now) {
            match d.and_then(|d| apply(s, cad, kernel, &r.sent, &d.edit.clone().unwrap_or_else(|| json!({}))).map(|()| d.message)) {
                Ok(m) => (s.made, s.error, s.message) = (true, None, if m == "Done." { String::new() } else { m }),
                Err(e) => (s.made, s.error, s.ok) = (false, Some(e.trim_end_matches("\nNothing was changed.").to_string()), false),
            }
            crate::platform::wake();
        } else {
            s.tried = None;
        }
    }
    // Not while one of the points is dragged.
    let made = s.made && s.tried.as_ref().is_some_and(|t| same_map(t, &now));
    if made && cad.points.as_ref().is_none_or(|p| !p.dragged()) && s.settle(cad) {
        now = super::sent(&s.cmd, &s.values);
        s.tried = Some(now.clone());
    }
    let current = s.tried.as_ref().is_some_and(|t| same_map(t, &now));
    if s.ok && current {
        if !s.made {
            s.ok = false;
            return true;
        }
        if asm && let Some(a) = &mut cad.asm && let Some((held, dirty)) = a.outside.take() {
            cad.dirty_file = a.commit_held(held, false) || dirty;
        }
        cad.plugin_hold = None;
        super::remember(&s.plugin, &s.cmd, &s.values);
        cad.set_status(if s.message.is_empty() { String::new() } else { format!("{}: {}", s.title, s.message) });
        return false;
    }
    if current || !(s.ok || asm && s.since.elapsed() > REST) {
        if !current && asm {
            crate::platform::wake();
        }
        return true;
    }
    s.tried = Some(now.clone());
    s.made = false;
    let work = super::work_dir();
    let run = work.and_then(|work| {
        let r = request(cad, &kernel.0, &s.plugin, &s.cmd, s.id, &now, &work)?;
        Ok(Run { running: super::start_asking(&s.plugin, &r, &work, s.cmd.asks)?, work, sent: now, start: Instant::now() })
    });
    match run {
        Ok(r) => s.run = Some(r),
        Err(e) => (s.error, s.ok) = (Some(e), false),
    }
    true
}

fn apply(s: &mut Session, cad: &mut Cad, kernel: &mut KernelRes, sent: &Map<String, Value>, edit: &Value) -> Result<(), String> {
    let (name, dir) = (s.plugin.manifest.name.clone(), s.plugin.dir.clone());
    let by = edit::By::new(&name, &dir, s.cmd.edits);
    let want = edit::Want { id: s.id, command: &s.cmd.id, base: &s.cmd.feature, inputs: sent };
    if !cad.in_assembly() {
        // From the whole part, not as it is rolled back for picking.
        let rolled = (cad.doc.rollback, cad.dirty_file);
        if let Some(h) = &cad.plugin_hold {
            (cad.doc, cad.dirty_file) = (h.doc.clone(), h.dirty);
        }
        let r = edit::apply_feature(cad, &mut kernel.0, &by, edit, &want, false);
        if r.is_err() {
            (cad.doc.rollback, cad.dirty_file) = rolled;
            cad.needs_rebuild = true;
        }
        return r.map(|_| ());
    }
    let (id, _) = edit::apply_feature(cad, &mut kernel.0, &by, edit, &want, false)?;
    s.id = Some(id);
    CURRENT.set(Some(id));
    // The faces and edges picked have other numbers now.
    s.picks.restore(cad, &s.cmd.inputs, &s.values);
    Ok(())
}

impl Session {
    /// What its values say is picked, found in the model as it is shown;
    /// before the panel reads the picks back into the values.
    fn find_picks(&mut self, cad: &mut Cad) {
        let held = |i: &Input| i.picked() && self.values.get(&i.id).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        if self.picks.sels.is_empty() && self.picks.points.is_empty() && self.cmd.inputs.iter().any(held) {
            self.picks.restore(cad, &self.cmd.inputs, &self.values);
        }
    }
}

impl Session {
    /// The points are shown where the plugin has them now: on the port it
    /// found on a part that was clicked anywhere, or in the middle of the
    /// pipe. Whether any was elsewhere.
    fn settle(&mut self, cad: &mut Cad) -> bool {
        let Some(f) = self.id.and_then(|id| get(cad, id)) else { return false };
        let mut any = false;
        for i in self.cmd.inputs.iter().filter(|i| i.kind == "points") {
            let (Some(Value::Array(list)), Some(now)) = (self.values.get_mut(&i.id), f.inputs[&i.id].as_array()) else { continue };
            for (v, now) in list.iter_mut().zip(now) {
                let port = now["on"]["port"].is_string() && (v["on"]["port"] != now["on"]["port"] || v["on"]["id"] != now["on"]["id"]);
                let off = numbers(&v["point"]).zip(numbers(&now["point"])).is_some_and(|(a, b)| a.distance(b) > 1e-3);
                if port || off {
                    *v = now.clone();
                    any = true;
                }
            }
        }
        if any {
            self.picks.restore(cad, &self.cmd.inputs, &self.values);
        }
        any
    }
}

/// Sets a value of the open one, as typing it does.
#[cfg(test)]
pub fn set_for_tests(id: &str, v: Value) {
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.values.insert(id.into(), v);
            s.since = Instant::now() - REST;
        }
    });
}

#[cfg(test)]
pub fn error_for_tests() -> Option<String> {
    SESSION.with(|s| s.borrow().as_ref().and_then(|s| s.error.clone()))
}

/// Draws the open one, in the left panel.
pub fn panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut s) = SESSION.with(|x| x.borrow_mut().take()) else { return };
    let name = if s.cmd.icon.is_empty() { &s.plugin.manifest.icon } else { &s.cmd.icon };
    let builtin = super::builtin_icon(name);
    let top = ui.cursor().min;
    let (mut ok, mut no) = crate::ui::pm_header(ui, &s.title, builtin.unwrap_or(crate::icons::Icon::Options));
    if builtin.is_none() && !name.is_empty() {
        // The plugin's own picture over the stand-in.
        let r = egui::Rect::from_center_size(top + egui::vec2(18.0, 15.0), egui::Vec2::splat(20.0));
        if let Some(t) = super::picture(ui.ctx(), &s.plugin.dir, name) {
            ui.painter().rect_filled(r, 0.0, crate::ui::HEADER_BG);
            egui::Image::new(&t).paint_at(ui, r);
        }
    }
    let missing = s.picks.missing(&s.cmd.inputs, &s.values).map(|(i, n)| format!("Pick {n} or more for {}.", if i.label.is_empty() { &i.id } else { &i.label }));
    ui.add_space(4.0);
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
        if let Some(e) = &s.error {
            ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(190, 40, 30)));
        } else if let Some(m) = &missing {
            ui.label(egui::RichText::new(m).weak());
        } else if !s.message.is_empty() {
            ui.label(egui::RichText::new(&s.message).weak());
        }
        if s.run.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Making it…").weak());
            });
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        ui.add_space(2.0);
    });
    if !cad.needs_rebuild && !cad.lent {
        s.find_picks(cad);
        s.picks.sync(cad, &s.cmd.inputs, &mut s.values);
    }
    super::docked_width(Some(ui.available_width()));
    super::fields(ui, &s.plugin.dir, &s.cmd.inputs, &mut s.values, &mut s.picks);
    super::docked_width(None);
    s.picks.after(cad);
    if !s.cmd.about.is_empty() {
        crate::ui::group_opt(ui, "About", |ui| {
            ui.label(egui::RichText::new(&s.cmd.about).weak());
            ui.label(egui::RichText::new(format!("Plugin: {}", s.plugin.manifest.name)).weak().size(11.0));
        });
    }
    let now = super::sent(&s.cmd, &s.values);
    if !same_map(&now, &s.last) {
        (s.last, s.since) = (now, Instant::now());
        ui.ctx().request_repaint_after(REST);
    }
    // Typing a number ends with Enter, too.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    ui.input(|i| {
        ok |= !typing && i.key_pressed(egui::Key::Enter);
        no |= !typing && i.key_pressed(egui::Key::Escape);
    });
    if let (true, Some(m)) = (ok, &missing) {
        cad.set_status(m.clone());
    }
    s.ok |= ok && missing.is_none();
    s.cancel |= no;
    SESSION.with(|x| *x.borrow_mut() = Some(s));
}

/// The picks a PropertyManager holds, found again from its values.
impl Picks {
    pub(super) fn restore(&mut self, cad: &mut Cad, inputs: &[Input], values: &Map<String, Value>) {
        self.clicks.clear();
        for i in inputs.iter().filter(|i| i.picked()) {
            let list = values.get(&i.id).and_then(Value::as_array).cloned().unwrap_or_default();
            if i.kind == "points" {
                let spots: Vec<points::Spot> = list.iter().filter_map(|v| points::Spot::kept(cad, v)).collect();
                if let Some(p) = cad.points.as_mut().filter(|p| p.owner == i.id) {
                    p.spots.clone_from(&spots);
                }
                self.points.insert(i.id.clone(), spots);
                continue;
            }
            let mut sels = vec![];
            for v in &list {
                let Some(s) = edit::find(cad, v) else { continue };
                if let (crate::state::Sel::Face(_), Some(p)) = (s, edit::place(cad, v)) {
                    self.clicks.push((s, p));
                }
                sels.push(s);
            }
            if self.active.as_ref() == Some(&i.id) {
                cad.selection.clone_from(&sels);
            }
            self.sels.insert(i.id.clone(), sels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #74: which of the points in a changed list are the same ones.
    #[test]
    fn points_of_a_changed_list_are_known_again() {
        let at = |l: &[f64]| -> Vec<Option<DVec3>> { l.iter().map(|x| Some(DVec3::X * *x)).collect() };
        let pair = |a: &[f64], b: &[f64]| paired(&at(a), &at(b));
        // One taken out, put between, moved; two in the other order.
        assert_eq!(pair(&[3.0, 6.0, 8.0], &[6.0, 8.0]), [None, Some(0), Some(1)]);
        assert_eq!(pair(&[3.0, 6.0], &[3.0, 4.0, 6.0]), [Some(0), Some(2)]);
        assert_eq!(pair(&[3.0, 6.0], &[3.0, 7.0]), [Some(0), Some(1)]);
        assert_eq!(pair(&[3.0, 6.0], &[6.0, 3.0]), [Some(1), Some(0)]);
        // One taken out and another moved at once: the nearest.
        assert_eq!(pair(&[1.0, 3.0, 6.0], &[3.0, 6.5]), [None, Some(0), Some(1)]);
        assert_eq!(pair(&[1.0], &[]), [None]);
        assert_eq!(numbered("valve12in", "valve"), Some((11, "in")));
        assert!(numbered("valve0", "valve").is_none() && numbered("valves", "valve").is_none() && numbered("tee1", "valve").is_none());
    }
}
