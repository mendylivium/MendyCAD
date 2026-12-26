//! Fillets and chamfers. For each edge a tool is made: the bit between the
//! two faces and the round that a ball rolling along both leaves (or the
//! slope of a chamfer). It is taken off a convex edge and added to a concave
//! one. Where three rounds meet, what the ball does not reach goes as well.

use crate::boolean::{Op, combine};
use crate::curve::Curve;
use crate::isect;
use crate::make::{self, Res};
use crate::math::*;
use crate::nurbs::{End, Sheet, Spline, slopes};
use crate::surf::Surf;
use crate::topo::*;
use glam::DVec3;
use crate::hash::{HashMap, HashSet};
use std::sync::Arc;

/// What to do to an edge.
#[derive(Clone, Copy, Debug)]
pub enum Cut {
    /// Radii at its start and end.
    Round(f64, f64),
    /// Distances on the face to its left and the one to its right.
    Slope(f64, f64),
}

/// An edge between two faces, seen from its left one (`f[0]` goes along it
/// forward).
#[derive(Clone)]
pub struct Seam {
    pub e: E,
    pub f: [F; 2],
    /// Their surfaces, going on past the edge's ends.
    pub s: [Surf; 2],
    pub convex: bool,
}

/// The two faces of an edge; `None` if it has not two, or they go on
/// smoothly there.
pub fn seam(b: &Body, uses: &Uses, e: &E) -> Option<Seam> {
    let u = uses.get(&Arc::as_ptr(e))?;
    let [x, y] = u[..] else { return None };
    let (x, y) = if b.co(x).fwd { (x, y) } else { (y, x) };
    if !b.co(x).fwd || b.co(y).fwd {
        return None;
    }
    let f = [b.faces[x.0].clone(), b.faces[y.0].clone()];
    let mut vote = 0.0;
    for k in [0.5, 0.2, 0.8] {
        let t = e.a + (e.b - e.a) * k;
        let p = e.c.p(t);
        let (n, m) = (f[0].normal(p), f[1].normal(p));
        vote += n.cross(m).dot(e.c.tangent(t));
    }
    (vote.abs() > 3e-3).then_some(Seam { e: e.clone(), s: [f[0].s.clone(), f[1].s.clone()], f, convex: vote > 0.0 })
}

/// The edges that go on smoothly from these, with them.
pub fn chain(b: &Body, uses: &Uses, from: &[(E, Cut)]) -> Vec<(E, Cut)> {
    let mut out: Vec<(E, Cut)> = vec![];
    let mut at: HashMap<*const Vert, Vec<E>> = HashMap::default();
    for e in b.edges() {
        for v in &e.v {
            at.entry(Arc::as_ptr(v)).or_default().push(e.clone());
        }
    }
    let has = |out: &[(E, Cut)], e: &E| out.iter().any(|x| Arc::ptr_eq(&x.0, e));
    for (e, c) in from {
        if !has(&out, e) {
            out.push((e.clone(), *c));
        }
    }
    let mut i = 0;
    while i < out.len() {
        let (e, c) = out[i].clone();
        i += 1;
        let Some(s) = seam(b, uses, &e) else { continue };
        if e.closed() {
            continue;
        }
        for k in 0..2 {
            let v = &e.v[k];
            let d = e.c.tangent(if k == 0 { e.a } else { e.b }) * if k == 0 { -1.0 } else { 1.0 };
            for g in &at[&Arc::as_ptr(v)] {
                if Arc::ptr_eq(g, &e) || has(&out, g) || g.closed() {
                    continue;
                }
                let j = !Arc::ptr_eq(&g.v[0], v) as usize;
                let x = g.c.tangent(if j == 0 { g.a } else { g.b }) * if j == 0 { 1.0 } else { -1.0 };
                let Some(z) = seam(b, uses, g) else { continue };
                // (Free forms go on into each other less exactly than lines do.)
                let free = [&e, g].iter().any(|e| matches!(e.c, Curve::Spline(_)));
                if x.dot(d) < if free { 0.999 } else { 0.9999 } || z.convex != s.convex {
                    continue;
                }
                // The faces must go on as well as the edge.
                let same = j != k;
                let ok = (0..2).all(|q| s.f[q].normal(v.p).dot(z.f[if same { q } else { 1 - q }].normal(v.p)) > 0.999);
                if ok {
                    let r = match c {
                        Cut::Round(a, b) => {
                            let r = if k == 0 { a } else { b };
                            Cut::Round(r, r)
                        }
                        Cut::Slope(a, b) => if same { Cut::Slope(a, b) } else { Cut::Slope(b, a) },
                    };
                    out.push((g.clone(), r));
                }
            }
        }
    }
    out
}

/// What the tool looks like across the edge at one place: all in a plane.
#[derive(Clone, Copy, Debug)]
struct Section {
    /// On the edge, the ball's centre, and where it touches the faces.
    e: DVec3,
    c: DVec3,
    p: [DVec3; 2],
    /// Square to the plane, along the edge.
    t: DVec3,
    r: f64,
}

impl Section {
    /// The middle of the round (or of the slope).
    fn top(&self) -> DVec3 {
        let m = (self.p[0] + self.p[1]) * 0.5;
        if self.r == 0.0 { m } else { self.c + (m - self.c).normalize_or((self.e - self.c).normalize_or_zero()) * self.r }
    }
}

struct Along<'a> {
    s: &'a Seam,
    cut: Cut,
    /// Points past its ends, if the curve is not simply longer.
    simple: bool,
    /// Sections square to the edge instead of to the way of the ball's centre,
    /// from the first place to the last; at which ends they must be as flat
    /// as the others are all along. (See `tool`.)
    square: Option<(f64, f64, [bool; 2])>,
}

