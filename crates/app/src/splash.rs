//! What is seen while the program starts: until the shaders of the interface
//! and of the 3D view are compiled, those would appear one by one.

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp};
use bevy_egui::egui::{self, Color32, FontId, Rect as ERect, pos2, vec2};

use crate::camera::CadCamera;
use crate::state::Cad;

/// Shown from the very first frame, before anything can be drawn.
pub const BACK: [u8; 3] = [240, 242, 246];
/// Long enough to be seen, rather than to flash by.
const LEAST: f32 = 0.9;
/// The desktop's card, a little longer: it is there to be seen.
const LEAST_CARD: f32 = 1.5;
const FADE: f32 = 0.3;
/// Something never finished: show what there is.
const MOST: f32 = 12.0;

static COMPILED: AtomicBool = AtomicBool::new(false);

/// On the desktop the splash is a box of its own, as in SolidWorks: a small
/// window without a frame, in the middle of the screen, that then grows into
/// the program. The browser draws over the page.
pub const CARD: bool = !crate::platform::WEB;
/// The box as designed (logical pixels); it is drawn to the window's size,
/// with the same proportions and all in it to the same scale.
pub const BOX: (f32, f32) = (680.0, 380.0);
/// The program's window after it.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub const MAIN: (f32, f32) = (1600.0, 950.0);
/// Of the ad: the background and its grid.
pub const INK: Color32 = Color32::from_rgb(20, 26, 34);
const GRID: Color32 = Color32::from_rgb(28, 35, 45);
/// The models with their glow, one of them each start: the right part of
/// the box, from x = 300. Seen in Mendy CAD itself, with what is inside
/// showing: a jet engine cut open, and the rotary engine, the manual
/// transmission and the jeepney's diesel of the showcases, see-through.
#[cfg(not(target_arch = "wasm32"))]
const MODELS: [&[u8]; 4] = [
    include_bytes!("../assets/splash_model.png"),
    include_bytes!("../assets/splash_rotary.png"),
    include_bytes!("../assets/splash_transmission.png"),
    include_bytes!("../assets/splash_jeepney.png"),
];
/// The browser has no box.
#[cfg(target_arch = "wasm32")]
const MODELS: [&[u8]; 1] = [include_bytes!("../assets/splash_model.png")];

/// Any number, another each time. (Not the clock's: that of Windows goes by
/// 100 nanoseconds, so a remainder of it was the same at every start.)
fn any() -> usize {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as usize
}

/// The model of this start.
fn model() -> &'static [u8] {
    static PICK: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let i = *PICK.get_or_init(|| {
        // The browser's clock is not this one.
        if MODELS.len() == 1 {
            return 0;
        }
        // MENDY_SPLASH_MODEL=<0..3> for a given one.
        let given = std::env::var("MENDY_SPLASH_MODEL").ok().and_then(|v| v.parse::<usize>().ok());
        given.unwrap_or_else(any) % MODELS.len()
    });
    MODELS[i]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// The interface cannot be drawn yet.
    Interface,
    /// It covers the 3D view, which is drawn for the first time.
    View,
    Wait,
    Fade,
    Done,
}

#[derive(Resource)]
pub struct Splash {
    pub stage: Stage,
    frames: u32,
    /// Frames in a row with nothing left to compile.
    calm: u32,
    /// Since the stage began, and since the splash can be seen.
    time: f32,
    seen: f32,
    total: f32,
    bar: f32,
}

impl Default for Splash {
    fn default() -> Self {
        Splash { stage: Stage::Interface, frames: 0, calm: 0, time: 0.0, seen: 0.0, total: 0.0, bar: 0.0 }
    }
}

impl Splash {
    /// Nothing but the splash is shown.
    pub fn covers(&self) -> bool {
        self.stage < Stage::Fade
    }

    fn to(&mut self, s: Stage) {
        self.stage = s;
        self.time = 0.0;
        self.calm = 0;
        self.frames = 0;
    }

