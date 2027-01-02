//! The MotionManager: tabs, timeline, and the PropertyManager of motors.

use bevy_egui::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use mendy_document::motion::*;

use super::motion::{create, edit, explode_keys, goto, open, play, put_key, rotate_view, start, stop, study_mut};
use super::video::{self, Format, Wish};
use super::*;
use crate::icons::{Icon, icon_button, paint};
use crate::ui::{Removed, group_opt, num_field, sel_list};

const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const RED: Color32 = Color32::from_rgb(190, 0, 0);
const ROW: f32 = 20.0;
const TREE: f32 = 250.0;

#[derive(Clone, Debug)]
pub struct MotorDraft {
    pub editing: Option<u32>,
    pub m: Motor,
    /// Clicks choose the component it moves relative to.
    relative_focus: bool,
    sel: Option<Sel>,
    table: String,
}

/// A question about one value.
#[derive(Clone, Debug)]
struct Ask {
    key: Option<u32>,
    on: Target,
    t: f64,
    value: Value,
    ease: Ease,
}

#[derive(Clone, Debug)]
struct Wizard {
    what: usize,
    axis: usize,
    turns: f64,
    back: bool,
    distance: f64,
    start: f64,
    duration: f64,
}

pub struct MotionUi {
    pub autokey: bool,
    pub key: Option<u32>,
    pub motor: Option<u32>,
    zoom: f32,
    scroll: egui::Vec2,
    open: HashSet<u32>,
    drag: Option<Grab>,
    ask: Option<Ask>,
    wizard: Option<Wizard>,
    save: Option<Wish>,
    props: Option<(f64, f64)>,
    rename: Option<(u32, String)>,
    physics: Option<Physics>,
    pub plots: Option<super::forces::Plots>,
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Bar,
    End,
    Key(u32),
}

impl MotionUi {
    /// No windows over the picture.
    pub fn close(&mut self) {
        (self.ask, self.wizard, self.save, self.props, self.rename, self.physics) = (None, None, None, None, None, None);
    }
}

impl Default for MotionUi {
    fn default() -> Self {
        MotionUi { autokey: false, key: None, motor: None, zoom: 1.0, scroll: egui::Vec2::ZERO, open: HashSet::new(), drag: None, ask: None, wizard: None, save: None, props: None, rename: None, physics: None, plots: None }
    }
}

// ---- tabs ----

/// Model and the motion studies, below the view.
pub fn tabs(root: &mut egui::Ui, cad: &mut Cad) {
    let Some(asm) = &cad.asm else { return };
    let studies: Vec<(u32, String)> = asm.a.studies.iter().map(|s| (s.id, s.name.clone())).collect();
    let now = asm.motion.study;
    let blocked = asm.locked() || super::layout::active(cad);
    let mut todo: Option<Tab> = None;
    egui::Panel::bottom("motion_tabs").frame(egui::Frame::new().fill(Color32::from_rgb(232, 234, 238)).inner_margin(egui::Margin::symmetric(6, 2))).show(root, |ui| {
        ui.add_enabled_ui(!blocked, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let tab = |ui: &mut egui::Ui, on: bool, name: &str| {
                    let text = egui::RichText::new(name).size(12.5).color(if on { ACCENT } else { Color32::from_rgb(60, 60, 60) });
                    ui.add(egui::Button::new(text).fill(if on { Color32::WHITE } else { Color32::from_rgb(232, 234, 238) }).stroke(if on { Stroke::new(1.0, LINE) } else { Stroke::NONE }).corner_radius(0).min_size(vec2(60.0, 21.0)))
                };
                if tab(ui, now.is_none(), "Model").clicked() {
                    todo = Some(Tab::Open(None));
                }
                for (id, name) in &studies {
                    let r = tab(ui, now == Some(*id), name);
                    if r.clicked() {
                        todo = Some(Tab::Open(Some(*id)));
                    }
                    if r.double_clicked() {
                        todo = Some(Tab::Rename(*id, name.clone()));
                    }
                    r.context_menu(|ui| {
                        for (text, t) in [("Rename...", Tab::Rename(*id, name.clone())), ("Duplicate", Tab::Duplicate(*id)), ("Delete", Tab::Delete(*id)), ("Create New Motion Study", Tab::New)] {
                            if crate::icons::menu_item(ui, text).clicked() {
                                todo = Some(t);
                                ui.close();
                            }
                        }
                    });
                }
                if studies.is_empty() && tab(ui, false, "Motion Study 1").clicked() {
                    todo = Some(Tab::New);
                }
                if !studies.is_empty() && ui.small_button("+").on_hover_text("Create New Motion Study").clicked() {
                    todo = Some(Tab::New);
                }
            });
        });
    });
    match todo {
        Some(Tab::Open(s)) if s != now => open(cad, s),
        Some(Tab::New) => {
            create(cad);
        }
        Some(Tab::Rename(id, name)) => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.rename = Some((id, name));
            }
        }
        Some(Tab::Duplicate(id)) => {
            let mut made = None;
            with(cad, |asm, cad| {
                asm.cancel();
                let Some(mut s) = asm.a.studies.iter().find(|s| s.id == id).cloned() else { return };
                asm.checkpoint();
                s.id = asm.a.new_id();
                s.name = asm.a.new_name("Motion Study ");
                let ids = s.motors.iter_mut().map(|m| &mut m.id).chain(s.springs.iter_mut().map(|m| &mut m.id)).chain(s.forces.iter_mut().map(|m| &mut m.id));
                ids.for_each(|i| *i = asm.a.new_id());
                for k in &mut s.keys {
                    k.id = asm.a.new_id();
                }
                made = Some(s.id);
                asm.a.studies.push(s);
                cad.dirty_file = true;
            });
            open(cad, made);
        }
        Some(Tab::Delete(id)) => {
            if now == Some(id) {
                open(cad, None);
            }
            with(cad, |asm, cad| {
                asm.checkpoint();
                asm.a.studies.retain(|s| s.id != id);
                cad.dirty_file = true;
            });
        }
        _ => {}
    }
}

#[derive(Clone)]
enum Tab {
    Open(Option<u32>),
    New,
    Rename(u32, String),
    Duplicate(u32),
    Delete(u32),
}

// ---- motors ----

pub(super) fn start_motor(cad: &mut Cad, editing: Option<u32>) {
    with(cad, |asm, cad| {
        asm.cancel();
        stop(asm);
        let old = asm.study().and_then(|s| s.motors.iter().find(|m| Some(m.id) == editing).cloned());
        let editing = old.as_ref().map(|m| m.id);
        let fresh = old.is_none();
        let m = old.unwrap_or_else(|| Motor { id: 0, name: String::new(), rotary: true, on: MateRef { comp: None, geo: Geo::Origin }, relative: None, reverse: false, profile: Profile::fresh(0, true), start: 0.0, end: None, suppressed: false });
        let table = text_of(&m.profile);
        let picked = std::mem::take(&mut cad.selection);
        asm.motion.t = 0.0;
        asm.motion.shown = None;
        asm.motion.looks.clear();
        asm.motion.explode = 0.0;
        asm.motion.ui.ask = None;
        asm.pm = Some(Pm { draft: Draft::Motor(MotorDraft { editing, m, relative_focus: false, sel: None, table }), saved: asm.a.clone(), made: None });
        if let Some(s) = picked.into_iter().find(|s| matches!(s, Sel::Face(_) | Sel::Edge(_))).filter(|_| fresh) {
            pm_pick(asm, cad, s, None);
        }
        cad.set_status("Select a face or an edge of the component to move.");
        cad.needs_rebuild = true;
    });
}

