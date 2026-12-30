//! Panels a plugin docks at the right of the window, drawn by Mendy from
//! what the program answers, named in `"panels"` of plugin.json:
//!
//! ```json
//! "panels": [{ "id": "weights", "title": "Weights", "format": "step",
//!              "edits": false, "refresh": true }]
//! ```
//!
//! When it is opened, a button in it is clicked, a "live" field changes or
//! (with `refresh`) the model changes, the program is started with the usual
//! request and `"panel": {"id", "event": {"type": "open" | "button" | "row" |
//! "change" | "refresh", "id", "row"}, "values": {...}}`. It answers
//! `{"ok": true, "panel": {"title", "items": [...]}}`, with `"message"`, and,
//! for one that `edits`, `"edit": {"steps"}` as a command may.
//!
//! Items: `{"kind": "heading" | "label", "text"}`, `{"kind": "separator"}`,
//! `{"kind": "button", "id", "label"}`, `{"kind": "table", "id", "columns",
//! "rows"}` (rows with an id can be clicked), `{"kind": "progress", "value",
//! "text"}`, `{"kind": "link", "text", "url"}`; any other is a field, as a
//! command's inputs are (`"live": true` sends "change"), its value kept
//! while the panel is open, or set by `"value"`.

use std::path::PathBuf;

use bevy_egui::egui;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Input, Manifest, Picks, Plugin, Running};
use crate::commands::KernelRes;
use crate::state::Cad;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PanelDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub about: String,
    /// The model is written so with each request: "3mf", "stl", "step", "obj" or none.
    #[serde(default)]
    pub format: String,
    /// Its answers may change the open part or assembly.
    #[serde(default)]
    pub edits: super::Edits,
    /// It asks about the model while it runs.
    #[serde(default)]
    pub asks: bool,
    /// The CommandManager tab of its button; empty: "Plugins".
    #[serde(default)]
    pub ribbon: String,
    /// Asked again when the model changes.
    #[serde(default)]
    pub refresh: bool,
}

impl PanelDef {
    fn format(&self) -> Result<Option<crate::commands::Format>, String> {
        super::parse_format(&self.format)
    }
}

/// Why a plugin's panels cannot be used, if they cannot.
pub fn check(m: &Manifest) -> Option<String> {
    for p in &m.panels {
        if p.id.is_empty() || p.title.is_empty() {
            return Some("a panel needs an id and a title".into());
        }
        if let Err(e) = p.format() {
            return Some(e);
        }
    }
    None
}

/// An open panel.
struct Open {
    plugin: String,
    id: String,
    title: String,
    items: Vec<Value>,
    values: Map<String, Value>,
    /// The values of its live fields when last sent.
    sent: Map<String, Value>,
    picks: Picks,
    running: Option<(Running, PathBuf)>,
    /// Events not yet sent, oldest first.
    events: Vec<Value>,
    error: Option<String>,
    message: String,
    /// The model it last saw, and since when it differs.
    seen: u64,
    changed: Option<std::time::Instant>,
    closed: bool,
}

