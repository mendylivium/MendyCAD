//! Splines, rational or not: curves, and surfaces over a grid of control points.

use crate::math::*;
use glam::{DVec2, DVec3};

/// The span of a knot vector that `t` falls in.
pub fn span(deg: usize, knots: &[f64], t: f64) -> usize {
    let n = knots.len() - deg - 1;
    if t >= knots[n] {
        let mut i = n - 1;
        while i > deg && knots[i] >= knots[n] {
            i -= 1;
        }
        return i;
    }
    let (mut lo, mut hi) = (deg, n);
    while hi - lo > 1 {
        let m = (lo + hi) / 2;
        if t < knots[m] { hi = m } else { lo = m }
    }
    lo
}

pub const MAX: usize = 26;

/// The basis functions that are not zero in span `i`, with their first and
/// second derivatives. `M` is more than the degree.
pub fn basis<const M: usize>(deg: usize, knots: &[f64], i: usize, t: f64) -> [[f64; M]; 3] {
    // Those of one degree from those of the one below, and the same for
    // their derivatives; `low` keeps the last two degrees.
    let mut n = [0.0f64; M];
    n[0] = 1.0;
    let mut low = [[0.0f64; M]; 2];
    for q in 1..=deg {
        low = [low[1], n];
        let was = n;
        let mut s = 0.0;
        for k in 0..q {
            let (a, b) = (knots[i + 1 + k - q], knots[i + 1 + k]);
            let x = if b != a { was[k] / (b - a) } else { 0.0 };
            n[k] = s + (b - t) * x;
            s = (t - a) * x;
        }
        n[q] = s;
    }
    // The derivatives of those of degree `q`, from what is a degree lower.
    let slope = |q: usize, f: &[f64; M]| {
        let mut d = [0.0f64; M];
        for k in 0..q {
            let h = knots[i + 1 + k] - knots[i + 1 + k - q];
            let x = if h != 0.0 { f[k] * q as f64 / h } else { 0.0 };
            d[k] -= x;
            d[k + 1] += x;
        }
        d
    };
    let zero = [0.0f64; M];
    let d1 = if deg >= 1 { slope(deg, &low[1]) } else { zero };
    let d2 = if deg >= 2 { slope(deg, &slope(deg - 1, &low[0])) } else { zero };
    [n, d1, d2]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    pub deg: usize,
    pub knots: Vec<f64>,
    pub cps: Vec<DVec3>,
    /// Empty when not rational.
    pub w: Vec<f64>,
}