/// Put the motor of the open command into the study.
pub(super) fn make_motor(asm: &mut Asm, d: &mut MotorDraft) -> Option<u32> {
    d.m.on.comp?;
    let mut m = d.m.clone();
    match d.editing {
        Some(id) => {
            let old = study_mut(asm)?.motors.iter_mut().find(|x| x.id == id)?;
            m.id = id;
            *old = m;
            Some(id)
        }
        None => {
            m.id = asm.a.new_id();
            m.name = asm.a.new_name(if m.rotary { "RotaryMotor" } else { "LinearMotor" });
            let id = m.id;
            study_mut(asm)?.motors.push(m);
            Some(id)
        }
    }
}

pub(super) fn pick_motor(asm: &Asm, cad: &mut Cad, d: &mut MotorDraft, s: Sel) {
    if d.relative_focus {
        match asm.comp_of(&s) {
            Some(c) if Some(c) != d.m.on.comp => d.m.relative = Some(c),
            _ => cad.set_status("Select another component."),
        }
    } else {
        match asm.reference(&s, None).filter(|r| r.comp.is_some() && asm.geom(r).and_then(|g| axis_of(&g)).is_some()) {
            None => cad.set_status("Select a flat or round face, or a straight or round edge, of the component to move."),
            Some(r) => {
                let c = r.comp.and_then(|c| asm.a.comp(c));
                if c.is_some_and(|c| c.made_by.is_some() || c.fixed && !c.flexible) {
                    cad.set_status("This component is fixed, or made by a pattern: it cannot move.");
                } else {
                    d.m.on = r;
                    d.m.relative = d.m.relative.filter(|c| Some(*c) != r.comp);
                    d.sel = Some(s);
                    cad.set_status("");
                }
            }
        }
    }
    cad.selection = d.sel.into_iter().chain(d.m.relative.map(Sel::Comp)).collect();
}

fn text_of(p: &Profile) -> String {
    match p {
        Profile::Table { points, .. } => points.iter().map(|(t, v)| format!("{t}, {v}\n")).collect(),
        _ => String::new(),
    }
}

fn points_of(text: &str) -> Vec<(f64, f64)> {
    text.lines()
        .filter_map(|l| {
            let mut v = l.split([',', ';', '\t', ' ']).filter(|x| !x.trim().is_empty()).map(|x| x.trim().parse::<f64>());
            Some((v.next()?.ok()?, v.next()?.ok()?))
        })
        .collect()
}

pub(super) fn motor_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut MotorDraft, cad: &mut Cad) -> bool {
    let before = d.m.clone();
    group_opt(ui, "Motor Type", |ui| {
        for (rotary, text) in [(true, "Rotary Motor"), (false, "Linear Motor (Actuator)")] {
            if ui.radio(d.m.rotary == rotary, text).clicked() && d.m.rotary != rotary {
                d.m.rotary = rotary;
                d.m.profile = Profile::fresh(d.m.profile.kind(), rotary);
                d.table = text_of(&d.m.profile);
            }
        }
    });
    group_opt(ui, "Component/Direction", |ui| {
        let names: Vec<String> = d.m.on.comp.iter().map(|_| asm.ref_name(&d.m.on)).collect();
        let l = sel_list(ui, &names, !d.relative_focus, "Motor location");
        if l.clicked {
            d.relative_focus = false;
        }
        if l.removed.is_some() {
            d.m.on.comp = None;
            d.sel = None;
        }
        ui.checkbox(&mut d.m.reverse, "Reverse direction");
        ui.label("Component to move relative to:");
        let names: Vec<String> = d.m.relative.iter().map(|c| asm.a.comp_name(*c)).collect();
        let l = sel_list(ui, &names, d.relative_focus, "The assembly");
        if l.clicked {
            d.relative_focus = true;
        }
        if matches!(l.removed, Some(Removed::One(_) | Removed::All)) {
            d.m.relative = None;
        }
        if l.removed.is_some() {
            cad.selection = d.sel.into_iter().chain(d.m.relative.map(Sel::Comp)).collect();
        }
    });
    let rotary = d.m.rotary;
    let unit = if rotary { "°" } else { "mm" };
    group_opt(ui, "Motion", |ui| {
        let kind = d.m.profile.kind();
        egui::ComboBox::from_id_salt("motor_profile").selected_text(Profile::NAMES[kind]).show_ui(ui, |ui| {
            for (k, n) in Profile::NAMES.iter().enumerate() {
                if ui.selectable_label(k == kind, *n).clicked() && k != kind {
                    d.m.profile = Profile::fresh(k, rotary);
                    d.table = text_of(&d.m.profile);
                }
            }
        });
        let any = -1e6..=1e6;
        match &mut d.m.profile {
            Profile::Constant { speed } => {
                if rotary {
                    num_field(ui, "Speed", speed, 1.0, any, " RPM");
                } else {
                    num_field(ui, "Speed, per second", speed, 1.0, any, "mm");
                }
            }
            Profile::Distance { amount, start, duration } => {
                num_field(ui, if rotary { "Angle" } else { "Distance" }, amount, 1.0, any, unit);
                num_field(ui, "Start", start, 0.1, 0.0..=3600.0, " s");
                num_field(ui, "Duration", duration, 0.1, 0.01..=3600.0, " s");
            }
            Profile::Oscillating { amplitude, hz, phase } => {
                num_field(ui, "To either side", amplitude, 1.0, any, unit);
                num_field(ui, "Frequency", hz, 0.1, 0.0..=1000.0, " Hz");
                num_field(ui, "Phase", phase, 5.0, -360.0..=360.0, "°");
            }
            Profile::Table { points, smooth } => {
                ui.label(egui::RichText::new(if rotary { "Seconds, degrees: one pair per line" } else { "Seconds, millimeters: one pair per line" }).weak());
                egui::ScrollArea::vertical().id_salt("motor_table").max_height(140.0).show(ui, |ui| {
                    if ui.add(egui::TextEdit::multiline(&mut d.table).desired_rows(6).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace)).changed() {
                        *points = points_of(&d.table);
                    }
                });
                ui.checkbox(smooth, "Smooth");
            }
        }
        graph(ui, &d.m, asm.study().map_or(5.0, |s| s.duration));
    });
    group_opt(ui, "Time", |ui| {
        num_field(ui, "On at", &mut d.m.start, 0.1, 0.0..=3600.0, " s");
        let mut ends = d.m.end.is_some();
        if ui.checkbox(&mut ends, "Switch off").changed() {
            d.m.end = ends.then_some(d.m.start + 1.0);
        }
        if let Some(e) = &mut d.m.end {
            num_field(ui, "Off at", e, 0.1, 0.0..=3600.0, " s");
            *e = e.max(d.m.start + 0.01);
        }
    });
    d.m != before
}

