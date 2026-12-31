//! Fillets and chamfers. For each edge a tool is made: the bit between the
//! two faces and the round that a ball rolling along both leaves (or the
//! slope of a chamfer). It is taken off a convex edge and added to a concave
//! one. Where three rounds meet, what the ball does not reach goes as well.

use crate::boolean::{Op, combine, sound};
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
            // (Where the faces touch, it has come to its end.)
            if s.f[0].normal(v.p).angle_between(s.f[1].normal(v.p)) <= 1e-3 {
                continue;
            }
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
    // (Straight on through rounds that stand out as it does, or are cut in as
    // it is, leaves a sharp line on them, where it works.)
    if all.iter().all(|x| matches!(x.1, Cut::Round(..))) && let Some(m) = before_the_small(b, &all, true) {
        return Ok(m);
    }
    if let Some(way) = rolled(b, &all)
        && let Ok(m) = blend_with(b, &all, &[], 1e-5, &mut 0, Some(&way))
        && crate::boolean::valid(&m.body).is_ok()
    {
        return in_one(b, attached(b, only_there(b, m, &all)), &all).map(faded).map(joined);
    }
    if let Some(m) = in_turn(b, &all) {
        return in_one(b, attached(b, only_there(b, m, &all)), &all).map(faded).map(joined);
    }
    let mut left = 0;
    let m = blend_but(b, &all, &[], 1e-5, &mut left);
    // Edges that are all but flat are in the way of the others sooner than
    // anyone would see whether they are round.
    match m {
        Err(_) if !crate::many::stopped() && left > 0 => blend_but(b, &all, &[], FLAT, &mut 0).or(m),
        _ => m,
    }
    .and_then(|m| in_one(b, attached(b, only_there(b, m, &all)), &all).map(faded).map(joined))
    .or_else(|why| match if crate::many::stopped() { None } else { without_strips(b, &all) } {
        Some((c, all, was)) => {
            let mut m = blend(&c, &all).map_err(|_| why)?;
            m.from = m.from.iter().flat_map(|x| was.iter().filter(|w| w[0] == x[1]).map(|w| [x[0], w[1]])).collect();
            Ok(m)
        }
        None => Err(why),
    })
    .or_else(|why| if crate::many::stopped() { None } else { over_corners(b, &all, true) }.ok_or(why))
    .or_else(|why| if crate::many::stopped() { None } else { before_the_small(b, &all, false) }.ok_or(why))
}

/// Where an edge ends between two smaller rounds that meet in a mitre there
/// (an upright edge of a box whose top is rounded already): nothing larger
/// fits in between those. It is done as if it had come first: the small
/// rounds go, the edge gets what it is to get, and the small ones are made
/// again, round it now. With `alike` only where they stand out as the edge does,
/// or are cut in as it is. `None` if there are none, or it does not work out.
fn before_the_small(b: &Body, all: &[(E, Cut)], alike: bool) -> Option<crate::boolean::Made> {
    use crate::{boolean::valid, moved::{To, change}};
    if !b.closed() {
        return None;
    }
    let uses = b.uses();
    let seams: Vec<(Seam, Cut)> = all.iter().filter_map(|(e, c)| Some((seam(b, &uses, e)?, *c))).collect();
    let radius = |f: &F| match &f.s { Surf::Cylinder { r, .. } => Some(*r), Surf::Torus { t, .. } => Some(*t), _ => None };
    // The faces a face goes on into smoothly, and the others beside it.
    let beside = |i: usize| -> (Vec<usize>, Vec<usize>) {
        let f = &b.faces[i];
        let (mut on, mut not) = (vec![], vec![]);
        for c in f.cos() {
            for u in uses.get(&Arc::as_ptr(&c.e)).into_iter().flatten().filter(|u| u.0 != i) {
                let g = &b.faces[u.0];
                let m = c.e.mid();
                let to = if f.normal(m).dot(g.normal(m)) > 1.0 - 1e-6 { &mut on } else { &mut not };
                if !to.contains(&u.0) {
                    to.push(u.0);
                }
            }
        }
        (on, not)
    };
    // A round between just two others, and whether it stands out.
    let round = |i: usize| -> Option<(f64, [usize; 2], bool)> {
        let r = radius(&b.faces[i])?;
        let [p, q] = beside(i).0[..] else { return None };
        let f = &b.faces[i];
        let o = f.inner();
        let n = f.normal(o);
        // (Its middle lies within where it stands out.)
        let c = match &f.s {
            Surf::Cylinder { f: a, .. } => a.o + a.z * (o - a.o).dot(a.z),
            Surf::Torus { f: a, r, .. } => { let d = o - a.o; a.o + (d - a.z * d.dot(a.z)).normalize_or_zero() * *r }
            _ => return None,
        };
        Some((r, [p, q], (c - o).dot(n) < 0.0))
    };
    let mut near: Vec<(usize, f64, [usize; 2], bool)> = vec![];
    for (s, c) in seams.iter().filter(|x| !x.0.e.closed()) {
        for v in &s.e.v {
            let at: Vec<usize> = (0..b.faces.len()).filter(|i| b.faces[*i].cos().any(|c| c.e.v.iter().any(|w| Arc::ptr_eq(v, w)))).collect();
            let two: Vec<_> = at.iter().filter(|i| !s.f.iter().any(|f| f.id == b.faces[**i].id)).filter_map(|i| {
                let (r, on, out) = round(*i)?;
                (r < size(c) && (!alike || out == s.convex) && s.f.iter().any(|f| on.iter().any(|k| b.faces[*k].id == f.id))).then_some((*i, r, on, out))
            }).collect();
            if two.len() == 2 && (two[0].1 - two[1].1).abs() < 1e-6 && two[0].3 == two[1].3 {
                near.extend(two);
            }
        }
    }
    near.sort_by_key(|x| x.0);
    near.dedup_by_key(|x| x.0);
    if near.is_empty() {
        return None;
    }
    // Those the rounds meet at their other ends, all the way round, or else
    // these alone.
    let mut ring = near.clone();
    let mut i = 0;
    while i < ring.len() {
        let (k, r, _, out) = ring[i];
        i += 1;
        let (on, not) = beside(k);
        for g in on.into_iter().chain(not) {
            if !ring.iter().any(|x| x.0 == g) && let Some((q, on, o)) = round(g) && o == out && (q - r).abs() < 1e-6 {
                ring.push((g, q, on, out));
            }
        }
    }
    let some = near.len() < ring.len();
    [Some(ring), some.then_some(near)].into_iter().flatten().find_map(|small| {
        if crate::many::stopped() {
            return None;
        }
        let gone = |i: usize| small.iter().any(|x| x.0 == i);
        if small.iter().any(|x| x.2.iter().any(|k| gone(*k))) {
            return None;
        }
        let to: Vec<To> = (0..b.faces.len()).map(|i| if gone(i) { To::Gone } else { To::Same }).collect();
        let sharp = change(b, &to).ok()?;
        let of: HashMap<u64, u64> = sharp.from.iter().map(|x| (x[0], x[1])).collect();
        let (now, edges) = (sharp.body.uses(), sharp.body.edges());
        // (An edge goes on smoothly into the mitre, which is gone.)
        let cuts = seams.iter().filter(|x| !x.0.f.iter().any(|f| small.iter().any(|y| b.faces[y.0].id == f.id))).map(|(s, c)| {
            let m = s.e.mid();
            edges.iter().filter(|e| e.near(m).1 < 1e-5).find_map(|e| {
                let z = seam(&sharp.body, &now, e)?;
                let own = |k: usize, i: usize| of.get(&z.f[k].id) == Some(&s.f[i].id);
                let same = own(0, 0) && own(1, 1);
                (same || own(0, 1) && own(1, 0)).then(|| (e.clone(), match *c { Cut::Slope(x, y) if !same => Cut::Slope(y, x), Cut::Round(x, y) if !same => Cut::Round(y, x), c => c }))
            })
        }).collect::<Option<Vec<_>>>()?;
        let one = blend(&sharp.body, &cuts).ok()?;
        // The small ones again: between what each lay between, and between
        // what is new and the face that they had in common.
        let was: HashMap<u64, u64> = one.from.iter().filter_map(|x| Some((x[0], *of.get(&x[1])?))).collect();
        let uses = one.body.uses();
        let far = seams.iter().map(|x| size(&x.1)).fold(0.0, f64::max) * 2.0;
        let mut again: Vec<(E, Cut)> = vec![];
        for e in one.body.edges() {
            let Some(z) = seam(&one.body, &uses, &e) else { continue };
            let is = |k: usize, i: usize| was.get(&z.f[k].id) == Some(&b.faces[i].id);
            let new = |k: usize| !was.contains_key(&z.f[k].id);
            let r = small.iter().find(|(i, r, [p, q], out)| {
                *out == z.convex && b.faces[*i].bbox().grow(far + r).has(e.mid())
                    && [(p, q), (q, p)].iter().any(|(p, q)| is(0, **p) && (is(1, **q) || new(1)) || is(1, **p) && new(0))
            }).map(|x| x.1);
            if let Some(r) = r {
                again.push((e, Cut::Round(r, r)));
            }
        }
        if again.len() < small.len() {
            return None;
        }
        let mut m = blend(&one.body, &again).ok()?;
        let more = m.body.volume() - b.volume();
        let out = seams.iter().all(|x| x.0.convex);
        let mixed = !out && seams.iter().any(|x| x.0.convex) || small.iter().any(|x| x.3 != out);
        if !mixed && (more < 0.0) != out || m.body.solids().len() != b.solids().len() || valid(&m.body).is_err() {
            return None;
        }
        m.from = m.from.iter().filter_map(|x| Some([x[0], *was.get(&x[1])?])).collect();
        m.from.sort_unstable();
        m.from.dedup();
        Some(m)
    })
}

