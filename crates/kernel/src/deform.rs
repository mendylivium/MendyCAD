//! Deform: bodies pushed at a point, or carried from curves onto others,
//! and smoothly around them.

use super::*;
use mendy_document::extra::{DeformKind, Extra};

/// Samples taken along each curve of a curve-to-curve deform.
const SAMPLES: usize = 64;

pub(super) fn apply(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    let Extra::Deform { kind, bodies, point, face, dir, distance, radius, reverse, stiffness, from, to } = e else { return Ok(()) };
    if *radius <= 1e-6 {
        return Err("Enter how far around it the body gives (the radius).".into());
    }
    let (sheets, solids): (Vec<BodyMark>, Vec<BodyMark>) = bodies.iter().copied().partition(|m| m.surface);
    let solid = state.body.len();
    let mut picked: Vec<usize> = if bodies.is_empty() { (0..solid).collect() } else { extra::bodies(state, &solids)? };
    picked.extend(if bodies.is_empty() { (0..if solid == 0 { state.surf.len() } else { 0 }).collect() } else { surface::sheets(state, &sheets)? }.into_iter().map(|i: usize| i + solid));
    if picked.is_empty() {
        return Err("There is no body to deform.".into());
    }
    let parts: Vec<Solid> = {
        let all = state.all();
        picked.iter().map(|i| all[*i].share()).collect()
    };
    let power = stiffness.power();
    let (way, n): (u32, Vec<f64>) = match kind {
        DeformKind::Point => {
            let p = resolve_point(doc, state, point.as_ref().ok_or("Select the point to push.")?)?;
            if distance.abs() < 1e-9 {
                return Err("Enter how far to push it.".into());
            }
            let along = match dir {
                Some(a) => resolve_axis(doc, state, a)?.1.normalize_or_zero(),
                None => square_to(state, &parts, face, p)?,
            };
            if along == DVec3::ZERO {
                return Err("Select the direction to push it.".into());
            }
            let v = along * *distance * if *reverse { -1.0 } else { 1.0 };
            (0, vec![p.x, p.y, p.z, v.x, v.y, v.z, *radius, power])
        }
        DeformKind::CurveToCurve => {
            if from.is_empty() {
                return Err("Select the curves to move.".into());
            }
            if from.len() != to.len() {
                return Err("Select a target curve for each curve to move.".into());
            }
            let mut n = vec![*radius, power, 0.0];
            let mut spacing = f64::MAX;
            for (a, b) in from.iter().zip(to) {
                let pa = extra::chain_of(doc, state, *a)?;
                let mut pb = extra::chain_of(doc, state, *b)?;
                let (sa, ea, sb, eb) = (pa[0], pa[pa.len() - 1], pb[0], pb[pb.len() - 1]);
                // Each end to the nearer end.
                if sa.distance(sb) + ea.distance(eb) > sa.distance(eb) + ea.distance(sb) {
                    pb.reverse();
                }
                let (la, lb) = (length(&pa), length(&pb));
                if la < 1e-9 || lb < 1e-9 {
                    return Err("A curve has no length.".into());
                }
                spacing = spacing.min(la / (SAMPLES - 1) as f64);
                for i in 0..SAMPLES {
                    let t = i as f64 / (SAMPLES - 1) as f64;
                    let (x, y) = (along(&pa, la * t), along(&pb, lb * t));
                    n.extend([x.x, x.y, x.z, y.x, y.y, y.z]);
                }
            }
            n[2] = spacing;
            (1, n)
        }
    };
    let mut made = vec![];
    for s in &parts {
        let new = s.deform(way, &n).map_err(|e| format!("The body could not be deformed: {e}"))?;
        let [one] = &new[..] else { return Err("The body could not be deformed.".into()) };
        if s.is_closed() && (!one.is_closed() || one.volume() <= 0.0) {
            return Err("The body would run into itself: push it less, or widen the radius.".into());
        }
        made.push(one.share());
    }
    for (i, s) in picked.iter().zip(&made) {
        if *i < solid {
            state.body[*i] = s.share()
        } else {
            state.surf[*i - solid] = s.share()
        }
    }
    state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
    Ok(())
}

/// Out of the bodies at `p`: square to the picked face, or else to the body
/// nearest the point.
fn square_to(state: &State, parts: &[Solid], face: &Option<FaceRef>, p: DVec3) -> Result<DVec3, String> {
    if let Some(r) = face {
        let faces = faces_like(state.all(), r);
        if let Some(hit) = resolve_face(&faces, r) {
            // (Of that face itself: at an edge the body has two.)
            if let Some(f) = state.all()[hit.solid].iter_face().find(|f| f.id() == hit.id) {
                return Ok(d(f.project(k(p)).1).normalize_or_zero());
            }
        }
    }
    parts
        .iter()
        .filter_map(|s| s.normal_near(k(p)).ok())
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, n)| d(n))
        .ok_or_else(|| "Select the direction to push it: there is no face at the point.".into())
}

fn length(p: &[DVec3]) -> f64 {
    p.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The place `dist` along a polyline.
fn along(p: &[DVec3], dist: f64) -> DVec3 {
    let mut left = dist;
    for w in p.windows(2) {
        let l = w[0].distance(w[1]);
        if left <= l && l > 0.0 {
            return w[0].lerp(w[1], left / l);
        }
        left -= l;
    }
    p[p.len() - 1]
}
