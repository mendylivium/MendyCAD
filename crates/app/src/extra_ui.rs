//! PropertyManager and picking of the extra features, and the small sketch
//! dialogs (equation curve, relations).

use bevy_egui::egui;
use mendy_document::extra::{TrimCorner, DeformKind, Stiffness, FlexHold, FlexKind, Pick, SurfOp, CombineOp, FlangePlace, Extra, FillLayout, SeedShape, GeoRef, PointRef, FaceMove};
use mendy_document::extra::ExtraKind;
use mendy_document::planes::{PlaneGeo, PlaneRel};
use mendy_document::sketch::DefinitionState;
use mendy_document::*;

use crate::choice::{Pic, choices};
use crate::commands::{NO_SKETCH, sel_to_plane};
use crate::state::*;
use crate::ui::{Removed, combo, group_opt, name_cell, mm_field, num_field, sel_list};

/// Edge, round face or reference axis to turn about.
pub fn axis_of(cad: &Cad, s: &Sel) -> Option<AxisRef> {
    match s {
        Sel::Edge(e) => cad.out.edges.get(*e).map(|e| AxisRef::Edge(e.edge_ref())),
        Sel::Face(f) => cad.out.faces.get(*f).filter(|f| f.axis.is_some()).map(|f| AxisRef::Face(f.face_ref())),
        Sel::SketchLine(id, e) => Some(AxisRef::Sketch(*id, *e)),
        Sel::Feature(id) if cad.out.axes.contains_key(id) => Some(AxisRef::Feature(*id)),
        _ => None,
    }
}

/// An axis as its selection box shows it.
pub fn axis_name(cad: &Cad, a: &AxisRef) -> String {
    match a {
        AxisRef::Std(s) => format!("{s:?} axis"),
        AxisRef::Edge(_) => "Edge<1>".to_string(),
        AxisRef::Face(_) => "Face<1>".to_string(),
        AxisRef::Feature(id) => cad.feature_name(*id),
        AxisRef::Sketch(id, e) => format!("Line{}@{}", e + 1, cad.feature_name(*id)),
    }
}

/// A pick as a point: the origin, a reference point, a vertex or the middle
/// of an edge, or (`faces`) the middle of a face.
pub fn point_of(cad: &Cad, s: &Sel, faces: bool) -> Option<PointRef> {
    match s {
        Sel::Origin => Some(PointRef::Origin),
        Sel::Feature(id) if cad.out.points.contains_key(id) || cad.out.triads.contains_key(id) => Some(PointRef::Feature(*id)),
        Sel::Edge(e) => cad.out.edges.get(*e).map(|e| PointRef::Edge(e.edge_ref(), cad.pick_vertex.unwrap_or(mendy_document::sketch::EdgeSpot::Mid))),
        Sel::SketchPoint(id, p) => Some(PointRef::Sketch(*id, *p)),
        Sel::Face(f) if faces => cad.out.faces.get(*f).map(|f| PointRef::Face(f.face_ref())),
        _ => None,
    }
}

/// What a point reference is called in a selection box.
fn point_name(cad: &Cad, p: &PointRef) -> String {
    use mendy_document::sketch::EdgeSpot;
    match p {
        PointRef::Origin => "Origin".into(),
        PointRef::At(v) => format!("({:.2}, {:.2}, {:.2})", v.x, v.y, v.z),
        PointRef::Edge(_, EdgeSpot::Start | EdgeSpot::End) => "Vertex<1>".into(),
        PointRef::Edge(_, EdgeSpot::Center) => "Center of Edge<1>".into(),
        PointRef::Edge(..) => "Middle of Edge<1>".into(),
        PointRef::Face(_) => "Center of Face<1>".into(),
        PointRef::Feature(id) => cad.feature_name(*id),
        PointRef::Sketch(id, p) => format!("Point{}@{}", p, cad.feature_name(*id)),
    }
}

/// Where a point reference is, in the model as it is shown.
fn point_at(cad: &Cad, p: &PointRef) -> Option<DVec3> {
    Some(match p {
        PointRef::Origin => DVec3::ZERO,
        PointRef::At(v) => *v,
        PointRef::Feature(id) => cad.out.points.get(id).copied().or_else(|| cad.out.triads.get(id).map(|f| f.origin))?,
        PointRef::Face(r) => cad.out.faces.get(crate::scene::find_face(cad, r)?)?.center,
        PointRef::Edge(r, spot) => crate::view::edge_spots(cad.out.edges.get(crate::scene::find_edge(cad, r)?)?).into_iter().find(|x| x.0 == *spot)?.1,
        PointRef::Sketch(id, n) => {
            let (sk, f) = (cad.doc.sketch(*id)?, cad.out.frames.get(id)?);
            f.to_world(sk.points.get(*n).filter(|p| !p.deleted)?.pos)
        }
    })
}

/// Points the open command is made from, and the one pointed at: (where,
/// pointed at).
pub fn point_marks(cad: &Cad) -> Vec<(DVec3, bool)> {
    let Some(FeatureKind::Extra(e)) = cad.pm.as_ref().map(|p| &p.draft) else { return vec![] };
    let at: Vec<PointRef> = match e {
        Extra::PlaneThrough { refs, .. } => refs.iter().filter_map(|r| if let GeoRef::Point(p) = r { Some(*p) } else { None }).collect(),
        Extra::RefPoint { at, .. } | Extra::CoordSys { origin: at, .. } => at.iter().copied().collect(),
        _ => vec![],
    };
    let hot = if let Some(Sel::SketchPoint(id, p)) = cad.hover { point_at(cad, &PointRef::Sketch(id, p)) } else { None };
    at.iter().filter_map(|p| point_at(cad, p)).map(|p| (p, false)).chain(hot.map(|p| (p, true))).collect()
}

/// What the references of a plane are, in the model as it is shown.
fn plane_geos(cad: &Cad, refs: &[GeoRef]) -> Option<Vec<PlaneGeo>> {
    refs.iter()
        .map(|r| {
            Some(match r {
                GeoRef::Point(p) => PlaneGeo::Point(point_at(cad, p)?),
                GeoRef::Plane(p) => PlaneGeo::Plane(cad.plane_ref_frame(p).or_else(|| if let PlaneRef::Feature(id) = p { cad.out.triads.get(id).copied() } else { None })?),
                GeoRef::Edge(e) => PlaneGeo::edge(&cad.out.edges.get(crate::scene::find_edge(cad, e)?)?.fine)?,
                GeoRef::Line(AxisRef::Sketch(id, e)) => {
                    let (a, b) = line_ends(cad, *id, *e)?;
                    PlaneGeo::Line { at: a, dir: (b - a).try_normalize()?, sketch: cad.out.frames.get(id).map(|f| f.normal()) }
                }
                GeoRef::Line(AxisRef::Feature(id)) => {
                    let (at, dir) = *cad.out.axes.get(id)?;
                    PlaneGeo::Line { at, dir: dir.try_normalize()?, sketch: None }
                }
                GeoRef::Round(f) => cad.out.faces.get(crate::scene::find_face(cad, f)?)?.round()?,
                // Only the kernel knows where these end.
                GeoRef::Curve(_) => PlaneGeo::Curve([(DVec3::ZERO, DVec3::X); 2]),
                GeoRef::Line(_) => return None,
            })
        })
        .collect()
}

/// Whether the references of the plane being made say where it is: the plane,
/// or what is missing. None: only the kernel can tell.
pub fn plane_state(cad: &Cad, k: &FeatureKind) -> Option<Result<Frame, String>> {
    let FeatureKind::Extra(Extra::PlaneThrough { refs, rels, offset, angle_deg, other, .. }) = k else { return None };
    if mendy_document::extra::old_plane(refs, rels) || refs.iter().any(|r| matches!(r, GeoRef::Curve(_))) {
        return None;
    }
    let given: Vec<_> = plane_geos(cad, refs)?.into_iter().enumerate().map(|(i, g)| (g, rels.get(i).copied().flatten())).collect();
    let how = mendy_document::planes::relations(&given);
    let given: Vec<_> = given.into_iter().zip(how).map(|((g, _), k)| (g, k)).collect();
    Some(mendy_document::planes::solve(&given, *offset, *angle_deg, *other))
}

/// What is picked, for a plane to be made from.
fn plane_pick(cad: &Cad, s: &Sel) -> Option<GeoRef> {
    use mendy_document::sketch::{EdgeSpot, EntityKind};
    if let Sel::Edge(e) = s {
        // A vertex clicked is a point; the rest of an edge is the edge.
        return match point_of(cad, s, false) {
            Some(p @ PointRef::Edge(_, spot)) if spot != EdgeSpot::Mid => Some(GeoRef::Point(p)),
            _ => cad.out.edges.get(*e).map(|e| GeoRef::Edge(e.edge_ref())),
        };
    }
    if let Some(p) = point_of(cad, s, false) {
        return Some(GeoRef::Point(p));
    }
    if let Some(p) = sel_to_plane(cad, s) {
        return Some(GeoRef::Plane(p));
    }
    match (axis_of(cad, s), s) {
        (Some(AxisRef::Face(f)), _) => return Some(GeoRef::Round(f)),
        (Some(a), _) => return Some(GeoRef::Line(a)),
        (None, Sel::Feature(id)) => {
            // A sketch of a single line is that line; others are curves.
            if let Some(sk) = cad.doc.sketch(*id) {
                let drawn: Vec<_> = sk.live_entities().filter(|(_, e)| e.reference.is_none()).collect();
                if let [(i, e)] = drawn[..] {
                    if matches!(e.kind, EntityKind::Line { .. }) {
                        return Some(GeoRef::Line(AxisRef::Sketch(*id, i)));
                    }
                }
                return (!drawn.is_empty()).then_some(GeoRef::Curve(*id));
            }
            cad.doc.get(*id).filter(|f| f.kind.is_curve()).map(|_| GeoRef::Curve(*id))
        }
        _ => None,
    }
}

/// Is the Plane command open? It takes planes and everything else.
pub fn wants_any(cad: &Cad) -> bool {
    cad.pm.as_ref().is_some_and(|p| matches!(p.focus, PmFocus::Extra(_)) && matches!(p.draft, FeatureKind::Extra(Extra::PlaneThrough { .. })))
}

/// Does the open command take an edge, to draw its profile there?
pub fn begins_at_edge(cad: &Cad) -> bool {
    matches!(&cad.pm, Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::MiterFlange { sketch: NO_SKETCH, .. }), .. }))
}

/// Can the open command use a point of a sketch?
pub fn wants_point(cad: &Cad) -> bool {
    cad.pm.as_ref().is_some_and(|p| match (&p.draft, p.focus) {
        (FeatureKind::Extra(Extra::PlaneThrough { .. } | Extra::RefPoint { .. }), PmFocus::Extra(_)) => true,
        (FeatureKind::Extra(Extra::CoordSys { .. }), PmFocus::Extra(slot)) => slot == 0,
        _ => false,
    })
}

/// Can the open command use one line of a sketch?
pub fn wants_line(cad: &Cad) -> bool {
    cad.pm.as_ref().is_some_and(|p| match p.focus {
        PmFocus::Axis | PmFocus::Axis2 => true,
        PmFocus::Plane => matches!(p.draft, FeatureKind::RefPlane { .. }),
        PmFocus::Extra(_) => matches!(p.draft, FeatureKind::Extra(Extra::Axis { .. } | Extra::PlaneAngle { .. } | Extra::PlaneNormal { .. } | Extra::PlaneThrough { .. } | Extra::CoordSys { .. })),
        _ => false,
    })
}

/// Is a sketch drawn and pickable? Visible ones are, and so is the one the
/// open command is made from, as in SolidWorks.
pub fn sketch_shown(cad: &Cad, id: FeatureId) -> bool {
    cad.doc.visible(id) || cad.pm.as_ref().is_some_and(|p| p.draft.inputs().contains(&id))
}

/// Sketch lines the open command refers to.
pub fn line_refs(k: &FeatureKind) -> Vec<(FeatureId, usize)> {
    if let FeatureKind::Revolve { sketch, axis, edge_axis, .. } = k {
        return match (edge_axis, axis) {
            (Some(AxisRef::Sketch(id, e)), _) => vec![(*id, *e)],
            (None, Some(e)) => vec![(*sketch, *e)],
            _ => vec![],
        };
    }
    let axes = match k {
        FeatureKind::Extra(Extra::PlaneThrough { refs, .. }) => refs.iter().map(|r| if let GeoRef::Line(a) = r { Some(*a) } else { None }).collect(),
        FeatureKind::LinearPattern { dir, dir2, .. } => vec![Some(*dir), dir2.map(|d| d.0)],
        FeatureKind::CircularPattern { axis, .. } => vec![Some(*axis)],
        FeatureKind::Extra(Extra::Axis { along, .. }) => vec![*along],
        FeatureKind::Extra(Extra::PlaneAngle { axis, .. }) => vec![*axis],
        FeatureKind::Extra(Extra::PlaneNormal { curve, line: Some(e), .. }) => vec![Some(AxisRef::Sketch(*curve, *e))],
        _ => vec![],
    };
    axes.into_iter().flatten().filter_map(|a| if let AxisRef::Sketch(id, e) = a { Some((id, e)) } else { None }).collect()
}

/// Ends of a sketch line, in space.
pub fn line_ends(cad: &Cad, id: FeatureId, e: usize) -> Option<(DVec3, DVec3)> {
    let (sk, f) = (cad.doc.sketch(id)?, cad.out.frames.get(&id)?);
    let (a, b) = sk.line_points(e).filter(|_| !sk.entities[e].deleted)?;
    Some((f.to_world(sk.p(a)), f.to_world(sk.p(b))))
}

/// A line picked in the Plane command: a plane through it, square to the
/// base when the line lies along that, else to the plane of its sketch.
pub fn plane_through_line(cad: &mut Cad, id: FeatureId, e: usize) -> bool {
    let Some((a, b)) = line_ends(cad, id, e) else { return false };
    let Some(FeatureKind::Sketch { plane, .. }) = cad.doc.get(id).map(|f| &f.kind) else { return false };
    let own = *plane;
    let frame = |p: &PlaneRef| match p {
        PlaneRef::Std(s) => Some(s.frame()),
        PlaneRef::Feature(id) => cad.out.frames.get(id).copied(),
        PlaneRef::Face(r) => crate::scene::find_face(cad, r).map(|i| cad.out.faces[i].frame()),
    };
    let Some(FeatureKind::RefPlane { base, .. }) = cad.pm.as_ref().map(|p| &p.draft) else { return false };
    let along = frame(base).is_some_and(|f| f.normal().dot((b - a).normalize_or_zero()).abs() < 1e-6);
    let base = if along { *base } else { own };
    let Some(pm) = cad.pm.as_mut() else { return false };
    pm.draft = FeatureKind::Extra(Extra::PlaneAngle { base: Some(base), axis: Some(AxisRef::Sketch(id, e)), angle_deg: 90.0 });
    pm.cmd = CadCmd::Extra(mendy_document::extra::ExtraKind::PlaneAngle);
    pm.focus = PmFocus::Extra(0);
    pm.preview_dirty = true;
    true
}

/// Does this selection box take a plane?
pub fn wants_plane(k: &FeatureKind, slot: u8) -> bool {
    match k {
        FeatureKind::Extra(Extra::PlaneAngle { .. }) => slot == 0,
        FeatureKind::Extra(Extra::PlaneMid { .. } | Extra::PlaneThrough { .. }) => true,
        FeatureKind::Extra(Extra::Draft { .. }) => slot == 0,
        FeatureKind::Extra(Extra::TrimExtend { .. }) => slot == 1,
        FeatureKind::Extra(Extra::SurfaceExtrude { sketch, .. } | Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. } | Extra::SweptFlange { sketch, .. } | Extra::MiterFlange { sketch, .. }) => *sketch == NO_SKETCH,
        FeatureKind::Extra(Extra::Surf(s)) => match s.op.slots().get(slot as usize).map(|x| x.0) {
            Some(Pick::Plane) => true,
            // A plane to draw the first sketch on.
            Some(Pick::Sketch) => slot == 0 && s.op == SurfOp::Revolve && s.sketches.is_empty(),
            _ => false,
        },
        _ => false,
    }
}

/// A sketch square to a straight edge, at the end of it nearer to `near`; the
/// command goes on with it.
fn profile_at(cad: &mut Cad, r: EdgeRef, near: Option<DVec3>, cmd: CadCmd) -> bool {
    use mendy_document::sketch::EdgeSpot;
    let straight = crate::scene::find_edge(cad, &r).is_some_and(|i| matches!(PlaneGeo::edge(&cad.out.edges[i].fine), Some(PlaneGeo::Line { .. })));
    if !straight {
        cad.set_status("Select a straight edge of the sheet.");
        return true;
    }
    let spot = if near.is_some_and(|p| p.distance(r.b) < p.distance(r.a)) { EdgeSpot::End } else { EdgeSpot::Start };
    let refs = vec![GeoRef::Edge(r), GeoRef::Point(PointRef::Edge(r, spot))];
    let kind = FeatureKind::Extra(Extra::PlaneThrough { refs, offset: 0.0, flip: false, rels: vec![Some(PlaneRel::Perpendicular), Some(PlaneRel::Coincident)], angle_deg: 45.0, other: false });
    let Some(Ok(frame)) = plane_state(cad, &kind) else {
        cad.set_status("The sketch could not be started at this edge.");
        return true;
    };
    let before = cad.doc.clone();
    let id = cad.doc.add_feature(kind);
    cad.out.frames.insert(id, frame);
    cad.pm = None;
    crate::commands::start_sketch(cad, PlaneRef::Feature(id), AfterSketch::Command(cmd));
    if let Some(s) = &mut cad.sketch {
        // (Leaving it empty takes the plane away too.)
        s.before = before;
    }
    cad.set_status("Draw the profile from the corner of the sheet with lines and arcs, then exit the sketch.");
    true
}

/// The straight edge that a profile, in a plane square to it, starts at.
fn edge_at_profile(cad: &Cad, id: FeatureId) -> Option<EdgeRef> {
    let (s, f) = (cad.doc.sketch(id)?, cad.out.frames.get(&id)?);
    let chains = mendy_document::profile::open_chains(s).ok()?;
    let c = chains.first()?;
    let ends = [c.first()?.start(), mendy_document::profile::seg_end(c.last()?)].map(|q| f.to_world(q));
    let off = |e: &EdgeRef| {
        let d = (e.b - e.a).normalize_or_zero();
        ends.iter().map(|p| (*p - e.a).cross(d).length()).fold(f64::INFINITY, f64::min)
    };
    let square = |e: &EdgeRef| (e.b - e.a).normalize_or_zero().dot(f.normal()).abs() > 1.0 - 1e-6 && ((e.a + e.b) / 2.0).distance(e.mid) < 1e-6;
    // At this end of it, where edges lie in one line.
    let near = |e: &EdgeRef| e.a.distance(ends[0]).min(e.b.distance(ends[0]));
    cad.out.edges.iter().map(|e| e.edge_ref()).filter(|e| square(e) && off(e) < 1e-4).min_by(|a, b| near(a).total_cmp(&near(b)))
}

