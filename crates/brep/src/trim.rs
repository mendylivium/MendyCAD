//! A face's loops laid out in the parameters of its surface, and which
//! points are in the face.

use crate::curve::Fine;
use crate::math::*;
use crate::surf::Surf;
use crate::topo::*;
use glam::{DVec2, DVec3};

#[derive(Clone, Debug)]
pub struct Pt {
    pub q: DVec2,
    pub p: DVec3,
    /// The coedge it begins a piece of (`loop, place`) and the parameter there.
    pub co: usize,
    pub t: f64,
}

/// A loop unrolled: the last point goes on to the first, moved by `wind`.
#[derive(Clone, Debug)]
pub struct Round {
    pub pts: Vec<Pt>,
    pub wind: DVec2,
    /// Where it is: what is far from it need not look at its points.
    pub lo: DVec2,
    pub hi: DVec2,
    pub b: Bbox,
}

#[derive(Clone, Debug)]
pub struct Trim {
    /// The face's surface; a sphere turned so that its poles are out of the way.
    pub s: Surf,
    pub rounds: Vec<Round>,
    pub bbox: Bbox,
    /// Points within a curved face.
    pub inside: Vec<DVec3>,
    /// So thin that the sense of its loop says nothing of what is inside.
    pub sliver: bool,
}

/// A sphere's frame with its poles far from all of these points.
fn clear_sphere(s: &Surf, pts: &[DVec3]) -> Surf {
    let Surf::Sphere { f, r } = s else { return s.clone() };
    let mut best = (-1.0, *f);
    for z in [f.z, f.x, f.y, f.x + f.y * 0.7 + f.z * 0.4, f.x - f.y * 0.6 + f.z * 0.8, f.y * 0.9 - f.x * 0.5 - f.z * 0.8, f.x * 0.3 + f.y * 0.45 - f.z, f.x * 0.85 + f.y * 0.1 - f.z * 0.55] {
        let z = z.normalize();
        let far = pts.iter().map(|p| 1.0 - ((*p - f.o).dot(z) / r).abs()).fold(f64::INFINITY, f64::min);
        // The frame it has is best if it will do.
        if far > 0.03 && best.0 < 0.0 && z == f.z {
            return s.clone();
        }
        if far > best.0 {
            best = (far, Frame::with_x(f.o, z, f.x + f.y * 0.01));
        }
    }
    Surf::Sphere { f: best.1, r: *r }
}

/// The loops in the parameters of the surface. With `shown`, the points along
/// the edges are those all faces there have in their triangles.
pub fn unroll(f: &Fac, fine: Fine, shown: bool) -> (Surf, Vec<Round>) {
    let sampled: Vec<Vec<(usize, f64, DVec3)>> = f
        .loops
        .iter()
        .map(|l| {
            let mut v = vec![];
            for (k, c) in l.iter().enumerate() {
                let mut t = if shown { c.e.sample(fine) } else { c.e.c.sample(c.e.a, c.e.b, fine) };
                if !c.fwd {
                    t.reverse();
                }
                let n = t.len();
                v.extend(t[..n - 1].iter().enumerate().map(|(i, t)| (k, *t, if i == 0 { c.from().p } else { c.e.c.p(*t) })));
            }
            v
        })
        .collect();
    let s = if let Surf::Sphere { .. } = f.s { clear_sphere(&f.s, &sampled.iter().flatten().map(|x| x.2).collect::<Vec<_>>()) } else { f.s.clone() };
    let poles: Vec<(f64, DVec3)> = s.poles().into_iter().map(|v| (v, s.p(0.0, v))).collect();
    let pole = |p: DVec3| poles.iter().find(|x| x.1.distance(p) < TOL).map(|x| x.0);
    // Where a tube as wide as its ring meets itself: any `u` is right there.
    let blind = |p: DVec3| if let Surf::Torus { f, .. } = &s { let q = f.local(p); q.x.hypot(q.y) < 1e-6 } else { false };
    // At a pole the face turns through some angle: to larger `u` where the
    // surface lies above it, seen from its normal's side.
    let up = |v: f64| match &s {
        Surf::Cone { k, .. } => *k > 0.0,
        Surf::Sheet(x) => v < x.range()[1].0 + 1e-12,
        _ => v < 0.0,
    };
    let rounds = sampled
        .iter()
        .map(|l| {
            let n = l.len();
            // Begin away from a pole.
            let first = l.iter().position(|x| pole(x.2).is_none() && !blind(x.2)).unwrap_or(0);
            let mut pts: Vec<Pt> = Vec::with_capacity(n + 2);
            let mut q = s.uv(l[first].2);
            let start = q;
            let mut held: Option<(f64, f64)> = None;
            for i in 0..=n {
                let (co, t, p) = l[(first + i) % n];
                if let Some(v) = pole(p) {
                    if i == n {
                        break;
                    }
                    q = DVec2::new(q.x, v);
                    held = Some((v, q.x));
                    pts.push(Pt { q, p, co, t });
                    continue;
                }
                let mut r = if i == 0 { start } else { s.uv_near(p, q) };
                if blind(p) {
                    r.x = q.x;
                }
                if let Some((v, u0)) = held.take() {
                    let more = up(v) != f.flip;
                    if let Some(m) = s.period_u() {
                        r.x = if more { wrap(r.x, u0 + 1e-9, m) } else { wrap(r.x, u0 - m + 1e-9, m) };
                        if more && r.x - u0 > m - 1e-7 && f.loops.len() > 1 {
                            r.x -= m;
                        }
                    }
                    let last = pts.last().unwrap().clone();
                    if (r.x - u0).abs() > 1e-12 {
                        pts.push(Pt { q: DVec2::new(r.x, v), ..last });
                    }
                }
                if i == n {
                    q = r;
                    break;
                }
                q = r;
                pts.push(Pt { q, p, co, t });
            }
            let mut wind = q - start;
            let whole = |x: f64, m: Option<f64>| m.map_or(0.0, |m| (x / m).round() * m);
            wind = DVec2::new(whole(wind.x, s.period_u()), whole(wind.y, s.period_v()));
            let (mut lo, mut hi) = (pts[0].q + wind, pts[0].q + wind);
            for p in &pts {
                (lo, hi) = (lo.min(p.q), hi.max(p.q));
            }
            let long = (0..pts.len()).map(|i| pts[i].p.distance(pts[(i + 1) % pts.len()].p)).fold(0.0, f64::max);
            let b = Bbox::of(pts.iter().map(|p| p.p)).grow(0.06 * long);
            Round { pts, wind, lo, hi, b }
        })
        .collect();
    (s, rounds)
}

