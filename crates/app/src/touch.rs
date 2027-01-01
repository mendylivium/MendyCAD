//! Fingers in the graphics area. Two fingers pan and zoom, a tap clicks and a
//! long press right-clicks. One finger rotates the view, except in tablet
//! mode (see `tablet`): while a sketch tool draws, the finger aims (the
//! cursor follows it, with snaps and a magnifier) and clicks where it is
//! lifted, and in a sketch a finger put on a point, line or dimension drags
//! it; while Move or Rotate Component is open, a finger put on a component
//! that can move drags it. The arrows of Extrude, Section View and Flex are dragged in either
//! mode. A stylus acts as a mouse and never comes here; while it is near the
//! screen, the palm resting on it is no finger.

use bevy::input::touch::Touches;
use bevy::prelude::*;

use crate::camera::CadCamera;
use crate::state::{Cad, Sel};
use crate::ui::UiLayout;

/// How far a finger may stray in a tap.
const SLOP: f32 = 12.0;
const LONG_PRESS: f64 = 0.5;

/// What one finger does, once it is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not yet known: in a sketch, what is under the finger decides.
    Open,
    /// Turns the view (two fingers: pans and zooms it).
    Orbit,
    /// The cursor follows the finger; lifting it clicks.
    Aim,
    /// The left button is held down while the finger moves.
    Drag,
    /// Done with (a menu was opened): nothing more until it is lifted.
    Spent,
}

pub struct Gesture {
    pub start: Vec2,
    /// Began over a panel or window; filled in by the UI.
    pub over_ui: Option<bool>,
    began: f64,
    /// It is no tap (any more).
    moved: bool,
    ended: bool,
    pub kind: Kind,
    /// Frames since it was known to be in the graphics area.
    looked: u32,
    /// Where the finger was last.
    last: Vec2,
}

/// What the frame's place says about a finger put down.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub tablet: bool,
    /// A sketch tool draws: the finger aims.
    pub aims: bool,
    /// Sketch items can be dragged (the sketch's Select).
    pub drags: bool,
    /// A sketch point, line, dimension or an arrow is under the cursor.
    pub on_item: bool,
    /// Arrows of a command on the model can be dragged, in tablet mode or not.
    pub handles: bool,
    /// Components can be dragged (Move or Rotate Component is open).
    pub parts: bool,
}

/// What to do in this frame.
#[derive(Debug, Default, PartialEq)]
pub struct Act {
    /// Where the cursor is to be; None: as it was.
    pub cursor: Option<Vec2>,
    pub press: Option<MouseButton>,
    /// Let go of the left button now (a drag ended).
    pub release: bool,
    /// Turn, pan or zoom the view.
    pub steer: bool,
    /// Show the magnifier at the cursor.
    pub lens: bool,
    /// Forget the cursor: the finger no longer points.
    pub drop_cursor: bool,
}

impl Gesture {
    fn new(start: Vec2, t: f64) -> Self {
        Gesture { start, over_ui: None, began: t, moved: false, ended: false, kind: Kind::Open, looked: 0, last: start }
    }