impl Along<'_> {
    /// How much the way of the centre counts at a place.
    fn own(&self, t: f64) -> f64 {
        let Some((a, b, flat)) = self.square else { return 1.0 };
        let k = (t - a) / (b - a);
        let near = |x: f64| { let y = (1.0 - x / 0.3).clamp(0.0, 1.0); y * y * (3.0 - 2.0 * y) };
        (if flat[0] { near(k) } else { 0.0 }).max(if flat[1] { near(1.0 - k) } else { 0.0 })
    }
    /// Where the two surfaces meet, in the plane through `q` square to `d`.
    fn on_both(&self, mut q: DVec3, d: DVec3) -> Option<DVec3> {
        let (a, b) = (&self.s.s[0], &self.s.s[1]);
        for _ in 0..20 {
            let s = planes(&[a.grad(q), b.grad(q), d], &[-a.sd(q), -b.sd(q), 0.0])?;
            q += s;
            if s.length() < 1e-12 {
                break;
            }
        }
        Some(q)
    }
    fn edge_at(&self, t: f64) -> Option<(DVec3, DVec3)> {
        let e = &self.s.e;
        if self.simple {
            return Some((e.c.p(t), e.c.tangent(t)));
        }
        if t >= e.a && t <= e.b {
            // (One from a file may lie a little off the faces it is between.)
            let (p, d) = (e.c.p(t), e.c.tangent(t));
            return Some((self.on_both(p, d).filter(|q| q.distance(p) < 1e-3 * (1.0 + e.length().min(100.0))).unwrap_or(p), d));
        }
        // On along where the two surfaces meet.
        let x = if t < e.a { e.a } else { e.b };
        let (p, d) = (e.c.p(x), e.c.tangent(x));
        let speed = e.c.eval(x)[1].length();
        let mut q = p;
        let steps = 4;
        let mut d = d;
        for _ in 0..steps {
            q += d * ((t - x) * speed / steps as f64);
            q = self.on_both(q, d)?;
            let n = self.s.s[0].grad(q).cross(self.s.s[1].grad(q)).normalize_or_zero();
            d = if n.dot(d) < 0.0 { -n } else { n };
        }
        Some((q, d))
    }
    /// How far a slope goes on each face: away from the edge along it, in the
    /// plane square to it.
    fn rims(&self, e: DVec3, d: DVec3, l: [f64; 2]) -> Option<[DVec3; 2]> {
        let mut p = [e; 2];
        for i in 0..2 {
            let n = self.s.s[i].normal_at(e) * if self.s.f[i].flip { -1.0 } else { 1.0 };
            let into = n.cross(d) * if i == 0 { 1.0 } else { -1.0 };
            let s = &self.s.s[i];
            let mut q = e + into * l[i];
            for _ in 0..40 {
                let w = (q - e).normalize();
                let x = planes(&[s.grad(q), d, w], &[-s.sd(q), (e - q).dot(d), l[i] - (q - e).dot(w)])?;
                q += x;
                if x.length() < 1e-12 {
                    break;
                }
            }
            p[i] = q;
        }
        Some(p)
    }
    /// Where along it a slope begins or ceases to come as far as that on both
    /// faces (see `section`): its rims have a bend there.
    fn bends(&self, t0: f64, t1: f64) -> Vec<f64> {
        let Cut::Slope(a, b) = self.cut else { return vec![] };
        let at = |t: f64| -> Option<[bool; 2]> {
            let (e, d) = self.edge_at(t)?;
            let p = self.rims(e, d, [a, b])?;
            Some([0, 1].map(|i| self.leaves(&p, i) > 0.0))
        };
        let ts: Vec<(f64, Option<[bool; 2]>)> = (0..=32).map(|k| t0 + (t1 - t0) * k as f64 / 32.0).map(|t| (t, at(t))).collect();
        let mut out = vec![];
        for w in ts.windows(2) {
            let (Some(x), Some(y)) = (w[0].1, w[1].1) else { continue };
            for i in (0..2).filter(|i| x[*i] != y[*i]) {
                let (mut lo, mut hi) = (w[0].0, w[1].0);
                for _ in 0..50 {
                    let m = (lo + hi) * 0.5;
                    if at(m).is_some_and(|z| z[i] == x[i]) { lo = m } else { hi = m }
                }
                out.push((lo + hi) * 0.5);
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < (t1 - t0) * 1e-5);
        out
    }
    /// Of the line across a slope: how steeply it leaves the body where it
    /// begins on that face (below zero: it goes into it).
    fn leaves(&self, p: &[DVec3; 2], i: usize) -> f64 {
        let n = self.s.s[i].normal_at(p[i]) * if self.s.f[i].flip { -1.0 } else { 1.0 };
        (p[1 - i] - p[i]).normalize_or_zero().dot(n) * if self.s.convex { 1.0 } else { -1.0 } - 1e-9
    }
    fn section(&self, t: f64) -> Option<Section> {
        let (e, d) = self.edge_at(t)?;
        let own = self.own(t);
        let f = &self.s.f;
        let out = |i: usize| if f[i].flip { -1.0 } else { 1.0 };
        let k = ((t - self.s.e.a) / (self.s.e.b - self.s.e.a)).clamp(0.0, 1.0);
        let side = if self.s.convex { -1.0 } else { 1.0 };
        match self.cut {
            Cut::Round(a, b) => {
                let r = a + (b - a) * k;
                let goal = [side * r * out(0), side * r * out(1)];
                let mut c = e;
                let mut t = d;
                // Square to the plane the section is in.
                let way = |g: [DVec3; 2]| {
                    let n = g[0].cross(g[1]).normalize_or_zero();
                    let n = if n.dot(d) < 0.0 { -n } else { n };
                    if own < 1.0 { (d * (1.0 - own) + n * own).normalize_or_zero() } else { n }
                };
                for i in 0..60 {
                    // There already: the centre may be on an axis, where
                    // there is no telling which way the face is.
                    if i > 0 && (0..2).all(|i| (self.s.s[i].sd(c) - goal[i]).abs() < 1e-12) && (e - c).dot(t).abs() < 1e-12 {
                        break;
                    }
                    let g = [self.s.s[0].grad(c), self.s.s[1].grad(c)];
                    let g = if i == 0 { [self.s.s[0].grad(e), self.s.s[1].grad(e)] } else { g };
                    if i > 0 {
                        t = way(g);
                    }
                    // Where the ball is larger than the bend its centre goes
                    // round, the plane through the edge turns by more than it
                    // was turned: then how it turns must be known as well.
                    let turn = (i >= 8).then(|| {
                        let h = 1e-4 * r;
                        let at = |c: DVec3| (e - c).dot(way([self.s.s[0].grad(c), self.s.s[1].grad(c)]));
                        DVec3::from_array(DVec3::AXES.map(|x| (at(c + x * h) - at(c - x * h)) / (2.0 * h)))
                    });
                    let third = turn.filter(|g| g.is_finite() && g.length() > 1e-6).map_or(t, |g| -g);
                    let s = planes(&[g[0], g[1], third], &[goal[0] - self.s.s[0].sd(c), goal[1] - self.s.s[1].sd(c), (e - c).dot(t)])?;
                    let l = s.length();
                    c += if l > 3.0 * r { s * (3.0 * r / l) } else { s };
                    if l < 1e-12 * (1.0 + r) {
                        break;
                    }
                }
                let p = [0, 1].map(|i| {
                    let mut p = self.s.s[i].foot(c + (e - c) * 1e-6);
                    for k in [1e-3, 1e-3] {
                        p = self.s.s[i].foot(c + (p - c) * k);
                    }
                    let q = self.s.s[i].foot(c);
                    if q.distance(p) < 1e-3 * r { q } else { p }
                });
                let ok = (0..2).all(|i| (self.s.s[i].sd(c) - goal[i]).abs() < 1e-8 && (p[i].distance(c) - r).abs() < 1e-6);
                ok.then_some(Section { e, c, p, t, r })
            }
            Cut::Slope(a, b) => {
                let mut p = self.rims(e, d, [a, b])?;
                // On faces that bend up from the edge the line may leave the
                // body before it gets to its end: it counts up to there only.
                let was = p;
                for i in 0..2 {
                    if self.leaves(&was, i) > 0.0 {
                        let (a, b) = (was[i], was[1 - i]);
                        let s = &self.s.s[i];
                        let (mut x, mut y) = (0.0, ((e - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0));
                        // (Apart from the end itself, where it is on the face.)
                        let side = out(i) * -side;
                        let off = |k: f64| side * s.sd(a + (b - a) * k) / k;
                        if off(y) >= 0.0 {
                            continue;
                        }
                        for _ in 0..60 {
                            let m = (x + y) * 0.5;
                            if off(m) > 0.0 { x = m } else { y = m }
                        }
                        p[i] = s.foot(a + (b - a) * (x + y) * 0.5);
                    }
                }
                Some(Section { e, c: e, p, t: d, r: 0.0 })
            }
        }
    }
}

/// A face on `s` within these loops, the point `m` being in it.
pub(crate) fn around(s: &Surf, loops: Vec<Loop>, m: DVec3) -> F {
    let f = face(s.clone(), false, loops.clone());
    if f.trim().has(&f, s.foot(m), 1e-9) == Side::Out { face(s.clone(), true, loops) } else { f }
}

/// From `a` to `b` in a surface and a plane at once.
fn within(s: &Surf, o: DVec3, n: DVec3, a: &V, b: &V) -> Option<E> {
    if let Surf::Plane { .. } = s {
        return Some(line_edge(a, b));
    }
    let l = a.p.distance(b.p);
    let region = Bbox::of([a.p, b.p]).grow(l * 0.6 + 1e-3);
    let plane = Surf::plane(o, n);
    let (u, v) = (s.uv(a.p), s.uv_near(b.p, s.uv(a.p)));
    // (Along a straight edge the plane may lean by a hair.)
    let d = (v - u).abs() * 0.6 + glam::DVec2::splat(1e-6 + l * 1e-4);
    let m = isect::meet(s, &plane, &region, [(u.min(v) - d, u.max(v) + d), (glam::DVec2::splat(-l * 2.0), glam::DVec2::splat(l * 2.0))]);
    for c in &m.c {
        let closed = c.c.p(c.a).distance(c.c.p(c.b)) < 1e-9;
        let (x, y) = (c.c.nearest(a.p, c.a, c.b), c.c.nearest(b.p, c.a, c.b));
        if c.c.p(x).distance(a.p) > 1e-5 || c.c.p(y).distance(b.p) > 1e-5 {
            continue;
        }
        let (mut lo, mut hi, mut fwd) = if x < y { (x, y, true) } else { (y, x, false) };
        if closed && c.c.length(lo, hi) > 0.5 * c.c.length(c.a, c.b) {
            if !matches!(c.c, Curve::Circle { .. } | Curve::Ellipse { .. }) {
                continue;
            }
            (lo, hi, fwd) = (hi, lo + TAU, !fwd);
        }
        return Some(if fwd { edge(c.c.clone(), lo, hi, a.clone(), b.clone()) } else { edge(c.c.clone(), lo, hi, b.clone(), a.clone()) });
    }
    // Straight along a cone or a cylinder, or nearly.
    let x = (a.p + b.p) * 0.5;
    (s.sd(x).abs() < 1e-7).then(|| line_edge(a, b))
}

fn co(e: &E, from: &V) -> Co {
    Co { e: e.clone(), fwd: Arc::ptr_eq(&e.v[0], from) }
}

/// The face across the tool at an end: an edge on each face and the round.
fn cap(s: &Section, f: &[Surf; 2], v: &[V; 3]) -> Option<([E; 3], F)> {
    let a = within(&f[0], s.e, s.t, &v[0], &v[1])?;
    let b = within(&f[1], s.e, s.t, &v[0], &v[2])?;
    let r = if s.r == 0.0 { line_edge(&v[1], &v[2]) } else { round_edge(s, &v[1], &v[2]) };
    let l = vec![co(&a, &v[0]), co(&r, &v[1]), co(&b, &v[2])];
    let face = around(&Surf::plane(s.e, s.t), vec![l], (s.e + s.top()) * 0.5);
    Some(([a, b, r], face))
}

fn round_edge(s: &Section, a: &V, b: &V) -> E {
    let n = (a.p - s.c).cross(b.p - s.c);
    let f = Frame::with_x(s.c, n, a.p - s.c);
    edge(Curve::Circle { f, r: s.r }, 0.0, f.angle(b.p), a.clone(), b.clone())
}

/// The tool for one edge, from parameter `t0` to `t1` (`round`: all the way
/// round and back).
fn tool(a: &Along, t0: f64, t1: f64, round: bool) -> Option<Body> {
    tool_by(a, t0, t1, round).or_else(|| {
        // Across a bend that is smaller than the ball, planes square to the
        // centre's way come to the edge in the wrong order. Those square to
        // the edge do not; but an end is cut off flat, so there they must be
        // the same.
        if a.simple || round || matches!(a.cut, Cut::Slope(..)) {
            return None;
        }
        let b = Along { square: Some((t0, t1, [false; 2])), ..*a };
        let flat = [t0, t1].map(|t| b.section(t).map(|s| { let n = (s.p[0] - s.c).cross(s.p[1] - s.c).normalize_or_zero(); n.cross(s.t).length() > 1e-8 }));
        tool_by(&Along { square: Some((t0, t1, [flat[0]?, flat[1]?])), ..*a }, t0, t1, round)
    })
}

fn tool_by(a: &Along, t0: f64, t1: f64, round: bool) -> Option<Body> {
    let f = &a.s.s;
    let e = &a.s.e;
    let (s0, s1, sm) = (a.section(t0)?, a.section(t1)?, a.section(0.5 * (t0 + t1))?);
    let size = sm.p[0].distance(sm.e).max(sm.p[1].distance(sm.e));
    // Lines along the edge, on it and where the round begins and ends, and
    // the round itself.
    let same_r = matches!(a.cut, Cut::Slope(..)) || (s0.r - s1.r).abs() < 1e-12;
    let slope = matches!(a.cut, Cut::Slope(..));
    let mut kind: Option<([Curve; 3], Surf, (f64, f64))> = None;
    let check = [0.0, 0.31, 0.74, 1.0].map(|k| a.section(t0 + (t1 - t0) * k));
    let check: Vec<Section> = check.into_iter().collect::<Option<_>>()?;
    let eps = 1e-7 * (1.0 + size);
    match &e.c {
        Curve::Line { d, .. } if same_r => {
            let moved = |p: DVec3, s: &Section| (p - s.e) - d * (p - s.e).dot(*d);
            // (And the edge itself where the line is: one drawn anew may not.)
            let there = |s: &Section| { let v = s.e - s0.e; (v - d * v.dot(*d)).length() < eps };
            if check.iter().all(there) && check.iter().all(|s| (0..2).all(|i| (moved(s.p[i], s) - moved(s0.p[i], &s0)).length() < eps) && (moved(s.c, s) - moved(s0.c, &s0)).length() < eps) {
                let line = |p: DVec3| Curve::Line { o: p, d: *d };
                let s = if slope { Surf::Plane { f: Frame::with_x(s0.p[0], d.cross(s0.p[1] - s0.p[0]), *d) } } else { Surf::Cylinder { f: Frame::with_x(s0.c, *d, s0.p[0] - s0.c), r: s0.r } };
                kind = Some(([line(s0.e), line(s0.p[0]), line(s0.p[1])], s, (0.0, t1 - t0)));
            }
        }
        Curve::Circle { f: g, r: big } if same_r => {
            // In the frame that turns with the edge.
            let turned = |p: DVec3, t: f64| {
                let x = g.at(t);
                let v = p - g.o;
                DVec3::new(v.dot(x), v.dot(g.z.cross(x)), v.dot(g.z))
            };
            let ts = [t0, t0 + (t1 - t0) * 0.31, t0 + (t1 - t0) * 0.74, t1];
            let q = |s: &Section, t: f64| [turned(s.p[0], t), turned(s.p[1], t), turned(s.c, t)];
            let z = q(&s0, t0);
            if check.iter().zip(ts).all(|(s, t)| q(s, t).iter().zip(z).all(|(a, b)| (*a - b).length() < eps)) && z.iter().take(if slope { 2 } else { 3 }).all(|p| p.y.abs() < eps) {
                let ring = |p: DVec3| Curve::Circle { f: Frame { o: g.o + g.z * p.z, ..*g }, r: p.x };
                let axis = |h: f64| Frame { o: g.o + g.z * h, ..*g };
                let s = if !slope {
                    if z[2].x.abs() < eps { Surf::Sphere { f: axis(z[2].z), r: s0.r } } else { Surf::Torus { f: axis(z[2].z), r: z[2].x, t: s0.r } }
                } else if (z[0].z - z[1].z).abs() < eps {
                    Surf::Plane { f: axis(z[0].z) }
                } else if (z[0].x - z[1].x).abs() < eps {
                    Surf::Cylinder { f: axis(0.0), r: z[0].x }
                } else {
                    // Given from the rim on the round face, its axis to where it
                    // is narrower (see `moved_surface` for why that counts).
                    let i = if (z[1].x - big).abs() < (z[0].x - big).abs() { 1 } else { 0 };
                    let k = (z[1].x - z[0].x) / (z[1].z - z[0].z);
                    Surf::Cone { f: Frame::with_x(g.o + g.z * z[i].z, -g.z * k.signum(), g.x), r: z[i].x, k: -k.abs() }
                };
                if z[0].x < -eps || z[1].x < -eps || z[0].x.max(z[1].x) < eps || (!slope && z[2].x < -eps) {
                    return None;
                }
                kind = Some(([e.c.clone(), ring(z[0]), ring(z[1])], s, (t0, t1)));
            }
        }
        _ => {}
    }
    let (curves, round_s, (c0, c1)) = match kind {
        Some(k) => k,
        None => fitted(a, t0, t1, round)?,
    };
    // A ring of no radius is a point.
    let dot = [0, 1, 2].map(|i| matches!(curves[i], Curve::Circle { r, .. } if r < eps));
    let caps = if round {
        None
    } else {
        let v0: [V; 3] = [0, 1, 2].map(|i| vert(curves[i].p(c0)));
        let v1: [V; 3] = [0, 1, 2].map(|i| if dot[i] { v0[i].clone() } else { vert(curves[i].p(c1)) });
        Some((v0, v1))
    };
    let long: Vec<E> = (0..3)
        .map(|i| match &caps {
            Some((x, y)) => edge(curves[i].clone(), c0, c1, x[i].clone(), y[i].clone()),
            None => {
                let v = vert(curves[i].p(c0));
                edge(curves[i].clone(), c0, c1, v.clone(), v)
            }
        })
        .collect();
    let mid = |s: &Surf, i: usize| s.foot((sm.e + sm.p[i]) * 0.5);
    let solid = |l: Loop| -> Loop { l.into_iter().filter(|c| !(0..3).any(|i| dot[i] && Arc::ptr_eq(&c.e, &long[i]))).collect() };
    let rings = |l: Vec<Loop>| -> Vec<Loop> { l.into_iter().map(solid).filter(|l| !l.is_empty()).collect() };
    let mut faces = vec![];
    if let Some((v0, v1)) = &caps {
        let (x, fx) = cap(&s0, f, v0)?;
        let (y, fy) = cap(&s1, f, v1)?;
        for i in 0..2 {
            let l = vec![co(&long[0], &v0[0]), co(&y[i], &v1[0]), co(&long[i + 1], &v1[i + 1]), co(&x[i], &v0[i + 1])];
            faces.push(around(&f[i], rings(vec![l]), mid(&f[i], i)));
        }
        let l = vec![co(&long[1], &v0[1]), co(&y[2], &v1[1]), co(&long[2], &v1[2]), co(&x[2], &v0[2])];
        faces.push(around(&round_s, rings(vec![l]), sm.top()));
        faces.extend([fx, fy]);
    } else {
        for i in 0..2 {
            faces.push(around(&f[i], rings(vec![vec![Co::new(&long[0], true)], vec![Co::new(&long[i + 1], false)]]), mid(&f[i], i)));
        }
        faces.push(around(&round_s, rings(vec![vec![Co::new(&long[1], true)], vec![Co::new(&long[2], false)]]), sm.top()));
    }
    whole(faces)
}

/// Faces that close, each turned to look outward.
pub(crate) fn whole(faces: Vec<F>) -> Option<Body> {
    // Loops were made without regard to their way: follow the first face.
    let n = faces.len();
    let mut turned: Vec<Option<bool>> = vec![None; n];
    let b = Body::new(faces);
    let uses = b.uses();
    for s in 0..n {
        if turned[s].is_some() {
            continue;
        }
        turned[s] = Some(false);
        let mut todo = vec![s];
        while let Some(i) = todo.pop() {
            for c in b.faces[i].cos() {
                for u in &uses[&Arc::as_ptr(&c.e)] {
                    if u.0 != i && turned[u.0].is_none() {
                        // Neighbours go opposite ways along what they share.
                        turned[u.0] = Some((b.co(*u).fwd == c.fwd) != turned[i].unwrap());
                        todo.push(u.0);
                    }
                }
            }
        }
    }
    let faces = b.faces.iter().zip(&turned).map(|(f, t)| if *t == Some(true) { f.turned() } else { f.clone() }).collect();
    let b = Body::new(faces);
    if !b.closed() {
        return None;
    }
    Some(if b.volume() < 0.0 { b.turned() } else { b })
}

/// Splines along the edge, through sections close enough together.
fn fitted(a: &Along, t0: f64, t1: f64, round: bool) -> Option<([Curve; 3], Surf, (f64, f64))> {
    let mut ts = a.s.e.c.pieces(t0.max(a.s.e.a), t1.min(a.s.e.b));
    if t0 < a.s.e.a {
        ts.splice(0..0, [t0, 0.5 * (t0 + a.s.e.a)]);
    }
    if t1 > a.s.e.b {
        ts.extend([0.5 * (t1 + a.s.e.b), t1]);
    }
    // (What is cut off at both ends may leave nothing.)
    if !(t1 > t0) || ts.windows(2).any(|w| !(w[1] > w[0])) {
        return None;
    }
    while ts.len() < 9 {
        ts = ts.windows(2).flat_map(|w| [w[0], 0.5 * (w[0] + w[1])]).chain([t1]).collect();
    }
    let on = |ts: &[f64]| ts.iter().map(|t| a.section(*t)).collect::<Option<Vec<Section>>>();
    let mut s = on(&ts)?;
    let slope = matches!(a.cut, Cut::Slope(..));
    loop {
        let end = if round { End::Periodic } else { End::NotAKnot };
        if round {
            *s.last_mut()? = s[0];
        }
        // Arcs of the same kind, each in its plane.
        let rows: Vec<Spline> = s
            .iter()
            .map(|s| {
                if slope {
                    return Spline { deg: 1, knots: vec![0.0, 0.0, 1.0, 1.0], cps: s.p.to_vec(), w: vec![] };
                }
                let m = s.top();
                let (x, y) = (s.p[0] - s.c, m - s.c);
                let h = x.angle_between(y) * 0.5;
                // Two arcs, either side of the middle.
                let k = h.cos();
                let mid = |p: DVec3, q: DVec3| s.c + ((p + q) * 0.5 - s.c).normalize() * (s.r / k);
                Spline { deg: 2, knots: vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0], cps: vec![s.p[0], mid(s.p[0], m), m, mid(m, s.p[1]), s.p[1]], w: vec![1.0, k, 1.0, k, 1.0] }
            })
            .collect();
        let sheet = Sheet::skinned(&rows, &ts, false, round)?;
        let es: Vec<DVec3> = s.iter().map(|s| s.e).collect();
        let edge = Spline::hermite(&ts, &es, &slopes(&ts, &es, end)?);
        // Where it strays between the sections, more of them.
        let mut more = vec![];
        for w in ts.windows(2) {
            let t = 0.5 * (w[0] + w[1]);
            let x = a.section(t)?;
            let off = sheet.eval(0.0, t)[0].distance(x.p[0]).max(sheet.eval(1.0, t)[0].distance(x.p[1])).max(edge.eval(t)[0].distance(x.e));
            // Along it they may slide; what counts is how far off the faces.
            let d = |p: DVec3, i: usize| a.s.s[i].sd(p).abs();
            let off = off.min(d(sheet.eval(0.0, t)[0], 0).max(d(sheet.eval(1.0, t)[0], 1)).max(d(edge.eval(t)[0], 0)).max(d(edge.eval(t)[0], 1)) + if off < 1e-3 { 0.0 } else { off });
            if off > 5e-7 {
                more.push((t, x));
            }
        }
        // (Closer and closer about one place: it jumps there.)
        if more.iter().any(|(t, _)| { let i = ts.partition_point(|y| y < t); ts[i] - ts[i - 1] < 1e-5 * (t1 - t0) }) {
            return None;
        }
        if more.is_empty() || ts.len() > 600 {
            let c = [Curve::Spline(edge), Curve::Spline(sheet.iso(true, 0.0)), Curve::Spline(sheet.iso(true, 1.0))];
            return Some((c, Surf::Sheet(sheet.into()), (t0, t1)));
        }
        for (t, x) in more {
            let i = ts.partition_point(|y| *y < t);
            ts.insert(i, t);
            s.insert(i, x);
        }
    }
}