/// The same where some of the edges stand out and others are cut in, but no two
/// of those meet: those of one kind first, then the others.
fn over_corners_apart(b: &Body, seams: &[(Seam, Cut)]) -> Option<crate::boolean::Made> {
    let of = |out: bool| -> Vec<(E, Cut)> { seams.iter().filter(|x| x.0.convex == out).map(|x| (x.0.e.clone(), x.1)).collect() };
    let two = [of(true), of(false)];
    if two[0].iter().any(|x| two[1].iter().any(|y| x.0.v.iter().any(|v| y.0.v.iter().any(|w| Arc::ptr_eq(v, w))))) {
        return None;
    }
    // (Those without such a corner may do as they always do.)
    let one = blend(b, &two[0]).ok()?;
    let edges = one.body.edges();
    let rest = two[1].iter().map(|(e, k)| {
        let m = e.mid();
        let g = edges.iter().find(|g| g.near(m).1 < 1e-6 && (g.length() - e.length()).abs() < 1e-5)?;
        let turned = e.c.tangent((e.a + e.b) / 2.0).dot(g.c.tangent(g.near(m).0)) < 0.0;
        Some((g.clone(), match *k { Cut::Slope(p, q) if turned => Cut::Slope(q, p), k => k }))
    }).collect::<Option<Vec<_>>>()?;
    let mut m = blend(&one.body, &rest).ok()?;
    let own: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
    m.from = m.from.iter().flat_map(|x| one.from.iter().filter(|w| w[0] == x[1] && own.contains(&w[1])).map(|w| [x[0], w[1]]).collect::<Vec<_>>()).collect();
    m.from.sort_unstable();
    m.from.dedup();
    Some(m)
}

/// The same where the small rounds go on into others at their far end (round
/// the bottom of the box) and cannot simply go: on the part of the body they
/// are plain in, cut off square to them, and what that loses or gets there
/// the body does.
fn over_corners_of_a_part(b: &Body, all: &[(E, Cut)], small: &HashSet<u64>, out: bool) -> Option<crate::boolean::Made> {
    use crate::boolean::{Op, combine, valid};
    let rounds: Vec<&F> = b.faces.iter().filter(|f| small.contains(&f.id)).collect();
    let axis = |f: &F| if let Surf::Cylinder { f, .. } = &f.s { Some(f.z) } else { None };
    let z = axis(rounds[0])?;
    if !rounds.iter().all(|f| axis(f).is_some_and(|a| a.cross(z).length() < 1e-6)) {
        return None;
    }
    // Along them: where the edges are, and where the rounds end.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (e, _) in all {
        for k in 0..=8 {
            let h = e.c.p(e.a + (e.b - e.a) * k as f64 / 8.0).dot(z);
            (lo, hi) = (lo.min(h), hi.max(h));
        }
    }
    let ends = |f: &F| f.cos().flat_map(|c| [c.e.c.p(c.e.a).dot(z), c.e.mid().dot(z)]).fold((f64::INFINITY, f64::NEG_INFINITY), |x, h| (x.0.min(h), x.1.max(h)));
    let r = all.iter().map(|x| size(&x.1)).fold(0.0, f64::max);
    // (The way to where they are plain, and how far they all are.)
    let up = rounds.iter().map(|f| ends(f)).fold((f64::NEG_INFINITY, f64::INFINITY), |x, e| (x.0.max(e.0), x.1.min(e.1)));
    let (n, near, far) = if lo - up.0 > up.1 - hi { (z, -lo, -up.0) } else { (-z, hi, up.1) };
    // (Measured against `n`: the edges at `near`, the ends at `far` behind.)
    if far - near < r * 1.01 {
        return None;
    }
    let at = -(near + r + far) / 2.0;
    let mid = b.bbox().mid();
    let o = mid + n * (at - mid.dot(n));
    let room = b.bbox().size() * 1.5;
    let plane = Surf::Plane { f: crate::math::Frame::new(o, n) };
    let half = crate::make::prism(&crate::sheets::past(&plane, glam::DVec2::splat(-room), glam::DVec2::splat(room), 0.0), n * room * 2.0);
    let c = combine(b, &half, Op::Common).ok()?;
    let edges = c.body.edges();
    let cuts = all.iter().map(|(e, k)| {
        let m = e.mid();
        let g = edges.iter().find(|g| g.near(m).1 < 1e-6 && (g.length() - e.length()).abs() < 1e-5)?;
        // (An edge turned about has its sides the other way round.)
        let turned = e.c.tangent((e.a + e.b) / 2.0).dot(g.c.tangent(g.near(m).0)) < 0.0;
        Some((g.clone(), match *k { Cut::Slope(p, q) if turned => Cut::Slope(q, p), k => k }))
    }).collect::<Option<Vec<_>>>()?;
    let done = over_corners(&c.body, &cuts, false)?;
    let bit = if out { combine(&c.body, &done.body, Op::Cut) } else { combine(&done.body, &c.body, Op::Cut) }.ok()?;
    let clear = bit.body.faces.iter().flat_map(|f| f.cos()).all(|c| [c.e.c.p(c.e.a), c.e.mid()].iter().all(|p| (*p - o).dot(n) > 1e-6));
    if bit.body.faces.is_empty() || !clear {
        return None;
    }
    let mut m = combine(b, &bit.body, if out { Op::Cut } else { Op::Join }).ok()?;
    let part = m.body.volume() - b.volume();
    if (part.abs() - bit.body.volume().abs()).abs() > 1e-6 * part.abs() + 1e-6 || m.body.solids().len() != b.solids().len() || valid(&m.body).is_err() {
        return None;
    }
    let own: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
    let back = |id: u64, x: &crate::boolean::Made| x.from.iter().filter(|p| p[0] == id).map(|p| p[1]).collect::<Vec<_>>();
    m.from = m.from.iter().flat_map(|x| {
        if own.contains(&x[1]) { return vec![*x]; }
        back(x[1], &bit).into_iter().flat_map(|i| [vec![i], back(i, &done)].concat()).flat_map(|i| [vec![i], back(i, &c)].concat()).filter(|i| own.contains(i)).map(|i| [x[0], i]).collect()
    }).collect();
    m.from.sort_unstable();
    m.from.dedup();
    Some(m)
}

