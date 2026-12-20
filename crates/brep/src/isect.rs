//! Where curves meet surfaces, and surfaces meet each other.

use crate::curve::Curve;
use crate::make::Piece;
use crate::math::*;
use crate::nurbs::Spline;
use crate::surf::Surf;
use glam::{DVec2, DVec3};

/// A surface followed from place to place: splines are looked up from where
/// the last point was.
pub struct Near<'a> {
    pub s: &'a Surf,
    q: Option<DVec2>,
    /// As far off as this, what is nearest downhill from there is taken for
    /// the nearest of all.
    trust: f64,
    /// The last point was beside the edge of it.
    beside: bool,
}

impl<'a> Near<'a> {
    pub fn new(s: &'a Surf) -> Self {
        Near { s, q: None, trust: 1e-4, beside: false }
    }
    /// How far out of it a point is, and the way out.
    pub fn sd(&mut self, p: DVec3) -> (f64, DVec3) {
        let Surf::Sheet(s) = self.s else { return (self.s.sd(p), self.s.grad(p)) };
        let first = self.q.is_none();
        let q = self.q.unwrap_or_else(|| s.nearest(p).into());
        let (u, v, e) = s.nearest_eval(p, q.x, q.y, 0.05);
        let mut q = DVec2::new(u, v);
        let mut d = p - e[0];
        let mut n = e[1].cross(e[2]).normalize_or_zero();
        if !first && d.length() > self.trust && !s.same_valley(p, u, v) {
            // It may have lost its way.
            let (a, b) = s.nearest(p);
            let (a, b) = s.nearest_in(p, a, b, 0.05);
            let e = p - s.eval(a, b)[0];
            if e.length() < d.length() * 0.999 {
                (q, d) = (DVec2::new(a, b), e);
                n = self.s.normal(a, b);
            }
        }
        self.q = Some(q);
        if n == DVec3::ZERO {
            n = self.s.normal(q.x, q.y);
        }
        let x = d.dot(n);
        // Beside the edge of it, the distance itself counts.
        self.beside = d.length() > x.abs() * 1.01 + 1e-9;
        (if self.beside { d.length() * if x < 0.0 { -1.0 } else { 1.0 } } else { x }, n)
    }
    /// Was the last point at the rim of a spline, or past it?
    fn at_rim(&self) -> bool {
        let (Surf::Sheet(s), Some(q)) = (self.s, self.q) else { return false };
        let [(u0, u1), (v0, v1)] = s.range();
        !s.closed_u && (q.x <= u0 || q.x >= u1) || !s.closed_v && (q.y <= v0 || q.y >= v1)
    }
    /// How much it bends where a point was looked up last.
    fn bend(&self, p: DVec3) -> f64 {
        match (self.s, self.q) {
            (Surf::Plane { .. }, _) => 0.0,
            (Surf::Sheet(_), Some(q)) => self.s.bend(q).into_iter().map(f64::abs).fold(0.0, f64::max),
            (s @ Surf::Cone { .. }, _) => s.bend(s.uv(p))[0],
            (s, _) => 1.0 / size_of(s),
        }
    }
}

fn size_of(s: &Surf) -> f64 {
    match s {
        Surf::Plane { .. } => f64::INFINITY,
        Surf::Cylinder { r, .. } | Surf::Sphere { r, .. } => *r,
        Surf::Cone { .. } => f64::INFINITY,
        Surf::Torus { t, .. } => *t,
        Surf::Sheet(s) => s.extent() * 0.1,
    }
}

pub struct Hits {
    pub t: Vec<f64>,
    /// The curve runs in the surface all the way.
    pub on: bool,
}

