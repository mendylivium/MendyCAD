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
use std::collections::HashMap;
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
    let mut at: HashMap<*const Vert, Vec<E>> = HashMap::new();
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
                if x.dot(d) < 0.9999 || z.convex != s.convex {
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
}

impl Along<'_> {
    fn edge_at(&self, t: f64) -> Option<(DVec3, DVec3)> {
        let e = &self.s.e;
        if self.simple || (t >= e.a && t <= e.b) {
            return Some((e.c.p(t), e.c.tangent(t)));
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
            for _ in 0..20 {
                let (a, b) = (&self.s.s[0], &self.s.s[1]);
                let s = planes(&[a.grad(q), b.grad(q), d], &[-a.sd(q), -b.sd(q), 0.0])?;
                q += s;
                if s.length() < 1e-12 {
                    break;
                }
            }
            let n = self.s.s[0].grad(q).cross(self.s.s[1].grad(q)).normalize_or_zero();
            d = if n.dot(d) < 0.0 { -n } else { n };
        }
        Some((q, d))
    }
    fn section(&self, t: f64) -> Option<Section> {
        let (e, d) = self.edge_at(t)?;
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
                for i in 0..60 {
                    // There already: the centre may be on an axis, where
                    // there is no telling which way the face is.
                    if i > 0 && (0..2).all(|i| (self.s.s[i].sd(c) - goal[i]).abs() < 1e-12) && (e - c).dot(t).abs() < 1e-12 {
                        break;
                    }
                    let g = [self.s.s[0].grad(c), self.s.s[1].grad(c)];
                    let g = if i == 0 { [self.s.s[0].grad(e), self.s.s[1].grad(e)] } else { g };
                    if i > 0 {
                        let n = g[0].cross(g[1]).normalize_or_zero();
                        t = if n.dot(d) < 0.0 { -n } else { n };
                    }
                    let s = planes(&[g[0], g[1], t], &[goal[0] - self.s.s[0].sd(c), goal[1] - self.s.s[1].sd(c), (e - c).dot(t)])?;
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
                // Away from the edge along each face, in the plane square to it.
                let l = [a, b];
                let mut p = [e; 2];
                for i in 0..2 {
                    let n = self.s.s[i].normal_at(e) * out(i);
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
    let d = (v - u).abs() * 0.6 + glam::DVec2::splat(1e-6);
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
            if check.iter().all(|s| (0..2).all(|i| (moved(s.p[i], s) - moved(s0.p[i], &s0)).length() < eps) && (moved(s.c, s) - moved(s0.c, &s0)).length() < eps) {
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
        if more.is_empty() || ts.len() > 600 {
            let c = [Curve::Spline(edge), Curve::Spline(sheet.iso(true, 0.0)), Curve::Spline(sheet.iso(true, 1.0))];
            return Some((c, Surf::Sheet(sheet), (t0, t1)));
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

/// Do all of this to a body.
pub fn blend(b: &Body, cuts: &[(E, Cut)]) -> Res<crate::boolean::Made> {
    let uses = b.uses();
    let all = chain(b, &uses, cuts);
    let mut seams = vec![];
    for (e, c) in &all {
        match seam(b, &uses, e) {
            Some(s) => seams.push((s, *c)),
            // One where the faces go on smoothly has nothing to round.
            None => {}
        }
    }
    if seams.is_empty() {
        return Err("the faces go on smoothly there: there is no edge to work on".into());
    }
    let mut faces_at: HashMap<*const Vert, Vec<F>> = HashMap::new();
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
        let simple = matches!(s.e.c, Curve::Line { .. } | Curve::Circle { .. });
        let along = Along { s, cut: *cut, simple };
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
        let mut halves: Vec<(DVec3, DVec3, f64)> = vec![];
        for k in 0..2 {
            let v = &s.e.v[k];
            let out = s.e.c.tangent(t[k]) * if k == 0 { -1.0 } else { 1.0 };
            // Others of them from here on. A smooth one: up to it. One at an
            // angle: both up to the plane halfway.
            let others: Vec<(DVec3, &Seam, bool)> = seams
                .iter()
                .enumerate()
                .filter(|(j, (o, _))| *j != i && o.convex == s.convex && !o.e.closed())
                .flat_map(|(_, (o, _))| (0..2).filter(|q| Arc::ptr_eq(&o.e.v[*q], v)).map(move |q| (o.e.c.tangent(if q == 0 { o.e.a } else { o.e.b }) * if q == 0 { 1.0 } else { -1.0 }, o, q != k)))
                .collect();
            if let Some(x) = others.iter().find(|x| x.0.cross(out).length() < 1e-5 && x.0.dot(out) > 0.0) {
                if let Some(to) = handed(b, &uses, &along, x.1, x.2, v, t[k], out) {
                    t[k] = to;
                }
                continue;
            }
            let mut mitre = None;
            if let [(d, o, _)] = others[..] {
                let apart: Vec<&F> = o.f.iter().filter(|f| !s.f.iter().any(|g| Arc::ptr_eq(f, g))).collect();
                if let [f] = apart[..] {
                    let inward = (f.normal(v.p).dot(out) < 0.0) == s.convex;
                    let c = d.dot(out);
                    if (inward && c > -0.5) || c > 0.97 {
                        mitre = Some(((d + out).normalize(), ((1.0 - c) / (1.0 + c)).sqrt()));
                    }
                }
            }
            let sec = along.section(t[k]).ok_or_else(fail)?;
            let l = sec.p[0].distance(sec.e).max(sec.p[1].distance(sec.e));
            let mut more = l * 0.05;
            if let Some((n, x)) = mitre {
                more = l * (x * 1.5 + 0.05);
                halves.push((v.p, n, (more + l) * 1.2));
            }
            for f in faces_at.get(&Arc::as_ptr(v)).into_iter().flatten().filter(|_| mitre.is_none()) {
                if Arc::ptr_eq(f, &s.f[0]) || Arc::ptr_eq(f, &s.f[1]) {
                    continue;
                }
                let n = f.normal(v.p);
                let c = n.dot(out);
                more = more.max((l * (1.0 - c * c).max(0.0).sqrt() / c.abs().max(0.05) + l * if matches!(f.s, Surf::Plane { .. }) { 0.1 } else { 1.0 }).min(12.0 * l));
                // It must stop there: at material if it is taken off, where
                // there is none if it is put on.
                if (c < -1e-6) == s.convex && c.abs() > 1e-6 {
                    trims.push((f.clone(), v.p, l));
                }
            }
            for t in trims.iter_mut().filter(|t| t.1 == v.p) {
                t.2 = (more + l) * 1.2;
            }
            let speed = s.e.c.eval(t[k])[1].length();
            t[k] += more / speed * if k == 0 { -1.0 } else { 1.0 };
        }
        if let Curve::Circle { .. } = s.e.c {
            // Not into itself.
            let over = (t[1] - t[0]) - TAU * 0.98;
            if over > 0.0 {
                t = [t[0] + over * 0.5, t[1] - over * 0.5];
            }
        }
        let mut x = tool(&along, t[0], t[1], false).ok_or_else(fail)?;
        for (f, end, room) in trims {
            // An edge that comes through that surface again further on is cut
            // off only here.
            let gone = |p: DVec3| if f.flip { f.s.sd(p) > 1e-6 } else { f.s.sd(p) < -1e-6 } == s.convex;
            let again = (1..16).map(|i| s.e.c.p(s.e.a + (s.e.b - s.e.a) * i as f64 / 16.0)).any(|p| p.distance(end) > room && gone(p) && f.s.foot(p).distance(p) > 1e-6);
            let near = if again { Bbox::of([end]).grow(room) } else { x.bbox() };
            if let Some(w) = behind(&f, &near) {
                let m = if again {
                    let here = make::block(near.lo, near.hi);
                    let w = combine(&here, &w, if s.convex { Op::Common } else { Op::Cut })?.body;
                    combine(&x, &w, Op::Cut)?.body
                } else {
                    combine(&x, &w, if s.convex { Op::Cut } else { Op::Common })?.body
                };
                // The part by the edge itself.
                let at = s.e.mid();
                x = m.solids().into_iter().min_by(|a, b| a.nearest(at).0.distance(at).total_cmp(&b.nearest(at).0.distance(at))).ok_or_else(fail)?;
            }
        }
        for (o, n, room) in halves {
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
    made.from = made.body.faces.iter().filter_map(|f| origin.get(&f.id).map(|o| [f.id, *o])).collect();
    Ok(made)
}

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
        // Off it, over this edge.
        let e = last.cos().map(|c| &c.e).min_by(|a, b| a.near(p).1.total_cmp(&b.near(p).1)).ok_or(())?;
        // Where the next face goes on smoothly the ball would have to follow.
        let next = seam(b, uses, e).ok_or(())?;
        if next.convex != s.convex {
            let w = if Arc::ptr_eq(&next.f[0], &last) { &next.f[1] } else { &next.f[0] };
            return if n.dot(w.normal(p)).abs() < 0.9 { Ok(vec![w.clone()]) } else { Err(()) };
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