thread_local! {
    static OPEN: std::cell::RefCell<Vec<Open>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn find(plugin: &str, id: &str) -> Option<(Plugin, PanelDef)> {
    let p = super::plugins().into_iter().find(|p| p.manifest.name == plugin)?;
    let d = p.manifest.panels.iter().find(|d| d.id == id)?.clone();
    Some((p, d))
}

pub fn is_open(plugin: &str, id: &str) -> bool {
    OPEN.with(|o| o.borrow().iter().any(|p| p.plugin == plugin && p.id == id && !p.closed))
}

/// Opens a panel (it is asked what to show), once its plugin is allowed.
pub fn open(plugin: &str, id: &str) {
    let Some((p, d)) = find(plugin, id) else { return };
    if is_open(plugin, id) || !super::grants::ensure(&p, super::grants::Then::Panel { plugin: plugin.into(), panel: id.into() }) {
        return;
    }
    OPEN.with(|o| {
        o.borrow_mut().push(Open {
            plugin: plugin.into(),
            id: id.into(),
            title: d.title.clone(),
            items: vec![],
            values: Map::new(),
            sent: Map::new(),
            picks: Picks::default(),
            running: None,
            events: vec![json!({"type": "open"})],
            error: None,
            message: String::new(),
            seen: 0,
            changed: None,
            closed: false,
        })
    });
}

/// Opens it, or closes it if it is open.
pub fn toggle(plugin: &str, id: &str) {
    if is_open(plugin, id) {
        OPEN.with(|o| o.borrow_mut().retain(|p| !(p.plugin == plugin && p.id == id)));
    } else {
        open(plugin, id);
    }
}

/// The panels of the plugins, as rows of a menu that open or close them.
pub fn menu_items(ui: &mut egui::Ui) {
    for p in super::plugins() {
        for d in &p.manifest.panels {
            let on = is_open(&p.manifest.name, &d.id);
            let tip = if d.about.is_empty() { format!("Panel of {}", p.manifest.name) } else { format!("{}\nPanel of {}", d.about, p.manifest.name) };
            if ui.add(egui::Button::selectable(on, &d.title)).on_hover_text(tip).clicked() {
                toggle(&p.manifest.name, &d.id);
                ui.close();
            }
        }
    }
}

pub fn any() -> bool {
    super::plugins().iter().any(|p| !p.manifest.panels.is_empty())
}

/// The answers of the programs taken in, and the events sent: each panel
/// asks one thing at a time.
pub fn system(cad: &mut Cad, kernel: &mut KernelRes) {
    let mut edits: Vec<(Plugin, PanelDef, Value)> = vec![];
    let version = cad.shape_version;
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.retain(|p| !p.closed);
        for p in o.iter_mut() {
            let Some((def_plugin, def)) = find(&p.plugin, &p.id) else {
                p.closed = true;
                continue;
            };
            // What it asks, and its answer.
            if let Some(r) = &p.running {
                r.0.pump(cad, &mut kernel.0);
            }
            let said = p.running.as_ref().map(|r| r.0.said());
            if let Some(done) = said.and_then(|s| s.done) {
                p.running = None;
                match done {
                    Ok(d) => {
                        p.error = None;
                        p.message = if d.message == "Done." { String::new() } else { d.message.clone() };
                        if let Some(panel) = &d.panel {
                            if let Some(t) = panel["title"].as_str() {
                                p.title = t.to_string();
                            }
                            p.items = panel["items"].as_array().cloned().unwrap_or_default();
                            // Fields keep their values, unless the answer sets them.
                            for item in &p.items {
                                if let (Some(id), Some(v)) = (item["id"].as_str(), item.get("value")) {
                                    if !is_item(item) {
                                        p.values.insert(id.to_string(), v.clone());
                                    }
                                }
                            }
                        }
                        if let Some(e) = &d.edit {
                            if def.edits.any() {
                                edits.push((def_plugin, def.clone(), e.clone()));
                            } else {
                                p.error = Some("It answered with changes to the model, which its plugin.json does not allow (\"edits\"). Nothing was changed.".into());
                            }
                        }
                    }
                    Err(e) => p.error = Some(e),
                }
            }
            // The model changed: asked again once it has stayed so a moment.
            if def.refresh && !cad.home {
                if p.seen != version {
                    let since = *p.changed.get_or_insert_with(std::time::Instant::now);
                    if since.elapsed() > std::time::Duration::from_millis(400) && p.running.is_none() && !cad.lent {
                        p.seen = version;
                        p.changed = None;
                        if !p.events.iter().any(|e| e["type"] == "refresh" || e["type"] == "open") {
                            p.events.push(json!({"type": "refresh"}));
                        }
                    }
                }
            }
        }
    });
    for (pl, def, edit) in edits {
        let (plugin, id) = (pl.manifest.name.clone(), def.id.clone());
        let r = super::edit::apply(cad, &mut kernel.0, &super::edit::By::new(&plugin, &pl.dir, def.edits), &edit, false).map(|n| super::edit::told(cad, n));
        OPEN.with(|o| {
            if let Some(p) = o.borrow_mut().iter_mut().find(|p| p.plugin == plugin && p.id == id) {
                match r {
                    Ok(what) => p.message = format!("{}{}{what}", p.message, if p.message.is_empty() { "" } else { "\n" }),
                    Err(e) => p.error = Some(e),
                }
            }
        });
    }
    // The next event of each panel that waits for none.
    if cad.lent || cad.loading.is_some() {
        return;
    }
    let next: Vec<(String, String, Value, Map<String, Value>)> = OPEN.with(|o| {
        o.borrow_mut()
            .iter_mut()
            .filter(|p| p.running.is_none() && !p.events.is_empty())
            .map(|p| {
                let e = p.events.remove(0);
                (p.plugin.clone(), p.id.clone(), e, p.values.clone())
            })
            .collect()
    });
    for (plugin, id, event, values) in next {
        let Some((pl, def)) = find(&plugin, &id) else { continue };
        let started = (|| {
            let format = def.format()?;
            if format.is_some() && (cad.home || cad.in_drawing) {
                return Err("Open a part to see this.".to_string());
            }
            if def.edits.any() && !def.edits.fits(cad) {
                return Err(format!("Open {} to use this.", def.edits.what()));
            }
            if format.is_some() && (cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild) {
                return Err("Shown again when the sketch or command is finished.".to_string());
            }
            let work = super::work_dir()?;
            let mut r = super::request(cad, &kernel.0, &pl, &def.id, format, &work, def.edits)?;
            r["panel"] = json!({"id": def.id, "event": event, "values": values});
            Ok((super::start_asking(&pl, &r, &work, def.asks)?, work))
        })();
        OPEN.with(|o| {
            if let Some(p) = o.borrow_mut().iter_mut().find(|p| p.plugin == plugin && p.id == id) {
                p.seen = version;
                match started {
                    Ok(r) => p.running = Some(r),
                    Err(e) => p.error = Some(e),
                }
            }
        });
    }
}

