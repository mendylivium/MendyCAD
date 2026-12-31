//! Spline handles, as SolidWorks shows them on a selected spline. At each
//! point a line along the curve, and on both ends of it: a diamond that turns
//! the tangent, an arrow that sets how strongly it pulls on that side, and a
//! round grip that does both. With Alt the two sides pull alike. The same in
//! numbers in the PropertyManager, and Reset gives the curve back its own.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Stroke};
use mendy_document::sketch::{EntityKind, Sketch, SplineData};
use mendy_document::*;
use std::sync::Mutex;

use crate::state::*;
use crate::view::ViewInfo;

/// What a grip changes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    /// The diamond: where the tangent points.
    Turn,
    /// The arrow: how strongly it pulls on its side.
    Weight,
    /// The round one: both.
    Both,
}

/// Where along the handle each grip is, and the least length of a handle on
/// the screen, so that they stay apart.
const GRIPS: [(Grip, f64); 3] = [(Grip::Turn, 0.42), (Grip::Weight, 0.72), (Grip::Both, 1.0)];
const LEAST: f64 = 52.0;

/// A grip being dragged: the spline, the point, which side (after it 1,
/// before it -1), and what it changes.
static DRAG: Mutex<Option<(usize, usize, f64, Grip)>> = Mutex::new(None);

/// The spline (its index among the sketch's splines) of the selection.
pub fn selected(cad: &Cad, s: &Sketch) -> Option<usize> {
    if cad.sketch.as_ref().is_none_or(|x| x.tool != SketchTool::Select) {
        return None;
    }
    cad.selection.iter().find_map(|x| match x {
        Sel::SkEntity(e) => match s.entities.get(*e).map(|e| e.kind) {
            Some(EntityKind::Spline { id }) => Some(id),
            _ => None,
        },
        Sel::SkPoint(p) => s.live_entities().find_map(|(_, e)| match e.kind {
            EntityKind::Spline { id } if s.splines.get(id).is_some_and(|d| d.points.contains(p)) => Some(id),
            _ => None,
        }),
        _ => None,
    })
}

/// The handle of a point.
#[derive(Clone, Copy)]
struct Handle {
    at: DVec2,
    /// Which way the curve goes there, and how strongly it is pulled before
    /// the point and after it.
    dir: DVec2,
    pull: [f64; 2],
    /// How long a pull of 1 is drawn.
    unit: f64,
    /// Set by hand, rather than the curve's own.
    set: bool,
}

impl Handle {
    /// Where a grip is, `px` being the size of a pixel.
    fn grip(&self, side: f64, part: f64, px: f64) -> DVec2 {
        self.at + self.dir * (side * part * self.long(side, px))
    }

    fn long(&self, side: f64, px: f64) -> f64 {
        (self.pull[(side > 0.0) as usize] * self.unit).max(LEAST * px)
    }
}

fn handles(s: &Sketch, id: usize) -> Vec<Handle> {
    let Some(d) = s.splines.get(id) else { return vec![] };
    let p: Vec<DVec2> = d.points.iter().map(|q| s.p(*q)).collect();
    let n = p.len();
    if n < 2 {
        return vec![];
    }
    let auto = mendy_document::spline::derivatives(&p, d.closed);
    (0..n)
        .map(|i| {
            let prev = if i > 0 { Some(p[i - 1]) } else if d.closed { Some(p[n - 1]) } else { None };
            let next = if i + 1 < n { Some(p[i + 1]) } else if d.closed { Some(p[0]) } else { None };
            let chords: Vec<f64> = [prev, next].into_iter().flatten().map(|q| q.distance(p[i])).collect();
            let unit = 0.3 * chords.iter().sum::<f64>() / chords.len().max(1) as f64;
            let set = d.handles.get(i).copied().flatten();
            let t = set.unwrap_or(auto[i]);
            let before = if set.is_some() { d.before.get(i).copied().unwrap_or(1.0) } else { 1.0 };
            Handle { at: p[i], dir: t.normalize_or(DVec2::X), pull: [t.length() * before, t.length()], unit, set: set.is_some() }
        })
        .collect()
}

/// Gives a point of the spline a tangent of its own: which way, and how
/// strongly before it and after it.
fn set(d: &mut SplineData, i: usize, dir: DVec2, pull: [f64; 2]) {
    let n = d.points.len();
    let [before, after] = pull.map(|p| p.max(0.01));
    d.handles.resize(n, None);
    d.before.resize(n, 1.0);
    d.handles[i] = Some(dir * after);
    d.before[i] = before / after;
    if d.before.iter().all(|b| (b - 1.0).abs() < 1e-9) {
        d.before.clear();
    }
}

/// The curve's own tangent again at a point, or at all of them.
fn reset(d: &mut SplineData, i: Option<usize>) {
    match i {
        Some(i) => {
            if let Some(h) = d.handles.get_mut(i) {
                *h = None;
            }
            if let Some(b) = d.before.get_mut(i) {
                *b = 1.0;
            }
        }
        None => d.handles.clear(),
    }
    if d.handles.iter().all(Option::is_none) {
        d.handles.clear();
        d.before.clear();
    }
}

