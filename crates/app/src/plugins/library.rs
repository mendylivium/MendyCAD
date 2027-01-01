//! Parts a plugin brings, in a pane at the right as Mendy's own Hardware:
//!
//! ```json
//! "library": { "title": "Piping Parts", "ribbon": "Piping", "items": [
//!   { "id": "gate", "group": "Valves", "label": "Gate Valve", "icon": "gate.png", "part": "parts/gate.mcpart" },
//!   { "id": "flange", "group": "Flanges", "label": "Weld Neck Flange", "command": "flange", "inputs": { "type": "Weld neck" } }] }
//! ```
//!
//! An item is dragged into the assembly. One with a `"command"` opens that
//! command with these inputs, the place it was dropped at the first of its
//! points; one with a `"part"` file is placed as it is. Dropped on a port of
//! a component, a part goes against it: the ports face each other. A click
//! on an item is the same, with the place still to be picked.
//!
//! With `"into": {"command": "route", "input": "valves", "on": ["pipe"]}` an
//! item that is dropped on a component a feature of that command made, with
//! the tag pipe1, pipe2..., becomes a point more of that feature: its
//! PropertyManager opens with it. The point is on the axis of the cylinder,
//! and has `"item": {"id", "inputs"}`.

use std::cell::RefCell;

use bevy::math::{DQuat, DVec3, Vec2};
use bevy_egui::egui::{self, Align2, Color32, FontId, Rect, Sense, pos2, vec2};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Plugin, edit, points};
use crate::commands::KernelRes;
use crate::state::{Cad, Sel};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub about: String,
    /// The CommandManager tab of its button; empty: "Plugins".
    #[serde(default)]
    pub ribbon: String,
    #[serde(default)]
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Item {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub icon: String,
    /// A command of the plugin, opened with these inputs.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub inputs: Map<String, Value>,
    /// A part file in the plugin's folder.
    #[serde(default)]
    pub part: String,
    /// Dropped on what a feature made, it goes into that.
    #[serde(default)]
    pub into: Option<Into>,
}

/// The input of a feature an item is added to.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Into {
    pub command: String,
    pub input: String,
    /// The tags of the components it goes on, without their numbers.
    pub on: Vec<String>,
}

/// Why a plugin's library cannot be used, if it cannot.
pub fn check(m: &super::Manifest) -> Option<String> {
    let l = m.library.as_ref()?;
    l.items.iter().find_map(|i| {
        let command = m.commands.iter().any(|c| c.id == i.command);
        let outside = std::path::Path::new(&i.part).components().any(|c| !matches!(c, std::path::Component::Normal(_)));
        let no_into = |t: &&Into| !m.commands.iter().any(|c| c.id == t.command && c.is_feature() && c.inputs.iter().any(|x| x.id == t.input && x.kind == "points"));
        if let Some(t) = i.into.as_ref().filter(no_into) {
            return Some(format!("library item {}: there is no feature command {} with points {}", i.id, t.command, t.input));
        }
        match (i.command.is_empty(), i.part.is_empty()) {
            _ if i.id.is_empty() || i.label.is_empty() => Some("a library item needs an id and a label".into()),
            (false, true) if !command => Some(format!("library item {}: there is no command {}", i.id, i.command)),
            (true, false) if outside => Some(format!("library item {}: its part must be in the plugin's folder", i.id)),
            (false, true) | (true, false) => None,
            _ => Some(format!("library item {} needs a command or a part", i.id)),
        }
    })
}

/// Has it something for what is in front?
pub fn fits(cad: &Cad, p: &Plugin, l: &Library) -> bool {
    l.items.iter().any(|i| p.manifest.commands.iter().find(|c| c.id == i.command).map_or(cad.in_assembly(), |c| c.fits(cad)))
}

/// The feature an item goes into, where it was put, and the pipe there.
pub struct Onto {
    pub feature: u32,
    pub name: String,
    pub at: DVec3,
    pub along: DVec3,
    pub radius: f64,
}