/// How far it goes over time.
fn graph(ui: &mut egui::Ui, m: &Motor, duration: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 90.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect(r, 0.0, Color32::WHITE, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let span = match &m.profile {
        Profile::Distance { start, duration: d, .. } => duration.max(start + d),
        Profile::Table { points, .. } => points.iter().fold(duration, |a, p| a.max(p.0)),
        _ => duration,
    }
    .max(0.01);
    let n = 160;
    let v: Vec<f64> = (0..=n).map(|k| m.profile.at(span * k as f64 / n as f64, m.rotary)).collect();
    let (lo, hi) = v.iter().fold((0.0f64, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
    let size = (hi - lo).max(1e-9);
    let inner = r.shrink2(vec2(6.0, 14.0));
    let at = |k: usize, y: f64| pos2(inner.left() + inner.width() * k as f32 / n as f32, inner.bottom() - inner.height() * ((y - lo) / size) as f32);
    p.line_segment([at(0, 0.0), at(n, 0.0)], Stroke::new(1.0, LINE));
    p.add(egui::Shape::line(v.iter().enumerate().map(|(k, y)| at(k, *y)).collect(), Stroke::new(1.5, ACCENT)));
    let unit = if m.rotary { "°" } else { " mm" };
    let small = FontId::proportional(10.0);
    let gray = Color32::from_rgb(90, 95, 105);
    p.text(r.left_top() + vec2(4.0, 1.0), Align2::LEFT_TOP, format!("{hi:.1}{unit}"), small.clone(), gray);
    p.text(r.left_bottom() + vec2(4.0, -1.0), Align2::LEFT_BOTTOM, format!("{lo:.1}{unit}"), small.clone(), gray);
    p.text(r.right_bottom() + vec2(-4.0, -1.0), Align2::RIGHT_BOTTOM, format!("{span:.1} s"), small, gray);
}

// ---- timeline ----

#[derive(Clone, Copy, PartialEq)]
enum RowOf {
    Top,
    View,
    Explode,
    Motor(u32),
    Spring(u32),
    Force(u32),
    Comp(u32),
    Place(u32),
    Look(u32),
    Mate(u32),
}

impl RowOf {
    fn target(self) -> Option<Target> {
        Some(match self {
            RowOf::View => Target::View,
            RowOf::Explode => Target::Explode,
            RowOf::Place(c) | RowOf::Comp(c) => Target::Place(c),
            RowOf::Look(c) => Target::Look(c),
            RowOf::Mate(m) => Target::Mate(m),
            _ => return None,
        })
    }

    fn shows(self, k: &Key) -> bool {
        match self {
            RowOf::Comp(c) => matches!(k.on, Target::Place(x) | Target::Look(x) if x == c),
            r => r.target() == Some(k.on),
        }
    }
}

/// What the mouse asked for.
enum Todo {
    Goto(f64),
    Select(RowOf),
    Toggle(u32),
    EditMotor(u32),
    SuppressMotor(u32),
    DeleteMotor(u32),
    EditSpring(u32),
    SuppressSpring(u32),
    DeleteSpring(u32),
    EditForce(u32),
    SuppressForce(u32),
    DeleteForce(u32),
    PlaceKey(RowOf, f64),
    Ask(Ask),
    Hide(u32, f64, bool),
    DeleteKey(u32),
    Ease(u32, Ease),
    MoveKey(u32, f64),
    Duration(f64),
    Pick(u32),
}

pub fn motion_panel(root: &mut egui::Ui, cad: &mut Cad) {
    if cad.asm.as_ref().is_none_or(|a| a.study().is_none()) {
        rename_window(root.ctx(), cad);
        return;
    }
    egui::Panel::bottom("motion_panel").resizable(true).default_size(230.0).size_range(120.0..=520.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).inner_margin(egui::Margin::ZERO).stroke(Stroke::new(1.0, LINE))).show(root, |ui| {
        toolbar(ui, cad);
        timeline(ui, cad);
    });
    let ctx = root.ctx().clone();
    ask_window(&ctx, cad);
    wizard_window(&ctx, cad);
    save_window(&ctx, cad);
    props_window(&ctx, cad);
    physics_window(&ctx, cad);
    super::forces::plot_window(&ctx, cad);
    rename_window(&ctx, cad);
}

fn toolbar(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(asm) = &cad.asm else { return };
    let Some(s) = asm.study() else { return };
    let (moving, pm) = (asm.in_motion(), asm.busy());
    let (fresh, autokey, speed, mode, views) = (asm.fresh(), asm.motion.ui.autokey, asm.motion.speed, s.mode, s.views);
    let (t, calc, duration) = (asm.motion.t, asm.motion.calculating(), s.duration);
    let recording = asm.motion.record.as_ref().filter(|_| asm.locked()).map(|r| r.progress());
    let fault = asm.motion.fault().filter(|_| fresh).cloned();
    let can = !pm && recording.is_none();
    let physics = s.physics;
    let plots = asm.motion.ui.plots.is_some();
    egui::Frame::new().fill(Color32::from_rgb(240, 241, 243)).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(26.0);
            let b = |ui: &mut egui::Ui, i: Icon, on: bool, enabled: bool, tip: &str| icon_button(ui, i, 18.0, None, on, enabled, tip).clicked() && enabled;
            // What kind of study it is.
            let mut kind = physics.is_some();
            ui.add_enabled_ui(can && !moving, |ui| {
                egui::ComboBox::from_id_salt("motion_kind").width(118.0).selected_text(if kind { "Motion Analysis" } else { "Animation" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut kind, false, "Animation").on_hover_text("Motors and keys move the components.");
                    ui.selectable_value(&mut kind, true, "Motion Analysis").on_hover_text("The components have weight: gravity, springs and forces move them too, and they stop each other.");
                });
            });
            if kind != physics.is_some() {
                super::forces::set_physics(cad, kind.then(Physics::default));
            }
            if b(ui, Icon::Calculate, calc.is_some(), can, "Calculate: work out the motion.") {
                start(cad, After::Stay);
            }
            if b(ui, Icon::PlayStart, false, can, "Play from Start") {
                play(cad, true);
            }
            if b(ui, Icon::Play, moving && calc.is_none() && recording.is_none(), can, "Play") {
                play(cad, false);
            }
            if b(ui, Icon::Stop, false, moving, "Stop") {
                if recording.is_some() {
                    video::end(cad, None);
                } else {
                    with(cad, |asm, _| stop(asm));
                }
            }
            ui.separator();
            egui::ComboBox::from_id_salt("motion_speed").width(58.0).selected_text(format!("{speed}x")).show_ui(ui, |ui| {
                for k in [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0] {
                    if ui.selectable_label(speed == k, format!("{k}x")).clicked() {
                        if let Some(a) = &mut cad.asm {
                            a.motion.speed = k;
                        }
                    }
                }
            });
            let names = [(Mode::Once, "Normal"), (Mode::Loop, "Loop"), (Mode::Reciprocate, "Reciprocate")];
            let name = names.iter().find(|n| n.0 == mode).map_or("", |n| n.1);
            egui::ComboBox::from_id_salt("motion_mode").width(92.0).selected_text(name).show_ui(ui, |ui| {
                for (m, n) in names {
                    if ui.selectable_label(mode == m, n).clicked() && m != mode {
                        with(cad, |asm, cad| {
                            if let Some(s) = study_mut(asm) {
                                s.mode = m;
                                cad.dirty_file = true;
                            }
                        });
                    }
                }
            });
            ui.separator();
            let idle = can && !moving;
            if b(ui, Icon::Film, false, idle, "Save Animation") {
                let end = cad.asm.as_ref().map_or(5.0, |a| a.reach());
                let format = if video::encoder().is_some() { Format::Mp4 } else { Format::Gif };
                if let Some(a) = &mut cad.asm {
                    a.motion.ui.save = Some(Wish { format, fps: 30.0, from: 0.0, to: end, scale: 1.0, path: Default::default() });
                }
            }
            if b(ui, Icon::Wizard, false, idle, "Animation Wizard: turn the view around, explode or collapse.") {
                if let Some(a) = &mut cad.asm {
                    a.motion.ui.wizard = Some(Wizard { what: 0, axis: 1, turns: 1.0, back: false, distance: 0.5, start: 0.0, duration: 5.0 });
                }
            }
            if b(ui, Icon::AutoKey, autokey, idle, "Autokey: dragging a component places a key at the time bar.") {
                if let Some(a) = &mut cad.asm {
                    a.motion.ui.autokey = !autokey;
                }
            }
            if b(ui, Icon::PlaceKey, false, idle, "Place Key: for the selected components, at the time bar; or for the view, if nothing is selected.") {
                let Some(comps) = cad.asm.as_ref().map(|a| selected(a, cad)) else { return };
                let on: Vec<Target> = if comps.is_empty() { vec![Target::View] } else { comps.into_iter().map(Target::Place).collect() };
                for on in on {
                    if let Some(v) = cad.asm.as_ref().and_then(|a| a.value_at(on, t)) {
                        put_key(cad, on, t, v);
                    }
                }
            }
            if b(ui, Icon::Motor, pm, idle, "Motor: turns or moves a component.") {
                start_motor(cad, None);
            }
            if b(ui, Icon::Spring, false, idle, "Spring: a coil between two components, shorter and longer as they move.") {
                super::spring::start(cad, None);
            }
            if let Some(p) = physics {
                if b(ui, Icon::Force, false, idle, "Force: pushes a component, or turns it by a torque.") {
                    super::forces::start(cad, None);
                }
                if b(ui, Icon::Gravity, false, idle, "Gravity and Contact: which way is down, and how components stop each other.") {
                    if let Some(a) = &mut cad.asm {
                        a.motion.ui.physics = Some(p);
                    }
                }
            }
            if b(ui, Icon::Perf, plots, can, "Results and Plots: forces, torques, power and speeds over time.") {
                if let Some(a) = &mut cad.asm {
                    a.motion.ui.plots = if plots { None } else { Some(Default::default()) };
                }
            }
            if b(ui, Icon::Options, false, idle, "Motion Study Properties") {
                if let Some(a) = &mut cad.asm {
                    let p = a.study().map(|s| (s.duration, s.fps));
                    a.motion.ui.props = p;
                }
            }
            let mut v = views;
            if ui.checkbox(&mut v, "View keys").on_hover_text("Playing turns the view as its keys ask.").changed() {
                with(cad, |asm, cad| {
                    if let Some(s) = study_mut(asm) {
                        s.views = v;
                        cad.dirty_file = true;
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let zoom = |cad: &mut Cad, k: f32| {
                    if let Some(a) = &mut cad.asm {
                        let z = &mut a.motion.ui;
                        z.zoom = if k == 0.0 { 1.0 } else { (z.zoom * k).clamp(0.2, 50.0) };
                        if z.zoom <= 1.0 {
                            z.scroll.x = 0.0;
                        }
                    }
                };
                if ui.small_button("+").on_hover_text("Zoom in on the timeline").clicked() {
                    zoom(cad, 1.4);
                }
                if ui.small_button("Fit").clicked() {
                    zoom(cad, 0.0);
                }
                if ui.small_button("-").on_hover_text("Zoom out").clicked() {
                    zoom(cad, 1.0 / 1.4);
                }
                ui.separator();
                let (text, color) = match (recording, calc, &fault) {
                    (Some((k, n)), ..) => (format!("Saving {k} of {n}"), ACCENT),
                    (_, Some(c), _) => (format!("Calculating {:.0} %", 100.0 * c / duration.max(1e-9)), ACCENT),
                    (.., Some(f)) => (format!("Stops at {:.2} s", f.0), RED),
                    _ if !fresh => ("Not calculated".into(), Color32::from_rgb(150, 100, 0)),
                    _ => (String::new(), RED),
                };
                let r = ui.label(egui::RichText::new(text).size(12.0).color(color));
                if let Some((_, e)) = &fault {
                    r.on_hover_text(e.as_str());
                }
                ui.label(egui::RichText::new(format!("{t:.2} / {duration:.2} s")).size(12.0));
            });
        });
    });
}

