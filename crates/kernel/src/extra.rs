//! Building of the extra features, and model queries for the Evaluate tab.

use super::*;
pub use mendy_kernel_types::extra::{BodyProps, Clash, Difference, Doing, Gap, Progress, STOPPED};
use mendy_document::extra::{CombineOp, DraftHow, Extra, FaceMove, Projection, RibHow, RibSide, ThreadHow};

pub(super) fn bodies(state: &State, marks: &[BodyMark]) -> Result<Vec<usize>, String> {
    let mut out: Vec<usize> = vec![];
    for m in marks {
        if m.surface {
            return Err("Select solid bodies.".into());
        }
        let hit = (0..state.info.len())
            .filter(|i| !out.contains(i))
            .filter_map(|i| Some((i, mendy_document::document::mark_gap(m, state.info[i].center, state.info[i].volume)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
            .ok_or("A selected body no longer exists. Edit the feature and reselect it.")?;
        out.push(hit);
    }
    Ok(out)
}

fn b(s: &Solid) -> Boolean<Solid> {
    Boolean::<Solid>::from(s)
}

pub(super) fn chain_of(doc: &Document, state: &State, id: FeatureId) -> Result<Vec<DVec3>, String> {
    if let Some(p) = state.paths.get(&id) {
        return Ok(p.iter().flat_map(polyline).collect());
    }
    let (s, f) = get_sketch(doc, state, id)?;
    let mut chains = profile::open_chains(s)?;
    if chains.is_empty() {
        chains = profile::regions(s).into_iter().map(|r| r.outer).collect();
    }
    let c = chains.first().ok_or("The sketch has no chain.")?;
    let mut pts: Vec<DVec3> = profile::loop_polygon(c).into_iter().map(|p| f.to_world(p)).collect();
    pts.push(f.to_world(profile::seg_end(&c[c.len() - 1])));
    pts.dedup_by(|a, b| a.distance(*b) < 1e-9);
    Ok(pts)
}

/// The two ends of a sketch chain or a curve, and which way it runs there.
fn curve_ends(doc: &Document, state: &State, curve: FeatureId) -> Result<[(DVec3, DVec3); 2], String> {
    let pts = chain_of(doc, state, curve)?;
    let n = pts.len();
    if n < 2 {
        return Err("The curve is too short.".into());
    }
    let mut ends = [(pts[0], pts[1] - pts[0]), (pts[n - 1], pts[n - 1] - pts[n - 2])];
    // A spline leaves its end along its tangent, not along the chord to the
    // next point it passes through.
    if let Ok((edges, _)) = sweep_path(doc, state, curve, DVec3::ZERO) {
        for (o, t) in &mut ends {
            for e in &edges {
                for (p, tan) in [(d(e.start_point()), d(e.start_tangent())), (d(e.end_point()), d(e.end_tangent()))] {
                    if p.distance(*o) < 1e-5 && tan.length() > 1e-12 {
                        *t = if tan.dot(*t) < 0.0 { -tan } else { tan };
                    }
                }
            }
        }
    }
    Ok(ends)
}

pub(super) fn apply(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    match e {
        Extra::Imported { data, .. } => {
            let all = crate::import::bodies(data)?;
            // Surfaces among them are surface bodies: no feature that adds to
            // or cuts the solids is about them.
            #[cfg(feature = "own")]
            let all = {
                let (solid, open): (Vec<Solid>, Vec<Solid>) = all.into_iter().partition(|s| s.is_closed());
                state.surf.extend(open);
                solid
            };
            state.body.extend(all);
            Ok(())
        }
        Extra::InsertPart { part, at, angles_deg, mirror, surfaces, .. } => {
            if part.features.is_empty() {
                return Err("Pick the part to insert.".into());
            }
            let source = Kernel::new().build(part, &hashes(part, part.active_len()));
            if source.body.is_empty() && (source.surf.is_empty() || !*surfaces) {
                return Err("The part has no bodies.".into());
            }
            let place = |s: &Solid| {
                let mut t = s.share();
                if let Some([o, n]) = mirror {
                    t = t.mirror(k(*o), k(*n));
                }
                for (axis, angle) in [(DVec3::X, angles_deg.x), (DVec3::Y, angles_deg.y), (DVec3::Z, angles_deg.z)] {
                    if angle != 0.0 {
                        t = t.rotate(k(DVec3::ZERO), k(axis), angle.to_radians());
                    }
                }
                if *at != DVec3::ZERO { t.translate(k(*at)) } else { t }
            };
            state.body.extend(source.body.iter().map(place));
            if *surfaces {
                state.surf.extend(source.surf.iter().map(place));
            }
            Ok(())
        }
        Extra::Stock { part, body, from, .. } => {
            let source = Kernel::new().build(part, &hashes(part, part.active_len()));
            // The body its feature made that is nearest to where it was.
            let near = (0..source.info.len()).filter(|i| source.info[*i].feature == *from).min_by(|a, b| source.info[*a].center.distance(body.center).total_cmp(&source.info[*b].center.distance(body.center)));
            let i = match near {
                Some(i) => i,
                None => bodies(&source, &[*body]).ok().and_then(|v| v.first().copied()).ok_or("The body no longer exists in the part it came from.")?,
            };
            state.body.push(source.body[i].share());
            Ok(())
        }
        Extra::Combine { target, tools, op } => {
            let t = bodies(state, target.as_slice())?;
            let [t] = t[..] else { return Err("Select the main body.".into()) };
            let others: Vec<usize> = bodies(state, tools)?.into_iter().filter(|i| *i != t).collect();
            if others.is_empty() {
                return Err("Select at least one other body.".into());
            }
            let mut acc = b(&state.body[t]);
            for i in &others {
                let o = b(&state.body[*i]);
                acc = match op {
                    CombineOp::Add => acc + o,
                    CombineOp::Subtract => acc - o,
                    CombineOp::Common => acc * o,
                };
            }
            let made = cleaned(bodies_of(acc)?);
            if made.is_empty() {
                return Err("Nothing is left after combining.".into());
            }
            let mut i = 0;
            state.body.retain(|_| {
                i += 1;
                i - 1 != t && !others.contains(&(i - 1))
            });
            state.body.extend(made);
            Ok(())
        }
        Extra::DeleteBody { bodies: marks, keep } => {
            let (sheets, solids): (Vec<BodyMark>, Vec<BodyMark>) = marks.iter().copied().partition(|m| m.surface);
            let picked = bodies(state, &solids)?;
            let mut picked_surf: Vec<usize> = vec![];
            for m in &sheets {
                let hit = (0..state.surf_info.len())
                    .filter(|i| !picked_surf.contains(i) && (0.5..2.0).contains(&(state.surf_info[*i].volume / m.volume)))
                    .min_by(|a, b| state.surf_info[*a].center.distance(m.center).total_cmp(&state.surf_info[*b].center.distance(m.center)))
                    .ok_or("A selected body no longer exists. Edit the feature and reselect it.")?;
                picked_surf.push(hit);
            }
            let mut i = 0;
            state.body.retain(|_| {
                i += 1;
                picked.contains(&(i - 1)) == *keep
            });
            let mut i = 0;
            state.surf.retain(|_| {
                i += 1;
                picked_surf.contains(&(i - 1)) == *keep
            });
            if state.body.is_empty() && state.surf.is_empty() {
                return Err("At least one body must remain.".into());
            }
            Ok(())
        }
        Extra::Scale { bodies: marks, factor, about_center, each } => {
            // Three factors that are the same are one.
            let one = each.filter(|e| e.iter().all(|f| *f == e[0])).map(|e| e[0]);
            if let (Some(each), None) = (each, one) {
                return scale_each(state, marks, *each, *about_center);
            }
            let factor = &one.unwrap_or(*factor);
            if *factor <= 1e-6 {
                return Err("The factor must be greater than zero.".into());
            }
            let picked = if marks.is_empty() { (0..state.body.len()).collect() } else { bodies(state, marks)? };
            for i in picked {
                let s = state.body[i].clone();
                let c = if *about_center { s.center() } else { k(DVec3::ZERO) };
                // Sheet metal can still be unbent.
                for j in 0..state.sheets.len() {
                    if state.sheets[j].body(state) == Some(i) {
                        state.sheets[j].scale(d(c), *factor);
                    }
                }
                state.body[i] = s.scale(c, *factor);
            }
            Ok(())
        }
        Extra::Rib { sketch, thickness, flip, how } => rib(doc, f, state, *sketch, *thickness, *flip, *how),
        Extra::Thread { edge, pitch, length, reverse, left_hand, how } => {
            let edge = edge.as_ref().ok_or("Select a circular edge.")?;
            thread(f, state, edge, *pitch, *length, *reverse, *left_hand, how)
        }
        Extra::SketchPattern { features, sketch, bodies } => {
            let (s, fr) = get_sketch(doc, state, *sketch)?;
            let pts: Vec<DVec3> = s
                .live_entities()
                .filter_map(|(_, e)| match e.kind {
                    EntityKind::Point { p } if !e.construction => Some(fr.to_world(s.p(p))),
                    _ => None,
                })
                .collect();
            if pts.is_empty() {
                return Err("The sketch has no points.".into());
            }
            let n = fr.normal();
            pattern(doc, state, f.id, features, bodies, |t| {
                // The seed's center, seen along the sketch normal.
                let c = d(t.center());
                pts.iter()
                    .filter_map(|p| {
                        let v = *p - c;
                        let v = v - n * n.dot(v);
                        (v.length() > 1e-6).then(|| t.clone().translate(k(v)))
                    })
                    .collect()
            })
        }
        Extra::CurvePattern { features, sketch, count, bodies } => {
            let pts = chain_of(doc, state, *sketch)?;
            let n = count.round().max(1.0) as usize;
            let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
            let closed = pts[0].distance(pts[pts.len() - 1]) < 1e-6;
            let step = total / if closed { n } else { n.max(2) - 1 } as f64;
            let at = |dist: f64| {
                let mut left = dist;
                for w in pts.windows(2) {
                    let l = w[0].distance(w[1]);
                    if left <= l && l > 0.0 {
                        return w[0].lerp(w[1], left / l);
                    }
                    left -= l;
                }
                pts[pts.len() - 1]
            };
            let moves: Vec<DVec3> = (1..n).map(|i| at(step * i as f64) - pts[0]).collect();
            pattern(doc, state, f.id, features, bodies, |t| moves.iter().map(|v| t.clone().translate(k(*v))).collect())
        }
        Extra::WeldBead { faces1, faces2, size } => {
            let beads = weld_beads(state, faces1, faces2, *size)?;
            state.body.extend(beads.iter().cloned());
            state.tools.insert(f.id, Rc::new(Tool { solids: beads, op: Op::Add }));
            Ok(())
        }
        Extra::Cavity { target, tools, scale_pct, about_center } => {
            let t = bodies(state, target.as_slice())?;
            let [t] = t[..] else { return Err("Select the mold body.".into()) };
            let others: Vec<usize> = bodies(state, tools)?.into_iter().filter(|i| *i != t).collect();
            if others.is_empty() {
                return Err("Select the design bodies.".into());
            }
            let factor = 1.0 + scale_pct / 100.0;
            if factor <= 0.01 {
                return Err("The scale is too small.".into());
            }
            let mut acc = b(&state.body[t]);
            for i in &others {
                let s = state.body[*i].clone();
                let c = if *about_center { s.center() } else { k(DVec3::ZERO) };
                acc = acc - b(&s.scale(c, factor));
            }
            let made = cleaned(bodies_of(acc)?);
            if made.is_empty() {
                return Err("Nothing is left of the mold body.".into());
            }
            state.body.remove(t);
            state.body.extend(made);
            Ok(())
        }
        Extra::CurveRefs { points, closed } => {
            let p: Vec<cadrum::DVec3> = points.iter().map(|r| resolve_point(doc, state, r).map(k)).collect::<Result<_, _>>()?;
            if p.len() < if *closed { 3 } else { 2 } {
                return Err("More points are needed.".into());
            }
            if p.windows(2).any(|w| d(w[0]).distance(d(w[1])) < 1e-9) {
                return Err("The same point is picked twice in a row.".into());
            }
            let e = if p.len() == 2 { Edge::line(p[0], p[1]) } else { Edge::bspline(&p, if *closed { BSplineEnd::Periodic } else { BSplineEnd::NotAKnot }) };
            state.paths.insert(f.id, vec![e.map_err(|e| format!("{e:?}"))?]);
            Ok(())
        }
        Extra::Composite { curves, edges } => {
            let mut pieces: Vec<Edge> = vec![];
            for id in curves {
                pieces.extend(sweep_path(doc, state, *id, DVec3::ZERO)?.0);
            }
            if !edges.is_empty() {
                let all = state.all();
                for (si, eis) in resolve_edges(state, edges, &[])? {
                    pieces.extend(all[si].iter_edge().enumerate().filter(|(i, _)| eis.contains(i)).map(|(_, e)| e.clone()));
                }
            }
            if pieces.is_empty() {
                return Err("Select sketches, curves or edges.".into());
            }
            state.paths.insert(f.id, end_to_end(pieces)?);
            Ok(())
        }
        Extra::Boundary { one, two, cut } => {
            // Built as a loft through the profiles that follows the curves.
            let more = LoftMore { guides: two.clone(), ..Default::default() };
            let g = Feature { kind: FeatureKind::Loft { sketches: one.clone(), cut: *cut, ruled: false, more }, ..f.clone() };
            apply_feature(doc, &g, state)
        }
        Extra::Intersect { picks, planes, exclude, merge, consume } => {
            let (sheet_marks, solid_marks): (Vec<BodyMark>, Vec<BodyMark>) = picks.iter().copied().partition(|m| m.surface);
            let solids = bodies(state, &solid_marks)?;
            let sheets = surface::sheets(state, &sheet_marks)?;
            // The regions the solids make among themselves.
            let mut cells: Vec<Solid> = vec![];
            for i in &solids {
                let s = &state.body[*i];
                let mut next = vec![];
                let mut rest = b(s);
                for c in &cells {
                    next.extend(cleaned(bodies_of(b(c) * b(s))?));
                    next.extend(cleaned(bodies_of(b(c) - b(s))?));
                    rest = rest - b(c);
                }
                next.extend(cleaned(bodies_of(rest)?));
                cells = next;
            }
            // Surfaces alone: what they close up.
            if cells.is_empty() && !sheets.is_empty() {
                let all: Vec<Solid> = sheets.iter().map(|i| state.surf[*i].clone()).collect();
                cells = Solid::surf_knit(&all, 0.01).map_err(|_| "The surfaces do not close up a volume.")?.into_iter().filter(|s| s.is_closed()).collect();
            } else {
                for j in &sheets {
                    let t = state.surf[*j].clone();
                    cells = cells
                        .into_iter()
                        .flat_map(|c| match (c.surf_cut(&t, false), c.surf_cut(&t, true)) {
                            (Ok(a), Ok(z)) if !a.is_empty() && !z.is_empty() => cleaned(a).into_iter().chain(cleaned(z)).collect(),
                            _ => vec![c],
                        })
                        .collect();
                }
            }
            for p in planes {
                let fr = plane_frame(doc, state, p)?;
                let h = Solid::half_space(k(fr.origin), k(fr.normal()));
                let mut next = vec![];
                for c in cells {
                    let (a, z) = (cleaned(bodies_of(b(&c) * b(&h))?), cleaned(bodies_of(b(&c) - b(&h))?));
                    if a.is_empty() || z.is_empty() {
                        next.push(c);
                    } else {
                        next.extend(a.into_iter().chain(z));
                    }
                }
                cells = next;
            }
            if cells.is_empty() {
                return Err("The selections make no regions.".into());
            }
            state.split.insert(f.id, cells.iter().map(|s| (d(s.center()), s.volume())).collect());
            let kept: Vec<Solid> = cells.into_iter().enumerate().filter(|(i, _)| !exclude.contains(i)).map(|x| x.1).collect();
            if kept.is_empty() {
                return Err("Keep at least one region.".into());
            }
            let made = if *merge && kept.len() > 1 {
                let mut acc = b(&kept[0]);
                for x in &kept[1..] {
                    acc = acc + b(x);
                }
                cleaned(bodies_of(acc)?)
            } else {
                kept
            };
            let mut i = 0;
            state.body.retain(|_| {
                i += 1;
                !solids.contains(&(i - 1))
            });
            if *consume {
                let mut i = 0;
                state.surf.retain(|_| {
                    i += 1;
                    !sheets.contains(&(i - 1))
                });
            }
            state.body.extend(made);
            Ok(())
        }
        Extra::TablePattern { features, bodies: marks, coords, points } => {
            let fr = match coords {
                Some(id) => *state.triads.get(id).ok_or("The coordinate system is not there. Pick another.")?,
                None => Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y },
            };
            if points.is_empty() {
                return Err("Add points to the table.".into());
            }
            // The points are where the middle of the seed goes.
            let picked = bodies(state, marks)?;
            let c = seed_middle(state, features, &picked).ok_or("Select features or bodies to pattern")?;
            let (x0, y0) = ((c - fr.origin).dot(fr.x), (c - fr.origin).dot(fr.y));
            let moves: Vec<DVec3> = points.iter().map(|[x, y]| fr.x * (x - x0) + fr.y * (y - y0)).filter(|v| v.length() > 1e-9).collect();
            state.moves.insert(f.id, moves.iter().map(|o| [DVec3::X, DVec3::Y, DVec3::Z, *o]).collect());
            pattern(doc, state, f.id, features, marks, |t| moves.iter().map(|v| t.clone().translate(k(*v))).collect())
        }
        Extra::VariablePattern { features, dims, rows } => {
            if features.is_empty() {
                return Err("Select features to pattern".into());
            }
            if dims.is_empty() || rows.is_empty() {
                return Err("Add dimensions and instances to the pattern table.".into());
            }
            let mut made: Vec<Solid> = vec![];
            let mut ops: Vec<Op> = vec![];
            for row in rows {
                let values: Vec<(mendy_document::equation::DimKey, f64)> = dims.iter().copied().zip(row.iter().copied()).collect();
                let varied = doc.varied(&values)?;
                // Each instance is the seed built again with its values, on
                // what is there now.
                let mut st = state.clone();
                for id in features {
                    let seed = varied.get(*id).ok_or("A feature to pattern is gone.")?;
                    for s in seed.kind.inputs() {
                        if let Some(sk) = varied.get(s).filter(|x| matches!(x.kind, FeatureKind::Sketch { .. })) {
                            apply_feature(&varied, sk, &mut st)?;
                        }
                    }
                    apply_feature(&varied, seed, &mut st).map_err(|e| format!("An instance cannot be built: {e}"))?;
                    let tool = st.tools.get(id).cloned().ok_or("feature to pattern has no geometry")?;
                    apply_to(state, &tool.solids, tool.op)?;
                    made.extend(tool.solids.iter().cloned());
                    ops.push(tool.op);
                }
            }
            if let Some(op) = ops.first().copied().filter(|op| ops.iter().all(|x| x == op)) {
                state.tools.insert(f.id, Rc::new(Tool { solids: made, op }));
            }
            Ok(())
        }
        Extra::Axis { along, planes } => {
            let axis = match (along, planes) {
                (Some(a), _) => resolve_axis(doc, state, a)?,
                (None, [Some(p), Some(q)]) => {
                    let (p, q) = (plane_frame(doc, state, p)?, plane_frame(doc, state, q)?);
                    let dir = p.normal().cross(q.normal());
                    let l2 = dir.length_squared();
                    if l2 < 1e-10 {
                        return Err("The planes are parallel.".into());
                    }
                    let (d1, d2) = (p.normal().dot(p.origin), q.normal().dot(q.origin));
                    ((q.normal().cross(dir) * d1 + dir.cross(p.normal()) * d2) / l2, dir.normalize())
                }
                _ => return Err("Select a cylinder or edge, or two planes.".into()),
            };
            state.axes.insert(f.id, axis);
            Ok(())
        }
        Extra::PlaneAngle { base, axis, angle_deg } => {
            let base = plane_frame(doc, state, base.as_ref().ok_or("Select the first plane.")?)?;
            let (o, a) = resolve_axis(doc, state, axis.as_ref().ok_or("Select the axis or edge to turn about.")?)?;
            if base.normal().dot(a).abs() > 1e-6 {
                return Err("The axis must lie along the plane.".into());
            }
            let q = turn(a, angle_deg.to_radians());
            state.frames.insert(f.id, Frame { origin: o + q(base.origin - o), x: q(base.x), y: q(base.y) });
            Ok(())
        }
        Extra::PlaneMid { a, b } => {
            let a = plane_frame(doc, state, a.as_ref().ok_or("Select two planes.")?)?;
            let b = plane_frame(doc, state, b.as_ref().ok_or("Select two planes.")?)?;
            if a.normal().cross(b.normal()).length() > 1e-6 {
                return Err("The planes must be parallel.".into());
            }
            let gap = a.normal().dot(b.origin - a.origin);
            state.frames.insert(f.id, a.offset(gap / 2.0));
            Ok(())
        }
        Extra::PlaneNormal { curve, at_end, line } => {
            let ends = match line {
                Some(e) => {
                    let (a, b) = sketch_line(doc, state, *curve, *e)?;
                    [(a, b - a), (b, b - a)]
                }
                None => curve_ends(doc, state, *curve)?,
            };
            let (o, t) = ends[*at_end as usize];
            let dir = t.try_normalize().ok_or("The curve is too short.")?;
            state.frames.insert(f.id, Frame::from_normal(o, dir));
            Ok(())
        }
        Extra::Curve { points, closed } => {
            let p: Vec<cadrum::DVec3> = points.iter().map(|p| k(*p)).collect();
            if p.len() < if *closed { 3 } else { 2 } {
                return Err("More points are needed.".into());
            }
            let e = Edge::bspline(&p, if *closed { BSplineEnd::Periodic } else { BSplineEnd::NotAKnot }).map_err(|e| format!("{e:?}"))?;
            state.paths.insert(f.id, vec![e]);
            Ok(())
        }
        Extra::TaperHelix { sketch, pitch, revolutions, taper_deg, spiral, clockwise, reverse } => {
            let (s, fr) = get_sketch(doc, state, *sketch)?;
            let mut found = s.live_entities().filter_map(|(_, e)| match e.kind {
                EntityKind::Circle { center, radius } if !e.construction => Some((s.p(center), radius)),
                _ => None,
            });
            let (Some((c, r0)), None) = (found.next(), found.next()) else { return Err("The sketch must hold exactly one circle.".into()) };
            let n = (revolutions * 24.0).ceil().max(4.0) as usize;
            let axis = if *reverse { -fr.normal() } else { fr.normal() };
            let mut p = vec![];
            for i in 0..=n {
                let turns = revolutions * i as f64 / n as f64;
                let h = if *spiral { 0.0 } else { pitch * turns };
                let r = if *spiral { r0 + pitch * turns } else { r0 + h * taper_deg.to_radians().tan() };
                if r <= 1e-6 {
                    return Err("The taper closes the helix before its end.".into());
                }
                let t = std::f64::consts::TAU * turns * if *clockwise != *reverse { -1.0 } else { 1.0 };
                p.push(k(fr.to_world(c + DVec2::from_angle(t) * r) + axis * h));
            }
            let e = Edge::bspline(&p, BSplineEnd::NotAKnot).map_err(|e| format!("{e:?}"))?;
            state.paths.insert(f.id, vec![e]);
            Ok(())
        }
        Extra::Indent { target, faces, keep, cut, thickness, clearance } => indent(f, state, target, faces, *keep, *cut, *thickness, *clearance),
        Extra::SheetBase { .. } | Extra::EdgeFlange { .. } | Extra::SketchedBend { .. } | Extra::Jog { .. } | Extra::Form { .. } | Extra::LoftedBend { .. } | Extra::FlatPattern {} | Extra::SweptFlange { .. } | Extra::MiterFlange { .. } | Extra::ClosedCorner { .. } | Extra::Unfold { .. } | Extra::Fold { .. } | Extra::ConvertSheet { .. } | Extra::Hem { .. } | Extra::SheetGusset { .. } => sheet::apply(doc, f, e, state),
        Extra::Dome { faces, height, reverse, elliptical } => crate::dome::dome(state, faces, *height, *reverse, *elliptical),
        Extra::TabSlot { edge, face, count, length, height, clearance, through } => crate::dome::tab_slot(state, edge, face, *count, *length, *height, *clearance, *through),
        Extra::Surf(s) => surfaces::apply(doc, f, s, state),
        Extra::Flex { .. } => flex::apply(doc, f, e, state),
        Extra::Deform { .. } => crate::deform::apply(doc, f, e, state),
        Extra::FillPattern { .. } | Extra::Thicken { .. } | Extra::Wrap { .. } | Extra::SurfaceExtrude { .. } | Extra::DeleteFace { .. } => surface::apply(doc, f, e, state),
        Extra::Draft { neutral, faces, angle_deg, reverse, how } => draft(doc, state, neutral, faces, *angle_deg, *reverse, *how),
        Extra::MoveFace { faces, how, distance, reverse, delta, axis, angle_deg } => move_face(doc, state, faces, *how, *distance, *reverse, *delta, axis, *angle_deg),
        Extra::Sketch3d { pts, breaks, closed, radius, sketch } => {
            use mendy_document::sketch3d::Seg3;
            let mut edges = vec![];
            let paths: Vec<Vec<Seg3>> = match sketch {
                Some(s) => s.paths(),
                None => mendy_document::extra::chains3d(pts, breaks, *closed).into_iter().map(|c| c.windows(2).map(|w| Seg3::Line(w[0], w[1])).collect()).collect(),
            };
            for path in paths {
                // Lines in a row become one run, their corners rounded.
                let mut run: Vec<DVec3> = vec![];
                let flush = |run: &mut Vec<DVec3>, edges: &mut Vec<Edge>| -> Result<(), String> {
                    if run.len() >= 2 {
                        edges.extend(path3d(run, *radius)?);
                    }
                    run.clear();
                    Ok(())
                };
                for seg in path {
                    match seg {
                        Seg3::Line(a, b) => {
                            if run.is_empty() {
                                run.push(a);
                            }
                            run.push(b);
                        }
                        Seg3::Arc(a, m, b) => {
                            flush(&mut run, &mut edges)?;
                            edges.push(Edge::arc_3pts(k(a), k(m), k(b)).map_err(|e| format!("{e:?}"))?);
                        }
                        Seg3::Spline(sp) => {
                            flush(&mut run, &mut edges)?;
                            let p: Vec<_> = sp.iter().map(|v| k(*v)).collect();
                            edges.push(if p.len() == 2 { Edge::line(p[0], p[1]) } else { Edge::bspline(&p, BSplineEnd::NotAKnot) }.map_err(|e| format!("{e:?}"))?);
                        }
                    }
                }
                flush(&mut run, &mut edges)?;
            }
            if edges.is_empty() {
                return Err("The 3D sketch needs two points at least.".into());
            }
            state.paths.insert(f.id, edges);
            Ok(())
        }
        Extra::MountingBoss { face, at, diameter, height, hole, hole_depth, fins, fin_length, fin_height, fin_thickness } => crate::plastic::mounting_boss(state, face, *at, *diameter, *height, *hole, *hole_depth, *fins, *fin_length, *fin_height, *fin_thickness),
        Extra::SnapHook { face, at, angle_deg, height, thickness, width, overhang, lip } => crate::plastic::snap_hook(state, face, *at, *angle_deg, *height, *thickness, *width, *overhang, *lip),
        Extra::Vent { face, at, angle_deg, width, length, slot, rib, depth } => crate::plastic::vent(state, face, *at, *angle_deg, *width, *length, *slot, *rib, *depth),
        Extra::LipGroove { face, lip, height, width, clearance } => crate::plastic::lip_groove(state, face, *lip, *height, *width, *clearance),
        Extra::Member { sketches, profile, corner, angle_deg, mirror, how } => crate::weld::member(doc, state, sketches, profile, *corner, *angle_deg, *mirror, how),
        Extra::TrimExtend { bodies, boundary, how } => crate::weld::trim(doc, state, bodies, boundary, how),
        Extra::Gusset { faces, d1, d2, thickness, how } => crate::weld::gusset(state, faces, *d1, *d2, *thickness, how),
        Extra::EndCap { face, thickness, inset, inward, how } => crate::weld::end_cap(state, face, *thickness, *inset, *inward, how),
        Extra::SplitLine { sketch, faces } => split_line(doc, state, *sketch, faces),
        Extra::ProjectedCurve { sketch, faces, how } => {
            let made = match how.onto {
                Some(other) if how.on_sketch => sketch_on_sketch(doc, state, *sketch, other)?,
                _ if how.on_sketch => return Err("Select a second sketch: the curve follows both.".into()),
                _ => projected_curve(doc, state, *sketch, faces, how)?,
            };
            state.paths.insert(f.id, made);
            Ok(())
        }
        Extra::RefPoint { at, offset } => {
            let p = resolve_point(doc, state, at.as_ref().ok_or("Select where the point is: a vertex, edge, face, or the origin.")?)?;
            state.points.insert(f.id, p + *offset);
            Ok(())
        }
        Extra::ConnectPoint(c) => {
            let made = connect_places(state, c)?;
            state.connects.insert(f.id, made);
            Ok(())
        }
        Extra::PlaneThrough { refs, offset, flip, rels, angle_deg, other } => {
            let mut frame = if mendy_document::extra::old_plane(refs, rels) {
                plane_through(doc, state, refs)?.offset(*offset)
            } else {
                let found = refs.iter().enumerate().map(|(i, r)| Ok((plane_geo(doc, state, r)?, rels.get(i).copied().flatten()))).collect::<Result<Vec<_>, String>>()?;
                let how = mendy_document::planes::relations(&found);
                let refs: Vec<_> = found.into_iter().zip(how).map(|((g, _), k)| (g, k)).collect();
                mendy_document::planes::solve(&refs, *offset, *angle_deg, *other)?
            };
            if *flip {
                frame.x = -frame.x;
            }
            state.frames.insert(f.id, frame);
            Ok(())
        }
        Extra::CoordSys { origin, x, z, flip_x, flip_z } => {
            let o = resolve_point(doc, state, origin.as_ref().ok_or("Select the origin: a vertex, an edge's end or middle, a point, or the part origin.")?)?;
            let mut zd = match z {
                Some(a) => resolve_axis(doc, state, a)?.1,
                None => DVec3::Z,
            };
            if *flip_z {
                zd = -zd;
            }
            let mut xd = match x {
                Some(a) => resolve_axis(doc, state, a)?.1,
                None if zd.cross(DVec3::X).length() > 1e-6 => DVec3::X,
                None => DVec3::Y,
            };
            if *flip_x {
                xd = -xd;
            }
            let xd = (xd - zd * xd.dot(zd)).try_normalize().ok_or("The X and Z directions must not be parallel.")?;
            let frame = Frame { origin: o, x: xd, y: zd.normalize().cross(xd) };
            state.triads.insert(f.id, frame);
            // Its XY plane takes sketches.
            state.frames.insert(f.id, frame);
            Ok(())
        }
    }
}

/// The faces of each solid that the references are, as ids.
fn face_ids(state: &State, faces: &[FaceRef]) -> Result<HashMap<usize, Vec<u64>>, String> {
    let info = faces_of(state.all());
    let mut per: HashMap<usize, Vec<u64>> = HashMap::new();
    for r in faces {
        let x = resolve_face(&info, r).ok_or("A selected face no longer exists. Edit the feature and reselect it.")?;
        let v = per.entry(x.solid).or_default();
        if !v.contains(&x.id) {
            v.push(x.id);
        }
    }
    Ok(per)
}

/// Draft: faces turned about where they meet the neutral plane.
fn draft(doc: &Document, state: &mut State, neutral: &Option<PlaneRef>, faces: &[FaceRef], angle_deg: f64, reverse: bool, how: DraftHow) -> Result<(), String> {
    let n = plane_frame(doc, state, neutral.as_ref().ok_or("Select the neutral plane: a plane or a flat face.")?)?;
    let mut per = face_ids(state, faces)?;
    if how != DraftHow::None {
        let Some(PlaneRef::Face(r)) = neutral else { return Err("To take all faces, or the inner or outer ones, select a flat face as the neutral plane.".into()) };
        let (i, ids) = around_face(state, r, how)?;
        let all = per.entry(i).or_default();
        all.extend(ids);
        all.sort_unstable();
        all.dedup();
    }
    if per.values().all(Vec::is_empty) {
        return Err("Select the faces to draft.".into());
    }
    if !(angle_deg.abs() > 1e-6 && angle_deg.abs() < 89.0) {
        return Err("The draft angle must be between 0 and 89 degrees.".into());
    }
    let pull = if reverse { -n.normal() } else { n.normal() };
    let solids = state.body.len();
    for (i, ids) in per {
        if i >= solids {
            return Err("Draft works on solid bodies.".into());
        }
        let made = state.body[i].draft_faces(&ids, k(pull), k(n.origin), k(n.normal()), angle_deg.to_radians()).map_err(|e| format!("The draft could not be made: {}", msg(e)))?;
        let mut made = made.into_iter();
        state.body[i] = made.next().ok_or("The draft left no solid.")?;
        state.body.extend(made);
    }
    Ok(())
}

/// The faces that share an edge with a flat face: all of them, those around
/// its outside, or those around the holes in it.
fn around_face(state: &State, r: &FaceRef, how: DraftHow) -> Result<(usize, Vec<u64>), String> {
    let info = faces_of(state.all());
    let hit = resolve_face(&info, r).ok_or("The neutral face no longer exists.")?;
    let body = state.body.get(hit.solid).ok_or("Draft works on solid bodies.")?;
    let face = body.iter_face().find(|x| x.id() == hit.id).ok_or("The neutral face no longer exists.")?;
    let rim: Vec<(u64, Vec<DVec3>)> = face.iter_edge().map(|e| (e.id(), polyline(e))).collect();
    // Its edges by the loops they make; the outer loop reaches farthest.
    let mut group: Vec<usize> = (0..rim.len()).collect();
    for _ in 0..rim.len() {
        for i in 0..rim.len() {
            for j in 0..rim.len() {
                let (a, b) = (&rim[i].1, &rim[j].1);
                let meet = [a[0], a[a.len() - 1]].iter().any(|p| [b[0], b[b.len() - 1]].iter().any(|q| p.distance(*q) < 1e-6));
                if meet && group[j] > group[i] {
                    group[j] = group[i];
                }
            }
        }
    }
    let span = |g: usize| {
        let p: Vec<DVec3> = rim.iter().zip(&group).filter(|x| *x.1 == g).flat_map(|x| x.0.1.iter().copied()).collect();
        let (lo, hi) = p.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), q| (l.min(*q), h.max(*q)));
        (hi - lo).length()
    };
    let outer = group.iter().copied().max_by(|a, b| span(*a).total_cmp(&span(*b))).ok_or("The neutral face has no edges.")?;
    let wanted: Vec<u64> = rim.iter().zip(&group).filter(|(_, g)| match how { DraftHow::None => false, DraftHow::AllFaces => true, DraftHow::OuterFaces => **g == outer, DraftHow::InnerFaces => **g != outer }).map(|x| x.0.0).collect();
    let ids: Vec<u64> = body.iter_face().filter(|x| x.id() != hit.id && x.iter_edge().any(|e| wanted.contains(&e.id()))).map(|x| x.id()).collect();
    if ids.is_empty() {
        return Err("The neutral face has no such faces around it.".into());
    }
    Ok((hit.solid, ids))
}