fn flip<T>(v: &mut Vec<T>, x: T, same: impl Fn(&T) -> bool) {
    match v.iter().position(same) {
        Some(i) => {
            v.remove(i);
        }
        None => v.push(x),
    }
}

/// Give a pick to selection box `slot`. Returns true when used.
pub fn pick(cad: &mut Cad, s: Sel, slot: u8) -> bool {
    let plane = sel_to_plane(cad, &s);
    let axis = axis_of(cad, &s);
    let body = cad.body_of(&s).and_then(|b| cad.body_mark(b));
    let edge = if let Sel::Edge(e) = s { cad.out.edges.get(e).map(|e| e.edge_ref()) } else { None };
    let feature = if let Sel::Feature(id) = s { cad.doc.get(id) } else { None };
    let sketch = feature.filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| f.id);
    let curve = feature.filter(|f| f.kind.is_curve()).map(|f| f.id).or(sketch);
    let solid = feature.filter(|f| f.kind.is_tool_feature()).map(|f| f.id);
    let face = if let Sel::Face(i) = s { cad.out.faces.get(i).cloned() } else { None };
    let clicked = cad.pick_point;
    let for_plane = if wants_any(cad) { plane_pick(cad, &s) } else { None };
    let point = point_of(cad, &s, matches!(cad.pm.as_ref().map(|p| &p.draft), Some(FeatureKind::Extra(Extra::RefPoint { .. }))));
    // Without a sketch, a plane starts one.
    if let Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::Surf(x)), cmd, .. }) = &cad.pm {
        if let (SurfOp::Revolve, true, Some(p), cmd) = (x.op, x.sketches.is_empty(), plane, *cmd) {
            cad.pm = None;
            crate::commands::start_sketch(cad, p, AfterSketch::Command(cmd));
            return true;
        }
    }
    if let Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::SurfaceExtrude { sketch: NO_SKETCH, .. } | Extra::SheetBase { sketch: NO_SKETCH, .. } | Extra::SketchedBend { sketch: NO_SKETCH, .. } | Extra::Jog { sketch: NO_SKETCH, .. } | Extra::Form { sketch: NO_SKETCH, .. } | Extra::SweptFlange { sketch: NO_SKETCH, .. } | Extra::MiterFlange { sketch: NO_SKETCH, .. }), cmd, .. }) = &cad.pm {
        if let (Some(p), cmd) = (plane, *cmd) {
            cad.pm = None;
            crate::commands::start_sketch(cad, p, AfterSketch::Command(cmd));
            return true;
        }
    }
    // An edge starts the profile of a miter flange: on a plane square to it,
    // at the end nearer to the click.
    if let (Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::MiterFlange { sketch: NO_SKETCH, .. }), cmd, .. }), Some(r)) = (&cad.pm, edge) {
        return profile_at(cad, r, clicked, *cmd);
    }
    if let Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::ConnectPoint(c)), .. }) = &cad.pm {
        let (mut c, at) = (c.clone(), crate::connect_ui::at(cad, &s));
        let used = crate::connect_ui::pick(cad, &mut c, at);
        if let Some(pm) = cad.pm.as_mut().filter(|_| used) {
            (pm.draft, pm.preview_dirty) = (FeatureKind::Extra(Extra::ConnectPoint(c)), true);
        }
        return used;
    }
    let begins = sketch.and_then(|id| edge_at_profile(cad, id));
    let Some(pm) = cad.pm.as_mut() else { return false };
    let FeatureKind::Extra(e) = &mut pm.draft else { return false };
    let mut next = slot;
    let near = |m: &BodyMark, n: &BodyMark| m.center.distance(n.center) < 1e-6;
    let deleting = matches!(e, Extra::DeleteBody { .. });
    let kind = e.kind();
    let used = match e {
        Extra::Combine { target, tools, .. } => match body.filter(|m| !m.surface) {
            Some(m) if slot == 0 => {
                tools.retain(|t| !near(t, &m));
                *target = Some(m);
                next = 1;
                true
            }
            Some(m) if !target.as_ref().is_some_and(|t| near(t, &m)) => {
                flip(tools, m, |t| near(t, &m));
                true
            }
            _ => false,
        },
        Extra::Cavity { target, tools, .. } => match body.filter(|m| !m.surface) {
            Some(m) if slot == 0 => {
                tools.retain(|t| !near(t, &m));
                *target = Some(m);
                next = 1;
                true
            }
            Some(m) if !target.as_ref().is_some_and(|t| near(t, &m)) => {
                flip(tools, m, |t| near(t, &m));
                true
            }
            _ => false,
        },
        Extra::Boundary { one, two, .. } => match curve {
            Some(id) => {
                flip(if slot == 0 { one } else { two }, id, |x| *x == id);
                true
            }
            None => false,
        },
        Extra::Intersect { picks, planes, exclude, .. } => match (body, plane) {
            (Some(m), _) => {
                flip(picks, m, |t| near(t, &m));
                exclude.clear();
                true
            }
            (None, Some(p @ (PlaneRef::Std(_) | PlaneRef::Feature(_)))) => {
                flip(planes, p, |x| *x == p);
                exclude.clear();
                true
            }
            _ => false,
        },
        Extra::CurveRefs { points, .. } => match point {
            Some(p) => {
                points.push(p);
                true
            }
            None => false,
        },
        Extra::Composite { curves, edges } => match (curve, edge) {
            (Some(id), _) => {
                flip(curves, id, |x| *x == id);
                true
            }
            (None, Some(r)) => {
                flip(edges, r, |x| x.mid.distance(r.mid) < 1e-6);
                true
            }
            _ => false,
        },
        Extra::Stock { .. } | Extra::Imported { .. } | Extra::InsertPart { .. } => false,
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } => match body.filter(|m| deleting || !m.surface) {
            Some(m) => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            None => false,
        },
        Extra::Rib { sketch: to, .. } | Extra::TaperHelix { sketch: to, .. } => match sketch {
            Some(id) => {
                *to = id;
                true
            }
            None => false,
        },
        Extra::Thread { edge: to, .. } => match edge {
            Some(r) => {
                *to = Some(r);
                true
            }
            None => false,
        },
        Extra::TablePattern { coords, .. } if slot == 0 => match feature.filter(|f| matches!(f.kind, FeatureKind::Extra(Extra::CoordSys { .. }))) {
            Some(f) => {
                *coords = Some(f.id);
                next = 1;
                true
            }
            None => false,
        },
        Extra::TablePattern { features, .. } if slot == 1 => match solid {
            Some(id) => {
                flip(features, id, |x| *x == id);
                true
            }
            None => false,
        },
        Extra::VariablePattern { features, .. } => match solid {
            Some(id) => {
                flip(features, id, |x| *x == id);
                true
            }
            None => false,
        },
        Extra::SketchPattern { bodies, .. } | Extra::CurvePattern { bodies, .. } | Extra::TablePattern { bodies, .. } if slot == 2 => match body.filter(|m| !m.surface) {
            Some(m) => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            None => false,
        },
        Extra::TablePattern { .. } => false,
        Extra::SketchPattern { features, sketch: to, .. } | Extra::CurvePattern { features, sketch: to, .. } => match (solid, sketch) {
            (Some(id), _) => {
                flip(features, id, |x| *x == id);
                true
            }
            (None, Some(id)) => {
                *to = id;
                true
            }
            _ => false,
        },
        Extra::Axis { along, planes } => match (axis, plane) {
            (Some(a), _) => {
                *along = Some(a);
                *planes = [None, None];
                true
            }
            (None, Some(p)) => {
                *along = None;
                if planes[0].is_none() {
                    planes[0] = Some(p);
                } else {
                    planes[1] = Some(p);
                }
                true
            }
            _ => false,
        },
        Extra::PlaneAngle { base, axis: to, .. } => match (slot, plane, axis) {
            (0, Some(p), _) => {
                *base = Some(p);
                next = 1;
                true
            }
            (1, _, Some(a)) | (_, None, Some(a)) => {
                *to = Some(a);
                true
            }
            _ => false,
        },
        Extra::PlaneMid { a, b } => match plane {
            Some(p) if slot == 0 => {
                *a = Some(p);
                next = 1;
                true
            }
            Some(p) => {
                *b = Some(p);
                true
            }
            None => false,
        },
        Extra::PlaneNormal { curve: to, line, .. } => match (s, curve) {
            (Sel::SketchLine(id, e), _) => {
                *to = id;
                *line = Some(e);
                true
            }
            (_, Some(id)) => {
                *to = id;
                *line = None;
                true
            }
            _ => false,
        },
        Extra::Curve { .. } | Extra::FlatPattern {} | Extra::Sketch3d { .. } => false,
        Extra::Surf(x) => {
            let slots = x.op.slots();
            let kind = slots.get(slot as usize).map(|s| s.0);
            let same_edge = |a: &EdgeRef, b: &EdgeRef| a.mid.distance(b.mid) < 1e-6 && (a.a.distance(a.b) - b.a.distance(b.b)).abs() < 1e-6;
            let same_face = |a: &FaceRef, b: &FaceRef| a.point.distance(b.point) < 1e-6 && (a.radius - b.radius).abs() < 1e-6 && a.normal.distance(b.normal) < 1e-6;
            // A sketch, where edges are picked, belongs in the box after it.
            let kind = match (kind, sketch) {
                (Some(Pick::Edges), Some(_)) if slots.iter().any(|s| s.0 == Pick::Sketches) => Some(Pick::Sketches),
                (Some(Pick::Sketches), None) if edge.is_some() && slots.iter().any(|s| s.0 == Pick::Edges) => Some(Pick::Edges),
                (k, _) => k,
            };
            match kind {
                Some(Pick::Sketch) => sketch.is_some_and(|id| {
                    x.sketches = vec![id];
                    if x.op == SurfOp::Sweep {
                        next = 1;
                    }
                    true
                }),
                Some(Pick::Path) => curve.is_some_and(|id| {
                    x.sketches2 = vec![id];
                    true
                }),
                Some(Pick::Sketches) => sketch.is_some_and(|id| {
                    flip(&mut x.sketches, id, |y| *y == id);
                    true
                }),
                Some(Pick::Sketches2) => curve.is_some_and(|id| {
                    flip(&mut x.sketches2, id, |y| *y == id);
                    true
                }),
                Some(Pick::Edges) => edge.is_some_and(|r| {
                    flip(&mut x.edges, r, |y| same_edge(y, &r));
                    if x.op == SurfOp::Extend && x.mode > 1 && x.edges.len() == 1 && x.point.is_none() && x.tools.is_empty() && x.plane.is_none() {
                        next = x.mode as u8 - 1;
                    }
                    true
                }),
                Some(Pick::Faces) => face.as_ref().is_some_and(|i| {
                    let r = i.face_ref();
                    if x.op == SurfOp::ReplaceFace {
                        x.faces = vec![r];
                        next = 1;
                    } else if x.op == SurfOp::Freeform {
                        // The face, then points on it where it is clicked.
                        let same = x.faces.first().is_some_and(|y| same_face(y, &r));
                        match (same, clicked) {
                            (true, Some(p)) => x.add_bump_at(p),
                            (true, None) => {}
                            (false, p) => {
                                x.faces = vec![r];
                                if let Some(p) = p {
                                    let [_, _, h, w] = x.bumps.first().copied().unwrap_or([50.0, 50.0, 5.0, 0.0]);
                                    x.bumps = vec![[50.0, 50.0, h, w]];
                                    x.at = vec![Some(p)];
                                }
                            }
                        }
                    } else {
                        flip(&mut x.faces, r, |y| same_face(y, &r));
                    }
                    true
                }),
                Some(Pick::Surfaces) => body.filter(|m| m.surface).is_some_and(|m| {
                    flip(&mut x.bodies, m, |t| near(t, &m));
                    true
                }),
                // A plane, where Extend waits for a surface.
                Some(Pick::Tools) if x.op == SurfOp::Extend && body.is_none() && plane.is_some() => {
                    (x.plane, x.tools) = (plane, vec![]);
                    true
                }
                Some(Pick::Tools) => body.filter(|m| m.surface || matches!(x.op, SurfOp::Trim | SurfOp::Extend)).is_some_and(|m| {
                    if x.op == SurfOp::Trim {
                        flip(&mut x.tools, m, |t| near(t, &m));
                    } else {
                        x.tools = vec![m];
                        if x.op == SurfOp::Extend {
                            x.plane = None;
                        }
                    }
                    true
                }),
                Some(Pick::Plane) => plane.is_some_and(|p| {
                    x.plane = Some(p);
                    true
                }),
                Some(Pick::Point) => point.is_some_and(|p| {
                    x.point = Some(p);
                    true
                }),
                None => false,
            }
        }
        Extra::Deform { kind, bodies, point: at, face: on, dir, from, to, .. } => match (slot, *kind) {
            // The point: where a face was clicked, or a vertex, an edge's
            // middle or a reference point.
            (0, DeformKind::Point) => match (&face, clicked) {
                (Some(i), Some(p)) => {
                    *at = Some(PointRef::At(p));
                    *on = Some(i.face_ref());
                    true
                }
                _ => point.is_some_and(|p| {
                    *at = Some(p);
                    *on = None;
                    true
                }),
            },
            (1, DeformKind::Point) => match (axis, &face, plane) {
                (Some(a), _, _) => {
                    *dir = Some(a);
                    true
                }
                (None, Some(i), _) if i.planar => {
                    *dir = Some(AxisRef::Face(i.face_ref()));
                    true
                }
                _ => false,
            },
            (0 | 1, DeformKind::CurveToCurve) => curve.is_some_and(|id| {
                let list = if slot == 0 { from } else { to };
                flip(list, id, |y| *y == id);
                // Each curve, then the one it goes to.
                if slot == 0 {
                    next = 1;
                }
                true
            }),
            _ => match body {
                Some(m) => {
                    flip(bodies, m, |t| near(t, &m));
                    true
                }
                None => false,
            },
        },
        Extra::Flex { bodies, axis: along, .. } => match (body, axis) {
            (Some(m), _) if slot == 0 => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            (_, Some(a)) if slot == 1 => {
                *along = Some(a);
                true
            }
            _ => false,
        },
        Extra::Thicken { bodies, .. } => match body.filter(|m| m.surface) {
            Some(m) => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            None => false,
        },
        Extra::EdgeFlange { edges, .. } | Extra::Hem { edges, .. } => match edge {
            Some(r) => {
                flip(edges, r, |x| x.mid.distance(r.mid) < 1e-6 && x.a.distance(x.b) - r.a.distance(r.b) < 1e-6);
                true
            }
            None => false,
        },
        Extra::SweptFlange { sketch: to, edges, .. } | Extra::MiterFlange { sketch: to, edges, .. } => match (sketch, edge) {
            (Some(id), _) => {
                *to = id;
                next = 1;
                if let (true, ExtraKind::MiterFlange, Some(r)) = (edges.is_empty(), kind, begins) {
                    edges.push(r);
                }
                true
            }
            (_, Some(r)) => {
                flip(edges, r, |x| x.mid.distance(r.mid) < 1e-6 && x.a.distance(x.b) - r.a.distance(r.b) < 1e-6);
                true
            }
            _ => false,
        },
        Extra::TabSlot { edge: e, face: to, .. } => match (edge, face.as_ref().filter(|i| i.planar)) {
            (Some(r), _) => {
                *e = Some(r);
                next = 1;
                true
            }
            (_, Some(i)) => {
                *to = Some(i.face_ref());
                true
            }
            _ => false,
        },
        Extra::Dome { faces, .. } | Extra::ClosedCorner { faces, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            None => false,
        },
        Extra::Unfold { fixed, bends } => match face.as_ref() {
            Some(i) if i.planar => {
                *fixed = Some(i.face_ref());
                next = 1;
                true
            }
            Some(i) if i.radius.is_some() => {
                let r = i.face_ref();
                flip(bends, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6);
                next = 1;
                true
            }
            _ => false,
        },
        Extra::ConvertSheet { face: to, .. } | Extra::Fold { fixed: to } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                *to = Some(i.face_ref());
                true
            }
            None => false,
        },
        Extra::SheetBase { sketch: to, .. } | Extra::SketchedBend { sketch: to, .. } | Extra::Jog { sketch: to, .. } | Extra::Form { sketch: to, .. } => match sketch {
            Some(id) => {
                *to = id;
                true
            }
            None => false,
        },
        Extra::LoftedBend { from, to, .. } => match sketch {
            Some(id) => {
                if slot == 0 {
                    *from = id;
                    next = 1;
                } else {
                    *to = id;
                }
                true
            }
            None => false,
        },
        Extra::Indent { target, faces, .. } => match (body.filter(|m| !m.surface), face) {
            (Some(m), _) if slot == 0 => {
                *target = Some(m);
                next = 1;
                true
            }
            (Some(m), Some(i)) if !target.as_ref().is_some_and(|t| near(t, &m)) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            _ => false,
        },
        Extra::SurfaceExtrude { sketch: to, .. } => match sketch {
            Some(id) => {
                *to = id;
                true
            }
            None => false,
        },
        Extra::MountingBoss { face: to, at, .. } | Extra::SnapHook { face: to, at, .. } | Extra::Vent { face: to, at, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                *to = Some(i.face_ref());
                *at = clicked.unwrap_or(i.center);
                true
            }
            None => false,
        },
        Extra::LipGroove { face: to, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                *to = Some(i.face_ref());
                true
            }
            None => false,
        },
        Extra::Member { sketches, .. } => match sketch {
            Some(id) => {
                flip(sketches, id, |x| *x == id);
                true
            }
            None => false,
        },
        Extra::TrimExtend { bodies, how, .. } if how.corner != TrimCorner::Trim => match body.filter(|m| !m.surface) {
            // One member, and the other.
            Some(m) => {
                *(if slot == 0 { bodies } else { &mut how.tools }) = vec![m];
                next = 1;
                true
            }
            None => false,
        },
        Extra::TrimExtend { how, .. } if slot == 2 => match body.filter(|m| !m.surface) {
            Some(m) => {
                flip(&mut how.tools, m, |t| near(t, &m));
                true
            }
            None => false,
        },
        Extra::TrimExtend { bodies, boundary, .. } => match (slot, body.filter(|m| !m.surface), plane) {
            (0, Some(m), _) => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            (1, _, Some(p)) | (0, None, Some(p)) => {
                *boundary = Some(p);
                true
            }
            _ => false,
        },
        Extra::WeldBead { faces1, faces2, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                let r = i.face_ref();
                let set = if slot == 0 { faces1 } else { faces2 };
                let was = set.len();
                flip(set, r, |x| x.point.distance(r.point) < 1e-6);
                if slot == 0 && was == 0 {
                    next = 1;
                }
                true
            }
            None => false,
        },
        Extra::Gusset { faces, .. } | Extra::SheetGusset { faces, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                let k = if slot == 0 { 0 } else { 1 };
                faces[k] = Some(i.face_ref());
                next = 1;
                true
            }
            None => false,
        },
        Extra::EndCap { face: to, .. } => match face.as_ref().filter(|i| i.planar) {
            Some(i) => {
                *to = Some(i.face_ref());
                true
            }
            None => false,
        },
        Extra::Draft { neutral, faces, .. } => match (slot, plane, face.as_ref()) {
            (0, Some(p), _) => {
                *neutral = Some(p);
                next = 1;
                true
            }
            (_, _, Some(i)) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            _ => false,
        },
        // Sketch on sketch: the two of them, in the one box.
        Extra::ProjectedCurve { sketch: to, how, .. } if how.on_sketch => match sketch {
            Some(id) if *to == id => {
                *to = how.onto.take().unwrap_or(NO_SKETCH);
                true
            }
            Some(id) if how.onto == Some(id) => {
                how.onto = None;
                true
            }
            Some(id) => {
                if *to == NO_SKETCH { *to = id } else { how.onto = Some(id) }
                true
            }
            None => false,
        },
        Extra::ProjectedCurve { how, .. } if slot == 2 => match axis {
            Some(a) => {
                how.along = Some(a);
                next = 1;
                true
            }
            None => false,
        },
        Extra::SplitLine { sketch: to, faces } | Extra::ProjectedCurve { sketch: to, faces, .. } => match (sketch, face.as_ref()) {
            (Some(id), _) => {
                *to = id;
                next = 1;
                true
            }
            (None, Some(i)) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            _ => false,
        },
        Extra::RefPoint { at, .. } => match point {
            Some(p) => {
                *at = Some(p);
                true
            }
            None => false,
        },
        Extra::ConnectPoint(_) => false,
        Extra::PlaneThrough { refs, rels, offset, .. } => match for_plane {
            Some(g) => {
                rels.resize(refs.len(), None);
                let i = slot as usize;
                if let Some(at) = refs.iter().position(|x| *x == g) {
                    // Picked again: taken out.
                    refs.remove(at);
                    rels.remove(at);
                } else if i < refs.len() {
                    refs[i] = g;
                    rels[i] = None;
                } else if refs.len() < 3 {
                    refs.push(g);
                    rels.push(None);
                }
                if *offset == 0.0 && matches!(refs[..], [GeoRef::Plane(_)]) {
                    *offset = 10.0;
                }
                next = refs.len().min(2) as u8;
                true
            }
            None => false,
        },
        Extra::CoordSys { origin, x, z, .. } => match (slot, point, axis) {
            (0, Some(p), _) => {
                *origin = Some(p);
                next = 1;
                true
            }
            (1, _, Some(a)) => {
                *x = Some(a);
                next = 2;
                true
            }
            (2, _, Some(a)) => {
                *z = Some(a);
                true
            }
            _ => false,
        },
        Extra::DeleteFace { faces, .. } => match face {
            Some(i) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            None => false,
        },
        Extra::MoveFace { faces, axis: along, .. } => match (slot, face, axis) {
            (1, _, Some(a)) => {
                *along = Some(a);
                true
            }
            (0, Some(i), _) => {
                let r = i.face_ref();
                flip(faces, r, |x| x.point.distance(r.point) < 1e-6 && (x.radius - r.radius).abs() < 1e-6 && x.normal.distance(r.normal) < 1e-6);
                true
            }
            _ => false,
        },
        Extra::Wrap { sketch: to, face: on, .. } => match (sketch, face) {
            (Some(id), _) => {
                *to = id;
                next = 1;
                true
            }
            (None, Some(i)) => {
                *on = Some(i.face_ref());
                next = 0;
                true
            }
            _ => false,
        },
        Extra::FillPattern { face: on, sketch: to, features, create, .. } => match (solid, sketch, face) {
            (Some(id), _, _) => {
                *create = false;
                flip(features, id, |x| *x == id);
                true
            }
            (None, Some(id), _) => {
                *to = id;
                *on = None;
                true
            }
            (None, None, Some(i)) if i.planar => {
                *on = Some(i.face_ref());
                *to = NO_SKETCH;
                true
            }
            _ => false,
        },
    };
    if used {
        pm.focus = PmFocus::Extra(next);
        pm.preview_dirty = true;
    }
    used
}