/// All that lies in front of a plane, near a box.
pub(crate) fn half(o: DVec3, n: DVec3, b: &Bbox) -> Body {
    let s = b.size() * 1.5;
    let g = Frame::new(o + (b.mid() - o) - n * (b.mid() - o).dot(n), n);
    let t = Tr { m: glam::DMat3::from_cols(g.x, g.y, g.z), s: 1.0, t: g.o };
    make::block(DVec3::new(-s, -s, 0.0), DVec3::new(s, s, s)).map(&t, false)
}

/// All that lies behind a face's surface, near a box.
fn behind(f: &F, near: &Bbox) -> Option<Body> {
    let b = near.grow(near.size() * 0.5 + 1.0);
    let ball = match &f.s {
        Surf::Plane { .. } => {
            let n = f.normal(b.mid());
            let o = f.s.foot(b.mid());
            let s = b.size() * 1.5;
            let g = Frame::new(o, n);
            let t = Tr { m: glam::DMat3::from_cols(g.x, g.y, g.z), s: 1.0, t: o };
            return Some(make::block(DVec3::new(-s, -s, -s), DVec3::new(s, s, 0.0)).map(&t, false));
        }
        Surf::Cylinder { f: g, r } => {
            let h = (b.mid() - g.o).dot(g.z);
            let s = b.size();
            make::cone(Frame { o: g.o + g.z * (h - s), ..*g }, *r, *r, 2.0 * s)
        }
        Surf::Cone { f: g, r, k } => {
            let h = (b.mid() - g.o).dot(g.z);
            let s = b.size();
            let tip = -r / k;
            let (lo, hi) = if *k > 0.0 { ((h - s).max(tip), h + s) } else { (h - s, (h + s).min(tip)) };
            make::cone(Frame { o: g.o + g.z * lo, ..*g }, (r + k * lo).max(0.0), (r + k * hi).max(0.0), hi - lo)
        }
        Surf::Sphere { f: g, r } => make::sphere(g.o, *r),
        Surf::Torus { f: g, r, t } => make::torus(*g, *r, *t),
        Surf::Sheet(_) => return None,
    };
    if f.flip { combine(&make::block(b.lo, b.hi), &ball, Op::Cut).ok().map(|m| m.body) } else { Some(ball) }
}