impl Spline {
    pub fn range(&self) -> (f64, f64) {
        (self.knots[self.deg], self.knots[self.cps.len()])
    }
    pub fn eval(&self, t: f64) -> [DVec3; 3] {
        let (a, b) = self.range();
        let t = t.clamp(a, b);
        let i = span(self.deg, &self.knots, t);
        // Little tables for what is usual.
        match self.deg {
            0..=3 => self.sum(i, &basis::<4>(self.deg, &self.knots, i, t)),
            4..=7 => self.sum(i, &basis::<8>(self.deg, &self.knots, i, t)),
            _ => self.sum(i, &basis::<MAX>(self.deg, &self.knots, i, t)),
        }
    }
    fn sum<const M: usize>(&self, i: usize, n: &[[f64; M]; 3]) -> [DVec3; 3] {
        let (mut p, mut w) = ([DVec3::ZERO; 3], [0.0; 3]);
        for j in 0..=self.deg {
            let c = i - self.deg + j;
            let wj = if self.w.is_empty() { 1.0 } else { self.w[c] };
            for d in 0..3 {
                p[d] += self.cps[c] * (wj * n[d][j]);
                w[d] += wj * n[d][j];
            }
        }
        if self.w.is_empty() {
            return p;
        }
        let c = p[0] / w[0];
        let c1 = (p[1] - c * w[1]) / w[0];
        [c, c1, (p[2] - c1 * (2.0 * w[1]) - c * w[2]) / w[0]]
    }
    /// The knots inside the range, each once, with the ends.
    pub fn breaks(&self) -> Vec<f64> {
        breaks(self.deg, &self.knots)
    }
    /// Piecewise cubic through points with the given derivatives.
    pub fn hermite(t: &[f64], p: &[DVec3], d: &[DVec3]) -> Spline {
        let n = t.len();
        let mut knots = vec![t[0]; 4];
        let mut cps = vec![p[0]];
        for i in 0..n - 1 {
            let h = (t[i + 1] - t[i]) / 3.0;
            cps.push(p[i] + d[i] * h);
            cps.push(p[i + 1] - d[i + 1] * h);
            if i + 2 < n {
                knots.extend([t[i + 1]; 2]);
            }
        }
        cps.push(p[n - 1]);
        knots.extend([t[n - 1]; 4]);
        Spline { deg: 3, knots, cps, w: vec![] }
    }
    /// The same where the derivatives are those of `slopes`, so that it bends
    /// evenly (C2): each knot once, and half the control points.
    pub fn even(t: &[f64], p: &[DVec3], d: &[DVec3]) -> Spline {
        let n = t.len();
        if n < 3 {
            return Spline::hermite(t, p, d);
        }
        let mut knots = vec![t[0]; 3];
        knots.extend(t);
        knots.extend([t[n - 1]; 3]);
        // How it bends at a point, by what is on either side.
        let bend = |i: usize| {
            let of = |j: usize, a: usize| { let h = t[j + 1] - t[j]; let s = (p[j + 1] - p[j]) * (6.0 / h); if a == j { (s - d[j] * 4.0 - d[j + 1] * 2.0) / h } else { (d[j] * 2.0 + d[j + 1] * 4.0 - s) / h } };
            if i == 0 { of(0, 0) } else if i == n - 1 { of(n - 2, n - 1) } else { (of(i - 1, i) + of(i, i)) * 0.5 }
        };
        let mut cps = vec![p[0]];
        for i in 0..n {
            let (a, c) = (t[i.saturating_sub(1)] - t[i], t[(i + 1).min(n - 1)] - t[i]);
            cps.push(p[i] + d[i] * ((a + c) / 3.0) + bend(i) * (a * c / 6.0));
        }
        cps.push(p[n - 1]);
        Spline { deg: 3, knots, cps, w: vec![] }
    }
    /// The cubic through points that bends evenly (C2), as chord lengths go.
    pub fn through(p: &[DVec3], end: End) -> Option<Spline> {
        let mut t = vec![0.0];
        let closed = matches!(end, End::Periodic);
        let mut p = p.to_vec();
        if closed {
            if p.len() < 3 || p[0].distance(*p.last()?) < 1e-9 {
                return None;
            }
            p.push(p[0]);
        }
        for w in p.windows(2) {
            let l = w[0].distance(w[1]);
            if l < 1e-9 {
                return None;
            }
            t.push(t.last()? + l);
        }
        let d = slopes(&t, &p, end)?;
        Some(Spline::hermite(&t, &p, &d))
    }
    pub fn map(&self, f: impl Fn(DVec3) -> DVec3) -> Spline {
        Spline { cps: self.cps.iter().map(|p| f(*p)).collect(), ..self.clone() }
    }
    /// The part between two parameters, with them as its ends.
    pub fn part(&self, a: f64, b: f64) -> Spline {
        // A hair beside a knot is that knot: a span that thin would be lost.
        let room = 1e-12 * self.knots.last().map_or(1.0, |k| k - self.knots[0]);
        let own = |t: f64| self.knots.iter().copied().filter(|k| (k - t).abs() < room).min_by(|x, y| (x - t).abs().total_cmp(&(y - t).abs())).unwrap_or(t);
        let (a, b) = (own(a), own(b));
        let mut s = self.clone();
        for t in [a, b] {
            s.insert(t, s.deg);
        }
        let (lo, hi) = s.range();
        let (p, n) = (s.deg, s.cps.len());
        let i0 = if a <= lo { 0 } else { s.knots.iter().position(|k| (*k - a).abs() < 1e-14 * (1.0 + a.abs())).unwrap_or(p).saturating_sub(1) };
        let i1 = if b >= hi { n - 1 } else { s.knots.iter().position(|k| (*k - b).abs() < 1e-14 * (1.0 + b.abs())).unwrap_or(n).saturating_sub(1) };
        let mut knots = vec![a.max(lo); p + 1];
        knots.extend(s.knots[p + 1..n].iter().filter(|k| **k > a + 1e-14 * (1.0 + a.abs()) && **k < b - 1e-14 * (1.0 + b.abs())));
        knots.extend(vec![b.min(hi); p + 1]);
        let cps = s.cps[i0..=i1].to_vec();
        let w = if s.w.is_empty() { vec![] } else { s.w[i0..=i1].to_vec() };
        if knots.len() != cps.len() + p + 1 {
            return self.clone();
        }
        Spline { deg: p, knots, cps, w }
    }
    /// The same curve over its range, beginning and ending at its first and
    /// last control point: a round one may have knots beyond both.
    pub fn held(&self) -> Spline {
        let mut s = self.clone();
        let p = s.deg;
        let (a, b) = s.range();
        let same = |x: f64, y: f64| (x - y).abs() < 1e-14 * (1.0 + y.abs());
        for t in [a, b] {
            while s.knots.iter().filter(|k| same(**k, t)).count() < p {
                // The last knot that is no more than `t`; there are some after it.
                let i = s.knots.iter().rposition(|k| *k <= t || same(*k, t)).unwrap_or(p);
                let h = |j: usize| { let w = s.w.get(j).copied().unwrap_or(1.0); (s.cps[j] * w, w) };
                let n = s.cps.len();
                let q: Vec<(DVec3, f64)> = (0..=n)
                    .map(|j| {
                        if j + p <= i {
                            return h(j);
                        }
                        if j > i {
                            return h(j - 1);
                        }
                        let al = ((t - s.knots[j]) / (s.knots[j + p] - s.knots[j])).clamp(0.0, 1.0);
                        if al <= 0.0 || j == n {
                            return h(j - 1);
                        }
                        if al >= 1.0 || j == 0 {
                            return h(j);
                        }
                        let (x, y) = (h(j - 1), h(j));
                        (x.0 + (y.0 - x.0) * al, x.1 + (y.1 - x.1) * al)
                    })
                    .collect();
                s.cps = q.iter().map(|x| x.0 / x.1).collect();
                if !s.w.is_empty() {
                    s.w = q.iter().map(|x| x.1).collect();
                }
                s.knots.insert(i + 1, t);
            }
        }
        let first = |t: f64| s.knots.iter().position(|k| same(*k, t)).unwrap().saturating_sub(1);
        let (i, j) = (first(a), first(b).min(s.cps.len() - 1));
        let mut knots = vec![a; p + 1];
        knots.extend(s.knots.iter().filter(|k| **k > a && **k < b && !same(**k, a) && !same(**k, b)));
        knots.extend(vec![b; p + 1]);
        Spline { deg: p, knots, cps: s.cps[i..=j].to_vec(), w: if s.w.is_empty() { vec![] } else { s.w[i..=j].to_vec() } }
    }
    /// Insert a knot until it is there `times` times.
    pub fn insert(&mut self, t: f64, times: usize) {
        let (a, b) = self.range();
        if t <= a + 1e-14 || t >= b - 1e-14 {
            return;
        }
        loop {
            let have = self.knots.iter().filter(|k| (**k - t).abs() < 1e-14 * (1.0 + t.abs())).count();
            if have >= times {
                return;
            }
            let (p, i) = (self.deg, span(self.deg, &self.knots, t));
            let rational = !self.w.is_empty();
            let h = |j: usize| (self.cps[j] * if rational { self.w[j] } else { 1.0 }, if rational { self.w[j] } else { 1.0 });
            let mut q = Vec::with_capacity(self.cps.len() + 1);
            for j in 0..=self.cps.len() {
                q.push(if j + p <= i {
                    h(j)
                } else if j > i - have.min(i) {
                    h(j - 1)
                } else {
                    let al = (t - self.knots[j]) / (self.knots[j + p] - self.knots[j]);
                    let (x, y) = (h(j), h(j - 1));
                    (x.0 * al + y.0 * (1.0 - al), x.1 * al + y.1 * (1.0 - al))
                });
            }
            self.knots.insert(i + 1, t);
            self.cps = q.iter().map(|c| c.0 / c.1).collect();
            if rational {
                self.w = q.iter().map(|c| c.1).collect();
            }
        }
    }
    /// This, and another that goes on from its end.
    pub fn then(&self, o: &Spline) -> Spline {
        let (p, n) = (self.deg, self.knots.len());
        let by = self.knots[n - 1] - o.knots[0];
        let mut s = self.clone();
        s.knots.truncate(n - 1);
        s.knots.extend(o.knots[p + 1..].iter().map(|k| k + by));
        s.cps.extend(&o.cps[1..]);
        s.w.extend(o.w.iter().skip(1));
        s
    }
    /// The same curve over the knots' range from 0 to 1.
    pub fn unit(&self) -> Spline {
        let (a, b) = self.range();
        Spline { knots: self.knots.iter().map(|k| ((k - a) / (b - a)).clamp(0.0, 1.0)).collect(), ..self.clone() }
    }
    /// The same curve with a higher degree.
    pub fn raised(&self, deg: usize) -> Spline {
        if deg <= self.deg {
            return self.clone();
        }
        let mut s = self.clone();
        let inner = s.breaks();
        let n = inner.len();
        for t in &inner[1..n - 1] {
            s.insert(*t, s.deg);
        }
        let p = s.deg;
        let h = |i: usize| (s.cps[i] * s.w.get(i).copied().unwrap_or(1.0)).extend(s.w.get(i).copied().unwrap_or(1.0));
        // Each piece as a Bezier curve, one degree more at a time.
        let mut out: Vec<glam::DVec4> = vec![];
        for j in 0..n - 1 {
            let mut c: Vec<glam::DVec4> = (0..=p).map(|i| h(j * p + i)).collect();
            while c.len() <= deg {
                let m = c.len();
                let mut d = vec![c[0]];
                for i in 1..m {
                    let k = i as f64 / m as f64;
                    d.push(c[i - 1] * k + c[i] * (1.0 - k));
                }
                d.push(c[m - 1]);
                c = d;
            }
            out.extend(&c[(j > 0) as usize..]);
        }
        let mut knots = vec![inner[0]; deg + 1];
        // Where it goes on smoothly the knot is there once less.
        let size = self.cps.iter().map(|c| c.length()).fold(1.0, f64::max);
        let mut gone = vec![];
        for j in 1..n - 1 {
            let i = j * deg;
            let (a, b) = (inner[j] - inner[j - 1], inner[j + 1] - inner[j]);
            let on = (out[i - 1] * b + out[i + 1] * a) / (a + b);
            let smooth = on.distance(out[i]) < 1e-12 * size;
            if smooth {
                gone.push(i);
            }
            knots.extend(vec![inner[j]; deg - smooth as usize]);
        }
        knots.extend(vec![inner[n - 1]; deg + 1]);
        let mut k = 0;
        out.retain(|_| {
            k += 1;
            gone.binary_search(&(k - 1)).is_err()
        });
        let w = if self.w.is_empty() { vec![] } else { out.iter().map(|c| c.w).collect() };
        Spline { deg, knots, cps: out.iter().map(|c| c.truncate() / c.w).collect(), w }
    }
    /// Curves made alike: the same degree and knots, from 0 to 1. Where that
    /// would take very many knots, those between the first and the last are
    /// only near what they were.
    pub fn alike(curves: &[Spline]) -> Vec<Spline> {
        let deg = curves.iter().map(|c| c.deg).max().unwrap_or(1);
        let mut v: Vec<Spline> = curves.iter().map(|c| c.unit().raised(deg)).collect();
        let last = v.len() - 1;
        let add = |knots: &mut Vec<(f64, usize)>, s: &Spline| {
            for t in &s.breaks() {
                let m = s.knots.iter().filter(|k| (**k - t).abs() < 1e-9).count();
                match knots.iter_mut().find(|k| (k.0 - t).abs() < 1e-9) {
                    Some(k) => k.1 = k.1.max(m),
                    None => knots.push((*t, m)),
                }
            }
        };
        let mut all = vec![];
        for s in &v {
            add(&mut all, s);
        }
        if all.len() > 40 && v.iter().all(|s| s.w.is_empty() && s.deg == 3) {
            let mut ends = vec![];
            add(&mut ends, &v[0]);
            add(&mut ends, &v[last]);
            ends.sort_by(|a, b| a.0.total_cmp(&b.0));
            let t: Vec<f64> = ends.iter().map(|k| k.0).collect();
            for s in &mut v[1..last] {
                // (A corner of its own stays.)
                let e: Vec<[DVec3; 3]> = t.iter().map(|t| s.eval(*t)).collect();
                *s = Spline::hermite(&t, &e.iter().map(|e| e[0]).collect::<Vec<_>>(), &e.iter().map(|e| e[1]).collect::<Vec<_>>());
            }
            all = ends;
            for s in &v[1..last] {
                add(&mut all, s);
            }
        }
        for s in &mut v {
            // Knots that are the same but for rounding are made the same.
            for k in &mut s.knots {
                if let Some(t) = all.iter().find(|t| (t.0 - *k).abs() < 1e-9) {
                    *k = t.0;
                }
            }
            for (t, m) in &all {
                s.insert(*t, *m);
            }
        }
        if v.iter().any(|s| !s.w.is_empty()) {
            for s in &mut v {
                if s.w.is_empty() {
                    s.w = vec![1.0; s.cps.len()];
                }
            }
        }
        v
    }
    /// Run the other way, over the same range.
    pub fn reversed(&self) -> Spline {
        let (a, b) = (self.knots[0], *self.knots.last().unwrap());
        Spline { deg: self.deg, knots: self.knots.iter().rev().map(|k| a + b - k).collect(), cps: self.cps.iter().rev().copied().collect(), w: self.w.iter().rev().copied().collect() }
    }
}

