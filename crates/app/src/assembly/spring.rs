//! Springs of a motion study: a coil drawn between two components, shorter
//! and longer as they move, and its PropertyManager.

use bevy_egui::egui;
use mendy_document::motion::{Spring, end_of};
use mendy_kernel::RenderMesh;

use super::motion::{edit, stop, study_mut};
use super::*;
use crate::ui::{Removed, group_opt, num_field, sel_list};

#[derive(Clone, Debug)]
pub struct SpringDraft {
    pub editing: Option<u32>,
    pub s: Spring,
    /// Which end clicks choose: 0 or 1.
    focus: usize,
    /// Each end as it was picked.
    sel: [Option<Sel>; 2],
    /// Its ends have been picked: the free length is as they are apart.
    fresh: bool,
}

/// A new spring, before its ends are picked.
pub fn fresh() -> Spring {
    let none = MateRef { comp: None, geo: Geo::Origin };
    Spring { id: 0, name: String::new(), a: none, b: none, diameter: 20.0, wire: 2.0, coils: 8.0, free_length: 50.0, stiffness: 1.0, damping: 0.0, suppressed: false, color: None }
}

/// Where an end is in the picture now.
fn end_now(asm: &Asm, r: &MateRef, comps: &[Component]) -> Option<DVec3> {
    let g = asm.geom(r)?;
    let pose = match r.comp {
        None => Pose::default(),
        Some(comp) => {
            let kid = asm.kid_of(r);
            let c = comps.iter().find(|c| c.id == comp)?;
            match asm.flexed(comp) {
                Some((_, _, inner)) if kid != 0 => c.pose.then(&asm.kid_pose(c, inner, kid)),
                _ => c.pose,
            }
        }
    };
    Some(pose.point(end_of(&g)))
}

/// Both of its ends now, if they are there and apart.
pub(super) fn ends(asm: &Asm, s: &Spring) -> Option<(DVec3, DVec3)> {
    ends_in(asm, s, asm.visible())
}

/// The same with the components where these are.
pub(super) fn ends_in(asm: &Asm, s: &Spring, comps: &[Component]) -> Option<(DVec3, DVec3)> {
    let (a, b) = (end_now(asm, &s.a, comps)?, end_now(asm, &s.b, comps)?);
    (a.distance(b) > 1e-6).then_some((a, b))
}

/// Its length now.
pub(super) fn length(asm: &Asm, s: &Spring) -> Option<f64> {
    ends(asm, s).map(|(a, b)| a.distance(b))
}

/// Steel, for a spring without a color of its own.
pub const STEEL: [f32; 3] = [0.62, 0.64, 0.68];

/// The springs of the open study, as one mesh: the wire swept along its
/// coil; and the color of each of its points.
pub(super) fn mesh(asm: &Asm) -> Option<(RenderMesh, Vec<[f32; 4]>)> {
    let study = asm.study()?;
    let mut springs: Vec<Spring> = study.springs.iter().filter(|s| !s.suppressed).cloned().collect();
    if let Some(Pm { draft: Draft::Spring(d), .. }) = &asm.pm {
        springs.retain(|s| Some(s.id) != d.editing);
        springs.push(d.s.clone());
    }
    let mut out = RenderMesh::default();
    let mut colors = vec![];
    for s in &springs {
        if let Some((a, b)) = ends(asm, s) {
            tube(&mut out, &s.path(a, b, 32), s.wire / 2.0, 10);
            let c = s.color.unwrap_or(STEEL);
            colors.resize(out.positions.len(), [c[0], c[1], c[2], 1.0]);
        }
    }
    (!out.indices.is_empty()).then_some((out, colors))
}