/// Take items out of selection box `slot`.
fn drop_item(e: &mut Extra, slot: u8, r: Removed) {
    match e {
        Extra::Combine { target, tools, .. } => {
            if slot == 0 {
                *target = None;
            } else {
                r.from(tools);
            }
        }
        Extra::Stock { .. } | Extra::Imported { .. } | Extra::InsertPart { .. } => {}
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } => r.from(bodies),
        Extra::Rib { sketch, .. } | Extra::TaperHelix { sketch, .. } | Extra::SurfaceExtrude { sketch, .. } => *sketch = NO_SKETCH,
        Extra::Thread { edge, .. } => *edge = None,
        Extra::TablePattern { features, bodies, coords, .. } => match slot {
            0 => *coords = None,
            1 => r.from(features),
            _ => r.from(bodies),
        },
        Extra::VariablePattern { features, .. } => r.from(features),
        Extra::Cavity { target, tools, .. } => {
            if slot == 0 {
                *target = None;
            } else {
                r.from(tools);
            }
        }
        Extra::CurveRefs { points, .. } => r.from(points),
        Extra::Boundary { one, two, .. } => r.from(if slot == 0 { one } else { two }),
        Extra::Intersect { picks, planes, exclude, .. } => {
            let mut all: Vec<Result<BodyMark, PlaneRef>> = picks.iter().copied().map(Ok).chain(planes.iter().copied().map(Err)).collect();
            r.from(&mut all);
            *picks = all.iter().filter_map(|x| x.ok()).collect();
            *planes = all.iter().filter_map(|x| x.err()).collect();
            exclude.clear();
        }
        Extra::Composite { curves, edges } => {
            // One list: the curves, then the edges.
            let mut all: Vec<Result<FeatureId, EdgeRef>> = curves.iter().copied().map(Ok).chain(edges.iter().copied().map(Err)).collect();
            r.from(&mut all);
            *curves = all.iter().filter_map(|x| x.ok()).collect();
            *edges = all.iter().filter_map(|x| x.err()).collect();
        }
        Extra::SketchPattern { features, sketch, bodies } | Extra::CurvePattern { features, sketch, bodies, .. } => match slot {
            0 => *sketch = NO_SKETCH,
            1 => r.from(features),
            _ => r.from(bodies),
        },
        Extra::Axis { along, planes } => {
            if along.take().is_none() {
                let mut left: Vec<PlaneRef> = planes.iter().flatten().copied().collect();
                r.from(&mut left);
                *planes = [left.first().copied(), left.get(1).copied()];
            }
        }
        Extra::PlaneAngle { base, axis, .. } => {
            if slot == 0 {
                *base = None;
            } else {
                *axis = None;
            }
        }
        Extra::PlaneMid { a, b } => {
            if slot == 0 {
                *a = None;
            } else {
                *b = None;
            }
        }
        Extra::PlaneNormal { curve, line, .. } => {
            *curve = NO_SKETCH;
            *line = None;
        }
        Extra::Curve { .. } | Extra::FlatPattern {} | Extra::Sketch3d { .. } => {}
        Extra::Draft { neutral, faces, .. } => {
            if slot == 0 {
                *neutral = None;
            } else {
                r.from(faces);
            }
        }
        Extra::ProjectedCurve { sketch, how, .. } if how.on_sketch => match r {
            Removed::One(1) => how.onto = None,
            Removed::One(_) => *sketch = how.onto.take().unwrap_or(NO_SKETCH),
            Removed::All => (*sketch, how.onto) = (NO_SKETCH, None),
        },
        Extra::ProjectedCurve { how, .. } if slot == 2 => how.along = None,
        Extra::SplitLine { sketch, faces } | Extra::ProjectedCurve { sketch, faces, .. } => {
            if slot == 0 {
                *sketch = NO_SKETCH;
            } else {
                r.from(faces);
            }
        }
        Extra::RefPoint { at, .. } => *at = None,
        Extra::ConnectPoint(c) => c.at = None,
        Extra::Member { sketches, .. } => r.from(sketches),
        Extra::TrimExtend { bodies, boundary, how } => match slot {
            0 => r.from(bodies),
            1 if how.corner == TrimCorner::Trim => *boundary = None,
            _ => r.from(&mut how.tools),
        },
        Extra::Gusset { faces, .. } | Extra::SheetGusset { faces, .. } => faces[if slot == 0 { 0 } else { 1 }] = None,
        Extra::WeldBead { faces1, faces2, .. } => r.from(if slot == 0 { faces1 } else { faces2 }),
        Extra::EndCap { face, .. } | Extra::MountingBoss { face, .. } | Extra::SnapHook { face, .. } | Extra::Vent { face, .. } | Extra::LipGroove { face, .. } => *face = None,
        // The box is emptied; those after it move up.
        Extra::PlaneThrough { refs, rels, .. } => {
            let i = slot as usize;
            if i < refs.len() {
                refs.remove(i);
            }
            if i < rels.len() {
                rels.remove(i);
            }
        }
        Extra::CoordSys { origin, x, z, .. } => match slot {
            0 => *origin = None,
            1 => *x = None,
            _ => *z = None,
        },
        Extra::Surf(x) => match x.op.slots().get(slot as usize).map(|s| s.0) {
            Some(Pick::Sketch | Pick::Sketches) => r.from(&mut x.sketches),
            Some(Pick::Path | Pick::Sketches2) => r.from(&mut x.sketches2),
            Some(Pick::Edges) => r.from(&mut x.edges),
            Some(Pick::Faces) => r.from(&mut x.faces),
            Some(Pick::Surfaces) => r.from(&mut x.bodies),
            Some(Pick::Tools) => r.from(&mut x.tools),
            Some(Pick::Plane) => x.plane = None,
            Some(Pick::Point) => x.point = None,
            None => {}
        },
        Extra::Flex { bodies, axis, .. } => {
            if slot == 0 {
                r.from(bodies);
            } else {
                *axis = None;
            }
        }
        Extra::Deform { kind, bodies, point, face, dir, from, to, .. } => match (slot, *kind) {
            (0, DeformKind::Point) => {
                *point = None;
                *face = None;
            }
            (1, DeformKind::Point) => *dir = None,
            (0, DeformKind::CurveToCurve) => r.from(from),
            (1, DeformKind::CurveToCurve) => r.from(to),
            _ => r.from(bodies),
        },
        Extra::Thicken { bodies, .. } => r.from(bodies),
        Extra::EdgeFlange { edges, .. } | Extra::Hem { edges, .. } => r.from(edges),
        Extra::SweptFlange { sketch, edges, .. } | Extra::MiterFlange { sketch, edges, .. } => {
            if slot == 0 {
                *sketch = NO_SKETCH;
            } else {
                r.from(edges);
            }
        }
        Extra::TabSlot { edge, face, .. } => {
            if slot == 0 {
                *edge = None;
            } else {
                *face = None;
            }
        }
        Extra::Dome { faces, .. } | Extra::ClosedCorner { faces, .. } => r.from(faces),
        Extra::Unfold { bends, .. } if slot == 1 => r.from(bends),
        Extra::Unfold { fixed, .. } | Extra::Fold { fixed } => *fixed = None,
        Extra::ConvertSheet { face, .. } => *face = None,
        Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. } => *sketch = NO_SKETCH,
        Extra::LoftedBend { from, to, .. } => *(if slot == 0 { from } else { to }) = NO_SKETCH,
        Extra::DeleteFace { faces, .. } => r.from(faces),
        Extra::MoveFace { faces, axis, .. } => {
            if slot == 0 {
                r.from(faces);
            } else {
                *axis = None;
            }
        }
        Extra::Indent { target, faces, .. } => {
            if slot == 0 {
                *target = None;
            } else {
                r.from(faces);
            }
        }
        Extra::Wrap { sketch, face, .. } => {
            if slot == 0 {
                *sketch = NO_SKETCH;
            } else {
                *face = None;
            }
        }
        Extra::FillPattern { face, sketch, features, .. } => {
            if slot == 0 {
                *face = None;
                *sketch = NO_SKETCH;
            } else {
                r.from(features);
            }
        }
    }
}

/// What item `i` of selection box `slot` stands for in the graphics area.
fn item_sel(cad: &Cad, e: &Extra, slot: u8, i: usize) -> Option<Sel> {
    let body = |m: Option<&BodyMark>| m.and_then(|m| cad.find_body(m)).map(Sel::Body);
    let face = |f: Option<&FaceRef>| f.and_then(|f| crate::scene::find_face(cad, f)).map(Sel::Face);
    match e {
        Extra::Combine { target, tools, .. } | Extra::Cavity { target, tools, .. } => body(if slot == 0 { target.as_ref() } else { tools.get(i) }),
        Extra::Boundary { one, two, .. } => (if slot == 0 { one } else { two }).get(i).map(|id| Sel::Feature(*id)),
        Extra::Intersect { picks, .. } => body(picks.get(i)),
        Extra::Composite { curves, edges } => match curves.get(i) {
            Some(id) => Some(Sel::Feature(*id)),
            None => edges.get(i - curves.len()).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
        },
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } | Extra::Thicken { bodies, .. } => body(bodies.get(i)),
        Extra::Surf(x) => match x.op.slots().get(slot as usize)?.0 {
            Pick::Edges => x.edges.get(i).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
            Pick::Faces => face(x.faces.get(i)),
            Pick::Surfaces => body(x.bodies.get(i)),
            Pick::Tools => body(x.tools.get(i)),
            _ => None,
        },
        Extra::Flex { bodies, .. } if slot == 0 => body(bodies.get(i)),
        Extra::SketchPattern { bodies, .. } | Extra::CurvePattern { bodies, .. } | Extra::TablePattern { bodies, .. } if slot == 2 => body(bodies.get(i)),
        Extra::Deform { bodies, .. } if slot == 2 => body(bodies.get(i)),
        Extra::Deform { face: f, kind: DeformKind::Point, .. } if slot == 0 => face(f.as_ref()),
        Extra::EdgeFlange { edges, .. } | Extra::Hem { edges, .. } => edges.get(i).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
        Extra::SweptFlange { edges, .. } | Extra::MiterFlange { edges, .. } if slot == 1 => edges.get(i).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
        Extra::TabSlot { edge: Some(r), .. } if slot == 0 => crate::scene::find_edge(cad, r).map(Sel::Edge),
        Extra::TabSlot { face: f, .. } if slot == 1 => face(f.as_ref()),
        Extra::Dome { faces, .. } | Extra::ClosedCorner { faces, .. } => face(faces.get(i)),
        Extra::Unfold { bends, .. } if slot == 1 => face(bends.get(i)),
        Extra::Unfold { fixed, .. } | Extra::Fold { fixed } => face(fixed.as_ref()),
        Extra::ConvertSheet { face: f, .. } => face(f.as_ref()),
        Extra::Thread { edge: Some(r), .. } => crate::scene::find_edge(cad, r).map(Sel::Edge),
        Extra::DeleteFace { faces, .. } => face(faces.get(i)),
        Extra::MoveFace { faces, .. } if slot == 0 => face(faces.get(i)),
        Extra::Draft { faces, .. } | Extra::SplitLine { faces, .. } | Extra::ProjectedCurve { faces, .. } if slot == 1 => face(faces.get(i)),
        Extra::TrimExtend { bodies, .. } if slot == 0 => body(bodies.get(i)),
        Extra::TrimExtend { how, .. } if slot == 2 || how.corner != TrimCorner::Trim => body(how.tools.get(i)),
        Extra::Gusset { faces, .. } | Extra::SheetGusset { faces, .. } => face(faces[if slot == 0 { 0 } else { 1 }].as_ref()),
        Extra::WeldBead { faces1, faces2, .. } => face((if slot == 0 { faces1 } else { faces2 }).get(i)),
        Extra::EndCap { face: f, .. } | Extra::MountingBoss { face: f, .. } | Extra::SnapHook { face: f, .. } | Extra::Vent { face: f, .. } | Extra::LipGroove { face: f, .. } => face(f.as_ref()),
        Extra::Indent { target, .. } if slot == 0 => body(target.as_ref()),
        Extra::Indent { faces, .. } => face(faces.get(i)),
        Extra::Wrap { face: f, .. } if slot == 1 => face(f.as_ref()),
        Extra::FillPattern { face: f, .. } if slot == 0 => face(f.as_ref()),
        _ => None,
    }
}

