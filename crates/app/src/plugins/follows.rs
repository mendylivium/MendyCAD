//! Commands with `"follows": true`: what such a plugin made in an assembly
//! goes with what the user changes there. When a component that is not its
//! own is moved, added, changed or removed, the command is run again on its
//! own, with `"event": "changed"` in the request, and its change belongs to
//! the user's: one Undo takes back both. Only in an assembly in which it
//! keeps data, and only once the user agreed to the plugin.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{Plugin, PluginCommand, Running, edit};
use crate::commands::KernelRes;
use crate::state::Cad;

/// How long the assembly must stay as it is first: not at every step of a
/// value being typed.
const REST: Duration = Duration::from_millis(300);
/// A plugin that does not answer must not go on in the background forever.
const LONGEST: Duration = Duration::from_secs(120);

#[derive(Default)]
struct State {
    /// The assembly it is about.
    doc: String,
    /// What each plugin last saw of it.
    seen: BTreeMap<String, u64>,
    /// A change being waited out.
    since: Option<(u64, Instant)>,
    run: Option<Run>,
    /// Features that could not follow, and the inputs that failed.
    failed: BTreeMap<u32, serde_json::Map<String, serde_json::Value>>,
}

/// A plugin feature being made again, and with which inputs.
type Again = (u32, serde_json::Map<String, serde_json::Value>);

struct Run {
    plugin: Plugin,
    cmd: PluginCommand,
    running: Running,
    work: PathBuf,
    saw: u64,
    feature: Option<Again>,
    start: Instant,
}

thread_local! {
    /// Features with other inputs than what they made: made again.
    static ASKED: RefCell<std::collections::BTreeSet<u32>> = const { RefCell::new(std::collections::BTreeSet::new()) };
    static STATE: RefCell<State> = RefCell::default();
}

/// The assembly without what the plugin made in it, as a number.
fn sight(cad: &Cad, plugin: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let Some(a) = &cad.asm else { return 0 };
    for c in a.a.comps.iter().filter(|c| c.tag.as_ref().is_none_or(|t| t.plugin != plugin)) {
        (c.id, c.part, c.suppressed).hash(&mut h);
        let (t, q) = (c.pose.t, c.pose.q);
        for x in [t.x, t.y, t.z, q.x, q.y, q.z, q.w] {
            // The mates are solved again at each rebuild, to the last digits.
            ((x * 1e5).round() as i64).hash(&mut h);
        }
        if let Some(s) = a.a.slot(c.part) {
            (std::sync::Arc::as_ptr(&s.doc) as usize).hash(&mut h);
            s.sub.as_ref().map(|x| std::sync::Arc::as_ptr(x) as usize).hash(&mut h);
        }
    }
    h.finish()
}

/// The commands that follow and keep something in the assembly.
fn following(cad: &Cad) -> Vec<(Plugin, PluginCommand)> {
    let Some(a) = cad.asm.as_ref().filter(|a| !a.a.plugin_data.is_empty()) else { return vec![] };
    let mut all: Vec<(Plugin, PluginCommand)> = super::with_found(|f| {
        let kept = f.plugins.iter().filter(|p| a.a.plugin_data.contains_key(&p.manifest.name));
        kept.filter_map(|p| p.manifest.commands.iter().find(|c| c.follows && c.edits.assembly).map(|c| (p.clone(), c.clone()))).collect()
    });
    all.retain(|(p, _)| super::grants::granted(p));
    all
}

pub fn system(cad: &mut Cad, kernel: &mut KernelRes) {
    if cad.home || cad.in_drawing || !cad.in_assembly() {
        STATE.with(|s| *s.borrow_mut() = State::default());
        return;
    }
    // Not in the middle of something.
    let busy = cad.lent || cad.loading.is_some() || cad.needs_rebuild || cad.pm.is_some() || cad.asm.as_ref().is_some_and(|a| a.busy() || a.dragging() || a.in_motion());
    if busy || super::busy() {
        return;
    }
    let all = following(cad);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if all.is_empty() && cad.asm.as_ref().is_none_or(|a| a.a.plugin_features.is_empty()) {
            *s = State::default();
            return;
        }
        let doc = format!("{:?} {}", cad.path, cad.doc.name);
        if s.doc != doc {
            // Another assembly: as it is now is as it was left.
            *s = State { doc, ..Default::default() };
        }
        answer(&mut s, cad, kernel);
        if s.run.is_some() {
            return;
        }
        for (plugin, cmd) in all {
            let now = sight(cad, &plugin.manifest.name);
            let seen = *s.seen.entry(plugin.manifest.name.clone()).or_insert(now);
            if seen == now {
                continue;
            }
            match s.since {
                Some((at, since)) if at == now => {
                    if since.elapsed() < REST {
                        crate::platform::wake();
                        return;
                    }
                }
                _ => {
                    s.since = Some((now, Instant::now()));
                    crate::platform::wake();
                    return;
                }
            }
            s.since = None;
            match start(cad, kernel, &plugin, &cmd) {
                Ok((running, work)) => s.run = Some(Run { plugin, cmd, running, work, saw: now, feature: None, start: Instant::now() }),
                Err(e) => {
                    cad.set_status(format!("{}: {e}", cmd.title));
                    s.seen.insert(plugin.manifest.name.clone(), now);
                }
            }
            return;
        }
        again(&mut s, cad, kernel);
    });
}

