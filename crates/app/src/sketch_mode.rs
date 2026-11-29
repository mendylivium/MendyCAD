//! Sketch tools: drawing with snapping and automatic relations, Smart
//! Dimension, Power Trim, selection and dragging.

use bevy::prelude::*;
use mendy_document::sketch::{Constraint, DefinitionState, DistOrient, EdgeSpot, EntityKind, PointId, Sketch, angle_of};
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
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AutoRel {
    None,
    Horizontal,
    Vertical,
    Tangent,
}

/// What the cursor is snapping to, for the on-screen feedback.
#[derive(Resource, Default, Clone)]
pub struct SnapViz {
    pub pos: Option<DVec2>,
    pub snap: Option<Snap>,
    pub rel: Option<AutoRel>,
    pub inference: Vec<(DVec2, DVec2)>,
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
            Snap::OnEntity(_) => Some("x"),
        }
    }
}

fn snap(sk: &Sketch, q: DVec2, px: f64, from: Option<DVec2>, line_tool: bool, after_arc: Option<DVec2>) -> (DVec2, Snap, AutoRel, Vec<(DVec2, DVec2)>) {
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
    // On-entity
    if rel == AutoRel::None {
        let mut be: Option<(usize, f64)> = None;
        for (i, e) in sk.live_entities() {
            // There is no point-on-spline relation yet.
            if matches!(e.kind, EntityKind::Point { .. } | EntityKind::Spline { .. }) {
                continue;
            }
            let d = sk.distance_to_entity(i, q);
            if d < px * 6.0 && be.is_none_or(|b| d < b.1) {
                be = Some((i, d));
            }
        }
        if let Some((i, _)) = be {
            let p = project_on(sk, i, q);
            return (p, Snap::OnEntity(i), AutoRel::None, vec![]);
        }
    }
    // Inference lines to existing points (no relation is added).
    let itol = px * 6.0;
    let mut sx = false;
    let mut sy = false;
    for p in sk.points.iter().filter(|p| !p.deleted) {
        if rel == AutoRel::Tangent {
            break;
        }
        if !sx && rel != AutoRel::Vertical && (out.x - p.pos.x).abs() < itol && (out.y - p.pos.y).abs() > itol {
            out.x = p.pos.x;
            inf.push((p.pos, out));
            sx = true;
        }
        if !sy && rel != AutoRel::Horizontal && (out.y - p.pos.y).abs() < itol && (out.x - p.pos.x).abs() > itol {
            out.y = p.pos.y;
            inf.push((p.pos, out));
            sy = true;
        }
    }
    for l in inf.iter_mut() {
        l.1 = out;
    }
    (out, Snap::None, rel, inf)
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
        EntityKind::Spline { .. } => q,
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
        Snap::None => (sk.add_point(pos), None),
    }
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
    if sess.ts.clicks.is_empty() && sess.ts.dim_picks.is_empty() {
        if let Some(sk) = cad.active_sketch_mut() {
            if sk.live_entities().any(|(_, e)| e.reference.is_some()) && sketch_ops::drop_unused_references(sk) {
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
    let px = vi.px();
    let cursor = vi.cursor;
    let q = cursor.and_then(|c| vi.on_frame(c, &sess.frame));
    let over = vi.over_viewport;
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let drawing = !matches!(sess.tool, SketchTool::Select | SketchTool::SmartDim | SketchTool::Trim | SketchTool::Fillet | SketchTool::Offset | SketchTool::Convert);

    // Snapping and cursor feedback.
    let from = sess.ts.clicks.last().map(|c| c.0);
    // What the next line or tangent arc continues from.
    let exit = sess.ts.clicks.first().and_then(|c| c.1).filter(|_| matches!(sess.tool, SketchTool::Line | SketchTool::TangentArc)).and_then(|p| sketch_ops::exit_dir(sk, p));
    let tangent = exit.map(|e| e.0);
    let arc_mode = sess.tool == SketchTool::TangentArc || sess.ts.arc_mode;
    let after_arc = exit.filter(|e| matches!(sk.entities[e.1].kind, EntityKind::Arc { .. })).map(|e| e.0);
    let line_tool = (!arc_mode && matches!(sess.tool, SketchTool::Line | SketchTool::Centerline)) || (sess.tool == SketchTool::Slot && sess.ts.clicks.len() == 1);
    let (mut sp, snp, rel, inf) = match q {
        Some(q) if drawing => snap(sk, q, px, from, line_tool, after_arc),
        Some(q) => (q, Snap::None, AutoRel::None, vec![]),
        None => (DVec2::ZERO, Snap::None, AutoRel::None, vec![]),
    };
    cad.cursor_sk = q.map(|_| sp);
    *viz = SnapViz { pos: q.map(|_| sp), snap: Some(snp), rel: Some(rel), inference: inf, marks: vec![] };

    // Hover
    let hover = match (q, cursor) {
        (Some(q), Some(c)) if over && sess.drag.is_none() => pick_sketch(sk, q, px, &labels.0, c).or_else(|| if sess.tool == SketchTool::Select { sk.text_at(q).map(Sel::SkPoint) } else { None }),
        _ => None,
    };
    let hover = if sess.tool == SketchTool::Convert && over {
        // Convert picks model geometry instead of sketch entities.
        cursor.and_then(|c| crate::view::pick_part(&cad, &vi, c, false)).filter(|h| matches!(h, Sel::Edge(_) | Sel::Face(_)))
    } else {
        hover
    };
    // The model under the cursor: vertices, midpoints, centers and edges.
    let model_tool = drawing || matches!(sess.tool, SketchTool::Select | SketchTool::SmartDim);
    let model = match cursor {
        Some(c) if over && model_tool && q.is_some() && sess.drag.is_none() => crate::view::pick_model(&cad, &vi, c, &sess.frame),
        _ => None,
    };
    let model = model.filter(|m| {
        let on_edge = m.spot == EdgeSpot::Edge;
        if drawing {
            match snp {
                Snap::Point(_) | Snap::Midpoint(_) => false,
                Snap::OnEntity(_) => !on_edge,
                Snap::None => !on_edge || rel == AutoRel::None,
            }
        } else {
            hover.is_none()
        }
    });
    let mut marks: Vec<(DVec3, bool)> = vec![];
    if let Some(m) = &model {
        if drawing {
            sp = m.pos;
            cad.cursor_sk = Some(sp);
            viz.pos = Some(sp);
            viz.snap = Some(Snap::None);
            viz.rel = Some(AutoRel::None);
            viz.inference.clear();
        }
        marks.extend(crate::view::edge_spots(&cad.out.edges[m.edge]).into_iter().map(|(spot, p)| (p, spot == m.spot)));
    }
    let rel = if model.is_some() { AutoRel::None } else { rel };
    let on = |p: DVec2| sess.frame.to_world(p);
    let entity_marks = |e: usize, marks: &mut Vec<(DVec3, bool)>| {
        if let EntityKind::Line { a, b } = sk.entities[e].kind {
            let m = (sk.p(a) + sk.p(b)) * 0.5;
            marks.push((on(m), q.is_some_and(|q| q.distance(m) < px * 7.0)));
        }
        marks.extend(sk.entity_points(e).into_iter().map(|p| (on(sk.p(p)), false)));
    };
    if over && sess.drag.is_none() && model.is_none() {
        match (drawing, snp, hover) {
            (true, Snap::Point(p), _) => marks.push((on(sk.p(p)), true)),
            (true, Snap::Midpoint(e), _) | (true, Snap::OnEntity(e), _) => entity_marks(e, &mut marks),
            (false, _, Some(Sel::SkPoint(p))) => marks.push((on(sk.p(p)), true)),
            (false, _, Some(Sel::SkEntity(e))) => entity_marks(e, &mut marks),
            _ => {}
        }
    }
    viz.marks = marks;
    let hover = hover.or(model.filter(|_| !drawing || snp == Snap::None).map(|m| Sel::Edge(m.edge)));
    cad.hover = hover;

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

    // Typing an equation: clicking another dimension inserts its name.
    if let Some((editing, text)) = &sess.modify {
        if let (Some(Sel::SkConstraint(o)), true) = (hover, over && buttons.just_pressed(MouseButton::Left)) {
            let name = dim_key(&cad, o).map(|k| format!("\"D{}@{}\"", k.index, cad.feature_name(k.feature)));
            if let (Some(name), true) = (name, o != *editing && equation_part(text).is_some()) {
                cad.sketch.as_mut().unwrap().modify = Some((*editing, format!("{text}{name}")));
                cad.modify_caret_end = true;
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
    if keys.just_pressed(KeyCode::Escape) && sess.tool == SketchTool::Spline && !sess.ts.clicks.is_empty() {
        finish_spline(&mut cad, false);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && sess.modify.is_none() {
        let s = cad.sketch.as_mut().unwrap();
        if !s.ts.clicks.is_empty() || !s.ts.dim_picks.is_empty() || s.ts.offset_pick.is_some() {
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
    let pressed = buttons.just_pressed(MouseButton::Left) && over;
    let double = pressed && now - timer.last_time < 0.35 && timer.last_pos.distance(cur) < 5.0;
    if pressed {
        timer.last_time = now;
        timer.last_pos = cur;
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
    let wanted = model.filter(|_| (drawing && (pressed || buttons.just_released(MouseButton::Left))) || (sess.tool == SketchTool::SmartDim && pressed && sess.ts.dim_picks.len() < 2));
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
                if back || keys.just_pressed(KeyCode::KeyA) {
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
        SketchTool::Fillet => {
            if !pressed {
                return;
            }
            let pair = match hover {
                Some(Sel::SkPoint(p)) => sketch_ops::corner_lines(sk, p),
                Some(Sel::SkEntity(e)) => match sess.ts.dim_picks.first() {
                    Some(Sel::SkEntity(f)) if *f != e => Some((*f, e)),
                    _ => {
                        cad.sketch.as_mut().unwrap().ts.dim_picks = vec![Sel::SkEntity(e)];
                        cad.selection = vec![Sel::SkEntity(e)];
                        return;
                    }
                },
                _ => return,
            };
            cad.sketch.as_mut().unwrap().ts.dim_picks.clear();
            cad.selection.clear();
            let Some((a, b)) = pair else {
                cad.set_status("Select a corner where exactly two lines meet, or two lines.");
                return;
            };
            let r = cad.fillet_radius;
            run_op(&mut cad, |s| sketch_ops::fillet(s, a, b, r).map(|_| true));
        }
        SketchTool::Offset => {
            if !pressed {
                return;
            }
            match sess.ts.offset_pick {
                None => {
                    if let Some(Sel::SkEntity(e)) = hover {
                        cad.selection = sketch_ops::chain(sk, e).0.into_iter().map(|(i, _)| Sel::SkEntity(i)).collect();
                        cad.sketch.as_mut().unwrap().ts.offset_pick = Some(e);
                    }
                }
                Some(e) => {
                    let d = cad.offset_dist;
                    if run_op(&mut cad, |s| sketch_ops::offset(s, e, d, qraw)) {
                        cad.sketch.as_mut().unwrap().ts = ToolState::default();
                        cad.selection.clear();
                    }
                }
            }
        }
        SketchTool::Convert => {
            let edges = match hover {
                Some(Sel::Edge(e)) => vec![e],
                Some(Sel::Face(f)) => cad.out.faces[f].edges.clone(),
                _ => vec![],
            };
            if !pressed || edges.is_empty() {
                return;
            }
            let frame = sess.frame;
            let shapes: Vec<_> = edges.iter().map(|e| (sketch_ops::project_edge(&cad.out.edges[*e].fine, &frame), cad.out.edges[*e].edge_ref())).collect();
            // One edge reports its problem; a face converts whatever it can.
            if let [(Err(m), _)] = &shapes[..] {
                let m = m.clone();
                cad.set_status(m);
                return;
            }
            let skipped = shapes.iter().filter(|s| s.0.is_err()).count();
            cad.checkpoint();
            let sk = cad.active_sketch_mut().unwrap();
            let n = shapes.into_iter().filter_map(|(g, r)| sketch_ops::add_converted(sk, g.ok()?, r)).count();
            sk.solve();
            if n == 0 {
                cad.undo.pop();
            }
            cad.set_status(match (n, skipped) {
                (0, 0) => "Already converted.".to_string(),
                (n, 0) => format!("Converted {n} edge(s)."),
                (n, k) => format!("Converted {n} edge(s); {k} could not be converted (not straight or circular)."),
            });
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
                    let d1 = sk.add_line(ids[0], ids[2], true);
                    sk.add_line(ids[1], ids[3], true);
                    let cp = sess.ts.clicks[0].1.unwrap_or_else(|| sk.add_point(a));
                    sk.add_constraint(Constraint::Midpoint(cp, d1), DVec2::ZERO);
                    if !sk.entity_points(d1).contains(&cp) && sess.ts.clicks[0].1.is_none() {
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
                if sk.report.bad_constraints.contains(&id) {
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
        SketchTool::Trim => {
            if pressed {
                if let Some(Sel::SkEntity(e)) = hover {
                    cad.checkpoint();
                    let sk = cad.active_sketch_mut().unwrap();
                    mendy_document::sketch_ops::trim(sk, e, qraw);
                    sk.solve();
                    cad.selection.clear();
                }
            }
        }
        // An existing dimension behaves the same as with Select: click selects,
        // drag moves, double-click modifies.
        SketchTool::SmartDim if sess.drag.is_some() || (sess.ts.dim_picks.is_empty() && matches!(hover, Some(Sel::SkConstraint(_)))) => select_tool(&mut cad, hover, qraw, cur, pressed, double, ctrl, &buttons, px, &vi),
        SketchTool::SmartDim => smart_dim(&mut cad, hover, qraw, pressed),
        SketchTool::Select => select_tool(&mut cad, hover, qraw, cur, pressed, double, ctrl, &buttons, px, &vi),
    }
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

/// Run an editing operation as one undoable step.
fn run_op(cad: &mut Cad, op: impl FnOnce(&mut Sketch) -> Result<bool, String>) -> bool {
    cad.checkpoint();
    match op(cad.active_sketch_mut().unwrap()) {
        Ok(linked) => {
            cad.set_status(if linked { "" } else { "Created, but without a driving relation (it would over-define the sketch)." });
            true
        }
        Err(e) => {
            cad.undo.pop();
            cad.set_status(e);
            false
        }
    }
}

/// Mirror Entities: the selection's centerline is the mirror line.
pub fn mirror_selected(cad: &mut Cad) {
    let Some(sk) = cad.active_sketch() else { return };
    let ents: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).collect();
    let axis = ents.iter().rev().copied().find(|e| sk.entities[*e].construction && sk.line_points(*e).is_some());
    let (Some(axis), true) = (axis, ents.len() > 1) else {
        cad.set_status("Select the entities to mirror together with a centerline (Ctrl+click or box select), then click Mirror Entities.");
        if let Some(s) = &mut cad.sketch {
            s.tool = SketchTool::Select;
        }
        return;
    };
    if run_op(cad, |s| sketch_ops::mirror(s, &ents, axis).map(|_| true)) {
        cad.selection.clear();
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
            EntityKind::Point { .. } | EntityKind::Spline { .. } => return None,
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
                        Constraint::Angle { l1, l2, value: 0.0 }
                    }
                }
                (Some(l), None) => Constraint::PointLineDistance { p: point_of(y)?, line: l, value: 0.0 },
                (None, Some(l)) => Constraint::PointLineDistance { p: point_of(x)?, line: l, value: 0.0 },
                (None, None) => {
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
        sk.delete_constraint(id);
        sk.solve();
        cad.undo.pop();
        cad.set_status("Adding this dimension would over-define the sketch.");
        cad.selection.clear();
    } else {
        // Stays selected after the Modify box closes, so Delete works.
        cad.selection = vec![Sel::SkConstraint(id)];
        open_modify(cad, id);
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

pub fn open_modify(cad: &mut Cad, c: usize) {
    let Some(sk) = cad.active_sketch() else { return };
    let Some(v) = sk.constraints.get(c).and_then(|k| k.kind.display_value()) else { return };
    // A driven dimension opens with its equation.
    let link = dim_key(cad, c).and_then(|k| cad.doc.link(k)).map(|e| format!("={}", e.trim_start_matches('=')));
    let s = cad.sketch.as_mut().unwrap();
    s.modify = Some((c, link.unwrap_or_else(|| crate::scene::fmt_mm(v))));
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
        cad.undo.pop();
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
        }
        match hover {
            Some(h) => {
                if !cad.is_selected(h) || additive {
                    cad.toggle_select(h, additive);
                }
                let sk = cad.active_sketch().unwrap();
                let drag = match h {
                    Sel::SkPoint(p) => Some(DragState::Points { pts: vec![(p, sk.p(p))], grab: q }),
                    Sel::SkEntity(e) => match sk.entities[e].kind {
                        EntityKind::Circle { .. } => Some(DragState::CircleRadius { e }),
                        _ => Some(DragState::Points { pts: sk.entity_points(e).into_iter().map(|p| (p, sk.p(p))).collect(), grab: q }),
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
            Some(DragState::Points { pts, grab }) => {
                if first_move {
                    cad.checkpoint();
                    cad.sketch.as_mut().unwrap().ts.chain_start = Some(usize::MAX);
                }
                let d = q - *grab;
                let targets: Vec<_> = pts.iter().map(|(p, o)| (*p, *o + d)).collect();
                let sk = cad.active_sketch_mut().unwrap();
                let fixed = targets.iter().any(|(p, _)| sk.points[*p].fixed);
                if !fixed {
                    sk.solve_with_drag(&targets);
                }
            }
            Some(DragState::CircleRadius { e }) => {
                if first_move {
                    cad.checkpoint();
                    cad.sketch.as_mut().unwrap().ts.chain_start = Some(usize::MAX);
                }
                let e = *e;
                let sk = cad.active_sketch_mut().unwrap();
                if let (EntityKind::Circle { center, .. }, None) = (sk.entities[e].kind, sk.entities[e].converted) {
                    let old = sk.entities[e].kind;
                    let r = sk.p(center).distance(q);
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
            }
        }
        let s = cad.sketch.as_mut().unwrap();
        s.drag = None;
        s.ts.press_screen = None;
        s.ts.chain_start = None;
    }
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

/// Relations that can be added for the current sketch selection.
pub fn available_relations(sk: &Sketch, sel: &[Sel]) -> Vec<(&'static str, Vec<Constraint>)> {
    let mut lines = vec![];
    let mut circles = vec![];
    let mut points = vec![];
    for s in sel {
        match s {
            Sel::SkEntity(e) => match sk.entities[*e].kind {
                EntityKind::Line { .. } => lines.push(*e),
                EntityKind::Circle { .. } | EntityKind::Arc { .. } => circles.push(*e),
                EntityKind::Point { p } => points.push(p),
                EntityKind::Spline { .. } => {}
            },
            Sel::SkPoint(p) => points.push(*p),
            _ => {}
        }
    }
    let mut out: Vec<(&'static str, Vec<Constraint>)> = vec![];
    if !lines.is_empty() && circles.is_empty() && points.is_empty() {
        out.push(("Horizontal", lines.iter().map(|l| Constraint::Horizontal(*l)).collect()));
        out.push(("Vertical", lines.iter().map(|l| Constraint::Vertical(*l)).collect()));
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
    out
}

pub fn add_relation(cad: &mut Cad, cs: Vec<Constraint>) {
    cad.checkpoint();
    let sk = cad.active_sketch_mut().unwrap();
    let before = sk.state();
    let n = sk.constraints.len();
    for c in cs {
        sk.add_constraint(c, DVec2::ZERO);
    }
    sk.solve();
    if sk.state() == DefinitionState::OverDefined && before != DefinitionState::OverDefined {
        for i in n..sk.constraints.len() {
            sk.constraints[i].deleted = true;
        }
        sk.solve();
        cad.undo.pop();
        cad.set_status("That relation would over-define the sketch.");
    }
}