/// The Plane command: up to three references, and under each how the plane
/// stands to it.
fn plane_panel(ui: &mut egui::Ui, cad: &Cad, e: &mut Extra, boxed: &mut dyn FnMut(&mut egui::Ui, u8, &[String], &str)) {
    let state = plane_state(cad, &FeatureKind::Extra(e.clone()));
    let Extra::PlaneThrough { refs, offset, flip, rels, angle_deg, other } = e else { return };
    let old = mendy_document::extra::old_plane(refs, rels);
    group_opt(ui, "Message", |ui| {
        let (text, fill) = match &state {
            _ if refs.is_empty() => ("Select references and constraints: planes, faces, edges, sketch lines or points.", egui::Color32::from_rgb(255, 252, 214)),
            Some(Err(e)) => (e.as_str(), egui::Color32::from_rgb(255, 252, 214)),
            _ => ("Fully defined", egui::Color32::from_rgb(226, 244, 226)),
        };
        egui::Frame::new().fill(fill).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).color(egui::Color32::from_rgb(40, 44, 50)));
        });
    });
    let geos = plane_geos(cad, refs);
    let how = geos.as_ref().map(|g| mendy_document::planes::relations(&g.iter().cloned().enumerate().map(|(i, g)| (g, rels.get(i).copied().flatten())).collect::<Vec<_>>()));
    let mut chosen = None;
    for (slot, title) in ["First Reference", "Second Reference", "Third Reference"].into_iter().enumerate() {
        group_opt(ui, title, |ui| {
            let name = refs.get(slot).map(|r| match r {
                GeoRef::Point(p) => point_name(cad, p),
                GeoRef::Edge(_) => "Edge<1>".into(),
                GeoRef::Plane(PlaneRef::Std(s)) => s.name().to_string(),
                GeoRef::Plane(PlaneRef::Feature(id)) | GeoRef::Curve(id) | GeoRef::Line(AxisRef::Feature(id)) => cad.feature_name(*id),
                GeoRef::Plane(PlaneRef::Face(_)) | GeoRef::Round(_) | GeoRef::Line(AxisRef::Face(_)) => "Face<1>".into(),
                GeoRef::Line(AxisRef::Sketch(id, n)) => format!("Line{}@{}", n + 1, cad.feature_name(*id)),
                GeoRef::Line(_) => "Edge<1>".into(),
            });
            // Not the same twice: a box is known by its hint.
            let hint = ["A plane, face, edge, sketch line or point", "A second one, if needed", "A third one, if needed"][slot];
            boxed(ui, slot as u8, &name.into_iter().collect::<Vec<_>>(), hint);
            let (Some(geo), Some(now)) = (geos.as_ref().and_then(|g| g.get(slot)), how.as_ref().and_then(|h| h.get(slot)).copied()) else { return };
            for rel in geo.choices() {
                // Half of a Mid Plane is nothing.
                if *rel == PlaneRel::Mid && geos.as_ref().is_some_and(|g| g.len() != 2 || g.iter().any(|g| !matches!(g, PlaneGeo::Plane(_)))) {
                    continue;
                }
                if relation_row(ui, rel.label(), *rel == now) {
                    chosen = Some((slot, *rel));
                }
            }
            match now {
                PlaneRel::Distance => {
                    mm_field(ui, "Offset", offset, -1e6);
                    crate::choice::reverse(ui, other, "Flip offset");
                }
                PlaneRel::Angle => {
                    num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
                    crate::choice::reverse(ui, other, "Flip direction");
                }
                PlaneRel::Tangent | PlaneRel::Mid if slot == 0 || now == PlaneRel::Tangent => {
                    ui.checkbox(other, "Other side");
                }
                _ if matches!(geo, PlaneGeo::Curve(_)) => {
                    ui.checkbox(other, "Other end");
                }
                _ => {}
            }
        });
    }
    if let Some((slot, rel)) = chosen {
        rels.resize(refs.len(), None);
        rels[slot] = Some(rel);
        if rel == PlaneRel::Mid {
            rels.fill(Some(rel));
        }
        if rel == PlaneRel::Distance && *offset == 0.0 {
            *offset = 10.0;
        }
    }
    group_opt(ui, "Options", |ui| {
        crate::choice::reverse(ui, flip, "Flip normal");
        if old {
            mm_field(ui, "Offset", offset, -1e6);
        }
    });
}

/// A relation that can be chosen, with its symbol. True when clicked.
fn relation_row(ui: &mut egui::Ui, label: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 21.0), egui::Sense::click());
    if on || resp.hovered() {
        ui.painter().rect_filled(r, 2.0, if on { egui::Color32::from_rgb(198, 220, 245) } else { egui::Color32::from_rgb(229, 241, 251) });
    }
    crate::ui::relation_badge(ui.painter(), egui::pos2(r.left() + 13.0, r.center().y), label, false);
    ui.painter().text(egui::pos2(r.left() + 28.0, r.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), egui::Color32::from_rgb(20, 20, 20));
    resp.clicked()
}