/// Where the edges run round a corner that is itself rounded smaller than what
/// they are to get (all of the top of a box whose upright edges have a small
/// round): nothing of that size fits into the corner. As it swallows the end
/// of the small round, the corner is made sharp again for it, and what comes
/// of that holds only where the small round lets it. `None` if there is no
/// such corner, or it does not work out.
fn over_corners(b: &Body, all: &[(E, Cut)], part: bool) -> Option<crate::boolean::Made> {
    use crate::{boolean::{Op, combine, valid}, moved::{To, change}};
    if !b.closed() || all.iter().any(|x| matches!(x.1, Cut::Round(p, q) if p != q)) {
        return None;
    }
    let uses = b.uses();
    let seams: Vec<(Seam, Cut)> = all.iter().filter_map(|(e, c)| Some((seam(b, &uses, e)?, *c))).collect();
    let out = seams.first()?.0.convex;
    if seams.iter().any(|x| x.0.convex != out) {
        return if part { over_corners_apart(b, &seams) } else { None };
    }
    // Which faces bend sooner along their edge than what it is to get.
    let mut small: HashSet<u64> = HashSet::default();
    for (s, c) in seams.iter().filter(|x| !x.0.e.closed()) {
        let (Cut::Round(x, y) | Cut::Slope(x, y)) = *c;
        let (p, q) = (s.e.c.p(s.e.a), s.e.c.p(s.e.b));
        for (f, r) in s.f.iter().zip([x, y]) {
            let turn = f.normal(q) - f.normal(p);
            let bends = turn.dot(q - p) * if out { 1.0 } else { -1.0 };
            if bends > 0.0 && turn.length() > 1e-3 && q.distance(p) < r * turn.length() * (1.0 + 1e-6) {
                small.insert(f.id);
            }
        }
    }
    // (Or a corner of many narrow flat faces: each turns by as much as lies
    // half way to the ones beside it.)
    for (i, (s, c)) in seams.iter().enumerate().filter(|x| !x.1.0.e.closed()) {
        let (Cut::Round(x, y) | Cut::Slope(x, y)) = *c;
        for (f, r) in s.f.iter().zip([x, y]).filter(|x| matches!(x.0.s, Surf::Plane { .. })) {
            let mut turn = 0.0;
            for v in &s.e.v {
                // The next edge there, and its wall: the face that is not on
                // both.
                let Some(z) = seams.iter().enumerate().find(|(k, z)| *k != i && z.0.e.v.iter().any(|w| Arc::ptr_eq(v, w))).map(|x| &x.1.0) else { continue };
                let Some(g) = z.f.iter().find(|g| !s.f.iter().any(|h| Arc::ptr_eq(g, h))) else { continue };
                if z.f.iter().any(|h| Arc::ptr_eq(h, f)) {
                    continue;
                }
                let (n, m) = (f.normal(v.p), g.normal(v.p));
                let away = v.p - s.e.mid();
                turn += n.angle_between(m) * ((m - n).dot(away) * if out { 1.0 } else { -1.0 }).signum() / 2.0;
            }
            if turn > 1e-3 && s.e.length() < r * turn * (1.0 + 1e-3) {
                small.insert(f.id);
            }
        }
    }
    if small.is_empty() || small.len() == b.faces.len() {
        return None;
    }
    let to: Vec<To> = b.faces.iter().map(|f| if small.contains(&f.id) { To::Gone } else { To::Same }).collect();
    // (Many in a row do not simply go: what closes any gap does then.)
    let ids: Vec<u64> = b.faces.iter().map(|f| f.id).filter(|i| small.contains(i)).collect();
    let Ok(sharp) = change(b, &to).or_else(|e| if ids.len() > 2 { crate::mend::closed_up_by(b, &ids, &[if out { Op::Join } else { Op::Cut }]) } else { Err(e) }) else { return if part { over_corners_of_a_part(b, all, &small, out) } else { None } };
    if (sharp.body.volume() > b.volume()) != out {
        return None;
    }
    // The edges that are left, longer now, and round what.
    let of: HashMap<u64, u64> = sharp.from.iter().map(|x| (x[0], x[1])).collect();
    let (now, edges) = (sharp.body.uses(), sharp.body.edges());
    let mut cuts = vec![];
    for (s, c) in seams.iter().filter(|x| !x.0.f.iter().any(|f| small.contains(&f.id))) {
        let m = s.e.mid();
        let (e, z) = edges.iter().filter(|e| e.near(m).1 < 1e-5).find_map(|e| {
            let z = seam(&sharp.body, &now, e)?;
            let own = |k: usize| of.get(&z.f[k].id) == Some(&s.f[0].id) || of.get(&z.f[k].id) == Some(&s.f[1].id);
            (own(0) && own(1)).then_some((e, z))
        })?;
        let same = of.get(&z.f[0].id) == Some(&s.f[0].id);
        if !cuts.iter().any(|x: &(E, Cut)| Arc::ptr_eq(&x.0, e)) {
            cuts.push((e.clone(), match *c { Cut::Slope(x, y) if !same => Cut::Slope(y, x), c => c }));
        }
    }
    if cuts.is_empty() {
        return None;
    }
    let done = blend(&sharp.body, &cuts).ok()?;
    let mut m = combine(b, &done.body, if out { Op::Common } else { Op::Join }).ok()?;
    let part = m.body.volume() - b.volume();
    if (part < 0.0) != out || m.body.solids().len() != b.solids().len() || valid(&m.body).is_err() {
        return None;
    }
    let own: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
    let via: HashMap<u64, u64> = done.from.iter().filter_map(|x| Some((x[0], *of.get(&x[1])?))).collect();
    m.from = m.from.iter().filter_map(|x| Some([x[0], if own.contains(&x[1]) { x[1] } else { *via.get(&x[1])? }])).collect();
    m.from.sort_unstable();
    m.from.dedup();
    Some(m)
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

/// What is taken off or filled in goes straight on past the end of an edge, and
/// may come upon another part of the body beyond a gap (the next tooth of a
/// gear): only what lies at the edges themselves is done.
fn only_there(b: &Body, m: crate::boolean::Made, all: &[(E, Cut)]) -> crate::boolean::Made {
    let own: HashSet<u64> = m.from.iter().map(|x| x[0]).collect();
    let new: Vec<&F> = m.body.faces.iter().filter(|f| !own.contains(&f.id)).collect();
    if new.len() < 2 || !b.closed() {
        return m;
    }
    // How many groups there are of what hangs together at its ends.
    let groups = |of: Vec<Vec<*const Vert>>| {
        let mut sets: Vec<HashSet<*const Vert>> = vec![];
        for v in of {
            let (with, mut rest): (Vec<_>, Vec<_>) = sets.into_iter().partition(|s| v.iter().any(|x| s.contains(x)));
            rest.push(with.into_iter().flatten().chain(v).collect());
            sets = rest;
        }
        sets.len()
    };
    let ends = |e: &E| e.v.iter().map(Arc::as_ptr).collect::<Vec<_>>();
    if groups(new.iter().map(|f| f.cos().flat_map(|c| ends(&c.e)).collect()).collect()) <= groups(all.iter().map(|x| ends(&x.0)).collect()) {
        return m;
    }
    let uses = b.uses();
    let kinds: Vec<bool> = all.iter().filter_map(|x| Some(seam(b, &uses, &x.0)?.convex)).collect();
    let Some(out) = kinds.first().copied().filter(|k| kinds.iter().all(|x| x == k)) else { return m };
    let bits = if out { combine(b, &m.body, Op::Cut) } else { combine(&m.body, b, Op::Cut) };
    let Ok(bits) = bits else { return m };
    let bits = bits.body.solids();
    let at = |p: &Body| all.iter().any(|(e, _)| (1..8).any(|k| {
        let q = e.c.p(e.a + (e.b - e.a) * k as f64 / 8.0);
        p.faces.iter().any(|f| f.bbox().grow(1e-5).has(q) && f.nearest(q).distance(q) < 1e-5)
    }));
    let here: Vec<bool> = bits.iter().map(at).collect();
    if !here.contains(&true) || !here.contains(&false) {
        return m;
    }
    let tool = Body::new(bits.into_iter().zip(here).filter(|x| x.1).flat_map(|x| x.0.faces).collect());
    match combine(b, &tool, if out { Op::Cut } else { Op::Join }) {
        Ok(mut x) if crate::boolean::valid(&x.body).is_ok() => {
            let was: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
            x.from.retain(|p| was.contains(&p[1]));
            x
        }
        _ => m,
    }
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

/// What is filled in ends in the walls at its two ends: those ends are made one
/// with the walls, so that no line is left between them.
fn joined(m: crate::boolean::Made) -> crate::boolean::Made {
    let old: HashSet<u64> = m.from.iter().map(|x| x[0]).collect();
    let may = |f: &F, g: &F| old.contains(&f.id) != old.contains(&g.id);
    let any = m.body.uses().values().any(|u| match u[..] {
        [x, y] => { let (f, g) = (&m.body.faces[x.0], &m.body.faces[y.0]); may(f, g) && crate::clean::one(f, g) }
        _ => false,
    });
    if !any {
        return m;
    }
    let (body, new) = crate::clean::clean_if(&m.body, &may);
    if m.body.closed() != body.closed() || (body.area() - m.body.area()).abs() > 1e-7 * m.body.area() + 1e-6 {
        return m;
    }
    let mut was: HashMap<u64, Vec<u64>> = HashMap::default();
    for x in &m.from {
        was.entry(x[0]).or_default().push(x[1]);
    }
    let mut from: Vec<[u64; 2]> = new.iter().flat_map(|n| was.get(&n[1]).into_iter().flatten().map(|o| [n[0], *o])).collect();
    from.sort_unstable();
    from.dedup();
    crate::boolean::Made { body, from, loose: m.loose }
}

/// Where a round goes over the end of a fill, the fill goes on round it as a
/// ring and would stop at a flat end, on the line where the round goes over
/// into its wall. There it fades instead: smaller and smaller round the
/// bend, until it comes to nothing at the foot of that line.
fn faded(m: crate::boolean::Made) -> crate::boolean::Made {
    fades(m).0
}

/// The same, and at how many places.
fn fades(mut m: crate::boolean::Made) -> (crate::boolean::Made, usize) {
    let mut n = 0;
    let ends: Vec<u64> = m.body.faces.iter().filter(|f| matches!(f.s, Surf::Plane { .. }) && matches!(&f.loops[..], [l] if l.len() == 3)).map(|f| f.id).collect();
    for id in ends {
        if let Some((body, new)) = m.body.faces.iter().position(|f| f.id == id).and_then(|i| fade(&m.body, i)) {
            // (Each new face comes from what the one before it came from.)
            let more: Vec<[u64; 2]> = new.iter().flat_map(|n| m.from.iter().filter(|x| x[0] == n[1]).map(|x| [n[0], x[1]])).collect();
            m.from.extend(more);
            let left: HashSet<u64> = body.faces.iter().map(|f| f.id).collect();
            m.from.retain(|x| left.contains(&x[0]));
            m.body = body;
            n += 1;
        }
    }
    (m, n)
}

/// The body with this flat end and the ring before it made one that fades;
/// which faces are new, and what they were. `None` if it is no such end.
fn fade(b: &Body, end: usize) -> Option<(Body, Vec<[u64; 2]>)> {
    let uses = b.uses();
    // The face on the other side of an edge, if there is just one.
    let past = |i: usize, e: &E| match &uses[&Arc::as_ptr(e)][..] {
        [x, y] if x.0 == i && y.0 != i => Some(*y),
        [x, y] if y.0 == i && x.0 != i => Some(*x),
        _ => None,
    };
    // Its arc to the ring, and its two lines: on the floor, and up the wall.
    let l = &b.faces[end].loops[0];
    let k = (0..3).find(|k| matches!(l[*k].e.c, Curve::Circle { .. }))?;
    let arc = &l[k].e;
    let ring = past(end, arc)?.0;
    let Surf::Torus { f: tf, r: big, t } = b.faces[ring].s else { return None };
    let [rl] = &b.faces[ring].loops[..] else { return None };
    if rl.len() != 4 {
        return None;
    }
    let q = rl.iter().position(|c| Arc::ptr_eq(&c.e, arc))?;
    let first = &rl[(q + 2) % 4];
    let (mut floor, mut round) = (None, None);
    for side in [&rl[(q + 1) % 4], &rl[(q + 3) % 4]] {
        let u = past(ring, &side.e)?;
        match &b.faces[u.0].s {
            Surf::Plane { f } if f.z.cross(tf.z).length() < 1e-9 => floor = Some((side, u, f.o)),
            Surf::Cylinder { f, r } if f.z.cross(tf.z).length() < 1e-9 && (tf.o - f.o).cross(f.z).length() < 1e-7 && (r + t - big).abs() < 1e-7 => round = Some((side, u, *r)),
            _ => {}
        }
    }
    let (floor, round) = (floor?, round?);
    let (mut on_floor, mut up) = (None, None);
    for c in [&l[(k + 1) % 3], &l[(k + 2) % 3]] {
        let Curve::Line { d, .. } = c.e.c else { return None };
        let u = past(end, &c.e)?;
        if u.0 == floor.1.0 {
            on_floor = Some((c, u));
        } else if d.cross(tf.z).length() < 1e-9 {
            up = Some((c, u));
        }
    }
    let ((on_floor, floor_at), (up, wall_at)) = (on_floor?, up?);
    // Where they meet: the line stands on the round itself, over that.
    let foot = on_floor.e.v.iter().find(|v| up.e.v.iter().any(|w| Arc::ptr_eq(v, w)))?;
    let at = |p: DVec3| { let v = p - tf.o; v - tf.z * v.dot(tf.z) };
    if [ring, end, floor.1.0].contains(&wall_at.0) || (at(foot.p).length() - round.2).abs() > 1e-7 || !up.e.v.iter().any(|v| rl.iter().any(|c| c.e.v.iter().any(|w| Arc::ptr_eq(v, w)))) {
        return None;
    }
    // From where it begins, by the angle: `x` there, `y` on round the bend.
    let ends_of = |c: &Co| Some((first.e.v.iter().find(|v| c.e.v.iter().any(|w| Arc::ptr_eq(v, w)))?.clone(), arc.v.iter().find(|v| c.e.v.iter().any(|w| Arc::ptr_eq(v, w)))?.clone()));
    let ((low, _), (high, top)) = (ends_of(floor.0)?, ends_of(round.0)?);
    let (x, to) = (at(low.p).normalize_or_zero(), at(foot.p).normalize_or_zero());
    let turn = x.angle_between(to);
    // (The short way round, and not so far that it would be no arc.)
    let short = (at(round.0.e.mid()).normalize_or_zero() - (x + to).normalize_or_zero()).length() < 1e-6;
    let z = (high.p - low.p).dot(tf.z).signum() * tf.z;
    let o = low.p - at(low.p);
    if !short || !(0.02..2.7).contains(&turn) || (o - floor.2).dot(z).abs() > 1e-7 || (foot.p - o).dot(z).abs() > 1e-7 || (top.p - o).dot(z) < 0.0 {
        return None;
    }
    let y = (to - x * turn.cos()).normalize_or_zero();
    let s = Surf::Sheet(Arc::new(fading(o, [x, y, z], round.2, t, turn)));
    let Surf::Sheet(sheet) = &s else { return None };
    let curve = |along: f64, v: &V| {
        let c = sheet.iso(false, along);
        let (a, b) = c.range();
        edge(Curve::Spline(c), a, b, v.clone(), foot.clone())
    };
    let (below, above) = (curve(0.0, &low), curve(1.0, &high));
    // The new one in place of what lay between the same two points.
    let go = |e: &E, from: &V| Co { e: e.clone(), fwd: Arc::ptr_eq(&e.v[0], from) };
    let mut loops = [b.faces[floor.1.0].loops.clone(), b.faces[round.1.0].loops.clone()];
    if floor.1.1 != floor_at.1 {
        return None;
    }
    let fl = &mut loops[0][floor.1.1];
    let (i, j, n) = (floor.1.2, floor_at.2, fl.len());
    let begin = if (i + 1) % n == j { i } else if (j + 1) % n == i { j } else { return None };
    let from = fl[begin].from().clone();
    fl[begin] = go(&below, &from);
    if n < 3 { return None }
    fl.remove((begin + 1) % n);
    let rd = &mut loops[1][round.1.1];
    let i = round.1.2;
    let two = if Arc::ptr_eq(rd[i].from(), &high) { [go(&above, &high), go(&up.e, foot)] } else { [go(&up.e, &top), go(&above, foot)] };
    rd.splice(i..=i, two);
    // (Its own way round is against theirs.)
    let own = first.clone();
    let l = if Arc::ptr_eq(own.to(), &high) { vec![own, go(&above, &high), go(&below, foot)] } else { vec![own, go(&below, &low), go(&above, foot)] };
    let e = sheet.eval(0.4, 0.5)[0];
    let new = around(&s, vec![l], e);
    let [fl, rd] = loops;
    let (f, r) = (&b.faces[floor.1.0], &b.faces[round.1.0]);
    let (nf, nr) = (face(f.s.clone(), f.flip, fl), face(r.s.clone(), r.flip, rd));
    let was = vec![[new.id, b.faces[ring].id], [nf.id, f.id], [nr.id, r.id]];
    // (It looks the way the ring did.)
    if new.normal(first.e.mid()).dot(b.faces[ring].normal(first.e.mid())) < 0.99 {
        return None;
    }
    let mut faces: Vec<F> = vec![];
    for (i, g) in b.faces.iter().enumerate().filter(|x| x.0 != end) {
        faces.push(if i == ring { new.clone() } else if i == floor.1.0 { nf.clone() } else if i == round.1.0 { nr.clone() } else { g.clone() });
    }
    let c = Body::new(faces);
    sound(&c).ok()?;
    Some((c, was))
}

/// The surface of a fill at the foot of a round of radius `r` that fades from
/// `t` to nothing over this angle: at each angle a quarter circle, touching
/// floor and round, of `t (cos a - cos turn) / (1 - cos turn)`. That begins
/// as even as the ring it goes on from. `v` goes from the floor up.
fn fading(o: DVec3, [x, y, z]: [DVec3; 3], r: f64, t: f64, turn: f64) -> Sheet {
    // Products of polynomials given by their values at the control points.
    let of = |n: usize, k: usize| (0..k).fold(1.0, |a, i| a * (n - i) as f64 / (i + 1) as f64);
    let times = |a: &[f64], b: &[f64]| -> Vec<f64> {
        let (n, m) = (a.len() - 1, b.len() - 1);
        (0..=n + m).map(|k| (k.saturating_sub(m)..=k.min(n)).map(|i| of(n, i) * of(m, k - i) * a[i] * b[k - i]).sum::<f64>() / of(n + m, k)).collect()
    };
    // Cosine and sine over an angle, times the weight; and that.
    let arc = |a: f64| [[1.0, (a / 2.0).cos(), a.cos()], [0.0, (a / 2.0).sin(), a.sin()], [1.0, (a / 2.0).cos(), 1.0]];
    let ([ca, sa, wa], [cb, sb, wb]) = (arc(turn), arc(std::f64::consts::FRAC_PI_2));
    let small: Vec<f64> = (0..3).map(|i| t * (ca[i] - turn.cos() * wa[i]) / (1.0 - turn.cos())).collect();
    let ww = times(&wa, &wa);
    let (cw, sw, cs, ss, ws) = (times(&ca, &wa), times(&sa, &wa), times(&ca, &small), times(&sa, &small), times(&wa, &small));
    let (mut cps, mut w) = (vec![], vec![]);
    for i in 0..5 {
        for j in 0..3 {
            let at = ww[i] * wb[j];
            let (out, up) = (wb[j] - sb[j], wb[j] - cb[j]);
            let p = x * (r * cw[i] * wb[j] + cs[i] * out) + y * (r * sw[i] * wb[j] + ss[i] * out) + z * (ws[i] * up);
            cps.push(o + p / at);
            w.push(at);
        }
    }
    let ends = |n: usize| [vec![0.0; n + 1], vec![1.0; n + 1]].concat();
    Sheet::new(4, 2, ends(4), ends(2), cps, w)
}

/// What is filled in where an edge is cut in is there to fill the corner of
/// the body: a piece of the result with none of the body in it is filling
/// whose corner was taken off by a round beside it (where the two meet at
/// an end), and goes, however large. Every piece with any of the body in it
/// stays, but for skins too thin to see. Where that cannot be told, all stays.
fn attached(b: &Body, mut m: crate::boolean::Made) -> crate::boolean::Made {
    let parts = m.body.solids();
    if parts.len() < 2 || parts.iter().map(|p| p.faces.len()).sum::<usize>() != m.body.faces.len() {
        return m;
    }
    let none_of = |p: &Body| combine(p, b, Op::Common).is_ok_and(|x| x.body.faces.is_empty());
    // (A point well within both tells of most at once, where cutting all of
    // the one with the other would take longer than the round itself.)
    let some_of = |p: &Body| {
        let mut f: Vec<&F> = p.faces.iter().collect();
        f.sort_by(|x, y| y.props().area().abs().total_cmp(&x.props().area().abs()));
        b.closed() && f.iter().take(6).any(|f| {
            let o = f.inner();
            [1e-2, 1e-3].iter().map(|h| o - f.normal(o) * *h).any(|q| p.at(q) == Side::In && b.at(q) == Side::In)
        })
    };
    // Nor is a skin of less than a thousandth, left between two bands that
    // end at each other, a piece of anything.
    let skin = |p: &Body| p.faces.len() <= 16 && p.volume() < 5e-4 * p.area();
    let keep: Vec<bool> = crate::many::spread(&parts, |p| !skin(p) && (some_of(p) || !none_of(p)));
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
/// on over its end, as a ball would roll. But where the third edge there is
/// one where the body is cut in as well, that is so the other way about: the
/// round goes first, and the fill goes on round its foot. `None` if there is
/// no such place, or it does not work out.
fn in_turn(b: &Body, all: &[(E, Cut)]) -> Option<crate::boolean::Made> {
    let uses = b.uses();
    let seams: Vec<(Seam, Cut)> = all.iter().filter_map(|(e, c)| Some((seam(b, &uses, e)?, *c))).collect();
    // The third edge at each such place, if there are three: does it stand out?
    let edges = b.edges();
    let mut third: Vec<Option<bool>> = vec![];
    for (s, _) in seams.iter().filter(|x| x.0.convex && !x.0.e.closed()) {
        for v in &s.e.v {
            let at = |e: &E| !e.closed() && e.v.iter().any(|w| Arc::ptr_eq(v, w));
            if seams.iter().any(|x| !x.0.convex && at(&x.0.e)) {
                let more: Vec<&E> = edges.iter().filter(|e| at(e) && !seams.iter().any(|x| Arc::ptr_eq(&x.0.e, e))).collect();
                third.push(if let [e] = more[..] { seam(b, &uses, e).map(|x| x.convex) } else { None });
            }
        }
    }
    // Where it is the same at all of them, what comes second fades round what
    // went first. If it cannot, a fill is best made as if it were alone: the
    // round going over its end would run down to the floor and leave crumbs.
    let same = |x: bool| !third.is_empty() && third.iter().all(|t| *t == Some(x));
    let (over, round) = (same(true), same(false));
    let made = one_after(b, &seams, !round);
    if over || round {
        let (m, n) = made.map_or((None, 0), |m| { let (m, n) = fades(m); (Some(m), n) });
        if n == third.len() {
            return m;
        }
        return fading_ends(b, &seams, over, third.len()).or(m.filter(|_| over));
    }
    made
}

/// The same where the second fades round a bend at any slant: each is made up
/// to a little before its corner, and the rest is a body of its own. `many`:
/// at how many places. `None` if it is not so at all of them.
fn fading_ends(b: &Body, seams: &[(Seam, Cut)], late: bool, many: usize) -> Option<crate::boolean::Made> {
    let first: Vec<(E, Cut)> = seams.iter().filter(|x| x.0.convex != late).map(|x| (x.0.e.clone(), x.1)).collect();
    let one = blend_but(b, &first, &[], 1e-5, &mut 0).ok()?;
    let was: HashMap<u64, u64> = one.from.iter().map(|p| (p[0], p[1])).collect();
    let (body, new) = crate::clean::clean_if(&one.body, &|f, g| was.contains_key(&f.id) != was.contains_key(&g.id));
    let mut was: HashMap<u64, u64> = new.iter().filter_map(|p| was.get(&p[1]).map(|o| (p[0], *o))).collect();
    let (uses, edges) = (body.uses(), body.edges());
    let mut rest: Vec<(E, Cut)> = vec![];
    let mut ends: Vec<(DVec3, Option<F>)> = vec![];
    let mut tools: Vec<Body> = vec![];
    for (s, cut) in seams.iter().filter(|x| x.0.convex == late) {
        let there = |p: DVec3| s.e.near(p).1 < 1e-6;
        let mut parts = edges.iter().filter(|g| there(g.mid()) && g.v.iter().all(|v| there(v.p))).filter_map(|g| seam(&body, &uses, g)).filter(|g| g.convex == late);
        let (g, None) = (parts.next()?, parts.next()) else { return None };
        let mut room = g.e.length();
        for v in s.e.v.iter().filter(|v| !s.e.closed() && first.iter().any(|x| x.0.v.iter().any(|w| Arc::ptr_eq(v, w)))) {
            let Cut::Round(r, r1) = *cut else { return None };
            if (r - r1).abs() > 1e-9 || !matches!(g.e.c, Curve::Line { .. }) {
                return None;
            }
            let v = g.e.v.iter().min_by(|a, b| a.p.distance(v.p).total_cmp(&b.p.distance(v.p)))?;
            let (tool, wall, back) = fading_end(&body, &uses, &g, v, r, late)?;
            room -= back;
            if room < 1e-3 {
                return None;
            }
            ends.push((v.p, Some(wall)));
            tools.push(tool);
        }
        // (The edge may go the other way than it did.)
        let turned = g.e.c.tangent(g.e.a).dot(s.e.c.tangent(s.e.nearest(g.e.v[0].p))) < 0.0;
        rest.push((g.e.clone(), match *cut {
            Cut::Round(x, y) if turned => Cut::Round(y, x),
            Cut::Slope(x, y) if was.get(&g.f[0].id) != Some(&s.f[0].id) => Cut::Slope(y, x),
            c => c,
        }));
    }
    if tools.len() != many {
        return None;
    }
    let mut m = blend_but(&body, &rest, &ends, 1e-5, &mut 0).ok()?;
    was = m.from.iter().filter_map(|p| was.get(&p[1]).map(|o| (p[0], *o))).collect();
    for t in &tools {
        m = combine(&m.body, t, if late { Op::Cut } else { Op::Join }).ok()?;
        was = m.from.iter().filter_map(|p| was.get(&p[1]).map(|o| (p[0], *o))).collect();
    }
    // The bands and what goes on from them are one again.
    let (body, new) = crate::clean::clean_if(&m.body, &|f, g| !was.contains_key(&f.id) || !was.contains_key(&g.id));
    sound(&body).ok()?;
    Some(crate::boolean::Made { from: new.iter().filter_map(|p| was.get(&p[1]).map(|o| [p[0], *o])).collect(), body, loose: 0 })
}

/// What a band along a straight edge between two flat faces goes on into at
/// its end `v`, where one of them (the floor) goes on and the other goes over
/// into a round: at each angle about that a ball that touches both, smaller
/// and smaller until it comes to nothing at the far end of the round's foot.
/// With a stretch of the band before it; the plane where that is well under
/// way; and how much of the edge it takes.
fn fading_end(b: &Body, uses: &Uses, g: &Seam, v: &V, r: f64, late: bool) -> Option<(Body, F, f64)> {
    let sign = if late { -1.0 } else { 1.0 };
    // The foot of the round: between it and one of the two.
    let (foot, floor, side, bend) = uses.values().find_map(|u| {
        let [x, y] = u[..] else { return None };
        let e = &b.co(x).e;
        if e.closed() || Arc::ptr_eq(e, &g.e) || !e.v.iter().any(|w| Arc::ptr_eq(v, w)) {
            return None;
        }
        [(x.0, y.0), (y.0, x.0)].into_iter().find_map(|(p, c)| {
            let (p, c) = (&b.faces[p], &b.faces[c]);
            let q = g.f.iter().position(|f| Arc::ptr_eq(f, p))?;
            // (Not where one of the two goes on into it.)
            let sharp = p.normal(v.p).cross(c.normal(v.p)).length() > 1e-3;
            (sharp && matches!(c.s, Surf::Cylinder { .. })).then(|| (e.clone(), p, &g.f[1 - q], c))
        })
    })?;
    let (Surf::Plane { .. }, Surf::Plane { .. }, Surf::Cylinder { f: axis, r: big }) = (&floor.s, &side.s, &bend.s) else { return None };
    let far = foot.v.iter().find(|w| !Arc::ptr_eq(v, w))?;
    let (o, a, big) = (axis.o, axis.z, *big);
    let radial = |p: DVec3| { let q = p - o; (q - a * q.dot(a)).normalize_or_zero() };
    let n = floor.normal(v.p) * sign;
    let x = side.normal(v.p) * sign;
    // (It touches that side where it begins.)
    if radial(v.p).distance(x) > 1e-6 || n.dot(a).abs() < 0.2 {
        return None;
    }
    let turn = x.angle_between(radial(far.p));
    if !(0.02..2.7).contains(&turn) {
        return None;
    }
    let y = (radial(far.p) - x * turn.cos()).normalize_or_zero();
    if radial(foot.mid()).dot(y) <= 0.0 {
        return None;
    }
    let size = |t: f64| r * (t.cos() - turn.cos()) / (1.0 - turn.cos());
    let level = n.dot(v.p - o);
    // Where the ball is, and what it touches: the floor and the round.
    let ball = |t: f64| {
        let (e, q) = (x * t.cos() + y * t.sin(), size(t));
        let c = o + e * (big + q);
        (c + a * ((level + q - n.dot(c - o)) / n.dot(a)), e, q)
    };
    let steps = 24;
    // The three rows of points that hold its arcs, the middle one by weight.
    let row = |t: f64| {
        let (c, e, q) = ball(t);
        let w = ((1.0 + n.dot(e)) * 0.5).sqrt();
        ([c - n * q, (c - (n + e) * (q / (1.0 + n.dot(e)))) * w, c - e * q], w)
    };
    if (0..=steps).any(|i| n.dot(ball(turn * i as f64 / steps as f64).1) < -0.8) {
        return None;
    }
    let h = turn / steps as f64;
    let (mut cps, mut w, mut knots) = (vec![], vec![], vec![0.0; 4]);
    let mut push = |i: usize, by: f64| {
        let t = h * i as f64;
        let ((p, z), (p0, z0), (p1, z1)) = (row(t), row(t - 1e-4), row(t + 1e-4));
        for k in 0..3 {
            let at = p[k] + (p1[k] - p0[k]) * (by * h / 3.0 / 2e-4);
            let wt = if k == 1 { z + (z1 - z0) * (by * h / 3.0 / 2e-4) } else { 1.0 };
            cps.push(at / wt);
            w.push(wt);
        }
    };
    push(0, 0.0);
    for i in 0..steps {
        push(i, 1.0);
        push(i + 1, -1.0);
        if i + 1 < steps {
            knots.extend([h * (i + 1) as f64; 2]);
        }
    }
    push(steps, 0.0);
    knots.extend([turn; 4]);
    // (All of the last ones are the one point it comes to.)
    let last = cps.len() - 3;
    cps[last..].fill(far.p);
    let sheet = Arc::new(Sheet::new(3, 2, knots, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], cps, w));
    // The stretch before it.
    let back = (g.e.mid() - v.p).normalize_or_zero();
    let (c, _, _) = ball(0.0);
    let off = (c - v.p).dot(back);
    let (cap, wall) = (off.max(0.0) + r, off.max(0.0) + 0.5 * r);
    let corner = v.p + back * off;
    let to = back * (cap - off);
    let [v0, q, e0] = [v.p, far.p, corner + to].map(vert);
    let [kp, kc] = [c - n * r, c - x * r].map(vert);
    let [pp, ps] = [kp.p + to, kc.p + to].map(vert);
    let arc = |c: DVec3, a: &V, b: &V| {
        let f = Frame::with_x(c, (a.p - c).cross(b.p - c), a.p - c);
        edge(Curve::Circle { f, r }, 0.0, f.angle(b.p), a.clone(), b.clone())
    };
    let run = |k: f64, a: &V| { let c = sheet.iso(false, k); let (lo, hi) = c.range(); edge(Curve::Spline(c), lo, hi, a.clone(), q.clone()) };
    let base = if Arc::ptr_eq(&foot.v[0], v) { edge(foot.c.clone(), foot.a, foot.b, v0.clone(), q.clone()) } else { edge(foot.c.clone(), foot.a, foot.b, q.clone(), v0.clone()) };
    let line = |a: &V, b: &V| line_edge(a, b);
    let (along, low, high, rule) = (line(&e0, &v0), line(&pp, &kp), line(&ps, &kc), line(&kc, &v0));
    let (cp, cs) = (line(&e0, &pp), line(&e0, &ps));
    let (begin, end) = (arc(c + to, &pp, &ps), arc(c, &kp, &kc));
    let (below, above) = (run(0.0, &kp), run(1.0, &kc));
    let half = turn * 0.4;
    let on_round = |t: f64| { let e = x * t.cos() + y * t.sin(); let p = o + e * big; p + a * ((level - n.dot(p - o)) / n.dot(a)) };
    let (bc, be, bq) = ball(half);
    let faces = vec![
        around(&Surf::plane(e0.p, back), vec![vec![co(&cp, &e0), co(&begin, &pp), co(&cs, &ps)]], (e0.p + c + to - (n + x).normalize_or_zero() * r) * 0.5),
        around(&side.s, vec![vec![co(&along, &e0), co(&rule, &v0), co(&high, &kc), co(&cs, &ps)]], (e0.p + ps.p) * 0.5 - back * (0.2 * r)),
        around(&floor.s, vec![vec![co(&along, &e0), co(&base, &v0), co(&below, &q), co(&low, &kp), co(&cp, &pp)]], (e0.p + pp.p) * 0.5 - back * (0.2 * r)),
        around(&bend.s, vec![vec![co(&base, &v0), co(&above, &q), co(&rule, &kc)]], bend.s.foot((on_round(half) + bc - be * bq) * 0.5)),
        around(&Surf::Cylinder { f: Frame::with_x(c, back, -n), r }, vec![vec![co(&low, &pp), co(&end, &kp), co(&high, &kc), co(&begin, &ps)]], c + to * 0.5 - (n + x).normalize_or_zero() * r),
        around(&Surf::Sheet(sheet.clone()), vec![vec![co(&end, &kp), co(&above, &kc), co(&below, &q)]], sheet.eval(half, 0.5)[0]),
    ];
    let body = whole(faces)?;
    sound(&body).ok()?;
    let out = -back * if late { -1.0 } else { 1.0 };
    let plane = face(Surf::plane(v.p + back * wall, out), false, vec![]);
    Some((body, plane, cap))
}

/// Those that stand out after the others (`late`), or before them.
fn one_after(b: &Body, seams: &[(Seam, Cut)], late: bool) -> Option<crate::boolean::Made> {
    // Which of them, at which end, and which of its faces goes on there.
    let mut on: Vec<(usize, usize, usize)> = vec![];
    for (i, (s, _)) in seams.iter().enumerate().filter(|x| x.1.0.convex == late && !x.1.0.e.closed()) {
        for k in 0..2 {
            for (o, _) in seams.iter().filter(|x| x.0.convex != late && !x.0.e.closed() && x.0.e.v.iter().any(|v| Arc::ptr_eq(v, &s.e.v[k]))) {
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
    let filled: Vec<(E, Cut)> = seams.iter().filter(|x| x.0.convex != late).map(|x| (x.0.e.clone(), x.1)).collect();
    let one = blend_but(b, &filled, &[], 1e-5, &mut 0).ok()?;
    // (The ends of what is filled in are one with the faces they lie in.)
    let was: HashMap<u64, u64> = one.from.iter().map(|p| (p[0], p[1])).collect();
    let (body, new) = crate::clean::clean_if(&one.body, &|f, g| was.contains_key(&f.id) != was.contains_key(&g.id));
    let was: HashMap<u64, u64> = new.iter().filter_map(|p| was.get(&p[1]).map(|o| (p[0], *o))).collect();
    let (uses, edges) = (body.uses(), body.edges());
    let mut rest: Vec<(E, Cut)> = vec![];
    let mut ends: Vec<V> = vec![];
    for (i, (s, cut)) in seams.iter().enumerate().filter(|x| x.1.0.convex == late) {
        let there = |p: DVec3| s.e.near(p).1 < 1e-6;
        let parts: Vec<Seam> = edges.iter().filter(|g| there(g.mid()) && g.v.iter().all(|v| there(v.p))).filter_map(|g| seam(&body, &uses, g)).filter(|g| g.convex == late).collect();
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
                let Some((g, q)) = next.filter_map(|g| seam(&body, &uses, g)).filter(|g| g.convex == late).find_map(|g| {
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
        let goes_on = edges.iter().any(|g| !Arc::ptr_eq(g, last) && !g.closed() && g.v.iter().any(|w| Arc::ptr_eq(v, w)) && of(g).dot(of(last)) < -0.999 && seam(&body, &uses, g).is_some_and(|g| g.convex == late));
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
    blend_with(b, all, ends, least, left, None)
}

/// What the ball does where it goes from one face onto the next on one side
/// before it does on the other: between two faces that share no edge there.
struct Rolled {
    /// Up to where along these edges the ball is between their own faces.
    until: HashMap<*const Edg, [Option<f64>; 2]>,
    /// Edges by which it never is.
    never: HashSet<*const Edg>,
    /// Its way in between.
    tools: Vec<(bool, Body)>,
}

/// A pair of surfaces the ball rolls between, along where they meet.
struct Pair {
    s: Seam,
    simple: bool,
}

/// Follow the ball at the ends of the edges where it leaves the face on one
/// side, smoothly, sooner than the one on the other. `None` if that is nowhere
/// so (all is as it should be), or it cannot be followed.
fn rolled(b: &Body, all: &[(E, Cut)]) -> Option<Rolled> {
    let uses = b.uses();
    let mut seams: Vec<(Pair, f64)> = vec![];
    for (e, c) in all {
        let Cut::Round(x, y) = *c else { return None };
        if x != y {
            return None;
        }
        if let Some(mut s) = seam(b, &uses, e) {
            for i in 0..2 {
                s.s[i] = s.f[i].s.longer(12.0 * x);
            }
            let on = [0.0, 0.3, 0.6, 1.0].iter().all(|k| { let p = s.e.c.p(s.e.a + (s.e.b - s.e.a) * k); s.s.iter().all(|f| f.sd(p).abs() < 2e-6) });
            let simple = matches!(s.e.c, Curve::Line { .. } | Curve::Circle { .. }) && on;
            seams.push((Pair { s, simple }, x));
        }
    }
    fn along(p: &Pair, r: f64) -> Along<'_> {
        Along { s: &p.s, cut: Cut::Round(r, r), simple: p.simple, square: None }
    }
    let side = |f: &F, p: DVec3| f.trim().has(f, p, 1e-6);
    // Those that go on smoothly at an end, where the ball does not come to
    // the ends of both faces at once.
    let goes_on = |i: usize, k: usize| {
        let s = &seams[i].0.s;
        let v = &s.e.v[k];
        let out = s.e.c.tangent(if k == 0 { s.e.a } else { s.e.b }) * if k == 0 { -1.0 } else { 1.0 };
        seams.iter().enumerate().any(|(j, (o, _))| j != i && o.s.convex == s.convex && !o.s.e.closed() && (0..2).any(|q| Arc::ptr_eq(&o.s.e.v[q], v) && (o.s.e.c.tangent(if q == 0 { o.s.e.a } else { o.s.e.b }) * if q == 0 { 1.0 } else { -1.0 }).dot(out) > 0.999))
    };
    let mut early = vec![];
    for i in 0..seams.len() {
        let (p, r) = &seams[i];
        if p.s.e.closed() {
            continue;
        }
        for k in 0..2 {
            if !goes_on(i, k) {
                continue;
            }
            let x = along(p, *r).section(if k == 0 { p.s.e.a } else { p.s.e.b })?;
            // (By how much the ball would be off the face it is really at there.
            // Where that is next to nothing its band is better left whole.)
            let off = |q: usize| -> bool {
                let (f, p) = (&p.s.f[q], x.p[q]);
                side(f, p) == Side::Out
                    && f.cos()
                        .map(|c| &c.e)
                        .min_by(|a, b| a.near(p).1.total_cmp(&b.near(p).1))
                        .and_then(|e| uses.get(&Arc::as_ptr(e))?.iter().map(|u| &b.faces[u.0]).find(|g| !Arc::ptr_eq(g, f)))
                        .is_some_and(|g| g.s.sd(p).abs() > 2e-5)
            };
            if (0..2).any(off) {
                early.push((i, k));
            }
        }
    }
    if early.is_empty() {
        return None;
    }
    // Where along each the ball touches its own two faces.
    let good: Vec<Vec<f64>> = seams
        .iter()
        .map(|(p, r)| {
            let (e, a) = (&p.s.e, along(p, *r));
            (0..=32).map(|k| e.a + (e.b - e.a) * k as f64 / 32.0).filter(|t| a.section(*t).is_some_and(|x| (0..2).all(|q| side(&p.s.f[q], x.p[q]) != Side::Out))).collect()
        })
        .collect();
    let mut out = Rolled { until: HashMap::default(), never: HashSet::default(), tools: vec![] };
    for (i, k) in early {
        let key = Arc::as_ptr(&seams[i].0.s.e);
        if good[i].is_empty() || out.until.get(&key).is_some_and(|x| x[k].is_some()) {
            continue;
        }
        let r = seams[i].1;
        let from = if k == 0 { good[i][0] } else { *good[i].last()? };
        // (An edge may end where neither of its ends is near: only what is
        // near this one.)
        let Some(way) = follow(b, &uses, &seams, &good, i, k == 1, from, r) else { continue };
        // Those between the two it does not come to: each hangs on the last by
        // its end.
        let (mut last, mut v) = (i, seams[i].0.s.e.v[k].clone());
        let there = &seams[way.lands.0].0.s.e.v[way.lands.1];
        let mut passed = vec![];
        while !Arc::ptr_eq(&v, there) {
            let (j, e) = seams.iter().enumerate().map(|(j, x)| (j, &x.0.s.e)).find(|(j, e)| *j != last && !e.closed() && seams[*j].0.s.convex == seams[i].0.s.convex && e.v.iter().any(|w| Arc::ptr_eq(w, &v)))?;
            if passed.len() > 8 || good[j].len() > 2 {
                return None;
            }
            passed.push(Arc::as_ptr(e));
            v = if Arc::ptr_eq(&e.v[0], &v) { e.v[1].clone() } else { e.v[0].clone() };
            last = j;
        }
        out.never.extend(passed);
        out.until.entry(key).or_default()[k] = Some(way.leaves);
        out.until.entry(Arc::as_ptr(&seams[way.lands.0].0.s.e)).or_default()[way.lands.1] = Some(way.lands.2);
        for (p, lo, hi) in &way.pairs {
            out.tools.push((p.s.convex, tool(&along(p, r), *lo, *hi, false)?));
        }
    }
    // What is left of one may be no more than a hair.
    for (p, _) in &seams {
        let e = &p.s.e;
        if let Some(x) = out.until.get(&Arc::as_ptr(e))
            && (x[1].unwrap_or(e.b) - x[0].unwrap_or(e.a)) * e.c.eval(e.a)[1].length() < 1e-5
        {
            out.never.insert(Arc::as_ptr(e));
        }
    }
    // (From each right to the next: that needs nothing new.)
    (!out.tools.is_empty() || !out.never.is_empty()).then_some(out)
}

struct Way {
    leaves: f64,
    pairs: Vec<(Pair, f64, f64)>,
    /// The edge it comes to, at which end of it, and where.
    lands: (usize, usize, f64),
}

/// The ball from a place where it touches both faces of an edge on past its
/// end (forward along it or back), to where it does so at another edge.
#[allow(clippy::too_many_arguments)]
fn follow(b: &Body, uses: &Uses, seams: &[(Pair, f64)], good: &[Vec<f64>], i: usize, fwd: bool, from: f64, r: f64) -> Option<Way> {
    let cut = Cut::Round(r, r);
    let side = |f: &F, p: DVec3| f.trim().has(f, p, 1e-6);
    let of = |p: &Pair| Pair { s: p.s.clone(), simple: p.simple };
    // Where along a pair the ball's centre is there.
    let place = |a: &Along, c: DVec3, mut t: f64| -> Option<f64> {
        for _ in 0..40 {
            let x = a.section(t)?;
            let h = 1e-4 * r / a.s.e.c.eval(t.clamp(a.s.e.a, a.s.e.b))[1].length();
            let y = a.section(t + h)?;
            let v = y.c - x.c;
            if v.length() < 1e-12 {
                return None;
            }
            let by = (c - x.c).dot(v) / v.length_squared();
            t += h * by.clamp(-1e4, 1e4);
            if (h * by).abs() < 1e-12 * (1.0 + t.abs()) {
                break;
            }
        }
        (a.section(t)?.c.distance(c) < 1e-6).then_some(t)
    };
    let mut now = of(&seams[i].0);
    let mut faces = now.s.f.clone();
    let mut forward = fwd;
    let mut t = from;
    let mut pairs: Vec<(Pair, f64, f64)> = vec![];
    let mut leaves = None;
    for _ in 0..16 {
        let a = Along { s: &now.s, cut, simple: now.simple, square: None };
        let e = &now.s.e;
        let speed = e.c.eval(t.clamp(e.a, e.b))[1].length();
        let step = r / 16.0 / speed * if forward { 1.0 } else { -1.0 };
        let off = |t: f64, i: usize| -> Option<bool> { Some(side(&faces[i], a.section(t)?.p[i]) == Side::Out) };
        // On to where it leaves one of them, or both.
        let start = t;
        let mut n = 0;
        let hit = loop {
            n += 1;
            if n > 400 {
                return None;
            }
            let x = start + step * n as f64;
            let gone = [off(x, 0)?, off(x, 1)?];
            if gone != [false; 2] {
                break (x - step, x, gone);
            }
        };
        let mut at = [None; 2];
        for i in (0..2).filter(|i| hit.2[*i]) {
            let (mut lo, mut hi) = (hit.0, hit.1);
            for _ in 0..50 {
                let m = 0.5 * (lo + hi);
                if off(m, i)? { hi = m } else { lo = m }
            }
            // (That is when it is off by a hair: just where it comes over the
            // edge there, seen along its way.)
            let p = |t: f64| a.section(t).map(|x| x.p[i]);
            let (q, way) = (p(hi)?, (p(hit.1)? - p(hit.0)?).normalize_or_zero());
            let x = faces[i].cos().map(|c| &c.e).min_by(|a, b| a.near(q).1.total_cmp(&b.near(q).1))?;
            let past = |t: f64| p(t).map(|q| (q - x.c.p(x.near(q).0)).dot(way));
            let (mut l, mut h) = (hit.0, hi);
            if past(l)? < 0.0 && past(h)? > 0.0 {
                for _ in 0..50 {
                    let m = 0.5 * (l + h);
                    if past(m)? > 0.0 { h = m } else { l = m }
                }
                hi = h;
            }
            at[i] = Some(hi);
        }
        let first = match at {
            [Some(x), Some(y)] => if (x < y) == forward { x } else { y },
            [x, y] => x.or(y)?,
        };
        let sec = a.section(first)?;
        let mut same = true;
        for i in 0..2 {
            // (The side test leaves a hair of room.)
            if !at[i].is_some_and(|x| (x - first).abs() * speed < 1e-4) {
                continue;
            }
            let (x, d) = faces[i].cos().map(|c| (c.e.clone(), c.e.near(sec.p[i]).1)).min_by(|a, b| a.1.total_cmp(&b.1))?;
            if d > 1e-4 {
                return None;
            }
            let g = uses.get(&Arc::as_ptr(&x))?.iter().map(|u| &b.faces[u.0]).find(|g| !Arc::ptr_eq(g, &faces[i]))?.clone();
            if g.normal(sec.p[i]).dot(faces[i].normal(sec.p[i])) < 1.0 - 1e-6 {
                return None;
            }
            same &= crate::clean::one(&faces[i], &g);
            faces[i] = g;
        }
        t = first;
        if same {
            continue;
        }
        // From here on between these two.
        if leaves.is_none() {
            leaves = Some(first);
        } else {
            let (lo, hi) = if forward { (start, first) } else { (first, start) };
            if (hi - lo) * speed > 1e-5 {
                pairs.push((of(&now), lo, hi));
            }
        }
        let real = seams.iter().enumerate().find_map(|(j, (o, q))| {
            let turned = if (0..2).all(|i| Arc::ptr_eq(&o.s.f[i], &faces[i])) { false } else if (0..2).all(|i| Arc::ptr_eq(&o.s.f[i], &faces[1 - i])) { true } else { return None };
            if *q != r || o.s.convex != now.s.convex {
                return None;
            }
            let x = place(&Along { s: &o.s, cut, simple: o.simple, square: None }, sec.c, o.s.e.c.nearest(sec.e, o.s.e.a, o.s.e.b))?;
            Some((j, turned, x))
        });
        if let Some((j, turned, x)) = real {
            let o = &seams[j].0;
            let on = o.s.e.c.tangent(x.clamp(o.s.e.a, o.s.e.b)).dot(sec.t) > 0.0;
            forward = on == forward;
            if !good[j].is_empty() {
                return Some(Way { leaves: leaves?, pairs, lands: (j, if forward { 0 } else { 1 }, x) });
            }
            // One it is never quite at: only its line counts.
            if turned {
                faces.swap(0, 1);
            }
            now = of(o);
            t = x;
            continue;
        }
        // Where the two surfaces would meet.
        let s = [0, 1].map(|i| faces[i].s.longer(12.0 * r));
        let meet = |mut q: DVec3, d: DVec3| -> Option<DVec3> {
            for _ in 0..30 {
                let x = planes(&[s[0].grad(q), s[1].grad(q), d], &[-s[0].sd(q), -s[1].sd(q), 0.0])?;
                q += x;
                if x.length() < 1e-12 {
                    break;
                }
            }
            s.iter().all(|s| s.sd(q).abs() < 1e-9).then_some(q)
        };
        let mut d = sec.t * if forward { 1.0 } else { -1.0 };
        let mut q = meet(sec.e, d)?;
        if q.distance(sec.c) > 20.0 * r {
            return None;
        }
        let h = r / 8.0;
        let mut line: Vec<(DVec3, DVec3)> = vec![];
        for _ in 0..80 {
            let n = s[0].grad(q).cross(s[1].grad(q)).normalize_or_zero();
            if n.length() < 0.5 {
                break;
            }
            d = if n.dot(d) < 0.0 { -n } else { n };
            line.push((q, d));
            let Some(x) = meet(q + d * h, d) else { break };
            q = x;
        }
        if line.len() < 4 {
            return None;
        }
        if !forward {
            line.reverse();
            line.iter_mut().for_each(|x| x.1 = -x.1);
        }
        let ts: Vec<f64> = (0..line.len()).map(|i| i as f64 * h).collect();
        let c = Curve::Spline(Spline::hermite(&ts, &line.iter().map(|x| x.0).collect::<Vec<_>>(), &line.iter().map(|x| x.1).collect::<Vec<_>>()));
        let last = ts[ts.len() - 1];
        let e = edge(c, 0.0, last, vert(line[0].0), vert(line[line.len() - 1].0));
        let next = Pair { s: Seam { e, f: faces.clone(), s, convex: now.s.convex }, simple: false };
        t = place(&Along { s: &next.s, cut, simple: false, square: None }, sec.c, if forward { 0.0 } else { last })?;
        // What is filled in must have no gap below it, nor what is taken off
        // leave any.
        let bad = if next.s.convex { Side::In } else { Side::Out };
        if b.at(next.s.e.c.p(t.clamp(0.0, last))) == bad {
            return None;
        }
        now = next;
    }
    None
}

fn blend_with(b: &Body, all: &[(E, Cut)], ends: &[(DVec3, Option<F>)], least: f64, left: &mut usize, rolled: Option<&Rolled>) -> Res<crate::boolean::Made> {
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
    // One too short to see, between two that go on from it as smoothly (where
    // four faces of a file meet in all but one point): the bands beside it
    // meet over it, for its own would only weave through both.
    let mut over_it: Vec<([V; 2], DVec3)> = vec![];
    while let Some(i) = seams.iter().position(|(s, _)| {
        let long = s.e.length();
        long < 2e-3 && !s.e.closed() && (0..2).all(|k| {
            let v = &s.e.v[k];
            let next: Vec<&Seam> = seams.iter().map(|x| &x.0).filter(|o| !Arc::ptr_eq(&o.e, &s.e) && o.e.v.iter().any(|w| Arc::ptr_eq(v, w))).collect();
            let [o] = next[..] else { return false };
            let (x, y) = (s.e.c.tangent(if k == 0 { s.e.a } else { s.e.b }), o.e.c.tangent(if Arc::ptr_eq(&o.e.v[0], v) { o.e.a } else { o.e.b }));
            let same = |f: &F| o.f.iter().map(|g| f.normal(v.p).cross(g.normal(v.p)).length()).fold(1.0, f64::min);
            let bent = x.cross(y).length();
            let off = bent.max(same(&s.f[0])).max(same(&s.f[1]));
            // (Where it does go on exactly, its band ends with the edge and is
            // in nobody's way.)
            o.convex == s.convex && o.e.length() > 20.0 * long && bent > 1e-5 && off * long < 4e-6
        })
    }) {
        let (s, _) = seams.remove(i);
        over_it.push((s.e.v.clone(), s.e.mid()));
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
    let mut tools: Vec<(bool, Body)> = rolled.map_or(vec![], |r| r.tools.clone());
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
        // (Nor does a circle go on along a free form past its ends.)
        let free = s.s.iter().any(|f| matches!(f, Surf::Sheet(_)));
        let on = || (if free { &[-0.1, 0.0, 0.3, 0.6, 1.0, 1.1][..] } else { &[0.0, 0.3, 0.6, 1.0] }).iter().all(|k| { let p = s.e.c.p(s.e.a + (s.e.b - s.e.a) * k); s.s.iter().all(|f| f.sd(p).abs() < 2e-6) });
        let simple = matches!(s.e.c, Curve::Line { .. } | Curve::Circle { .. }) && (s.e.closed() || on());
        let along = Along { s, cut: *cut, simple, square: None };
        let fail = || match cut {
            Cut::Round(a, b) => format!("a radius of {} does not fit the faces", a.max(*b)),
            Cut::Slope(a, b) => format!("a chamfer of {} does not fit the faces", a.max(*b)),
        };
        // What it leaves must be on the faces, or past one that ends at a
        // wall: the blend then ends there as well.
        let mut walls: Vec<F> = vec![];
        if rolled.is_some_and(|r| r.never.contains(&Arc::as_ptr(&s.e))) {
            continue;
        }
        let until = rolled.and_then(|r| r.until.get(&Arc::as_ptr(&s.e)).copied()).unwrap_or_default();
        let (lo, hi) = (until[0].unwrap_or(s.e.a), until[1].unwrap_or(s.e.b));
        for i in 0..2 {
            let at = |k: usize| along.section(lo + (hi - lo) * k as f64 / 10.0);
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
            tools.push((s.convex, up_to_walls(b, &uses, t, s, &walls).ok_or_else(fail)?));
            continue;
        }
        let mut t = [s.e.a, s.e.b];
        let mut trims: Vec<(F, DVec3, f64)> = vec![];
        let mut over: Vec<(DVec3, DVec3, DVec3)> = vec![];
        let mut halves: Vec<(DVec3, DVec3, f64, Option<(Along, usize, F)>)> = vec![];
        for k in 0..2 {
            if let Some(x) = until[k] {
                t[k] = x;
                continue;
            }
            let v = &s.e.v[k];
            let out = s.e.c.tangent(t[k]) * if k == 0 { -1.0 } else { 1.0 };
            // Others of them from here on. A smooth one: up to it. One at an
            // angle: both up to the plane halfway.
            let across = over_it.iter().find_map(|(w, p)| (0..2).find(|q| Arc::ptr_eq(&w[*q], v)).map(|q| (&w[1 - q], *p)));
            let far_v = across.map_or(v, |x| x.0);
            let others: Vec<(DVec3, &Seam, bool, Cut)> = seams
                .iter()
                .enumerate()
                .filter(|(j, (o, _))| *j != i && o.convex == s.convex && !o.e.closed())
                .flat_map(|(_, (o, c))| (0..2).filter(|q| Arc::ptr_eq(&o.e.v[*q], far_v)).map(move |q| (o.e.c.tangent(if q == 0 { o.e.a } else { o.e.b }) * if q == 0 { 1.0 } else { -1.0 }, o, q != k, *c)))
                .collect();
            if let Some((_, p)) = across
                && let [(d, ..)] = others[..]
            {
                let sec = along.section(t[k]).ok_or_else(fail)?;
                let l = sec.p[0].distance(sec.e).max(sec.p[1].distance(sec.e));
                let more = l * 0.05 + v.p.distance(p);
                halves.push((p, (d + out).normalize(), (more + l) * 1.2, None));
                t[k] += more / s.e.c.eval(t[k])[1].length() * if k == 0 { -1.0 } else { 1.0 };
                continue;
            }
            // (Where the faces touch at its end, as where two tubes of one size
            // cross, there is nothing there to go on with, whatever comes next.)
            if s.f[0].normal(v.p).angle_between(s.f[1].normal(v.p)) <= 1e-3
                && let Some(to) = dies(&along, k)
            {
                t[k] = to;
                continue;
            }
            if let Some(x) = others.iter().find(|x| x.0.cross(out).length() < 1e-5 && x.0.dot(out) > 0.0) {
                if let Some(to) = handed(b, &uses, &along, x.1, x.2, v, t[k], out) {
                    t[k] = to;
                    continue;
                }
                // Where the two do not end in quite the same place, a skin would
                // stay between them: both go a little on, up to one plane.
                let next = Along { s: x.1, cut: x.3, simple: false, square: None };
                let its = if x.2 { 1 - k } else { k };
                if let (Some(own), Some(its)) = (along.section(t[k]), next.section(if its == 0 { x.1.e.a } else { x.1.e.b })) {
                    let off = (0..2).map(|i| own.p[i].distance(its.p[if x.2 { i } else { 1 - i }])).fold(0.0, f64::max);
                    if off > 5e-6 && off < 1e-3 {
                        let l = own.p[0].distance(own.e).max(own.p[1].distance(own.e));
                        halves.push((v.p, (x.0 + out).normalize(), l * 1.3, None));
                        t[k] += l * 0.05 / s.e.c.eval(t[k])[1].length() * if k == 0 { -1.0 } else { 1.0 };
                    }
                }
                continue;
            }
            if matches!(cut, Cut::Round(..))
                && let Some((_, wall)) = ends.iter().find(|x| x.0.distance(v.p) < 1e-7)
            {
                if let Some(f) = wall {
                    let Cut::Round(a, b) = *cut else { unreachable!() };
                    trims.push((f.clone(), f.s.foot(v.p), a.max(b) * 2.0));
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
            // Nor over one that comes the other way along the same line, past a
            // slot that goes through the two: each up to halfway, where both
            // end square to it.
            let facing = |o: &Seam| !o.e.closed() && o.f.iter().all(|f| s.f.iter().any(|g| Arc::ptr_eq(f, g)));
            for (_, (o, _)) in seams.iter().enumerate().filter(|(j, (o, _))| *j != i && facing(o)) {
                let Some(w) = o.e.v.iter().filter(|w| !Arc::ptr_eq(w, v)).min_by(|a, b| a.p.distance(v.p).total_cmp(&b.p.distance(v.p))) else { continue };
                let nearer = |x: f64| along.section(t[k] + by * x).is_none_or(|x| x.e.distance(w.p) >= x.e.distance(v.p));
                if (w.p - v.p).dot(out) > 0.0 && !nearer(far) {
                    let (mut lo, mut hi) = (0.0, far);
                    for _ in 0..50 {
                        let x = (lo + hi) * 0.5;
                        if nearer(x) { lo = x } else { hi = x }
                    }
                    far = lo;
                }
            }
            // Nor on to where the ball jumps over to another part of the faces.
            let steps: Vec<Option<Section>> = (0..=32).map(|i| along.section(t[k] + by * far * i as f64 / 32.0)).collect();
            let jumps = |w: &[Option<Section>]| match (&w[0], &w[1]) {
                (Some(x), Some(y)) => (0..2).any(|i| x.p[i].distance(y.p[i]) > 4.0 * x.e.distance(y.e) + 0.25 * l),
                _ => true,
            };
            if more > 0.0 && let Some(i) = steps.windows(2).position(jumps) && i >= 16 {
                far *= (i - 1) as f64 / 32.0;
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
        // One half of a hole or of a boss, whose other half is among them too:
        // both its ends are at the same plane, but for a hair. One cut does for
        // the two, for each by itself would reach over the other's.
        if let [(o, n, _, None), (p, m, _, None)] = &halves[..]
            && seams.iter().enumerate().any(|(j, (e, _))| j != i && !e.e.closed() && s.e.v.iter().all(|v| e.e.v.iter().any(|w| Arc::ptr_eq(v, w))))
        {
            let (at, to) = ((*o + *p) * 0.5, (*n + *m).normalize_or_zero());
            let most = 1e-4 * o.distance(*p).min(1.0);
            let off = |q: DVec3| (q - at).dot(to);
            if n.dot(*m) > 0.0 && n.cross(*m).length() < 1e-4 && off(*o).abs() < most && (1..32).all(|i| off(s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 32.0)) < most) {
                halves = vec![(at, to, f64::INFINITY, None)];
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
            tools.push((s.convex, up_to_walls(b, &uses, x, s, &walls).ok_or_else(fail)?));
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
    let (tidy, new) = crate::clean::edges(&made.body, true, &|f| !origin.contains_key(&f.id));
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
fn up_to_walls(b: &Body, uses: &Uses, mut x: Body, s: &Seam, walls: &[F]) -> Option<Body> {
    for f in walls {
        let mut w = behind(f, &x.bbox())?;
        // Where the edge itself goes behind the wall's surface, past its end,
        // it is only what the walls beside it bound as well (a boss that
        // stands by the edge for a part of it).
        let along = || (0..=64).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 64.0));
        if along().any(|p| if f.flip { f.s.sd(p) > 1e-6 } else { f.s.sd(p) < -1e-6 } == s.convex) {
            if !s.convex {
                return None;
            }
            let mut beside: Vec<F> = vec![];
            for g in f.cos().filter_map(|c| seam(b, uses, &c.e)).filter(|g| g.convex) {
                let g = if Arc::ptr_eq(&g.f[0], f) { &g.f[1] } else { &g.f[0] };
                if !Arc::ptr_eq(g, f) && !beside.iter().any(|h| Arc::ptr_eq(h, g)) {
                    beside.push(g.clone());
                }
            }
            for g in &beside {
                w = combine(&w, &behind(g, &x.bbox())?, Op::Common).ok()?.body;
            }
            if w.faces.is_empty() {
                continue;
            }
            if along().any(|p| w.at(p) != Side::Out) {
                return None;
            }
        }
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
