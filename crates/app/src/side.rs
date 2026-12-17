//! The panel at the left (the tree and the PropertyManager) folded away to
//! the left, and the little handle at the edge of the view that does it.
//! Also by F9. While it is folded away, a command that needs the
//! PropertyManager brings it back until the command is over.

use crate::state::Cad;
use bevy_egui::egui::{self, Color32, Stroke, pos2, vec2};

#[derive(Clone, Copy, Default)]
pub struct Side {
    pub hidden: bool,
    /// Back for the command that is open.
    peek: bool,
    /// Was the PropertyManager wanted the last time?
    was: bool,
}

/// Is the panel there? `wanted`: a command has something to show in it.
pub fn shown(cad: &mut Cad, wanted: bool) -> bool {
    let s = &mut cad.side;
    if wanted != s.was {
        s.was = wanted;
        s.peek = wanted && s.hidden;
    }
    !s.hidden || s.peek
}

pub fn is_shown(cad: &Cad) -> bool {
    !cad.side.hidden || cad.side.peek
}

pub fn toggle(cad: &mut Cad) {
    // Folded away also while a command shows it.
    cad.side.hidden = is_shown(cad);
    cad.side.peek = false;
    // A row pointed at may be gone.
    cad.hover = None;
}

/// Its row in the View menus.
pub fn menu_row(ui: &mut egui::Ui, cad: &mut Cad) {
    let text = if is_shown(cad) { "Hide Side Panel   F9" } else { "Show Side Panel   F9" };
    if crate::icons::menu_item(ui, text).clicked() {
        toggle(cad);
        ui.close();
    }
}

/// The handle, at the left edge of the view halfway down.
pub fn handle(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    let mut hit = ctx.input(|i| i.key_pressed(egui::Key::F9));
    let open = is_shown(cad);
    // Wider for fingers.
    let size = if crate::tablet::on() { vec2(20.0, 76.0) } else { vec2(11.0, 60.0) };
    let at = pos2(vp.left(), vp.center().y - size.y / 2.0);
    egui::Area::new(ID.into()).fixed_pos(at).order(egui::Order::Background).constrain(false).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { "Hide the side panel (F9)" } else { "Show the side panel (F9)" });
        let (fill, ink) = if resp.hovered() { (Color32::from_rgb(204, 228, 247), Color32::from_rgb(0, 102, 204)) } else { (Color32::from_rgb(236, 238, 242), Color32::from_rgb(90, 96, 108)) };
        let round = egui::CornerRadius { nw: 0, sw: 0, ne: 5, se: 5 };
        ui.painter().rect(r, round, fill, Stroke::new(1.0, Color32::from_rgb(190, 195, 203)), egui::StrokeKind::Inside);
        // An arrow the way the panel goes.
        let (c, k) = (r.center(), 2.5 * if open { 1.0 } else { -1.0 });
        ui.painter().add(egui::Shape::line(vec![c + vec2(k, -5.0), c + vec2(-k, 0.0), c + vec2(k, 5.0)], Stroke::new(1.6, ink)));
        hit |= resp.clicked();
    });
    if hit {
        toggle(cad);
        ctx.request_repaint();
    }
}

/// The layer of the handle: part of the interface, not of the view.
pub const ID: &str = "side_handle";
