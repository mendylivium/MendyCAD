//! Feature commands, PropertyManager lifecycle, sketch enter/exit, rebuild.

use bevy::prelude::*;
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::*;
use mendy_kernel::Kernel;

use crate::platform;
use crate::state::*;

pub const NO_SKETCH: FeatureId = FeatureId(0);

/// The kernel, on the main thread.
/// The kernel of the document in front, and those of the documents kept
/// aside as tabs (by tab), so each comes back built.
pub struct KernelRes(pub Kernel, pub std::collections::HashMap<u64, Kernel>);

impl KernelRes {
    pub fn new() -> KernelRes {
        KernelRes(Kernel::new(), Default::default())
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ViewRequest {
    NormalTo(Frame),
    /// The same, or from the other side if the view is there already.
    NormalToggle(Frame),
    Std(crate::camera::StdView),
    /// From that side, upright: over an edge or a corner of the view cube.
    From(bevy::math::Vec3),
    Fit,
    /// A place, and how much around it should be seen (mm).
    Spot(DVec3, f64),
    Previous,
    /// A saved view: what it looks at, how it is turned, the zoom.
    Saved(bevy::math::Vec3, bevy::math::Quat, f32),
}


/// Selected sketch (tree or active) usable by a feature.
fn selected_sketch(cad: &Cad) -> Option<FeatureId> {
    if let Some(s) = &cad.sketch {
        return Some(s.feature);
    }
    for s in &cad.selection {
        if let Sel::Feature(id) = s {
            if let Some(FeatureKind::Sketch { .. }) = cad.doc.get(*id).map(|f| &f.kind) {
                return Some(*id);
            }
        }
    }
    None
}

/// Sketches and helices selected in the tree or the viewport, in order.
fn selected_curves(cad: &Cad) -> Vec<FeatureId> {
    cad.selection.iter().filter_map(|s| if let Sel::Feature(id) = s { Some(*id) } else { None }).filter(|id| is_curve(cad, *id)).collect()
}

fn is_curve(cad: &Cad, id: FeatureId) -> bool {
    matches!(cad.doc.get(id).map(|f| &f.kind), Some(k) if matches!(k, FeatureKind::Sketch { .. }) || k.is_curve())
}

fn selected_edges(cad: &Cad) -> Vec<EdgeRef> {
    cad.selection.iter().filter_map(|s| if let Sel::Edge(e) = s { cad.out.edges.get(*e).map(|e| e.edge_ref()) } else { None }).collect()
}

fn selected_faces(cad: &Cad) -> Vec<FaceRef> {
    cad.selection.iter().filter_map(|s| if let Sel::Face(f) = s { cad.out.faces.get(*f).map(|f| f.face_ref()) } else { None }).collect()
}

pub fn selected_plane(cad: &Cad) -> Option<PlaneRef> {
    cad.selection.iter().find_map(|s| sel_to_plane(cad, s))
}

pub fn sel_to_plane(cad: &Cad, s: &Sel) -> Option<PlaneRef> {
    match s {
        Sel::Plane(p) => Some(PlaneRef::Std(*p)),
        Sel::Face(f) => cad.out.faces.get(*f).filter(|f| f.planar).map(|f| PlaneRef::Face(f.face_ref())),
        Sel::Feature(id) => (cad.doc.get(*id)?.kind.is_plane() || cad.out.triads.contains_key(id)).then_some(PlaneRef::Feature(*id)),
        _ => None,
    }
}

/// Ctrl+C: the selected sketches, extrudes and revolves (with their
/// sketches) are kept to paste.
pub fn copy_features(cad: &mut Cad) {
    let mut ids: Vec<FeatureId> = cad.selection.iter().filter_map(|s| if let Sel::Feature(id) = s { Some(*id) } else { None }).collect();
    if ids.is_empty() {
        return;
    }
    ids.sort_by_key(|i| cad.doc.index_of(*i));
    let mut clip: Vec<mendy_document::Feature> = vec![];
    let mut left = 0;
    for id in ids {
        match cad.doc.copyable(id) {
            Some(v) => {
                for f in v {
                    if !clip.iter().any(|c| c.id == f.id) {
                        clip.push(f);
                    }
                }
            }
            None => left += 1,
        }
    }
    clip.sort_by_key(|f| cad.doc.index_of(f.id));
    if clip.is_empty() {
        cad.set_status("Copy: sketches, extrudes and revolves can be copied; select one in the tree or on the model.");
        return;
    }
    let n = clip.iter().filter(|f| !matches!(f.kind, FeatureKind::Sketch { .. }) || clip.iter().all(|g| !g.kind.inputs().contains(&f.id))).count();
    cad.clip_features = clip;
    cad.clip_from = Some(cad.tab_id);
    cad.clip_within = None;
    let more = if left > 0 { format!(" ({left} left out: only sketches, extrudes and revolves are copied)") } else { String::new() };
    cad.set_status(format!("Copied {n} feature(s). Select a face or plane and press Ctrl+V to paste them there.{more}"));
}

/// Ctrl+A in a sketch: all that is drawn in it.
pub fn select_entities(cad: &mut Cad) {
    let Some(sketch) = cad.sketch.as_ref().and_then(|s| cad.doc.sketch(s.feature)) else { return };
    let all: Vec<usize> = sketch.live_entities().filter(|(_, e)| e.reference.is_none()).map(|(i, _)| i).collect();
    cad.selection = all.iter().map(|i| Sel::SkEntity(*i)).collect();
    // Into the list of the tool that is open.
    if let Some(s) = cad.sketch.as_mut().filter(|s| matches!(s.tool, SketchTool::Xform(_))) {
        s.ts.mirror_list = all;
    }
}

/// Ctrl+C in a sketch: the entities selected are kept to paste, in this
/// sketch, another one, or on a plane of another part.
pub fn copy_entities(cad: &mut Cad) {
    let Some(feature) = cad.sketch.as_ref().map(|s| s.feature) else { return };
    let Some(FeatureKind::Sketch { plane, sketch }) = cad.doc.get(feature).map(|f| &f.kind) else { return };
    let mut keep: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).collect();
    keep.retain(|e| sketch.entities.get(*e).is_some_and(|x| !x.deleted && x.reference.is_none()));
    if keep.is_empty() {
        cad.set_status("Copy: select the entities to copy first (drag a box around them).");
        return;
    }
    let mut part = sketch.clone();
    mendy_document::sketch_ops::unlink_all(&mut part);
    for e in 0..part.entities.len() {
        if !part.entities[e].deleted && !keep.contains(&e) {
            part.delete_entity(e);
        }
    }
    let name = cad.feature_name(feature);
    let kind = FeatureKind::Sketch { plane: plane.clone(), sketch: part };
    cad.clip_features = vec![mendy_document::Feature { id: feature, name, kind, suppressed: false, scope: Default::default() }];
    cad.clip_from = Some(cad.tab_id);
    cad.clip_within = Some(feature);
    cad.set_status(format!("Copied {} entities. Paste them with Ctrl+V here, in another sketch, or on a face or plane, in another part too.", keep.len()));
}

/// Ctrl+V: the copied features again, their sketches on the face or plane
/// selected (else where they were), with no links to the model. In a
/// sketch, the lines and curves of the copied sketches come into it.
pub fn paste_features(cad: &mut Cad) {
    if cad.clip_features.is_empty() {
        return;
    }
    let clip = cad.clip_features.clone();
    if cad.sketch.is_some() {
        let from: Vec<mendy_document::sketch::Sketch> = clip.iter().filter_map(|f| if let FeatureKind::Sketch { sketch, .. } = &f.kind { Some(sketch.clone()) } else { None }).collect();
        if from.is_empty() {
            cad.set_status("Paste: only a copied sketch can be pasted into a sketch.");
            return;
        }
        cad.checkpoint();
        // Into the sketch they are from: at the mouse, not on themselves.
        let same = cad.clip_within.is_some() && cad.clip_from == Some(cad.tab_id) && cad.clip_within == cad.sketch.as_ref().map(|s| s.feature);
        let to = cad.cursor_sk;
        let mut made = vec![];
        if let Some(s) = cad.active_sketch_mut() {
            let mut still = mendy_document::sketch_ops::Placement { center: DVec2::ZERO, angle: 0.0, scale: 1.0, shift: DVec2::ZERO };
            for mut k in from {
                mendy_document::sketch_ops::unlink_all(&mut k);
                if same {
                    let pts: Vec<DVec2> = k.live_entities().flat_map(|(e, _)| mendy_document::sketch_ops::entity_samples(&k, e)).collect();
                    let (lo, hi) = pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |b, p| (b.0.min(*p), b.1.max(*p)));
                    if lo.x <= hi.x {
                        still.shift = to.map_or(DVec2::splat((hi - lo).max_element() * 0.25), |t| t - (lo + hi) / 2.0);
                    }
                }
                made.extend(mendy_document::sketch_ops::insert_sketch(s, &k, &still));
            }
            s.solve();
        }
        cad.set_status(format!("Pasted {} entities into the sketch, {}.", made.len(), if same { "at the mouse" } else { "where they were in the sketch copied" }));
        cad.selection = made.into_iter().map(Sel::SkEntity).collect();
        return;
    }
    let mut plane = selected_plane(cad);
    let other = cad.clip_from != Some(cad.tab_id);
    // From another part, with nothing selected to put it on: the Front Plane,
    // where it can be seen, rather than nothing.
    let front = other && plane.is_none() && mendy_document::Document::paste_problem(&clip, None, true).is_some();
    if front {
        plane = Some(PlaneRef::Std(mendy_document::StdPlane::Front));
    }
    if let Some(e) = mendy_document::Document::paste_problem(&clip, plane.as_ref(), other) {
        cad.set_status(e);
        return;
    }
    cad.checkpoint();
    let had_plane = plane.is_some();
    let made = cad.doc.paste_features(&clip, plane, other).unwrap_or_default();
    cad.needs_rebuild = true;
    cad.selection = made.last().map(|id| vec![Sel::Feature(*id)]).unwrap_or_default();
    let place = if front { " on the Front Plane; select a face or plane first to paste it there" } else if had_plane { " on the face or plane selected" } else { " on the plane they were on" };
    cad.set_status(format!("Pasted {} feature(s){place}.", made.len()));
}

/// Break External Links on a sketch: its converted entities and references
/// stay where they are, as its own geometry.
pub fn break_links(cad: &mut Cad, id: FeatureId) {
    if cad.doc.sketch(id).is_none() {
        return;
    }
    cad.checkpoint();
    let n = cad.doc.sketch_mut(id).map_or(0, |s| {
        let n = mendy_document::sketch_ops::unlink_all(s);
        s.solve();
        n
    });
    cad.needs_rebuild = true;
    let name = cad.feature_name(id);
    cad.set_status(format!("{name}: {n} entities no longer linked to the model; they stay where they are."));
}

fn selected_tool_features(cad: &Cad) -> Vec<FeatureId> {
    cad.selection.iter().filter_map(|s| if let Sel::Feature(id) = s { cad.doc.get(*id).filter(|f| f.kind.is_tool_feature()).map(|f| f.id) } else { None }).collect()
}

