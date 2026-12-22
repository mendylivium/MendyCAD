//! Surface features.

use super::*;
use mendy_document::extra::{Surf, SurfOp};

const GONE: &str = "A referenced face no longer exists. Edit the feature and reselect it.";

/// The chains of a sketch, open and closed.
fn chains(doc: &Document, state: &State, id: FeatureId) -> Result<Vec<Vec<Edge>>, String> {
    if let Some(p) = state.paths.get(&id) {
        return Ok(vec![p.clone()]);
    }
    let (s, frame) = get_sketch(doc, state, id)?;
    let mut all = profile::open_chains(s)?;
    for r in profile::regions(s) {
        all.push(r.outer);
        all.extend(r.holes);
    }
    if all.is_empty() {
        return Err("The sketch has no lines.".into());
    }
    all.iter().map(|c| c.iter().map(|x| seg_edges(x, &frame, DVec3::ZERO)).collect()).collect()
}

fn one_chain(doc: &Document, state: &State, id: FeatureId) -> Result<Vec<Edge>, String> {
    let mut all = chains(doc, state, id)?;
    if all.len() != 1 {
        return Err("Each sketch must hold exactly one chain.".into());
    }
    Ok(all.remove(0))
}

/// Picked edges, as they are on the bodies.
fn edges_of(state: &State, s: &Surf) -> Result<Vec<(usize, Vec<Edge>)>, String> {
    let all = state.all();
    Ok(resolve_edges(state, &s.edges, &[])?.into_iter().map(|(i, v)| (i, v.iter().filter_map(|e| all[i].iter_edge().nth(*e).map(Edge::share)).collect())).collect())
}

/// Picked faces: the body and the ids there.
fn faces_by_body(state: &State, refs: &[FaceRef]) -> Result<HashMap<usize, Vec<u64>>, String> {
    let info = faces_of(state.all());
    let mut per: HashMap<usize, Vec<u64>> = HashMap::new();
    for r in refs {
        let x = resolve_face(&info, r).ok_or(GONE)?;
        let v = per.entry(x.solid).or_default();
        if !v.contains(&x.id) {
            v.push(x.id);
        }
    }
    Ok(per)
}

/// Replace surfaces by others; what became closed is a solid.
fn swap(state: &mut State, old: &[usize], made: &[Solid], solids: bool) {
    let mut i = 0;
    state.surf.retain(|_| {
        i += 1;
        !old.contains(&(i - 1))
    });
    for m in made {
        if m.is_closed() && solids { state.body.push(m.clone()) } else { state.surf.push(m.clone()) }
    }
}

/// The body a mark stands for, solid or not.
fn any(state: &State, m: &BodyMark) -> Result<Solid, String> {
    if m.surface {
        let i = surface::sheets(state, &[*m])?;
        return Ok(state.surf[i[0]].clone());
    }
    let i = extra::bodies(state, &[*m])?;
    Ok(state.body[i[0]].clone())
}

/// How far a point is from the faces of a surface body.
fn gap_to(s: &Solid, p: DVec3) -> f64 {
    s.iter_face().map(|f| d(f.project(k(p)).0).distance(p)).fold(f64::INFINITY, f64::min)
}

fn extent(state: &State) -> f64 {
    let (lo, hi) = state.all().into_iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |m, s| {
        let [a, b] = s.bounding_box();
        (m.0.min(d(a)), m.1.max(d(b)))
    });
    if lo.x > hi.x { 100.0 } else { (hi - lo).length() + lo.abs().max(hi.abs()).length() + 10.0 }
}

