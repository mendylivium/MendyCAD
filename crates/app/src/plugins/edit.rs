//! A plugin that changes what is open: its answer `"edit": {"steps": [...]}`
//! is made with Mendy's modelling commands, as the AI uses them, as one step
//! to undo; if a step fails, everything is left as it was. In an assembly
//! the steps place, mate and remove components, and make parts that live in
//! the assembly; what a plugin made it finds again by a tag. `"data"` is
//! kept in the document for the plugin's next request. And what the user
//! picks for it: faces, edges, bodies, features, planes and components, sent
//! as what they are and a point on them, which the steps can pick them by
//! again.

use std::cell::RefCell;
use std::path::Path;

use bevy::math::{DMat3, DQuat, DVec3, EulerRot};
use mendy_document::assembly::{PluginTag, Pose};
use mendy_document::plugin::{PluginFeature, Port, free_name};
use mendy_document::{FeatureId, FeatureKind, StdPlane};
use serde_json::{Value, json};

use crate::state::{Cad, Sel};

/// What the commands or panels of a plugin may change: `"edits": true` (a
/// part), `"part"`, `"assembly"` or a list of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edits {
    pub part: bool,
    pub assembly: bool,
}

impl<'de> serde::Deserialize<'de> for Edits {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut e = Edits::default();
        let v = Value::deserialize(d)?;
        let mut add = |v: &Value| match v.as_str() {
            Some("part") => {
                e.part = true;
                true
            }
            Some("assembly") => {
                e.assembly = true;
                true
            }
            _ => false,
        };
        let ok = match &v {
            Value::Bool(b) => {
                e.part = *b;
                true
            }
            Value::Array(a) => a.iter().all(add),
            v => add(v),
        };
        if ok { Ok(e) } else { Err(serde::de::Error::custom("\"edits\" is true, \"part\", \"assembly\" or [\"part\", \"assembly\"]")) }
    }
}

impl Edits {
    pub fn any(self) -> bool {
        self.part || self.assembly
    }

    /// Is what is in front something it changes?
    pub fn fits(self, cad: &Cad) -> bool {
        !cad.home && !cad.in_drawing && if cad.in_assembly() { self.assembly } else { self.part }
    }

    pub fn what(self) -> &'static str {
        match (self.part, self.assembly) {
            (true, true) => "a part or an assembly",
            (false, true) => "an assembly",
            _ => "a part",
        }
    }
}

/// Whose change it is.
pub struct By<'a> {
    pub plugin: &'a str,
    /// Its folder: parts it brings are named from there.
    pub dir: &'a Path,
    pub edits: Edits,
    /// The plugin feature being made: only what is its own is changed.
    pub feature: Option<u32>,
    /// The components it made or kept this time.
    touched: RefCell<Vec<u32>>,
    /// The files it inserted in this edit, and the part each became.
    read: RefCell<std::collections::HashMap<std::path::PathBuf, u32>>,
    /// Whether components were put down since the assembly was last built.
    unbuilt: std::cell::Cell<bool>,
}

impl<'a> By<'a> {
    pub fn new(plugin: &'a str, dir: &'a Path, edits: Edits) -> By<'a> {
        By { plugin, dir, edits, feature: None, touched: RefCell::default(), read: RefCell::default(), unbuilt: Default::default() }
    }
}

/// A plugin feature to be made, or made again.
pub struct Want<'a> {
    pub id: Option<u32>,
    pub command: &'a str,
    /// Its name in the tree, before a number.
    pub base: &'a str,
    pub inputs: &'a serde_json::Map<String, Value>,
}

/// What a plugin may do to the open part: modelling, not files or documents.
pub fn allowed(tool: &str) -> bool {
    super::PART_TOOLS.contains(&tool) || matches!(tool, "set_ports" | "delete_feature" | "repair_sketch" | "set_configurations")
}

/// What it may do to the open assembly: the first two are plugins' own.
const ASSEMBLY_TOOLS: &[&str] = &["make_component", "clear_components", "insert_component", "move_component", "delete_component", "add_mate", "delete_mate", "insert_hardware", "smart_fasteners"];

/// The most a plugin may keep in a document.
const DATA: usize = 4 << 20;

/// What was changed, for the user.
pub fn told(cad: &Cad, steps: usize) -> String {
    let what = if cad.in_assembly() { "assembly" } else { "part" };
    if steps == 0 { format!("What it keeps in the {what} was changed.") } else { format!("The {what} was changed: {}, one Undo.", super::steps(steps)) }
}

/// An answer's `"edit"` made in what is in front, as one step to undo. Gives
/// how many steps were made; on an error nothing is changed. `follows`: it
/// belongs to the change the user just made, and is undone with it.
pub fn apply(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, edit: &Value, follows: bool) -> Result<usize, String> {
    let (steps, data) = check(cad, kernel, by, edit, false)?;
    if cad.in_assembly() { in_assembly(cad, kernel, by, &steps, data, follows, None)? } else { in_part(cad, kernel, by, &steps, data)? }
    Ok(steps.len())
}

/// The same, for a plugin feature: what it made before and does not make
/// now goes, the rest is moved or made again. Its number, and how many
/// steps there were.
pub fn apply_feature(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, edit: &Value, want: &Want, follows: bool) -> Result<(u32, usize), String> {
    // While its PropertyManager is open, all of it is one step.
    let outside = cad.asm.as_mut().and_then(|a| a.outside.take());
    let r = check(cad, kernel, by, edit, true).and_then(|(steps, data)| {
        let data = data.unwrap_or(&Value::Null);
        let id = if cad.in_assembly() {
            let id = begin(cad, by, want)?;
            // What only went along has its numbers still.
            let numbers = if follows { vec![] } else { super::feature::numbers_of(cad, id.0, want.inputs) };
            let inputs = super::feature::kept(cad, id.0, want.inputs, edit, follows);
            let want = &Want { inputs: &inputs, ..*want };
            in_assembly(cad, kernel, &By { feature: Some(id.0), touched: RefCell::default(), read: RefCell::default(), unbuilt: Default::default(), ..*by }, &steps, Some(data), follows, Some((want, id.1, numbers)))?;
            id.0
        } else {
            feature_in_part(cad, kernel, by, &steps, data, want)?
        };
        Ok((id, steps.len()))
    });
    if let Some(a) = &mut cad.asm {
        a.outside = outside;
    }
    r
}