pub fn breaks(deg: usize, knots: &[f64]) -> Vec<f64> {
    let mut v: Vec<f64> = vec![];
    for k in &knots[deg..knots.len() - deg] {
        if v.last().is_none_or(|l| *k > l + 1e-13 * (1.0 + l.abs())) {
            v.push(*k);
        }
    }
    v
}

/// How a spline through points begins and ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Periodic,
    NotAKnot,
    Clamped(DVec3, DVec3),
}

/// The derivatives at the points of the C2 cubic through them. For
/// `Periodic` the last point is the first once more.
pub fn slopes(t: &[f64], p: &[DVec3], end: End) -> Option<Vec<DVec3>> {
    let n = p.len();
    if n < 2 {
        return None;
    }
    let h: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let s: Vec<DVec3> = (0..n - 1).map(|i| (p[i + 1] - p[i]) / h[i]).collect();
    if n == 2 {
        return Some(match end {
            End::Clamped(a, b) => vec![a, b],
            _ => vec![s[0]; 2],
        });
    }
    if let End::Periodic = end {
        // Cyclic: solved once for the load and once for the corner.
        let m = n - 1;
        let hm = |i: usize| h[(i + m - 1) % m];
        let (mut lo, mut di, mut up, mut b) = (vec![0.0; m], vec![0.0; m], vec![0.0; m], vec![DVec3::ZERO; m]);
        for i in 0..m {
            (lo[i], di[i], up[i]) = (h[i], 2.0 * (h[i] + hm(i)), hm(i));
            b[i] = (s[(i + m - 1) % m] * h[i] + s[i] * hm(i)) * 3.0;
        }
        let (al, be) = (up[m - 1], lo[0]);
        let g = -di[0];
        di[0] -= g;
        di[m - 1] -= al * be / g;
        let mut u = vec![DVec3::ZERO; m];
        u[0] = DVec3::X * g;
        u[m - 1] = DVec3::X * al;
        tridiagonal(&lo, &di, &up, &mut b);
        tridiagonal(&lo, &di, &up, &mut u);
        let den = 1.0 + u[0].x + be * u[m - 1].x / g;
        let f = (b[0] + b[m - 1] * (be / g)) / den;
        let mut d: Vec<DVec3> = (0..m).map(|i| b[i] - f * u[i].x).collect();
        d.push(d[0]);
        return Some(d);
    }
    let (mut lo, mut di, mut up, mut b) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![DVec3::ZERO; n]);
    for i in 1..n - 1 {
        (lo[i], di[i], up[i]) = (h[i], 2.0 * (h[i] + h[i - 1]), h[i - 1]);
        b[i] = (s[i - 1] * h[i] + s[i] * h[i - 1]) * 3.0;
    }
    match end {
        End::Clamped(a, z) => {
            (di[0], b[0]) = (1.0, a);
            (di[n - 1], b[n - 1]) = (1.0, z);
        }
        _ if n == 3 => {
            // One parabola through the three.
            let c = (s[1] - s[0]) / (h[0] + h[1]);
            let d = s[0] - c * h[0];
            return Some(vec![d, s[0] + c * h[0], s[1] + c * h[1]]);
        }
        _ => {
            let (a, c) = (h[0], h[1]);
            (di[0], up[0]) = (c, a + c);
            b[0] = (s[0] * ((a + 2.0 * (a + c)) * c) + s[1] * (a * a)) / (a + c);
            let (a, c) = (h[n - 2], h[n - 3]);
            (di[n - 1], lo[n - 1]) = (c, a + c);
            b[n - 1] = (s[n - 2] * ((a + 2.0 * (a + c)) * c) + s[n - 3] * (a * a)) / (a + c);
        }
    }
    tridiagonal(&lo, &di, &up, &mut b);
    Some(b)
}