/// Where a stretch of curve meets a surface; touching counts within `tol`.
pub fn hits(c: &Curve, a: f64, b: f64, s: &Surf, tol: f64) -> Hits {
    let mut out = vec![];
    let on = (0..=8).all(|i| {
        let p = c.p(a + (b - a) * (i as f64 / 8.0));
        s.sd(p).abs() < tol
    });
    if on {
        return Hits { t: out, on: true };
    }
    if let (Curve::Line { o, d }, Surf::Plane { f }) = (c, s) {
        let k = d.dot(f.z);
        if k.abs() > 1e-12 {
            let t = (f.o - *o).dot(f.z) / k;
            let slack = tol / k.abs().max(1e-3);
            if t > a - slack && t < b + slack {
                out.push(t.clamp(a, b));
            }
        }
        return Hits { t: out, on: false };
    }
    let mut n = Near::new(s);
    let mut f = |t: f64| {
        let e = c.eval(t);
        let (d, g) = n.sd(e[0]);
        (d, g.dot(e[1]), e[1].length())
    };
    let size = size_of(s);
    let ts = c.pieces(a, b);
    let mut stack: Vec<(f64, (f64, f64, f64), f64, (f64, f64, f64), u32)> = vec![];
    let v: Vec<_> = ts.iter().map(|t| f(*t)).collect();
    for i in (0..ts.len() - 1).rev() {
        stack.push((ts[i], v[i], ts[i + 1], v[i + 1], 0));
    }
    while let Some((t0, f0, t1, f1, depth)) = stack.pop() {
        let h = t1 - t0;
        let l = f0.2.max(f1.2) * h * 1.2;
        let opposite = (f0.0 > 0.0) != (f1.0 > 0.0);
        if !opposite && f0.0.abs() + f1.0.abs() > l + 2.0 * tol {
            continue;
        }
        if l > 0.35 * size && depth < 24 || depth < 2 {
            let m = 0.5 * (t0 + t1);
            let fm = f(m);
            stack.push((m, fm, t1, f1, depth + 1));
            stack.push((t0, f0, m, fm, depth + 1));
            continue;
        }
        if f0.0.abs() <= 1e-13 {
            out.push(t0);
        }
        if f1.0.abs() <= 1e-13 {
            out.push(t1);
        }
        let g = std::cell::RefCell::new(&mut f);
        if opposite {
            let x = bisect(t0, t1, f0.0, |t| (g.borrow_mut())(t).0);
            // The near side may change far from it: then the sign jumps
            // without a crossing.
            let fx = (g.borrow_mut())(x);
            if fx.0.abs() < tol.max(1e-6) {
                out.push(x);
            } else {
                let w = (h * 1e-3).min(1e-6 / fx.2.max(1e-9));
                for (p, q) in [(x + w, t1), (t0, x - w)] {
                    if q - p > w && depth < 24 {
                        let fp = (g.borrow_mut())(p);
                        let fq = (g.borrow_mut())(q);
                        if (fp.0 > 0.0) == (fq.0 > 0.0) || fp.0.abs().min(fq.0.abs()) < l {
                            stack.push((p, fp, q, fq, depth.max(2) + 8));
                        }
                    }
                }
            }
            continue;
        }
        // Does it turn back toward the other end in between?
        let sg = if f0.0 + f1.0 >= 0.0 { 1.0 } else { -1.0 };
        if f0.1 * sg < 0.0 && f1.1 * sg > 0.0 {
            let m = bisect(t0, t1, f0.1, |t| (g.borrow_mut())(t).1);
            let fm = (g.borrow_mut())(m).0;
            if fm * sg < -1e-9 {
                // Through and back.
                let x = bisect(t0, m, f0.0, |t| (g.borrow_mut())(t).0);
                let y = bisect(m, t1, fm, |t| (g.borrow_mut())(t).0);
                let close = c.p(x).distance(c.p(y)) < 2.0 * tol;
                if close { out.push(m) } else { out.extend([x, y]) }
            } else if fm.abs() < tol {
                out.push(m);
            }
        }
    }
    // Ends that lie on it without the curve going through.
    for t in [a, b] {
        if f(t).0.abs() < tol {
            out.push(t);
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|x, y| c.p(*x).distance(c.p(*y)) < 1e-7);
    Hits { t: out, on: false }
}

/// Where surfaces meet: the curves, and points where those cross.
#[derive(Default, Debug)]
pub struct Meet {
    pub c: Vec<Piece>,
    pub nodes: Vec<DVec3>,
}

/// A profile about an axis, as `(radius, height)`.
#[derive(Clone, Copy, Debug)]
enum Prof {
    /// Through a point along a unit direction.
    Line(DVec2, DVec2),
    Ring(DVec2, f64),
}

fn profile(s: &Surf, o: DVec3, z: DVec3) -> Option<Prof> {
    let on = |f: &Frame| f.z.cross(z).length() < 1e-9 && {
        let d = f.o - o;
        (d - z * d.dot(z)).length() < 1e-7
    };
    let h = |p: DVec3| (p - o).dot(z);
    Some(match s {
        Surf::Plane { f } if f.z.cross(z).length() < 1e-9 => Prof::Line(DVec2::new(0.0, h(f.o)), DVec2::X),
        Surf::Cylinder { f, r } if on(f) => Prof::Line(DVec2::new(*r, 0.0), DVec2::Y),
        Surf::Cone { f, r, k } if on(f) => Prof::Line(DVec2::new(*r, h(f.o)), DVec2::new(k * f.z.dot(z).signum(), 1.0).normalize()),
        Surf::Sphere { f, r } if (f.o - o - z * h(f.o)).length() < 1e-7 => Prof::Ring(DVec2::new(0.0, h(f.o)), *r),
        Surf::Torus { f, r, t } if on(f) => Prof::Ring(DVec2::new(*r, h(f.o)), *t),
        _ => return None,
    })
}

/// Where two profiles cross (touching is left out).
fn profiles(a: Prof, b: Prof) -> Vec<DVec2> {
    const E: f64 = 1e-7;
    match (a, b) {
        (Prof::Line(p, d), Prof::Line(q, e)) => {
            let k = cross2(d, e);
            if k.abs() < 1e-9 { vec![] } else { vec![p + d * (cross2(q - p, e) / k)] }
        }
        (Prof::Line(p, d), Prof::Ring(o, r)) | (Prof::Ring(o, r), Prof::Line(p, d)) => {
            let t = (o - p).dot(d);
            let m = p + d * t;
            let q = r * r - m.distance_squared(o);
            if q <= E * r { vec![] } else { vec![m - d * q.sqrt(), m + d * q.sqrt()] }
        }
        (Prof::Ring(o, r), Prof::Ring(p, q)) => {
            let l = o.distance(p);
            if l < 1e-9 {
                return vec![];
            }
            let d = (p - o) / l;
            let x = (l * l + r * r - q * q) / (2.0 * l);
            let h = r * r - x * x;
            if h <= E * r { vec![] } else { vec![o + d * x + d.perp() * h.sqrt(), o + d * x - d.perp() * h.sqrt()] }
        }
    }
}

fn circle(o: DVec3, z: DVec3, x: DVec3, r: f64) -> Piece {
    Piece { c: Curve::Circle { f: Frame::with_x(o, z, x), r }, a: 0.0, b: TAU }
}

/// A line as far as it runs through a box.
fn clipped(o: DVec3, d: DVec3, b: &Bbox) -> Option<Piece> {
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-14 {
            if o[i] < b.lo[i] || o[i] > b.hi[i] {
                return None;
            }
        } else {
            let (x, y) = ((b.lo[i] - o[i]) / d[i], (b.hi[i] - o[i]) / d[i]);
            (t0, t1) = (t0.max(x.min(y)), t1.min(x.max(y)));
        }
    }
    (t1 - t0 > 1e-9).then(|| Piece { c: Curve::Line { o: o + d * t0, d }, a: 0.0, b: t1 - t0 })
}