/// Whether an answer may be made in what is in front: its steps and data.
/// Only a feature may add a port, which goes with it.
fn check<'v>(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, edit: &'v Value, feature: bool) -> Result<(Vec<Value>, Option<&'v Value>), String> {
    if !by.edits.fits(cad) {
        return Err(format!("It changes {}: open one in front, then run it again.", by.edits.what()));
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.asm.as_ref().is_some_and(|a| cad.in_assembly() && (a.busy() || a.dragging() || a.in_motion())) {
        return Err("Finish the current sketch or command first, then run it again.".into());
    }
    let steps = edit["steps"].as_array().cloned().unwrap_or_default();
    let asm = cad.in_assembly();
    let may = |t: &str| if asm { ASSEMBLY_TOOLS.contains(&t) } else { allowed(t) || feature && t == "add_port" };
    if let Some(at) = steps.iter().position(|s| !may(s["tool"].as_str().unwrap_or_default())) {
        return Err(format!("Step {} ({}): a plugin may not use this command {}. Nothing was changed.", at + 1, steps[at]["tool"].as_str().unwrap_or("no tool"), if asm { "in an assembly" } else { "in a part" }));
    }
    let data = edit.get("data");
    if data.is_some_and(|d| d.to_string().len() > DATA) {
        return Err(format!("It wants to keep more than {} MB in the file. Nothing was changed.", DATA >> 20));
    }
    if cad.needs_rebuild {
        crate::commands::rebuild(cad, kernel);
    }
    Ok((steps, data))
}

/// The number a feature in the assembly has or will have, and its name.
fn begin(cad: &Cad, by: &By, want: &Want) -> Result<(u32, String), String> {
    let a = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
    match want.id {
        Some(id) => {
            let f = a.plugin_feature(id).filter(|f| f.plugin == by.plugin).ok_or("The feature is no longer there.")?;
            Ok((id, f.name.clone()))
        }
        None => Ok((a.next_id, free_name(&a.plugin_features, want.base))),
    }
}

/// What a plugin keeps in a document: put in, or with null taken out.
fn keep(all: &mut std::collections::BTreeMap<String, Value>, plugin: &str, data: Option<&Value>) {
    match data {
        None => {}
        Some(Value::Null) => {
            all.remove(plugin);
        }
        Some(d) => {
            all.insert(plugin.to_string(), d.clone());
        }
    }
}

fn args_of(step: &Value) -> Value {
    if step["args"].is_null() { json!({}) } else { step["args"].clone() }
}

fn failed(at: usize, tool: &str, why: &str) -> String {
    format!("Step {} ({tool}) could not be made: {why}\nNothing was changed.", at + 1)
}

fn done(v: Value) -> Result<(), String> {
    if v.get("isError").is_some() { Err(v["content"][0]["text"].as_str().unwrap_or("it failed").to_string()) } else { Ok(()) }
}

fn in_part(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, steps: &[Value], data: Option<&Value>) -> Result<(), String> {
    // Room for the steps: the oldest go first, as they would anyway.
    while cad.undo.len() > 150 {
        cad.undo.pop_front();
    }
    let (doc, undo, redo, dirty) = (cad.doc.clone(), cad.undo.len(), cad.redo.clone(), cad.dirty_file);
    for (at, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().unwrap_or_default();
        if let Err(why) = done(super::mcp::perform(cad, kernel, tool, &args_of(step))) {
            cad.doc = doc;
            cad.undo.truncate(undo);
            cad.redo = redo;
            cad.dirty_file = dirty;
            cad.needs_rebuild = true;
            crate::commands::rebuild(cad, kernel);
            return Err(failed(at, tool, &why));
        }
    }
    keep(&mut cad.doc.plugin_data, by.plugin, data);
    // One step to undo: back to the part as it was before the first.
    cad.undo.truncate(undo);
    if cad.doc != doc {
        cad.undo.push_back(doc);
        cad.redo.clear();
        cad.dirty_file = true;
    }
    Ok(())
}

fn in_assembly(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, steps: &[Value], data: Option<&Value>, follows: bool, want: Option<(&Want, String, super::feature::Numbers)>) -> Result<(), String> {
    let dirty = cad.dirty_file;
    let Some(asm) = cad.asm.as_mut() else { return Err("No assembly is open.".into()) };
    let held = asm.hold();
    let ids = |a: &mendy_document::assembly::Assembly| a.comps.iter().map(|c| c.id).collect::<Vec<_>>();
    if let (Some((w, name, numbers)), Some(id)) = (&want, by.feature) {
        super::feature::renumber(&mut asm.a, id, numbers);
        if w.id.is_none() {
            asm.a.new_id();
            asm.a.plugin_features.push(PluginFeature { id, plugin: by.plugin.into(), command: w.command.into(), name: name.clone(), ..Default::default() });
        }
        // Its mates are made again; so is what has no tag to know it by.
        let old = asm.a.plugin_features.iter_mut().find(|f| f.id == id).map(|f| std::mem::take(&mut f.mates)).unwrap_or_default();
        asm.a.mates.retain(|m| !old.contains(&m.id));
        let loose: Vec<u32> = asm.a.comps.iter().filter(|c| c.tag.as_ref().is_some_and(|t| t.feature == Some(id) && t.tag.is_empty())).map(|c| c.id).collect();
        for c in loose {
            asm.a.delete_comp(c);
        }
    }
    let new = steps.iter().filter(|s| s["tool"] == "make_component").filter_map(|s| {
        let a = &s["args"];
        Some((a["name"].as_str()?.trim().to_string(), a["steps"].as_array()?.clone()))
    });
    super::build_ahead(new.collect());
    let (mut known, mates) = (ids(&asm.a), asm.a.mates.iter().map(|m| m.id).collect::<Vec<_>>());
    let mut wrong = None;
    for (at, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().unwrap_or_default();
        if let Err(why) = assembly_step(cad, kernel, by, tool, args_of(step)) {
            wrong = Some(failed(at, tool, &why));
            break;
        }
        // What a feature places without a tag is its own, too.
        if let (Some(id), Some(asm)) = (by.feature, cad.asm.as_mut()) {
            for c in asm.a.comps.iter_mut().filter(|c| !known.contains(&c.id)) {
                c.tag.get_or_insert_with(|| PluginTag { plugin: by.plugin.into(), tag: String::new(), recipe: 0, feature: Some(id), color: None });
                by.touched.borrow_mut().push(c.id);
            }
            known = ids(&asm.a);
        }
    }
    let Some(asm) = cad.asm.as_mut() else { return Err("The assembly was closed.".into()) };
    if let Some(why) = wrong {
        asm.release(held);
        cad.dirty_file = dirty;
        cad.needs_rebuild = true;
        crate::commands::rebuild(cad, kernel);
        return Err(why);
    }
    if let (Some((w, ..)), Some(id)) = (&want, by.feature) {
        let kept = by.touched.borrow();
        let gone: Vec<u32> = asm.a.made_by_plugin(id).into_iter().filter(|c| !kept.contains(c)).collect();
        if !gone.is_empty() {
            for c in gone {
                asm.a.delete_comp(c);
            }
            asm.a.clean_studies();
            cad.selection.clear();
            cad.hover = None;
            cad.needs_rebuild = true;
        }
        let made = asm.a.mates.iter().map(|m| m.id).filter(|m| !mates.contains(m)).collect();
        if let Some(f) = asm.a.plugin_features.iter_mut().find(|f| f.id == id) {
            (f.inputs, f.data, f.error, f.mates) = (Value::Object(w.inputs.clone()), data.cloned().unwrap_or_default(), None, made);
            if f.suppressed {
                asm.a.suppress_plugin_feature(id, true);
            }
        }
    } else {
        keep(&mut asm.a.plugin_data, by.plugin, data);
    }
    let changed = asm.commit_held(held, follows);
    cad.dirty_file = dirty || changed;
    if cad.needs_rebuild {
        crate::commands::rebuild(cad, kernel);
    }
    Ok(())
}

/// The tools that change what is there: a feature's only on what it made.
const OWN_ONLY: &[&str] = &["edit_feature", "set_dimension", "rename_feature", "suppress_feature", "show_feature", "set_appearance"];

/// Names given in the steps of a feature, as they are in this part: another
/// feature of the plugin may have the same.
fn renamed(v: &mut Value, map: &[(String, String)]) {
    match v {
        Value::String(s) => {
            if let Some((_, to)) = map.iter().rev().find(|m| m.0 == *s) {
                *s = to.clone();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| renamed(x, map)),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| !matches!(k.as_str(), "entities" | "text" | "name")).for_each(|(_, x)| renamed(x, map)),
        _ => {}
    }
}

/// A plugin feature in a part: its features, in a folder of the tree. Made
/// again, they are where they were, with the numbers and names they had.
fn feature_in_part(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, steps: &[Value], data: &Value, want: &Want) -> Result<u32, String> {
    while cad.undo.len() > 150 {
        cad.undo.pop_front();
    }
    let (doc, undo, redo, dirty) = (cad.doc.clone(), cad.undo.len(), cad.redo.clone(), cad.dirty_file);
    let old: Vec<FeatureId> = want.id.map(|id| doc.made_by_plugin(id)).unwrap_or_default();
    if want.id.is_some_and(|id| !doc.plugin_features.iter().any(|f| f.id == id && f.plugin == by.plugin)) {
        return Err("The feature is no longer there.".into());
    }
    if let Some(at) = old.iter().filter_map(|id| doc.index_of(*id)).min() {
        cad.doc.features.retain(|f| !old.contains(&f.id));
        cad.doc.rollback = Some(at);
        cad.doc.reuse = old.iter().copied().collect();
        cad.needs_rebuild = true;
        crate::commands::rebuild(cad, kernel);
    }
    let there: Vec<FeatureId> = cad.doc.features.iter().map(|f| f.id).collect();
    let mine = |cad: &Cad| cad.doc.features.iter().filter(|f| !there.contains(&f.id)).map(|f| f.name.clone()).collect::<Vec<_>>();
    let mut map: Vec<(String, String)> = vec![];
    let mut new_ports: Vec<Port> = vec![];
    let mut wrong = None;
    for (at, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().unwrap_or_default();
        let mut a = args_of(step);
        renamed(&mut a, &map);
        if tool == "add_port" {
            match ports_of(&json!([a])) {
                Ok(p) => new_ports.extend(p),
                Err(why) => {
                    wrong = Some(failed(at, tool, &why));
                    break;
                }
            }
            continue;
        }
        let r = if OWN_ONLY.contains(&tool) {
            if let Some(n) = a.get_mut("name") {
                renamed(n, &map);
            }
            let on = a["feature"].as_str().or(a["name"].as_str()).unwrap_or_default();
            if mine(cad).iter().any(|n| n == on || on.ends_with(&format!("@{n}"))) { Ok(()) } else { Err(format!("a feature may change only what it made; {} is not.", if on.is_empty() { "that" } else { on })) }
        } else if !super::PART_TOOLS.contains(&tool) || tool == "set_equations" {
            Err("a feature may not use this command.".into())
        } else {
            if let Some(n) = a["name"].as_str().map(str::to_string) {
                let taken = |n: &str| cad.doc.features.iter().any(|f| f.name == n);
                if let Some(to) = (2..).map(|k| format!("{n} ({k})")).take_while(|_| taken(&n)).find(|x| !taken(x)) {
                    a["name"] = to.clone().into();
                    map.push((n, to));
                }
            }
            Ok(())
        };
        if let Err(why) = r.and_then(|()| done(super::mcp::perform(cad, kernel, tool, &a))) {
            wrong = Some(failed(at, tool, &why));
            break;
        }
    }
    let made: Vec<FeatureId> = cad.doc.features.iter().map(|f| f.id).filter(|id| !there.contains(id)).collect();
    if let Some(p) = new_ports.iter().find(|p| cad.doc.ports.iter().any(|q| q.name == p.name && (q.feature.is_none() || q.feature != want.id))) {
        wrong = wrong.or(Some(format!("There is already a port {}.", p.name)));
    }
    if wrong.is_none() && made.is_empty() {
        wrong = Some(if new_ports.is_empty() { "It made nothing in this part." } else { "It made nothing in this part for the port to go with." }.into());
    }
    cad.undo.truncate(undo);
    if let Some(why) = wrong {
        (cad.doc, cad.redo, cad.dirty_file, cad.needs_rebuild) = (doc, redo, dirty, true);
        crate::commands::rebuild(cad, kernel);
        return Err(why);
    }
    let d = &mut cad.doc;
    d.reuse.clear();
    // "Extrude7" that was "Extrude2" is that again.
    let plain = |n: &str, f: &mendy_document::Feature| n.strip_prefix(f.kind.base_name()).is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()));
    for id in made.iter().filter(|id| old.contains(id)) {
        if let (Some(was), Some(f)) = (doc.get(*id), d.get_mut(*id)) {
            if plain(&f.name, f) && plain(&was.name, f) {
                f.name.clone_from(&was.name);
            }
        }
    }
    if made.len() <= old.len() {
        d.counters.clone_from(&doc.counters);
    }
    d.rollback = doc.rollback.and_then(|r| doc.features.get(r)).and_then(|f| d.index_of(f.id));
    d.links.retain(|l| !old.contains(&l.key.feature) || made.contains(&l.key.feature));
    let id = want.id.unwrap_or_else(|| d.plugin_features.iter().map(|f| f.id).max().unwrap_or(0) + 1);
    d.ports.retain(|p| p.feature != Some(id));
    d.ports.extend(new_ports.into_iter().map(|p| Port { feature: Some(id), ..p }));
    let inputs = Value::Object(want.inputs.clone());
    match d.plugin_features.iter_mut().find(|f| f.id == id) {
        Some(f) => {
            (f.inputs, f.data, f.error) = (inputs, data.clone(), None);
            let off = f.suppressed;
            for id in &made {
                if let Some(f) = d.get_mut(*id).filter(|_| off) {
                    f.suppressed = true;
                }
            }
            if let Some(f) = d.folders.iter_mut().find(|f| f.plugin == Some(id)) {
                f.features = made;
            }
        }
        None => {
            let name = free_name(&d.plugin_features, want.base);
            d.plugin_features.push(PluginFeature { id, plugin: by.plugin.into(), command: want.command.into(), name: name.clone(), inputs, data: data.clone(), ..Default::default() });
            let k = d.add_folder(&made);
            (d.folders[k].name, d.folders[k].closed, d.folders[k].plugin) = (name, true, Some(id));
        }
    }
    cad.undo.push_back(doc);
    cad.redo.clear();
    cad.dirty_file = true;
    cad.needs_rebuild = true;
    crate::commands::rebuild(cad, kernel);
    Ok(id)
}

