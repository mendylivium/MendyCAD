//! Tablet mode: fingers on a touch screen, mostly the browser on a tablet.
//! Bigger controls, a touch toolbar (the keys a tablet has not), a number pad
//! for the fields, and a magnifier over the finger while it aims or drags
//! (see `touch` for what the fingers do).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::{self, Color32, Stroke, vec2};

use crate::camera::CadCamera;
use crate::state::Cad;
use crate::view::ViewInfo;

static ON: AtomicBool = AtomicBool::new(false);
/// The sticky Ctrl of the toolbar.
static CTRL: AtomicBool = AtomicBool::new(false);
/// Keys the toolbar pressed, for the next frame; and those to let go of.
static KEYS: Mutex<(Vec<Vec<KeyCode>>, Vec<KeyCode>)> = Mutex::new((vec![], vec![]));
/// What the number pad typed, for the field that has the focus.
static TYPED: Mutex<Vec<egui::Event>> = Mutex::new(vec![]);
/// The screen keyboard was asked for in place of the number pad.
static SOFT: AtomicBool = AtomicBool::new(false);

/// How much larger the magnifier shows.
const ZOOM: f32 = 2.5;
/// Its size on screen.
const LENS: f32 = 150.0;

/// Tablet mode is on.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn wanted() -> bool {
    match crate::prefs::get().tablet {
        1 => true,
        2 => false,
        _ => crate::platform::coarse() || std::env::var("MENDY_TABLET").is_ok_and(|v| v == "1"),
    }
}

/// Keys of the toolbar: pressed in this frame, let go of in the next, as a
/// keyboard would. Runs before the shortcuts.
pub fn keys(mut keys: ResMut<ButtonInput<KeyCode>>, time: Res<Time>, mut last: Local<f64>) {
    // The pointer may change (a mouse plugged in): looked at now and then.
    let t = time.elapsed_secs_f64();
    if t - *last > 0.5 {
        *last = t;
        ON.store(wanted(), Ordering::Relaxed);
    }
    let mut k = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    for key in std::mem::take(&mut k.1) {
        keys.release(key);
    }
    if !k.0.is_empty() {
        let combo = k.0.remove(0);
        for key in &combo {
            keys.press(*key);
        }
        k.1 = combo;
    }
    let mut held = CTRL_HELD.lock().unwrap_or_else(|e| e.into_inner());
    if CTRL.load(Ordering::Relaxed) && on() {
        keys.press(KeyCode::ControlLeft);
        *held = true;
    } else if std::mem::take(&mut *held) && !k.1.contains(&KeyCode::ControlLeft) {
        keys.release(KeyCode::ControlLeft);
    }
}

/// The sticky Ctrl holds the key down (and is to let go of it).
static CTRL_HELD: Mutex<bool> = Mutex::new(false);

fn press(combo: &[KeyCode]) {
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).0.push(combo.to_vec());
}

/// At the start of the UI's frame: the style, what the number pad typed,
/// the toolbar and the pad. `lens`: where the magnifier looks.
pub fn frame(ctx: &egui::Context, cad: &mut Cad, viewport: Rect, lens: Option<Vec2>, toolbar: bool) {
    style(ctx);
    let typed = std::mem::take(&mut *TYPED.lock().unwrap_or_else(|e| e.into_inner()));
    if !typed.is_empty() {
        ctx.input_mut(|i| i.events.extend(typed));
    }
    if !on() {
        CTRL.store(false, Ordering::Relaxed);
        return;
    }
    let vp = egui::Rect::from_min_max(egui::pos2(viewport.min.x, viewport.min.y), egui::pos2(viewport.max.x, viewport.max.y));
    if let Some(c) = lens {
        ring(ctx, lens_rect(c, viewport));
    }
    if toolbar && vp.width() > 100.0 {
        bar(ctx, cad, vp);
    }
    pad(ctx);
}

