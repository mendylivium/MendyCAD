//! The sketch cut into areas: every curve is split where it meets another,
//! and each piece of the plane bounded by the pieces is one area. Extrude
//! and Revolve use them for Selected Contours, where the curves of a sketch
//! cross and its loops alone do not say what is solid.

use glam::DVec2;
use std::f64::consts::TAU;

use super::{Edge, Loop, Region, Seg, depths, loop_polygon, loops_of, point_in_poly, reversed, sample_edge, signed_area, thinned};
use crate::sketch::{EntityKind, Sketch, angle_of};

/// Two points closer than this are one.
const TOL: f64 = 1e-5;

/// A sketch curve before it is split.
#[derive(Clone, Debug)]
enum Curve {
    /// Parameter 0..1.
    Line(DVec2, DVec2),
    /// Counterclockwise from `a0` by `sweep` (TAU for a circle); parameter 0..1.
    Arc { c: DVec2, r: f64, a0: f64, sweep: f64, p0: DVec2, p1: DVec2 },
    /// Parameter 0..sides; a closed one does not repeat its start.
    Poly { pts: Vec<DVec2>, closed: bool },
}

/// A straight or round piece, for finding where curves meet.
#[derive(Clone, Copy, Debug)]
enum Prim {
    Line(DVec2, DVec2),
    Arc { c: DVec2, r: f64, a0: f64, sweep: f64 },
}

/// Where two pieces meet: the parameter (0..1) on each, and whether they
/// only touch there.
#[derive(Clone, Copy, Debug)]
struct Hit {
    ta: f64,
    tb: f64,
    at: DVec2,
    touch: bool,
}

impl Curve {
    fn closed(&self) -> bool {
        match self {
            Curve::Line(..) => false,
            Curve::Arc { sweep, .. } => *sweep >= TAU - 1e-12,
            Curve::Poly { closed, .. } => *closed,
        }
    }

    /// The parameter at the end (one turn for a closed curve).
    fn span(&self) -> f64 {
        match self {
            Curve::Poly { pts, closed } => (if *closed { pts.len() } else { pts.len() - 1 }) as f64,
            _ => 1.0,
        }
    }

    fn at(&self, t: f64) -> DVec2 {
        match self {
            Curve::Line(a, b) => *a + (*b - *a) * t,
            Curve::Arc { c, r, a0, sweep, p0, p1 } => {
                if t <= 0.0 && !self.closed() {
                    return *p0;
                }
                if t >= 1.0 && !self.closed() {
                    return *p1;
                }
                let a = a0 + sweep * t;
                *c + DVec2::new(a.cos(), a.sin()) * *r
            }
            Curve::Poly { pts, closed } => {
                let n = pts.len();
                let m = self.span();
                let t = if *closed { t.rem_euclid(m) } else { t.clamp(0.0, m) };
                let i = (t.floor() as usize).min(m as usize - 1);
                let f = t - i as f64;
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                if !closed && i + 1 == n - 1 && f >= 1.0 {
                    return b;
                }
                a + (b - a) * f
            }
        }
    }

    fn length(&self) -> f64 {
        match self {
            Curve::Line(a, b) => a.distance(*b),
            Curve::Arc { r, sweep, .. } => r * sweep,
            Curve::Poly { pts, closed } => {
                let n = pts.len();
                let m = if *closed { n } else { n - 1 };
                (0..m).map(|i| pts[i].distance(pts[(i + 1) % n])).sum()
            }
        }
    }

    /// How long the curve is from `t0` to `t1`.
    fn len_between(&self, t0: f64, t1: f64) -> f64 {
        match self {
            Curve::Poly { pts, .. } => {
                let n = pts.len();
                let mut d = 0.0;
                let mut at = self.at(t0);
                let mut k = t0.floor() as i64 + 1;
                while (k as f64) < t1 {
                    let p = pts[(k as usize) % n];
                    d += at.distance(p);
                    at = p;
                    k += 1;
                }
                d + at.distance(self.at(t1))
            }
            _ => self.length() * (t1 - t0).abs(),
        }
    }

    /// The pieces, each with the curve parameter it starts at and covers.
    fn prims(&self) -> Vec<(Prim, f64, f64)> {
        match self {
            Curve::Line(a, b) => vec![(Prim::Line(*a, *b), 0.0, 1.0)],
            Curve::Arc { c, r, a0, sweep, .. } => vec![(Prim::Arc { c: *c, r: *r, a0: *a0, sweep: *sweep }, 0.0, 1.0)],
            Curve::Poly { pts, .. } => {
                let n = pts.len();
                (0..self.span() as usize).map(|i| (Prim::Line(pts[i], pts[(i + 1) % n]), i as f64, 1.0)).collect()
            }
        }
    }

    fn bounds(&self) -> (DVec2, DVec2) {
        match self {
            Curve::Arc { c, r, .. } => (*c - DVec2::splat(*r), *c + DVec2::splat(*r)),
            Curve::Line(a, b) => (a.min(*b), a.max(*b)),
            Curve::Poly { pts, .. } => pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
        }
    }
}

impl Prim {
    fn bounds(&self) -> (DVec2, DVec2) {
        match self {
            Prim::Line(a, b) => (a.min(*b), a.max(*b)),
            Prim::Arc { c, r, .. } => (*c - DVec2::splat(*r), *c + DVec2::splat(*r)),
        }
    }
}