/// What a blend leaves of the body behind the face `f` on the far side of its
/// edge, about the corner `o` at the edge's end `k` (or of what is free, where
/// it fills in).
fn left_by(a: &Along, k: usize, f: &F, o: DVec3, room: f64) -> Option<Body> {
    let e = &a.s.e;
    let (end, out) = if k == 0 { (e.a, -1.0) } else { (e.b, 1.0) };
    let step = room / e.c.eval(end)[1].length();
    if step * 1.8 > e.b - e.a {
        return None;
    }
    let near = Bbox::of([o]).grow(room);
    let (p, q) = (end - out * step * 1.8, end + out * step);
    let t = tool(a, p.min(q), p.max(q), false)?;
    let w = behind(f, &near)?;
    let w = combine(&make::block(near.lo, near.hi), &w, if a.s.convex { Op::Common } else { Op::Cut }).ok()?.body;
    let w = combine(&w, &t, Op::Cut).ok()?.body;
    (!w.faces.is_empty()).then_some(w)
}

/// So little (mm) goes unseen where it keeps the rest from being done.
const FLAT: f64 = 8e-3;

/// Do all of this to a body.
pub fn blend(b: &Body, cuts: &[(E, Cut)]) -> Res<crate::boolean::Made> {
    let all = chain(b, &b.uses(), cuts);
    if let Some(m) = in_turn(b, &all) {
        return in_one(b, attached(b, m), &all);
    }
    let mut left = 0;
    let m = blend_but(b, &all, &[], 1e-5, &mut left);
    // Edges that are all but flat are in the way of the others sooner than
    // anyone would see whether they are round.
    match m {
        Err(_) if !crate::many::stopped() && left > 0 => blend_but(b, &all, &[], FLAT, &mut 0).or(m),
        _ => m,
    }
    .and_then(|m| in_one(b, attached(b, m), &all))
    .or_else(|why| match if crate::many::stopped() { None } else { without_strips(b, &all) } {
        Some((c, all, was)) => {
            let mut m = blend(&c, &all).map_err(|_| why)?;
            m.from = m.from.iter().flat_map(|x| was.iter().filter(|w| w[0] == x[1]).map(|w| [x[0], w[1]])).collect();
            Ok(m)
        }
        None => Err(why),
    })
}

/// The body with every strip so narrow that it lies on the face it goes on
/// into (a flat piece of a thousandth beside a round wall, say) made part of
/// that face, as a round or chamfer beside it has no room on the strip alone;
/// with the same edges to work on, and which faces came from which. `None` if
/// there is no such strip.
#[allow(clippy::type_complexity)]
fn without_strips(b: &Body, all: &[(E, Cut)]) -> Option<(Body, Vec<(E, Cut)>, Vec<[u64; 2]>)> {
    const ON: f64 = 1e-6;
    let uses = b.uses();
    let mut into: HashMap<u64, u64> = HashMap::default();
    let mut faces = b.faces.clone();
    for (i, f) in b.faces.iter().enumerate().filter(|x| !matches!(x.1.s, Surf::Sheet(_))) {
        let rim: Vec<DVec3> = f.cos().flat_map(|c| [0.0, 0.25, 0.5, 0.75].map(|k| c.e.c.p(c.e.a + (c.e.b - c.e.a) * k))).collect();
        let next = f.cos().filter_map(|c| uses.get(&Arc::as_ptr(&c.e))).flatten().map(|u| &b.faces[u.0]);
        let on = next.filter(|g| !Arc::ptr_eq(f, g) && !into.contains_key(&g.id) && !matches!(g.s, Surf::Sheet(_)) && !crate::clean::one(f, g)).find(|g| {
            rim.iter().all(|p| g.s.foot(*p).distance(*p) < ON && g.normal(*p).dot(f.normal(*p)) > 1.0 - 1e-6) && g.props().area() > 100.0 * f.props().area()
        });
        if let Some(g) = on {
            into.insert(f.id, g.id);
            faces[i] = face_id(f.id, g.s.clone(), g.flip, f.loops.clone());
        }
    }
    if into.is_empty() {
        return None;
    }
    let (c, was) = crate::clean::clean_if(&Body::new(faces), &|f, g| into.get(&f.id) == Some(&g.id) || into.get(&g.id) == Some(&f.id) || into.get(&f.id).is_some_and(|x| into.get(&g.id) == Some(x)));
    let edges = c.edges();
    let same = |e: &E| edges.iter().find(|g| e.near(g.mid()).1 < 1e-5 && g.near(e.mid()).1 < 1e-5 && (g.length() - e.length()).abs() < 1e-5).cloned();
    // An edge that went the other way has its sides the other way round.
    let turned = |e: &E, g: &E| e.c.tangent((e.a + e.b) / 2.0).dot(g.c.tangent(g.near(e.mid()).0)) < 0.0;
    let all = all.iter().map(|(e, k)| {
        let g = same(e)?;
        let k = match *k {
            Cut::Round(a, b) if turned(e, &g) => Cut::Round(b, a),
            Cut::Slope(a, b) if turned(e, &g) => Cut::Slope(b, a),
            k => k,
        };
        Some((g, k))
    }).collect::<Option<Vec<_>>>()?;
    Some((c, all, was))
}

/// Only what has not come apart: one deeper than the wall behind it is thick
/// would cut the wall right through.
fn in_one(b: &Body, m: crate::boolean::Made, all: &[(E, Cut)]) -> Res<crate::boolean::Made> {
    if !b.closed() || m.body.shells().len() <= b.shells().len() || m.body.solids().len() <= b.solids().len() {
        return Ok(m);
    }
    Err(match all.iter().map(|x| x.1).max_by(|x, y| size(x).total_cmp(&size(y))) {
        Some(c @ Cut::Round(..)) => format!("a radius of {} does not fit the faces", size(&c)),
        Some(c) => format!("a chamfer of {} does not fit the faces", size(&c)),
        None => "it comes apart".into(),
    })
}

/// What is filled in where an edge is cut in is there to fill the corner of
/// the body: a piece of the result with none of the body in it is filling
/// whose corner was taken off by a round beside it (where the two meet at
/// an end), and goes, however large. Every piece with any of the body in it
/// stays. Where that cannot be told, all stays.
fn attached(b: &Body, mut m: crate::boolean::Made) -> crate::boolean::Made {
    let parts = m.body.solids();
    if parts.len() < 2 || parts.iter().map(|p| p.faces.len()).sum::<usize>() != m.body.faces.len() {
        return m;
    }
    let none_of = |p: &Body| combine(p, b, Op::Common).is_ok_and(|x| x.body.faces.is_empty());
    let keep: Vec<bool> = crate::many::spread(&parts, |p| !none_of(p));
    if keep.iter().all(|k| *k) || !keep.iter().any(|k| *k) {
        return m;
    }
    m.body = Body::new(parts.into_iter().zip(keep).filter(|x| x.1).flat_map(|x| x.0.faces).collect());
    let left: HashSet<u64> = m.body.faces.iter().map(|f| f.id).collect();
    m.from.retain(|x| left.contains(&x[0]));
    m
}