/// Bigger targets for fingers; the style as it was when it is off again.
fn style(ctx: &egui::Context) {
    static WAS: Mutex<Option<egui::style::Spacing>> = Mutex::new(None);
    let mut was = WAS.lock().unwrap_or_else(|e| e.into_inner());
    if on() && was.is_none() {
        *was = Some(ctx.global_style().spacing.clone());
        // A finger taps less on the spot, and slower, than a mouse clicks.
        ctx.options_mut(|o| {
            o.input_options.max_click_dist = 12.0;
            o.input_options.max_double_click_delay = 0.5;
        });
        ctx.all_styles_mut(|s| {
            let sp = &mut s.spacing;
            sp.interact_size.y = sp.interact_size.y.max(30.0);
            sp.button_padding = vec2(sp.button_padding.x.max(10.0), sp.button_padding.y.max(6.0));
            sp.item_spacing = vec2(sp.item_spacing.x.max(8.0), sp.item_spacing.y.max(6.0));
            sp.icon_width = sp.icon_width.max(20.0);
            sp.scroll.bar_width = sp.scroll.bar_width.max(14.0);
        });
    } else if !on() {
        if let Some(sp) = was.take() {
            ctx.all_styles_mut(|s| s.spacing = sp.clone());
            ctx.options_mut(|o| {
                let d = egui::InputOptions::default();
                o.input_options.max_click_dist = d.max_click_dist;
                o.input_options.max_double_click_delay = d.max_double_click_delay;
            });
        }
    }
}

/// Where the magnifier is: above the finger, or beside it near the top.
pub fn lens_rect(c: Vec2, vp: Rect) -> Rect {
    let half = LENS * 0.5;
    let gap = 60.0;
    let mut center = Vec2::new(c.x, c.y - gap - half);
    if center.y - half < vp.min.y {
        center = Vec2::new(c.x - gap - half, c.y);
        if center.x - half < vp.min.x {
            center.x = c.x + gap + half;
        }
    }
    center.x = center.x.clamp(vp.min.x + half, (vp.max.x - half).max(vp.min.x + half));
    center.y = center.y.clamp(vp.min.y + half, (vp.max.y - half).max(vp.min.y + half));
    Rect::from_center_size(center, Vec2::splat(LENS))
}

fn ring(ctx: &egui::Context, r: Rect) {
    let r = egui::Rect::from_min_max(egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.max.y));
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tablet_lens")));
    p.rect_stroke(r, 4.0, Stroke::new(2.0, Color32::from_rgb(60, 64, 72)), egui::StrokeKind::Outside);
    let c = r.center();
    let ink = Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 30, 30, 200));
    p.line_segment([c - vec2(10.0, 0.0), c - vec2(3.0, 0.0)], ink);
    p.line_segment([c + vec2(3.0, 0.0), c + vec2(10.0, 0.0)], ink);
    p.line_segment([c - vec2(0.0, 10.0), c - vec2(0.0, 3.0)], ink);
    p.line_segment([c + vec2(0.0, 3.0), c + vec2(0.0, 10.0)], ink);
}

