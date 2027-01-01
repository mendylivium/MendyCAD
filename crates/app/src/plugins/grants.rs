//! What a plugin may do, as the user agreed to when it was installed or
//! first used. A plugin is a program of its own, which Mendy cannot hold to
//! anything: what is shown is what it asks Mendy for (the model, changes to
//! it, file formats, panels, the AI) and what it says it does besides (the
//! internet, folders). An update that asks for more is asked about again.
//! The plugins that came with Mendy are trusted as Mendy is.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use bevy_egui::egui;

use super::{Manifest, Plugin};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grant {
    /// What was agreed to (see [`hash`]).
    pub hash: String,
    /// Its commands may be used by the AI assistant and over MCP.
    #[serde(default = "yes")]
    pub ai: bool,
}

fn yes() -> bool {
    true
}

static GRANTS: Mutex<Option<BTreeMap<String, Grant>>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("plugin-grants.json"))
}

fn with<R>(f: impl FnOnce(&mut BTreeMap<String, Grant>) -> R) -> R {
    let mut g = GRANTS.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(|| {
        if cfg!(test) {
            return BTreeMap::new();
        }
        path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    f(map)
}

fn save(map: &BTreeMap<String, Grant>) {
    if cfg!(test) {
        return;
    }
    let Some(p) = path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, serde_json::to_string_pretty(map).unwrap_or_default());
}

/// A plugin's name in the grants: its folder's.
pub fn key(p: &Plugin) -> String {
    p.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.manifest.name.clone())
}

/// Whether it came with Mendy (not in the user's plugin folder).
pub fn bundled(p: &Plugin) -> bool {
    !super::folder().is_some_and(|f| p.dir.starts_with(f))
}

/// One thing a plugin asks for, in words: a heading and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub what: &'static str,
    pub detail: String,
}

/// Everything a plugin asks for, in the order shown.
pub fn asks(m: &Manifest) -> Vec<Ask> {
    let mut v = vec![];
    let mut ask = |what: &'static str, detail: String| v.push(Ask { what, detail });
    ask("Runs a program", format!("{} runs on this computer as you do, with your files.", m.run.join(" ")));
    let mut formats: Vec<String> = m.commands.iter().map(|c| c.format.to_uppercase()).chain(m.panels.iter().map(|p| p.format.to_uppercase())).chain(m.formats.iter().filter(|f| f.export).map(|f| f.via().to_uppercase())).filter(|f| !f.is_empty() && f != "NONE").collect();
    formats.sort();
    formats.dedup();
    if !formats.is_empty() {
        ask("Reads the model", format!("Mendy writes it as {} for the program.", formats.join(", ")));
    }
    let edits: Vec<&str> = m.commands.iter().filter(|c| c.edits.part).map(|c| c.title.as_str()).chain(m.panels.iter().filter(|p| p.edits.part).map(|p| p.title.as_str())).collect();
    if !edits.is_empty() {
        ask("Changes the open part", format!("{}: with Mendy's modelling commands, one step to undo.", edits.join(", ")));
    }
    let edits: Vec<&str> = m.commands.iter().filter(|c| c.edits.assembly).map(|c| c.title.as_str()).chain(m.panels.iter().filter(|p| p.edits.assembly).map(|p| p.title.as_str())).collect();
    if !edits.is_empty() {
        ask("Changes the open assembly", format!("{}: places, makes, mates and removes components, one step to undo.", edits.join(", ")));
    }
    let draws: Vec<&str> = m.commands.iter().filter(|c| c.draws).map(|c| c.title.as_str()).collect();
    if !draws.is_empty() {
        ask("Makes drawings", format!("{}: sheets of its own in the drawing of the model, one step to undo.", draws.join(", ")));
    }
    let follows: Vec<&str> = m.commands.iter().filter(|c| c.follows || c.is_feature() && c.edits.assembly).map(|c| c.title.as_str()).collect();
    if !follows.is_empty() {
        ask("Runs by itself", format!("{}: when you change an assembly it was used in.", follows.join(", ")));
    }
    let asks: Vec<&str> = m.commands.iter().filter(|c| c.asks).map(|c| c.title.as_str()).chain(m.panels.iter().filter(|p| p.asks).map(|p| p.title.as_str())).collect();
    if !asks.is_empty() {
        ask("Asks about the model", format!("{}: faces, sizes, mass and interference, while it runs.", asks.join(", ")));
    }
    if !m.commands.is_empty() {
        ask("Makes parts and files", "Its answers may open new parts and write files in a folder of its own.".into());
    }
    for f in &m.formats {
        let exts = f.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
        if f.import {
            ask("Opens files", format!("{} ({exts}) with File > Open.", f.name));
        }
        if f.export {
            ask("Exports files", format!("{} ({exts}) with File > Export.", f.name));
        }
    }
    if !m.themes.is_empty() {
        let names: Vec<String> = m.themes.iter().map(|t| std::path::Path::new(t).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).collect();
        ask("Adds color themes", format!("{} (Options > General). A theme is colors only: no program runs.", names.join(", ")));
    }
    if !m.panels.is_empty() {
        ask("Adds panels", m.panels.iter().map(|p| p.title.clone()).collect::<Vec<_>>().join(", "));
    }
    if let Some(l) = &m.library {
        ask("Brings parts", format!("{} parts to drag into assemblies.", l.items.len()));
    }
    if m.commands.iter().any(|c| c.ai) {
        ask("Works for the AI", "The AI assistant and AI programs (MCP) may run its commands.".into());
    }
    let d = &m.permissions;
    if d.network {
        ask("Uses the internet", "It says so itself.".into());
    }
    if !d.files.is_empty() {
        ask("Reads or writes folders", format!("{} (it says so itself).", d.files.join(", ")));
    }
    if !d.about.trim().is_empty() {
        ask("In its own words", d.about.trim().to_string());
    }
    v
}

