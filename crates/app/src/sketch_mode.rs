//! Sketch tools: drawing with snapping and automatic relations, Smart
//! Dimension, Power Trim, selection and dragging.

use bevy::prelude::*;
use mendy_document::sketch::{Constraint, DefinitionState, DistOrient, EdgeSpot, EntityKind, OffsetItem, PointId, Sketch, angle_of};
use mendy_document::silhouette;
use mendy_document::sketch_ops::{self, RefHit};
use mendy_document::*;

use crate::state::*;
use crate::ui::UiLayout;
use crate::view::{ViewInfo, pick_sketch};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    None,
    Point(PointId),
    Midpoint(usize),
    OnEntity(usize),
    /// A quadrant point of a circle or arc: right, top, left, bottom.
    Quadrant(usize, u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AutoRel {
    None,
    Horizontal,
    Vertical,
    Tangent,
    Perpendicular,
}

/// What the cursor is snapping to, for the on-screen feedback.
#[derive(Resource, Default, Clone)]
pub struct SnapViz {
    pub pos: Option<DVec2>,
    pub snap: Option<Snap>,
    pub rel: Option<AutoRel>,
    /// Lines to the points the cursor lines up with; no relation is added.
    pub inference: Vec<(DVec2, DVec2)>,
    /// The line from the last click, when a relation will hold it
    /// (horizontal, vertical, tangent, perpendicular).
    pub relation: Option<(DVec2, DVec2)>,
    /// Small squares on the geometry under the cursor; true = being hit.
    pub marks: Vec<(DVec3, bool)>,
}

/// Rects of dimension labels on screen (written by the UI overlay).
#[derive(Resource, Default, Clone)]
pub struct DimLabels(pub Vec<(usize, Rect)>);

#[derive(Resource, Default)]
pub struct ClickTimer {
    last_time: f64,
    last_pos: Vec2,
}

impl Snap {
    pub fn glyph(&self) -> Option<&'static str> {
        match self {
            Snap::None => None,
            Snap::Point(_) => Some("o"),
            Snap::Midpoint(_) => Some("M"),
            Snap::Quadrant(..) => Some("o"),
            Snap::OnEntity(_) => Some("x"),
        }
    }
}

fn snap(sk: &Sketch, q: DVec2, px: f64, from: Option<DVec2>, line_tool: bool, after_arc: Option<DVec2>, after_line: Option<DVec2>, woken: &[DVec2]) -> (DVec2, Snap, AutoRel, Vec<(DVec2, DVec2)>) {
    let tol = px * 8.0;
    // Points
    let mut best: Option<(usize, f64)> = None;
    for (i, p) in sk.points.iter().enumerate() {
        if p.deleted {
            continue;
        }
        let d = p.pos.distance(q);
        if d < tol && best.is_none_or(|b| d < b.1) {
            best = Some((i, d));
        }
    }
    if let Some((i, _)) = best {
        return (sk.p(i), Snap::Point(i), AutoRel::None, vec![]);
    }
    // Midpoints
    for (i, e) in sk.live_entities() {
        if let EntityKind::Line { a, b } = e.kind {
            let m = (sk.p(a) + sk.p(b)) * 0.5;
            if m.distance(q) < tol * 0.8 {
                return (m, Snap::Midpoint(i), AutoRel::None, vec![]);
            }
        }
    }
    if let Some((e, k, at)) = quadrant_at(sk, q, tol * 0.8) {
        return (at, Snap::Quadrant(e, k), AutoRel::None, vec![]);
    }
    // Horizontal / vertical from the previous click.
    let mut out = q;
    let mut rel = AutoRel::None;
    let mut inf = vec![];
    if let (Some(f), true) = (from, line_tool) {
        let d = q - f;
        if d.length() > tol {
            let ang = d.y.atan2(d.x).abs();
            let deg = ang.to_degrees();
            if deg < 3.0 || deg > 177.0 {
                out.y = f.y;
                rel = AutoRel::Horizontal;
            } else if (deg - 90.0).abs() < 3.0 {
                out.x = f.x;
                rel = AutoRel::Vertical;
            }
        }
    }
    // Continuing an arc: snap onto its tangent.
    if let (Some(f), Some(t), true) = (from, after_arc, line_tool) {
        let d = q - f;
        if rel == AutoRel::None && d.length() > tol && t.angle_to(d).abs() < 3f64.to_radians() {
            out = f + t * d.dot(t);
            rel = AutoRel::Tangent;
        }
    }
    // Square to the line it continues.
    if let (Some(f), Some(t), true) = (from, after_line, line_tool) {
        let d = q - f;
        if rel == AutoRel::None && d.length() > tol && (t.angle_to(d).abs() - std::f64::consts::FRAC_PI_2).abs() < 3f64.to_radians() {
            out = f + t.perp() * d.dot(t.perp());
            rel = AutoRel::Perpendicular;
        }
    }
    let guides = guides(sk, woken, from);
    let reach = px * 6.0;
    // On-entity
    if !matches!(rel, AutoRel::Tangent | AutoRel::Perpendicular) {
        let mut be: Option<(usize, f64)> = None;
        for (i, e) in sk.live_entities() {
            // There is no point-on-spline relation yet.
            if matches!(e.kind, EntityKind::Point { .. } | EntityKind::Spline { .. } | EntityKind::Ellipse { .. }) {
                continue;
            }
            let d = sk.distance_to_entity(i, q);
            if d < px * 6.0 && be.is_none_or(|b| d < b.1) {
                be = Some((i, d));
            }
        }
        if let Some((i, _)) = be {
            let line = sk.line_points(i).map(|(a, b)| (sk.p(a), sk.p(b)));
            match (rel, from) {
                (AutoRel::None, _) | (_, None) => {
                    let p = project_on(sk, i, q);
                    // Where a guide crosses it, if that is next to the cursor.
                    let cross = guides.iter().flat_map(|g| crossings(sk, i, *g).into_iter().map(move |c| (c, g.0))).filter(|(c, a)| c.distance(p) < reach && c.distance(*a) > reach).min_by(|x, y| x.0.distance(p).total_cmp(&y.0.distance(p)));
                    return match cross {
                        Some((c, a)) => (c, Snap::OnEntity(i), AutoRel::None, vec![(a, c)]),
                        None => (p, Snap::OnEntity(i), AutoRel::None, vec![]),
                    };
                }
                (_, Some(f)) => {
                    // Keep horizontal/vertical and stop at the entity.
                    if let Some(p) = line.and_then(|l| meet(rel, f, l, q, px)) {
                        return (p, Snap::OnEntity(i), rel, vec![]);
                    }
                    if line.is_none() {
                        return (project_on(sk, i, q), Snap::OnEntity(i), AutoRel::None, vec![]);
                    }
                }
            }
        }
    }
    // Inference lines: level with, above, along, square or tangent to what
    // there is (no relation is added). Two of them meet in a point.
    let mut held: Vec<(DVec2, DVec2)> = match (rel, from) {
        (AutoRel::None, _) | (_, None) => vec![],
        (_, Some(f)) => vec![(f, (out - f).normalize_or(DVec2::X))],
    };
    let off = |g: &(DVec2, DVec2), p: DVec2| g.1.perp_dot(p - g.0).abs();
    let mut near: Vec<(DVec2, DVec2)> = guides.into_iter().filter(|g| off(g, out) < reach && (out - g.0).dot(g.1).abs() > reach).collect();
    // The nearest wins, the newest woken point first among equals.
    near.sort_by(|a, b| off(a, out).total_cmp(&off(b, out)));
    for g in near {
        match held[..] {
            [] => out = g.0 + g.1 * (out - g.0).dot(g.1),
            [h] => {
                let c = h.1.perp_dot(g.1);
                if c.abs() < 0.1 {
                    continue;
                }
                let p = h.0 + h.1 * ((g.0 - h.0).perp_dot(g.1) / c);
                if p.distance(q) > reach * 2.0 || p.distance(g.0) < reach {
                    continue;
                }
                out = p;
            }
            _ => break,
        }
        held.push(g);
        inf.push((g.0, out));
    }
    for l in inf.iter_mut() {
        l.1 = out;
    }
    (out, Snap::None, rel, inf)
}