/// Move Face: faces offset along their normals, or moved or turned with
/// what they bound (a hole, a boss), the faces around them following.
#[allow(clippy::too_many_arguments)]
fn move_face(doc: &Document, state: &mut State, faces: &[FaceRef], how: FaceMove, distance: f64, reverse: bool, delta: DVec3, axis: &Option<AxisRef>, angle_deg: f64) -> Result<(), String> {
    if faces.is_empty() {
        return Err("Select the faces to move.".into());
    }
    let per = face_ids(state, faces)?;
    let solids = state.body.len();
    if per.keys().any(|i| *i >= solids) {
        return Err("Move Face works on the faces of solid bodies.".into());
    }
    let info = faces_of(state.all());
    let picked: Vec<&FaceInfo> = faces.iter().filter_map(|r| resolve_face(&info, r)).collect();
    // Moving flat faces along their normals is offsetting them.
    let along = match how {
        FaceMove::Offset => Some(if reverse { -distance } else { distance }),
        FaceMove::Translate => {
            if delta.length() < 1e-9 {
                return Err("Give the distance to move in X, Y or Z.".into());
            }
            let first = picked.first().map_or(0.0, |f| f.normal.dot(delta));
            let same = picked.iter().all(|f| f.planar && f.normal.cross(delta.normalize()).length() < 1e-6 && (f.normal.dot(delta) - first).abs() < 1e-9);
            same.then_some(first)
        }
        FaceMove::Rotate => None,
    };
    if let Some(by) = along {
        if by.abs() < 1e-9 {
            return Err("The distance must not be zero.".into());
        }
        for (i, ids) in per {
            let made = state.body[i].offset_faces(&ids, by).map_err(|e| format!("The faces cannot be moved so far: {}", msg(e)))?;
            let mut made = made.into_iter();
            state.body[i] = made.next().ok_or("Moving the faces left no solid.")?;
            state.body.extend(made);
        }
        return Ok(());
    }
    // Otherwise the faces are taken away (their neighbours closing the gap),
    // and what they made is put back moved.
    let turn = match how {
        FaceMove::Rotate => {
            if angle_deg.abs() < 1e-9 {
                return Err("The angle must not be zero.".into());
            }
            Some(resolve_axis(doc, state, axis.as_ref().ok_or("Select the axis to turn about: an edge, an axis, or a cylindrical face.")?)?)
        }
        _ => None,
    };
    let place = |s: Solid| -> Result<Solid, String> {
        Ok(match turn {
            Some((o, d)) => s.rotate(k(o), k(d), if reverse { -angle_deg } else { angle_deg }.to_radians()),
            None => s.translate(k(delta)),
        })
    };
    let go = |p: DVec3| match turn {
        Some((o, d)) => o + glam::DQuat::from_axis_angle(d.normalize(), if reverse { -angle_deg } else { angle_deg }.to_radians()) * (p - o),
        None => p + delta,
    };
    for (i, ids) in per {
        // Why they could not be moved there directly, said if the rest fails as well.
        #[allow(unused_mut, unused_assignments)]
        let mut first: Option<String> = None;
        // Our own kernel can give them another place right away.
        #[cfg(feature = "own")]
        {
            let turn = turn.map(|(o, d)| (k(o), k(d), if reverse { -angle_deg } else { angle_deg }.to_radians()));
            match state.body[i].place_faces(&ids, turn, k(if turn.is_some() { DVec3::ZERO } else { delta })) {
                Ok(made) => {
                    let mut made = made.into_iter();
                    state.body[i] = made.next().ok_or("Moving the faces left no solid.")?;
                    state.body.extend(made);
                    continue;
                }
                // (Where they only slide along themselves the faces stay, but
                // what they bound is still carried along below, as with OCCT:
                // a boss slid along its own side moves.)
                Err(e) => first = Some(e.to_string()),
            }
        }
        // Face ids belong to this very shape: not to a copy of it.
        let why = || {
            let there = first.as_ref().map_or(String::new(), |e| format!(" (and where they would go, {})", e.trim_end_matches('.')));
            format!("The faces cannot be moved this way: the faces around them cannot close the gap they leave{there}. Select all the faces of the hole or boss, or use Offset.")
        };
        let gap = |_| why();
        let orig = state.body[i].clone();
        // What the faces made, taken away and put back moved. With `whole`
        // the piece carried must go all into the material (or all out of it):
        // one that also bounds what stays open would leave slivers behind.
        // `long`: and drawn out where they end in the open (or in the body, a
        // boss), as a hole through a plate must still go through it leaning.
        let carry = |healed: Vec<Solid>, whole: bool, long: bool| -> Result<Vec<Solid>, String> {
            let mut added = vec![orig.clone()];
            apply_op(&mut added, &healed, Op::Cut)?;
            let mut removed = healed.clone();
            apply_op(&mut removed, std::slice::from_ref(&orig), Op::Cut)?;
            let sum = |v: &[Solid]| v.iter().map(|s| s.volume()).sum::<f64>();
            let want = sum(&healed);
            let mut out = healed;
            let added: Vec<Solid> = added.into_iter().filter(|s| s.volume().abs() > 1e-6).collect();
            let removed: Vec<Solid> = removed.into_iter().filter(|s| s.volume().abs() > 1e-6).collect();
            let want = want + sum(&added) - sum(&removed);
            let ends = [(&added, true), (&removed, false)].map(|(v, boss)| v.iter().flat_map(|s| ends_of(s, &orig, boss)).collect::<Vec<_>>());
            let (added, removed) = if long {
                if ends.iter().all(|e| e.is_empty()) {
                    return Err("nothing of it ends in the open".into());
                }
                // A hole well past them, or, where that runs into something,
                // as far as they go out of their own place. A boss only where
                // it comes away from the body, and no farther than that: its
                // other end goes in deeper, but not out on the far side.
                let gap = |(p, n): (DVec3, DVec3)| -n.dot(go(p) - p);
                let all = |v: &[Solid], boss: bool| v.iter().flat_map(|s| end_triangles(s, &orig, boss)).collect::<Vec<_>>();
                let (roots, mouths) = (all(&added, true), all(&removed, false));
                if roots.iter().any(|e| gap(*e) < 1e-9 && !out.iter().any(|s| s.contains(k(go(e.0))))) {
                    return Err("it comes out on the other side".into());
                }
                let far = mouths.iter().map(|(p, _)| p.distance(go(*p))).fold(0.0, f64::max) * 1.5 + 0.1;
                let least = mouths.iter().map(|e| gap(*e).abs()).fold(0.0, f64::max) * 1.1 + 0.1;
                let away = roots.iter().map(|e| gap(*e)).fold(0.0, f64::max) * 1.1 + 0.1;
                let out = |v: &[Solid], boss: bool| {
                    let long = |s: &Solid, far: f64| drawn_out(s.clone(), &orig, boss, far, &|e| !boss || gap(e) >= 1e-9);
                    v.iter().map(|s| if boss { long(s, away) } else { long(s, far).or_else(|_| long(s, least.min(far))) }).collect::<Result<Vec<_>, String>>()
                };
                (out(&added, true)?, out(&removed, false)?)
            } else {
                (added, removed)
            };
            let added: Vec<Solid> = added.into_iter().map(place).collect::<Result<_, _>>()?;
            let removed: Vec<Solid> = removed.into_iter().map(place).collect::<Result<_, _>>()?;
            apply_op(&mut out, &added, Op::Add)?;
            if !removed.is_empty() {
                apply_op(&mut out, &removed, Op::Cut)?;
            }
            if whole && (sum(&out) - want).abs() > 1e-6 * want.abs() + 1e-3 {
                return Err("The faces cannot be moved this way: what they bound would not go along whole.".into());
            }
            // A hole that was open there is open still, not closed by a skin;
            // and a boss stands on the body still, with no gap under it.
            let holds = |p: DVec3| out.iter().any(|s| s.contains(k(p)));
            if ends[0].iter().any(|p| !holds(go(*p))) || ends[1].iter().any(|p| holds(go(*p))) {
                return Err("The faces cannot be moved this way: what they bound would come off, or be closed up.".into());
            }
            Ok(out)
        };
        // Our own kernel takes a whole pocket or boss away where one wall is
        // given, as Delete Face does. Where that would not go along whole (a
        // boss turned about its own edge, a groove round a rod slid sideways),
        // it is that or what the faces' neighbours close: whichever changes
        // the solid less, as the other took more than was asked for. And
        // nothing may come apart.
        #[cfg(feature = "own")]
        let out = {
            let was = orig.volume();
            let less = |h: &[Solid]| (h.iter().map(|s| s.volume()).sum::<f64>() - was).abs();
            let (taken, healed) = state.body[i].delete_and_heal_faces(&ids);
            match taken.clone().ok_or(String::new()).and_then(|h| carry(h.clone(), true, false).or_else(|_| carry(h, false, true).and_then(|v| if v.len() == 1 { Ok(v) } else { Err(String::new()) }))) {
                Ok(out) => out,
                Err(_) => {
                    let healed = healed.map_err(gap);
                    let first = matches!((&taken, &healed), (Some(t), Ok(h)) if less(t) < less(h) * (1.0 - 1e-6));
                    let healed = || healed.and_then(|h| carry(h.clone(), false, false).or_else(|e| carry(h, false, true).map_err(|_| e)));
                    let taken = || taken.and_then(|h| carry(h, false, false).ok()).filter(|v| v.len() == 1);
                    if first { taken().map_or_else(healed, Ok)? } else { healed().or_else(|e| taken().ok_or(e))? }
                }
            }
        };
        // What came of it must be about what the faces sweep on their way;
        // where they only slide along themselves, no more than a part of it.
        #[cfg(feature = "own")]
        {
            let turn = turn.map(|(o, d)| (k(o), k(d), if reverse { -angle_deg } else { angle_deg }.to_radians()));
            let swept = state.body[i].swept(&ids, turn, k(if turn.is_some() { DVec3::ZERO } else { delta }));
            let came = out.iter().map(|s| s.volume()).sum::<f64>() - orig.volume();
            let by = k(if turn.is_some() { DVec3::ZERO } else { delta });
            if !cadrum::moved::likely(swept, came, &|| state.body[i].arrived(&out, &ids, turn, by)) {
                return Err(why());
            }
        }
        #[cfg(not(feature = "own"))]
        let out = {
            let healed = state.body[i].heal_faces(&ids).map_err(gap)?;
            carry(healed.clone(), false, false).or_else(|e| carry(healed, false, true).map_err(|_| e))?
        };
        let mut out = out.into_iter();
        state.body[i] = out.next().ok_or("Moving the faces left no solid.")?;
        state.body.extend(out);
    }
    Ok(())
}

