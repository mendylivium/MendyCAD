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
const FADE: f32 = 0.3;
/// Something never finished: show what there is.
const MOST: f32 = 12.0;

static COMPILED: AtomicBool = AtomicBool::new(false);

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
            Stage::Wait if (self.seen >= LEAST && !busy) || self.total > MOST => self.to(Stage::Fade),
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

pub fn plugin(app: &mut App) {
    app.init_resource::<Splash>().add_systems(Update, advance);
    if let Some(r) = app.get_sub_app_mut(RenderApp) {
        r.add_systems(Render, probe);
    }
}

fn probe(cache: Res<PipelineCache>) {
    COMPILED.store(cache.waiting_pipelines().next().is_none(), Ordering::Relaxed);
}

fn advance(mut splash: ResMut<Splash>, cad: Res<Cad>, time: Res<Time<Real>>, cam: Query<(Entity, Option<&RenderLayers>), With<CadCamera>>, mut commands: Commands, mut redraw: MessageWriter<bevy::window::RequestRedraw>) {
    if splash.stage != Stage::Done {
        // A slow frame must not skip what comes next.
        splash.step(time.delta_secs().min(0.1), COMPILED.load(Ordering::Relaxed), cad.needs_rebuild);
        redraw.write(bevy::window::RequestRedraw);
    }
    // Without a document, and before the interface covers it, there is no 3D.
    let show = matches!(splash.stage, Stage::View | Stage::Wait) || (splash.stage >= Stage::Fade && !cad.home);
    let Ok((e, layers)) = cam.single() else { return };
    if layers.is_none_or(|l| *l != RenderLayers::none()) != show {
        commands.entity(e).insert(if show { RenderLayers::default() } else { RenderLayers::none() });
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

/// Over everything while it fades, instead of everything before.
pub fn draw(ctx: &egui::Context, splash: &Splash, loading: Option<&crate::state::Loading>) {
    if splash.stage == Stage::Done {
        return;
    }
    let area = ctx.viewport_rect();
    let layer = egui::LayerId::new(egui::Order::Debug, egui::Id::new("splash"));
    let mut ui = egui::Ui::new(ctx.clone(), "splash".into(), egui::UiBuilder::new().layer_id(layer).max_rect(area));
    let left = if splash.stage == Stage::Fade { (1.0 - splash.time / FADE).clamp(0.0, 1.0) } else { 1.0 };
    ui.painter().rect_filled(area, 0.0, veil(left));
    // The logo goes first: over what comes it would be in the way.
    ui.set_opacity((left * 2.0 - 1.0).max(0.0));
    let w = (area.width() * 0.42).clamp(200.0, 560.0);
    let mid = pos2(area.center().x, area.center().y - 0.06 * w);
    crate::home::hero(&ui, mid, w);
    let track = ERect::from_center_size(pos2(mid.x, mid.y + 0.34 * w), vec2(w * 0.62, 4.0));
    ui.painter().rect_filled(track, 2.0, Color32::from_rgb(218, 222, 230));
    let mut done = track;
    // A file opened at the start: how far its build is.
    let part = loading.filter(|l| l.total > 0).map_or(splash.bar, |l| (l.done as f32 / l.total as f32).max(splash.bar.min(0.15)));
    done.set_width(track.width() * part.clamp(0.03, 1.0));
    ui.painter().rect_filled(done, 2.0, Color32::from_rgb(0, 102, 204));
    let building = loading.map(|l| format!("{}…  {}", l.title, l.step));
    let text = match (&building, splash.stage) {
        (Some(b), _) => b.as_str(),
        (None, Stage::Interface) => "Starting...",
        (None, Stage::View) => "Preparing the graphics...",
        (None, Stage::Wait) => "Loading...",
        _ => "Ready",
    };
    ui.painter().text(pos2(mid.x, track.bottom() + 20.0), egui::Align2::CENTER_CENTER, text, FontId::proportional(13.0), Color32::from_rgb(112, 118, 130));
}

#[cfg(test)]
mod tests {
    use super::*;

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