/// Where on an arc a point lies (0..1), if it does.
fn arc_param(c: DVec2, r: f64, a0: f64, sweep: f64, p: DVec2) -> Option<f64> {
    let tol = TOL / r.max(TOL);
    let ang = (angle_of(p - c) - a0).rem_euclid(TAU);
    if sweep >= TAU - 1e-12 {
        return Some(ang / TAU);
    }
    if ang <= sweep + tol {
        Some((ang / sweep).min(1.0))
    } else if TAU - ang < tol {
        Some(0.0)
    } else {
        None
    }
}

fn line_param(a: DVec2, b: DVec2, p: DVec2) -> Option<f64> {
    let d = b - a;
    let l2 = d.length_squared();
    if l2 < 1e-30 {
        return None;
    }
    let t = (p - a).dot(d) / l2;
    let e = TOL / l2.sqrt();
    (t >= -e && t <= 1.0 + e && (a + d * t).distance(p) < TOL).then(|| t.clamp(0.0, 1.0))
}

fn meet(p: Prim, q: Prim) -> Vec<Hit> {
    match (p, q) {
        (Prim::Line(a, b), Prim::Line(c, d)) => meet_lines(a, b, c, d),
        (Prim::Line(a, b), Prim::Arc { c, r, a0, sweep }) => meet_line_arc(a, b, c, r, a0, sweep),
        (Prim::Arc { c, r, a0, sweep }, Prim::Line(a, b)) => meet_line_arc(a, b, c, r, a0, sweep).into_iter().map(|h| Hit { ta: h.tb, tb: h.ta, ..h }).collect(),
        (Prim::Arc { c: c1, r: r1, a0: s1, sweep: w1 }, Prim::Arc { c: c2, r: r2, a0: s2, sweep: w2 }) => meet_arcs((c1, r1, s1, w1), (c2, r2, s2, w2)),
    }
}