/// How far beside a face it is asked what is there.
const BESIDE: f64 = 0.01;

/// The places just outside a piece (the filling of a hole, or a boss) where it
/// ends in the open, a boss in the body: not at its walls.
fn ends_of(piece: &Solid, body: &Solid, boss: bool) -> Vec<DVec3> {
    end_triangles(piece, body, boss).into_iter().map(|x| x.0).collect()
}

/// The same, and the way out there.
fn end_triangles(piece: &Solid, body: &Solid, boss: bool) -> Vec<(DVec3, DVec3)> {
    let Ok(m) = super::mesh_of(&[piece], &super::faces_of([piece].into_iter())) else { return vec![] };
    let at = |i: u32| { let p = m.positions[i as usize]; DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64) };
    let mut all: Vec<(f64, DVec3, DVec3)> = m
        .indices
        .chunks_exact(3)
        .filter_map(|t| {
            let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
            let n = (b - a).cross(c - a);
            Some((n.length(), (a + b + c) / 3.0, n.try_normalize()?))
        })
        .collect();
    // (The largest of them tell enough.)
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.truncate(400);
    // (Its walls lie on the body's own faces: there it is the other way round.)
    all.into_iter().map(|(_, p, n)| (p + n * BESIDE, n)).filter(|(p, _)| body.contains(k(*p)) == boss).collect()
}