/// The same text, the same number, on every computer and in every version.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn vector(a: &Value, key: &str) -> Result<Option<DVec3>, String> {
    let v = &a[key];
    if v.is_null() {
        return Ok(None);
    }
    let n: Vec<f64> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).filter(|x| x.is_finite() && x.abs() < 1e7).collect();
    if n.len() == 3 { Ok(Some(DVec3::new(n[0], n[1], n[2]))) } else { Err(format!("{key} must be [x, y, z], not {v}.")) }
}

/// How a component is turned: `z_axis` (and `x_axis`), where its own axes
/// point, or `rotation_deg` about x, then y, then z.
fn turn(a: &Value) -> Result<Option<DQuat>, String> {
    if let Some(z) = vector(a, "z_axis")? {
        let z = z.try_normalize().ok_or("z_axis has no direction.")?;
        let x = vector(a, "x_axis")?.unwrap_or(if z.x.abs() < 0.9 { DVec3::X } else { DVec3::Y });
        let x = (x - z * x.dot(z)).try_normalize().ok_or("x_axis points along z_axis.")?;
        return Ok(Some(DQuat::from_mat3(&DMat3::from_cols(x, z.cross(x), z)).normalize()));
    }
    if !a["x_axis"].is_null() {
        return Err("x_axis goes with z_axis.".into());
    }
    let deg = vector(a, "rotation_deg")?;
    Ok(deg.map(|d| DQuat::from_euler(EulerRot::ZYX, d.z.to_radians(), d.y.to_radians(), d.x.to_radians())))
}