fn meet_lines(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Vec<Hit> {
    let (r, s) = (b - a, d - c);
    let (lr, ls) = (r.length(), s.length());
    if lr < 1e-15 || ls < 1e-15 {
        return vec![];
    }
    let den = r.perp_dot(s);
    if den.abs() < 1e-12 * lr * ls {
        // Parallel: where they lie on one another, each end on the other.
        if (c - a).perp_dot(r).abs() / lr > TOL {
            return vec![];
        }
        let mut out = vec![];
        for (p, u) in [(c, 0.0), (d, 1.0)] {
            if let Some(t) = line_param(a, b, p) {
                out.push(Hit { ta: t, tb: u, at: p, touch: true });
            }
        }
        for (p, t) in [(a, 0.0), (b, 1.0)] {
            if let Some(u) = line_param(c, d, p) {
                out.push(Hit { ta: t, tb: u, at: p, touch: true });
            }
        }
        return out;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    let (ea, eb) = (TOL / lr, TOL / ls);
    if t < -ea || t > 1.0 + ea || u < -eb || u > 1.0 + eb {
        return vec![];
    }
    let (t, u) = (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0));
    vec![Hit { ta: t, tb: u, at: a + r * t, touch: false }]
}

fn meet_line_arc(a: DVec2, b: DVec2, c: DVec2, r: f64, a0: f64, sweep: f64) -> Vec<Hit> {
    let d = b - a;
    let l2 = d.length_squared();
    if l2 < 1e-30 {
        return vec![];
    }
    let l = l2.sqrt();
    let t0 = (c - a).dot(d) / l2;
    let foot = a + d * t0;
    let h = foot.distance(c);
    if h > r + TOL {
        return vec![];
    }
    let (ts, touch) = if (h - r).abs() <= TOL {
        (vec![t0], true)
    } else {
        let half = (r * r - h * h).max(0.0).sqrt() / l;
        (vec![t0 - half, t0 + half], false)
    };
    let e = TOL / l;
    ts.into_iter()
        .filter(|t| *t >= -e && *t <= 1.0 + e)
        .filter_map(|t| {
            let t = t.clamp(0.0, 1.0);
            let p = a + d * t;
            arc_param(c, r, a0, sweep, p).map(|u| Hit { ta: t, tb: u, at: p, touch })
        })
        .collect()
}

fn meet_arcs((c1, r1, s1, w1): (DVec2, f64, f64, f64), (c2, r2, s2, w2): (DVec2, f64, f64, f64)) -> Vec<Hit> {
    let dv = c2 - c1;
    let dist = dv.length();
    let point = |ang: f64, c: DVec2, r: f64| c + DVec2::new(ang.cos(), ang.sin()) * r;
    if dist < TOL && (r1 - r2).abs() < TOL {
        // One circle: where the arcs lie on one another, each end on the other.
        let mut out = vec![];
        if w2 < TAU - 1e-12 {
            for (ang, u) in [(s2, 0.0), (s2 + w2, 1.0)] {
                let p = point(ang, c2, r2);
                if let Some(t) = arc_param(c1, r1, s1, w1, p) {
                    out.push(Hit { ta: t, tb: u, at: p, touch: true });
                }
            }
        }
        if w1 < TAU - 1e-12 {
            for (ang, t) in [(s1, 0.0), (s1 + w1, 1.0)] {
                let p = point(ang, c1, r1);
                if let Some(u) = arc_param(c2, r2, s2, w2, p) {
                    out.push(Hit { ta: t, tb: u, at: p, touch: true });
                }
            }
        }
        return out;
    }
    if dist < 1e-15 || dist > r1 + r2 + TOL || dist < (r1 - r2).abs() - TOL {
        return vec![];
    }
    let dir = dv / dist;
    let (pts, touch) = if (dist - (r1 + r2)).abs() <= TOL {
        (vec![c1 + dir * r1], true)
    } else if (dist - (r1 - r2).abs()).abs() <= TOL {
        (vec![if r1 >= r2 { c1 + dir * r1 } else { c1 - dir * r1 }], true)
    } else {
        let a = (r1 * r1 - r2 * r2 + dist * dist) / (2.0 * dist);
        let h = (r1 * r1 - a * a).max(0.0).sqrt();
        let base = c1 + dir * a;
        let n = dir.perp();
        (vec![base + n * h, base - n * h], false)
    };
    pts.into_iter()
        .filter_map(|p| {
            let t = arc_param(c1, r1, s1, w1, p)?;
            let u = arc_param(c2, r2, s2, w2, p)?;
            Some(Hit { ta: t, tb: u, at: p, touch })
        })
        .collect()
}

/// Every place two of the curves meet: (curve, parameter) on both sides.
fn all_hits(curves: &[Curve]) -> Vec<(usize, f64, usize, f64, Hit)> {
    let mut prims = vec![];
    for (ci, c) in curves.iter().enumerate() {
        for (p, base, _) in c.prims() {
            prims.push((ci, base, p, p.bounds()));
        }
    }
    let mut order: Vec<usize> = (0..prims.len()).collect();
    order.sort_by(|a, b| prims[*a].3.0.x.total_cmp(&prims[*b].3.0.x));
    let mut out = vec![];
    for (k, &i) in order.iter().enumerate() {
        let (ci, bi, pi, (lo, hi)) = prims[i];
        for &j in &order[k + 1..] {
            let (cj, bj, pj, (lo2, hi2)) = prims[j];
            if lo2.x > hi.x + TOL {
                break;
            }
            if lo2.y > hi.y + TOL || hi2.y < lo.y - TOL || hi2.x < lo.x - TOL {
                continue;
            }
            // Two sides of one polyline meet at their shared corner.
            if ci == cj {
                let Curve::Poly { pts, closed } = &curves[ci] else { continue };
                let (x, y) = (bi as usize, bj as usize);
                let n = pts.len();
                let next = |a: usize, b: usize| a + 1 == b || (*closed && (a + 1) % n == b);
                if x == y || next(x, y) || next(y, x) {
                    continue;
                }
            }
            for h in meet(pi, pj) {
                out.push((ci, bi + h.ta, cj, bj + h.tb, h));
            }
        }
    }
    out
}

/// The curves of the sketch that bound areas, and with them, for a whole
/// circle, closed curve or text letter, how to give it back as it was.
fn curves_of(s: &Sketch) -> (Vec<Curve>, Vec<Option<Loop>>) {
    let mut curves = vec![];
    let mut whole = vec![];
    for (ei, e) in s.live_entities() {
        if e.construction {
            continue;
        }
        match e.kind {
            EntityKind::Line { a, b } => {
                let (pa, pb) = (s.p(a), s.p(b));
                if pa.distance(pb) >= TOL {
                    curves.push(Curve::Line(pa, pb));
                    whole.push(None);
                }
            }
            EntityKind::Arc { center, start, end } => {
                let (c, p0, p1) = (s.p(center), s.p(start), s.p(end));
                let r = p0.distance(c);
                let a0 = angle_of(p0 - c);
                let sweep = (angle_of(p1 - c) - a0).rem_euclid(TAU);
                if r >= TOL && sweep * r >= TOL && p0.distance(p1) >= TOL {
                    curves.push(Curve::Arc { c, r, a0, sweep, p0, p1 });
                    whole.push(None);
                }
            }
            EntityKind::Circle { center, radius } if radius > TOL => {
                let c = s.p(center);
                let p = c + DVec2::X * radius;
                curves.push(Curve::Arc { c, r: radius, a0: 0.0, sweep: TAU, p0: p, p1: p });
                whole.push(Some(vec![Seg::Circle { center: c, radius }]));
            }
            EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => {
                let mut pts = s.spline_samples(ei);
                if matches!(e.kind, EntityKind::Spline { .. }) {
                    pts = thinned(pts);
                }
                pts.dedup_by(|a, b| a.distance(*b) < 1e-12);
                if pts.len() < 2 {
                    continue;
                }
                if pts[0].distance(pts[pts.len() - 1]) < TOL {
                    pts.pop();
                    if pts.len() >= 3 {
                        whole.push(Some(vec![Seg::Spline { pts: pts.clone(), closed: true }]));
                        curves.push(Curve::Poly { pts, closed: true });
                    }
                    continue;
                }
                curves.push(Curve::Poly { pts, closed: false });
                whole.push(None);
            }
            _ => {}
        }
    }
    for l in s.text_loops() {
        let mut pts = loop_polygon(&l);
        pts.dedup_by(|a, b| a.distance(*b) < 1e-12);
        while pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) < 1e-12 {
            pts.pop();
        }
        if pts.len() >= 3 {
            curves.push(Curve::Poly { pts, closed: true });
            whole.push(Some(l));
        }
    }
    (curves, whole)
}