/// A piece with its open ends (those `which` says) `far` farther out; not where something of the
/// body is in the way there (or, for a boss, where the body ends).
fn drawn_out(piece: Solid, body: &Solid, boss: bool, far: f64, which: &dyn Fn((DVec3, DVec3)) -> bool) -> Result<Solid, String> {
    let ends: Vec<DVec3> = end_triangles(&piece, body, boss).into_iter().filter(|e| which(*e)).map(|e| e.0).collect();
    let ids: Vec<u64> = piece
        .iter_face()
        .filter(|f| {
            ends.iter().any(|p| d(f.project(k(*p)).0).distance(*p) < BESIDE * 1.01)
        })
        .map(|f| f.id())
        .collect();
    if ids.is_empty() {
        return Ok(piece);
    }
    let was = piece.volume();
    let made = piece.offset_faces(&ids, far).map_err(msg)?;
    let [long] = <[Solid; 1]>::try_from(made).map_err(|_| "its ends come apart".to_string())?;
    let shared: f64 = bodies_of(b(&long) * b(body))?.iter().map(|s| s.volume()).sum();
    let tol = 1e-6 * was.abs() + 1e-3;
    if if boss { long.volume() - shared > tol } else { shared > tol } {
        return Err("something is in the way".into());
    }
    Ok(long)
}

fn msg(e: impl std::fmt::Debug) -> String {
    let t = format!("{e:?}");
    t.split('"').nth(1).map_or(t.clone(), String::from)
}