impl Round {
    /// The pieces, from a point to the next.
    pub fn segs(&self) -> impl Iterator<Item = (&Pt, &Pt, DVec2)> {
        let n = self.pts.len();
        (0..n).map(move |i| {
            let b = &self.pts[(i + 1) % n];
            (&self.pts[i], b, if i + 1 == n { b.q + self.wind } else { b.q })
        })
    }
    /// Twice its area, as unrolled.
    pub fn area(&self) -> f64 {
        let o = self.pts[0].q;
        self.segs().map(|(a, _, b)| cross2(a.q - o, b - o)).sum()
    }
}

impl Trim {
    /// Only the loops laid out: nothing about what they bound.
    pub fn of_loops(f: &Fac) -> Trim {
        let (s, rounds) = unroll(f, Fine { chord: 0.0005, angle: 0.1, relative: true }, false);
        Trim { s, rounds, bbox: Bbox::EMPTY, inside: vec![], sliver: false }
    }
    pub fn of(f: &Fac) -> Trim {
        let mut angle = 0.2;
        let (mut s, mut rounds) = unroll(f, Fine { chord: 0.002, angle, relative: true }, false);
        // A sliver is narrower than straight pieces stray from its edges:
        // then shorter ones.
        let mut sliver = false;
        for i in 0..5 {
            let thin = rounds.iter().enumerate().any(|(li, r)| {
                if r.wind != DVec2::ZERO {
                    return false;
                }
                let [_, du, dv] = s.eval(r.pts[0].q.x, r.pts[0].q.y);
                // Between each piece and its stretch of the edge.
                let stray: f64 = r
                    .segs()
                    .map(|(a, b, _)| {
                        let c = &f.loops[li][a.co];
                        if matches!(c.e.c, crate::curve::Curve::Line { .. }) || a.p == b.p {
                            return 0.0;
                        }
                        let end = if b.co == a.co && (b.t - a.t) * (c.t().1 - c.t().0) > 0.0 { b.t } else { c.t().1 };
                        c.e.c.p(0.5 * (a.t + end)).distance((a.p + b.p) * 0.5) * a.p.distance(b.p) * 0.67
                    })
                    .sum();
                r.area().abs() * 0.5 * du.cross(dv).length() < stray * 3.0
            });
            // (One narrower than points are known to may as well be reversed.)
            sliver = rounds.len() == 1 && rounds[0].wind == DVec2::ZERO && {
                let r = &rounds[0];
                let [_, du, dv] = s.eval(r.pts[0].q.x, r.pts[0].q.y);
                let round: f64 = r.segs().map(|(a, b, _)| a.p.distance(b.p)).sum();
                thin || (r.area() * 0.5).abs() * du.cross(dv).length() < 1e-5 * round
            };
            if !thin || i == 4 {
                break;
            }
            angle *= 0.25;
            let finer = unroll(f, Fine { chord: 0.002, angle, relative: true }, false);
            if finer.1.iter().zip(&rounds).all(|(a, b)| a.pts.len() == b.pts.len()) {
                break;
            }
            (s, rounds) = finer;
        }
        let mut bbox = f.cos().fold(Bbox::EMPTY, |b, c| b.join(c.e.bbox()));
        let mut t = Trim { s, rounds, bbox, inside: vec![], sliver };
        if !matches!(f.s, Surf::Plane { .. }) {
            t.inside = t.spread(f);
            // Points over it are no more apart than this allows for.
            let b = Bbox::of(t.inside.iter().copied());
            if !b.is_empty() {
                bbox = bbox.join(b);
            }
            for p in t.extremes() {
                if t.has(f, p, TOL) != Side::Out {
                    bbox = bbox.with(p);
                }
            }
            // (Points alone could miss the turns of a coil.)
            if let Surf::Sheet(s) = &f.s {
                let (lo, hi) = t.span();
                bbox = bbox.join(s.over(lo, hi));
            }
        }
        t.bbox = bbox;
        t
    }
    /// Where a round surface reaches farthest along x, y and z.
    fn extremes(&self) -> Vec<DVec3> {
        let mut out = vec![];
        for a in DVec3::AXES {
            match &self.s {
                Surf::Sphere { f, r } => out.extend([f.o + a * *r, f.o - a * *r]),
                Surf::Torus { f, r, t } => {
                    let e = (a - f.z * a.dot(f.z)).try_normalize().unwrap_or(f.x);
                    for c in [f.o + e * *r, f.o - e * *r] {
                        out.extend([c + a * *t, c - a * *t]);
                    }
                }
                _ => {}
            }
        }
        // (Not those of the part of a wide ring that is inside it.)
        out.retain(|p| self.s.sd(*p).abs() < TOL);
        if let Surf::Cone { r, k, .. } = &self.s {
            out.push(self.s.p(0.0, -r / k));
        }
        out
    }
    /// The span of the parameters over which the face may lie.
    pub fn span(&self) -> (DVec2, DVec2) {
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        for r in &self.rounds {
            for p in &r.pts {
                (lo, hi) = (lo.min(p.q), hi.max(p.q));
            }
            (lo, hi) = (lo.min(r.pts[0].q + r.wind), hi.max(r.pts[0].q + r.wind));
        }
        match &self.s {
            Surf::Sphere { .. } => (lo, hi) = (DVec2::new(0.0, -PI / 2.0), DVec2::new(TAU, PI / 2.0)),
            Surf::Cylinder { .. } | Surf::Cone { .. } => {
                if self.rounds.iter().any(|r| r.wind.x != 0.0) {
                    (lo.x, hi.x) = (0.0, TAU);
                }
                if let Surf::Cone { r, k, .. } = &self.s {
                    if self.rounds.iter().map(|r| r.wind.x.signum() * (r.wind.x != 0.0) as i32 as f64).sum::<f64>() != 0.0 {
                        (lo.y, hi.y) = (lo.y.min(-r / k), hi.y.max(-r / k));
                    }
                }
            }
            Surf::Torus { .. } if self.s.waist().is_some() => {
                let w = self.s.waist().unwrap_or(PI);
                (lo, hi) = (DVec2::new(0.0, -w), DVec2::new(TAU, w));
            }
            Surf::Torus { .. } => {
                let out = !self.rounds.iter().any(|r| r.wind == DVec2::ZERO && r.area() != 0.0) || self.rounds.iter().any(|r| r.wind != DVec2::ZERO);
                if out || self.rounds.len() != 1 {
                    if self.rounds.iter().any(|r| r.wind.x != 0.0) && self.rounds.iter().all(|r| r.wind.y == 0.0) {
                        (lo.x, hi.x) = (0.0, TAU);
                        (lo.y, hi.y) = (0.0, TAU);
                    } else {
                        (lo, hi) = (DVec2::ZERO, DVec2::splat(TAU));
                    }
                } else {
                    (lo, hi) = (DVec2::ZERO, DVec2::splat(TAU));
                }
            }
            Surf::Sheet(s) => {
                let [(a, b), (c, d)] = s.range();
                if s.closed_u || self.rounds.is_empty() {
                    (lo.x, hi.x) = (a, b);
                }
                if s.closed_v || self.rounds.is_empty() || !s_poles(&self.s).is_empty() {
                    (lo.y, hi.y) = (c, d);
                }
            }
            _ => {}
        }
        (lo, hi)
    }
    /// Points spread over the inside of the face.
    fn spread(&self, f: &Fac) -> Vec<DVec3> {
        let (lo, hi) = self.span();
        let n = if let Surf::Sheet(_) = self.s { 12 } else { 8 };
        let mut out = vec![];
        for i in 0..n {
            for j in 0..n {
                let q = lo + (hi - lo) * DVec2::new((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                if self.inside_uv(q, f.flip) {
                    out.push(self.s.at(q));
                }
            }
        }
        out
    }
    /// The place of a ray, moved by next to nothing if it would go through a
    /// corner: with whole turns added to it, rounding may have it pass between
    /// the two pieces that meet there.
    fn beside(&self, mut x: f64, k: usize) -> f64 {
        let m = if k == 0 { self.s.period_u() } else { self.s.period_v() };
        for _ in 0..8 {
            let eps = 1e-12 * (1.0 + x.abs());
            let at = |q: f64| (m.map_or(q, |m| near(q, x, m)) - x).abs() < eps;
            if !self.rounds.iter().any(|r| r.pts.iter().any(|p| at(p.q[k]))) {
                break;
            }
            x += 7.0 * eps;
        }
        x
    }
    /// What a ray from `(x, y)` along `y` (`up` or down) meets first, no
    /// farther than `limit`: which way that piece goes across it. `k` says
    /// which of the parameters is `x`.
    fn first_way(&self, x: f64, y: f64, k: usize, up: bool, limit: f64) -> Option<bool> {
        let period = [self.s.period_u(), self.s.period_v()];
        let (mx, my) = (period[k], period[1 - k]);
        let x = if mx.is_some() { self.beside(x, k) } else { x };
        let cross = |f: &mut dyn FnMut(f64, f64, f64)| {
            for r in &self.rounds {
                if mx.is_none() && (x < r.lo[k] || x > r.hi[k]) {
                    continue;
                }
                for (a, _, b) in r.segs() {
                    let a = a.q;
                    if a[k] == b[k] {
                        continue;
                    }
                    let x = mx.map_or(x, |m| near(x, 0.5 * (a[k] + b[k]), m));
                    if (a[k] <= x) == (b[k] <= x) {
                        continue;
                    }
                    let at = a[1 - k] + (b[1 - k] - a[1 - k]) * ((x - a[k]) / (b[k] - a[k]));
                    let mut d = if up { at - y } else { y - at };
                    if let Some(m) = my {
                        d = wrap(d, 0.0, m);
                    }
                    if d >= 0.0 && d <= limit {
                        f(d, b[k] - a[k], (at - a[1 - k]).abs().min((at - b[1 - k]).abs()));
                    }
                }
            }
        };
        let mut after = -1.0;
        for _ in 0..16 {
            let mut best: Option<(f64, f64, f64)> = None;
            cross(&mut |d, way, end| {
                if d > after && best.is_none_or(|b| d < b.0) {
                    best = Some((d, way, end));
                }
            });
            let (d, way, end) = best?;
            let room = 1e-9 * (1.0 + y.abs() + d);
            if end > room {
                return Some(way > 0.0);
            }
            // At a corner: two pieces there may only touch the ray, and
            // which of them is first is a matter of rounding.
            let mut sum = 0;
            cross(&mut |e, way, _| {
                if e > after && e <= d + room {
                    sum += if way > 0.0 { 1 } else { -1 };
                }
            });
            if sum != 0 {
                return Some(sum > 0);
            }
            after = d + room;
        }
        None
    }
    /// First crossing of the loops going from `v` along `v` (`up` or down) as
    /// far as `limit`: is the near side in the face?
    fn first_v(&self, u: f64, v: f64, up: bool, flip: bool, limit: f64) -> Option<bool> {
        self.first_way(u, v, 0, up, limit).map(|w| (!w == up) != flip)
    }
    fn first_u(&self, u: f64, v: f64, flip: bool) -> Option<bool> {
        self.first_way(v, u, 1, true, f64::INFINITY).map(|w| w != flip)
    }
    /// Something asked at a `u` where the widest piece of a loop is, loop by
    /// loop until there is an answer.
    fn over(&self, ask: impl Fn(f64) -> Option<bool>) -> Option<bool> {
        self.rounds.iter().find_map(|r| {
            let (_, u) = r.segs().map(|(a, _, b)| ((b.x - a.q.x).abs(), (a.q.x + b.x) * 0.5)).max_by(|a, b| a.0.total_cmp(&b.0))?;
            ask(u)
        })
    }
    /// Are these parameters within the loops? As exact as the loops' pieces.
    pub fn inside_uv(&self, q: DVec2, flip: bool) -> bool {
        if self.rounds.is_empty() {
            return true;
        }
        if self.sliver {
            let r = &self.rounds[0];
            let m = (r.lo + r.hi) * 0.5;
            let q = DVec2::new(self.s.period_u().map_or(q.x, |p| near(q.x, m.x, p)), self.s.period_v().map_or(q.y, |p| near(q.y, m.y, p)));
            return r.segs().filter(|(a, _, b)| (a.q.y > q.y) != (b.y > q.y) && q.x < a.q.x + (b.x - a.q.x) * (q.y - a.q.y) / (b.y - a.q.y)).count() % 2 == 1;
        }
        if let Some(x) = self.first_v(q.x, q.y, true, flip, f64::INFINITY) {
            return x;
        }
        let (mu, mv) = (self.s.period_u(), self.s.period_v());
        if mv.is_some() {
            if let Some(x) = self.first_u(q.x, q.y, flip) {
                return x;
            }
            // Round the tube without meeting anything: to where a loop is.
            return self.over(|u| self.first_v(u, q.y, true, flip, f64::INFINITY)).unwrap_or(true);
        }
        let poles = s_poles(&self.s);
        // Nothing above: what is below tells, also of what has no end there.
        let below = || {
            self.first_v(q.x, q.y, false, flip, f64::INFINITY).unwrap_or_else(|| self.rounds.iter().all(|r| r.wind == DVec2::ZERO && (r.area() < 0.0) != flip))
        };
        let Some(m) = mu else { return below() };
        let top = poles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // Over the top pole and down the other side, then up from the bottom.
        if top >= q.y && !matches!(self.s, Surf::Cone { k, .. } if k > 0.0) {
            for i in 0..8 {
                if let Some(x) = self.first_v(q.x + m * (0.5 + i as f64 / 8.0), top, false, flip, f64::INFINITY) {
                    return x;
                }
            }
            // All may be too narrow for those: down onto one, then.
            return self.over(|u| self.first_v(u, top, false, flip, f64::INFINITY)).unwrap_or(false);
        }
        below()
    }
    /// Is a point of the surface in the face, on its rim (`tol`) or out of it?
    pub fn has(&self, f: &Fac, p: DVec3, tol: f64) -> Side {
        let mut near_rim = false;
        let mut least = f64::INFINITY;
        let mut cand: Vec<(f64, usize, usize, f64, f64, f64)> = vec![];
        let curved = matches!(self.s, Surf::Sheet(_));
        for (li, r) in self.rounds.iter().enumerate() {
            if r.b.dist(p) > least + tol * 4.0 {
                continue;
            }
            let n = r.pts.len();
            for i in 0..n {
                let (a, b) = (&r.pts[i], &r.pts[(i + 1) % n]);
                let d = b.p - a.p;
                let l2 = d.length_squared();
                let k = if l2 > 0.0 { ((p - a.p).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let dist = (a.p + d * k).distance(p);
                let line = matches!(f.loops[li][a.co].e.c, crate::curve::Curve::Line { .. });
                // How far the curve may be from its piece.
                let sag = l2.sqrt() * if line && !curved { 0.0 } else { 0.06 };
                if dist <= sag + tol * 4.0 {
                    near_rim = true;
                }
                if dist - sag < least + tol {
                    least = least.min(dist + sag);
                    let c = &f.loops[li][a.co];
                    let end = if b.co == a.co && (b.t - a.t) * (c.t().1 - c.t().0) > 0.0 { b.t } else { c.t().1 };
                    cand.push((dist - sag, li, a.co, a.t, end, k));
                }
            }
        }
        if near_rim {
            // Exactly: the nearest of the edges themselves.
            cand.retain(|c| c.0 <= least);
            cand.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut best: Vec<(f64, usize, usize, f64)> = vec![];
            for c in &cand {
                let e = &f.loops[c.1][c.2].e;
                let (lo, hi) = (c.3.min(c.4), c.3.max(c.4));
                let t = match e.c {
                    crate::curve::Curve::Line { .. } | crate::curve::Curve::Circle { .. } => e.c.nearest(p, lo, hi),
                    _ => e.c.nearest_from(p, c.3 + (c.4 - c.3) * c.5, lo, hi),
                };
                let d = e.c.p(t).distance(p);
                if d <= tol {
                    return Side::On;
                }
                best.push((d, c.1, c.2, t));
            }
            best.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(&(d, li, co, t)) = best.first() {
                let l = &f.loops[li];
                let c = &l[co];
                let q = c.e.c.p(t);
                let n = f.normal(q);
                let left = |dir: DVec3| n.cross(dir).dot(p - q);
                let at_end = |x: f64| (t - x).abs() < 1e-9 * (1.0 + (c.e.b - c.e.a).abs());
                if !at_end(c.e.a) && !at_end(c.e.b) {
                    let s = left(c.dir(t));
                    if s.abs() > d * 0.2 {
                        return if s > 0.0 { Side::In } else { Side::Out };
                    }
                } else {
                    // At a corner: within the angle between the two.
                    let (t0, t1) = c.t();
                    let begins = at_end(t0) && !(c.e.closed() && at_end(t1) && c.e.c.p(t0).distance(c.e.c.p(t1)) > TOL);
                    let _ = t1;
                    let o = if begins { &l[(co + l.len() - 1) % l.len()] } else { &l[(co + 1) % l.len()] };
                    let (i, e) = if begins { (o, c) } else { (c, o) };
                    let (di, de) = (i.dir(i.t().1), e.dir(e.t().0));
                    let turn = n.dot(di.cross(de));
                    let (a, b) = (left(di), left(de));
                    if turn.abs() > 1e-6 && a.abs().max(b.abs()) > d * 0.05 {
                        let x = if turn > 0.0 { a > 0.0 && b > 0.0 } else { a > 0.0 || b > 0.0 };
                        return if x { Side::In } else { Side::Out };
                    }
                    if turn.abs() <= 1e-6 && di.dot(de) > 0.0 && a.abs() > d * 0.2 {
                        return if a > 0.0 { Side::In } else { Side::Out };
                    }
                }
            }
        }
        if self.inside_uv(self.s.uv(p), f.flip) { Side::In } else { Side::Out }
    }
}

fn s_poles(s: &Surf) -> Vec<f64> {
    s.poles()
}

impl Trim {
    /// What a ray along the parameters meets first: the loop.
    fn first(&self, q: DVec2, along_v: bool, up: bool, flip: bool, skip: (usize, usize)) -> Option<(f64, usize)> {
        let k = if along_v { 0 } else { 1 };
        let (mu, mv) = if along_v { (self.s.period_u(), self.s.period_v()) } else { (self.s.period_v(), self.s.period_u()) };
        let mut best: Option<(f64, usize)> = None;
        for (li, r) in self.rounds.iter().enumerate() {
            for (i, (a, _, b)) in r.segs().enumerate() {
                let a = a.q;
                if a[k] == b[k] || (li, i) == skip {
                    continue;
                }
                // Only those with their inside toward the ray: an edge that
                // is gone along both ways is there twice.
                let left_is_up = if along_v { b[k] > a[k] } else { b[k] < a[k] };
                if (left_is_up != flip) == up {
                    continue;
                }
                let u = mu.map_or(q[k], |m| near(q[k], 0.5 * (a[k] + b[k]), m));
                if (a[k] <= u) == (b[k] <= u) {
                    continue;
                }
                let at = a[1 - k] + (b[1 - k] - a[1 - k]) * ((u - a[k]) / (b[k] - a[k]));
                let mut d = if up { at - q[1 - k] } else { q[1 - k] - at };
                if let Some(m) = mv {
                    d = wrap(d, 0.0, m);
                }
                // The same edge gone along the other way lies there too.
                let far = 1e-9 * (1.0 + at.abs());
                if d >= far && mv.is_none_or(|m| d < m - far) && best.is_none_or(|x| d < x.0) {
                    best = Some((d, li));
                }
            }
        }
        best
    }
    /// Is the middle of a piece of a loop well away from all other edges?
    fn clear(&self, f: &Fac, li: usize, i: usize) -> bool {
        let edge = |li: usize, i: usize| std::sync::Arc::as_ptr(&f.loops[li][self.rounds[li].pts[i].co].e);
        let ends = |li: usize, i: usize| (self.rounds[li].pts[i].p, self.rounds[li].pts[(i + 1) % self.rounds[li].pts.len()].p);
        let (a, b) = ends(li, i);
        let (m, own) = ((a + b) * 0.5, edge(li, i));
        let room = 0.12 * a.distance(b);
        self.rounds.iter().enumerate().all(|(lj, r)| {
            r.b.dist(m) > room
                || (0..r.pts.len()).all(|j| {
                    let (a, b) = ends(lj, j);
                    let d = b - a;
                    let k = if d.length_squared() > 0.0 { ((m - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                    (a + d * k).distance(m) > room || edge(lj, j) == own
                })
        })
    }
    /// The loops that bound one region together; regions that go on without
    /// end are left out.
    pub fn regions(&self, f: &Fac) -> Vec<Vec<usize>> {
        let (n, flip) = (self.rounds.len(), f.flip);
        // Two more for what lies beyond the poles, one for where there is no end.
        let (low, high, off) = (n, n + 1, n + 2);
        let mut root: Vec<usize> = (0..n + 3).collect();
        fn find(r: &mut [usize], mut i: usize) -> usize {
            while r[i] != i {
                r[i] = r[r[i]];
                i = r[i];
            }
            i
        }
        let (low_end, high_end) = self.s.ends();
        let (has_low, has_high) = (low_end.is_some(), high_end.is_some());
        let around = self.s.period_v().is_some();
        let size = match &self.s {
            Surf::Sheet(x) => DVec2::from(x.range().map(|r| r.1 - r.0)),
            Surf::Cylinder { r, .. } | Surf::Cone { r, .. } => DVec2::new(1.0, r.max(1e-9)),
            _ => DVec2::ONE,
        };
        for (li, r) in self.rounds.iter().enumerate() {
            // The pieces with the region straight above, below, right and left.
            for way in 0..if around { 4 } else { 2 } {
                let (along_v, up) = (way < 2, way % 2 == 0);
                let k = if along_v { 0 } else { 1 };
                let mut c: Vec<(f64, usize, DVec2)> = r
                    .segs()
                    .enumerate()
                    .filter(|(_, (a, _, b))| {
                        let d = b[k] - a.q[k];
                        let left_is_up = if along_v { d > 0.0 } else { d < 0.0 };
                        // Not those that run along the ray but for rounding.
                        let e = b - a.q;
                        let (x, y) = ((e[k] / size[k]).abs(), (e[1 - k] / size[1 - k]).abs());
                        x > 1e-3 * y && (left_is_up != flip) == up
                    })
                    .map(|(i, (a, _, b))| (((a.q + b) * 0.5)[1 - k], i, a.q + (b - a.q) * 0.5123))
                    .collect();
                c.sort_by(|a, b| if up { b.0.total_cmp(&a.0) } else { a.0.total_cmp(&b.0) });
                let m = c.len();
                let some = |j: usize| j <= 2 || j % (m / 6 + 1) == 0;
                // Best from where no other edge is near: loops that touch
                // lie closer to each other there than these straight pieces
                // to the edges.
                let clear: Vec<bool> = c.iter().enumerate().map(|(j, x)| some(j) && self.clear(f, li, x.1)).collect();
                let from: Vec<usize> = if clear.contains(&true) {
                    (0..m).filter(|j| clear[*j]).collect()
                } else {
                    let rest: Vec<usize> = (0..m).filter(|j| !some(*j) && self.clear(f, li, c[*j].1)).take(6).collect();
                    if rest.is_empty() { (0..m).filter(|j| some(*j)).collect() } else { rest }
                };
                let mut to: Vec<usize> = from
                    .iter().copied()
                    .map(|j| match self.first(c[j].2, along_v, up, flip, (li, c[j].1)) {
                        Some(x) => x.1,
                        None if along_v && up && has_high => high,
                        None if along_v && !up && has_low => low,
                        None if along_v && !around => off,
                        None => li,
                    })
                    .collect();
                // A region ends on all sides or on none: a few rays may slip
                // through where two pieces meet.
                let lost = to.iter().filter(|x| **x == off).count();
                if lost > 0 {
                    let gone = lost * 2 > to.len();
                    to.retain(|x| (*x == off) == gone);
                }
                for to in to {
                    let (a, b) = (find(&mut root, li), find(&mut root, to));
                    root[a] = b;
                }
            }
        }
        let bad = find(&mut root, off);
        let mut out: Vec<(usize, Vec<usize>)> = vec![];
        for i in 0..n {
            let r = find(&mut root, i);
            if r == bad {
                continue;
            }
            match out.iter_mut().find(|x| x.0 == r) {
                Some(x) => x.1.push(i),
                None => out.push((r, vec![i])),
            }
        }
        let mut out: Vec<Vec<usize>> = out.into_iter().map(|x| x.1).collect();
        if around {
            // Holes in a surface that closes both ways: from one, a ray comes
            // back to it round the surface, but all are in what is left.
            let hole = |i: &usize| self.rounds[*i].wind == DVec2::ZERO && (self.rounds[*i].area() < 0.0) != flip;
            let (holes, mut rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|g| g.iter().all(hole));
            if !holes.is_empty() {
                rest.push(holes.concat());
            }
            return rest;
        }
        out.retain(|g| !g.is_empty());
        out
    }
}

impl Fac {
    /// The box it fills, with nothing to spare.
    pub fn tight_bbox(&self) -> Bbox {
        *self.tight.get_or_init(|| self.tight())
    }
    fn tight(&self) -> Bbox {
        let mut b = self.cos().fold(Bbox::EMPTY, |b, c| b.join(c.e.tight_bbox()));
        if let Surf::Plane { .. } | Surf::Cylinder { .. } = self.s {
            return b;
        }
        for p in self.trim().extremes() {
            if self.trim().has(self, p, TOL) != Side::Out {
                b = b.with(p);
            }
        }
        if let Surf::Sheet(sheet) = &self.s {
            let t = self.tris(Fine { chord: 0.002, angle: 0.2, relative: true });
            for d in DVec3::AXES.into_iter().flat_map(|a| [a, -a]) {
                let Some(mut p) = t.p.iter().copied().max_by(|a, b| a.dot(d).total_cmp(&b.dot(d))) else { continue };
                // Up from there, if the top is within the face; else it is
                // on an edge.
                let q = highest(sheet, self.s.uv(p), d);
                if q.dot(d) > p.dot(d) && self.trim().has(self, q, TOL) != Side::Out {
                    p = q;
                }
                b = b.with(p);
            }
        }
        b
    }
    /// A point well inside the face.
    pub fn inner(&self) -> DVec3 {
        self.inners(1)[0]
    }
    /// A few points well inside the face.
    pub fn inners(&self, n: usize) -> Vec<DVec3> {
        let t = self.tris(Fine { chord: 0.02, angle: 0.5, relative: true });
        let mut v: Vec<(f64, DVec3)> = t
            .t
            .iter()
            .map(|k| {
                let p = k.map(|i| t.p[i as usize]);
                let s = [p[0].distance(p[1]), p[1].distance(p[2]), p[2].distance(p[0])];
                let a = (p[1] - p[0]).cross(p[2] - p[0]).length();
                // Wide ones: area over the longest side.
                (a / s.iter().copied().fold(1e-300, f64::max), (p[0] + p[1] + p[2]) / 3.0)
            })
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = vec![];
        for (_, p) in v.iter().take(12.max(n * 2)) {
            let q = self.s.foot(*p);
            if self.trim().has(self, q, TOL) == Side::In {
                out.push(q);
                if out.len() == n {
                    return out;
                }
            }
        }
        if out.is_empty() {
            // Too thin for triangles as coarse as those: from the edges in.
            let mut c: Vec<&Co> = self.cos().collect();
            c.sort_by(|a, b| b.e.length().total_cmp(&a.e.length()));
            let size = self.bbox().size();
            for k in [0.1, 0.03, 0.01, 3e-3, 1e-3, 3e-4, 1e-4, 1e-5] {
                for c in c.iter().take(6) {
                    let t = 0.5 * (c.e.a + c.e.b);
                    let p = c.e.c.p(t);
                    let q = self.s.foot(p + self.normal(p).cross(c.dir(t)) * (k * size));
                    if self.trim().has(self, q, TOL) == Side::In {
                        return vec![q];
                    }
                }
            }
            out.push(v.first().map(|x| self.s.foot(x.1)).unwrap_or_else(|| self.loops.first().map_or(self.s.p(0.3, 0.3), |l| l[0].e.mid())));
        }
        out
    }
}

/// The point of a spline surface that is farthest along `d`, near a place.
fn highest(s: &crate::nurbs::Sheet, q: DVec2, d: DVec3) -> DVec3 {
    let [(a, b), (c, e)] = s.range();
    let hold = |q: DVec2| DVec2::new(if s.closed_u { wrap(q.x, a, b - a) } else { q.x.clamp(a, b) }, if s.closed_v { wrap(q.y, c, e - c) } else { q.y.clamp(c, e) });
    let mut q = hold(q);
    for _ in 0..40 {
        let [p, su, sv, suu, suv, svv] = s.eval(q.x, q.y);
        let (gu, gv) = (su.dot(d), sv.dot(d));
        let (hu, hx, hv) = (suu.dot(d), suv.dot(d), svv.dot(d));
        let det = hu * hv - hx * hx;
        let mut step = if hu < 0.0 && det > 1e-12 * hu * hv { DVec2::new(-gu * hv + gv * hx, -gv * hu + gu * hx) / det } else { DVec2::new(gu / su.length_squared().max(1e-30), gv / sv.length_squared().max(1e-30)) * (p.length() * 0.01 + 0.1) };
        step = step.clamp(DVec2::new(a - b, c - e) * 0.1, DVec2::new(b - a, e - c) * 0.1);
        let mut up = false;
        for _ in 0..8 {
            let n = hold(q + step);
            let g = (s.eval(n.x, n.y)[0] - p).dot(d);
            if g > 0.0 {
                up = g > 1e-13 * (1.0 + p.length());
                q = n;
                break;
            }
            step *= 0.3;
        }
        if !up {
            break;
        }
    }
    s.eval(q.x, q.y)[0]
}