/// The keys a tablet has not, at the foot of the graphics area.
fn bar(ctx: &egui::Context, cad: &mut Cad, vp: egui::Rect) {
    let open = cad.pm.is_some() || cad.sketch.is_some();
    egui::Area::new(egui::Id::new("tablet_bar")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(egui::pos2(vp.center().x, vp.max.y - 10.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(6.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                let big = |ui: &mut egui::Ui, t: &str, tip: &str| ui.add(egui::Button::new(egui::RichText::new(t).size(15.0)).min_size(vec2(52.0, 40.0))).on_hover_text(tip).clicked();
                if big(ui, "Esc", "Cancel: ends the tool or the command, or clears the selection") {
                    press(&[KeyCode::Escape]);
                }
                if open && big(ui, "OK", "Accept the command, or leave the sketch keeping it") {
                    if cad.pm.is_some() {
                        crate::commands::ok_pm(cad);
                    } else {
                        crate::commands::exit_sketch(cad, true);
                    }
                }
                ui.separator();
                if big(ui, "Undo", "Undo (Ctrl+Z)") {
                    press(&[KeyCode::ControlLeft, KeyCode::KeyZ]);
                }
                if big(ui, "Redo", "Redo (Ctrl+Y)") {
                    press(&[KeyCode::ControlLeft, KeyCode::KeyY]);
                }
                if big(ui, "Delete", "Delete what is selected") {
                    press(&[KeyCode::Delete]);
                }
                ui.separator();
                if big(ui, "Fit", "Zoom to Fit (F)") {
                    press(&[KeyCode::KeyF]);
                }
                if big(ui, "Normal To", "Look straight at the selected face or plane, or the sketch (Ctrl+8)") {
                    press(&[KeyCode::ControlLeft, KeyCode::Digit8]);
                }
                let ctrl = CTRL.load(Ordering::Relaxed);
                let r = ui.add(egui::Button::new(egui::RichText::new("Ctrl").size(15.0)).min_size(vec2(52.0, 40.0)).selected(ctrl)).on_hover_text("Held down until tapped again: taps add to the selection");
                if r.clicked() {
                    CTRL.store(!ctrl, Ordering::Relaxed);
                }
                if crate::platform::WEB && big(ui, "Full Screen", "Full screen on or off") {
                    crate::platform::with_host(|h| (h.fullscreen)());
                }
            });
        });
    });
}

/// A number pad for the field being typed in, in place of the screen
/// keyboard; ABC brings that one up for text.
fn pad(ctx: &egui::Context) {
    let id = egui::Id::new("tablet_pad");
    let typing = ctx.egui_wants_keyboard_input();
    let soft = SOFT.load(Ordering::Relaxed);
    if !typing {
        SOFT.store(false, Ordering::Relaxed);
    }
    crate::platform::with_host(|h| (h.soft_keyboard)(!typing || soft));
    // A tap on the pad leaves the field its focus.
    let over_pad = ctx.data(|d| d.get_temp::<egui::Rect>(id)).zip(ctx.pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p));
    ctx.options_mut(|o| o.input_options.surrender_focus_on = if typing && over_pad && !soft { egui::SurrenderFocusOn::Never } else { egui::SurrenderFocusOn::Clicks });
    if !typing || soft {
        ctx.data_mut(|d| d.remove::<egui::Rect>(id));
        return;
    }
    let screen = ctx.content_rect();
    let shown = egui::Area::new(id).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_BOTTOM).fixed_pos(egui::pos2(screen.max.x - 12.0, screen.max.y - 40.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(6.0).show(ui, |ui| {
            let mut out: Vec<egui::Event> = vec![];
            let key = |k: egui::Key| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::default() };
            let rows: [[&str; 4]; 5] = [["7", "8", "9", "Back"], ["4", "5", "6", "("], ["1", "2", "3", ")"], ["0", ".", "-", "+"], ["*", "/", "ABC", "Enter"]];
            egui::Grid::new("tablet_pad_keys").spacing(vec2(5.0, 5.0)).show(ui, |ui| {
                for row in rows {
                    for t in row {
                        let wide = t.len() > 2;
                        if ui.add(egui::Button::new(egui::RichText::new(t).size(if wide { 13.0 } else { 18.0 })).min_size(vec2(50.0, 42.0))).clicked() {
                            match t {
                                "Back" => out.push(key(egui::Key::Backspace)),
                                "Enter" => out.push(key(egui::Key::Enter)),
                                "ABC" => SOFT.store(true, Ordering::Relaxed),
                                _ => out.push(egui::Event::Text(t.to_string())),
                            }
                        }
                    }
                    ui.end_row();
                }
            });
            if !out.is_empty() {
                TYPED.lock().unwrap_or_else(|e| e.into_inner()).extend(out);
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, shown.response.rect));
}

/// The magnifier: a second view of the model, larger, around the cursor.
#[derive(Component)]
pub struct Lens;

pub fn spawn_lens(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        // A clear would wipe the whole window, not only its part: the
        // background of the view, behind all, fills it instead.
        Camera { order: 1, is_active: false, clear_color: ClearColorConfig::None, ..default() },
        Projection::Orthographic(OrthographicProjection { near: 0.0, far: crate::camera::BACKOFF * 2.0, scaling_mode: bevy::camera::ScalingMode::WindowSize, scale: 1.0, ..OrthographicProjection::default_3d() }),
        Msaa::Sample4,
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::render::view::DebandDither::Disabled,
        Transform::default(),
        Lens,
    ));
}

