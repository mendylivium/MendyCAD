//! Move Component and Rotate Component: dragging held to a direction or an
//! axis, and moves by numbers.

use bevy_egui::egui;
use mendy_document::assembly::*;
use mendy_document::{DQuat, DVec3, StdAxis};

use super::{Asm, Draft, Pm, show, with};
use crate::state::{Cad, Sel};
use crate::ui::{Removed, group_opt, num_field, sel_list};

/// How components are moved or turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Dragged freely.
    Free,
    /// Dragged along the X, Y or Z axis of the assembly, the one nearest
    /// to the way the mouse goes.
    AlongXyz,
    /// Dragged along an edge or axis, or in a plane; turned about it.
    AlongEntity,
    /// Moved (turned) by distances (angles) along (about) X, Y and Z.
    Delta,
    /// Its origin put at a place.
    ToXyz,
}

impl How {
    fn moves() -> [(How, &'static str); 5] {
        [(How::Free, "Free Drag"), (How::AlongXyz, "Along Assembly XYZ"), (How::AlongEntity, "Along Entity"), (How::Delta, "By Delta XYZ"), (How::ToXyz, "To XYZ Position")]
    }

    fn turns() -> [(How, &'static str); 3] {
        [(How::Free, "Free Drag"), (How::AlongEntity, "About Entity"), (How::Delta, "By Delta XYZ")]
    }
}

#[derive(Clone, Debug)]
pub struct MoveDraft {
    pub rotate: bool,
    pub how: How,
    /// The components moved by numbers.
    pub comps: Vec<u32>,
    /// The edge, axis, face or plane of Along (About) Entity.
    pub along: Option<MateRef>,
    /// Clicks choose that rather than components.
    pub along_focus: bool,
    pub xyz: [f64; 3],
    /// About Entity, by a number.
    pub angle: f64,
}

/// Open Move Component (Rotate Component when `rotate`).
pub fn start_move(cad: &mut Cad, rotate: bool) {
    super::motion::leave(cad);
    with(cad, |asm, cad| {
        asm.cancel();
        asm.explode = 0.0;
        let comps = super::selected(asm, cad).into_iter().filter(|c| movable(asm, *c)).collect();
        let d = MoveDraft { rotate, how: How::Free, comps, along: None, along_focus: false, xyz: [0.0; 3], angle: 15.0 };
        asm.pm = Some(Pm { draft: Draft::Move(d), saved: asm.a.clone(), made: None });
        cad.set_status(if rotate { "Drag a component to turn it, or choose how in the PropertyManager." } else { "Drag a component to move it, or choose how in the PropertyManager." });
        cad.selection.clear();
        cad.needs_rebuild = true;
    });
}

/// Is Move or Rotate Component open, so that components are dragged?
pub fn moves_by_hand(cad: &Cad) -> bool {
    cad.in_assembly() && cad.asm.as_ref().is_some_and(|a| a.drag.is_some() || drag_rule(a).is_some())
}

/// Is what is under the cursor of a component that can be moved?
pub fn movable_under(cad: &Cad) -> bool {
    cad.asm.as_ref().is_some_and(|a| cad.hover.and_then(|h| a.comp_of(&h)).is_some_and(|c| movable(a, c)))
}

fn movable(asm: &Asm, c: u32) -> bool {
    asm.a.comp(c).is_some_and(|c| !(c.fixed && !c.flexible) && c.made_by.is_none())
}

/// A pick while it is open: the entity, or a component to move by numbers.
pub(super) fn pick(asm: &Asm, cad: &mut Cad, d: &mut MoveDraft, s: Sel) {
    if d.along_focus {
        match asm.reference(&s, None).filter(|r| entity_axis(asm, r).is_some()) {
            Some(r) => {
                d.along = Some(r);
                d.along_focus = false;
                cad.set_status("");
            }
            None => cad.set_status(if d.rotate { "Select an edge, an axis or a round face to turn about." } else { "Select an edge, an axis, a round face or a plane to move along." }),
        }
        return;
    }
    let Some(c) = asm.comp_of(&s) else { return };
    if !movable(asm, c) {
        cad.set_status("That component is fixed, or belongs to a pattern.");
        return;
    }
    match d.comps.iter().position(|x| *x == c) {
        Some(i) => {
            d.comps.remove(i);
        }
        None => d.comps.push(c),
    }
    cad.selection = d.comps.iter().map(|c| Sel::Comp(*c)).collect();
}

/// The line (or the normal of the plane, `true`) of an entity, in the
/// assembly: a point and a direction.
fn entity_axis(asm: &Asm, r: &MateRef) -> Option<(DVec3, DVec3, bool)> {
    match asm.geom(r)?.placed(&asm.pose_of(r)) {
        Geom::Line(p, d) | Geom::Cylinder(p, d, _) | Geom::Circle(p, d, _) => Some((p, d.normalize(), false)),
        Geom::Plane(p, n) => Some((p, n.normalize(), true)),
        _ => None,
    }
}

/// How a drag goes while Move or Rotate Component is open: None when it
/// is not open. (turn, held to: a line, or a plane given by its normal).
pub(super) fn drag_rule(asm: &Asm) -> Option<(bool, How, Option<(DVec3, DVec3, bool)>)> {
    let Some(Pm { draft: Draft::Move(d), .. }) = &asm.pm else { return None };
    let entity = d.along.as_ref().and_then(|r| entity_axis(asm, r));
    Some((d.rotate, d.how, entity))
}

/// The drag `shift` held to the rule: along the axis of the assembly it is
/// nearest to, or the entity.
pub(super) fn hold_shift(how: How, entity: Option<(DVec3, DVec3, bool)>, shift: DVec3) -> DVec3 {
    match (how, entity) {
        (How::AlongXyz, _) => {
            let a = [StdAxis::X, StdAxis::Y, StdAxis::Z].into_iter().map(|a| a.dir()).max_by(|a, b| shift.dot(*a).abs().total_cmp(&shift.dot(*b).abs())).unwrap_or(DVec3::X);
            a * shift.dot(a)
        }
        (How::AlongEntity, Some((_, n, true))) => shift - n * shift.dot(n),
        (How::AlongEntity, Some((_, d, false))) => d * shift.dot(d),
        _ => shift,
    }
}

/// Moves (turns) the components as the fields say: Apply.
fn apply(asm: &mut Asm, d: &MoveDraft) -> bool {
    let comps: Vec<u32> = d.comps.iter().copied().filter(|c| movable(asm, *c)).collect();
    if comps.is_empty() {
        return false;
    }
    asm.checkpoint();
    let before = asm.a.comps.clone();
    let axis = d.along.as_ref().and_then(|r| entity_axis(asm, r));
    for id in comps {
        let middle = asm.middle(id);
        let Some(c) = asm.a.comp_mut(id) else { continue };
        let [x, y, z] = d.xyz;
        match (d.rotate, d.how) {
            (false, How::ToXyz) => c.pose.t = DVec3::new(x, y, z),
            (false, _) => c.pose.t += DVec3::new(x, y, z),
            (true, How::AlongEntity) => {
                let Some((p, a, _)) = axis else { continue };
                c.pose = c.pose.moved(p, DQuat::from_axis_angle(a, d.angle.to_radians()), DVec3::ZERO);
            }
            (true, _) => {
                let turn = DQuat::from_rotation_z(z.to_radians()) * DQuat::from_rotation_y(y.to_radians()) * DQuat::from_rotation_x(x.to_radians());
                let at = c.pose.point(middle);
                c.pose = c.pose.moved(at, turn, DVec3::ZERO);
            }
        }
    }
    if !asm.solve(None) {
        // The mates do not let it.
        for (c, b) in asm.a.comps.iter_mut().zip(before) {
            (c.pose, c.flex) = (b.pose, b.flex);
        }
        return false;
    }
    true
}

/// The PropertyManager of Move Component and Rotate Component.
pub(super) fn fields(ui: &mut egui::Ui, asm: &mut Asm, d: &mut MoveDraft, cad: &mut Cad) -> bool {
    let mut changed = false;
    let ways: Vec<(How, &str)> = if d.rotate { How::turns().to_vec() } else { How::moves().to_vec() };
    group_opt(ui, if d.rotate { "Rotate" } else { "Move" }, |ui| {
        let now = ways.iter().find(|w| w.0 == d.how).map_or("Free Drag", |w| w.1);
        egui::ComboBox::from_id_salt("asm_move_how").width(ui.available_width() - 8.0).selected_text(now).show_ui(ui, |ui| {
            for (h, l) in &ways {
                if ui.selectable_value(&mut d.how, *h, *l).changed() {
                    d.along_focus = *h == How::AlongEntity && d.along.is_none();
                    changed = true;
                }
            }
        });
        match d.how {
            How::Free => {
                ui.label(if d.rotate { "Drag a component to turn it." } else { "Drag a component to move it." });
            }
            How::AlongXyz => {
                ui.label("Drag a component: it goes along X, Y or Z of the assembly, the one nearest to how the mouse moves.");
            }
            How::AlongEntity => {
                let names: Vec<String> = d.along.iter().map(|r| asm.ref_name(r)).collect();
                let l = sel_list(ui, &names, d.along_focus, if d.rotate { "Edge, axis or round face" } else { "Edge, axis, face or plane" });
                if l.clicked {
                    d.along_focus = true;
                }
                if l.removed.is_some() {
                    d.along = None;
                    d.along_focus = true;
                }
                ui.label(if d.rotate { "Drag a component to turn it about that, or turn it by an angle:" } else { "Drag a component: it goes along that line, or in that plane." });
                if d.rotate {
                    num_field(ui, "Angle", &mut d.angle, 1.0, -360.0..=360.0, "°");
                }
            }
            How::Delta | How::ToXyz => {
                let unit = if d.rotate { "°" } else { "mm" };
                let names = if d.rotate { ["ΔX", "ΔY", "ΔZ"] } else if d.how == How::ToXyz { ["X", "Y", "Z"] } else { ["ΔX", "ΔY", "ΔZ"] };
                for (k, n) in names.into_iter().enumerate() {
                    num_field(ui, n, &mut d.xyz[k], if d.rotate { 1.0 } else { 0.5 }, -1e6..=1e6, unit);
                }
            }
        }
    });
    if matches!(d.how, How::Delta | How::ToXyz) || (d.rotate && d.how == How::AlongEntity) {
        group_opt(ui, "Components", |ui| {
            let names: Vec<String> = d.comps.iter().map(|c| asm.a.comp_name(*c)).collect();
            let l = sel_list(ui, &names, !d.along_focus, "Components to move");
            if l.clicked {
                d.along_focus = false;
            }
            match l.removed {
                Some(Removed::One(i)) if i < d.comps.len() => {
                    d.comps.remove(i);
                }
                Some(_) => d.comps.clear(),
                None => {}
            }
            if d.how == How::ToXyz && d.comps.len() == 1 && ui.button("Where it is now").on_hover_text("Its origin, to start from.").clicked() {
                if let Some(c) = asm.a.comp(d.comps[0]) {
                    d.xyz = c.pose.t.to_array();
                }
            }
            let ready = !d.comps.is_empty() && (d.how != How::AlongEntity || d.along.is_some());
            if ui.add_enabled(ready, egui::Button::new("Apply")).clicked() {
                if apply(asm, d) {
                    show(asm, cad);
                    cad.dirty_file = true;
                    changed = true;
                } else {
                    cad.set_status("The mates hold it where it is.");
                }
            }
        });
    }
    cad.selection = d.comps.iter().map(|c| Sel::Comp(*c)).collect();
    changed
}

/// Tests: how Move (Rotate) Component goes, and Apply when `apply`.
#[cfg(test)]
pub fn set_for_tests(cad: &mut Cad, how: How, comps: Vec<u32>, xyz: [f64; 3], apply_now: bool) -> bool {
    with(cad, |asm, cad| {
        let Some(mut pm) = asm.pm.take() else { return false };
        let mut done = false;
        if let Draft::Move(d) = &mut pm.draft {
            (d.how, d.comps, d.xyz) = (how, comps, xyz);
            if apply_now {
                done = apply(asm, d);
                pm.saved = asm.a.clone();
                show(asm, cad);
            }
        }
        asm.pm = Some(pm);
        done
    })
    .unwrap_or(false)
}