/// The lines a cursor can follow, as a point and a direction: level with and
/// above every point of the sketch, the model points and the middles and
/// quadrants it has rested on; and from the ends it has rested on (or draws
/// from) along and square to the lines, tangent and square to the arcs.
fn guides(sk: &Sketch, woken: &[DVec2], from: Option<DVec2>) -> Vec<(DVec2, DVec2)> {
    let mut out: Vec<(DVec2, DVec2)> = vec![];
    for p in woken.iter().rev().copied().chain(sk.points.iter().filter(|p| !p.deleted).map(|p| p.pos)) {
        out.extend([(p, DVec2::Y), (p, DVec2::X)]);
    }
    let mut slanted = |p: DVec2, d: DVec2| {
        if let Some(d) = d.try_normalize().filter(|d| d.x.abs() > 1e-6 && d.y.abs() > 1e-6) {
            out.extend([(p, d), (p, d.perp())]);
        }
    };
    let awake = |p: DVec2| woken.iter().copied().chain(from).any(|w| w.distance(p) < 1e-6);
    for (_, e) in sk.live_entities() {
        match e.kind {
            EntityKind::Line { a, b } => {
                let (a, b) = (sk.p(a), sk.p(b));
                for p in [a, b, (a + b) * 0.5] {
                    if awake(p) {
                        slanted(p, b - a);
                    }
                }
            }
            EntityKind::Arc { center, start, end } => {
                for p in [sk.p(start), sk.p(end)] {
                    if awake(p) {
                        slanted(p, p - sk.p(center));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Where a guide crosses a line, circle or arc of the sketch.
fn crossings(sk: &Sketch, e: usize, (p, d): (DVec2, DVec2)) -> Vec<DVec2> {
    if let Some((a, b)) = sk.line_points(e) {
        let (a, l) = (sk.p(a), sk.p(b) - sk.p(a));
        let c = l.perp_dot(d);
        if c.abs() < 0.05 * l.length() {
            return vec![];
        }
        let t = (p - a).perp_dot(d) / c;
        return if (0.0..=1.0).contains(&t) { vec![a + l * t] } else { vec![] };
    }
    let (c, r) = match sk.entities[e].kind {
        EntityKind::Circle { center, radius } => (sk.p(center), radius),
        EntityKind::Arc { center, start, .. } => (sk.p(center), sk.p(start).distance(sk.p(center))),
        _ => return vec![],
    };
    let m = (c - p).dot(d);
    let h = r * r - (p + d * m).distance_squared(c);
    if h <= 0.0 {
        return vec![];
    }
    [m - h.sqrt(), m + h.sqrt()].into_iter().map(|t| p + d * t).filter(|x| sk.distance_to_entity(e, *x) < 1e-6 * r.max(1.0)).collect()
}

/// Where a horizontal or vertical line from `f` meets the line `l`, if that
/// is next to the cursor.
fn meet(rel: AutoRel, f: DVec2, l: (DVec2, DVec2), q: DVec2, px: f64) -> Option<DVec2> {
    let d = l.1 - l.0;
    let p = match rel {
        AutoRel::Horizontal if d.y.abs() > 1e-6 * d.length() => l.0 + d * ((f.y - l.0.y) / d.y),
        AutoRel::Vertical if d.x.abs() > 1e-6 * d.length() => l.0 + d * ((f.x - l.0.x) / d.x),
        _ => return None,
    };
    (p.distance(q) < px * 16.0 && p.distance(f) > px * 8.0).then_some(p)
}

fn project_on(sk: &Sketch, e: usize, q: DVec2) -> DVec2 {
    match sk.entities[e].kind {
        EntityKind::Line { a, b } => {
            let (pa, pb) = (sk.p(a), sk.p(b));
            let d = pb - pa;
            let t = ((q - pa).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0);
            pa + d * t
        }
        EntityKind::Circle { center, radius } => sk.p(center) + (q - sk.p(center)).normalize_or(DVec2::X) * radius,
        EntityKind::Arc { center, start, .. } => {
            let c = sk.p(center);
            c + (q - c).normalize_or(DVec2::X) * sk.p(start).distance(c)
        }
        EntityKind::Point { p } => sk.p(p),
        EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => q,
    }
}

/// Turn a snapped click into a point id, plus a relation to add once the
/// new entity exists.
fn resolve(sk: &mut Sketch, pos: DVec2, s: Snap) -> (PointId, Option<Constraint>) {
    match s {
        Snap::Point(p) => (p, None),
        Snap::Midpoint(e) => {
            let p = sk.add_point(pos);
            (p, Some(Constraint::Midpoint(p, e)))
        }
        Snap::OnEntity(e) => {
            let p = sk.add_point(pos);
            let c = match sk.entities[e].kind {
                EntityKind::Line { .. } => Constraint::PointOnLine(p, e),
                _ => Constraint::PointOnCircle(p, e),
            };
            (p, Some(c))
        }
        Snap::Quadrant(e, k) => (quadrant_point(sk, e, k, pos), None),
        Snap::None => (sk.add_point(pos), None),
    }
}

/// Quadrant points of a circle, or those an arc passes through, as in
/// SolidWorks: (0 right, 1 top, 2 left, 3 bottom, position).
pub fn quadrants(sk: &Sketch, e: usize) -> Vec<(u8, DVec2)> {
    let dir = |k: u8| match k {
        0 => DVec2::X,
        1 => DVec2::Y,
        2 => -DVec2::X,
        _ => -DVec2::Y,
    };
    match sk.entities[e].kind {
        EntityKind::Circle { center, radius } => (0..4).map(|k| (k, sk.p(center) + dir(k) * radius)).collect(),
        EntityKind::Arc { center, start, end } => {
            let c = sk.p(center);
            let r = sk.p(start).distance(c);
            let a0 = angle_of(sk.p(start) - c);
            let sweep = (angle_of(sk.p(end) - c) - a0).rem_euclid(std::f64::consts::TAU);
            (0..4u8)
                .filter(|k| {
                    let a = (*k as f64 * std::f64::consts::FRAC_PI_2 - a0).rem_euclid(std::f64::consts::TAU);
                    a > 1e-6 && a < sweep - 1e-6
                })
                .map(|k| (k, c + dir(k) * r))
                .collect()
        }
        _ => vec![],
    }
}

/// The quadrant point nearest `q`, within `tol`, unless a real point is as near.
pub fn quadrant_at(sk: &Sketch, q: DVec2, tol: f64) -> Option<(usize, u8, DVec2)> {
    let mut best: Option<(usize, u8, DVec2, f64)> = None;
    for (e, _) in sk.live_entities() {
        for (k, at) in quadrants(sk, e) {
            let d = at.distance(q);
            if d < tol && best.is_none_or(|b| d < b.3) {
                best = Some((e, k, at, d));
            }
        }
    }
    let (e, k, at, d) = best?;
    let taken = sk.points.iter().any(|p| !p.deleted && p.pos.distance(q) <= d + 1e-9);
    (!taken).then_some((e, k, at))
}

/// A point held at a quadrant of a circle or arc: on it, and level with or
/// above its center.
fn quadrant_point(sk: &mut Sketch, e: usize, k: u8, pos: DVec2) -> PointId {
    let p = sk.add_point(pos);
    let center = match sk.entities[e].kind {
        EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => center,
        _ => return p,
    };
    sk.add_constraint(Constraint::PointOnCircle(p, e), DVec2::ZERO);
    let level = if k % 2 == 0 { Constraint::HorizontalPoints(center, p) } else { Constraint::VerticalPoints(center, p) };
    sk.add_constraint(level, DVec2::ZERO);
    p
}

/// A construction point made by picking a quadrant (for a relation or a
/// dimension): it goes once nothing uses it.
fn is_quadrant_helper(sk: &Sketch, ent: usize) -> Option<PointId> {
    let e = &sk.entities[ent];
    let EntityKind::Point { p } = e.kind else { return None };
    if !e.construction || e.deleted {
        return None;
    }
    let mut on = false;
    let mut level = false;
    for (_, c) in sk.live_constraints().filter(|(_, c)| c.kind.points().contains(&p) || matches!(c.kind, Constraint::PointOnCircle(q, _) if q == p)) {
        match c.kind {
            Constraint::PointOnCircle(q, _) if q == p => on = true,
            Constraint::HorizontalPoints(_, q) | Constraint::VerticalPoints(_, q) if q == p => level = true,
            _ => return None,
        }
    }
    (on && level).then_some(p)
}

/// Removes quadrant helpers that are neither kept nor used. True if any went.
fn drop_unused_quadrants(sk: &mut Sketch, keep: impl Fn(usize, PointId) -> bool) -> bool {
    let gone: Vec<(usize, PointId)> = (0..sk.entities.len()).filter_map(|e| is_quadrant_helper(sk, e).map(|p| (e, p))).filter(|(e, p)| !keep(*e, *p)).collect();
    for (e, p) in &gone {
        sk.entities[*e].deleted = true;
        sk.points[*p].deleted = true;
        for c in sk.constraints.iter_mut().filter(|c| c.kind.points().contains(p)) {
            c.deleted = true;
        }
    }
    !gone.is_empty()
}

/// Makes the construction point for a picked quadrant.
fn quadrant_helper(sk: &mut Sketch, e: usize, k: u8, pos: DVec2) -> PointId {
    let p = quadrant_point(sk, e, k, pos);
    sk.add_entity(EntityKind::Point { p }, true);
    sk.solve();
    p
}

fn add_rels(sk: &mut Sketch, rels: impl IntoIterator<Item = Option<Constraint>>) {
    for c in rels.into_iter().flatten() {
        sk.add_constraint(c, DVec2::ZERO);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sketch_input(
    mut cad: ResMut<Cad>,
    vi: Res<ViewInfo>,
    layout: Res<UiLayout>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    labels: Res<DimLabels>,
    time: Res<Time>,
    mut viz: ResMut<SnapViz>,
    mut timer: ResMut<ClickTimer>,
) {
    let Some(sess) = cad.sketch.clone() else {
        *viz = SnapViz::default();
        return;
    };
    if sess.ts.clicks.is_empty() && sess.ts.dim_picks.is_empty() && sess.ts.mirror_axis.is_none() {
        // Selected model edges and vertices stay until deselected.
        let picked = cad.selection.clone();
        if let Some(sk) = cad.active_sketch_mut() {
            let keep = |e: usize, pts: &[PointId]| picked.contains(&Sel::SkEntity(e)) || pts.iter().any(|p| picked.contains(&Sel::SkPoint(*p)));
            if sk.live_entities().any(|(_, e)| e.reference.is_some()) && sketch_ops::drop_unused_references_except(sk, keep) {
                sk.solve();
            }
            if drop_unused_quadrants(sk, |e, p| keep(e, &[p])) {
                sk.solve();
            }
        }
    }
    if sess.ts.clicks.is_empty() && cad.active_sketch().is_some_and(|s| s.live_orphans()) {
        let sk = cad.active_sketch_mut().unwrap();
        sk.prune_orphans();
        sk.solve();
    }
    let Some(sk_owned) = cad.doc.sketch(sess.feature).cloned() else { return };
    let sk = &sk_owned;
    // Snaps and picks reach farther for a finger.
    let px = vi.tol();
    let cursor = vi.cursor;
    let q = cursor.and_then(|c| vi.on_frame(c, &sess.frame));
    let over = vi.over_viewport;
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // Sketch Picture open: the picture is dragged, and nothing is sketched.
    if let Some(marks) = crate::picture_ui::drag_input(&mut cad, q, px, over, &buttons, sess.frame) {
        *viz = SnapViz { marks, ..default() };
        return;
    }
    // The handles of a selected spline.
    if crate::spline_ui::drag_input(&mut cad, q, px, over, &buttons, keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])) {
        *viz = SnapViz::default();
        return;
    }
    // Move and Copy, From/To: a point is clicked, with the snaps of drawing.
    let placing = cad.xform.placing(sess.tool);
    let drawing = placing || !matches!(sess.tool, SketchTool::Select | SketchTool::SmartDim | SketchTool::Trim | SketchTool::Fillet | SketchTool::Offset | SketchTool::Convert | SketchTool::Mirror | SketchTool::Chamfer | SketchTool::Extend | SketchTool::SplitEnt | SketchTool::Segment | SketchTool::Xform(_));

    // Snapping and cursor feedback.
    let from = sess.ts.clicks.last().map(|c| c.0);
    // What the next line or tangent arc continues from.
    let exit = sess.ts.clicks.first().and_then(|c| c.1).filter(|_| matches!(sess.tool, SketchTool::Line | SketchTool::TangentArc)).and_then(|p| sketch_ops::exit_dir(sk, p));
    let tangent = exit.map(|e| e.0);
    let arc_mode = sess.tool == SketchTool::TangentArc || sess.ts.arc_mode;
    let after_arc = exit.filter(|e| matches!(sk.entities[e.1].kind, EntityKind::Arc { .. })).map(|e| e.0);
    let after_line = exit.filter(|e| matches!(sk.entities[e.1].kind, EntityKind::Line { .. })).map(|e| e.0);
    let line_tool = (!arc_mode && matches!(sess.tool, SketchTool::Line | SketchTool::Centerline)) || (sess.tool == SketchTool::Slot && sess.ts.clicks.len() == 1);
    let (mut sp, snp, rel, inf) = match q {
        Some(q) if drawing => {
            let p = crate::prefs::get();
            match (p.snap, snap(sk, q, px, from, line_tool, after_arc, after_line, &sess.woken)) {
                (true, s) if p.auto_relations => s,
                // Ends still join: a profile could not be closed without. The
                // lines to follow are there too, without a relation.
                (true, (a, s, r, mut l)) => {
                    l.extend(from.filter(|_| r != AutoRel::None).map(|f| (f, a)));
                    (a, s, AutoRel::None, l)
                }
                (false, (a, s @ Snap::Point(_), _, _)) => (a, s, AutoRel::None, vec![]),
                (false, _) => (q, Snap::None, AutoRel::None, vec![]),
            }
        }
        Some(q) => (q, Snap::None, AutoRel::None, vec![]),
        None => (DVec2::ZERO, Snap::None, AutoRel::None, vec![]),
    };
    // Sizes typed into the on-screen boxes: the entity ends where they say,
    // not on what the cursor snaps to. (A typed angle square to the axes
    // keeps the line so.)
    let (snp, rel) = match q.and_then(|_| typed_point(sess.tool, &sess.ts, sp)) {
        Some(t) => {
            sp = t;
            let rel = match typed_values(sess.tool, &sess.ts)[1].filter(|_| line_tool).map(|a| a.rem_euclid(180.0)) {
                Some(a) if a.abs() < 1e-9 || (a - 180.0).abs() < 1e-9 => AutoRel::Horizontal,
                Some(a) if (a - 90.0).abs() < 1e-9 => AutoRel::Vertical,
                Some(_) => AutoRel::None,
                None => rel,
            };
            (Snap::None, rel)
        }
        None => (snp, rel),
    };
    cad.cursor_sk = q.map(|_| sp);
    // The line from the last click, when a relation will hold it.
    let relation = from.filter(|_| rel != AutoRel::None).map(|f| (f, sp));
    *viz = SnapViz { pos: q.map(|_| sp), snap: Some(snp), rel: Some(rel), inference: inf, relation, marks: vec![] };

    // Hover
    let hover = match (q, cursor) {
        (Some(q), Some(c)) if over && sess.drag.is_none() => pick_sketch(sk, q, px, &labels.0, c).or_else(|| if sess.tool == SketchTool::Select { sk.text_at(q).map(Sel::SkPoint) } else { None }),
        _ => None,
    };
    // Trimming and extending take a line near its ends as well, where the
    // point would be nearer.
    let hover = match (hover, q) {
        (h, Some(q)) if over && matches!(sess.tool, SketchTool::Trim | SketchTool::Extend) && !matches!(h, Some(Sel::SkEntity(_))) => {
            let all = sk.live_entities().filter(|(_, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none());
            all.map(|(i, _)| (i, sk.distance_to_entity(i, q))).filter(|x| x.1 < px * 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| Sel::SkEntity(x.0)).or(h)
        }
        (h, _) => h,
    };
    let hover = if sess.tool == SketchTool::Convert && over {
        // Convert picks model geometry instead of sketch entities.
        cursor.and_then(|c| crate::view::pick_part(&cad, &vi, c, false)).filter(|h| matches!(h, Sel::Edge(_) | Sel::Face(_)))
    } else if sess.tool == SketchTool::Offset && over && hover.is_none_or(|h| !matches!(h, Sel::SkEntity(_))) {
        // A model edge first (the outer silhouette goes around faces and
        // text only); then, while they may be picked, text and faces.
        let edge = cursor.filter(|_| !cad.offset_silhouette).and_then(|c| crate::view::pick_part(&cad, &vi, c, false)).filter(|h| matches!(h, Sel::Edge(_)));
        // Inside a closed contour it is the contour that is meant, not the
        // face behind it.
        let inside = !cad.offset_silhouette && sess.ts.offset_shapes.is_empty() && q.is_some_and(|q| crate::contours::areas(&mut cad, sess.feature).is_some_and(|a| a.at(q).is_some()));
        let shapes = offset_takes_shapes(&cad, &sess.ts).then(|| {
            let text = q.and_then(|q| sk.text_at(q)).map(Sel::SkPoint);
            text.or_else(|| cursor.filter(|_| !inside).and_then(|c| crate::view::pick_face(&cad, &vi, c)).map(|f| Sel::Face(f.0)))
        });
        edge.or(match shapes {
            Some(s) => s,
            None => hover,
        })
    } else {
        hover
    };
    // The model under the cursor: vertices, midpoints, centers and edges.
    let model_tool = drawing || matches!(sess.tool, SketchTool::Select | SketchTool::SmartDim) || (sess.tool == SketchTool::Mirror && sess.ts.mirror_pick_axis) || (sess.tool == SketchTool::Xform(Xform::Linear) && matches!(cad.xform.pick, PatPick::Dir1 | PatPick::Dir2));
    let model = match cursor {
        Some(c) if over && model_tool && q.is_some() && sess.drag.is_none() => crate::view::pick_model(&cad, &vi, c, &sess.frame, drawing),
        _ => None,
    };
    let model = model.filter(|m| {
        let on_edge = m.spot == EdgeSpot::Edge;
        if drawing {
            match snp {
                Snap::Point(_) | Snap::Midpoint(_) | Snap::Quadrant(..) => false,
                Snap::OnEntity(_) => !on_edge,
                Snap::None => true,
            }
        } else {
            hover.is_none()
        }
    });
    // In an assembly: the other components, seen through, are snapped to
    // as well (where they are now; nothing refers to them).
    let ghost = match cursor {
        Some(c) if model.is_none() && over && drawing && q.is_some() && sess.drag.is_none() && matches!(snp, Snap::None) => crate::view::pick_ghost(&cad, &vi, c, &sess.frame),
        _ => None,
    };
    let mut marks: Vec<(DVec3, bool)> = vec![];
    let wake = |cad: &mut Cad, p: DVec2| {
        if let Some(s) = cad.sketch.as_mut() {
            s.woken.retain(|w| w.distance(p) > 1e-9);
            s.woken.push(p);
            if s.woken.len() > 8 {
                s.woken.remove(0);
            }
        }
    };
    // Points of the sketch rested on are followed as well.
    if drawing && over && matches!(snp, Snap::Point(_) | Snap::Midpoint(_) | Snap::Quadrant(..)) {
        wake(&mut *cad, sp);
    }
    if let Some((pos, spot, m, _)) = &ghost {
        sp = *pos;
        cad.cursor_sk = Some(sp);
        viz.pos = Some(sp);
        viz.rel = Some(AutoRel::None);
        viz.inference.clear();
        viz.relation = None;
        if *spot {
            wake(&mut *cad, sp);
        }
        marks.extend(m.iter().copied());
    }
    let mut model_rel = AutoRel::None;
    if let Some(m) = &model {
        if drawing {
            sp = m.pos;
            // Stop a horizontal or vertical line at the edge.
            if let (EdgeSpot::Edge, Some(f), Some(qq), Ok(sketch_ops::Projected::Line(a, b))) = (m.spot, from, q, sketch_ops::project_edge(&cad.out.edges[m.edge].fine, &sess.frame)) {
                if let Some(p) = meet(rel, f, (a, b), qq, px) {
                    sp = p;
                    model_rel = rel;
                }
            }
            cad.cursor_sk = Some(sp);
            viz.pos = Some(sp);
            viz.snap = Some(Snap::None);
            viz.rel = Some(model_rel);
            viz.inference.clear();
            viz.relation = from.filter(|_| matches!(model_rel, AutoRel::Horizontal | AutoRel::Vertical)).map(|f| (f, sp));
        }
        // A vertex, middle or center rested on wakes it for inference lines.
        if m.spot != EdgeSpot::Edge {
            wake(&mut *cad, m.pos);
        }
        marks.extend(crate::view::sketch_spots(&cad.out.edges[m.edge], &sess.frame).into_iter().map(|(spot, p)| (p, spot == m.spot)));
    }
    let rel = if model.is_some() { model_rel } else if ghost.is_some() { AutoRel::None } else { rel };
    let on = |p: DVec2| sess.frame.to_world(p);
    let entity_marks = |e: usize, marks: &mut Vec<(DVec3, bool)>| {
        if let EntityKind::Line { a, b } = sk.entities[e].kind {
            let m = (sk.p(a) + sk.p(b)) * 0.5;
            marks.push((on(m), q.is_some_and(|q| q.distance(m) < px * 7.0)));
        }
        marks.extend(sk.entity_points(e).into_iter().map(|p| (on(sk.p(p)), false)));
        if sess.tool != SketchTool::SmartDim {
            marks.extend(quadrants(sk, e).into_iter().map(|(_, m)| (on(m), q.is_some_and(|q| q.distance(m) < px * 7.0))));
        }
    };
    // While a point is dragged: the points of what it passes over, as when
    // drawing (the middle of a line, the quadrants of a circle, the
    // vertices and middles of a model edge).
    if let (true, Some(DragState::Points { pts, line: None, .. }), Some(q)) = (over, &sess.drag, q) {
        let moving = |e: usize| sk.entity_points(e).iter().any(|p| pts.iter().any(|m| m.0 == *p));
        match cad.drag_snap {
            Some(DragSnap::Model(edge, spot)) => {
                marks.extend(crate::view::sketch_spots(&cad.out.edges[edge], &sess.frame).into_iter().map(|(s, p)| (p, s == spot)));
            }
            _ => {
                let near = sk
                    .live_entities()
                    .filter(|(i, e)| !moving(*i) && !matches!(e.kind, EntityKind::Point { .. }))
                    .map(|(i, _)| (i, sk.distance_to_entity(i, q)))
                    .filter(|x| x.1 < px * 10.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((e, _)) = near {
                    entity_marks(e, &mut marks);
                }
            }
        }
    }
    if over && sess.drag.is_none() && model.is_none() && ghost.is_none() {
        match (drawing, snp, hover) {
            (true, Snap::Point(p), _) => marks.push((on(sk.p(p)), true)),
            (true, Snap::Midpoint(e), _) | (true, Snap::OnEntity(e), _) | (true, Snap::Quadrant(e, _), _) => entity_marks(e, &mut marks),
            (false, _, Some(Sel::SkPoint(p))) => marks.push((on(sk.p(p)), true)),
            (false, _, Some(Sel::SkEntity(e))) => entity_marks(e, &mut marks),
            _ => {}
        }
    }
    viz.marks = marks;
    // While drawing, highlight what the click will attach to.
    let hover = match model {
        Some(m) if drawing => Some(Sel::Edge(m.edge)),
        _ => match (drawing, snp) {
            (true, Snap::Point(p)) => hover.or(Some(Sel::SkPoint(p))),
            (true, Snap::Midpoint(e) | Snap::OnEntity(e) | Snap::Quadrant(e, _)) => Some(Sel::SkEntity(e)),
            _ => hover.or(model.map(|m| Sel::Edge(m.edge))),
        },
    };
    // With nothing drawn there, the face of the model a click would select.
    let face = match cursor {
        Some(c) if sess.tool == SketchTool::Select && over && q.is_some() && sess.drag.is_none() && hover.is_none() && model.is_none() => crate::view::pick_face(&cad, &vi, c).map(|f| Sel::Face(f.0)),
        _ => None,
    };
    let face = face.filter(|_| q.is_none_or(|q| crate::contours::areas(&mut cad, sess.feature).is_none_or(|a| a.at(q).is_none())));
    let hover_shown = hover.or(face);
    // Off the view, what the tree points at (a feature) is the tree's to say.
    if over || hover.is_some() || !matches!(cad.hover, Some(Sel::Feature(_))) {
        cad.hover = hover_shown;
    }

    // Arc sweep tracking.
    if sess.tool == SketchTool::Arc && sess.ts.clicks.len() == 2 {
        if let Some(q) = q {
            let c = sess.ts.clicks[0].0;
            let a = angle_of(q - c);
            let s = cad.sketch.as_mut().unwrap();
            if let Some(last) = s.ts.arc_last_angle {
                let mut d = a - last;
                while d > std::f64::consts::PI {
                    d -= std::f64::consts::TAU;
                }
                while d < -std::f64::consts::PI {
                    d += std::f64::consts::TAU;
                }
                s.ts.arc_sweep = (s.ts.arc_sweep + d).clamp(-std::f64::consts::TAU + 1e-3, std::f64::consts::TAU - 1e-3);
            }
            s.ts.arc_last_angle = Some(a);
        }
    }

    // Clicking another dimension while the Modify box is open: in an
    // equation it puts in its name (linked), else it copies its value.
    if let Some((editing, text)) = &sess.modify {
        if let (Some(Sel::SkConstraint(o)), true) = (hover, over && buttons.just_pressed(MouseButton::Left)) {
            if o != *editing {
                if equation_part(text).is_some() {
                    if let Some(name) = dim_key(&cad, o).map(|k| format!("\"D{}@{}\"", k.index, cad.feature_name(k.feature))) {
                        cad.sketch.as_mut().unwrap().modify = Some((*editing, format!("{text}{name}")));
                        cad.modify_caret_end = true;
                    }
                } else if let Some(v) = copied_value(&sk_owned, *editing, o) {
                    cad.sketch.as_mut().unwrap().modify = Some((*editing, v));
                    cad.modify_select_all = true;
                } else {
                    cad.set_status("An angle takes the value of an angle, a length that of a length.");
                }
            }
        }
        return;
    }
    if !layout.keyboard_free {
        // Never leave a drag hanging while a text box has the keyboard.
        if buttons.just_released(MouseButton::Left) {
            let s = cad.sketch.as_mut().unwrap();
            s.drag = None;
            s.ts.press_screen = None;
        }
        return;
    }

    // ---- keyboard ----
    // Back by one step.
    if placing && keys.just_pressed(KeyCode::Escape) {
        cad.xform.pick = if cad.xform.pick == PatPick::To { PatPick::From } else { PatPick::Entities };
        (cad.xform.base, cad.xform.shift) = (None, DVec2::ZERO);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && sess.tool == SketchTool::Spline && !sess.ts.clicks.is_empty() {
        finish_spline(&mut cad, false);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && sess.modify.is_none() {
        let s = cad.sketch.as_mut().unwrap();
        if !s.ts.clicks.is_empty() || !s.ts.dim_picks.is_empty() || s.ts.pending() || s.ts.trim_first.is_some() || !s.ts.trim_bounds.is_empty() {
            s.ts = ToolState::default();
            cad.selection.clear();
        } else if s.tool != SketchTool::Select {
            s.tool = SketchTool::Select;
        } else {
            cad.selection.clear();
        }
        return;
    }
    if keys.just_pressed(KeyCode::Delete) && !cad.selection.is_empty() {
        delete_selection(&mut cad);
        return;
    }

    let Some(cur) = cursor else { return };
    let Some(qraw) = q else { return };

    // ---- double click detection ----
    let now = time.elapsed_secs_f64();
    // Enter in the on-screen numeric input makes the entity as a click does.
    let typed_enter = sess.ts.typed_enter;
    if typed_enter {
        cad.sketch.as_mut().unwrap().ts.typed_enter = false;
    }
    let pressed = buttons.just_pressed(MouseButton::Left) && over || typed_enter;
    // A finger taps slower and less on the spot than a mouse clicks.
    let finger = vi.reach > 1.0;
    // As slow as a desktop's own double-click may be.
    let double = pressed && !typed_enter && now - timer.last_time < 0.5 && timer.last_pos.distance(cur) < if finger { 20.0 } else { 6.0 };
    if pressed {
        timer.last_time = now;
        timer.last_pos = cur;
    }
    // The text's Curves box is waiting: the click picks what it follows.
    if let (Some(anchor), true) = (cad.text_curve, pressed) {
        let near = sk
            .live_entities()
            .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. } | EntityKind::Arc { .. } | EntityKind::Circle { .. }) && e.reference.is_none())
            .map(|(i, _)| (i, sk.distance_to_entity(i, qraw)))
            .filter(|x| x.1 < px * 7.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0);
        match (near, sk.texts.iter().position(|t| t.anchor == anchor)) {
            (Some(e), Some(i)) => {
                cad.checkpoint();
                if let Some(s) = cad.active_sketch_mut() {
                    s.attach_text(i, e);
                }
                cad.text_curve = None;
                cad.selection = vec![Sel::SkEntity(anchor)];
                cad.set_status("");
            }
            (_, None) => cad.text_curve = None,
            _ => cad.set_status("Click a line, a centerline, an arc or a circle for the text to follow."),
        }
        return;
    }

    if placing {
        if let (PatPick::To, Some(base)) = (cad.xform.pick, cad.xform.base) {
            cad.xform.shift = sp - base;
        }
        if pressed {
            place_click(&mut cad, sess.tool, sp);
            return;
        }
    }
    // Enter or the right button is OK, for what waits for one. A click is not.
    let accept = keys.just_pressed(KeyCode::Enter) || (buttons.just_pressed(MouseButton::Right) && over);
    if sess.tool.waits() && sess.tool != SketchTool::Mirror && sess.ts.pending() && accept {
        apply_tool(&mut cad);
        return;
    }
    if sess.tool == SketchTool::Mirror && (keys.just_pressed(KeyCode::Enter) || (buttons.just_pressed(MouseButton::Right) && over)) {
        // Right-click moves on to the next box, then accepts.
        if sess.ts.mirror_axis.is_none() && !sess.ts.mirror_pick_axis && !sess.ts.mirror_list.is_empty() {
            cad.sketch.as_mut().unwrap().ts.mirror_pick_axis = true;
        } else {
            apply_mirror(&mut cad);
        }
        return;
    }
    if buttons.just_pressed(MouseButton::Right) && over {
        if sess.tool == SketchTool::Spline && !sess.ts.clicks.is_empty() {
            finish_spline(&mut cad, false);
            return;
        }
        let s = cad.sketch.as_mut().unwrap();
        if !s.ts.clicks.is_empty() {
            s.ts = ToolState::default();
            return;
        }
        cad.context_menu = Some((cur, hover));
        return;
    }

    // Clicking the model: make the reference geometry the click refers to.
    let wanted = model.filter(|_| (drawing && (pressed || buttons.just_released(MouseButton::Left))) || (sess.tool == SketchTool::SmartDim && pressed && sess.ts.dim_picks.len() < 2) || (sess.tool == SketchTool::Select && pressed));
    let made = match wanted {
        Some(m) => {
            let (edge, fine) = (cad.out.edges[m.edge].edge_ref(), cad.out.edges[m.edge].fine.clone());
            cad.active_sketch_mut().and_then(|s| sketch_ops::add_reference(s, m.spot, edge, &fine, &sess.frame))
        }
        None => None,
    };
    let refreshed = if made.is_some() { cad.active_sketch().cloned() } else { None };
    let sk: &Sketch = refreshed.as_ref().unwrap_or(&sk_owned);
    let snp = match made {
        Some(RefHit::Point(p)) if drawing => Snap::Point(p),
        Some(RefHit::Entity(e)) if drawing => Snap::OnEntity(e),
        _ => snp,
    };
    let hover = match made {
        Some(RefHit::Point(p)) if !drawing => Some(Sel::SkPoint(p)),
        Some(RefHit::Entity(e)) if !drawing => Some(Sel::SkEntity(e)),
        _ => hover,
    };

    // Ctrl+click a planar face: refer to its plane. (Inside a closed contour
    // it adds the contour to what is selected.)
    if sess.tool == SketchTool::Select && pressed && ctrl && hover.is_none() && contour_at(sk, qraw, px).is_empty() {
        let face = crate::view::pick_face(&cad, &vi, cur).and_then(|f| cad.out.faces.get(f.0)).filter(|f| f.planar).map(|f| f.face_ref());
        if let Some(f) = face {
            pick_plane_reference(&mut cad, PlaneRef::Face(f), true);
            return;
        }
    }

    // What is typed, and the entities there were before, to dimension the
    // new one by.
    let typed = typed_enter.then(|| (typed_values(sess.tool, &sess.ts), sk.entities.len()));
    match sess.tool {
        SketchTool::Line | SketchTool::Centerline | SketchTool::TangentArc => {
            let construction = sess.tool == SketchTool::Centerline;
            if double {
                cad.sketch.as_mut().unwrap().ts = ToolState::default();
                return;
            }
            let released_drag = buttons.just_released(MouseButton::Left) && sess.ts.clicks.len() == 1 && sess.ts.press_screen.is_some_and(|p| p.distance(cur) > 8.0);
            // Line to arc: press A, or move away and back over the start point.
            if sess.tool == SketchTool::Line && tangent.is_some() {
                let away = vi.to_screen_d(sess.frame.to_world(sess.ts.clicks[0].0)).distance(cur);
                let s = cad.sketch.as_mut().unwrap();
                if away > 25.0 {
                    s.ts.left_start = true;
                }
                let back = s.ts.left_start && away < 7.0;
                if back || crate::shortcuts::hit(&keys, crate::shortcuts::Do::LineArc) {
                    s.ts.arc_mode = !s.ts.arc_mode;
                    s.ts.left_start = false;
                    return;
                }
            }
            if !(pressed || released_drag) {
                return;
            }
            if sess.ts.clicks.is_empty() {
                if sess.tool == SketchTool::TangentArc && !matches!(snp, Snap::Point(p) if sketch_ops::exit_dir(sk, p).is_some()) {
                    cad.set_status("Tangent Arc starts on the end point of a line or an arc.");
                    return;
                }
                cad.set_status("");
                cad.checkpoint();
                let sk = cad.active_sketch_mut().unwrap();
                let (pid, c) = resolve(sk, sp, snp);
                add_rels(sk, [c]);
                let s = cad.sketch.as_mut().unwrap();
                s.ts.clicks.push((sp, Some(pid)));
                s.ts.chain_start = Some(pid);
                s.ts.press_screen = Some(cur);
                return;
            }
            let start = sess.ts.clicks[0].1.unwrap();
            if sp.distance(sess.ts.clicks[0].0) < px * 2.0 {
                return;
            }
            if arc_mode && tangent.is_none_or(|t| sketch_ops::tangent_arc_center(sk.p(start), t, sp).is_none()) {
                return;
            }
            cad.checkpoint();
            let sk = cad.active_sketch_mut().unwrap();
            let (end, c) = resolve(sk, sp, snp);
            if arc_mode {
                sketch_ops::tangent_arc(sk, start, end);
                add_rels(sk, [c]);
                sk.solve();
            } else {
                let prev = sketch_ops::exit_dir(sk, start).map(|d| d.1);
                let l = sk.add_line(start, end, construction);
                add_rels(sk, [c]);
                let r = match (rel, prev) {
                    (AutoRel::Horizontal, _) => Some(Constraint::Horizontal(l)),
                    (AutoRel::Vertical, _) => Some(Constraint::Vertical(l)),
                    (AutoRel::Tangent, Some(p)) => Some(Constraint::Tangent(p, l)),
                    (AutoRel::Perpendicular, Some(p)) => Some(Constraint::Perpendicular(p, l)),
                    _ => None,
                };
                add_rels(sk, [r]);
                sk.solve();
            }
            let pos = cad.active_sketch().unwrap().p(end);
            let s = cad.sketch.as_mut().unwrap();
            // Touching the model does not end the chain.
            if (matches!(snp, Snap::Point(_)) && made.is_none()) || released_drag {
                s.ts = ToolState::default();
            } else {
                s.ts = ToolState { clicks: vec![(pos, Some(end))], ..Default::default() };
            }
        }
        SketchTool::Fillet | SketchTool::Chamfer => {
            if !pressed {
                return;
            }
            let pair = match hover {
                Some(Sel::SkPoint(p)) => sketch_ops::corner_lines(sk, p),
                Some(Sel::SkEntity(e)) => match sess.ts.dim_picks.first() {
                    Some(Sel::SkEntity(f)) if *f != e => Some((*f, e)),
                    _ => {
                        cad.sketch.as_mut().unwrap().ts.dim_picks = vec![Sel::SkEntity(e)];
                        show_picks(&mut cad);
                        return;
                    }
                },
                // Inside a closed contour: all of its corners, or none of them.
                _ => {
                    let all = corners_of(sk, &own_contour_at(sk, qraw, px));
                    if !all.is_empty() {
                        let ts = &mut cad.sketch.as_mut().unwrap().ts;
                        ts.dim_picks.clear();
                        let has = |list: &[(usize, usize)], c: &(usize, usize)| list.contains(c) || list.contains(&(c.1, c.0));
                        if all.iter().all(|c| has(&ts.corners, c)) {
                            ts.corners.retain(|c| !has(&all, c));
                        } else {
                            let new: Vec<_> = all.into_iter().filter(|c| !has(&ts.corners, c)).collect();
                            ts.corners.extend(new);
                        }
                        cad.set_status("");
                        show_picks(&mut cad);
                    }
                    return;
                }
            };
            cad.sketch.as_mut().unwrap().ts.dim_picks.clear();
            match pair {
                Some(p) => toggle_corner(&mut cad, p),
                None => cad.set_status("Select a corner where exactly two lines meet, or two lines."),
            }
            show_picks(&mut cad);
        }
        SketchTool::Offset => {
            if buttons.just_released(MouseButton::Left) {
                if let Some(DragState::Box { start }) = sess.drag {
                    let shape = hover.filter(|h| matches!(h, Sel::Face(_) | Sel::SkPoint(_)) && offset_takes_shapes(&cad, &sess.ts));
                    if let (true, Some(Sel::Face(f))) = (start.distance(cur) < 5.0, shape) {
                        let f = &cad.out.faces[f];
                        if !f.planar || f.normal.dot(sess.frame.normal()).abs() < 0.01 {
                            cad.sketch.as_mut().unwrap().drag = None;
                            cad.set_status("Click a flat face that faces the sketch.");
                            return;
                        }
                    }
                    // A model edge: offset as the sketch sees it.
                    if let (true, Some(Sel::Edge(e))) = (start.distance(cur) < 5.0, hover) {
                        if let Some(Err(m)) = cad.out.edges.get(e).map(|x| sketch_ops::project_edge(&x.fine, &sess.frame)) {
                            cad.sketch.as_mut().unwrap().drag = None;
                            cad.set_status(m);
                            return;
                        }
                        let s = cad.sketch.as_mut().unwrap();
                        s.drag = None;
                        match s.ts.offset_edges.iter().position(|x| *x == e) {
                            Some(i) => {
                                s.ts.offset_edges.remove(i);
                            }
                            None => s.ts.offset_edges.push(e),
                        }
                        show_picks(&mut cad);
                        return;
                    }
                    // A click inside a closed contour: all of it, when it is the
                    // first or Ctrl is held. (Else it is the side, below.)
                    let first = sess.ts.offset_picks.is_empty() && sess.ts.offset_shapes.is_empty() && sess.ts.offset_edges.is_empty();
                    let around = if start.distance(cur) < 5.0 && shape.is_none() && !cad.offset_silhouette && (first || ctrl) { own_contour_at(sk, qraw, px) } else { vec![] };
                    let ts = &mut cad.sketch.as_mut().unwrap().ts;
                    if !around.is_empty() {
                        toggle_all(&mut ts.offset_picks, &around);
                    } else if let (true, Some(h)) = (start.distance(cur) < 5.0, shape) {
                        match ts.offset_shapes.iter().position(|x| *x == h) {
                            Some(i) => {
                                ts.offset_shapes.remove(i);
                            }
                            None => ts.offset_shapes.push(h),
                        }
                    } else if start.distance(cur) < 5.0 {
                        // Beside what is picked: the side to offset towards.
                        if !ts.offset_picks.is_empty() || !ts.offset_edges.is_empty() {
                            (ts.offset_side, ts.offset_flip) = (Some(qraw), false);
                        }
                    } else {
                        for e in box_pick(sk, &sess.frame, &vi, start, cur) {
                            if !ts.offset_picks.contains(&e) {
                                ts.offset_picks.push(e);
                            }
                        }
                    }
                    cad.sketch.as_mut().unwrap().drag = None;
                    show_picks(&mut cad);
                }
                return;
            }
            if !pressed {
                return;
            }
            let near = sk
                .live_entities()
                .filter(|(_, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none())
                .map(|(i, _)| (i, sk.distance_to_entity(i, qraw)))
                .filter(|(_, d)| *d < px * 7.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0);
            match near {
                Some(e) => {
                    // Again: no longer, along with its chain.
                    let whole: Vec<usize> = if cad.offset_chain { sketch_ops::chain(sk, e).0.into_iter().map(|c| c.0).collect() } else { vec![e] };
                    let ts = &mut cad.sketch.as_mut().unwrap().ts;
                    let n = ts.offset_picks.len();
                    ts.offset_picks.retain(|x| !whole.contains(x));
                    if ts.offset_picks.len() == n {
                        ts.offset_picks.push(e);
                    }
                }
                None => cad.sketch.as_mut().unwrap().drag = Some(DragState::Box { start: cur }),
            }
            show_picks(&mut cad);
        }
        SketchTool::Convert => {
            // In an assembly: edges of the other components, copied where
            // they are.
            let others = cursor.and_then(|c| crate::view::ghost_convert_at(&cad, &vi, c, &sess.frame, hover));
            let hot = others.as_ref().and_then(|o| o.clone().ok()).unwrap_or_default();
            if cad.ghost_hot != hot {
                cad.ghost_hot = hot;
            }
            // Only what a click takes is lit, not this part's face as well.
            if others.is_some() && cad.hover.is_some() {
                cad.hover = None;
            }
            if let Some(edges) = others.filter(|_| pressed) {
                let edges = match edges {
                    Ok(e) => e,
                    Err(m) => {
                        cad.set_status(m);
                        return;
                    }
                };
                let list = &mut cad.sketch.as_mut().unwrap().ts.ghost_convert;
                // Again: let go.
                if edges.iter().all(|e| list.contains(e)) {
                    list.retain(|e| !edges.contains(e));
                } else {
                    list.extend(edges.into_iter().filter(|e| !list.contains(e)).collect::<Vec<_>>());
                }
                cad.set_status("");
                return;
            }
            let Some(h) = hover.filter(|h| pressed && matches!(h, Sel::Edge(_) | Sel::Face(_))) else { return };
            // Some edges cannot be converted at all: say so at once.
            if let Sel::Edge(e) = h {
                if let Err(m) = sketch_ops::project_edge(&cad.out.edges[e].fine, &sess.frame) {
                    cad.set_status(m);
                    return;
                }
            }
            // Select chain: the edges joined end to end, around the face clicked.
            let picks: Vec<Sel> = match h {
                Sel::Edge(e) if cad.convert_chain => {
                    let chosen: Vec<usize> = sess.ts.convert.iter().filter_map(|s| if let Sel::Edge(x) = s { Some(*x) } else { None }).collect();
                    let under = cursor.and_then(|c| crate::view::pick_face(&cad, &vi, c)).map(|x| x.0);
                    let chain = crate::select::select_loop(&cad.out, e, under, &chosen);
                    chain.into_iter().filter(|x| *x == e || sketch_ops::project_edge(&cad.out.edges[*x].fine, &sess.frame).is_ok()).map(Sel::Edge).collect()
                }
                _ => vec![h],
            };
            let list = &mut cad.sketch.as_mut().unwrap().ts.convert;
            if list.contains(&h) {
                // Clicked again: off, with its chain.
                list.retain(|x| !picks.contains(x));
            } else {
                for p in picks {
                    if !list.contains(&p) {
                        list.push(p);
                    }
                }
            }
            cad.set_status("");
            show_picks(&mut cad);
        }
        SketchTool::Circle => {
            if pressed {
                if sess.ts.clicks.is_empty() {
                    let s = cad.sketch.as_mut().unwrap();
                    s.ts.clicks.push((sp, None));
                    s.ts.dim_picks.clear();
                    s.ts.press_screen = Some(cur);
                    s.ts.arc_last_angle = None;
                    // Remember the center snap via a stored point id.
                    let center_snap = snp;
                    s.ts.clicks[0].1 = if let Snap::Point(p) = center_snap { Some(p) } else { None };
                    return;
                }
                let c = sess.ts.clicks[0].0;
                let r = c.distance(sp);
                if r < px * 2.0 {
                    return;
                }
                cad.checkpoint();
                let sk = cad.active_sketch_mut().unwrap();
                let center = sess.ts.clicks[0].1.unwrap_or_else(|| sk.add_point(c));
                let e = sk.add_entity(EntityKind::Circle { center, radius: r }, false);
                if let Snap::Point(p) = snp {
                    sk.add_constraint(Constraint::PointOnCircle(p, e), DVec2::ZERO);
                }
                sk.solve();
                cad.sketch.as_mut().unwrap().ts = ToolState::default();
            }
        }
        SketchTool::Arc => {
            if pressed {
                let n = sess.ts.clicks.len();
                if n < 2 {
                    let s = cad.sketch.as_mut().unwrap();
                    let pos = if n == 1 { sp } else { sp };
                    s.ts.clicks.push((pos, if let Snap::Point(p) = snp { Some(p) } else { None }));
                    s.ts.arc_sweep = 0.0;
                    s.ts.arc_last_angle = None;
                    return;
                }
                let c = sess.ts.clicks[0].0;
                let p1 = sess.ts.clicks[1].0;
                let sw = sess.ts.arc_sweep;
                if sw.abs() < 1e-3 {
                    return;
                }
                let r = p1.distance(c);
                let a_end = angle_of(p1 - c) + sw;
                let pe = c + DVec2::new(a_end.cos(), a_end.sin()) * r;
                cad.checkpoint();
                let sk = cad.active_sketch_mut().unwrap();
                let center = sess.ts.clicks[0].1.unwrap_or_else(|| sk.add_point(c));
                let start = sess.ts.clicks[1].1.unwrap_or_else(|| sk.add_point(p1));
                let end = match snp {
                    Snap::Point(p) if sk.p(p).distance(pe) < px * 10.0 => p,
                    _ => sk.add_point(pe),
                };
                let kind = if sw > 0.0 { EntityKind::Arc { center, start, end } } else { EntityKind::Arc { center, start: end, end: start } };
                sk.add_entity(kind, false);
                sk.solve();
                cad.sketch.as_mut().unwrap().ts = ToolState::default();
            }
        }
        SketchTool::CornerRect | SketchTool::CenterRect => {
            if pressed {
                if sess.ts.clicks.is_empty() {
                    let s = cad.sketch.as_mut().unwrap();
                    s.ts.clicks.push((sp, if let Snap::Point(p) = snp { Some(p) } else { None }));
                    return;
                }
                let a = sess.ts.clicks[0].0;
                if (sp - a).x.abs() < px * 2.0 || (sp - a).y.abs() < px * 2.0 {
                    return;
                }
                cad.checkpoint();
                let center_mode = sess.tool == SketchTool::CenterRect;
                let sk = cad.active_sketch_mut().unwrap();
                let (c0, c2) = if center_mode { (a - (sp - a), sp) } else { (a, sp) };
                let corners = [c0, DVec2::new(c2.x, c0.y), c2, DVec2::new(c0.x, c2.y)];
                let mut ids = [0usize; 4];
                for (i, p) in corners.iter().enumerate() {
                    ids[i] = if i == 0 && !center_mode {
                        sess.ts.clicks[0].1.unwrap_or_else(|| sk.add_point(*p))
                    } else if i == 2 {
                        if let Snap::Point(sp_id) = snp { sp_id } else { sk.add_point(*p) }
                    } else {
                        sk.add_point(*p)
                    };
                }
                let mut lines = [0usize; 4];
                for i in 0..4 {
                    lines[i] = sk.add_line(ids[i], ids[(i + 1) % 4], false);
                }
                sk.add_constraint(Constraint::Horizontal(lines[0]), DVec2::ZERO);
                sk.add_constraint(Constraint::Horizontal(lines[2]), DVec2::ZERO);
                sk.add_constraint(Constraint::Vertical(lines[1]), DVec2::ZERO);
                sk.add_constraint(Constraint::Vertical(lines[3]), DVec2::ZERO);
                if center_mode {
                    let cp = sess.ts.clicks[0].1.unwrap_or_else(|| sk.add_point(a));
                    mendy_document::shapes::hold_center(sk, cp, ids, lines, crate::prefs::center_lines());
                    if sess.ts.clicks[0].1.is_none() {
                        sk.add_entity(EntityKind::Point { p: cp }, true);
                    }
                }
                sk.solve();
                cad.sketch.as_mut().unwrap().ts = ToolState::default();
            }
        }
        SketchTool::Point => {
            if pressed {
                cad.checkpoint();
                let sk = cad.active_sketch_mut().unwrap();
                let (p, c) = resolve(sk, sp, snp);
                sk.add_entity(EntityKind::Point { p }, false);
                add_rels(sk, [c]);
                sk.solve();
            }
        }
        SketchTool::Xform(kind @ (Xform::Linear | Xform::Circular)) if cad.xform.pick != PatPick::Entities => {
            if pressed {
                let frame = sess.frame;
                pattern_pick(&mut cad, kind, qraw, px, model.map(|m| m.edge), &frame);
            }
        }
        SketchTool::Mirror | SketchTool::Xform(_) => {
            if buttons.just_released(MouseButton::Left) {
                if let Some(DragState::Box { start }) = sess.drag {
                    // A click inside a closed contour: all of it.
                    let clicked = start.distance(cur) < 5.0;
                    let found = if clicked { own_contour_at(sk, qraw, px) } else { box_pick(sk, &sess.frame, &vi, start, cur) };
                    let s = cad.sketch.as_mut().unwrap();
                    s.drag = None;
                    if clicked {
                        let around: Vec<usize> = found.iter().copied().filter(|e| s.ts.mirror_axis != Some(*e)).collect();
                        toggle_all(&mut s.ts.mirror_list, &around);
                    }
                    for e in found.into_iter().filter(|_| !clicked) {
                        if !s.ts.mirror_list.contains(&e) && s.ts.mirror_axis != Some(e) {
                            s.ts.mirror_list.push(e);
                        }
                    }
                    mirror_selection(&mut cad);
                }
                return;
            }
            if !pressed {
                return;
            }
            // Nearest entity, so end points do not get in the way.
            let near = sk
                .live_entities()
                .filter(|(_, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none())
                .map(|(i, _)| (i, sk.distance_to_entity(i, qraw)))
                .filter(|(_, d)| *d < px * 7.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0);
            if sess.ts.mirror_pick_axis {
                let axis = match (near, model) {
                    (Some(e), _) => Some(e),
                    (None, Some(m)) => {
                        let (edge, fine) = (cad.out.edges[m.edge].edge_ref(), cad.out.edges[m.edge].fine.clone());
                        match cad.active_sketch_mut().and_then(|s| sketch_ops::add_reference(s, EdgeSpot::Edge, edge, &fine, &sess.frame)) {
                            Some(RefHit::Entity(e)) => Some(e),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                // Away from any line, inside a closed contour: more to mirror.
                let around = if axis.is_none() { own_contour_at(sk, qraw, px) } else { vec![] };
                let is_line = axis.is_some_and(|a| cad.active_sketch().is_some_and(|s| s.line_points(a).is_some()));
                if let (Some(a), true) = (axis, is_line) {
                    let t = &mut cad.sketch.as_mut().unwrap().ts;
                    t.mirror_axis = Some(a);
                    t.mirror_list.retain(|e| *e != a);
                    cad.set_status("");
                } else if !around.is_empty() {
                    toggle_all(&mut cad.sketch.as_mut().unwrap().ts.mirror_list, &around);
                    cad.set_status("");
                } else {
                    cad.set_status("Mirror about: click a centerline, a line or a straight model edge.");
                }
            } else if let Some(e) = near {
                let t = &mut cad.sketch.as_mut().unwrap().ts;
                if t.mirror_list.contains(&e) {
                    t.mirror_list.retain(|x| *x != e);
                } else if t.mirror_axis != Some(e) {
                    t.mirror_list.push(e);
                }
            } else {
                cad.sketch.as_mut().unwrap().drag = Some(DragState::Box { start: cur });
            }
            mirror_selection(&mut cad);
        }
        SketchTool::Extend => {
            if let (true, Some(Sel::SkEntity(e))) = (pressed, hover) {
                run_op(&mut cad, |s| sketch_ops::extend(s, e, qraw).map(|_| true));
            }
        }
        SketchTool::SplitEnt => {
            if let (true, Some(Sel::SkEntity(e))) = (pressed, hover) {
                run_op(&mut cad, |s| define::split_entity(s, e, qraw).map(|_| true));
            }
        }
        SketchTool::Segment => {
            if let (true, Some(Sel::SkEntity(e))) = (pressed, hover) {
                let (n, divide) = (cad.segments as usize, cad.segment_divide);
                run_op(&mut cad, |s| define::segment(s, e, n, divide).map(|_| true));
            }
        }
        SketchTool::Shape(kind) => {
            if !pressed {
                return;
            }
            if sess.ts.clicks.last().is_some_and(|c| c.0.distance(sp) < px * 2.0) {
                return;
            }
            // A click on existing geometry keeps its relation to it.
            let id = if snp == Snap::None {
                None
            } else {
                let sk = cad.active_sketch_mut().unwrap();
                let (p, c) = resolve(sk, sp, snp);
                add_rels(sk, [c]);
                Some(p)
            };
            let mut clicks = sess.ts.clicks.clone();
            clicks.push((sp, id));
            if clicks.len() < kind.clicks() {
                cad.sketch.as_mut().unwrap().ts.clicks = clicks;
                return;
            }
            let sides = cad.polygon_sides;
            let inscribed = cad.polygon_inscribed;
            run_op(&mut cad, |s| mendy_document::shapes::build_with(s, kind, &clicks, sides, inscribed, crate::prefs::center_lines()).map(|_| true));
            cad.sketch.as_mut().unwrap().ts = ToolState::default();
        }
        SketchTool::Spline => {
            if double {
                finish_spline(&mut cad, false);
                return;
            }
            if !pressed {
                return;
            }
            let clicks = &sess.ts.clicks;
            if let (Some((_, Some(first))), Snap::Point(p)) = (clicks.first().copied(), snp) {
                // Back on the first point: close the curve.
                if p == first && clicks.len() >= 3 {
                    finish_spline(&mut cad, true);
                    return;
                }
            }
            if clicks.iter().any(|c| c.0.distance(sp) < px * 2.0) {
                return;
            }
            if clicks.is_empty() {
                cad.checkpoint();
            }
            let sk = cad.active_sketch_mut().unwrap();
            let (p, c) = resolve(sk, sp, snp);
            add_rels(sk, [c]);
            cad.sketch.as_mut().unwrap().ts.clicks.push((sp, Some(p)));
        }
        SketchTool::Slot => {
            if !pressed {
                return;
            }
            let n = sess.ts.clicks.len();
            if n < 2 {
                if n == 1 && sess.ts.clicks[0].0.distance(sp) < px * 2.0 {
                    return;
                }
                if n == 0 {
                    cad.checkpoint();
                }
                let sk = cad.active_sketch_mut().unwrap();
                let (p, c) = resolve(sk, sp, snp);
                add_rels(sk, [c]);
                cad.sketch.as_mut().unwrap().ts.clicks.push((sp, Some(p)));
                return;
            }
            let (c1, c2) = (sess.ts.clicks[0].1.unwrap(), sess.ts.clicks[1].1.unwrap());
            let sk = cad.active_sketch_mut().unwrap();
            let radius = mendy_document::sketch::point_line_distance(qraw, sk.p(c1), sk.p(c2)).abs();
            if radius < px * 2.0 || c1 == c2 {
                return;
            }
            let top = sk.add_slot(c1, c2, radius);
            let d = sk.p(c2) - sk.p(c1);
            let rel = if d.y.abs() < 1e-9 {
                Some(Constraint::Horizontal(top))
            } else if d.x.abs() < 1e-9 {
                Some(Constraint::Vertical(top))
            } else {
                None
            };
            sk.solve();
            if let Some(rel) = rel {
                let id = sk.add_constraint(rel, DVec2::ZERO);
                sk.solve();
                if sk.report.bad_constraints.contains(&id) || sk.report.repeated.contains(&id) {
                    sk.delete_constraint(id);
                    sk.solve();
                }
            }
            cad.sketch.as_mut().unwrap().ts = ToolState::default();
        }
        SketchTool::Text => {
            if pressed {
                cad.checkpoint();
                let sk = cad.active_sketch_mut().unwrap();
                // Always an anchor of its own, so it can be picked and moved.
                let (p, c) = match snp {
                    Snap::Point(o) => {
                        let p = sk.add_point(sp);
                        (p, Some(Constraint::Coincident(p, o)))
                    }
                    other => resolve(sk, sp, other),
                };
                let anchor = sk.add_entity(EntityKind::Point { p }, true);
                add_rels(sk, [c]);
                sk.texts.push(mendy_document::text::SketchText::new(anchor));
                sk.solve();
                let s = cad.sketch.as_mut().unwrap();
                s.tool = SketchTool::Select;
                s.ts = ToolState::default();
                cad.selection = vec![Sel::SkEntity(anchor)];
                cad.text_editing = Some(anchor);
                cad.text_focus = true;
            }
        }
        SketchTool::Trim => trim_tool(&mut cad, hover, qraw, pressed, &buttons, px),
        // A quadrant of the circle under the cursor is picked as a point, for
        // relations. (Smart Dimension takes the circle, for its diameter.)
        SketchTool::Select
            if pressed && sess.drag.is_none() && hover.is_none_or(|h| matches!(h, Sel::SkEntity(_))) && quadrant_at(sk, qraw, px * 7.0).is_some_and(|x| hover.is_none_or(|h| h == Sel::SkEntity(x.0))) =>
        {
            let (e, k, at) = quadrant_at(sk, qraw, px * 7.0).unwrap();
            let p = quadrant_helper(cad.active_sketch_mut().unwrap(), e, k, at);
            let hover = Some(Sel::SkPoint(p));
            cad.hover = hover;
            select_tool(&mut cad, hover, qraw, cur, pressed, double, ctrl, &buttons, px, &vi);
        }
        // An existing dimension behaves the same as with Select: click selects,
        // drag moves, double-click modifies.
        SketchTool::SmartDim if sess.drag.is_some() || (sess.ts.dim_picks.is_empty() && matches!(hover, Some(Sel::SkConstraint(_)))) => select_tool(&mut cad, hover, qraw, cur, pressed, double, ctrl, &buttons, px, &vi),
        SketchTool::SmartDim => smart_dim(&mut cad, hover, qraw, pressed),
        SketchTool::Select => select_tool(&mut cad, hover, qraw, cur, pressed, double, ctrl, &buttons, px, &vi),
    }
    // Made (the tool started over): the typed sizes become dimensions.
    if let Some((values, from)) = typed {
        if cad.sketch.as_ref().is_some_and(|s| s.ts.clicks.first().map(|c| c.0) != sess.ts.clicks.first().map(|c| c.0)) {
            dimension_typed(&mut cad, sess.tool, from, values, px);
        }
    }
}

/// Trim Entities, in its five ways.
fn trim_tool(cad: &mut Cad, hover: Option<Sel>, q: DVec2, pressed: bool, buttons: &ButtonInput<MouseButton>, px: f64) {
    // Also where an end or the origin is nearer than the line.
    let near = || {
        let sk = cad.active_sketch()?;
        let all = sk.live_entities().filter(|(_, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none());
        all.map(|(i, _)| (i, sk.distance_to_entity(i, q))).filter(|x| x.1 < px * 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    };
    let on = if let Some(Sel::SkEntity(e)) = hover { Some(e) } else { near() };
    let mode = cad.trim_mode;
    let Some(ts) = cad.sketch.as_ref().map(|s| s.ts.clone()) else { return };
    if mode == TrimMode::Power {
        if pressed {
            if let Some(s) = &mut cad.sketch {
                (s.ts.trim_path, s.ts.trim_done) = (vec![q], false);
            }
        } else if let (true, Some(last)) = (buttons.pressed(MouseButton::Left), ts.trim_path.last().copied()) {
            // Whatever the mouse crosses. One thing after another, since each
            // changes what the next is bounded by.
            if last.distance(q) < px {
                return;
            }
            let mut done = ts.trim_done;
            for _ in 0..40 {
                let Some((e, p)) = cad.active_sketch().and_then(|sk| sketch_ops::crossed(sk, last, q).into_iter().next()) else { break };
                if !done {
                    cad.checkpoint();
                    done = true;
                }
                let Some(sk) = cad.active_sketch_mut() else { break };
                if !sketch_ops::trim(sk, e, p) {
                    break;
                }
                sk.solve();
            }
            if let Some(s) = &mut cad.sketch {
                s.ts.trim_path.push(q);
                s.ts.trim_done = done;
            }
            cad.selection.clear();
        } else if buttons.just_released(MouseButton::Left) && !ts.trim_path.is_empty() {
            // Without a way: a click, which trims what is under it.
            if let (1, Some(e)) = (ts.trim_path.len(), on) {
                trim_click(cad, e, q);
            }
            if let Some(s) = &mut cad.sketch {
                (s.ts.trim_path, s.ts.trim_done) = (vec![], false);
            }
        }
        return;
    }
    let Some(e) = on.filter(|_| pressed) else { return };
    match mode {
        TrimMode::Closest | TrimMode::Power => trim_click(cad, e, q),
        TrimMode::Corner => match ts.trim_first {
            None => {
                if let Some(s) = &mut cad.sketch {
                    s.ts.trim_first = Some((e, q));
                }
                cad.selection = vec![Sel::SkEntity(e)];
            }
            Some(first) => {
                if run_op(cad, |s| sketch_ops::trim_corner(s, first, (e, q)).map(|_| true)) {
                    if let Some(s) = &mut cad.sketch {
                        s.ts.trim_first = None;
                    }
                    cad.selection.clear();
                }
            }
        },
        TrimMode::Inside | TrimMode::Outside => {
            let mut b = ts.trim_bounds.clone();
            if b.len() < 2 {
                match b.iter().position(|x| *x == e) {
                    Some(i) => {
                        b.remove(i);
                    }
                    None => b.push(e),
                }
            } else {
                let pair = [b[0], b[1]];
                run_op(cad, |s| {
                    sketch_ops::trim_between(s, e, pair, mode == TrimMode::Inside)?;
                    s.solve();
                    Ok(true)
                });
            }
            cad.selection = b.iter().map(|e| Sel::SkEntity(*e)).collect();
            if let Some(s) = &mut cad.sketch {
                s.ts.trim_bounds = b;
            }
        }
    }
}

fn trim_click(cad: &mut Cad, e: usize, q: DVec2) {
    cad.checkpoint();
    if let Some(sk) = cad.active_sketch_mut() {
        sketch_ops::trim(sk, e, q);
        sk.solve();
    }
    cad.selection.clear();
}

/// Turn the points clicked with the Spline tool into a curve.
pub fn finish_spline(cad: &mut Cad, closed: bool) {
    let Some(sess) = &mut cad.sketch else { return };
    if sess.tool != SketchTool::Spline {
        return;
    }
    let ids: Vec<PointId> = std::mem::take(&mut sess.ts).clicks.into_iter().filter_map(|c| c.1).collect();
    if ids.len() < 2 {
        return;
    }
    if let Some(sk) = cad.active_sketch_mut() {
        sk.add_spline(ids, closed, false);
        sk.solve();
    }
}

/// Show what a tool that waits for OK has collected.
pub fn show_picks(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    let ts = &s.ts;
    let new: Vec<Sel> = match s.tool {
        SketchTool::Offset => {
            let Some(sk) = cad.active_sketch() else { return };
            let picks: Vec<usize> = ts.offset_picks.iter().copied().filter(|e| !sk.entities[*e].deleted).collect();
            let mut all: Vec<usize> = vec![];
            for e in picks {
                let whole = if cad.offset_chain { sketch_ops::chain(sk, e).0.into_iter().map(|c| c.0).collect() } else { vec![e] };
                all.extend(whole.into_iter().filter(|x| !all.contains(x)).collect::<Vec<_>>());
            }
            all.into_iter().map(Sel::SkEntity).chain(ts.offset_shapes.iter().copied()).chain(ts.offset_edges.iter().map(|e| Sel::Edge(*e))).collect()
        }
        SketchTool::Fillet | SketchTool::Chamfer => {
            let mut all: Vec<Sel> = ts.dim_picks.clone();
            for e in ts.corners.iter().flat_map(|c| [c.0, c.1]).map(Sel::SkEntity) {
                if !all.contains(&e) {
                    all.push(e);
                }
            }
            all
        }
        SketchTool::Convert => ts.convert.clone(),
        _ => return,
    };
    cad.selection = new;
}

/// The corners where two of these lines meet.
fn corners_of(sk: &Sketch, ents: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for p in ents.iter().flat_map(|e| sk.entity_points(*e)) {
        if let Some((a, b)) = sketch_ops::corner_lines(sk, p).filter(|c| ents.contains(&c.0) && ents.contains(&c.1)) {
            if !out.contains(&(a, b)) && !out.contains(&(b, a)) {
                out.push((a, b));
            }
        }
    }
    out
}

fn toggle_corner(cad: &mut Cad, (a, b): (usize, usize)) {
    let Some(s) = &mut cad.sketch else { return };
    let n = s.ts.corners.len();
    s.ts.corners.retain(|c| *c != (a, b) && *c != (b, a));
    if s.ts.corners.len() == n {
        s.ts.corners.push((a, b));
    }
}

/// Start a tool that waits for OK with what was selected before it.
pub fn take_selection(cad: &mut Cad, picked: &[Sel]) {
    let Some(sk) = cad.active_sketch() else { return };
    let own = |e: &usize| sk.entities[*e].reference.is_none() && !matches!(sk.entities[*e].kind, EntityKind::Point { .. });
    let ents: Vec<usize> = picked.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).filter(own).collect();
    let corners: Vec<(usize, usize)> = picked.iter().filter_map(|s| if let Sel::SkPoint(p) = s { sketch_ops::corner_lines(sk, *p) } else { None }).collect();
    let lines = |e: &usize| sk.line_points(*e).is_some();
    let pair = match ents[..] {
        [a, b] if lines(&a) && lines(&b) => Some((a, b)),
        _ => None,
    };
    // A whole contour, or more lines: where they meet.
    let met = if ents.len() > 2 { corners_of(sk, &ents) } else { vec![] };
    let normal = cad.sketch.as_ref().map_or(DVec3::Z, |s| s.frame.normal());
    let flat = |f: &usize| cad.out.faces.get(*f).is_some_and(|f| f.planar && f.normal.dot(normal).abs() > 0.01);
    let faces: Vec<Sel> = picked.iter().copied().filter(|s| matches!(s, Sel::Face(f) if flat(f))).collect();
    // Model edges: selected in a sketch, they are in it as what stands for them.
    let edges: Vec<usize> = picked
        .iter()
        .filter_map(|s| match s {
            Sel::Edge(e) => Some(*e),
            Sel::SkEntity(e) => {
                let e = &sk.entities[*e];
                let from = e.converted.filter(|_| e.reference == Some(EdgeSpot::Edge))?;
                cad.out.edges.iter().position(|x| x.edge_ref() == from)
            }
            _ => None,
        })
        .collect();
    let all: Vec<Sel> = edges.iter().map(|e| Sel::Edge(*e)).chain(picked.iter().copied().filter(|s| matches!(s, Sel::Face(_)))).collect();
    let Some(s) = &mut cad.sketch else { return };
    match s.tool {
        SketchTool::Offset => {
            s.ts.offset_picks = ents;
            s.ts.offset_shapes = faces;
            s.ts.offset_edges = edges;
        }
        // What was selected first is converted right away.
        SketchTool::Convert if !all.is_empty() => {
            s.ts.convert = all;
            apply_convert(cad);
            return;
        }
        SketchTool::Fillet | SketchTool::Chamfer => {
            s.ts.corners.clear();
            for c in corners.into_iter().chain(pair).chain(met) {
                if !s.ts.corners.contains(&c) && !s.ts.corners.contains(&(c.1, c.0)) {
                    s.ts.corners.push(c);
                }
            }
        }
        _ => return,
    }
    show_picks(cad);
}

/// OK: do what the tool has collected. Then it is done.
pub fn apply_tool(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    let tool = s.tool;
    match tool {
        SketchTool::Offset => apply_offset(cad),
        SketchTool::Fillet | SketchTool::Chamfer => apply_corners(cad),
        SketchTool::Convert => apply_convert(cad),
        SketchTool::Mirror => apply_mirror(cad),
        // From/To goes on to the next point; the last click does it.
        SketchTool::Xform(Xform::Move | Xform::Copy) if cad.xform.from_to => {
            if cad.xform.pick == PatPick::Entities {
                cad.xform.pick = PatPick::From;
            }
            cad.set_status(if cad.xform.pick == PatPick::To { "Click where the start point goes." } else { "Click the point to move from." });
        }
        SketchTool::Xform(k) => apply_xform(cad, k),
        _ => {}
    }
}

fn finish_tool(cad: &mut Cad) {
    cad.selection.clear();
    if let Some(s) = &mut cad.sketch {
        s.tool = SketchTool::Select;
        s.ts = ToolState::default();
        s.drag = None;
    }
}

/// The chains to offset: an entity of each, and a place on the side to go to.
fn offset_groups(cad: &Cad, sk: &Sketch, ts: &ToolState) -> Vec<(usize, DVec2)> {
    let mut seen: Vec<usize> = vec![];
    let mut out = vec![];
    for &e in ts.offset_picks.iter().filter(|e| !sk.entities[**e].deleted) {
        if seen.contains(&e) {
            continue;
        }
        let allow = |i: usize| cad.offset_chain || ts.offset_picks.contains(&i);
        let (ch, closed) = sketch_ops::chain_in(sk, e, &allow);
        seen.extend(ch.iter().map(|c| c.0));
        let line = crate::scene::entity_polyline(sk, e);
        let side = ts.offset_side.unwrap_or_else(|| {
            let k = (line.len() / 2).max(1);
            let (Some(a), Some(b)) = (line.get(k - 1), line.get(k)) else { return DVec2::ZERO };
            let (mid, n) = ((*a + *b) / 2.0, (*b - *a).normalize_or(DVec2::X).perp());
            // Outwards, if there is an outside.
            let step = (a.distance(*b) * 0.01).max(1e-4);
            let poly: Vec<DVec2> = if closed {
                ch.iter()
                    .flat_map(|(i, fwd)| {
                        let mut p = crate::scene::entity_polyline(sk, *i);
                        if !fwd {
                            p.reverse();
                        }
                        p
                    })
                    .collect()
            } else {
                vec![]
            };
            let inside = poly.len() > 2 && mendy_document::profile::point_in_poly(mid + n * step, &poly);
            mid + n * step * if inside { -1.0 } else { 1.0 }
        });
        out.push((e, if ts.offset_flip { sketch_ops::other_side(sk, e, side) } else { side }));
    }
    out
}

/// May model faces and texts be picked? While sketch entities are offset, a
/// click beside them chooses the side instead.
fn offset_takes_shapes(cad: &Cad, ts: &ToolState) -> bool {
    cad.offset_silhouette || (ts.offset_picks.is_empty() && ts.offset_edges.is_empty())
}

/// Model edges picked for Offset: in the sketch as construction geometry
/// that follows the model (as Convert Entities makes it), and offset from
/// there, so that the offset follows the model too.
fn with_model_edges(cad: &Cad, sk: &Sketch, ts: &ToolState, frame: &Frame) -> (Sketch, ToolState) {
    let (mut sk, mut ts) = (sk.clone(), ts.clone());
    for e in ts.offset_edges.clone() {
        let Some(edge) = cad.out.edges.get(e) else { continue };
        let Ok(g) = sketch_ops::project_edge(&edge.fine, frame) else { continue };
        let r = edge.edge_ref();
        let have = sk.live_entities().find(|(_, x)| x.converted == Some(r) && !matches!(x.kind, EntityKind::Point { .. })).map(|x| x.0);
        let made = have.or_else(|| {
            let i = sketch_ops::add_converted(&mut sk, g, r)?;
            sk.entities[i].construction = true;
            Some(i)
        });
        if let Some(i) = made.filter(|i| !ts.offset_picks.contains(i)) {
            ts.offset_picks.push(i);
        }
    }
    (sk, ts)
}

/// A picked face or text as a shape in the sketch.
fn offset_shape(cad: &Cad, sk: &Sketch, frame: &Frame, pick: Sel) -> Option<silhouette::Shape> {
    match pick {
        Sel::Face(f) => {
            let f = cad.out.faces.get(f)?;
            let flat = |e: &usize| cad.out.edges.get(*e).map(|e| e.fine.iter().map(|p| frame.to_local(*p)).collect());
            Some(silhouette::join(f.edges.iter().filter_map(flat).collect()))
        }
        Sel::SkPoint(p) => {
            let loops: Vec<_> = sk.live_texts().filter(|(_, t)| sk.text_point(t) == p).flat_map(|(_, t)| sk.text_outlines(t)).collect();
            (!loops.is_empty()).then_some(silhouette::Shape { loops, open: vec![] })
        }
        _ => None,
    }
}

/// Offset what is picked, into `out`. Is it linked to the originals, and how
/// many outlines does the silhouette have?
fn offset_into(cad: &Cad, sk: &Sketch, ts: &ToolState, frame: &Frame, out: &mut Sketch) -> Result<(bool, usize), String> {
    let d = cad.offset_dist;
    if d <= 0.0 {
        return Err("Enter a positive offset distance.".into());
    }
    let allow = |i: usize| cad.offset_chain || ts.offset_picks.contains(&i);
    let groups = offset_groups(cad, sk, ts);
    let mut shapes: Vec<_> = ts.offset_shapes.iter().filter_map(|p| offset_shape(cad, sk, frame, *p)).collect();
    if groups.is_empty() && shapes.is_empty() {
        return Err("Click the entities or faces to offset.".into());
    }
    if cad.offset_silhouette {
        for (e, _) in groups {
            let line = |i: usize| match sk.entities[i].kind {
                EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => crate::scene::entity_polyline(sk, i),
                _ => silhouette::sample(sk, i),
            };
            shapes.push(silhouette::join(sketch_ops::chain_in(sk, e, &allow).0.into_iter().map(|c| line(c.0)).collect()));
        }
        let tol = silhouette::tolerance(&shapes);
        let loops = silhouette::silhouette(&shapes, d);
        if loops.is_empty() {
            return Err("There is no outline around these.".into());
        }
        loops.iter().for_each(|l| silhouette::draw(out, &silhouette::simplify(l, tol)));
        return Ok((true, loops.len()));
    }
    let mut linked = true;
    for (e, side) in groups {
        if cad.offset_both {
            let first = out.points.len();
            let mine = out.entities.len();
            linked &= silhouette::offset(out, e, d, side, &allow)?;
            linked &= silhouette::offset(out, e, d, sketch_ops::other_side(sk, e, side), &allow)?;
            if cad.offset_cap {
                // Only the chain itself, not what was just made beside it.
                silhouette::cap_ends(out, e, &|i| i < mine && allow(i), first, d, cad.offset_cap_arcs);
            }
            continue;
        }
        let (first, mine) = (out.points.len(), out.entities.len());
        linked &= silhouette::offset(out, e, d, side, &allow)?;
        if cad.offset_cap {
            silhouette::cap_one_side(out, e, &|i| i < mine && allow(i), first, d, cad.offset_cap_arcs);
        }
    }
    use silhouette::Side;
    for s in &shapes {
        let sides: &[Side] = match (cad.offset_both, ts.offset_flip) {
            (true, _) => &[Side::Out, Side::In],
            (false, false) => &[Side::Out],
            (false, true) => &[Side::In],
        };
        for side in sides {
            let loops = silhouette::plain(s, d, *side);
            if loops.is_empty() {
                return Err("The offset distance is too large.".into());
            }
            loops.iter().for_each(|l| silhouette::draw(out, l));
        }
        linked = false;
    }
    Ok((linked, 0))
}

/// What OK would make, as lines. Worked out only when something changes.
pub fn offset_preview(cad: &Cad, sk: &Sketch, sess: &SketchSession) -> std::rc::Rc<Vec<Vec<DVec2>>> {
    type Made = (String, std::rc::Rc<Vec<Vec<DVec2>>>);
    thread_local!(static LAST: std::cell::RefCell<Option<Made>> = const { std::cell::RefCell::new(None) });
    let ts = &sess.ts;
    if !ts.pending() {
        return Default::default();
    }
    let points: Vec<DVec2> = sk.points.iter().map(|p| p.pos).collect();
    let options = (cad.offset_dist, cad.offset_chain, cad.offset_both, cad.offset_silhouette, cad.offset_cap, cad.offset_cap_arcs, cad.out_version, sess.feature);
    let key = format!("{options:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}", ts.offset_picks, ts.offset_side, ts.offset_flip, ts.offset_shapes, ts.offset_edges, sk.texts, sk.entities.iter().map(|e| e.deleted).collect::<Vec<_>>()) + &format!("{points:?} {:?}", sess.frame);
    if let Some(v) = LAST.with_borrow(|l| l.as_ref().filter(|l| l.0 == key).map(|l| l.1.clone())) {
        return v;
    }
    let (sk, ts) = with_model_edges(cad, sk, ts, &sess.frame);
    let mut copy = sk.clone();
    let lines = match offset_into(cad, &sk, &ts, &sess.frame, &mut copy) {
        Ok(_) => (sk.entities.len()..copy.entities.len()).map(|i| crate::scene::entity_polyline(&copy, i)).filter(|p| p.len() > 1).collect(),
        Err(_) => vec![],
    };
    let v = std::rc::Rc::new(lines);
    LAST.set(Some((key, v.clone())));
    v
}

/// Make the offset as previewed.
pub fn apply_offset(cad: &mut Cad) {
    let (Some(s), Some(sk)) = (&cad.sketch, cad.active_sketch()) else { return };
    // On a copy: when one fails, none is made.
    let (sk, ts) = with_model_edges(cad, sk, &s.ts, &s.frame);
    let mut next = sk.clone();
    let (linked, outlines) = match offset_into(cad, &sk, &ts, &s.frame, &mut next) {
        Ok(r) => r,
        Err(e) => {
            cad.set_status(e);
            return;
        }
    };
    if !run_op(cad, |s| {
        *s = next;
        s.solve();
        Ok(true)
    }) {
        return;
    }
    finish_tool(cad);
    cad.set_status(match outlines {
        0 if linked => "".to_string(),
        0 => "Created, but without a driving relation to the original.".into(),
        1 => "Outer silhouette made: one outline.".into(),
        n => format!("Outer silhouette made: {n} separate outlines. A larger distance joins them."),
    });
}

/// Round or bevel one corner. `first` is the arc of the first one that was
/// rounded by the same command: it has the dimension, the others equal it.
pub fn corner(cad: &Cad, s: &mut Sketch, tool: SketchTool, (a, b): (usize, usize), first: &mut Option<usize>) -> Result<(), String> {
    match (tool, cad.chamfer_kind) {
        (SketchTool::Fillet, _) => sketch_ops::fillet_like(s, a, b, cad.fillet_radius, *first).inspect(|e| *first = first.or(Some(*e))),
        (_, 1) => sketch_ops::chamfer_angle(s, a, b, cad.chamfer_dist, cad.chamfer_angle),
        (_, 2) => sketch_ops::chamfer_with(s, a, b, cad.chamfer_dist, cad.chamfer_dist2),
        _ => sketch_ops::chamfer(s, a, b, cad.chamfer_dist),
    }
    .map(|_| ())
}

fn apply_corners(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    let (tool, list) = (s.tool, s.ts.corners.clone());
    if list.is_empty() {
        cad.set_status("Click corners, or two lines.");
        return;
    }
    let Some(mut next) = cad.active_sketch().cloned() else { return };
    let mut first = None;
    for c in &list {
        if let Err(e) = corner(cad, &mut next, tool, *c, &mut first) {
            cad.set_status(e);
            return;
        }
    }
    if run_op(cad, |s| {
        *s = next;
        Ok(true)
    }) {
        finish_tool(cad);
    }
}

fn apply_convert(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    let frame = s.frame;
    let mut edges: Vec<usize> = vec![];
    for x in &s.ts.convert {
        let more = match x {
            Sel::Edge(e) => vec![*e],
            Sel::Face(f) => cad.out.faces.get(*f).map_or(vec![], |f| f.edges.clone()),
            _ => vec![],
        };
        edges.extend(more.into_iter().filter(|e| !edges.contains(e)).collect::<Vec<_>>());
    }
    let shapes: Vec<_> = edges.iter().filter_map(|e| cad.out.edges.get(*e)).map(|e| (sketch_ops::project_edge(&e.fine, &frame), e.edge_ref())).collect();
    let mut others: Vec<sketch_ops::Projected> = vec![];
    for g in s.ts.ghost_convert.iter().filter_map(|i| cad.ghost.as_ref()?.edges.get(*i)).filter_map(|e| sketch_ops::project_edge(&e.fine, &frame).ok()) {
        // The two ends of a hole lie on each other in the sketch: once.
        if !others.iter().any(|o| sketch_ops::same_projected(o, &g)) {
            others.push(g);
        }
    }
    if shapes.is_empty() && others.is_empty() {
        cad.set_status("Click model edges, or faces for all of their edges.");
        return;
    }
    // A face converts whatever it can.
    let skipped = shapes.iter().filter(|s| s.0.is_err()).count();
    cad.checkpoint();
    let Some(sk) = cad.active_sketch_mut() else { return };
    let n = shapes.into_iter().filter_map(|(g, r)| sketch_ops::add_converted(sk, g.ok()?, r)).count();
    let n = n + others.len();
    for g in others {
        sketch_ops::add_fixed(sk, g);
    }
    sk.solve();
    if n == 0 {
        cad.undo.pop_back();
    }
    finish_tool(cad);
    cad.set_status(match (n, skipped) {
        (0, 0) => "Already converted.".to_string(),
        (n, 0) => format!("Converted {n} edge(s)."),
        (n, k) => format!("Converted {n} edge(s); {k} could not be converted (not straight or circular)."),
    });
}

/// Run an editing operation as one undoable step.
pub fn run_op(cad: &mut Cad, op: impl FnOnce(&mut Sketch) -> Result<bool, String>) -> bool {
    cad.checkpoint();
    match op(cad.active_sketch_mut().unwrap()) {
        Ok(linked) => {
            cad.set_status(if linked { "" } else { "Created, but without a driving relation (it would over-define the sketch)." });
            true
        }
        Err(e) => {
            cad.undo.pop_back();
            cad.set_status(e);
            false
        }
    }
}

/// Entities in a selection box. Dragged left to right it takes what lies
/// inside; right to left, whatever has a point inside.
fn box_pick(sk: &Sketch, frame: &Frame, vi: &ViewInfo, start: Vec2, end: Vec2) -> Vec<usize> {
    let r = Rect::from_corners(start, end);
    let inside = |p: DVec2| r.contains(vi.to_screen_d(frame.to_world(p)));
    let mut out = vec![];
    for (i, e) in sk.live_entities() {
        if e.reference.is_some() || matches!(e.kind, EntityKind::Point { .. }) {
            continue;
        }
        let pts: Vec<DVec2> = match e.kind {
            EntityKind::Circle { center, radius } => (0..8).map(|k| sk.p(center) + DVec2::from_angle(k as f64 * std::f64::consts::FRAC_PI_4) * radius).collect(),
            _ => sk.entity_points(i).into_iter().map(|p| sk.p(p)).collect(),
        };
        let hit = if end.x >= start.x { pts.iter().all(|p| inside(*p)) } else { pts.iter().any(|p| inside(*p)) };
        if hit {
            out.push(i);
        }
    }
    out
}

/// Select a plane (or the plane of a face) as the line where it crosses the
/// sketch, so relations can refer to it.
pub fn pick_plane_reference(cad: &mut Cad, plane: PlaneRef, additive: bool) {
    let Some(sess) = &cad.sketch else { return };
    let (frame, tool, axis) = (sess.frame, sess.tool, sess.ts.mirror_pick_axis);
    let Some(pf) = cad.plane_ref_frame(&plane) else { return };
    let Some(e) = cad.active_sketch_mut().and_then(|s| sketch_ops::add_plane_reference(s, plane, &pf, &frame)) else {
        cad.set_status("That plane is parallel to the sketch, so they do not cross.");
        return;
    };
    if tool == SketchTool::Mirror && axis {
        cad.sketch.as_mut().unwrap().ts.mirror_axis = Some(e);
        mirror_selection(cad);
    } else if tool == SketchTool::Select {
        cad.toggle_select(Sel::SkEntity(e), additive);
    }
}

/// Where each copy goes. For Move, Rotate and Scale there is one placement.
/// Pattern instances that are skipped are left out.
pub fn xform_placements(kind: Xform, p: &XformParams, sk: &Sketch) -> Vec<sketch_ops::Placement> {
    let still = sketch_ops::Placement { center: p.center, angle: 0.0, scale: 1.0, shift: DVec2::ZERO };
    let n = p.count.clamp(1, 500);
    match kind {
        Xform::Move => vec![sketch_ops::Placement { shift: p.shift, ..still }],
        Xform::Rotate => vec![sketch_ops::Placement { angle: p.angle_deg.to_radians(), ..still }],
        Xform::Scale => vec![sketch_ops::Placement { scale: p.scale, ..still }],
        Xform::Copy => (1..=n).map(|i| sketch_ops::Placement { shift: p.shift * i as f64, ..still }).collect(),
        Xform::Linear | Xform::Circular => pattern_cells(kind, p, sk).into_iter().filter(|(c, _)| !p.skip.contains(c)).map(|x| x.1).collect(),
    }
}

/// The way one direction of a linear pattern goes: along its line, if it
/// has one, else at its angle.
pub fn pattern_dir(sk: &Sketch, d: &PatternDir) -> DVec2 {
    let along = d.line.filter(|e| sk.entities.get(*e).is_some_and(|x| !x.deleted)).and_then(|e| sk.line_points(e)).and_then(|(a, b)| (sk.p(b) - sk.p(a)).try_normalize());
    let u = along.unwrap_or_else(|| DVec2::from_angle(d.angle_deg.to_radians()));
    if d.reverse { -u } else { u }
}

/// The center a circular pattern turns about.
pub fn pattern_center(sk: &Sketch, p: &XformParams) -> DVec2 {
    p.center_point.filter(|q| sk.points.get(*q).is_some_and(|x| !x.deleted)).map_or(p.center, |q| sk.p(q))
}

/// Every instance of a pattern but the seed, skipped ones too: its cell
/// (column, row) and where it goes.
pub fn pattern_cells(kind: Xform, p: &XformParams, sk: &Sketch) -> Vec<((u32, u32), sketch_ops::Placement)> {
    let still = sketch_ops::Placement { center: pattern_center(sk, p), angle: 0.0, scale: 1.0, shift: DVec2::ZERO };
    match kind {
        Xform::Linear => {
            let [a, b] = p.dirs;
            let (u, v) = (pattern_dir(sk, &a), pattern_dir(sk, &b));
            let rows = if p.dir2_on { b.count.max(1) } else { 1 };
            let mut out = vec![];
            for j in 0..rows {
                for i in 0..a.count.max(1) {
                    if (i, j) != (0, 0) && out.len() < 500 {
                        out.push(((i, j), sketch_ops::Placement { shift: u * a.spacing * i as f64 + v * b.spacing * j as f64, ..still }));
                    }
                }
            }
            out
        }
        Xform::Circular => {
            let n = p.count.clamp(1, 500);
            let full = (p.angle_deg.abs() - 360.0).abs() < 1e-9;
            // Equal spacing shares the angle out; else it is the step.
            let step = if !p.equal { p.angle_deg.to_radians() } else if full { p.angle_deg.to_radians() / n as f64 } else { p.angle_deg.to_radians() / (n.max(2) - 1) as f64 };
            let sign = if p.reverse { -1.0 } else { 1.0 };
            (1..n).map(|i| ((i, 0), sketch_ops::Placement { angle: sign * step * i as f64, ..still })).collect()
        }
        _ => vec![],
    }
}

/// A point that stands for the seed entities: the middle of their points.
pub fn seed_point(sk: &Sketch, list: &[usize]) -> Option<DVec2> {
    let pts: Vec<DVec2> = list.iter().filter(|e| sk.entities.get(**e).is_some_and(|x| !x.deleted)).flat_map(|e| sk.entity_points(*e)).map(|q| sk.p(q)).collect();
    (!pts.is_empty()).then(|| pts.iter().sum::<DVec2>() / pts.len() as f64)
}

/// Start a move/copy tool with what is selected.
pub fn start_xform(cad: &mut Cad, kind: Xform) {
    let Some(sk) = cad.active_sketch() else { return };
    let list: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).filter(|e| sk.entities[*e].reference.is_none()).collect();
    finish_spline(cad, false);
    // Sensible starting values for each tool; distances start at zero, as
    // in SolidWorks.
    match kind {
        Xform::Move => cad.xform.shift = DVec2::ZERO,
        Xform::Copy => {
            cad.xform.count = 1;
            cad.xform.shift = DVec2::ZERO;
        }
        Xform::Circular => cad.xform.count = cad.xform.count.max(3),
        _ => {}
    }
    cad.xform.angle_deg = if kind == Xform::Rotate { 90.0 } else { 360.0 };
    cad.xform.skip.clear();
    cad.xform.pick = if cad.xform.from_to && matches!(kind, Xform::Move | Xform::Copy) && !list.is_empty() { PatPick::From } else { PatPick::Entities };
    cad.xform.base = None;
    cad.xform.center_point = None;
    cad.xform.dirs[0].line = None;
    cad.xform.dirs[1].line = None;
    let s = cad.sketch.as_mut().unwrap();
    s.tool = SketchTool::Xform(kind);
    s.modify = None;
    s.drag = None;
    s.ts = ToolState { mirror_list: list, ..Default::default() };
    cad.set_status("");
    mirror_selection(cad);
}

/// A click of From/To: the start point, then where it goes.
fn place_click(cad: &mut Cad, tool: SketchTool, at: DVec2) {
    let SketchTool::Xform(kind) = tool else { return };
    match (cad.xform.pick, cad.xform.base) {
        (PatPick::To, Some(base)) => {
            if at.distance(base) > 1e-9 {
                cad.xform.shift = at - base;
                apply_xform(cad, kind);
            }
        }
        _ => {
            cad.xform.base = Some(at);
            cad.xform.shift = DVec2::ZERO;
            cad.xform.pick = PatPick::To;
            cad.set_status("Click where the start point goes.");
        }
    }
}

pub fn apply_xform(cad: &mut Cad, kind: Xform) {
    let Some(sess) = &cad.sketch else { return };
    let picked = sess.ts.mirror_list.clone();
    let Some(sk) = cad.active_sketch() else { return };
    let list: Vec<usize> = picked.into_iter().filter(|e| !sk.entities[*e].deleted).collect();
    if list.is_empty() {
        cad.set_status("Select the entities first.");
        return;
    }
    let places = xform_placements(kind, &cad.xform, sk);
    if places.is_empty() {
        cad.set_status("There are no instances to make: add instances, or skip fewer.");
        return;
    }
    // Pattern copies follow the seed (and the center point they turn about).
    let center = if kind == Xform::Circular { cad.xform.center_point } else { None };
    let done = run_op(cad, |s| {
        if matches!(kind, Xform::Move | Xform::Rotate | Xform::Scale) {
            sketch_ops::transform(s, &list, &places[0])?;
        } else {
            for t in &places {
                if matches!(kind, Xform::Linear | Xform::Circular) {
                    sketch_ops::duplicate_linked(s, &list, t, center);
                } else {
                    sketch_ops::duplicate(s, &list, t);
                }
            }
            s.solve();
        }
        Ok(true)
    });
    if done {
        cad.selection.clear();
        cad.xform.base = None;
        cad.xform.pick = PatPick::Entities;
        if let Some(s) = &mut cad.sketch {
            s.tool = SketchTool::Select;
            s.ts = ToolState::default();
        }
    }
}

/// A click in the graphics area while a pattern box other than the
/// entities is active: the direction, the center or an instance to skip.
fn pattern_pick(cad: &mut Cad, kind: Xform, q: DVec2, px: f64, model: Option<usize>, frame: &Frame) {
    let Some(sk) = cad.active_sketch() else { return };
    let pick = cad.xform.pick;
    match pick {
        PatPick::Dir1 | PatPick::Dir2 => {
            let near = sk.live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).map(|(i, _)| (i, sk.distance_to_entity(i, q))).filter(|(_, d)| *d < px * 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
            let line = match (near, model) {
                (Some(e), _) => Some(e),
                (None, Some(m)) => {
                    let (edge, fine) = (cad.out.edges[m].edge_ref(), cad.out.edges[m].fine.clone());
                    match cad.active_sketch_mut().and_then(|s| sketch_ops::add_reference(s, EdgeSpot::Edge, edge, &fine, frame)) {
                        Some(RefHit::Entity(e)) => Some(e),
                        _ => None,
                    }
                }
                _ => None,
            };
            match line.filter(|e| cad.active_sketch().is_some_and(|s| s.line_points(*e).is_some())) {
                Some(e) => {
                    cad.xform.dirs[(pick == PatPick::Dir2) as usize].line = Some(e);
                    cad.xform.pick = PatPick::Entities;
                    cad.set_status("");
                }
                None => cad.set_status("Direction: click a line, a centerline or a straight model edge."),
            }
        }
        PatPick::Center => {
            // A point, or the center of a circle or an arc.
            let point = sk.points.iter().enumerate().filter(|(i, p)| !p.deleted && (*i == mendy_document::sketch::ORIGIN || sk.entities.iter().any(|e| !e.deleted && sk_has_point(sk, e, *i)))).map(|(i, p)| (i, p.pos.distance(q))).filter(|(_, d)| *d < px * 8.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
            let round = sk.live_entities().filter_map(|(i, e)| match e.kind {
                EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } if sk.distance_to_entity(i, q) < px * 7.0 => Some(center),
                _ => None,
            }).next();
            match point.or(round) {
                Some(p) => {
                    let at = sk.p(p);
                    cad.xform.center_point = Some(p);
                    cad.xform.center = at;
                    cad.xform.pick = PatPick::Entities;
                    cad.set_status("");
                }
                None => cad.set_status("Center: click a point, the origin, or a circle or an arc for its center."),
            }
        }
        PatPick::Skip => {
            let list = cad.sketch.as_ref().map(|s| s.ts.mirror_list.clone()).unwrap_or_default();
            let Some(seed) = seed_point(sk, &list) else { return };
            let hit = pattern_cells(kind, &cad.xform, sk).into_iter().map(|(c, t)| (c, t.apply(seed).distance(q))).filter(|x| x.1 < px * 10.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
            if let Some(c) = hit {
                let skip = &mut cad.xform.skip;
                if let Some(i) = skip.iter().position(|x| *x == c) {
                    skip.remove(i);
                } else {
                    skip.push(c);
                }
            }
        }
        PatPick::Entities | PatPick::From | PatPick::To => {}
    }
}

/// Is point `p` one of entity `e`'s?
fn sk_has_point(sk: &Sketch, e: &mendy_document::sketch::Entity, p: PointId) -> bool {
    match e.kind {
        EntityKind::Point { p: q } => q == p,
        EntityKind::Line { a, b } => a == p || b == p,
        EntityKind::Circle { center, .. } => center == p,
        EntityKind::Arc { center, start, end } => center == p || start == p || end == p,
        EntityKind::Ellipse { center, .. } => center == p,
        EntityKind::Spline { id } => sk.splines.get(id).is_some_and(|s| s.points.contains(&p)),
    }
}

/// Show the Mirror tool's picks as selected.
pub fn mirror_selection(cad: &mut Cad) {
    let Some(s) = &cad.sketch else { return };
    cad.selection = s.ts.mirror_list.iter().copied().chain(s.ts.mirror_axis).map(Sel::SkEntity).collect();
}

/// The Mirror Entities button. What is already selected fills the boxes.
pub fn mirror_selected(cad: &mut Cad) {
    let Some(sk) = cad.active_sketch() else { return };
    let ents: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).collect();
    let axes: Vec<usize> = ents.iter().copied().filter(|e| sk.entities[*e].construction && sk.line_points(*e).is_some()).collect();
    let axis = if axes.len() == 1 { Some(axes[0]) } else { None };
    let list: Vec<usize> = ents.into_iter().filter(|e| Some(*e) != axis).collect();
    finish_spline(cad, false);
    let s = cad.sketch.as_mut().unwrap();
    s.tool = SketchTool::Mirror;
    s.modify = None;
    s.drag = None;
    // Entities were picked beforehand: only the line is missing.
    s.ts = ToolState { mirror_pick_axis: !list.is_empty() && axis.is_none(), mirror_list: list, mirror_axis: axis, ..Default::default() };
    cad.set_status("");
    mirror_selection(cad);
}

pub fn apply_mirror(cad: &mut Cad) {
    let Some(sess) = &cad.sketch else { return };
    let (list, axis) = (sess.ts.mirror_list.clone(), sess.ts.mirror_axis);
    let Some(sk) = cad.active_sketch() else { return };
    let list: Vec<usize> = list.into_iter().filter(|e| !sk.entities[*e].deleted && Some(*e) != axis).collect();
    if list.is_empty() {
        cad.set_status("Select the entities to mirror.");
        return;
    }
    let Some(axis) = axis.filter(|a| !sk.entities[*a].deleted) else {
        cad.sketch.as_mut().unwrap().ts.mirror_pick_axis = true;
        cad.set_status("Mirror about: click a centerline, a line or a straight model edge.");
        return;
    };
    let first = sk.constraints.len();
    if run_op(cad, |s| sketch_ops::mirror(s, &list, axis).map(|_| true)) {
        if cad.active_sketch().is_some_and(|s| s.constraints[first..].iter().any(|c| c.deleted)) {
            cad.set_status("Mirrored. Some symmetric relations were left out because they would over-define the sketch.");
        }
        cad.selection.clear();
        if let Some(s) = &mut cad.sketch {
            s.tool = SketchTool::Select;
            s.ts = ToolState::default();
        }
    }
}

/// Build the dimension implied by the picked items and the label position.
pub fn dim_for(sk: &Sketch, picks: &[Sel], label: DVec2) -> Option<Constraint> {
    let line_pts = |e: usize| sk.line_points(e);
    let orient_for = |a: DVec2, b: DVec2| {
        let m = (a + b) * 0.5;
        let d = (b - a).abs();
        let off = (label - m).abs();
        if off.x > d.x * 0.5 && off.y < d.y * 0.5 {
            DistOrient::Vertical
        } else if off.y > d.y * 0.5 && off.x < d.x * 0.5 {
            DistOrient::Horizontal
        } else {
            DistOrient::Aligned
        }
    };
    let point_of = |s: &Sel| -> Option<PointId> {
        match s {
            Sel::SkPoint(p) => Some(*p),
            Sel::SkEntity(e) => match sk.entities[*e].kind {
                EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => Some(center),
                EntityKind::Point { p } => Some(p),
                _ => None,
            },
            _ => None,
        }
    };
    let c = match picks {
        [Sel::SkEntity(e)] => match sk.entities[*e].kind {
            EntityKind::Line { a, b } => {
                let o = orient_for(sk.p(a), sk.p(b));
                // A horizontal/vertical line keeps its aligned dimension.
                Constraint::Distance { a, b, value: 0.0, orient: o }
            }
            EntityKind::Circle { .. } => Constraint::Diameter { e: *e, value: 0.0 },
            EntityKind::Arc { .. } => Constraint::Radius { e: *e, value: 0.0 },
            EntityKind::Point { .. } | EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => return None,
        },
        [x, y] => {
            let lx = if let Sel::SkEntity(e) = x { line_pts(*e).map(|_| *e) } else { None };
            let ly = if let Sel::SkEntity(e) = y { line_pts(*e).map(|_| *e) } else { None };
            match (lx, ly) {
                (Some(l1), Some(l2)) => {
                    let u = sk.line_dir(l1)?.normalize_or_zero();
                    let v = sk.line_dir(l2)?.normalize_or_zero();
                    if u.perp_dot(v).abs() < 1e-3 {
                        let (p, _) = line_pts(l2)?;
                        Constraint::PointLineDistance { p, line: l1, value: 0.0 }
                    } else {
                        // Where the label is says which of the angles between
                        // the lines is meant: along both of them, or back
                        // along one.
                        let (a, _) = line_pts(l1)?;
                        let (c, _) = line_pts(l2)?;
                        let at = sk.p(a) + u * ((sk.p(c) - sk.p(a)).perp_dot(v) / u.perp_dot(v));
                        let to = label - at;
                        let flip = to.perp_dot(v) * u.perp_dot(to) < 0.0;
                        Constraint::Angle { l1, l2, value: 0.0, flip }
                    }
                }
                (Some(l), None) => Constraint::PointLineDistance { p: point_of(y)?, line: l, value: 0.0 },
                (None, Some(l)) => Constraint::PointLineDistance { p: point_of(x)?, line: l, value: 0.0 },
                (None, None) => {
                    // Two circles or arcs about the same center: the gap between them.
                    let round = |s: &Sel| match s {
                        Sel::SkEntity(e) if matches!(sk.entities[*e].kind, EntityKind::Circle { .. } | EntityKind::Arc { .. }) => Some((*e, sk.p(sk.center(*e)?), sk.radius(*e)?)),
                        _ => None,
                    };
                    if let (Some(u), Some(v)) = (round(x), round(y)) {
                        if u.1.distance(v.1) < 1e-6 * u.2.max(v.2).max(1.0) && (u.2 - v.2).abs() > 1e-9 {
                            let (small, big) = if u.2 < v.2 { (u, v) } else { (v, u) };
                            return Some(Constraint::Offset { items: vec![OffsetItem::Gap { src: small.0, dst: big.0, sign: 1.0 }], value: big.2 - small.2 });
                        }
                    }
                    let (a, b) = (point_of(x)?, point_of(y)?);
                    if a == b {
                        return None;
                    }
                    Constraint::Distance { a, b, value: 0.0, orient: orient_for(sk.p(a), sk.p(b)) }
                }
            }
        }
        _ => return None,
    };
    let mut c = c;
    let v = sk.measure(&c)?;
    match &mut c {
        Constraint::Distance { value, .. } | Constraint::PointLineDistance { value, .. } | Constraint::Diameter { value, .. } | Constraint::Radius { value, .. } | Constraint::Angle { value, .. } => *value = v,
        _ => {}
    }
    Some(c)
}

fn smart_dim(cad: &mut Cad, hover: Option<Sel>, q: DVec2, pressed: bool) {
    if !pressed {
        return;
    }
    let sess = cad.sketch.as_ref().unwrap();
    let picks = sess.ts.dim_picks.clone();
    let geom = matches!(hover, Some(Sel::SkEntity(_)) | Some(Sel::SkPoint(_)));
    if geom && picks.len() < 2 && !picks.contains(&hover.unwrap()) {
        let hv = hover.unwrap();
        let s = cad.sketch.as_mut().unwrap();
        s.ts.dim_picks.push(hv);
        cad.selection = s.ts.dim_picks.clone();
        return;
    }
    if picks.is_empty() {
        cad.selection.clear();
        return;
    }
    // Place the dimension.
    let sk = cad.active_sketch().unwrap();
    let Some(c) = dim_for(sk, &picks, q) else {
        cad.sketch.as_mut().unwrap().ts.dim_picks.clear();
        cad.selection.clear();
        return;
    };
    cad.checkpoint();
    let sk = cad.active_sketch_mut().unwrap();
    let before = sk.state();
    let id = sk.add_constraint(c, q);
    sk.solve();
    if sk.state() == DefinitionState::OverDefined && before != DefinitionState::OverDefined {
        // It can still measure.
        sk.constraints[id].driven = true;
        sk.solve();
        cad.set_status("This dimension would over-define the sketch, so it was made driven (reference).");
        cad.selection = vec![Sel::SkConstraint(id)];
    } else {
        // Stays selected after the Modify box closes, so Delete works.
        cad.selection = vec![Sel::SkConstraint(id)];
        if crate::prefs::get().input_value {
            open_modify(cad, id);
        }
    }
    let s = cad.sketch.as_mut().unwrap();
    s.ts.dim_picks.clear();
}

/// The equation inside what was typed into the Modify box. Accepts `=...`
/// and also `40=...`, when the old value was left in front.
pub fn equation_part(text: &str) -> Option<&str> {
    let (before, after) = text.split_once('=')?;
    let before = before.trim();
    (before.is_empty() || before.parse::<f64>().is_ok()).then(|| after.trim())
}

/// The value of dimension `from`, as the Modify box of dimension `to`
/// shows it: only an angle for an angle, a length for a length.
pub fn copied_value(sk: &Sketch, to: usize, from: usize) -> Option<String> {
    let angle = |c: usize| sk.constraints.get(c).map(|k| matches!(k.kind, Constraint::Angle { .. }));
    if angle(to)? != angle(from)? {
        return None;
    }
    let v = sk.constraints[from].kind.display_value()?;
    Some(if angle(from)? { crate::scene::fmt_num(v) } else { crate::units::now().exact(v) })
}

pub fn open_modify(cad: &mut Cad, c: usize) {
    let Some(sk) = cad.active_sketch() else { return };
    let Some(v) = sk.constraints.get(c).and_then(|k| k.kind.display_value()) else { return };
    if sk.constraints[c].driven {
        cad.set_status("A driven dimension only measures; it cannot be changed.");
        return;
    }
    let angle = sk.constraints[c].kind.clone();
    // A dimension with an equation opens with it.
    let link = dim_key(cad, c).and_then(|k| cad.doc.link(k)).map(|e| format!("={}", e.trim_start_matches('=')));
    let s = cad.sketch.as_mut().unwrap();
    s.modify = Some((c, link.unwrap_or_else(|| if matches!(angle, Constraint::Angle { .. }) { crate::scene::fmt_num(v) } else { crate::units::now().exact(v) })));
    s.drag = None;
    s.ts.press_screen = None;
    cad.modify_select_all = true;
}

/// Identity of a dimension of the active sketch, for equations.
pub fn dim_key(cad: &Cad, c: usize) -> Option<mendy_document::equation::DimKey> {
    let feature = cad.sketch.as_ref()?.feature;
    let index = mendy_document::equation::dim_number(cad.doc.sketch(feature)?, c)?;
    Some(mendy_document::equation::DimKey { feature, index })
}

/// Link a dimension to an equation typed as `=...` in the Modify box.
pub fn apply_equation(cad: &mut Cad, c: usize, expr: &str) -> bool {
    let Some(key) = dim_key(cad, c) else { return false };
    let before = cad.doc.clone();
    let known = cad.doc.apply_equations();
    cad.doc.set_link(key, expr);
    let errors = cad.doc.apply_equations();
    if let Some(e) = errors.iter().find(|e| !known.contains(*e)) {
        let msg = e.clone();
        cad.doc = before;
        cad.set_status(msg);
        return false;
    }
    let after = std::mem::replace(&mut cad.doc, before);
    cad.checkpoint();
    cad.doc = after;
    cad.eq_errors = errors;
    true
}

/// Apply a new value from the Modify box. Returns false if it fails.
pub fn apply_modify(cad: &mut Cad, c: usize, value: f64) -> bool {
    cad.checkpoint();
    // A plain number replaces any equation on this dimension.
    let links = cad.doc.links.clone();
    if let Some(k) = dim_key(cad, c) {
        cad.doc.set_link(k, "");
    }
    let sk = cad.active_sketch_mut().unwrap();
    let old = sk.constraints[c].kind.clone();
    let old_pts: Vec<_> = sk.points.iter().map(|p| p.pos).collect();
    sk.constraints[c].kind.set_display_value(value);
    if !sk.solve() && sk.state() == DefinitionState::OverDefined {
        sk.constraints[c].kind = old;
        for (p, pos) in sk.points.iter_mut().zip(old_pts) {
            p.pos = pos;
        }
        sk.solve();
        cad.undo.pop_back();
        cad.doc.links = links;
        cad.set_status("The sketch cannot be solved with that value.");
        return false;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn select_tool(cad: &mut Cad, hover: Option<Sel>, q: DVec2, cur: Vec2, pressed: bool, double: bool, additive: bool, buttons: &ButtonInput<MouseButton>, px: f64, vi: &ViewInfo) {
    let sess = cad.sketch.as_ref().unwrap().clone();
    if pressed {
        if double {
            if let Some(Sel::SkConstraint(c)) = hover {
                open_modify(cad, c);
                return;
            }
            // On a picture, away from the geometry: Sketch Picture again, as SolidWorks.
            if hover.is_none() {
                if let Some(i) = cad.active_sketch().and_then(|s| crate::picture_ui::picture_at(s, q)) {
                    cad.picture_edit = Some(i);
                    cad.sketch.as_mut().unwrap().drag = None;
                    return;
                }
            }
        }
        match hover {
            Some(h) => {
                if !cad.is_selected(h) || additive {
                    cad.toggle_select(h, additive);
                }
                let sk = cad.active_sketch().unwrap();
                let drag = match h {
                    Sel::SkPoint(p) => if sk.points[p].fixed { None } else { Some(DragState::Points { pts: vec![(p, sk.p(p))], grab: q, line: None }) },
                    Sel::SkEntity(e) => match sk.entities[e].kind {
                        _ if sk.entities[e].converted.is_some() || sk.entities[e].reference.is_some() => None,
                        EntityKind::Circle { .. } => Some(DragState::CircleRadius { e }),
                        kind => Some(DragState::Points { pts: sk.entity_points(e).into_iter().map(|p| (p, sk.p(p))).collect(), grab: q, line: matches!(kind, EntityKind::Line { .. }).then_some(e) }),
                    },
                    Sel::SkConstraint(c) => Some(DragState::Label { c, offset: sk.constraints[c].label - q }),
                    _ => None,
                };
                let s = cad.sketch.as_mut().unwrap();
                s.drag = drag;
                s.ts.press_screen = Some(cur);
            }
            None => {
                if !additive {
                    cad.selection.clear();
                }
                let s = cad.sketch.as_mut().unwrap();
                s.drag = Some(DragState::Box { start: cur });
                s.ts.press_screen = Some(cur);
            }
        }
        return;
    }
    let moved = sess.ts.press_screen.is_some_and(|p| p.distance(cur) > 3.0);
    if buttons.pressed(MouseButton::Left) && moved {
        let first_move = !sess.ts.chain_start.is_some_and(|x| x == usize::MAX);
        match &sess.drag {
            Some(DragState::Points { pts, grab, line }) => {
                if first_move {
                    cad.checkpoint();
                    cad.sketch.as_mut().unwrap().ts.chain_start = Some(usize::MAX);
                }
                let mut d = q - *grab;
                let found = drag_target(cad, vi, &sess.frame, pts, *line, &mut d, q, cur, px);
                // Fixed points stay; the others follow the mouse as far as the
                // relations let them.
                let sk = cad.active_sketch_mut().unwrap();
                let targets: Vec<_> = pts.iter().filter(|(p, _)| !sk.points[*p].fixed).map(|(p, o)| (*p, *o + d)).collect();
                if !targets.is_empty() {
                    sk.solve_with_drag(&targets);
                }
                // Keep the snap if the geometry got there; the relation does the rest.
                let sk = cad.active_sketch().unwrap();
                let close = if line.is_some() { 1e-3 } else { px * 8.0 };
                let reached = found.filter(|f| pts.iter().all(|(p, _)| f.gap(sk.p(*p)) < close));
                cad.drag_snap = reached.as_ref().map(|f| f.snap);
                cad.drag_mark = reached.as_ref().map(|f| sess.frame.to_world(f.mark));
                match cad.drag_snap {
                    Some(DragSnap::Model(e, _)) | Some(DragSnap::ModelCollinear(e)) => cad.hover = Some(Sel::Edge(e)),
                    Some(DragSnap::Entity(e)) | Some(DragSnap::Collinear(e)) | Some(DragSnap::Midpoint(e)) | Some(DragSnap::Quadrant(e, _)) => cad.hover = Some(Sel::SkEntity(e)),
                    _ => {}
                }
            }
            Some(DragState::CircleRadius { e }) => {
                if first_move {
                    cad.checkpoint();
                    cad.sketch.as_mut().unwrap().ts.chain_start = Some(usize::MAX);
                }
                let e = *e;
                let found = circle_target(cad, vi, &sess.frame, e, q, cur, px);
                cad.drag_snap = found.map(|f| f.0);
                cad.drag_mark = found.map(|f| sess.frame.to_world(f.2));
                let radius = found.map(|f| f.1);
                let sk = cad.active_sketch_mut().unwrap();
                if let (EntityKind::Circle { center, .. }, None) = (sk.entities[e].kind, sk.entities[e].converted) {
                    let old = sk.entities[e].kind;
                    let r = radius.unwrap_or(sk.p(center).distance(q));
                    sk.entities[e].kind = EntityKind::Circle { center, radius: r };
                    if !sk.solve() {
                        sk.entities[e].kind = old;
                        sk.solve();
                    }
                }
            }
            Some(DragState::Label { c, offset }) => {
                if first_move {
                    cad.checkpoint();
                    cad.sketch.as_mut().unwrap().ts.chain_start = Some(usize::MAX);
                }
                let (c, off) = (*c, *offset);
                let sk = cad.active_sketch_mut().unwrap();
                sk.constraints[c].label = q + off;
            }
            _ => {}
        }
        return;
    }
    if buttons.just_released(MouseButton::Left) {
        if let Some(DragState::Box { start }) = sess.drag {
            if moved {
                let r = Rect::from_corners(start, cur);
                let sk = cad.active_sketch().unwrap();
                let frame = sess.frame;
                let mut picked = vec![];
                for (i, e) in sk.live_entities() {
                    let pts = sk.entity_points(i);
                    let inside = pts.iter().all(|p| r.contains(vi.to_screen_d(frame.to_world(sk.p(*p)))));
                    let circle_ok = match e.kind {
                        EntityKind::Circle { center, radius } => {
                            let c = vi.to_screen_d(frame.to_world(sk.p(center)));
                            let rr = (radius / px) as f32;
                            r.contains(c - Vec2::splat(rr)) && r.contains(c + Vec2::splat(rr))
                        }
                        _ => true,
                    };
                    if inside && circle_ok {
                        picked.push(Sel::SkEntity(i));
                    }
                }
                for p in picked {
                    if !cad.selection.contains(&p) {
                        cad.selection.push(p);
                    }
                }
            } else {
                // A click inside a closed contour selects the entities around it;
                // elsewhere, the face of the model there.
                let around = contour_at(cad.active_sketch().unwrap(), q, px);
                if around.is_empty() {
                    if let Some((f, _)) = crate::view::pick_face(cad, vi, cur) {
                        cad.toggle_select(Sel::Face(f), additive);
                    }
                }
                toggle_all(&mut cad.selection, &around.into_iter().map(Sel::SkEntity).collect::<Vec<_>>());
            }
        }
        let snap = cad.drag_snap.take();
        cad.drag_mark = None;
        match (snap, &sess.drag) {
            (Some(snap), Some(DragState::Points { pts, line, .. })) => drop_relation(cad, &sess.frame, snap, pts, *line),
            (Some(snap), Some(DragState::CircleRadius { e })) => drop_relation(cad, &sess.frame, snap, &[], Some(*e)),
            _ => {}
        }
        let s = cad.sketch.as_mut().unwrap();
        s.drag = None;
        s.ts.press_screen = None;
        s.ts.chain_start = None;
    }
}

/// A whole contour clicked: into the list, or out of it if it is in already.
fn toggle_all<T: PartialEq + Copy>(list: &mut Vec<T>, all: &[T]) {
    if all.iter().all(|e| list.contains(e)) {
        list.retain(|e| !all.contains(e));
    } else {
        for e in all {
            if !list.contains(e) {
                list.push(*e);
            }
        }
    }
}

/// A click inside a closed contour, for a tool that gathers entities: those
/// around it, but for references to the model.
fn own_contour_at(sk: &Sketch, q: DVec2, px: f64) -> Vec<usize> {
    contour_at(sk, q, px).into_iter().filter(|e| sk.entities[*e].reference.is_none()).collect()
}

/// The entities around the closed area `q` lies in (its outer boundary).
pub fn contour_at(sk: &Sketch, q: DVec2, px: f64) -> Vec<usize> {
    use mendy_document::profile::Seg;
    let Some(region) = mendy_document::profile::region_at(sk, q) else { return vec![] };
    let mut out = vec![];
    for seg in &region.outer {
        let probe = match seg {
            Seg::Line(a, b) => (*a + *b) * 0.5,
            Seg::Arc { mid, .. } => *mid,
            Seg::Circle { center, radius } => *center + DVec2::X * *radius,
            Seg::Spline { pts, .. } => pts[pts.len() / 2],
        };
        let near = sk
            .live_entities()
            .filter(|(_, e)| !e.construction && !matches!(e.kind, EntityKind::Point { .. }))
            .map(|(i, _)| (i, sk.distance_to_entity(i, probe)))
            .filter(|x| x.1 < px * 2.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((e, _)) = near {
            if !out.contains(&e) {
                out.push(e);
            }
        }
    }
    out
}

/// A place a dragged item can snap to.
struct DragFound {
    snap: DragSnap,
    mark: DVec2,
    /// Line the item must end up on; otherwise the point `mark`.
    on: Option<(DVec2, DVec2)>,
    /// Circle (center, radius) the item must end up on.
    round: Option<(DVec2, f64)>,
}

impl DragFound {
    fn gap(&self, p: DVec2) -> f64 {
        match (self.on, self.round) {
            (Some((a, b)), _) => mendy_document::sketch::point_line_distance(p, a, b).abs(),
            (_, Some((c, r))) => (p.distance(c) - r).abs(),
            _ => p.distance(self.mark),
        }
    }
}

/// Look for something to snap a drag to, and adjust the movement `d` to it.
#[allow(clippy::too_many_arguments)]
fn drag_target(cad: &Cad, vi: &ViewInfo, frame: &Frame, pts: &[(PointId, DVec2)], line: Option<usize>, d: &mut DVec2, q: DVec2, cur: Vec2, px: f64) -> Option<DragFound> {
    let sk = cad.active_sketch()?;
    let moving = |e: usize| sk.entity_points(e).iter().any(|p| pts.iter().any(|m| m.0 == *p));
    if let [(p, from)] = pts {
        let want = *from + *d;
        // Points joined to the dragged one through an entity move with it.
        let mut mates: Vec<PointId> = sk.live_entities().filter(|(i, _)| moving(*i)).flat_map(|(i, _)| sk.entity_points(i)).collect();
        // So do the points already coincident with it.
        let mut same = vec![*p];
        let mut k = 0;
        while k < same.len() {
            for (_, c) in sk.live_constraints() {
                if let Constraint::Coincident(x, y) = c.kind {
                    for (x, y) in [(x, y), (y, x)] {
                        if x == same[k] && !same.contains(&y) {
                            same.push(y);
                        }
                    }
                }
            }
            k += 1;
        }
        mates.extend(same);
        let other = sk.points.iter().enumerate().filter(|(i, o)| i != p && !o.deleted && !mates.contains(i) && o.pos.distance(want) < px * 8.0).min_by(|a, b| a.1.pos.distance(want).total_cmp(&b.1.pos.distance(want)));
        // Then the middles of lines and the quadrants of circles and arcs.
        let tol = px * 8.0 * 0.8;
        let middle = || {
            sk.live_entities()
                .filter(|(i, _)| !moving(*i))
                .filter_map(|(i, e)| match e.kind {
                    EntityKind::Line { a, b } => Some((i, (sk.p(a) + sk.p(b)) * 0.5)),
                    _ => None,
                })
                .map(|(i, m)| (i, m, m.distance(want)))
                .filter(|x| x.2 < tol)
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(i, m, _)| DragFound { snap: DragSnap::Midpoint(i), mark: m, on: None, round: None })
        };
        let quadrant = || {
            sk.live_entities()
                .filter(|(i, _)| !moving(*i))
                .flat_map(|(i, _)| quadrants(sk, i).into_iter().map(move |(k, at)| (i, k, at)))
                .map(|(i, k, at)| (i, k, at, at.distance(want)))
                .filter(|x| x.3 < tol)
                .min_by(|a, b| a.3.total_cmp(&b.3))
                .map(|(i, k, at, _)| DragFound { snap: DragSnap::Quadrant(i, k), mark: at, on: None, round: None })
        };
        let found = if let Some((i, o)) = other {
            DragFound { snap: DragSnap::Point(i), mark: o.pos, on: None, round: None }
        } else if let Some(f) = middle().or_else(quadrant) {
            f
        } else {
            let on_model = |through: bool| {
                let m = crate::view::pick_model(cad, vi, cur, frame, through)?;
                let mut f = DragFound { snap: DragSnap::Model(m.edge, m.spot), mark: m.pos, on: None, round: None };
                if m.spot == EdgeSpot::Edge {
                    match sketch_ops::project_edge(&cad.out.edges[m.edge].fine, frame).ok()? {
                        sketch_ops::Projected::Line(a, b) => f.on = Some((a, b)),
                        sketch_ops::Projected::Circle(c, r) => f.round = Some((c, r)),
                        sketch_ops::Projected::Arc(c, a, _) => f.round = Some((c, a.distance(c))),
                        sketch_ops::Projected::Spline(..) => {}
                    }
                }
                Some(f)
            };
            let on_sketch = || {
                let (e, _) = sk
                    .live_entities()
                    .filter(|(i, e)| !moving(*i) && e.reference.is_none() && !matches!(e.kind, EntityKind::Point { .. } | EntityKind::Spline { .. } | EntityKind::Ellipse { .. }))
                    .map(|(i, _)| (i, sk.distance_to_entity(i, want)))
                    .filter(|x| x.1 < px * 8.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))?;
                let on = sk.line_points(e).map(|(a, b)| (sk.p(a), sk.p(b)));
                let round = sk.center(e).map(|c| sk.p(c)).zip(sk.radius(e));
                Some(DragFound { snap: DragSnap::Entity(e), mark: project_on(sk, e, want), on, round })
            };
            // What is seen first; edges behind the faces last.
            on_model(false).or_else(on_sketch).or_else(|| on_model(true))?
        };
        *d = found.mark - *from;
        return Some(found);
    }
    // A line dragged next to a parallel line or straight model edge.
    let (a, b) = sk.line_points(line?)?;
    let start = |p: PointId| pts.iter().find(|x| x.0 == p).map(|x| x.1);
    let (pa, pb) = (start(a)?, start(b)?);
    let u = (pb - pa).try_normalize()?;
    let mut lines: Vec<(DragSnap, DVec2, DVec2)> = vec![];
    for (i, e) in sk.live_entities() {
        if let (EntityKind::Line { a, b }, false, None) = (e.kind, moving(i), e.reference) {
            lines.push((DragSnap::Collinear(i), sk.p(a), sk.p(b)));
        }
    }
    for (i, e) in cad.out.edges.iter().enumerate() {
        if e.points.len() == 2 && !cad.body_hidden(e.solid) {
            lines.push((DragSnap::ModelCollinear(i), frame.to_local(e.points[0]), frame.to_local(e.points[1])));
        }
    }
    let mut best: Option<(f64, DragFound)> = None;
    for (snap, x, y) in lines {
        let Some(v) = (y - x).try_normalize() else { continue };
        if u.perp_dot(v).abs() > 1e-4 || mendy_document::sketch::segment_distance(q, x, y) > px * 25.0 {
            continue;
        }
        let gap = u.perp().dot(x - (pa + *d));
        if gap.abs() < px * 8.0 && best.as_ref().is_none_or(|b| gap.abs() < b.0.abs()) {
            best = Some((gap, DragFound { snap, mark: q + u.perp() * u.perp().dot(x - q), on: Some((x, y)), round: None }));
        }
    }
    let (gap, found) = best?;
    *d += u.perp() * gap;
    Some(found)
}

/// While a circle is resized: a point to pass through or a line to touch.
/// Returns the snap, the radius, and where to mark it.
fn circle_target(cad: &Cad, vi: &ViewInfo, frame: &Frame, e: usize, q: DVec2, cur: Vec2, px: f64) -> Option<(DragSnap, f64, DVec2)> {
    let sk = cad.active_sketch()?;
    let c = sk.center(e)?;
    let pc = sk.p(c);
    let point = sk.points.iter().enumerate().filter(|(i, p)| *i != c && !p.deleted && p.pos.distance(q) < px * 8.0).min_by(|a, b| a.1.pos.distance(q).total_cmp(&b.1.pos.distance(q)));
    if let Some((i, p)) = point {
        return Some((DragSnap::Through(i), p.pos.distance(pc), p.pos));
    }
    let touch = |a: DVec2, b: DVec2| {
        let d = mendy_document::sketch::point_line_distance(pc, a, b).abs();
        let u = (b - a).normalize_or(DVec2::X);
        let foot = a + u * (pc - a).dot(u);
        ((pc.distance(q) - d).abs() < px * 8.0 && d > 1e-6).then_some((d, foot))
    };
    for (i, ent) in sk.live_entities() {
        if let (EntityKind::Line { a, b }, None) = (ent.kind, ent.reference) {
            if mendy_document::sketch::segment_distance(q, sk.p(a), sk.p(b)) < px * 8.0 {
                if let Some((d, foot)) = touch(sk.p(a), sk.p(b)) {
                    return Some((DragSnap::Tangent(i), d, foot));
                }
            }
        }
    }
    let m = crate::view::pick_model(cad, vi, cur, frame, true)?;
    if m.spot != EdgeSpot::Edge {
        return Some((DragSnap::ModelThrough(m.edge, m.spot), m.pos.distance(pc), m.pos));
    }
    match sketch_ops::project_edge(&cad.out.edges[m.edge].fine, frame).ok()? {
        sketch_ops::Projected::Line(a, b) => touch(a, b).map(|(d, foot)| (DragSnap::ModelTangent(m.edge), d, foot)),
        _ => None,
    }
}

/// Add the relation for a drag that was dropped on something.
fn drop_relation(cad: &mut Cad, frame: &Frame, snap: DragSnap, pts: &[(PointId, DVec2)], line: Option<usize>) {
    // Model geometry becomes reference geometry first.
    let model = match snap {
        DragSnap::Model(e, spot) => Some((e, spot)),
        DragSnap::ModelCollinear(e) | DragSnap::ModelTangent(e) => Some((e, EdgeSpot::Edge)),
        DragSnap::ModelThrough(e, spot) => Some((e, spot)),
        _ => None,
    };
    let made = model.and_then(|(e, spot)| {
        let (edge, fine) = {
            let x = cad.out.edges.get(e)?;
            (x.edge_ref(), x.fine.clone())
        };
        sketch_ops::add_reference(cad.active_sketch_mut()?, spot, edge, &fine, frame)
    });
    let Some(sk) = cad.active_sketch_mut() else { return };
    // On a quadrant: on the circle, and level with its center.
    if let (DragSnap::Quadrant(e, k), Some(p)) = (snap, pts.first().map(|x| x.0)) {
        let center = match sk.entities[e].kind {
            EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => center,
            _ => return,
        };
        let level = if k % 2 == 0 { Constraint::HorizontalPoints(center, p) } else { Constraint::VerticalPoints(center, p) };
        let mut ok = true;
        for c in [Constraint::PointOnCircle(p, e), level] {
            if !sk.live_constraints().any(|(_, x)| x.kind == c) {
                ok &= add_checked(sk, c);
            }
        }
        cad.set_status(if ok { "Quadrant point: On Circle and level with the center." } else { "Not all of the quadrant relations fit the other relations and dimensions." });
        return;
    }
    let on = |sk: &Sketch, p: PointId, e: usize| if sk.line_points(e).is_some() { Constraint::PointOnLine(p, e) } else { Constraint::PointOnCircle(p, e) };
    let c = match (snap, made, line, pts.first().map(|x| x.0)) {
        (DragSnap::Point(o), _, _, Some(p)) => Constraint::Coincident(p, o),
        (DragSnap::Entity(e), _, _, Some(p)) => on(sk, p, e),
        (DragSnap::Midpoint(e), _, _, Some(p)) => Constraint::Midpoint(p, e),
        (DragSnap::Model(..), Some(RefHit::Point(o)), _, Some(p)) => Constraint::Coincident(p, o),
        (DragSnap::Model(..), Some(RefHit::Entity(e)), _, Some(p)) => on(sk, p, e),
        // For a circle, `line` is the circle itself.
        (DragSnap::Through(o), _, Some(c), _) => Constraint::PointOnCircle(o, c),
        (DragSnap::ModelThrough(..), Some(RefHit::Point(o)), Some(c), _) => Constraint::PointOnCircle(o, c),
        (DragSnap::Tangent(l), _, Some(c), _) => Constraint::Tangent(l, c),
        (DragSnap::ModelTangent(_), Some(RefHit::Entity(l)), Some(c), _) => Constraint::Tangent(l, c),
        (DragSnap::Collinear(e), _, Some(l), _) => Constraint::Collinear(e, l),
        (DragSnap::ModelCollinear(_), Some(RefHit::Entity(e)), Some(l), _) => Constraint::Collinear(e, l),
        _ => return,
    };
    let name = c.name();
    let known = sk.live_constraints().any(|(_, x)| x.kind == c);
    if !known {
        let ok = add_checked(sk, c);
        cad.set_status(if ok { format!("{name} relation added.") } else { format!("No {name} relation: the other relations and dimensions do not allow it.") });
    }
}

/// Lengths of the lines, radii of the round ones, by entity.
fn sizes(sk: &Sketch) -> Vec<(usize, f64)> {
    sk.live_entities().filter_map(|(i, _)| Some((i, sk.line_points(i).map(|(a, b)| sk.p(a).distance(sk.p(b))).or_else(|| sk.radius(i))?))).collect()
}

/// Add a relation unless it fights those there are: it cannot be met, it
/// would shrink something to nothing, or it gives what a dimension gives.
/// One that only says again what holds is fine.
pub fn add_checked(sk: &mut Sketch, c: Constraint) -> bool {
    let before = sk.clone();
    let was_over = before.state() == DefinitionState::OverDefined;
    let was = sizes(&before);
    // Added, and whether it says anything new.
    let attempt = |sk: &mut Sketch, c: Constraint| {
        let id = sk.add_constraint(c, DVec2::ZERO);
        sk.solve();
        let gone = || sizes(sk).iter().zip(&was).any(|(now, then)| now.1.is_nan() || then.1 > 1e-6 && now.1 < 1e-3 * then.1);
        let ok = (was_over || sk.state() != DefinitionState::OverDefined) && !gone();
        ok.then(|| !sk.report.repeated.contains(&id))
    };
    let first = attempt(sk, c.clone());
    if first == Some(true) {
        return true;
    }
    let said_again = first.map(|_| sk.clone());
    *sk = before.clone();
    // A point that slides on a line, now to be held at its middle or at
    // another point of it: that it lies on the line follows. The new
    // relation takes the place of that one.
    let ends: Vec<PointId> = match c {
        Constraint::Midpoint(p, _) => vec![p],
        Constraint::Coincident(p, q) => vec![p, q],
        _ => vec![],
    };
    let slides: Vec<usize> = sk.live_constraints().filter(|(_, x)| matches!(x.kind, Constraint::PointOnLine(p, _) | Constraint::PointOnCircle(p, _) if ends.contains(&p))).map(|(i, _)| i).collect();
    for i in slides {
        let kind = sk.constraints[i].kind.clone();
        sk.delete_constraint(i);
        let still = |sk: &Sketch| match kind {
            Constraint::PointOnLine(p, e) => sk.line_points(e).is_some_and(|(a, b)| mendy_document::sketch::point_line_distance(sk.p(p), sk.p(a), sk.p(b)).abs() < 1e-6),
            Constraint::PointOnCircle(p, e) => sk.center(e).zip(sk.radius(e)).is_some_and(|(m, r)| (sk.p(p).distance(sk.p(m)) - r).abs() < 1e-6),
            _ => false,
        };
        if attempt(sk, c.clone()) == Some(true) && still(sk) {
            return true;
        }
        *sk = before.clone();
    }
    if let Some(with) = said_again {
        *sk = with;
        return true;
    }
    sk.solve();
    false
}

/// Whether the sketch has this relation, said either way around.
fn has_relation(sk: &Sketch, c: &Constraint) -> bool {
    let of = |c: &Constraint| {
        let (mut p, mut e) = (c.points(), c.entities());
        p.sort_unstable();
        e.sort_unstable();
        (c.name(), p, e)
    };
    // The middle of two points is not the same point for each of them.
    let turned = !matches!(c, Constraint::Between(..) | Constraint::FixPoint(..));
    !c.is_dimension() && sk.live_constraints().any(|(_, x)| x.kind == *c || turned && !x.kind.is_dimension() && of(&x.kind) == of(c))
}

pub fn delete_selection(cad: &mut Cad) {
    if cad.sketch.is_none() {
        return;
    }
    cad.checkpoint();
    let sel = std::mem::take(&mut cad.selection);
    let sk = cad.active_sketch_mut().unwrap();
    for s in sel {
        match s {
            Sel::SkEntity(e) => sk.delete_entity(e),
            Sel::SkConstraint(c) => sk.delete_constraint(c),
            Sel::SkPoint(p) => {
                // Delete entities using the point (except the origin).
                if p != mendy_document::sketch::ORIGIN {
                    let users: Vec<_> = sk.live_entities().filter(|(i, _)| sk.entity_points(*i).contains(&p)).map(|(i, _)| i).collect();
                    for e in users {
                        sk.delete_entity(e);
                    }
                }
            }
            _ => {}
        }
    }
    sk.solve();
}

/// Relations that can be added for the current sketch selection. A circle
/// picked at a quadrant gives its point: those of the circle are there too.
pub fn available_relations(sk: &Sketch, sel: &[Sel]) -> Vec<(&'static str, Vec<Constraint>)> {
    let mut out = relations_of(sk, sel);
    let round = |s: &Sel| {
        let Sel::SkPoint(p) = s else { return None };
        let held = |e: usize| is_quadrant_helper(sk, e) == Some(*p);
        sk.live_entities().find(|(i, _)| held(*i))?;
        sk.live_constraints().find_map(|(_, c)| match c.kind {
            Constraint::PointOnCircle(q, e) if q == *p => Some(Sel::SkEntity(e)),
            _ => None,
        })
    };
    if sel.len() > 1 && sel.iter().any(|s| round(s).is_some()) {
        let mut circles: Vec<Sel> = vec![];
        for s in sel.iter().map(|s| round(s).unwrap_or(*s)) {
            if !circles.contains(&s) {
                circles.push(s);
            }
        }
        for (name, cs) in relations_of(sk, &circles) {
            if matches!(name, "Equal" | "Concentric" | "Tangent" | "Coradial" | "Symmetric") {
                out.retain(|x| x.0 != name);
                out.push((name, cs));
            }
        }
    }
    out
}

fn relations_of(sk: &Sketch, sel: &[Sel]) -> Vec<(&'static str, Vec<Constraint>)> {
    let mut lines = vec![];
    let mut circles = vec![];
    let mut points = vec![];
    for s in sel {
        match s {
            Sel::SkEntity(e) => match sk.entities[*e].kind {
                EntityKind::Line { .. } => lines.push(*e),
                EntityKind::Circle { .. } | EntityKind::Arc { .. } => circles.push(*e),
                EntityKind::Point { p } => points.push(p),
                EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => {}
            },
            Sel::SkPoint(p) => points.push(*p),
            _ => {}
        }
    }
    // One point picked as itself and as the end of something is one point.
    let mut met = std::collections::HashSet::new();
    points.retain(|p| met.insert(*p));
    let mut out: Vec<(&'static str, Vec<Constraint>)> = vec![];
    if !lines.is_empty() && circles.is_empty() && points.is_empty() {
        // Model edges cannot be turned.
        let own: Vec<usize> = lines.iter().copied().filter(|l| sk.entities[*l].converted.is_none() && sk.entities[*l].reference.is_none()).collect();
        if !own.is_empty() {
            out.push(("Horizontal", own.iter().map(|l| Constraint::Horizontal(*l)).collect()));
            out.push(("Vertical", own.iter().map(|l| Constraint::Vertical(*l)).collect()));
        }
        if lines.len() >= 2 {
            let f = lines[0];
            out.push(("Parallel", lines[1..].iter().map(|l| Constraint::Parallel(f, *l)).collect()));
            out.push(("Equal", lines[1..].iter().map(|l| Constraint::Equal(f, *l)).collect()));
            out.push(("Collinear", lines[1..].iter().map(|l| Constraint::Collinear(f, *l)).collect()));
        }
        if lines.len() == 2 {
            out.push(("Perpendicular", vec![Constraint::Perpendicular(lines[0], lines[1])]));
        }
    }
    if circles.len() >= 2 && lines.is_empty() && points.is_empty() {
        let f = circles[0];
        out.push(("Equal", circles[1..].iter().map(|c| Constraint::Equal(f, *c)).collect()));
        out.push(("Concentric", circles[1..].iter().map(|c| Constraint::Concentric(f, *c)).collect()));
        if circles.len() == 2 {
            out.push(("Tangent", vec![Constraint::Tangent(circles[0], circles[1])]));
        }
    }
    if lines.len() == 1 && circles.len() == 1 && points.is_empty() {
        out.push(("Tangent", vec![Constraint::Tangent(lines[0], circles[0])]));
    }
    if points.len() == 2 && lines.is_empty() && circles.is_empty() {
        out.push(("Coincident", vec![Constraint::Coincident(points[0], points[1])]));
        out.push(("Horizontal", vec![Constraint::HorizontalPoints(points[0], points[1])]));
        out.push(("Vertical", vec![Constraint::VerticalPoints(points[0], points[1])]));
    }
    if points.len() == 1 && lines.len() == 1 && circles.is_empty() {
        out.push(("Coincident", vec![Constraint::PointOnLine(points[0], lines[0])]));
        out.push(("Midpoint", vec![Constraint::Midpoint(points[0], lines[0])]));
    }
    if points.len() == 1 && circles.len() == 1 && lines.is_empty() {
        out.push(("Coincident", vec![Constraint::PointOnCircle(points[0], circles[0])]));
        if let Some(c) = sk.center(circles[0]) {
            out.push(("Concentric", vec![Constraint::Coincident(points[0], c)]));
        }
    }
    if !points.is_empty() && lines.is_empty() && circles.is_empty() {
        out.push(("Fix", points.iter().map(|p| Constraint::FixPoint(*p, sk.p(*p))).collect()));
    }
    if circles.len() >= 2 && lines.is_empty() && points.is_empty() {
        let f = circles[0];
        out.push(("Coradial", circles[1..].iter().flat_map(|c| [Constraint::Concentric(f, *c), Constraint::Equal(f, *c)]).collect()));
    }
    // Fix: the ends of lines, the centers of circles.
    let mut own: Vec<PointId> = lines.iter().flat_map(|l| sk.entity_points(*l)).chain(circles.iter().filter_map(|c| sk.center(*c))).filter(|p| !sk.points[*p].fixed).collect();
    own.sort();
    own.dedup();
    if !own.is_empty() && points.is_empty() {
        out.push(("Fix", own.into_iter().map(|p| Constraint::FixPoint(p, sk.p(p))).collect()));
    }
    // Symmetric: two alike things about a line.
    if points.len() == 2 && lines.len() == 1 && circles.is_empty() {
        out.push(("Symmetric", vec![Constraint::Symmetric(points[0], points[1], lines[0])]));
    }
    let centerlines: Vec<usize> = lines.iter().copied().filter(|l| sk.entities[*l].construction || sk.entities[*l].plane.is_some()).collect();
    if let (3, [m], true, true) = (lines.len(), &centerlines[..], circles.is_empty(), points.is_empty()) {
        let two: Vec<usize> = lines.iter().copied().filter(|l| l != m).collect();
        if let (Some((a, b)), Some((c, d)), Some((o, e))) = (sk.line_points(two[0]), sk.line_points(two[1]), sk.line_points(*m)) {
            // Pair the ends that lie across from each other.
            let u = (sk.p(e) - sk.p(o)).normalize_or(DVec2::X);
            let image = |p: PointId| {
                let v = sk.p(p) - sk.p(o);
                sk.p(o) + u * (2.0 * v.dot(u)) - v
            };
            let (c, d) = if image(a).distance(sk.p(c)) <= image(a).distance(sk.p(d)) { (c, d) } else { (d, c) };
            out.push(("Symmetric", vec![Constraint::Symmetric(a, c, *m), Constraint::Symmetric(b, d, *m)]));
        }
    }
    if let ([l], [x, y], true) = (&lines[..], &circles[..], points.is_empty()) {
        if let (Some(a), Some(b)) = (sk.center(*x), sk.center(*y)) {
            out.push(("Symmetric", vec![Constraint::Symmetric(a, b, *l), Constraint::Equal(*x, *y)]));
        }
    }
    // A side or an end of each of two or more slots: as wide and as long.
    if points.is_empty() && lines.len() + circles.len() >= 2 {
        let all = sketch_ops::straight_slots(sk);
        let mut picked: Vec<&sketch_ops::StraightSlot> = vec![];
        let every = sel.iter().all(|s| {
            let Sel::SkEntity(e) = s else { return false };
            let Some(slot) = all.iter().find(|x| x.has(*e)) else { return false };
            if !picked.contains(&slot) {
                picked.push(slot);
            }
            true
        });
        if every && picked.len() >= 2 {
            let f = picked[0];
            out.push(("Equal Slots", picked[1..].iter().flat_map(|s| [Constraint::Equal(f.ends[0], s.ends[0]), Constraint::Equal(f.sides[0], s.sides[0])]).collect()));
        }
    }
    out
}

/// A point of the sketch and an edge, or a curve of another sketch, that goes
/// through the sketch plane or ends on it: the point, the edge (in
/// `out.edges`) and the nearest of its places there.
pub fn pierce_of(cad: &Cad, sel: &[Sel]) -> Option<(PointId, usize, EdgeSpot)> {
    let (p, e) = match sel {
        [Sel::SkPoint(p), Sel::SkEntity(e)] | [Sel::SkEntity(e), Sel::SkPoint(p)] => (*p, *e),
        _ => return None,
    };
    let sk = cad.active_sketch()?;
    let r = sk.entities.get(e)?.converted.filter(|_| !sk.points[p].fixed)?;
    let same = |x: &EdgeRef| x.mid.distance(r.mid) < 1e-6 && x.a.distance(r.a) + x.b.distance(r.b) < 1e-6;
    let i = cad.out.edges.iter().position(|x| same(&x.edge_ref()))?;
    let frame = cad.sketch.as_ref()?.frame;
    let fine = &cad.out.edges[i].fine;
    let on = |q: DVec3| (q - frame.origin).dot(frame.normal()).abs() < 1e-6;
    let mut at: Vec<(EdgeSpot, DVec3)> = sketch_ops::piercings(fine, &frame).into_iter().take(250).enumerate().map(|(k, q)| (EdgeSpot::Pierce(k as u8), q)).collect();
    if !fine.iter().all(|q| on(*q)) {
        at.extend([(EdgeSpot::Start, r.a), (EdgeSpot::End, r.b)].into_iter().filter(|(_, q)| on(*q)));
    }
    let far = |q: &DVec3| frame.to_local(*q).distance(sk.p(p));
    let spot = at.iter().min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))?.0;
    Some((p, i, spot))
}

/// Hold the point where the edge goes through the sketch plane.
pub fn add_pierce(cad: &mut Cad, (p, i, spot): (PointId, usize, EdgeSpot)) {
    let Some(frame) = cad.sketch.as_ref().map(|s| s.frame) else { return };
    let (edge, fine) = (cad.out.edges[i].edge_ref(), cad.out.edges[i].fine.clone());
    cad.checkpoint();
    let Some(sk) = cad.active_sketch_mut() else { return };
    let before = sk.clone();
    let ok = match sketch_ops::add_reference(sk, spot, edge, &fine, &frame) {
        Some(RefHit::Point(o)) => add_checked(sk, Constraint::Coincident(p, o)),
        _ => false,
    };
    if !ok {
        *sk = before;
        sk.solve();
        cad.undo.pop_back();
        cad.set_status("That relation would over-define the sketch: it fights the relations or dimensions there are (see Existing Relations).");
        cad.relation_note = Some((cad.status.clone(), cad.selection.clone()));
    }
}

pub fn add_relation(cad: &mut Cad, cs: Vec<Constraint>) {
    let sk = cad.active_sketch().unwrap();
    // Those there already are not added a second time.
    let cs: Vec<Constraint> = cs.into_iter().filter(|c| !has_relation(sk, c)).collect();
    if cs.is_empty() {
        cad.set_status("The selected items have that relation already (see Existing Relations).");
        cad.relation_note = Some((cad.status.clone(), cad.selection.clone()));
        return;
    }
    cad.checkpoint();
    let sk = cad.active_sketch_mut().unwrap();
    let before = sk.clone();
    if !cs.into_iter().all(|c| add_checked(sk, c)) {
        *sk = before;
        sk.solve();
        cad.undo.pop_back();
        cad.set_status("That relation would over-define the sketch: it fights the relations or dimensions there are (see Existing Relations).");
        // Shown under Add Relations too, while the same things are selected.
        cad.relation_note = Some((cad.status.clone(), cad.selection.clone()));
    }
}

#[cfg(test)]
mod quadrant_tests {
    use super::*;

    #[test]
    fn a_point_that_slides_on_a_line_can_go_to_its_middle() {
        let v = DVec2::new;
        // The line is held, as one of the model is; or free.
        for held in [true, false] {
            for by_point in [false, true] {
                let mut sk = Sketch::new();
                let (a, b) = (sk.add_point(v(-50.0, 20.0)), sk.add_point(v(50.0, 20.0)));
                let l = sk.add_line(a, b, false);
                (sk.points[a].fixed, sk.points[b].fixed) = (held, held);
                let (p, q) = (sk.add_point(v(-30.0, 20.0)), sk.add_point(v(-60.0, -40.0)));
                sk.add_line(p, q, true);
                assert!(add_checked(&mut sk, Constraint::PointOnLine(p, l)));
                let c = if by_point {
                    // Another point that is at the middle already.
                    let m = sk.add_point(v(0.0, 20.0));
                    sk.add_entity(EntityKind::Point { p: m }, true);
                    assert!(add_checked(&mut sk, Constraint::Midpoint(m, l)));
                    Constraint::Coincident(p, m)
                } else {
                    Constraint::Midpoint(p, l)
                };
                assert!(add_checked(&mut sk, c.clone()), "{held} {by_point}");
                let mid = (sk.p(a) + sk.p(b)) * 0.5;
                assert!(sk.p(p).distance(mid) < 1e-6 && sk.state() != DefinitionState::OverDefined);
                assert!(!sk.live_constraints().any(|(_, x)| matches!(x.kind, Constraint::PointOnLine(..))));
                // What cannot be is still refused, and nothing is changed.
                let n = sk.live_constraints().count();
                if held {
                    assert!(!add_checked(&mut sk, Constraint::Coincident(p, a)));
                    assert_eq!(sk.live_constraints().count(), n);
                }
            }
        }
    }

    fn circle() -> (Sketch, usize, PointId) {
        let mut sk = Sketch::new();
        let c = sk.add_point(DVec2::new(10.0, 5.0));
        let e = sk.add_entity(EntityKind::Circle { center: c, radius: 4.0 }, false);
        (sk, e, c)
    }

    #[test]
    fn circles_and_arcs_have_their_quadrants() {
        let (mut sk, e, c) = circle();
        let q = quadrants(&sk, e);
        assert_eq!(q.iter().map(|x| x.1).collect::<Vec<_>>(), vec![DVec2::new(14.0, 5.0), DVec2::new(10.0, 9.0), DVec2::new(6.0, 5.0), DVec2::new(10.0, 1.0)]);
        assert_eq!(quadrant_at(&sk, DVec2::new(10.2, 8.9), 0.5).map(|x| x.1), Some(1));
        // The center is no quadrant, nor is a place far from one.
        assert!(quadrant_at(&sk, DVec2::new(12.0, 7.0), 0.5).is_none());
        // A quarter arc from the right to the top has those two as ends, not as quadrants in between.
        let s = sk.add_point(DVec2::new(10.0 + 4.0 * 0.6, 5.0 - 4.0 * 0.8));
        let t = sk.add_point(DVec2::new(10.0 - 4.0 * 0.6, 5.0 + 4.0 * 0.8));
        let arc = sk.add_entity(EntityKind::Arc { center: c, start: s, end: t }, false);
        assert_eq!(quadrants(&sk, arc).iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1]);
    }

    #[test]
    fn a_picked_quadrant_stays_while_used() {
        let (mut sk, e, c) = circle();
        let p = quadrant_helper(&mut sk, e, 1, DVec2::new(10.0, 9.0));
        assert!(sk.p(p).distance(DVec2::new(10.0, 9.0)) < 1e-9);
        // It follows the circle.
        sk.add_constraint(Constraint::FixPoint(c, DVec2::new(10.0, 5.0)), DVec2::ZERO);
        sk.add_constraint(Constraint::Diameter { e, value: 12.0 }, DVec2::ZERO);
        sk.solve();
        assert!(sk.p(p).distance(DVec2::new(10.0, 11.0)) < 1e-6, "{}", sk.p(p));
        // Selected, it stays; once a dimension uses it, it stays too.
        assert!(!drop_unused_quadrants(&mut sk, |_, q| q == p));
        let o = sk.add_point(DVec2::new(0.0, 0.0));
        sk.add_entity(EntityKind::Point { p: o }, false);
        sk.add_constraint(Constraint::Distance { a: o, b: p, value: 12.0, orient: DistOrient::Vertical }, DVec2::ZERO);
        assert!(!drop_unused_quadrants(&mut sk, |_, _| false));
        // Unused, it goes.
        let q = quadrant_helper(&mut sk, e, 0, DVec2::new(16.0, 5.0));
        assert!(drop_unused_quadrants(&mut sk, |_, _| false));
        assert!(sk.points[q].deleted && !sk.points[p].deleted);
    }
}

#[cfg(test)]
mod inference_tests {
    use super::*;

    #[test]
    fn the_cursor_lines_up_with_sketch_and_woken_model_points() {
        let mut sk = Sketch::new();
        sk.add_point(DVec2::new(20.0, 30.0));
        // Near x = 20 of the sketch point: it lines up, and a line is shown.
        let (p, s, rel, inf) = snap(&sk, DVec2::new(20.03, 10.0), 0.01, None, false, None, None, &[]);
        assert_eq!((p, s, rel), (DVec2::new(20.0, 10.0), Snap::None, AutoRel::None));
        assert_eq!(inf, vec![(DVec2::new(20.0, 30.0), DVec2::new(20.0, 10.0))]);
        // A model vertex rested on counts too, and both ways make a crossing.
        let (p, _, _, inf) = snap(&sk, DVec2::new(20.04, -7.96), 0.01, None, false, None, None, &[DVec2::new(50.0, -8.0)]);
        assert_eq!(p, DVec2::new(20.0, -8.0));
        assert_eq!(inf.len(), 2);
        // Far from all of them: nothing.
        let (p, _, _, inf) = snap(&sk, DVec2::new(26.0, 12.0), 0.01, None, false, None, None, &[DVec2::new(50.0, -8.0)]);
        assert_eq!((p, inf.len()), (DVec2::new(26.0, 12.0), 0));
    }

    /// A slanted line from (0, 0) to (30, 40).
    fn slanted() -> (Sketch, DVec2) {
        let mut sk = Sketch::new();
        let (a, b) = (sk.add_point(DVec2::ZERO), sk.add_point(DVec2::new(30.0, 40.0)));
        sk.add_line(a, b, false);
        (sk, DVec2::new(0.6, 0.8))
    }

    #[test]
    fn the_cursor_follows_lines_along_and_square_to_an_end_rested_on() {
        let (sk, d) = slanted();
        let end = DVec2::new(30.0, 40.0);
        for dir in [d, d.perp()] {
            let at = end + dir * 20.0;
            let q = at + dir.perp() * 0.03;
            // Not rested on: free. Rested on: along the line.
            assert!(snap(&sk, q, 0.01, None, false, None, None, &[]).3.is_empty());
            let (p, s, rel, inf) = snap(&sk, q, 0.01, None, false, None, None, &[end]);
            assert!(p.distance(at) < 1e-9, "{p}");
            assert_eq!((s, rel, inf.len(), inf[0].0), (Snap::None, AutoRel::None, 1, end));
        }
        // Its middle too, once rested on.
        let (p, _, _, inf) = snap(&sk, DVec2::new(15.03, -9.0), 0.01, None, false, None, None, &[DVec2::new(15.0, 20.0)]);
        assert_eq!((p, inf.len()), (DVec2::new(15.0, -9.0), 1));
    }

    #[test]
    fn a_guide_stops_on_the_line_it_crosses() {
        let (mut sk, _) = slanted();
        sk.add_point(DVec2::new(9.0, -20.0));
        let (p, s, _, inf) = snap(&sk, DVec2::new(9.02, 12.0), 0.01, None, false, None, None, &[]);
        assert!(p.distance(DVec2::new(9.0, 12.0)) < 1e-9, "{p}");
        assert_eq!((s, inf.len()), (Snap::OnEntity(0), 1));
    }

    #[test]
    fn a_line_goes_on_square_to_the_last_one() {
        let (sk, d) = slanted();
        let end = DVec2::new(30.0, 40.0);
        let at = end + d.perp() * 10.0;
        let (p, _, rel, _) = snap(&sk, at + d * 0.2, 0.01, Some(end), true, None, Some(d), &[]);
        assert_eq!(rel, AutoRel::Perpendicular);
        assert!(p.distance(at) < 1e-9, "{p}");
        // Level wins over square.
        let (_, _, rel, _) = snap(&sk, end + DVec2::X * 10.0, 0.01, Some(end), true, None, Some(DVec2::new(0.02, 1.0).normalize()), &[]);
        assert_eq!(rel, AutoRel::Horizontal);
    }

    #[test]
    fn circles_picked_at_their_quadrants_can_be_made_equal() {
        let mut sk = Sketch::new();
        let mut e = vec![];
        for (x, r) in [(0.0, 4.0), (20.0, 6.0)] {
            let center = sk.add_point(DVec2::new(x, 0.0));
            e.push(sk.add_entity(EntityKind::Circle { center, radius: r }, false));
        }
        let p = quadrant_helper(&mut sk, e[0], 0, DVec2::new(4.0, 0.0));
        let q = quadrant_helper(&mut sk, e[1], 1, DVec2::new(20.0, 6.0));
        for sel in [[Sel::SkPoint(p), Sel::SkPoint(q)], [Sel::SkEntity(e[0]), Sel::SkPoint(q)], [Sel::SkEntity(e[0]), Sel::SkEntity(e[1])]] {
            let rels = available_relations(&sk, &sel);
            let eq = rels.iter().find(|x| x.0 == "Equal").expect("Equal");
            assert!(matches!(eq.1[..], [Constraint::Equal(a, b)] if (a, b) == (e[0], e[1])));
        }
    }

    #[test]
    fn two_slots_are_made_equal() {
        let mut sk = Sketch::new();
        for (y, l, r) in [(0.0, 30.0, 4.0), (40.0, 50.0, 7.0)] {
            let (a, b) = (sk.add_point(DVec2::new(0.0, y)), sk.add_point(DVec2::new(l, y)));
            sk.add_slot(a, b, r);
        }
        let slots = sketch_ops::straight_slots(&sk);
        assert_eq!(slots.len(), 2);
        // A side of one and an end of the other will do.
        let rels = available_relations(&sk, &[Sel::SkEntity(slots[0].sides[1]), Sel::SkEntity(slots[1].ends[0])]);
        let cs = rels.into_iter().find(|x| x.0 == "Equal Slots").expect("Equal Slots").1;
        for c in cs {
            assert!(add_checked(&mut sk, c));
        }
        let size = |s: &sketch_ops::StraightSlot| {
            let (a, b) = sk.line_points(s.sides[0]).unwrap();
            let EntityKind::Arc { center, start, .. } = sk.entities[s.ends[1]].kind else { panic!() };
            (sk.p(a).distance(sk.p(b)), sk.p(center).distance(sk.p(start)))
        };
        let (a, b) = (size(&slots[0]), size(&slots[1]));
        assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6, "{a:?} {b:?}");
        // Both sides of the same slot are not two slots.
        assert!(available_relations(&sk, &[Sel::SkEntity(slots[0].sides[0]), Sel::SkEntity(slots[0].sides[1])]).iter().all(|x| x.0 != "Equal Slots"));
    }
}

// ---- on-screen numeric input ----

/// The values typed into the on-screen boxes (mm, degrees); None where a box
/// still shows the size as drawn, or holds no number of the right kind.
pub fn typed_values(tool: SketchTool, ts: &ToolState) -> [Option<f64>; 2] {
    let angle = |i: usize| i == 1 && matches!(tool, SketchTool::Line | SketchTool::Centerline);
    let mut out = [None, None];
    for (i, t) in ts.typed.iter().enumerate() {
        out[i] = t.as_deref().and_then(|t| if angle(i) { crate::ui::eval_expr(t) } else { crate::units::parse(t).filter(|v| *v > 0.0) });
    }
    out
}

/// Where the entity being drawn ends, with what has been typed taken in:
/// the rest comes from the cursor (`sp`). None when nothing is typed.
pub fn typed_point(tool: SketchTool, ts: &ToolState, sp: DVec2) -> Option<DVec2> {
    let v = typed_values(tool, ts);
    if v.iter().all(Option::is_none) {
        return None;
    }
    let a = ts.clicks.first()?.0;
    let d = sp - a;
    let away = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
    match tool {
        SketchTool::Line | SketchTool::Centerline if ts.clicks.len() == 1 && !ts.arc_mode => {
            let len = v[0].unwrap_or(d.length());
            let turn = v[1].map(f64::to_radians).unwrap_or(d.y.atan2(d.x));
            Some(a + DVec2::from_angle(turn) * len)
        }
        SketchTool::Circle if ts.clicks.len() == 1 => Some(a + d.try_normalize().unwrap_or(DVec2::X) * v[0]? * 0.5),
        SketchTool::CornerRect | SketchTool::CenterRect if ts.clicks.len() == 1 => {
            let k = if tool == SketchTool::CenterRect { 0.5 } else { 1.0 };
            Some(a + DVec2::new(away(d.x) * v[0].map_or(d.x.abs(), |w| w * k), away(d.y) * v[1].map_or(d.y.abs(), |h| h * k)))
        }
        _ => None,
    }
}

/// The boxes shown beside the cursor while an entity is drawn: their names,
/// the size as it is now (mm, degrees), and whether that is an angle.
pub fn numeric_fields(cad: &Cad) -> Option<Vec<(&'static str, f64, bool)>> {
    let sess = cad.sketch.as_ref()?;
    let ts = &sess.ts;
    if ts.clicks.len() != 1 || sess.modify.is_some() {
        return None;
    }
    let (a, p) = (ts.clicks[0].0, cad.cursor_sk?);
    let d = p - a;
    match sess.tool {
        SketchTool::Line | SketchTool::Centerline if !ts.arc_mode => {
            let mut turn = d.y.atan2(d.x).to_degrees();
            if turn < 0.0 {
                turn += 360.0;
            }
            Some(vec![("Length", d.length(), false), ("Angle", turn, true)])
        }
        SketchTool::Circle => Some(vec![("Diameter", d.length() * 2.0, false)]),
        SketchTool::CornerRect => Some(vec![("Width", d.x.abs(), false), ("Height", d.y.abs(), false)]),
        SketchTool::CenterRect => Some(vec![("Width", d.x.abs() * 2.0, false), ("Height", d.y.abs() * 2.0, false)]),
        _ => None,
    }
}

/// After an entity was made from typed values: a dimension for each length
/// typed (entities from `from` on are the new ones).
fn dimension_typed(cad: &mut Cad, tool: SketchTool, from: usize, typed: [Option<f64>; 2], px: f64) {
    if !crate::prefs::get().numeric_dims {
        return;
    }
    let Some(sk) = cad.active_sketch_mut() else { return };
    let new: Vec<usize> = (from..sk.entities.len()).filter(|e| !sk.entities[*e].construction || matches!(tool, SketchTool::Centerline)).collect();
    // Beside the entity, a little way out.
    let gap = px * 6.0;
    let mut dims: Vec<(Constraint, DVec2)> = vec![];
    let line = |sk: &Sketch, e: usize, side: DVec2, value: f64| -> Option<(Constraint, DVec2)> {
        let (a, b) = sk.line_points(e)?;
        let (p, q) = (sk.p(a), sk.p(b));
        let mut n = (q - p).perp().normalize_or_zero();
        if n.dot(side) < 0.0 {
            n = -n;
        }
        Some((Constraint::Distance { a, b, value, orient: DistOrient::Aligned }, (p + q) * 0.5 + n * (gap + p.distance(q) * 0.08)))
    };
    match tool {
        SketchTool::Line | SketchTool::Centerline => {
            if let (Some(v), Some(e)) = (typed[0], new.iter().rev().find(|e| sk.line_points(**e).is_some())) {
                let (a, b) = sk.line_points(*e).unwrap();
                let side = (sk.p(b) - sk.p(a)).perp();
                dims.extend(line(sk, *e, side, v));
            }
        }
        SketchTool::Circle => {
            if let (Some(v), Some(e)) = (typed[0], new.iter().rev().find(|e| matches!(sk.entities[**e].kind, EntityKind::Circle { .. }))) {
                let (c, r) = (sk.center(*e).map(|c| sk.p(c)).unwrap_or_default(), sk.radius(*e).unwrap_or(1.0));
                dims.push((Constraint::Diameter { e: *e, value: v }, c + DVec2::new(1.0, 1.0).normalize() * (r + gap * 2.0)));
            }
        }
        SketchTool::CornerRect | SketchTool::CenterRect => {
            let lines: Vec<usize> = new.iter().copied().filter(|e| sk.line_points(*e).is_some() && !sk.entities[*e].construction).collect();
            if let [w, h, ..] = lines[..] {
                let mid = |sk: &Sketch, e: usize| sk.line_points(e).map(|(a, b)| (sk.p(a) + sk.p(b)) * 0.5).unwrap_or_default();
                // Out of the rectangle: away from its middle.
                let middle = lines.iter().map(|e| mid(sk, *e)).sum::<DVec2>() / lines.len() as f64;
                if let Some(v) = typed[0] {
                    dims.extend(line(sk, w, mid(sk, w) - middle, v));
                }
                if let Some(v) = typed[1] {
                    dims.extend(line(sk, h, mid(sk, h) - middle, v));
                }
            }
        }
        _ => {}
    }
    for (c, at) in dims {
        let before = sk.state();
        let id = sk.add_constraint(c, at);
        sk.solve();
        if sk.state() == DefinitionState::OverDefined && before != DefinitionState::OverDefined {
            sk.constraints[id].driven = true;
            sk.solve();
        }
    }
}
