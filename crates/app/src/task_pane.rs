//! The Task Pane: small buttons at the top right of the view, like in
//! SolidWorks, that open Hardware.

use bevy_egui::egui::{self, Color32, Sense, Stroke, vec2};

use crate::state::Cad;

const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const ACCENT: Color32 = Color32::from_rgb(40, 110, 210);

fn shown(cad: &Cad) -> bool {
    !cad.in_drawing && !cad.home
}

/// The buttons, floating at the top right of the view: they take no room.
/// Appearances, Scenes, and Decals are in the DisplayManager at the left.
pub fn buttons(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    if !shown(cad) || vp.width() < 200.0 {
        return;
    }
    let size = 26.0;
    egui::Area::new("task_buttons".into()).fixed_pos(egui::pos2(vp.right() - size - 6.0, vp.top() + 46.0)).order(egui::Order::Middle).show(ctx, |ui| {
        let on = cad.hw.open;
        let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let resp = resp.on_hover_text("Hardware: screws, nuts, washers, pins and bearings");
        let back = if on { Color32::WHITE } else if resp.hovered() { Color32::from_rgb(229, 241, 251) } else { Color32::from_rgba_unmultiplied(246, 247, 250, 235) };
        ui.painter().rect(r, 3.0, back, Stroke::new(1.0, if on { ACCENT } else { LINE }), egui::StrokeKind::Inside);
        crate::hardware::glyph(ui.painter(), r.shrink(3.0), mendy_document::hardware::Kind::SocketHeadCapScrew);
        if resp.clicked() {
            if on {
                cad.hw.open = false;
            } else {
                crate::hardware::open(cad, false);
            }
        }
    });
}