/// Dragging a grip. True while the mouse is the handle's. `both`: Alt is
/// held, and the two sides pull alike.
static HOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Was the cursor on a handle of the selected spline when last looked?
pub fn hot(cad: &Cad) -> bool {
    HOT.load(std::sync::atomic::Ordering::Relaxed) && cad.active_sketch().is_some_and(|s| selected(cad, s).is_some())
}

pub fn drag_input(cad: &mut Cad, q: Option<DVec2>, px: f64, over: bool, buttons: &ButtonInput<MouseButton>, both: bool) -> bool {
    let mut drag = DRAG.lock().unwrap_or_else(|e| e.into_inner());
    if !buttons.pressed(MouseButton::Left) {
        *drag = None;
    }
    let Some(s) = cad.active_sketch() else { return false };
    let Some(id) = selected(cad, s) else { return drag.is_some() };
    let hs = handles(s, id);
    HOT.store(over && q.and_then(|q| hit(&hs, q, px)).is_some(), std::sync::atomic::Ordering::Relaxed);
    if buttons.just_pressed(MouseButton::Left) && over && drag.is_none() {
        match q.and_then(|q| hit(&hs, q, px)) {
            Some((i, side, grip)) => {
                cad.checkpoint();
                *drag = Some((id, i, side, grip));
            }
            None => return false,
        }
    }
    let (Some((sid, i, side, grip)), Some(q)) = (*drag, q) else { return drag.is_some() };
    let Some(h) = hs.get(i) else { return true };
    // From the point to the mouse, as on the side after it.
    let to = (q - h.at) * side;
    let part = GRIPS.iter().find(|g| g.0 == grip).map_or(1.0, |g| g.1);
    let dir = if grip == Grip::Weight { h.dir } else { to.normalize_or(h.dir) };
    let mut pull = h.pull;
    if grip != Grip::Turn {
        let long = if grip == Grip::Weight { to.dot(h.dir) } else { to.length() };
        let new = (long / part / h.unit.max(1e-9)).max(0.01);
        pull[(side > 0.0) as usize] = new;
        if both {
            pull = [new; 2];
        }
    }
    if let Some(d) = cad.active_sketch_mut().and_then(|s| s.splines.get_mut(sid)) {
        set(d, i, dir, pull);
    }
    true
}

/// The grip at a place of the sketch.
fn hit(hs: &[Handle], q: DVec2, px: f64) -> Option<(usize, f64, Grip)> {
    let all = hs.iter().enumerate().flat_map(|(i, h)| [1.0, -1.0].into_iter().flat_map(move |side| GRIPS.map(|(g, part)| (i, side, g, h.grip(side, part, px).distance(q)))));
    all.filter(|x| x.3 < px * 8.0).min_by(|a, b| a.3.total_cmp(&b.3)).map(|x| (x.0, x.1, x.2))
}

/// The handles of the selected spline, over the sketch.
pub fn draw(painter: &egui::Painter, cad: &Cad, vi: &ViewInfo) {
    let (Some(sess), Some(s)) = (cad.sketch.as_ref(), cad.active_sketch()) else { return };
    let Some(id) = selected(cad, s) else { return };
    let to = |q: DVec2| {
        let v = vi.to_screen_d(sess.frame.to_world(q));
        egui::pos2(v.x, v.y)
    };
    let px = vi.px() as f64;
    let hs = handles(s, id);
    let held = DRAG.lock().unwrap_or_else(|e| e.into_inner()).map(|d| (d.1, d.2, d.3));
    // What the mouse is on lights up before it is dragged.
    let hot = held.or_else(|| {
        let m = painter.ctx().pointer_latest_pos()?;
        let near = |h: &Handle, side: f64, part: f64| to(h.grip(side, part, px)).distance(m);
        hs.iter().enumerate().flat_map(|(i, h)| [1.0, -1.0].map(|side| GRIPS.map(|(g, part)| (i, side, g, near(h, side, part))))).flatten().filter(|x| x.3 < 8.0).min_by(|a, b| a.3.total_cmp(&b.3)).map(|x| (x.0, x.1, x.2))
    });
    for (i, h) in hs.iter().enumerate() {
        let ink = if h.set { Color32::from_rgb(20, 90, 215) } else { Color32::from_rgb(105, 125, 160) };
        painter.line_segment([to(h.grip(-1.0, 1.0, px)), to(h.grip(1.0, 1.0, px))], Stroke::new(1.3, ink));
        for side in [1.0, -1.0] {
            for (g, part) in GRIPS {
                let c = to(h.grip(side, part, px));
                let on = hot == Some((i, side, g));
                let (col, k) = if on { (Color32::from_rgb(255, 120, 0), 1.35) } else { (ink, 1.0) };
                let u = (c - to(h.at)).normalized();
                let n = egui::vec2(-u.y, u.x);
                let edge = Stroke::new(1.0, Color32::WHITE);
                match g {
                    Grip::Turn => {
                        let r = 5.0 * k;
                        painter.add(egui::Shape::convex_polygon(vec![c + u * r, c + n * r, c - u * r, c - n * r], col, edge));
                    }
                    Grip::Weight => {
                        painter.add(egui::Shape::convex_polygon(vec![c + u * 7.0 * k, c - u * 4.0 * k + n * 5.0 * k, c - u * 4.0 * k - n * 5.0 * k], col, edge));
                    }
                    Grip::Both => {
                        painter.circle(c, 4.5 * k, col, edge);
                    }
                }
            }
        }
    }
    if let (Some((_, _, g)), Some(m)) = (hot.filter(|_| held.is_none()), painter.ctx().pointer_latest_pos()) {
        let tip = match g {
            Grip::Turn => "Tangent direction",
            Grip::Weight => "Tangent weighting (Alt: both sides)",
            Grip::Both => "Tangent direction and weighting (Alt: both sides)",
        };
        let t = painter.layout_no_wrap(tip.into(), egui::FontId::proportional(12.0), Color32::BLACK);
        let r = egui::Rect::from_min_size(m + egui::vec2(14.0, 16.0), t.size() + egui::vec2(8.0, 4.0));
        painter.rect(r, 2.0, Color32::from_rgb(255, 255, 225), Stroke::new(1.0, Color32::from_rgb(170, 170, 150)), egui::StrokeKind::Inside);
        painter.galley(r.min + egui::vec2(4.0, 2.0), t, Color32::BLACK);
    }
}