/// Is it one of a panel's own items, not a field?
fn is_item(v: &Value) -> bool {
    matches!(v["kind"].as_str().unwrap_or_default(), "heading" | "label" | "separator" | "button" | "table" | "progress" | "link")
}

/// The open panels, docked at the right.
pub fn dock(root: &mut egui::Ui, cad: &mut Cad) {
    if OPEN.with(|o| o.borrow().is_empty()) {
        return;
    }
    egui::Panel::right("plugin_panels").resizable(true).default_size(300.0).min_size(220.0).show(root, |ui| {
        egui::ScrollArea::vertical().id_salt("plugin_panels_scroll").auto_shrink([false, false]).show(ui, |ui| {
            OPEN.with(|o| {
                let mut o = o.borrow_mut();
                for p in o.iter_mut().filter(|p| !p.closed) {
                    let Some((plugin, def)) = find(&p.plugin, &p.id) else { continue };
                    draw(ui, cad, &plugin, &def, p);
                    ui.add_space(8.0);
                }
            });
        });
    });
}

fn draw(ui: &mut egui::Ui, cad: &mut Cad, plugin: &Plugin, def: &PanelDef, p: &mut Open) {
    let inputs: Vec<Input> = p.items.iter().filter(|i| !is_item(i)).filter_map(|i| serde_json::from_value::<Input>(i.clone()).ok()).filter(|i| !i.id.is_empty()).collect();
    for i in &inputs {
        p.values.entry(i.id.clone()).or_insert_with(|| i.first());
    }
    p.picks.sync(cad, &inputs, &mut p.values);
    // Its heading: picture, title, ask again, close.
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        let icon = if def.icon.is_empty() { &plugin.manifest.icon } else { &def.icon };
        if !super::draw_icon(ui, &plugin.dir, icon, r) {
            crate::icons::paint(ui.painter(), r, crate::icons::Icon::Options, true);
        }
        ui.label(egui::RichText::new(&p.title).strong().size(14.0)).on_hover_text(format!("Panel of {}", plugin.manifest.name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::icons::icon_button(ui, crate::icons::Icon::Cross, 14.0, None, false, true, "Close the panel").clicked() {
                p.closed = true;
            }
            if crate::icons::icon_button(ui, crate::icons::Icon::Rebuild, 14.0, None, false, p.running.is_none(), "Ask it again").clicked() {
                p.events.push(json!({"type": "refresh"}));
            }
            if p.running.is_some() {
                ui.spinner();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        });
    });
    ui.separator();
    if let Some(e) = &p.error {
        ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(220, 70, 60)));
    }
    if !p.message.is_empty() {
        ui.label(egui::RichText::new(&p.message).weak());
    }
    let busy = p.running.is_some();
    let mut events = vec![];
    // Fields between items are drawn together, as in a dialog.
    let mut run: Vec<Input> = vec![];
    let flush = |ui: &mut egui::Ui, run: &mut Vec<Input>, values: &mut Map<String, Value>, picks: &mut Picks| {
        if !run.is_empty() {
            super::fields(ui, &plugin.dir, run, values, picks);
            run.clear();
        }
    };
    for (n, item) in p.items.iter().enumerate() {
        let text = item["text"].as_str().unwrap_or_default();
        let id = item["id"].as_str().unwrap_or_default();
        if !is_item(item) {
            if let Some(i) = inputs.iter().find(|i| i.id == id) {
                run.push(i.clone());
            }
            continue;
        }
        flush(ui, &mut run, &mut p.values, &mut p.picks);
        match item["kind"].as_str().unwrap_or_default() {
            "heading" => {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(text).strong());
            }
            "label" => {
                let t = egui::RichText::new(text);
                ui.add(egui::Label::new(if item["weak"].as_bool() == Some(true) { t.weak() } else { t }).wrap());
            }
            "separator" => {
                ui.separator();
            }
            "button" => {
                let label = item["label"].as_str().unwrap_or(text);
                if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                    events.push(json!({"type": "button", "id": id}));
                }
            }
            "progress" => {
                let v = item["value"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                let mut bar = egui::ProgressBar::new(v);
                bar = if text.is_empty() { bar.show_percentage() } else { bar.text(text) };
                ui.add(bar);
            }
            "link" => {
                let url = item["url"].as_str().unwrap_or_default();
                if url.starts_with("https://") || url.starts_with("http://") {
                    ui.hyperlink_to(if text.is_empty() { url } else { text }, url);
                }
            }
            "table" => {
                if let Some(e) = table(ui, item, (n, busy)) {
                    events.push(e);
                }
            }
            _ => {}
        }
    }
    flush(ui, &mut run, &mut p.values, &mut p.picks);
    p.picks.after(cad);
    // Live fields: sent once they have stopped changing.
    let live: Map<String, Value> = inputs.iter().filter(|i| p.items.iter().any(|x| x["id"] == i.id.as_str() && x["live"].as_bool() == Some(true))).map(|i| (i.id.clone(), p.values.get(&i.id).cloned().unwrap_or_default())).collect();
    if !live.is_empty() && !ui.ctx().egui_is_using_pointer() && !ui.ctx().egui_wants_keyboard_input() {
        if p.sent.is_empty() {
            p.sent = live.clone();
        } else if live != p.sent {
            let id = live.iter().find(|(k, v)| p.sent.get(*k) != Some(*v)).map(|(k, _)| k.clone()).unwrap_or_default();
            p.sent = live;
            events.push(json!({"type": "change", "id": id}));
        }
    }
    p.events.extend(events);
}