pub fn start_command(cad: &mut Cad, cmd: CadCmd) {
    crate::plugins::feature::leave(cad);
    if crate::assembly::layout::active(cad) {
        cad.set_status("This is a sketch of the assembly: features are made in its parts.");
        return;
    }
    // One command for every plane; the old offset planes are still edited
    // as they were made.
    let cmd = if cmd == CadCmd::RefPlane { CadCmd::Extra(mendy_document::extra::ExtraKind::PlaneThrough) } else { cmd };
    // Feature commands from inside a sketch exit the sketch first.
    let mut from = None;
    if cad.sketch.is_some() {
        if cmd.needs_sketch() {
            from = cad.sketch.as_ref().map(|s| s.feature);
            exit_sketch(cad, true);
        } else {
            return;
        }
        if cad.sketch.is_some() {
            return;
        }
    }
    // An empty new sketch is dropped on exit: there is nothing to go back to.
    cad.pm_from_sketch = from.filter(|id| cad.doc.get(*id).is_some());
    // Mirror Part makes a new part rather than a feature of this one.
    if cmd == CadCmd::Extra(mendy_document::extra::ExtraKind::MirrorPart) {
        if let Err(e) = crate::bodies::mirror_part(cad) {
            cad.set_status(e);
        }
        return;
    }
    cad.last_command = Some(cmd);
    let sketch = selected_sketch(cad).filter(|s| cad.doc.consumer_of(*s).is_none() || cmd.needs_sketch());
    let mut draft = match cmd {
        CadCmd::ExtrudeBoss | CadCmd::ExtrudeCut => FeatureKind::Extrude {
            sketch: sketch.unwrap_or(NO_SKETCH),
            cut: cmd == CadCmd::ExtrudeCut,
            params: if cmd == CadCmd::ExtrudeCut { ExtrudeParams { end: EndCondition::Blind, depth: 10.0, ..Default::default() } } else { ExtrudeParams::default() },
        },
        CadCmd::RevolveBoss | CadCmd::RevolveCut => FeatureKind::Revolve { sketch: sketch.unwrap_or(NO_SKETCH), cut: cmd == CadCmd::RevolveCut, angle_deg: 360.0, axis: None, reverse: false, mid_plane: false, edge_axis: None, more: Default::default() },
        CadCmd::Fillet => FeatureKind::Fillet { radius: 2.0, edges: selected_edges(cad), faces: selected_faces(cad), more: Default::default() },
        // Angle Distance at 45° first, as the PropertyManager opens.
        CadCmd::Chamfer => FeatureKind::Chamfer { distance: 1.0, edges: selected_edges(cad), faces: selected_faces(cad), more: ChamferMore { kind: ChamferKind::AngleDistance, second: 45.0, ..Default::default() } },
        CadCmd::Shell => FeatureKind::Shell { thickness: 1.0, faces: selected_faces(cad), outward: false, thick: vec![] },
        CadCmd::CopyBody => {
            let mut picked: Vec<usize> = vec![];
            for b in cad.selection.iter().filter_map(|s| cad.body_of(s)) {
                if !picked.contains(&b) {
                    picked.push(b);
                }
            }
            if picked.is_empty() && cad.out.bodies.len() == 1 {
                picked.push(0);
            }
            // Like SolidWorks, every distance starts at zero, and the bodies
            // are moved (Copy unchecked).
            FeatureKind::CopyBody { bodies: picked.into_iter().filter_map(|b| cad.body_mark(b)).filter(|m| !m.surface).collect(), copy: false, count: 1, delta: DVec3::ZERO, origin: DVec3::ZERO, angles_deg: DVec3::ZERO }
        }
        CadCmd::Helix => FeatureKind::Helix { sketch: sketch.unwrap_or(NO_SKETCH), pitch: 5.0, revolutions: 5.0, start_deg: 0.0, reverse: false, clockwise: true },
        CadCmd::SweepBoss | CadCmd::SweepCut => {
            let c = selected_curves(cad);
            FeatureKind::Sweep { profile: c.first().copied().or(sketch).unwrap_or(NO_SKETCH), path: c.get(1).copied().unwrap_or(NO_SKETCH), cut: cmd == CadCmd::SweepCut, more: Default::default() }
        }
        CadCmd::LoftBoss | CadCmd::LoftCut => {
            let mut sketches = selected_curves(cad);
            sketches.retain(|id| cad.doc.sketch(*id).is_some());
            FeatureKind::Loft { sketches, cut: cmd == CadCmd::LoftCut, ruled: false, more: Default::default() }
        }
        CadCmd::Split => FeatureKind::Split {
            tool: match (sketch, selected_plane(cad)) {
                (Some(s), _) => SplitTool::Sketch(s),
                (None, Some(p)) => SplitTool::Plane(p),
                _ => SplitTool::Sketch(NO_SKETCH),
            },
            remove: vec![],
            marks: vec![],
        },
        CadCmd::HoleWizard => FeatureKind::Hole { sketch: NO_SKETCH, params: HoleParams::default() },
        CadCmd::Mirror => FeatureKind::Mirror { features: selected_tool_features(cad), plane: selected_plane(cad).unwrap_or(PlaneRef::Std(StdPlane::Right)), alone: false, bodies: selected_solid_bodies(cad), more: Default::default() },
        CadCmd::LinearPattern => FeatureKind::LinearPattern {
            features: selected_tool_features(cad),
            dir: selected_edges(cad).first().map(|e| AxisRef::Edge(*e)).unwrap_or(AxisRef::Std(StdAxis::X)),
            reverse: false,
            spacing: 20.0,
            count: 3,
            dir2: None,
            more: PatternMore { bodies: selected_solid_bodies(cad), ..PatternMore::new() },
        },
        CadCmd::CircularPattern => FeatureKind::CircularPattern {
            features: selected_tool_features(cad),
            axis: selected_faces(cad).first().map(|f| AxisRef::Face(*f)).or_else(|| selected_edges(cad).first().map(|e| AxisRef::Edge(*e))).unwrap_or(AxisRef::Std(StdAxis::Y)),
            reverse: false,
            angle_deg: 360.0,
            count: 4,
            equal_spacing: true,
            more: PatternMore { bodies: selected_solid_bodies(cad), ..PatternMore::new() },
        },
        CadCmd::RefPlane => FeatureKind::RefPlane { base: selected_plane(cad).unwrap_or(PlaneRef::Std(StdPlane::Front)), offset: 10.0, flip: false },
        CadCmd::Extra(k) => FeatureKind::Extra(k.draft()),
    };
    // The values the last one of these was made with.
    crate::remember::offer(cmd, &mut draft);
    let focus = match cmd {
        CadCmd::ExtrudeBoss | CadCmd::ExtrudeCut | CadCmd::RevolveBoss | CadCmd::RevolveCut => PmFocus::Sketch,
        CadCmd::Fillet | CadCmd::Chamfer => PmFocus::Edges,
        CadCmd::Shell => PmFocus::Faces,
        // The Type tab first; the face is picked on the Positions tab.
        CadCmd::HoleWizard => PmFocus::Idle,
        CadCmd::CopyBody => PmFocus::Bodies,
        CadCmd::Helix => PmFocus::Sketch,
        CadCmd::SweepBoss | CadCmd::SweepCut => if selected_curves(cad).is_empty() && sketch.is_none() { PmFocus::Profile } else { PmFocus::Path },
        CadCmd::LoftBoss | CadCmd::LoftCut => PmFocus::Sections,
        CadCmd::Split => PmFocus::SplitTool,
        CadCmd::Mirror | CadCmd::RefPlane => PmFocus::Plane,
        CadCmd::LinearPattern => PmFocus::Axis,
        CadCmd::CircularPattern => PmFocus::Axis,
        CadCmd::Extra(_) => PmFocus::Extra(0),
    };
    let focus = if matches!(cmd, CadCmd::Mirror | CadCmd::LinearPattern | CadCmd::CircularPattern) && selected_tool_features(cad).is_empty() { PmFocus::Features } else { focus };
    let no_centerline = sketch.and_then(|s| cad.doc.sketch(s)).is_some_and(|s| s.first_centerline().is_none());
    let focus = if matches!(cmd, CadCmd::RevolveBoss | CadCmd::RevolveCut) && no_centerline { PmFocus::Axis } else { focus };
    let picked = std::mem::take(&mut cad.selection);
    cad.pm = Some(PmState { cmd, editing: None, draft, scope: Scope::default(), focus, error: None, preview_dirty: true, links: vec![] });
    if let CadCmd::Extra(_) = cmd {
        // What was selected beforehand fills the boxes.
        for s in picked {
            pm_pick(cad, s);
        }
        return;
    }
    if cmd == CadCmd::Split {
        cad.split_pieces.clear();
        cad.set_status("Select a sketch, a plane or a planar face to split the body with.");
    } else if matches!(cmd, CadCmd::SweepBoss | CadCmd::SweepCut) {
        cad.set_status("Select the profile sketch, then the path (a sketch or a helix).");
    } else if matches!(cmd, CadCmd::LoftBoss | CadCmd::LoftCut) {
        cad.set_status("Select the profile sketches in order.");
    } else if cmd == CadCmd::Helix {
        cad.set_status("Select a sketch holding one circle.");
    } else if cmd.needs_sketch() && sketch.is_none() {
        cad.set_status("Select a plane, planar face, or an existing sketch to create the feature's cross-section.");
    }
    // A face of another component picked beforehand: the sketch goes on it.
    if let (Some(cmd), Some((_, c, n))) = (awaits_sketch(cad), cad.ghost_face) {
        cad.pm = None;
        sketch_on_other(cad, c, n, AfterSketch::Command(cmd));
        return;
    }
    crate::contours::ask_if_crossing(cad);
}

/// An extrusion or revolve that waits for its sketch: the command.
pub fn awaits_sketch(cad: &Cad) -> Option<CadCmd> {
    let pm = cad.pm.as_ref()?;
    let waiting = matches!(pm.focus, PmFocus::Sketch | PmFocus::Contours) && matches!(pm.draft, FeatureKind::Extrude { sketch: NO_SKETCH, .. } | FeatureKind::Revolve { sketch: NO_SKETCH, .. });
    waiting.then_some(pm.cmd)
}

pub fn edit_feature(cad: &mut Cad, id: FeatureId) {
    let Some(f) = cad.doc.get(id).cloned() else { return };
    if let FeatureKind::Extra(mendy_document::extra::Extra::Stock { path, .. }) = &f.kind {
        cad.set_status(format!("This body comes from {}. Right-click and choose Open Source Part to change it there.", path.as_deref().unwrap_or("another part")));
        return;
    }
    if let FeatureKind::Extra(mendy_document::extra::Extra::Imported { file, .. }) = &f.kind {
        cad.set_status(format!("This body was imported from {file}. It has no history; add features to it, or delete faces."));
        return;
    }
    let cmd = match &f.kind {
        FeatureKind::Sketch { .. } => {
            edit_sketch(cad, id);
            return;
        }
        FeatureKind::Extrude { cut: false, .. } => CadCmd::ExtrudeBoss,
        FeatureKind::Extrude { cut: true, .. } => CadCmd::ExtrudeCut,
        FeatureKind::Revolve { cut: false, .. } => CadCmd::RevolveBoss,
        FeatureKind::Revolve { cut: true, .. } => CadCmd::RevolveCut,
        FeatureKind::Fillet { .. } => CadCmd::Fillet,
        FeatureKind::Chamfer { .. } => CadCmd::Chamfer,
        FeatureKind::Shell { .. } => CadCmd::Shell,
        FeatureKind::Split { .. } => CadCmd::Split,
        FeatureKind::Helix { .. } => CadCmd::Helix,
        FeatureKind::Sweep { cut: false, .. } => CadCmd::SweepBoss,
        FeatureKind::Sweep { cut: true, .. } => CadCmd::SweepCut,
        FeatureKind::Loft { cut: false, .. } => CadCmd::LoftBoss,
        FeatureKind::Loft { cut: true, .. } => CadCmd::LoftCut,
        FeatureKind::CopyBody { .. } => CadCmd::CopyBody,
        FeatureKind::Hole { .. } => CadCmd::HoleWizard,
        FeatureKind::Mirror { .. } => CadCmd::Mirror,
        FeatureKind::LinearPattern { .. } => CadCmd::LinearPattern,
        FeatureKind::CircularPattern { .. } => CadCmd::CircularPattern,
        FeatureKind::RefPlane { .. } => CadCmd::RefPlane,
        FeatureKind::Extra(e) => CadCmd::Extra(e.kind()),
    };
    if cad.sketch.is_some() {
        exit_sketch(cad, true);
    }
    let focus = match cmd {
        CadCmd::Fillet | CadCmd::Chamfer => PmFocus::Edges,
        CadCmd::Shell => PmFocus::Faces,
        CadCmd::Mirror | CadCmd::RefPlane => PmFocus::Plane,
        CadCmd::LinearPattern | CadCmd::CircularPattern => PmFocus::Axis,
        CadCmd::Split => PmFocus::SplitTool,
        CadCmd::CopyBody => PmFocus::Bodies,
        CadCmd::SweepBoss | CadCmd::SweepCut => PmFocus::Path,
        CadCmd::LoftBoss | CadCmd::LoftCut => PmFocus::Sections,
        CadCmd::Extra(_) => PmFocus::Extra(0),
        CadCmd::HoleWizard => PmFocus::Idle,
        _ => PmFocus::Sketch,
    };
    cad.selection.clear();
    cad.pm_from_sketch = None;
    let links = cad.doc.links.iter().filter(|l| l.key.feature == id).map(|l| (l.key.index, l.expr.clone())).collect();
    cad.pm = Some(PmState { cmd, editing: Some(id), draft: f.kind, scope: f.scope, focus, error: None, preview_dirty: true, links });
}

pub fn cancel_pm(cad: &mut Cad) {
    cad.pm = None;
    cad.pm_ok_pending = None;
    cad.preview_tool = None;
    cad.preview_lines.clear();
    cad.preview_connect.clear();
    cad.needs_rebuild = true;
    cad.set_status("");
    // Back into the sketch the command was started from.
    if let Some(id) = cad.pm_from_sketch.take().filter(|id| cad.doc.get(*id).is_some()) {
        edit_sketch(cad, id);
    }
}

/// OK in a command's panel. A number typed and taken in the same click
/// (or a preview still on its way) leaves the preview and its error behind
/// what is in the panel: the command ends once they have caught up.
pub fn ok_pm(cad: &mut Cad) {
    let Some(pm) = &cad.pm else { return };
    if (pm.preview_dirty || cad.previewing.is_some()) && !cad.in_assembly() {
        cad.pm_ok_pending.get_or_insert_with(bevy::platform::time::Instant::now);
        return;
    }
    commit_pm(cad);
}

pub fn commit_pm(cad: &mut Cad) {
    let Some(pm) = cad.pm.clone() else { return };
    if let Some(e) = &pm.error {
        cad.set_status(format!("Cannot create {}: {e}", pm.cmd.title()));
        return;
    }
    if let FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } = &pm.draft {
        if *sketch == NO_SKETCH {
            cad.set_status("Select a sketch first.");
            return;
        }
    }
    if let FeatureKind::Hole { sketch: NO_SKETCH, .. } = &pm.draft {
        cad.set_status("Select a planar face to place the holes on.");
        return;
    }
    if unfinished(&pm.draft) {
        cad.set_status("The selections are not complete yet.");
        return;
    }
    let known = cad.doc.clone().apply_equations();
    cad.checkpoint();
    let id = match pm.editing {
        Some(id) => {
            if let Some(f) = cad.doc.get_mut(id) {
                f.kind = pm.draft.clone();
                f.scope = pm.scope.clone();
            }
            id
        }
        None => {
            crate::remember::keep(pm.cmd, &pm.draft);
            let id = cad.doc.add_feature(pm.draft.clone());
            if let Some(f) = cad.doc.get_mut(id) {
                f.scope = pm.scope.clone();
            }
            id
        }
    };
    let had = cad.doc.links.iter().any(|l| l.key.feature == id);
    if had || !pm.links.is_empty() {
        let key = |index: usize| mendy_document::equation::DimKey { feature: id, index };
        let gone: Vec<usize> = cad.doc.links.iter().filter(|l| l.key.feature == id && !pm.links.iter().any(|x| x.0 == l.key.index)).map(|l| l.key.index).collect();
        for n in gone {
            cad.doc.set_link(key(n), "");
        }
        for (n, expr) in &pm.links {
            cad.doc.set_link(key(*n), expr);
        }
    }
    // Other dimensions may depend on these.
    let errors = cad.doc.apply_equations();
    if let Some(e) = errors.iter().find(|e| !known.contains(*e)).filter(|_| !pm.links.is_empty()) {
        let msg = e.clone();
        if let Some(before) = cad.undo.pop_back() {
            cad.doc = before;
        }
        cad.set_status(msg);
        return;
    }
    cad.eq_errors = errors;
    cad.pm = None;
    cad.pm_from_sketch = None;
    cad.preview_tool = None;
    cad.preview_lines.clear();
    cad.preview_connect.clear();
    cad.selection.clear();
    cad.needs_rebuild = true;
    cad.set_status("");
}