/// This feature's inputs were changed: it is made again, as a part of the
/// change that was made last.
pub fn remake(id: u32) {
    ASKED.with(|a| a.borrow_mut().insert(id));
    crate::platform::wake();
}

/// The next plugin feature whose inputs are elsewhere now, made again.
fn again(s: &mut State, cad: &mut Cad, kernel: &mut KernelRes) {
    let Some(a) = &cad.asm else { return };
    let mut next = None;
    for f in a.a.plugin_features.iter().filter(|f| !f.suppressed) {
        let (Some((plugin, cmd)), Some(inputs)) = (super::feature::command_of(f), f.inputs.as_object()) else { continue };
        let (now, moved) = super::feature::anchored(cad, &cmd, f.id, inputs);
        let moved = moved || ASKED.with(|a| a.borrow().contains(&f.id));
        if moved && super::grants::granted(&plugin) && s.failed.get(&f.id) != Some(&now) {
            next = Some((f.id, plugin, cmd, now));
            break;
        }
    }
    let Some((id, plugin, cmd, now)) = next else { return };
    // Wait until what moves is at rest.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (id, serde_json::to_string(&now).unwrap_or_default()).hash(&mut h);
    let mark = h.finish();
    if s.since.is_none_or(|(at, _)| at != mark) {
        s.since = Some((mark, Instant::now()));
    }
    if s.since.is_some_and(|(_, since)| since.elapsed() < REST) {
        crate::platform::wake();
        return;
    }
    s.since = None;
    ASKED.with(|a| a.borrow_mut().remove(&id));
    let run = super::work_dir().and_then(|work| {
        let mut r = super::feature::request(cad, &kernel.0, &plugin, &cmd, Some(id), &now, &work)?;
        r["event"] = "changed".into();
        Ok((super::start_asking(&plugin, &r, &work, cmd.asks)?, work))
    });
    match run {
        Ok((running, work)) => s.run = Some(Run { saw: 0, plugin, cmd, running, work, feature: Some((id, now)), start: Instant::now() }),
        Err(e) => could_not(s, cad, id, now, e),
    }
}

/// Shown at the feature in the tree; not tried again with the same inputs.
fn could_not(s: &mut State, cad: &mut Cad, id: u32, inputs: serde_json::Map<String, serde_json::Value>, why: String) {
    s.failed.insert(id, inputs);
    if let Some(f) = cad.asm.as_mut().and_then(|a| a.a.plugin_features.iter_mut().find(|f| f.id == id)) {
        cad.status = format!("{}: {}", f.name, why.lines().next().unwrap_or_default());
        f.error = Some(why.trim_end_matches("\nNothing was changed.").to_string());
    }
}

fn start(cad: &Cad, kernel: &KernelRes, plugin: &Plugin, cmd: &PluginCommand) -> Result<(Running, PathBuf), String> {
    let work = super::work_dir()?;
    let mut r = super::request(cad, &kernel.0, plugin, &cmd.id, cmd.format()?, &work, cmd.edits)?;
    r["event"] = "changed".into();
    Ok((super::start_asking(plugin, &r, &work, cmd.asks)?, work))
}