/// A table; a click on a row of one with an id is an event.
fn table(ui: &mut egui::Ui, item: &Value, (n, busy): (usize, bool)) -> Option<Value> {
    let id = item["id"].as_str().unwrap_or_default();
    let cell = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(x) => x.as_f64().map(|f| format!("{}", (f * 1e4).round() / 1e4)).unwrap_or_default(),
        other => other.to_string(),
    };
    let columns: Vec<String> = item["columns"].as_array().map(|c| c.iter().map(cell).collect()).unwrap_or_default();
    let rows = item["rows"].as_array().cloned().unwrap_or_default();
    let mut clicked = None;
    egui::Grid::new(("plugin_table", id, n)).striped(true).num_columns(columns.len().max(1)).spacing([10.0, 3.0]).show(ui, |ui| {
        for c in &columns {
            ui.label(egui::RichText::new(c).strong().size(11.5));
        }
        if !columns.is_empty() {
            ui.end_row();
        }
        for (r, row) in rows.iter().enumerate() {
            let cells = row.as_array().cloned().unwrap_or_else(|| vec![row.clone()]);
            for c in &cells {
                let l = ui.add(egui::Label::new(cell(c)).sense(if id.is_empty() || busy { egui::Sense::hover() } else { egui::Sense::click() }));
                if l.clicked() {
                    clicked = Some(r);
                }
            }
            ui.end_row();
        }
    });
    clicked.map(|r| json!({"type": "row", "id": id, "row": r}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_are_checked() {
        let m: Manifest = serde_json::from_value(json!({"name": "P", "run": ["p"], "panels": [{"id": "w", "title": "Weights", "format": "step", "refresh": true}]})).unwrap();
        assert_eq!(check(&m), None);
        assert!(m.panels[0].refresh);
        let m: Manifest = serde_json::from_value(json!({"name": "P", "run": ["p"], "panels": [{"id": "w", "title": "W", "format": "dwg"}]})).unwrap();
        assert!(check(&m).unwrap().contains("dwg"));
        let m: Manifest = serde_json::from_value(json!({"name": "P", "run": ["p"], "panels": [{"id": "", "title": "W"}]})).unwrap();
        assert!(check(&m).is_some());
    }

    #[test]
    fn items_and_fields_are_told_apart() {
        assert!(is_item(&json!({"kind": "table"})));
        assert!(!is_item(&json!({"kind": "number", "id": "t"})));
        assert!(!is_item(&json!({"id": "t"})));
    }
}