    /// One frame later. `compiled`: the graphics has nothing left to do.
    fn step(&mut self, dt: f32, compiled: bool, busy: bool) {
        self.frames += 1;
        self.time += dt;
        self.total += dt;
        self.calm = if compiled && self.frames > 5 { self.calm + 1 } else { 0 };
        if self.stage > Stage::Interface {
            self.seen += dt;
        }
        let ready = self.calm >= 4 || self.total > MOST;
        match self.stage {
            Stage::Interface if ready => self.to(Stage::View),
            Stage::View if ready => self.to(Stage::Wait),
            Stage::Wait if ((self.seen >= if CARD { LEAST_CARD } else { LEAST } && !busy) || self.total > MOST) && self.total >= hold() => self.to(Stage::Fade),
            Stage::Fade if self.time >= FADE => self.to(Stage::Done),
            _ => {}
        }
        let goal = match self.stage {
            Stage::Interface => 0.15,
            Stage::View => 0.85,
            Stage::Wait => 0.95,
            _ => 1.0,
        };
        // The graphics can take seconds: slowly, so that it keeps moving.
        let pace = if self.stage == Stage::View { 0.9 } else { 7.0 };
        self.bar += (goal - self.bar) * (dt * pace).min(1.0);
    }
}

/// For testing: MENDY_SPLASH_HOLD=<seconds> keeps the splash that long.
fn hold() -> f32 {
    if cfg!(test) {
        return 0.0;
    }
    static HOLD: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *HOLD.get_or_init(|| std::env::var("MENDY_SPLASH_HOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0))
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Splash>().add_systems(Update, (advance, size_window));
    if let Some(r) = app.get_sub_app_mut(RenderApp) {
        r.add_systems(Render, probe);
    }
}

fn probe(cache: Res<PipelineCache>) {
    COMPILED.store(cache.waiting_pipelines().next().is_none(), Ordering::Relaxed);
}

fn advance(mut splash: ResMut<Splash>, cad: Res<Cad>, time: Res<Time<Real>>, mut cam: Query<(Entity, Option<&RenderLayers>, &mut Camera), With<CadCamera>>, mut commands: Commands, mut redraw: MessageWriter<bevy::window::RequestRedraw>) {
    if splash.stage != Stage::Done {
        // A slow frame must not skip what comes next.
        splash.step(time.delta_secs().min(0.1), COMPILED.load(Ordering::Relaxed), cad.needs_rebuild);
        redraw.write(bevy::window::RequestRedraw);
    }
    // Without a document, and before the interface covers it, there is no 3D.
    let show = matches!(splash.stage, Stage::View | Stage::Wait) || (splash.stage >= Stage::Fade && !cad.home);
    let Ok((e, layers, mut camera)) = cam.single_mut() else { return };
    // The start page covers the window: no 3D to draw at all, which was a
    // good part of what the program did while it waited there.
    let active = !(splash.stage == Stage::Done && cad.home);
    if camera.is_active != active {
        camera.is_active = active;
    }
    if layers.is_none_or(|l| *l != RenderLayers::none()) != show {
        commands.entity(e).insert(if !show { RenderLayers::none() } else { RenderLayers::default() });
    }
}

/// The background, as opaque as this. The screen mixes light, not the numbers
/// that stand for it; taken as such, it would turn darker in between.
fn veil(alpha: f32) -> Color32 {
    let part = |c: u8| {
        let l = Color::srgb_u8(c, c, c).to_linear().red * alpha;
        (Color::linear_rgb(l, l, l).to_srgba().red * 255.0).round() as u8
    };
    Color32::from_rgba_premultiplied(part(BACK[0]), part(BACK[1]), part(BACK[2]), (alpha * 255.0).round() as u8)
}

/// Once the splash is gone, the size of the program. Through winit, as when
/// the user resizes it, so that all that is drawn follows.
#[cfg_attr(target_arch = "wasm32", allow(unused_variables, unused_mut))]
fn size_window(splash: Res<Splash>, window: Query<Entity, With<bevy::window::PrimaryWindow>>, mut clear: ResMut<ClearColor>, mut done: Local<bool>, _main: bevy::ecs::system::NonSendMarker) {
    if !CARD || *done || splash.stage < Stage::Fade {
        return;
    }
    let Ok(e) = window.single() else { return };
    #[cfg(not(target_arch = "wasm32"))]
    bevy::winit::WINIT_WINDOWS.with(|all| {
        let Ok(all) = all.try_borrow() else { return };
        let Some(w) = all.get_window(e) else { return };
        *done = true;
        clear.0 = Color::srgb_u8(BACK[0], BACK[1], BACK[2]);
        let (width, height) = MAIN;
        let monitor = w.current_monitor();
        // A screen that it does not fit: all of it, as before.
        let fits = monitor.as_ref().is_none_or(|m| {
            let s = m.size().to_logical::<f64>(m.scale_factor());
            // (A Mac keeps its menu and the Dock before the window.)
            let bars = if crate::mac::MAC { 220.0 } else { 50.0 };
            s.width >= width as f64 + 100.0 && s.height >= height as f64 + bars
        });
        // Where a window cannot be moved (Wayland), the program would grow
        // from where the box was, off the screen: all of the screen then.
        let movable = w.outer_position().is_ok();
        if !fits || !movable {
            w.set_maximized(true);
            return;
        }
        let _ = w.request_inner_size(winit::dpi::LogicalSize::new(width, height));
        if let Some(m) = monitor {
            let (ms, mp, k) = (m.size(), m.position(), m.scale_factor());
            let (pw, ph) = ((width as f64 * k) as i32, (height as f64 * k) as i32);
            w.set_outer_position(winit::dpi::PhysicalPosition::new(mp.x + (ms.width as i32 - pw) / 2, mp.y + (ms.height as i32 - ph) / 2));
        }
    });
}

/// The box in the window: as big as fits, its proportions kept; and how many
/// window pixels one designed pixel is.
fn box_rect(ctx: &egui::Context) -> (ERect, f32) {
    let area = ctx.viewport_rect();
    let k = (area.width() / BOX.0).min(area.height() / BOX.1).max(0.01);
    (ERect::from_center_size(area.center(), vec2(BOX.0, BOX.1) * k), k)
}

/// Where the 3D view is drawn while the box is shown: under it, which hides
/// it (it is drawn so that its shaders are ready).
pub fn hidden_view(ctx: &egui::Context) -> ERect {
    box_rect(ctx).0.shrink(8.0)
}

/// A picture made once; white keeps only the shape (for the banner).
fn texture(ctx: &egui::Context, name: &str, png: &[u8], white: bool) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("splash_picture", name));
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (mut data, size) = crate::home::decode(png)?;
    if white {
        data.chunks_exact_mut(4).for_each(|p| p[..3].copy_from_slice(&[236, 240, 245]));
    }
    let t = ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &data), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// The box: the ad's dark grid, the banner, the model, and how far the start