/// Returns the item pointed at in one of the selection boxes.
pub fn panel(ui: &mut egui::Ui, cad: &Cad, e: &mut Extra, focus: &mut PmFocus) -> Option<Sel> {
    let removed: std::cell::Cell<Option<(u8, Removed)>> = Default::default();
    let hot: std::cell::Cell<Option<(u8, usize)>> = Default::default();
    let body = |m: &BodyMark| cad.find_body(m).map(|b| cad.body_name(b)).unwrap_or_else(|| "(missing body)".to_string());
    let plane = |p: &Option<PlaneRef>| match p {
        Some(PlaneRef::Std(s)) => vec![s.name().to_string()],
        Some(PlaneRef::Feature(id)) => vec![cad.feature_name(*id)],
        Some(PlaneRef::Face(_)) => vec!["Face<1>".to_string()],
        None => vec![],
    };
    let axis = |a: &Option<AxisRef>| a.iter().map(|a| axis_name(cad, a)).collect::<Vec<String>>();
    let one = |id: FeatureId| if id == NO_SKETCH { vec![] } else { vec![cad.feature_name(id)] };
    let mut boxed = |ui: &mut egui::Ui, slot: u8, items: &[String], hint: &str| {
        let l = sel_list(ui, items, *focus == PmFocus::Extra(slot), hint);
        if l.clicked || l.removed.is_some() {
            *focus = PmFocus::Extra(slot);
        }
        if let Some(r) = l.removed {
            removed.set(Some((slot, r)));
        }
        if let Some(i) = l.hot {
            hot.set(Some((slot, i)));
        }
    };
    match e {
        Extra::Combine { target, tools, op } => {
            group_opt(ui, "Operation Type", |ui| {
                choices(ui, op, &[
                    (CombineOp::Add, Pic::Add, "Add", ""),
                    (CombineOp::Subtract, Pic::Subtract, "Subtract", ""),
                    (CombineOp::Common, Pic::Common, "Common", ""),
                ]);
            });
            group_opt(ui, "Main Body", |ui| boxed(ui, 0, &target.iter().map(body).collect::<Vec<_>>(), "Click the body to keep"));
            group_opt(ui, "Bodies to Combine", |ui| boxed(ui, 1, &tools.iter().map(body).collect::<Vec<_>>(), "Click the other bodies"));
        }
        Extra::Cavity { target, tools, scale_pct, about_center } => {
            group_opt(ui, "Mold Body", |ui| boxed(ui, 0, &target.iter().map(body).collect::<Vec<_>>(), "Click the mold body"));
            group_opt(ui, "Design Component", |ui| boxed(ui, 1, &tools.iter().map(body).collect::<Vec<_>>(), "Click the design bodies"));
            group_opt(ui, "Scale Parameters", |ui| {
                choices(ui, about_center, &[
                    (true, Pic::Centroid, "Centroid", ""),
                    (false, Pic::Origin, "Part origin", ""),
                ]);
                num_field(ui, "Scale", scale_pct, 0.1, -50.0..=100.0, "%");
                ui.label(egui::RichText::new("How much larger the cavity is than the design, for shrinkage.").size(11.5).weak());
            });
        }
        Extra::Boundary { one, two, .. } => {
            group_opt(ui, "Direction 1", |ui| boxed(ui, 0, &one.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Profiles: sketches or curves, in order"));
            group_opt(ui, "Direction 2", |ui| boxed(ui, 1, &two.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Curves that touch every profile (optional)"));
        }
        Extra::Intersect { picks, planes, exclude, merge, consume } => {
            let items: Vec<String> = picks.iter().map(body).chain(planes.iter().map(|p| match p {
                PlaneRef::Std(s) => s.name().to_string(),
                PlaneRef::Feature(id) => cad.feature_name(*id),
                PlaneRef::Face(_) => "Face<1>".to_string(),
            })).collect();
            group_opt(ui, "Selections", |ui| boxed(ui, 0, &items, "Solid bodies, surfaces and planes that cross"));
            group_opt(ui, "Regions to Exclude", |ui| {
                if cad.split_pieces.is_empty() {
                    ui.label(egui::RichText::new("The regions show here once the selections cross.").weak());
                }
                for (i, (_, volume)) in cad.split_pieces.iter().enumerate() {
                    let mut out = exclude.contains(&i);
                    if ui.checkbox(&mut out, format!("Region {}:  {}", i + 1, crate::units::now().volume(*volume))).changed() {
                        exclude.retain(|x| *x != i);
                        if out {
                            exclude.push(i);
                        }
                    }
                }
            });
            group_opt(ui, "Options", |ui| {
                ui.checkbox(merge, "Merge result");
                ui.checkbox(consume, "Consume surfaces");
            });
        }
        Extra::CurveRefs { points, closed } => {
            group_opt(ui, "Through Points", |ui| boxed(ui, 0, &points.iter().map(|p| point_name(cad, p)).collect::<Vec<_>>(), "Click sketch points or vertices, in order"));
            ui.checkbox(closed, "Closed curve");
        }
        Extra::Composite { curves, edges } => {
            let items: Vec<String> = curves.iter().map(|c| cad.feature_name(*c)).chain((0..edges.len()).map(|i| format!("Edge<{}>", i + 1))).collect();
            group_opt(ui, "Entities to Join", |ui| boxed(ui, 0, &items, "Sketches, curves or edges that join end to end"));
        }
        Extra::Stock { .. } | Extra::Imported { .. } => {}
        Extra::WeldBead { faces1, faces2, size } => {
            group_opt(ui, "Weld Path", |ui| {
                ui.label("Face Set 1");
                boxed(ui, 0, &(1..=faces1.len()).map(|i| format!("Face<{i}>")).collect::<Vec<_>>(), "Flat faces on one side of the joint");
                ui.label("Face Set 2");
                boxed(ui, 1, &(1..=faces2.len()).map(|i| format!("Face<{i}>")).collect::<Vec<_>>(), "Flat faces they meet");
            });
            group_opt(ui, "Settings", |ui| {
                mm_field(ui, "Bead size", size, 0.01);
            });
        }
        Extra::InsertPart { part, path, at, angles_deg, mirror, surfaces } => {
            group_opt(ui, "Part", |ui| {
                let name = if part.features.is_empty() { "(none)".to_string() } else { path.as_deref().and_then(|p| std::path::Path::new(p).file_name()).map_or_else(|| part.name.clone(), |n| n.to_string_lossy().into_owned()) };
                ui.label(name);
                // As in the command: the file is asked for at once.
                let asked = egui::Id::new("insert_part_asked");
                let first = part.features.is_empty() && !ui.ctx().data(|d| d.get_temp::<bool>(asked).unwrap_or(false));
                if ui.button("Browse...").clicked() || first {
                    ui.ctx().data_mut(|d| d.insert_temp(asked, true));
                    crate::platform::open(crate::platform::Pick::InsertPart);
                }
                if mirror.is_some() {
                    ui.label(egui::RichText::new("Mirrored about the plane picked for Mirror Part.").weak());
                }
            });
            group_opt(ui, "Transfer", |ui| {
                ui.add_enabled(false, egui::Checkbox::new(&mut true, "Solid bodies"));
                ui.checkbox(surfaces, "Surface bodies");
            });
            group_opt(ui, "Locate Part", |ui| {
                num_field(ui, "ΔX", &mut at.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "ΔY", &mut at.y, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "ΔZ", &mut at.z, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "Angle X", &mut angles_deg.x, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Angle Y", &mut angles_deg.y, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Angle Z", &mut angles_deg.z, 1.0, -360.0..=360.0, "°");
            });
        }
        Extra::DeleteBody { bodies, keep } => {
            group_opt(ui, "Type", |ui| {
                choices(ui, keep, &[
                    (false, Pic::DeleteBodies, "Delete bodies", ""),
                    (true, Pic::KeepBodies, "Keep bodies", ""),
                ]);
            });
            group_opt(ui, "Bodies", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies"));
        }
        Extra::Scale { bodies, factor, about_center, each } => {
            group_opt(ui, "Bodies to Scale", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies (none = all of them)"));
            group_opt(ui, "Scale Parameters", |ui| {
                choices(ui, about_center, &[
                    (true, Pic::Centroid, "About the centroid", ""),
                    (false, Pic::Origin, "About the origin", ""),
                ]);
                let mut uniform = each.is_none();
                if ui.checkbox(&mut uniform, "Uniform scaling").on_hover_text("Off: a factor for each of X, Y and Z, such as a gear made smaller that keeps its width.").changed() {
                    *each = (!uniform).then_some([*factor; 3]);
                }
                match each {
                    None => {
                        num_field(ui, "Factor", factor, 0.01, 0.001..=1000.0, "");
                    }
                    Some([x, y, z]) => {
                        num_field(ui, "X", x, 0.01, 0.001..=1000.0, "");
                        num_field(ui, "Y", y, 0.01, 0.001..=1000.0, "");
                        num_field(ui, "Z", z, 0.01, 0.001..=1000.0, "");
                    }
                }
            });
        }
        Extra::Rib { sketch, thickness, flip, how } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "An open sketch whose ends meet the model"));
            group_opt(ui, "Parameters", |ui| {
                use mendy_document::extra::RibSide;
                ui.label("Thickness");
                choices(ui, &mut how.side, &[
                    (RibSide::First, Pic::SideFirst, "First Side", ""),
                    (RibSide::Both, Pic::SideBoth, "Both Sides", ""),
                    (RibSide::Second, Pic::SideSecond, "Second Side", ""),
                ]);
                mm_field(ui, "Rib Thickness", thickness, 0.001);
                ui.label("Extrusion direction");
                choices(ui, &mut how.normal, &[
                    (false, Pic::RibParallel, "Parallel to Sketch", ""),
                    (true, Pic::RibNormal, "Normal to Sketch", ""),
                ]);
                crate::choice::reverse(ui, flip, "Flip material side");
            });
        }
        Extra::Thread { edge, pitch, length, reverse, left_hand, how } => {
            group_opt(ui, "Thread Location", |ui| boxed(ui, 0, &edge.iter().map(|_| "Edge<1>".to_string()).collect::<Vec<_>>(), "Click the circular edge at the end of a shaft or a hole"));
            group_opt(ui, "Thread Position", |ui| {
                mm_field(ui, "Offset", &mut how.offset, 0.0);
                num_field(ui, "Start Angle", &mut how.start_deg, 1.0, 0.0..=360.0, "°");
            });
            group_opt(ui, "End Condition", |ui| {
                let mut turns = how.revolutions.is_some();
                choices(ui, &mut turns, &[
                    (false, Pic::EndLength, "Blind", ""),
                    (true, Pic::EndTurns, "Revolutions", ""),
                ]);
                let climb = *pitch * how.starts.max(1) as f64;
                if turns {
                    let n = how.revolutions.get_or_insert((*length / climb).max(1.0));
                    num_field(ui, "Revolutions", n, 0.5, 0.1..=1000.0, "");
                } else {
                    if let Some(n) = how.revolutions.take() {
                        *length = n * climb;
                    }
                    mm_field(ui, "Length", length, 0.05);
                }
            });
            group_opt(ui, "Specification", |ui| {
                combo(ui, "thread_size", "Metric coarse pitch...", |ui| {
                    for (n, p) in [("M3", 0.5), ("M4", 0.7), ("M5", 0.8), ("M6", 1.0), ("M8", 1.25), ("M10", 1.5), ("M12", 1.75), ("M16", 2.0), ("M20", 2.5), ("M24", 3.0)] {
                        if ui.selectable_label(*pitch == p, format!("{n} x {p}")).clicked() {
                            *pitch = p;
                        }
                    }
                });
                mm_field(ui, "Pitch", pitch, 0.05);
                ui.label("Thread method");
                choices(ui, &mut how.extrude, &[
                    (false, Pic::ThreadCut, "Cut thread", ""),
                    (true, Pic::ThreadExtrude, "Extrude thread", "Puts the thread on the shaft, or into the hole, instead of cutting it."),
                ]);
                choices(ui, left_hand, &[
                    (false, Pic::HandRight, "Right-hand thread", ""),
                    (true, Pic::HandLeft, "Left-hand thread", ""),
                ]);
                let mut many = how.starts > 1;
                ui.checkbox(&mut many, "Multiple start");
                let mut n = how.starts.max(2) as f64;
                if many {
                    num_field(ui, "Number of Starts", &mut n, 0.1, 2.0..=12.0, "");
                }
                how.starts = if many { n.round() as u32 } else { 1 };
                crate::choice::reverse(ui, reverse, "Reverse direction");
            });
            group_opt(ui, "3D Printing", |ui| {
                crate::ui::clearance_field(ui, &mut how.clearance, 0.4, "Room for printed threads to turn: a shaft's thread is made so much thinner, a hole's so much wider. Give it to one of the two.");
            });
        }
        Extra::SketchPattern { features, sketch, bodies } => {
            group_opt(ui, "Reference Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch with points"));
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
            group_opt(ui, "Bodies", |ui| boxed(ui, 2, &bodies.iter().map(body).collect::<Vec<_>>(), "Click solid bodies to pattern"));
        }
        Extra::CurvePattern { features, sketch, count, bodies } => {
            group_opt(ui, "Direction", |ui| {
                boxed(ui, 0, &one(*sketch), "A sketch with lines, arcs or splines");
                num_field(ui, "Instances", count, 0.1, 1.0..=500.0, "");
                *count = count.round();
            });
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
            group_opt(ui, "Bodies", |ui| boxed(ui, 2, &bodies.iter().map(body).collect::<Vec<_>>(), "Click solid bodies to pattern "));
        }
        Extra::TablePattern { features, bodies, coords, points } => {
            group_opt(ui, "Coordinate System", |ui| boxed(ui, 0, &coords.iter().map(|c| cad.feature_name(*c)).collect::<Vec<_>>(), "A coordinate system from the tree (none: the part origin)"));
            group_opt(ui, "Features to Copy", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree "));
            group_opt(ui, "Bodies to Copy", |ui| boxed(ui, 2, &bodies.iter().map(body).collect::<Vec<_>>(), "Click solid bodies to copy"));
            group_opt(ui, "Points", |ui| {
                ui.label(egui::RichText::new("Where the middle of each copy goes, in X and Y of the coordinate system.").size(11.5).weak());
                egui::Grid::new("table_pattern").num_columns(4).striped(true).show(ui, |ui| {
                    ui.label("Point");
                    ui.label("X");
                    ui.label("Y");
                    ui.label("");
                    ui.end_row();
                    ui.label("0");
                    ui.label(egui::RichText::new("the seed").weak());
                    ui.label("");
                    ui.label("");
                    ui.end_row();
                    let mut del = None;
                    for (i, p) in points.iter_mut().enumerate() {
                        ui.label(format!("{}", i + 1));
                        ui.add(egui::DragValue::new(&mut p[0]).update_while_editing(false).speed(0.5).max_decimals(3).suffix(" mm"));
                        ui.add(egui::DragValue::new(&mut p[1]).update_while_editing(false).speed(0.5).max_decimals(3).suffix(" mm"));
                        if ui.small_button("x").on_hover_text("Delete this point").clicked() {
                            del = Some(i);
                        }
                        ui.end_row();
                    }
                    if let Some(i) = del {
                        points.remove(i);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Add point").clicked() {
                        let p = points.last().copied().map_or([10.0, 0.0], |[x, y]| [x + 10.0, y]);
                        points.push(p);
                    }
                    if ui.button("Read a file...").on_hover_text("Text or CSV, an X and a Y on each line").clicked() {
                        crate::platform::open(crate::platform::Pick::Points);
                    }
                    if !points.is_empty() && ui.button("Copy table").on_hover_text("As text, to save or edit elsewhere").clicked() {
                        ui.ctx().copy_text(points.iter().map(|[x, y]| format!("{x}\t{y}\n")).collect());
                    }
                });
            });
        }
        Extra::VariablePattern { features, dims, rows } => {
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 0, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree  "));
            // The dimensions the table can vary: of the features and of
            // their sketches.
            let mut owners: Vec<FeatureId> = features.clone();
            for f in features.iter() {
                owners.extend(cad.doc.get(*f).map(|f| f.kind.inputs()).unwrap_or_default());
            }
            let all: Vec<mendy_document::equation::DimInfo> = cad.doc.dims().into_iter().filter(|d| owners.contains(&d.key.feature)).collect();
            let name = |k: &mendy_document::equation::DimKey| all.iter().find(|d| d.key == *k).map_or_else(|| "(missing)".to_string(), |d| d.name.clone());
            group_opt(ui, "Pattern Table", |ui| {
                if features.is_empty() {
                    ui.label(egui::RichText::new("Pick the seed features first.").weak());
                    return;
                }
                let free: Vec<&mendy_document::equation::DimInfo> = all.iter().filter(|d| !dims.contains(&d.key)).collect();
                if !free.is_empty() {
                    egui::ComboBox::from_id_salt("var_pattern_dim").selected_text("Add a dimension...").show_ui(ui, |ui| {
                        for d in &free {
                            if ui.selectable_label(false, format!("{}  ({})", d.name, crate::scene::fmt_mm(d.value))).clicked() {
                                dims.push(d.key);
                                for r in rows.iter_mut() {
                                    r.push(d.value);
                                }
                            }
                        }
                    });
                }
                if dims.is_empty() {
                    ui.label(egui::RichText::new("Add the dimensions that change from one instance to the next.").weak());
                    return;
                }
                let mut drop_col = None;
                let mut drop_row = None;
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    egui::Grid::new("var_pattern").striped(true).show(ui, |ui| {
                        ui.label("");
                        for (c, k) in dims.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(name(k)).strong());
                                if ui.small_button("x").on_hover_text("Take this dimension out").clicked() {
                                    drop_col = Some(c);
                                }
                            });
                        }
                        ui.end_row();
                        ui.label(egui::RichText::new("Seed").weak());
                        for k in dims.iter() {
                            let v = all.iter().find(|d| d.key == *k).map_or(0.0, |d| d.value);
                            ui.label(egui::RichText::new(crate::scene::fmt_mm(v)).weak());
                        }
                        ui.end_row();
                        for (i, r) in rows.iter_mut().enumerate() {
                            r.resize(dims.len(), 0.0);
                            ui.horizontal(|ui| {
                                ui.label(format!("Instance {}", i + 1));
                                if ui.small_button("x").on_hover_text("Delete this instance").clicked() {
                                    drop_row = Some(i);
                                }
                            });
                            for v in r.iter_mut() {
                                ui.add(egui::DragValue::new(v).update_while_editing(false).speed(0.5).max_decimals(3));
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(c) = drop_col {
                    dims.remove(c);
                    for r in rows.iter_mut() {
                        if c < r.len() {
                            r.remove(c);
                        }
                    }
                }
                if let Some(i) = drop_row {
                    rows.remove(i);
                }
                if ui.button("Add instance").clicked() {
                    let r = rows.last().cloned().unwrap_or_else(|| dims.iter().map(|k| all.iter().find(|d| d.key == *k).map_or(0.0, |d| d.value)).collect());
                    rows.push(r);
                }
            });
        }
        Extra::Axis { along, planes } => {
            group_opt(ui, "Selections", |ui| {
                let items = if along.is_some() { axis(along) } else { planes.iter().flat_map(plane).collect() };
                boxed(ui, 0, &items, "A round face, an edge or a sketch line, or two planes");
                if ui.small_button("Clear Selections").clicked() {
                    *along = None;
                    *planes = [None, None];
                }
            });
        }
        Extra::PlaneAngle { base, axis: a, angle_deg } => {
            group_opt(ui, "First Reference", |ui| {
                boxed(ui, 0, &plane(base), "A plane or planar face");
                num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
            });
            group_opt(ui, "Second Reference", |ui| boxed(ui, 1, &axis(a), "An edge, axis or sketch line lying along the plane"));
        }
        Extra::PlaneMid { a, b } => {
            group_opt(ui, "First Reference", |ui| boxed(ui, 0, &plane(a), "A plane or planar face"));
            group_opt(ui, "Second Reference", |ui| boxed(ui, 1, &plane(b), "A plane parallel to the first"));
        }
        Extra::PlaneNormal { curve, at_end, line } => {
            group_opt(ui, "Curve", |ui| {
                let items = match line {
                    Some(e) => vec![format!("Line{}@{}", *e + 1, cad.feature_name(*curve))],
                    None => one(*curve),
                };
                boxed(ui, 0, &items, "A sketch, a sketch line or a curve");
                choices(ui, at_end, &[
                    (false, Pic::CurveStart, "At the start", ""),
                    (true, Pic::CurveEnd, "At the end", ""),
                ]);
            });
        }
        Extra::MountingBoss { face, at, diameter, height, hole, hole_depth, fins, fin_length, fin_height, fin_thickness } => {
            group_opt(ui, "Position", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the flat face where the boss stands");
                xyz(ui, at);
            });
            group_opt(ui, "Boss", |ui| {
                mm_field(ui, "Outer Diameter", diameter, 0.01);
                mm_field(ui, "Height", height, 0.01);
                mm_field(ui, "Hole Diameter", hole, 0.0);
                mm_field(ui, "Hole Depth", hole_depth, 0.0);
            });
            group_opt(ui, "Fins", |ui| {
                num_field(ui, "Number of Fins", fins, 1.0, 0.0..=16.0, "");
                mm_field(ui, "Fin Length", fin_length, 0.0);
                mm_field(ui, "Fin Height", fin_height, 0.0);
                mm_field(ui, "Fin Thickness", fin_thickness, 0.0);
            });
        }
        Extra::SnapHook { face, at, angle_deg, height, thickness, width, overhang, lip } => {
            group_opt(ui, "Position", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the flat face where the hook stands");
                xyz(ui, at);
                num_field(ui, "Hook Direction", angle_deg, 15.0, -360.0..=360.0, "°");
            });
            group_opt(ui, "Beam", |ui| {
                mm_field(ui, "Height", height, 0.01);
                mm_field(ui, "Thickness", thickness, 0.01);
                mm_field(ui, "Width", width, 0.01);
            });
            group_opt(ui, "Hook", |ui| {
                mm_field(ui, "Overhang", overhang, 0.0);
                mm_field(ui, "Lip Height", lip, 0.01);
            });
        }
        Extra::Vent { face, at, angle_deg, width, length, slot, rib, depth } => {
            group_opt(ui, "Position", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the flat face where the vent goes");
                xyz(ui, at);
                num_field(ui, "Angle", angle_deg, 15.0, -360.0..=360.0, "°");
            });
            group_opt(ui, "Slots", |ui| {
                mm_field(ui, "Vent Width", width, 0.01);
                mm_field(ui, "Slot Length", length, 0.01);
                mm_field(ui, "Slot Width", slot, 0.01);
                mm_field(ui, "Rib Width", rib, 0.0);
                mm_field(ui, "Depth (0: through the wall)", depth, 0.0);
            });
        }
        Extra::LipGroove { face, lip, height, width, clearance } => {
            group_opt(ui, "Type", |ui| {
                choices(ui, lip, &[
                    (true, Pic::Lip, "Lip", ""),
                    (false, Pic::Groove, "Groove", ""),
                ]);
            });
            group_opt(ui, "Rim Face", |ui| boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the rim of the shelled part"));
            group_opt(ui, "Parameters", |ui| {
                mm_field(ui, "Height", height, 0.01);
                mm_field(ui, "Width", width, 0.01);
                if !*lip {
                    mm_field(ui, "Clearance", clearance, 0.0);
                }
            });
        }
        // Drawn in its own PropertyManager (see `sketch3d`).
        Extra::Sketch3d { .. } => {}
        Extra::Curve { points, closed } => {
            group_opt(ui, "Points (X, Y, Z)", |ui| {
                let mut del = None;
                for (i, p) in points.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut p.x).update_while_editing(false).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.y).update_while_editing(false).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.z).update_while_editing(false).speed(0.5).max_decimals(3));
                        if ui.small_button("x").clicked() {
                            del = Some(i);
                        }
                    });
                }
                if let Some(i) = del {
                    points.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui.button("Add").clicked() {
                        let p = points.last().copied().unwrap_or(DVec3::ZERO) + DVec3::X * 10.0;
                        points.push(p);
                    }
                    if ui.button("Browse...").clicked() {
                        crate::platform::open(crate::platform::Pick::Points);
                    }
                });
                ui.checkbox(closed, "Closed");
            });
        }
        Extra::SurfaceExtrude { sketch, depth, mid_plane, reverse, second, depth2, cap } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch, or a plane to draw one on"));
            group_opt(ui, "Direction 1", |ui| {
                combo(ui, "surf_end", if *mid_plane { "Mid Plane" } else { "Blind" }, |ui| {
                    ui.selectable_value(mid_plane, false, "Blind");
                    ui.selectable_value(mid_plane, true, "Mid Plane");
                });
                mm_field(ui, "Depth", depth, 0.001);
                crate::choice::reverse(ui, reverse, "Reverse direction");
                ui.checkbox(cap, "Cap end").on_hover_text("Closes both ends of closed contours: a solid.");
            });
            if !*mid_plane {
                group_opt(ui, "Direction 2", |ui| {
                    ui.checkbox(second, "Extrude both ways");
                    if *second {
                        mm_field(ui, "Depth 2", depth2, 0.001);
                    }
                });
            }
        }
        Extra::Member { sketches, profile, corner, angle_deg, mirror, how } => {
            use mendy_document::weld::{Profile, Shape, Standard};
            group_opt(ui, "Selections", |ui| {
                let st = profile.standard;
                let saved = crate::weld_profiles::list();
                let folder = profile.own.as_ref().map(|o| o.folder.clone());
                ui.horizontal(|ui| {
                    name_cell(ui, "Standard");
                    combo(ui, "weld_standard", folder.as_deref().unwrap_or(st.label()), |ui| {
                        let own = crate::weld_profiles::folders(&saved);
                        // (First: the list is long.)
                        let any = !own.is_empty();
                        for p in own {
                            let name = &p.own.as_ref().unwrap().folder;
                            let now = folder.as_ref().is_some_and(|f| f.eq_ignore_ascii_case(name));
                            if ui.selectable_label(now, name).clicked() && !now {
                                *profile = p.clone();
                            }
                        }
                        if any {
                            ui.separator();
                        }
                        for x in Standard::ALL {
                            let now = folder.is_none() && st == x;
                            if ui.selectable_label(now, x.label()).clicked() && !now {
                                // The same type, a middle size of the new standard.
                                let sizes = profile.shape.sizes_in(x);
                                *profile = Profile::of(x, profile.shape, sizes[sizes.len() / 2]);
                            }
                        }
                    });
                });
                if profile.own.is_some() {
                    crate::weld_profiles::choose(ui, profile, &saved);
                    return;
                }
                ui.horizontal(|ui| {
                    name_cell(ui, "Type");
                    combo(ui, "weld_type", &profile.shape.label_in(st), |ui| {
                        for s in Shape::ALL {
                            if ui.selectable_label(profile.shape == s, s.label_in(st)).clicked() && profile.shape != s {
                                let sizes = s.sizes_in(st);
                                *profile = Profile::of(st, s, sizes[sizes.len() / 2]);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    name_cell(ui, "Size");
                    combo(ui, "weld_size", &profile.size.clone(), |ui| {
                        for z in profile.shape.sizes_in(profile.standard) {
                            if ui.selectable_label(profile.size == z, z).clicked() {
                                profile.size = z.to_string();
                            }
                        }
                    });
                });
            });
            group_opt(ui, "Groups (path segments)", |ui| {
                let items: Vec<String> = sketches.iter().map(|id| cad.feature_name(*id)).collect();
                boxed(ui, 0, &items, "Click sketches: a member goes along each of their lines");
            });
            group_opt(ui, "Corner Treatment", |ui| {
                use mendy_document::extra::Corner;
                let mut now = (*corner, *corner == Corner::Butt && how.other_through);
                choices(ui, &mut now, &[
                    ((Corner::Miter, false), Pic::Miter, "End Miter", ""),
                    ((Corner::Butt, false), Pic::Butt1, "End Butt1", ""),
                    ((Corner::Butt, true), Pic::Butt2, "End Butt2", "The other member runs through at the corner."),
                    ((Corner::None, false), Pic::NoCorner, "None", "The members meet at their lines."),
                ]);
                (*corner, how.other_through) = now;
                if *corner != Corner::None {
                    mm_field(ui, "Weld Gap", &mut how.gap, 0.0);
                }
            });
            group_opt(ui, "Profile", |ui| {
                num_field(ui, "Rotation Angle", angle_deg, 5.0, -360.0..=360.0, "°");
                ui.checkbox(mirror, "Mirror Profile");
            });
        }
        Extra::TrimExtend { bodies, boundary, how } => {
            let mut changed = false;
            group_opt(ui, "Corner Type", |ui| {
                changed = choices(ui, &mut how.corner, &[
                    (TrimCorner::Trim, Pic::TrimOne, "End Trim", "The members end at a plane, a face or other bodies."),
                    (TrimCorner::Miter, Pic::Miter, "End Miter", "Two members meet at the plane halfway between them."),
                    (TrimCorner::Butt1, Pic::Butt1, "End Butt1", "The other member ends at the one trimmed."),
                    (TrimCorner::Butt2, Pic::Butt2, "End Butt2", "The other member runs through."),
                ]);
            });
            let trim = how.corner == TrimCorner::Trim;
            if changed && !trim {
                // Two members, one in each box.
                bodies.truncate(1);
                how.tools.truncate(1);
                *boundary = None;
            }
            let names = |v: &[BodyMark]| v.iter().map(body).collect::<Vec<_>>();
            group_opt(ui, "Bodies to Be Trimmed", |ui| boxed(ui, 0, &names(bodies), if trim { "Click the members to trim or extend" } else { "Click a member" }));
            group_opt(ui, "Trimming Boundary", |ui| {
                if trim {
                    ui.label("Face/Plane");
                    boxed(ui, 1, &plane(boundary), "A plane or flat face: they are cut back to it, or run on to it");
                    ui.label("Bodies");
                    boxed(ui, 2, &names(&how.tools), "Or bodies: they are cut to fit round them");
                } else {
                    boxed(ui, 1, &names(&how.tools), "Click the member it makes a corner with");
                }
                if how.tools.is_empty() || !trim {
                    mm_field(ui, "Weld Gap", &mut how.gap, 0.0);
                }
            });
        }
        Extra::Gusset { faces, d1, d2, thickness, how } => {
            group_opt(ui, "Supporting Faces", |ui| {
                boxed(ui, 0, &faces[0].iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "A flat face");
                boxed(ui, 1, &faces[1].iter().map(|_| "Face<2>".to_string()).collect::<Vec<_>>(), "The flat face it meets");
            });
            group_opt(ui, "Profile", |ui| {
                mm_field(ui, "D1", d1, 0.01);
                mm_field(ui, "D2", d2, 0.01);
                use mendy_document::extra::{GussetAt, RibSide};
                let mut many = how.polygon.is_some();
                choices(ui, &mut many, &[
                    (false, Pic::GussetTriangle, "Triangular Profile", ""),
                    (true, Pic::GussetPolygon, "Polygonal Profile", ""),
                ]);
                if many {
                    let h = how.polygon.get_or_insert([*d2 * 0.3, *d1 * 0.3]);
                    mm_field(ui, "Height at D1", &mut h[0], 0.01);
                    mm_field(ui, "Height at D2", &mut h[1], 0.01);
                } else {
                    how.polygon = None;
                }
                let mut on = how.chamfer.is_some();
                ui.checkbox(&mut on, "Chamfer").on_hover_text("Cuts off the inner corner, to leave room for a weld bead.");
                if on {
                    mm_field(ui, "Chamfer Size", how.chamfer.get_or_insert(*d1 * 0.1), 0.01);
                } else {
                    how.chamfer = None;
                }
                ui.label("Thickness");
                choices(ui, &mut how.side, &[
                    (RibSide::First, Pic::SideFirst, "Inner Side", ""),
                    (RibSide::Both, Pic::SideBoth, "Both Sides", ""),
                    (RibSide::Second, Pic::SideSecond, "Outer Side", ""),
                ]);
                mm_field(ui, "Gusset Thickness", thickness, 0.01);
                ui.label("Location");
                choices(ui, &mut how.at, &[
                    (GussetAt::Start, Pic::AtStart, "Start Point", ""),
                    (GussetAt::Middle, Pic::AtMiddle, "Mid Point", ""),
                    (GussetAt::End, Pic::AtEnd, "End Point", ""),
                ]);
                mm_field(ui, "Offset", &mut how.offset, -1e6);
            });
            group_opt(ui, "Tab and Slot", |ui| {
                let mut on = how.tabs.is_some();
                ui.checkbox(&mut on, "Tabs, with slots cut for them").on_hover_text("Tabs on both sides of the gusset, and slots in the bodies it stands on: it finds its place by itself for welding.");
                if !on {
                    how.tabs = None;
                    return;
                }
                let t = how.tabs.get_or_insert_with(|| mendy_document::extra::GussetTabs { length: (d1.min(*d2) * 0.3).max(0.1), ..Default::default() });
                num_field(ui, "Tabs per Side", &mut t.count, 1.0, 1.0..=100.0, "");
                mm_field(ui, "Tab Length", &mut t.length, 0.01);
                let mut own = t.height > 0.0;
                ui.checkbox(&mut own, "Own tab height").on_hover_text("Else the tabs are as high as the wall is thick.");
                if !own {
                    t.height = 0.0;
                } else {
                    if t.height <= 0.0 {
                        t.height = 3.0;
                    }
                    mm_field(ui, "Tab Height", &mut t.height, 0.01);
                }
                mm_field(ui, "Clearance", &mut t.clearance, 0.0);
                ui.checkbox(&mut t.through, "Slots through the wall");
            });
        }
        Extra::SheetGusset { faces, how } => {
            use mendy_document::extra::GussetAt;
            group_opt(ui, "Position", |ui| {
                boxed(ui, 0, &faces[0].iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the flat face on one side of a bend");
                boxed(ui, 1, &faces[1].iter().map(|_| "Face<2>".to_string()).collect::<Vec<_>>(), "Click the flat face on its other side");
                choices(ui, &mut how.at, &[
                    (GussetAt::Start, Pic::AtStart, "Start Point", ""),
                    (GussetAt::Middle, Pic::AtMiddle, "Mid Point", ""),
                    (GussetAt::End, Pic::AtEnd, "End Point", ""),
                ]);
                mm_field(ui, "Offset", &mut how.offset, -1e6);
                num_field(ui, "Instances", &mut how.count, 1.0, 1.0..=100.0, "");
                if how.count > 1.5 {
                    mm_field(ui, "Spacing", &mut how.spacing, 0.01);
                }
            });
            group_opt(ui, "Profile", |ui| {
                let mut by_depth = how.depth.is_some();
                ui.radio_value(&mut by_depth, true, "Indent depth").on_hover_text("From the sharp inner corner to the ridge, which leans alike on both flanges.");
                if by_depth {
                    mm_field(ui, "Depth", how.depth.get_or_insert(10.0), 0.01);
                }
                ui.radio_value(&mut by_depth, false, "Profile dimensions").on_hover_text("How far it reaches along each flange from the sharp inner corner.");
                if !by_depth {
                    how.depth = None;
                    mm_field(ui, "D1 (on Face<1>)", &mut how.d1, 0.01);
                    mm_field(ui, "D2 (on Face<2>)", &mut how.d2, 0.01);
                }
                let mut flat = how.flat.is_some();
                choices(ui, &mut flat, &[
                    (false, Pic::GussetRounded, "Rounded Gusset", ""),
                    (true, Pic::GussetFlat, "Flat Gusset", ""),
                ]);
                if flat {
                    mm_field(ui, "Edge Fillet", how.flat.get_or_insert(1.0), 0.0);
                } else {
                    how.flat = None;
                }
            });
            group_opt(ui, "Dimensions", |ui| {
                mm_field(ui, "Indent Width", &mut how.width, 0.01);
                fn maybe(ui: &mut egui::Ui, label: &str, tip: &str, v: &mut Option<f64>, new: f64) -> bool {
                    let mut on = v.is_some();
                    ui.checkbox(&mut on, label).on_hover_text(tip);
                    *v = on.then(|| v.unwrap_or(new));
                    on
                }
                if maybe(ui, "Own indent thickness", "Else the gusset is as thick as the sheet.", &mut how.thickness, 1.0) {
                    mm_field(ui, "Indent Thickness", how.thickness.as_mut().unwrap(), 0.01);
                }
                if maybe(ui, "Side face draft", "", &mut how.draft_deg, 3.0) {
                    num_field(ui, "Draft Angle", how.draft_deg.as_mut().unwrap(), 1.0, 0.0..=60.0, "°");
                }
                if maybe(ui, "Inner corner fillet", "Where it meets the flanges, inside of the bend.", &mut how.inner_fillet, 1.0) {
                    mm_field(ui, "Inner Fillet Radius", how.inner_fillet.as_mut().unwrap(), 0.01);
                }
                if maybe(ui, "Outer corner fillet", "Around the hollow, on the outside of the bend.", &mut how.outer_fillet, 1.0) {
                    mm_field(ui, "Outer Fillet Radius", how.outer_fillet.as_mut().unwrap(), 0.01);
                }
            });
        }
        Extra::EndCap { face, thickness, inset, inward, how } => {
            group_opt(ui, "Parameters", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "The end face of a tube");
                choices(ui, inward, &[
                    (false, Pic::CapOut, "Outward", ""),
                    (true, Pic::CapIn, "Inward", ""),
                ]);
                mm_field(ui, "Thickness", thickness, 0.01);
            });
            group_opt(ui, "Offset", |ui| {
                mm_field(ui, "Offset Value", inset, 0.0);
            });
            group_opt(ui, "Corner Treatment", |ui| {
                let mut now = if how.corner <= 0.0 { 0 } else { 1 + how.round as u8 };
                let was = now;
                choices(ui, &mut now, &[
                    (0, Pic::CornerSharp, "None", ""),
                    (1, Pic::CornerCut, "Chamfer", ""),
                    (2, Pic::CornerRound, "Fillet", ""),
                ]);
                if now != was {
                    how.round = now == 2;
                    how.corner = if now == 0 { 0.0 } else { how.corner.max(3.0) };
                }
                if now > 0 {
                    mm_field(ui, if how.round { "Fillet Size" } else { "Chamfer Distance" }, &mut how.corner, 0.01);
                }
            });
        }
        Extra::Draft { neutral, faces, angle_deg, reverse, how } => {
            group_opt(ui, "Type of Draft: Neutral Plane", |ui| {
                num_field(ui, "Draft Angle", angle_deg, 0.5, 0.01..=89.0, "°");
            });
            group_opt(ui, "Neutral Plane", |ui| {
                boxed(ui, 0, &plane(neutral), "A plane or flat face: the faces turn about where they meet it");
                crate::choice::reverse(ui, reverse, "Reverse Direction");
            });
            group_opt(ui, "Faces to Draft", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 1, &items, "Click the faces to draft");
                use mendy_document::extra::DraftHow;
                ui.label("Face propagation");
                let names = [(DraftHow::None, "None"), (DraftHow::AllFaces, "All Faces"), (DraftHow::InnerFaces, "Inner Faces"), (DraftHow::OuterFaces, "Outer Faces")];
                egui::ComboBox::from_id_salt("draft_faces").selected_text(names.iter().find(|n| n.0 == *how).map_or("", |n| n.1)).show_ui(ui, |ui| {
                    for (h, n) in names {
                        ui.selectable_value(how, h, n);
                    }
                }).response.on_hover_text("Takes the faces beside the neutral face as well: all of them, those around its holes, or those around its outside.");
            });
        }
        Extra::SplitLine { sketch, faces } => {
            group_opt(ui, "Type of Split: Projection", |ui| {
                boxed(ui, 0, &one(*sketch), "The sketch to project");
            });
            group_opt(ui, "Faces to Split", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 1, &items, "Click faces (none: every face it crosses)");
            });
        }
        Extra::ProjectedCurve { sketch, faces, how } => {
            group_opt(ui, "Projection Type", |ui| {
                choices(ui, &mut how.on_sketch, &[
                    (false, Pic::OnFaces, "Sketch on Faces", ""),
                    (true, Pic::OnSketch, "Sketch on Sketch", ""),
                ]);
            });
            if how.on_sketch {
                group_opt(ui, "Sketches to Project", |ui| {
                    let items: Vec<String> = one(*sketch).into_iter().chain(how.onto.map(|id| cad.feature_name(id))).collect();
                    boxed(ui, 0, &items, "Two sketches on planes at an angle: the curve looks like each from its own plane");
                });
            } else {
                group_opt(ui, "Sketch to Project", |ui| boxed(ui, 0, &one(*sketch), "The sketch to project"));
                group_opt(ui, "Projection Faces", |ui| {
                    let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                    boxed(ui, 1, &items, "Click the faces");
                });
                group_opt(ui, "Direction of Projection", |ui| {
                    boxed(ui, 2, &axis(&how.along), "An edge, axis or flat face (left empty: square to the sketch)");
                    ui.add_enabled(!how.both, egui::Checkbox::new(&mut how.reverse, "Reverse Projection"));
                    ui.checkbox(&mut how.both, "Bi-directional").on_hover_text("Projects to both sides of the sketch");
                });
            }
        }
        Extra::RefPoint { at, offset } => {
            group_opt(ui, "Selections", |ui| {
                boxed(ui, 0, &at.iter().map(|p| point_name(cad, p)).collect::<Vec<_>>(), "A vertex, an edge (its middle), a face (its center), or the origin");
            });
            group_opt(ui, "Offset", |ui| {
                mm_field(ui, "X", &mut offset.x, -1e6);
                mm_field(ui, "Y", &mut offset.y, -1e6);
                mm_field(ui, "Z", &mut offset.z, -1e6);
            });
        }
        Extra::ConnectPoint(c) => crate::connect_ui::panel(ui, cad, c, &mut boxed),
        Extra::PlaneThrough { .. } => plane_panel(ui, cad, e, &mut boxed),
        Extra::CoordSys { origin, x, z, flip_x, flip_z } => {
            group_opt(ui, "Origin", |ui| boxed(ui, 0, &origin.iter().map(|p| point_name(cad, p)).collect::<Vec<_>>(), "A vertex, an edge's middle, a point, or the origin"));
            group_opt(ui, "X Axis", |ui| {
                boxed(ui, 1, &axis(x), "An edge, axis or face (left empty: along X)");
                crate::choice::reverse(ui, flip_x, "Reverse X Axis Direction");
            });
            group_opt(ui, "Z Axis", |ui| {
                boxed(ui, 2, &axis(z), "An edge, axis or face (left empty: along Z)");
                crate::choice::reverse(ui, flip_z, "Reverse Z Axis Direction");
            });
        }
        Extra::DeleteFace { faces, patch } => {
            group_opt(ui, "Selections", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 0, &items, "Click the faces to delete");
                if ui.small_button("Clear Selections").clicked() {
                    faces.clear();
                }
            });
            group_opt(ui, "Options", |ui| {
                choices(ui, patch, &[
                    (false, Pic::FaceDelete, "Delete", ""),
                    (true, Pic::FacePatch, "Delete and Patch", ""),
                ]);
            });
        }
        Extra::MoveFace { faces, how, distance, reverse, delta, axis: a, angle_deg } => {
            group_opt(ui, "Move Face", |ui| {
                choices(ui, how, &[
                    (FaceMove::Offset, Pic::FaceOffset, "Offset", ""),
                    (FaceMove::Translate, Pic::FaceMove, "Translate", ""),
                    (FaceMove::Rotate, Pic::FaceTurn, "Rotate", ""),
                ]);
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 0, &items, "Click the faces to move");
                if ui.small_button("Clear Selections").clicked() {
                    faces.clear();
                }
            });
            match how {
                FaceMove::Offset => group_opt(ui, "Parameters", |ui| {
                    mm_field(ui, "Distance", distance, 0.001);
                    crate::choice::reverse(ui, reverse, "Reverse Direction");
                }),
                FaceMove::Translate => group_opt(ui, "Parameters", |ui| {
                    num_field(ui, "Delta X", &mut delta.x, 0.5, -1e5..=1e5, "mm");
                    num_field(ui, "Delta Y", &mut delta.y, 0.5, -1e5..=1e5, "mm");
                    num_field(ui, "Delta Z", &mut delta.z, 0.5, -1e5..=1e5, "mm");
                }),
                FaceMove::Rotate => group_opt(ui, "Parameters", |ui| {
                    boxed(ui, 1, &axis(a), "Axis: an edge, an axis or a cylindrical face");
                    num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
                    crate::choice::reverse(ui, reverse, "Reverse Direction");
                }),
            }
        }
        Extra::Indent { target, faces, keep, cut, thickness, clearance } => {
            group_opt(ui, "Selections", |ui| {
                ui.label("Target body");
                boxed(ui, 0, &target.iter().map(body).collect::<Vec<_>>(), "Click the body to form");
                ui.label("Tool body region");
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 1, &items, "Click a face of the tool, on the side to go round");
                ui.add_enabled_ui(!*cut, |ui| {
                    choices(ui, keep, &[
                        (true, Pic::ToolKeep, "Keep selections", ""),
                        (false, Pic::ToolRemove, "Remove selections", ""),
                    ]);
                });
                ui.checkbox(cut, "Cut");
            });
            group_opt(ui, "Parameters", |ui| {
                if !*cut {
                    mm_field(ui, "Thickness", thickness, 0.001);
                }
                mm_field(ui, "Clearance", clearance, 0.0);
            });
        }
        Extra::FlatPattern {} => {
            group_opt(ui, "Flat Pattern", |ui| {
                ui.label("The sheet as it is cut, before it is bent. Suppress this feature to fold it again.");
            });
        }
        Extra::Surf(x) => {
            let op = x.op;
            for (slot, (kind, title, hint)) in op.slots().iter().enumerate() {
                // What Extend goes up to belongs to its End Condition.
                if op == SurfOp::Extend && slot > 0 && !matches!((x.mode, kind), (2, Pick::Point) | (3, Pick::Tools | Pick::Plane)) {
                    continue;
                }
                let n = |count: usize, what: &str| (1..=count).map(|i| format!("{what}<{i}>")).collect::<Vec<_>>();
                let items = match kind {
                    Pick::Sketch | Pick::Sketches => x.sketches.iter().map(|i| cad.feature_name(*i)).collect(),
                    Pick::Path | Pick::Sketches2 => x.sketches2.iter().map(|i| cad.feature_name(*i)).collect(),
                    Pick::Edges => n(x.edges.len(), "Edge"),
                    Pick::Faces => n(x.faces.len(), "Face"),
                    Pick::Surfaces => x.bodies.iter().map(body).collect(),
                    Pick::Tools => x.tools.iter().map(body).collect(),
                    Pick::Plane => plane(&x.plane),
                    Pick::Point => x.point.iter().map(|p| point_name(cad, p)).collect(),
                };
                group_opt(ui, title, |ui| boxed(ui, slot as u8, &items, hint));
            }
            let plain = matches!(op, SurfOp::Boundary | SurfOp::Planar);
            if !plain { group_opt(ui, "Options", |ui| match op {
                SurfOp::Revolve => {
                    num_field(ui, "Angle", &mut x.value, 1.0, 0.1..=360.0, "°");
                    ui.checkbox(&mut x.option, "Mid Plane");
                    crate::choice::reverse(ui, &mut x.flip, "Reverse direction");
                }
                SurfOp::Sweep => {
                    ui.label("The profile keeps its angle to the path.");
                }
                SurfOp::Loft => {
                    ui.checkbox(&mut x.option, "Straight between the profiles");
                }
                SurfOp::Fill => {
                    ui.checkbox(&mut x.option, "Tangent to the faces around");
                    if x.option {
                        mm_field(ui, "Dome height", &mut x.value, 0.0);
                        ui.label("Where the faces stand square to the opening; 0 for round.");
                    }
                    ui.checkbox(&mut x.merge, "Merge result").on_hover_text("Joins the patch to the surface, and makes a solid of it if that closes it.");
                }
                SurfOp::Offset => {
                    mm_field(ui, "Distance", &mut x.value, 0.0);
                    crate::choice::reverse(ui, &mut x.flip, "Reverse direction");
                    ui.label("A distance of 0 copies the faces.");
                }
                SurfOp::Ruled => {
                    choices(ui, &mut x.mode, &[
                        (1, Pic::RuledTangent, "Tangent to Surface", ""),
                        (0, Pic::RuledNormal, "Normal to Surface", ""),
                        (2, Pic::RuledPlane, "Perpendicular to Plane", ""),
                    ]);
                    mm_field(ui, "Distance", &mut x.value, 0.001);
                    crate::choice::reverse(ui, &mut x.flip, "Reverse direction");
                }
                SurfOp::Radiate => {
                    crate::choice::reverse(ui, &mut x.flip, "Flip radiate direction");
                    mm_field(ui, "Radiate Distance", &mut x.value, 0.001);
                }
                SurfOp::Knit => {
                    ui.checkbox(&mut x.option, "Create solid").on_hover_text("If the surfaces enclose a space.");
                    num_field(ui, "Gap Tolerance", &mut x.value, 0.001, 0.0001..=5.0, "mm");
                }
                SurfOp::Extend => {
                    ui.label("End Condition");
                    if x.mode < 2 {
                        x.mode = 1;
                    }
                    if choices(ui, &mut x.mode, &[(1, Pic::ReachLength, "Distance", ""), (2, Pic::ReachPoint, "Up To Point", ""), (3, Pic::ReachSurface, "Up To Surface", "")]) {
                        // Once there are edges, the next pick is what they go
                        // up to.
                        *focus = PmFocus::Extra(if x.mode == 1 || x.edges.is_empty() { 0 } else { x.mode as u8 - 1 });
                    }
                    if x.mode == 1 {
                        mm_field(ui, "Distance", &mut x.value, 0.001);
                    }
                    ui.label("Extension Type");
                    choices(ui, &mut x.option, &[
                        (false, Pic::ExtendSame, "Same surface", ""),
                        (true, Pic::ExtendLinear, "Linear", ""),
                    ]);
                }
                SurfOp::Trim => {
                    ui.label("Trim Type");
                    choices(ui, &mut x.option, &[(false, Pic::TrimOne, "Standard", "Only the surfaces are trimmed."), (true, Pic::TrimMutual, "Mutual", "The surfaces and the trim tool trim each other.")]);
                    ui.label("Keep");
                    let mut keep = if x.mode == 2 && !x.option { 2 } else { x.flip as u32 };
                    let sides = [(0, Pic::KeepOne, "One side", ""), (1, Pic::KeepOther, "The other side", ""), (2, Pic::KeepAll, "All pieces", "Splits the surfaces and throws nothing away.")];
                    if choices(ui, &mut keep, &sides[..if x.option { 2 } else { 3 }]) {
                        x.flip = keep == 1;
                        x.mode = if keep == 2 { 2 } else { 1 };
                    }
                    if x.option {
                        let mut other = x.mode == 0;
                        ui.checkbox(&mut other, "Keep the other side of the tool");
                        x.mode = if other { 0 } else { 1 };
                        ui.checkbox(&mut x.merge, "Knit them together");
                    }
                }
                SurfOp::Untrim => {
                    choices(ui, &mut x.option, &[
                        (true, Pic::FillHoles, "Only holes", ""),
                        (false, Pic::FillEdges, "All edges", ""),
                    ]);
                }
                SurfOp::MidSurface => {
                    num_field(ui, "Position", &mut x.value, 1.0, 0.0..=100.0, "%");
                }
                SurfOp::CutWith => {
                    ui.checkbox(&mut x.flip, "Cut the other side");
                }
                SurfOp::ThickenCut => {
                    mm_field(ui, "Thickness", &mut x.value, 0.001);
                    choices(ui, &mut x.option, &[
                        (false, Pic::SideSecond, "One side", ""),
                        (true, Pic::SideBoth, "Both sides", ""),
                    ]);
                    if !x.option {
                        crate::choice::reverse(ui, &mut x.flip, "Reverse direction");
                    }
                }
                SurfOp::ReplaceFace => {
                    ui.label("The body is carried on, or cut off, at the surface.");
                }
                SurfOp::Freeform => {
                    let mut gone = None;
                    for i in 0..x.bumps.len() {
                        let at = x.bump_at(i);
                        let b = &mut x.bumps[i];
                        ui.push_id(i, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(format!("Point {}", i + 1));
                                if ui.small_button("x").on_hover_text("Remove the point").clicked() {
                                    gone = Some(i);
                                }
                            });
                            match at {
                                Some(p) => {
                                    ui.label(egui::RichText::new(format!("On the face at ({:.2}, {:.2}, {:.2})", p.x, p.y, p.z)).weak());
                                }
                                None => {
                                    num_field(ui, "Along", &mut b[0], 1.0, 0.0..=100.0, "%");
                                    num_field(ui, "Across", &mut b[1], 1.0, 0.0..=100.0, "%");
                                }
                            }
                            num_field(ui, "Height", &mut b[2], 0.5, -1e5..=1e5, "mm");
                            mm_field(ui, "Radius", &mut b[3], 0.0);
                        });
                    }
                    if let Some(i) = gone {
                        x.remove_bump(i);
                    }
                    if ui.button("Add point in the middle").clicked() {
                        x.bumps.push([50.0, 50.0, 5.0, 0.0]);
                    }
                    ui.label("Click the face to add a point where you click. A radius of 0 reaches as far as the edges allow.");
                }
                SurfOp::Boundary | SurfOp::Planar => {}
            }) }
        }
        Extra::Deform { kind, bodies, point, dir, distance, radius, reverse, stiffness, from, to, .. } => {
            group_opt(ui, "Deform Type", |ui| {
                choices(ui, kind, &[
                    (DeformKind::Point, Pic::DeformPoint, "Point", ""),
                    (DeformKind::CurveToCurve, Pic::DeformCurve, "Curve to curve", ""),
                ]);
            });
            match kind {
                DeformKind::Point => {
                    group_opt(ui, "Deform Point", |ui| {
                        boxed(ui, 0, &point.iter().map(|p| point_name(cad, p)).collect::<Vec<_>>(), "Click a place on a face, a vertex or an edge");
                        crate::choice::reverse(ui, reverse, "Reverse direction");
                        mm_field(ui, "Deform distance", distance, 0.0);
                        boxed(ui, 1, &axis(dir), "Direction: an edge, an axis or a flat face (none = square to the face)");
                    });
                }
                DeformKind::CurveToCurve => {
                    group_opt(ui, "Deform Curves", |ui| {
                        boxed(ui, 0, &from.iter().map(|id| cad.feature_name(*id)).collect::<Vec<_>>(), "Initial curves: sketches or curves");
                        boxed(ui, 1, &to.iter().map(|id| cad.feature_name(*id)).collect::<Vec<_>>(), "Target curves, one for each, in the same order");
                        if from.len() != to.len() {
                            ui.label(egui::RichText::new("Give each initial curve a target curve.").color(egui::Color32::from_rgb(200, 90, 0)));
                        }
                    });
                }
            }
            group_opt(ui, "Deform Region", |ui| {
                mm_field(ui, "Deform radius", radius, 0.001);
                boxed(ui, 2, &bodies.iter().map(body).collect::<Vec<_>>(), "Bodies to deform (none = all of them)");
            });
            group_opt(ui, "Shape Options", |ui| {
                ui.label("Stiffness");
                choices(ui, stiffness, &[
                    (Stiffness::Minimum, Pic::StiffLow, "Minimum", ""),
                    (Stiffness::Medium, Pic::StiffMid, "Medium", ""),
                    (Stiffness::Maximum, Pic::StiffHigh, "Maximum", ""),
                ]);
            });
        }
        Extra::Flex { bodies, kind, angle_deg, factor, distance, axis: a, turn_deg, trim1, trim2, shift, hold, reverse } => {
            group_opt(ui, "Flex Input", |ui| {
                boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies (none = all of them)");
                choices(ui, kind, &[(FlexKind::Bending, Pic::Bend, "Bending", ""), (FlexKind::Twisting, Pic::Twist, "Twisting", ""), (FlexKind::Tapering, Pic::Taper, "Tapering", ""), (FlexKind::Stretching, Pic::Stretch, "Stretching", "")]);
                match kind {
                    FlexKind::Bending => num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°"),
                    FlexKind::Twisting => num_field(ui, "Angle", angle_deg, 1.0, -3600.0..=3600.0, "°"),
                    FlexKind::Tapering => num_field(ui, "Taper factor", factor, 0.01, -1.98..=1.98, ""),
                    FlexKind::Stretching => num_field(ui, "Distance", distance, 0.5, -1e5..=1e5, "mm"),
                };
            });
            group_opt(ui, "Trim Planes", |ui| {
                ui.label("From the two ends of the bodies");
                mm_field(ui, "Plane 1", trim1, 0.0);
                mm_field(ui, "Plane 2", trim2, 0.0);
            });
            group_opt(ui, "Triad", |ui| {
                boxed(ui, 1, &axis(a), "Axis: an edge, a round face or an axis (none = the longest way)");
                crate::choice::reverse(ui, reverse, "Reverse axis");
                num_field(ui, "Rotation", turn_deg, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Offset X", &mut shift[0], 0.5, -1e5..=1e5, "mm");
                num_field(ui, "Offset Y", &mut shift[1], 0.5, -1e5..=1e5, "mm");
                ui.label("Stays in place:");
                choices(ui, hold, &[
                    (FlexHold::Middle, Pic::HoldMiddle, "The middle", ""),
                    (FlexHold::First, Pic::HoldFirst, "Trim plane 1", ""),
                    (FlexHold::Second, Pic::HoldSecond, "Trim plane 2", ""),
                ]);
            });
        }
        Extra::Thicken { bodies, thickness, reverse, both } => {
            group_opt(ui, "Thicken Parameters", |ui| {
                boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click the surface bodies");
                choices(ui, both, &[
                    (false, Pic::SideSecond, "One side", ""),
                    (true, Pic::SideBoth, "Both sides", ""),
                ]);
                mm_field(ui, "Thickness", thickness, 0.001);
                if !*both {
                    crate::choice::reverse(ui, reverse, "Reverse direction");
                }
            });
        }
        Extra::SheetBase { sketch, thickness, radius, k, depth, mid_plane, reverse, allow } => {
            let open = cad.doc.sketch(*sketch).is_some_and(|s| profile::regions(s).is_empty());
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "Closed contours, one open chain of lines and arcs, or a plane to draw on"));
            if open {
                group_opt(ui, "Direction 1", |ui| {
                    mm_field(ui, "Depth", depth, 0.001);
                    ui.checkbox(mid_plane, "Mid Plane");
                });
            }
            group_opt(ui, "Sheet Metal Parameters", |ui| {
                mm_field(ui, "Thickness", thickness, 0.01);
                mm_field(ui, "Bend Radius", radius, 0.01);
                crate::choice::reverse(ui, reverse, "Reverse thickness");
            });
            group_opt(ui, "Bend Allowance", |ui| {
                use mendy_document::extra::BendAllow;
                let way = |a: &BendAllow| match a {
                    BendAllow::KFactor => 0,
                    BendAllow::Allowance(_) => 1,
                    BendAllow::Deduction(_) => 2,
                };
                let names = ["K-Factor", "Bend Allowance", "Bend Deduction"];
                let (was, mut now) = (way(allow), way(allow));
                combo(ui, "bend_allow", names[was], |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut now, i, *n);
                    }
                });
                if now != was {
                    // As long as it was, for a right angle.
                    let (r, t) = (*radius, *thickness);
                    let flat = match allow {
                        BendAllow::KFactor => std::f64::consts::FRAC_PI_2 * (r + *k * t),
                        BendAllow::Allowance(v) => *v,
                        BendAllow::Deduction(v) => 2.0 * (r + t) - *v,
                    };
                    let round = |v: f64| (v * 1000.0).round() / 1000.0;
                    *allow = match now {
                        0 => BendAllow::KFactor,
                        1 => BendAllow::Allowance(round(flat)),
                        _ => BendAllow::Deduction(round((2.0 * (r + t) - flat).max(0.0))),
                    };
                }
                match allow {
                    BendAllow::KFactor => {
                        num_field(ui, "K-Factor", k, 0.01, 0.0..=1.0, "");
                    }
                    BendAllow::Allowance(v) => {
                        mm_field(ui, "Allowance", v, 0.0);
                    }
                    BendAllow::Deduction(v) => {
                        mm_field(ui, "Deduction", v, 0.0);
                    }
                }
            });
        }
        Extra::Hem { edges, open, length, gap, place, reverse, how } => {
            group_opt(ui, "Edges", |ui| {
                let items: Vec<String> = (1..=edges.len()).map(|i| format!("Edge<{i}>")).collect();
                boxed(ui, 0, &items, "Click straight edges of the sheet ");
                crate::choice::reverse(ui, reverse, "Reverse Direction");
                choices(ui, place, &[
                    (FlangePlace::MaterialInside, Pic::FlangeInside, "Material Inside", ""),
                    (FlangePlace::BendOutside, Pic::FlangeBend, "Bend Outside", ""),
                ]);
            });
            group_opt(ui, "Type and Size", |ui| {
                use mendy_document::extra::HemKind;
                ui.horizontal(|ui| {
                    let mut now = (*open, how.kind);
                    choices(ui, &mut now, &[
                        ((false, HemKind::Flat), Pic::HemClosed, "Closed", ""),
                        ((true, HemKind::Flat), Pic::HemOpen, "Open", ""),
                        ((false, HemKind::TearDrop), Pic::HemTear, "Tear Drop", ""),
                        ((false, HemKind::Rolled), Pic::HemRolled, "Rolled", ""),
                    ]);
                    if now.1 != how.kind {
                        how.angle_deg = if now.1 == HemKind::Rolled { 270.0 } else { 225.0 };
                    }
                    (*open, how.kind) = now;
                });
                if how.kind != HemKind::Rolled {
                    mm_field(ui, "Length", length, 0.01);
                }
                if how.kind != HemKind::Flat {
                    let most = if how.kind == HemKind::Rolled { 345.0 } else { 269.0 };
                    num_field(ui, "Angle", &mut how.angle_deg, 1.0, 181.0..=most, "°");
                    mm_field(ui, "Radius", &mut how.radius, 0.01);
                }
                if *open {
                    mm_field(ui, "Gap Distance", gap, 0.002);
                }
            });
        }
        Extra::EdgeFlange { edges, length, angle_deg, radius, place, start, end, reverse, miter, relief, corner, how } => {
            group_opt(ui, "Flange Parameters", |ui| {
                let items: Vec<String> = (1..=edges.len()).map(|i| format!("Edge<{i}>")).collect();
                boxed(ui, 0, &items, "Click straight edges of the sheet");
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
            });
            group_opt(ui, "Angle", |ui| {
                num_field(ui, "Angle", angle_deg, 1.0, 1.0..=180.0, "°");
                if ui.small_button("Hem (180°)").clicked() {
                    *angle_deg = 180.0;
                    *radius = Some(0.2);
                    *place = FlangePlace::BendOutside;
                }
            });
            group_opt(ui, "Flange Length", |ui| {
                mm_field(ui, "Length", length, 0.01);
                use mendy_document::extra::FlangeMeasure;
                choices(ui, &mut how.measure, &[
                    (FlangeMeasure::OuterVirtualSharp, Pic::SharpOuter, "Outer Virtual Sharp", "From where the outsides of the sheet would meet"),
                    (FlangeMeasure::InnerVirtualSharp, Pic::SharpInner, "Inner Virtual Sharp", "From where the insides of the sheet would meet"),
                    (FlangeMeasure::TangentBend, Pic::SharpTangent, "Tangent Bend", "From the end of the bend"),
                ]);
                mm_field(ui, "Start Offset", start, 0.0);
                mm_field(ui, "End Offset", end, 0.0);
            });
            group_opt(ui, "Flange Position", |ui| {
                choices(ui, place, &[
                    (FlangePlace::MaterialInside, Pic::FlangeInside, "Material Inside", ""),
                    (FlangePlace::MaterialOutside, Pic::FlangeOutside, "Material Outside", ""),
                    (FlangePlace::BendOutside, Pic::FlangeBend, "Bend Outside", ""),
                    (FlangePlace::VirtualSharp, Pic::FlangeSharp, "Bend from Virtual Sharp", "The virtual sharp its length is measured from lies at the edge."),
                    (FlangePlace::TangentToBend, Pic::FlangeTangent, "Tangent to Bend", "The bend touches the plane of the edge. For angles of 90 degrees and more."),
                ]);
            });
            group_opt(ui, "Corners", |ui| {
                let mut on = miter.is_some();
                ui.checkbox(&mut on, "Miter where flanges meet").on_hover_text("Cuts, or grows, the flanges of neighbouring edges until they meet.");
                *miter = on.then(|| miter.unwrap_or(0.25));
                if let Some(g) = miter {
                    mm_field(ui, "Gap", g, 0.0);
                }
                mm_field(ui, "Corner Hole", corner, 0.0);
                ui.checkbox(relief, "Relief beside short bends");
                if *relief {
                    use mendy_document::extra::ReliefShape;
                    choices(ui, &mut how.relief, &[
                        (ReliefShape::Rectangle, Pic::ReliefRect, "Rectangle", ""),
                        (ReliefShape::Obround, Pic::ReliefObround, "Obround", ""),
                        (ReliefShape::Tear, Pic::ReliefTear, "Tear", ""),
                    ]);
                    if how.relief != ReliefShape::Tear {
                        num_field(ui, "Relief Ratio", &mut how.ratio, 0.05, 0.05..=2.0, "");
                    }
                }
            });
        }
        Extra::SweptFlange { sketch, edges, radius, place, reverse } => {
            group_opt(ui, "Profile and Path", |ui| {
                boxed(ui, 0, &one(*sketch), "An open sketch of lines, on a plane square to the first edge, starting at it");
                let items: Vec<String> = (1..=edges.len()).map(|i| format!("Edge<{i}>")).collect();
                boxed(ui, 1, &items, "Click straight edges of the sheet");
            });
            group_opt(ui, "Sheet Metal Parameters", |ui| {
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
            });
            group_opt(ui, "Flange Position", |ui| {
                choices(ui, place, &[
                    (FlangePlace::MaterialInside, Pic::FlangeInside, "Material Inside", ""),
                    (FlangePlace::MaterialOutside, Pic::FlangeOutside, "Material Outside", ""),
                    (FlangePlace::BendOutside, Pic::FlangeBend, "Bend Outside", ""),
                ]);
            });
        }
        Extra::MiterFlange { sketch, edges, radius, place, gap, start, end, relief, how } => {
            group_opt(ui, "Profile", |ui| {
                boxed(ui, 0, &one(*sketch), "Click an edge to draw the profile at it, or an open sketch");
            });
            group_opt(ui, "Miter Parameters", |ui| {
                ui.label("Along Edges");
                let items: Vec<String> = (1..=edges.len()).map(|i| format!("Edge<{i}>")).collect();
                boxed(ui, 1, &items, "Click straight edges of the sheet");
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                ui.label("Flange Position");
                choices(ui, place, &[
                    (FlangePlace::MaterialInside, Pic::FlangeInside, "Material Inside", ""),
                    (FlangePlace::MaterialOutside, Pic::FlangeOutside, "Material Outside", ""),
                    (FlangePlace::BendOutside, Pic::FlangeBend, "Bend Outside", ""),
                ]);
                mm_field(ui, "Gap Distance", gap, 0.0);
            });
            group_opt(ui, "Start/End Offset", |ui| {
                mm_field(ui, "Start Offset", start, 0.0);
                mm_field(ui, "End Offset", end, 0.0);
            });
            group_opt(ui, "Relief Type", |ui| {
                ui.checkbox(relief, "Relief beside short bends");
                if *relief {
                    use mendy_document::extra::ReliefShape;
                    choices(ui, &mut how.relief, &[
                        (ReliefShape::Rectangle, Pic::ReliefRect, "Rectangle", ""),
                        (ReliefShape::Obround, Pic::ReliefObround, "Obround", ""),
                        (ReliefShape::Tear, Pic::ReliefTear, "Tear", ""),
                    ]);
                    if how.relief != ReliefShape::Tear {
                        num_field(ui, "Relief Ratio", &mut how.ratio, 0.05, 0.05..=2.0, "");
                    }
                }
            });
        }
        Extra::ClosedCorner { faces, gap } => {
            group_opt(ui, "Faces to Extend", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 0, &items, "Click a flat face of a flange at each corner to close");
            });
            group_opt(ui, "Parameters", |ui| {
                mm_field(ui, "Gap Distance", gap, 0.0);
            });
        }
        Extra::Unfold { fixed, bends } => {
            group_opt(ui, "Selections", |ui| {
                ui.label("Fixed face");
                boxed(ui, 0, &fixed.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "A flat face that stays in place (none: the first one)");
                ui.label("Bends to unfold");
                let items: Vec<String> = (1..=bends.len()).map(|i| format!("Bend<{i}>")).collect();
                boxed(ui, 1, &items, "Click the round faces of bends (none: all of them)");
                if !bends.is_empty() && ui.button("Collect All Bends").clicked() {
                    bends.clear();
                }
                ui.label(egui::RichText::new("Cut across the flat bends, then bend them back with Fold.").size(11.5).weak());
            });
        }
        Extra::Fold { fixed } => {
            group_opt(ui, "Selections", |ui| {
                ui.label("Fixed face");
                boxed(ui, 0, &fixed.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "A flat face that stays in place (none: the first one)");
                ui.label("All the bends that are flat are folded.");
            });
        }
        Extra::ConvertSheet { face, radius, k, gap } => {
            group_opt(ui, "Sheet Metal Gauges", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click a flat face of the wall that stays put");
                ui.label("The thickness is that of the walls.");
            });
            group_opt(ui, "Bend Parameters", |ui| {
                mm_field(ui, "Bend Radius", radius, 0.01);
                num_field(ui, "K-Factor", k, 0.01, 0.0..=1.0, "");
            });
            group_opt(ui, "Rip Parameters", |ui| {
                mm_field(ui, "Rip Gap", gap, 0.0);
            });
        }
        Extra::Dome { faces, height, reverse, elliptical } => {
            group_opt(ui, "Parameters", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 0, &items, "Click flat faces to put a dome on");
                mm_field(ui, "Distance", height, 0.01);
                crate::choice::reverse(ui, reverse, "Reverse direction (pressed in)");
                ui.checkbox(elliptical, "Elliptical dome");
            });
        }
        Extra::TabSlot { edge, face, count, length, height, clearance, through } => {
            group_opt(ui, "Tab", |ui| {
                boxed(ui, 0, &edge.iter().map(|_| "Edge<1>".to_string()).collect::<Vec<_>>(), "Click the edge of the tab body that stands on the other body");
                num_field(ui, "Number of Tabs", count, 1.0, 1.0..=100.0, "");
                mm_field(ui, "Tab Length", length, 0.01);
                mm_field(ui, "Tab Height (0: the slot body's thickness)", height, 0.0);
            });
            group_opt(ui, "Slot", |ui| {
                boxed(ui, 1, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Click the face of the slot body the tabs go into");
                mm_field(ui, "Clearance", clearance, 0.0);
                ui.checkbox(through, "Through all");
            });
        }
        Extra::SketchedBend { sketch, angle_deg, radius, reverse, other_side } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch with one line, on a flat face of the sheet"));
            group_opt(ui, "Bend Parameters", |ui| {
                num_field(ui, "Angle", angle_deg, 1.0, 1.0..=179.0, "°");
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
                ui.checkbox(other_side, "Other side stays");
            });
        }
        Extra::Jog { sketch, offset, angle_deg, radius, reverse, other_side } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch with one line, on a flat face of the sheet"));
            group_opt(ui, "Jog Offset", |ui| {
                mm_field(ui, "Offset", offset, 0.01);
                num_field(ui, "Angle", angle_deg, 1.0, 1.0..=179.0, "°");
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
                ui.checkbox(other_side, "Other side stays");
            });
        }
        Extra::Form { sketch, shape, length, width, height, angle_deg, reverse, part, path } => {
            group_opt(ui, "Positions", |ui| boxed(ui, 0, &one(*sketch), "A sketch with points, on a flat face of the sheet"));
            group_opt(ui, "Shape", |ui| {
                use mendy_document::extra::FormShape;
                choices(ui, shape, &[(FormShape::Louver, Pic::Louver, "Louver", ""), (FormShape::DomedLouver, Pic::DomedLouver, "Domed Louver", ""), (FormShape::Bead, Pic::Bead, "Bead", ""), (FormShape::Dimple, Pic::Dimple, "Dimple", ""), (FormShape::Own, Pic::OwnForm, "A part of my own", "")]);
                let own = *shape == mendy_document::extra::FormShape::Own;
                if own {
                    ui.horizontal(|ui| {
                        if ui.button("Browse...").clicked() {
                            crate::platform::open(crate::platform::Pick::Press);
                        }
                        let name = std::path::Path::new(path.as_str()).file_name().map(|n| n.to_string_lossy().into_owned());
                        ui.label(if part.features.is_empty() { "No part yet".to_string() } else { name.unwrap_or_else(|| part.name.clone()) });
                    });
                    ui.label("Its origin goes to the point, its Z axis into the sheet. Faces painted red break through.");
                    num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
                    crate::choice::reverse(ui, reverse, "Reverse direction");
                }
                if own {
                    return;
                }
                mm_field(ui, if *shape == mendy_document::extra::FormShape::Dimple { "Diameter" } else { "Length" }, length, 0.01);
                if *shape != mendy_document::extra::FormShape::Dimple {
                    mm_field(ui, "Width", width, 0.01);
                }
                mm_field(ui, "Height", height, 0.01);
                if *shape != mendy_document::extra::FormShape::Dimple {
                    num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
            });
        }
        Extra::LoftedBend { from, to, thickness, radius, k, gap, facets, reverse } => {
            group_opt(ui, "Profiles", |ui| {
                boxed(ui, 0, &one(*from), "A closed sketch: lines, or a circle");
                boxed(ui, 1, &one(*to), "The other end, on another plane");
            });
            let round = [*from, *to].iter().any(|s| cad.doc.sketch(*s).is_some_and(|s| profile::regions(s).first().is_some_and(|r| matches!(r.outer[..], [profile::Seg::Circle { .. }]))));
            if round {
                group_opt(ui, "Facets", |ui| {
                    num_field(ui, "Per quarter", facets, 1.0, 1.0..=32.0, "");
                });
            }
            group_opt(ui, "Sheet Metal Parameters", |ui| {
                mm_field(ui, "Thickness", thickness, 0.01);
                mm_field(ui, "Bend Radius", radius, 0.01);
                mm_field(ui, "Gap at the seam", gap, 0.0);
                crate::choice::reverse(ui, reverse, "Reverse thickness");
            });
            group_opt(ui, "Bend Allowance", |ui| {
                num_field(ui, "K-Factor", k, 0.01, 0.0..=1.0, "");
            });
        }
        Extra::Wrap { sketch, face, thickness, deboss, scribe } => {
            group_opt(ui, "Wrap Type", |ui| {
                let mut now = if *scribe { 2 } else { *deboss as u8 };
                choices(ui, &mut now, &[
                    (0, Pic::Emboss, "Emboss", ""),
                    (1, Pic::Deboss, "Deboss", ""),
                    (2, Pic::Scribe, "Scribe", "Only draws the sketch on the face, dividing it."),
                ]);
                (*deboss, *scribe) = (now == 1, now == 2);
            });
            group_opt(ui, "Wrap Parameters", |ui| {
                boxed(ui, 0, &one(*sketch), "Closed sketch; round faces: on a plane parallel to the axis");
                boxed(ui, 1, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Face to wrap on");
                if !*scribe {
                    mm_field(ui, "Thickness", thickness, 0.001);
                }
            });
        }
        Extra::FillPattern { face, sketch, features, create, shape, size, sides, through, depth, reverse, layout, spacing, loop_spacing, stagger_deg, angle_deg, margin } => {
            group_opt(ui, "Fill Boundary", |ui| {
                let items = if face.is_some() { vec!["Face<1>".to_string()] } else { one(*sketch) };
                boxed(ui, 0, &items, "A planar face or a closed sketch");
            });
            group_opt(ui, "Pattern Layout", |ui| {
                choices(ui, layout, &[(FillLayout::Perforation, Pic::FillPerforation, "Perforation", ""), (FillLayout::Circular, Pic::FillCircles, "Circular", ""), (FillLayout::Square, Pic::FillSquares, "Square", ""), (FillLayout::Polygon, Pic::FillPolygons, "Polygon", "")]);
                mm_field(ui, "Spacing", spacing, 0.1);
                if *layout == FillLayout::Perforation {
                    num_field(ui, "Stagger Angle", stagger_deg, 1.0, 10.0..=170.0, "°");
                } else {
                    mm_field(ui, "Loop Spacing", loop_spacing, 0.1);
                }
                mm_field(ui, "Margins", margin, 0.0);
                num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
            });
            group_opt(ui, "Features and Faces", |ui| {
                choices(ui, create, &[
                    (false, Pic::SeedFeature, "Selected features", ""),
                    (true, Pic::SeedCut, "Create seed cut", ""),
                ]);
                if *create {
                    choices(ui, shape, &[(SeedShape::Circle, Pic::SeedCircle, "Circle", ""), (SeedShape::Square, Pic::SeedSquare, "Square", ""), (SeedShape::Diamond, Pic::SeedDiamond, "Diamond", ""), (SeedShape::Polygon, Pic::SeedPolygon, "Polygon", "")]);
                    mm_field(ui, "Size", size, 0.01);
                    ui.checkbox(through, "Through All");
                    if !*through {
                        mm_field(ui, "Depth", depth, 0.001);
                    }
                    crate::choice::reverse(ui, reverse, "Reverse direction");
                } else {
                    boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree");
                }
                if *layout == FillLayout::Polygon || (*create && *shape == SeedShape::Polygon) {
                    num_field(ui, "Sides", sides, 0.1, 3.0..=24.0, "");
                    *sides = sides.round();
                }
            });
        }
        Extra::TaperHelix { sketch, pitch, revolutions, taper_deg, spiral, clockwise, reverse } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch holding one circle"));
            group_opt(ui, "Parameters", |ui| {
                choices(ui, spiral, &[
                    (false, Pic::HelixTaper, "Tapered helix", ""),
                    (true, Pic::HelixFlat, "Flat spiral", ""),
                ]);
                mm_field(ui, "Pitch", pitch, 0.001);
                num_field(ui, "Revolutions", revolutions, 0.1, 0.1..=200.0, "");
                if !*spiral {
                    num_field(ui, "Taper", taper_deg, 1.0, -80.0..=80.0, "°");
                }
                crate::choice::reverse(ui, reverse, "Reverse direction");
                choices(ui, clockwise, &[
                    (true, Pic::Clockwise, "Clockwise", ""),
                    (false, Pic::Counter, "Counterclockwise", ""),
                ]);
            });
        }
    }
    if let Some((slot, r)) = removed.get() {
        drop_item(e, slot, r);
        return None;
    }
    hot.get().and_then(|(slot, i)| item_sel(cad, e, slot, i))
}