/// Parameters of the selected spline in the PropertyManager: one point at a
/// time, the one selected or the one chosen here.
pub fn panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(s) = cad.active_sketch() else { return };
    let Some(id) = selected(cad, s) else { return };
    let hs = handles(s, id);
    if hs.is_empty() {
        return;
    }
    let mem = egui::Id::new("spline_point");
    let mut at = ui.ctx().data(|d| d.get_temp::<usize>(mem)).unwrap_or(0);
    let picked = cad.selection.iter().find_map(|x| if let Sel::SkPoint(p) = x { s.splines[id].points.iter().position(|q| q == p) } else { None });
    if let Some(i) = picked.or(DRAG.lock().unwrap_or_else(|e| e.into_inner()).map(|d| d.1)) {
        at = i;
    }
    at = at.min(hs.len() - 1);
    let mut number = at + 1;
    ui.horizontal(|ui| {
        ui.label("Spline Point");
        ui.add_enabled(picked.is_none(), egui::DragValue::new(&mut number).range(1..=hs.len()).suffix(format!(" of {}", hs.len())));
    });
    at = number - 1;
    ui.ctx().data_mut(|d| d.insert_temp(mem, at));
    let h = hs[at];
    let any = hs.iter().any(|h| h.set);
    let (mut driving, mut pull) = (h.set, h.pull);
    let mut deg = h.dir.y.atan2(h.dir.x).to_degrees();
    let was = (driving, pull, deg);
    ui.checkbox(&mut driving, "Tangent Driving").on_hover_text("The tangent at this point is set by the values below, rather than by the curve.");
    ui.add_enabled_ui(driving, |ui| {
        egui::Grid::new("spline_params").num_columns(2).show(ui, |ui| {
            for (i, text) in ["Tangent Weighting 1", "Tangent Weighting 2"].into_iter().enumerate() {
                ui.label(text).on_hover_text(if i == 0 { "How strongly the curve is pulled before the point" } else { "How strongly the curve is pulled after the point" });
                ui.add(egui::DragValue::new(&mut pull[i]).update_while_editing(false).speed(0.02).range(0.01..=1000.0).max_decimals(4));
                ui.end_row();
            }
            ui.label("Tangent Radial Direction").on_hover_text("The angle of the tangent from the X axis of the sketch");
            ui.add(egui::DragValue::new(&mut deg).update_while_editing(false).speed(0.5).range(-360.0..=360.0).max_decimals(3).suffix("°"));
            ui.end_row();
        });
    });
    let (mut one, mut all) = (false, false);
    ui.horizontal(|ui| {
        one = ui.add_enabled(h.set, egui::Button::new("Reset This Handle")).clicked();
        all = ui.add_enabled(any, egui::Button::new("Reset All Handles")).clicked();
    });
    ui.label(egui::RichText::new("On the curve: drag a diamond to turn the tangent, an arrow to weight it, a round grip for both. Alt keeps the sides alike.").weak());
    let changed = (driving, pull, deg) != was;
    if !(changed || one || all) {
        return;
    }
    // (One step to undo for a drag of a number, not one for every bit of it.)
    let dragging = ui.input(|i| i.pointer.primary_down());
    let begun = egui::Id::new("spline_param_drag");
    if !dragging || !ui.ctx().data(|d| d.get_temp::<bool>(begun)).unwrap_or(false) {
        cad.checkpoint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(begun, dragging));
    if let Some(d) = cad.active_sketch_mut().and_then(|s| s.splines.get_mut(id)) {
        if all {
            reset(d, None);
        } else if one || (was.0 && !driving) {
            reset(d, Some(at));
        } else {
            set(d, at, DVec2::from_angle(deg.to_radians()), pull);
        }
    }
}