/// Follows the finger with the magnifier, and turns it off when it is lifted.
#[allow(clippy::type_complexity)]
pub fn lens(nav: Res<crate::touch::TouchNav>, vi: Res<ViewInfo>, window: Single<&Window, With<PrimaryWindow>>, main: Query<&Msaa, (With<CadCamera>, Without<Lens>)>, mut q: Query<(&mut Camera, &mut Projection, &mut Transform, &mut Msaa), With<Lens>>) {
    let Ok((mut cam, mut proj, mut tf, mut msaa)) = q.single_mut() else { return };
    let Some(c) = nav.lens.filter(|_| on() && vi.viewport.width() > LENS) else {
        if cam.is_active {
            cam.is_active = false;
        }
        return;
    };
    let r = lens_rect(c, vi.viewport);
    let sf = window.scale_factor();
    let pos = UVec2::new((r.min.x * sf).max(0.0) as u32, (r.min.y * sf).max(0.0) as u32);
    let mut size = UVec2::splat((LENS * sf) as u32);
    size.x = size.x.min(window.physical_width().saturating_sub(pos.x)).max(1);
    size.y = size.y.min(window.physical_height().saturating_sub(pos.y)).max(1);
    cam.viewport = Some(Viewport { physical_position: pos, physical_size: size, ..default() });
    cam.is_active = true;
    if let Ok(m) = main.single() {
        if *msaa != *m {
            *msaa = *m;
        }
    }
    let (o, d) = vi.ray(c);
    match vi.eye {
        Some(e) => {
            let eye = vi.target - vi.forward() * e;
            *tf = Transform::from_translation(eye).looking_to(d.normalize(), vi.up());
            *proj = Projection::Perspective(PerspectiveProjection { fov: 2.0 * (LENS * vi.scale / (ZOOM * 2.0 * e)).atan(), aspect_ratio: 1.0, near: e * 0.02, far: e * 60.0, ..default() });
        }
        None => {
            *tf = Transform::from_translation(o - vi.forward() * crate::camera::BACKOFF).with_rotation(vi.rot);
            match &mut *proj {
                Projection::Orthographic(p) => p.scale = vi.scale / ZOOM,
                p => *p = Projection::Orthographic(OrthographicProjection { near: 0.0, far: crate::camera::BACKOFF * 2.0, scaling_mode: bevy::camera::ScalingMode::WindowSize, scale: vi.scale / ZOOM, ..OrthographicProjection::default_3d() }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_magnifier_stays_in_the_graphics_area_and_off_the_finger() {
        let vp = Rect::new(0.0, 0.0, 800.0, 600.0);
        let r = lens_rect(Vec2::new(400.0, 400.0), vp);
        assert!(r.max.y < 400.0, "above the finger: {r:?}");
        // Near the top: beside it.
        let r = lens_rect(Vec2::new(400.0, 50.0), vp);
        assert!(!r.contains(Vec2::new(400.0, 50.0)) && r.min.y >= 0.0, "{r:?}");
        // Near the top left corner: to the right.
        let r = lens_rect(Vec2::new(20.0, 30.0), vp);
        assert!(r.min.x > 20.0 && r.min.x >= 0.0, "{r:?}");
    }
}