// ---------------------------------------------------------------------
// Sketch helpers
// ---------------------------------------------------------------------

pub fn fully_define(cad: &mut Cad) {
    if cad.sketch.is_none() {
        return;
    }
    cad.checkpoint();
    let Some(sk) = cad.active_sketch_mut() else { return };
    let n = define::fully_define(sk);
    let done = sk.state() == DefinitionState::FullyDefined;
    if n == 0 {
        cad.undo.pop_back();
    }
    cad.set_status(format!("{n} relations and dimensions added. {}", if done { "The sketch is fully defined." } else { "Some geometry is still free." }));
}

pub fn dialogs(ctx: &egui::Context, cad: &mut Cad) {
    if cad.sketch.is_none() {
        cad.eval.curve_open = false;
        cad.eval.relations = false;
        return;
    }
    if cad.eval.curve_open {
        let mut open = true;
        let mut ok = false;
        egui::Window::new("Equation Driven Curve").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
            let (text, x0, x1) = &mut cad.eval.curve;
            let more = &mut cad.eval.curve_more;
            choices(ui, &mut more.parametric, &[
                (false, Pic::Explicit, "Explicit", ""),
                (true, Pic::Parametric, "Parametric", ""),
            ]);
            let v = if more.parametric { "t" } else { "x" };
            if more.parametric {
                ui.horizontal(|ui| {
                    ui.label("x(t) =");
                    ui.add(egui::TextEdit::singleline(&mut more.fx).desired_width(220.0).hint_text("10 * cos(t)"));
                });
            }
            ui.horizontal(|ui| {
                ui.label(if more.parametric { "y(t) =" } else { "y =" });
                ui.add(egui::TextEdit::singleline(text).desired_width(220.0).hint_text(if more.parametric { "10 * sin(t)" } else { "10 * sin(x / 5)" }));
            });
            num_field(ui, &format!("Start  {v}1"), x0, 0.5, -1e5..=1e5, "");
            num_field(ui, &format!("End  {v}2"), x1, 0.5, -1e5..=1e5, "");
            ui.checkbox(&mut more.degrees, "Angles in degrees").on_hover_text("Off: sin, cos and tan take radians, as is usual for curves.");
            ui.label(egui::RichText::new("Global variables can be used, in quotes.").weak());
            ok = ui.button("OK").clicked();
        });
        if ok {
            let (text, x0, x1) = cad.eval.curve.clone();
            let doc = cad.doc.clone();
            let more = cad.eval.curve_more.clone();
            open = !crate::sketch_mode::run_op(cad, |s| define::equation_curve_with(s, more.parametric.then_some(more.fx.as_str()), &text, x0, x1, !more.degrees, &mut |n: &str| doc.eval_var(n)).map(|_| true));
        }
        cad.eval.curve_open = open;
    }
    if cad.eval.relations {
        let mut open = true;
        let mut del = None;
        let mut unlink = None;
        // Converted entities: On Edge, deleted to break the link.
        let gone = cad.sketch.as_ref().and_then(|s| cad.lost.get(&s.feature)).cloned().unwrap_or_default();
        let edges: Vec<(usize, String, bool)> = cad
            .active_sketch()
            .map(|sk| sk.live_entities().filter(|(_, e)| e.converted.is_some() || e.plane.is_some()).map(|(i, e)| (i, format!("{}  ({} {})", if e.plane.is_some() { "On Plane" } else { "On Edge" }, entity_word(&e.kind), i + 1), e.dangling || gone.contains(&i))).collect())
            .unwrap_or_default();
        let rows: Vec<(usize, String, bool)> = cad
            .active_sketch()
            .map(|sk| {
                sk.live_constraints()
                    .map(|(i, c)| {
                        let value = c.kind.display_value().map(|v| format!("  {}", crate::scene::fmt_dim(&c.kind, v))).unwrap_or_default();
                        (i, format!("{}{value}{}", c.kind.name(), if c.driven { "  (driven)" } else { "" }), sk.report.bad_constraints.contains(&i) || crate::scene::on_lost(sk, &gone, &c.kind))
                    })
                    .collect()
            })
            .unwrap_or_default();
        egui::Window::new("Display/Delete Relations").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).default_width(280.0).show(ctx, |ui| {
            egui::ComboBox::from_id_salt("rel_filter").selected_text(if cad.eval.only_bad { "Over defining" } else { "All in this sketch" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut cad.eval.only_bad, false, "All in this sketch");
                ui.selectable_value(&mut cad.eval.only_bad, true, "Over defining");
            });
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, text, bad) in &rows {
                    if cad.eval.only_bad && !bad {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("x").clicked() {
                            del = Some(*i);
                        }
                        let t = egui::RichText::new(text.as_str());
                        let t = if *bad { t.color(egui::Color32::from_rgb(190, 0, 0)) } else { t };
                        if ui.selectable_label(cad.is_selected(Sel::SkConstraint(*i)), t).clicked() {
                            cad.selection = vec![Sel::SkConstraint(*i)];
                        }
                    });
                }
                for (e, text, bad) in &edges {
                    if cad.eval.only_bad && !bad {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("x").on_hover_text("Delete: no longer linked to the model; it stays where it is").clicked() {
                            unlink = Some(*e);
                        }
                        let t = egui::RichText::new(text.as_str());
                        let t = if *bad { t.color(egui::Color32::from_rgb(190, 0, 0)) } else { t };
                        if ui.selectable_label(cad.is_selected(Sel::SkEntity(*e)), t).clicked() {
                            cad.selection = vec![Sel::SkEntity(*e)];
                        }
                    });
                }
            });
        });
        cad.eval.relations = open;
        if let Some(e) = unlink {
            cad.checkpoint();
            cad.selection.clear();
            if let Some(sk) = cad.active_sketch_mut() {
                mendy_document::sketch_ops::unlink(sk, e);
                sk.solve();
            }
        }
        if let Some(i) = del {
            cad.checkpoint();
            cad.selection.clear();
            if let Some(sk) = cad.active_sketch_mut() {
                sk.delete_constraint(i);
                sk.solve();
            }
        }
    }
}