/// One area: its outer cycle, and the cycles of what lies inside it.
#[derive(Clone, Debug)]
struct Face {
    outer: usize,
    holes: Vec<usize>,
}

/// A sketch cut into areas.
#[derive(Clone, Debug, Default)]
pub struct Areas {
    verts: Vec<DVec2>,
    edges: Vec<Edge>,
    /// The original loop of an edge that is a whole closed curve.
    whole: Vec<Option<Loop>>,
    /// The half-edge after each, around its area.
    next: Vec<usize>,
    cycles: Vec<Vec<usize>>,
    polys: Vec<Vec<DVec2>>,
    areas: Vec<f64>,
    faces: Vec<Face>,
    /// The area each half-edge bounds, if a closed one.
    face_of: Vec<Option<usize>>,
}

/// Angle at which an edge leaves its vertex, taken a short way along it so
/// that a curve touching another at the vertex sorts on its own side.
fn leave_angle(e: &Edge, verts: &[DVec2], forward: bool) -> f64 {
    if e.pts.len() >= 2 {
        let n = e.pts.len();
        return angle_of(if forward { e.pts[1] - e.pts[0] } else { e.pts[n - 2] - e.pts[n - 1] });
    }
    let (from, to) = if forward { (verts[e.a], verts[e.b]) } else { (verts[e.b], verts[e.a]) };
    match e.arc {
        None => angle_of(to - from),
        Some(c) => {
            let r = verts[e.a].distance(c).max(1e-12);
            let a0 = angle_of(verts[e.a] - c);
            let mut sweep = (angle_of(verts[e.b] - c) - a0).rem_euclid(TAU);
            if sweep < 1e-9 {
                sweep = TAU;
            }
            let step = (sweep * 1e-3).min(1e-3 / r);
            let ang = if forward { a0 + step } else { a0 + sweep - step };
            angle_of(c + DVec2::new(ang.cos(), ang.sin()) * r - from)
        }
    }
}

impl Areas {
    pub fn of(s: &Sketch) -> Self {
        let (curves, whole_of) = curves_of(s);
        // Where each curve is cut.
        let mut cuts: Vec<Vec<f64>> = vec![vec![]; curves.len()];
        for (ci, ti, cj, tj, _) in all_hits(&curves) {
            cuts[ci].push(ti);
            cuts[cj].push(tj);
        }
        let mut a = Areas::default();
        let vid = |p: DVec2, verts: &mut Vec<DVec2>| -> usize {
            if let Some(i) = verts.iter().position(|v| v.distance(p) < TOL) {
                i
            } else {
                verts.push(p);
                verts.len() - 1
            }
        };
        for (ci, c) in curves.iter().enumerate() {
            let span = c.span();
            let closed = c.closed();
            let mut ts = std::mem::take(&mut cuts[ci]);
            if closed {
                for t in ts.iter_mut() {
                    *t = t.rem_euclid(span);
                }
            } else {
                ts.push(0.0);
                ts.push(span);
            }
            ts.sort_by(f64::total_cmp);
            // Cuts closer than the tolerance are one.
            let mut kept: Vec<f64> = vec![];
            for t in ts {
                if kept.last().is_none_or(|l| c.len_between(*l, t) >= TOL) {
                    kept.push(t);
                }
            }
            if !closed && kept.len() >= 2 && c.len_between(kept[kept.len() - 1], span) < TOL {
                *kept.last_mut().unwrap() = span;
            }
            let mut pieces: Vec<(f64, f64, bool)> = vec![];
            if closed {
                if kept.len() >= 2 && c.len_between(kept[kept.len() - 1], kept[0] + span) < TOL {
                    kept.pop();
                }
                match kept.len() {
                    0 => pieces.push((0.0, span, true)),
                    n => {
                        for i in 0..n {
                            let (t0, t1) = (kept[i], if i + 1 < n { kept[i + 1] } else { kept[0] + span });
                            pieces.push((t0, t1, n == 1 && kept[0] == 0.0));
                        }
                    }
                }
            } else {
                for w in kept.windows(2) {
                    pieces.push((w[0], w[1], false));
                }
            }
            for (t0, t1, is_whole) in pieces {
                if !is_whole && c.len_between(t0, t1) < TOL {
                    continue;
                }
                let (p0, p1) = (c.at(t0), c.at(t1));
                let va = vid(p0, &mut a.verts);
                let vb = if closed && (t1 - t0 - span).abs() < 1e-12 { va } else { vid(p1, &mut a.verts) };
                let e = match c {
                    Curve::Line(..) => {
                        if va == vb {
                            continue;
                        }
                        Edge { a: va, b: vb, arc: None, pts: vec![] }
                    }
                    Curve::Arc { c: center, .. } => {
                        if va == vb && !(closed && (t1 - t0 - span).abs() < 1e-12) {
                            continue;
                        }
                        Edge { a: va, b: vb, arc: Some(*center), pts: vec![] }
                    }
                    Curve::Poly { pts, .. } => {
                        let n = pts.len();
                        let mut out = vec![a.verts[va]];
                        let mut k = t0.floor() as i64 + 1;
                        while (k as f64) < t1 - 1e-12 {
                            out.push(pts[(k as usize) % n]);
                            k += 1;
                        }
                        out.push(a.verts[vb]);
                        out.dedup_by(|x, y| x.distance(*y) < 1e-12);
                        if out.len() < 2 || (out.len() == 2 && va == vb) {
                            continue;
                        }
                        Edge { a: va, b: vb, arc: None, pts: out }
                    }
                };
                a.edges.push(e);
                a.whole.push(if is_whole { whole_of[ci].clone() } else { None });
            }
        }
        a.dedup_edges();
        a.prune();
        a.walk();
        a
    }

