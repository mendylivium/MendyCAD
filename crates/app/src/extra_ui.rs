//! PropertyManager and picking of the extra features, and the small sketch
//! dialogs (equation curve, relations).

use bevy_egui::egui;
use mendy_document::extra::{FlexHold, FlexKind, Pick, SurfOp, CombineOp, FlangePlace, Extra, FillLayout, SeedShape, GeoRef, PointRef, FaceMove};
use mendy_document::sketch::DefinitionState;
use mendy_document::*;

use crate::commands::{NO_SKETCH, sel_to_plane};
use crate::state::*;
use crate::ui::{Removed, group_opt, mm_field, num_field, sel_list};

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

/// The 3D Sketch's space plane (0 XY, 1 YZ, 2 ZX), through the last point,
/// that clicks in empty space land on.
pub static SPACE_PLANE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// The next point of the 3D Sketch begins a new chain.
pub static NEW_CHAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A click while a 3D Sketch is open: a point there, on what is under the
/// cursor, or on the space plane through the last point. True if used.
pub fn sketch3d_click(cad: &mut Cad, vi: &crate::view::ViewInfo, cur: bevy::math::Vec2, hit: Option<Sel>) -> bool {
    use std::sync::atomic::Ordering;
    let Some(PmState { draft: FeatureKind::Extra(Extra::Sketch3d { pts, breaks, .. }), .. }) = cad.pm.as_ref() else { return false };
    // A click on the last point again ends the chain (SolidWorks: double-click).
    let chain_start = breaks.iter().copied().filter(|b| *b <= pts.len()).max().unwrap_or(0);
    if let Some(last) = pts.last().filter(|_| pts.len() > chain_start && !NEW_CHAIN.load(Ordering::Relaxed)) {
        if vi.to_screen_d(*last).distance(cur) < 7.0 {
            NEW_CHAIN.store(true, Ordering::Relaxed);
            cad.set_status("Chain ended. Click to start another, or OK.");
            return true;
        }
    }
    let Some(t) = sketch3d_target(cad, vi, cur, hit) else {
        cad.set_status("The view looks along the space plane: press Tab to change it (XY, YZ, ZX).");
        return true;
    };
    let Some(pm) = cad.pm.as_mut() else { return false };
    if let FeatureKind::Extra(Extra::Sketch3d { pts, breaks, closed, .. }) = &mut pm.draft {
        let fresh = NEW_CHAIN.swap(false, Ordering::Relaxed);
        if fresh && !pts.is_empty() {
            breaks.push(pts.len());
        }
        // Back to where the chain started: it is closed.
        let start = breaks.iter().copied().filter(|b| *b <= pts.len()).max().unwrap_or(0);
        if !fresh && pts.len() > start + 2 && t.at.distance(pts[start]) < 1e-9 && breaks.is_empty() {
            *closed = true;
            NEW_CHAIN.store(true, Ordering::Relaxed);
        } else {
            pts.push(t.at);
        }
        pm.preview_dirty = true;
    }
    true
}

/// Where a click of the 3D sketch would put the next point, and how it got
/// there: along an axis from the last point, onto one of the sketch's own
/// points, onto the model, or on the space plane through the last point.
pub struct Target3d {
    pub at: DVec3,
    /// 0, 1, 2: it runs along X, Y or Z from the last point.
    pub along: Option<usize>,
    pub onto_point: bool,
}

pub fn sketch3d_target(cad: &Cad, vi: &crate::view::ViewInfo, cur: bevy::math::Vec2, hit: Option<Sel>) -> Option<Target3d> {
    use std::sync::atomic::Ordering;
    let Some(PmState { draft: FeatureKind::Extra(Extra::Sketch3d { pts, .. }), .. }) = cad.pm.as_ref() else { return None };
    let fresh = NEW_CHAIN.load(Ordering::Relaxed) || pts.is_empty();
    let last = pts.last().copied().unwrap_or(DVec3::ZERO);
    // Its own points first.
    if let Some(p) = pts.iter().copied().filter(|p| vi.to_screen_d(*p).distance(cur) < 9.0).min_by(|a, b| vi.to_screen_d(*a).distance(cur).total_cmp(&vi.to_screen_d(*b).distance(cur))) {
        return Some(Target3d { at: p, along: None, onto_point: true });
    }
    let (o, d) = vi.ray(cur);
    let (o, d) = (o.as_dvec3(), d.as_dvec3());
    let model = match hit {
        Some(Sel::Origin) => Some(DVec3::ZERO),
        Some(Sel::Feature(id)) => cad.out.points.get(&id).copied().or_else(|| cad.out.triads.get(&id).map(|f| f.origin)),
        Some(Sel::Edge(e)) => cad.out.edges.get(e).and_then(|e| crate::view::edge_spots(e).into_iter().map(|(_, p)| (p, vi.to_screen_d(p).distance(cur))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)),
        Some(Sel::Face(_)) => crate::view::pick_face(cad, vi, cur).map(|(_, t)| o + d * t as f64),
        _ => None,
    };
    if let Some(at) = model {
        return Some(Target3d { at, along: None, onto_point: true });
    }
    let n = match SPACE_PLANE.load(Ordering::Relaxed) {
        1 => DVec3::X,
        2 => DVec3::Y,
        _ => DVec3::Z,
    };
    let den = d.dot(n);
    if den.abs() < 1e-9 {
        return None;
    }
    let at = o + d * ((last - o).dot(n) / den);
    let at = (at * 100.0).round() / 100.0;
    if fresh {
        return Some(Target3d { at, along: None, onto_point: false });
    }
    // Along an axis when the line is nearly so (as SolidWorks infers it).
    let delta = at - last;
    let len = delta.length();
    if len > 1e-9 {
        for (k, axis) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().enumerate() {
            let along = delta.dot(axis);
            if (delta - axis * along).length() < 0.1 * len {
                return Some(Target3d { at: last + axis * ((along * 100.0).round() / 100.0), along: Some(k), onto_point: false });
            }
        }
    }
    Some(Target3d { at, along: None, onto_point: false })
}

