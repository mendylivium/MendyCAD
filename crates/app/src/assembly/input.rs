//! Mouse in assemblies: selecting, and dragging components.

use bevy::prelude::*;
use mendy_document::sketch::EdgeSpot;
use mendy_document::{DQuat, DVec3};

use super::moving::{How, drag_rule, hold_shift};
use super::{Asm, Draft, Drag, pm_pick, show, with};
use crate::state::{Cad, Sel};
use crate::view::{ViewInfo, pick_part, seg_dist};

pub fn assembly_input(mut cad: ResMut<Cad>, vi: Res<ViewInfo>, buttons: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>) {
    // Drawn moved as pieces, but no longer dragged (the drag ended some
    // other way): shown whole again.
    if cad.moving.is_some() && !cad.ai.moving {
        match cad.asm.as_ref().map(|a| matches!(a.drag, Some(Drag::Move { .. }))) {
            Some(true) => {}
            Some(false) => {
                with(&mut cad, |asm, cad| show(asm, cad));
            }
            None => cad.moving = None,
        }
    }
    super::end_show_hidden(&mut cad);
    // Measuring selects as in a part (see `part_input`).
    if !cad.in_assembly() || cad.eval.measure || cad.in_drawing || cad.home {
        return;
    }
    if cad.asm.as_ref().is_some_and(|a| a.in_motion()) || cad.look_drag.is_some() || cad.look_drop.is_some() {
        return;
    }
    let Some(cur) = vi.cursor else { return };
    // The arrow of the section view goes before the component behind it.
    if cad.asm.as_ref().is_some_and(|a| a.drag.is_none()) && crate::evaluate::drag_section(&mut cad, &vi, cur, &buttons) {
        cad.hover = None;
        return;
    }
    // Points picked for a plugin.
    if cad.points.is_some() && vi.over_viewport && !buttons.pressed(MouseButton::Middle) && !cad.asm.as_ref().is_some_and(|a| a.drag.is_some()) && crate::plugins::points::input(&mut cad, &vi, cur, buttons.just_pressed(MouseButton::Left), buttons.pressed(MouseButton::Left)) {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let additive = ctrl || keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if super::showing_hidden(&cad) {
        if let Some(c) = with(&mut cad, |asm, cad| unhide(asm, cad, &vi, &buttons, cur)).flatten() {
            super::change(&mut cad, |asm| asm.a.comps.iter_mut().filter(|x| x.id == c).for_each(|x| x.hidden = false));
        }
        return;
    }
    with(&mut cad, |asm, cad| step(asm, cad, &vi, &buttons, cur, ctrl, additive));
}

/// While only the hidden components are shown: the one clicked is shown
/// again, and so leaves the picture.
fn unhide(asm: &Asm, cad: &mut Cad, vi: &ViewInfo, buttons: &ButtonInput<MouseButton>, cur: Vec2) -> Option<u32> {
    cad.hover = None;
    if !vi.over_viewport || cad.needs_rebuild || buttons.pressed(MouseButton::Middle) {
        return None;
    }
    let click = buttons.just_pressed(MouseButton::Left);
    if !click && cad.pick_index.wait(&cad.out, cad.out_version, cur) {
        return None;
    }
    let comp = asm.comp_of(&Sel::Face(crate::view::pick_face(cad, vi, cur)?.0))?;
    cad.hover = Some(Sel::Comp(comp));
    click.then_some(comp)
}

fn step(asm: &mut Asm, cad: &mut Cad, vi: &ViewInfo, buttons: &ButtonInput<MouseButton>, cur: Vec2, ctrl: bool, additive: bool) {
    match asm.drag {
        Some(Drag::Move { right, comp, kid, .. }) => {
            if buttons.pressed(if right { MouseButton::Right } else { MouseButton::Left }) {
                follow(asm, cad, vi, cur);
            } else {
                asm.drag = None;
                // Moved as pieces while dragged: put together again.
                if cad.moving.is_some() {
                    show(asm, cad);
                }
                if super::motion::drop(asm, cad, comp, kid) {
                    show(asm, cad);
                    return;
                }
                // Now the kernel may know, too.
                cad.needs_rebuild = true;
            }
            return;
        }
        Some(Drag::Press { at, hit, right }) => {
            let button = if right { MouseButton::Right } else { MouseButton::Left };
            if buttons.pressed(button) {
                if cur.distance(at) > 5.0 {
                    asm.drag = None;
                    take_hold(asm, cad, vi, at, hit, right, ctrl);
                }
            } else {
                asm.drag = None;
                if right {
                    cad.menu_faces = crate::view::faces_under(cad, vi, cur);
                    asm.menu = Some((cur, hit.and_then(|h| asm.comp_of(&h))));
                    asm.menu_sketch = hit.and_then(|h| if let Sel::Feature(f) = h { cad.doc.sketch(f).map(|_| f) } else { None });
                } else {
                    click(asm, cad, vi, cur, hit, additive);
                }
            }
            return;
        }
        None => {}
    }
    if !vi.over_viewport {
        // Select Other lights what is pointed at in its list.
        if cad.select_other.is_none() && cad.hover.is_some_and(|h| matches!(h, Sel::Face(_) | Sel::Edge(_) | Sel::Origin)) {
            cad.hover = None;
        }
        return;
    }
    // While the view turns, pans or zooms, nothing under the cursor is
    // looked for or lit.
    if buttons.pressed(MouseButton::Middle) {
        cad.hover = None;
        return;
    }
    let pressed = [MouseButton::Left, MouseButton::Right].iter().any(|b| buttons.just_pressed(*b));
    // (A finger that is to drag a component must know at once what it is on.)
    let finger = crate::tablet::on() && drag_rule(asm).is_some();
    if !pressed && !finger && cad.pick_index.wait(&cad.out, cad.out_version, cur) {
        cad.hover = None;
        return;
    }
    let hit = asm.layout_at(cad, vi, cur).or_else(|| system_at(asm, cad, vi, cur)).or_else(|| pick_part(cad, vi, cur, false));
    cad.hover = hit;
    for (b, right) in [(MouseButton::Left, false), (MouseButton::Right, true)] {
        if buttons.just_pressed(b) {
            asm.menu = None;
            asm.drag = Some(Drag::Press { at: cur, hit, right });
        }
    }
}

/// The coordinate system of a component whose arrows are under the cursor,
/// while a mate asks for one. They are drawn over the model and picked first.
pub(super) fn system_at(asm: &Asm, cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<Sel> {
    if !cad.filter.takes_other() || asm.editing.is_some() {
        return None;
    }
    let l = vi.scale as f64 * 40.0;
    let near = |f: &mendy_document::Frame| [f.x, f.y, f.normal()].iter().map(|d| seg_dist(s, vi.to_screen_d(f.origin), vi.to_screen_d(f.origin + *d * l)).0).fold(f32::MAX, |a, b| a.min(b));
    asm.systems(|_| false).into_iter().map(|(sel, f)| (sel, near(&f))).filter(|x| x.1 < 6.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

fn click(asm: &mut Asm, cad: &mut Cad, vi: &ViewInfo, cur: Vec2, hit: Option<Sel>, additive: bool) {
    let Some(h) = hit else {
        if asm.pm.is_none() && !additive {
            cad.selection.clear();
        }
        return;
    };
    // Where on the face: plugins are told.
    cad.pick_point = match h {
        Sel::Face(_) => crate::view::pick_face(cad, vi, cur).map(|(_, t)| {
            let (o, d) = vi.ray(cur);
            (o + d * t).as_dvec3()
        }),
        _ => None,
    };
    if asm.pm.is_some() {
        // The end of an edge stands for the vertex there.
        let near = match h {
            Sel::Edge(e) => cad.out.edges.get(e).map(|e| e.edge_ref()).filter(|r| r.a.distance(r.b) > 1e-6).and_then(|r| if vi.to_screen_d(r.a).distance(cur) < 8.0 { Some(EdgeSpot::Start) } else if vi.to_screen_d(r.b).distance(cur) < 8.0 { Some(EdgeSpot::End) } else { None }),
            _ => None,
        };
        pm_pick(asm, cad, h, near);
    } else {
        cad.toggle_select(h, additive);
    }
}

fn take_hold(asm: &mut Asm, cad: &mut Cad, vi: &ViewInfo, at: Vec2, hit: Option<Sel>, right: bool, ctrl: bool) {
    // Move and Rotate Component drag; the other commands pick.
    if cad.sim.edit.is_some() || asm.outside.is_some() || (asm.pm.is_some() && drag_rule(asm).is_none()) || asm.visible_explode() != 0.0 || cad.needs_rebuild {
        return;
    }
    let Some(mut id) = hit.and_then(|h| asm.comp_of(&h)) else { return };
    let Some(c) = asm.a.comp(id).cloned() else { return };
    let copy = ctrl && !right && asm.motion.study.is_none();
    if !copy && (c.fixed && !c.flexible || c.made_by.is_some()) {
        cad.set_status(if c.fixed { "This component is fixed. Right-click and choose Float to move it." } else { "This component belongs to a pattern; move the original." });
        return;
    }
    asm.checkpoint();
    super::motion::take(asm, cad.dirty_file);
    cad.dirty_file = true;
    if copy {
        id = asm.a.add_comp(c.part, c.pose);
    }
    let kid = hit.map_or(0, |h| asm.kid_at(&h));
    let kid = if copy { 0 } else { kid };
    let pose = asm.pose_in(id, kid);
    // The place under the mouse, or at least as far away as it.
    let (o, d) = vi.ray(at);
    let depth = crate::view::pick_face(cad, vi, at).map_or_else(|| vi.depth(c.pose.point(asm.middle(id)).as_vec3()), |f| f.1);
    let from = (o + d * depth).as_dvec3();
    asm.drag = Some(Drag::Move { comp: id, kid, grab: pose.back(from), from, start: at, last: at, right });
}

fn follow(asm: &mut Asm, cad: &mut Cad, vi: &ViewInfo, cur: Vec2) {
    let Some(Drag::Move { comp, kid, grab, from, start, last, right }) = asm.drag else { return };
    if cur == last {
        return;
    }
    let before = asm.a.comps.clone();
    // A flexible one moves by its own mates.
    let mated = asm.a.is_mated(comp) || kid != 0;
    let was = asm.bodies();
    let middle = asm.middle(comp);
    // Move or Rotate Component: what the drag is held to.
    let rule = drag_rule(asm);
    let held = rule.is_some_and(|r| matches!(r.1, How::AlongXyz | How::AlongEntity));
    let Some(c) = asm.a.comp_mut(comp) else { return };
    let mut pull = None;
    if right || rule.is_some_and(|r| r.0) {
        let by = cur - last;
        match rule {
            Some((true, How::AlongEntity, Some((p, a, _)))) => c.pose = c.pose.moved(p, DQuat::from_axis_angle(a, by.x as f64 * 0.01), DVec3::ZERO),
            _ => {
                let turn = DQuat::from_axis_angle(vi.up().as_dvec3(), by.x as f64 * 0.008) * DQuat::from_axis_angle(vi.right().as_dvec3(), by.y as f64 * 0.008);
                c.pose = c.pose.moved(c.pose.point(middle), turn, DVec3::ZERO);
            }
        }
    } else {
        let size = (vi.scale * vi.magnify(vi.depth(from.as_vec3()))) as f64;
        let shift = |a: Vec2, b: Vec2| vi.right().as_dvec3() * ((b.x - a.x) as f64 * size) - vi.up().as_dvec3() * ((b.y - a.y) as f64 * size);
        let hold = |v: DVec3| rule.map_or(v, |r| hold_shift(r.1, r.2, v));
        if mated {
            pull = Some(((comp, kid), grab, from + hold(shift(start, cur)), vi.forward().as_dvec3()));
        } else if held {
            // From where it was taken hold of, so that it stays on the line.
            let want = from + hold(shift(start, cur));
            c.pose.t += want - c.pose.point(grab);
        } else {
            c.pose.t += shift(last, cur);
        }
    }
    // Gears follow from where they were before this step.
    asm.turn_from = was.0.into_iter().zip(was.1.iter().map(|b| b.pose)).collect();
    let held = asm.solve(pull);
    asm.turn_from.clear();
    if !held {
        // Against a stop.
        for (c, b) in asm.a.comps.iter_mut().zip(before) {
            (c.pose, c.flex) = (b.pose, b.flex);
        }
    }
    asm.drag = Some(Drag::Move { comp, kid, grab, from, start, last: cur, right });
    // Move Component keeps what it moved.
    if let Some(pm) = asm.pm.as_mut().filter(|p| matches!(p.draft, Draft::Move(_))) {
        pm.saved = asm.a.clone();
    }
    super::show_moved(asm, cad);
}