fn assembly_step(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, by: &By, tool: &str, mut a: Value) -> Result<(), String> {
    match tool {
        "make_component" => return make(cad, by, &a),
        "clear_components" => {
            let prefix = a["prefix"].as_str().unwrap_or_default();
            let keep: Vec<&str> = a["keep"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let asm = &mut cad.asm.as_mut().ok_or("No assembly is open.")?.a;
            let gone: Vec<u32> = asm.comps.iter().filter(|c| c.tag.as_ref().is_some_and(|t| t.plugin == by.plugin && t.feature == by.feature && t.tag.starts_with(prefix) && !keep.contains(&t.tag.as_str()))).map(|c| c.id).collect();
            for c in &gone {
                asm.delete_comp(*c);
            }
            if !gone.is_empty() {
                asm.clean_studies();
                cad.selection.clear();
                cad.hover = None;
                cad.needs_rebuild = true;
            }
            return Ok(());
        }
        _ => {}
    }
    names(cad, by, &mut a)?;
    own(cad, by, tool, &a)?;
    if matches!(tool, "insert_component" | "move_component") {
        if let Some(q) = turn(&a)? {
            let (z, y, x) = q.to_euler(EulerRot::ZYX);
            a["rotation_deg"] = json!([x.to_degrees(), y.to_degrees(), z.to_degrees()]);
        }
        for k in ["x_axis", "z_axis"] {
            a.as_object_mut().map(|o| o.remove(k));
        }
    }
    let tag = a.as_object_mut().filter(|_| tool == "insert_component").and_then(|o| o.remove("tag")).and_then(|t| t.as_str().map(str::to_string));
    if tool == "insert_component" {
        let look = Look::take(&mut a)?;
        // A part the plugin brought is named from its folder.
        let path = a["path"].as_str().ok_or("path is missing.")?;
        let recipe = fingerprint(path);
        let path = by.dir.join(path);
        a["path"] = path.to_string_lossy().into_owned().into();
        if let Some(t) = &tag {
            let old = cad.asm.as_ref().and_then(|x| x.a.tagged(by.plugin, by.feature, t).map(|c| (x.a.comp_name(c.id), c.id, c.tag.as_ref().is_some_and(|t| t.recipe == recipe))));
            match old {
                // The same file: it stays, and is moved.
                Some((name, id, true)) => {
                    by.touched.borrow_mut().push(id);
                    a.as_object_mut().map(|o| o.remove("path"));
                    look.give(cad, by, id);
                    if set_down(cad, by, id, &a)? {
                        return Ok(());
                    }
                    a["component"] = name.into();
                    return done(super::mcp::perform(cad, kernel, "move_component", &a));
                }
                Some((_, id, false)) => {
                    if let Some(x) = cad.asm.as_mut() {
                        x.a.delete_comp(id);
                    }
                    cad.selection.clear();
                    cad.needs_rebuild = true;
                }
                None => {}
            }
        }
        let before = cad.asm.as_ref().map_or(0, |x| x.a.comps.len());
        // The same file again: another component of the part it became. It is
        // read once, and all of them are built and shown together at the end.
        let again = by.read.borrow().get(&path).copied().filter(|_| !a["position"].is_null() && simple(&a));
        match again.and_then(|p| Some((p, cad.asm.as_mut()?))).filter(|(p, x)| x.a.slot(*p).is_some()) {
            Some((part, x)) => {
                let id = x.a.add_comp(part, Pose::default());
                set_down(cad, by, id, &a)?;
            }
            None => {
                done(super::mcp::perform(cad, kernel, tool, &a))?;
                if let Some(c) = cad.asm.as_ref().and_then(|x| x.a.comps.last()).filter(|_| mendy_document::import::ext(&path.to_string_lossy()) != "dxf") {
                    by.read.borrow_mut().insert(path, c.part);
                }
            }
        }
        if let (Some(tag), Some(c)) = (tag, cad.asm.as_mut().and_then(|x| x.a.comps.last_mut())) {
            by.touched.borrow_mut().push(c.id);
            c.tag = Some(PluginTag { plugin: by.plugin.into(), tag, recipe, feature: by.feature, color: None });
        }
        let new: Vec<u32> = cad.asm.iter().flat_map(|x| x.a.comps.iter().skip(before).map(|c| c.id)).collect();
        for id in new {
            look.give(cad, by, id);
        }
        return Ok(());
    }
    if tool == "move_component" {
        let id = a["component"].as_str().and_then(|n| cad.asm.as_ref()?.a.comps.iter().map(|c| c.id).find(|c| cad.asm.as_ref().is_some_and(|x| x.a.comp_name(*c) == n)));
        if let Some(id) = id {
            if set_down(cad, by, id, &a)? {
                return Ok(());
            }
        }
    }
    // The others (mates, hardware) go by the assembly as it is built.
    if by.unbuilt.take() {
        crate::commands::rebuild(cad, kernel);
    }
    done(super::mcp::perform(cad, kernel, tool, &a))
}

/// What `insert_component` takes beside a file and its place, as
/// `make_component` does.
struct Look {
    group: Option<String>,
    color: Option<[f32; 3]>,
    props: Vec<mendy_document::config::Prop>,
}

impl Look {
    fn take(a: &mut Value) -> Result<Look, String> {
        let color = vector(a, "color")?.map(|c| c.to_array().map(|v| v.clamp(0.0, 1.0) as f32));
        let group = a["group"].as_str().map(|g| g.trim().to_string());
        let mut props: Vec<mendy_document::config::Prop> = vec![];
        for (k, v) in a["properties"].as_object().into_iter().flatten() {
            let (name, value) = (k.trim(), v.as_str().ok_or("properties are texts, by name.")?.trim());
            if !name.is_empty() && !value.is_empty() {
                props.push(mendy_document::config::Prop { name: name.into(), value: value.into() });
            }
        }
        for k in ["group", "color", "properties"] {
            a.as_object_mut().map(|o| o.remove(k));
        }
        Ok(Look { group, color, props })
    }

    fn give(&self, cad: &mut Cad, by: &By, id: u32) {
        let Some(asm) = cad.asm.as_mut().map(|x| &mut x.a) else { return };
        asm.set_props(id, self.props.clone());
        let Some(c) = asm.comp_mut(id) else { return };
        if let Some(g) = &self.group {
            c.group = Some(g.clone()).filter(|g| !g.is_empty());
        }
        // The user's own color stays while the plugin asks for the same.
        if self.color != c.tag.as_ref().and_then(|t| t.color) {
            c.look = self.color.map(|k| Box::new(crate::looks::plain(k)));
        }
        if let Some(t) = &mut c.tag {
            t.color = self.color;
        }
        by.unbuilt.set(true);
        cad.needs_rebuild = true;
    }
}

/// Whether a step only says where a component is, and nothing that needs the
/// command itself.
fn simple(a: &Value) -> bool {
    a.as_object().is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "path" | "component" | "position" | "rotation_deg" | "fixed" | "hidden")))
}

/// Puts a component where a step says, without building the assembly for each
/// one. False if the step asks for more.
fn set_down(cad: &mut Cad, by: &By, id: u32, a: &Value) -> Result<bool, String> {
    if !simple(a) {
        return Ok(false);
    }
    let (at, turn) = (vector(a, "position")?, turn(a)?);
    crate::assembly::place_held(cad, id, at, turn, a["fixed"].as_bool(), a["hidden"].as_bool());
    by.unbuilt.set(true);
    Ok(true)
}

/// "#tag" for a component the plugin made, wherever one is named.
fn names(cad: &Cad, by: &By, a: &mut Value) -> Result<(), String> {
    let one = |v: &mut Value| -> Result<(), String> {
        if let Some(t) = v.as_str().and_then(|s| s.strip_prefix('#')) {
            let asm = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
            let c = asm.tagged(by.plugin, by.feature, t).ok_or_else(|| format!("It made no component with the tag {t}."))?;
            *v = asm.comp_name(c.id).into();
        }
        Ok(())
    };
    match a {
        Value::Object(o) => {
            for (k, v) in o {
                match (k.as_str(), &mut *v) {
                    ("component" | "name", Value::String(_)) => one(v)?,
                    ("components", Value::Array(l)) => l.iter_mut().try_for_each(one)?,
                    (_, Value::Object(_)) => names(cad, by, v)?,
                    _ => {}
                }
            }
        }
        _ => return Err("args must be an object.".into()),
    }
    Ok(())
}

/// A feature moves and removes only the components it made itself, and
/// leaves the user's mates alone.
fn own(cad: &Cad, by: &By, tool: &str, a: &Value) -> Result<(), String> {
    if by.feature.is_none() {
        return Ok(());
    }
    match tool {
        "delete_mate" => Err("a feature's own mates are made again each time; it may not delete others.".into()),
        "move_component" | "delete_component" => {
            let name = a["component"].as_str().or(a["name"].as_str()).unwrap_or_default();
            let x = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
            let mine = x.comps.iter().any(|c| x.feature_of(c) == by.feature && x.comp_name(c.id).eq_ignore_ascii_case(name));
            if mine { Ok(()) } else { Err(format!("a feature may change only the components it made; {name} is not one.")) }
        }
        _ => Ok(()),
    }
}

