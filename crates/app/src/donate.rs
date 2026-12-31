//! The Discord and Support (Ko-fi) buttons in the menu bar, and what they open.

use bevy_egui::egui::{self, Color32, FontId, RichText, Stroke, pos2, vec2};

use crate::state::Cad;

pub const URL: &str = "https://ko-fi.com/mendyliv";
pub const DISCORD: &str = "https://discord.gg/XekzHcygUK";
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

/// A speech bubble with two eyes, `w` wide.
fn face(p: &egui::Painter, c: egui::Pos2, w: f32) {
    const BLURPLE: Color32 = Color32::from_rgb(88, 101, 242);
    let at = |x: f32, y: f32| pos2(c.x + x * w, c.y + y * w);
    let round = |v: f32| (v * w) as u8;
    p.rect_filled(egui::Rect::from_min_max(at(-0.5, -0.4), at(0.5, 0.3)), egui::CornerRadius::same(round(0.24)), BLURPLE);
    p.add(egui::Shape::convex_polygon(vec![at(-0.3, 0.2), at(0.02, 0.2), at(-0.3, 0.5)], BLURPLE, Stroke::NONE));
    for x in [-0.18, 0.18] {
        p.circle_filled(at(x, -0.05), w * 0.095, Color32::WHITE);
    }
}

/// The buttons, from the right to the left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Link {
    Support,
    Discord,
}

impl Link {
    pub const ALL: [Link; 2] = [Link::Support, Link::Discord];

    fn label(self, ui: &egui::Ui) -> std::sync::Arc<egui::Galley> {
        let text = if self == Link::Support { "Support" } else { "Discord" };
        ui.painter().layout_no_wrap(text.into(), FontId::proportional(12.5), Color32::from_rgb(40, 44, 52))
    }

    /// Unless the user has put it away.
    pub fn shown(self) -> bool {
        let p = crate::prefs::get();
        crate::platform::WEB || if self == Link::Support { p.support } else { p.discord }
    }

    /// How wide the button is.
    pub fn width(self, ui: &egui::Ui) -> f32 {
        31.0 + self.label(ui).size().x + 8.0 + AWAY
    }
}

/// Room for the × that puts the button away, on the desktop.
const AWAY: f32 = if crate::platform::WEB { 0.0 } else { 14.0 };

/// The button in `r`, which is `width` wide.
pub fn button(ui: &mut egui::Ui, cad: &mut Cad, link: Link, r: egui::Rect) {
    let label = link.label(ui);
    let resp = ui.interact(r, egui::Id::new(("link_button", link as u8)), egui::Sense::click());
    let over = ui.rect_contains_pointer(r);
    if over {
        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(214, 230, 248));
    }
    let icon = pos2(r.left() + 17.0, r.center().y);
    match link {
        Link::Support => cup(ui.painter(), icon, 18.0, Color32::from_rgb(32, 32, 32)),
        Link::Discord => face(ui.painter(), icon, 17.0),
    }
    let h = label.size().y;
    ui.painter().galley(pos2(r.left() + 31.0, r.center().y - h / 2.0), label, Color32::from_rgb(40, 44, 52));
    let tip = if link == Link::Support { "Support Mendy CAD on Ko-fi" } else { "Questions, bugs and ideas: join us on Discord" };
    if resp.on_hover_text(tip).clicked() {
        match link {
            Link::Support => cad.donate = true,
            Link::Discord => ui.ctx().open_url(egui::OpenUrl::new_tab(DISCORD)),
        }
    }
    // The × is there only while the mouse is on the button.
    if AWAY > 0.0 && over {
        let x = egui::Rect::from_center_size(pos2(r.right() - 11.0, r.center().y), vec2(16.0, 16.0));
        let away = ui.interact(x, egui::Id::new(("link_away", link as u8)), egui::Sense::click());
        if away.hovered() {
            ui.painter().circle_filled(x.center(), 7.5, Color32::from_rgb(178, 200, 226));
        }
        let line = Stroke::new(1.3, Color32::from_rgb(60, 60, 60));
        for d in [vec2(3.0, 3.0), vec2(3.0, -3.0)] {
            ui.painter().line_segment([x.center() - d, x.center() + d], line);
        }
        if away.on_hover_text("Hide").clicked() {
            let mut p = crate::prefs::get();
            *(if link == Link::Support { &mut p.support } else { &mut p.discord }) = false;
            let _ = crate::prefs::set(p);
        }
    }
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.donate {
        return;
    }
    let close = choice(ctx);
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.donate = false;
    }
}

/// As wide as the window, with the cup before its words.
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

fn choice(ctx: &egui::Context) -> bool {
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
        });
    });
    if go {
        ctx.open_url(egui::OpenUrl::new_tab(URL));
    }
    go || close
}