/// Feed a viewport / tree pick into the focused PropertyManager box.
/// Returns true when consumed.
pub fn pm_pick(cad: &mut Cad, s: Sel) -> bool {
    let Some(pm) = cad.pm.as_ref() else { return false };
    let focus = pm.focus;
    let cmd = pm.cmd;
    if let PmFocus::Extra(slot) = focus {
        return crate::extra_ui::pick(cad, s, slot);
    }
    // Resolve refs before borrowing the draft mutably.
    let axis_feature = crate::extra_ui::axis_of(cad, &s).filter(|a| matches!(a, AxisRef::Feature(_) | AxisRef::Sketch(..)));
    if let (Sel::SketchLine(id, e), PmFocus::Plane) = (s, focus) {
        return crate::extra_ui::plane_through_line(cad, id, e);
    }
    let face = if let Sel::Face(f) = s { cad.out.faces.get(f).cloned() } else { None };
    let edge = if let Sel::Edge(e) = s { cad.out.edges.get(e).map(|e| e.edge_ref()) } else { None };
    let plane = sel_to_plane(cad, &s);
    let feature = if let Sel::Feature(id) = s { cad.doc.get(id).cloned() } else { None };
    // What an extrusion can end at: round faces too.
    let surface = plane.or_else(|| face.as_ref().filter(|f| f.ball.is_some() || f.axis.is_some() && !f.cone).map(|f| PlaneRef::Face(f.face_ref())));

    // Extrude/revolve with no sketch yet: picking a plane starts a sketch.
    if matches!(focus, PmFocus::Sketch | PmFocus::Contours) {
        if let Some(f) = &feature {
            if let FeatureKind::Sketch { .. } = f.kind {
                let pm = cad.pm.as_mut().unwrap();
                let mut changed = false;
                if let FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } | FeatureKind::Helix { sketch, .. } = &mut pm.draft {
                    changed = *sketch != f.id;
                    *sketch = f.id;
                    pm.preview_dirty = true;
                }
                // Areas picked belong to the sketch they were picked on.
                if changed {
                    match &mut pm.draft {
                        FeatureKind::Extrude { params, .. } => params.contours.clear(),
                        FeatureKind::Revolve { more, .. } => more.contours.clear(),
                        _ => {}
                    }
                    if pm.focus == PmFocus::Contours {
                        pm.focus = PmFocus::Sketch;
                    }
                }
                // With no centerline, the axis is asked for next.
                if let FeatureKind::Revolve { axis: None, edge_axis: None, .. } = &pm.draft {
                    if let FeatureKind::Sketch { sketch, .. } = &f.kind {
                        if sketch.first_centerline().is_none() {
                            pm.focus = PmFocus::Axis;
                        }
                    }
                }
                if changed && cad.pm.as_ref().is_some_and(|p| p.focus != PmFocus::Axis) {
                    crate::contours::ask_if_crossing(cad);
                }
                return true;
            }
        }
        let missing = matches!(cad.pm.as_ref().unwrap().draft, FeatureKind::Extrude { sketch: NO_SKETCH, .. } | FeatureKind::Revolve { sketch: NO_SKETCH, .. });
        if missing {
            if let Some(p) = plane {
                cad.pm = None;
                start_sketch(cad, p, AfterSketch::Command(cmd));
                return true;
            }
        }
        return false;
    }
    if let PmFocus::LoftDir(end) = focus {
        let Some(a) = crate::extra_ui::axis_of(cad, &s) else { return false };
        let pm = cad.pm.as_mut().unwrap();
        let FeatureKind::Loft { more, .. } = &mut pm.draft else { return false };
        let to = if end == 0 { &mut more.start } else { &mut more.end };
        to.along = Some(a);
        pm.focus = PmFocus::Sections;
        pm.preview_dirty = true;
        return true;
    }
    if matches!(focus, PmFocus::Profile | PmFocus::Path | PmFocus::Sections | PmFocus::Guides | PmFocus::Centerline) {
        let Some(f) = &feature else { return false };
        let sketch = matches!(f.kind, FeatureKind::Sketch { .. });
        let curve = sketch || f.kind.is_curve();
        let pm = cad.pm.as_mut().unwrap();
        match (&mut pm.draft, focus) {
            (FeatureKind::Sweep { profile, .. }, PmFocus::Profile) if sketch => {
                *profile = f.id;
                pm.focus = PmFocus::Path;
            }
            (FeatureKind::Sweep { path, .. }, PmFocus::Path) if curve => *path = f.id,
            (FeatureKind::Sweep { more, path, .. }, PmFocus::Guides) if curve && *path != f.id => toggle(&mut more.guides, f.id, |a, b| a == b),
            (FeatureKind::Loft { more, .. }, PmFocus::Guides) if curve => toggle(&mut more.guides, f.id, |a, b| a == b),
            (FeatureKind::Loft { more, .. }, PmFocus::Centerline) if curve => more.centerline = Some(f.id),
            (FeatureKind::Loft { sketches, .. }, _) if sketch => toggle(sketches, f.id, |a, b| a == b),
            _ => return false,
        }
        pm.preview_dirty = true;
        return true;
    }
    if matches!(focus, PmFocus::UpTo2 | PmFocus::From) {
        let spot = cad.pick_spot;
        let pm = cad.pm.as_mut().unwrap();
        if let FeatureKind::Revolve { more, .. } = &mut pm.draft {
            return revolve_to(more, 1, plane, edge.map(|e| UpTo::Vertex(e, spot))) && { pm.preview_dirty = true; true };
        }
        let FeatureKind::Extrude { params, .. } = &mut pm.draft else { return false };
        // (What is picked says which it is: a flat face or plane, or an edge
        // for the vertex near the click.)
        let vertex = edge.map(|e| UpTo::Vertex(e, spot));
        let wants_vertex = if focus == PmFocus::From { params.from_kind() == FromKind::Vertex } else { matches!(params.dir2, Some((EndCondition::UpToVertex, _))) };
        let to = if focus == PmFocus::From { &mut params.from } else { &mut params.up_to2 };
        let flat = focus == PmFocus::From;
        let Some(t) = (if wants_vertex { vertex } else { (if flat { plane } else { surface }).map(UpTo::Surface) }) else { return false };
        *to = Some(t);
        pm.preview_dirty = true;
        return true;
    }
    if focus == PmFocus::UpTo {
        let body = cad.body_of(&s).and_then(|b| cad.body_mark(b)).filter(|m| !m.surface);
        let spot = cad.pick_spot;
        if let Some(PmState { draft: FeatureKind::Revolve { more, .. }, preview_dirty, .. }) = &mut cad.pm {
            return revolve_to(more, 0, plane, edge.map(|e| UpTo::Vertex(e, spot))) && { *preview_dirty = true; true };
        }
        let pm = cad.pm.as_mut().unwrap();
        if let FeatureKind::Extrude { params, .. } = &mut pm.draft {
            let target = match params.end {
                EndCondition::UpToSurface | EndCondition::OffsetFromSurface => surface.map(UpTo::Surface),
                EndCondition::UpToVertex => edge.map(|e| UpTo::Vertex(e, spot)),
                EndCondition::UpToBody => body.map(UpTo::Body),
                _ => None,
            };
            if let Some(t) = target {
                params.up_to = Some(t);
                pm.preview_dirty = true;
                return true;
            }
        }
        return false;
    }
    if focus == PmFocus::Scope {
        let Some(mark) = cad.body_of(&s).and_then(|b| cad.body_mark(b)).filter(|m| !m.surface) else { return false };
        let pm = cad.pm.as_mut().unwrap();
        toggle(&mut pm.scope.bodies, mark, |a, b| a.center.distance(b.center) < 1e-6 && (a.volume - b.volume).abs() <= 1e-6 * b.volume.abs());
        pm.preview_dirty = true;
        return true;
    }
    if focus == PmFocus::Bodies {
        let Some(mark) = cad.body_of(&s).and_then(|b| cad.body_mark(b)).filter(|m| !m.surface) else { return false };
        let pm = cad.pm.as_mut().unwrap();
        let bodies = match &mut pm.draft {
            FeatureKind::CopyBody { bodies, .. } | FeatureKind::Mirror { bodies, .. } => bodies,
            FeatureKind::LinearPattern { more, .. } | FeatureKind::CircularPattern { more, .. } => &mut more.bodies,
            _ => return false,
        };
        toggle(bodies, mark, |a, b| a.center.distance(b.center) < 1e-6);
        pm.preview_dirty = true;
        return true;
    }
    if focus == PmFocus::SplitTool {
        let picked = match feature.as_ref().map(|f| (&f.kind, f.id)) {
            Some((FeatureKind::Sketch { .. }, id)) => Some(SplitTool::Sketch(id)),
            _ => plane.map(SplitTool::Plane),
        };
        let pm = cad.pm.as_mut().unwrap();
        if let (Some(t), FeatureKind::Split { tool, remove, marks }) = (picked, &mut pm.draft) {
            *tool = t;
            remove.clear();
            marks.clear();
            pm.preview_dirty = true;
            return true;
        }
        return false;
    }
    if focus == PmFocus::HoleFace {
        if let Some(f) = &face {
            if f.planar {
                let params = match &cad.pm.as_ref().unwrap().draft {
                    FeatureKind::Hole { params, .. } => params.clone(),
                    _ => HoleParams::default(),
                };
                let editing = cad.pm.as_ref().unwrap().editing;
                if editing.is_none() {
                    cad.pm = None;
                    start_sketch(cad, PlaneRef::Face(f.face_ref()), AfterSketch::Hole(params));
                    if let Some(sess) = &mut cad.sketch {
                        sess.tool = SketchTool::Point;
                    }
                    cad.set_status("Click to place hole centers. Use Smart Dimension to locate them, then click the confirmation corner.");
                    return true;
                }
            }
        }
        return false;
    }
    let near_end = cad.pick_spot;
    let pm = cad.pm.as_mut().unwrap();
    let mut used = false;
    match (&mut pm.draft, focus) {
        (FeatureKind::Fillet { faces, more, .. }, PmFocus::FaceSet(n)) if !more.kind.is_constant() => {
            if let Some(f) = &face {
                let set = match n {
                    0 => faces,
                    1 => &mut more.faces2,
                    _ => &mut more.center,
                };
                let was = set.len();
                toggle(set, f.face_ref(), |a, b| a.point.distance(b.point) < 1e-6);
                // As in the PropertyManager: on to the next box once one has
                // a face.
                if was == 0 && set.len() == 1 {
                    pm.focus = PmFocus::FaceSet(match (more.kind, n) {
                        (FilletKind::FullRound, 0) => 2,
                        (FilletKind::FullRound, 2) => 1,
                        (_, 0) => 1,
                        (_, x) => x,
                    });
                }
                used = true;
            }
        }
        // Vertex: the end of the edge that was clicked near.
        (FeatureKind::Chamfer { more, .. }, _) if more.kind == ChamferKind::Vertex => {
            if let Some(e) = edge {
                more.vertex = Some((e, near_end));
                used = true;
            }
        }
        (FeatureKind::Fillet { edges, faces, .. } | FeatureKind::Chamfer { edges, faces, .. }, _) => {
            if let Some(e) = edge {
                toggle(edges, e, |a, b| a.mid.distance(b.mid) < 1e-6);
                used = true;
            } else if let Some(f) = &face {
                toggle(faces, f.face_ref(), |a, b| a.point.distance(b.point) < 1e-6);
                used = true;
            }
        }
        (FeatureKind::Shell { thick, thickness, .. }, PmFocus::Thick) => {
            if let Some(f) = &face {
                toggle(thick, (f.face_ref(), *thickness * 2.0), |a, b| a.0.point.distance(b.0.point) < 1e-6);
                used = true;
            }
        }
        (FeatureKind::Shell { faces, .. }, _) => {
            if let Some(f) = &face {
                toggle(faces, f.face_ref(), |a, b| a.point.distance(b.point) < 1e-6);
                used = true;
            }
        }
        (FeatureKind::LinearPattern { more, .. }, PmFocus::Reach(i)) => {
            if let (Some(p), Some(r)) = (plane, more.reach.get_mut(i as usize).and_then(|r| r.as_mut())) {
                r.to = Some(p);
                used = true;
            }
        }
        (FeatureKind::Mirror { more, .. }, PmFocus::Plane2) => {
            if let Some(p) = plane {
                more.second = Some(p);
                used = true;
            }
        }
        (FeatureKind::Mirror { plane: pl, .. }, PmFocus::Plane) | (FeatureKind::RefPlane { base: pl, .. }, PmFocus::Plane) => {
            if let Some(p) = plane {
                *pl = p;
                used = true;
            }
        }
        (FeatureKind::Mirror { features, .. } | FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. }, PmFocus::Features) => {
            if let Some(f) = &feature {
                if f.kind.is_tool_feature() {
                    toggle(features, f.id, |a, b| a == b);
                    used = true;
                }
            }
        }
        (FeatureKind::Revolve { sketch, axis, edge_axis, .. }, PmFocus::Axis) => {
            // A line of the profile sketch, or a model edge or axis.
            let picked = match axis_feature {
                Some(AxisRef::Sketch(id, e)) if id == *sketch => {
                    *axis = Some(e);
                    *edge_axis = None;
                    true
                }
                Some(a) => {
                    *edge_axis = Some(a);
                    true
                }
                None => match (edge, &face) {
                    (Some(e), _) => {
                        *edge_axis = Some(AxisRef::Edge(e));
                        true
                    }
                    (None, Some(f)) if f.axis.is_some() => {
                        *edge_axis = Some(AxisRef::Face(f.face_ref()));
                        true
                    }
                    _ => false,
                },
            };
            if picked {
                pm.focus = PmFocus::Sketch;
                used = true;
            }
        }
        (FeatureKind::LinearPattern { dir, .. }, PmFocus::Axis) | (FeatureKind::CircularPattern { axis: dir, .. }, PmFocus::Axis) => {
            if let Some(e) = edge {
                *dir = AxisRef::Edge(e);
                used = true;
            } else if let Some(f) = &face {
                *dir = AxisRef::Face(f.face_ref());
                used = true;
            } else if let Some(a) = axis_feature {
                *dir = a;
                used = true;
            }
        }
        (FeatureKind::LinearPattern { dir2, .. }, PmFocus::Axis2) => {
            let a = edge.map(AxisRef::Edge).or(face.as_ref().map(|f| AxisRef::Face(f.face_ref()))).or(axis_feature);
            if let Some(a) = a {
                let (rev, sp, c) = dir2.map(|d| (d.1, d.2, d.3)).unwrap_or((false, 20.0, 2));
                *dir2 = Some((a, rev, sp, c));
                used = true;
            }
        }
        _ => {}
    }
    if used {
        pm.preview_dirty = true;
    }
    used
}