/// The lines of a sketch, open ones and closed ones, in space.
fn lines_of(doc: &Document, state: &State, sketch: FeatureId) -> Result<(Vec<Edge>, Frame), String> {
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let mut chains = profile::open_chains(s)?;
    for r in profile::regions(s) {
        chains.push(r.outer);
        chains.extend(r.holes);
    }
    let edges: Vec<Edge> = chains.iter().flatten().map(|x| seg_edges(x, &frame, DVec3::ZERO)).collect::<Result<_, _>>()?;
    if edges.is_empty() {
        return Err("The sketch has no lines to project.".into());
    }
    Ok((edges, frame))
}

fn along_edge(e: &Edge) -> Vec<DVec3> {
    e.approximation_segments(SHOWN).into_iter().map(d).collect()
}

/// Projected Curve, Sketch on Faces: the lines of the sketch carried along
/// its normal, or the direction given, onto the faces: to one side of the
/// sketch or to both, and on each face to where they come to it first.
fn projected_curve(doc: &Document, state: &State, sketch: FeatureId, faces: &[FaceRef], how: &Projection) -> Result<Vec<Edge>, String> {
    let (edges, frame) = lines_of(doc, state, sketch)?;
    if faces.is_empty() {
        return Err("Select the faces to project onto.".into());
    }
    let n = frame.normal();
    let mut dir = match &how.along {
        Some(a) => resolve_axis(doc, state, a)?.1.normalize_or_zero(),
        None => n,
    };
    if dir.dot(n).abs() < 1e-6 {
        return Err("The direction of projection lies in the plane of the sketch. Select another.".into());
    }
    // The side the sketch looks to, unless reversed.
    if (dir.dot(n) < 0.0) != how.reverse {
        dir = -dir;
    }
    // How far along the direction a point is from the sketch, and which point
    // of the sketch it is over.
    let over = |p: DVec3| {
        let t = (p - frame.origin).dot(n) / dir.dot(n);
        (t, p - dir * t)
    };
    let (mut out, mut behind, mut missed) = (vec![], false, None);
    for (i, ids) in face_ids(state, faces)? {
        let body = state.all()[i];
        for id in ids {
            let made = match body.project_edges(&edges, &[id], k(dir)) {
                Ok(made) => made,
                Err(e) => {
                    missed = Some(msg(e));
                    continue;
                }
            };
            if how.both {
                out.extend(made);
                continue;
            }
            // (Each piece by its middle.)
            let pts: Vec<Vec<DVec3>> = made.iter().map(along_edge).collect();
            let mid: Vec<(f64, DVec3)> = pts.iter().map(|p| over(p[p.len() / 2])).collect();
            let hidden = |i: usize| (0..made.len()).any(|j| j != i && mid[j].0 > -1e-6 && mid[j].0 < mid[i].0 - 1e-6 && {
                let ways: Vec<(f64, DVec3)> = pts[j].iter().map(|p| over(*p)).collect();
                ways.windows(2).any(|w| {
                    let ab = w[1].1 - w[0].1;
                    let t = ((mid[i].1 - w[0].1).dot(ab) / ab.length_squared().max(1e-18)).clamp(0.0, 1.0);
                    (w[0].1 + ab * t).distance(mid[i].1) < 0.05 && w[0].0 + (w[1].0 - w[0].0) * t < mid[i].0 - 1e-6
                })
            });
            let keep: Vec<bool> = (0..made.len()).map(|i| mid[i].0 > -1e-6 && !hidden(i)).collect();
            behind |= mid.iter().any(|m| m.0 <= -1e-6);
            out.extend(made.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0));
        }
    }
    match (out.is_empty(), behind, missed) {
        (false, ..) => Ok(out),
        (_, true, _) => Err("The faces are on the other side of the sketch. Turn on Reverse Projection, or Bi-directional.".into()),
        (_, _, Some(why)) => Err(why),
        _ => Err("The sketch does not meet the faces.".into()),
    }
}

/// Projected Curve, Sketch on Sketch: each sketch carried along its own
/// normal is a surface; the curve is where the two cross.
fn sketch_on_sketch(doc: &Document, state: &State, one: FeatureId, two: FeatureId) -> Result<Vec<Edge>, String> {
    let ((a, fa), (b, fb)) = (lines_of(doc, state, one)?, lines_of(doc, state, two)?);
    let (na, nb) = (fa.normal(), fb.normal());
    if na.cross(nb).length() < 1e-6 {
        return Err("The two sketches lie on parallel planes: they must be at an angle to each other.".into());
    }
    // The surface of the first, as far as the second reaches along it.
    let (lo, hi) = b.iter().flat_map(along_edge).map(|p| (p - fa.origin).dot(na)).fold((f64::MAX, f64::MIN), |(l, h), t| (l.min(t), h.max(t)));
    let more = (hi - lo) * 0.05 + 1.0;
    let from = k(na * (lo - more));
    let moved: Vec<Edge> = a.iter().map(|e| e.clone().translate(from)).collect();
    let sheets = Solid::extrude_surface(&moved, k(na * (hi - lo + 2.0 * more))).map_err(|e| msg(e))?;
    let mut out = vec![];
    for s in &sheets {
        let ids: Vec<u64> = s.iter_face().map(|f| f.id()).collect();
        // (Those that do not meet this piece say so; others may.)
        out.extend(s.project_edges(&b, &ids, k(nb)).unwrap_or_default());
    }
    if out.is_empty() {
        return Err("The two sketches do not meet: seen along both planes, they must overlap.".into());
    }
    Ok(out)
}

/// Split Line: the faces divided where the sketch, carried along its
/// normal both ways, crosses them.
fn split_line(doc: &Document, state: &mut State, sketch: FeatureId, faces: &[FaceRef]) -> Result<(), String> {
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let mut chains = profile::open_chains(s)?;
    for r in profile::regions(s) {
        chains.push(r.outer);
        chains.extend(r.holes);
    }
    if chains.is_empty() {
        return Err("The sketch has no lines to split with.".into());
    }
    let far = state.info.iter().map(|b| b.center.distance(frame.origin) + b.volume.abs().cbrt() * 3.0).fold(100.0f64, f64::max) * 2.0;
    let n = frame.normal();
    let mut tools = vec![];
    for c in &chains {
        let edges: Vec<Edge> = c.iter().map(|x| seg_edges(x, &frame, -n * far)).collect::<Result<_, _>>()?;
        tools.extend(Solid::extrude_surface(&edges, k(n * (2.0 * far))).map_err(|e| format!("{e:?}"))?);
    }
    let solids = state.body.len();
    let before: usize = state.body.iter().map(|b| b.iter_face().count()).sum();
    for tool in &tools {
        let per: Vec<(usize, Vec<u64>)> = if faces.is_empty() { (0..solids).map(|i| (i, vec![])).collect() } else { face_ids(state, faces)?.into_iter().collect() };
        for (i, ids) in per {
            if i >= solids {
                return Err("Split Line works on the faces of solid bodies.".into());
            }
            // A tool that misses this body leaves it as it is.
            if let Ok(made) = state.body[i].split_faces(&ids, tool) {
                if let Some(b) = made.into_iter().next() {
                    state.body[i] = b;
                }
            }
        }
    }
    let after: usize = state.body.iter().map(|b| b.iter_face().count()).sum();
    if after <= before {
        return Err("The sketch does not cross the selected faces. Sketch on a plane facing them.".into());
    }
    Ok(())
}

/// What a reference of a plane is, in the model as it is now.
fn plane_geo(doc: &Document, state: &State, r: &mendy_document::extra::GeoRef) -> Result<mendy_document::planes::PlaneGeo, String> {
    use mendy_document::extra::GeoRef;
    use mendy_document::planes::PlaneGeo;
    Ok(match r {
        GeoRef::Point(p) => PlaneGeo::Point(resolve_point(doc, state, p)?),
        GeoRef::Plane(p) => PlaneGeo::Plane(plane_frame(doc, state, p)?),
        GeoRef::Edge(e) => PlaneGeo::edge(&edge_points(state, e)?).ok_or("The edge is too short.")?,
        GeoRef::Line(a) => {
            let (at, dir) = resolve_axis(doc, state, a)?;
            let sketch = if let AxisRef::Sketch(id, _) = a { Some(get_sketch(doc, state, *id)?.1.normal()) } else { None };
            PlaneGeo::Line { at, dir, sketch }
        }
        GeoRef::Round(r) => {
            let faces = faces_like(state.all(), r);
            resolve_face(&faces, r).and_then(|f| f.round()).ok_or("The face no longer exists. Edit the feature and reselect it.")?
        }
        GeoRef::Curve(id) => PlaneGeo::Curve(curve_ends(doc, state, *id)?.map(|(p, t)| (p, t.normalize_or_zero()))),
    })
}

/// A plane through points, edges and a plane, as [`mendy_document::extra::old_plane`] says.
fn plane_through(doc: &Document, state: &State, refs: &[mendy_document::extra::GeoRef]) -> Result<Frame, String> {
    use mendy_document::extra::GeoRef;
    mendy_document::extra::plane_through_ready(refs)?;
    let (mut pts, mut lines, mut plane) = (vec![], vec![], None);
    for r in refs {
        match r {
            GeoRef::Point(p) => pts.push(resolve_point(doc, state, p)?),
            GeoRef::Edge(e) => {
                let ps = edge_points(state, e)?;
                let (a, b) = (ps[0], *ps.last().unwrap());
                let straight = a.distance(b) > 1e-9 && ps.iter().all(|p| (p - a).cross(b - a).length() < 1e-6 * (b - a).length().max(1.0));
                if straight {
                    lines.push((a, (b - a).normalize(), None));
                } else {
                    // A curved edge: the plane it lies in.
                    let (c, axis) = circle_from_polyline(&ps).ok_or("The edge is neither straight nor flat.")?;
                    lines.push((c, axis, Some(axis)));
                }
            }
            GeoRef::Plane(p) => plane = Some(plane_frame(doc, state, p)?),
            _ => {}
        }
    }
    let frame = |o: DVec3, x: DVec3, n: DVec3| -> Result<Frame, String> {
        let n = n.try_normalize().ok_or("These references do not make a plane: they lie in a line.")?;
        let x = (x - n * x.dot(n)).try_normalize().unwrap_or_else(|| Frame::from_normal(o, n).x);
        Ok(Frame { origin: o, x, y: n.cross(x) })
    };
    match (pts.len(), lines.len(), plane) {
        (3, 0, None) => frame(pts[0], pts[1] - pts[0], (pts[1] - pts[0]).cross(pts[2] - pts[0])),
        (1, 1, None) => match lines[0] {
            (c, _, Some(axis)) => frame(c, pts[0] - c, axis).map(|f| Frame { origin: pts[0], ..f }),
            (a, d, None) => frame(a, d, d.cross(pts[0] - a)).map_err(|_| "The point lies on the line.".to_string()),
        },
        (0, 2, None) => {
            let ((a, d, ca), (b, e, _)) = (lines[0], lines[1]);
            if let Some(axis) = ca {
                return frame(a, b - a, axis);
            }
            let n = d.cross(e);
            let n = if n.length() < 1e-9 { d.cross(b - a) } else { n };
            if n.length() > 1e-9 && (b - a).dot(n.normalize()).abs() > 1e-4 * (b - a).length().max(1.0) {
                return Err("The two edges do not lie in one plane.".into());
            }
            frame(a, d, n)
        }
        (1, 0, Some(f)) => {
            let n = f.normal();
            Ok(Frame { origin: f.origin + n * n.dot(pts[0] - f.origin), x: f.x, y: f.y })
        }
        (0, 1, Some(f)) => {
            let (a, d, _) = lines[0];
            frame(a, d, d.cross(f.normal())).map_err(|_| "The edge is square to the plane: any plane through it is. Pick a point instead.".to_string())
        }
        _ => Err("Select three points, an edge and a point, two edges, a point and a plane, or an edge and a plane.".into()),
    }
}

/// Rotation about `axis` through the origin.
fn turn(axis: DVec3, angle: f64) -> impl Fn(DVec3) -> DVec3 {
    let (s, c) = angle.sin_cos();
    move |v: DVec3| v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
}

/// The body with every face moved outwards.
pub(super) fn grown(s: &Solid, by: f64) -> Result<Solid, String> {
    if by <= 1e-9 {
        return Ok(s.clone());
    }
    let (v, area) = (s.volume(), s.area());
    let fits = |g: &Solid| g.is_closed() && g.volume() > v + area * by * 0.5;
    if let Some(g) = s.offset(by, s.iter_face()).ok().filter(fits) {
        return Ok(g);
    }
    // With round corners it works on more shapes.
    let skin = s.shell(by, std::iter::empty()).map_err(|_| "The tool body cannot be enlarged by this thickness and clearance.")?;
    bodies_of(b(s) + b(&skin))?.into_iter().find(fits).ok_or("The tool body cannot be enlarged by this thickness and clearance.".into())
}

