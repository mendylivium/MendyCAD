//! The icon of the active command beside the mouse pointer, so that what a
//! click will do shows where one looks.

use crate::icons::Icon;
use crate::state::{Cad, Sel};
use crate::view::ViewInfo;
use bevy_egui::egui::{self, Color32, Pos2, Rect, Vec2, pos2, vec2};

/// Where it is, from the tip of the pointer, and how big.
pub const AT: Vec2 = vec2(14.0, 12.0);
pub const SIZE: f32 = 20.0;

/// The command a click in the graphics area goes to, if it is one that has
/// to be told apart from selecting.
fn active(cad: &Cad) -> Option<Icon> {
    if let Some(s) = &cad.sketch {
        return crate::ui::tool_name(s.tool).map(|t| t.1);
    }
    if let Some(i) = cad.s3.on.then_some(cad.s3.tool).and_then(|t| t.icon()) {
        return Some(i);
    }
    if cad.awaiting_sketch_plane {
        return Some(Icon::Sketch);
    }
    cad.eval.measure.then_some(Icon::Measure)
}

/// Something light to draw on beside the pointer, whatever is behind.
pub fn plate(ctx: &egui::Context, tip: Pos2, area: Rect) -> (egui::Painter, Rect) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("vp_overlay"))).with_clip_rect(area);
    let r = Rect::from_min_size(pos2(tip.x, tip.y) + AT, vec2(SIZE, SIZE));
    p.rect_filled(r.expand(1.5), 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
    (p, r)
}

pub fn badge(ctx: &egui::Context, cad: &Cad, area: Rect) {
    if crate::tablet::on() {
        return;
    }
    let (Some(tip), Some(icon)) = (ctx.pointer_latest_pos(), active(cad)) else { return };
    let (p, r) = plate(ctx, tip, area);
    crate::icons::paint(&p, r, icon, true);
}

/// How far the pointer goes from where it was before the measurement there
/// goes away.
const LEAVE: f32 = 140.0;

/// What is shown where something was selected, until the pointer leaves,
/// the view turns or something else is selected.
#[derive(Clone)]
struct Shown {
    of: (Vec<Sel>, u64),
    view: (bevy::math::Vec3, bevy::math::Quat, f32),
    at: Option<Pos2>,
}

/// The measurement of what was just selected, beside the pointer: the length
/// of an edge, the distance between two faces (the status bar has it too).
pub fn readout(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo, area: Rect) {
    let id = egui::Id::new("measured_at_pointer");
    let of = (cad.selection.clone(), cad.out_version);
    let view = (vi.target, vi.rot, vi.scale);
    let tip = ctx.pointer_latest_pos();
    let was = ctx.data(|d| d.get_temp::<Shown>(id));
    let mut now = match was {
        Some(w) if w.of == of => w,
        // Selected in the view: a feature picked in the tree is not.
        _ => Shown { of, view, at: tip.filter(|p| area.contains(*p) && ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released())) },
    };
    let busy = cad.pm.is_some() || cad.sketch.is_some() || cad.s3.on || cad.eval.measure || cad.context_menu.is_some() || cad.home || cad.in_drawing;
    if busy || now.view != view || now.at.zip(tip).is_some_and(|(a, b)| a.distance(b) > LEAVE) {
        now.at = None;
    }
    let at = now.at;
    ctx.data_mut(|d| d.insert_temp(id, now));
    let Some(at) = at else { return };
    let Some(text) = crate::evaluate::short(cad) else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("vp_overlay"))).with_clip_rect(area);
    let words = p.layout_no_wrap(text, egui::FontId::proportional(12.5), Color32::from_rgb(25, 30, 40));
    let size = vec2(words.size().x + SIZE + 14.0, 24.0);
    // Below the pointer on the right, or where there is room.
    let mut corner = at + vec2(16.0, 18.0);
    corner.x = corner.x.min(area.right() - size.x - 6.0);
    if corner.y + size.y > area.bottom() - 6.0 {
        corner.y = at.y - size.y - 12.0;
    }
    let r = Rect::from_min_size(corner, size);
    p.rect(r, 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 240), egui::Stroke::new(1.0, Color32::from_rgb(150, 160, 175)), egui::StrokeKind::Inside);
    crate::icons::paint(&p, Rect::from_center_size(pos2(r.left() + 5.0 + SIZE / 2.0, r.center().y), vec2(SIZE - 4.0, SIZE - 4.0)), Icon::Measure, true);
    p.galley(pos2(r.left() + SIZE + 8.0, r.center().y - words.size().y / 2.0), words, Color32::BLACK);
}