/// The kind of a sketch entity, as a word.
fn entity_word(k: &mendy_document::sketch::EntityKind) -> &'static str {
    use mendy_document::sketch::EntityKind as K;
    match k {
        K::Point { .. } => "Point",
        K::Line { .. } => "Line",
        K::Circle { .. } => "Circle",
        K::Arc { .. } => "Arc",
        K::Ellipse { .. } => "Ellipse",
        K::Spline { .. } => "Spline",
    }
}

/// The curve points that were asked for are here.
/// The part a forming tool presses.
pub fn press_opened(cad: &mut Cad, file: crate::platform::Opened) {
    let read = file.text.and_then(|t| Document::from_json(&t).map_err(|e| format!("This is not a part: {e}")));
    let mut doc = match read {
        Ok(d) => d,
        Err(e) => return cad.set_status(format!("Open failed: {e}")),
    };
    doc.counters.clear();
    if let Some(pm) = &mut cad.pm {
        if let FeatureKind::Extra(Extra::Form { part, path, .. }) = &mut pm.draft {
            *path = file.path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            *part = std::sync::Arc::new(doc);
            pm.preview_dirty = true;
        }
    }
}

/// Insert Part: the part that was picked.
pub fn insert_opened(cad: &mut Cad, file: crate::platform::Opened) {
    let read = file.text.and_then(|t| Document::from_json(&t).map_err(|e| format!("This is not a part: {e}")));
    let mut doc = match read {
        Ok(d) => d,
        Err(e) => return cad.set_status(format!("Open failed: {e}")),
    };
    if cad.path.as_ref().zip(file.path.as_ref()).is_some_and(|(a, b)| a == b) {
        return cad.set_status("A part cannot be inserted into itself.");
    }
    if let Some(dir) = file.path.as_deref().and_then(std::path::Path::parent) {
        crate::bodies::refresh(&mut doc, Some(dir), 1);
    }
    doc.counters.clear();
    if let Some(pm) = &mut cad.pm {
        if let FeatureKind::Extra(Extra::InsertPart { part, path, .. }) = &mut pm.draft {
            *path = file.path.map(|p| p.to_string_lossy().into_owned());
            *part = std::sync::Arc::new(doc);
            pm.preview_dirty = true;
        }
    }
}