/// Solid bodies picked before a pattern or mirror starts: they go to its
/// Bodies box.
fn selected_solid_bodies(cad: &Cad) -> Vec<BodyMark> {
    let mut v: Vec<BodyMark> = vec![];
    for m in cad.selection.iter().filter_map(|s| if let Sel::Body(b) = s { cad.body_mark(*b) } else { None }).filter(|m| !m.surface) {
        if !v.iter().any(|x| x.center.distance(m.center) < 1e-6) {
            v.push(m);
        }
    }
    v
}

fn toggle<T: Clone>(v: &mut Vec<T>, x: T, eq: impl Fn(&T, &T) -> bool) {
    if let Some(i) = v.iter().position(|y| eq(y, &x)) {
        v.remove(i);
    } else {
        v.push(x);
    }
}

// ---------------------------------------------------------------------
// Sketch session
// ---------------------------------------------------------------------

pub fn start_sketch(cad: &mut Cad, plane: PlaneRef, after: AfterSketch) {
    let Some(frame) = cad.plane_ref_frame(&plane) else {
        cad.set_status("Could not resolve the sketch plane.");
        return;
    };
    let before = cad.doc.clone();
    cad.checkpoint();
    let id = cad.doc.add_feature(FeatureKind::Sketch { plane, sketch: Sketch::new() });
    cad.selection.clear();
    cad.pm = None;
    // What it asked for has been done; the tool has a hint of its own.
    cad.set_status("");
    cad.sketch = Some(SketchSession { feature: id, frame, tool: SketchTool::Select, ts: ToolState::default(), is_new: true, before, after, modify: None, drag: None, woken: vec![] });
    cad.cm_tab = CmTab::Sketch;
    cad.plugin_tab = None;
    cad.needs_rebuild = true;
    if crate::prefs::get().normal_to {
        cad.view_requests.push(ViewRequest::NormalTo(frame));
    }
}

pub fn edit_sketch(cad: &mut Cad, id: FeatureId) {
    if cad.sketch.as_ref().is_some_and(|s| s.feature == id) {
        return;
    }
    if cad.sketch.is_some() {
        exit_sketch(cad, true);
    }
    let Some(frame) = cad.out.frames.get(&id).copied().or_else(|| {
        let plane = match &cad.doc.get(id)?.kind {
            FeatureKind::Sketch { plane, .. } => *plane,
            _ => return None,
        };
        cad.plane_ref_frame(&plane)
    }) else {
        cad.set_status("The sketch plane could not be found.");
        return;
    };
    let before = cad.doc.clone();
    cad.pm = None;
    cad.selection.clear();
    if let Some(s) = cad.doc.sketch_mut(id) {
        s.solve();
    }
    cad.sketch = Some(SketchSession { feature: id, frame, tool: SketchTool::Select, ts: ToolState::default(), is_new: false, before, after: AfterSketch::None, modify: None, drag: None, woken: vec![] });
    cad.cm_tab = CmTab::Sketch;
    cad.plugin_tab = None;
    cad.needs_rebuild = true;
    if crate::prefs::get().normal_to {
        cad.view_requests.push(ViewRequest::NormalTo(frame));
    }
}

/// What was converted from another sketch (offered as an edge with no body)
/// follows that sketch from now on, not the model's edges.
/// Edit Sketch Plane: the next plane or planar face picked is the sketch's.
pub fn start_replane(cad: &mut Cad, id: FeatureId) {
    cad.replane = Some(id);
    cad.awaiting_sketch_plane = true;
    cad.selection.clear();
    cad.set_status(format!("Select a plane or a planar face for {}.", cad.feature_name(id)));
}

/// Rename the document in front (its root in the tree). A saved one is
/// renamed on disk too, and the assemblies and drawings open with it that
/// use it follow it; those not open look for it by its old name.
pub fn rename_document(cad: &mut Cad, name: &str) {
    let name = name.trim().to_string();
    if cad.in_drawing {
        return;
    }
    let assembly = cad.in_assembly();
    let old = if assembly { cad.asm.as_ref().map_or(String::new(), |a| a.a.name.clone()) } else { cad.doc.name.clone() };
    if name.is_empty() || name == old {
        return;
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        cad.set_status("A name cannot have / \\ : * ? \" < > | in it.");
        return;
    }
    let mut note = String::new();
    if let Some(from) = cad.path.clone().filter(|_| !platform::WEB) {
        let ext = from.extension().map_or(String::new(), |e| e.to_string_lossy().into_owned());
        let to = from.with_file_name(format!("{name}.{ext}"));
        if to.exists() {
            cad.set_status(format!("There is a file named {name}.{ext} there already."));
            return;
        }
        if let Err(e) = std::fs::rename(&from, &to) {
            cad.set_status(format!("Could not rename the file: {e}"));
            return;
        }
        cad.path = Some(to.clone());
        // The assemblies and drawings open now follow it.
        crate::assembly::follow_rename(cad, &from, &to);
        for t in cad.tabs.iter_mut() {
            crate::assembly::follow_rename(t, &from, &to);
            follow_drawing(t, &from, &to, &name);
        }
        follow_drawing(cad, &from, &to, &name);
        note = format!(" (the file too: {name}.{ext})");
    }
    if assembly {
        if let Some(a) = cad.asm.as_mut() {
            a.a.name = name.clone();
        }
    } else {
        cad.doc.name = name.clone();
    }
    cad.set_status(format!("Renamed {old} to {name}{note}."));
}

/// A drawing that shows a renamed file follows it.
fn follow_drawing(c: &mut Cad, from: &std::path::Path, to: &std::path::Path, name: &str) {
    let (f, t) = (from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned());
    if c.in_drawing && c.path.as_deref() == Some(from) {
        c.path = Some(to.to_path_buf());
        c.doc.name = name.to_string();
    }
    let Some(d) = c.drawing.as_mut() else { return };
    if d.d.part_path.as_deref() == Some(f.as_str()) {
        d.d.part_path = Some(t.clone());
        d.dirty = true;
    }
    for m in d.d.models.iter_mut().filter(|m| m.path.as_deref() == Some(f.as_str())) {
        m.path = Some(t.clone());
        m.name = name.to_string();
        d.dirty = true;
    }
}

/// How such a plane lies.
pub fn frame_at(center: DVec3, normal: DVec3) -> Frame {
    let n = normal.normalize();
    let x = Frame::from_normal(center, n).x;
    Frame { origin: center, x, y: n.cross(x) }
}

/// A plane at a place in space, facing the way of `normal`.
pub fn plane_at(cad: &mut Cad, center: DVec3, normal: DVec3) -> FeatureId {
    use mendy_document::extra::{Extra, GeoRef, PointRef};
    let Frame { x, y, .. } = frame_at(center, normal);
    // Through three points, in this order, the plane faces the way the face does.
    let refs = [center, center + x * 10.0, center + y * 10.0].map(|p| GeoRef::Point(PointRef::At(p))).to_vec();
    let id = cad.doc.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs, offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
    // As the build will make it, for a sketch to start on now.
    cad.out.frames.insert(id, frame_at(center, normal));
    // An assembly keeps it for its sketch only: it is in nobody's way.
    if crate::assembly::layout::active(cad) {
        cad.doc.set_visible(id, false);
    }
    id
}

/// A sketch on the flat face of another component of the assembly the part
/// is edited in: on a plane where that face is now (it does not follow the
/// component when it moves).
pub fn sketch_on_other(cad: &mut Cad, center: DVec3, normal: DVec3, after: AfterSketch) {
    cad.awaiting_sketch_plane = false;
    let before = cad.doc.clone();
    cad.checkpoint();
    let id = plane_at(cad, center, normal);
    cad.ghost_face = None;
    start_sketch(cad, PlaneRef::Feature(id), after);
    // One step to undo: the plane and the sketch; given up, neither stays.
    cad.undo.pop_back();
    if let Some(s) = cad.sketch.as_mut() {
        s.before = before;
    }
}

/// A plane picked while one is awaited: a new sketch, or the new plane of one.
pub fn plane_picked(cad: &mut Cad, p: PlaneRef) {
    cad.awaiting_sketch_plane = false;
    let Some(id) = cad.replane.take() else {
        start_sketch(cad, p, AfterSketch::None);
        return;
    };
    // Only what is above the sketch can carry it.
    let at = cad.doc.index_of(id).unwrap_or(0);
    if let PlaneRef::Feature(f) = p {
        if cad.doc.index_of(f).is_none_or(|i| i >= at) {
            cad.set_status("That plane comes after the sketch. Pick one above it.");
            return;
        }
    }
    cad.checkpoint();
    if let Some(FeatureKind::Sketch { plane, sketch }) = cad.doc.get_mut(id).map(|f| &mut f.kind) {
        *plane = p;
        (sketch.plane_lost, sketch.last_plane) = (false, None);
    }
    cad.set_status(format!("{} is on its new plane.", cad.feature_name(id)));
    cad.needs_rebuild = true;
}

/// Features were just deleted (`delete_features`).
#[derive(Clone, Debug)]
pub struct Deleted {
    /// The first feature below what went.
    pub from: usize,
    /// What had errors before.
    pub errors: Vec<FeatureId>,
    /// Where the sketches lay before.
    pub frames: std::collections::HashMap<FeatureId, Frame>,
    /// Nothing went, but features were moved in the tree: what breaks is
    /// told, and nothing is rolled back.
    pub moved: bool,
}

/// Delete features (and what goes with them) as one step. The rebuild after
/// it rolls back to the first feature that broke (`rebuild`).
/// Delete with no questions, absorbed sketches too (the AI and tests).
#[allow(dead_code)]
pub fn delete_features(cad: &mut Cad, ids: &[FeatureId]) -> Vec<String> {
    delete_features_with(cad, ids, true, true)
}

/// Ask first, as the Delete key and the menu do: the Confirm Delete dialog.
pub fn ask_delete(cad: &mut Cad, ids: Vec<FeatureId>) {
    crate::plugins::feature::leave(cad);
    let ids: Vec<FeatureId> = ids.into_iter().filter(|id| cad.doc.get(*id).is_some()).collect();
    if !ids.is_empty() {
        cad.confirm_delete = Some(ConfirmDelete { ids, absorbed: false, children: true });
    }
}

/// Delete features; with the sketches only they use (absorbed) and with
/// the features built on them (children), if asked.
pub fn delete_features_with(cad: &mut Cad, ids: &[FeatureId], absorbed: bool, children: bool) -> Vec<String> {
    if ids.is_empty() {
        return vec![];
    }
    cad.checkpoint();
    let order: Vec<FeatureId> = cad.doc.features.iter().map(|f| f.id).collect();
    let names = cad.doc.delete_opts(ids, absorbed, children);
    // What is below the first that went: only that can have broken.
    let first = order.iter().position(|id| cad.doc.get(*id).is_none()).unwrap_or(order.len());
    let from = order[first..].iter().find_map(|id| cad.doc.index_of(*id)).unwrap_or(cad.doc.features.len());
    cad.after_delete = Some(Deleted { from, errors: cad.out.errors.keys().copied().collect(), frames: cad.out.frames.clone(), moved: false });
    cad.selection.clear();
    cad.needs_rebuild = true;
    names
}

/// Moves features in the tree to before another (None: to the end), as one
/// step. False when that cannot be, which is told.
pub fn move_features(cad: &mut Cad, ids: &[FeatureId], before: Option<FeatureId>) -> bool {
    match cad.doc.clone().move_features(ids, before) {
        Ok(None) => true,
        Ok(Some(from)) => {
            cad.checkpoint();
            let _ = cad.doc.move_features(ids, before);
            cad.after_delete = Some(Deleted { from, errors: cad.out.errors.keys().copied().collect(), frames: cad.out.frames.clone(), moved: true });
            cad.needs_rebuild = true;
            cad.set_status("");
            true
        }
        Err(e) => {
            cad.set_status(e);
            false
        }
    }
}

fn mark_from_sketch(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    let from: Vec<EdgeRef> = cad.out.edges.iter().filter(|e| e.solid == usize::MAX).map(|e| e.edge_ref()).collect();
    if from.is_empty() {
        return;
    }
    let same = |a: &EdgeRef, b: &EdgeRef| a.mid.distance(b.mid) < 1e-6 && a.a.distance(b.a) + a.b.distance(b.b) < 1e-6;
    if let Some(sk) = cad.doc.sketch_mut(s.feature) {
        for e in sk.entities.iter_mut().filter(|e| !e.from_sketch) {
            if e.converted.is_some_and(|c| from.iter().any(|f| same(f, &c))) {
                e.from_sketch = true;
            }
        }
    }
}