/// What an item that is put there would go into, if it does not stand on
/// its own: the feature that made the component under it.
pub fn onto(cad: &Cad, p: &Plugin, i: &Item, s: &points::Spot) -> Option<Onto> {
    let t = i.into.as_ref()?;
    let ((from, along), radius) = s.axis.zip(s.radius).filter(|_| s.kind == "face")?;
    let tag = cad.asm.as_ref().filter(|_| cad.in_assembly())?.a.comp(s.comp?)?.tag.as_ref()?;
    let f = super::feature::get(cad, tag.feature?)?;
    let ours = f.plugin == p.manifest.name && f.command == t.command && !f.suppressed;
    let along = along.try_normalize()?;
    (ours && t.on.iter().any(|o| o == tag.tag.trim_end_matches(|c: char| c.is_ascii_digit()))).then(|| Onto { feature: f.id, name: f.name.clone(), at: from + along * (s.at - from).dot(along), along, radius })
}

/// The same for a place given by its numbers, which may be in the pipe.
pub fn onto_at(cad: &Cad, p: &Plugin, i: &Item, at: DVec3) -> Option<Onto> {
    i.into.as_ref()?;
    if let Some(o) = onto(cad, p, i, &points::known(cad, at)) {
        return Some(o);
    }
    // (A port, or the middle of a rim, is where a pipe ends.)
    let on = |n: usize| {
        let f = &cad.out.faces[n];
        let ((from, d), r) = f.axis.zip(f.radius)?;
        let d = d.try_normalize()?;
        let t = (at - from).dot(d);
        let ends = f.edges.iter().filter_map(|e| cad.out.edges.get(*e)).flat_map(|e| e.fine.iter()).map(|q| (*q - from).dot(d));
        let (lo, hi) = ends.fold((f64::MAX, f64::MIN), |a, x| (a.0.min(x), a.1.max(x)));
        let inside = t > lo + 1e-3 && t < hi - 1e-3 && (at - from - d * t).length() <= r * 1.05;
        inside.then(|| onto(cad, p, i, &points::on_face(cad, n, at))).flatten()
    };
    (0..cad.out.faces.len()).find_map(on)
}

/// Why an item that is put there does not go into the feature it is meant
/// for: another piece of it is at that place (an elbow, a tee).
pub fn no_room(cad: &Cad, p: &Plugin, i: &Item, at: DVec3) -> Option<String> {
    let t = i.into.as_ref()?;
    let asm = cad.asm.as_ref().filter(|_| cad.in_assembly())?;
    let on = asm.a.comps.iter().find(|c| {
        let ours = c.tag.as_ref().and_then(|t| super::feature::get(cad, t.feature?)).is_some_and(|f| f.plugin == p.manifest.name && f.command == t.command);
        if !ours || c.hidden || c.suppressed {
            return false;
        }
        let faces = (0..cad.out.faces.len()).filter(|n| asm.comp_of(&Sel::Face(*n)) == Some(c.id));
        let points = faces.flat_map(|n| cad.out.faces[n].edges.iter()).filter_map(|e| cad.out.edges.get(*e)).flat_map(|e| e.fine.iter().copied());
        let (lo, hi) = points.fold((DVec3::MAX, DVec3::MIN), |b, q| (b.0.min(q), b.1.max(q)));
        at.cmpge(lo - 1e-3).all() && at.cmple(hi + 1e-3).all()
    })?;
    let f = super::feature::get(cad, on.tag.as_ref()?.feature?)?;
    Some(format!("It stands on its own and did not go into {}: {} is at that place. To cut it into a pipe, give a point on a straight piece of the pipe, farther from that.", f.name, asm.a.comp_name(on.id)))
}

/// The point an item is in the feature it goes into.
pub fn point(i: &Item, o: &Onto) -> Value {
    json!({"kind": "free", "point": points::xyz(o.at), "item": {"id": i.id, "inputs": i.inputs}})
}

/// An item on its way into the assembly.
struct Hand {
    plugin: Plugin,
    item: Item,
    /// Under the button still; else it is placed by a click.
    dragged: bool,
}

const COMES: u8 = 20;

thread_local! {
    /// The place the Design Library was opened at, while it is open.
    static OPEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The frames left to bring that in sight: what unfolds takes a while.
    static COMING: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// What is searched for.
    static SEARCH: RefCell<String> = const { RefCell::new(String::new()) };
    static HAND: RefCell<Option<Hand>> = const { RefCell::new(None) };
    static DROP: RefCell<Option<(Plugin, Item, points::Spot)>> = const { RefCell::new(None) };
}

pub(super) const OWNER: &str = " library";

/// Is the Design Library open at this (a plugin by its name)?
pub fn is_open(place: &str) -> bool {
    OPEN.with(|o| o.borrow().as_deref() == Some(place))
}