/// is. All in designed pixels times `k`, so that it looks the same at any size.
fn card(ctx: &egui::Context, part: f32, text: &str) {
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::new("splash"));
    // In its own colors, whatever the theme.
    let painter = crate::theme::keep(&ctx.layer_painter(layer), ctx.viewport_rect());
    // Around the box, if the window is not of its proportions.
    painter.rect_filled(ctx.viewport_rect(), 0.0, INK);
    let (b, k) = box_rect(ctx);
    let at = |x: f32, y: f32| b.min + vec2(x, y) * k;
    let grid = crate::theme::keep(&painter, b);
    let line = egui::Stroke::new(k.max(1.0), GRID);
    for i in 1..(BOX.0 / 52.0).ceil() as i32 {
        grid.line_segment([at(i as f32 * 52.0, 0.0), at(i as f32 * 52.0, BOX.1)], line);
    }
    for i in 1..(BOX.1 / 52.0).ceil() as i32 {
        grid.line_segment([at(0.0, i as f32 * 52.0), at(BOX.0, i as f32 * 52.0)], line);
    }
    let uv = ERect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some(t) = texture(ctx, "model", model(), false) {
        grid.image(t.id(), ERect::from_min_max(at(300.0, 0.0), at(680.0, 380.0)), uv, Color32::WHITE);
    }
    let mut below = 150.0;
    if let Some(t) = texture(ctx, "banner", crate::home::BANNER, true) {
        let s = t.size_vec2();
        let h = 270.0 * s.y / s.x;
        painter.image(t.id(), ERect::from_min_max(at(36.0, 150.0), at(306.0, 150.0 + h)), uv, Color32::WHITE);
        below = 150.0 + h + 14.0;
    }
    let font = |size: f32| FontId::proportional(size * k);
    painter.text(at(36.0, below), egui::Align2::LEFT_TOP, "Design freely. Build precisely.", font(14.0), Color32::from_rgb(160, 170, 186));
    painter.text(at(36.0, BOX.1 - 66.0), egui::Align2::LEFT_TOP, format!("Version {}", env!("CARGO_PKG_VERSION")), font(12.0), Color32::from_rgb(140, 150, 166));
    painter.text(at(36.0, BOX.1 - 46.0), egui::Align2::LEFT_TOP, text, font(13.0), Color32::from_rgb(195, 202, 214));
    let track = ERect::from_min_max(at(36.0, BOX.1 - 24.0), at(BOX.0 - 36.0, BOX.1 - 21.0));
    painter.rect_filled(track, 0.0, Color32::from_rgb(40, 50, 64));
    let mut done = track;
    done.set_width(track.width() * part.clamp(0.03, 1.0));
    painter.rect_filled(done, 0.0, Color32::from_rgb(30, 136, 229));
}

