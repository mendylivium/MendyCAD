//! Small screens: one bar instead of the menus and the CommandManager, and
//! the tree only when asked for.

use bevy_egui::egui::{self, Color32, vec2};

use crate::camera::StdView;
use crate::commands::{self, KernelRes, ViewRequest};
use crate::state::{Cad, DisplayStyle};

/// Narrower than this, the full interface does not fit.
pub const WIDTH: f32 = 700.0;

pub fn bar(ui: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes) {
    egui::Panel::top("compactbar").frame(egui::Frame::new().fill(Color32::from_rgb(232, 234, 238)).inner_margin(egui::Margin::symmetric(6, 4))).show(ui, |ui| {
        ui.spacing_mut().button_padding = vec2(10.0, 8.0);
        ui.horizontal(|ui| {
            ui.menu_button("File", |ui| {
                let item = |ui: &mut egui::Ui, text: &str| {
                    let hit = ui.button(text).clicked();
                    if hit {
                        ui.close();
                    }
                    hit
                };
                if item(ui, "New") {
                    commands::new_doc(cad);
                }
                if item(ui, "Open...") {
                    commands::open_doc(cad);
                }
                if item(ui, "Save") {
                    commands::save_doc(cad, false);
                }
                ui.separator();
                if item(ui, "Export STEP...") {
                    commands::export(cad, kernel, true);
                }
                if item(ui, "Export STL...") {
                    commands::export(cad, kernel, false);
                }
                ui.separator();
                if item(ui, "Close") {
                    commands::close_doc(cad);
                }
            });
            ui.menu_button("View", |ui| {
                for v in [StdView::Front, StdView::Back, StdView::Left, StdView::Right, StdView::Top, StdView::Bottom, StdView::Isometric] {
                    if ui.button(v.label()).clicked() {
                        cad.view_requests.push(ViewRequest::Std(v));
                        ui.close();
                    }
                }
                ui.separator();
                ui.radio_value(&mut cad.display, DisplayStyle::ShadedEdges, "Shaded With Edges");
                ui.radio_value(&mut cad.display, DisplayStyle::Shaded, "Shaded");
                ui.radio_value(&mut cad.display, DisplayStyle::Wireframe, "Wireframe");
                ui.checkbox(&mut cad.perspective, "Perspective");
            });
            ui.menu_button("Evaluate", |ui| {
                if ui.checkbox(&mut cad.eval.measure, "Measure").changed() {
                    cad.eval.points.clear();
                    cad.selection.clear();
                    ui.close();
                }
                if ui.checkbox(&mut cad.mass_props, "Mass Properties").changed() {
                    ui.close();
                }
                let mut section = cad.eval.section.is_some();
                if ui.checkbox(&mut section, "Section View").changed() {
                    cad.eval.toggle_section();
                    ui.close();
                }
            });
            ui.toggle_value(&mut cad.compact_tree, "Tree");
        });
    });
}