#[allow(clippy::too_many_arguments)]
fn indent(f: &Feature, state: &mut State, target: &Option<BodyMark>, faces: &[FaceRef], keep: bool, cut: bool, thickness: f64, clearance: f64) -> Result<(), String> {
    let t = bodies(state, target.as_slice())?;
    let [t] = t[..] else { return Err("Select the target body.".into()) };
    if clearance < 0.0 || (!cut && thickness <= 1e-6) {
        return Err("The thickness must be greater than zero, and the clearance not less.".into());
    }
    let info = faces_of(&state.body);
    // The tool bodies, with the corners of their picked faces.
    let mut tools: Vec<(usize, Vec<Vec<DVec3>>)> = vec![];
    for r in faces {
        let hit = resolve_face(&info, r).ok_or("A referenced face no longer exists. Edit the feature and reselect it.")?;
        if hit.solid == t {
            return Err("The tool body region must be on another body than the target.".into());
        }
        let fc = state.body[hit.solid].iter_face().find(|x| x.id() == hit.id).ok_or("A referenced face no longer exists.")?;
        let corners = fc.iter_edge().flat_map(|e| [d(e.start_point()), d(e.end_point())]).collect();
        match tools.iter_mut().find(|x| x.0 == hit.solid) {
            Some(x) => x.1.push(corners),
            None => tools.push((hit.solid, vec![corners])),
        }
    }
    if tools.is_empty() {
        return Err("Select a face of the tool body.".into());
    }
    let body = &state.body[t];
    let mut walls: Vec<Solid> = vec![];
    let mut spaces: Vec<Solid> = vec![];
    for (i, picked) in &tools {
        let tool = &state.body[*i];
        spaces.push(grown(tool, clearance)?);
        if cut {
            continue;
        }
        // The target divides the tool. Which parts are picked?
        let parts = bodies_of(b(tool) - b(body))?;
        let mut on = vec![false; parts.len()];
        for corners in picked {
            let touches = |p: &Solid| p.iter_edge().flat_map(|e| [d(e.start_point()), d(e.end_point())]).any(|q| corners.iter().any(|c| c.distance(q) < 1e-5));
            // A face on both sides stands for the larger one.
            if let Some(j) = (0..parts.len()).filter(|j| touches(&parts[*j])).max_by(|a, c| parts[*a].volume().total_cmp(&parts[*c].volume())) {
                on[j] = true;
            }
        }
        let chosen: Vec<&Solid> = parts.iter().zip(&on).filter(|(_, on)| **on == keep).map(|(p, _)| p).collect();
        if chosen.is_empty() {
            return Err(if keep { "The selected face lies inside the target. Select a face where the tool sticks out." } else { "The tool does not stick out of the target on the other side." }.into());
        }
        for hull in bodies_of(b(&grown(tool, clearance + thickness)?) - b(body))? {
            for p in &chosen {
                if bodies_of(b(&hull) * b(p))?.iter().map(|s| s.volume()).sum::<f64>() > 1e-9 {
                    walls.push(hull);
                    break;
                }
            }
        }
    }
    let all = |v: &[Solid], mut acc: Boolean<Solid>, add: bool| {
        for s in v {
            acc = if add { acc + b(s) } else { acc - b(s) };
        }
        acc
    };
    let before = body.volume();
    let joined = cleaned(bodies_of(all(&walls, b(body), true))?);
    let mut made = vec![];
    for s in &joined {
        made.extend(bodies_of(all(&spaces, b(s), false))?);
    }
    let made = cleaned(made);
    if made.is_empty() {
        return Err("Nothing is left of the target body.".into());
    }
    if cut && made.len() == 1 && (made[0].volume() - before).abs() < 1e-9 * before {
        return Err("The tool body does not meet the target body.".into());
    }
    state.body.splice(t..=t, made);
    // Only for the preview: an indent cannot be patterned.
    let (solids, op) = if cut { (spaces, Op::Cut) } else { (walls, Op::Add) };
    state.tools.insert(f.id, Rc::new(Tool { solids, op }));
    Ok(())
}

fn rib(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, thickness: f64, flip: bool, how: RibHow) -> Result<(), String> {
    let (s, fr) = get_sketch(doc, state, sketch)?;
    let mut lo = DVec2::INFINITY;
    let mut hi = DVec2::NEG_INFINITY;
    let (mut blo, mut bhi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for x in &state.body {
        let [p, q] = x.bounding_box();
        let (p, q) = (d(p), d(q));
        blo = blo.min(p);
        bhi = bhi.max(q);
        for i in 0..8 {
            let c = fr.to_local(DVec3::new(if i & 1 == 0 { p.x } else { q.x }, if i & 2 == 0 { p.y } else { q.y }, if i & 4 == 0 { p.z } else { q.z }));
            lo = lo.min(c);
            hi = hi.max(c);
        }
    }
    if let Some((p, q)) = s.bounds() {
        lo = lo.min(p);
        hi = hi.max(q);
    }
    let (center, r) = ((lo + hi) * 0.5, (hi - lo).max_element() * 0.75 + 10.0);
    let mut tool = vec![];
    // Which side of the sketch the thickness lies on.
    let (from, to) = match how.side {
        RibSide::First => (0.0, thickness),
        RibSide::Both => (-thickness / 2.0, thickness / 2.0),
        RibSide::Second => (-thickness, 0.0),
    };
    let n = fr.normal();
    for c in profile::open_chains(s)? {
        let slab = if how.normal {
            // A wall along the lines, square to the sketch, to the model.
            let outer = profile::ribbon(&c, from, to)?;
            let edges = region_edges(&Region { outer, holes: vec![] }, &fr, DVec3::ZERO)?;
            let far = (bhi - blo).length() * 2.0 + thickness + 10.0;
            Solid::extrude(&edges, k(if flip { n } else { -n } * far)).map_err(|e| format!("{e:?}"))?
        } else {
            let c = if flip { profile::reversed(&c) } else { c };
            let outer = profile::close_chain(&c, center, r)?;
            let edges = region_edges(&Region { outer, holes: vec![] }, &fr, n * from)?;
            Solid::extrude(&edges, k(n * thickness)).map_err(|e| format!("{e:?}"))?
        };
        let mut left = b(&slab);
        for x in &state.body {
            left = left - b(x);
        }
        // Keep what is enclosed by the model; the rest runs off into space.
        for piece in bodies_of(left)? {
            let [p, q] = piece.bounding_box();
            let (p, q) = (d(p), d(q));
            if (p - blo).min_element() > -0.01 && (bhi - q).min_element() > -0.01 {
                tool.push(piece);
            }
        }
    }
    if tool.is_empty() {
        return Err("The rib does not meet the model on this side. Flip the material side.".into());
    }
    apply_to(state, &tool, Op::Add)?;
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Add }));
    Ok(())
}

fn thread(f: &Feature, state: &mut State, edge: &EdgeRef, pitch: f64, length: f64, reverse: bool, left: bool, how: &ThreadHow) -> Result<(), String> {
    let map = resolve_edges(state, std::slice::from_ref(edge), &[])?;
    let (si, ei) = map.into_iter().next().ok_or("The edge no longer exists.")?;
    let pts = polyline(state.body.get(si).ok_or("Select an edge of a solid body.")?.iter_edge().nth(ei[0]).ok_or("The edge no longer exists.")?);
    let (o, n) = circle_from_polyline(&pts).ok_or("Select a circular edge.")?;
    let r = pts[0].distance(o);
    let x = (pts[0] - o).normalize();
    let starts = how.starts.clamp(1, 12);
    // How far one turn climbs, with more than one thread beside each other.
    let lead = pitch * starts as f64;
    let length = how.revolutions.map_or(length, |n| n * lead);
    let step = (pitch * 0.05).min(length * 0.05);
    // Which way the cylinder runs, and whether it is a shaft or a hole.
    let inside = |dir: DVec3, at: f64, on: f64| state.body[si].contains(k(o + x * at + dir * on));
    let kind = |dir: DVec3, step: f64| match (inside(dir, r * 0.995, step), inside(dir, r * 1.005, step)) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    };
    // (Where a pipe begins to bend it runs on both ways at first: the way that
    // it still does some way on.)
    let far = (length * 0.5).min(r * 0.5);
    let ways = [n, -n].map(|dir| kind(dir, step).map(|shaft| (dir, shaft, kind(dir, far) == Some(shaft))));
    let found = ways.into_iter().flatten().max_by_key(|w| (w.2, w.0 == n)).map(|w| (w.0, w.1));
    let (mut axis, shaft) = found.ok_or("The edge does not belong to a shaft or a hole.")?;
    if reverse {
        axis = -axis;
    }
    let depth = pitch * 0.6134;
    if depth >= r * 0.9 || pitch <= 1e-3 || length <= 1e-3 {
        return Err("The pitch does not suit this diameter.".into());
    }
    // Loose, for printing: the whole thread lies so much deeper, crests and
    // all. The shaft is turned down first, or the hole widened.
    let loose = how.clearance / 2.0;
    if loose < 0.0 || loose >= depth.min(r - depth) {
        return Err("The clearance is too large for this thread.".into());
    }
    let mut first = vec![];
    if loose > 0.0 && !how.extrude {
        let (inner, outer) = if shaft { (r - loose, r + 0.01) } else { (r - 0.01, r + loose) };
        let from = if how.offset > 1e-9 { how.offset } else { -0.01 };
        let by = k(axis * (how.offset + length + pitch * 0.46 - from));
        let ring = (b(&Solid::cylinder(outer, by)) - b(&Solid::cylinder(inner, by))).build_vec().map_err(|e| format!("{e:?}"))?;
        first.extend(ring.into_iter().map(|s| s.translate(k(o + axis * from))));
        apply_to(state, &first, Op::Cut)?;
    }
    // Cut in, it begins a turn before, to run in from outside; put on, right
    // where it should.
    let x = glam::DQuat::from_axis_angle(axis, how.start_deg.to_radians()) * x;
    let run_in = if how.extrude || how.offset > 1e-9 { 0.0 } else { pitch };
    let start = o + axis * (how.offset - run_in);
    let mut spine = crate::helix_edges(r, lead, (length + run_in) / lead, axis, x, start)?;
    if left {
        spine = spine.into_iter().map(|e| e.mirror(k(start), k(axis.cross(x)))).collect();
    }
    let s = if shaft { 1.0 } else { -1.0 };
    let (open, mut w) = (pitch * 0.1, pitch * 0.46);
    // (Put on, it is so much lower instead, its sides as steep.)
    let depth = if how.extrude {
        w *= (depth + open - loose) / (depth + open);
        depth - loose
    } else {
        depth
    };
    let c = start + x * if how.extrude { r } else { r - s * loose };
    // (A thread put on stands out from the shaft, or into the hole.)
    let corner = if how.extrude {
        [c - x * (s * open) + axis * w, c + x * (s * depth), c - x * (s * open) - axis * w]
    } else {
        [c + x * (s * open) + axis * w, c - x * (s * depth), c + x * (s * open) - axis * w]
    };
    let prof: Vec<Edge> = (0..3).map(|i| Edge::line(k(corner[i]), k(corner[(i + 1) % 3])).map_err(|e| format!("{e:?}"))).collect::<Result<_, _>>()?;
    let cut = Solid::sweep(&prof, &spine, ProfileOrient::Up(k(axis))).map_err(|e| format!("The thread could not be built: {e:?}"))?;
    let tool: Vec<Solid> = (0..starts).map(|i| if i == 0 { cut.clone() } else { cut.clone().rotate(k(o), k(axis), std::f64::consts::TAU * i as f64 / starts as f64) }).collect();
    let op = if how.extrude { Op::Add } else { Op::Cut };
    apply_to(state, &tool, op)?;
    first.extend(tool);
    state.tools.insert(f.id, Rc::new(Tool { solids: first, op }));
    Ok(())
}