/// Over everything while it fades, instead of everything before.
pub fn draw(ctx: &egui::Context, splash: &Splash, loading: Option<&crate::state::Loading>) {
    if splash.stage == Stage::Done {
        return;
    }
    let building = loading.map(|l| {
        let detail = if l.detail.is_empty() { String::new() } else { format!(" · {}", l.detail) };
        let taking = l.taking().map_or(String::new(), |s| format!("  ({})", crate::ui::duration(s)));
        format!("{}…  {}{detail}{taking}", l.title, l.step)
    });
    let text = match (&building, splash.stage) {
        (Some(b), _) => b.as_str(),
        (None, Stage::Interface) => "Starting...",
        (None, Stage::View) => "Preparing the graphics...",
        (None, Stage::Wait) => "Loading...",
        _ => "Ready",
    };
    // A file opened at the start: how far its build is.
    let part = loading.filter(|l| l.total > 0).map_or(splash.bar, |l| (l.done as f32 / l.total as f32).max(splash.bar.min(0.15)));
    if CARD && splash.covers() {
        card(ctx, part, text);
        return;
    }
    let area = ctx.viewport_rect();
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::new("splash"));
    let mut ui = egui::Ui::new(ctx.clone(), "splash".into(), egui::UiBuilder::new().layer_id(layer).max_rect(area));
    let left = if splash.stage == Stage::Fade { (1.0 - splash.time / FADE).clamp(0.0, 1.0) } else { 1.0 };
    ui.painter().rect_filled(area, 0.0, veil(left));
    // The desktop's card is gone: the program shows from under a veil.
    if CARD {
        return;
    }
    // The logo goes first: over what comes it would be in the way.
    ui.set_opacity((left * 2.0 - 1.0).max(0.0));
    let w = (area.width() * 0.42).clamp(200.0, 560.0);
    let mid = pos2(area.center().x, area.center().y - 0.06 * w);
    crate::home::hero(&ui, mid, w);
    let track = ERect::from_center_size(pos2(mid.x, mid.y + 0.34 * w), vec2(w * 0.62, 4.0));
    ui.painter().rect_filled(track, 2.0, Color32::from_rgb(218, 222, 230));
    let mut done = track;
    done.set_width(track.width() * part.clamp(0.03, 1.0));
    ui.painter().rect_filled(done, 2.0, Color32::from_rgb(0, 102, 204));
    ui.painter().text(pos2(mid.x, track.bottom() + 20.0), egui::Align2::CENTER_CENTER, text, FontId::proportional(13.0), Color32::from_rgb(112, 118, 130));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_has_its_turn() {
        let seen: std::collections::HashSet<usize> = (0..200).map(|_| any() % 4).collect();
        assert_eq!(seen.len(), 4);
    }

    fn run(s: &mut Splash, n: u32, compiled: bool, busy: bool) {
        for _ in 0..n {
            s.step(0.02, compiled, busy);
        }
    }

    #[test]
    fn waits_for_the_graphics() {
        let mut s = Splash::default();
        run(&mut s, 100, false, false);
        assert_eq!(s.stage, Stage::Interface);
        run(&mut s, 30, true, true);
        assert_eq!(s.stage, Stage::Wait);
        // A document that is still being built keeps it, too.
        run(&mut s, 100, true, true);
        assert!(s.covers());
        run(&mut s, 1, true, false);
        assert_eq!(s.stage, Stage::Fade);
        run(&mut s, 20, true, false);
        assert_eq!(s.stage, Stage::Done);
    }

    #[test]
    fn never_stays_forever() {
        let mut s = Splash::default();
        run(&mut s, 700, false, true);
        assert_eq!(s.stage, Stage::Done);
    }
}