/// Ports, as a plugin or the AI gives them.
pub fn ports_of(v: &Value) -> Result<Vec<Port>, String> {
    let one = |v: &Value| -> Result<Port, String> {
        let name = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("a port needs a name.")?;
        let at = vector(v, "at")?.ok_or_else(|| format!("port {name} needs at: [x, y, z]."))?;
        let d = vector(v, "direction")?.and_then(|d| d.try_normalize()).ok_or_else(|| format!("port {name} needs a direction, out of the part."))?;
        let word = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Ok(Port { name: name.into(), at: at.to_array(), direction: d.to_array(), size: word("size"), kind: word("kind"), depth: v["depth"].as_f64().unwrap_or(0.0).clamp(0.0, 1e6), feature: None, from: None })
    };
    let list = v.as_array().ok_or("ports is a list.")?.iter().map(one).collect::<Result<Vec<_>, _>>()?;
    if let Some(p) = list.iter().enumerate().find(|(n, p)| list[..*n].iter().any(|q| q.name == p.name)) {
        return Err(format!("Two ports are named {}.", p.1.name));
    }
    Ok(list)
}

/// The ports of a component, where they are in the assembly.
pub fn ports(a: &mendy_document::assembly::Assembly, c: &mendy_document::assembly::Component) -> Vec<Port> {
    let Some(s) = a.slot(c.part).filter(|s| s.sub.is_none() && s.mirror_of.is_none()) else { return vec![] };
    let mut all = c.ports.as_ref().unwrap_or(&s.doc.ports).clone();
    for p in &mut all {
        p.at = c.pose.point(DVec3::from_array(p.at)).to_array();
        p.direction = (c.pose.q * DVec3::from_array(p.direction)).to_array();
    }
    all
}

/// A part made of steps, as a component that lives in the assembly. With a
/// tag it had before, that component is moved, and made again only if its
/// steps are others: its mates stay.
fn make(cad: &mut Cad, by: &By, a: &Value) -> Result<(), String> {
    let name = a["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("name is missing.")?;
    let steps = a["steps"].as_array().filter(|s| !s.is_empty()).ok_or("steps are missing: the modelling commands that make its part.")?;
    let ports = if a["ports"].is_null() { vec![] } else { ports_of(&a["ports"])? };
    let run = match a["run"].as_array() {
        Some(r) if r.len() == 2 => {
            let p = |i: usize| vector(&json!({ "at": r[i] }), "at");
            p(0)?.zip(p(1)?)
        }
        Some(_) => return Err("run is two points: [[x, y, z], [x, y, z]].".into()),
        None => None,
    };
    // (Which of its ports are still open does not make it another part: one
    // flange is one article, wherever pipes are on it.)
    let recipe = fingerprint(&format!("{name}\n{}\n{}", a["steps"], a["data"]));
    let recipe = if a["run"].is_null() && a["properties"].is_null() { recipe } else { fingerprint(&format!("{recipe}\n{}\n{}", a["run"], a["properties"])) };
    let (at, turn) = (vector(a, "position")?, turn(a)?);
    // Of this component alone: its part, one article, stays as it is.
    let color = vector(a, "color")?.map(|c| c.to_array().map(|v| v.clamp(0.0, 1.0) as f32));
    let asm = &mut cad.asm.as_mut().ok_or("No assembly is open.")?.a;
    let tag = a["tag"].as_str();
    let old = tag.and_then(|t| asm.tagged(by.plugin, by.feature, t)).map(|c| (c.id, c.tag.as_ref().is_some_and(|t| t.recipe == recipe)));
    let id = match old {
        Some((id, true)) => id,
        old => {
            // Ones made alike share their part, as the bill of materials counts them.
            let part = match asm.made_with(by.plugin, recipe) {
                Some(p) => p,
                None => {
                    let mut doc = super::build_now(name.to_string(), steps.clone())?;
                    doc.units = asm.units;
                    doc.ports.extend(ports.iter().cloned());
                    doc.run = run;
                    for (k, v) in a["properties"].as_object().into_iter().flatten() {
                        doc.set_prop(k, v.as_str().ok_or("properties are texts, by name.")?);
                    }
                    if !a["data"].is_null() {
                        doc.plugin_data.insert(by.plugin.to_string(), a["data"].clone());
                    }
                    // Another part by this name, which stays.
                    let leaves = old.map(|o| o.0);
                    let taken = |n: &str| asm.parts.iter().any(|p| p.doc.name == n && asm.comps.iter().any(|c| c.part == p.id && Some(c.id) != leaves));
                    if let Some(n) = (2..).map(|k| format!("{name} ({k})")).take_while(|_| taken(name)).find(|n| !taken(n)) {
                        doc.name = n;
                    }
                    asm.add_part(doc, None)
                }
            };
            match old {
                Some((id, _)) => {
                    asm.set_part(id, part);
                    id
                }
                None => {
                    let id = asm.add_comp(part, Pose::default());
                    if let Some(c) = asm.comp_mut(id) {
                        // Where the plugin puts it, unless it says mates do.
                        c.fixed = true;
                    }
                    id
                }
            }
        }
    };
    let same = asm.comp(id).and_then(|c| asm.slot(c.part)).is_some_and(|s| s.doc.ports == ports);
    if let Some(c) = asm.comp_mut(id) {
        c.ports = (!same).then_some(ports);
        c.pose = Pose { t: at.unwrap_or(c.pose.t), q: turn.unwrap_or(c.pose.q) };
        c.fixed = a["fixed"].as_bool().unwrap_or(c.fixed);
        c.hidden = a["hidden"].as_bool().unwrap_or(c.hidden);
        if let Some(g) = a["group"].as_str() {
            c.group = Some(g.trim().to_string()).filter(|g| !g.is_empty());
        }
        if color != c.tag.as_ref().and_then(|t| t.color) || old.is_none() && color.is_some() {
            c.look = color.map(|k| Box::new(crate::looks::plain(k)));
        }
        c.tag = tag.map(|t| PluginTag { plugin: by.plugin.into(), tag: t.into(), recipe, feature: by.feature, color });
        by.touched.borrow_mut().push(id);
    }
    // Its faces are others now.
    cad.selection.clear();
    cad.hover = None;
    cad.needs_rebuild = true;
    Ok(())
}

/// The components of the open assembly, as a plugin is sent them: where
/// each is and how it is turned, its tag if the plugin made it, and what the
/// plugin keeps in its part.
pub fn components(cad: &Cad, plugin: &str) -> Value {
    let Some(a) = cad.asm.as_ref().filter(|_| cad.in_assembly()) else { return json!([]) };
    let axis = |v: DVec3| super::points::xyz(v);
    let list = a.a.comps.iter().map(|c| {
        let slot = a.a.slot(c.part);
        let mut v = json!({
            "id": c.id, "name": a.a.comp_name(c.id), "position": axis(c.pose.t),
            "x_axis": axis(c.pose.q * DVec3::X), "y_axis": axis(c.pose.q * DVec3::Y), "z_axis": axis(c.pose.q * DVec3::Z),
            "fixed": c.fixed, "hidden": c.hidden, "suppressed": c.suppressed, "file": slot.and_then(|s| s.path.clone()),
        });
        // Of many small bodies one box says enough.
        let mut boxes = a.boxes_of(c.id);
        if boxes.len() > 40 {
            boxes = vec![boxes.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |a, b| (a.0.min(b.0), a.1.max(b.1)))];
        }
        if !boxes.is_empty() {
            v["boxes"] = boxes.iter().map(|b| json!([axis(b.0), axis(b.1)])).collect::<Vec<_>>().into();
        }
        if let Some(t) = c.tag.as_ref().filter(|t| t.plugin == plugin) {
            v["tag"] = t.tag.clone().into();
            if let Some(f) = t.feature {
                v["feature"] = f.into();
            }
        }
        if let Some(s) = slot {
            let all = ports(&a.a, c);
            if !all.is_empty() {
                let one = |p: &Port| json!({"name": p.name, "point": axis(DVec3::from_array(p.at)), "direction": axis(DVec3::from_array(p.direction)), "size": p.size, "kind": p.kind, "depth": p.depth});
                v["ports"] = all.iter().map(one).collect::<Vec<_>>().into();
            }
            if let Some(d) = s.sub.as_ref().map_or(&s.doc.plugin_data, |x| &x.plugin_data).get(plugin) {
                v["data"] = d.clone();
            }
        }
        v
    });
    list.collect::<Vec<_>>().into()
}