/// Larger or smaller by a factor of its own along each of X, Y and Z.
fn scale_each(state: &mut State, marks: &[BodyMark], each: [f64; 3], about_center: bool) -> Result<(), String> {
    if each.iter().any(|f| !(*f > 1e-6)) {
        return Err("The factors must be greater than zero.".into());
    }
    let picked = if marks.is_empty() { (0..state.body.len()).collect() } else { bodies(state, marks)? };
    // The same all ways by the factor that two of them share, then the rest:
    // what is round about the third axis stays round.
    let [x, y, z] = each;
    let all = if y == z { y } else { x };
    for i in picked {
        let s = state.body[i].clone();
        let was = s.volume();
        let c = if about_center { s.center() } else { k(DVec3::ZERO) };
        let o = d(c);
        let s = if all == 1.0 { s } else { s.scale(c, all) };
        let mut n = [0.0; 15];
        n[..12].copy_from_slice(&[o.x, o.y, o.z, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, x / all, y / all, z / all]);
        let new = s.flex(4, &n).map_err(|e| format!("The body could not be scaled: {e}"))?;
        let [one] = &new[..] else { return Err("The body could not be scaled.".into()) };
        let want = was * x * y * z;
        if !one.is_closed() || (one.volume() - want).abs() > 1e-3 * want.abs() {
            return Err("The body could not be scaled.".into());
        }
        // Its sheet is no longer of one thickness, so it cannot be unbent.
        let keep: Vec<bool> = state.sheets.iter().map(|s| s.body(state) != Some(i)).collect();
        let mut at = keep.iter();
        state.sheets.retain(|_| *at.next().unwrap());
        state.body[i] = one.share();
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Evaluate
// ---------------------------------------------------------------------

impl Kernel {
    /// Exact; worked out once after each rebuild.
    pub fn body_props(&self) -> Vec<BodyProps> {
        let mut props = self.props.borrow_mut();
        if let Some(p) = &*props {
            return p.clone();
        }
        let of = |s: &Solid| {
            if let Ok((volume, area, center, inertia)) = s.mass() {
                return BodyProps { volume, area, center: d(center), inertia };
            }
            let m = s.inertia();
            let row = |i: usize| {
                let v = m.row(i);
                [v.x, v.y, v.z]
            };
            BodyProps { volume: s.volume(), area: s.area(), center: d(s.center()), inertia: [row(0), row(1), row(2)] }
        };
        // One for each body, always: what is known of it, where it cannot be measured.
        let known = |i: usize| self.last.info.get(i).map_or((0.0, DVec3::ZERO), |b| (b.volume, b.center));
        let all: Vec<BodyProps> = self
            .last
            .body
            .iter()
            .enumerate()
            .map(|(i, s)| guarded(|| Ok(of(s))).unwrap_or_else(|_| BodyProps { volume: known(i).0, area: 0.0, center: known(i).1, inertia: [[0.0; 3]; 3] }))
            .collect();
        *props = Some(all.clone());
        all
    }

    /// Overlapping volumes between bodies.
    pub fn interference(&self) -> Result<Vec<Clash>, String> {
        guarded(|| {
            let v = &self.last.body;
            near_pairs(v, 0.0).into_iter().filter_map(|(i, j)| clash(v, i, j).transpose()).collect()
        })
    }

    /// Clearance Verification: pairs of bodies nearer to each other than
    /// `min` (touching and overlapping ones too), the nearest first.
    pub fn clearances(&self, min: f64) -> Result<Vec<Gap>, String> {
        guarded(|| {
            let v = &self.last.body;
            let mut out = near_pairs(v, min).into_iter().filter_map(|(i, j)| gap(v, i, j, min).transpose()).collect::<Result<Vec<Gap>, String>>()?;
            out.sort_by(|x, y| x.distance.total_cmp(&y.distance));
            Ok(out)
        })
    }

    /// Compare: the material this model has that `other` has not, and the
    /// other way round, as pieces (volume, center).
    pub fn compare(&self, other: &Kernel) -> Result<Difference, String> {
        guarded(|| difference(&self.last.body, &other.last.body, &Progress::default()))
    }

    /// Copies of the bodies, of their own, for a check on other threads.
    pub fn bodies(&self) -> Bodies {
        Bodies(self.last.body.to_vec())
    }

    pub(crate) fn cut_bodies(&self, f: &Frame, hidden: &[bool]) -> Result<State, String> {
        self.cut_pieces(f, hidden).map(|x| x.0)
    }

    /// The same, and which body each piece is of.
    fn cut_pieces(&self, f: &Frame, hidden: &[bool]) -> Result<(State, Vec<usize>), String> {
        let mut size = 100.0f64;
        for s in &self.last.body {
            let [p, q] = s.bounding_box();
            size = size.max(d(p).distance(f.origin)).max(d(q).distance(f.origin));
        }
        size *= 2.0;
        let p = [DVec2::new(-size, -size), DVec2::new(size, -size), DVec2::new(size, size), DVec2::new(-size, size)];
        let edges = region_edges(&Region { outer: (0..4).map(|i| Seg::Line(p[i], p[(i + 1) % 4])).collect(), holes: vec![] }, f, DVec3::ZERO)?;
        let half = Solid::extrude(&edges, k(f.normal() * size)).map_err(|e| format!("{e:?}"))?;
        let (mut body, mut of) = (vec![], vec![]);
        for (i, s) in self.last.body.iter().enumerate() {
            if hidden.get(i).copied().unwrap_or(false) {
                continue;
            }
            body.extend(bodies_of(b(s) - b(&half))?);
            of.resize(body.len(), i);
        }
        Ok((State { body, ..Default::default() }, of))
    }

    pub(crate) fn cut_by_line(&self, right: DVec3, up: DVec3, line: &[DVec2], dir: DVec2, hidden: &[bool]) -> Result<State, String> {
        let [first, .., last] = line else { return Err("The cutting line is too short.".into()) };
        let mut size = 100.0f64;
        for s in &self.last.body {
            let [p, q] = s.bounding_box();
            size = size.max(d(p).length()).max(d(q).length());
        }
        size = size * 2.0 + first.length() + last.length();
        // Around everything on that side.
        let n = line.len();
        let mut poly = line.to_vec();
        poly[0] = *first + (*first - line[1]).normalize_or(DVec2::X) * size;
        poly[n - 1] = *last + (*last - line[n - 2]).normalize_or(DVec2::X) * size;
        let (a, b) = (poly[0], poly[n - 1]);
        // The end of a half section already runs that way.
        if (b - line[n - 2]).normalize_or(DVec2::X).dot(dir) < 0.9 {
            poly.push(b + dir * size);
        }
        poly.push(a + dir * size);
        if profile::signed_area(&poly) < 0.0 {
            poly.reverse();
        }
        let normal = right.cross(up);
        let f = Frame { origin: -normal * size, x: right, y: up };
        let outer = (0..poly.len()).map(|i| Seg::Line(poly[i], poly[(i + 1) % poly.len()])).collect();
        let edges = region_edges(&Region { outer, holes: vec![] }, &f, DVec3::ZERO)?;
        let tool = Solid::extrude(&edges, k(normal * (2.0 * size))).map_err(|e| format!("{e:?}"))?;
        let mut body = vec![];
        for (i, s) in self.last.body.iter().enumerate() {
            if !hidden.get(i).copied().unwrap_or(false) {
                body.extend(bodies_of(self::b(s) - self::b(&tool))?);
            }
        }
        Ok(State { body, ..Default::default() })
    }

    /// Intersection Curve: where the plane cuts the bodies, as polylines in space.
    pub fn plane_curves(&self, f: &Frame) -> Result<Vec<Vec<DVec3>>, String> {
        guarded(|| {
            let n = f.normal();
            let on = |p: &DVec3| (*p - f.origin).dot(n).abs() < 1e-5;
            // What is left on one side; on a face that lies in the plane, the other side holds it.
            let mut found: Vec<Vec<DVec3>> = vec![];
            for side in [*f, Frame { origin: f.origin, x: f.x, y: -f.y }] {
                let out = output(&self.cut_bodies(&side, &[])?);
                found = out.edges.into_iter().filter(|e| e.fine.iter().all(on)).map(|e| e.fine).collect();
                if !found.is_empty() {
                    break;
                }
            }
            if found.is_empty() {
                return Err("The sketch plane does not cut the model.".into());
            }
            Ok(found)
        })
    }

    /// The model cut by a plane: what lies on its negative side.
    pub fn section(&self, f: &Frame, hidden: &[bool]) -> Result<Cut, String> {
        guarded(|| {
            let (state, of) = self.cut_pieces(f, hidden)?;
            let out = output(&state);
            Ok(Cut { mesh: out.mesh, edges: out.edges, faces: out.faces, of })
        })
    }

    /// Problems in the model, in words.
    pub fn check(&self) -> Vec<String> {
        guarded_or(|| {
            self.last.body.iter().enumerate().flat_map(|(i, s)| check_body(i, s)).collect()
        })
    }


    /// One STL file per body. Returns how many were written.
    pub fn export_stl_bodies(&self, path: &std::path::Path) -> Result<usize, String> {
        guarded(|| {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("body").to_string();
            for (i, s) in self.last.body.iter().enumerate() {
                let mesh = Solid::mesh([s], Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
                let mut f = std::fs::File::create(path.with_file_name(format!("{stem}_{}.stl", i + 1))).map_err(|e| e.to_string())?;
                mesh.write_stl(&mut f).map_err(|e| format!("{e:?}"))?;
            }
            Ok(self.last.body.len())
        })
    }
}

/// Lines through the points, their corners rounded by `radius`.
fn path3d(p: &[DVec3], radius: f64) -> Result<Vec<Edge>, String> {
    let line = |a: DVec3, b: DVec3| Edge::line(k(a), k(b)).map_err(|e| format!("{e:?}"));
    let mut out = vec![];
    let mut from = p[0];
    let closed = p.len() > 3 && p[0].distance(p[p.len() - 1]) < 1e-9;
    for i in 1..p.len() {
        let (a, c) = (p[i - 1], p[i]);
        if a.distance(c) < 1e-9 {
            continue;
        }
        let last = i + 1 == p.len();
        if radius <= 0.0 || last {
            out.push(line(from, c)?);
            from = c;
            continue;
        }
        let b = p[i + 1];
        let (u, v) = ((a - c).normalize(), (b - c).normalize());
        let theta = u.dot(v).clamp(-1.0, 1.0).acos();
        if theta < 1e-6 || (std::f64::consts::PI - theta) < 1e-6 {
            out.push(line(from, c)?);
            from = c;
            continue;
        }
        // Where the round begins and ends on the two lines.
        let t = (radius / (theta / 2.0).tan()).min(a.distance(c) / 2.0).min(b.distance(c) / 2.0);
        let r = t * (theta / 2.0).tan();
        let (p1, p2) = (c + u * t, c + v * t);
        let center = c + (u + v).normalize() * (r / (theta / 2.0).sin());
        let mid = center + (c - center).normalize() * r;
        if from.distance(p1) > 1e-9 {
            out.push(line(from, p1)?);
        }
        out.push(Edge::arc_3pts(k(p1), k(mid), k(p2)).map_err(|e| format!("{e:?}"))?);
        from = p2;
    }
    let _ = closed;
    Ok(out)
}

/// One body's problems, in words (`Kernel::check`).
fn check_body(i: usize, s: &Solid) -> Vec<String> {
    let mut out = vec![];
    if s.volume() <= 0.0 {
        out.push(format!("Body {}: the volume is not positive.", i + 1));
    }
    let mut uses: HashMap<u64, usize> = HashMap::new();
    for f in s.iter_face() {
        if f.area() < 1e-4 {
            out.push(format!("Body {}: a face of only {:.2e} mm².", i + 1, f.area()));
        }
        for e in f.iter_edge() {
            *uses.entry(e.id()).or_default() += 1;
        }
    }
    let odd = uses.values().filter(|n| **n > 2).count();
    if odd > 0 {
        out.push(format!("Body {}: {odd} edge(s) shared by more than two faces.", i + 1));
    }
    for e in s.iter_edge() {
        let l: f64 = polyline(e).windows(2).map(|w| w[0].distance(w[1])).sum();
        if l < 1e-2 {
            out.push(format!("Body {}: an edge of only {l:.4} mm.", i + 1));
        }
    }
    out
}

/// Pairs of bodies whose boxes are nearer than `margin` (or touch): the
/// others cannot overlap, or be nearer than that.
fn near_pairs(v: &[Solid], margin: f64) -> Vec<(usize, usize)> {
    let boxes: Vec<(DVec3, DVec3)> = v
        .iter()
        .map(|s| {
            let [p, q] = s.bounding_box();
            // A little more: the box of a meshed body is taken from its triangles.
            let room = DVec3::splat(1e-3 * d(q).distance(d(p)) + 1e-3);
            (d(p) - room, d(q) + room)
        })
        .collect();
    let mut out = vec![];
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            let (a, b) = (boxes[i], boxes[j]);
            let apart = (b.0 - a.1).max(a.0 - b.1).max(DVec3::ZERO).length();
            if apart == 0.0 || apart < margin {
                out.push((i, j));
            }
        }
    }
    out
}

/// How much bodies `i` and `j` of `v` overlap, if they do.
fn clash(v: &[Solid], i: usize, j: usize) -> Result<Option<Clash>, String> {
    let common = bodies_of(b(&v[i]) * b(&v[j]))?;
    let (mut volume, mut moment) = (0.0, DVec3::ZERO);
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for s in &common {
        let (w, c) = s.volume_and_center();
        let w = s.mass().map_or(w, |m| m.0);
        volume += w;
        moment += d(c) * w;
        let [p, q] = s.bounding_box();
        (lo, hi) = (lo.min(d(p)), hi.max(d(q)));
    }
    let center = if volume > 0.0 { moment / volume } else { DVec3::ZERO };
    Ok((volume > 1e-6).then_some(Clash { a: i, b: j, volume, center, lo, hi }))
}

/// How near bodies `i` and `j` of `v` are, if nearer than `min`.
fn gap(v: &[Solid], i: usize, j: usize, min: f64) -> Result<Option<Gap>, String> {
    let (distance, from, to) = v[i].distance_to(&v[j]).map_err(msg)?;
    Ok((distance < min - 1e-9).then(|| Gap { a: i, b: j, distance, from: d(from), to: d(to) }))
}

fn difference(a: &[Solid], b: &[Solid], p: &Progress) -> Result<Difference, String> {
    p.total.store(2, Relaxed);
    let less = |a: &[Solid], b: &[Solid]| -> Result<Vec<(f64, DVec3)>, String> {
        let mut x = a.to_vec();
        if !b.is_empty() && !x.is_empty() {
            apply_op(&mut x, b, Op::Cut)?;
        }
        Ok(x.iter().map(|s| s.volume_and_center()).map(|(v, c)| (v, d(c))).filter(|(v, _)| *v > 1e-6).collect())
    };
    p.set(Doing::Step("Material only this part has".into()));
    let added = less(a, b)?;
    p.done.store(1, Relaxed);
    if p.stopped() {
        return Err(STOPPED.into());
    }
    p.set(Doing::Step("Material only the other part has".into()));
    let removed = less(b, a)?;
    p.done.store(2, Relaxed);
    Ok(Difference { added, removed, volumes: (a.iter().map(|s| s.volume()).sum(), b.iter().map(|s| s.volume()).sum()) })
}

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Copies of a model's bodies that share nothing with the kernel's, for a
/// check on other threads while the model goes on changing.
pub struct Bodies(Vec<Solid>);

// SAFETY: the shapes are deep copies (`Solid::clone`): nothing in them is
// shared with shapes elsewhere, and `on_threads` gives every thread copies
// of its own, so no shape is used by two threads at once.
unsafe impl Send for Bodies {}
unsafe impl Sync for Bodies {}

impl Bodies {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// As [`Kernel::write_step`].
    pub fn write_step<W: std::io::Write>(&self, w: &mut W) -> Result<(), String> {
        guarded(|| {
            Solid::write_step(&self.0, w).map_err(|e| format!("{e:?}"))
        })
    }

    /// `Kernel::interference`, on several threads.
    pub fn interference(&self, p: &Progress) -> Result<Vec<Clash>, String> {
        guarded(|| {
            p.set(Doing::Step("Finding bodies that may touch".into()));
            let pairs = near_pairs(&self.0, 0.0);
            on_threads(self, &pairs, p, |v, i, j| clash(v, i, j))
        })
    }

    /// `Kernel::clearances`, on several threads.
    pub fn clearances(&self, min: f64, p: &Progress) -> Result<Vec<Gap>, String> {
        guarded(|| {
            p.set(Doing::Step("Finding bodies that may be near".into()));
            let pairs = near_pairs(&self.0, min);
            let mut out = on_threads(self, &pairs, p, |v, i, j| gap(v, i, j, min))?;
            out.sort_by(|x, y| x.distance.total_cmp(&y.distance));
            Ok(out)
        })
    }

    /// `Kernel::check`, on several threads.
    pub fn check(&self, p: &Progress) -> Result<Vec<String>, String> {
        guarded(|| {
            let each: Vec<(usize, usize)> = (0..self.0.len()).map(|i| (i, i)).collect();
            Ok(on_threads(self, &each, p, |v, i, _| Ok(Some(check_body(i, &v[i]))))?.concat())
        })
    }

    /// `Kernel::compare` with the model `other` holds.
    pub fn compare(&self, other: &Kernel, p: &Progress) -> Result<Difference, String> {
        guarded(|| difference(&self.0, &other.last.body, p))
    }
}

/// `f` for each pair of bodies (`(i, i)`: one body), shared out between a
/// few threads, each with copies of the bodies of its own. What it finds
/// comes in the order of `jobs`.
fn on_threads<T: Send>(v: &Bodies, jobs: &[(usize, usize)], p: &Progress, f: impl Fn(&[Solid], usize, usize) -> Result<Option<T>, String> + Sync) -> Result<Vec<T>, String> {
    p.done.store(0, Relaxed);
    p.total.store(jobs.len(), Relaxed);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).clamp(1, 4).min(jobs.len());
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, T)>> = Mutex::new(vec![]);
    let failed: Mutex<Option<String>> = Mutex::new(None);
    let work = |own: &Bodies| loop {
        if p.stopped() || failed.lock().map_or(true, |e| e.is_some()) {
            break;
        }
        let k = next.fetch_add(1, Relaxed);
        let Some(&(i, j)) = jobs.get(k) else { break };
        p.set(if i == j { Doing::Body(i) } else { Doing::Pair(i, j) });
        match guarded(|| f(&own.0, i, j)) {
            Ok(Some(t)) => found.lock().map(|mut x| x.push((k, t))).unwrap_or(()),
            Ok(None) => {}
            Err(e) => {
                if let Ok(mut x) = failed.lock() {
                    *x = Some(e);
                }
            }
        }
        p.done.fetch_add(1, Relaxed);
    };
    if threads <= 1 {
        work(v);
    } else {
        p.set(Doing::Step(format!("Copying the bodies for {threads} threads")));
        let copies: Vec<Bodies> = (1..threads).map(|_| Bodies(v.0.to_vec())).collect();
        std::thread::scope(|s| {
            for own in std::iter::once(v).chain(&copies) {
                let work = &work;
                s.spawn(move || work(own));
            }
        });
    }
    if let Some(e) = failed.into_inner().ok().flatten() {
        return Err(e);
    }
    if p.stopped() {
        return Err(STOPPED.into());
    }
    let mut found = found.into_inner().unwrap_or_default();
    found.sort_by_key(|x| x.0);
    Ok(found.into_iter().map(|x| x.1).collect())
}