pub(super) fn apply(doc: &Document, f: &Feature, s: &Surf, state: &mut State) -> Result<(), String> {
    let say = |what: &'static str| move |e: cadrum::Error| {
        let text = format!("{e}");
        let why = text.rsplit(": ").next().unwrap_or("").to_string();
        if why.is_empty() { what.to_string() } else { format!("{what}: {why}.") }
    };
    let sign = if s.flip { -1.0 } else { 1.0 };
    let first = |v: &[FeatureId]| v.first().copied().ok_or("Select a sketch.");
    let made: Vec<Solid> = match s.op {
        SurfOp::Revolve => {
            let id = first(&s.sketches)?;
            let (sk, frame) = get_sketch(doc, state, id)?;
            let axis = sk.first_centerline().ok_or("The sketch needs a centerline to revolve about.")?;
            let (a, b) = sk.line_points(axis).ok_or("The sketch needs a centerline to revolve about.")?;
            let (pa, pb) = (frame.to_world(sk.p(a)), frame.to_world(sk.p(b)));
            let dir = (pb - pa).normalize();
            let angle = s.value.to_radians().clamp(1e-4, std::f64::consts::TAU);
            let mut out = vec![];
            for c in chains(doc, state, id)? {
                let c: Vec<Edge> = if s.option { c.into_iter().map(|e| e.rotate(k(pa), k(dir), -angle / 2.0)).collect() } else { c };
                out.extend(Solid::surf_revolve(&c, k(pa), k(dir), angle * sign).map_err(say("The sketch could not be revolved"))?);
            }
            out
        }
        SurfOp::Sweep => {
            let (id, path) = (first(&s.sketches)?, first(&s.sketches2)?);
            let mut out = vec![];
            for c in chains(doc, state, id)? {
                let (spine, up) = sweep_path(doc, state, path, d(c[0].start_point()))?;
                out.extend(Solid::surf_sweep(&c, &spine, k(up)).map_err(say("The profile could not be swept"))?);
            }
            out
        }
        SurfOp::Loft => {
            let all: Vec<Vec<Edge>> = s.sketches.iter().map(|i| one_chain(doc, state, *i)).collect::<Result<_, _>>()?;
            Solid::surf_loft(&all, s.option).map_err(say("The loft could not be made"))?
        }
        SurfOp::Boundary => {
            // A sketch may hold several curves of its direction.
            let of = |v: &[FeatureId]| -> Result<Vec<Vec<Edge>>, String> {
                let mut out = vec![];
                for i in v {
                    out.extend(chains(doc, state, *i)?);
                }
                Ok(out)
            };
            let (one, two) = (of(&s.sketches)?, of(&s.sketches2)?);
            match two.len() {
                0 => Solid::surf_loft(&one, false).map_err(say("The surface could not be made"))?,
                1 => return Err("The second direction needs at least two curves, or none.".into()),
                _ => Solid::surf_network(&one, &two).map_err(say("The surface could not be made"))?,
            }
        }
        SurfOp::Planar => {
            let mut out = vec![];
            for id in &s.sketches {
                let (sk, frame) = get_sketch(doc, state, *id)?;
                let regions = profile::regions(sk);
                if regions.is_empty() {
                    return Err("The sketch has no closed contours.".into());
                }
                for r in &regions {
                    // A thin plate has it as one of its faces.
                    let edges = region_edges(r, &frame, DVec3::ZERO)?;
                    let plate = Solid::extrude(&edges, k(frame.normal())).map_err(|e| format!("{e:?}"))?;
                    let info = faces_of([&plate]);
                    let keep = info.iter().filter(|f| f.planar && f.normal.dot(frame.normal()) < -0.999).map(|f| f.id).collect::<Vec<_>>();
                    // Both of its large faces are the same one, moved.
                    let both = plate.surf_offset(&keep, 0.0).map_err(say("The surface could not be made"))?;
                    out.extend(both.into_iter().filter(|b| (d(b.iter_face().next().map_or(cadrum::DVec3::ZERO, |f| f.center())) - frame.origin).dot(frame.normal()).abs() < 1e-6));
                }
            }
            if !s.edges.is_empty() {
                let edges: Vec<Edge> = edges_of(state, s)?.into_iter().flat_map(|x| x.1).collect();
                out.extend(Solid::surf_planar(&edges).map_err(say("The surface could not be made"))?);
            }
            out
        }
        SurfOp::Fill => {
            let mut edges: Vec<Edge> = edges_of(state, s)?.into_iter().flat_map(|x| x.1).collect();
            for id in &s.sketches {
                edges.extend(chains(doc, state, *id)?.into_iter().flatten());
            }
            let around: Vec<Solid> = state.all().into_iter().map(Solid::share).collect();
            let patch = Solid::surf_fill(&edges, &around, s.option, s.value).map_err(say("The opening could not be filled"))?;
            let near: Vec<usize> = edges_of(state, s)?.into_iter().map(|x| x.0).filter(|i| *i >= state.body.len()).map(|i| i - state.body.len()).collect();
            if s.merge && !near.is_empty() {
                let mut all: Vec<Solid> = near.iter().map(|i| state.surf[*i].clone()).collect();
                all.extend(patch.iter().cloned());
                let joined = Solid::surf_knit(&all, 0.01).map_err(say("The patch could not be joined"))?;
                swap(state, &near, &joined, true);
                state.tools.insert(f.id, Rc::new(Tool { solids: patch, op: Op::Add }));
                return Ok(());
            }
            patch
        }
        SurfOp::Offset => {
            let mut out = vec![];
            for (i, ids) in faces_by_body(state, &s.faces)? {
                out.extend(state.all()[i].surf_offset(&ids, s.value * sign).map_err(say("The faces could not be offset"))?);
            }
            out
        }
        SurfOp::MidSurface => {
            let info = faces_of(state.all());
            let [p, q] = [resolve_face(&info, &s.faces[0]).ok_or(GONE)?, resolve_face(&info, &s.faces[1]).ok_or(GONE)?];
            let t = (s.value / 100.0).clamp(0.0, 1.0);
            let by = match (p.planar && q.planar, p.axis, q.axis) {
                (true, ..) if p.normal.cross(q.normal).length() < 1e-6 => (q.center - p.center).dot(p.normal),
                (false, Some(a), Some(b)) if p.radius.is_some() && q.radius.is_some() && a.1.cross(b.1).length() < 1e-6 && (b.0 - a.0).cross(a.1).length() < 1e-5 => {
                    let (r, r2) = (p.radius.unwrap_or(0.0), q.radius.unwrap_or(0.0));
                    // A hole faces its axis.
                    let on = p.center - a.0;
                    let out = on - a.1 * on.dot(a.1);
                    let face = state.all()[p.solid].iter_face().find(|x| x.id() == p.id).ok_or(GONE)?.project(k(a.0 + out.normalize_or(DVec3::X) * r)).1;
                    (r2 - r) * d(face).dot(out).signum()
                }
                _ => return Err("Select two flat faces that are parallel, or two round faces about one axis.".into()),
            };
            state.all()[p.solid].surf_offset(&[p.id], by * t).map_err(say("The surface could not be made"))?
        }
        SurfOp::Ruled => {
            let dir = match &s.plane {
                Some(p) if s.mode == 2 => plane_frame(doc, state, p)?.normal() * sign,
                _ if s.mode == 2 => return Err("Select the plane.".into()),
                _ => DVec3::ZERO,
            };
            if s.value <= 1e-6 {
                return Err("The distance must be greater than zero.".into());
            }
            let len = if s.mode == 2 { s.value } else { s.value * sign };
            let mut out = vec![];
            for (i, e) in edges_of(state, s)? {
                out.extend(state.all()[i].surf_ruled(&e, len, s.mode, k(dir)).map_err(say("The surface could not be made"))?);
            }
            out
        }
        SurfOp::Radiate => {
            let n = match &s.plane {
                Some(p) => plane_frame(doc, state, p)?.normal(),
                None => return Err("Select the plane the surface lies parallel to.".into()),
            };
            if s.value <= 1e-6 {
                return Err("The distance must be greater than zero.".into());
            }
            let solids = state.body.len();
            let mut out = vec![];
            for (i, es) in edges_of(state, s)? {
                let body = state.all()[i];
                let middle = d(body.center());
                for e in &es {
                    let mut p: Vec<DVec3> = e.approximation_segments(SHOWN).into_iter().map(d).collect();
                    p.dedup_by(|a, b| a.distance(*b) < 1e-9);
                    if p.len() < 2 {
                        continue;
                    }
                    // Square to the edge, in the plane.
                    let way = |j: usize| {
                        let t = p[(j + 1).min(p.len() - 1)] - p[j.saturating_sub(1)];
                        n.cross(t).try_normalize()
                    };
                    // In the middle of a piece of the edge, not at a corner.
                    let m = p.len() / 2;
                    let at = (p[m - 1] + p[m]) / 2.0;
                    let mid = n.cross(p[m] - p[m - 1]).try_normalize().ok_or("An edge runs across the plane: radiate edges that lie parallel to it.")?;
                    // Away from the body.
                    let away = if i < solids {
                        let [lo, hi] = body.bounding_box();
                        let eps = 1e-4 * d(hi - lo).length().max(1.0);
                        // A face may lie in the plane at the edge: look just
                        // off it, on both sides.
                        let q = at + mid * eps;
                        ![q, q + n * eps, q - n * eps].into_iter().any(|x| body.contains(k(x)))
                    } else {
                        (at + mid - middle).length() >= (at - middle).length()
                    };
                    let sign = if away != s.flip { 1.0 } else { -1.0 };
                    let mut far = vec![];
                    for j in 0..p.len() {
                        // The same side of the edge all along it.
                        let w = way(j).ok_or("An edge runs across the plane: radiate edges that lie parallel to it.")?;
                        far.push(k(p[j] + w * sign * s.value));
                    }
                    // A loop stays a loop.
                    let closed = p.len() > 3 && d(e.start_point()).distance(d(e.end_point())) < 1e-7;
                    if closed && p[0].distance(p[p.len() - 1]) < 1e-6 * s.value {
                        far.pop();
                    }
                    let other = match (p.len(), closed) {
                        (2, _) => Edge::line(far[0], far[1]),
                        (_, true) => Edge::bspline(&far, BSplineEnd::Periodic),
                        _ => Edge::bspline(&far, BSplineEnd::NotAKnot),
                    }
                    .map_err(|e| format!("{e:?}"))?;
                    out.extend(Solid::surf_loft(&[vec![Edge::share(e)], vec![other]], true).map_err(say("The surface could not be made"))?);
                }
            }
            if out.is_empty() {
                return Err("Select edges to radiate.".into());
            }
            out
        }
        SurfOp::Extend => {
            if s.mode < 2 && s.value <= 1e-6 {
                return Err("The distance must be greater than zero.".into());
            }
            let n = state.body.len();
            let (mut old, mut out) = (vec![], vec![]);
            for (i, e) in edges_of(state, s)? {
                if i < n {
                    return Err("Select edges of a surface, not of a solid.".into());
                }
                let body = &state.surf[i - n];
                let by = |len: f64| {
                    if s.option {
                        body.surf_ruled(&e, len, 1, k(DVec3::ZERO)).and_then(|mut v| {
                            v.insert(0, body.clone());
                            Solid::surf_knit(&v, 1e-3)
                        })
                    } else {
                        body.surf_extend(&e, len)
                    }
                };
                let rim: Vec<DVec3> = e.iter().flat_map(|e| e.approximation_segments(SHOWN).into_iter().map(d)).collect();
                match s.mode {
                    2 => {
                        let p = resolve_point(doc, state, s.point.as_ref().ok_or("Select the point to extend up to.")?)?;
                        // As far as the point, straight; longer where the
                        // surface curves on the way to it.
                        let straight = rim.windows(2).map(|w| { let v = w[1] - w[0]; p.distance(w[0] + v * ((p - w[0]).dot(v) / v.length_squared().max(1e-18)).clamp(0.0, 1.0)) }).fold(f64::INFINITY, f64::min);
                        if !(1e-6..1e9).contains(&straight) {
                            return Err("The point is at the edge already.".into());
                        }
                        let off = |len: f64| by(len).ok().map(|v| v.iter().map(|b| gap_to(b, p)).fold(f64::INFINITY, f64::min));
                        let (mut lo, mut hi) = (straight, straight * 1.6);
                        let (near, far) = (off(lo), off(hi));
                        let len = match (near, far) {
                            // Nearer yet beyond the straight distance.
                            (Some(a), Some(b)) if b < a - 1e-6 => {
                                for _ in 0..22 {
                                    let m = (lo + hi) / 2.0;
                                    if off(m).is_some_and(|x| x <= b + 1e-7) { hi = m } else { lo = m }
                                }
                                hi
                            }
                            _ => straight,
                        };
                        out.extend(by(len).map_err(say("The surface could not be extended"))?);
                    }
                    3 => {
                        let tool = match s.tools.first() {
                            Some(m) => any(state, m)?,
                            None => {
                                let fr = plane_frame(doc, state, s.plane.as_ref().ok_or("Select the surface to extend up to.")?)?;
                                Solid::surf_plane(k(fr.origin), k(fr.normal()), extent(state) * 4.0).map_err(|e| format!("{e}"))?
                            }
                        };
                        let gap = rim.iter().map(|q| gap_to(&tool, *q)).fold(f64::INFINITY, f64::min).max(1e-3);
                        // What is there already, away from the edges.
                        let mark = body.points_on().into_iter().map(d).max_by(|a, b| {
                            let to = |p: &DVec3| rim.iter().map(|q| q.distance(*p)).fold(f64::INFINITY, f64::min);
                            to(a).total_cmp(&to(b))
                        }).ok_or("The surface is empty.")?;
                        let mut done = None;
                        for more in [1.5, 3.0, 6.0, 12.0, 25.0] {
                            let Ok(long) = by(gap * more + 0.1) else { continue };
                            let mut kept = vec![];
                            let mut cut = true;
                            for b in &long {
                                let v: Vec<Solid> = [false, true].iter().filter_map(|o| b.surf_trim(&tool, *o).ok()).flatten().collect();
                                cut &= v.len() > 1;
                                // The part it was carried on from.
                                kept.extend(v.into_iter().map(|x| (gap_to(&x, mark), x)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1));
                            }
                            if cut && !kept.is_empty() {
                                // Every new end at the tool: longer, it must stay the same.
                                let size: f64 = kept.iter().flat_map(|x| x.iter_face()).map(|f| f.area()).sum();
                                if done.as_ref().is_some_and(|(was, _): &(f64, Vec<Solid>)| (was - size).abs() < 1e-6 * size.max(1.0)) {
                                    break;
                                }
                                done = Some((size, kept));
                            }
                        }
                        out.extend(done.ok_or("The surface does not reach what it is to be extended up to.")?.1);
                    }
                    _ => out.extend(by(s.value).map_err(say("The surface could not be extended"))?),
                }
                old.push(i - n);
            }
            swap(state, &old, &out, true);
            state.tools.insert(f.id, Rc::new(Tool { solids: out, op: Op::Add }));
            return Ok(());
        }
        SurfOp::Knit => {
            let picked = surface::sheets(state, &s.bodies)?;
            let all: Vec<Solid> = picked.iter().map(|i| state.surf[*i].clone()).collect();
            let out = Solid::surf_knit(&all, s.value.max(1e-6)).map_err(say("The surfaces could not be joined"))?;
            if picked.len() > 1 && out.len() >= picked.len() {
                return Err("The surfaces do not touch along their edges. A larger tolerance closes larger gaps.".into());
            }
            swap(state, &picked, &out, s.option);
            state.tools.insert(f.id, Rc::new(Tool { solids: out, op: Op::Add }));
            return Ok(());
        }
        SurfOp::Trim => {
            let picked = surface::sheets(state, &s.bodies)?;
            let tools = trim_tools(doc, state, s)?;
            let mut out = vec![];
            for i in &picked {
                if s.mode == 2 && !s.option {
                    // Divided, and nothing thrown away.
                    let mut v = vec![state.surf[*i].clone()];
                    for t in &tools {
                        v = v.iter().flat_map(|x| {
                            let both: Vec<Solid> = [false, true].iter().filter_map(|o| x.surf_trim(t, *o).ok()).flatten().collect();
                            if both.is_empty() { vec![x.clone()] } else { both }
                        }).collect();
                    }
                    if v.len() < 2 {
                        return Err("The trim tool does not cut through the surface.".into());
                    }
                    out.extend(v);
                    continue;
                }
                let mut left = vec![state.surf[*i].clone()];
                for t in &tools {
                    let mut next = vec![];
                    let mut why = None;
                    for x in &left {
                        match x.surf_trim(t, s.flip) {
                            Ok(v) => next.extend(v),
                            Err(e) => why = Some(e),
                        }
                    }
                    if let (true, Some(e)) = (next.is_empty(), why) {
                        return Err(say("The surface could not be trimmed")(e));
                    }
                    left = next;
                }
                out.extend(left);
            }
            let mut old = picked.clone();
            // Mutual: the tools are cut by the surfaces as well.
            if s.option {
                for m in s.tools.iter().filter(|m| m.surface) {
                    let i = surface::sheets(state, &[*m])?[0];
                    let mut left = vec![state.surf[i].clone()];
                    for j in &picked {
                        let mut next = vec![];
                        for x in &left {
                            next.extend(x.surf_trim(&state.surf[*j], s.mode == 0).map_err(say("The trim tool could not be trimmed"))?);
                        }
                        left = next;
                    }
                    out.extend(left);
                    old.push(i);
                }
                if s.merge {
                    out = Solid::surf_knit(&out, 0.01).map_err(say("The surfaces could not be joined"))?;
                }
            }
            swap(state, &old, &out, true);
            state.tools.insert(f.id, Rc::new(Tool { solids: out, op: Op::Add }));
            return Ok(());
        }
        SurfOp::Untrim => {
            let n = state.body.len();
            let (mut old, mut out) = (vec![], vec![]);
            for (i, ids) in faces_by_body(state, &s.faces)? {
                if i < n {
                    return Err("Select faces of a surface, not of a solid.".into());
                }
                out.extend(state.surf[i - n].surf_untrim(&ids, s.option).map_err(say("The surface could not be untrimmed"))?);
                old.push(i - n);
            }
            swap(state, &old, &out, true);
            state.tools.insert(f.id, Rc::new(Tool { solids: out, op: Op::Add }));
            return Ok(());
        }
        SurfOp::CutWith => {
            let tools = trim_tools(doc, state, s)?;
            let mut hit = false;
            let mut why = None;
            let start = state.apart.min(state.body.len());
            for t in &tools {
                let mut out: Vec<Solid> = state.body[..start].iter().map(Solid::share).collect();
                for x in &state.body[start..] {
                    match x.surf_cut(t, s.flip) {
                        Ok(v) => {
                            hit = true;
                            out.extend(cleaned(v));
                        }
                        Err(e) => {
                            why = Some(e);
                            out.push(x.clone());
                        }
                    }
                }
                state.body = out;
            }
            if !hit {
                return Err(why.map_or("There is no body to cut.".into(), say("The body could not be cut")));
            }
            return Ok(());
        }
        SurfOp::ThickenCut => {
            let picked = surface::sheets(state, &s.bodies)?;
            let tool = surface::thickened(state, &picked, s.value, s.flip, s.option)?;
            apply_to(state, &tool, Op::Cut)?;
            swap(state, &picked, &[], false);
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Cut }));
            return Ok(());
        }
        SurfOp::ReplaceFace => return replace_face(f, s, state),
        SurfOp::Freeform => {
            if s.bumps.is_empty() {
                return Err("Add a point to push the face at.".into());
            }
            let info = faces_of(state.all());
            let hit = resolve_face(&info, &s.faces[0]).ok_or(GONE)?;
            let n = state.body.len();
            // Seven numbers each: percent both ways, how far, how wide, and
            // where it was clicked (NaN: not clicked).
            let bumps: Vec<f64> = s.bumps.iter().enumerate().flat_map(|(i, b)| {
                let p = s.bump_at(i).unwrap_or(DVec3::NAN);
                [b[0] / 100.0, b[1] / 100.0, b[2] * sign, b[3], p.x, p.y, p.z]
            }).collect();
            let made = state.all()[hit.solid].freeform(hit.id, &bumps).map_err(say("The face could not be deformed"))?;
            let [one] = &made[..] else { return Err("The face could not be deformed.".into()) };
            if hit.solid < n { state.body[hit.solid] = one.share() } else { state.surf[hit.solid - n] = one.share() }
            state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
            return Ok(());
        }
    };
    if made.is_empty() {
        return Err("No surface was made.".into());
    }
    state.surf.extend(made.iter().cloned());
    state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
    Ok(())
}