fn axis(s: &Surf) -> Option<&Frame> {
    match s {
        Surf::Cylinder { f, .. } | Surf::Cone { f, .. } | Surf::Torus { f, .. } => Some(f),
        _ => None,
    }
}

/// `region`: where curves are wanted.
pub fn meet(s: &Surf, t: &Surf, region: &Bbox, spans: [(DVec2, DVec2); 2]) -> Meet {
    meet_but(s, t, region, spans, vec![], &[])
}

/// The same, but for where they are known to touch, given as points along it.
pub fn meet_but(s: &Surf, t: &Surf, region: &Bbox, spans: [(DVec2, DVec2); 2], known: Vec<Vec<DVec3>>, starts: &[DVec3]) -> Meet {
    if crate::many::stopped() {
        return Meet::default();
    }
    if let Some(c) = exact(s, t, region).or_else(|| exact(t, s, region)) {
        return c;
    }
    trace(s, t, region, spans, known, starts)
}

fn exact(s: &Surf, t: &Surf, region: &Bbox) -> Option<Meet> {
    let lines = |v: Vec<(DVec3, DVec3)>| Some(Meet { c: v.into_iter().filter_map(|(o, d)| clipped(o, d, region)).collect(), nodes: vec![] });
    let none = || Some(Meet::default());
    if let (Surf::Plane { f }, Surf::Plane { f: g }) = (s, t) {
        let d = f.z.cross(g.z);
        if d.length() < 1e-10 {
            return none();
        }
        // The point of the line nearest to the middle of things.
        let m = region.mid();
        let o = planes(&[f.z, g.z], &[(f.o - m).dot(f.z), (g.o - m).dot(g.z)])? + m;
        return lines(vec![(o, d.normalize())]);
    }
    // About one axis: circles.
    let ax = match (axis(s), axis(t), s, t) {
        (Some(f), _, _, _) | (None, Some(f), _, _) => Some((f.o, f.z, f.x)),
        (None, None, Surf::Sphere { f, .. }, Surf::Sphere { f: g, .. }) => {
            let d = g.o - f.o;
            if d.length() < 1e-9 {
                return none();
            }
            Some((f.o, d.normalize(), d.any_orthogonal_vector()))
        }
        (None, None, Surf::Plane { f }, Surf::Sphere { f: g, .. }) | (None, None, Surf::Sphere { f: g, .. }, Surf::Plane { f }) => Some((g.o, f.z, f.x)),
        _ => None,
    };
    if let Some((o, z, x)) = ax {
        if let (Some(a), Some(b)) = (profile(s, o, z), profile(t, o, z)) {
            return Some(Meet { c: profiles(a, b).into_iter().filter(|p| p.x > 1e-7).map(|p| circle(o + z * p.y, z, x, p.x)).collect(), nodes: vec![] });
        }
    }
    match (s, t) {
        (Surf::Plane { f }, Surf::Cylinder { f: g, r }) => {
            let c = f.z.dot(g.z);
            if c.abs() < 1e-10 {
                // Along the axis: two lines.
                let d = (f.o - g.o).dot(f.z);
                let h = r * r - d * d;
                if h <= 1e-7 * r {
                    return none();
                }
                let w = g.z.cross(f.z).normalize() * h.sqrt();
                return lines(vec![(g.o + f.z * d + w, g.z), (g.o + f.z * d - w, g.z)]);
            }
            let o = g.o + g.z * ((f.o - g.o).dot(f.z) / c);
            let y = g.z.cross(f.z).normalize();
            let x = y.cross(f.z);
            Some(Meet { c: vec![Piece { c: Curve::Ellipse { f: Frame { o, x, y, z: x.cross(y) }, a: r / c.abs(), b: *r }, a: 0.0, b: TAU }], nodes: vec![] })
        }
        (Surf::Plane { f }, Surf::Cone { f: g, r, k }) => {
            let tip = g.o - g.z * (r / k);
            let up = g.z * k.signum();
            let q = k.abs();
            let d = (f.o - tip).dot(f.z);
            let c = f.z.dot(up);
            let side = (f.z - up * c).try_normalize()?;
            let sn = (1.0 - c * c).max(0.0).sqrt();
            if d.abs() < 1e-8 {
                // Through the tip: where q (side . w) = -c/sn.
                let x = -c / (sn * q);
                if x.abs() >= 1.0 - 1e-12 {
                    return none();
                }
                let w = side.cross(up) * (1.0 - x * x).sqrt();
                let l = region.size() + tip.distance(region.mid());
                let v: Vec<Piece> = [side * x + w, side * x - w].iter().filter_map(|e| Curve::line(tip, tip + (up + *e * q).normalize() * l)).map(|(c, a, b)| Piece { c, a, b }).collect();
                return Some(Meet { c: v, nodes: vec![tip] });
            }
            // Heights where the plane passes the cone's outline on each side.
            let (p, m) = (c + sn * q, c - sn * q);
            if p * m <= 1e-9 {
                return None;
            }
            if d / p < 0.0 {
                return none();
            }
            let (h1, h2) = (d / p, d / m);
            let (a, b) = (tip + (up + side * q) * h1, tip + (up - side * q) * h2);
            let o = (a + b) * 0.5;
            let h = (o - tip).dot(up);
            let e = (o - tip).dot(side);
            let y = f.z.cross((a - b).normalize());
            let x = (a - b).normalize();
            Some(Meet { c: vec![Piece { c: Curve::Ellipse { f: Frame { o, x, y, z: f.z }, a: a.distance(b) * 0.5, b: (q * q * h * h - e * e).sqrt() }, a: 0.0, b: TAU }], nodes: vec![] })
        }
        (Surf::Plane { f }, ring @ Surf::Torus { f: g, r, t }) => {
            let t_is_wide = ring.waist();
            if f.z.dot(g.z).abs() < 1e-10 && (f.o - g.o).dot(f.z).abs() < 1e-8 {
                let e = g.z.cross(f.z).normalize();
                if let Some(w) = t_is_wide {
                    // Two arcs that meet on the axis.
                    let c = [e, -e].map(|e| Piece { c: Curve::Circle { f: Frame { o: g.o + e * *r, x: e, y: g.z, z: e.cross(g.z) }, r: *t }, a: -w, b: w });
                    return Some(Meet { c: c.into(), nodes: vec![g.o + g.z * (t * w.sin()), g.o - g.z * (t * w.sin())] });
                }
                return Some(Meet { c: [e, -e].iter().map(|e| circle(g.o + *e * *r, f.z, *e, *t)).collect(), nodes: vec![] });
            }
            None
        }
        (Surf::Cylinder { f, r }, Surf::Cylinder { f: g, r: q }) => {
            let d = g.o - f.o;
            if f.z.cross(g.z).length() < 1e-9 {
                let d = d - f.z * d.dot(f.z);
                let l = d.length();
                let x = (l * l + r * r - q * q) / (2.0 * l);
                let h = r * r - x * x;
                if h <= 1e-7 * r {
                    return none();
                }
                let (u, w) = (d / l, f.z.cross(d / l) * h.sqrt());
                return lines(vec![(f.o + u * x + w, f.z), (f.o + u * x - w, f.z)]);
            }
            let n = f.z.cross(g.z);
            if (r - q).abs() < 1e-8 && d.dot(n.normalize()).abs() < 1e-8 {
                // The axes cross and the radii are the same: two ellipses.
                let o = f.o + f.z * (d.cross(g.z).dot(n) / n.length_squared());
                let n = n.normalize();
                let c = [(f.z + g.z), (f.z - g.z)].map(|z| {
                    // Across half the angle between the axes.
                    let x = z.normalize();
                    let w = x.dot(f.z);
                    Piece { c: Curve::Ellipse { f: Frame { o, x, y: n, z: x.cross(n) }, a: r / (1.0 - w * w).sqrt(), b: *r }, a: 0.0, b: TAU }
                });
                return Some(Meet { c: c.into(), nodes: vec![o + n * *r, o - n * *r] });
            }
            None
        }
        _ => None,
    }
}