    /// One frame of the gesture: the fingers before and now (sorted by id).
    pub fn step(&mut self, place: Place, before: &[(u64, Vec2)], now: &[(u64, Vec2)], t: f64, canceled: bool) -> Act {
        let mut act = Act::default();
        self.ended |= now.is_empty();
        self.moved |= canceled || now.len() > 1 || (now.len() == 1 && now[0].1.distance(self.start) > SLOP);
        if let Some(p) = now.first() {
            self.last = p.1;
        }
        // Not known in the first frame: wait for it, even if the finger left.
        if self.over_ui != Some(false) {
            return act;
        }
        self.looked += 1;
        let same = before.len() == now.len() && before.iter().zip(now).all(|(a, b)| a.0 == b.0);
        let changed = now.iter().zip(before).any(|(a, b)| a.1 != b.1);
        if self.kind == Kind::Open {
            self.kind = if !(place.tablet || place.handles) || now.len() > 1 || canceled {
                Kind::Orbit
            } else if place.aims {
                Kind::Aim
            } else if !place.drags {
                Kind::Orbit
            } else if self.looked == 1 {
                // The cursor goes under the finger; the next frame tells
                // what is there.
                act.cursor = Some(self.start);
                Kind::Open
            } else if place.on_item && !self.ended {
                act.press = Some(MouseButton::Left);
                act.cursor = Some(self.start);
                Kind::Drag
            } else {
                Kind::Orbit
            };
        }
        match self.kind {
            Kind::Open | Kind::Spent => {
                // A tap while it was not yet known: a click.
                if self.kind == Kind::Open && self.ended && !self.moved {
                    act.press = Some(MouseButton::Left);
                    act.cursor = Some(self.start);
                }
            }
            Kind::Aim => {
                if now.len() > 1 || canceled {
                    // A second finger: the view is moved instead.
                    self.kind = Kind::Orbit;
                    act.drop_cursor = true;
                } else if self.ended {
                    act.press = Some(MouseButton::Left);
                    act.cursor = Some(self.last);
                } else {
                    act.cursor = Some(self.last);
                    act.lens = true;
                    if !self.moved && t - self.began > LONG_PRESS * 1.6 {
                        // Held still for long: the menu, as a right click.
                        act.press = Some(MouseButton::Right);
                        self.kind = Kind::Spent;
                        act.lens = false;
                    }
                }
            }
            Kind::Drag => {
                if self.ended || now.len() > 1 || canceled {
                    act.release = true;
                    act.cursor = Some(self.last);
                    if !self.ended {
                        self.kind = Kind::Spent;
                    }
                } else {
                    act.cursor = Some(self.last);
                    // An arrow or a component is big enough to be seen
                    // beside the finger.
                    act.lens = !(place.handles || place.parts);
                }
            }
            Kind::Orbit => {}
        }
        if self.kind == Kind::Orbit {
            if same && self.moved && changed {
                act.steer = true;
            }
            if self.ended && !self.moved {
                act.press = Some(MouseButton::Left);
                act.cursor = Some(self.start);
            } else if now.len() == 1 && !self.moved && t - self.began > LONG_PRESS {
                act.press = Some(MouseButton::Right);
                act.cursor = Some(self.start);
                self.kind = Kind::Spent;
                self.moved = true;
            }
        }
        act
    }
}

#[derive(Resource, Default)]
pub struct TouchNav {
    pub gesture: Option<Gesture>,
    /// Where the cursor is when a finger puts it there.
    pub cursor: Option<Vec2>,
    /// The cursor stays where the finger aimed (a sketch tool's rubber
    /// band goes on to it) until the view is touched otherwise.
    keep: bool,
    fingers: Vec<(u64, Vec2)>,
    /// Button to let go of in the next frame.
    held: Option<MouseButton>,
    /// The magnifier: where it looks.
    pub lens: Option<Vec2>,
    /// The mouse button that stands for a finger in tests is down.
    mouse_down: bool,
}

fn mouse_is_finger() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !crate::platform::WEB && std::env::var("MENDY_TOUCH_MOUSE").is_ok_and(|v| v == "1"))
}

impl TouchNav {
    /// A finger points (for the wider reach of snaps and picks).
    pub fn finger(&self) -> bool {
        self.cursor.is_some()
    }
}