pub fn exit_sketch(cad: &mut Cad, keep: bool) {
    if keep {
        mark_from_sketch(cad);
        crate::sketch_mode::finish_spline(cad, false);
        if let Some(sk) = cad.active_sketch_mut() {
            sk.prune_orphans();
        }
    }
    let Some(sess) = cad.sketch.take() else { return };
    cad.selection.clear();
    cad.cursor_sk = None;
    cad.needs_rebuild = true;
    if !keep {
        cad.doc = Document { globals: std::mem::take(&mut cad.doc.globals), ..sess.before };
        cad.set_status("Sketch changes discarded.");
        return;
    }
    // A sketch holding only a picture is kept: the picture is what was made.
    let empty = cad.doc.sketch(sess.feature).is_none_or(|s| s.live_entities().next().is_none() && s.pictures.is_empty());
    if empty && sess.is_new {
        // Nothing drawn: drop the sketch silently, like SolidWorks.
        cad.doc = Document { globals: std::mem::take(&mut cad.doc.globals), ..sess.before };
        return;
    }
    match sess.after {
        AfterSketch::None => {
            cad.selection = vec![Sel::Feature(sess.feature)];
        }
        AfterSketch::Command(cmd) => {
            cad.selection = vec![Sel::Feature(sess.feature)];
            cad.out.frames.insert(sess.feature, sess.frame);
            start_command(cad, cmd);
        }
        AfterSketch::Hole(params) => {
            let has_points = cad.doc.sketch(sess.feature).is_some_and(|s| s.live_entities().any(|(_, e)| matches!(e.kind, EntityKind::Point { .. })));
            if has_points {
                cad.doc.add_feature(FeatureKind::Hole { sketch: sess.feature, params });
            } else {
                cad.set_status("No hole positions were placed.");
                cad.doc = Document { globals: std::mem::take(&mut cad.doc.globals), ..sess.before };
            }
        }
    }
}

// ---------------------------------------------------------------------
// Rebuild
// ---------------------------------------------------------------------

/// The plane or vertex a direction of a revolve goes up to.
fn revolve_to(more: &mut RevolveMore, i: usize, plane: Option<PlaneRef>, vertex: Option<UpTo>) -> bool {
    let to = match more.ends[i] {
        RevolveEnd::UpToVertex => vertex,
        RevolveEnd::UpToSurface => plane.map(UpTo::Surface),
        RevolveEnd::Blind => None,
    };
    let hit = to.is_some();
    if hit {
        more.up_to[i] = to;
    }
    hit
}

/// Commands still waiting for their sketch or tool.
fn unfinished(k: &FeatureKind) -> bool {
    matches!(k, FeatureKind::Extrude { sketch: NO_SKETCH, .. } | FeatureKind::Revolve { sketch: NO_SKETCH, .. } | FeatureKind::Hole { sketch: NO_SKETCH, .. } | FeatureKind::Split { tool: SplitTool::Sketch(NO_SKETCH), .. } | FeatureKind::Helix { sketch: NO_SKETCH, .. } | FeatureKind::Sweep { path: NO_SKETCH, .. })
        || matches!(k, FeatureKind::Sweep { profile: NO_SKETCH, more, .. } if more.circle.is_none())
        || matches!(k, FeatureKind::Loft { sketches, .. } if sketches.len() < 2)
        || match k {
            FeatureKind::Fillet { edges, faces, more, .. } => match more.kind {
                FilletKind::Constant => edges.is_empty() && faces.is_empty(),
                FilletKind::Face => faces.is_empty() || more.faces2.is_empty(),
                FilletKind::FullRound => faces.is_empty() || more.faces2.is_empty() || more.center.is_empty(),
            },
            FeatureKind::Chamfer { edges, faces, more, .. } => edges.is_empty() && faces.is_empty() && more.vertex.is_none(),
            FeatureKind::LinearPattern { features, more, .. } | FeatureKind::CircularPattern { features, more, .. } => features.is_empty() && more.bodies.is_empty(),
            FeatureKind::Extra(e) => e.unfinished(),
            _ => false,
        }
}

/// Nothing to show of it yet, though it may be made as it is: a shell
/// without faces to remove is hollow, but its faces are about to be picked.
fn waits_for_picks(k: &FeatureKind) -> bool {
    unfinished(k) || matches!(k, FeatureKind::Shell { faces, thick, .. } if faces.is_empty() && thick.is_empty())
}

/// A command just opened, with nothing picked: the model is as it is shown,
/// and nothing is worked out.
fn nothing_picked(cad: &mut Cad) -> bool {
    let waits = !cad.needs_rebuild && cad.pm.as_ref().is_some_and(|pm| pm.editing.is_none() && waits_for_picks(&pm.draft));
    if waits {
        cad.preview_tool = None;
        cad.preview_lines.clear();
        cad.preview_connect.clear();
        cad.split_pieces.clear();
        cad.split_edges.clear();
        cad.flex_reach = None;
        cad.preview_version += 1;
        if let Some(pm) = cad.pm.as_mut() {
            (pm.preview_dirty, pm.error) = (false, None);
        }
    }
    waits
}

/// Holds a slow preview back while the values are still being changed.
#[derive(Default)]
pub struct PreviewWait {
    seen: Option<(FeatureKind, Scope)>,
    since: Option<bevy::platform::time::Instant>,
    /// How long the last preview took, in milliseconds.
    took: u128,
    /// A value typed while another was being worked out, and since when.
    newer: Option<((FeatureKind, Scope), bevy::platform::time::Instant)>,
}

impl PreviewWait {
    /// A value other than that of the preview going on has rested for a
    /// moment: there is no need to wait for that one.
    fn outdated(&mut self, pm: &crate::state::PmState) -> bool {
        let key = (pm.draft.clone(), pm.scope.clone());
        if !pm.preview_dirty || self.seen.as_ref() == Some(&key) {
            self.newer = None;
            return false;
        }
        match &self.newer {
            Some((k, since)) if *k == key => since.elapsed().as_millis() > 250,
            _ => {
                self.newer = Some((key, bevy::platform::time::Instant::now()));
                false
            }
        }
    }
}

pub fn rebuild_system(mut cad: ResMut<Cad>, mut kernel: NonSendMut<KernelRes>, mut wait: Local<PreviewWait>) {
    // The sketch of an assembly is done: the assembly comes back.
    if crate::assembly::layout::active(cad.bypass_change_detection()) {
        crate::assembly::layout::settle(&mut cad);
    }
    // A tab was clicked: that document comes to the front, with its kernel.
    if let Some(j) = cad.tab_req.take() {
        if cad.home || crate::tabs::keepable(&cad) {
            crate::tabs::switch(&mut cad, j);
        } else {
            cad.set_status("Finish the current sketch or command first.");
        }
    }
    if !cad.lent && !cad.fresh_kernel && cad.loading.is_none() && !cad.tab_close.is_empty() {
        crate::tabs::close_asked(&mut cad);
    }
    HANDED.with(|h| kernel.1.extend(h.borrow_mut().drain(..)));
    if !cad.lent && std::mem::take(&mut cad.fresh_kernel) {
        // The document's own kernel when it was kept aside; the one going
        // back is kept with its tab.
        let back = kernel.1.remove(&cad.tab_id);
        let restored = back.is_some();
        let old = std::mem::replace(&mut kernel.0, back.unwrap_or_else(mendy_kernel::Kernel::new));
        if let Some(id) = cad.park_kernel.take() {
            kernel.1.insert(id, old);
        }
        // Tabs closed take theirs along.
        let open: std::collections::HashSet<u64> = cad.tabs.iter().map(|t| t.tab_id).collect();
        kernel.1.retain(|id, _| open.contains(id));
        if !restored {
            if let Some(a) = &mut cad.asm {
                a.forget_shapes();
            }
        }
    }
    // A build or a preview on the thread: hear from it. Nothing else uses
    // the kernel meanwhile.
    let (mut busy, mut took) = (false, None);
    crate::loader::with(|w| {
        if w.is_none() {
            return;
        }
        if cad.home && w.as_ref().is_some_and(|w| !w.preview) {
            // Opening given up: the kernel left here is empty, the lent one goes.
            *w = None;
            cad.loading = None;
            cad.previewing = None;
            crate::loader::set_note(None);
            return;
        }
        took = poll(&mut cad, &mut kernel.0, w);
        busy = w.is_some();
    });
    if let Some(ms) = took {
        wait.took = ms as u128;
    }
    cad.lent = busy;
    if busy {
        if cad.previewing.is_some() && cad.pm.as_ref().is_some_and(|pm| wait.outdated(pm)) {
            mendy_kernel::stop(true);
        }
        return;
    }
    // OK pressed before the preview caught up with what was typed: done
    // now that it has (or after a while, whatever it shows).
    if let Some(since) = cad.pm_ok_pending {
        match &cad.pm {
            None => cad.pm_ok_pending = None,
            Some(pm) if !pm.preview_dirty || since.elapsed().as_secs_f32() > 3.0 => {
                cad.pm_ok_pending = None;
                commit_pm(&mut cad);
            }
            Some(_) => {}
        }
    }
    // A command is open: the model is built as it always was, without the
    // window of a long build (an opening that ended under it is done).
    if cad.pm.is_some() && cad.loading.as_ref().is_some_and(|l| l.title.starts_with("Building ")) {
        cad.loading = None;
    }
    let preview = cad.pm.as_ref().is_some_and(|p| p.preview_dirty) && !(cad.insert_next.is_none() && !cad.in_assembly() && nothing_picked(&mut cad));
    if preview {
        let pm = cad.pm.as_ref().unwrap();
        let key = (pm.draft.clone(), pm.scope.clone());
        if wait.seen.as_ref() != Some(&key) {
            wait.seen = Some(key);
            wait.since = Some(bevy::platform::time::Instant::now());
        }
        // Typing or dragging a value: a preview that takes long is made once
        // the value rests, not for every step on the way.
        if wait.took > 150 && wait.since.is_some_and(|t| t.elapsed().as_millis() < 300) {
            return;
        }
    }
    // A preview that takes long (fillets and the like, or one that did) is
    // worked out on another thread, with a bar in the command's panel.
    let wants = cad.pm.as_ref().is_some_and(|pm| (pm.preview_dirty || cad.needs_rebuild) && (wait.took > 60 || slow_kind(&pm.draft)));
    if wants && !crate::platform::WEB && cad.insert_next.is_none() && !cad.in_assembly() {
        let job = preview_job(&mut cad);
        wait.seen = cad.pm.as_ref().map(|pm| (pm.draft.clone(), pm.scope.clone()));
        wait.newer = None;
        if let Some(w) = crate::loader::preview(&mut kernel.0, job) {
            crate::loader::with(|x| *x = Some(w));
            cad.lent = true;
            cad.previewing = Some(bevy::platform::time::Instant::now());
            if let Some(pm) = cad.pm.as_mut() {
                pm.preview_dirty = false;
            }
            cad.needs_rebuild = false;
            return;
        }
    }
    // A long build goes on over several frames, with a window that shows how far.
    if cad.needs_rebuild && !preview && cad.insert_next.is_none() && cad.hw.job.is_none() && !crate::loader::with(|worker| stage(&mut cad, &mut kernel.0, worker)) {
        return;
    }
    if cad.needs_rebuild || preview || cad.insert_next.is_some() || cad.hw.job.is_some() {
        let began = bevy::platform::time::Instant::now();
        rebuild(&mut cad, &mut kernel.0);
        if preview {
            wait.took = began.elapsed().as_millis();
        }
        if !cad.needs_rebuild {
            cad.opening = false;
        }
    }
    if cad.bypass_change_detection().asm.as_ref().is_some_and(|a| a.moving()) {
        crate::assembly::sync(&mut cad, &mut kernel.0);
    }
}

/// The model is being built or previewed on another thread: what needs it
/// waits (the kernel here is empty meanwhile).
pub fn wait_for_build(cad: &mut Cad) -> bool {
    if cad.lent {
        cad.set_status("Wait until the model is built, then try again.");
    }
    cad.lent
}

/// Features whose preview is worth a thread from the start.
fn slow_kind(k: &FeatureKind) -> bool {
    matches!(k, FeatureKind::Fillet { .. } | FeatureKind::Chamfer { .. } | FeatureKind::Shell { .. } | FeatureKind::Extra(_) | FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } | FeatureKind::Mirror { .. })
}

/// Time a frame may take for a long build, in milliseconds.
const BUDGET_MS: u128 = 120;

/// Build what the next rebuild needs, a part or a feature at a time, until
/// this frame's time is used up. True when all is built, so that the rebuild
/// itself is quick. What takes longer than a frame goes on in another thread
/// (desktop), with `worker`.
fn stage(cad: &mut Cad, kernel: &mut Kernel, worker: &mut Option<crate::loader::Worker>) -> bool {
    let began = bevy::platform::time::Instant::now();
    let over = || began.elapsed().as_millis() >= BUDGET_MS;
    // While editing, the model is rebuilt as it always was; going home gives
    // a build up (the kernel left here is empty, the lent one is dropped).
    if cad.pm.is_some() || cad.sketch.is_some() || cad.home {
        *worker = None;
        crate::loader::set_note(None);
        cad.lent = false;
        cad.loading = None;
        return true;
    }
    if worker.is_some() {
        let _ = poll(cad, kernel, worker);
        cad.lent = worker.is_some();
        return false;
    }
    cad.lent = false;
    if cad.in_assembly() {
        let done = crate::assembly::stage(cad, kernel, &over, worker);
        cad.lent = worker.is_some();
        return finish(cad, done);
    }
    if cad.loading.is_none() {
        cad.eq_errors = cad.doc.apply_equations();
    }
    let total = cad.doc.active_len();
    let mut done = kernel.warmed(&cad.doc);
    // A file just opened (one feature may be a whole import), or features
    // that took long the last time: straight to the thread, where there is
    // one, so that no frame waits for them.
    let left: f64 = cad.doc.features[done.min(total)..total].iter().map(|f| kernel.time_of(f.id).unwrap_or(if cad.opening { f64::INFINITY } else { 0.0 })).sum();
    if done < total && left > BUDGET_MS as f64 {
        if let Some(w) = crate::loader::part(kernel, cad.doc.clone()) {
            *worker = Some(w);
            cad.lent = true;
            let step = cad.doc.features.get(done).map_or(String::new(), |f| f.name.clone());
            let mut l = crate::state::Loading { title: format!("Building {}", cad.doc.name), done, total, step: format!("Feature {} of {total}: {step}", done + 1), opening: cad.opening, feature: cad.doc.features.get(done).map(|f| f.id), ..Default::default() };
            l.keep_time(cad.loading.as_ref());
            cad.loading = Some(l);
            return false;
        }
    }
    while done < total && !over() {
        kernel.warm(&cad.doc, done + 1);
        done += 1;
    }
    if done >= total {
        return finish(cad, true);
    }
    // More than a frame: the rest on another thread, where there is one.
    *worker = crate::loader::part(kernel, cad.doc.clone());
    cad.lent = worker.is_some();
    let step = cad.doc.features.get(done).map_or(String::new(), |f| f.name.clone());
    let mut l = crate::state::Loading { title: format!("Building {}", cad.doc.name), done, total, step: format!("Feature {} of {total}: {step}", done + 1), opening: cad.opening, feature: cad.doc.features.get(done).map(|f| f.id), ..Default::default() };
    l.keep_time(cad.loading.as_ref());
    cad.loading = Some(l);
    false
}

