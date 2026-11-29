//! Fingers in the graphics area: one rotates, two pan and zoom, a tap clicks
//! and a long press right-clicks. A stylus acts as a mouse and never comes
//! here, so it can draw while fingers turn the view.

use bevy::input::touch::Touches;
use bevy::prelude::*;

use crate::camera::CadCamera;
use crate::state::Cad;
use crate::ui::UiLayout;

/// How far a finger may stray in a tap.
const SLOP: f32 = 12.0;
const LONG_PRESS: f64 = 0.5;

pub struct Gesture {
    pub start: Vec2,
    /// Began over a panel or window; filled in by the UI.
    pub over_ui: Option<bool>,
    began: f64,
    /// It is no tap (any more).
    moved: bool,
    ended: bool,
}

#[derive(Resource, Default)]
pub struct TouchNav {
    pub gesture: Option<Gesture>,
    /// Where the click being simulated is.
    pub cursor: Option<Vec2>,
    fingers: Vec<(u64, Vec2)>,
    /// Button to let go of in the next frame.
    held: Option<MouseButton>,
}

pub fn touch_input(time: Res<Time>, touches: Res<Touches>, mut buttons: ResMut<ButtonInput<MouseButton>>, mut nav: ResMut<TouchNav>, mut layout: ResMut<UiLayout>, mut cad: ResMut<Cad>, mut cams: Query<&mut CadCamera>) {
    let mut now: Vec<(u64, Vec2)> = touches.iter().map(|t| (t.id(), t.position())).collect();
    now.sort_by_key(|t| t.0);
    if now.is_empty() && nav.gesture.is_none() && nav.cursor.is_none() {
        return;
    }
    // The second half of a click, then the pointer is gone.
    if let Some(b) = nav.held.take() {
        buttons.release(b);
        layout.pointer_over_ui = false;
    } else if nav.cursor.take().is_some() && cad.hover.is_some() {
        cad.hover = None;
    }
    let before = std::mem::replace(&mut nav.fingers, now.clone());
    if before.is_empty() && !now.is_empty() && nav.gesture.is_none() {
        nav.gesture = Some(Gesture { start: now[0].1, over_ui: None, began: time.elapsed_secs_f64(), moved: false, ended: false });
    }
    let canceled = touches.any_just_canceled();
    let mut click = None;
    let mut done = false;
    if let Some(g) = &mut nav.gesture {
        g.ended |= now.is_empty();
        g.moved |= canceled || now.len() > 1 || (now.len() == 1 && now[0].1.distance(g.start) > SLOP);
        // Not known in the first frame: wait for it, even if the finger left.
        if let Some(over_ui) = g.over_ui {
            if !over_ui {
                let same = before.len() == now.len() && before.iter().zip(&now).all(|(a, b)| a.0 == b.0);
                if same && g.moved && now.iter().zip(&before).any(|(a, b)| a.1 != b.1) {
                    if let Ok(mut cam) = cams.single_mut() {
                        steer(&mut cam, &cad, layout.viewport.center(), &before, &now);
                    }
                }
                if g.ended && !g.moved {
                    click = Some((MouseButton::Left, g.start));
                } else if now.len() == 1 && !g.moved && time.elapsed_secs_f64() - g.began > LONG_PRESS {
                    click = Some((MouseButton::Right, g.start));
                    g.moved = true;
                }
            }
            done = g.ended;
        }
    }
    if done {
        nav.gesture = None;
    }
    if let Some((button, at)) = click {
        buttons.press(button);
        nav.held = Some(button);
        nav.cursor = Some(at);
        layout.pointer_over_ui = false;
    }
}

fn steer(cam: &mut CadCamera, cad: &Cad, center: Vec2, before: &[(u64, Vec2)], now: &[(u64, Vec2)]) {
    cam.anim = None;
    let (right, up) = (cam.rot * Vec3::X, cam.rot * Vec3::Y);
    match (before, now) {
        ([b], [a]) => {
            let d = a.1 - b.1;
            let pivot = cad.out.bbox.map_or(Vec3::ZERO, |(lo, hi)| ((lo + hi) * 0.5).as_vec3());
            let r = Quat::from_axis_angle(up, -d.x * 0.008) * Quat::from_axis_angle(right, -d.y * 0.008);
            cam.target = pivot + r * (cam.target - pivot);
            cam.rot = (r * cam.rot).normalize();
        }
        ([b, e], [a, c]) => {
            let (from, to) = ((b.1 + e.1) * 0.5, (a.1 + c.1) * 0.5);
            let (was, is) = (b.1.distance(e.1), a.1.distance(c.1));
            let scale = if was > 1.0 && is > 1.0 { (cam.scale * was / is).clamp(1e-4, 1e4) } else { cam.scale };
            // What was between the fingers stays between them.
            let off = (from - center) * cam.scale - (to - center) * scale;
            cam.target += right * off.x - up * off.y;
            cam.scale = scale;
        }
        _ => {}
    }
}