fn timeline(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut asm) = cad.asm.take() else { return };
    let Some(s) = asm.study().cloned() else {
        cad.asm = Some(asm);
        return;
    };
    let locked = asm.in_motion() || asm.busy();
    let mut todo: Option<Todo> = None;
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let head = Rect::from_min_max(area.min, pos2(area.right(), area.top() + ROW));
    let left = Rect::from_min_max(pos2(area.left(), head.bottom()), pos2(area.left() + TREE, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right(), head.bottom()), area.max);
    let ruler = Rect::from_min_max(pos2(left.right(), area.top()), pos2(area.right(), head.bottom()));

    let mut rows: Vec<RowOf> = vec![RowOf::Top, RowOf::View, RowOf::Explode];
    rows.extend(s.motors.iter().map(|m| RowOf::Motor(m.id)));
    rows.extend(s.springs.iter().map(|m| RowOf::Spring(m.id)));
    rows.extend(s.forces.iter().filter(|_| s.physics.is_some()).map(|m| RowOf::Force(m.id)));
    for c in asm.a.comps.iter().filter(|c| !c.suppressed) {
        rows.push(RowOf::Comp(c.id));
        if asm.motion.ui.open.contains(&c.id) {
            rows.extend([RowOf::Place(c.id), RowOf::Look(c.id)]);
        }
    }
    rows.extend(asm.a.mates.iter().filter(|m| !m.suppressed && m.kind.has_value() && m.limit.is_none()).map(|m| RowOf::Mate(m.id)));

    // Scrolling.
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && ui.ui_contains_pointer());
    let m = &mut asm.motion.ui;
    let pps = ((right.width() - 40.0).max(50.0) as f64 / s.duration.max(0.01)) as f32 * m.zoom;
    if hover.is_some() {
        let (d, ctrl) = ui.input(|i| (i.smooth_scroll_delta(), i.modifiers.command));
        if ctrl {
            m.zoom = (m.zoom * (1.0 + d.y * 0.003)).clamp(0.2, 50.0);
        } else {
            m.scroll -= d;
        }
    }
    let tall = rows.len() as f32 * ROW + 8.0;
    m.scroll.x = m.scroll.x.clamp(0.0, (s.duration as f32 * pps + 40.0 - right.width()).max(0.0));
    m.scroll.y = m.scroll.y.clamp(0.0, (tall - right.height()).max(0.0));
    let scroll = m.scroll;
    let x_of = |t: f64| right.left() + 12.0 + t as f32 * pps - scroll.x;
    let t_of = |x: f32| ((x - right.left() - 12.0 + scroll.x) / pps) as f64;
    let snap = |t: f64| ((t * s.fps).round() / s.fps).max(0.0);

    // Ruler.
    let p = ui.painter().with_clip_rect(head);
    p.rect_filled(head, 0.0, Color32::from_rgb(232, 236, 242));
    let step = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 60.0, 300.0].into_iter().find(|s| *s as f32 * pps >= 50.0).unwrap_or(600.0);
    let p = ui.painter().with_clip_rect(ruler);
    let first = (t_of(ruler.left()) / step).floor().max(0.0) as i64;
    let last = (t_of(ruler.right()) / step).ceil() as i64;
    for k in first..=last.min(first + 400) {
        let t = k as f64 * step;
        let x = x_of(t);
        p.line_segment([pos2(x, ruler.bottom() - 7.0), pos2(x, ruler.bottom())], Stroke::new(1.0, Color32::from_rgb(120, 126, 138)));
        p.text(pos2(x + 3.0, ruler.top() + 1.0), Align2::LEFT_TOP, if step < 1.0 { format!("{t:.2}").trim_end_matches('0').trim_end_matches('.').to_string() + " s" } else { format!("{t:.0} s") }, FontId::proportional(10.5), Color32::from_rgb(70, 76, 88));
        for j in 1..5 {
            let x = x_of(t + step * j as f64 / 5.0);
            p.line_segment([pos2(x, ruler.bottom() - 3.0), pos2(x, ruler.bottom())], Stroke::new(1.0, Color32::from_rgb(160, 166, 178)));
        }
    }

    // The background belongs to the time bar.
    let back = ui.interact(ruler.union(right), ui.id().with("tl_back"), Sense::click_and_drag());
    let pl = ui.painter().with_clip_rect(left);
    let pr = ui.painter().with_clip_rect(right);
    let grid = Color32::from_rgb(236, 239, 244);
    let y_of = |i: usize| right.top() + i as f32 * ROW - scroll.y;
    let ink = Color32::from_rgb(25, 28, 34);
    let selected = selected(&asm, cad);
    let mut pressed_key = None;
    for (i, row) in rows.iter().enumerate() {
        let y = y_of(i);
        if y + ROW < right.top() || y > right.bottom() {
            continue;
        }
        let mid = y + ROW / 2.0;
        pr.line_segment([pos2(right.left(), y + ROW), pos2(right.right(), y + ROW)], Stroke::new(1.0, grid));
        let (icon, name, indent) = match row {
            RowOf::Top => (Icon::Assembly, asm.a.name.clone(), 4.0),
            RowOf::View => (Icon::ViewCube, "Orientation and Camera Views".into(), 18.0),
            RowOf::Explode => (Icon::Explode, "Exploded View".into(), 18.0),
            RowOf::Motor(id) => (Icon::Motor, s.motors.iter().find(|m| m.id == *id).map_or(String::new(), |m| m.name.clone()), 18.0),
            RowOf::Spring(id) => (Icon::Spring, s.springs.iter().find(|m| m.id == *id).map_or(String::new(), |m| m.name.clone()), 18.0),
            RowOf::Force(id) => (Icon::Force, s.forces.iter().find(|m| m.id == *id).map_or(String::new(), |m| m.name.clone()), 18.0),
            RowOf::Comp(c) => (Icon::Part, asm.a.comp_name(*c), 30.0),
            RowOf::Place(_) => (Icon::Move, "Move".into(), 48.0),
            RowOf::Look(_) => (Icon::Appearance, "Appearance".into(), 48.0),
            RowOf::Mate(m) => (Icon::Relations, asm.a.mates.iter().find(|x| x.id == *m).map_or(String::new(), |x| x.name.clone()), 18.0),
        };
        let rl = Rect::from_min_size(pos2(left.left(), y), vec2(TREE, ROW));
        let seen = rl.intersect(left);
        let r = ui.interact(seen, ui.id().with(("tl_row", i)), Sense::click());
        let on = match row {
            RowOf::Motor(id) | RowOf::Force(id) => asm.motion.ui.motor == Some(*id),
            RowOf::Comp(c) | RowOf::Place(c) | RowOf::Look(c) => selected.contains(c),
            _ => false,
        };
        if on || r.hovered() {
            pl.rect_filled(rl, 0.0, if on { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(232, 241, 251) });
        }
        let off = matches!(row, RowOf::Motor(id) if s.motors.iter().any(|m| m.id == *id && m.suppressed)) || matches!(row, RowOf::Spring(id) if s.springs.iter().any(|m| m.id == *id && m.suppressed)) || matches!(row, RowOf::Force(id) if s.forces.iter().any(|m| m.id == *id && m.suppressed));
        paint(&pl, Rect::from_center_size(pos2(rl.left() + indent + 10.0, mid), vec2(16.0, 16.0)), icon, !off);
        pl.text(pos2(rl.left() + indent + 22.0, mid), Align2::LEFT_CENTER, &name, FontId::proportional(12.5), if off { Color32::GRAY } else { ink });
        if let RowOf::Comp(c) = row {
            crate::ui::triangle(&pl, pos2(rl.left() + 22.0, mid), asm.motion.ui.open.contains(c));
        }
        if r.clicked() {
            todo = Some(match row {
                RowOf::Comp(c) if r.interact_pointer_pos().is_some_and(|p| p.x < rl.left() + 32.0) => Todo::Toggle(*c),
                x => Todo::Select(*x),
            });
        }
        if r.double_clicked() && !locked {
            if let RowOf::Motor(id) = row {
                todo = Some(Todo::EditMotor(*id));
            }
            if let RowOf::Spring(id) = row {
                todo = Some(Todo::EditSpring(*id));
            }
            if let RowOf::Force(id) = row {
                todo = Some(Todo::EditForce(*id));
            }
        }
        if !locked {
            r.context_menu(|ui| row_menu(ui, &asm, &s, *row, asm.motion.t, &mut todo));
        }

        // Bars.
        let bar = |a: f64, b: f64, c: Color32| {
            pr.rect_filled(Rect::from_min_max(pos2(x_of(a), mid - 3.0), pos2(x_of(b), mid + 3.0)), 2.0, c);
        };
        if *row == RowOf::Top {
            bar(0.0, s.duration, Color32::from_rgb(60, 60, 66));
        }
        if let RowOf::Motor(id) = row {
            if let Some(m) = s.motors.iter().find(|m| m.id == *id) {
                if m.start < s.duration {
                    bar(m.start, m.end.unwrap_or(s.duration).min(s.duration), if m.suppressed { Color32::LIGHT_GRAY } else { Color32::from_rgb(225, 150, 60) });
                }
            }
        }
        if let Some(m) = s.forces.iter().find(|m| *row == RowOf::Force(m.id)).filter(|m| m.start < s.duration) {
            bar(m.start, m.end.unwrap_or(s.duration).min(s.duration), if m.suppressed { Color32::LIGHT_GRAY } else { Color32::from_rgb(120, 90, 200) });
        }
        let mut keys: Vec<Key> = s.keys.iter().copied().filter(|k| row.shows(k)).collect();
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut from: std::collections::BTreeMap<Target, f64> = Default::default();
        for k in &keys {
            // The first one is reached from the beginning, except by the view.
            let a = from.get(&k.on).copied().or((k.on != Target::View).then_some(0.0));
            if let Some(a) = a.filter(|a| k.t - a > 1e-9) {
                bar(a, k.t, if matches!(k.on, Target::Look(_)) { Color32::from_rgb(222, 120, 170) } else if matches!(k.on, Target::View) { Color32::from_rgb(130, 130, 200) } else { Color32::from_rgb(110, 190, 110) });
            }
            from.insert(k.on, k.t);
        }
        if *row == RowOf::Top {
            let c = pos2(x_of(s.duration), mid);
            let r = ui.interact(Rect::from_center_size(c, vec2(13.0, 16.0)).intersect(right), ui.id().with("tl_end"), Sense::click_and_drag()).on_hover_text("Drag to change the duration");
            diamond(&pr, c, if r.hovered() { ACCENT } else { Color32::BLACK });
            if r.drag_started() && !locked {
                asm.motion.ui.drag = Some(Grab::End);
            }
        }
        for k in &keys {
            let c = pos2(x_of(k.t), mid);
            let r = ui.interact(Rect::from_center_size(c, vec2(12.0, 16.0)).intersect(right), ui.id().with(("tl_key", i, k.id)), Sense::click_and_drag());
            diamond(&pr, c, if asm.motion.ui.key == Some(k.id) { ACCENT } else if r.hovered() { Color32::from_rgb(60, 130, 220) } else { Color32::BLACK });
            if r.clicked() || r.drag_started() {
                pressed_key = Some(k.id);
            }
            if r.drag_started() && !locked {
                asm.motion.ui.drag = Some(Grab::Key(k.id));
            }
            if r.double_clicked() && !locked {
                todo = Some(Todo::Ask(Ask { key: Some(k.id), on: k.on, t: k.t, value: k.value, ease: k.ease }));
            }
            let r = r.on_hover_text(describe(&asm, k));
            if !locked {
                r.context_menu(|ui| {
                    if crate::icons::menu_item(ui, "Edit Key...").clicked() {
                        todo = Some(Todo::Ask(Ask { key: Some(k.id), on: k.on, t: k.t, value: k.value, ease: k.ease }));
                        ui.close();
                    }
                    ui.menu_button("       Interpolation Mode", |ui| {
                        for (e, n) in Ease::ALL {
                            if ui.radio(k.ease == e, n).clicked() {
                                todo = Some(Todo::Ease(k.id, e));
                                ui.close();
                            }
                        }
                    });
                    if crate::icons::menu_item(ui, "Delete").clicked() {
                        todo = Some(Todo::DeleteKey(k.id));
                        ui.close();
                    }
                });
            }
        }
    }
    if let Some(k) = pressed_key {
        todo.get_or_insert(Todo::Pick(k));
    }
    ui.painter().line_segment([pos2(left.right(), area.top()), pos2(left.right(), area.bottom())], Stroke::new(1.0, LINE));

    // Beyond what could be calculated.
    if let Some(f) = asm.motion.fault().filter(|_| asm.fresh()) {
        pr.rect_filled(Rect::from_min_max(pos2(x_of(f.0), right.top()), pos2(x_of(s.duration), right.bottom())), 0.0, Color32::from_rgba_unmultiplied(220, 60, 60, 28));
    }
    // The time bar.
    let x = x_of(asm.motion.t);
    let clip = ui.painter().with_clip_rect(ruler.union(right));
    let color = if asm.fresh() || asm.motion.calculating().is_some() { Color32::from_rgb(60, 60, 66) } else { Color32::from_rgb(200, 140, 0) };
    clip.line_segment([pos2(x, ruler.top()), pos2(x, right.bottom())], Stroke::new(1.5, color));
    clip.add(egui::Shape::convex_polygon(vec![pos2(x - 5.0, ruler.top()), pos2(x + 5.0, ruler.top()), pos2(x, ruler.top() + 8.0)], color, Stroke::NONE));

    let pointer = back.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()));
    if !asm.motion.ui.drag.is_some() && back.drag_started() && !locked {
        asm.motion.ui.drag = Some(Grab::Bar);
    }
    if back.clicked() && !locked {
        asm.motion.ui.key = None;
        if let Some(p) = pointer {
            todo.get_or_insert(Todo::Goto(snap(t_of(p.x)).min(s.duration)));
        }
    }
    if !locked {
        let at = ui.input(|i| i.pointer.hover_pos());
        back.context_menu(|ui| {
            let i = ui.ctx().data_mut(|d| {
                let id = egui::Id::new("tl_menu_row");
                let fresh = at.filter(|p| right.contains(*p) && !d.get_temp::<(bool, usize)>(id).is_some_and(|x| x.0));
                if let Some(p) = fresh {
                    d.insert_temp(id, (true, ((p.y - right.top() + scroll.y) / ROW) as usize));
                }
                d.get_temp::<(bool, usize)>(id).map_or(0, |x| x.1)
            });
            match rows.get(i) {
                Some(r) => row_menu(ui, &asm, &s, *r, asm.motion.t, &mut todo),
                None => {
                    ui.label("No row here");
                }
            }
        });
        if !back.context_menu_opened() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("tl_menu_row"), (false, 0usize)));
        }
    }
    if let Some(g) = asm.motion.ui.drag {
        let down = ui.input(|i| i.pointer.primary_down());
        if let Some(p) = pointer {
            let t = snap(t_of(p.x));
            match g {
                Grab::Bar => {
                    let t = t.min(s.duration);
                    if (t - asm.motion.t).abs() > 1e-9 {
                        todo = Some(Todo::Goto(t));
                    }
                }
                _ => {
                    clip.line_segment([pos2(x_of(t), ruler.top()), pos2(x_of(t), right.bottom())], Stroke::new(1.0, ACCENT));
                    clip.text(pos2(x_of(t) + 4.0, right.top()), Align2::LEFT_TOP, format!("{t:.2} s"), FontId::proportional(11.0), ACCENT);
                }
            }
            if !down {
                match g {
                    Grab::Key(k) => {
                        if s.keys.iter().any(|x| x.id == k && (x.t - t).abs() > 1e-9) {
                            todo = Some(Todo::MoveKey(k, t));
                        }
                    }
                    Grab::End if (t - s.duration).abs() > 1e-9 => todo = Some(Todo::Duration(t)),
                    _ => {}
                }
            }
        }
        if !down {
            asm.motion.ui.drag = None;
        }
    }
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if let Some(k) = asm.motion.ui.key.filter(|_| !locked && !typing && cad.selection.is_empty()) {
        if ui.input(|i| i.key_pressed(egui::Key::Delete)) {
            todo = Some(Todo::DeleteKey(k));
        }
    }
    cad.asm = Some(asm);
    let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    if let Some(t) = todo {
        act_on(cad, t, additive);
    }
}