/// The same as `onto`, solved in the parameters of a spline from where the
/// last point was. `None` if that leads nowhere at once. Where they touch it
/// comes there only by halves: `rough` takes what is on both by a hair.
fn onto_sheet(a: &mut Near, b: &mut Near, p: DVec3, t: DVec3, rough: bool) -> Option<DVec3> {
    let (Surf::Sheet(s), Some(q)) = (a.s, a.q) else { return None };
    let [(u0, u1), (v0, v1)] = s.range();
    let (mut u, mut v) = (q.x, q.y);
    let (hu, hv) = ((u1 - u0) * 0.05, (v1 - v0) * 0.05);
    if t == DVec3::ZERO {
        (u, v) = s.nearest_in(p, u, v, 0.05);
    }
    a.beside = false;
    let mut last = f64::INFINITY;
    for _ in 0..12 {
        let [x, su, sv, ..] = s.eval(u, v);
        let (d, n) = b.sd(x);
        let (gu, gv) = (n.dot(su), n.dot(sv));
        let (du, dv) = if t == DVec3::ZERO {
            // The shortest way in the surface.
            let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
            let (x, y) = (g * gu - f * gv, e * gv - f * gu);
            let w = x * gu + y * gv;
            if w.abs() < 1e-8 * (e * g).max(1e-300) {
                return None;
            }
            (-d * x / w, -d * y / w)
        } else {
            let (tu, tv, k) = (t.dot(su), t.dot(sv), t.dot(x - p));
            let det = gu * tv - gv * tu;
            if det.abs() < 1e-6 * su.length() * sv.length() {
                return None;
            }
            ((-d * tv + k * gv) / det, (-k * gu + d * tu) / det)
        };
        u += du;
        v += dv;
        if (!s.closed_u && (u < u0 - hu || u > u1 + hu)) || (!s.closed_v && (v < v0 - hv || v > v1 + hv)) {
            // Past the end of it.
            a.beside = true;
            return None;
        }
        (u, v) = (if s.closed_u { wrap(u, u0, u1 - u0) } else { u }, if s.closed_v { wrap(v, v0, v1 - v0) } else { v });
        let step = (su * du + sv * dv).length();
        if step < 1e-11 || (rough && d.abs() < 1e-7 && step < 1e-3) {
            a.q = Some(DVec2::new(u, v));
            return Some(s.eval(u, v)[0]);
        }
        if step > last * 0.7 {
            return None;
        }
        last = step;
    }
    None
}