/// A spline surface; `cps[i * nv + j]`.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub du: usize,
    pub dv: usize,
    pub ku: Vec<f64>,
    pub kv: Vec<f64>,
    pub nu: usize,
    pub nv: usize,
    pub cps: Vec<DVec3>,
    pub w: Vec<f64>,
    /// Does it close on itself, so that its parameter may go round?
    pub closed_u: bool,
    pub closed_v: bool,
    /// Points over it, to begin projections from.
    grid: std::sync::OnceLock<(Vec<f64>, Vec<f64>, Vec<DVec3>)>,
    /// The same by patches of it, so that far ones need no look.
    patches: std::sync::OnceLock<Vec<Patch>>,
    extent: std::sync::OnceLock<f64>,
    /// See `drawn`.
    drawn: std::sync::OnceLock<Option<(Spline, DVec3)>>,
}

/// Nodes `i.0..i.1` by `j.0..j.1` of the grid, the box they are in, and how
/// far apart neighbours are at most.
#[derive(Clone, Debug)]
struct Patch {
    i: (usize, usize),
    j: (usize, usize),
    b: Bbox,
    cell: f64,
}

impl PartialEq for Sheet {
    fn eq(&self, o: &Sheet) -> bool {
        self.du == o.du && self.dv == o.dv && self.ku == o.ku && self.kv == o.kv && self.cps == o.cps && self.w == o.w
    }
}

thread_local! {
    /// How often a nearest place on a spline surface was asked for.
    static ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// What something gives, and how often it asked for a nearest place on a
/// spline surface: that is what takes long, and is the same on every computer.
pub fn asked<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let was = ASKED.with(|a| a.get());
    let x = f();
    (x, ASKED.with(|a| a.get()) - was)
}

