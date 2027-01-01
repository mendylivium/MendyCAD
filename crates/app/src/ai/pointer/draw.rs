//! The pointer itself, the tag beside it, and the bar with what the user can
//! do: follow, pause, stop.

use bevy::prelude::{Color, NonSendMut, Res, ResMut, Result};
use bevy_egui::EguiContexts;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::show::What;
use super::{IDLE, Pilot, SPEEDS, speed_name};
use crate::commands::KernelRes;
use crate::state::Cad;
use crate::view::ViewInfo;

pub const ACCENT: Color = Color::srgb(0.44, 0.28, 0.78);
const INK: Color32 = Color32::from_rgb(112, 72, 200);

fn to_pos(v: bevy::math::Vec2) -> Pos2 {
    pos2(v.x, v.y)
}

fn to_rect(r: bevy::math::Rect) -> Rect {
    Rect::from_min_max(to_pos(r.min), to_pos(r.max))
}

pub fn overlay(mut contexts: EguiContexts, mut pilot: ResMut<Pilot>, mut cad: ResMut<Cad>, vi: Res<ViewInfo>, mut kernel: NonSendMut<KernelRes>) -> Result {
    let chatting = {
        let c = super::super::chat();
        c.busy() && pilot.cfg.chat && pilot.cfg.speed > 0
    };
    pilot.chats(chatting);
    if cad.home || cad.lent || !(pilot.showing() || chatting) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let area = match cad.ai.sheet.filter(|_| cad.in_drawing) {
        Some(s) => to_rect(s.3),
        None => to_rect(vi.viewport),
    };
    if area.width() < 120.0 || area.height() < 120.0 {
        return Ok(());
    }
    if chatting && !pilot.showing() {
        pilot.who = super::super::assistant();
    }
    covers(&ctx, &pilot, &cad, area);
    numbers(&ctx, &pilot, &cad, &vi, area);
    pointer(&ctx, &pilot, area);
    bar(&ctx, &mut pilot, &mut cad, &mut kernel.0, area, chatting);
    Ok(())
}

fn layer(ctx: &egui::Context, name: &str) -> egui::Painter {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new(name)))
}

/// The views of a sheet that are still to come are under white paper.
fn covers(ctx: &egui::Context, pilot: &Pilot, cad: &Cad, area: Rect) {
    let Some((What::Views(list), s)) = pilot.show().map(|s| (&s.what, s)) else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("ai_covers"))).with_clip_rect(area);
    let p = crate::theme::keep(&p, area);
    let each = s.total / list.len() as f32;
    for (n, id) in list.iter().enumerate() {
        let Some((_, r)) = cad.ai.sheet_views.iter().find(|v| v.0 == *id) else { continue };
        // Uncovered when the pointer is there.
        let seen = ((s.t - each * (n as f32 + 0.55)) / (each * 0.45)).clamp(0.0, 1.0);
        let r = to_rect(*r);
        if seen < 1.0 {
            p.rect_filled(r.expand(1.0), 0.0, Color32::WHITE.gamma_multiply(1.0 - seen));
        }
        if seen > 0.0 || s.t >= each * n as f32 {
            p.rect_stroke(r.expand(4.0), 3.0, Stroke::new(1.5, INK.gamma_multiply(1.0 - seen)), StrokeKind::Outside);
        }
    }
}

/// The values of the dimensions of a sketch that is being drawn.
fn numbers(ctx: &egui::Context, pilot: &Pilot, cad: &Cad, vi: &ViewInfo, area: Rect) {
    let Some((What::Sketch { id, dims, .. }, s)) = pilot.show().map(|s| (&s.what, s)) else { return };
    let (Some(sk), Some(f)) = (cad.doc.sketch(*id), cad.out.frames.get(id)) else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("vp_overlay"))).with_clip_rect(area);
    for (i, _) in dims.iter().filter(|d| d.1 <= s.t) {
        let Some(c) = sk.constraints.get(*i) else { continue };
        let Some(d) = crate::scene::dim_geometry(sk, &c.kind, c.label) else { continue };
        let at = to_pos(vi.to_screen_d(f.to_world(d.text_pos)));
        let words = p.layout_no_wrap(d.text, FontId::proportional(13.0), Color32::from_rgb(20, 30, 60));
        let r = Rect::from_center_size(at, words.size() + vec2(8.0, 2.0));
        p.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 225));
        p.galley(r.min + vec2(4.0, 1.0), words, Color32::BLACK);
    }
}

