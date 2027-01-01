//! What a feature makes, coming to be from one end to the other: along the
//! path of a sweep, from profile to profile, away from where it was picked.

use std::collections::HashMap;

use bevy::math::{DVec2, DVec3, IVec3, Vec3};
use mendy_document::profile::{Region, Seg, fill_triangles};

/// How it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// New material, beside the model as it was.
    Solid,
    /// What is taken away: seen through the model as it was.
    Over,
    /// On the new model, whose skin it is.
    Skin,
}

/// A corner of a triangle: where it is, its normal, and when it is there (0
/// to 1).
type Corner = (Vec3, Vec3, f32);

pub struct Wave {
    pub look: Look,
    pub color: [f32; 4],
    /// It is closed where it has come to.
    solid: bool,
    /// The body each triangle is of.
    bodies: Vec<usize>,
    tris: Vec<[Corner; 3]>,
    lines: Vec<Vec<(Vec3, f32)>>,
    /// Its front, at even steps.
    tips: Vec<Vec3>,
}

const STEPS: usize = 24;

impl Wave {
    /// `key`: the smaller, the sooner. `solid`: it is closed where it has
    /// come to, each body for itself (the one each triangle is of).
    pub fn of(look: Look, color: [f32; 4], solid: Option<Vec<usize>>, tris: &[[(Vec3, Vec3); 3]], lines: &[Vec<Vec3>], key: impl Fn(DVec3) -> f64) -> Option<Wave> {
        let raw: Vec<[f64; 3]> = tris.iter().map(|t| t.map(|c| key(c.0.as_dvec3()))).collect();
        let (lo, hi) = raw.iter().flatten().filter(|k| k.is_finite()).fold((f64::MAX, f64::MIN), |(a, b), k| (a.min(*k), b.max(*k)));
        if tris.is_empty() || lo > hi {
            return None;
        }
        let of = |k: f64| if hi - lo > 1e-9 && k.is_finite() { (((k - lo) / (hi - lo)) as f32).clamp(0.0, 1.0) } else { 0.0 };
        let (a, b) = tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), c| (a.min(c.0), b.max(c.0)));
        let whole = a.distance(b);
        let tris: Vec<[Corner; 3]> = tris
            .iter()
            .zip(&raw)
            .map(|(t, k)| {
                let mut k = k.map(of);
                // Where a ring closes, its end is beside its beginning. (A
                // long triangle does go from one end to the other.)
                let most = k.iter().copied().fold(0.0, f32::max);
                if most - k.iter().copied().fold(1.0, f32::min) > 0.6 && raw.len() > 60 && [(0, 1), (1, 2), (2, 0)].iter().all(|(a, b)| t[*a].0.distance(t[*b].0) < whole * 0.3) {
                    k = [most; 3];
                }
                [0, 1, 2].map(|i| (t[i].0, t[i].1, k[i]))
            })
            .collect();
        let lines = lines.iter().map(|l| l.iter().map(|p| (*p, of(key(p.as_dvec3())))).collect()).collect();
        // The middle of what is there at each step.
        let mut sums = vec![(Vec3::ZERO, 0.0f32); STEPS + 1];
        for t in &tris {
            // At the ends the corners there; between them where it is cut.
            for c in t.iter().filter(|c| c.2 <= 0.0 || c.2 >= 1.0) {
                let s = &mut sums[if c.2 <= 0.0 { 0 } else { STEPS }];
                *s = (s.0 + c.0, s.1 + 1.0);
            }
            let (lo, hi) = t.iter().fold((1.0f32, 0.0f32), |(a, b), c| (a.min(c.2), b.max(c.2)));
            for i in ((lo * STEPS as f32).ceil() as usize).max(1)..=((hi * STEPS as f32).floor() as usize).min(STEPS - 1) {
                let e = i as f32 / STEPS as f32;
                let cut: Vec<Vec3> = (0..3).map(|k| (t[k], t[(k + 1) % 3])).filter(|(a, b)| (a.2 <= e) != (b.2 <= e)).map(|(a, b)| a.0.lerp(b.0, (e - a.2) / (b.2 - a.2))).collect();
                if let [a, b] = cut[..] {
                    let l = a.distance(b);
                    sums[i] = (sums[i].0 + (a + b) / 2.0 * l, sums[i].1 + l);
                }
            }
        }
        let mut tips: Vec<Vec3> = vec![];
        for s in sums {
            match (s.1 > 0.0, tips.last()) {
                (true, _) => tips.push(s.0 / s.1),
                (false, Some(l)) => tips.push(*l),
                _ => {}
            }
        }
        let (solid, bodies) = (solid.is_some(), solid.unwrap_or_default());
        Some(Wave { look, color, solid, bodies, tris, lines, tips })
    }

    /// Where its front is.
    pub fn tip(&self, e: f64) -> DVec3 {
        let x = e.clamp(0.0, 1.0) as f32 * (self.tips.len() - 1) as f32;
        let i = (x as usize).min(self.tips.len() - 1);
        let b = self.tips[(i + 1).min(self.tips.len() - 1)];
        self.tips[i].lerp(b, x - i as f32).as_dvec3()
    }

    /// The triangles that are there, with their normals.
    pub fn there(&self, e: f64) -> Vec<[(Vec3, Vec3); 3]> {
        let e = e as f32;
        let mut out = Vec::with_capacity(self.tris.len());
        let mut front: HashMap<usize, Vec<[Vec3; 2]>> = HashMap::new();
        for (n, t) in self.tris.iter().enumerate() {
            if t.iter().all(|c| c.2 <= e) {
                out.push(t.map(|c| (c.0, c.1)));
            } else if t.iter().any(|c| c.2 < e) {
                // Cut off at the front.
                let mut poly: Vec<(Vec3, Vec3)> = vec![];
                let mut cut: Vec<Vec3> = vec![];
                for i in 0..3 {
                    let (a, b) = (t[i], t[(i + 1) % 3]);
                    if a.2 <= e {
                        poly.push((a.0, a.1));
                    }
                    if (a.2 <= e) != (b.2 <= e) {
                        let k = ((e - a.2) / (b.2 - a.2)).clamp(0.0, 1.0);
                        poly.push((a.0.lerp(b.0, k), a.1.lerp(b.1, k)));
                        cut.push(a.0.lerp(b.0, k));
                    }
                }
                if let [a, b] = cut[..] {
                    front.entry(self.bodies.get(n).copied().unwrap_or(0)).or_default().push([a, b]);
                }
                for i in 2..poly.len() {
                    out.push([poly[0], poly[i - 1], poly[i]]);
                }
            }
        }
        if self.solid && e < 1.0 {
            front.values().for_each(|f| out.extend(closed(f)));
        }
        out
    }

    /// The edges that are there.
    pub fn edges(&self, e: f64) -> Vec<Vec<Vec3>> {
        let e = e as f32;
        let mut out = vec![];
        for l in &self.lines {
            let mut now: Vec<Vec3> = vec![];
            for (i, p) in l.iter().enumerate() {
                let before = i.checked_sub(1).map(|i| l[i]);
                if let Some(q) = before.filter(|q| (q.1 <= e) != (p.1 <= e)) {
                    now.push(q.0.lerp(p.0, ((e - q.1) / (p.1 - q.1)).clamp(0.0, 1.0)));
                }
                if p.1 <= e {
                    now.push(p.0);
                } else if now.len() > 1 {
                    out.push(std::mem::take(&mut now));
                } else {
                    now.clear();
                }
            }
            if now.len() > 1 {
                out.push(now);
            }
        }
        out
    }
}