/// What is agreed to, as a fingerprint: an update asking for more differs.
pub fn hash(m: &Manifest) -> String {
    let text: Vec<String> = asks(m).iter().map(|a| format!("{}: {}", a.what, a.detail)).collect();
    // FNV-1a: the same on every computer and in every version.
    let h = text.join("\n").bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

/// Whether it may run.
pub fn granted(p: &Plugin) -> bool {
    bundled(p) || with(|g| g.get(&key(p)).is_some_and(|g| g.hash == hash(&p.manifest)))
}

/// Whether the AI may run its commands.
pub fn ai(p: &Plugin) -> bool {
    granted(p) && with(|g| g.get(&key(p)).is_none_or(|g| g.ai))
}

/// The user agreed: it may run, and (or not) for the AI.
pub fn grant(key: &str, m: &Manifest, ai: bool) {
    with(|g| {
        g.insert(key.to_string(), Grant { hash: hash(m), ai });
        save(g);
    });
}

/// The AI may (or may not) run its commands from now on.
pub fn set_ai(p: &Plugin, on: bool) {
    let h = if granted(p) { hash(&p.manifest) } else { return };
    with(|g| {
        g.entry(key(p)).or_insert(Grant { hash: h, ai: true }).ai = on;
        save(g);
    });
}

/// Taken away when it is removed: put back, it is asked about again.
pub fn forget(key: &str) {
    with(|g| {
        if g.remove(key).is_some() {
            save(g);
        }
    });
}

/// What it asks for, as a list to read before agreeing.
pub fn review(ui: &mut egui::Ui, m: &Manifest) {
    egui::Grid::new(("plugin_asks", &m.name)).num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
        for a in asks(m) {
            ui.label(egui::RichText::new(a.what).strong());
            ui.add(egui::Label::new(&a.detail).wrap());
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.label(egui::RichText::new("A plugin is a program of its own. Mendy shows what it asks for, but cannot stop it doing more: only allow plugins you trust.").weak().size(11.0));
}

/// What was being done when it was asked about: done once it is allowed.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Command { plugin: String, command: String },
    /// Edit Feature: the feature's number.
    Edit { id: u32 },
    Panel { plugin: String, panel: String },
    Import { plugin: String, format: String, path: PathBuf },
    Export { plugin: String, format: String },
}

thread_local! {
    static ASKING: std::cell::RefCell<Option<(Plugin, Then, bool)>> = const { std::cell::RefCell::new(None) };
    static ALLOWED: std::cell::RefCell<Option<Then>> = const { std::cell::RefCell::new(None) };
}

/// True if it may run; else the user is asked, and `then` is done after.
pub fn ensure(p: &Plugin, then: Then) -> bool {
    if granted(p) {
        return true;
    }
    ASKING.with(|a| *a.borrow_mut() = Some((p.clone(), then, true)));
    false
}

/// What was allowed just now, to be done.
pub fn take_allowed() -> Option<Then> {
    ALLOWED.with(|a| a.borrow_mut().take())
}

/// The question, while it is asked.
pub fn window(ctx: &egui::Context) {
    let Some((p, then, mut ai)) = ASKING.with(|a| a.borrow().clone()) else { return };
    let (mut allow, mut cancel) = (false, false);
    let mut open = true;
    egui::Window::new(format!("Allow {}?", p.manifest.name)).id(egui::Id::new("plugin_consent")).open(&mut open).collapsible(false).resizable(false).default_width(440.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(440.0);
        let m = &p.manifest;
        let by = if m.author.is_empty() { m.version.clone() } else { format!("{} · {}", m.version, m.author) };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
            if !super::draw_plugin_icon(ui, &p, r) {
                crate::icons::paint(ui.painter(), r.shrink(4.0), crate::icons::Icon::Options, true);
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(&m.name).strong().size(15.0));
                ui.label(egui::RichText::new(by).weak().size(11.0));
            });
        });
        ui.label("It has not been used on this computer yet, or an update asks for more. It asks to:");
        ui.add_space(4.0);
        review(ui, m);
        if m.commands.iter().any(|c| c.ai) {
            ui.checkbox(&mut ai, "Let the AI assistant use its commands");
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.button("Cancel").clicked();
                allow = ui.add(egui::Button::new(egui::RichText::new("Allow").strong()).fill(ui.visuals().selection.bg_fill)).clicked();
            });
        });
    });
    cancel |= !open || ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if allow {
        grant(&key(&p), &p.manifest, ai);
        ASKING.with(|a| *a.borrow_mut() = None);
        ALLOWED.with(|a| *a.borrow_mut() = Some(then));
    } else if cancel {
        ASKING.with(|a| *a.borrow_mut() = None);
    } else {
        ASKING.with(|a| {
            if let Some(x) = a.borrow_mut().as_mut() {
                x.2 = ai;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(json: serde_json::Value) -> Manifest {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn what_a_plugin_asks_for() {
        let m = manifest(serde_json::json!({
            "name": "Weights", "run": ["weights"],
            "commands": [{"id": "fix", "title": "Fix Walls", "format": "step", "edits": true}],
            "formats": [{"id": "ply", "name": "Stanford PLY", "extensions": ["ply"], "import": true, "export": true}],
            "panels": [{"id": "list", "title": "Weights"}],
            "themes": ["themes/ocean.json"],
            "permissions": {"network": true}
        }));
        let what: Vec<&str> = asks(&m).iter().map(|a| a.what).collect();
        assert_eq!(what, ["Runs a program", "Reads the model", "Changes the open part", "Makes parts and files", "Opens files", "Exports files", "Adds color themes", "Adds panels", "Works for the AI", "Uses the internet"]);
        assert!(asks(&m)[1].detail.contains("STEP"), "{:?}", asks(&m)[1]);
        // An update that asks for more is another thing to agree to; a new version alone is not.
        let mut same = m.clone();
        same.version = "2.0".into();
        assert_eq!(hash(&m), hash(&same));
        let mut more = m.clone();
        more.permissions.files = vec!["~/Documents".into()];
        assert_ne!(hash(&m), hash(&more));
    }

    #[test]
    fn a_plugin_is_allowed_once_agreed_to() {
        let dir = std::env::temp_dir().join("mendy-grants-test").join("not-in-the-user-folder");
        let p = Plugin { dir, manifest: manifest(serde_json::json!({"name": "X", "run": ["x"], "commands": [{"id": "a", "title": "A"}]})) };
        // Not in the user's folder: it came with Mendy.
        assert!(bundled(&p) && granted(&p) && ai(&p));
        grant("k", &p.manifest, false);
        assert!(with(|g| g.get("k").is_some_and(|g| !g.ai && g.hash == hash(&p.manifest))));
        forget("k");
        assert!(with(|g| !g.contains_key("k")));
    }
}
