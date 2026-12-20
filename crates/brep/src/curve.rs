//! The curves edges lie on.

use crate::math::*;
use crate::nurbs::Spline;
use glam::DVec3;

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// `d` is a unit vector, so the parameter is a length.
    Line { o: DVec3, d: DVec3 },
    /// The parameter is the angle.
    Circle { f: Frame, r: f64 },
    Ellipse { f: Frame, a: f64, b: f64 },
    /// `r + dr t` from the axis, `rise t` along it: `t` is the angle.
    Helix { f: Frame, r: f64, dr: f64, rise: f64 },
    Spline(Spline),
}

/// How finely curves and surfaces are broken into straight pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fine {
    pub chord: f64,
    pub angle: f64,
    /// `chord` is a fraction of the size of each edge or face.
    pub relative: bool,
}

/// Points along a stretch of a curve: their parameters, where they are, and
/// how far apart neighbours are at most.
#[derive(Clone, Debug)]
pub struct Looked {
    pub t: Vec<f64>,
    pub p: Vec<DVec3>,
    pub longest: f64,
}

impl Curve {
    pub fn line(a: DVec3, b: DVec3) -> Option<(Curve, f64, f64)> {
        let l = a.distance(b);
        (l > 1e-9).then(|| (Curve::Line { o: a, d: (b - a) / l }, 0.0, l))
    }
    /// Point, first and second derivative.
    pub fn eval(&self, t: f64) -> [DVec3; 3] {
        match self {
            Curve::Line { o, d } => [*o + *d * t, *d, DVec3::ZERO],
            Curve::Circle { f, r } => {
                let (s, c) = t.sin_cos();
                let e = f.x * c + f.y * s;
                [f.o + e * *r, (f.y * c - f.x * s) * *r, -e * *r]
            }
            Curve::Ellipse { f, a, b } => {
                let (s, c) = t.sin_cos();
                let e = f.x * (c * a) + f.y * (s * b);
                [f.o + e, f.y * (c * b) - f.x * (s * a), -e]
            }
            Curve::Helix { f, r, dr, rise } => {
                let (s, c) = t.sin_cos();
                let (e, g, q) = (f.x * c + f.y * s, f.y * c - f.x * s, r + dr * t);
                [f.o + e * q + f.z * (rise * t), e * *dr + g * q + f.z * *rise, g * (2.0 * dr) - e * q]
            }
            Curve::Spline(s) => s.eval(t),
        }
    }
    pub fn p(&self, t: f64) -> DVec3 {
        match self {
            Curve::Line { o, d } => *o + *d * t,
            _ => self.eval(t)[0],
        }
    }
    /// Unit tangent.
    pub fn tangent(&self, t: f64) -> DVec3 {
        let e = self.eval(t);
        e[1].try_normalize().or_else(|| e[2].try_normalize()).unwrap_or(DVec3::ZERO)
    }
    pub fn period(&self) -> Option<f64> {
        match self {
            Curve::Circle { .. } | Curve::Ellipse { .. } => Some(TAU),
            Curve::Spline(s) => {
                let (a, b) = s.range();
                (s.cps[0].distance(*s.cps.last().unwrap()) < 1e-9).then_some(b - a)
            }
            _ => None,
        }
    }
    pub fn map(&self, t: &Tr) -> Curve {
        match self {
            Curve::Line { o, d } => Curve::Line { o: t.p(*o), d: t.d(*d) },
            Curve::Circle { f, r } => Curve::Circle { f: t.curve_frame(f), r: r * t.s },
            Curve::Ellipse { f, a, b } => Curve::Ellipse { f: t.curve_frame(f), a: a * t.s, b: b * t.s },
            Curve::Helix { f, r, dr, rise } => {
                let g = t.curve_frame(f);
                Curve::Helix { f: g, r: r * t.s, dr: dr * t.s, rise: rise * t.s * t.d(f.z).dot(g.z) }
            }
            Curve::Spline(s) => Curve::Spline(s.map(|p| t.p(p))),
        }
    }
    /// The parameters of `[a, b]` change with the scale for lines only.
    pub fn map_range(&self, t: &Tr, a: f64, b: f64) -> (f64, f64) {
        if let Curve::Line { .. } = self { (a * t.s, b * t.s) } else { (a, b) }
    }
    /// Parameters between which the curve bends by no more than a little.
    pub fn pieces(&self, a: f64, b: f64) -> Vec<f64> {
        let even = |n: usize| (0..=n).map(|i| if i == n { b } else { a + (b - a) * i as f64 / n as f64 }).collect::<Vec<_>>();
        match self {
            Curve::Line { .. } => vec![a, b],
            Curve::Circle { .. } | Curve::Ellipse { .. } | Curve::Helix { .. } => even((((b - a).abs() / (PI / 6.0)).ceil() as usize).max(2)),
            Curve::Spline(s) => {
                let each = if s.deg == 1 { 1 } else { 3.max(s.deg) };
                let mut v = vec![a];
                let k = s.breaks();
                for w in k.windows(2) {
                    for i in 0..each {
                        let t = w[0] + (w[1] - w[0]) * i as f64 / each as f64;
                        if t > a + 1e-12 && t < b - 1e-12 {
                            v.push(t);
                        }
                    }
                }
                v.push(b);
                v
            }
        }
    }
    pub fn bbox(&self, a: f64, b: f64) -> Bbox {
        match self {
            Curve::Line { .. } => Bbox::of([self.p(a), self.p(b)]),
            Curve::Circle { f, r } => self.round_box(f, *r, *r, a, b),
            Curve::Ellipse { f, a: p, b: q } => self.round_box(f, *p, *q, a, b),
            _ => {
                let t = self.pieces(a, b);
                let p: Vec<DVec3> = t.iter().map(|t| self.p(*t)).collect();
                // Between the samples it strays by a part of their distance.
                let sag = p.windows(2).map(|w| w[0].distance(w[1])).fold(0.0, f64::max) * 0.25;
                Bbox::of(p).grow(sag)
            }
        }
    }
    /// The box it fills, with nothing to spare.
    pub fn tight_bbox(&self, a: f64, b: f64) -> Bbox {
        let (Curve::Helix { .. } | Curve::Spline(_)) = self else { return self.bbox(a, b) };
        let t = self.pieces(a, b);
        let mut x = Bbox::of(t.iter().map(|t| self.p(*t)));
        for d in DVec3::AXES.into_iter().flat_map(|a| [a, -a]) {
            let h: Vec<f64> = t.iter().map(|t| self.p(*t).dot(d)).collect();
            let top = h.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let sag = h.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f64::max);
            for k in (0..t.len()).filter(|k| h[*k] > top - sag) {
                let m = least(t[k.saturating_sub(1)], t[(k + 1).min(t.len() - 1)], |t| -self.p(t).dot(d));
                x = x.with(self.p(m));
            }
        }
        x
    }
    fn round_box(&self, f: &Frame, p: f64, q: f64, a: f64, b: f64) -> Bbox {
        let mut x = Bbox::of([self.p(a), self.p(b)]);
        for i in 0..3 {
            let t = (f.y[i] * q).atan2(f.x[i] * p);
            for t in [t, t + PI] {
                let t = wrap(t, a, TAU);
                if t < b {
                    x = x.with(self.p(t));
                }
            }
        }
        x
    }
    /// The nearest parameter in `[a, b]`.
    pub fn nearest(&self, p: DVec3, a: f64, b: f64) -> f64 {
        let ends = |t: f64| {
            if t >= a && t <= b {
                return t;
            }
            if self.p(a).distance_squared(p) <= self.p(b).distance_squared(p) { a } else { b }
        };
        match self {
            Curve::Line { o, d } => (p - *o).dot(*d).clamp(a, b),
            Curve::Circle { f, .. } => {
                let d = p - f.o;
                let (x, y) = (d.dot(f.x), d.dot(f.y));
                // From the middle all of it is as near: where it starts, not
                // where the rounding points to. (Files remember the place of
                // a face with a hole in its middle by this.)
                if x.hypot(y) < 1e-7 {
                    return a;
                }
                let t = wrap(y.atan2(x), a, TAU);
                ends(if t > b && t - TAU >= a - 1e-12 { a } else { t })
            }
            _ => self.nearest_by(&self.looked(a, b), p),
        }
    }
    /// Points along a stretch of it, to begin projections from.
    pub fn looked(&self, a: f64, b: f64) -> Looked {
        let t = self.pieces(a, b);
        let p: Vec<DVec3> = t.iter().map(|t| self.p(*t)).collect();
        let longest = p.windows(2).map(|w| w[0].distance(w[1])).fold(0.0, f64::max);
        Looked { t, p, longest }
    }
    /// The same as `nearest`, over the stretch that was looked at.
    pub fn nearest_by(&self, l: &Looked, p: DVec3) -> f64 {
        let (Curve::Helix { .. } | Curve::Spline(_) | Curve::Ellipse { .. }) = self else { return self.nearest(p, l.t[0], *l.t.last().unwrap()) };
        let d = |i: usize| l.p[i].distance_squared(p);
        let (n, mut least) = (l.p.len(), (f64::INFINITY, 0));
        for i in 0..n {
            let d = d(i);
            if d < least.0 {
                least = (d, i);
            }
        }
        let go = |i: usize| {
            let t = self.nearest_from(p, l.t[i], l.t[i.saturating_sub(1)], l.t[(i + 1).min(n - 1)]);
            (self.p(t).distance_squared(p), t)
        };
        // The nearest of them, then the others that may lead nearer still.
        let mut best = go(least.1);
        let reach = (best.0.sqrt() + l.longest).powi(2);
        for i in 0..n {
            let x = d(i);
            if i == least.1 || x > reach || (i > 0 && d(i - 1) < x) || (i + 1 < n && d(i + 1) < x) {
                continue;
            }
            let e = go(i);
            if e.0 < best.0 || (e.0 == best.0 && e.1 < best.1) {
                best = e;
            }
        }
        best.1
    }
    /// Newton from `t`, held between `lo` and `hi`.
    pub fn nearest_from(&self, p: DVec3, mut t: f64, lo: f64, hi: f64) -> f64 {
        let mut e = self.eval(t);
        let mut d = e[0].distance_squared(p);
        for _ in 0..30 {
            let r = e[0] - p;
            let g = r.dot(e[1]);
            let h = e[1].dot(e[1]) + r.dot(e[2]);
            let h = if h > 1e-3 * e[1].dot(e[1]) { h } else { e[1].dot(e[1]).max(1e-300) };
            let mut s = -g / h;
            let mut moved = false;
            for _ in 0..20 {
                let n = (t + s).clamp(lo, hi);
                let ne = self.eval(n);
                let nd = ne[0].distance_squared(p);
                if nd <= d {
                    moved = (n - t).abs() > 1e-15 * (1.0 + t.abs());
                    (t, e, d) = (n, ne, nd);
                    break;
                }
                s *= 0.5;
            }
            if !moved {
                break;
            }
        }
        t
    }
    pub fn length(&self, a: f64, b: f64) -> f64 {
        match self {
            Curve::Line { .. } => b - a,
            Curve::Circle { r, .. } => r * (b - a),
            _ => self.pieces(a, b).windows(2).map(|w| GAUSS8.iter().map(|(x, g)| g * self.eval(w[0] + (w[1] - w[0]) * x)[1].length()).sum::<f64>() * (w[1] - w[0])).sum(),
        }
    }
    /// Parameters to draw it by, with both ends.
    pub fn sample(&self, a: f64, b: f64, fine: Fine) -> Vec<f64> {
        if let Curve::Line { .. } = self {
            return vec![a, b];
        }
        let angle = fine.angle.clamp(0.01, 1.0);
        let chord = if fine.relative { fine.chord * Bbox::of(self.pieces(a, b).iter().map(|t| self.p(*t))).size() / 3f64.sqrt() } else { fine.chord }.max(1e-7);
        if let Curve::Circle { r, .. } = self {
            let by_chord = 2.0 * (1.0 - (chord / r).min(1.0)).acos();
            let n = (((b - a) / angle.min(by_chord.max(0.01))) - 1e-9).ceil().max(2.0) as usize;
            // An even number: the middle of the arc is one of them.
            let n = n + n % 2;
            return (0..=n).map(|i| if i == n { b } else { a + (b - a) * i as f64 / n as f64 }).collect();
        }
        let mut v = vec![a];
        let ts = self.pieces(a, b);
        let at: Vec<(DVec3, DVec3)> = ts.iter().map(|t| (self.p(*t), self.tangent(*t))).collect();
        self.joined(&ts, &at, 0, ts.len() - 1, chord, angle, &mut v);
        v
    }
    /// As few pieces as will do, from those the curve is made of.
    #[allow(clippy::too_many_arguments)]
    fn joined(&self, ts: &[f64], at: &[(DVec3, DVec3)], i: usize, j: usize, chord: f64, angle: f64, v: &mut Vec<f64>) {
        if j == i + 1 {
            return self.halve(ts[i], ts[j], chord, angle, 0, v);
        }
        let (p, t) = at[i];
        let d = at[j].0 - p;
        let l = d.length_squared();
        let fits = l > 0.0
            && t.angle_between(at[j].1) < angle
            && at[i + 1..j].iter().all(|(q, u)| {
                let k = (*q - p).dot(d) / l;
                k > 0.0 && k < 1.0 && (*q - p - d * k).length() < chord && t.angle_between(*u) < angle
            });
        if fits {
            v.push(ts[j]);
            return;
        }
        let m = (i + j) / 2;
        self.joined(ts, at, i, m, chord, angle, v);
        self.joined(ts, at, m, j, chord, angle, v);
    }
    fn halve(&self, a: f64, b: f64, chord: f64, angle: f64, depth: u32, v: &mut Vec<f64>) {
        let m = 0.5 * (a + b);
        let (pa, pb, pm) = (self.p(a), self.p(b), self.p(m));
        let (ta, tb, tm) = (self.tangent(a), self.tangent(b), self.tangent(m));
        let sag = {
            let d = pb - pa;
            let l = d.length_squared();
            if l > 0.0 { (pm - pa - d * ((pm - pa).dot(d) / l)).length() } else { (pm - pa).length() }
        };
        if depth < 12 && (sag > chord || ta.angle_between(tb) > angle || ta.angle_between(tm) > angle * 0.75) && pa.distance(pb) > 1e-6 {
            self.halve(a, m, chord, angle, depth + 1, v);
            self.halve(m, b, chord, angle, depth + 1, v);
        } else {
            v.push(b);
        }
    }
    /// As a spline over the same stretch of the curve, though not with the
    /// same parameters between its ends.
    pub fn spline(&self, a: f64, b: f64) -> Spline {
        match self {
            Curve::Line { .. } => Spline { deg: 1, knots: vec![a, a, b, b], cps: vec![self.p(a), self.p(b)], w: vec![] },
            Curve::Circle { f, r } => arc(f, *r, *r, a, b),
            Curve::Ellipse { f, a: p, b: q } => arc(f, *p, *q, a, b),
            Curve::Helix { .. } => {
                let n = ((b - a).abs() / 0.1).ceil().max(2.0) as usize;
                let t: Vec<f64> = (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect();
                let e: Vec<[DVec3; 3]> = t.iter().map(|t| self.eval(*t)).collect();
                Spline::hermite(&t, &e.iter().map(|e| e[0]).collect::<Vec<_>>(), &e.iter().map(|e| e[1]).collect::<Vec<_>>())
            }
            Curve::Spline(s) => {
                let (lo, hi) = s.range();
                if (a - lo).abs() < 1e-12 && (b - hi).abs() < 1e-12 { s.clone() } else { s.part(a, b) }
            }
        }
    }
    /// Do two stretches of curve run together? Told by their ends and middle.
    pub fn same_path(&self, a: f64, b: f64, o: &Curve, oa: f64, ob: f64, tol: f64) -> bool {
        if let (Curve::Line { .. }, Curve::Line { .. }) = (self, o) {
            return true;
        }
        [0.5, 0.21, 0.77].iter().all(|k| {
            let p = self.p(a + (b - a) * k);
            o.p(o.nearest(p, oa, ob)).distance(p) < tol
        })
    }
}

/// A piece of an ellipse as a rational spline, its knots being angles.
pub fn arc(f: &Frame, p: f64, q: f64, a: f64, b: f64) -> Spline {
    let n = ((b - a) / (PI / 2.0) - 1e-9).ceil().max(1.0) as usize;
    let st = (b - a) / n as f64;
    let m = (st / 2.0).cos();
    let (mut knots, mut cps, mut w) = (vec![a; 3], vec![], vec![]);
    for i in 0..2 * n + 1 {
        let (s, c) = (a + st * 0.5 * i as f64).sin_cos();
        let k = if i % 2 == 0 { 1.0 } else { m };
        cps.push(f.o + f.x * (p * c / k) + f.y * (q * s / k));
        w.push(k);
        if i % 2 == 0 && i > 0 && i < 2 * n {
            knots.extend([a + st * (i / 2) as f64; 2]);
        }
    }
    knots.extend([b; 3]);
    Spline { deg: 2, knots, cps, w }
}