/// Where an edge that stands out meets one where the body is cut in, at the
/// end of a face: what is filled in there goes first, and the other then runs
/// on over its end, as a ball would roll. `None` if there is no such place, or
/// it does not work out.
fn in_turn(b: &Body, all: &[(E, Cut)]) -> Option<crate::boolean::Made> {
    let uses = b.uses();
    let seams: Vec<(Seam, Cut)> = all.iter().filter_map(|(e, c)| Some((seam(b, &uses, e)?, *c))).collect();
    // Which of them, at which end, and which of its faces goes on there.
    let mut on: Vec<(usize, usize, usize)> = vec![];
    for (i, (s, _)) in seams.iter().enumerate().filter(|x| x.1.0.convex && !x.1.0.e.closed()) {
        for k in 0..2 {
            for (o, _) in seams.iter().filter(|x| !x.0.convex && !x.0.e.closed() && x.0.e.v.iter().any(|v| Arc::ptr_eq(v, &s.e.v[k]))) {
                let both: Vec<usize> = (0..2).filter(|q| o.f.iter().any(|f| Arc::ptr_eq(f, &s.f[*q]))).collect();
                if let [q] = both[..] {
                    if on.iter().any(|x| (x.0, x.1) == (i, k)) {
                        return None;
                    }
                    on.push((i, k, 1 - q));
                }
            }
        }
    }
    if on.is_empty() {
        return None;
    }
    let filled: Vec<(E, Cut)> = seams.iter().filter(|x| !x.0.convex).map(|x| (x.0.e.clone(), x.1)).collect();
    let one = blend_but(b, &filled, &[], 1e-5, &mut 0).ok()?;
    // (The ends of what is filled in are one with the faces they lie in.)
    let was: HashMap<u64, u64> = one.from.iter().map(|p| (p[0], p[1])).collect();
    let (body, new) = crate::clean::clean_if(&one.body, &|f, g| was.contains_key(&f.id) != was.contains_key(&g.id));
    let was: HashMap<u64, u64> = new.iter().filter_map(|p| was.get(&p[1]).map(|o| (p[0], *o))).collect();
    let (uses, edges) = (body.uses(), body.edges());
    let mut rest: Vec<(E, Cut)> = vec![];
    let mut ends: Vec<V> = vec![];
    for (i, (s, cut)) in seams.iter().enumerate().filter(|x| x.1.0.convex) {
        let there = |p: DVec3| s.e.near(p).1 < 1e-6;
        let parts: Vec<Seam> = edges.iter().filter(|g| there(g.mid()) && g.v.iter().all(|v| there(v.p))).filter_map(|g| seam(&body, &uses, g)).filter(|g| g.convex).collect();
        let whole = matches!(&parts[..], [p] if (p.e.length() - s.e.length()).abs() < 1e-6);
        if parts.is_empty() || !whole && matches!(cut, Cut::Round(a, b) if (a - b).abs() > 1e-9) {
            return None;
        }
        // (An edge may go the other way than it did.)
        let by = |g: &Seam, first: bool| match *cut {
            Cut::Slope(a, b) if !first => Cut::Slope(b, a),
            Cut::Round(a, b) if whole && g.e.v[0].p.distance(s.e.v[0].p) > g.e.v[1].p.distance(s.e.v[0].p) => Cut::Round(b, a),
            c => c,
        };
        rest.extend(parts.iter().map(|g| (g.e.clone(), by(g, was.get(&g.f[0].id) == Some(&s.f[0].id)))));
        for (_, k, side) in on.iter().filter(|x| x.0 == i) {
            let v = s.e.v[*k].p;
            let mut at = parts.iter().flat_map(|g| &g.e.v).min_by(|a, b| a.p.distance(v).total_cmp(&b.p.distance(v)))?.clone();
            let mut more = 0;
            while more < 8 {
                let next = edges.iter().filter(|g| !g.closed() && g.v.iter().any(|v| Arc::ptr_eq(v, &at)) && !rest.iter().any(|r| Arc::ptr_eq(&r.0, g)));
                let Some((g, q)) = next.filter_map(|g| seam(&body, &uses, g)).filter(|g| g.convex).find_map(|g| {
                    let [x, y] = [0, 1].map(|q| was.get(&g.f[q].id).copied());
                    let it = Some(s.f[*side].id);
                    if x == it && y.is_none() { Some((g, 0)) } else if y == it && x.is_none() { Some((g, 1)) } else { None }
                }) else { break };
                rest.push((g.e.clone(), by(&g, q == *side)));
                at = g.e.v.iter().find(|v| !Arc::ptr_eq(v, &at))?.clone();
                more += 1;
            }
            if more == 0 {
                return None;
            }
            ends.push(at);
        }
    }
    ends.retain(|v| rest.iter().filter(|r| r.0.v.iter().any(|w| Arc::ptr_eq(v, w))).count() == 1);
    // What is filled in there goes on into a wall: the round stops if the edge
    // does go on along that, or runs out on it.
    let at_end = |v: &V| {
        let of = |g: &E| g.c.tangent(if Arc::ptr_eq(&g.v[0], v) { g.a } else { g.b }) * if Arc::ptr_eq(&g.v[0], v) { 1.0 } else { -1.0 };
        let last = rest.iter().find(|r| r.0.v.iter().any(|w| Arc::ptr_eq(v, w))).map(|r| &r.0)?;
        let goes_on = edges.iter().any(|g| !Arc::ptr_eq(g, last) && !g.closed() && g.v.iter().any(|w| Arc::ptr_eq(v, w)) && of(g).dot(of(last)) < -0.999 && seam(&body, &uses, g).is_some_and(|g| g.convex));
        let new = uses[&Arc::as_ptr(last)].iter().map(|u| &body.faces[u.0]).find(|f| !was.contains_key(&f.id))?;
        let wall = || body.faces.iter().find(|f| !Arc::ptr_eq(f, new) && f.cos().any(|c| c.e.v.iter().any(|w| Arc::ptr_eq(v, w))) && f.normal(v.p).dot(new.normal(v.p)) > 0.999).cloned();
        if goes_on { None } else { wall() }
    };
    let ends: Vec<(DVec3, Option<F>)> = ends.iter().map(|v| (v.p, at_end(v))).collect();
    let mut two = blend_but(&body, &rest, &ends, 1e-5, &mut 0).ok()?;
    two.from = two.from.iter().filter_map(|p| was.get(&p[1]).map(|o| [p[0], *o])).collect();
    Some(two)
}

/// The larger of its two sides.
fn size(c: &Cut) -> f64 {
    let (Cut::Round(x, y) | Cut::Slope(x, y)) = *c;
    x.max(y)
}