/// The answer of the one that runs, once there is one.
fn answer(s: &mut State, cad: &mut Cad, kernel: &mut KernelRes) {
    let Some(run) = &s.run else { return };
    run.running.pump(cad, &mut kernel.0);
    let done = match run.running.said().done {
        Some(d) => d,
        None if run.start.elapsed() > LONGEST => Err("it did not answer.".into()),
        None => return,
    };
    let Some(run) = s.run.take() else { return };
    let name = run.plugin.manifest.name.clone();
    if let Some((id, inputs)) = run.feature {
        let _ = std::fs::remove_dir_all(&run.work);
        // Moved again meanwhile, or gone: seen at the next look.
        let still = super::feature::get(cad, id).and_then(|f| f.inputs.as_object()).is_some_and(|o| super::feature::anchored(cad, &run.cmd, id, o).0 == inputs);
        if !still {
            return;
        }
        let by = edit::By::new(&name, &run.plugin.dir, run.cmd.edits);
        let want = edit::Want { id: Some(id), command: &run.cmd.id, base: &run.cmd.feature, inputs: &inputs };
        let made = done.and_then(|d| edit::apply_feature(cad, &mut kernel.0, &by, &d.edit.unwrap_or_else(|| serde_json::json!({})), &want, true));
        match made {
            Ok(_) => {
                s.failed.remove(&id);
            }
            Err(e) => could_not(s, cad, id, inputs, e),
        }
        return;
    }
    // Changed again meanwhile: asked again, about how it is now.
    if sight(cad, &name) == run.saw {
        let r = done.and_then(|d| match &d.edit {
            Some(e) => {
                let by = edit::By::new(&name, &run.plugin.dir, run.cmd.edits);
                edit::apply(cad, &mut kernel.0, &by, e, true).map(|_| d.message)
            }
            None => Ok(d.message),
        });
        match r {
            Ok(m) if m.is_empty() || m == "Done." => {}
            Ok(m) => cad.set_status(format!("{}: {m}", run.cmd.title)),
            Err(e) => cad.set_status(format!("{}: {}", run.cmd.title, e.lines().next().unwrap_or_default())),
        }
        // Its mates may have moved others; and what failed is not tried again.
        s.seen.insert(name.clone(), sight(cad, &name));
    }
    let _ = std::fs::remove_dir_all(&run.work);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::plugins::Edits;
    use bevy::math::DVec3;
    use serde_json::json;

    /// What a change of the user's leads to belongs to it, for Undo; and
    /// what the plugin itself made is not seen as a change.
    #[test]
    fn a_change_that_follows_is_undone_with_the_users() {
        let mut cad = Cad { home: false, ..Cad::default() };
        crate::assembly::start_new(&mut cad);
        let mut k = mendy_kernel::Kernel::new();
        let by = edit::By::new("Pipes", std::path::Path::new("/p"), Edits { part: false, assembly: true });
        let make = |tag: &str, x: f64| json!({"tool": "make_component", "args": {"tag": tag, "name": "Block", "position": [x, 0, 0], "steps": [{"tool": "box", "args": {"corner": [0, 0, 0], "size": [10, 10, 10]}}]}});
        // The user's own component stands for a pump.
        edit::apply(&mut cad, &mut k, &edit::By::new("Other", by.dir, by.edits), &json!({"steps": [make("pump", 0.0)]}), false).unwrap();
        edit::apply(&mut cad, &mut k, &by, &json!({"steps": [make("pipe", 20.0)], "data": {"run": 1}}), false).unwrap();
        let saw = sight(&cad, "Pipes");
        let at = |cad: &Cad, tag: &str| cad.asm.as_ref().unwrap().a.comps.iter().find(|c| c.tag.as_ref().unwrap().tag == tag).unwrap().pose.t.x;
        let undo = cad.asm.as_ref().unwrap().undo_len();
        let pump = cad.asm.as_ref().unwrap().a.comps[0].id;
        crate::assembly::place(&mut cad, pump, Some(DVec3::new(100.0, 0.0, 0.0)), None, None, None, None);
        crate::commands::rebuild(&mut cad, &mut k);
        assert_ne!(sight(&cad, "Pipes"), saw);
        let moved = sight(&cad, "Pipes");
        edit::apply(&mut cad, &mut k, &by, &json!({"steps": [make("pipe", 120.0)]}), true).unwrap();
        assert_eq!(sight(&cad, "Pipes"), moved, "its own components are not looked at");
        assert_eq!((at(&cad, "pump"), at(&cad, "pipe")), (100.0, 120.0));
        assert_eq!(cad.asm.as_ref().unwrap().undo_len(), undo + 1);
        assert!(cad.asm.as_mut().unwrap().step(true));
        assert_eq!((at(&cad, "pump"), at(&cad, "pipe")), (0.0, 20.0));
        assert_eq!(sight(&cad, "Pipes"), saw);
        assert!(cad.asm.as_mut().unwrap().step(false));
        assert_eq!((at(&cad, "pump"), at(&cad, "pipe")), (100.0, 120.0));
    }
}
