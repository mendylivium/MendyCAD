//! Tetrahedra made rounder: sides swapped around the flat ones, and points
//! moved, those of a face along it.

use crate::mesh::SIDES;
use glam::DVec3;
use crate::same::HashMap;

pub fn volume(v: [DVec3; 4]) -> f64 {
    (v[1] - v[0]).cross(v[2] - v[0]).dot(v[3] - v[0]) / 6.0
}

/// 1 for a regular one, 0 flat, below that inside out.
pub fn roundness(v: [DVec3; 4]) -> f64 {
    let l: f64 = SIDES.iter().map(|(a, b)| v[*a].distance_squared(v[*b])).sum::<f64>() / 6.0;
    volume(v) * 6.0 * std::f64::consts::SQRT_2 / l.powf(1.5)
}

pub fn sorted(mut s: [u32; 3]) -> [u32; 3] {
    s.sort_unstable();
    s
}

/// Whether two orders of the same four are alike (flat ones have no hand to
/// be told by).
fn even(v: [u32; 4], w: [u32; 4]) -> bool {
    let p = w.map(|x| v.iter().position(|y| *y == x).unwrap());
    (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).filter(|(i, j)| p[*i] > p[*j]).count() % 2 == 0
}

pub struct Better<'a> {
    pub points: &'a mut Vec<DVec3>,
    /// All right-handed.
    pub tets: Vec<[u32; 4]>,
    /// The outer sides, and the face each lies on.
    pub skin: HashMap<[u32; 3], u32>,
    around: Vec<Vec<u32>>,
    live: Vec<bool>,
}

const GOOD: f64 = 0.28;

impl<'a> Better<'a> {
    pub fn new(points: &'a mut Vec<DVec3>, tets: Vec<[u32; 4]>, skin: HashMap<[u32; 3], u32>) -> Self {
        let mut around = vec![vec![]; points.len()];
        for (i, t) in tets.iter().enumerate() {
            t.iter().for_each(|v| around[*v as usize].push(i as u32));
        }
        Self { live: vec![true; tets.len()], points, tets, skin, around }
    }

    fn at(&self, t: [u32; 4]) -> [DVec3; 4] {
        t.map(|i| self.points[i as usize])
    }

    fn how(&self, t: u32) -> f64 {
        roundness(self.at(self.tets[t as usize]))
    }