/// A round wire of radius `r` along `path`, `sides` round.
fn tube(out: &mut RenderMesh, path: &[DVec3], r: f64, sides: usize) {
    if path.len() < 2 {
        return;
    }
    let first = out.positions.len() as u32;
    // A frame carried along the path without twisting.
    let mut t = (path[1] - path[0]).normalize_or(DVec3::Z);
    let mut n = t.any_orthonormal_vector();
    for i in 0..path.len() {
        let next = if i + 1 < path.len() { (path[i + 1] - path[i]).normalize_or(t) } else { t };
        let way = (t + next).normalize_or(t);
        n = (n - way * n.dot(way)).normalize_or(way.any_orthonormal_vector());
        let b = way.cross(n);
        for k in 0..sides {
            let a = k as f64 / sides as f64 * std::f64::consts::TAU;
            let d = n * a.cos() + b * a.sin();
            out.positions.push((path[i] + d * r).as_vec3().to_array());
            out.normals.push(d.as_vec3().to_array());
        }
        t = next;
    }
    let s = sides as u32;
    for i in 0..path.len() as u32 - 1 {
        for k in 0..s {
            let (a, b) = (first + i * s + k, first + i * s + (k + 1) % s);
            let (c, d) = (a + s, b + s);
            out.indices.extend([a, b, d, a, d, c]);
            out.tri_face.extend([0, 0]);
        }
    }
}

// ---- the PropertyManager ----

pub(super) fn start(cad: &mut Cad, editing: Option<u32>) {
    with(cad, |asm, cad| {
        asm.cancel();
        stop(asm);
        let old = asm.study().and_then(|s| s.springs.iter().find(|x| Some(x.id) == editing).cloned());
        let editing = old.as_ref().map(|s| s.id);
        let picked = if old.is_none() { std::mem::take(&mut cad.selection) } else { vec![] };
        let s = old.unwrap_or_else(fresh);
        asm.pm = Some(Pm { draft: Draft::Spring(SpringDraft { editing, s, focus: 0, sel: [None, None], fresh: editing.is_none() }), saved: asm.a.clone(), made: None });
        for p in picked.into_iter().filter(|s| matches!(s, Sel::Face(_) | Sel::Edge(_))).take(2) {
            pm_pick(asm, cad, p, None);
        }
        if editing.is_none() {
            cad.set_status("Select a face, an edge or a vertex for each end of the spring.");
        }
        cad.needs_rebuild = true;
    });
}

/// Put the spring of the open command into the study.
pub(super) fn make(asm: &mut Asm, d: &mut SpringDraft) -> Option<u32> {
    if d.s.a.comp.is_none() && d.s.b.comp.is_none() {
        return None;
    }
    let mut s = d.s.clone();
    match d.editing {
        Some(id) => {
            let old = study_mut(asm)?.springs.iter_mut().find(|x| x.id == id)?;
            s.id = id;
            *old = s;
            Some(id)
        }
        None => {
            s.id = asm.a.new_id();
            s.name = asm.a.new_name("Spring");
            let id = s.id;
            study_mut(asm)?.springs.push(s);
            Some(id)
        }
    }
}

pub(super) fn pick(asm: &Asm, cad: &mut Cad, d: &mut SpringDraft, s: Sel) {
    match asm.reference(&s, None).filter(|r| asm.geom(r).is_some()) {
        None => cad.set_status("Select a face, an edge or a vertex."),
        Some(r) => {
            let other = if d.focus == 0 { d.s.b } else { d.s.a };
            if r.comp.is_some() && r.comp == other.comp && d.sel[1 - d.focus].is_some() {
                cad.set_status("The ends of a spring are on two different components.");
            } else {
                if d.focus == 0 {
                    d.s.a = r;
                } else {
                    d.s.b = r;
                }
                d.sel[d.focus] = Some(s);
                d.focus = if d.sel[1].is_none() { 1 } else { d.focus };
                // Picked now: it is as long as they are apart, without load.
                if d.fresh && d.sel.iter().all(Option::is_some) {
                    if let Some(l) = length(asm, &d.s) {
                        d.s.free_length = (l * 100.0).round() / 100.0;
                        d.s.coils = (l / (2.5 * d.s.wire.max(0.1))).round().clamp(2.0, 40.0);
                    }
                }
                cad.set_status("");
            }
        }
    }
    cad.selection = d.sel.iter().flatten().copied().collect();
}