/// Is it open at all?
pub fn any_open() -> bool {
    OPEN.with(|o| o.borrow().is_some())
}

/// Opens it at one of its places: that is unfolded, and brought in sight.
pub fn show(place: &str) {
    OPEN.with(|o| *o.borrow_mut() = Some(place.to_string()));
    SEARCH.with(|s| s.borrow_mut().clear());
    COMING.with(|c| c.set(COMES));
}

pub fn close() {
    OPEN.with(|o| *o.borrow_mut() = None);
}

pub fn toggle(place: &str) {
    if is_open(place) { close() } else { show(place) }
}

/// Is what it was opened at still on its way into sight?
pub fn coming() -> bool {
    COMING.with(|c| c.get() > 1)
}

pub fn title(p: &Plugin) -> Option<String> {
    let l = p.manifest.library.as_ref()?;
    Some(if l.title.is_empty() { format!("{} Library", p.manifest.name) } else { l.title.clone() })
}

fn icon<'a>(p: &'a Plugin, i: &'a Item) -> &'a str {
    if !i.icon.is_empty() {
        return &i.icon;
    }
    p.manifest.commands.iter().find(|c| c.id == i.command && !c.icon.is_empty()).map_or(&p.manifest.icon, |c| &c.icon)
}

/// A place in the Design Library, with its title to fold it: the hardware,
/// a folder, a plugin.
pub(super) fn place(ui: &mut egui::Ui, name: &str, open: bool, icon: impl FnOnce(&egui::Ui, Rect), title: &str, body: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let id = egui::Id::new(("design library", name));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let here = is_open(name) && COMING.with(|c| c.get()) > 0;
    if here {
        state.set_open(true);
    }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    ui.painter().rect_filled(r, 0.0, if resp.hovered() { Color32::from_rgb(224, 232, 243) } else { Color32::from_rgb(236, 239, 244) });
    let arrow = Rect::from_center_size(pos2(r.left() + 11.0, r.center().y), vec2(12.0, 12.0));
    egui::collapsing_header::paint_default_icon(ui, state.openness(ui.ctx()), &resp.clone().with_new_rect(arrow));
    icon(ui, Rect::from_center_size(pos2(r.left() + 29.0, r.center().y), vec2(17.0, 17.0)));
    ui.painter_at(r).text(pos2(r.left() + 43.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(13.0), Color32::from_rgb(30, 34, 42));
    if resp.clicked() {
        state.toggle(ui);
    }
    if here {
        resp.scroll_to_me(Some(egui::Align::TOP));
    }
    state.show_body_unindented(ui, body);
    state.store(ui.ctx());
    resp
}

/// The Design Library: the hardware, the folders of the user, and the parts
/// of the plugins, in one pane with one search.
pub fn pane(root: &mut egui::Ui, cad: &mut Cad) {
    if cad.home || cad.in_drawing || !any_open() {
        return;
    }
    let libraries: Vec<Plugin> = super::with_found(|f| f.plugins.iter().filter(|p| p.manifest.library.as_ref().is_some_and(|l| fits(cad, p, l))).cloned().collect());
    // (The browser has no folders, and a part takes no components.)
    let folders = !crate::platform::WEB && cad.in_assembly();
    let mut shut = false;
    egui::Panel::right("design_library").resizable(true).default_size(290.0).min_size(240.0).max_size(520.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 252)).stroke(egui::Stroke::new(1.0, Color32::from_rgb(205, 208, 214)))).show(root, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                crate::icons::paint(ui.painter(), r, super::shelf::ICON, true);
                ui.label(egui::RichText::new(super::shelf::TITLE).strong().size(14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    shut = ui.small_button("x").on_hover_text("Close").clicked();
                    if folders {
                        super::shelf::buttons(ui, cad);
                    }
                });
            });
            SEARCH.with(|s| super::shelf::search_box(ui, &mut s.borrow_mut()));
            let help = if cad.in_assembly() { "Drag a part onto a hole, a port or a face: it is sized and mated where it can be." } else { "Choose a piece, then Open as Part." };
            ui.label(egui::RichText::new(help).weak().small());
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            crate::hardware::edit_panel(ui, cad);
            let search = SEARCH.with(|s| s.borrow().trim().to_string());
            if !search.is_empty() {
                let mut any = crate::hardware::found(ui, cad, &search);
                if folders {
                    any |= super::shelf::hits(ui, cad, &search);
                }
                for p in &libraries {
                    let items = p.manifest.library.iter().flat_map(|l| l.items.iter());
                    for i in items.filter(|i| super::shelf::found(&search, &[&i.label, &i.group, &i.about])) {
                        any = true;
                        row(ui, cad, p, i);
                    }
                }
                if !any {
                    ui.label(egui::RichText::new("   Nothing found").weak());
                }
                return;
            }
            // (Folded at first where there are folders, which are to be seen.)
            place(ui, crate::hardware::HERE, !folders || !super::shelf::any(), |ui, r| crate::icons::paint(ui.painter(), r, crate::icons::Icon::Thread, true), "Hardware", |ui| crate::hardware::section(ui, cad)).on_hover_text("Standard screws, nuts, washers, pins and bearings.");
            if folders {
                super::shelf::places(ui, cad);
            }
            for p in &libraries {
                if let (Some(l), Some(name)) = (&p.manifest.library, title(p)) {
                    let icon = if l.icon.is_empty() { &p.manifest.icon } else { &l.icon };
                    let resp = place(ui, &p.manifest.name, false, |ui, r| { super::draw_icon(ui, &p.dir, icon, r); }, &name, |ui| groups(ui, cad, p, l));
                    if !l.about.is_empty() {
                        resp.on_hover_text(&l.about);
                    }
                }
            }
        });
    });
    COMING.with(|c| {
        if c.get() > 0 {
            c.set(c.get() - 1);
            root.ctx().request_repaint();
        }
    });
    if shut {
        close();
        cad.hw.drag = None;
    }
}