fn diamond(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -5.5), c + vec2(5.0, 0.0), c + vec2(0.0, 5.5), c + vec2(-5.0, 0.0)], color, Stroke::new(1.0, Color32::WHITE)));
}

fn describe(asm: &Asm, k: &Key) -> String {
    let what = match (k.on, k.value) {
        (Target::Place(c), Value::Pose(_)) => format!("Position of {}", asm.a.comp_name(c)),
        (Target::Look(c), Value::Look { hidden, .. }) => format!("{} {}", if hidden { "Hides" } else { "Appearance of" }, asm.a.comp_name(c)),
        (Target::Mate(m), Value::Number(v)) => format!("{} = {v:.3}", asm.a.mates.iter().find(|x| x.id == m).map_or("", |x| x.name.as_str())),
        (Target::Explode, Value::Number(v)) => format!("Exploded View, distance {v:.2}"),
        _ => "View".into(),
    };
    let ease = Ease::ALL.iter().find(|e| e.0 == k.ease).map_or("", |e| e.1);
    format!("{what}\n{:.2} s, {ease}", k.t)
}

fn row_menu(ui: &mut egui::Ui, asm: &Asm, s: &Study, row: RowOf, t: f64, todo: &mut Option<Todo>) {
    let mut item = |ui: &mut egui::Ui, text: &str, d: Todo| {
        if crate::icons::menu_item(ui, text).clicked() {
            *todo = Some(d);
            ui.close();
        }
    };
    let ask = |on: Target| asm.value_at(on, t).map(|value| Todo::Ask(Ask { key: None, on, t, value, ease: Ease::Linear }));
    match row {
        RowOf::Motor(id) => {
            let off = s.motors.iter().any(|m| m.id == id && m.suppressed);
            item(ui, "Edit Feature", Todo::EditMotor(id));
            item(ui, if off { "Unsuppress" } else { "Suppress" }, Todo::SuppressMotor(id));
            item(ui, "Delete", Todo::DeleteMotor(id));
        }
        RowOf::Spring(id) => {
            let off = s.springs.iter().any(|m| m.id == id && m.suppressed);
            item(ui, "Edit Feature", Todo::EditSpring(id));
            item(ui, if off { "Unsuppress" } else { "Suppress" }, Todo::SuppressSpring(id));
            item(ui, "Delete", Todo::DeleteSpring(id));
        }
        RowOf::Force(id) => {
            let off = s.forces.iter().any(|m| m.id == id && m.suppressed);
            item(ui, "Edit Feature", Todo::EditForce(id));
            item(ui, if off { "Unsuppress" } else { "Suppress" }, Todo::SuppressForce(id));
            item(ui, "Delete", Todo::DeleteForce(id));
        }
        RowOf::View | RowOf::Place(_) => item(ui, "Place Key", Todo::PlaceKey(row, t)),
        RowOf::Explode => {
            if let Some(a) = ask(Target::Explode) {
                item(ui, "Place Key...", a);
            }
        }
        RowOf::Mate(m) => {
            if let Some(a) = ask(Target::Mate(m)) {
                item(ui, "Place Key...", a);
            }
        }
        RowOf::Comp(c) | RowOf::Look(c) => {
            if row == RowOf::Comp(c) {
                item(ui, "Place Key", Todo::PlaceKey(row, t));
            }
            if let Some(a) = ask(Target::Look(c)) {
                item(ui, "Appearance Key...", a);
            }
            let hidden = matches!(asm.value_at(Target::Look(c), t), Some(Value::Look { hidden: true, .. }));
            item(ui, if hidden { "Show at This Time" } else { "Hide at This Time" }, Todo::Hide(c, t, !hidden));
        }
        RowOf::Top => {
            ui.label("Drag the diamond to change the duration.");
        }
    }
}