/// All is built (`done`): one more frame shows that the model is being put
/// on the screen, which can take a while on its own, before it is.
fn finish(cad: &mut Cad, done: bool) -> bool {
    if !done {
        return false;
    }
    let step = if cad.in_assembly() { "Placing the components…" } else { "Making the display…" };
    match &mut cad.loading {
        Some(l) if !l.last => {
            l.last = true;
            l.done = l.total;
            l.step = step.into();
            l.detail.clear();
            l.feature = None;
            l.since = Some(bevy::platform::time::Instant::now());
            false
        }
        _ => {
            // Said already, if the build ended here.
            crate::loader::set_note(None);
            cad.loading = None;
            true
        }
    }
}

/// What the build thread has to say, and the kernel back when it is done.
/// The time a preview took, when one came.
fn poll(cad: &mut Cad, kernel: &mut Kernel, worker: &mut Option<crate::loader::Worker>) -> Option<f64> {
    use crate::loader::Msg;
    use std::sync::mpsc::TryRecvError;
    let Some(w) = worker.as_mut() else { return None };
    let mut took = None;
    let preview = w.preview;
    let before = cad.loading.clone();
    let title = if cad.in_assembly() { cad.asm.as_ref().map_or(String::new(), |a| a.a.name.clone()) } else { cad.doc.name.clone() };
    let mut l = before.clone().unwrap_or_default();
    l.title = format!("Building {title}");
    l.opening = cad.opening;
    loop {
        match w.rx.try_recv() {
            Ok(Msg::Step { part: Some((p, parts, name)), feature: (f, features, fname) }) => {
                (l.done, l.total) = (p, parts);
                l.feature = None;
                l.step = format!("Part {} of {parts}: {name}", p + 1);
                l.detail = format!("Feature {} of {features}: {fname}", f + 1);
            }
            Ok(Msg::Step { part: None, feature: (f, features, fname) }) => {
                (l.done, l.total) = (f, features);
                l.feature = cad.doc.features.get(f).map(|x| x.id);
                l.step = format!("Feature {} of {features}: {fname}", f + 1);
                l.detail.clear();
            }
            Ok(Msg::Display) => {
                l.done = l.total;
                l.feature = None;
                l.step = "Making the display…".into();
                l.detail.clear();
            }
            Ok(Msg::Piece { id, out }) => crate::assembly::take_piece(cad, id, out),
            Ok(Msg::Shape { id, shape }) => crate::assembly::take_shape(cad, id, *shape),
            Ok(Msg::Preview(o)) => {
                took = Some(o.ms);
                // Shown only if the command is still open.
                if cad.pm.is_some() {
                    apply_preview(cad, *o);
                }
            }
            Ok(Msg::Slow(place, ms)) => {
                bevy::log::warn!("Slow to build: {place}, {:.1} s", ms / 1000.0);
                w.slow.push((place, ms));
            }
            Ok(Msg::Done(lent)) => {
                *kernel = lent.into_inner();
                mendy_kernel::stop(false);
                cad.previewing = None;
                let notes: Vec<String> = crate::loader::set_note(None).into_iter().chain(crate::loader::slow_note(&w.slow)).collect();
                if !notes.is_empty() {
                    cad.set_status(notes.join(" "));
                }
                *worker = None;
                break;
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                // The thread is gone without the kernel (it failed): start
                // over here with the empty one.
                bevy::log::error!("The build thread stopped; building again here.");
                *worker = None;
                mendy_kernel::stop(false);
                cad.previewing = None;
                if let Some(pm) = cad.pm.as_mut() {
                    pm.preview_dirty = true;
                }
                break;
            }
        }
    }
    if !preview {
        l.keep_time(before.as_ref());
        cad.loading = Some(l);
    }
    took
}

/// A feature that takes too long to build, while a part is opened: suppressed
/// (`skip`), or the part rolled back before it, as interrupting a rebuild in
/// SolidWorks does. The build starts again without it; Undo brings it back.
pub fn interrupt_build(cad: &mut Cad, id: mendy_document::FeatureId, skip: bool) {
    let Some(name) = cad.doc.get(id).map(|f| f.name.clone()) else { return };
    bevy::log::info!("Build interrupted at {name} (skip {skip})");
    cad.checkpoint();
    let note = if skip {
        cad.doc.set_suppress_link(id, "");
        if let Some(f) = cad.doc.get_mut(id) {
            f.suppressed = true;
        }
        format!("{name} was suppressed: it took too long to build. Unsuppress it to build it again.")
    } else {
        cad.doc.rollback = cad.doc.index_of(id);
        format!("Rolled back before {name}: it took too long to build. Drag the rollback bar down to build it.")
    };
    cad.set_status(note.clone());
    // Kept when the build ends, before what else was slow.
    crate::loader::set_note(Some(note));
    // What the build thread was doing is given up (its kernel goes with it);
    // the build starts over from the kernel left here.
    crate::loader::with(|w| *w = None);
    cad.lent = false;
    cad.loading = None;
    cad.needs_rebuild = true;
}

/// What a preview of the open command is worked out from: all a thread needs.
pub struct PreviewJob {
    doc: Document,
    /// Where the feature is, and its id (a new one: the id it will have, so
    /// that what is built for the preview is found built when it is made).
    idx: usize,
    id: FeatureId,
    /// Still waiting for its sketch or tool: nothing of it to show.
    skip: bool,
    flexing: bool,
    plane: bool,
    axis: bool,
    curve: bool,
    /// A face or body pushed about a little (Deform, Freeform): the faces
    /// changed, with a grid of sections across them to make out the shape.
    grid: bool,
    /// Half the model's size, for planes and axes.
    h: f64,
}

/// A preview worked out, to be shown.
pub struct PreviewOut {
    job_id: FeatureId,
    skip: bool,
    flexing: bool,
    full: mendy_kernel::BuildOutput,
    tool: Option<mendy_kernel::RenderMesh>,
    lines: Vec<Vec<DVec3>>,
    split_edges: Vec<Vec<DVec3>>,
    /// The model before the feature, which picks refer to.
    out: mendy_kernel::BuildOutput,
    /// How long it took (ms).
    pub ms: f64,
}

/// The document with the command's draft in it.
pub fn preview_job(cad: &mut Cad) -> PreviewJob {
    if cad.needs_rebuild {
        cad.eq_errors = cad.doc.apply_equations();
    }
    let pm = cad.pm.clone().expect("a command is open");
    let mut doc = cad.doc.clone();
    let (idx, id) = match pm.editing {
        Some(id) => {
            let i = doc.index_of(id).unwrap_or(doc.features.len());
            if let Some(f) = doc.get_mut(id) {
                f.kind = pm.draft.clone();
                f.scope = pm.scope.clone();
            }
            (i, id)
        }
        None => {
            let at = doc.active_len();
            let id = FeatureId(doc.next_id);
            doc.features.insert(at, Feature { id, name: "preview".into(), kind: pm.draft.clone(), suppressed: false, scope: pm.scope.clone() });
            doc.rollback = None;
            (at, id)
        }
    };
    let axis = matches!(&pm.draft, FeatureKind::Extra(e) if e.kind() == mendy_document::extra::ExtraKind::Axis);
    let grid = matches!(&pm.draft, FeatureKind::Extra(mendy_document::extra::Extra::Deform { .. })) || matches!(&pm.draft, FeatureKind::Extra(mendy_document::extra::Extra::Surf(s)) if s.op == mendy_document::extra::SurfOp::Freeform);
    PreviewJob { doc, idx, id, skip: waits_for_picks(&pm.draft), flexing: matches!(pm.draft, FeatureKind::Extra(mendy_document::extra::Extra::Flex { .. })), plane: pm.draft.is_plane(), axis, curve: pm.draft.is_curve(), grid, h: cad.model_extent() as f64 * 0.5 }
}

impl PreviewJob {
    /// The model with the feature in it, as it will be once made: worked out
    /// after the preview on its thread, so that OK finds it ready. Only for a
    /// feature at the end.
    pub fn result(&self) -> Option<(Document, usize)> {
        (!self.skip && !self.plane && !self.axis && self.idx + 1 == self.doc.active_len()).then(|| (self.doc.clone(), self.idx + 1))
    }
}

/// The preview itself: only the kernel is needed, so it can be worked out on
/// another thread while the window goes on.
/// None: it was stopped, as another is wanted.
pub fn compute_preview(kernel: &mut Kernel, job: PreviewJob) -> Option<PreviewOut> {
    let began = bevy::platform::time::Instant::now();
    let PreviewJob { doc, idx, id, skip, flexing, plane, axis, curve, grid, h } = job;
    let upto = if skip { idx } else { idx + 1 };
    // Only what is shown is worked out: the faces, edges and mesh of the
    // whole result are not, which on a big model took most of the time.
    let full = kernel.preview(&doc, upto);
    let err = full.errors.get(&id).is_some();
    let (mut tool, mut lines) = (None, vec![]);
    if !skip && !err && !curve {
        let pushed = if grid { kernel.changed(&doc, idx) } else { None };
        if let Some((m, l)) = pushed {
            lines = l;
            lines.extend(section_grid(&m, 14));
            tool = Some(m);
        } else if let Some(m) = kernel.tool_mesh(id) {
            tool = Some(m);
            lines = kernel.tool_lines(id);
        } else if let Some((m, l)) = kernel.changed(&doc, idx) {
            // Fillets, chamfers and the like: just the faces they make or
            // take away, not the whole body.
            // (None: nothing to point out. Not all of the model, as if all of
            // it were changed.)
            tool = Some(m);
            lines = l;
        }
    }
    let split_pieces_empty = full.split.get(&id).is_none_or(|v| v.is_empty());
    let mut split_edges = match full.curves.get(&id) {
        Some(c) => c.clone(),
        None if split_pieces_empty => vec![],
        None => kernel.edge_lines(),
    };
    if plane {
        tool = None;
        lines.clear();
        split_edges = full.frames.get(&id).map(|f| [(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)].map(|(x, y)| f.to_world(DVec2::new(x, y))).to_vec()).into_iter().collect();
    }
    if axis {
        // Reference geometry is previewed as an outline.
        tool = None;
        lines.clear();
        split_edges = full.axes.get(&id).map(|(o, d)| vec![*o - *d * h, *o + *d * h]).into_iter().collect();
    }
    let stopped = mendy_kernel::stopped();
    mendy_kernel::stop(false);
    // Picks must refer to the model as it is before this feature.
    let out = kernel.rebuild(&doc, Some(idx));
    (!stopped).then(|| PreviewOut { job_id: id, skip, flexing, full, tool, lines, split_edges, out, ms: began.elapsed().as_secs_f64() * 1000.0 })
}

/// Lines where planes at even steps cross a mesh, two ways across its
/// widest sides: a shape pushed about a little can be made out by them.
fn section_grid(m: &mendy_kernel::RenderMesh, n: usize) -> Vec<Vec<DVec3>> {
    let p = |i: u32| DVec3::from_array(m.positions[i as usize].map(f64::from));
    let (lo, hi) = m.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), q| {
        let q = DVec3::from_array(q.map(f64::from));
        (a.min(q), b.max(q))
    });
    let size = hi - lo;
    if !size.is_finite() {
        return vec![];
    }
    // The two widest ways.
    let mut ways = [0usize, 1, 2];
    ways.sort_by(|a, b| size[*b].total_cmp(&size[*a]));
    let mut out = vec![];
    for &w in &ways[..2] {
        if size[w] < 1e-9 {
            continue;
        }
        for k in 1..n {
            let at = lo[w] + size[w] * k as f64 / n as f64;
            for (i, t) in m.indices.chunks_exact(3).enumerate() {
                // Not across the faces taken away.
                if m.tri_face.get(i) == Some(&(usize::MAX - 1)) {
                    continue;
                }
                let v = [p(t[0]), p(t[1]), p(t[2])];
                let mut cut = vec![];
                for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                    let (da, db) = (a[w] - at, b[w] - at);
                    if (da < 0.0) != (db < 0.0) {
                        cut.push(a.lerp(b, da / (da - db)));
                    }
                }
                if cut.len() == 2 {
                    out.push(cut);
                }
            }
        }
    }
    out
}

/// Show a preview worked out.
pub fn apply_preview(cad: &mut Cad, o: PreviewOut) {
    let PreviewOut { job_id: id, skip, flexing, full, tool, lines, split_edges, out, .. } = o;
    let err = full.errors.get(&id).cloned();
    cad.flex_reach = if flexing { full.flexed.get(&id).copied().or(cad.flex_reach) } else { None };
    cad.preview_tool = tool;
    cad.preview_lines = lines;
    cad.preview_connect = full.connects.get(&id).cloned().unwrap_or_default();
    cad.split_pieces = full.split.get(&id).cloned().unwrap_or_default();
    cad.split_edges = split_edges;
    cad.preview_version += 1;
    cad.out = out;
    cad.refresh_hidden();
    cad.out_changed();
    if let Some(pm) = cad.pm.as_mut() {
        pm.error = if skip { None } else { err };
    }
}

/// In a sketch, the other sketches shown can be picked like model edges: to
/// convert, snap and relate to (they are drawn as sketches, not as edges:
/// `solid` is none).
fn shown_lines(cad: &Cad) -> Vec<mendy_kernel::EdgeInfo> {
    let Some((s, n)) = cad.sketch.as_ref().and_then(|s| Some((s, cad.doc.index_of(s.feature)? + 1))) else { return vec![] };
    let lines = mendy_document::sketch_ops::sketch_edges(&cad.doc, &cad.out.frames, n, s.feature, false);
    lines.into_iter().map(|p| mendy_kernel::EdgeInfo { points: p.clone(), fine: p, long: 0.0, solid: usize::MAX, index: usize::MAX }).collect()
}

