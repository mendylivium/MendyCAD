//! Loft with guide curves, a centerline, start and end constraints and
//! point profiles.
//!
//! The profiles are made into rings of evenly spread points that match one
//! another (see `loft_ring`). Each ring point runs along a smooth track
//! through the profiles (with a centerline, in the centerline's own frame,
//! so that sections stay square to it round bends); sections between the
//! profiles are taken from those tracks, moved to follow the guide curves,
//! and the solid is skinned through all of them. The profiles themselves
//! are kept.

use super::*;

/// Ring points per section; a multiple of 4 (each section is made of four
/// pieces).
const N: usize = 64;
/// Sections at least taken between two profiles; guide curves and the
/// centerline may ask for more (every one makes the loft slower: 2, 3, 4
/// and 6 took 0.6, 0.9, 1.6 and 4.1 s on the showcase car body).
const STEPS: usize = 2;

enum Prof {
    Ring(Vec<DVec3>),
    Tip(DVec3),
}

/// A point profile: a sketch with no closed contour and one point.
fn tip_of(s: &Sketch, frame: &Frame) -> Option<DVec3> {
    if !profile::regions(s).is_empty() {
        return None;
    }
    let pts: Vec<DVec3> = s
        .live_entities()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point { p } if !e.construction => Some(frame.to_world(s.p(p))),
            _ => None,
        })
        .collect();
    match pts[..] {
        [p] => Some(p),
        _ => None,
    }
}