/// Pieces of a curve put in order, each starting where the last ended (or
/// ending where it starts: they may run either way).
fn end_to_end(mut left: Vec<Edge>) -> Result<Vec<Edge>, String> {
    let ends = |e: &Edge| (d(e.start_point()), d(e.end_point()));
    let size = left.iter().map(|e| { let (a, b) = ends(e); a.distance(b) }).fold(0.0, f64::max).max(1.0);
    let tol = 1e-5 * size;
    let first = left.remove(0);
    let (mut head, mut tail) = ends(&first);
    let mut out = vec![first];
    while !left.is_empty() {
        let near = |left: &[Edge], p: DVec3| left.iter().position(|e| { let (a, b) = ends(e); a.distance(p) < tol || b.distance(p) < tol });
        if let Some(i) = near(&left, tail) {
            let e = left.remove(i);
            let (a, b) = ends(&e);
            tail = if a.distance(tail) < tol { b } else { a };
            out.push(e);
        } else if let Some(i) = near(&left, head) {
            let e = left.remove(i);
            let (a, b) = ends(&e);
            head = if a.distance(head) < tol { b } else { a };
            out.insert(0, e);
        } else {
            return Err("The pieces must join end to end, as one chain.".into());
        }
    }
    Ok(out)
}

/// Fillet welds along the inside corners where a flat face of one set meets
/// one of the other, on one body or on bodies that touch.
fn weld_beads(state: &State, set1: &[FaceRef], set2: &[FaceRef], size: f64) -> Result<Vec<Solid>, String> {
    if size <= 1e-6 {
        return Err("The bead size must be greater than zero.".into());
    }
    let info = faces_of(state.body.iter());
    let planes = |refs: &[FaceRef]| -> Result<Vec<(DVec3, DVec3, usize)>, String> {
        refs.iter()
            .map(|r| {
                let x = resolve_face(&info, r).ok_or("A selected face no longer exists. Edit the feature and reselect it.")?;
                if !x.planar {
                    return Err("Weld beads go between flat faces.".to_string());
                }
                Ok((x.center, x.normal.normalize(), x.solid))
            })
            .collect()
    };
    let (p1, p2) = (planes(set1)?, planes(set2)?);
    if p1.is_empty() || p2.is_empty() {
        return Err("Select Face Set 1 and Face Set 2.".into());
    }
    // The bodies they are on, as one where they touch.
    let mut owners: Vec<usize> = p1.iter().chain(&p2).map(|x| x.2).collect();
    owners.sort();
    owners.dedup();
    let mut acc = b(&state.body[owners[0]]);
    for i in &owners[1..] {
        acc = acc + b(&state.body[*i]);
    }
    let joined = bodies_of(acc)?;
    let on = |c: DVec3, n: DVec3, set: &[(DVec3, DVec3, usize)]| set.iter().any(|(q, m, _)| n.dot(*m) > 1.0 - 1e-6 && (c - *q).dot(*m).abs() < 1e-6);
    let mut beads = vec![];
    for whole in &joined {
        let faces = faces_of([whole]);
        let solid_faces: Vec<&cadrum::Face> = whole.iter_face().collect();
        for e in whole.iter_edge() {
            let at: Vec<&FaceInfo> = solid_faces.iter().filter(|f| f.iter_edge().any(|x| x.id() == e.id())).filter_map(|f| faces.iter().find(|i| i.id == f.id())).collect();
            let [fa, fb] = at[..] else { continue };
            if !fa.planar || !fb.planar {
                continue;
            }
            let (f1, f2) = if on(fa.center, fa.normal, &p1) && on(fb.center, fb.normal, &p2) {
                (fa, fb)
            } else if on(fb.center, fb.normal, &p1) && on(fa.center, fa.normal, &p2) {
                (fb, fa)
            } else {
                continue;
            };
            let (n1, n2) = (f1.normal.normalize(), f2.normal.normalize());
            let (Some(leg1), Some(leg2)) = ((n2 - n1 * n1.dot(n2)).try_normalize(), (n1 - n2 * n1.dot(n2)).try_normalize()) else { continue };
            let pts: Vec<DVec3> = e.approximation_segments(SHOWN).into_iter().map(d).collect();
            let (a, z) = (d(e.start_point()), d(e.end_point()));
            let line = z - a;
            if line.length() < 1e-9 || pts.iter().any(|p| (*p - a).cross(line).length() > 1e-6 * line.length()) {
                return Err("Weld beads follow straight edges.".into());
            }
            // Inside corners only: along the first face, away from the edge,
            // is material.
            let m = (a + z) / 2.0;
            let eps = 1e-3 * size;
            if !whole.contains(k(m + leg1 * eps - n1 * eps * 0.1)) {
                continue;
            }
            let tri = [a, a + leg1 * size, a + leg2 * size];
            let edges: Vec<Edge> = (0..3).map(|i| Edge::line(k(tri[i]), k(tri[(i + 1) % 3]))).collect::<Result<_, _>>().map_err(|e| format!("{e:?}"))?;
            beads.push(Solid::extrude(&edges, k(line)).map_err(|e| format!("{e:?}"))?);
        }
    }
    if beads.is_empty() {
        return Err("The face sets do not meet in an inside corner.".into());
    }
    Ok(beads)
}