/// The cross section whose outline these pieces are.
fn closed(front: &[[Vec3; 2]]) -> Vec<[(Vec3, Vec3); 3]> {
    if front.is_empty() || front.len() > 4000 {
        return vec![];
    }
    let (lo, hi) = front.iter().flatten().fold((front[0][0], front[0][0]), |(a, b), p| (a.min(*p), b.max(*p)));
    let size = lo.distance(hi).max(1e-6);
    let near = size * 1e-4;
    let cell = |p: Vec3| ((p - lo) / near).round().as_ivec3();
    // The pieces at each point (and beside it, for the rounding).
    let mut at: HashMap<IVec3, Vec<usize>> = HashMap::new();
    for (i, s) in front.iter().enumerate().filter(|(_, s)| s[0].distance(s[1]) > near) {
        s.iter().for_each(|p| at.entry(cell(*p)).or_default().push(i));
    }
    let mut used = vec![false; front.len()];
    let next = |end: Vec3, used: &mut Vec<bool>| {
        for d in 0..27 {
            let c = cell(end) + IVec3::new(d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1);
            if let Some(i) = at.get(&c).and_then(|l| l.iter().copied().find(|i| !used[*i])) {
                used[i] = true;
                let [a, b] = front[i];
                return Some(if a.distance(end) < b.distance(end) { b } else { a });
            }
        }
        None
    };
    let mut loops: Vec<Vec<DVec3>> = vec![];
    for i in 0..front.len() {
        if used[i] || front[i][0].distance(front[i][1]) <= near {
            continue;
        }
        used[i] = true;
        let mut l = vec![front[i][0], front[i][1]];
        // (An open one ends at the body it grows from, which closes it.)
        for _ in 0..2 {
            while let Some(p) = next(l[l.len() - 1], &mut used) {
                l.push(p);
            }
            l.reverse();
        }
        if l.len() > 3 {
            loops.push(l.into_iter().map(|p| p.as_dvec3()).collect());
        }
    }
    // Each in its plane; what lies within another is a hole of it.
    let normal = |l: &[DVec3]| l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| a.cross(*b)).sum::<DVec3>();
    loops.retain(|l| {
        let (n, c) = (normal(l).normalize_or_zero(), l.iter().sum::<DVec3>() / l.len() as f64);
        n != DVec3::ZERO && l.iter().all(|p| (*p - c).dot(n).abs() < size as f64 * 0.15)
    });
    loops.sort_by(|a, b| normal(b).length().total_cmp(&normal(a).length()));
    let mut done: Vec<(DVec3, DVec3, DVec3, DVec3, Vec<DVec2>, Vec<Vec<DVec2>>)> = vec![];
    for l in &loops {
        let inside = done.iter_mut().find(|d| {
            let q = l[0] - d.0;
            let p = DVec2::new(q.dot(d.1), q.dot(d.2));
            let n = d.4.len();
            q.dot(d.3).abs() < size as f64 * 0.05 && (0..n).filter(|i| { let (a, b) = (d.4[*i], d.4[(i + 1) % n]); (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x }).count() % 2 == 1
        });
        if let Some(d) = inside {
            d.5.push(l.iter().map(|p| DVec2::new((*p - d.0).dot(d.1), (*p - d.0).dot(d.2))).collect());
            continue;
        }
        let n = normal(l).normalize();
        let (o, x) = (l[0], n.any_orthonormal_vector());
        let y = n.cross(x);
        done.push((o, x, y, n, l.iter().map(|p| DVec2::new((*p - o).dot(x), (*p - o).dot(y))).collect(), vec![]));
    }
    let lines = |l: &[DVec2]| l.iter().zip(l.iter().cycle().skip(1)).filter(|(a, b)| a.distance(**b) > 1e-9).map(|(a, b)| Seg::Line(*a, *b)).collect();
    let mut out = vec![];
    for (o, x, y, n, outer, holes) in &done {
        let r = Region { outer: lines(outer), holes: holes.iter().map(|h| lines(h)).collect() };
        out.extend(fill_triangles(&r).into_iter().map(|t| t.map(|p| ((*o + *x * p.x + *y * p.y).as_vec3(), n.as_vec3()))));
    }
    out
}