/// What the sketch being edited lets a finger do.
pub fn place(cad: &Cad) -> Place {
    use crate::state::SketchTool;
    let tablet = crate::tablet::on();
    let s3 = crate::sketch3d::active(cad);
    let aims = cad.sketch.as_ref().is_some_and(|s| s.tool != SketchTool::Select && s.modify.is_none()) || (s3 && cad.s3.tool != crate::sketch3d::Tool3::Select);
    let selects = cad.sketch.as_ref().is_some_and(|s| s.tool == SketchTool::Select && s.modify.is_none());
    let on_item = matches!(cad.hover, Some(Sel::SkPoint(_) | Sel::SkEntity(_) | Sel::SkConstraint(_))) || crate::spline_ui::hot(cad) || crate::picture_ui::hot(cad);
    // Outside a sketch: the arrows of Extrude, Section View and Flex.
    let model = cad.sketch.is_none() && !cad.in_drawing && !cad.home;
    let section = cad.eval.section.as_ref().filter(|s| s.dialog && model);
    let handles = section.is_some() || model && (cad.extrude_handle().is_some() || !cad.flex_handles().is_empty());
    let on_handle = section.is_some_and(|s| s.hot) || model && (cad.handle_hot && cad.extrude_handle().is_some() || cad.flex_hot.is_some());
    // Move and Rotate Component, in tablet mode only: elsewhere one finger
    // turns the view. So it does beside the components, and on a fixed one.
    let parts = tablet && crate::assembly::moves_by_hand(cad);
    let on_part = parts && crate::assembly::movable_under(cad);
    Place { tablet, aims, drags: selects || handles || parts, on_item: if selects { on_item } else { on_handle || on_part }, handles, parts }
}

#[allow(clippy::too_many_arguments)]
pub fn touch_input(
    time: Res<Time>,
    touches: Res<Touches>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut nav: ResMut<TouchNav>,
    mut layout: ResMut<UiLayout>,
    mut cad: ResMut<Cad>,
    mut cams: Query<&mut CadCamera>,
    mut mouse: MessageReader<bevy::input::mouse::MouseButtonInput>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let mut now: Vec<(u64, Vec2)> = touches.iter().map(|t| (t.id(), t.position())).collect();
    now.sort_by_key(|t| t.0);
    // For tests of the real window without a touch screen: the left mouse
    // button is a finger (MENDY_TOUCH_MOUSE=1).
    if mouse_is_finger() {
        for e in mouse.read() {
            if e.button == MouseButton::Left {
                nav.mouse_down = e.state.is_pressed();
            }
        }
        if buttons.just_pressed(MouseButton::Left) {
            buttons.reset(MouseButton::Left);
        }
        if let Some(p) = window.cursor_position().filter(|_| nav.mouse_down && now.is_empty()) {
            now.push((u64::MAX, p));
        }
    } else {
        mouse.clear();
    }
    nav.lens = None;
    // The palm on the screen while the pen writes.
    if !now.is_empty() && crate::platform::pen_near() {
        now.clear();
        nav.gesture = None;
    }
    let place = place(&cad);
    // Aimed, and the tool is put away: the cursor goes with it.
    if nav.keep && !place.aims && nav.gesture.is_none() {
        nav.keep = false;
        nav.cursor = None;
        cad.hover = None;
    }
    if now.is_empty() && nav.gesture.is_none() && nav.cursor.is_none() && nav.held.is_none() {
        nav.fingers.clear();
        return;
    }
    // The second half of a click, then the pointer is gone.
    if let Some(b) = nav.held.take() {
        buttons.release(b);
        layout.pointer_over_ui = false;
    } else if nav.gesture.is_none() && !nav.keep && nav.cursor.take().is_some() {
        cad.hover = None;
        (cad.handle_hot, cad.flex_hot) = (false, None);
        if let Some(s) = &mut cad.eval.section {
            s.hot = false;
        }
    }
    let before = std::mem::replace(&mut nav.fingers, now.clone());
    if before.is_empty() && !now.is_empty() && nav.gesture.is_none() {
        nav.gesture = Some(Gesture::new(now[0].1, time.elapsed_secs_f64()));
    }
    let canceled = touches.any_just_canceled();
    let Some(g) = nav.gesture.as_mut() else { return };
    let act = g.step(place, &before, &now, time.elapsed_secs_f64(), canceled);
    let (kind, ended, known) = (g.kind, g.ended, g.over_ui.is_some());
    if ended && known {
        nav.gesture = None;
    }
    if act.steer {
        if let Ok(mut cam) = cams.single_mut() {
            steer(&mut cam, &cad, layout.viewport.center(), &before, &now);
        }
    }
    if act.drop_cursor {
        nav.cursor = None;
        nav.keep = false;
    }
    if let Some(c) = act.cursor {
        nav.cursor = Some(c);
        layout.pointer_over_ui = false;
    }
    // Turning the view: the cursor aimed before is let go.
    if kind == Kind::Orbit && act.steer && nav.keep {
        nav.keep = false;
        nav.cursor = None;
    }
    if kind == Kind::Aim {
        nav.keep = true;
    }
    if act.lens {
        nav.lens = nav.cursor;
    }
    if act.release {
        buttons.release(MouseButton::Left);
    }
    if let Some(b) = act.press {
        buttons.press(b);
        layout.pointer_over_ui = false;
        // A drag holds it down until the finger is lifted.
        if kind != Kind::Drag {
            nav.held = Some(b);
        }
    }
}