    /// `slide`: where a point of the skin may go, near there.
    pub fn run(&mut self, slide: &dyn Fn(u32, DVec3) -> Option<DVec3>, inside: &dyn Fn(u32) -> bool) {
        for round in 0..5 {
            let mut bad: Vec<(f64, u32)> = (0..self.tets.len() as u32).filter(|t| self.live[*t as usize]).map(|t| (self.how(t), t)).filter(|x| x.0 < GOOD).collect();
            if bad.is_empty() {
                break;
            }
            bad.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, t) in &bad {
                self.swap(*t);
            }
            let mut pts: Vec<u32> = (0..self.tets.len() as u32).filter(|t| self.live[*t as usize] && self.how(*t) < GOOD).flat_map(|t| self.tets[t as usize]).collect();
            pts.sort_unstable();
            pts.dedup();
            for v in pts {
                self.shift(v, slide, inside(v), round);
            }
        }
        let live = std::mem::take(&mut self.live);
        let mut k = 0;
        self.tets.retain(|_| {
            k += 1;
            live[k - 1]
        });
    }

    fn put(&mut self, old: &[u32], new: &[[u32; 4]]) {
        for &t in old {
            self.live[t as usize] = false;
            for v in self.tets[t as usize] {
                self.around[v as usize].retain(|x| *x != t);
            }
        }
        for n in new {
            let id = self.tets.len() as u32;
            self.tets.push(*n);
            self.live.push(true);
            n.iter().for_each(|v| self.around[*v as usize].push(id));
        }
    }

    fn swap(&mut self, t: u32) {
        if !self.live[t as usize] {
            return;
        }
        let v = self.tets[t as usize];
        let mut best: Option<(f64, Vec<u32>, Vec<[u32; 4]>, Option<([[u32; 3]; 2], [[u32; 3]; 2], u32)>)> = None;
        for (i, j) in SIDES {
            if let Some(x) = self.without_edge(v[i], v[j]) && best.as_ref().is_none_or(|b| x.0 > b.0) {
                best = Some(x);
            }
        }
        for k in 0..4 {
            if let Some((q, old, new)) = self.without_side(t, k) && best.as_ref().is_none_or(|b| q > b.0) {
                best = Some((q, old, new, None));
            }
        }
        if let Some((_, old, new, skin)) = best {
            self.put(&old, &new);
            if let Some((gone, come, f)) = skin {
                gone.iter().for_each(|s| {
                    self.skin.remove(&sorted(*s));
                });
                come.iter().for_each(|s| {
                    self.skin.insert(sorted(*s), f);
                });
            }
        }
    }

    /// Two that share a side made into three around the line between their
    /// other corners.
    fn without_side(&self, t: u32, k: usize) -> Option<(f64, Vec<u32>, Vec<[u32; 4]>)> {
        let v = self.tets[t as usize];
        let s = crate::delaunay::SIDES[k].map(|j| v[j]);
        let n = *self.around[s[0] as usize].iter().find(|n| **n != t && s.iter().all(|x| self.tets[**n as usize].contains(x)))?;
        let e = *self.tets[n as usize].iter().find(|x| !s.contains(x))?;
        if e == v[k] {
            return None;
        }
        let was = self.how(t).min(self.how(n));
        let new: Vec<[u32; 4]> = (0..3).map(|i| [s[i], s[(i + 1) % 3], e, v[k]]).collect();
        let q = new.iter().map(|t| roundness(self.at(*t))).fold(f64::MAX, f64::min);
        (q > was * 1.05 + 1e-3).then_some((q, vec![t, n], new))
    }

    /// Those around the edge a b made into others without it.
    #[allow(clippy::type_complexity)]
    fn without_edge(&self, a: u32, b: u32) -> Option<(f64, Vec<u32>, Vec<[u32; 4]>, Option<([[u32; 3]; 2], [[u32; 3]; 2], u32)>)> {
        let old: Vec<u32> = self.around[a as usize].iter().copied().filter(|t| self.tets[*t as usize].contains(&b)).collect();
        if old.len() > 9 {
            return None;
        }
        // The two others of each, in the order in which a, b, them is right.
        let mut links: Vec<(u32, u32)> = old.iter().map(|t| {
            let v = self.tets[*t as usize];
            let o: Vec<u32> = v.iter().copied().filter(|x| *x != a && *x != b).collect();
            if even(v, [a, b, o[0], o[1]]) { (o[0], o[1]) } else { (o[1], o[0]) }
        }).collect();
        let first = links.iter().map(|l| l.0).find(|x| !links.iter().any(|l| l.1 == *x)).unwrap_or(links[0].0);
        let mut ring = vec![first];
        while let Some(i) = links.iter().position(|l| l.0 == ring[ring.len() - 1]) {
            let l = links.swap_remove(i);
            ring.push(l.1);
        }
        if !links.is_empty() {
            return None;
        }
        let closed = ring[ring.len() - 1] == first;
        let mut skin = None;
        if closed {
            ring.pop();
        } else {
            // On the outside: only within one flat enough face.
            let (x, y) = (ring[0], ring[ring.len() - 1]);
            let (s, r) = ([a, b, x], [a, b, y]);
            let f = *self.skin.get(&sorted(s))?;
            if self.skin.get(&sorted(r)) != Some(&f) {
                return None;
            }
            let n = |s: [u32; 3]| { let p = s.map(|i| self.points[i as usize]); (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero() };
            let (was, now) = ([n([b, a, x]), n([a, b, y])], [n([a, y, x]), n([b, x, y])]);
            if was[0].dot(was[1]) < 0.985 || now[0].dot(now[1]) < 0.985 || was[0].dot(now[0]).abs() < 0.985 {
                return None;
            }
            let there = |s: [u32; 3]| self.around[s[0] as usize].iter().any(|t| !old.contains(t) && s.iter().all(|v| self.tets[*t as usize].contains(v)));
            if there([a, x, y]) || there([b, x, y]) || self.skin.contains_key(&sorted([a, x, y])) || self.skin.contains_key(&sorted([b, x, y])) {
                return None;
            }
            // (Only one flat one there: it just goes.)
            skin = Some(([s, r], [[a, x, y], [b, x, y]], f));
        }
        let was = old.iter().map(|t| self.how(*t)).fold(f64::MAX, f64::min);
        let n = ring.len();
        if n < 3 {
            // A single flat one on the outside is peeled off.
            return (n == 2 && !closed && old.len() == 1 && was < 0.05).then(|| (0.06, old, vec![], skin));
        }
        // The best way to divide the ring into triangles.
        let q = |i: usize, k: usize, j: usize| roundness(self.at([a, ring[i], ring[k], ring[j]])).min(roundness(self.at([b, ring[i], ring[j], ring[k]])));
        let mut best = vec![vec![(f64::MAX, 0usize); n]; n];
        for len in 2..n {
            for i in 0..n - len {
                let j = i + len;
                best[i][j] = (i + 1..j).map(|k| (q(i, k, j).min(best[i][k].0).min(best[k][j].0), k)).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
            }
        }
        let new_q = best[0][n - 1].0;
        if new_q <= was * 1.05 + 1e-3 || new_q <= 0.0 {
            return None;
        }
        let mut new = vec![];
        let mut stack = vec![(0, n - 1)];
        while let Some((i, j)) = stack.pop() {
            if j - i < 2 {
                continue;
            }
            let k = best[i][j].1;
            new.push([a, ring[i], ring[k], ring[j]]);
            new.push([b, ring[i], ring[j], ring[k]]);
            stack.extend([(i, k), (k, j)]);
        }
        Some((new_q, old, new, skin))
    }

    fn shift(&mut self, v: u32, slide: &dyn Fn(u32, DVec3) -> Option<DVec3>, inside: bool, round: usize) {
        let near = self.around[v as usize].clone();
        if near.is_empty() {
            return;
        }
        let was = self.points[v as usize];
        let worst = |s: &Self| near.iter().map(|t| s.how(*t)).fold(f64::MAX, f64::min);
        let start = worst(self);
        if start > GOOD {
            return;
        }
        let (mut best, mut at) = (start, was);
        let others: Vec<DVec3> = near.iter().flat_map(|t| self.tets[*t as usize]).filter(|i| *i != v).map(|i| self.points[i as usize]).collect();
        let mut step = others.iter().map(|p| p.distance(was)).fold(f64::MAX, f64::min) * 0.35;
        let middle = others.iter().sum::<DVec3>() / others.len() as f64;
        let attempt = |s: &mut Self, to: DVec3, best: &mut f64, at: &mut DVec3| {
            let Some(to) = (if inside { Some(to) } else { slide(v, to) }) else { return false };
            s.points[v as usize] = to;
            let w = worst(s);
            if w > *best + 1e-3 {
                (*best, *at) = (w, to);
                return true;
            }
            false
        };
        if inside {
            attempt(self, middle, &mut best, &mut at);
        }
        for _ in 0..if round > 1 { 10 } else { 6 } {
            let mut better = false;
            for d in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::ONE / 1.7321, DVec3::new(-0.577, 0.577, 0.577)] {
                for d in [d, -d] {
                    better |= attempt(self, at + d * step, &mut best, &mut at);
                }
            }
            if !better {
                step *= 0.5;
            }
        }
        self.points[v as usize] = at;
    }
}