/// A sketch was shown or hidden while another is edited: from now on it can,
/// or cannot, be picked there. What a tool has picked already stays picked.
pub fn offer_sketches(cad: &mut Cad) {
    // (Else the rebuild that is due does it.)
    if cad.sketch.is_none() || cad.needs_rebuild {
        return;
    }
    let first = cad.out.edges.iter().position(|e| e.solid == usize::MAX).unwrap_or(cad.out.edges.len());
    let old = cad.out.edges.split_off(first);
    let new = shown_lines(cad);
    let now = |i: usize| match i.checked_sub(first) {
        None => Some(i),
        Some(k) => old.get(k).and_then(|o| new.iter().position(|e| e.points == o.points)).map(|k| first + k),
    };
    let moved = |s: &mut Sel| match s {
        Sel::Edge(e) => now(*e).map(|k| *e = k).is_some(),
        _ => true,
    };
    if let Some(s) = cad.sketch.as_mut() {
        s.ts.convert.retain_mut(moved);
        s.ts.dim_picks.retain_mut(moved);
        s.ts.offset_edges = s.ts.offset_edges.iter().filter_map(|e| now(*e)).collect();
    }
    cad.selection.retain_mut(moved);
    cad.hover = None;
    cad.out.edges.extend(new);
    cad.out_changed();
}

thread_local! {
    /// Kernels of documents that went to a tab while a tool built the next one:
    /// `rebuild_system` keeps them with their tabs.
    static HANDED: std::cell::RefCell<Vec<(u64, Kernel)>> = const { std::cell::RefCell::new(vec![]) };
}

/// Bring the model up to date with the document.
pub fn rebuild(cad: &mut Cad, kernel: &mut Kernel) {
    // Opened or made by a tool, and built at once: in a kernel of its own, not in
    // that of the document it took the place of, which goes to its tab.
    if cad.fresh_kernel && cad.needs_rebuild && !cad.lent {
        cad.fresh_kernel = false;
        let old = std::mem::replace(kernel, Kernel::new());
        if let Some(id) = cad.park_kernel.take() {
            HANDED.with(|h| h.borrow_mut().push((id, old)));
        }
        if let Some(a) = &mut cad.asm {
            a.forget_shapes();
        }
    }
    if cad.in_assembly() {
        if cad.insert_next.is_some() {
            crate::assembly::place_inserted(cad, kernel);
        }
        if cad.hw.job.is_some() {
            crate::hardware::run(cad, kernel);
        }
        if cad.needs_rebuild {
            crate::assembly::rebuild(cad, kernel);
        }
        return;
    }
    if cad.needs_rebuild {
        let errors = cad.doc.apply_equations();
        cad.eq_errors = errors;
    }
    let preview = cad.pm.as_ref().is_some_and(|p| p.preview_dirty) || (cad.pm.is_some() && cad.needs_rebuild);
    if preview && nothing_picked(cad) {
        return;
    }
    if preview {
        let job = preview_job(cad);
        let Some(o) = compute_preview(kernel, job) else { return };
        apply_preview(cad, o);
        if let Some(pm) = cad.pm.as_mut() {
            pm.preview_dirty = false;
        }
        cad.needs_rebuild = false;
        return;
    }
    if !cad.needs_rebuild {
        return;
    }
    let upto = cad.sketch.as_ref().and_then(|s| cad.doc.index_of(s.feature)).map(|i| i + 1);
    mark_from_sketch(cad);
    let deleted = cad.after_delete.take();
    let mut problems = kernel.sync_converted_upto(&mut cad.doc, deleted.as_ref().map(|d| d.from), upto);
    let mut out = kernel.rebuild(&cad.doc, upto);
    out.errors.extend(problems.iter().cloned());
    // What broke because of a delete: the bar goes right under the first of
    // it, to be fixed there, and nothing after it is built meanwhile. A sketch
    // that lost its face or edges is not broken: it stays as it was, marked,
    // and so does what is made of it.
    if let Some(Deleted { from, errors: before, frames, moved: only_moved }) = deleted.filter(|_| upto.is_none()) {
        // A sketch on a face that went: its plane is now some other face.
        // It stays where it was instead, with an error (Edit Sketch Plane).
        let moved = |a: &Frame, b: &Frame| a.origin.distance(b.origin) > 1e-6 || a.normal().dot(b.normal()) < 1.0 - 1e-9;
        let mut lost = false;
        for f in cad.doc.features.iter_mut().skip(from) {
            if let FeatureKind::Sketch { plane: PlaneRef::Face(_), sketch } = &mut f.kind {
                let was = frames.get(&f.id).filter(|a| out.frames.get(&f.id).is_none_or(|b| moved(a, b)));
                if let Some(was) = was {
                    (sketch.plane_lost, sketch.last_plane) = (true, Some(*was));
                    lost = true;
                }
            }
        }
        if lost {
            // (Its converted edges, too, are looked for from where it lies.)
            problems = kernel.sync_converted_upto(&mut cad.doc, Some(from), upto);
            out = kernel.rebuild(&cad.doc, upto);
            // (What truly fails says why itself.)
            out.errors.extend(problems.iter().cloned());
        }
        // Moved past what it follows (a line of an earlier sketch, a face):
        // as with a feature it is made of, that cannot be. It goes back.
        if let Some((id, _)) = problems.iter().find(|p| only_moved && !before.contains(&p.0)) {
            let name = cad.feature_name(*id);
            cad.undo();
            cad.redo.pop();
            cad.needs_rebuild = true;
            cad.set_status(format!("Not moved: {name} would come before the edges or face it is drawn on."));
            return;
        }
        let n = cad.doc.active_len();
        if let Some(i) = cad.doc.features[..n].iter().position(|f| out.errors.contains_key(&f.id) && !before.contains(&f.id) && !problems.iter().any(|p| p.0 == f.id)) {
            let name = cad.doc.features[i].name.clone();
            if only_moved {
                cad.set_status(format!("{name} cannot be built in this order. Undo (Ctrl+Z) puts it back."));
            }
            // A sketch shows under the feature made of it: the bar goes under that.
            let id = cad.doc.features[i].id;
            let i = cad.doc.features[i + 1..n].iter().position(|f| f.kind.inputs().contains(&id)).map_or(i, |j| i + 1 + j);
            if i + 1 < n && !only_moved {
                cad.doc.rollback = Some(i + 1);
                out = kernel.rebuild(&cad.doc, None);
                let on: Vec<FeatureId> = cad.doc.features[..i + 1].iter().map(|f| f.id).collect();
                out.errors.extend(problems.into_iter().filter(|p| on.contains(&p.0)));
            }
            if !only_moved {
                cad.set_status(format!("{name} lost what it was built on. Rolled back to it: fix it, then Roll to End."));
            }
        } else if let Some((id, _)) = problems.iter().find(|p| !before.contains(&p.0)) {
            cad.set_status(format!("{} lost the face or edges it was drawn on. It stays where it was: Edit Sketch Plane gives it another plane.", cad.feature_name(*id)));
        }
    }
    cad.doc.note_split(&out.split);
    cad.doc.note_ports(&out.connects);
    cad.lost = kernel.lost_entities().clone();
    cad.out = out;
    let lines = shown_lines(cad);
    cad.out.edges.extend(lines);
    cad.refresh_hidden();
    cad.out_changed();
    cad.needs_rebuild = false;
    // Keep the session frame in sync with the (possibly moved) face.
    let frame = cad.sketch.as_ref().and_then(|s| cad.out.frames.get(&s.feature).copied());
    if let (Some(f), Some(s)) = (frame, cad.sketch.as_mut()) {
        s.frame = f;
    }
}

// ---------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------

/// Ask before throwing away unsaved work. Returns false to abort; what wanted
/// this is done again once the question is answered.
pub fn confirm_discard(cad: &mut Cad, next: crate::prompt::Next) -> bool {
    cad.pending = Some(next.clone());
    let mut free = may_discard(cad, next.clone());
    // Quitting: the other open documents with changes are asked about too.
    if next == crate::prompt::Next::Quit {
        let mut seen = vec![];
        while free && crate::tabs::next_unsaved(cad, &mut seen) {
            cad.pending = Some(next.clone());
            free = may_discard(cad, next.clone());
        }
    }
    cad.pending = None;
    free
}

fn may_discard(cad: &mut Cad, next: crate::prompt::Next) -> bool {
    crate::looks_ui::cancel(cad);
    // From a part back to its assembly: that is what would be lost.
    while cad.asm.as_ref().is_some_and(|a| a.way_back().is_some()) {
        if !crate::assembly::back(cad) {
            return false;
        }
    }
    if !crate::drawing::confirm(cad, next.clone()) {
        return false;
    }
    if !cad.dirty_file {
        return true;
    }
    let name = cad.doc.name.clone();
    match crate::prompt::ask(cad, &name, next) {
        platform::Answer::Save => {
            save_doc(cad, false);
            !cad.dirty_file
        }
        platform::Answer::Discard => true,
        platform::Answer::Cancel => false,
    }
}

pub fn new_doc(cad: &mut Cad) {
    if may_open(cad, crate::prompt::Next::NewPart) {
        fresh_doc(cad);
    }
}

/// Back to the start page.
pub fn close_doc(cad: &mut Cad) {
    if confirm_discard(cad, crate::prompt::Next::Close) && !crate::tabs::close_front(cad) {
        reset_doc(cad);
        cad.home = true;
    }
}

/// Another document comes to the front: the one there stays open as a tab
/// when it can, else it is replaced.
pub fn fresh_doc(cad: &mut Cad) {
    if crate::tabs::keep_front(cad) {
        cad.view_requests.push(ViewRequest::Std(crate::camera::StdView::Trimetric));
    } else {
        reset_doc(cad);
    }
}

/// May another document be opened? Yes when the one in front can stay open
/// beside it; else only once its changes are seen to.
pub fn may_open(cad: &mut Cad, next: crate::prompt::Next) -> bool {
    crate::tabs::keepable(cad) || confirm_discard(cad, next)
}

pub fn reset_doc(cad: &mut Cad) {
    let fresh = Cad { home: false, reverse_wheel: cad.reverse_wheel, ai_open: cad.ai_open, ai_text: std::mem::take(&mut cad.ai_text), options: cad.options.take(), notice: cad.notice.take(), out_version: cad.out_version + 1, shape_version: cad.shape_version + 1, preview_version: cad.preview_version + 1, tabs: std::mem::take(&mut cad.tabs), tab_at: cad.tab_at, tab_id: cad.tab_id, tab_next: cad.tab_next, clip_features: std::mem::take(&mut cad.clip_features), ..Cad::default() };
    *cad = fresh;
    cad.view_requests.push(ViewRequest::Std(crate::camera::StdView::Trimetric));
}

pub fn open_doc(cad: &mut Cad) {
    if may_open(cad, crate::prompt::Next::Open) {
        platform::open(platform::Pick::Part);
    }
}

/// The part that was asked for is here.
pub fn part_opened(cad: &mut Cad, file: platform::Opened) {
    // A kind of file a plugin opens.
    if crate::plugins::formats::opened(cad, &file) {
        return;
    }
    if mendy_document::import::foreign(&file.name) {
        // Read again, as bytes.
        let bytes = match &file.path {
            Some(p) => std::fs::read(p).map_err(|e| e.to_string()),
            None => match file.bytes {
                Some(b) => Ok(b),
                None => file.text.map(String::into_bytes),
            },
        };
        crate::import_ui::open_later(cad, &file.name, file.path.as_deref(), bytes);
        return;
    }
    if let Some(p) = file.path.as_deref().filter(|_| !platform::WEB) {
        if crate::tabs::to_open_one(cad, p) {
            return;
        }
    }
    if mendy_document::files::kind(&file.name) == Some(mendy_document::files::Kind::Drawing) {
        crate::drawing::opened(cad, file);
        return;
    }
    if mendy_document::files::kind(&file.name) == Some(mendy_document::files::Kind::Assembly) {
        crate::assembly::opened(cad, file);
        return;
    }
    match file.text.and_then(|s| Document::from_json(&s)) {
        Ok(mut doc) => {
            crate::bodies::refresh(&mut doc, file.path.as_deref().and_then(|p| p.parent()), 0);
            fresh_doc(cad);
            // Named as its file is (renamed outside, or kept in the browser
            // under this name), not as it was when last saved.
            doc.name = mendy_document::files::stem(&file.name).to_string();
            cad.doc = doc;
            cad.path = file.path;
            cad.recent_note = true;
            cad.needs_rebuild = true;
            cad.opening = true;
            cad.view_requests.push(ViewRequest::Fit);
        }
        Err(e) => cad.set_status(format!("Open failed: {e}")),
    }
}

pub fn save_doc(cad: &mut Cad, save_as: bool) {
    crate::plugins::feature::leave(cad);
    crate::assembly::layout::close(cad);
    if cad.in_assembly() {
        crate::assembly::save(cad, save_as);
        return;
    }
    if cad.sketch.is_some() {
        exit_sketch(cad, true);
    }
    // Not asked where to put it: a part may live in the assembly.
    if !save_as && crate::assembly::save_virtual(cad) {
        return;
    }
    // The browser keeps it (see stored); Save As asks the name first.
    if platform::WEB {
        if save_as {
            crate::stored::ask_name(&cad.doc.name);
            return;
        }
        let name = format!("{}.{}", cad.doc.name, mendy_document::files::PART);
        crate::stored::put(&name, &cad.doc.to_json());
        cad.set_status(format!("Saving {name}…"));
        cad.mark_saved();
        return;
    }
    let path = match (&cad.path, save_as) {
        (Some(p), false) => p.clone(),
        _ => {
            let Some(p) = platform::save_path("Mendy CAD Part", mendy_document::files::PART, &cad.doc.name) else { return };
            p
        }
    };
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        cad.doc.name = stem.to_string();
    }
    let shot = crate::preview::model(cad);
    let text = crate::preview::with(&cad.doc.to_json(), &shot, &path);
    match platform::write_atomic(&path, &text) {
        Ok(()) => {
            crate::preview::saved(cad, &shot, &path, &text);
            cad.set_status(format!("Saved {}", path.display()));
            cad.path = Some(path);
            cad.mark_saved();
            cad.recent_note = true;
        }
        Err(e) => cad.set_status(format!("Save failed: {e}")),
    }
}