fn steer(cam: &mut CadCamera, cad: &Cad, center: Vec2, before: &[(u64, Vec2)], now: &[(u64, Vec2)]) {
    cam.anim = None;
    cam.hand = cam.hand.wrapping_add(1);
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

#[cfg(test)]
mod tests {
    use super::*;

    const TABLET: Place = Place { tablet: true, aims: false, drags: false, on_item: false, handles: false, parts: false };

    /// Runs frames of fingers (one list a frame) through a gesture that is
    /// in the graphics area; the acts of each frame.
    fn run(place: impl Fn(usize) -> Place, frames: &[&[(u64, Vec2)]], dt: f64) -> Vec<Act> {
        let mut g = Gesture::new(frames[0][0].1, 0.0);
        g.over_ui = Some(false);
        let mut before: &[(u64, Vec2)] = &[];
        let mut out = vec![];
        for (i, now) in frames.iter().enumerate() {
            out.push(g.step(place(i), before, now, i as f64 * dt, false));
            before = now;
        }
        out
    }

    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn a_tap_clicks_where_it_was() {
        let acts = run(|_| Place::default(), &[&[(1, at(10.0, 10.0))], &[(1, at(11.0, 10.0))], &[]], 0.02);
        assert_eq!(acts[2].press, Some(MouseButton::Left));
        assert_eq!(acts[2].cursor, Some(at(10.0, 10.0)));
        assert!(acts.iter().all(|a| !a.steer));
    }

    #[test]
    fn one_finger_turns_the_view_without_a_tool() {
        let acts = run(|_| TABLET, &[&[(1, at(10.0, 10.0))], &[(1, at(40.0, 10.0))], &[(1, at(80.0, 10.0))], &[]], 0.02);
        assert!(acts[1].steer && acts[2].steer);
        assert_eq!(acts[3].press, None);
        assert!(acts.iter().all(|a| !a.lens));
    }

    #[test]
    fn a_drawing_tool_aims_then_clicks_where_the_finger_is_lifted() {
        let aim = Place { aims: true, ..TABLET };
        let acts = run(|_| aim, &[&[(1, at(10.0, 10.0))], &[(1, at(40.0, 12.0))], &[(1, at(50.0, 20.0))], &[]], 0.02);
        assert!(acts[..3].iter().all(|a| !a.steer && a.press.is_none() && a.lens));
        assert_eq!(acts[2].cursor, Some(at(50.0, 20.0)));
        assert_eq!(acts[3].press, Some(MouseButton::Left));
        assert_eq!(acts[3].cursor, Some(at(50.0, 20.0)));
    }

    #[test]
    fn a_second_finger_while_aiming_moves_the_view_and_clicks_nothing() {
        let aim = Place { aims: true, ..TABLET };
        let two: &[(u64, Vec2)] = &[(1, at(10.0, 10.0)), (2, at(100.0, 10.0))];
        let two_more: &[(u64, Vec2)] = &[(1, at(20.0, 10.0)), (2, at(130.0, 10.0))];
        let acts = run(|_| aim, &[&[(1, at(10.0, 10.0))], two, two_more, &[]], 0.02);
        assert!(acts[1].drop_cursor);
        assert!(acts[2].steer);
        assert!(acts[3].press.is_none());
    }

    #[test]
    fn a_finger_on_a_sketch_item_drags_it() {
        let place = |i: usize| Place { drags: true, on_item: i >= 1, ..TABLET };
        let acts = run(place, &[&[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[(1, at(30.0, 10.0))], &[]], 0.02);
        // First the cursor goes under the finger, then the button goes down.
        assert_eq!(acts[0].cursor, Some(at(10.0, 10.0)));
        assert_eq!(acts[0].press, None);
        assert_eq!(acts[1].press, Some(MouseButton::Left));
        assert_eq!(acts[2].cursor, Some(at(30.0, 10.0)));
        assert!(!acts[2].steer);
        assert!(acts[3].release);
    }

    #[test]
    fn a_finger_on_an_arrow_drags_it_in_either_mode() {
        for tablet in [true, false] {
            let place = |on: bool| move |i: usize| Place { tablet, drags: true, handles: true, on_item: on && i >= 1, ..TABLET };
            let frames: &[&[(u64, Vec2)]] = &[&[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[(1, at(40.0, 10.0))], &[]];
            let acts = run(place(true), frames, 0.02);
            assert!(acts[1].press == Some(MouseButton::Left) && acts[2].cursor == Some(at(40.0, 10.0)) && !acts[2].steer && !acts[2].lens && acts[3].release);
            // Beside it, the view turns.
            let acts = run(place(false), frames, 0.02);
            assert!(acts[2].steer && acts.iter().all(|a| a.press.is_none()));
        }
    }

    #[test]
    fn a_finger_on_a_component_drags_it_while_move_component_is_open() {
        let place = |on: bool| move |i: usize| Place { drags: true, parts: true, on_item: on && i >= 1, ..TABLET };
        let frames: &[&[(u64, Vec2)]] = &[&[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[(1, at(40.0, 10.0))], &[]];
        let acts = run(place(true), frames, 0.02);
        assert!(acts[1].press == Some(MouseButton::Left) && acts[2].cursor == Some(at(40.0, 10.0)) && !acts[2].steer && !acts[2].lens && acts[3].release);
        // Beside it, the view turns.
        let acts = run(place(false), frames, 0.02);
        assert!(acts[2].steer && acts.iter().all(|a| a.press.is_none()));
    }

    #[test]
    fn a_finger_on_empty_space_in_a_sketch_turns_the_view() {
        let place = |_| Place { drags: true, ..TABLET };
        let acts = run(place, &[&[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[(1, at(40.0, 10.0))], &[]], 0.02);
        assert!(acts[2].steer);
        assert!(acts.iter().all(|a| a.press.is_none() && !a.release));
    }

    #[test]
    fn a_long_press_opens_the_menu_once() {
        let acts = run(|_| TABLET, &[&[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[(1, at(10.0, 10.0))], &[]], 0.3);
        assert_eq!(acts[2].press, Some(MouseButton::Right));
        assert!(acts[3].press.is_none());
    }

    #[test]
    fn without_tablet_mode_a_tool_does_not_aim() {
        let aim = Place { tablet: false, aims: true, ..TABLET };
        let acts = run(|_| aim, &[&[(1, at(10.0, 10.0))], &[(1, at(40.0, 10.0))], &[]], 0.02);
        assert!(acts[1].steer);
        assert!(acts.iter().all(|a| !a.lens));
    }
}