fn act_on(cad: &mut Cad, t: Todo, additive: bool) {
    match t {
        Todo::Goto(t) => goto(cad, t),
        Todo::Toggle(c) => {
            if let Some(a) = &mut cad.asm {
                if !a.motion.ui.open.remove(&c) {
                    a.motion.ui.open.insert(c);
                }
            }
        }
        Todo::Pick(k) => {
            cad.selection.clear();
            if let Some(a) = &mut cad.asm {
                a.motion.ui.key = Some(k);
            }
        }
        Todo::Select(r) => {
            let motor = if let RowOf::Motor(m) | RowOf::Force(m) = r { Some(m) } else { None };
            if let Some(a) = &mut cad.asm {
                a.motion.ui.motor = motor;
                a.motion.ui.key = None;
            }
            match r {
                RowOf::Comp(c) | RowOf::Place(c) | RowOf::Look(c) => {
                    if cad.asm.as_ref().is_some_and(|a| a.pm.is_some()) {
                        with(cad, |asm, cad| pm_pick(asm, cad, Sel::Comp(c), None));
                    } else {
                        cad.toggle_select(Sel::Comp(c), additive);
                    }
                }
                _ => cad.selection.clear(),
            }
        }
        Todo::EditMotor(m) => start_motor(cad, Some(m)),
        Todo::SuppressMotor(m) => edit(cad, |asm, _| {
            if let Some(m) = study_mut(asm).and_then(|s| s.motors.iter_mut().find(|x| x.id == m)) {
                m.suppressed = !m.suppressed;
            }
        }),
        Todo::DeleteMotor(m) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                s.motors.retain(|x| x.id != m);
            }
        }),
        Todo::EditSpring(m) => super::spring::start(cad, Some(m)),
        Todo::SuppressSpring(m) => edit(cad, |asm, _| {
            if let Some(m) = study_mut(asm).and_then(|s| s.springs.iter_mut().find(|x| x.id == m)) {
                m.suppressed = !m.suppressed;
            }
        }),
        Todo::DeleteSpring(m) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                s.springs.retain(|x| x.id != m);
            }
        }),
        Todo::EditForce(m) => super::forces::start(cad, Some(m)),
        Todo::SuppressForce(m) => edit(cad, |asm, _| {
            if let Some(m) = study_mut(asm).and_then(|s| s.forces.iter_mut().find(|x| x.id == m)) {
                m.suppressed = !m.suppressed;
            }
        }),
        Todo::DeleteForce(m) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                s.forces.retain(|x| x.id != m);
            }
        }),
        Todo::PlaceKey(r, t) => {
            if let Some((on, v)) = r.target().and_then(|on| Some((on, cad.asm.as_ref()?.value_at(on, t)?))) {
                put_key(cad, on, t, v);
            }
        }
        Todo::Hide(c, t, hidden) => {
            if let Some(Value::Look { color, .. }) = cad.asm.as_ref().and_then(|a| a.value_at(Target::Look(c), t)) {
                put_key(cad, Target::Look(c), t, Value::Look { color, hidden });
            }
        }
        Todo::Ask(a) => {
            if let Some(x) = &mut cad.asm {
                x.motion.ui.ask = Some(a);
            }
        }
        Todo::DeleteKey(k) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                s.keys.retain(|x| x.id != k);
            }
            asm.motion.ui.key = None;
        }),
        Todo::Ease(k, e) => edit(cad, |asm, _| {
            if let Some(k) = study_mut(asm).and_then(|s| s.keys.iter_mut().find(|x| x.id == k)) {
                k.ease = e;
            }
        }),
        Todo::MoveKey(k, t) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                s.duration = s.duration.max(t);
                // One that is there already makes room.
                let on = s.keys.iter().find(|x| x.id == k).map(|x| x.on);
                s.keys.retain(|x| x.id == k || Some(x.on) != on || (x.t - t).abs() > 1e-9);
                if let Some(k) = s.keys.iter_mut().find(|x| x.id == k) {
                    k.t = t;
                }
            }
        }),
        Todo::Duration(t) => edit(cad, |asm, _| {
            if let Some(s) = study_mut(asm) {
                let last = s.keys.iter().fold(0.1, |a: f64, k| a.max(k.t));
                s.duration = t.clamp(last, 3600.0);
                asm.motion.t = asm.motion.t.min(t);
            }
        }),
    }
}