pub fn points_opened(cad: &mut Cad, file: crate::platform::Opened) {
    let text = match file.text {
        Ok(t) => t,
        Err(e) => return cad.set_status(format!("Open failed: {e}")),
    };
    let read: Vec<DVec3> = text
        .lines()
        .filter_map(|l| {
            let n: Vec<f64> = l.split([',', ';', ' ', '\t']).filter_map(|w| w.trim().trim_end_matches("mm").parse().ok()).collect();
            (n.len() >= 3).then(|| DVec3::new(n[0], n[1], n[2]))
        })
        .collect();
    if let Some(FeatureKind::Extra(Extra::TablePattern { points, .. })) = cad.pm.as_mut().map(|p| &mut p.draft) {
        let xy: Vec<[f64; 2]> = text
            .lines()
            .filter_map(|l| {
                let n: Vec<f64> = l.split([',', ';', ' ', '\t']).filter_map(|w| w.trim().trim_end_matches("mm").parse().ok()).collect();
                (n.len() >= 2).then(|| [n[0], n[1]])
            })
            .collect();
        if !xy.is_empty() {
            *points = xy;
            cad.pm.as_mut().unwrap().preview_dirty = true;
        }
        return;
    }
    if read.len() < 2 {
        return;
    }
    if let Some(pm) = &mut cad.pm {
        if let FeatureKind::Extra(Extra::Curve { points, .. }) = &mut pm.draft {
            *points = read;
            pm.preview_dirty = true;
        }
    }
}

/// A place, as three numbers.
fn xyz(ui: &mut egui::Ui, p: &mut DVec3) {
    ui.horizontal(|ui| {
        ui.label("X");
        ui.add(egui::DragValue::new(&mut p.x).update_while_editing(false).speed(0.5).max_decimals(3));
        ui.label("Y");
        ui.add(egui::DragValue::new(&mut p.y).update_while_editing(false).speed(0.5).max_decimals(3));
        ui.label("Z");
        ui.add(egui::DragValue::new(&mut p.z).update_while_editing(false).speed(0.5).max_decimals(3));
    });
}