/// The point on both surfaces near `p`, held to the plane square to `t`.
fn onto(a: &mut Near, b: &mut Near, p: DVec3, t: DVec3) -> Option<DVec3> {
    let was = [a.q, b.q];
    if let Some(q) = onto_sheet(a, b, p, t, false) {
        return Some(q);
    }
    [a.q, b.q] = was;
    let mut q = p;
    for i in 0..30 {
        let ((d, n), (e, m)) = (a.sd(q), b.sd(q));
        let step = if t == DVec3::ZERO { planes(&[n, m], &[-d, -e])? } else { planes(&[n, m, t], &[-d, -e, -(q - p).dot(t)])? };
        q += step;
        if step.length() < 1e-11 || (i > 12 && step.length() < 1e-9) {
            return Some(q);
        }
    }
    (a.sd(q).0.abs() < 1e-8 && b.sd(q).0.abs() < 1e-8).then_some(q)
}

struct Walk<'a> {
    a: Near<'a>,
    b: Near<'a>,
    region: Bbox,
    big: f64,
}

struct Step {
    p: DVec3,
    t: DVec3,
}

enum Stop {
    Closed,
    Out,
    /// The surfaces touch there.
    Flat,
}

impl Walk<'_> {
    fn way(&mut self, p: DVec3) -> Option<DVec3> {
        let (n, m) = (self.a.sd(p).1, self.b.sd(p).1);
        let c = n.cross(m);
        (c.length() > 1e-5).then(|| c.normalize())
    }
    /// The place near `p` where the two touch, if they do.
    fn touch(&mut self, p: DVec3) -> Option<DVec3> {
        let mut q = p;
        for _ in 0..30 {
            let (d, n) = self.a.sd(q);
            q -= n * d;
            let n = self.a.sd(q).1;
            let (x, y) = n.any_orthonormal_pair();
            let mut off = |q: DVec3| {
                let (d, n) = self.a.sd(q);
                let r = q - n * d;
                let (n, m) = (self.a.sd(r).1, self.b.sd(r).1);
                let g = m * m.dot(n).signum() - n;
                (g.dot(x), g.dot(y))
            };
            let e = (self.big * 1e-5).max(1e-6);
            let (g, gx, gy) = (off(q), off(q + x * e), off(q + y * e));
            let (a, b, c, d) = ((gx.0 - g.0) / e, (gy.0 - g.0) / e, (gx.1 - g.1) / e, (gy.1 - g.1) / e);
            let det = a * d - b * c;
            if det.abs() < 1e-14 {
                return None;
            }
            let s = x * (-(g.0 * d - g.1 * b) / det) + y * (-(g.1 * a - g.0 * c) / det);
            let l = s.length();
            q += if l > self.big * 0.02 { s * (self.big * 0.02 / l) } else { s };
            if l < 1e-10 {
                break;
            }
        }
        let (d, n) = self.a.sd(q);
        q -= n * d;
        (self.b.sd(q).0.abs() < 1e-6 && q.distance(p) < self.big * 0.02).then_some(q)
    }
    /// The last step, to where the surfaces touch.
    fn to_touch(&mut self, v: &mut Vec<Step>) -> Option<DVec3> {
        let q = self.touch(v.last()?.p)?;
        // Not back over steps already taken.
        while v.len() > 1 && (q - v[v.len() - 1].p).dot(v[v.len() - 1].t) < 1e-7 {
            v.pop();
        }
        let l = v.last()?;
        let d = q - l.p;
        if d.length() > 1e-7 {
            let c = d.normalize();
            let t = (c * (2.0 * c.dot(l.t)) - l.t).normalize();
            v.push(Step { p: q, t });
        }
        Some(q)
    }
    /// From a point, as far as it goes.
    fn go(&mut self, start: DVec3, dir: f64) -> (Vec<Step>, Stop) {
        let Some(t0) = self.way(start).map(|t| t * dir) else { return (vec![], Stop::Flat) };
        let mut v = vec![Step { p: start, t: t0 }];
        let mut h = self.big * 0.05;
        let least = (self.big * 1e-7).max(1e-7);
        let mut run = 0.0;
        for _ in 0..20_000 {
            let (p, t) = (v.last().unwrap().p, v.last().unwrap().t);
            let mut made = None;
            // Where a spline ends, so does the curve: at its rim, not before.
            let mut ends = false;
            let past = self.a.at_rim() || self.b.at_rim();
            while h > if ends && past { self.big * 1e-4 } else { least } {
                let was = [self.a.q, self.b.q];
                let mut q = onto_sheet(&mut self.a, &mut self.b, p + t * h, t, false);
                if q.is_none() {
                    [self.a.q, self.b.q] = was;
                    ends = [&self.a, &self.b].iter().any(|n| n.beside && matches!(n.s, Surf::Sheet(_)));
                    // (With a spline a long step that is not found at once is
                    // sooner tried shorter.)
                    if !ends && h < self.big * 0.01 || !matches!(self.a.s, Surf::Sheet(_)) {
                        q = onto(&mut self.a, &mut self.b, p + t * h, t);
                    }
                }
                if let Some(q) = q.filter(|q| q.distance(p) < 2.0 * h) {
                    if let Some(u) = self.way(q).map(|u| u * dir) {
                        // The cubic between them must stay on both.
                        if u.dot(t) > 0.985 {
                            let l = q.distance(p) * (1.0 + (1.0 - u.dot(t)) / 12.0);
                            let m = (p + q) * 0.5 + (t - u) * (l / 8.0);
                            let (d, e) = (self.a.sd(m).0.abs(), self.b.sd(m).0.abs());
                            if d.max(e) < 2e-7 {
                                made = Some((q, u, d.max(e) < 2e-8 && u.dot(t) > 0.995));
                                break;
                            }
                        }
                    }
                }
                h *= 0.5;
            }
            let Some((q, u, more)) = made else {
                if ends {
                    return (v, Stop::Out);
                }
                // A touching point just ahead, most likely.
                return (v, Stop::Flat);
            };
            // Round to where it began?
            let l = q.distance(p);
            if run > 2.0 * l || v.len() > 3 {
                let s = &v[0];
                let k = (s.p - p).dot(t);
                if k > 0.0 && k <= l * 1.001 && (s.p - p - t * k).length() < 0.3 * l && s.t.dot(t) > 0.8 {
                    return (v, Stop::Closed);
                }
            }
            run += l;
            v.push(Step { p: q, t: u });
            if !self.region.has(q) {
                return (v, Stop::Out);
            }
            if more {
                h = (h * 1.6).min(self.big * 0.25);
            }
        }
        (v, Stop::Out)
    }
}