/// How far along a line the place nearest to a point is.
pub fn along(path: &[DVec3], p: DVec3) -> f64 {
    let (mut best, mut at, mut gone) = (f64::MAX, 0.0, 0.0);
    for w in path.windows(2) {
        let d = w[1] - w[0];
        let (l, k) = (d.length(), ((p - w[0]).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0));
        let off = p.distance_squared(w[0] + d * k);
        if off < best {
            (best, at) = (off, gone + l * k);
        }
        gone += l;
    }
    at
}

/// Lines that meet end to end as one, from the end that is nearest to `from`.
pub fn chain(mut lines: Vec<Vec<DVec3>>, from: DVec3) -> Vec<DVec3> {
    lines.retain(|l| l.len() > 1);
    let (mut out, mut end) = (vec![], from);
    while !lines.is_empty() {
        let ends = |l: &Vec<DVec3>| (l[0].distance(end), l[l.len() - 1].distance(end));
        let near = |l: &Vec<DVec3>| ends(l).0.min(ends(l).1);
        let i = (0..lines.len()).min_by(|a, b| near(&lines[*a]).total_cmp(&near(&lines[*b]))).unwrap_or(0);
        let mut l = lines.swap_remove(i);
        if ends(&l).1 < ends(&l).0 {
            l.reverse();
        }
        end = l[l.len() - 1];
        out.extend(l);
    }
    // Enough for a picture.
    let n = out.len();
    if n > 240 { (0..240).map(|i| out[i * (n - 1) / 239]).collect() } else { out }
}