/// What File > Export writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Step,
    Stl,
    Obj,
    ThreeMf,
    Ifc,
    /// For web pages: with colors and appearances.
    Glb,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Step => "step",
            Format::Stl => "stl",
            Format::Obj => "obj",
            Format::ThreeMf => "3mf",
            Format::Ifc => "ifc",
            Format::Glb => "glb",
        }
    }

    pub fn of_path(p: &std::path::Path) -> Option<Format> {
        match p.extension()?.to_str()?.to_lowercase().as_str() {
            "step" | "stp" => Some(Format::Step),
            "stl" => Some(Format::Stl),
            "obj" => Some(Format::Obj),
            "3mf" => Some(Format::ThreeMf),
            "ifc" => Some(Format::Ifc),
            "glb" => Some(Format::Glb),
            _ => None,
        }
    }
}

/// The model written in one of the formats.
pub fn export_bytes(cad: &Cad, kernel: &mendy_kernel::Kernel, f: Format) -> Result<Vec<u8>, String> {
    export_bytes_of(cad, kernel, f, None)
}

/// The same of some bodies only, by their numbers.
pub fn export_bytes_of(cad: &Cad, kernel: &mendy_kernel::Kernel, f: Format, only: Option<&[usize]>) -> Result<Vec<u8>, String> {
    let mut bytes = vec![];
    match f {
        Format::Step => match only {
            Some(b) => kernel.write_step_of(b, &mut bytes)?,
            None => kernel.write_step(&mut bytes)?,
        },
        Format::Stl => match only {
            Some(b) => kernel.write_stl_of(b, &mut bytes)?,
            None => kernel.write_stl(&mut bytes)?,
        },
        Format::Obj | Format::ThreeMf => {
            let bodies = meshes_of(cad, kernel, only)?;
            bytes = if f == Format::Obj { mendy_document::export::obj(&bodies).into_bytes() } else { mendy_document::export::three_mf(&bodies) };
        }
        Format::Ifc => bytes = ifc_text(cad, kernel, only)?.into_bytes(),
        Format::Glb => bytes = crate::glb::write(cad, only)?,
    }
    Ok(bytes)
}

fn meshes_of(cad: &Cad, kernel: &mendy_kernel::Kernel, only: Option<&[usize]>) -> Result<Vec<mendy_document::export::MeshBody>, String> {
    match only {
        Some(b) => kernel.mesh_bodies_of(b, &|i| cad.body_name(i)),
        None => kernel.mesh_bodies(&|i| cad.body_name(i)),
    }
}

/// The model as IFC4, for Revit and other BIM programs: each body with the
/// color and appearance most of its faces have.
pub fn ifc_text(cad: &Cad, kernel: &mendy_kernel::Kernel, only: Option<&[usize]>) -> Result<String, String> {
    use mendy_document::export::{IfcBody, ifc};
    let meshes = meshes_of(cad, kernel, only)?;
    let bodies = meshes
        .into_iter()
        .zip((0..).filter(|i| only.is_none_or(|o| o.contains(i))))
        .map(|(mesh, i)| {
            let mut count: Vec<(&mendy_document::looks::Appearance, usize)> = vec![];
            for f in (0..cad.out.faces.len()).filter(|f| cad.out.faces[*f].solid == i) {
                if let Some(a) = cad.looks.of(f) {
                    match count.iter_mut().find(|c| c.0 == a) {
                        Some(c) => c.1 += 1,
                        None => count.push((a, 1)),
                    }
                }
            }
            match count.iter().max_by_key(|c| c.1) {
                Some((a, _)) => IfcBody { mesh, color: a.color, transparency: a.transparency, material: if a.name.trim().is_empty() { "Default".into() } else { a.name.clone() } },
                None => IfcBody { mesh, color: cad.doc.color, transparency: 0.0, material: "Default".into() },
            }
        })
        .collect::<Vec<_>>();
    let secs = platform::unix_secs().max(0.0) as u64;
    let name = if cad.doc.name.trim().is_empty() { "Mendy CAD model" } else { cad.doc.name.as_str() };
    Ok(ifc(name, &bodies, secs, env!("CARGO_PKG_VERSION")))
}

pub fn export(cad: &mut Cad, kernel: &KernelRes, step: bool) {
    export_as(cad, kernel, if step { Format::Step } else { Format::Stl });
}

pub fn export_as(cad: &mut Cad, kernel: &KernelRes, format: Format) {
    export_some(cad, kernel, format, None);
}

/// What the Export menu of a body asked for.
pub fn export_asked(cad: &mut Cad, kernel: &KernelRes) {
    if cad.export_req.is_some() && let Some((format, bodies)) = cad.export_req.take() {
        export_some(cad, kernel, format, Some(bodies));
    }
}

/// The name a file of the model gets, or of these bodies of it.
pub fn export_name(cad: &Cad, only: Option<&[usize]>) -> String {
    match only {
        Some([b]) => crate::bodies::file_name(&format!("{}-{}", cad.doc.name, cad.body_name(*b))),
        Some(b) => crate::bodies::file_name(&format!("{}-{} bodies", cad.doc.name, b.len())),
        None => cad.doc.name.clone(),
    }
}

fn export_some(cad: &mut Cad, kernel: &KernelRes, format: Format, only: Option<Vec<usize>>) {
    if wait_for_build(cad) {
        return;
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild || cad.asm.as_ref().is_some_and(|a| a.busy()) {
        cad.set_status("Finish the current sketch or command before exporting.");
        return;
    }
    let file = export_name(cad, only.as_deref());
    let (name, ext) = match format {
        Format::Step => ("STEP AP214", "step"),
        Format::Stl => ("STL", "stl"),
        Format::Obj => ("Wavefront OBJ", "obj"),
        Format::ThreeMf => ("3MF (3D printing)", "3mf"),
        Format::Ifc => ("IFC 4 (Revit, BIM)", "ifc"),
        Format::Glb => ("GLB (web pages)", "glb"),
    };
    if platform::WEB {
        let file = format!("{file}.{ext}");
        match export_bytes_of(cad, &kernel.0, format, only.as_deref()) {
            Ok(bytes) => {
                platform::download(&file, &bytes);
                cad.set_status(format!("Downloaded {file}"));
            }
            Err(e) => cad.set_status(format!("Export failed: {e}")),
        }
        return;
    }
    let Some(p) = platform::save_path(name, ext, &file) else { return };
    let r = export_bytes_of(cad, &kernel.0, format, only.as_deref()).and_then(|b| platform::write_atomic(&p, b).map_err(|e| e.to_string()));
    match r {
        Ok(()) => cad.set_status(format!("Exported {}", p.display())),
        Err(e) => cad.set_status(format!("Export failed: {e}")),
    }
}

/// The last flat pattern of the part, and whether it is shown.
pub fn flat_pattern(cad: &Cad) -> Option<(FeatureId, bool)> {
    use mendy_document::extra::Extra;
    cad.doc.features[..cad.doc.active_len()].iter().rev().find(|f| matches!(f.kind, FeatureKind::Extra(Extra::FlatPattern {}))).map(|f| (f.id, !f.suppressed))
}

/// Unbend the sheet, or bend it again. The flat pattern always comes last.
pub fn toggle_flat(cad: &mut Cad) {
    use mendy_document::extra::Extra;
    if cad.sketch.is_some() || cad.pm.is_some() || cad.in_assembly() {
        return;
    }
    let sheet = |k: &FeatureKind| matches!(k, FeatureKind::Extra(Extra::SheetBase { .. } | Extra::LoftedBend { .. } | Extra::ConvertSheet { .. }));
    if !cad.doc.features[..cad.doc.active_len()].iter().any(|f| sheet(&f.kind) && !f.suppressed) {
        return cad.set_status("There is no sheet metal in this part yet. Begin with Base Flange/Tab, Lofted Bend or Convert to Sheet Metal.");
    }
    cad.checkpoint();
    cad.selection.clear();
    match flat_pattern(cad) {
        Some((id, true)) => {
            // It is made anew, after what may be added in between.
            cad.doc.delete(id);
        }
        Some((id, false)) => {
            cad.doc.delete(id);
            cad.doc.add_feature(FeatureKind::Extra(Extra::FlatPattern {}));
        }
        None => {
            cad.doc.add_feature(FeatureKind::Extra(Extra::FlatPattern {}));
        }
    }
    cad.dirty_file = true;
    cad.needs_rebuild = true;
    cad.view_requests.push(ViewRequest::Fit);
}

/// The flat pattern as a drawing in full size: what is cut, and where to bend.
pub fn flat_dxf(flat: &mendy_kernel::sheet::Flat) -> String {
    use mendy_document::plot::{Dash, Page, Prim, dxf};
    let all = || flat.outlines.iter().flatten().copied().chain(flat.bends.iter().flat_map(|b| [b.0, b.1]));
    let (lo, hi) = all().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), p| (a.min(p), b.max(p)));
    let line = |pts: Vec<DVec2>, dash| Prim::Line { pts: pts.into_iter().map(|p| p - lo).collect(), width: 0.25, dash, color: [0, 0, 0] };
    let mut prims: Vec<Prim> = flat.outlines.iter().map(|l| line(l.clone(), Dash::Solid)).collect();
    prims.extend(flat.bends.iter().map(|b| line(vec![b.0, b.1], Dash::Center)));
    // A bend table under the pattern, and the bends named beside their lines.
    let size = hi - lo;
    let h = (size.x.max(size.y) / 80.0).clamp(2.5, 10.0);
    let text = |at: DVec2, s: String, angle: f64, align: f64| Prim::Text { at, height: h, text: s, angle, align, color: [0, 0, 0] };
    let mut low = 0.0;
    if !flat.table.is_empty() {
        for (i, b) in flat.table.iter().enumerate() {
            let (a, c) = (b.line.0 - lo, b.line.1 - lo);
            let d = (c - a).normalize_or_zero();
            let mut angle = d.y.atan2(d.x);
            if angle.abs() > std::f64::consts::FRAC_PI_2 + 1e-9 {
                angle += if angle > 0.0 { -std::f64::consts::PI } else { std::f64::consts::PI };
            }
            let side = DVec2::new(-angle.sin(), angle.cos());
            prims.push(text((a + c) / 2.0 + side * (h * 0.4), format!("B{}", i + 1), angle, 0.5));
        }
        let row = h * 1.8;
        let top = -2.0 * h;
        prims.push(text(DVec2::new(0.0, top), "BEND TABLE".into(), 0.0, 0.0));
        let cols = [0.0, 6.0 * h, 12.0 * h, 18.0 * h];
        for (j, head) in ["TAG", "DIRECTION", "ANGLE", "INSIDE RADIUS"].iter().enumerate() {
            prims.push(text(DVec2::new(cols[j], top - row), head.to_string(), 0.0, 0.0));
        }
        for (i, b) in flat.table.iter().enumerate() {
            let y = top - row * (i as f64 + 2.0);
            let cells = [format!("B{}", i + 1), (if b.up { "UP" } else { "DOWN" }).to_string(), format!("{:.1}%%d", b.angle_deg), format!("{:.2}", b.radius)];
            for (j, c) in cells.into_iter().enumerate() {
                prims.push(text(DVec2::new(cols[j], y), c, 0.0, 0.0));
            }
        }
        low = top - row * (flat.table.len() as f64 + 2.0) - h;
    }
    if low < 0.0 {
        // Everything moves up so that the page starts at zero.
        let by = DVec2::new(0.0, -low);
        for p in &mut prims {
            match p {
                Prim::Line { pts, .. } => pts.iter_mut().for_each(|q| *q += by),
                Prim::Text { at, .. } | Prim::Picture { at, .. } => *at += by,
                Prim::Fill { polys, .. } => polys.iter_mut().flatten().for_each(|q| *q += by),
            }
        }
    }
    dxf(&Page { size: DVec2::new(size.x.max(24.0 * h), size.y - low), prims })
}

pub fn export_flat(cad: &mut Cad, kernel: &KernelRes) {
    if wait_for_build(cad) {
        return;
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild || cad.in_assembly() {
        cad.set_status("Finish the current sketch or command before exporting.");
        return;
    }
    let flat = match kernel.0.flat_pattern() {
        Ok(f) => f,
        Err(e) => return cad.set_status(e),
    };
    let text = flat_dxf(&flat);
    if platform::WEB {
        let file = format!("{}_flat.dxf", cad.doc.name);
        platform::download(&file, text.as_bytes());
        return cad.set_status(format!("Downloaded {file}"));
    }
    let Some(p) = platform::save_path("DXF", "dxf", &format!("{}_flat", cad.doc.name)) else { return };
    match platform::write_atomic(&p, text) {
        Ok(()) => cad.set_status(format!("Exported {}", p.display())),
        Err(e) => cad.set_status(format!("Export failed: {e}")),
    }
}

/// One STL file for every body, numbered.
pub fn export_bodies(cad: &mut Cad, kernel: &KernelRes) {
    if wait_for_build(cad) {
        return;
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild || cad.asm.as_ref().is_some_and(|a| a.busy()) {
        cad.set_status("Finish the current sketch or command before exporting.");
        return;
    }
    if platform::WEB {
        for i in 0..kernel.0.body_count() {
            let mut bytes = vec![];
            if let Err(e) = kernel.0.write_stl_body(i, &mut bytes) {
                cad.set_status(format!("Export failed: {e}"));
                return;
            }
            platform::download(&format!("{}_{}.stl", cad.doc.name, i + 1), &bytes);
        }
        cad.set_status(format!("Downloaded {} STL file(s)", kernel.0.body_count()));
        return;
    }
    let Some(p) = platform::save_path("STL", "stl", &cad.doc.name) else { return };
    match kernel.0.export_stl_bodies(&p) {
        Ok(n) => cad.set_status(format!("Exported {n} STL file(s) next to {}", p.display())),
        Err(e) => cad.set_status(format!("Export failed: {e}")),
    }
}