/// The 3D sketch as it is drawn: its points, the line to the mouse, the
/// space handle at the last point, and what the line snaps to.
pub fn sketch3d_overlay(painter: &egui::Painter, cad: &Cad, vi: &crate::view::ViewInfo) {
    use std::sync::atomic::Ordering;
    let Some(PmState { draft: FeatureKind::Extra(Extra::Sketch3d { pts, breaks, closed, .. }), .. }) = cad.pm.as_ref() else { return };
    let to = |p: DVec3| {
        let q = vi.to_screen_d(p);
        egui::pos2(q.x, q.y)
    };
    let ink = egui::Color32::from_rgb(30, 70, 160);
    // The lines themselves (the preview shows them rounded and swept).
    for (i, w) in pts.windows(2).enumerate() {
        if !breaks.contains(&(i + 1)) {
            painter.line_segment([to(w[0]), to(w[1])], egui::Stroke::new(1.6, ink));
        }
    }
    if *closed && pts.len() > 2 {
        painter.line_segment([to(pts[pts.len() - 1]), to(pts[0])], egui::Stroke::new(1.6, ink));
    }
    for p in pts {
        painter.circle_filled(to(*p), 3.2, ink);
    }
    let fresh = NEW_CHAIN.load(Ordering::Relaxed) || pts.is_empty();
    let last = pts.last().copied().unwrap_or(DVec3::ZERO);
    // The space handle: the plane new points land on, at the last point.
    let plane = SPACE_PLANE.load(Ordering::Relaxed);
    let (u, v, name) = match plane {
        1 => (DVec3::Y, DVec3::Z, "YZ"),
        2 => (DVec3::Z, DVec3::X, "ZX"),
        _ => (DVec3::X, DVec3::Y, "XY"),
    };
    let size = vi.scale as f64 * 34.0;
    let corners = [last, last + u * size, last + (u + v) * size, last + v * size].map(to);
    painter.add(egui::Shape::convex_polygon(corners.to_vec(), egui::Color32::from_rgba_unmultiplied(70, 130, 220, 40), egui::Stroke::new(1.0, egui::Color32::from_rgb(70, 130, 220))));
    let axis_color = |k: usize| [egui::Color32::from_rgb(220, 40, 40), egui::Color32::from_rgb(30, 160, 60), egui::Color32::from_rgb(40, 80, 230)][k];
    for (k, a) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().enumerate() {
        painter.line_segment([to(last), to(last + a * size * 1.3)], egui::Stroke::new(1.4, axis_color(k)));
    }
    painter.text(to(last + (u + v) * size) + egui::vec2(4.0, -4.0), egui::Align2::LEFT_BOTTOM, format!("{name}  (Tab)"), egui::FontId::proportional(11.0), egui::Color32::from_rgb(40, 70, 130));
    // The line to the mouse.
    let Some(cur) = vi.cursor.filter(|_| vi.over_viewport) else { return };
    let Some(t) = sketch3d_target(cad, vi, cur, cad.hover) else { return };
    let end = to(t.at);
    if t.onto_point {
        painter.circle_stroke(end, 6.0, egui::Stroke::new(1.6, egui::Color32::from_rgb(230, 130, 0)));
    }
    if fresh {
        painter.circle_filled(end, 3.0, egui::Color32::from_rgb(230, 130, 0));
        return;
    }
    let color = t.along.map_or(egui::Color32::from_rgb(230, 130, 0), axis_color);
    painter.line_segment([to(last), end], egui::Stroke::new(2.0, color));
    painter.circle_filled(end, 3.0, color);
    let dlt = t.at - last;
    let label = match t.along {
        Some(k) => format!("Along {}   {}", ["X", "Y", "Z"][k], crate::units::len(dlt.length())),
        None => format!("{}   dX {:.2}  dY {:.2}  dZ {:.2}", crate::units::len(dlt.length()), dlt.x, dlt.y, dlt.z),
    };
    painter.text(end + egui::vec2(12.0, 10.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(12.0), color);
}

/// A pick as a point: the origin, a reference point, a vertex or the middle
/// of an edge, or (`faces`) the middle of a face.
pub fn point_of(cad: &Cad, s: &Sel, faces: bool) -> Option<PointRef> {
    match s {
        Sel::Origin => Some(PointRef::Origin),
        Sel::Feature(id) if cad.out.points.contains_key(id) || cad.out.triads.contains_key(id) => Some(PointRef::Feature(*id)),
        Sel::Edge(e) => cad.out.edges.get(*e).map(|e| PointRef::Edge(e.edge_ref(), cad.pick_vertex.unwrap_or(mendy_document::sketch::EdgeSpot::Mid))),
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
    }
}

/// Can the open command use one line of a sketch?
pub fn wants_line(cad: &Cad) -> bool {
    cad.pm.as_ref().is_some_and(|p| match p.focus {
        PmFocus::Axis | PmFocus::Axis2 => true,
        PmFocus::Plane => matches!(p.draft, FeatureKind::RefPlane { .. }),
        PmFocus::Extra(_) => matches!(p.draft, FeatureKind::Extra(Extra::Axis { .. } | Extra::PlaneAngle { .. } | Extra::PlaneNormal { .. } | Extra::CoordSys { .. })),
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
        FeatureKind::Extra(Extra::SurfaceExtrude { sketch, .. } | Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. }) => *sketch == NO_SKETCH,
        FeatureKind::Extra(Extra::Surf(s)) => match s.op.slots().get(slot as usize).map(|x| x.0) {
            Some(Pick::Plane) => true,
            // A plane to draw the first sketch on.
            Some(Pick::Sketch) => slot == 0 && s.op == SurfOp::Revolve && s.sketches.is_empty(),
            _ => false,
        },
        _ => false,
    }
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
    let point = point_of(cad, &s, matches!(cad.pm.as_ref().map(|p| &p.draft), Some(FeatureKind::Extra(Extra::RefPoint { .. }))));
    // Without a sketch, a plane starts one.
    if let Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::Surf(x)), cmd, .. }) = &cad.pm {
        if let (SurfOp::Revolve, true, Some(p), cmd) = (x.op, x.sketches.is_empty(), plane, *cmd) {
            cad.pm = None;
            crate::commands::start_sketch(cad, p, AfterSketch::Command(cmd));
            return true;
        }
    }
    if let Some(crate::state::PmState { draft: FeatureKind::Extra(Extra::SurfaceExtrude { sketch: NO_SKETCH, .. } | Extra::SheetBase { sketch: NO_SKETCH, .. } | Extra::SketchedBend { sketch: NO_SKETCH, .. } | Extra::Jog { sketch: NO_SKETCH, .. } | Extra::Form { sketch: NO_SKETCH, .. }), cmd, .. }) = &cad.pm {
        if let (Some(p), cmd) = (plane, *cmd) {
            cad.pm = None;
            crate::commands::start_sketch(cad, p, AfterSketch::Command(cmd));
            return true;
        }
    }
    let Some(pm) = cad.pm.as_mut() else { return false };
    let FeatureKind::Extra(e) = &mut pm.draft else { return false };
    let mut next = slot;
    let near = |m: &BodyMark, n: &BodyMark| m.center.distance(n.center) < 1e-6;
    let deleting = matches!(e, Extra::DeleteBody { .. });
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
        Extra::Stock { .. } | Extra::Imported { .. } => false,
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
        Extra::SketchPattern { features, sketch: to } | Extra::CurvePattern { features, sketch: to, .. } => match (solid, sketch) {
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
                    true
                }),
                Some(Pick::Faces) => face.as_ref().is_some_and(|i| {
                    let r = i.face_ref();
                    if x.op == SurfOp::ReplaceFace {
                        x.faces = vec![r];
                        next = 1;
                    } else {
                        flip(&mut x.faces, r, |y| same_face(y, &r));
                    }
                    true
                }),
                Some(Pick::Surfaces) => body.filter(|m| m.surface).is_some_and(|m| {
                    flip(&mut x.bodies, m, |t| near(t, &m));
                    true
                }),
                Some(Pick::Tools) => body.filter(|m| m.surface || x.op == SurfOp::Trim).is_some_and(|m| {
                    if x.op == SurfOp::Trim {
                        flip(&mut x.tools, m, |t| near(t, &m));
                    } else {
                        x.tools = vec![m];
                    }
                    true
                }),
                Some(Pick::Plane) => plane.is_some_and(|p| {
                    x.plane = Some(p);
                    true
                }),
                None => false,
            }
        }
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
        Extra::EdgeFlange { edges, .. } => match edge {
            Some(r) => {
                flip(edges, r, |x| x.mid.distance(r.mid) < 1e-6 && x.a.distance(x.b) - r.a.distance(r.b) < 1e-6);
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
        Extra::TrimExtend { bodies, boundary } => match (slot, body.filter(|m| !m.surface), plane) {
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
        Extra::Gusset { faces, .. } => match face.as_ref().filter(|i| i.planar) {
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
        Extra::SplitLine { sketch: to, faces } | Extra::ProjectedCurve { sketch: to, faces } => match (sketch, face.as_ref()) {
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
        Extra::PlaneThrough { refs, .. } => {
            // A vertex clicked is a point; the rest of an edge is the edge.
            let picked = match (s, point, plane) {
                (Sel::Edge(_), Some(p @ PointRef::Edge(_, spot)), _) if spot != mendy_document::sketch::EdgeSpot::Mid => Some(GeoRef::Point(p)),
                (Sel::Edge(_), _, _) => edge.map(GeoRef::Edge),
                (_, Some(p), _) => Some(GeoRef::Point(p)),
                (_, None, Some(p)) => Some(GeoRef::Plane(p)),
                _ => None,
            };
            match picked {
                Some(g) => {
                    flip(refs, g, |x| *x == g);
                    true
                }
                None => false,
            }
        }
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
        Extra::Stock { .. } | Extra::Imported { .. } => {}
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } => r.from(bodies),
        Extra::Rib { sketch, .. } | Extra::TaperHelix { sketch, .. } | Extra::SurfaceExtrude { sketch, .. } => *sketch = NO_SKETCH,
        Extra::Thread { edge, .. } => *edge = None,
        Extra::SketchPattern { features, sketch } | Extra::CurvePattern { features, sketch, .. } => {
            if slot == 0 {
                *sketch = NO_SKETCH;
            } else {
                r.from(features);
            }
        }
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
        Extra::SplitLine { sketch, faces } | Extra::ProjectedCurve { sketch, faces } => {
            if slot == 0 {
                *sketch = NO_SKETCH;
            } else {
                r.from(faces);
            }
        }
        Extra::RefPoint { at, .. } => *at = None,
        Extra::Member { sketches, .. } => r.from(sketches),
        Extra::TrimExtend { bodies, boundary } => {
            if slot == 0 {
                r.from(bodies);
            } else {
                *boundary = None;
            }
        }
        Extra::Gusset { faces, .. } => faces[if slot == 0 { 0 } else { 1 }] = None,
        Extra::EndCap { face, .. } | Extra::MountingBoss { face, .. } | Extra::SnapHook { face, .. } | Extra::Vent { face, .. } | Extra::LipGroove { face, .. } => *face = None,
        Extra::PlaneThrough { refs, .. } => r.from(refs),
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
            None => {}
        },
        Extra::Flex { bodies, axis, .. } => {
            if slot == 0 {
                r.from(bodies);
            } else {
                *axis = None;
            }
        }
        Extra::Thicken { bodies, .. } => r.from(bodies),
        Extra::EdgeFlange { edges, .. } => r.from(edges),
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
        Extra::Combine { target, tools, .. } => body(if slot == 0 { target.as_ref() } else { tools.get(i) }),
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } | Extra::Thicken { bodies, .. } => body(bodies.get(i)),
        Extra::Surf(x) => match x.op.slots().get(slot as usize)?.0 {
            Pick::Edges => x.edges.get(i).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
            Pick::Faces => face(x.faces.get(i)),
            Pick::Surfaces => body(x.bodies.get(i)),
            Pick::Tools => body(x.tools.get(i)),
            _ => None,
        },
        Extra::Flex { bodies, .. } if slot == 0 => body(bodies.get(i)),
        Extra::EdgeFlange { edges, .. } => edges.get(i).and_then(|r| crate::scene::find_edge(cad, r)).map(Sel::Edge),
        Extra::Thread { edge: Some(r), .. } => crate::scene::find_edge(cad, r).map(Sel::Edge),
        Extra::DeleteFace { faces, .. } => face(faces.get(i)),
        Extra::MoveFace { faces, .. } if slot == 0 => face(faces.get(i)),
        Extra::Draft { faces, .. } | Extra::SplitLine { faces, .. } | Extra::ProjectedCurve { faces, .. } if slot == 1 => face(faces.get(i)),
        Extra::TrimExtend { bodies, .. } if slot == 0 => body(bodies.get(i)),
        Extra::Gusset { faces, .. } => face(faces[if slot == 0 { 0 } else { 1 }].as_ref()),
        Extra::EndCap { face: f, .. } | Extra::MountingBoss { face: f, .. } | Extra::SnapHook { face: f, .. } | Extra::Vent { face: f, .. } | Extra::LipGroove { face: f, .. } => face(f.as_ref()),
        Extra::Indent { target, .. } if slot == 0 => body(target.as_ref()),
        Extra::Indent { faces, .. } => face(faces.get(i)),
        Extra::Wrap { face: f, .. } if slot == 1 => face(f.as_ref()),
        Extra::FillPattern { face: f, .. } if slot == 0 => face(f.as_ref()),
        _ => None,
    }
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
    let axis = |a: &Option<AxisRef>| match a {
        Some(AxisRef::Std(s)) => vec![format!("{s:?} axis")],
        Some(AxisRef::Edge(_)) => vec!["Edge<1>".to_string()],
        Some(AxisRef::Face(_)) => vec!["Face<1>".to_string()],
        Some(AxisRef::Feature(id)) => vec![cad.feature_name(*id)],
        Some(AxisRef::Sketch(id, e)) => vec![format!("Line{}@{}", e + 1, cad.feature_name(*id))],
        None => vec![],
    };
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
                ui.radio_value(op, CombineOp::Add, "Add");
                ui.radio_value(op, CombineOp::Subtract, "Subtract");
                ui.radio_value(op, CombineOp::Common, "Common");
            });
            group_opt(ui, "Main Body", |ui| boxed(ui, 0, &target.iter().map(body).collect::<Vec<_>>(), "Click the body to keep"));
            group_opt(ui, "Bodies to Combine", |ui| boxed(ui, 1, &tools.iter().map(body).collect::<Vec<_>>(), "Click the other bodies"));
        }
        Extra::Stock { .. } | Extra::Imported { .. } => {}
        Extra::DeleteBody { bodies, keep } => {
            group_opt(ui, "Type", |ui| {
                ui.radio_value(keep, false, "Delete bodies");
                ui.radio_value(keep, true, "Keep bodies");
            });
            group_opt(ui, "Bodies", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies"));
        }
        Extra::Scale { bodies, factor, about_center } => {
            group_opt(ui, "Bodies to Scale", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies (none = all of them)"));
            group_opt(ui, "Scale Parameters", |ui| {
                num_field(ui, "Factor", factor, 0.01, 0.001..=1000.0, "");
                ui.radio_value(about_center, true, "About the centroid");
                ui.radio_value(about_center, false, "About the origin");
            });
        }
        Extra::Rib { sketch, thickness, flip } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "An open sketch whose ends meet the model"));
            group_opt(ui, "Parameters", |ui| {
                mm_field(ui, "Thickness", thickness, 0.001);
                ui.checkbox(flip, "Flip material side");
            });
        }
        Extra::Thread { edge, pitch, length, reverse, left_hand } => {
            group_opt(ui, "Thread Location", |ui| boxed(ui, 0, &edge.iter().map(|_| "Edge<1>".to_string()).collect::<Vec<_>>(), "Click the circular edge at the end of a shaft or a hole"));
            group_opt(ui, "Specification", |ui| {
                egui::ComboBox::from_id_salt("thread_size").selected_text("Metric coarse pitch...").show_ui(ui, |ui| {
                    for (n, p) in [("M3", 0.5), ("M4", 0.7), ("M5", 0.8), ("M6", 1.0), ("M8", 1.25), ("M10", 1.5), ("M12", 1.75), ("M16", 2.0), ("M20", 2.5), ("M24", 3.0)] {
                        if ui.selectable_label(*pitch == p, format!("{n} x {p}")).clicked() {
                            *pitch = p;
                        }
                    }
                });
                mm_field(ui, "Pitch", pitch, 0.05);
                mm_field(ui, "Length", length, 0.05);
                ui.radio_value(left_hand, false, "Right-hand thread");
                ui.radio_value(left_hand, true, "Left-hand thread");
                ui.checkbox(reverse, "Reverse direction");
            });
        }
        Extra::SketchPattern { features, sketch } => {
            group_opt(ui, "Reference Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch with points"));
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
        }
        Extra::CurvePattern { features, sketch, count } => {
            group_opt(ui, "Direction", |ui| {
                boxed(ui, 0, &one(*sketch), "A sketch with lines, arcs or splines");
                num_field(ui, "Instances", count, 0.1, 1.0..=500.0, "");
                *count = count.round();
            });
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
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
                ui.radio_value(at_end, false, "At the start");
                ui.radio_value(at_end, true, "At the end");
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
                ui.radio_value(lip, true, "Lip");
                ui.radio_value(lip, false, "Groove");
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
        Extra::Sketch3d { pts, breaks, closed, radius } => {
            use std::sync::atomic::Ordering;
            group_opt(ui, "Space Plane", |ui| {
                ui.label(egui::RichText::new("Click to place points: a line follows the mouse, red, green or blue when it runs along X, Y or Z. Click the last point again to end the chain, or the first one to close it. Tab changes the plane points land on in empty space; on the model they go on the vertex, edge or face clicked.").weak());
                let mut p = SPACE_PLANE.load(Ordering::Relaxed);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut p, 0, "XY");
                    ui.radio_value(&mut p, 1, "YZ");
                    ui.radio_value(&mut p, 2, "ZX");
                });
                SPACE_PLANE.store(p, Ordering::Relaxed);
            });
            group_opt(ui, "Points (X, Y, Z)", |ui| {
                let mut del = None;
                let mut cut = None;
                for (i, p) in pts.iter_mut().enumerate() {
                    if breaks.contains(&i) {
                        ui.label(egui::RichText::new("New chain").weak());
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut p.x).update_while_editing(false).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.y).update_while_editing(false).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.z).update_while_editing(false).speed(0.5).max_decimals(3));
                        if ui.small_button("x").on_hover_text("Delete the point").clicked() {
                            del = Some(i);
                        }
                        if i > 0 && !breaks.contains(&i) && ui.small_button("|").on_hover_text("A new chain starts here").clicked() {
                            cut = Some(i);
                        }
                    });
                }
                if let Some(i) = del {
                    pts.remove(i);
                    breaks.retain(|b| *b != i);
                    breaks.iter_mut().filter(|b| **b > i).for_each(|b| *b -= 1);
                }
                if let Some(i) = cut {
                    breaks.push(i);
                }
                ui.horizontal(|ui| {
                    if ui.button("Add Point").clicked() {
                        let p = pts.last().copied().unwrap_or(DVec3::ZERO) + DVec3::X * 10.0;
                        pts.push(p);
                    }
                    let waiting = NEW_CHAIN.load(Ordering::Relaxed);
                    if ui.add_enabled(!pts.is_empty() && !waiting, egui::Button::new("End Chain")).on_hover_text("The next point begins a new chain of lines").clicked() {
                        NEW_CHAIN.store(true, Ordering::Relaxed);
                    }
                    if waiting {
                        ui.label(egui::RichText::new("next click starts a chain").weak());
                    }
                });
                ui.checkbox(closed, "Closed");
                mm_field(ui, "Bend Radius", radius, 0.0);
            });
        }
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
        Extra::SurfaceExtrude { sketch, depth, mid_plane, reverse, second, depth2 } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch, or a plane to draw one on"));
            group_opt(ui, "Direction 1", |ui| {
                egui::ComboBox::from_id_salt("surf_end").selected_text(if *mid_plane { "Mid Plane" } else { "Blind" }).show_ui(ui, |ui| {
                    ui.selectable_value(mid_plane, false, "Blind");
                    ui.selectable_value(mid_plane, true, "Mid Plane");
                });
                mm_field(ui, "Depth", depth, 0.001);
                ui.checkbox(reverse, "Reverse direction");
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
        Extra::Member { sketches, profile, corner, angle_deg, mirror } => {
            use mendy_document::weld::Shape;
            group_opt(ui, "Selections", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Standard");
                    egui::ComboBox::from_id_salt("weld_standard").selected_text("ISO").width(150.0).show_ui(ui, |ui| {
                        let _ = ui.selectable_label(true, "ISO");
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Type");
                    egui::ComboBox::from_id_salt("weld_type").selected_text(profile.shape.label()).width(160.0).show_ui(ui, |ui| {
                        for s in Shape::ALL {
                            if ui.selectable_label(profile.shape == s, s.label()).clicked() && profile.shape != s {
                                let mid = s.sizes().len() / 2;
                                *profile = mendy_document::weld::Profile::new(s, s.sizes()[mid]);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Size");
                    egui::ComboBox::from_id_salt("weld_size").selected_text(profile.size.clone()).width(160.0).height(360.0).show_ui(ui, |ui| {
                        for z in profile.shape.sizes() {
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
                ui.radio_value(corner, mendy_document::extra::Corner::Miter, "End Miter");
                ui.radio_value(corner, mendy_document::extra::Corner::Butt, "End Butt");
                ui.radio_value(corner, mendy_document::extra::Corner::None, "None (meet at the lines)");
            });
            group_opt(ui, "Profile", |ui| {
                num_field(ui, "Rotation Angle", angle_deg, 5.0, -360.0..=360.0, "°");
                ui.checkbox(mirror, "Mirror Profile");
            });
        }
        Extra::TrimExtend { bodies, boundary } => {
            group_opt(ui, "Bodies to Be Trimmed", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click the members to trim or extend"));
            group_opt(ui, "Trimming Boundary", |ui| boxed(ui, 1, &plane(boundary), "A plane or flat face: they are cut back to it, or run on to it"));
        }
        Extra::Gusset { faces, d1, d2, thickness } => {
            group_opt(ui, "Supporting Faces", |ui| {
                boxed(ui, 0, &faces[0].iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "A flat face");
                boxed(ui, 1, &faces[1].iter().map(|_| "Face<2>".to_string()).collect::<Vec<_>>(), "The flat face it meets");
            });
            group_opt(ui, "Profile", |ui| {
                mm_field(ui, "D1", d1, 0.01);
                mm_field(ui, "D2", d2, 0.01);
                mm_field(ui, "Gusset Thickness", thickness, 0.01);
            });
        }
        Extra::EndCap { face, thickness, inset, inward } => {
            group_opt(ui, "Parameters", |ui| {
                boxed(ui, 0, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "The end face of a tube");
                ui.radio_value(inward, false, "Outward");
                ui.radio_value(inward, true, "Inward");
                mm_field(ui, "Thickness", thickness, 0.01);
            });
            group_opt(ui, "Offset", |ui| {
                mm_field(ui, "Offset Value", inset, 0.0);
            });
        }
        Extra::Draft { neutral, faces, angle_deg, reverse } => {
            group_opt(ui, "Type of Draft: Neutral Plane", |ui| {
                num_field(ui, "Draft Angle", angle_deg, 0.5, 0.01..=89.0, "°");
            });
            group_opt(ui, "Neutral Plane", |ui| {
                boxed(ui, 0, &plane(neutral), "A plane or flat face: the faces turn about where they meet it");
                ui.checkbox(reverse, "Reverse Direction");
            });
            group_opt(ui, "Faces to Draft", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 1, &items, "Click the faces to draft");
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
        Extra::ProjectedCurve { sketch, faces } => {
            group_opt(ui, "Projection Type: Sketch on faces", |ui| {
                boxed(ui, 0, &one(*sketch), "The sketch to project");
            });
            group_opt(ui, "Faces to Project On", |ui| {
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 1, &items, "Click the faces");
            });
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
        Extra::PlaneThrough { refs, offset, flip } => {
            group_opt(ui, "References", |ui| {
                let items: Vec<String> = refs
                    .iter()
                    .map(|r| match r {
                        GeoRef::Point(p) => point_name(cad, p),
                        GeoRef::Edge(_) => "Edge<1>".into(),
                        GeoRef::Plane(p) => plane(&Some(*p)).join(""),
                    })
                    .collect();
                boxed(ui, 0, &items, "Three points; an edge and a point; two edges; a point and a plane; or an edge and a plane");
                if let Err(e) = mendy_document::extra::plane_through_ready(refs) {
                    ui.label(egui::RichText::new(e).weak());
                }
                if ui.small_button("Clear Selections").clicked() {
                    refs.clear();
                }
            });
            group_opt(ui, "Options", |ui| {
                mm_field(ui, "Offset", offset, -1e6);
                ui.checkbox(flip, "Flip");
            });
        }
        Extra::CoordSys { origin, x, z, flip_x, flip_z } => {
            group_opt(ui, "Origin", |ui| boxed(ui, 0, &origin.iter().map(|p| point_name(cad, p)).collect::<Vec<_>>(), "A vertex, an edge's middle, a point, or the origin"));
            group_opt(ui, "X Axis", |ui| {
                boxed(ui, 1, &axis(x), "An edge, axis or face (left empty: along X)");
                ui.checkbox(flip_x, "Reverse X Axis Direction");
            });
            group_opt(ui, "Z Axis", |ui| {
                boxed(ui, 2, &axis(z), "An edge, axis or face (left empty: along Z)");
                ui.checkbox(flip_z, "Reverse Z Axis Direction");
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
                ui.radio_value(patch, false, "Delete");
                ui.radio_value(patch, true, "Delete and Patch");
            });
        }
        Extra::MoveFace { faces, how, distance, reverse, delta, axis: a, angle_deg } => {
            group_opt(ui, "Move Face", |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(how, FaceMove::Offset, "Offset");
                    ui.radio_value(how, FaceMove::Translate, "Translate");
                    ui.radio_value(how, FaceMove::Rotate, "Rotate");
                });
                let items: Vec<String> = (1..=faces.len()).map(|i| format!("Face<{i}>")).collect();
                boxed(ui, 0, &items, "Click the faces to move");
                if ui.small_button("Clear Selections").clicked() {
                    faces.clear();
                }
            });
            match how {
                FaceMove::Offset => group_opt(ui, "Parameters", |ui| {
                    mm_field(ui, "Distance", distance, 0.001);
                    ui.checkbox(reverse, "Reverse Direction");
                }),
                FaceMove::Translate => group_opt(ui, "Parameters", |ui| {
                    num_field(ui, "Delta X", &mut delta.x, 0.5, -1e5..=1e5, "mm");
                    num_field(ui, "Delta Y", &mut delta.y, 0.5, -1e5..=1e5, "mm");
                    num_field(ui, "Delta Z", &mut delta.z, 0.5, -1e5..=1e5, "mm");
                }),
                FaceMove::Rotate => group_opt(ui, "Parameters", |ui| {
                    boxed(ui, 1, &axis(a), "Axis: an edge, an axis or a cylindrical face");
                    num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
                    ui.checkbox(reverse, "Reverse Direction");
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
                    ui.radio_value(keep, true, "Keep selections");
                    ui.radio_value(keep, false, "Remove selections");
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
                let n = |count: usize, what: &str| (1..=count).map(|i| format!("{what}<{i}>")).collect::<Vec<_>>();
                let items = match kind {
                    Pick::Sketch | Pick::Sketches => x.sketches.iter().map(|i| cad.feature_name(*i)).collect(),
                    Pick::Path | Pick::Sketches2 => x.sketches2.iter().map(|i| cad.feature_name(*i)).collect(),
                    Pick::Edges => n(x.edges.len(), "Edge"),
                    Pick::Faces => n(x.faces.len(), "Face"),
                    Pick::Surfaces => x.bodies.iter().map(body).collect(),
                    Pick::Tools => x.tools.iter().map(body).collect(),
                    Pick::Plane => plane(&x.plane),
                };
                group_opt(ui, title, |ui| boxed(ui, slot as u8, &items, hint));
            }
            let plain = matches!(op, SurfOp::Boundary | SurfOp::Planar);
            if !plain { group_opt(ui, "Options", |ui| match op {
                SurfOp::Revolve => {
                    num_field(ui, "Angle", &mut x.value, 1.0, 0.1..=360.0, "°");
                    ui.checkbox(&mut x.option, "Mid Plane");
                    ui.checkbox(&mut x.flip, "Reverse direction");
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
                    ui.checkbox(&mut x.flip, "Reverse direction");
                    ui.label("A distance of 0 copies the faces.");
                }
                SurfOp::Ruled => {
                    ui.radio_value(&mut x.mode, 1, "Tangent to Surface");
                    ui.radio_value(&mut x.mode, 0, "Normal to Surface");
                    ui.radio_value(&mut x.mode, 2, "Perpendicular to Plane");
                    mm_field(ui, "Distance", &mut x.value, 0.001);
                    ui.checkbox(&mut x.flip, "Reverse direction");
                }
                SurfOp::Knit => {
                    ui.checkbox(&mut x.option, "Create solid").on_hover_text("If the surfaces enclose a space.");
                    num_field(ui, "Gap Tolerance", &mut x.value, 0.001, 0.0001..=5.0, "mm");
                }
                SurfOp::Extend => {
                    mm_field(ui, "Distance", &mut x.value, 0.001);
                    ui.radio_value(&mut x.option, false, "Same surface");
                    ui.radio_value(&mut x.option, true, "Linear");
                }
                SurfOp::Trim => {
                    ui.checkbox(&mut x.flip, "Keep the other side");
                    ui.checkbox(&mut x.option, "Mutual: trim the tool as well");
                    if x.option {
                        let mut other = x.mode == 0;
                        ui.checkbox(&mut other, "Keep the other side of the tool");
                        x.mode = if other { 0 } else { 1 };
                        ui.checkbox(&mut x.merge, "Knit them together");
                    }
                }
                SurfOp::Untrim => {
                    ui.radio_value(&mut x.option, true, "Only holes");
                    ui.radio_value(&mut x.option, false, "All edges");
                }
                SurfOp::MidSurface => {
                    num_field(ui, "Position", &mut x.value, 1.0, 0.0..=100.0, "%");
                }
                SurfOp::CutWith => {
                    ui.checkbox(&mut x.flip, "Cut the other side");
                }
                SurfOp::ThickenCut => {
                    mm_field(ui, "Thickness", &mut x.value, 0.001);
                    ui.radio_value(&mut x.option, false, "One side");
                    ui.radio_value(&mut x.option, true, "Both sides");
                    if !x.option {
                        ui.checkbox(&mut x.flip, "Reverse direction");
                    }
                }
                SurfOp::ReplaceFace => {
                    ui.label("The body is carried on, or cut off, at the surface.");
                }
                SurfOp::Freeform => {
                    let mut gone = None;
                    for (i, b) in x.bumps.iter_mut().enumerate() {
                        ui.push_id(i, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(format!("Point {}", i + 1));
                                if ui.small_button("x").clicked() {
                                    gone = Some(i);
                                }
                            });
                            num_field(ui, "Along", &mut b[0], 1.0, 0.0..=100.0, "%");
                            num_field(ui, "Across", &mut b[1], 1.0, 0.0..=100.0, "%");
                            num_field(ui, "Height", &mut b[2], 0.5, -1e5..=1e5, "mm");
                            mm_field(ui, "Radius", &mut b[3], 0.0);
                        });
                    }
                    if let Some(i) = gone {
                        x.bumps.remove(i);
                    }
                    if ui.button("Add point").clicked() {
                        x.bumps.push([50.0, 50.0, 5.0, 0.0]);
                    }
                    ui.label("A radius of 0 reaches as far as the edges allow.");
                }
                SurfOp::Boundary | SurfOp::Planar => {}
            }) }
        }
        Extra::Flex { bodies, kind, angle_deg, factor, distance, axis: a, turn_deg, trim1, trim2, shift, hold, reverse } => {
            group_opt(ui, "Flex Input", |ui| {
                boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies (none = all of them)");
                for (k, name) in [(FlexKind::Bending, "Bending"), (FlexKind::Twisting, "Twisting"), (FlexKind::Tapering, "Tapering"), (FlexKind::Stretching, "Stretching")] {
                    ui.radio_value(kind, k, name);
                }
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
                ui.checkbox(reverse, "Reverse axis");
                num_field(ui, "Rotation", turn_deg, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Offset X", &mut shift[0], 0.5, -1e5..=1e5, "mm");
                num_field(ui, "Offset Y", &mut shift[1], 0.5, -1e5..=1e5, "mm");
                ui.label("Stays in place:");
                ui.radio_value(hold, FlexHold::Middle, "The middle");
                ui.radio_value(hold, FlexHold::First, "Trim plane 1");
                ui.radio_value(hold, FlexHold::Second, "Trim plane 2");
            });
        }
        Extra::Thicken { bodies, thickness, reverse, both } => {
            group_opt(ui, "Thicken Parameters", |ui| {
                boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click the surface bodies");
                ui.radio_value(both, false, "One side");
                ui.radio_value(both, true, "Both sides");
                mm_field(ui, "Thickness", thickness, 0.001);
                if !*both {
                    ui.checkbox(reverse, "Reverse direction");
                }
            });
        }
        Extra::SheetBase { sketch, thickness, radius, k, depth, mid_plane, reverse } => {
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
                ui.checkbox(reverse, "Reverse thickness");
            });
            group_opt(ui, "Bend Allowance", |ui| {
                num_field(ui, "K-Factor", k, 0.01, 0.0..=1.0, "");
            });
        }
        Extra::EdgeFlange { edges, length, angle_deg, radius, place, start, end, reverse, miter, relief, corner } => {
            group_opt(ui, "Flange Parameters", |ui| {
                let items: Vec<String> = (1..=edges.len()).map(|i| format!("Edge<{i}>")).collect();
                boxed(ui, 0, &items, "Click straight edges of the sheet");
                let mut own = radius.is_some();
                ui.checkbox(&mut own, "Own bend radius");
                *radius = own.then(|| radius.unwrap_or(1.0));
                if let Some(r) = radius {
                    mm_field(ui, "Radius", r, 0.01);
                }
                ui.checkbox(reverse, "Reverse direction");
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
                mm_field(ui, "Start Offset", start, 0.0);
                mm_field(ui, "End Offset", end, 0.0);
            });
            group_opt(ui, "Flange Position", |ui| {
                ui.radio_value(place, FlangePlace::MaterialInside, "Material Inside");
                ui.radio_value(place, FlangePlace::MaterialOutside, "Material Outside");
                ui.radio_value(place, FlangePlace::BendOutside, "Bend Outside");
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
                ui.checkbox(reverse, "Reverse direction");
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
                ui.checkbox(reverse, "Reverse direction");
                ui.checkbox(other_side, "Other side stays");
            });
        }
        Extra::Form { sketch, shape, length, width, height, angle_deg, reverse, part, path } => {
            group_opt(ui, "Positions", |ui| boxed(ui, 0, &one(*sketch), "A sketch with points, on a flat face of the sheet"));
            group_opt(ui, "Shape", |ui| {
                for (s, name) in [(mendy_document::extra::FormShape::Louver, "Louver"), (mendy_document::extra::FormShape::Bead, "Bead"), (mendy_document::extra::FormShape::Dimple, "Dimple"), (mendy_document::extra::FormShape::Own, "A part of my own")] {
                    ui.radio_value(shape, s, name);
                }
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
                    ui.checkbox(reverse, "Reverse direction");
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
                ui.checkbox(reverse, "Reverse direction");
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
                ui.checkbox(reverse, "Reverse thickness");
            });
            group_opt(ui, "Bend Allowance", |ui| {
                num_field(ui, "K-Factor", k, 0.01, 0.0..=1.0, "");
            });
        }
        Extra::Wrap { sketch, face, thickness, deboss } => {
            group_opt(ui, "Wrap Type", |ui| {
                ui.radio_value(deboss, false, "Emboss");
                ui.radio_value(deboss, true, "Deboss");
            });
            group_opt(ui, "Wrap Parameters", |ui| {
                boxed(ui, 0, &one(*sketch), "Closed sketch; round faces: on a plane parallel to the axis");
                boxed(ui, 1, &face.iter().map(|_| "Face<1>".to_string()).collect::<Vec<_>>(), "Face to wrap on");
                mm_field(ui, "Thickness", thickness, 0.001);
            });
        }
        Extra::FillPattern { face, sketch, features, create, shape, size, sides, through, depth, reverse, layout, spacing, loop_spacing, stagger_deg, angle_deg, margin } => {
            group_opt(ui, "Fill Boundary", |ui| {
                let items = if face.is_some() { vec!["Face<1>".to_string()] } else { one(*sketch) };
                boxed(ui, 0, &items, "A planar face or a closed sketch");
            });
            group_opt(ui, "Pattern Layout", |ui| {
                for (l, name) in [(FillLayout::Perforation, "Perforation"), (FillLayout::Circular, "Circular"), (FillLayout::Square, "Square"), (FillLayout::Polygon, "Polygon")] {
                    ui.radio_value(layout, l, name);
                }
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
                ui.radio_value(create, false, "Selected features");
                ui.radio_value(create, true, "Create seed cut");
                if *create {
                    for (s, name) in [(SeedShape::Circle, "Circle"), (SeedShape::Square, "Square"), (SeedShape::Diamond, "Diamond"), (SeedShape::Polygon, "Polygon")] {
                        ui.radio_value(shape, s, name);
                    }
                    mm_field(ui, "Size", size, 0.01);
                    ui.checkbox(through, "Through All");
                    if !*through {
                        mm_field(ui, "Depth", depth, 0.001);
                    }
                    ui.checkbox(reverse, "Reverse direction");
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
                ui.radio_value(spiral, false, "Tapered helix");
                ui.radio_value(spiral, true, "Flat spiral");
                mm_field(ui, "Pitch", pitch, 0.001);
                num_field(ui, "Revolutions", revolutions, 0.1, 0.1..=200.0, "");
                if !*spiral {
                    num_field(ui, "Taper", taper_deg, 1.0, -80.0..=80.0, "°");
                }
                ui.checkbox(reverse, "Reverse direction");
                ui.radio_value(clockwise, true, "Clockwise");
                ui.radio_value(clockwise, false, "Counterclockwise");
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
        cad.undo.pop();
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
            ui.horizontal(|ui| {
                ui.label("y =");
                ui.add(egui::TextEdit::singleline(text).desired_width(220.0).hint_text("10 * sin(x * 9)"));
            });
            num_field(ui, "X start", x0, 0.5, -1e5..=1e5, "mm");
            num_field(ui, "X end", x1, 0.5, -1e5..=1e5, "mm");
            ui.label(egui::RichText::new("Global variables can be used, in quotes.").weak());
            ok = ui.button("OK").clicked();
        });
        if ok {
            let (text, x0, x1) = cad.eval.curve.clone();
            let doc = cad.doc.clone();
            open = !crate::sketch_mode::run_op(cad, |s| define::equation_curve(s, &text, x0, x1, &mut |n: &str| doc.eval_var(n)).map(|_| true));
        }
        cad.eval.curve_open = open;
    }
    if cad.eval.relations {
        let mut open = true;
        let mut del = None;
        let rows: Vec<(usize, String, bool)> = cad
            .active_sketch()
            .map(|sk| {
                sk.live_constraints()
                    .map(|(i, c)| {
                        let value = c.kind.display_value().map(|v| format!("  {}", crate::scene::fmt_dim(&c.kind, v))).unwrap_or_default();
                        (i, format!("{}{value}{}", c.kind.name(), if c.driven { "  (driven)" } else { "" }), sk.report.bad_constraints.contains(&i))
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
            });
        });
        cad.eval.relations = open;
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