pub(super) fn fields(ui: &mut egui::Ui, asm: &Asm, d: &mut SpringDraft, cad: &mut Cad) -> bool {
    let before = d.s.clone();
    group_opt(ui, "Spring Ends", |ui| {
        for (k, (r, hint)) in [(d.s.a, "First end"), (d.s.b, "Second end")].into_iter().enumerate() {
            let names: Vec<String> = d.sel[k].map(|_| asm.ref_name(&r)).into_iter().collect();
            let l = sel_list(ui, &names, d.focus == k, hint);
            if l.clicked {
                d.focus = k;
            }
            if matches!(l.removed, Some(Removed::One(_) | Removed::All)) {
                d.sel[k] = None;
                let none = MateRef { comp: None, geo: Geo::Origin };
                if k == 0 {
                    d.s.a = none;
                } else {
                    d.s.b = none;
                }
                d.focus = k;
                cad.selection = d.sel.iter().flatten().copied().collect();
            }
        }
    });
    group_opt(ui, "Spring Parameters", |ui| {
        num_field(ui, "Coil diameter", &mut d.s.diameter, 0.5, 0.1..=10000.0, "mm");
        num_field(ui, "Wire diameter", &mut d.s.wire, 0.1, 0.01..=1000.0, "mm");
        num_field(ui, "Active coils", &mut d.s.coils, 1.0, 1.0..=200.0, "");
        num_field(ui, "Free length", &mut d.s.free_length, 1.0, 0.01..=100000.0, "mm");
        num_field(ui, "Spring rate", &mut d.s.stiffness, 0.1, 0.0..=1e7, "N/mm");
        if asm.study().is_some_and(|s| s.physics.is_some()) {
            num_field(ui, "Damping", &mut d.s.damping, 0.01, 0.0..=1e6, "N s/mm");
        }
        ui.horizontal(|ui| {
            let mut c = d.s.color.unwrap_or(STEEL);
            ui.label("Color");
            if ui.color_edit_button_rgb(&mut c).changed() {
                d.s.color = Some(c);
            }
            if d.s.color.is_some() && ui.small_button("Steel").on_hover_text("The color of steel again").clicked() {
                d.s.color = None;
            }
        });
        d.s.wire = d.s.wire.min(d.s.diameter * 0.9);
    });
    if let Some(l) = length(asm, &d.s) {
        group_opt(ui, "Now", |ui| {
            ui.label(format!("Length {l:.2} mm, solid at {:.2} mm", d.s.solid_length()));
            let f = d.s.force(l);
            ui.label(if f >= 0.0 { format!("Pushes with {f:.1} N") } else { format!("Pulls with {:.1} N", -f) });
        });
    }
    if d.s != before {
        d.fresh = false;
    }
    d.s != before
}

// ---- for programs ----

/// A spring between two ends, for programs: its name.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn add(cad: &mut Cad, mut s: Spring) -> Result<String, String> {
    if cad.asm.as_ref().is_some_and(|a| a.study().is_none()) {
        super::motion::create(cad);
    }
    let Some(asm) = cad.asm.as_ref() else { return Err("Springs are in the motion studies of assemblies.".into()) };
    if s.a.comp.is_none() && s.b.comp.is_none() {
        return Err("At least one end of a spring is on a component.".into());
    }
    if s.a.comp.is_some() && s.a.comp == s.b.comp {
        return Err("The ends of a spring are on two different components.".into());
    }
    let l = length(asm, &s).ok_or("The ends of the spring are not found, or are in one place.")?;
    if !(s.free_length > 0.0) {
        s.free_length = l;
    }
    if !(s.coils >= 1.0) {
        s.coils = (l / (2.5 * s.wire.max(0.1))).round().clamp(2.0, 40.0);
    }
    if !(s.wire > 0.0 && s.diameter > s.wire) {
        return Err("The coil diameter must be more than the wire diameter.".into());
    }
    let mut name = String::new();
    edit(cad, |asm, _| {
        s.id = asm.a.new_id();
        s.name = asm.a.new_name("Spring");
        name = s.name.clone();
        if let Some(st) = study_mut(asm) {
            st.springs.push(s);
        }
    });
    Ok(name)
}

/// Each spring of the open study at time `t`: its name, length and force.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn state(cad: &Cad) -> Vec<(String, f64, f64)> {
    let Some(asm) = cad.asm.as_ref() else { return vec![] };
    let Some(study) = asm.study() else { return vec![] };
    study.springs.iter().filter(|s| !s.suppressed).filter_map(|s| length(asm, s).map(|l| (s.name.clone(), l, s.force(l)))).collect()
}