/// An arrow as of a mouse, its tip at `at`.
fn arrow(p: &egui::Painter, at: Pos2, fade: f32) {
    // The outline of the arrow, for a height of 1.
    const SHAPE: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 0.86), (0.21, 0.67), (0.35, 1.0), (0.50, 0.935), (0.365, 0.62), (0.64, 0.62)];
    let size = 23.0;
    let to = |o: Vec2| SHAPE.map(|(x, y)| at + vec2(x, y) * size + o);
    let fill = |pts: [Pos2; 7], c: Color32| {
        // Not convex: in three pieces that are.
        for k in [&[0usize, 1, 2, 5, 6][..], &[2, 3, 4, 5]] {
            p.add(egui::Shape::convex_polygon(k.iter().map(|i| pts[*i]).collect(), c, Stroke::NONE));
        }
    };
    fill(to(vec2(1.5, 2.5)), Color32::from_black_alpha((60.0 * fade) as u8));
    p.add(egui::Shape::closed_line(to(Vec2::ZERO).to_vec(), Stroke::new(3.6, Color32::WHITE.gamma_multiply(fade))));
    fill(to(Vec2::ZERO), INK.gamma_multiply(fade));
}

fn pointer(ctx: &egui::Context, pilot: &Pilot, area: Rect) {
    let Some(at) = pilot.at.map(to_pos) else { return };
    let p = layer(ctx, "ai_pointer");
    let p = crate::theme::keep(&p, ctx.viewport_rect());
    let rest = (pilot.clock - pilot.busy_at) as f32;
    let fade = if pilot.job.is_some() || pilot.paused { 1.0 } else { (IDLE as f32 - rest).clamp(0.0, 1.0) };
    if fade <= 0.0 {
        return;
    }
    let inside = pilot.place.as_ref().is_some_and(|p| p.in_view());
    // Out of sight: where it is, at the edge of the view.
    let room = area.shrink(26.0);
    let shown = if inside && !area.contains(at) { pos2(at.x.clamp(room.left(), room.right()), at.y.clamp(room.top() + 60.0, room.bottom())) } else { at };
    for (place, t) in &pilot.ripples {
        if pilot.place.as_ref() == Some(place) && shown == at {
            let k = t / 0.55;
            p.circle_stroke(at, 5.0 + 20.0 * k, Stroke::new(2.5 * (1.0 - k) + 0.5, INK.gamma_multiply((1.0 - k) * fade)));
        }
    }
    let corner = if shown != at {
        // A wedge that points at it.
        let d = (at - shown).normalized();
        let n = vec2(-d.y, d.x);
        p.add(egui::Shape::convex_polygon(vec![shown + d * 15.0, shown - d * 5.0 + n * 10.0, shown - d * 5.0 - n * 10.0], INK.gamma_multiply(fade), Stroke::new(2.0, Color32::WHITE.gamma_multiply(fade))));
        shown + vec2(if shown.x > area.center().x { -14.0 } else { 14.0 }, 14.0)
    } else {
        arrow(&p, at, fade);
        at + vec2(17.0, 21.0)
    };
    // Who it is, and the command.
    let who = p.layout_no_wrap(pilot.who.clone(), FontId::proportional(12.5), Color32::WHITE.gamma_multiply(fade));
    let what = (!pilot.words.is_empty()).then(|| p.layout_no_wrap(pilot.words.clone(), FontId::proportional(12.5), Color32::from_rgb(40, 34, 60).gamma_multiply(fade)));
    let (a, b) = (who.size(), what.as_ref().map_or(Vec2::ZERO, |g| g.size() + vec2(14.0, 0.0)));
    let size = vec2(a.x + 14.0 + b.x, a.y + 6.0);
    let screen = ctx.viewport_rect().shrink(4.0);
    let mut min = corner;
    if min.x + size.x > screen.right() {
        min.x = corner.x - size.x - 20.0;
    }
    min.y = min.y.min(screen.bottom() - size.y);
    let r = Rect::from_min_size(min, size);
    p.rect_filled(r.translate(vec2(0.0, 1.5)), 7.0, Color32::from_black_alpha((45.0 * fade) as u8));
    p.rect(r, 7.0, Color32::from_rgb(246, 243, 253).gamma_multiply(fade), Stroke::new(1.0, INK.gamma_multiply(fade)), StrokeKind::Inside);
    let left = Rect::from_min_size(r.min, vec2(a.x + 14.0, size.y));
    p.rect_filled(left, if what.is_some() { egui::CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 } } else { egui::CornerRadius::same(7) }, INK.gamma_multiply(fade));
    p.galley(left.min + vec2(7.0, 3.0), who, Color32::WHITE);
    if let Some(g) = what {
        p.galley(pos2(left.right() + 7.0, r.top() + 3.0), g, Color32::BLACK);
    }
}