// ---- windows ----

fn window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, -60.0))
}

/// None while neither was pressed.
fn ok_cancel(ui: &mut egui::Ui, ok: &str) -> Option<bool> {
    let mut out = None;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button(ok).clicked() {
            out = Some(true);
        }
        if ui.button("Cancel").clicked() {
            out = Some(false);
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.ctx().memory(|m| m.focused().is_none()) {
        out = Some(false);
    }
    out
}

fn ask_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut a) = cad.asm.as_mut().and_then(|a| a.motion.ui.ask.take()) else { return };
    let (own, angle) = cad.asm.as_ref().map_or((None, false), |x| match a.on {
        Target::Look(c) => (x.color_of(c), false),
        Target::Mate(m) => (None, x.a.mates.iter().any(|x| x.id == m && x.kind == MateKind::Angle)),
        _ => (None, false),
    });
    let mut done = None;
    window(if a.key.is_some() { "Edit Key" } else { "Place Key" }).show(ctx, |ui| {
        ui.set_width(280.0);
        num_field(ui, "Time", &mut a.t, 0.1, 0.0..=3600.0, " s");
        match &mut a.value {
            Value::Number(v) if a.on == Target::Explode => {
                num_field(ui, "Distance", v, 0.1, 0.0..=10.0, "");
            }
            Value::Number(v) if angle => {
                num_field(ui, "Angle", v, 1.0, 0.0..=180.0, "°");
            }
            Value::Number(v) => {
                num_field(ui, "Distance", v, 1.0, -1e6..=1e6, "mm");
            }
            Value::Look { color, hidden } => {
                ui.checkbox(hidden, "Hidden");
                let mut on = color.is_some();
                if ui.checkbox(&mut on, "Color").changed() {
                    *color = on.then(|| own.unwrap_or([0.7; 3]));
                }
                if let Some(c) = color {
                    let mut b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                    let r = ui.color_edit_button_srgb(&mut b);
                    if r.changed() {
                        *c = b.map(|v| v as f32 / 255.0);
                    }
                    crate::theme::swatch(ui, &r, egui::Color32::from_rgb(b[0], b[1], b[2]));
                }
            }
            _ => {}
        }
        if a.key.is_some() {
            egui::ComboBox::from_id_salt("key_ease").selected_text(Ease::ALL.iter().find(|e| e.0 == a.ease).map_or("", |e| e.1)).show_ui(ui, |ui| {
                for (e, n) in Ease::ALL {
                    ui.selectable_value(&mut a.ease, e, n);
                }
            });
        }
        done = ok_cancel(ui, "OK");
    });
    match done {
        None => {
            if let Some(x) = &mut cad.asm {
                x.motion.ui.ask = Some(a);
            }
        }
        Some(false) => {}
        Some(true) => match a.key {
            None => put_key(cad, a.on, a.t, a.value),
            Some(id) => {
                edit(cad, |asm, _| {
                    if let Some(s) = study_mut(asm) {
                        s.keys.retain(|x| x.id == id || x.on != a.on || (x.t - a.t).abs() > 1e-9);
                        s.duration = s.duration.max(a.t);
                        if let Some(k) = s.keys.iter_mut().find(|k| k.id == id) {
                            (k.t, k.value, k.ease) = (a.t, a.value, a.ease);
                        }
                    }
                });
                let t = cad.asm.as_ref().map_or(0.0, |a| a.motion.t);
                goto(cad, t);
            }
        },
    }
}

