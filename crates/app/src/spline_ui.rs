//! Spline handles, as SolidWorks shows them on a selected spline: at each
//! point a line along the curve; dragging an end of it sets the tangent
//! there (its direction and its pull), and Reset gives the curve back its
//! own.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Stroke};
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::*;
use std::sync::Mutex;

use crate::state::*;
use crate::view::ViewInfo;

/// A handle being dragged: the spline, the point, and which end (+1, -1).
static DRAG: Mutex<Option<(usize, usize, f64)>> = Mutex::new(None);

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

/// Each point's handle: the point, the tangent (set or the curve's own),
/// its half length on the sketch, and whether it was set by hand.
fn handles(s: &Sketch, id: usize) -> Vec<(DVec2, DVec2, f64, bool)> {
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
            let len = 0.3 * chords.iter().sum::<f64>() / chords.len().max(1) as f64;
            let set = d.handles.get(i).copied().flatten();
            (p[i], set.unwrap_or(auto[i]), len, set.is_some())
        })
        .collect()
}

/// Dragging a handle's end. True while the mouse is the handle's.
pub fn drag_input(cad: &mut Cad, q: Option<DVec2>, px: f64, over: bool, buttons: &ButtonInput<MouseButton>) -> bool {
    let mut drag = DRAG.lock().unwrap_or_else(|e| e.into_inner());
    if !buttons.pressed(MouseButton::Left) {
        *drag = None;
    }
    let Some(s) = cad.active_sketch() else { return false };
    let Some(id) = selected(cad, s) else { return drag.is_some() };
    let hs = handles(s, id);
    if buttons.just_pressed(MouseButton::Left) && over && drag.is_none() {
        let hit = q.and_then(|q| {
            hs.iter().enumerate().flat_map(|(i, (p, t, l, _))| [(i, 1.0), (i, -1.0)].map(|(i, k)| (i, k, (*p + *t * *l * k).distance(q)))).filter(|x| x.2 < px * 7.0).min_by(|a, b| a.2.total_cmp(&b.2))
        });
        match hit {
            Some((i, k, _)) => {
                cad.checkpoint();
                *drag = Some((id, i, k));
            }
            None => return false,
        }
    }
    let (Some((sid, i, k)), Some(q)) = (*drag, q) else { return drag.is_some() };
    let Some(&(p, _, l, _)) = hs.get(i) else { return true };
    let t = (q - p) * k / l.max(1e-9);
    if let Some(d) = cad.active_sketch_mut().and_then(|s| s.splines.get_mut(sid)) {
        let n = d.points.len();
        d.handles.resize(n, None);
        d.handles[i] = Some(t);
    }
    true
}

/// The handles of the selected spline, over the sketch.
pub fn draw(painter: &egui::Painter, cad: &Cad, vi: &ViewInfo) {
    let (Some(sess), Some(s)) = (cad.sketch.as_ref(), cad.active_sketch()) else { return };
    let Some(id) = selected(cad, s) else { return };
    let to = |q: DVec2| {
        let v = vi.to_screen_d(sess.frame.to_world(q));
        egui::pos2(v.x, v.y)
    };
    let hot = DRAG.lock().unwrap_or_else(|e| e.into_inner()).map(|d| (d.1, d.2));
    for (i, (p, t, l, set)) in handles(s, id).into_iter().enumerate() {
        let ink = if set { Color32::from_rgb(30, 110, 230) } else { Color32::from_rgb(120, 150, 190) };
        let (a, b) = (to(p - t * l), to(p + t * l));
        painter.line_segment([a, b], Stroke::new(1.4, ink));
        for (end, k) in [(a, -1.0), (b, 1.0)] {
            let r = if hot == Some((i, k)) { 5.0 } else { 3.6 };
            painter.circle_filled(end, r, ink);
        }
    }
}

/// Reset Tangent Handles: the selected spline's own tangents again.
pub fn reset(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(s) = cad.active_sketch() else { return };
    let Some(id) = selected(cad, s) else { return };
    if s.splines.get(id).is_none_or(|d| d.handles.iter().all(|h| h.is_none())) {
        ui.label(egui::RichText::new("Drag the ends of the handles to set the tangents of the spline.").weak());
        return;
    }
    if ui.button("Reset Tangent Handles").clicked() {
        cad.checkpoint();
        if let Some(d) = cad.active_sketch_mut().and_then(|s| s.splines.get_mut(id)) {
            d.handles.clear();
        }
    }
}