    /// Two edges between the same points along the same way are one.
    fn dedup_edges(&mut self) {
        let mut keep = vec![true; self.edges.len()];
        let mid = |e: &Edge, verts: &[DVec2]| {
            let mut p = vec![];
            sample_edge(e, verts, true, &mut p);
            if e.pts.len() >= 2 {
                e.pts[e.pts.len() / 2]
            } else if e.arc.is_some() {
                p[p.len() / 2]
            } else {
                (verts[e.a] + verts[e.b]) * 0.5
            }
        };
        let mids: Vec<DVec2> = self.edges.iter().map(|e| mid(e, &self.verts)).collect();
        for i in 0..self.edges.len() {
            if !keep[i] {
                continue;
            }
            for j in i + 1..self.edges.len() {
                let (x, y) = (&self.edges[i], &self.edges[j]);
                let same_ends = (x.a == y.a && x.b == y.b) || (x.a == y.b && x.b == y.a);
                if keep[j] && same_ends && mids[i].distance(mids[j]) < TOL * 10.0 {
                    keep[j] = false;
                }
            }
        }
        let mut k = 0;
        self.edges.retain(|_| {
            k += 1;
            keep[k - 1]
        });
        let mut k = 0;
        self.whole.retain(|_| {
            k += 1;
            keep[k - 1]
        });
    }

    /// Edges with a free end bound nothing.
    fn prune(&mut self) {
        loop {
            let mut deg = vec![0usize; self.verts.len()];
            for e in &self.edges {
                deg[e.a] += 1;
                deg[e.b] += 1;
            }
            let before = self.edges.len();
            let keep: Vec<bool> = self.edges.iter().map(|e| deg[e.a] >= 2 && deg[e.b] >= 2).collect();
            let mut k = 0;
            self.edges.retain(|_| {
                k += 1;
                keep[k - 1]
            });
            let mut k = 0;
            self.whole.retain(|_| {
                k += 1;
                keep[k - 1]
            });
            if self.edges.len() == before {
                break;
            }
        }
    }

    fn from(&self, h: usize) -> usize {
        let e = &self.edges[h / 2];
        if h % 2 == 0 { e.a } else { e.b }
    }

    fn to(&self, h: usize) -> usize {
        let e = &self.edges[h / 2];
        if h % 2 == 0 { e.b } else { e.a }
    }