/// What a plugin brings, by its groups.
fn groups(ui: &mut egui::Ui, cad: &mut Cad, p: &Plugin, l: &Library) {
    let mut groups: Vec<&str> = vec![];
    for i in &l.items {
        if !groups.contains(&i.group.as_str()) {
            groups.push(&i.group);
        }
    }
    for (n, g) in groups.iter().enumerate() {
        let items: Vec<&Item> = l.items.iter().filter(|i| i.group == *g).collect();
        if g.is_empty() {
            items.iter().for_each(|i| row(ui, cad, p, i));
            continue;
        }
        let id = ui.make_persistent_id(("plugin_library", &p.manifest.name, *g));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, n == 0)
            .show_header(ui, |ui| ui.label(egui::RichText::new(*g).strong()))
            .body(|ui| items.iter().for_each(|i| row(ui, cad, p, i)));
    }
}

fn row(ui: &mut egui::Ui, cad: &mut Cad, p: &Plugin, i: &Item) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click_and_drag());
    let held = HAND.with(|h| h.borrow().as_ref().is_some_and(|h| h.item.id == i.id && h.plugin.manifest.name == p.manifest.name));
    if held || resp.hovered() {
        ui.painter().rect_filled(r, 2.0, if held { Color32::from_rgb(214, 230, 248) } else { Color32::from_rgb(232, 241, 251) });
    }
    super::draw_icon(ui, &p.dir, icon(p, i), Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(26.0, 26.0)));
    let up = if i.about.is_empty() { 0.0 } else { 7.0 };
    let text = ui.painter_at(r);
    text.text(pos2(r.left() + 40.0, r.center().y - up), Align2::LEFT_CENTER, &i.label, FontId::proportional(12.5), Color32::from_rgb(30, 34, 42));
    if !i.about.is_empty() {
        text.text(pos2(r.left() + 40.0, r.center().y + 8.0), Align2::LEFT_CENTER, &i.about, FontId::proportional(10.5), Color32::from_rgb(110, 116, 128));
    }
    let (dragged, clicked) = (resp.drag_started(), resp.clicked());
    if !dragged && !clicked {
        return;
    }
    if engaged(cad) {
        cad.set_status("Finish the command first.");
        return;
    }
    let command = p.manifest.commands.iter().find(|c| c.id == i.command);
    let fits = command.map_or(cad.in_assembly(), |c| c.fits(cad));
    if !fits {
        cad.set_status(format!("{}: open {} in front first.", i.label, command.map_or("an assembly", |c| c.edits.what())));
        return;
    }
    // One whose place is not asked for with a point needs none.
    let placed = command.is_none_or(|c| c.inputs.iter().any(|i| i.kind == "points"));
    if clicked && command.is_some() || !placed {
        super::ask(&p.manifest.name, &i.command, i.inputs.clone());
        return;
    }
    cad.points = Some(Box::new(points::Picking::new(OWNER, vec![], false, Some(1))));
    HAND.with(|h| *h.borrow_mut() = Some(Hand { plugin: p.clone(), item: i.clone(), dragged }));
}

