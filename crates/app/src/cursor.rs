//! The icon of the active command beside the mouse pointer, so that what a
//! click will do shows where one looks.

use crate::icons::Icon;
use crate::state::Cad;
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