/// Whether a loft needs this builder: options are set, or a profile is a
/// point.
pub(crate) fn needed(doc: &Document, state: &State, sketches: &[FeatureId], more: &LoftMore) -> Result<bool, String> {
    if !more.is_plain() {
        return Ok(true);
    }
    for id in [sketches.first(), sketches.last()].into_iter().flatten() {
        let (s, frame) = get_sketch(doc, state, *id)?;
        if tip_of(s, &frame).is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn fine() -> Tessellation {
    Tessellation { deflection_linear: 0.01, deflection_angular: 0.05, relative_linear: false }
}

/// The points along edges, in order, without repeats.
fn polyline(edges: &[Edge]) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = vec![];
    for e in edges {
        for p in e.approximation_segments(fine()).into_iter().map(d) {
            if out.last().is_none_or(|q| q.distance(p) > 1e-7) {
                out.push(p);
            }
        }
    }
    out
}

fn snap(d: f64) -> f64 {
    if d.abs() < 1e-6 { 0.0 } else { d }
}

/// Where a polyline crosses a plane, the crossing nearest `near`.
pub(crate) fn crossing(line: &[DVec3], at: DVec3, n: DVec3, near: DVec3) -> Option<DVec3> {
    let mut best: Option<DVec3> = None;
    for w in line.windows(2) {
        // An end on the plane, give or take rounding, crosses it.
        let (da, db) = (snap((w[0] - at).dot(n)), snap((w[1] - at).dot(n)));
        if da * db > 0.0 || (da - db).abs() < 1e-15 {
            continue;
        }
        let p = w[0] + (w[1] - w[0]) * (da / (da - db));
        if best.is_none_or(|b| b.distance(near) > p.distance(near)) {
            best = Some(p);
        }
    }
    best
}

/// The distance from a point to a polyline.
fn distance_to(line: &[DVec3], p: DVec3) -> f64 {
    line.windows(2)
        .map(|w| {
            let v = w[1] - w[0];
            let t = if v.length_squared() > 1e-18 { ((p - w[0]).dot(v) / v.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(w[0] + v * t)
        })
        .fold(f64::INFINITY, f64::min)
}

/// A cubic between two points with their slopes, over a span of length h.
fn hermite(p0: DVec3, m0: DVec3, p1: DVec3, m1: DVec3, h: f64, u: f64) -> DVec3 {
    let (u2, u3) = (u * u, u * u * u);
    p0 * (2.0 * u3 - 3.0 * u2 + 1.0) + m0 * (h * (u3 - 2.0 * u2 + u)) + p1 * (-2.0 * u3 + 3.0 * u2) + m1 * (h * (u3 - u2))
}

/// A centerline: its points, how far along it each lies, and a frame at
/// each that turns no more than the line does (by double reflection), so
/// that sections placed in it neither twist nor shrink round bends.
struct Spine {
    p: Vec<DVec3>,
    s: Vec<f64>,
    t: Vec<DVec3>,
    r: Vec<DVec3>,
}

impl Spine {
    fn new(p: Vec<DVec3>) -> Option<Spine> {
        let n = p.len();
        if n < 2 {
            return None;
        }
        let mut s = vec![0.0];
        for k in 1..n {
            s.push(s[k - 1] + p[k].distance(p[k - 1]));
        }
        let t: Vec<DVec3> = (0..n).map(|k| (p[(k + 1).min(n - 1)] - p[k.saturating_sub(1)]).try_normalize()).collect::<Option<_>>()?;
        let any = if t[0].x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
        let mut r = vec![(any - t[0] * any.dot(t[0])).try_normalize()?];
        for k in 0..n - 1 {
            let v1 = p[k + 1] - p[k];
            let c1 = v1.dot(v1);
            let (rl, tl) = if c1 > 1e-18 { (r[k] - v1 * (2.0 / c1 * v1.dot(r[k])), t[k] - v1 * (2.0 / c1 * v1.dot(t[k]))) } else { (r[k], t[k]) };
            let v2 = t[k + 1] - tl;
            let c2 = v2.dot(v2);
            let rn = if c2 > 1e-18 { rl - v2 * (2.0 / c2 * v2.dot(rl)) } else { rl };
            r.push((rn - t[k + 1] * rn.dot(t[k + 1])).try_normalize().unwrap_or(r[k]));
        }
        Some(Spine { p, s, t, r })
    }

    /// The point `at` along, and the frame there: along, and two across.
    fn at(&self, at: f64) -> (DVec3, [DVec3; 3]) {
        let k = self.s.partition_point(|x| *x <= at).clamp(1, self.s.len() - 1) - 1;
        let h = self.s[k + 1] - self.s[k];
        let u = if h > 1e-12 { (at - self.s[k]) / h } else { 0.0 };
        let c = self.p[k].lerp(self.p[k + 1], u);
        let w = u.clamp(0.0, 1.0);
        let t = self.t[k].lerp(self.t[k + 1], w).try_normalize().unwrap_or(self.t[k]);
        let r0 = self.r[k].lerp(self.r[k + 1], w);
        let r = (r0 - t * r0.dot(t)).try_normalize().unwrap_or(self.r[k]);
        (c, [t, r, t.cross(r)])
    }

    /// How far along it crosses a plane, at the crossing nearest `near`.
    fn crossing(&self, at: DVec3, n: DVec3, near: DVec3) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        for k in 0..self.p.len() - 1 {
            let (da, db) = (snap((self.p[k] - at).dot(n)), snap((self.p[k + 1] - at).dot(n)));
            if da * db > 0.0 || (da - db).abs() < 1e-15 {
                continue;
            }
            let f = da / (da - db);
            let d = self.p[k].lerp(self.p[k + 1], f).distance(near);
            if best.is_none_or(|b| b.1 > d) {
                best = Some((self.s[k] + (self.s[k + 1] - self.s[k]) * f, d));
            }
        }
        best.map(|b| b.0)
    }

    /// How far its direction turns between two places along it (radians).
    fn turn(&self, a: f64, b: f64) -> f64 {
        let ts: Vec<DVec3> = (0..=24).map(|q| self.at(a + (b - a) * q as f64 / 24.0).1[0]).collect();
        ts.windows(2).map(|w| w[0].dot(w[1]).clamp(-1.0, 1.0).acos()).sum()
    }
}

/// One section between the profiles (or at one).
struct Station {
    ring: Vec<DVec3>,
    /// A point profile.
    tip: bool,
}

/// Which way a ring of places goes on at one of them (the first is there
/// again at the end).
fn ahead(p: &[DVec3], i: usize) -> DVec3 {
    let n = p.len() - 1;
    p[(i % n + 1) % n] - p[(i % n + n - 1) % n]
}

/// How much longer than its chord a cubic's tangent has to be, to go like an
/// arc between two directions.
fn bow(a: DVec3, b: DVec3) -> f64 {
    let t = a.dot(b).clamp(-1.0, 1.0).acos().max(1e-6);
    4.0 * (t / 4.0).tan() / (2.0 * (t / 2.0).sin())
}

pub(crate) fn build(doc: &Document, state: &State, sketches: &[FeatureId], ruled: bool, more: &LoftMore) -> Result<Solid, String> {
    let fancy = !more.guides.is_empty() || more.centerline.is_some() || more.start.kind != LoftEndKind::None || more.end.kind != LoftEndKind::None;
    if more.closed {
        if sketches.len() < 3 {
            return Err("Close loft needs three profiles or more.".into());
        }
        if ruled || fancy || more.thin.is_some() {
            return Err("Close loft goes smoothly from the last profile to the first: without guide curves, a centerline, end constraints or Thin Feature.".into());
        }
    }
    let round: Vec<FeatureId> = sketches.iter().copied().chain(sketches.first().copied().filter(|_| more.closed)).collect();
    let sketches = &round[..];
    if ruled && fancy {
        return Err("A loft straight between profiles takes no guide curves, centerline or end constraints.".into());
    }
    // The profiles' points, and where each lies.
    enum Raw {
        Pts(Vec<DVec3>),
        Tip(DVec3),
    }
    let mut raw: Vec<Raw> = vec![];
    let mut normals: Vec<DVec3> = vec![];
    for (i, id) in sketches.iter().enumerate() {
        let (s, frame) = get_sketch(doc, state, *id)?;
        normals.push(frame.normal());
        if let Some(p) = tip_of(s, &frame) {
            if i != 0 && i != sketches.len() - 1 {
                return Err("Only the first or the last profile can be a point.".into());
            }
            raw.push(Raw::Tip(p));
            continue;
        }
        let regions = profile::regions(s);
        let [r] = &regions[..] else { return Err("Each loft profile must be one closed contour, or a point at either end.".into()) };
        if !r.holes.is_empty() {
            return Err("Loft profiles cannot have holes yet.".into());
        }
        let edges: Vec<Edge> = r.outer.iter().map(|g| seg_edges(g, &frame, DVec3::ZERO)).collect::<Result<_, _>>()?;
        let mut pts = polyline(&edges);
        if pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-7 {
            pts.pop();
        }
        if pts.len() < 3 {
            return Err("A loft profile is too small.".into());
        }
        raw.push(Raw::Pts(pts));
    }
    // Each profile's normal along the loft, so that the rings turn the same
    // way about it even where the loft bends a right angle or more between
    // two profiles (by their planes alone, the way round is then unknown).
    let rough: Vec<DVec3> = raw
        .iter()
        .map(|r| match r {
            Raw::Tip(t) => *t,
            Raw::Pts(p) => p.iter().copied().sum::<DVec3>() / p.len() as f64,
        })
        .collect();
    let along: Vec<DVec3> = (0..raw.len())
        .map(|i| {
            let a = if more.closed { ahead(&rough, i) } else if i + 1 < raw.len() { rough[i + 1] - rough[i] } else if i > 0 { rough[i] - rough[i - 1] } else { normals[i] };
            if normals[i].dot(a) < 0.0 { -normals[i] } else { normals[i] }
        })
        .collect();
    // The profiles, as rings that match.
    let mut seam = 0;
    let mut profs: Vec<Prof> = vec![];
    let mut last: Option<(Vec<DVec3>, DVec3, DVec3, usize)> = None;
    for (i, r) in raw.into_iter().enumerate() {
        let pts = match r {
            Raw::Tip(p) => {
                profs.push(Prof::Tip(p));
                continue;
            }
            Raw::Pts(p) => p,
        };
        let before = last.as_ref().map(|(ring, mid, turn, k)| (ring.clone(), *mid, if turn.dot(along[*k]) < 0.0 { -along[i] } else { along[i] }));
        let mut ring = loft_ring_n(pts, before.as_ref(), N);
        if let (true, Some(Prof::Ring(first))) = (more.closed && i + 1 == sketches.len(), profs.first()) {
            // The first profile again: the very points of it.
            let near = |p: DVec3| (0..N).min_by(|a, b| first[*a].distance(p).total_cmp(&first[*b].distance(p))).unwrap_or(0);
            let (s, t) = (near(ring.0[0]), near(ring.0[N / 8]));
            if (t + N - s) % N > N / 2 {
                return Err("The profiles do not run round in a loop. Check their order.".into());
            }
            seam = s;
            ring.0 = (0..N).map(|j| first[(j + s) % N]).collect();
        }
        profs.push(Prof::Ring(ring.0.clone()));
        last = Some((ring.0, ring.1, ring.2, i));
    }
    if more.closed && profs.iter().any(|p| matches!(p, Prof::Tip(_))) {
        return Err("Close loft takes no profile that is a point.".into());
    }
    if profs.iter().all(|p| matches!(p, Prof::Tip(_))) {
        return Err("A loft needs a profile that is not a point.".into());
    }
    let count = profs.len();
    let pts: Vec<Vec<DVec3>> = profs
        .iter()
        .map(|p| match p {
            Prof::Ring(r) => r.clone(),
            Prof::Tip(t) => vec![*t; N],
        })
        .collect();
    let mids: Vec<DVec3> = pts.iter().map(|r| r.iter().copied().sum::<DVec3>() / N as f64).collect();
    // Normals pointing along the loft.
    for i in 0..count {
        let along = if more.closed { ahead(&mids, i) } else if i + 1 < count { mids[i + 1] - mids[i] } else { mids[i] - mids[i - 1] };
        if normals[i].dot(along) < 0.0 {
            normals[i] = -normals[i];
        }
    }
    // Where each profile lies along the loft.
    let mut at = vec![0.0];
    for i in 1..count {
        let h = mids[i].distance(mids[i - 1]);
        if h < 1e-6 {
            return Err("Two profiles lie in the same place.".into());
        }
        // (Closed, about as long as the arc between them.)
        at.push(at[i - 1] + if more.closed { h * bow(normals[i - 1], normals[i]) } else { h });
    }
    // Which way out of its profile each point is, in its plane.
    let outward = |i: usize, j: usize| -> DVec3 {
        let Prof::Ring(r) = &profs[i] else { return DVec3::ZERO };
        let t = r[(j + 1) % N] - r[(j + N - 1) % N];
        let round = (0..N).map(|q| (r[q] - mids[i]).cross(r[(q + 1) % N] - mids[i])).sum::<DVec3>();
        t.cross(round).normalize_or_zero()
    };
    // The given ways at the ends.
    let ways = |first: bool, end: &LoftEnd| -> Result<Vec<DVec3>, String> {
        let i = if first { 0 } else { count - 1 };
        let n = normals[i];
        if !matches!(end.kind, LoftEndKind::DirectionVector | LoftEndKind::TangencyToFace) && end.draft_deg == 0.0 {
            return Ok(vec![n; N]);
        }
        if more.centerline.is_some() {
            return Err("With a centerline an end is free, or square to its profile without a draft angle.".into());
        }
        if !(-85.0..=85.0).contains(&end.draft_deg) {
            return Err("The draft angle of an end must lie between -85 and 85 degrees.".into());
        }
        let Prof::Ring(ring) = &profs[i] else {
            return if end.kind == LoftEndKind::NormalToProfile { Ok(vec![n; N]) } else { Err("This constraint needs a profile that is not a point.".into()) };
        };
        if end.kind == LoftEndKind::TangencyToFace {
            let size = ring.iter().map(|p| p.distance(mids[i])).fold(0.0, f64::max);
            let tol = (size * 2e-3).max(1e-3);
            let bodies = state.all();
            let faces: Vec<_> = bodies.iter().flat_map(|b| b.iter_face()).filter(|f| [0, N / 4, N / 2, 3 * N / 4, N / 8].iter().any(|j| d(f.project(k(ring[*j])).0).distance(ring[*j]) < tol)).collect();
            return (0..N)
                .map(|j| {
                    let t = (ring[(j + 1) % N] - ring[(j + N - 1) % N]).normalize_or_zero();
                    faces
                        .iter()
                        .filter_map(|f| {
                            let (q, m) = f.project(k(ring[j]));
                            let m = d(m).normalize_or_zero();
                            let way = m.cross(t).try_normalize()?;
                            (d(q).distance(ring[j]) < tol && way.dot(n).abs() > 0.02).then(|| (d(q).distance(ring[j]), if way.dot(n) < 0.0 { -way } else { way }))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|x| x.1)
                        .ok_or_else(|| "Tangency To Face needs a profile that lies on the edges of a face, with faces of the body leading up to it.".to_string())
                })
                .collect();
        }
        let along = match (end.kind, &end.along) {
            (LoftEndKind::DirectionVector, Some(a)) => {
                let v = resolve_axis(doc, state, a)?.1.normalize();
                if v.dot(n).abs() < 0.02 {
                    return Err("The direction lies in the plane of the profile.".into());
                }
                if v.dot(n) < 0.0 { -v } else { v }
            }
            (LoftEndKind::DirectionVector, None) => return Err("Select the direction vector.".into()),
            _ => n,
        };
        // Out by the angle; toward the last profile that is back in.
        let (sin, cos) = end.draft_deg.to_radians().sin_cos();
        let sin = if first { sin } else { -sin };
        Ok((0..N).map(|j| along * cos + outward(i, j) * sin).collect())
    };
    let (way_a, way_b) = (ways(true, &more.start)?, ways(false, &more.end)?);
    // Slopes of each track at each profile.
    let mut slope = vec![vec![DVec3::ZERO; N]; count];
    for j in 0..N {
        let p = |i: usize| pts[i][j];
        let chord = |i: usize| (p(i + 1) - p(i)) / (at[i + 1] - at[i]);
        for i in 1..count.saturating_sub(1) {
            let (h0, h1) = (at[i] - at[i - 1], at[i + 1] - at[i]);
            slope[i][j] = (chord(i) * h0 + chord(i - 1) * h1) / (h0 + h1);
        }
        let end_slope = |first: bool, end: &LoftEnd| -> DVec3 {
            let (i, o) = if first { (0, 1) } else { (count - 1, count - 2) };
            let c = if first { chord(0) } else { chord(count - 2) };
            match end.kind {
                LoftEndKind::None if count > 2 => c * 2.0 - slope[o][j],
                LoftEndKind::None => c,
                _ => {
                    let size = c.length() * end.length.max(0.0);
                    match profs[i] {
                        Prof::Tip(t) => {
                            // Rounded: leave the point in its plane.
                            let away = p(o) - t;
                            let flat = away - normals[i] * away.dot(normals[i]);
                            let dir = flat.try_normalize().unwrap_or(normals[i]);
                            if first { dir * size } else { -dir * size }
                        }
                        Prof::Ring(_) => (if first { way_a[j] } else { way_b[j] }) * size,
                    }
                }
            }
        };
        let (a, b) = (end_slope(true, &more.start), end_slope(false, &more.end));
        slope[0][j] = a;
        slope[count - 1][j] = b;
    }
    if more.closed {
        // Round in a ring: square to every profile, as fast as its tracks
        // go on both sides of it.
        let n = count - 1;
        let speed = |i: usize, j: usize| (pts[i + 1][j] - pts[i][j]).length() * bow(normals[i], normals[i + 1]) / (at[i + 1] - at[i]);
        for j in 0..N {
            for i in 1..n {
                slope[i][j] = normals[i] * (speed(i - 1, j) + speed(i, j)) / 2.0;
            }
            let q = (j + seam) % N;
            let m = normals[0] * (speed(n - 1, j) + speed(0, q)) / 2.0;
            slope[n][j] = m;
            slope[0][q] = m;
        }
    }
    // How far the centerline and each guide miss each profile, so that
    // the sections between follow them as the profiles do.
    let lerp_miss = |miss: &[Option<DVec3>], i: usize, u: f64| -> DVec3 {
        match (miss[i], miss[i + 1]) {
            (Some(a), Some(b)) => a.lerp(b, u),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => DVec3::ZERO,
        }
    };
    // With a centerline, every profile is put in the centerline's frame
    // where it crosses it, and the sections between are blended there and
    // put back along it: square to it, and as large round bends as on the
    // straight.
    struct Fit {
        line: Spine,
        at: Vec<f64>,
        loc: Vec<Vec<DVec3>>,
        tilt: Vec<Vec<DVec3>>,
        slope: Vec<Vec<DVec3>>,
    }
    let fit = match more.centerline {
        Some(c) => {
            let (edges, _) = sweep_path(doc, state, c, DVec3::ZERO).map_err(|e| format!("Centerline: {e}"))?;
            let mut line = polyline(&edges);
            let places = |sp: &Spine| (0..count).map(|i| sp.crossing(mids[i], normals[i], mids[i])).collect::<Option<Vec<f64>>>();
            let mut sp = Spine::new(line.clone()).ok_or("The centerline is too short.")?;
            let mut at = places(&sp).ok_or("The centerline does not pass through every profile.")?;
            if at[count - 1] < at[0] {
                line.reverse();
                sp = Spine::new(line).ok_or("The centerline is too short.")?;
                at = places(&sp).ok_or("The centerline does not pass through every profile.")?;
            }
            if at.windows(2).any(|w| w[1] < w[0] + 1e-6) {
                return Err("The centerline must pass through the profiles in their order.".into());
            }
            // In the frame: each profile turned square to the centerline
            // (its shape as drawn, which the sections between blend), and
            // how far that is from the profile as it lies, which fades
            // away over the first half of the span on either side.
            let mut loc: Vec<Vec<DVec3>> = vec![];
            let mut tilt: Vec<Vec<DVec3>> = vec![];
            for i in 0..count {
                let (c, f) = sp.at(at[i]);
                let local = |d: DVec3| DVec3::new(d.dot(f[0]), d.dot(f[1]), d.dot(f[2]));
                let turn = match profs[i] {
                    Prof::Ring(_) => glam::DQuat::from_rotation_arc(normals[i], f[0]),
                    Prof::Tip(_) => glam::DQuat::IDENTITY,
                };
                let square: Vec<DVec3> = pts[i].iter().map(|p| local(turn * (*p - c))).collect();
                tilt.push(pts[i].iter().zip(&square).map(|(p, q)| local(*p - c) - *q).collect());
                loc.push(square);
            }
            let mut slope = vec![vec![DVec3::ZERO; N]; count];
            for j in 0..N {
                let chord = |i: usize| (loc[i + 1][j] - loc[i][j]) / (at[i + 1] - at[i]);
                for i in 1..count.saturating_sub(1) {
                    let (h0, h1) = (at[i] - at[i - 1], at[i + 1] - at[i]);
                    slope[i][j] = (chord(i) * h0 + chord(i - 1) * h1) / (h0 + h1);
                }
                let end_slope = |first: bool, end: &LoftEnd| -> DVec3 {
                    let (i, o) = if first { (0, 1) } else { (count - 1, count - 2) };
                    let c = if first { chord(0) } else { chord(count - 2) };
                    match end.kind {
                        LoftEndKind::None if count > 2 => c * 2.0 - slope[o][j],
                        LoftEndKind::None => c,
                        // Square to the profile: the section keeps its
                        // shape as it leaves along the centerline.
                        _ => match profs[i] {
                            Prof::Ring(_) => DVec3::ZERO,
                            Prof::Tip(_) => {
                                let away = loc[o][j] - loc[i][j];
                                let dir = DVec3::new(0.0, away.y, away.z).try_normalize().unwrap_or(DVec3::X);
                                let size = c.length() * end.length.max(0.0);
                                if first { dir * size } else { -dir * size }
                            }
                        },
                    }
                };
                let (a, b) = (end_slope(true, &more.start), end_slope(false, &more.end));
                slope[0][j] = a;
                slope[count - 1][j] = b;
            }
            Some(Fit { line: sp, at, loc, tilt, slope })
        }
        None => None,
    };
    // Guide curves move the ring points nearest them, and their
    // neighbours less and less.
    let mut guides: Vec<(usize, Vec<DVec3>, Vec<Option<DVec3>>)> = vec![];
    for g in &more.guides {
        let name = doc.get(*g).map(|f| f.name.clone()).unwrap_or_default();
        let (edges, _) = sweep_path(doc, state, *g, DVec3::ZERO).map_err(|e| format!("Guide curve {name}: {e}"))?;
        let line = polyline(&edges);
        if line.len() < 2 {
            return Err(format!("Guide curve {name} is empty."));
        }
        // The ring point the guide runs through: nearest it on the profile
        // it comes closest to.
        let mut best = (f64::INFINITY, 0usize);
        for p in &profs {
            if let Prof::Ring(r) = p {
                for (j, q) in r.iter().enumerate() {
                    let dist = distance_to(&line, *q);
                    if dist < best.0 {
                        best = (dist, j);
                    }
                }
            }
        }
        let j = best.1;
        let miss: Vec<Option<DVec3>> = (0..count)
            .map(|i| match profs[i] {
                Prof::Tip(_) => Some(DVec3::ZERO),
                Prof::Ring(_) => crossing(&line, mids[i], normals[i], pts[i][j]).map(|x| x - pts[i][j]),
            })
            .collect();
        if miss.iter().all(|m| m.is_none()) {
            return Err(format!("Guide curve {name} does not reach the profiles."));
        }
        guides.push((j, line, miss));
    }
    let around = |a: usize, b: usize| {
        let x = a.abs_diff(b);
        x.min(N - x)
    };
    // How far round the ring each guide reaches: a quarter, or up to the
    // next guide, so that each guide is met exactly.
    let reach: Vec<f64> = guides
        .iter()
        .enumerate()
        .map(|(a, (ja, _, _))| guides.iter().enumerate().filter(|(b, _)| *b != a).map(|(_, (jb, _, _))| around(*ja, *jb)).fold(N / 4, usize::min).max(1) as f64)
        .collect();
    let curves = guides.len();
    // A section between profiles i and i + 1, u of the way: from the
    // tracks (along the centerline, if there is one), then moved by the
    // guides. Gives it and the moves the guides made.
    let fade = |u: f64| {
        let x = (2.0 * u).min(1.0);
        2.0 * x * x * x - 3.0 * x * x + 1.0
    };
    let section = |i: usize, u: f64| -> (Vec<DVec3>, Vec<DVec3>) {
        let (mut ring, n): (Vec<DVec3>, DVec3) = match &fit {
            Some(f) => {
                let h = f.at[i + 1] - f.at[i];
                let (c, fr) = f.line.at(f.at[i] + h * u);
                let ring = (0..N)
                    .map(|j| {
                        let q = hermite(f.loc[i][j], f.slope[i][j], f.loc[i + 1][j], f.slope[i + 1][j], h, u) + f.tilt[i][j] * fade(u) + f.tilt[i + 1][j] * fade(1.0 - u);
                        c + fr[0] * q.x + fr[1] * q.y + fr[2] * q.z
                    })
                    .collect();
                (ring, fr[0])
            }
            None => {
                let h = at[i + 1] - at[i];
                let ring = (0..N).map(|j| hermite(pts[i][j], slope[i][j], pts[i + 1][j], slope[i + 1][j], h, u)).collect();
                (ring, normals[i].lerp(normals[i + 1], u).try_normalize().unwrap_or(normals[i]))
            }
        };
        let mut made = Vec::with_capacity(curves);
        let mid = ring.iter().copied().sum::<DVec3>() / N as f64;
        let mut moves = vec![DVec3::ZERO; N];
        for ((j, line, miss), r) in guides.iter().zip(&reach) {
            let shift = crossing(line, mid, n, ring[*j]).map_or(DVec3::ZERO, |x| x - ring[*j] - lerp_miss(miss, i, u));
            made.push(shift);
            for (q, m) in moves.iter_mut().enumerate() {
                let dist = around(q, *j) as f64;
                if dist < *r {
                    let c = (std::f64::consts::FRAC_PI_2 * dist / r).cos();
                    *m += shift * (c * c);
                }
            }
        }
        ring.iter_mut().zip(moves).for_each(|(p, m)| *p += m);
        (ring, made)
    };
    // The sections: thirds of each span, and up to MORE more where the
    // curves bend away from a straight line between those by over 0.1
    // (each one more makes the loft slower).
    const FINE: usize = 12;
    const MORE: usize = 2;
    let mut stations: Vec<Station> = vec![];
    // Closed: made in two halves, which part at this profile.
    let half = count / 2;
    let mut split = 0;
    for i in 0..count - 1 {
        if i == half {
            split = stations.len();
        }
        stations.push(Station { ring: pts[i].clone(), tip: matches!(profs[i], Prof::Tip(_)) });
        if ruled {
            continue;
        }
        let fine: Vec<(Vec<DVec3>, Vec<DVec3>)> = (0..=FINE).map(|q| if q == 0 || q == FINE { (vec![], vec![DVec3::ZERO; curves]) } else { section(i, q as f64 / FINE as f64) }).collect();
        // Round a bending centerline, a section at least every 15°.
        let steps = match &fit {
            Some(f) => STEPS.max((f.line.turn(f.at[i], f.at[i + 1]) / (std::f64::consts::PI / 12.0)).ceil() as usize).min(FINE),
            None if more.closed => STEPS * 2,
            None => STEPS,
        };
        let mut chosen: Vec<usize> = (0..=steps).map(|k| k * FINE / steps).collect();
        chosen.dedup();
        let want = chosen.len() + MORE;
        while chosen.len() < want {
            let mut worst = (0.1, None);
            for w in chosen.windows(2) {
                let (a, b) = (w[0], w[1]);
                for q in a + 1..b {
                    let t = (q - a) as f64 / (b - a) as f64;
                    let off = (0..curves).map(|c| fine[q].1[c].distance(fine[a].1[c].lerp(fine[b].1[c], t))).fold(0.0, f64::max);
                    if off > worst.0 {
                        worst = (off, Some(q));
                    }
                }
            }
            match worst.1 {
                Some(q) => {
                    chosen.push(q);
                    chosen.sort_unstable();
                }
                None => break,
            }
        }
        // Next to a point, more sections closer and closer to it: from the
        // last ring the skin goes to the point in one span, and a long one
        // there makes a spike instead of the rounded or straight tip.
        let mut us: Vec<f64> = chosen.into_iter().filter(|q| *q > 0 && *q < FINE).map(|q| q as f64 / FINE as f64).collect();
        // So too next to an end square to its profile: the skin leaves the
        // end along the line to the next section, not along the track.
        let square = |end: &LoftEnd| end.kind != LoftEndKind::None;
        let near_end: &[f64] = match profs[i + 1] {
            Prof::Tip(_) => &[0.8, 0.93, 0.98],
            Prof::Ring(_) if (i + 2 == count && square(&more.end)) || (more.closed && (i + 2 == count || i + 1 == half)) => &[0.96],
            Prof::Ring(_) => &[],
        };
        let last = us.last().copied().unwrap_or(0.0);
        us.extend(near_end.iter().copied().filter(|u| *u > last));
        let near_start: &[f64] = match profs[i] {
            Prof::Tip(_) => &[0.02, 0.07, 0.2],
            Prof::Ring(_) if (i == 0 && square(&more.start)) || (more.closed && (i == 0 || i == half)) => &[0.04],
            Prof::Ring(_) => &[],
        };
        let first = us.first().copied().unwrap_or(1.0);
        us.splice(0..0, near_start.iter().copied().filter(|u| *u < first));
        for u in us {
            let q = (u * FINE as f64).round() as usize;
            let ring = if (u * FINE as f64 - q as f64).abs() < 1e-9 && q > 0 && q < FINE { fine[q].0.clone() } else { section(i, u).0 };
            stations.push(Station { ring, tip: false });
        }
    }
    stations.push(Station { ring: pts[count - 1].clone(), tip: matches!(profs[count - 1], Prof::Tip(_)) });
    // Skin.
    let start = stations.first().filter(|s| s.tip).map(|s| k(s.ring[0]));
    let end = stations.last().filter(|s| s.tip).map(|s| k(s.ring[0]));
    let skin = |rings: &[Vec<DVec3>]| -> Result<Solid, String> {
        let sections: Vec<Vec<Edge>> = rings.iter().map(|r| ring_edges(r)).collect::<Result<_, _>>()?;
        Solid::loft_tips(&sections, ruled, start, end).map_err(|e| format!("The loft could not be made: {e:?}"))
    };
    let rings: Vec<Vec<DVec3>> = stations.iter().filter(|s| !s.tip).map(|s| s.ring.clone()).collect();
    if more.closed {
        // Two halves, that meet at the first profile and at one of the others.
        let halves = vec![skin(&rings[..=split])?, skin(&rings[split..])?];
        let whole = union_all(halves)?;
        let [one] = &whole[..] else { return Err("The loft does not close.".into()) };
        return Ok(one.clone());
    }
    let Some(thin) = &more.thin else { return skin(&rings) };
    if start.is_some() || end.is_some() {
        return Err("A thin loft cannot begin or end at a point.".into());
    }
    let t = thin.thickness.abs();
    if t < 1e-6 {
        return Err("Enter a thickness for the thin feature.".into());
    }
    // The wall: the surface moved by the thickness square to itself at
    // every point, in or out; the first and last rings kept in the planes
    // of their profiles. Capped ends: the inner ends pulled in by the
    // thickness, and the inside left as a void.
    let mut moved = offset_rings(&rings, if thin.outward { t } else { -t });
    let n = moved.len();
    for (i, normal) in [(0, normals[0]), (n - 1, normals[count - 1])] {
        let on = rings[i][0];
        moved[i].iter_mut().for_each(|p| *p -= normal * (*p - on).dot(normal));
    }
    let (mut big, mut small) = if thin.outward { (moved, rings) } else { (rings, moved) };
    if thin.cap_ends {
        let (first, last) = (normals[0], normals[count - 1]);
        let shift = |ring: &mut Vec<DVec3>, by: DVec3| ring.iter_mut().for_each(|p| *p += by);
        if thin.outward {
            shift(&mut big[0], -first * t);
            shift(&mut big[n - 1], last * t);
        } else {
            shift(&mut small[0], first * t);
            shift(&mut small[n - 1], -last * t);
        }
    }
    let edges = |rings: &[Vec<DVec3>]| rings.iter().map(|r| ring_edges(r)).collect::<Result<Vec<_>, _>>();
    let wall = Solid::thin_loft(&edges(&big)?, &edges(&small)?, ruled, thin.cap_ends).map_err(|e| format!("The thin loft could not be made: {e:?}"))?;
    if !wall.is_valid() {
        return Err("The thin loft is not sound: try a smaller thickness.".into());
    }
    Ok(wall)
}

/// Rings moved by `by` along the surface's normal at each point (outwards
/// when positive), the normal taken from the neighbours round the ring and
/// along the loft.
fn offset_rings(rings: &[Vec<DVec3>], by: f64) -> Vec<Vec<DVec3>> {
    let m = rings.len();
    (0..m)
        .map(|i| {
            let ring = &rings[i];
            let n = ring.len();
            let mid = ring.iter().copied().sum::<DVec3>() / n as f64;
            let (a, b) = (&rings[i.saturating_sub(1)], &rings[(i + 1).min(m - 1)]);
            let normal = |j: usize| {
                let round = ring[(j + 1) % n] - ring[(j + n - 1) % n];
                let along = b[j] - a[j];
                round.cross(along)
            };
            // Which way is out: as at the point furthest from the middle.
            let far = (0..n).max_by(|x, y| ring[*x].distance_squared(mid).total_cmp(&ring[*y].distance_squared(mid))).unwrap_or(0);
            let sign = if normal(far).dot(ring[far] - mid) < 0.0 { -1.0 } else { 1.0 };
            (0..n)
                .map(|j| {
                    let out = (normal(j) * sign).try_normalize().unwrap_or_else(|| (ring[j] - mid).normalize_or_zero());
                    ring[j] + out * by
                })
                .collect()
        })
        .collect()
}

/// A ring in four smooth pieces, cut at the same places of every section
/// (OCCT's smooth loft through sections of one closed curve each swells
/// between them; through sections of matching pieces it does not).
pub(crate) fn ring_edges(ring: &[DVec3]) -> Result<Vec<Edge>, String> {
    let pts: Vec<cadrum::DVec3> = ring.iter().map(|p| k(*p)).collect();
    let q = pts.len() / 4;
    let mut edges = vec![];
    for piece in 0..4 {
        let part: Vec<cadrum::DVec3> = (piece * q..=(piece + 1) * q).map(|i| pts[i % pts.len()]).collect();
        edges.push(Edge::bspline(&part, BSplineEnd::NotAKnot).map_err(|e| format!("{e:?}"))?);
    }
    Ok(edges)
}