fn wizard_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut w) = cad.asm.as_mut().and_then(|a| a.motion.ui.wizard.take()) else { return };
    let mut done = None;
    window("Animation Wizard").show(ctx, |ui| {
        ui.set_width(300.0);
        for (k, n) in ["Rotate model", "Explode", "Collapse"].into_iter().enumerate() {
            ui.radio_value(&mut w.what, k, n);
        }
        ui.separator();
        if w.what == 0 {
            ui.horizontal(|ui| {
                ui.label("Axis of rotation:");
                for (k, n) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.radio_value(&mut w.axis, k, n);
                }
            });
            num_field(ui, "Number of rotations", &mut w.turns, 0.5, 0.25..=100.0, "");
            ui.horizontal(|ui| {
                ui.radio_value(&mut w.back, false, "Clockwise");
                ui.radio_value(&mut w.back, true, "Counterclockwise");
            });
        } else {
            num_field(ui, "Distance", &mut w.distance, 0.1, 0.05..=10.0, "");
        }
        num_field(ui, "Duration", &mut w.duration, 0.5, 0.1..=3600.0, " s");
        num_field(ui, "Start time", &mut w.start, 0.5, 0.0..=3600.0, " s");
        done = ok_cancel(ui, "Finish");
    });
    match done {
        None => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.wizard = Some(w);
            }
        }
        Some(true) => {
            if w.what == 0 {
                rotate_view(cad, w.axis, w.turns, w.back, w.start, w.duration);
            } else {
                explode_keys(cad, w.what == 1, w.distance, w.start, w.duration);
            }
            goto(cad, 0.0);
        }
        Some(false) => {}
    }
}

fn save_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut w) = cad.asm.as_mut().and_then(|a| a.motion.ui.save.take()) else { return };
    let mut done = None;
    let can = video::encoder().is_some();
    window("Save Animation").show(ctx, |ui| {
        ui.set_width(330.0);
        ui.add_enabled_ui(can, |ui| ui.radio_value(&mut w.format, Format::Mp4, "Video (MP4)"));
        ui.radio_value(&mut w.format, Format::Gif, "Animated GIF");
        if !platform::WEB {
            ui.radio_value(&mut w.format, Format::Png, "Pictures (PNG, one per frame)");
        }
        if !can && !platform::WEB {
            ui.label(egui::RichText::new("Videos need ffmpeg, which was not found on this computer.").weak());
        }
        ui.separator();
        num_field(ui, "Frames per second", &mut w.fps, 1.0, 1.0..=60.0, "");
        num_field(ui, "From", &mut w.from, 0.5, 0.0..=3600.0, " s");
        num_field(ui, "To", &mut w.to, 0.5, 0.0..=3600.0, " s");
        ui.horizontal(|ui| {
            ui.label("Size:");
            ui.radio_value(&mut w.scale, 1.0, "As on the screen");
            ui.radio_value(&mut w.scale, 0.5, "Half");
        });
        ui.label(egui::RichText::new("The view is recorded as it looks now. Leave the window in front meanwhile.").weak());
        done = ok_cancel(ui, "Save...");
    });
    match done {
        None => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.save = Some(w);
            }
        }
        Some(true) if w.to > w.from => {
            let (what, ext) = match w.format {
                Format::Mp4 => ("Video", "mp4"),
                Format::Gif => ("Animated GIF", "gif"),
                Format::Png => ("Pictures", "png"),
            };
            let name = cad.asm.as_ref().map_or(String::new(), |a| a.a.name.clone());
            let path = if platform::WEB { Some(PathBuf::from(format!("{name}.{ext}"))) } else { platform::save_path(what, ext, &name) };
            if let Some(path) = path {
                video::ask(cad, Wish { path, ..w });
            }
        }
        Some(_) => {}
    }
}

fn props_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut p) = cad.asm.as_mut().and_then(|a| a.motion.ui.props.take()) else { return };
    let mut done = None;
    window("Motion Study Properties").show(ctx, |ui| {
        ui.set_width(280.0);
        num_field(ui, "Duration", &mut p.0, 0.5, 0.1..=3600.0, " s");
        num_field(ui, "Frames per second", &mut p.1, 1.0, 1.0..=120.0, "");
        done = ok_cancel(ui, "OK");
    });
    match done {
        None => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.props = Some(p);
            }
        }
        Some(true) => {
            let last = cad.asm.as_ref().and_then(|a| a.study().map(|s| s.keys.iter().fold(0.1, |a: f64, k| a.max(k.t)))).unwrap_or(0.1);
            super::set_study(cad, p.0.max(last), p.1.round());
        }
        Some(false) => {}
    }
}

fn physics_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut p) = cad.asm.as_mut().and_then(|a| a.motion.ui.physics.take()) else { return };
    let mut done = None;
    window("Gravity and Contact").show(ctx, |ui| {
        ui.set_width(300.0);
        super::forces::physics_fields(ui, &mut p);
        done = ok_cancel(ui, "OK");
    });
    match done {
        None => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.physics = Some(p);
            }
        }
        Some(true) => super::forces::set_physics(cad, Some(p)),
        Some(false) => {}
    }
}

fn rename_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some((id, mut name)) = cad.asm.as_mut().and_then(|a| a.motion.ui.rename.take()) else { return };
    let mut done = None;
    window("Rename Motion Study").show(ctx, |ui| {
        ui.text_edit_singleline(&mut name);
        done = ok_cancel(ui, "OK");
    });
    match done {
        None => {
            if let Some(a) = &mut cad.asm {
                a.motion.ui.rename = Some((id, name));
            }
        }
        Some(true) if !name.trim().is_empty() => {
            with(cad, |asm, cad| {
                asm.checkpoint();
                if let Some(s) = asm.a.studies.iter_mut().find(|s| s.id == id) {
                    s.name = name.trim().to_string();
                }
                cad.dirty_file = true;
            });
        }
        Some(_) => {}
    }
}

/// Where the timeline draws the rows, for tests.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_read() {
        assert_eq!(points_of("0, 0\n1;90\n\n2\t-45\nnothing\n3 4 5"), [(0.0, 0.0), (1.0, 90.0), (2.0, -45.0), (3.0, 4.0)]);
    }
}