/// Is another command open, that what is taken from a library waits for?
fn engaged(cad: &Cad) -> bool {
    super::feature::open() || super::busy() || cad.pm.is_some() || cad.sketch.is_some() || cad.asm.as_ref().is_some_and(|a| cad.in_assembly() && a.busy())
}

/// A file of the Design Library, to be put down as a plugin's part is.
pub(super) fn take_file(cad: &mut Cad, path: &std::path::Path, name: &str, dragged: bool) {
    if engaged(cad) {
        cad.set_status("Finish the command first.");
        return;
    }
    let plugin = Plugin { dir: std::path::PathBuf::new(), manifest: super::Manifest { name: super::shelf::OWN.into(), ..Default::default() } };
    let item = Item { id: path.to_string_lossy().into_owned(), label: name.into(), part: path.to_string_lossy().into_owned(), ..Default::default() };
    cad.points = Some(Box::new(points::Picking::new(OWNER, vec![], false, Some(1))));
    HAND.with(|h| *h.borrow_mut() = Some(Hand { plugin, item, dragged }));
}

/// Is this file the one being put down?
pub(super) fn holds(path: &std::path::Path) -> bool {
    HAND.with(|h| h.borrow().as_ref().is_some_and(|h| h.plugin.manifest.name == super::shelf::OWN && std::path::Path::new(&h.item.part) == path))
}

/// How the part in this text stands on a spot: where, and turned how.
pub(super) fn stand(text: &str, s: &points::Spot, up: DVec3) -> (DVec3, DQuat, bool) {
    let port = mendy_document::Document::from_json(text).ok().and_then(|d| d.ports.first().map(|p| (p.at, p.direction)));
    let (at, q) = super::shelf::turned(port, s, up);
    (at, q, port.is_some())
}

/// An item let go at a place in the window.
#[cfg(test)]
pub fn drop_for_tests(p: &Plugin, i: &Item, s: points::Spot) {
    DROP.with(|d| *d.borrow_mut() = Some((p.clone(), i.clone(), s)));
}

/// Follows what is dragged, or waits for the click, and takes it in.
pub fn drag_drop(ctx: &egui::Context, cad: &mut Cad, vi: &crate::view::ViewInfo) {
    let Some((p, i, dragged)) = HAND.with(|h| h.borrow().as_ref().map(|h| (h.plugin.clone(), h.item.clone(), h.dragged))) else { return };
    let end = |cad: &mut Cad| {
        HAND.with(|h| *h.borrow_mut() = None);
        cad.points = None;
        crate::platform::wake();
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || super::feature::open() || cad.home || cad.in_drawing {
        end(cad);
        return;
    }
    let at = ctx.pointer_latest_pos();
    let hot = cad.points.as_ref().and_then(|k| k.hot.clone());
    let into = hot.and_then(|s| onto(cad, &p, &i, &s));
    let inside = at.is_some_and(|p| vi.viewport.contains(Vec2::new(p.x, p.y)) && (dragged || vi.over_viewport));
    if let Some(at) = at {
        egui::Area::new("plugin_drag".into()).fixed_pos(at + vec2(14.0, 14.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    if p.manifest.name == super::shelf::OWN {
                        super::shelf::draw_path(ui, &i.part, r);
                    } else {
                        super::draw_icon(ui, &p.dir, icon(&p, &i), r);
                    }
                    ui.label(&i.label);
                    if let Some(o) = into.as_ref().filter(|_| inside) {
                        ui.label(egui::RichText::new(format!("> {}", o.name)).strong());
                    }
                });
            });
        });
    }
    let mut spot = None;
    if let Some(k) = &mut cad.points {
        k.alive();
        k.sleeve = into.as_ref().filter(|_| inside).map(|o| (o.at, o.along, o.radius));
        spot = k.spots.first().cloned();
    } else {
        end(cad);
        return;
    }
    if dragged {
        // The button is held over the pane at first: the window is not told.
        if inside && let Some(at) = at {
            points::input(cad, vi, Vec2::new(at.x, at.y), false, false);
        }
        if ctx.input(|i| i.pointer.primary_down()) {
            ctx.request_repaint();
            return;
        }
        spot = cad.points.as_ref().and_then(|k| k.hot.clone()).filter(|_| inside);
        if spot.is_none() {
            end(cad);
            return;
        }
    }
    if let Some(s) = spot {
        DROP.with(|d| *d.borrow_mut() = Some((p, i, s)));
        end(cad);
    }
}