fn bar(ctx: &egui::Context, pilot: &mut Pilot, cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, area: Rect, chatting: bool) {
    let working = pilot.job.is_some();
    let top = if cad.in_drawing { 10.0 } else { 46.0 };
    egui::Area::new("ai_bar".into()).pivot(Align2::CENTER_TOP).fixed_pos(pos2(area.center().x, area.top() + top)).order(egui::Order::Middle).show(ctx, |ui| {
        let line = Color32::from_rgb(200, 192, 222);
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(252, 251, 255, 242)).corner_radius(6).stroke(Stroke::new(1.0, line)).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // A dot that beats while it works.
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), egui::Sense::hover());
                let beat = if (working || chatting) && !pilot.paused { 0.5 + 0.5 * (pilot.clock * 4.0).sin() as f32 } else { 0.0 };
                let dot = if pilot.paused { Color32::from_rgb(214, 140, 20) } else { INK };
                ui.painter().circle_filled(r.center(), 3.5 + beat, dot);
                let words = if pilot.paused {
                    "Paused: the model is yours".to_string()
                } else if working {
                    pilot.words.clone()
                } else if chatting {
                    "Thinking".into()
                } else {
                    "Done".into()
                };
                ui.label(egui::RichText::new(&pilot.who).strong().color(INK));
                ui.add_sized(vec2(if pilot.paused { 200.0 } else { 150.0 }, 18.0), egui::Label::new(egui::RichText::new(words).color(Color32::from_rgb(50, 46, 64))).truncate());
                let on = pilot.follows();
                let b = |t: &str, on: bool| {
                    let c = if on { Color32::WHITE } else { Color32::from_rgb(50, 46, 64) };
                    egui::Button::new(egui::RichText::new(t).color(c)).fill(if on { INK } else { Color32::WHITE }).stroke(Stroke::new(1.0, if on { INK } else { line })).corner_radius(4).min_size(vec2(0.0, 22.0))
                };
                let tip = if on { "The view follows what the AI does. Click, or turn the view yourself, to look where you want." } else { "Let the view follow what the AI does." };
                if ui.add(b(&format!("Follow {}", pilot.who), on)).on_hover_text(tip).clicked() {
                    pilot.set_follow(!on);
                }
                if pilot.paused {
                    if ui.add(b("Continue", true)).on_hover_text("The AI goes on, and is told what you changed.").clicked() {
                        pilot.resume(cad);
                    }
                } else if ui.add(b("Pause", false)).on_hover_text("Work on the model yourself; the AI waits until you let it go on.").clicked() {
                    pilot.pause(cad);
                }
                if ui.add(b("Stop", false)).on_hover_text("End it. The command that is under way is not done.").clicked() {
                    pilot.stop(cad, kernel);
                }
                let r = ui.add(b(&speed_name(pilot.cfg.speed), false)).on_hover_text("How fast it is acted out");
                egui::Popup::menu(&r).show(|ui| {
                    for n in SPEEDS {
                        if ui.selectable_label(pilot.cfg.speed == n, speed_name(n)).clicked() {
                            pilot.set_speed(n);
                            ui.close();
                        }
                    }
                });
            });
        });
    });
}