/// The place within `reach` of `p` where two surfaces touch, if they do.
pub fn touching(s: &Surf, t: &Surf, p: DVec3, reach: f64) -> Option<DVec3> {
    let mut w = Walk { a: Near::new(s), b: Near::new(t), region: Bbox::of([p]), big: reach * 50.0 };
    if w.a.sd(p).1.cross(w.b.sd(p).1).length() > 0.02 {
        return None;
    }
    w.touch(p)
}

/// Follow where two surfaces meet, from seeds found by halving the first
/// one's parameters wherever the second may be near.
fn trace(s: &Surf, t: &Surf, region: &Bbox, spans: [(DVec2, DVec2); 2], known: Vec<Vec<DVec3>>, starts: &[DVec3]) -> Meet {
    // The one to halve: a spline if there is one, not a plane if it can be.
    let rank = |s: &Surf| match s {
        Surf::Sheet(_) => 3,
        Surf::Torus { .. } => 2,
        Surf::Plane { .. } => 0,
        _ => 1,
    };
    let (s, t, span) = if rank(s) >= rank(t) { (s, t, spans[0]) } else { (t, s, spans[1]) };
    let big = region.size();
    let region = region.grow(big * 0.02 + 1e-4);
    let small = (big / 24.0).min(size_of(s) / 3.0).min(size_of(t) / 3.0).max(big / 400.0);
    let (mut lo, mut hi) = span;
    let w = hi - lo;
    // A little more than the face, so that curves reach its rim.
    if s.period_u().is_none_or(|m| w.x < m * 0.9) {
        (lo.x, hi.x) = (lo.x - w.x * 0.01, hi.x + w.x * 0.01);
    }
    if s.period_v().is_none_or(|m| w.y < m * 0.9) {
        (lo.y, hi.y) = (lo.y - w.y * 0.01, hi.y + w.y * 0.01);
    }
    let mut seeds = vec![];
    let mut nb = Near::new(t);
    let mut cells = vec![(lo, hi)];
    let mut count = 0;
    // A spline is only near to what it was made to touch, and crosses it here
    // and there all along. Where they lie so flat to each other it is that.
    const FLAT: f64 = 1.5e-3;
    let loose = rank(s) == 3;
    let mut flat: Vec<(DVec3, f64)> = vec![];
    let mut pair = (Near::new(s), Near::new(t));
    let halve = |cells: &mut Vec<(DVec2, DVec2)>, a: DVec2, b: DVec2, m: DVec2, along: bool| {
        if along {
            cells.push((a, DVec2::new(m.x, b.y)));
            cells.push((DVec2::new(m.x, a.y), b));
        } else {
            cells.push((a, DVec2::new(b.x, m.y)));
            cells.push((DVec2::new(a.x, m.y), b));
        }
    };
    while let Some((a, b)) = cells.pop() {
        count += 1;
        if count > 60_000 || (count % 64 == 0 && crate::many::stopped()) {
            break;
        }
        let m = (a + b) * 0.5;
        let [p, su, sv] = s.eval(m.x, m.y);
        let half = (b - a) * 0.5;
        let mut du = su.length() * half.x;
        let mut dv = sv.length() * half.y;
        for q in [a, b, DVec2::new(a.x, b.y), DVec2::new(b.x, a.y)] {
            let e = s.eval(q.x, q.y);
            du = du.max(e[1].length() * half.x);
            dv = dv.max(e[2].length() * half.y);
        }
        let r = (du + dv) * 1.1;
        if region.dist(p) > r {
            continue;
        }
        if let Surf::Sheet(t) = t && t.farther(p, r * 1.05) {
            continue;
        }
        let (d, nt) = nb.sd(p);
        if d.abs() > r {
            continue;
        }
        if r < small * 3.0 {
            let n = su.cross(sv).normalize_or_zero();
            let turn = [a, b, DVec2::new(a.x, b.y), DVec2::new(b.x, a.y)].map(|q| s.eval(q.x, q.y)).map(|e| e[1].cross(e[2]).normalize_or_zero().cross(n).length()).into_iter().fold(0.0, f64::max);
            let apart = n.cross(nt).length();
            // Side by side, and further from each other than they can make up
            // for in here.
            let bent = nb.bend(p) * 2.0 + 1.0 / size_of(t);
            if !nb.beside && n != DVec3::ZERO && d.abs() > r * (apart + (turn + r * bent) * 1.5) + 1e-5 {
                continue;
            }
            if r >= small {
                halve(&mut cells, a, b, m, du > dv);
                continue;
            }
            // Two curves may run side by side where the surfaces lie along
            // each other somewhere in between: finer there, for a while.
            if loose && apart < (turn + r / size_of(t)) * 1.5 {
                if flat.iter().any(|f| f.0.distance(p) < f.1 + r * 0.5) {
                    continue;
                }
                pair.0.q = Some(m);
                pair.1.q = nb.q;
                if let Some(q) = onto_sheet(&mut pair.0, &mut pair.1, p, DVec3::ZERO, true).filter(|q| q.distance(p) < r * 2.0) {
                    if pair.0.sd(q).1.cross(pair.1.sd(q).1).length() < FLAT {
                        flat.push((q, r * 0.5));
                        continue;
                    }
                }
            }
            let finer = r > small / 40.0 && count < 8_000 && apart < (turn + r / size_of(t)) * 1.5 && !known.iter().any(|v| v.windows(2).any(|w| seg_dist(p, w[0], w[1]) < r * 2.0));
            if !finer {
                seeds.push((p, r));
                continue;
            }
        }
        halve(&mut cells, a, b, m, du > dv);
    }
    // Last the points known to be on both: a curve too short to be met by the
    // others runs through them.
    let found = seeds.len();
    seeds.extend(starts.iter().map(|p| (*p, small)));
    let mut out = Meet::default();
    let mut walk = Walk { a: Near::new(s), b: Near::new(t), region, big };
    (walk.a.trust, walk.b.trust) = ((big * 0.01).max(1e-4), (big * 0.01).max(1e-4));
    // Those where the two surfaces touch.
    let ties: Vec<DVec3> = starts.iter().copied().filter(|p| walk.a.sd(*p).1.cross(walk.b.sd(*p).1).length() < 5e-3).collect();
    let given = known.len();
    let mut looks: Vec<std::cell::OnceCell<crate::curve::Looked>> = vec![];
    let mut done: Vec<Vec<DVec3>> = known;
    for (i, (p, r)) in seeds.into_iter().enumerate() {
        if i < found && flat.iter().any(|f| f.0.distance(p) < f.1) {
            continue;
        }
        if done.iter().take(if r < small / 4.0 { done.len() } else { given }).any(|v| v.windows(2).any(|w| seg_dist(p, w[0], w[1]) < r * 1.5)) {
            continue;
        }
        walk.a.q = None;
        walk.b.q = None;
        let Some(mut q) = onto(&mut walk.a, &mut walk.b, p, DVec3::ZERO) else { continue };
        // Beside a thin region: from there towards it.
        for _ in 0..4 {
            if region.has(q) || region.dist(q) > r {
                break;
            }
            let Some(n) = onto(&mut walk.a, &mut walk.b, q.clamp(region.lo, region.hi), DVec3::ZERO) else { break };
            q = n;
        }
        if q.distance(p) > 3.0 * r || !region.has(q) || walk.a.sd(q).0.abs() > 1e-7 || walk.b.sd(q).0.abs() > 1e-7 {
            continue;
        }
        if i < found && loose && walk.a.sd(q).1.cross(walk.b.sd(q).1).length() < FLAT {
            flat.push((q, r));
            continue;
        }
        // On one of those found already? (Near its polyline, and then on the
        // curve itself: another may run close beside it.)
        let on = |i: usize, v: &Vec<DVec3>| {
            v.windows(2).any(|w| seg_dist(q, w[0], w[1]) < w[0].distance(w[1]) * 0.06 + 1e-6)
                && i.checked_sub(given).is_none_or(|i| {
                    let c: &Piece = &out.c[i];
                    c.c.p(c.c.nearest_by(looks[i].get_or_init(|| c.c.looked(c.a, c.b)), q)).distance(q) < big * 1e-5 + 1e-6
                })
        };
        if done.iter().enumerate().any(|(i, v)| on(i, v)) {
            continue;
        }
        let (mut v, stop) = walk.go(q, 1.0);
        if v.is_empty() {
            continue;
        }
        let closed = matches!(stop, Stop::Closed);
        if closed {
            let s = Step { p: v[0].p, t: v[0].t };
            v.push(s);
        } else {
            if let Stop::Flat = stop {
                out.nodes.extend(walk.to_touch(&mut v));
            }
            let (mut w, stop) = walk.go(q, -1.0);
            if let Stop::Flat = stop {
                out.nodes.extend(walk.to_touch(&mut w));
            }
            let mut w: Vec<Step> = w.into_iter().skip(1).map(|s| Step { p: s.p, t: -s.t }).collect();
            w.reverse();
            w.append(&mut v);
            v = w;
        }
        if v.len() < 2 {
            continue;
        }
        for v in tied(v, &ties, big) {
            done.push(v.iter().map(|s| s.p).collect());
            out.c.push(through(&v));
            looks.push(Default::default());
        }
    }
    out
}