/// Without the edges so flat that the round would take off no more than
/// `least`, unless they all are. `left`: how many more would go by `FLAT`.
/// `ends`: where they end although their edge goes on smoothly, or the wall
/// they run out on there.
fn blend_but(b: &Body, all: &[(E, Cut)], ends: &[(DVec3, Option<F>)], least: f64, left: &mut usize) -> Res<crate::boolean::Made> {
    let uses = b.uses();
    let mut seams = vec![];
    for (e, c) in all {
        match seam(b, &uses, e) {
            Some(s) => seams.push((s, *c)),
            // One where the faces go on smoothly has nothing to round.
            None => {}
        }
    }
    // Nor has one that is so nearly smooth that the round would take off less
    // than can be seen or made, beside others that do change something.
    let flat = |x: &(Seam, Cut), least: f64| {
        let p = x.0.e.mid();
        let turn = x.0.f[0].normal(p).angle_between(x.0.f[1].normal(p));
        match x.1 {
            Cut::Round(a, b) => a.max(b) * turn * turn / 8.0 < least,
            Cut::Slope(a, b) => a.max(b) * turn / 2.0 < least,
        }
    };
    if !seams.iter().all(|x| flat(x, least)) {
        seams.retain(|x| !flat(x, least));
    }
    if seams.iter().any(|x| !flat(x, FLAT)) {
        *left = seams.iter().filter(|x| flat(x, FLAT)).count();
    }
    if seams.is_empty() {
        return Err("the faces go on smoothly there: there is no edge to work on".into());
    }
    let mut faces_at: HashMap<*const Vert, Vec<F>> = HashMap::default();
    for f in &b.faces {
        for c in f.cos() {
            for v in &c.e.v {
                let l = faces_at.entry(Arc::as_ptr(v)).or_default();
                if !l.iter().any(|g| Arc::ptr_eq(g, f)) {
                    l.push(f.clone());
                }
            }
        }
    }
    let mut tools: Vec<(bool, Body)> = vec![];
    for (s, cut) in &mut seams {
        let big = match *cut {
            Cut::Round(a, b) | Cut::Slope(a, b) => a.max(b),
        };
        for (i, f) in s.f.iter().enumerate() {
            s.s[i] = f.s.longer(12.0 * big);
        }
    }
    for (i, (s, cut)) in seams.iter().enumerate() {
        if crate::many::stopped() {
            return Err("stopped".into());
        }
        // (A straight one of a file may lie off the faces it is between: then it
        // is drawn anew, where they do meet.)
        let on = || [0.0, 0.3, 0.6, 1.0].iter().all(|k| { let p = s.e.c.p(s.e.a + (s.e.b - s.e.a) * k); s.s.iter().all(|f| f.sd(p).abs() < 2e-6) });
        let simple = matches!(s.e.c, Curve::Line { .. } | Curve::Circle { .. }) && (s.e.closed() || on());
        let along = Along { s, cut: *cut, simple, square: None };
        let fail = || match cut {
            Cut::Round(a, b) => format!("a radius of {} does not fit the faces", a.max(*b)),
            Cut::Slope(a, b) => format!("a chamfer of {} does not fit the faces", a.max(*b)),
        };
        // What it leaves must be on the faces, or past one that ends at a
        // wall: the blend then ends there as well.
        let mut walls: Vec<F> = vec![];
        for i in 0..2 {
            let at = |k: usize| along.section(s.e.a + (s.e.b - s.e.a) * k as f64 / 10.0);
            let over: Vec<Result<Vec<F>, ()>> = (1..10).map(|k| at(k).ok_or(()).and_then(|x| runs_over(b, &uses, s, i, &x))).collect();
            if [1, 4, 7].iter().all(|k| over[*k].is_err()) {
                return Err(fail());
            }
            for w in over.into_iter().flatten().flatten() {
                // (One at an end of the edge is seen to with that end.)
                let ends = || s.e.v.iter().filter_map(|v| faces_at.get(&Arc::as_ptr(v))).flatten();
                if !walls.iter().chain(ends()).any(|g| Arc::ptr_eq(g, &w)) {
                    walls.push(w);
                }
            }
        }
        if s.e.closed() {
            let smooth = s.e.c.tangent(s.e.a).dot(s.e.c.tangent(s.e.b)) > 0.999;
            let t = tool(&along, s.e.a, s.e.b, smooth).ok_or_else(fail)?;
            tools.push((s.convex, up_to_walls(t, s, &walls).ok_or_else(fail)?));
            continue;
        }
        let mut t = [s.e.a, s.e.b];
        let mut trims: Vec<(F, DVec3, f64)> = vec![];
        let mut over: Vec<(DVec3, DVec3, DVec3)> = vec![];
        let mut halves: Vec<(DVec3, DVec3, f64, Option<(Along, usize, F)>)> = vec![];
        for k in 0..2 {
            let v = &s.e.v[k];
            let out = s.e.c.tangent(t[k]) * if k == 0 { -1.0 } else { 1.0 };
            // Others of them from here on. A smooth one: up to it. One at an
            // angle: both up to the plane halfway.
            let others: Vec<(DVec3, &Seam, bool, Cut)> = seams
                .iter()
                .enumerate()
                .filter(|(j, (o, _))| *j != i && o.convex == s.convex && !o.e.closed())
                .flat_map(|(_, (o, c))| (0..2).filter(|q| Arc::ptr_eq(&o.e.v[*q], v)).map(move |q| (o.e.c.tangent(if q == 0 { o.e.a } else { o.e.b }) * if q == 0 { 1.0 } else { -1.0 }, o, q != k, *c)))
                .collect();
            if let Some(x) = others.iter().find(|x| x.0.cross(out).length() < 1e-5 && x.0.dot(out) > 0.0) {
                if let Some(to) = handed(b, &uses, &along, x.1, x.2, v, t[k], out) {
                    t[k] = to;
                }
                continue;
            }
            if matches!(cut, Cut::Round(..))
                && let Some((_, wall)) = ends.iter().find(|x| x.0.distance(v.p) < 1e-7)
            {
                if let Some(f) = wall {
                    let Cut::Round(a, b) = *cut else { unreachable!() };
                    trims.push((f.clone(), v.p, a.max(b) * 2.0));
                }
                continue;
            }
            if let Some(to) = dies(&along, k) {
                t[k] = to;
                continue;
            }
            let mut mitre = None;
            if let [(d, o, same, c2)] = others[..] {
                let apart: Vec<&F> = o.f.iter().filter(|f| !s.f.iter().any(|g| Arc::ptr_eq(f, g))).collect();
                if let [f] = apart[..] {
                    let inward = (f.normal(v.p).dot(out) < 0.0) == s.convex;
                    let c = d.dot(out);
                    if (inward && c > -0.5) || c > 0.97 {
                        // Two straight ones alike do meet in that plane; others
                        // only nearly so: each goes up to what the other leaves.
                        let plain = [&s.e.c, &o.e.c].iter().all(|c| matches!(c, Curve::Line { .. }));
                        let simple = matches!(o.e.c, Curve::Line { .. } | Curve::Circle { .. });
                        let to = (inward && c < 0.97 && !plain).then(|| (Along { s: o, cut: c2, simple, square: None }, if same { 1 - k } else { k }, f.clone()));
                        mitre = Some(((d + out).normalize(), ((1.0 - c) / (1.0 + c)).sqrt(), to));
                    }
                }
            }
            let sec = along.section(t[k]).ok_or_else(fail)?;
            let l = sec.p[0].distance(sec.e).max(sec.p[1].distance(sec.e));
            let mut more = l * 0.05;
            let alone = mitre.is_none();
            let (mut bare, mut into) = (true, false);
            if let Some((n, x, to)) = mitre {
                more = l * (x * 1.5 + if to.is_some() { 0.2 } else { 0.05 });
                halves.push((v.p, n, (more + l) * 1.2, to));
            }
            // In a hollow of flat faces the next one, going on at a shallow
            // angle, would cut most of a short one's band away: it ends square
            // instead, with its edge. (So does what is filled in round a boss of
            // such faces.)
            if alone && matches!(s.e.c, Curve::Line { .. }) {
                let here = faces_at.get(&Arc::as_ptr(v)).into_iter().flatten();
                let into: Vec<(&F, f64)> = here.map(|f| (f, f.normal(v.p).dot(out) * if s.convex { 1.0 } else { -1.0 })).filter(|x| x.1 < -1e-3).collect();
                if let [(f, c)] = into[..]
                    && matches!(f.s, Surf::Plane { .. })
                    && c > -0.5
                    && l * (1.0 - c * c).sqrt() / -c > 0.5 * s.e.length()
                {
                    halves.push((v.p, out, l * 1.5, None));
                    t[k] += more / s.e.c.eval(t[k])[1].length() * if k == 0 { -1.0 } else { 1.0 };
                    continue;
                }
            }
            for f in faces_at.get(&Arc::as_ptr(v)).into_iter().flatten().filter(|_| alone) {
                // (Nor by the other half of one of its own faces: a cone or a
                // hole that came in two.)
                // (Or by the next facet of something round, all but level with it.)
                let n = f.normal(v.p);
                if s.f.iter().any(|g| crate::clean::one(f, g) || g.normal(v.p).distance(n) < 2e-3) {
                    continue;
                }
                let c = n.dot(out);
                // (Nor by one in the same plane as one of its own that looks the
                // other way: they only touch there.)
                if s.convex && c.abs() < 1e-3 && s.f.iter().any(|g| matches!((&f.s, &g.s), (Surf::Plane { .. }, Surf::Plane { .. })) && g.normal(v.p).dot(n) < -1.0 + 1e-9) {
                    continue;
                }
                // (One along it never stops what is put on.)
                // (Nor does a free form that it all but runs along, for nothing is
                // cut off at one of those: only far past its end would it come
                // out of it, and by then out of the faces it is between.)
                if matches!(f.s, Surf::Sheet(_)) && c.abs() < 0.05 {
                    continue;
                }
                bare &= c.abs() < 1e-3;
                into |= c < -1e-3;
                if !s.convex && c.abs() < 1e-3 {
                    continue;
                }
                // (A round one falls away from its plane by no more than that.)
                let bend = match &f.s {
                    Surf::Plane { .. } => 0.1,
                    Surf::Cylinder { r, .. } | Surf::Sphere { r, .. } if *r > l => (0.1 + 1.5 * (r - (r * r - l * l).sqrt()) / l).min(1.0),
                    _ => 1.0,
                };
                more = more.max((l * (1.0 - c * c).max(0.0).sqrt() / c.abs().max(0.05) + l * bend).min(12.0 * l));
                // It must stop there: at material if it is taken off, where
                // there is none if it is put on.
                if (c < -1e-6) == s.convex && c.abs() > 1e-6 {
                    trims.push((f.clone(), v.p, l));
                }
            }
            // Nothing stands there that it could run into, or that falls away:
            // it ends with its edge.
            if alone && bare {
                more = 0.0;
            }
            for t in trims.iter_mut().filter(|t| t.1 == v.p) {
                t.2 = (more + l) * 1.2;
            }
            let speed = s.e.c.eval(t[k])[1].length();
            let by = more / speed * if k == 0 { -1.0 } else { 1.0 };
            // Past a wall that it runs into there may be a hole, and past the
            // end of the material more of it: no farther than where all of it
            // is through, then.
            let mut far = 1.0;
            if alone && more > l * 0.3 {
                let want = if s.convex { Side::Out } else { Side::In };
                let gone = |i: usize| along.section(t[k] + by * i as f64 / 8.0).map(|x| {
                    let m = (x.p[0] + x.p[1] + x.e) / 3.0;
                    [x.p[0], x.p[1], x.e].iter().all(|p| b.at(*p + (m - *p) * 0.05) == want)
                });
                if let Some(i) = (1..8).find(|i| gone(*i) == Some(true))
                    && (i + 1..=8).any(|j| gone(j) == Some(false))
                {
                    far = i as f64 / 8.0;
                }
                // Or its edge itself runs into another wall there (the next
                // tooth of a wheel), while the rest still leaves the last one
                // at a shallow angle: that wall ends it as well.
                let edge = |x: f64| along.section(t[k] + by * x).map(|x| b.at(x.e + ((x.p[0] + x.p[1]) * 0.5 - x.e) * 0.05));
                const N: usize = 24;
                let mut past = false;
                let into = (1..=N).map(|i| i as f64 / N as f64).take_while(|x| *x <= far).find(|x| match edge(*x) {
                    Some(w) if w == want => { past = true; false }
                    Some(Side::On) | None => false,
                    Some(_) => past,
                });
                if let Some(mut hi) = into {
                    let mut lo = hi - 1.0 / N as f64;
                    for _ in 0..30 {
                        let x = (lo + hi) * 0.5;
                        if edge(x) == Some(want) { lo = x } else { hi = x }
                    }
                    if let Some(x) = along.section(t[k] + by * hi) {
                        let q = x.e + ((x.p[0] + x.p[1]) * 0.5 - x.e) * 0.05;
                        let wall = b.faces.iter().filter(|f| f.bbox().dist(q) < 1e-3).map(|f| (f.nearest(q).distance(q), f)).min_by(|a, b| a.0.total_cmp(&b.0));
                        if let Some((d, f)) = wall && d < 1e-3 && (f.normal(q).dot(out) < -1e-3) == s.convex && f.normal(q).dot(out).abs() > 1e-3 {
                            trims.push((f.clone(), v.p, (more + l) * 1.2));
                        }
                    }
                }
            }
            t[k] += by * far;
            // (Not into a wall: there it is to go on.)
            if alone && !s.convex && !into && more > 0.0 {
                over.extend(along.section(t[k] - by * far * 0.02).map(|x| (v.p, out, (x.e + x.top()) * 0.5)));
            }
        }
        if let Curve::Circle { .. } = s.e.c {
            // Not into itself; but past its ends, however little is left open.
            let long = s.e.b - s.e.a;
            let over = (t[1] - t[0]) - (TAU * 0.98).max(long + (TAU - long) * 0.6);
            if over > 0.0 {
                t = [t[0] + over * 0.5, t[1] - over * 0.5];
            }
        }
        // In pieces where its rims have a bend.
        let mut at: Vec<f64> = vec![t[0]];
        at.extend(along.bends(t[0], t[1]));
        at.push(t[1]);
        for w in at.windows(2) {
            let mut x = tool(&along, w[0], w[1], false).ok_or_else(fail)?;
            let mid = if at.len() > 2 { s.e.c.p((w[0] + w[1]) * 0.5) } else { s.e.mid() };
            for (f, end, room) in &trims {
                let (end, room) = (*end, *room);
                // An edge that comes through that surface again further on is cut
                // off only here.
                let gone = |p: DVec3| if f.flip { f.s.sd(p) > 1e-6 } else { f.s.sd(p) < -1e-6 } == s.convex;
                let again = (1..16).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 16.0)).any(|p| p.distance(end) > room && gone(p) && f.s.foot(p).distance(p) > 1e-6);
                // One that comes through it already before that, as it does where
                // it runs all but along a round wall: only what lies past its
                // end can be cut off by that one.
                let soon = (1..64).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 64.0)).any(|p| p.distance(end) <= room && gone(p) && f.s.foot(p).distance(p) > 1e-3 * room);
                let again = again || soon;
                let near = if again { Bbox::of([end]).grow(room) } else { x.bbox() };
                if let Some(w) = behind(f, &near) {
                    let m = if again {
                        let mut here = make::block(near.lo, near.hi);
                        if soon {
                            let out = if end.distance(s.e.v[0].p) < end.distance(s.e.v[1].p) { -s.e.c.tangent(s.e.a) } else { s.e.c.tangent(s.e.b) };
                            here = combine(&here, &half(end, out, &near.grow(1.0)), Op::Common)?.body;
                        }
                        let w = combine(&here, &w, if s.convex { Op::Common } else { Op::Cut })?.body;
                        combine(&x, &w, Op::Cut)?.body
                    } else {
                        combine(&x, &w, if s.convex { Op::Cut } else { Op::Common })?.body
                    };
                    // The part by the edge itself.
                    x = m.solids().into_iter().min_by(|a, b| a.nearest(mid).0.distance(mid).total_cmp(&b.nearest(mid).0.distance(mid))).ok_or_else(fail)?;
                }
            }
            // Those walls stand at its ends: between them the whole edge has its
            // blend still, or it would stop short without a word.
            if !trims.is_empty() {
                let reach = |t: f64| along.section(t).map(|x| x.p[0].distance(x.e).max(x.p[1].distance(x.e)) * 2.0);
                let bare = |t: f64| {
                    let p = s.e.c.p(t);
                    reach(t).is_some_and(|l| s.e.v.iter().all(|v| v.p.distance(p) > l)) && x.nearest(p).0.distance(p) > 1e-2
                };
                let (lo, hi) = (w[0].min(w[1]).max(s.e.a), w[0].max(w[1]).min(s.e.b));
                if (1..16).any(|i| bare(lo + (hi - lo) * i as f64 / 16.0)) {
                    return Err(fail());
                }
            }
            // What the wall at its end did not stop, a hole it goes round or a
            // corner that falls away, ends with the edge.
            for (o, n, p) in &over {
                if x.at(*p) == Side::In {
                    x = combine(&x, &half(*o, *n, &x.bbox().grow(1.0)), Op::Cut)?.body;
                    if x.faces.is_empty() {
                        return Err(fail());
                    }
                }
            }
            for (o, n, room, to) in &halves {
                let (o, n, room) = (*o, *n, *room);
                if let Some(w) = to.as_ref().and_then(|(a, k, f)| left_by(a, *k, f, o, room)) {
                    x = combine(&x, &w, Op::Cut)?.body;
                    if x.faces.is_empty() {
                        return Err(fail());
                    }
                    continue;
                }
                // An edge that comes back through the plane between the two is cut
                // off only here.
                let again = (1..32).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 32.0)).any(|p| p.distance(o) > room && (p - o).dot(n) > -room);
                let w = if again {
                    let here = Bbox::of([o]).grow(room);
                    combine(&make::block(here.lo, here.hi), &half(o, n, &here.grow(1.0)), Op::Common)?.body
                } else {
                    half(o, n, &x.bbox().grow(1.0))
                };
                x = combine(&x, &w, Op::Cut)?.body;
                if x.faces.is_empty() {
                    return Err(fail());
                }
            }
            tools.push((s.convex, up_to_walls(x, s, &walls).ok_or_else(fail)?));
        }
    }
    // Corners where three equal rounds meet.
    let mut seen: Vec<*const Vert> = vec![];
    for (s, _) in &seams {
        for v in &s.e.v {
            if s.e.closed() || seen.contains(&Arc::as_ptr(v)) {
                continue;
            }
            seen.push(Arc::as_ptr(v));
            let here: Vec<&(Seam, Cut)> = seams.iter().filter(|o| o.0.e.v.iter().any(|w| Arc::ptr_eq(w, v)) && !o.0.e.closed()).collect();
            let [x, y, z] = here[..] else { continue };
            let r = |s: &(Seam, Cut)| match s.1 {
                Cut::Round(a, b) => Some(if Arc::ptr_eq(&s.0.e.v[0], v) { a } else { b }),
                _ => None,
            };
            let (Some(a), Some(b), Some(c)) = (r(x), r(y), r(z)) else { continue };
            if (a - b).abs() > 1e-9 || (a - c).abs() > 1e-9 || x.0.convex != y.0.convex || x.0.convex != z.0.convex {
                continue;
            }
            if let Some(t) = corner([&x.0, &y.0, &z.0], v, a) {
                tools.push((s.convex, t));
            }
        }
    }
    let mut made = crate::boolean::Made { body: b.clone(), from: b.faces.iter().map(|f| [f.id, f.id]).collect(), loose: 0 };
    let mut origin: HashMap<u64, u64> = b.faces.iter().map(|f| (f.id, f.id)).collect();
    // What is added first: the rest then runs over it.
    tools.sort_by_key(|t| t.0);
    // Those well apart go in one step: it is the number of steps that costs.
    let mut steps: Vec<(bool, Vec<Body>, Vec<Bbox>)> = vec![];
    for (convex, t) in tools {
        let b = t.bbox().grow(1e-3);
        match steps.iter_mut().find(|s| s.0 == convex && !s.2.iter().any(|x| x.touches(&b))) {
            Some(s) => {
                s.1.push(t);
                s.2.push(b);
            }
            None => steps.push((convex, vec![t], vec![b])),
        }
    }
    for (convex, all, _) in steps {
        let op = if convex { Op::Cut } else { Op::Join };
        let one = Body::new(all.iter().flat_map(|t| t.faces.iter().cloned()).collect());
        let done = match combine(&made.body, &one, op) {
            Ok(m) => vec![m],
            Err(e) if all.len() == 1 => return Err(e),
            Err(_) => {
                // One at a time, then.
                let mut v: Vec<crate::boolean::Made> = vec![];
                for t in &all {
                    let m = combine(v.last().map_or(&made.body, |m| &m.body), t, op)?;
                    v.push(m);
                }
                v
            }
        };
        for m in done {
            for [n, o] in &m.from {
                if let Some(x) = origin.get(o).copied() {
                    origin.insert(*n, x);
                }
            }
            made.body = m.body;
        }
    }
    if made.body.faces.is_empty() {
        return Err("nothing would be left".into());
    }
    // None of them may be there still, but for a bit where two of them all but
    // touch: over a face with no room for it one is filled up or cut away by
    // the next, and the other would stay sharp without a word.
    for (s, cut) in &seams {
        let (Cut::Round(x, y) | Cut::Slope(x, y)) = *cut;
        let r = x.max(y);
        let stays = |p: &DVec3| {
            let turn = s.f[0].normal(*p).angle_between(s.f[1].normal(*p));
            r * turn * turn > 0.1 * r.min(1.0) && s.e.v.iter().all(|v| s.e.closed() || v.p.distance(*p) > 2.5 * r) && made.body.at(*p) == Side::On
        };
        if (1..16).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 16.0)).filter(stays).count() > 5 {
            return Err(match cut {
                Cut::Round(..) => format!("a radius of {r} does not fit the faces"),
                Cut::Slope(..) => format!("a chamfer of {r} does not fit the faces"),
            });
        }
    }
    let (tidy, new) = crate::clean::edges(&made.body, true);
    for (o, n) in new {
        if let Some(x) = origin.get(&o).copied() {
            origin.insert(n, x);
        }
    }
    made.body = tidy;
    made.from = made.body.faces.iter().filter_map(|f| origin.get(&f.id).map(|o| [f.id, *o])).collect();
    Ok(made)
}