/// What trims: a surface or a body, a plane, or a sketch carried through.
fn trim_tools(doc: &Document, state: &State, s: &Surf) -> Result<Vec<Solid>, String> {
    let size = extent(state);
    let mut out = vec![];
    for m in &s.tools {
        out.push(any(state, m)?);
    }
    if let Some(p) = &s.plane {
        let fr = plane_frame(doc, state, p)?;
        out.push(Solid::surf_plane(k(fr.origin), k(fr.normal()), size * 2.0).map_err(|e| format!("{e}"))?);
    }
    if s.op == SurfOp::Trim {
        for id in &s.sketches {
            let (sk, fr) = get_sketch(doc, state, *id)?;
            let n = fr.normal();
            let far = size * 2.0;
            let regions = profile::regions(sk);
            for r in &regions {
                let edges = region_edges(r, &fr, n * -far)?;
                out.push(Solid::extrude(&edges, k(n * (2.0 * far))).map_err(|e| format!("{e:?}"))?);
            }
            if regions.is_empty() {
                for c in profile::open_chains(sk)? {
                    let edges: Vec<Edge> = c.iter().map(|x| seg_edges(x, &fr, n * -far)).collect::<Result<_, _>>()?;
                    out.extend(Solid::extrude_surface(&edges, k(n * (2.0 * far))).map_err(|e| format!("{e:?}"))?);
                }
            }
        }
    }
    if out.is_empty() {
        return Err("Select what to trim or cut with.".into());
    }
    Ok(out)
}