    fn walk(&mut self) {
        let n = self.edges.len() * 2;
        let mut outgoing: Vec<Vec<(f64, usize)>> = vec![vec![]; self.verts.len()];
        for (i, e) in self.edges.iter().enumerate() {
            outgoing[e.a].push((leave_angle(e, &self.verts, true), 2 * i));
            outgoing[e.b].push((leave_angle(e, &self.verts, false), 2 * i + 1));
        }
        for o in outgoing.iter_mut() {
            o.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        self.next = (0..n)
            .map(|h| {
                let list = &outgoing[self.to(h)];
                let idx = list.iter().position(|(_, x)| *x == h ^ 1).unwrap();
                list[(idx + list.len() - 1) % list.len()].1
            })
            .collect();
        // Connected parts, to tell which cycles lie inside which.
        let mut part: Vec<usize> = (0..self.verts.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        for e in &self.edges {
            let (x, y) = (root(&mut part, e.a), root(&mut part, e.b));
            part[x] = y;
        }
        let mut cycle_of = vec![usize::MAX; n];
        for start in 0..n {
            if cycle_of[start] != usize::MAX {
                continue;
            }
            let id = self.cycles.len();
            let mut cyc = vec![];
            let mut h = start;
            while cycle_of[h] == usize::MAX && cyc.len() <= n {
                cycle_of[h] = id;
                cyc.push(h);
                h = self.next[h];
            }
            let mut poly = vec![];
            for &h in &cyc {
                sample_edge(&self.edges[h / 2], &self.verts, h % 2 == 0, &mut poly);
            }
            self.areas.push(signed_area(&poly));
            self.polys.push(poly);
            self.cycles.push(cyc);
        }
        let part_of: Vec<usize> = self.cycles.iter().map(|c| root(&mut part, self.from(c[0]))).collect();
        let mut face_of_cycle = vec![None; self.cycles.len()];
        for (i, &a) in self.areas.iter().enumerate() {
            if a > 1e-12 {
                face_of_cycle[i] = Some(self.faces.len());
                self.faces.push(Face { outer: i, holes: vec![] });
            }
        }
        // The outer cycle of a part lies in the smallest area of another
        // part around it.
        for i in 0..self.cycles.len() {
            if self.areas[i] >= -1e-12 {
                continue;
            }
            let probe = self.polys[i][0];
            let around = self
                .faces
                .iter()
                .enumerate()
                .filter(|(_, f)| part_of[f.outer] != part_of[i] && point_in_poly(probe, &self.polys[f.outer]))
                .min_by(|x, y| self.areas[x.1.outer].total_cmp(&self.areas[y.1.outer]))
                .map(|(k, _)| k);
            if let Some(k) = around {
                self.faces[k].holes.push(i);
                face_of_cycle[i] = Some(k);
            }
        }
        self.face_of = (0..n).map(|h| face_of_cycle[cycle_of[h]]).collect();
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The area a point of the sketch lies in.
    pub fn at(&self, p: DVec2) -> Option<usize> {
        self.faces
            .iter()
            .enumerate()
            .filter(|(_, f)| point_in_poly(p, &self.polys[f.outer]) && !f.holes.iter().any(|h| point_in_poly(p, &self.polys[*h])))
            .min_by(|x, y| self.areas[x.1.outer].total_cmp(&self.areas[y.1.outer]))
            .map(|(k, _)| k)
    }

    /// A cycle of half-edges as a loop of sketch segments, the way it runs.
    fn cycle_loop(&self, cyc: &[usize]) -> Loop {
        let mut l: Loop = vec![];
        for &h in cyc {
            let fwd = h % 2 == 0;
            let e = &self.edges[h / 2];
            if let Some(w) = &self.whole[h / 2] {
                l.extend(if fwd { w.clone() } else { reversed(w) });
                continue;
            }
            let (a, b) = (self.verts[self.from(h)], self.verts[self.to(h)]);
            if e.pts.len() >= 2 {
                let mut pts = e.pts.clone();
                if !fwd {
                    pts.reverse();
                }
                l.push(Seg::Spline { pts, closed: false });
                continue;
            }
            match e.arc {
                None => l.push(Seg::Line(a, b)),
                Some(c) => {
                    let mut pts = vec![];
                    sample_edge(e, &self.verts, true, &mut pts);
                    let r = self.verts[e.a].distance(c);
                    let a0 = angle_of(self.verts[e.a] - c);
                    let mut sw = (angle_of(self.verts[e.b] - c) - a0).rem_euclid(TAU);
                    if sw < 1e-9 {
                        sw = TAU;
                    }
                    let mid = c + DVec2::new((a0 + sw / 2.0).cos(), (a0 + sw / 2.0).sin()) * r;
                    if e.a == e.b {
                        // A whole circle cut at one point.
                        l.push(Seg::Circle { center: c, radius: r });
                    } else {
                        l.push(Seg::Arc { start: a, mid, end: b, center: c });
                    }
                }
            }
        }
        l
    }

    /// One area as a region, its loops counterclockwise.
    pub fn region(&self, k: usize) -> Region {
        let f = &self.faces[k];
        Region { outer: self.cycle_loop(&self.cycles[f.outer]), holes: f.holes.iter().map(|h| reversed(&self.cycle_loop(&self.cycles[*h]))).collect() }
    }

    /// The areas picked, those that share an edge made one.
    pub fn merged(&self, picked: &[usize]) -> Vec<Region> {
        let n = self.next.len();
        let inside = |h: usize| self.face_of[h].is_some_and(|f| picked.contains(&f));
        let edge = |h: usize| inside(h) && !inside(h ^ 1);
        let mut seen = vec![false; n];
        let mut outers: Vec<(Loop, Vec<DVec2>)> = vec![];
        let mut holes: Vec<(Loop, Vec<DVec2>)> = vec![];
        for start in 0..n {
            if seen[start] || !edge(start) {
                continue;
            }
            let mut cyc = vec![];
            let mut h = start;
            let mut guard = 0;
            loop {
                seen[h] = true;
                cyc.push(h);
                let mut g = self.next[h];
                let mut turn = 0;
                while !edge(g) && turn <= n {
                    g = self.next[g ^ 1];
                    turn += 1;
                }
                h = g;
                guard += 1;
                if h == start || seen[h] || guard > n {
                    break;
                }
            }
            if h != start {
                continue;
            }
            let mut poly = vec![];
            for &h in &cyc {
                sample_edge(&self.edges[h / 2], &self.verts, h % 2 == 0, &mut poly);
            }
            let l = self.cycle_loop(&cyc);
            if signed_area(&poly) > 0.0 {
                outers.push((l, poly));
            } else {
                holes.push((reversed(&l), poly));
            }
        }
        let mut out: Vec<Region> = outers.iter().map(|(l, _)| Region { outer: l.clone(), holes: vec![] }).collect();
        for (l, poly) in holes {
            let probe = poly[0];
            if let Some(k) = (0..outers.len()).filter(|k| point_in_poly(probe, &outers[*k].1)).min_by(|x, y| signed_area(&outers[*x].1).total_cmp(&signed_area(&outers[*y].1))) {
                out[k].holes.push(l);
            }
        }
        out
    }
}

/// The closed area of the sketch a point lies in, as a region.
pub fn region_at(s: &Sketch, p: DVec2) -> Option<Region> {
    let a = Areas::of(s);
    a.at(p).map(|k| a.region(k))
}

/// The areas under the points picked for Selected Contours, as regions.
pub fn selected_regions(s: &Sketch, picks: &[[f64; 2]]) -> Result<Vec<Region>, String> {
    let a = Areas::of(s);
    let mut faces = vec![];
    for p in picks {
        let at = DVec2::new(p[0], p[1]);
        let f = a.at(at).ok_or(format!("A selected contour at ({:.2}, {:.2}) is no longer closed. Edit the feature and pick the areas again.", at.x, at.y))?;
        if !faces.contains(&f) {
            faces.push(f);
        }
    }
    Ok(a.merged(&faces))
}

/// The ends of a segment, where it meets the next one of its loop.
fn ends(s: &Seg) -> Vec<DVec2> {
    match s {
        Seg::Line(a, b) => vec![*a, *b],
        Seg::Arc { start, end, .. } => vec![*start, *end],
        Seg::Circle { .. } => vec![],
        Seg::Spline { pts, closed } => {
            if *closed {
                vec![]
            } else {
                vec![pts[0], pts[pts.len() - 1]]
            }
        }
    }
}

fn seg_curve(s: &Seg) -> Curve {
    match s {
        Seg::Line(a, b) => Curve::Line(*a, *b),
        Seg::Arc { start, mid, end, center } => {
            let r = start.distance(*center);
            let (a0, a1) = (angle_of(*start - *center), angle_of(*end - *center));
            let sweep = (a1 - a0).rem_euclid(TAU);
            let am = (angle_of(*mid - *center) - a0).rem_euclid(TAU);
            if am <= sweep {
                Curve::Arc { c: *center, r, a0, sweep, p0: *start, p1: *end }
            } else {
                Curve::Arc { c: *center, r, a0: a1, sweep: TAU - sweep, p0: *end, p1: *start }
            }
        }
        Seg::Circle { center, radius } => {
            let p = *center + DVec2::X * *radius;
            Curve::Arc { c: *center, r: *radius, a0: 0.0, sweep: TAU, p0: p, p1: p }
        }
        Seg::Spline { pts, closed } => Curve::Poly { pts: pts.clone(), closed: *closed },
    }
}

/// Where two closed loops of the sketch cross one another, if any do:
/// then the sketch alone does not say what is solid, and Extrude asks for
/// Selected Contours. Loops that only touch do not cross.
pub fn contours_cross(s: &Sketch) -> Option<DVec2> {
    first_crossing(&loops_of(s), |_, _| true)
}

/// Where loops cross that the whole sketch cannot be made of: one of them
/// lies inside another and would be taken for a hole. Loops that cross
/// side by side are joined, as they always were.
pub fn contours_cross_holes(s: &Sketch) -> Option<DVec2> {
    let loops = loops_of(s);
    let polys: Vec<Vec<DVec2>> = loops.iter().map(loop_polygon).collect();
    let depth = depths(&polys);
    first_crossing(&loops, |i, j| depth[i] > 0 || depth[j] > 0)
}

fn first_crossing(loops: &[Loop], counts: impl Fn(usize, usize) -> bool) -> Option<DVec2> {
    let boxes: Vec<(DVec2, DVec2)> = loops
        .iter()
        .map(|l| l.iter().map(|g| seg_curve(g).bounds()).fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), (a, b)| (lo.min(a), hi.max(b))))
        .collect();
    for i in 0..loops.len() {
        for j in i + 1..loops.len() {
            let ((lo, hi), (lo2, hi2)) = (boxes[i], boxes[j]);
            if lo2.x > hi.x + TOL || hi2.x < lo.x - TOL || lo2.y > hi.y + TOL || hi2.y < lo.y - TOL || !counts(i, j) {
                continue;
            }
            for g in &loops[i] {
                for k in &loops[j] {
                    let curves = [seg_curve(g), seg_curve(k)];
                    let (b1, b2) = (curves[0].bounds(), curves[1].bounds());
                    if b2.0.x > b1.1.x + TOL || b2.1.x < b1.0.x - TOL || b2.0.y > b1.1.y + TOL || b2.1.y < b1.0.y - TOL {
                        continue;
                    }
                    let near_end = |p: DVec2| ends(g).iter().chain(ends(k).iter()).any(|e| e.distance(p) < TOL * 10.0);
                    let hits = all_hits(&curves);
                    if let Some((.., h)) = hits.into_iter().find(|(ci, _, cj, _, h)| ci != cj && !h.touch && !near_end(h.at)) {
                        return Some(h.at);
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(s: &mut Sketch, x0: f64, y0: f64, x1: f64, y1: f64) {
        let p: Vec<_> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
    }

    fn circle(s: &mut Sketch, x: f64, y: f64, r: f64) {
        let c = s.add_point(DVec2::new(x, y));
        s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    }

    fn area(regions: &[Region]) -> f64 {
        regions.iter().map(|r| signed_area(&loop_polygon(&r.outer)).abs() - r.holes.iter().map(|h| signed_area(&loop_polygon(h)).abs()).sum::<f64>()).sum()
    }

    /// The sketch of issue 9: a circle on a corner of a rectangle.
    fn corner() -> Sketch {
        let mut s = Sketch::new();
        rect(&mut s, 0.0, 0.0, 40.0, 20.0);
        circle(&mut s, 0.0, 0.0, 10.0);
        s
    }

    #[test]
    fn a_circle_on_a_corner_makes_three_areas() {
        let s = corner();
        assert!(contours_cross(&s).is_some());
        let a = Areas::of(&s);
        assert_eq!(a.len(), 3);
        let quarter = std::f64::consts::PI * 100.0 / 4.0;
        let one = |x: f64, y: f64| area(&[a.region(a.at(DVec2::new(x, y)).unwrap())]);
        // The rectangle less the quarter, the quarter, and the rest of the circle.
        assert!((one(30.0, 10.0) - (800.0 - quarter)).abs() < 0.5, "{}", one(30.0, 10.0));
        assert!((one(3.0, 3.0) - quarter).abs() < 0.5);
        assert!((one(-3.0, -3.0) - 3.0 * quarter).abs() < 2.0, "{}", one(-3.0, -3.0));
        assert!(a.at(DVec2::new(50.0, 50.0)).is_none());
        // The outer cut of the quarter is a true arc, not points.
        let q = a.region(a.at(DVec2::new(3.0, 3.0)).unwrap());
        assert!(q.outer.iter().any(|g| matches!(g, Seg::Arc { .. })), "{:?}", q.outer);
    }

    #[test]
    fn areas_picked_side_by_side_are_one() {
        let s = corner();
        let both = selected_regions(&s, &[[30.0, 10.0], [3.0, 3.0]]).unwrap();
        assert_eq!(both.len(), 1);
        assert!((area(&both) - 800.0).abs() < 0.5, "{}", area(&both));
        assert!(both[0].holes.is_empty());
        // The rectangle and the outer part of the circle touch only at the cuts.
        let apart = selected_regions(&s, &[[30.0, 10.0], [-3.0, -3.0]]).unwrap();
        assert_eq!(apart.len(), 2);
        let all = selected_regions(&s, &[[30.0, 10.0], [3.0, 3.0], [-3.0, -3.0]]).unwrap();
        assert_eq!(all.len(), 1);
        let quarter = std::f64::consts::PI * 100.0 / 4.0;
        assert!((area(&all) - (800.0 + 3.0 * quarter)).abs() < 2.0, "{}", area(&all));
        assert!(selected_regions(&s, &[[100.0, 100.0]]).is_err());
    }

    #[test]
    fn a_hole_and_a_touching_circle_do_not_cross() {
        let mut s = Sketch::new();
        rect(&mut s, 0.0, 0.0, 10.0, 10.0);
        circle(&mut s, 5.0, 5.0, 2.0);
        assert!(contours_cross(&s).is_none());
        // Touching the side from inside.
        let mut t = Sketch::new();
        rect(&mut t, 0.0, 0.0, 10.0, 10.0);
        circle(&mut t, 5.0, 8.0, 2.0);
        assert!(contours_cross(&t).is_none());
        // Picked, the ring around a hole keeps it.
        let mut u = Sketch::new();
        rect(&mut u, 0.0, 0.0, 10.0, 10.0);
        circle(&mut u, 5.0, 5.0, 2.0);
        let r = selected_regions(&u, &[[1.0, 1.0]]).unwrap();
        assert_eq!((r.len(), r[0].holes.len()), (1, 1));
        assert!(matches!(r[0].holes[0][..], [Seg::Circle { .. }]));
        let r = selected_regions(&u, &[[5.0, 5.0]]).unwrap();
        assert_eq!((r.len(), r[0].holes.len()), (1, 0));
        assert!((area(&r) - std::f64::consts::PI * 4.0).abs() < 0.05);
    }

    #[test]
    fn crossing_rectangles_make_three_areas() {
        let mut s = Sketch::new();
        rect(&mut s, 0.0, 0.0, 10.0, 10.0);
        rect(&mut s, 5.0, 5.0, 15.0, 15.0);
        assert!(contours_cross(&s).is_some());
        // Side by side, they are joined as before.
        assert!(contours_cross_holes(&s).is_none());
        assert!(contours_cross_holes(&corner()).is_some());
        let a = Areas::of(&s);
        assert_eq!(a.len(), 3);
        let mid = selected_regions(&s, &[[7.0, 7.0]]).unwrap();
        assert!((area(&mid) - 25.0).abs() < 1e-6);
        let all = selected_regions(&s, &[[1.0, 1.0], [7.0, 7.0], [12.0, 12.0]]).unwrap();
        assert_eq!(all.len(), 1);
        assert!((area(&all) - 175.0).abs() < 1e-6, "{}", area(&all));
        assert_eq!(all[0].outer.len(), 8);
    }

    #[test]
    fn crossing_circles_make_three_areas() {
        let mut s = Sketch::new();
        circle(&mut s, 0.0, 0.0, 10.0);
        circle(&mut s, 10.0, 0.0, 10.0);
        assert!(contours_cross(&s).is_some());
        let a = Areas::of(&s);
        assert_eq!(a.len(), 3);
        let lens = selected_regions(&s, &[[5.0, 0.0]]).unwrap();
        // Two circular segments of 120 degrees.
        let seg = 100.0 * (TAU / 3.0 - (TAU / 3.0).sin()) / 2.0;
        assert!((area(&lens) - 2.0 * seg).abs() < 0.5, "{}", area(&lens));
    }

    #[test]
    fn crossed_lines_in_a_rectangle_are_picked_one_by_one() {
        let mut s = Sketch::new();
        rect(&mut s, 0.0, 0.0, 10.0, 10.0);
        let p = [s.add_point(DVec2::new(0.0, 0.0)), s.add_point(DVec2::new(10.0, 10.0)), s.add_point(DVec2::new(10.0, 0.0)), s.add_point(DVec2::new(0.0, 10.0))];
        s.add_line(p[0], p[1], false);
        s.add_line(p[2], p[3], false);
        // As before: the rectangle, nothing said to cross.
        assert!(contours_cross(&s).is_none());
        assert_eq!(Areas::of(&s).len(), 4);
        let one = selected_regions(&s, &[[5.0, 1.0]]).unwrap();
        assert!((area(&one) - 25.0).abs() < 1e-6);
    }
}