/// Where an edge flattens out toward an end, as it does between two rounds
/// that run into the same wall: the place along it up to which there is
/// something to take off (`THIN` deep). Past that nobody would see it.
fn dies(a: &Along, k: usize) -> Option<f64> {
    const THIN: f64 = 1e-3;
    let (s, e) = (a.s, &a.s.e);
    let turn = |p: DVec3| s.f[0].normal(p).angle_between(s.f[1].normal(p));
    // (A slope is a straight line between two faces that may bend more than
    // they are apart: then it leaves the body before the edge is flat.)
    let deep = |t: f64| match a.cut {
        Cut::Round(x, y) => x.max(y) * turn(e.c.p(t)).powi(2) / 8.0,
        Cut::Slope(..) => a.section(t).map_or(0.0, |x| {
            let n = (s.f[0].normal(x.e) + s.f[1].normal(x.e)).normalize_or_zero();
            (x.e - (x.p[0] + x.p[1]) * 0.5).dot(n) * if s.convex { 1.0 } else { -1.0 }
        }),
    };
    let (mut x, mut y) = ((e.a + e.b) * 0.5, if k == 0 { e.a } else { e.b });
    let gone = match a.cut {
        Cut::Round(..) => turn(e.v[k].p) <= 1e-3,
        Cut::Slope(..) => turn(e.v[k].p) < 0.1 && deep(y) <= THIN,
    };
    if !gone || deep(x) < THIN * 4.0 {
        return None;
    }
    for _ in 0..40 {
        let m = (x + y) * 0.5;
        if deep(m) > THIN { x = m } else { y = m }
    }
    Some(x)
}

/// Three degrees.
const SLIGHT: f64 = 0.99863;