/// What a plugin keeps in the open document.
pub fn data(cad: &Cad, plugin: &str) -> Option<Value> {
    let all = match &cad.asm {
        Some(a) if cad.in_assembly() => &a.a.plugin_data,
        _ => &cad.doc.plugin_data,
    };
    all.get(plugin).cloned()
}

/// The plugin's features in the open document, as it is sent them.
pub fn features(cad: &Cad, plugin: &str) -> Value {
    let all = match &cad.asm {
        Some(a) if cad.in_assembly() => &a.a.plugin_features,
        _ => &cad.doc.plugin_features,
    };
    let list = all.iter().filter(|f| f.plugin == plugin).map(|f| {
        let mut v = json!({"id": f.id, "name": f.name, "command": f.command, "inputs": f.inputs, "data": f.data, "suppressed": f.suppressed});
        if let Some(e) = &f.error {
            v["error"] = e.clone().into();
        }
        v
    });
    list.collect::<Vec<_>>().into()
}

/// What kind of thing a pick is, as a plugin names it.
pub fn kind(cad: &Cad, s: &Sel) -> Option<&'static str> {
    Some(match s {
        Sel::Face(_) => "face",
        Sel::Edge(_) => "edge",
        Sel::Body(_) => "body",
        Sel::Plane(_) => "plane",
        Sel::Feature(id) if cad.doc.get(*id).is_some_and(|f| matches!(f.kind, FeatureKind::Sketch { .. })) => "sketch",
        Sel::Feature(_) | Sel::CompFeature(..) => "feature",
        Sel::Comp(_) | Sel::CompOrigin(_) => "component",
        Sel::CompPlane(..) => "plane",
        _ => return None,
    })
}

/// Whether an input with this filter takes it: none means faces and edges;
/// "feature" takes sketches too.
pub fn suits(filter: &[String], kind: &str) -> bool {
    if filter.is_empty() {
        return matches!(kind, "face" | "edge");
    }
    filter.iter().any(|f| f.eq_ignore_ascii_case(kind) || f.eq_ignore_ascii_case("feature") && kind == "sketch")
}

/// What an input with this filter takes of a click: the thing itself, or the
/// component it is on.
pub fn taken(cad: &Cad, filter: &[String], s: &Sel) -> Option<Sel> {
    let comp = cad.asm.as_ref().filter(|_| cad.in_assembly()).and_then(|a| a.comp_of(s));
    // Not what the open feature makes itself.
    if comp.is_some_and(|c| super::feature::makes(cad, c)) {
        return None;
    }
    if kind(cad, s).is_some_and(|k| suits(filter, k)) {
        return Some(*s);
    }
    let comp = comp?;
    suits(filter, "component").then_some(Sel::Comp(comp))
}

/// A pick as a plugin is sent it: kind, name, a point on it, and more.
pub fn value(cad: &Cad, s: &Sel) -> Value {
    let (name, about) = super::mcp::describe(cad, s);
    let kind = kind(cad, s).unwrap_or("other");
    let mut v = match s {
        Sel::Face(_) => about["face"].clone(),
        Sel::Edge(_) => about["edge"].clone(),
        Sel::CompPlane(..) | Sel::CompFeature(..) => about,
        _ => json!({}),
    };
    if !v.is_object() {
        v = json!({});
    }
    v["kind"] = kind.into();
    v["name"] = name.into();
    match s {
        Sel::Face(i) => {
            if let Some(p) = super::mcp::point_on_face(cad, *i) {
                v["point"] = xyz(p);
            }
        }
        Sel::Edge(_) => v["point"] = v["middle"].clone(),
        Sel::Body(i) => v["index"] = (*i).into(),
        _ => {}
    }
    // Which component it is on, by name and by the number it keeps.
    if let Some(a) = cad.asm.as_ref().filter(|_| cad.in_assembly()) {
        if let Some(c) = a.comp_of(s) {
            v["component"] = a.a.comp_name(c).into();
            v["id"] = c.into();
            // Where it is on the component, which holds when that is moved.
            if let (Some(p), Some(x)) = (vector(&v, "point").ok().flatten(), a.a.comp(c)) {
                v["on"] = json!({"id": c, "point": super::points::xyz(x.pose.back(p))});
            }
        }
    }
    v
}

fn xyz(p: DVec3) -> Value {
    let r = |x: f64| (x * 1e4).round() / 1e4;
    json!([r(p.x), r(p.y), r(p.z)])
}

