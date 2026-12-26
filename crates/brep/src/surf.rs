//! The surfaces faces lie on.

use crate::math::*;
use crate::nurbs::{Sheet, Spline};
use glam::{DVec2, DVec3};

/// The normal of each is that of `u` crossed with `v`: along z for a plane,
/// outward for the round ones.
#[derive(Clone, Debug, PartialEq)]
pub enum Surf {
    Plane { f: Frame },
    /// `u` is the angle, `v` goes along the axis.
    Cylinder { f: Frame, r: f64 },
    /// Radius `r + k v` at `v` along the axis; only where that is not negative.
    Cone { f: Frame, r: f64, k: f64 },
    /// `u` is the longitude, `v` the latitude.
    Sphere { f: Frame, r: f64 },
    /// `u` goes round the axis, `v` round the tube. Where the tube is wider
    /// than its ring it meets itself on the axis: only what is outside then,
    /// between the two points there, as between the poles of a sphere. With
    /// `r` below zero it is the far side of the tube, past the axis: a shape
    /// like a lemon, between the same two points.
    Torus { f: Frame, r: f64, t: f64 },
    /// Shared: one may have many thousands of control points, and every
    /// piece of a face divided along it lies on it.
    Sheet(std::sync::Arc<Sheet>),
}

impl Surf {
    pub fn plane(o: DVec3, n: DVec3) -> Surf {
        Surf::Plane { f: Frame::new(o, n) }
    }
    /// `[S, Su, Sv]`
    pub fn eval(&self, u: f64, v: f64) -> [DVec3; 3] {
        match self {
            Surf::Plane { f } => [f.o + f.x * u + f.y * v, f.x, f.y],
            Surf::Sheet(s) => {
                let e = s.eval(u, v);
                [e[0], e[1], e[2]]
            }
            _ => {
                let (f, (s, c)) = (self.frame().unwrap(), u.sin_cos());
                let (e, g) = (f.x * c + f.y * s, f.y * c - f.x * s);
                match self {
                    Surf::Cylinder { r, .. } => [f.o + e * *r + f.z * v, g * *r, f.z],
                    Surf::Cone { r, k, .. } => {
                        let q = r + k * v;
                        [f.o + e * q + f.z * v, g * q, e * *k + f.z]
                    }
                    Surf::Sphere { r, .. } => {
                        let (sv, cv) = v.sin_cos();
                        [f.o + (e * cv + f.z * sv) * *r, g * (r * cv), (f.z * cv - e * sv) * *r]
                    }
                    Surf::Torus { r, t, .. } => {
                        let (sv, cv) = v.sin_cos();
                        [f.o + e * (r + t * cv) + f.z * (t * sv), g * (r + t * cv), (f.z * cv - e * sv) * *t]
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
    pub fn p(&self, u: f64, v: f64) -> DVec3 {
        self.eval(u, v)[0]
    }
    pub fn at(&self, q: DVec2) -> DVec3 {
        self.p(q.x, q.y)
    }
    pub fn frame(&self) -> Option<&Frame> {
        match self {
            Surf::Plane { f } | Surf::Cylinder { f, .. } | Surf::Cone { f, .. } | Surf::Sphere { f, .. } | Surf::Torus { f, .. } => Some(f),
            Surf::Sheet(_) => None,
        }
    }
    pub fn normal(&self, u: f64, v: f64) -> DVec3 {
        match self {
            Surf::Plane { f } => f.z,
            Surf::Cylinder { f, .. } => f.at(u),
            Surf::Cone { f, k, .. } => (f.at(u) - f.z * *k).normalize(),
            Surf::Sphere { f, .. } | Surf::Torus { f, .. } => {
                let (s, c) = v.sin_cos();
                f.at(u) * c + f.z * s
            }
            Surf::Sheet(s) => {
                let e = s.eval(u, v);
                let n = e[1].cross(e[2]);
                if n.length_squared() > 1e-20 * (e[1].length_squared() + e[2].length_squared()).powi(2) {
                    return n.normalize();
                }
                // At a pole: as just beside it.
                let [(a, b), (c, d)] = s.range();
                let (mu, mv) = (0.5 * (a + b), 0.5 * (c + d));
                let e = s.eval(u + (mu - u) * 1e-4, v + (mv - v) * 1e-4);
                e[1].cross(e[2]).normalize_or_zero()
            }
        }
    }
    /// The normal where a point of the surface is.
    pub fn normal_at(&self, p: DVec3) -> DVec3 {
        match self {
            Surf::Plane { f } => f.z,
            Surf::Sheet(_) => {
                let q = self.uv(p);
                self.normal(q.x, q.y)
            }
            _ => self.grad(p),
        }
    }
    /// The parameters of the nearest point.
    pub fn uv(&self, p: DVec3) -> DVec2 {
        match self {
            Surf::Plane { f } => {
                let d = p - f.o;
                DVec2::new(d.dot(f.x), d.dot(f.y))
            }
            Surf::Cylinder { f, .. } => DVec2::new(f.angle(p), (p - f.o).dot(f.z)),
            Surf::Cone { f, r, k } => {
                let q = f.local(p);
                let rho = q.x.hypot(q.y);
                // Foot on the line (r + k v, v).
                let v = ((rho - r) * k + q.z) / (1.0 + k * k);
                DVec2::new(f.angle(p), if r + k * v < 0.0 { -r / k } else { v })
            }
            Surf::Sphere { f, .. } => {
                let q = f.local(p);
                DVec2::new(f.angle(p), q.z.atan2(q.x.hypot(q.y)))
            }
            Surf::Torus { f, r, .. } => {
                let q = f.local(p);
                let v = q.z.atan2(q.x.hypot(q.y) - r);
                DVec2::new(f.angle(p), match self.waist() {
                    Some(w) => v.clamp(-w, w),
                    None => wrap(v, 0.0, TAU),
                })
            }
            Surf::Sheet(s) => s.nearest(p).into(),
        }
    }
    /// The same, near parameters already known.
    pub fn uv_near(&self, p: DVec3, to: DVec2) -> DVec2 {
        let mut q = match self {
            Surf::Sheet(s) => {
                let a: DVec2 = s.nearest_from(p, to.x, to.y).into();
                if self.at(a).distance(p) < 1e-5 { a } else { s.nearest(p).into() }
            }
            _ => self.uv(p),
        };
        if let Some(m) = self.period_u() {
            q.x = near(q.x, to.x, m);
        }
        if let Some(m) = self.period_v() {
            q.y = near(q.y, to.y, m);
        }
        q
    }
    /// How far a point is out of the surface (inside: negative). Never more
    /// than the true distance.
    pub fn sd(&self, p: DVec3) -> f64 {
        match self {
            Surf::Plane { f } => (p - f.o).dot(f.z),
            Surf::Cylinder { f, r } => {
                let q = f.local(p);
                q.x.hypot(q.y) - r
            }
            Surf::Cone { f, r, k } => {
                let q = f.local(p);
                (q.x.hypot(q.y) - r - k * q.z) / (1.0 + k * k).sqrt()
            }
            Surf::Sphere { f, r } => p.distance(f.o) - r,
            Surf::Torus { f, r, t } => {
                let q = f.local(p);
                (q.x.hypot(q.y) - r).hypot(q.z) - t
            }
            Surf::Sheet(s) => {
                let (u, v) = s.nearest(p);
                let d = p - s.eval(u, v)[0];
                let n = self.normal(u, v);
                if d.dot(n) < 0.0 { -d.length() } else { d.length() }
            }
        }
    }
    /// The way in which `sd` grows.
    pub fn grad(&self, p: DVec3) -> DVec3 {
        match self {
            Surf::Plane { f } => f.z,
            Surf::Sheet(_) => self.normal_at(p),
            _ => {
                let f = self.frame().unwrap();
                let d = p - f.o;
                let e = (d - f.z * d.dot(f.z)).try_normalize().unwrap_or(f.x);
                match self {
                    Surf::Cylinder { .. } => e,
                    Surf::Cone { k, .. } => (e - f.z * *k).normalize(),
                    Surf::Sphere { .. } => d.try_normalize().unwrap_or(f.z),
                    Surf::Torus { r, .. } => (d - e * *r).try_normalize().unwrap_or(f.z),
                    _ => unreachable!(),
                }
            }
        }
    }
    /// The nearest point of the surface.
    pub fn foot(&self, p: DVec3) -> DVec3 {
        match self {
            Surf::Sheet(_) | Surf::Cone { .. } => self.at(self.uv(p)),
            _ => p - self.grad(p) * self.sd(p),
        }
    }
    pub fn period_u(&self) -> Option<f64> {
        match self {
            Surf::Plane { .. } => None,
            Surf::Sheet(s) => s.closed_u.then(|| s.range()[0].1 - s.range()[0].0),
            _ => Some(TAU),
        }
    }
    pub fn period_v(&self) -> Option<f64> {
        match self {
            Surf::Torus { .. } => self.waist().is_none().then_some(TAU),
            Surf::Sheet(s) => s.closed_v.then(|| s.range()[1].1 - s.range()[1].0),
            _ => None,
        }
    }
    /// The angle round the tube at which a torus wider than its ring comes to
    /// its axis, up and down.
    pub fn waist(&self) -> Option<f64> {
        match self {
            Surf::Torus { r, t, .. } if *r < t - TOL => Some((-r / t).acos()),
            _ => None,
        }
    }
    /// The poles that end it below and above.
    pub fn ends(&self) -> (Option<f64>, Option<f64>) {
        let poles = self.poles();
        match self {
            Surf::Cone { k, .. } => if *k > 0.0 { (Some(poles[0]), None) } else { (None, Some(poles[0])) },
            Surf::Sheet(x) => {
                let find = |at: f64| poles.iter().copied().find(|v| *v == at);
                (find(x.range()[1].0), find(x.range()[1].1))
            }
            _ => (poles.first().copied(), poles.last().copied()),
        }
    }
    /// The values of `v` where all `u` are one point. (A surface that does not
    /// go round may have them too: three sides of it are left.)
    pub fn poles(&self) -> Vec<f64> {
        match self {
            Surf::Sphere { .. } => vec![-PI / 2.0, PI / 2.0],
            Surf::Cone { r, k, .. } => vec![-r / k],
            Surf::Sheet(s) => {
                let far = s.extent() * 1e-7;
                let mut v = vec![];
                for (j, at) in [(0, s.range()[1].0), (s.nv - 1, s.range()[1].1)] {
                    if (1..s.nu).all(|i| s.cps[i * s.nv + j].distance(s.cps[j]) < far) {
                        v.push(at);
                    }
                }
                v
            }
            Surf::Torus { .. } => self.waist().map_or(vec![], |w| vec![-w, w]),
            _ => vec![],
        }
    }
    /// Moved; with whether its normal now is on the other side.
    pub fn map(&self, t: &Tr) -> (Surf, bool) {
        let s = t.s;
        match self {
            Surf::Plane { f } => (Surf::Plane { f: t.surf_frame(f) }, false),
            Surf::Cylinder { f, r } => (Surf::Cylinder { f: t.surf_frame(f), r: r * s }, false),
            Surf::Cone { f, r, k } => (Surf::Cone { f: t.surf_frame(f), r: r * s, k: *k }, false),
            Surf::Sphere { f, r } => (Surf::Sphere { f: t.surf_frame(f), r: r * s }, false),
            Surf::Torus { f, r, t: q } => (Surf::Torus { f: t.surf_frame(f), r: r * s, t: q * s }, false),
            Surf::Sheet(x) => (Surf::Sheet(x.map(|p| t.p(p)).into()), t.mirrors()),
        }
    }
    /// Moved outward along its normals.
    pub fn offset(&self, d: f64) -> Option<Surf> {
        Some(match self {
            Surf::Plane { f } => Surf::Plane { f: Frame { o: f.o + f.z * d, ..*f } },
            Surf::Cylinder { f, r } => (r + d > TOL).then_some(Surf::Cylinder { f: *f, r: r + d })?,
            Surf::Cone { f, r, k } => Surf::Cone { f: *f, r: r + d * (1.0 + k * k).sqrt(), k: *k },
            Surf::Sphere { f, r } => (r + d > TOL).then_some(Surf::Sphere { f: *f, r: r + d })?,
            Surf::Torus { f, r, t } => (t + d > TOL && r + t + d > TOL).then_some(Surf::Torus { f: *f, r: *r, t: t + d })?,
            Surf::Sheet(s) => Surf::Sheet(offset_sheet(s, d)?.into()),
        })
    }
    /// One that goes on past the sides of a spline; others have no sides.
    pub fn longer(&self, by: f64) -> Surf {
        match self {
            Surf::Sheet(s) => Surf::Sheet(s.longer(by).into()),
            s => s.clone(),
        }
    }
    /// The same surface? `Some(true)` with the normals the same way. `at` are
    /// some places to look at, for splines.
    pub fn same(&self, o: &Surf, at: &[DVec3]) -> Option<bool> {
        let on = |p: DVec3, f: &Frame| {
            let d = p - f.o;
            (d - f.z * d.dot(f.z)).length()
        };
        // How far the place may be wrong for points as far off as those.
        let far = |f: &Frame| at.iter().map(|p| p.distance(f.o)).fold(1.0, f64::max);
        match (self, o) {
            (Surf::Plane { f }, Surf::Plane { f: g }) => {
                let l = far(f).max(far(g));
                let c = f.z.dot(g.z);
                let own = [f.o];
                let ok = f.z.cross(g.z).length() * l < ON && (if at.is_empty() { &own[..] } else { at }).iter().all(|p| (self.sd(*p) - o.sd(*p) * c.signum()).abs() < ON);
                ok.then_some(c > 0.0)
            }
            (Surf::Cylinder { f, r }, Surf::Cylinder { f: g, r: q }) => ((r - q).abs() < ON && f.z.cross(g.z).length() * far(f) < ON && on(g.o, f) < ON).then_some(true),
            (Surf::Sphere { f, r }, Surf::Sphere { f: g, r: q }) => ((r - q).abs() < ON && f.o.distance(g.o) < ON).then_some(true),
            (Surf::Torus { f, r, t }, Surf::Torus { f: g, r: a, t: b }) => ((r - a).abs() < ON && (t - b).abs() < ON && f.o.distance(g.o) < ON && f.z.cross(g.z).length() * r.abs() < ON).then_some(true),
            (Surf::Cone { f, r, k }, Surf::Cone { f: g, r: a, k: b }) => {
                let c = f.z.dot(g.z).signum();
                let (p, q) = (f.o - f.z * (r / k), g.o - g.z * (a / b));
                (p.distance(q) < ON * (1.0 + 1.0 / k.abs()) && (k * c - b).abs() * far(f) < ON && f.z.cross(g.z).length() * far(f) < ON).then_some(true)
            }
            (Surf::Sheet(a), Surf::Sheet(b)) => {
                if a == b {
                    return Some(true);
                }
                let ok = !at.is_empty() && at.iter().all(|p| self.foot(*p).distance(*p) < ON && o.foot(*p).distance(*p) < ON);
                ok.then(|| self.normal_at(at[0]).dot(o.normal_at(at[0])) > 0.0)
            }
            (Surf::Sheet(_), _) | (_, Surf::Sheet(_)) if !at.is_empty() => {
                // A spline that happens to be flat or round.
                at.iter().all(|p| self.foot(*p).distance(*p) < 1e-7 && o.foot(*p).distance(*p) < 1e-7 && self.normal_at(*p).cross(o.normal_at(*p)).length() < 1e-6).then(|| self.normal_at(at[0]).dot(o.normal_at(at[0])) > 0.0)
            }
            _ => None,
        }
    }
    /// The largest bend in each direction, as one over a radius, about a place.
    pub fn bend(&self, q: DVec2) -> [f64; 2] {
        match self {
            Surf::Plane { .. } => [0.0, 0.0],
            Surf::Cylinder { r, .. } => [1.0 / r, 0.0],
            Surf::Cone { r, k, .. } => [1.0 / ((r + k * q.y) * (1.0 + k * k).sqrt()).max(1e-9), 0.0],
            Surf::Sphere { r, .. } => [1.0 / r, 1.0 / r],
            Surf::Torus { r, t, .. } => [(q.y.cos() / (r + t * q.y.cos()).abs().max(1e-9)).abs(), 1.0 / t],
            Surf::Sheet(s) => {
                let e = s.eval(q.x, q.y);
                let n = e[1].cross(e[2]).normalize_or_zero();
                [(e[3].dot(n) / e[1].length_squared().max(1e-30)).abs(), (e[5].dot(n) / e[2].length_squared().max(1e-30)).abs()]
            }
        }
    }
    /// Breaks in the parameters, between which it is smooth.
    pub fn knots(&self) -> [Vec<f64>; 2] {
        match self {
            Surf::Sheet(s) => [crate::nurbs::breaks(s.du, &s.ku), crate::nurbs::breaks(s.dv, &s.kv)],
            _ => [vec![], vec![]],
        }
    }
    /// As a spline over a box of parameters.
    pub fn sheet(&self, u: (f64, f64), v: (f64, f64)) -> Sheet {
        let line = |a: DVec3, b: DVec3| Spline { deg: 1, knots: vec![v.0, v.0, v.1, v.1], cps: vec![a, b], w: vec![] };
        let (sp, axis) = match self {
            Surf::Sheet(s) => return Sheet::clone(s),
            Surf::Plane { .. } => {
                return Sheet::new(1, 1, vec![u.0, u.0, u.1, u.1], vec![v.0, v.0, v.1, v.1], vec![self.p(u.0, v.0), self.p(u.0, v.1), self.p(u.1, v.0), self.p(u.1, v.1)], vec![]);
            }
            Surf::Cylinder { f, .. } | Surf::Cone { f, .. } => (line(self.p(u.0, v.0), self.p(u.0, v.1)), f),
            Surf::Sphere { f, r } => (crate::curve::arc(&Frame { o: f.o, x: f.at(u.0), y: f.z, z: f.at(u.0).cross(f.z) }, *r, *r, v.0, v.1), f),
            Surf::Torus { f, r, t } => (crate::curve::arc(&Frame { o: f.o + f.at(u.0) * *r, x: f.at(u.0), y: f.z, z: f.at(u.0).cross(f.z) }, *t, *t, v.0, v.1), f),
        };
        let mut s = Sheet::revolved(&sp, axis.o, axis.z, u.1 - u.0);
        for k in &mut s.ku {
            *k += u.0;
        }
        s
    }
}

/// Is it so bent here that it folds over when moved along its normals?
pub fn folded(s: &Sheet, u: f64, v: f64, d: f64) -> bool {
    let [_, su, sv, suu, suv, svv] = s.eval(u, v);
    let m = su.cross(sv);
    let l = m.length();
    if l < 1e-10 * (su.length_squared() + sv.length_squared()) {
        return false;
    }
    let n = m / l;
    let flat = |x: DVec3| (x - n * x.dot(n)) / l;
    let (nu, nv) = (flat(suu.cross(sv) + su.cross(suv)), flat(suv.cross(sv) + su.cross(svv)));
    // Both bends count: two at once turn it the right way round again.
    let (a, b) = (su + nu * d, sv + nv * d);
    if a.cross(b).dot(n) <= 1e-3 * l {
        return true;
    }
    // Mean of the principal bends times the distance, past one.
    let tr = (nu.dot(su) * sv.dot(sv) - (nu.dot(sv) + nv.dot(su)) * su.dot(sv) + nv.dot(sv) * su.dot(su)) / (l * l);
    1.0 + 0.5 * d * tr <= 0.0
}

/// A spline surface at a distance from another: through points of it, taken
/// closely enough that it is off by very little.
fn offset_sheet(s: &std::sync::Arc<Sheet>, d: f64) -> Option<Sheet> {
    let me = Surf::Sheet(s.clone());
    let off = |us: &[f64], vs: &[f64]| -> Vec<DVec3> {
        let at = us.iter().flat_map(|u| vs.iter().map(move |v| (*u, *v)));
        let one = |(e, (u, v)): ([DVec3; 3], (f64, f64))| {
            let n = e[1].cross(e[2]);
            let n = if n.length_squared() > 1e-20 * (e[1].length_squared() + e[2].length_squared()).powi(2) { n.normalize() } else { me.normal(u, v) };
            e[0] + n * d
        };
        s.net(us, vs).into_iter().zip(at).map(one).collect()
    };
    // What is straight one way (a curve carried along) is so after it, where
    // the normal stays the same along each line: only the curve is fitted.
    if (s.dv == 1) != (s.du == 1) && let Some(x) = offset_straight(s, &off) {
        return Some(x);
    }
    // As close as it needs, where it needs it.
    let start = |k: Vec<f64>| -> Vec<f64> {
        let m = 12usize.div_ceil(k.len() - 1);
        let mut v: Vec<f64> = k.windows(2).flat_map(|w| (0..m).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / m as f64)).collect();
        v.push(*k.last().unwrap());
        v
    };
    let (mut us, mut vs) = (start(crate::nurbs::breaks(s.du, &s.ku)), start(crate::nurbs::breaks(s.dv, &s.kv)));
    loop {
        let out = through(&us, &vs, s.closed_u, s.closed_v, off(&us, &vs))?;
        // The farthest it is off. (Where it folds over there is nothing to be
        // close to.)
        let far = |us: &[f64], vs: &[f64]| {
            let at = us.iter().flat_map(|u| vs.iter().map(move |v| (*u, *v)));
            let all = out.net(us, vs).into_iter().zip(off(us, vs)).zip(at);
            all.fold(0.0f64, |m, ((p, q), (u, v))| { let x = p[0].distance(q); if x > m && (x < 5e-7 || !folded(s, u, v, d)) { x } else { m } })
        };
        let mid = |w: &[f64]| 0.5 * (w[0] + w[1]);
        let some = |t: &[f64], i: usize| t.iter().copied().skip(i % 3).step_by(3).collect::<Vec<f64>>();
        let long = |us: &[f64], vs: &[f64]| { let p = out.net(us, vs); let n = p.len() / 2; (0..n).map(|i| if us.len() == 2 { p[i][0].distance(p[i + n][0]) } else { p[2 * i][0].distance(p[2 * i + 1][0]) }).fold(0.0, f64::max) };
        let by_u: Vec<f64> = us.windows(2).enumerate().map(|(i, w)| { let v = some(&vs, i); kinked(far(&[mid(w)], &v), || long(w, &v)) }).collect();
        let by_v: Vec<f64> = vs.windows(2).enumerate().map(|(i, w)| { let u = some(&us, i); kinked(far(&u, &[mid(w)]), || long(&u, w)) }).collect();
        let all = by_u.iter().chain(&by_v).copied().fold(0.0, f64::max);
        if all < 2e-6 || us.len() * vs.len() > 40_000 {
            return (all < 1e-2).then_some(out);
        }
        us = closer(&us, &by_u);
        vs = closer(&vs, &by_v);
    }
}

/// The same of one that is straight one way, if it is so still.
fn offset_straight(s: &Sheet, off: &dyn Fn(&[f64], &[f64]) -> Vec<DVec3>) -> Option<Sheet> {
    let along_v = s.dv == 1;
    if if along_v { s.closed_v } else { s.closed_u } {
        return None;
    }
    let (bend, line) = (crate::nurbs::breaks(s.du, &s.ku), crate::nurbs::breaks(s.dv, &s.kv));
    let (bend, line) = if along_v { (bend, line) } else { (line, bend) };
    let at = |t: &[f64], l: &[f64]| -> Vec<Vec<DVec3>> {
        // (For each of the lines' ends, those along the curve.)
        let p = if along_v { off(t, l) } else { off(l, t) };
        (0..l.len()).map(|j| (0..t.len()).map(|i| if along_v { p[i * l.len() + j] } else { p[j * t.len() + i] }).collect()).collect()
    };
    let m = 12usize.div_ceil(bend.len() - 1);
    let mut ts: Vec<f64> = bend.windows(2).flat_map(|w| (0..m).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / m as f64)).collect();
    ts.push(*bend.last()?);
    // Is every line straight still, and gone through as evenly?
    for w in line.windows(2) {
        let q = at(&ts, &[w[0], 0.7 * w[0] + 0.3 * w[1], 0.5 * (w[0] + w[1]), w[1]]);
        let straight = |i: usize| q[1][i].distance(q[0][i].lerp(q[3][i], 0.3)).max(q[2][i].distance(q[0][i].lerp(q[3][i], 0.5))) < 1e-9 * (1.0 + q[0][i].distance(q[3][i]));
        if !(0..ts.len()).all(straight) {
            return None;
        }
    }
    let closed = if along_v { s.closed_u } else { s.closed_v };
    loop {
        let rows: Option<Vec<Spline>> = at(&ts, &line).into_iter().map(|mut p| {
            if closed {
                *p.last_mut()? = p[0];
            }
            Some(Spline::hermite(&ts, &p, &crate::nurbs::slopes(&ts, &p, if closed { crate::nurbs::End::Periodic } else { crate::nurbs::End::NotAKnot })?))
        }).collect();
        let rows = rows?;
        let mids: Vec<f64> = ts.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
        let mut by: Vec<f64> = at(&mids, &line).iter().zip(&rows).fold(vec![0.0f64; mids.len()], |mut by, (p, r)| {
            by.iter_mut().zip(p).zip(&mids).for_each(|((b, p), t)| *b = b.max(r.eval(*t)[0].distance(*p)));
            by
        });
        for (e, w) in by.iter_mut().zip(ts.windows(2)) {
            *e = kinked(*e, || rows.iter().map(|r| r.eval(w[0])[0].distance(r.eval(w[1])[0])).fold(0.0, f64::max));
        }
        if by.iter().copied().fold(0.0, f64::max) < 2e-6 {
            let (k, n) = (rows[0].knots.clone(), rows[0].cps.len());
            let mut l = vec![line[0]];
            l.extend(&line);
            l.push(*line.last()?);
            return Some(if along_v {
                Sheet::new(3, 1, k, l, (0..n).flat_map(|i| rows.iter().map(move |r| r.cps[i])).collect(), vec![])
            } else {
                Sheet::new(1, 3, l, k, rows.iter().flat_map(|r| r.cps.iter().copied()).collect(), vec![])
            });
        }
        // (Where it folds over it is for the other way.)
        if ts.len() > 5000 {
            return None;
        }
        ts = closer(&ts, &by);
    }
}

/// How far a piece this long is off, for whether to halve it. A surface with a
/// slight kink in it (other programs join their curves so) comes apart there
/// when it is moved: no number of pieces is close to that, and what was fitted
/// goes across it.
fn kinked(e: f64, long: impl Fn() -> f64) -> f64 {
    if (2e-6..1e-3).contains(&e) && long() * 1e-3 < e { 0.0 } else { e }
}

/// Halved where what was fitted through them is off, and nowhere much wider
/// than beside it.
fn closer(at: &[f64], off: &[f64]) -> Vec<f64> {
    let mut v = vec![at[0]];
    for (w, e) in at.windows(2).zip(off) {
        if *e > 1e-6 {
            v.push(0.5 * (w[0] + w[1]));
        }
        v.push(w[1]);
    }
    let mut i = 1;
    while i < v.len() {
        let w = v[i] - v[i - 1];
        let beside = [i.checked_sub(2).map(|k| v[k + 1] - v[k]), v.get(i + 1).map(|x| x - v[i])].into_iter().flatten().fold(f64::INFINITY, f64::min);
        if w > 4.5 * beside {
            v.insert(i, v[i - 1] + 0.5 * w);
            i = i.saturating_sub(1).max(1);
        } else {
            i += 1;
        }
    }
    v
}

/// The smooth (C2) surface through a grid of points at these parameters.
pub fn fitted(us: &[f64], vs: &[f64], closed_u: bool, closed_v: bool, f: &dyn Fn(f64, f64) -> DVec3) -> Option<Sheet> {
    through(us, vs, closed_u, closed_v, us.iter().flat_map(|u| vs.iter().map(|v| f(*u, *v))).collect())
}

/// The same, the points given: for each of `us` those of all `vs`.
pub(crate) fn through(us: &[f64], vs: &[f64], closed_u: bool, closed_v: bool, at: Vec<DVec3>) -> Option<Sheet> {
    let end = |c: bool| if c { crate::nurbs::End::Periodic } else { crate::nurbs::End::NotAKnot };
    let (mut rows, mut kv) = (vec![], vec![]);
    for (i, p) in at.chunks(vs.len()).enumerate() {
        if closed_u && i + 1 == us.len() {
            let first = std::rc::Rc::clone(&rows[0]);
            rows.push(first);
            break;
        }
        let mut p = p.to_vec();
        if closed_v {
            *p.last_mut()? = p[0];
        }
        let s = Spline::even(vs, &p, &crate::nurbs::slopes(vs, &p, end(closed_v))?);
        kv = s.knots;
        rows.push(std::rc::Rc::new(s.cps));
    }
    let nv = rows[0].len();
    let (mut cols, mut ku) = (vec![], vec![]);
    for j in 0..nv {
        let p: Vec<DVec3> = rows.iter().map(|r| r[j]).collect();
        let s = Spline::even(us, &p, &crate::nurbs::slopes(us, &p, end(closed_u))?);
        ku = s.knots;
        cols.push(s.cps);
    }
    let cps = (0..cols[0].len()).flat_map(|i| cols.iter().map(move |c| c[i])).collect::<Vec<_>>();
    Some(Sheet::new(3, 3, ku, kv, cps, vec![]))
}
