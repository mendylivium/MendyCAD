//! The Task Pane: small buttons at the top right of the view, like in
//! SolidWorks, that open Hardware or Appearances, Scenes, and Decals.

use bevy_egui::egui::{self, Color32, RichText, Sense, Stroke, vec2};

use crate::icons::{Icon, paint};
use crate::state::Cad;

const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const ACCENT: Color32 = Color32::from_rgb(40, 110, 210);

/// What the strip can open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Hardware,
    Looks,
}

fn shown(cad: &Cad) -> bool {
    !cad.in_drawing && !cad.home
}

/// The buttons, floating at the top right of the view: they take no room.
pub fn buttons(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    if !shown(cad) || vp.width() < 200.0 {
        return;
    }
    let size = 26.0;
    egui::Area::new("task_buttons".into()).fixed_pos(egui::pos2(vp.right() - size - 6.0, vp.top() + 46.0)).order(egui::Order::Middle).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (task, icon, tip) in [(Task::Hardware, Icon::Thread, "Hardware: screws, nuts, washers, pins and bearings"), (Task::Looks, Icon::Appearance, "Appearances, Scenes, and Decals")] {
            let on = match task {
                Task::Hardware => cad.hw.open,
                Task::Looks => cad.looks_pane,
            };
            let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
            let resp = resp.on_hover_text(tip);
            let back = if on { Color32::WHITE } else if resp.hovered() { Color32::from_rgb(229, 241, 251) } else { Color32::from_rgba_unmultiplied(246, 247, 250, 235) };
            ui.painter().rect(r, 3.0, back, Stroke::new(1.0, if on { ACCENT } else { LINE }), egui::StrokeKind::Inside);
            let g = r.shrink(3.0);
            match task {
                Task::Hardware => crate::hardware::glyph(ui.painter(), g, mendy_document::hardware::Kind::SocketHeadCapScrew),
                Task::Looks => paint(ui.painter(), g.shrink(1.0), icon, true),
            }
            if resp.clicked() {
                match task {
                    Task::Hardware => {
                        cad.hw.open = !on;
                        cad.looks_pane = false;
                    }
                    Task::Looks => {
                        cad.looks_pane = !on;
                        cad.hw.open = false;
                    }
                }
            }
        }
    });
}

/// Appearances, Scenes, and Decals, opened from the strip.
pub fn looks(root: &mut egui::Ui, cad: &mut Cad) {
    if !cad.looks_pane || !shown(cad) {
        return;
    }
    egui::Panel::right("looks_pane").resizable(true).default_size(290.0).min_size(240.0).max_size(520.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 252)).stroke(Stroke::new(1.0, LINE))).show(root, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                paint(ui.painter(), r, Icon::Appearance, true);
                ui.label(RichText::new("Appearances, Scenes, and Decals").strong().size(14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("x").on_hover_text("Close").clicked() {
                        cad.looks_pane = false;
                    }
                });
            });
        });
        ui.painter().line_segment([ui.cursor().left_top(), ui.cursor().right_top()], Stroke::new(1.0, LINE));
        egui::ScrollArea::vertical().id_salt("looks_pane_scroll").auto_shrink([false, false]).show(ui, |ui| {
            crate::looks_ui::panel(ui, cad);
        });
    });
}