/// A face narrower than the blend may go wholly if it goes on beyond (another
/// face in the same surface), or if a wall stands there, which the blend then
/// runs up to: those walls.
fn runs_over(b: &Body, uses: &Uses, s: &Seam, i: usize, x: &Section) -> Result<Vec<F>, ()> {
    let f = &s.f[i];
    let on = |p: DVec3| f.trim().has(f, p, 1e-6) != Side::Out;
    if on(x.p[i]) {
        return Ok(vec![]);
    }
    let n = f.normal(x.e);
    // Faces that go on in the same surface are as good as this one.
    let same = |p: DVec3| b.faces.iter().find(|g| !Arc::ptr_eq(g, f) && g.bbox().grow(1e-6).has(p) && g.s.sd(p).abs() < 1e-6 && g.normal(p).dot(f.normal(p)) > 1.0 - 1e-9 && g.trim().has(g, p, 1e-6) != Side::Out);
    let mut last = f.clone();
    for j in 1..=24 {
        let p = f.s.foot(x.e.lerp(x.p[i], j as f64 / 24.0));
        if on(p) {
            last = f.clone();
            continue;
        }
        if let Some(g) = same(p) {
            last = g.clone();
            continue;
        }
        // (On one of those it went on to, below.)
        if !Arc::ptr_eq(&last, f) && last.trim().has(&last, last.s.foot(p), 1e-6) != Side::Out {
            continue;
        }
        // Off it, over this edge.
        let e = last.cos().map(|c| &c.e).min_by(|a, b| a.near(p).1.total_cmp(&b.near(p).1)).ok_or(())?;
        // Where the next face goes on smoothly the ball would have to follow.
        let next = seam(b, uses, e).ok_or(())?;
        if next.convex != s.convex {
            let w = if Arc::ptr_eq(&next.f[0], &last) { &next.f[1] } else { &next.f[0] };
            return if n.dot(w.normal(p)).abs() < 0.9 { Ok(vec![w.clone()]) } else { Err(()) };
        }
        // The next facet of something round, that turns away from it by no more
        // than can be seen: over that it goes.
        if s.convex && next.convex {
            let w = if Arc::ptr_eq(&next.f[0], &last) { &next.f[1] } else { &next.f[0] };
            if matches!((&f.s, &w.s), (Surf::Plane { .. }, Surf::Plane { .. })) && w.normal(p).dot(n) > SLIGHT {
                last = w.clone();
                continue;
            }
        }
        // Over the rim of a hole in the face, past which the face goes on: what
        // is taken off there takes the rim with it.
        let round = |l: &Loop| l.iter().any(|c| Arc::ptr_eq(&c.e, e));
        let mine = |l: &Loop| l.iter().any(|c| Arc::ptr_eq(&c.e, &s.e) || c.e.v.iter().any(|v| s.e.v.iter().any(|w| Arc::ptr_eq(v, w))));
        if s.convex && last.loops.len() > 1 && last.loops.iter().any(|l| round(l) && !mine(l)) {
            return Ok(vec![]);
        }
        // A size the face has no room for is a mistake, most likely.
        return Err(());
    }
    Ok(vec![])
}

/// The tool without what lies behind these walls.
fn up_to_walls(mut x: Body, s: &Seam, walls: &[F]) -> Option<Body> {
    for f in walls {
        // Not if the edge itself goes behind the wall's surface.
        if (0..=16).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 16.0)).any(|p| if f.flip { f.s.sd(p) > 1e-6 } else { f.s.sd(p) < -1e-6 } == s.convex) {
            return None;
        }
        let w = behind(f, &x.bbox())?;
        let m = combine(&x, &w, if s.convex { Op::Cut } else { Op::Common }).ok()?.body;
        let at = s.e.mid();
        x = m.solids().into_iter().min_by(|a, b| a.nearest(at).0.distance(at).total_cmp(&b.nearest(at).0.distance(at)))?;
    }
    Some(x)
}

/// Where the ball passes from one edge on to the next, which goes on
/// smoothly from it at `v`: as it crosses the line between their faces. That
/// is not at `v` itself if the line is at a slant to the edge.
#[allow(clippy::too_many_arguments)]
fn handed(b: &Body, uses: &Uses, a: &Along, next: &Seam, same: bool, v: &V, t: f64, out: DVec3) -> Option<f64> {
    let e = &a.s.e;
    let speed = e.c.eval(t)[1].length();
    let way = if t == e.a { -1.0 } else { 1.0 };
    let sec = a.section(t)?;
    let l = sec.p[0].distance(sec.e).max(sec.p[1].distance(sec.e)) * 1.5 / speed;
    let mut found: Option<f64> = None;
    for i in 0..2 {
        let (f, g) = (&a.s.f[i], &next.f[if same { i } else { 1 - i }]);
        if Arc::ptr_eq(f, g) {
            continue;
        }
        let line = f.cos().map(|c| &c.e).find(|x| {
            !x.closed() && x.v.iter().any(|w| Arc::ptr_eq(w, v)) && uses.get(&Arc::as_ptr(x)).is_some_and(|u| u.iter().any(|u| Arc::ptr_eq(&b.faces[u.0], g)))
        })?;
        let past = |t: f64| -> Option<f64> {
            let p = a.section(t)?.p[i];
            Some((p - line.c.p(line.nearest(p))).dot(out))
        };
        if past(t)?.abs() < 1e-9 {
            found.get_or_insert(t);
            continue;
        }
        // `lo` before it, `hi` after it.
        let (mut lo, mut hi) = (t - way * l.min(0.45 * (e.b - e.a)), t + way * l);
        if past(lo)? > 0.0 || past(hi)? < 0.0 {
            return None;
        }
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            if past(m)? < 0.0 { lo = m } else { hi = m }
        }
        let x = 0.5 * (lo + hi);
        if found.is_some_and(|y| (y - x).abs() * speed > 1e-6) {
            return None;
        }
        found = Some(x);
    }
    // By a hair it is only the rounding.
    found.filter(|x| (x - t).abs() * speed > 2e-5)
}

/// What a ball in a corner of three faces does not reach.
fn corner(s: [&Seam; 3], v: &V, r: f64) -> Option<Body> {
    let mut f: Vec<F> = vec![];
    for x in s.iter().flat_map(|s| &s.f) {
        if !f.iter().any(|g| Arc::ptr_eq(g, x)) {
            f.push(x.clone());
        }
    }
    if f.len() != 3 {
        return None;
    }
    let side = if s[0].convex { -r } else { r };
    let goal: Vec<f64> = f.iter().map(|f| if f.flip { -side } else { side }).collect();
    let mut c = v.p;
    for _ in 0..60 {
        let n: Vec<DVec3> = f.iter().map(|f| f.s.grad(c)).collect();
        let d: Vec<f64> = f.iter().zip(&goal).map(|(f, g)| g - f.s.sd(c)).collect();
        let x = planes(&n, &d)?;
        c += x;
        if x.length() < 1e-12 {
            break;
        }
    }
    if f.iter().zip(&goal).any(|(f, g)| (f.s.sd(c) - g).abs() > 1e-8) || c.distance(v.p) > 20.0 * r {
        return None;
    }
    let p: Vec<V> = f.iter().map(|f| vert(f.s.foot(c))).collect();
    let at = |g: &F| f.iter().position(|x| Arc::ptr_eq(x, g)).unwrap();
    let mut faces = vec![];
    let mut arcs: Vec<(usize, usize, E)> = vec![];
    // For each edge: from the corner along it, and across to both faces.
    let mut spokes: Vec<(usize, usize, V, E, E, E)> = vec![];
    let v = vert(v.p);
    for s in s {
        let (i, j) = (at(&s.f[0]), at(&s.f[1]));
        let n = (p[i].p - c).cross(p[j].p - c).normalize();
        // Where the edge passes the plane of the ball's touch on both faces.
        let h = isect::hits(&s.e.c, s.e.a, s.e.b, &Surf::plane(c, n), 1e-9);
        let t = h.t.into_iter().min_by(|a, b| s.e.c.p(*a).distance(v.p).total_cmp(&s.e.c.p(*b).distance(v.p)))?;
        let q = vert(s.e.c.p(t));
        let start = Arc::ptr_eq(&s.e.v[0], &s.e.v[0]) && s.e.v[0].p.distance(v.p) < s.e.v[1].p.distance(v.p);
        let along = if start { edge(s.e.c.clone(), s.e.a, t, v.clone(), q.clone()) } else { edge(s.e.c.clone(), t, s.e.b, q.clone(), v.clone()) };
        let (a, b) = (within(&f[i].s, c, n, &q, &p[i])?, within(&f[j].s, c, n, &q, &p[j])?);
        let sec = Section { e: q.p, c, p: [p[i].p, p[j].p], t: n, r };
        let arc = round_edge(&sec, &p[i], &p[j]);
        faces.push(around(&Surf::plane(c, n), vec![vec![co(&a, &q), co(&arc, &p[i]), co(&b, &p[j])]], (q.p + sec.top()) * 0.5));
        arcs.push((i, j, arc));
        spokes.push((i, j, q, along, a, b));
    }
    for (k, g) in f.iter().enumerate() {
        let m: Vec<(&V, &E, &E)> = spokes.iter().filter(|s| s.0 == k || s.1 == k).map(|s| (&s.2, &s.3, if s.0 == k { &s.4 } else { &s.5 })).collect();
        let [a, b] = m[..] else { return None };
        let l = vec![co(a.1, &v), co(a.2, a.0), co(b.2, &p[k]), co(b.1, b.0)];
        faces.push(around(&g.s, vec![l], g.s.foot((v.p + p[k].p) * 0.5)));
    }
    // Round the three arcs.
    let mut l = vec![co(&arcs[0].2, &p[arcs[0].0])];
    while l.len() < 3 {
        let end = l.last()?.to().clone();
        let next = arcs.iter().find(|a| !l.iter().any(|c| Arc::ptr_eq(&c.e, &a.2)) && a.2.v.iter().any(|v| Arc::ptr_eq(v, &end)))?;
        l.push(co(&next.2, &end));
    }
    let m = c + (p.iter().map(|p| (p.p - c).normalize()).sum::<DVec3>()).normalize() * r;
    faces.push(around(&Surf::Sphere { f: Frame { o: c, ..Frame::WORLD }, r }, vec![l], m));
    whole(faces)
}