/// A flat face of a solid moves to a surface: the body is carried on past it,
/// and cut off there.
fn replace_face(f: &Feature, s: &Surf, state: &mut State) -> Result<(), String> {
    let info = faces_of(state.all());
    let face = resolve_face(&info, s.faces.first().ok_or("Select the face.")?).ok_or(GONE)?;
    if face.solid >= state.body.len() {
        return Err("Select a face of a solid body.".into());
    }
    let m = s.tools.first().filter(|m| m.surface).ok_or("Select the replacement surface.")?;
    let sheet = any(state, m)?;
    // As it is, so that its face is still found.
    let body = state.body[face.solid].share();
    let [lo, hi] = sheet.bounding_box();
    let reach = extent_of(d(lo), d(hi), face.center, face.normal);
    // A curved face goes the way it looks in its middle.
    let n = face.normal.normalize_or_zero();
    let mut grown = body.clone();
    if reach > 1e-6 {
        let up = (reach + 1.0) * 1.05;
        // Straight on from the face.
        let side = body.surf_offset(&[face.id], 0.0).map_err(|e| format!("{e}"))?;
        let mut tool = vec![];
        for p in &side {
            tool.extend(p.surf_prism(k(n * up)).map_err(|e| format!("{e}"))?);
        }
        let mut all = vec![grown];
        all.extend(tool);
        let one = cleaned(union_all(all)?);
        let [b] = &one[..] else { return Err("The face could not be carried on to the surface.".into()) };
        grown = b.clone();
    }
    // Keep the side that most of the body lies on.
    let mut best: Option<(f64, Vec<Solid>)> = None;
    for other in [false, true] {
        let Ok(v) = grown.surf_cut(&sheet, other) else { continue };
        let common: f64 = v.iter().map(|x| bodies_of(Boolean::<Solid>::from(x) * Boolean::<Solid>::from(&body)).map(|c| c.iter().map(|s| s.volume()).sum::<f64>()).unwrap_or(0.0)).sum();
        if best.as_ref().is_none_or(|b| common > b.0) {
            best = Some((common, v));
        }
    }
    let (_, v) = best.ok_or("The replacement surface must reach past the whole face.")?;
    let v = cleaned(v);
    state.body.splice(face.solid..=face.solid, v.iter().cloned());
    state.tools.insert(f.id, Rc::new(Tool { solids: v, op: Op::Add }));
    Ok(())
}

/// How far beyond a plane a box reaches.
fn extent_of(lo: DVec3, hi: DVec3, o: DVec3, n: DVec3) -> f64 {
    (0..8).map(|i| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })).map(|p| (p - o).dot(n)).fold(0.0, f64::max)
}