/// Two ways cross where two surfaces touch. Is one of the surfaces known only
/// nearly, they miss each other there: each comes near, turns, and leaves as
/// the other should. Such a path is cut at the point itself.
fn tied(v: Vec<Step>, ties: &[DVec3], big: f64) -> Vec<Vec<Step>> {
    let reach = (big * 0.02).min(2e-3);
    let turned = |c: DVec3, t: DVec3| (c * (2.0 * c.dot(t)) - t).normalize();
    for (at, q) in ties.iter().enumerate() {
        // Each cuts once: two close together would else take turns for ever.
        let ties = &ties[at + 1..];
        let n = v.len();
        if v[0].p.distance(*q) < 1e-7 || v[n - 1].p.distance(*q) < 1e-7 {
            continue;
        }
        let Some((i, d)) = v.windows(2).map(|w| seg_dist(*q, w[0].p, w[1].p)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        if d > reach {
            continue;
        }
        let room = (d * 4.0).max(1e-5);
        let mut left: Vec<Step> = vec![];
        let mut right: Vec<Step> = vec![];
        for (k, s) in v.into_iter().enumerate() {
            if k <= i { left.push(s) } else { right.push(s) }
        }
        while left.last().is_some_and(|s| s.p.distance(*q) < room) {
            left.pop();
        }
        let skip = right.iter().take_while(|s| s.p.distance(*q) < room).count();
        right.drain(..skip);
        let mut out = vec![];
        if let Some(l) = left.last() {
            let t = turned((*q - l.p).normalize(), l.t);
            left.push(Step { p: *q, t });
            out.extend(tied(left, ties, big));
        }
        if let Some(f) = right.first() {
            let t = turned((f.p - *q).normalize(), f.t);
            right.insert(0, Step { p: *q, t });
            out.extend(tied(right, ties, big));
        }
        return out;
    }
    vec![v]
}

fn seg_dist(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
    (a + d * t).distance(p)
}

fn through(v: &[Step]) -> Piece {
    let mut t = vec![0.0];
    for w in v.windows(2) {
        t.push(t.last().unwrap() + w[0].p.distance(w[1].p) * (1.0 + (1.0 - w[0].t.dot(w[1].t)) / 12.0));
    }
    let (p, d): (Vec<_>, Vec<_>) = v.iter().map(|s| (s.p, s.t)).unzip();
    let b = *t.last().unwrap();
    Piece { c: Curve::Spline(Spline::hermite(&t, &p, &d)), a: 0.0, b }
}
