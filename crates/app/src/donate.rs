//! The Support (Ko-fi) button in the menu bar, and what it opens.

use bevy_egui::egui::{self, Color32, FontId, RichText, Stroke, pos2, vec2};

use crate::state::Cad;

const URL: &str = "https://ko-fi.com/mendyliv";
/// With the white margin that cameras need around it.
const QR: &[u8] = include_bytes!("../assets/gcash_qr.png");
const BLUE: Color32 = Color32::from_rgb(41, 171, 224);
const RED: Color32 = Color32::from_rgb(255, 94, 91);

/// The Ko-fi cup: a mug with a heart, `w` wide.
fn cup(p: &egui::Painter, c: egui::Pos2, w: f32, edge: Color32) {
    let at = |x: f32, y: f32| pos2(c.x + x * w, c.y + y * w);
    let line = Stroke::new((w * 0.075).max(1.2), edge);
    p.circle_stroke(at(0.3, -0.03), w * 0.17, line);
    let body = egui::Rect::from_min_max(at(-0.5, -0.32), at(0.28, 0.34));
    let round = |v: f32| (v * w) as u8;
    p.rect(body, egui::CornerRadius { nw: round(0.06), ne: round(0.06), sw: round(0.2), se: round(0.2) }, Color32::WHITE, line, egui::StrokeKind::Middle);
    let h = at(-0.11, 0.0);
    let pts = (0..40).map(|i| {
        let t = i as f32 / 40.0 * std::f32::consts::TAU;
        let (x, y) = (16.0 * t.sin().powi(3), 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        h + vec2(x, -y) * (w * 0.0135)
    });
    // Not convex, so it is filled as a fan about its middle.
    let pts: Vec<egui::Pos2> = pts.collect();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(h, RED);
    for q in &pts {
        mesh.colored_vertex(*q, RED);
    }
    for i in 0..pts.len() as u32 {
        mesh.add_triangle(0, i + 1, (i + 1) % pts.len() as u32 + 1);
    }
    p.add(mesh);
}

fn label(ui: &egui::Ui) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap("Support".into(), FontId::proportional(12.5), Color32::from_rgb(40, 44, 52))
}

/// How wide the button is.
pub fn width(ui: &egui::Ui) -> f32 {
    31.0 + label(ui).size().x + 8.0
}

/// The button in `r`, which is `width` wide.
pub fn button(ui: &mut egui::Ui, cad: &mut Cad, r: egui::Rect) {
    let label = label(ui);
    let resp = ui.interact(r, egui::Id::new("donate_button"), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(214, 230, 248));
    }
    cup(ui.painter(), pos2(r.left() + 17.0, r.center().y), 18.0, Color32::from_rgb(32, 32, 32));
    let h = label.size().y;
    ui.painter().galley(pos2(r.left() + 31.0, r.center().y - h / 2.0), label, Color32::from_rgb(40, 44, 52));
    if resp.on_hover_text("Support Mendy CAD on Ko-fi").clicked() {
        cad.donate = true;
        cad.donate_qr = false;
    }
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.donate {
        return;
    }
    let close = if cad.donate_qr { gcash(ctx, cad) } else { choice(ctx, cad) };
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.donate = false;
    }
}

/// The way most give: as wide as the window, with the cup before its words.
fn kofi(ui: &mut egui::Ui) -> bool {
    let resp = ui.add(egui::Button::new("").fill(Color32::from_rgb(0, 102, 204)).corner_radius(6.0).min_size(vec2(ui.available_width(), 46.0)));
    let text = ui.painter().layout_no_wrap("Support Development on Ko-fi".into(), FontId::proportional(16.0), Color32::WHITE);
    let (cup_w, gap) = (26.0, 12.0);
    let left = resp.rect.center().x - (cup_w + gap + text.size().x) / 2.0;
    let y = resp.rect.center().y;
    cup(ui.painter(), pos2(left + cup_w / 2.0, y), cup_w, Color32::from_rgb(32, 32, 32));
    ui.painter().galley(pos2(left + cup_w + gap, y - text.size().y / 2.0), text, Color32::WHITE);
    resp.on_hover_text(URL).clicked()
}

fn choice(ctx: &egui::Context, cad: &mut Cad) -> bool {
    let (mut go, mut close) = (false, false);
    crate::prompt::modal(ctx, "donate", "Support", 460.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 31.0, BLUE);
            cup(ui.painter(), r.center() - vec2(1.0, 0.0), 38.0, Color32::from_rgb(32, 32, 32));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new("Support the development of Mendy CAD").size(16.0).strong()).wrap());
                ui.add(egui::Label::new("If you like using Mendy CAD, you can support its development, or just buy me a coffee to keep me going on the next feature.").wrap());
            });
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new("Supporting is entirely up to you. Mendy CAD is free and open source, with no subscription. Thank you!").wrap());
        ui.add_space(12.0);
        go = kofi(ui);
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = crate::prompt::button(ui, "Maybe Later", false);
            cad.donate_qr = ui.add(egui::Button::new(RichText::new("GCash").size(12.0)).min_size(vec2(60.0, 24.0))).on_hover_text("Scan a code with GCash or a bank app").clicked();
        });
    });
    if go {
        ctx.open_url(egui::OpenUrl::new_tab(URL));
    }
    go || close
}

fn gcash(ctx: &egui::Context, cad: &mut Cad) -> bool {
    let mut close = false;
    crate::prompt::modal(ctx, "donate_qr", "Support with GCash", 420.0, |ui| {
        ui.vertical_centered(|ui| {
            ui.add(egui::Label::new("Scan this code with GCash, or with any bank app that takes InstaPay.").wrap());
            if let Some(t) = crate::home::picture(ui.ctx(), "gcash_qr", QR) {
                // Small windows still show all of it.
                let side = (ui.ctx().viewport_rect().height() - 210.0).clamp(160.0, 360.0);
                let (r, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
                ui.painter().image(t.id(), r, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.label("Thank you for the coffee!");
        });
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = crate::prompt::button(ui, "Close", true);
            if crate::prompt::button(ui, "Back", false) {
                cad.donate_qr = false;
            }
        });
    });
    close
}
