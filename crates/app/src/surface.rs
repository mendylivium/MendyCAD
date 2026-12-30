//! The window's drawing surface, made anew when the system took it away.
//!
//! The engine configures the surface again when it is outdated, but when it
//! is lost (a window hidden for long behind others, a screen that slept, a
//! driver that started over) it only says so in the log, frame after frame,
//! and the window stays empty until the program is started again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::view::{ExtractedWindow, SurfaceData, prepare_windows};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;

/// The window is in front: a frame not given to it then is a fault. One that
/// is covered gets none either, and that is right.
static IN_FRONT: AtomicBool = AtomicBool::new(false);

pub fn plugin(app: &mut App) {
    app.add_systems(Update, |w: Query<&Window, With<PrimaryWindow>>| IN_FRONT.store(w.single().is_ok_and(|w| w.focused), Ordering::Relaxed));
    app.insert_resource(RenderErrorHandler(fault));
    if let Some(r) = app.get_sub_app_mut(RenderApp) {
        r.add_systems(Render, renew.in_set(RenderSystems::PrepareViews).after(prepare_windows));
    }
}

/// A frame the graphics card refused is left out. The engine would end the
/// program, and unsaved work with it. (It is in the log already.)
fn fault(error: &RenderError, main: &mut World, render: &mut World) -> RenderErrorPolicy {
    match error.ty {
        ErrorType::Validation | ErrorType::Internal => RenderErrorPolicy::Ignore,
        _ => RenderErrorHandler::default().0(error, main, render),
    }
}

/// How long the window in front has gone without a picture to draw on.
#[derive(Default)]
struct Watch {
    since: Option<Instant>,
    frames: u32,
    renewed: Option<Instant>,
}

impl Watch {
    /// Is it time for a new surface?
    fn step(&mut self, now: Instant, fine: bool) -> bool {
        if fine {
            (self.since, self.frames) = (None, 0);
            return false;
        }
        self.frames += 1;
        let since = *self.since.get_or_insert(now);
        // Frames fail now and then, as while the size changes; and a new one
        // gets its time.
        let due = self.frames >= 5 && now - since >= Duration::from_millis(700) && self.renewed.is_none_or(|r| now - r >= Duration::from_secs(3));
        if due {
            (self.since, self.frames, self.renewed) = (None, 0, Some(now));
        }
        due
    }
}

fn renew(mut commands: Commands, windows: Query<(Entity, &ExtractedWindow), (With<PrimaryWindow>, With<SurfaceData>)>, mut watch: Local<Watch>) {
    let Ok((e, w)) = windows.single() else { return };
    let fine = w.swap_chain_texture_view.is_some() || !IN_FRONT.load(Ordering::Relaxed);
    if watch.step(Instant::now(), fine) {
        warn!("The window gave nothing to draw on; its surface is made anew.");
        // `create_surfaces` makes one for a window that has none.
        commands.entity(e).remove::<SurfaceData>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_is_renewed_when_it_stays_away() {
        let (mut w, t) = (Watch::default(), Instant::now());
        let at = |ms: u64| t + Duration::from_millis(ms);
        // A few that fail are nothing.
        assert!((0..10).all(|i| !w.step(at(i * 16), false)));
        assert!(!w.step(at(200), true));
        // For long, it is renewed once, then given time.
        let due: Vec<u64> = (0..300).map(|i| 300 + i * 16).filter(|ms| w.step(at(*ms), false)).collect();
        assert_eq!(due.len(), 2, "{due:?}");
        assert!(due[0] >= 1000 && due[0] < 1040 && due[1] - due[0] >= 3000, "{due:?}");
        // Twice a second: five frames.
        let mut w = Watch::default();
        assert_eq!((0..5).map(|i| w.step(at(i * 500), false)).collect::<Vec<_>>(), [false, false, false, false, true]);
    }
}