impl Sheet {
    pub fn new(du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, cps: Vec<DVec3>, w: Vec<f64>) -> Sheet {
        let (nu, nv) = (ku.len() - du - 1, kv.len() - dv - 1);
        debug_assert_eq!(nu * nv, cps.len());
        let mut s = Sheet { du, dv, ku, kv, nu, nv, cps, w, closed_u: false, closed_v: false, grid: Default::default(), patches: Default::default(), extent: Default::default(), drawn: Default::default() };
        let far = Bbox::of(s.cps.iter().copied()).size().max(1e-9) * 1e-7;
        s.closed_u = (0..nv).all(|j| s.cps[j].distance(s.cps[(nu - 1) * nv + j]) < far);
        s.closed_v = (0..nu).all(|i| s.cps[i * nv].distance(s.cps[i * nv + nv - 1]) < far);
        // Every point of a side together in one place is a pole, not a seam.
        s
    }
    /// Where it is drawn together within its sides: points that are all of a
    /// line across it (a bend as tight as its pipe, stretched). Every `u` is
    /// right there.
    pub fn pinched(&self) -> Vec<DVec3> {
        let far = self.extent() * 1e-9;
        (1..self.nv.max(1) - 1).filter(|j| (1..self.nu).all(|i| self.cps[i * self.nv + j].distance(self.cps[*j]) < far)).map(|j| self.cps[j]).collect()
    }
    pub fn range(&self) -> [(f64, f64); 2] {
        [(self.ku[self.du], self.ku[self.nu]), (self.kv[self.dv], self.kv[self.nv])]
    }
    pub fn into_range(&self, u: f64, v: f64) -> (f64, f64) {
        let [(a, b), (c, d)] = self.range();
        (if self.closed_u && (u < a || u > b) { wrap(u, a, b - a) } else { u }, if self.closed_v && (v < c || v > d) { wrap(v, c, d - c) } else { v })
    }
    /// `[S, Su, Sv, Suu, Suv, Svv]`; goes on straight beyond its sides.
    pub fn eval(&self, u: f64, v: f64) -> [DVec3; 6] {
        let (u, v) = self.into_range(u, v);
        let [(a, b), (c, d)] = self.range();
        let (cu, cv) = (u.clamp(a, b), v.clamp(c, d));
        let mut r = self.eval_in(cu, cv);
        let (eu, ev) = (u - cu, v - cv);
        if eu != 0.0 || ev != 0.0 {
            let [p, su, sv, suu, suv, svv] = r;
            r = [p + su * eu + sv * ev + suv * (eu * ev), su + suv * ev, sv + suv * eu, if eu != 0.0 { DVec3::ZERO } else { suu }, suv, if ev != 0.0 { DVec3::ZERO } else { svv }];
        }
        r
    }
    fn eval_in(&self, u: f64, v: f64) -> [DVec3; 6] {
        let (i, j) = (span(self.du, &self.ku, u), span(self.dv, &self.kv, v));
        match self.du.max(self.dv) {
            0..=3 => self.sum(i, j, &basis::<4>(self.du, &self.ku, i, u), &basis::<4>(self.dv, &self.kv, j, v)),
            4..=7 => self.sum(i, j, &basis::<8>(self.du, &self.ku, i, u), &basis::<8>(self.dv, &self.kv, j, v)),
            _ => self.sum(i, j, &basis::<MAX>(self.du, &self.ku, i, u), &basis::<MAX>(self.dv, &self.kv, j, v)),
        }
    }
    /// `[S, Su, Sv]` at every `u` with every `v`, all within its range: far
    /// quicker than one by one, as a row of control points serves them all.
    pub fn net(&self, us: &[f64], vs: &[f64]) -> Vec<[DVec3; 3]> {
        match self.du.max(self.dv) {
            0..=3 => self.net_in::<4>(us, vs),
            4..=7 => self.net_in::<8>(us, vs),
            _ => self.net_in::<MAX>(us, vs),
        }
    }
    fn net_in<const M: usize>(&self, us: &[f64], vs: &[f64]) -> Vec<[DVec3; 3]> {
        let at = |d: usize, k: &[f64], t: &[f64]| -> Vec<(usize, [[f64; M]; 3])> { t.iter().map(|t| { let i = span(d, k, *t); (i - d, basis::<M>(d, k, i, *t)) }).collect() };
        let (bu, bv) = (at(self.du, &self.ku, us), at(self.dv, &self.kv, vs));
        let (lo, hi) = (bv.iter().map(|b| b.0).min().unwrap_or(0), bv.iter().map(|b| b.0 + self.dv).max().unwrap_or(0));
        let plain = self.w.is_empty();
        let mut out = Vec::with_capacity(us.len() * vs.len());
        // The row at `u` and how it changes, with the weights in it.
        let mut row = vec![([DVec3::ZERO; 2], [0.0f64; 2]); hi - lo + 1];
        for (i, n) in &bu {
            row.iter_mut().for_each(|r| *r = Default::default());
            for a in 0..=self.du {
                let o = (i + a) * self.nv + lo;
                for (b, r) in row.iter_mut().enumerate() {
                    let w = if plain { 1.0 } else { self.w[o + b] };
                    for d in 0..2 {
                        let x = n[d][a] * w;
                        r.0[d] += self.cps[o + b] * x;
                        r.1[d] += x;
                    }
                }
            }
            for (j, m) in &bv {
                let (mut p, mut w) = ([DVec3::ZERO; 3], [0.0; 3]);
                for (b, r) in row[j - lo..=j - lo + self.dv].iter().enumerate() {
                    for (k, (x, y)) in [(0, 0), (1, 0), (0, 1)].into_iter().enumerate() {
                        p[k] += r.0[x] * m[y][b];
                        w[k] += r.1[x] * m[y][b];
                    }
                }
                if !plain {
                    p[0] /= w[0];
                    p[1] = (p[1] - p[0] * w[1]) / w[0];
                    p[2] = (p[2] - p[0] * w[2]) / w[0];
                }
                out.push(p);
            }
        }
        out
    }
    fn sum<const M: usize>(&self, i: usize, j: usize, nu: &[[f64; M]; 3], nv: &[[f64; M]; 3]) -> [DVec3; 6] {
        const D: [(usize, usize); 6] = [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)];
        let (mut p, mut w) = ([DVec3::ZERO; 6], [0.0; 6]);
        for a in 0..=self.du {
            let row = (i - self.du + a) * self.nv + j - self.dv;
            let (mut q, mut qw) = ([DVec3::ZERO; 3], [0.0; 3]);
            for b in 0..=self.dv {
                let wt = if self.w.is_empty() { 1.0 } else { self.w[row + b] };
                for d in 0..3 {
                    q[d] += self.cps[row + b] * (wt * nv[d][b]);
                    qw[d] += wt * nv[d][b];
                }
            }
            for (k, (x, y)) in D.iter().enumerate() {
                p[k] += q[*y] * nu[*x][a];
                w[k] += qw[*y] * nu[*x][a];
            }
        }
        if self.w.is_empty() {
            return p;
        }
        let s = p[0] / w[0];
        let su = (p[1] - s * w[1]) / w[0];
        let sv = (p[2] - s * w[2]) / w[0];
        [s, su, sv, (p[3] - su * (2.0 * w[1]) - s * w[3]) / w[0], (p[4] - sv * w[1] - su * w[2] - s * w[4]) / w[0], (p[5] - sv * (2.0 * w[2]) - s * w[5]) / w[0]]
    }
    pub fn map(&self, f: impl Fn(DVec3) -> DVec3) -> Sheet {
        Sheet { cps: self.cps.iter().map(|p| f(*p)).collect(), grid: Default::default(), patches: Default::default(), extent: Default::default(), drawn: Default::default(), ..self.clone() }
    }
    /// Parameters to look at: some in every span.
    pub fn steps(deg: usize, knots: &[f64]) -> Vec<f64> {
        let b = breaks(deg, knots);
        let each = if deg == 1 { 1 } else { (24 / (b.len() - 1)).clamp(2, 12) };
        let mut v: Vec<f64> = b.windows(2).flat_map(|w| (0..each).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / each as f64)).collect();
        v.push(*b.last().unwrap());
        if v.len() < 5 {
            let (a, b) = (v[0], *v.last().unwrap());
            v = (0..=4).map(|i| a + (b - a) * i as f64 / 4.0).collect();
        }
        v
    }
    pub fn grid(&self) -> &(Vec<f64>, Vec<f64>, Vec<DVec3>) {
        self.grid.get_or_init(|| {
            let (mut us, mut vs) = (Self::steps(self.du, &self.ku), Self::steps(self.dv, &self.kv));
            let tiny = self.extent() * 1e-9;
            // Toward a side that is all one point the valleys run together.
            for along_u in [true, false] {
                for end in [false, true] {
                    let (x, other) = if along_u { (&us, &vs) } else { (&vs, &us) };
                    let t = if end { x[x.len() - 1] } else { x[0] };
                    let row: Vec<DVec3> = if along_u { self.net(&[t], other) } else { self.net(other, &[t]) }.into_iter().map(|p| p[0]).collect();
                    if row.iter().any(|p| p.distance(row[0]) > tiny) {
                        continue;
                    }
                    let n = x.len();
                    let (a, b, c) = if end { (x[n - 1], x[n - 2], x[n - 3]) } else { (x[0], x[1], x[2]) };
                    let x = if along_u { &mut us } else { &mut vs };
                    x.extend([0.125, 0.25, 0.5, 0.75].map(|k| a + (b - a) * k));
                    x.push(0.5 * (b + c));
                    x.sort_by(f64::total_cmp);
                }
            }
            let mut pts: Vec<DVec3> = self.net(&us, &vs).into_iter().map(|p| p[0]).collect();
            let small = self.extent() * 0.01;
            // Closer together where it bends much from one to the next: a
            // valley could lie unseen between them.
            for _ in 0..3 {
                let (n, m) = (us.len(), vs.len());
                if n.max(m) > 150 {
                    break;
                }
                let bent = |a: DVec3, b: DVec3, c: DVec3| a.distance(c) > small && (b - a).dot(c - b) < 0.8 * a.distance(b) * b.distance(c);
                let more = |x: &[f64], other: usize, at: &dyn Fn(usize, usize) -> DVec3| {
                    let mut cut = vec![false; x.len()];
                    for i in 1..x.len() - 1 {
                        if (0..other).any(|j| bent(at(i - 1, j), at(i, j), at(i + 1, j))) {
                            (cut[i - 1], cut[i]) = (true, true);
                        }
                    }
                    let mut v = vec![];
                    for (i, t) in x.iter().enumerate() {
                        v.push(*t);
                        if cut[i] {
                            v.push(0.5 * (t + x[i + 1]));
                        }
                    }
                    v
                };
                let nu = more(&us, m, &|i, j| pts[i * m + j]);
                let nv = more(&vs, n, &|j, i| pts[i * m + j]);
                if nu.len() == n && nv.len() == m {
                    break;
                }
                (us, vs) = (nu, nv);
                pts = self.net(&us, &vs).into_iter().map(|p| p[0]).collect();
            }
            (us, vs, pts)
        })
    }
    /// The size of the box its control points are in.
    pub fn extent(&self) -> f64 {
        *self.extent.get_or_init(|| Bbox::of(self.cps.iter().copied()).size())
    }
    /// A box that holds all of it over a span of its parameters.
    pub fn over(&self, lo: DVec2, hi: DVec2) -> Bbox {
        // It stays within the control points of its pieces...
        let part = |d: usize, k: &[f64], a: f64, b: f64| (span(d, k, a) - d, span(d, k, b));
        let ((i0, i1), (j0, j1)) = (part(self.du, &self.ku, lo.x, hi.x), part(self.dv, &self.kv, lo.y, hi.y));
        let held = Bbox::of((i0..=i1).flat_map(|i| self.cps[i * self.nv + j0..=i * self.nv + j1].iter().copied()));
        // ... and no farther from the points over it than those are apart.
        let (us, vs, pts) = self.grid();
        let part = |k: &[f64], a: f64, b: f64| (k.partition_point(|x| *x <= a).saturating_sub(1), k.partition_point(|x| *x < b).min(k.len() - 1));
        let ((i0, i1), (j0, j1)) = (part(us, lo.x, hi.x), part(vs, lo.y, hi.y));
        let at = |i: usize, j: usize| pts[i * vs.len() + j];
        let (mut near, mut cell) = (Bbox::EMPTY, 0.0f64);
        for i in i0..=i1 {
            for j in j0..=j1 {
                near = near.with(at(i, j));
                if i > i0 {
                    cell = cell.max(at(i, j).distance(at(i - 1, j)));
                }
                if j > j0 {
                    cell = cell.max(at(i, j).distance(at(i, j - 1)));
                }
            }
        }
        held.meet(near.grow(cell))
    }
    fn patches(&self) -> &Vec<Patch> {
        self.patches.get_or_init(|| {
            const N: usize = 8;
            let (us, vs, pts) = self.grid();
            let (n, m) = (us.len(), vs.len());
            let at = |i: usize, j: usize| pts[i * m + j];
            let mut out = vec![];
            for i in (0..n).step_by(N) {
                for j in (0..m).step_by(N) {
                    let (i, j) = ((i, (i + N).min(n)), (j, (j + N).min(m)));
                    let nodes = || (i.0..i.1).flat_map(move |a| (j.0..j.1).map(move |b| (a, b)));
                    let mut cell: f64 = 0.0;
                    for (a, b) in nodes() {
                        let p = at(a, b);
                        for (c, d) in [(a.saturating_sub(1), b), ((a + 1).min(n - 1), b), (a, b.saturating_sub(1)), (a, (b + 1).min(m - 1))] {
                            cell = cell.max(p.distance(at(c, d)));
                        }
                    }
                    out.push(Patch { i, j, b: Bbox::of(nodes().map(|(a, b)| at(a, b))), cell });
                }
            }
            out
        })
    }
    /// Is all of it farther from a point than this? (No: perhaps not.)
    pub fn farther(&self, p: DVec3, r: f64) -> bool {
        self.patches().iter().all(|x| p.distance(p.clamp(x.b.lo, x.b.hi)) > r + x.cell)
    }
    /// The node of the grid nearest to a point, and how far (squared).
    fn deepest(&self, p: DVec3) -> (f64, usize, usize) {
        let pts = &self.grid().2;
        let m = self.grid().1.len();
        let patches = self.patches();
        let far = |x: &Patch| p.distance_squared(p.clamp(x.b.lo, x.b.hi));
        let first = patches.iter().map(far).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0);
        let mut deep = (f64::INFINITY, 0, 0);
        for x in std::iter::once(&patches[first]).chain(patches) {
            if far(x) > deep.0 {
                continue;
            }
            for i in x.i.0..x.i.1 {
                for j in x.j.0..x.j.1 {
                    let d = pts[i * m + j].distance_squared(p);
                    if d < deep.0 {
                        deep = (d, i, j);
                    }
                }
            }
        }
        deep
    }
    /// Is the node nearest to `p` one of those round these parameters? Then
    /// what is nearest to `p` near them is so in all.
    pub fn same_valley(&self, p: DVec3, u: f64, v: f64) -> bool {
        let (us, vs, _) = self.grid();
        let (_, i, j) = self.deepest(p);
        let by = |x: &[f64], i: usize, at: f64, closed: bool| {
            let (lo, hi) = (x[i.saturating_sub(1)], x[(i + 1).min(x.len() - 1)]);
            let more = 0.25 * (hi - lo);
            let m = x[x.len() - 1] - x[0];
            (at >= lo - more && at <= hi + more) || (closed && [m, -m].iter().any(|m| at + m >= lo - more && at + m <= hi + more))
        };
        by(us, i, u, self.closed_u) && by(vs, j, v, self.closed_v)
    }
    /// Is it a curve drawn along a straight way, all of it the same way (an
    /// extrusion)? The curve where that begins, and the way to its end.
    pub fn drawn(&self) -> Option<&(Spline, DVec3)> {
        self.drawn
            .get_or_init(|| {
                let [_, (a, b)] = self.range();
                let n = self.nv;
                let t = self.cps[n - 1] - self.cps[0];
                if self.closed_v || t.length() < 1e-6 {
                    return None;
                }
                let at: Vec<f64> = (0..n).map(|j| (self.kv[j + 1..=j + self.dv].iter().sum::<f64>() / self.dv as f64 - a) / (b - a)).collect();
                let off = 1e-10 * (1.0 + t.length() + self.extent());
                let same = |i: usize| {
                    let o = i * n;
                    (0..n).all(|j| (self.cps[o + j] - self.cps[o] - t * at[j]).length() < off && (self.w.is_empty() || (self.w[o + j] - self.w[o]).abs() < 1e-12 * self.w[o].abs()))
                };
                (0..self.nu).all(same).then(|| (self.iso(false, a), t))
            })
            .as_ref()
    }
    /// The parameters of the nearest point, beginning anywhere.
    pub fn nearest(&self, p: DVec3) -> (f64, f64) {
        ASKED.with(|a| a.set(a.get() + 1));
        let (us, vs, pts) = self.grid();
        let m = vs.len();
        let at = |i: usize, j: usize| pts[i * m + j].distance_squared(p);
        let deep = self.deepest(p);
        let go = |i: usize, j: usize| {
            let (u, v) = self.nearest_from(p, us[i], vs[j]);
            (self.eval(u, v)[0].distance_squared(p), u, v)
        };
        let mut best = go(deep.1, deep.2);
        if best.0 < 1e-16 {
            return (best.1, best.2);
        }
        // Other valleys of the grid that may go down as far.
        let mut low: Vec<(f64, usize, usize)> = vec![];
        let lowest = best.0.sqrt();
        for x in self.patches() {
            let reach = lowest + 2.0 * x.cell;
            if p.distance(p.clamp(x.b.lo, x.b.hi)) > reach {
                continue;
            }
            for i in x.i.0..x.i.1 {
                for j in x.j.0..x.j.1 {
                    let d = at(i, j);
                    // (Or lowest along a side: where it is folded thin, the
                    // other side of the fold may come nearer inward.)
                    let along_j = (j == 0 || at(i, j - 1) >= d) && (j + 1 == m || at(i, j + 1) >= d);
                    let along_i = (i == 0 || at(i - 1, j) >= d) && (i + 1 == us.len() || at(i + 1, j) >= d);
                    let side = (!self.closed_u && (i == 0 || i + 1 == us.len()) && along_j) || (!self.closed_v && (j == 0 || j + 1 == m) && along_i);
                    if d <= reach * reach && (i, j) != (deep.1, deep.2) && (along_i && along_j || side) {
                        low.push((d, i, j));
                    }
                }
            }
        }
        low.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, i, j) in low.into_iter().take(4) {
            let x = go(i, j);
            if x.0 < best.0 - 1e-18 {
                best = x;
            }
            if best.0 < 1e-16 {
                break;
            }
        }
        (best.1, best.2)
    }
    /// The nearest point going downhill from a place; inside the range.
    pub fn nearest_from(&self, p: DVec3, u: f64, v: f64) -> (f64, f64) {
        self.nearest_in(p, u, v, 0.0)
    }
    /// The same, on the surface made longer at its open sides by a part
    /// (`beyond`) of its range.
    pub fn nearest_in(&self, p: DVec3, u: f64, v: f64, beyond: f64) -> (f64, f64) {
        let e = self.nearest_eval(p, u, v, beyond);
        (e.0, e.1)
    }
    /// From a pole at `(u, v)`, a side of constant `v` (or `u`): the way along
    /// which it goes nearest to a point, if any does.
    fn out_of(&self, p: DVec3, u: f64, v: f64, along_u: bool) -> Option<(f64, f64)> {
        let (us, vs, _) = self.grid();
        let [(a, _), (c, _)] = self.range();
        let mut best = (0.0, (u, v));
        for t in if along_u { us } else { vs } {
            let q = if along_u { (*t, v) } else { (u, *t) };
            let e = self.eval(q.0, q.1);
            let (d, low) = if along_u { (e[2], v <= c) } else { (e[1], u <= a) };
            let down = (p - e[0]).dot(d) * if low { 1.0 } else { -1.0 } / d.length().max(1e-300);
            if down > best.0 {
                best = (down, q);
            }
        }
        (best.0 > 1e-9).then_some(best.1)
    }
    /// The same, with the point and its derivatives.
    pub fn nearest_eval(&self, p: DVec3, mut u: f64, mut v: f64, beyond: f64) -> (f64, f64, [DVec3; 6]) {
        ASKED.with(|a| a.set(a.get() + 1));
        let [(mut a, mut b), (mut c, mut d)] = self.range();
        if !self.closed_u {
            (a, b) = (a - (b - a) * beyond, b + (b - a) * beyond);
        }
        if !self.closed_v {
            (c, d) = (c - (d - c) * beyond, d + (d - c) * beyond);
        }
        let hold = |x: f64, lo: f64, hi: f64, closed: bool| if closed { wrap(x, lo, hi - lo) } else { x.clamp(lo, hi) };
        (u, v) = (hold(u, a, b, self.closed_u), hold(v, c, d, self.closed_v));
        let mut e = self.eval(u, v);
        let mut dist = e[0].distance_squared(p);
        let tiny = (self.extent() * 1e-9).powi(2);
        let mut left = false;
        for _ in 0..40 {
            let [s, su, sv, suu, suv, svv] = e;
            let r = s - p;
            let (gu, gv) = (r.dot(su), r.dot(sv));
            let (mut hu, huv, mut hv) = (su.dot(su) + r.dot(suu), su.dot(sv) + r.dot(suv), sv.dot(sv) + r.dot(svv));
            // At a side that holds it back, only along the side.
            let stuck_u = !self.closed_u && ((u <= a && gu > 0.0) || (u >= b && gu < 0.0));
            let stuck_v = !self.closed_v && ((v <= c && gv > 0.0) || (v >= d && gv < 0.0));
            // Where a side is all one point (a pole), another way out of it may
            // go down: any is as good a place as this one.
            if !left && ((stuck_v && su.length_squared() < tiny) || (stuck_u && sv.length_squared() < tiny)) {
                left = true;
                if let Some((nu, nv)) = self.out_of(p, u, v, stuck_v) {
                    (u, v) = (nu, nv);
                    e = self.eval(u, v);
                    continue;
                }
            }
            let (mut x, mut y);
            if stuck_u && stuck_v {
                break;
            } else if stuck_u || stuck_v {
                (x, y) = (0.0, 0.0);
                if stuck_u { y = -gv / if hv > 0.0 { hv } else { sv.dot(sv).max(1e-300) } } else { x = -gu / if hu > 0.0 { hu } else { su.dot(su).max(1e-300) } }
            } else {
                let mut det = hu * hv - huv * huv;
                let mut off = huv;
                let (lu, lv) = (su.length_squared(), sv.length_squared());
                if det <= 1e-14 * hu.abs() * hv.abs() || hu <= 0.0 {
                    // Not a valley here: as if it were flat (Gauss-Newton).
                    (hu, off, hv) = (lu, su.dot(sv), lv);
                    det = hu * hv - off * off;
                }
                if lu < tiny || lv < tiny || det <= 1e-14 * hu * hv {
                    // Each for itself; along what is one point there is
                    // nowhere to go.
                    x = if lu < tiny { 0.0 } else { -gu / lu };
                    y = if lv < tiny { 0.0 } else { -gv / lv };
                } else {
                    x = (-gu * hv + gv * off) / det;
                    y = (-gv * hu + gu * off) / det;
                }
            }
            // A step that would go out over a side it stands on goes along it
            // only: the rest of it was meant for both together.
            let out = |t: f64, step: f64, lo: f64, hi: f64, closed: bool| !closed && ((t <= lo && step < 0.0) || (t >= hi && step > 0.0));
            if out(u, x, a, b, self.closed_u) && sv.length_squared() >= tiny {
                (x, y) = (0.0, -gv / if hv > 0.0 { hv } else { sv.length_squared() });
            } else if out(v, y, c, d, self.closed_v) && su.length_squared() >= tiny {
                (x, y) = (-gu / if hu > 0.0 { hu } else { su.length_squared() }, 0.0);
            }
            // Not too far at once, and still the same way: where the two run
            // almost alike, one cut short without the other goes uphill.
            let much = (x.abs() / ((b - a) * 0.2)).max(y.abs() / ((d - c) * 0.2));
            if much > 1.0 {
                (x, y) = (x / much, y / much);
            }
            if (su * x + sv * y).length_squared() < 1e-26 {
                break;
            }
            let mut f = 1.0;
            let mut moved = false;
            for _ in 0..12 {
                let (nu, nv) = (hold(u + x * f, a, b, self.closed_u), hold(v + y * f, c, d, self.closed_v));
                let ne = self.eval(nu, nv);
                let nd = ne[0].distance_squared(p);
                if nd < dist || (nd <= dist * (1.0 + 1e-14) + 1e-30 && f == 1.0) {
                    let step = su * (x * f) + sv * (y * f);
                    (u, v, e, dist) = (nu, nv, ne, nd);
                    moved = step.length_squared() > 1e-26;
                    break;
                }
                f *= 0.25;
            }
            if !moved {
                break;
            }
        }
        (u, v, e)
    }
    /// Made longer at its open sides, straight on, by about this length.
    pub fn longer(&self, by: f64) -> Sheet {
        let mut s = self.clone();
        for along_v in [false, true] {
            if if along_v { s.closed_v } else { s.closed_u } {
                continue;
            }
            for end in [false, true] {
                s = s.longer_at(along_v, end, by);
            }
        }
        s
    }
    /// The same at one side: where `u` (or `v`) begins or ends.
    pub fn longer_at(&self, along_v: bool, end: bool, by: f64) -> Sheet {
        let (deg, knots, n, m) = if along_v { (self.dv, &self.kv, self.nv, self.nu) } else { (self.du, &self.ku, self.nu, self.nv) };
        let at = |i: usize, j: usize| if along_v { j * self.nv + i } else { i * self.nv + j };
        let hom = |i: usize, j: usize| {
            let k = at(i, j);
            let w = self.w.get(k).copied().unwrap_or(1.0);
            (self.cps[k] * w).extend(w)
        };
        let (last, step, t) = if end { (n - 1, n - 2, knots[n] - knots[n - 1]) } else { (0, 1, knots[deg + 1] - knots[deg]) };
        // The slope there, and how far that goes.
        let slope = |j: usize| (hom(last, j) - hom(step, j)) * (deg as f64 / t);
        let [(a, b), (c, d)] = self.range();
        let fast = (0..=4)
            .map(|k| {
                let k = k as f64 / 4.0;
                let e = if along_v { self.eval(a + (b - a) * k, if end { d } else { c })[2] } else { self.eval(if end { b } else { a }, c + (d - c) * k)[1] };
                e.length()
            })
            .fold(0.0, f64::max);
        // (And along all of it by its control points: some places may stand
        // still at that side where others do not.)
        let fast = (0..m).map(|j| self.cps[at(last, j)].distance(self.cps[at(step, j)]) * (deg as f64 / t)).fold(fast, f64::max);
        if fast < 1e-9 {
            return self.clone();
        }
        // (Where it all but stands still at that side it would go on for ever
        // in its parameters, and far off where it does not quite: no farther
        // than a few times what there is of it.)
        let x = (by / fast).min(4.0 * if along_v { d - c } else { b - a });
        let new: Vec<Vec<glam::DVec4>> = (1..=deg).map(|i| (0..m).map(|j| hom(last, j) + slope(j) * (x * i as f64 / deg as f64)).collect()).collect();
        if !self.w.is_empty() && new.iter().flatten().any(|p| p.w < 1e-6) {
            return self.clone();
        }
        let mut rows: Vec<Vec<glam::DVec4>> = (0..n).map(|i| (0..m).map(|j| hom(i, j)).collect()).collect();
        let mut k = knots.clone();
        if end {
            rows.extend(new);
            let z = k[n];
            k.truncate(n + deg);
            k.extend(vec![z + x; deg + 1]);
        } else {
            let z = k[deg];
            let mut r: Vec<_> = new.into_iter().rev().collect();
            r.append(&mut rows);
            rows = r;
            k.splice(0..1, vec![z - x; deg + 1]);
        }
        let n = rows.len();
        let (mut cps, mut w) = (vec![], vec![]);
        for a in 0..if along_v { m } else { n } {
            for b in 0..if along_v { n } else { m } {
                let p = if along_v { rows[b][a] } else { rows[a][b] };
                cps.push(p.truncate() / p.w);
                w.push(p.w);
            }
        }
        if self.w.is_empty() {
            w.clear();
        }
        let mut s = if along_v { Sheet::new(self.du, self.dv, self.ku.clone(), k, cps, w) } else { Sheet::new(self.du, self.dv, k, self.kv.clone(), cps, w) };
        (s.closed_u, s.closed_v) = (self.closed_u, self.closed_v);
        s
    }
    /// Swept along a direction: `v` from 0 to 1.
    pub fn extruded(c: &Spline, by: DVec3) -> Sheet {
        let cps = c.cps.iter().flat_map(|p| [*p, *p + by]).collect();
        let w = c.w.iter().flat_map(|w| [*w, *w]).collect();
        Sheet::new(c.deg, 1, c.knots.clone(), vec![0.0, 0.0, 1.0, 1.0], cps, w)
    }
    /// Turned about an axis: `u` goes from 0 to `angle`, and is the angle at
    /// its knots only (at most a
    /// turn), `v` goes along the curve.
    pub fn revolved(c: &Spline, o: DVec3, z: DVec3, angle: f64) -> Sheet {
        let n = (angle / (PI / 2.0) - 1e-9).ceil().max(1.0) as usize;
        let step = angle / n as f64;
        let m = (step / 2.0).cos();
        let mut ku = vec![0.0; 3];
        for i in 1..n {
            ku.extend([step * i as f64; 2]);
        }
        ku.extend([angle; 3]);
        let (mut cps, mut w) = (vec![], vec![]);
        for i in 0..2 * n + 1 {
            let t = Tr::rotation(o, z, step * 0.5 * i as f64);
            for (j, p) in c.cps.iter().enumerate() {
                let a = o + z * (*p - o).dot(z);
                let q = t.p(*p);
                let wc = if c.w.is_empty() { 1.0 } else { c.w[j] };
                if i % 2 == 0 {
                    cps.push(if i == 2 * n && (angle - TAU).abs() < 1e-12 { *p } else { q });
                    w.push(wc);
                } else {
                    cps.push(a + (q - a) / m);
                    w.push(wc * m);
                }
            }
        }
        Sheet::new(2, c.deg, ku, c.knots.clone(), cps, w)
    }
    /// The curve at one `u` (or one `v`).
    pub fn iso(&self, along_v: bool, at: f64) -> Spline {
        let (deg, knots, n, m, od, ok) = if along_v { (self.dv, &self.kv, self.nv, self.nu, self.du, &self.ku) } else { (self.du, &self.ku, self.nu, self.nv, self.dv, &self.kv) };
        let i = span(od, ok, at);
        let b = basis::<MAX>(od, ok, i, at);
        let _ = m;
        let (mut cps, mut w) = (vec![], vec![]);
        for k in 0..n {
            let (mut p, mut q) = (DVec3::ZERO, 0.0);
            for j in 0..=od {
                let o = i - od + j;
                let c = if along_v { o * self.nv + k } else { k * self.nv + o };
                let wt = if self.w.is_empty() { 1.0 } else { self.w[c] } * b[0][j];
                p += self.cps[c] * wt;
                q += wt;
            }
            cps.push(p / q);
            w.push(q);
        }
        Spline { deg, knots: knots.clone(), cps, w: if self.w.is_empty() { vec![] } else { w } }
    }
    /// A surface through curves of one kind (same degree and knots), smooth
    /// (or straight, `ruled`) from one to the next; `v` goes across them.
    pub fn skinned(curves: &[Spline], at: &[f64], ruled: bool, closed: bool) -> Option<Sheet> {
        let (nu, n) = (curves[0].cps.len(), curves.len());
        let rational = curves.iter().any(|c| !c.w.is_empty());
        let h = |c: &Spline, i: usize| (c.cps[i] * c.w.get(i).copied().unwrap_or(1.0), c.w.get(i).copied().unwrap_or(1.0));
        let straight = ruled || n == 2;
        let mut rows: Vec<(Vec<DVec3>, Vec<f64>)> = vec![];
        let mut kv = vec![];
        for i in 0..nu {
            let p: Vec<(DVec3, f64)> = curves.iter().map(|c| h(c, i)).collect();
            if straight {
                kv = [at[0]].iter().chain(at).chain([at[n - 1]].iter()).copied().collect();
                rows.push((p.iter().map(|x| x.0).collect(), p.iter().map(|x| x.1).collect()));
            } else {
                let end = if closed { End::Periodic } else { End::NotAKnot };
                let q: Vec<DVec3> = p.iter().map(|x| x.0).collect();
                let w: Vec<DVec3> = p.iter().map(|x| DVec3::X * x.1).collect();
                let a = Spline::hermite(at, &q, &slopes(at, &q, end)?);
                let b = Spline::hermite(at, &w, &slopes(at, &w, end)?);
                kv = a.knots;
                rows.push((a.cps, b.cps.iter().map(|x| x.x).collect()));
            }
        }
        let w: Vec<f64> = if rational { rows.iter().flat_map(|r| r.1.iter().copied()).collect() } else { vec![] };
        let cps = rows.iter().flat_map(|r| r.0.iter().zip(&r.1).map(|(p, w)| *p / *w)).collect();
        Some(Sheet::new(curves[0].deg, if straight { 1 } else { 3 }, curves[0].knots.clone(), kv, cps, w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_round_spline_is_held_at_its_ends() {
        for deg in 2..5usize {
            let n = 9 + deg;
            let at = |i: usize| { let t = (i % 9) as f64; DVec3::new(t.sin() * 5.0, t.cos() * 3.0 + t, 0.3 * t * t) };
            let knots = (0..n + deg + 1).map(|i| i as f64 * 0.7 - 1.0 + if i % 9 == 4 { 0.2 } else { 0.0 }).collect::<Vec<_>>();
            for w in [vec![], (0..n).map(|i| 1.0 + 0.1 * (i % 9) as f64).collect()] {
                let s = Spline { deg, knots: knots.clone(), cps: (0..n).map(at).collect(), w };
                let h = s.held();
                let (a, b) = s.range();
                assert_eq!(h.range(), (a, b));
                assert_eq!(h.knots.len(), h.cps.len() + deg + 1);
                assert!(h.cps[0].distance(s.eval(a)[0]) < 1e-12);
                for i in 0..=40 {
                    let t = a + (b - a) * i as f64 / 40.0;
                    let (x, y) = (s.eval(t), h.eval(t));
                    for k in 0..3 {
                        assert!(x[k].distance(y[k]) < 1e-9, "{deg} {t} {k}: {} {}", x[k], y[k]);
                    }
                }
            }
        }
    }
}