/// A pick kept as `value` gave it, found again in the model as it is now.
pub fn find(cad: &Cad, v: &Value) -> Option<Sel> {
    let asm = cad.asm.as_ref().filter(|_| cad.in_assembly());
    let id = v["on"]["id"].as_u64().or(v["id"].as_u64()).map(|i| i as u32).filter(|_| asm.is_some());
    let kind = v["kind"].as_str().unwrap_or_default();
    if kind == "component" {
        return id.filter(|i| asm.is_some_and(|a| a.a.comp(*i).is_some())).map(Sel::Comp);
    }
    if !matches!(kind, "face" | "edge") {
        return ["plane", "feature", "sketch", "body"].contains(&kind).then(|| resolve(cad, &[kind.to_string()], &v["name"]).ok()).flatten();
    }
    let at = place(cad, v)?;
    let on = |s: Sel| asm.is_none() || asm.and_then(|a| a.comp_of(&s)) == id;
    let near = |d: Vec<(Sel, f64)>| d.into_iter().filter(|x| x.1 < 1e-2 && on(x.0)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
    if kind == "face" {
        near(super::mcp::face_distances(cad, at).into_iter().enumerate().map(|(i, d)| (Sel::Face(i), d)).collect())
    } else {
        let off = |w: &[DVec3]| {
            let d = w[1] - w[0];
            let t = ((at - w[0]).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0);
            (w[0] + d * t).distance(at)
        };
        near(cad.out.edges.iter().enumerate().map(|(i, e)| (Sel::Edge(i), e.fine.windows(2).map(off).fold(f64::MAX, f64::min))).collect())
    }
}

/// The port a kept point is on, in the assembly.
fn port_of(cad: &Cad, on: &Value, c: &mendy_document::assembly::Component) -> Option<Port> {
    let name = on["port"].as_str()?;
    ports(&cad.asm.as_ref()?.a, c).into_iter().find(|p| p.name == name)
}

/// Which way a kept point faces now, if it does.
pub fn facing(cad: &Cad, v: &Value) -> Option<DVec3> {
    let on = &v["on"];
    let c = on["id"].as_u64().and_then(|id| cad.asm.as_ref().filter(|_| cad.in_assembly())?.a.comp(id as u32))?;
    match port_of(cad, on, c) {
        Some(p) => Some(DVec3::from_array(p.direction)),
        None => Some(c.pose.q * vector(on, "direction").ok()??),
    }
}

/// Where a kept pick or point is now: it goes with its component.
pub fn place(cad: &Cad, v: &Value) -> Option<DVec3> {
    let on = &v["on"];
    let comp = on["id"].as_u64().and_then(|id| cad.asm.as_ref().filter(|_| cad.in_assembly())?.a.comp(id as u32));
    match comp {
        Some(c) => match port_of(cad, on, c) {
            Some(p) => Some(DVec3::from_array(p.at)),
            None => Some(c.pose.point(vector(on, "point").ok()??)),
        },
        None => vector(v, "point").ok()?,
    }
}

/// What an AI gives for a pick, found: a point [x, y, z] on a face or an
/// edge (as the input takes), a name of a feature, body or plane, or
/// {"face": point}, {"edge": point}, {"feature": name}, {"body": name}.
pub fn resolve(cad: &Cad, filter: &[String], v: &Value) -> Result<Sel, String> {
    let point = |v: &Value| v.as_array().filter(|a| a.len() == 3 && a.iter().all(Value::is_number)).is_some();
    let named = |n: &str| -> Result<Sel, String> {
        let n = n.trim();
        let plane = match n.to_lowercase().trim_end_matches(" plane") {
            "front" => Some(StdPlane::Front),
            "top" => Some(StdPlane::Top),
            "right" => Some(StdPlane::Right),
            _ => None,
        };
        if let Some(p) = plane {
            return Ok(Sel::Plane(p));
        }
        if let Some(f) = cad.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(n)) {
            return Ok(Sel::Feature(f.id));
        }
        if let Some(a) = cad.asm.as_ref().filter(|_| cad.in_assembly()) {
            if let Some(c) = a.a.comps.iter().find(|c| a.a.comp_name(c.id).eq_ignore_ascii_case(n)) {
                return Ok(Sel::Comp(c.id));
            }
        }
        if let Some(b) = (0..cad.out.bodies.len()).find(|b| cad.body_name(*b).eq_ignore_ascii_case(n)) {
            return Ok(Sel::Body(b));
        }
        Err(format!("There is no feature, body, plane or component named {n}."))
    };
    let sel = if point(v) {
        let edge_first = filter.iter().find(|f| matches!(f.to_lowercase().as_str(), "face" | "edge")).is_some_and(|f| f.eq_ignore_ascii_case("edge"));
        if edge_first {
            Sel::Edge(super::mcp::pick_edge(cad, v)?)
        } else {
            Sel::Face(super::mcp::pick_face(cad, v)?)
        }
    } else if let Some(n) = v.as_str() {
        named(n)?
    } else if !v["face"].is_null() {
        Sel::Face(super::mcp::pick_face(cad, &v["face"])?)
    } else if !v["edge"].is_null() {
        Sel::Edge(super::mcp::pick_edge(cad, &v["edge"])?)
    } else if let Some(n) = v["feature"].as_str().or(v["body"].as_str()).or(v["component"].as_str()).or(v["plane"].as_str()).or(v["name"].as_str()) {
        named(n)?
    } else {
        return Err(format!("{v} is not a pick: give a point [x, y, z] on a face or an edge, or a name."));
    };
    let k = kind(cad, &sel).unwrap_or("other");
    if !suits(filter, k) {
        let want = if filter.is_empty() { "faces or edges".to_string() } else { filter.join(" or ") };
        return Err(format!("{v} is a {k}; this takes {want}."));
    }
    Ok(sel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_suit_their_inputs() {
        assert!(suits(&[], "face") && suits(&[], "edge") && !suits(&[], "body"));
        let f = vec!["feature".to_string()];
        assert!(suits(&f, "sketch") && suits(&f, "feature") && !suits(&f, "face"));
        assert!(suits(&["Edge".to_string()], "edge"));
    }

    /// A plugin's edit is one step to undo, and one that fails changes nothing.
    #[test]
    fn an_edit_is_one_step_and_all_or_nothing() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let r = crate::mcp::perform(&mut cad, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        assert!(r.get("isError").is_none(), "{r}");
        let before = (cad.doc.clone(), cad.undo.len());
        let steps = vec![
            json!({"tool": "cylinder", "args": {"base": [20, 15, 10], "diameter": 10, "height": 8}}),
            json!({"tool": "fillet", "args": {"edges": [[20, 0, 10]], "radius": 2}}),
        ];
        let by = By::new("Test", Path::new("/p"), Edits { part: true, assembly: false });
        let apply = |cad: &mut Cad, k: &mut mendy_kernel::Kernel, steps: &[Value]| super::apply(cad, k, &by, &json!({"steps": steps}), false);
        assert_eq!(apply(&mut cad, &mut k, &steps), Ok(2));
        assert_eq!(cad.undo.len(), before.1 + 1);
        assert_eq!(cad.undo.back(), Some(&before.0));
        assert!(cad.doc.features.len() > before.0.features.len());
        // A step that fails: the steps before it are taken back too.
        let now = cad.doc.clone();
        let bad = vec![json!({"tool": "cylinder", "args": {"base": [5, 5, 10], "diameter": 6, "height": 4}}), json!({"tool": "fillet", "args": {"edges": [[500, 500, 500]], "radius": 1}})];
        let e = apply(&mut cad, &mut k, &bad).unwrap_err();
        assert!(e.contains("Step 2") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(cad.doc, now);
        assert_eq!(cad.undo.len(), before.1 + 1);
        // Files and documents are not a plugin's.
        let e = apply(&mut cad, &mut k, &[json!({"tool": "save_document", "args": {"path": "/tmp/x.mendy"}})]).unwrap_err();
        assert!(e.contains("may not"), "{e}");
    }

    #[test]
    fn many_copies_of_a_file_are_quick() {
        let dir = std::env::temp_dir().join(format!("mendy-copies-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut k = mendy_kernel::Kernel::new();
        for (n, size) in [("Post", 10), ("Rail", 20)] {
            let mut part = Cad { home: false, ..Cad::default() };
            crate::mcp::perform(&mut part, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [size, 10, 10]}));
            std::fs::write(dir.join(format!("{n}.mcpart")), part.doc.to_json()).unwrap();
        }
        let mut cad = Cad::default();
        crate::assembly::new_assembly(&mut cad);
        cad.home = false;
        crate::commands::rebuild(&mut cad, &mut k);
        let by = By::new("Test", &dir, Edits { part: false, assembly: true });
        let steps = |up: f64| -> Vec<Value> {
            (0..300).map(|i| json!({"tool": "insert_component", "args": {"path": if i % 2 == 0 { "Post.mcpart" } else { "Rail.mcpart" }, "tag": format!("t{i}"), "position": [i * 30, 0, up], "x_axis": [0, 1, 0], "z_axis": [0, 0, 1], "fixed": i == 7}})).collect()
        };
        let undo = |cad: &Cad| cad.asm.as_ref().unwrap().can_undo();
        assert!(!undo(&cad));
        for up in [0.0, 50.0] {
            let by = By::new(by.plugin, by.dir, by.edits);
            let t = std::time::Instant::now();
            assert_eq!(super::apply(&mut cad, &mut k, &by, &json!({"steps": steps(up)}), false), Ok(300));
            println!("300 copies in {} ms", t.elapsed().as_millis());
            assert!(t.elapsed().as_secs() < 10);
            let a = &cad.asm.as_ref().unwrap().a;
            assert_eq!((a.comps.len(), a.parts.len()), (300, 2));
            for (i, c) in a.comps.iter().enumerate() {
                assert!((c.pose.t - DVec3::new(i as f64 * 30.0, 0.0, up)).length() < 1e-9, "{i} {:?}", c.pose);
                assert!((c.pose.q * DVec3::X - DVec3::Y).length() < 1e-9);
                assert_eq!(a.slot(c.part).unwrap().doc.name, if i % 2 == 0 { "Post" } else { "Rail" });
                assert_eq!(c.tag.as_ref().unwrap().tag, format!("t{i}"));
                assert_eq!(c.fixed, i == 7);
            }
            assert!(!cad.needs_rebuild);
            assert_eq!(k.bodies().len(), 300);
        }
        // With a group, a color and properties: of these components, not of the file.
        let step = |i: usize, no: &str| json!({"tool": "insert_component", "args": {"path": "Post.mcpart", "tag": format!("v{i}"), "position": [0, 100 * i, 0], "group": "Water", "color": [1, 0, 0], "properties": {"PartNo": no, "Description": "Valve"}}});
        let edit = |cad: &mut Cad, k: &mut mendy_kernel::Kernel, s: Vec<Value>| super::apply(cad, k, &By::new("Test", &dir, Edits { part: false, assembly: true }), &json!({"steps": s}), true);
        assert_eq!(edit(&mut cad, &mut k, vec![step(0, "V-1"), step(1, "V-2"), step(2, "V-1")]), Ok(3));
        let own = |cad: &Cad| -> Vec<(u32, String, bool, String)> {
            let a = &cad.asm.as_ref().unwrap().a;
            a.comps.iter().filter(|c| c.group.as_deref() == Some("Water")).map(|c| (c.part, a.slot(c.part).unwrap().prop("PartNo").unwrap(), c.look.is_some(), a.comp_name(c.id))).collect()
        };
        let got = own(&cad);
        assert_eq!(got.iter().map(|g| g.1.as_str()).collect::<Vec<_>>(), ["V-1", "V-2", "V-1"]);
        assert!(got.iter().all(|g| g.2) && got[0].0 == got[2].0 && got[0].3 != got[1].3, "{got:?}");
        assert_eq!(k.bodies().len(), 303);
        // Saved and opened again they are still there, and in a bill of materials.
        let file = dir.join("Plant.mcasm");
        std::fs::write(&file, cad.asm.as_ref().unwrap().a.to_json()).unwrap();
        let (mut other, mut k2) = (Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new());
        for (tool, args) in [("open_document", json!({"path": file})), ("make_drawing", json!({"bill_of_materials": true}))] {
            let v = crate::mcp::perform(&mut other, &mut k2, tool, &args);
            assert!(v["isError"] != true, "{tool}: {v}");
        }
        let rows: Vec<_> = crate::drawing::bom_rows(&other).into_iter().filter(|r| r.iter().any(|x| x.starts_with("V-"))).collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows.iter().all(|r| r.iter().any(|x| x == "Valve")), "{rows:?}");
        // The same again changes nothing; another number does.
        assert_eq!(edit(&mut cad, &mut k, vec![step(0, "V-1"), step(1, "V-1"), step(2, "V-1")]), Ok(3));
        let again = own(&cad);
        assert!(again.iter().all(|g| g.1 == "V-1" && g.0 == again[0].0), "{again:?}");
        assert_eq!(cad.asm.as_ref().unwrap().a.parts.len(), 3);
        assert_eq!(k.bodies().len(), 303);
        assert!(!std::fs::read_to_string(dir.join("Post.mcpart")).unwrap().contains("V-1"));
        assert!(edit(&mut cad, &mut k, vec![json!({"tool": "insert_component", "args": {"path": "Post.mcpart", "properties": {"PartNo": 7}}})]).is_err());
        // Each edit is one step to undo.
        cad.undo();
        assert_eq!(cad.asm.as_ref().unwrap().a.comps[4].pose.t.z, 0.0);
        cad.undo();
        assert!(cad.asm.as_ref().unwrap().a.comps.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Issue #68: the same flange with other ports still open is the same
    /// article: one part, one row; each has its own open ports.
    #[test]
    fn open_ports_do_not_make_another_part() {
        let mut cad = Cad { home: false, ..Cad::default() };
        crate::assembly::start_new(&mut cad);
        let mut k = mendy_kernel::Kernel::new();
        let by = By::new("Pipes", Path::new("/p"), Edits { part: false, assembly: true });
        let port = |n: &str, x: f64| json!({"name": n, "at": [x, 0, 0], "direction": [if x > 0.0 { 1 } else { -1 }, 0, 0]});
        let (a, b) = (port("a", -10.0), port("b", 10.0));
        let make = |tag: &str, y: f64, ports: Value| json!({"tool": "make_component", "args": {"tag": tag, "name": "Flange", "position": [0, y, 0], "ports": ports, "steps": [{"tool": "box", "args": {"corner": [-10, -5, -5], "size": [20, 10, 10]}}]}});
        let steps = vec![make("1", 0.0, json!([a])), make("2", 50.0, json!([b])), make("3", 100.0, json!([a, b])), make("4", 150.0, json!([])), make("5", 200.0, json!([a]))];
        let see = |cad: &Cad| -> Vec<Vec<String>> {
            let a = &cad.asm.as_ref().unwrap().a;
            a.comps.iter().map(|c| ports(a, c).into_iter().map(|p| p.name).collect()).collect()
        };
        let want = [vec!["a"], vec!["b"], vec!["a", "b"], vec![], vec!["a"]];
        for _ in 0..2 {
            assert_eq!(super::apply(&mut cad, &mut k, &by, &json!({"steps": steps}), false), Ok(5));
            assert_eq!(cad.asm.as_ref().unwrap().a.parts.len(), 1);
            assert_eq!(see(&cad), want);
        }
        // Another choice of them for one: of that one alone.
        super::apply(&mut cad, &mut k, &by, &json!({"steps": [make("1", 0.0, json!([b]))]}), true).unwrap();
        assert_eq!((see(&cad)[0].clone(), see(&cad)[4].clone(), cad.asm.as_ref().unwrap().a.parts.len()), (vec!["b".to_string()], vec!["a".to_string()], 1));
        // And in the file.
        let a = &cad.asm.as_ref().unwrap().a;
        let back = mendy_document::assembly::Assembly::from_json(&a.to_json()).unwrap();
        assert!(back.comps.iter().zip(&a.comps).all(|(x, y)| x.ports == y.ports));
    }

    #[test]
    fn picks_are_found_by_points_and_names() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        crate::commands::rebuild(&mut cad, &mut k);
        let top = resolve(&cad, &[], &json!([20, 15, 10])).unwrap();
        let v = value(&cad, &top);
        assert_eq!(v["kind"], "face");
        assert_eq!(v["normal"], json!([0.0, 0.0, 1.0]));
        assert!((v["point"][2].as_f64().unwrap() - 10.0).abs() < 1e-6, "{v}");
        let edge = resolve(&cad, &["edge".into()], &json!([20, 0, 10])).unwrap();
        assert_eq!(value(&cad, &edge)["kind"], "edge");
        let f = resolve(&cad, &["feature".into()], &json!("block")).unwrap();
        assert_eq!(value(&cad, &f)["name"], "Block");
        assert!(resolve(&cad, &["body".into()], &json!([20, 15, 10])).unwrap_err().contains("takes body"));
        assert_eq!(resolve(&cad, &["plane".into()], &json!("Top Plane")).unwrap(), Sel::Plane(StdPlane::Top));
    }

    /// A feature brings its port, which moves when it is made again.
    #[test]
    fn a_feature_brings_its_port() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let by = By::new("Nozzles", Path::new("/"), Edits { part: true, assembly: false });
        let inputs = serde_json::Map::new();
        let steps = |h: f64| json!({"steps": [
            {"tool": "cylinder", "args": {"base": [0, 0, 0], "diameter": 60, "height": h}},
            {"tool": "add_port", "args": {"name": "A", "at": [0, 0, h], "direction": [0, 0, 1], "size": "d63", "kind": "socket", "depth": 38}}]});
        let (id, _) = apply_feature(&mut cad, &mut k, &by, &steps(160.0), &Want { id: None, command: "port", base: "Port", inputs: &inputs }, false).unwrap();
        assert!(cad.doc.ports.len() == 1 && cad.doc.ports[0].feature == Some(id) && cad.doc.ports[0].at[2] == 160.0);
        apply_feature(&mut cad, &mut k, &by, &steps(200.0), &Want { id: Some(id), command: "port", base: "Port", inputs: &inputs }, false).unwrap();
        assert!(cad.doc.ports.len() == 1 && cad.doc.ports[0].at[2] == 200.0);
        // Elsewhere it is set_ports.
        assert!(apply(&mut cad, &mut k, &by, &steps(10.0), false).unwrap_err().starts_with("Step 2 (add_port)"));
    }
}