/// What was dropped goes in.
pub(super) fn system(cad: &mut Cad, kernel: &mut KernelRes) {
    if cad.lent || cad.loading.is_some() || cad.needs_rebuild {
        return;
    }
    super::shelf::system(cad, &mut kernel.0);
    let Some((p, i, s)) = DROP.with(|d| d.borrow_mut().take()) else { return };
    if p.manifest.name == super::shelf::OWN {
        return super::shelf::dropped(cad, &mut kernel.0, std::path::Path::new(&i.part), s);
    }
    if let (Some(o), Some(t)) = (onto(cad, &p, &i, &s), &i.into) {
        if super::grants::ensure(&p, super::grants::Then::Edit { id: o.feature }) {
            super::feature::ask_more(o.feature, &t.input, point(&i, &o));
        }
        return;
    }
    let then = super::grants::Then::Command { plugin: p.manifest.name.clone(), command: i.command.clone() };
    if !super::grants::ensure(&p, then) {
        return;
    }
    if let Some(c) = p.manifest.commands.iter().find(|c| c.id == i.command) {
        let mut v = i.inputs.clone();
        if let Some(q) = c.inputs.iter().find(|q| q.kind == "points") {
            v.insert(q.id.clone(), json!([s.value(cad)]));
        }
        super::ask(&p.manifest.name, &c.id, v);
        return;
    }
    if let Err(e) = put(cad, &mut kernel.0, &p, &i, &s) {
        cad.set_status(format!("{}: {}", i.label, e.lines().next().unwrap_or_default()));
    }
}

/// A part file placed: its first port, or its origin with Z out of it, at a
/// spot. The component made.
pub fn put(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, p: &Plugin, i: &Item, s: &points::Spot) -> Result<String, String> {
    let file = p.dir.join(&i.part);
    let (at, q, _) = stand(&std::fs::read_to_string(&file).unwrap_or_default(), s, DVec3::Z);
    let args = json!({"path": i.part, "position": points::xyz(at), "x_axis": points::xyz(q * DVec3::X), "z_axis": points::xyz(q * DVec3::Z)});
    let by = edit::By::new(&p.manifest.name, &p.dir, super::Edits { part: false, assembly: true });
    edit::apply(cad, kernel, &by, &json!({"steps": [{"tool": "insert_component", "args": args}]}), false)?;
    let a = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
    Ok(a.comps.last().map(|c| a.comp_name(c.id)).unwrap_or_default())
}

/// The items of every plugin, for the AI.
pub fn list(cad: &Cad) -> Value {
    let one = |p: &Plugin, i: &Item| {
        let command = p.manifest.commands.iter().find(|c| c.id == i.command);
        json!({"plugin": p.manifest.name, "item": i.id, "label": i.label, "group": i.group, "about": i.about, "fits": command.map_or(cad.in_assembly(), |c| c.fits(cad)), "command": command.map(|c| super::tools::name(p, c)), "inputs": i.inputs})
    };
    super::with_found(|f| f.plugins.iter().filter(|p| super::grants::ai(p)).filter_map(|p| Some((p, p.manifest.library.as_ref()?))).flat_map(|(p, l)| l.items.iter().map(|i| one(p, i)).collect::<Vec<_>>()).collect::<Vec<_>>()).into()
}

/// An item by its plugin (if several have it) and id or label.
pub fn find(plugin: Option<&str>, item: &str) -> Result<(Plugin, Item), String> {
    super::with_found(|f| {
        let all = f.plugins.iter().filter(|p| super::grants::ai(p) && plugin.is_none_or(|n| p.manifest.name.eq_ignore_ascii_case(n)));
        let mut hits = all.flat_map(|p| p.manifest.library.iter().flat_map(|l| &l.items).filter(|i| i.id.eq_ignore_ascii_case(item) || i.label.eq_ignore_ascii_case(item)).map(|i| (p.clone(), i.clone())).collect::<Vec<_>>());
        let first = hits.next().ok_or_else(|| format!("No plugin has a library item {item}. See library_items without an item."))?;
        if hits.next().is_some() { Err(format!("Several plugins have an item {item}: say which plugin.")) } else { Ok(first) }
    })
}
