//! Points divided into tetrahedra, one point at a time (Bowyer and Watson),
//! with exact tests so that flat and round arrangements do no harm.

use glam::DVec3;
use robust::{Coord3D, insphere, orient3d};

pub const NONE: u32 = u32::MAX;

fn c(p: DVec3) -> Coord3D<f64> {
    Coord3D { x: p.x, y: p.y, z: p.z }
}

/// Positive where `d` is on the side that makes a, b, c, d a right one.
pub fn orient(a: DVec3, b: DVec3, d: DVec3, e: DVec3) -> f64 {
    orient3d(c(a), c(b), c(d), c(e))
}

/// The corners of the side across from corner i, so that it and the corner
/// make a right tetrahedron again: (side, corner).
pub const SIDES: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];

pub struct Delaunay {
    pub points: Vec<DVec3>,
    pub tets: Vec<[u32; 4]>,
    /// The neighbour across from each corner.
    pub next: Vec<[u32; 4]>,
    pub live: Vec<bool>,
    free: Vec<u32>,
    last: u32,
    mark: Vec<u32>,
    turn: u32,
    /// No point goes nearer than this to another.
    pub near: f64,
}

impl Delaunay {
    /// Room for points in this box. The first four points are far corners.
    pub fn new(lo: DVec3, hi: DVec3) -> Self {
        let (m, s) = ((lo + hi) / 2.0, (hi - lo).max_element().max(1e-9) * 40.0);
        let far = [DVec3::new(-1.0, -1.0, -1.0), DVec3::new(1.0, 1.0, -1.0), DVec3::new(1.0, -1.0, 1.0), DVec3::new(-1.0, 1.0, 1.0)].map(|d| m + d * s);
        let mut t = [0u32, 1, 2, 3];
        if orient(far[0], far[1], far[2], far[3]) < 0.0 {
            t.swap(0, 1);
        }
        Self { points: far.to_vec(), tets: vec![t], next: vec![[NONE; 4]], live: vec![true], free: vec![], last: 0, mark: vec![0], turn: 0, near: 0.0 }
    }

    pub fn corners(&self, t: u32) -> [DVec3; 4] {
        self.tets[t as usize].map(|i| self.points[i as usize])
    }

    /// The tetrahedron that a point is in.
    pub fn locate(&self, p: DVec3) -> Option<u32> {
        let mut t = self.last;
        if !self.live[t as usize] {
            t = self.live.iter().position(|l| *l)? as u32;
        }
        let mut turn = 0usize;
        'walk: for _ in 0..200_000 {
            let v = self.corners(t);
            turn = turn.wrapping_mul(5).wrapping_add(1);
            for k in 0..4 {
                let i = (k + turn) % 4;
                let s = SIDES[i];
                if orient(v[s[0]], v[s[1]], v[s[2]], p) < 0.0 {
                    let n = self.next[t as usize][i];
                    if n == NONE {
                        return None;
                    }
                    t = n;
                    continue 'walk;
                }
            }
            return Some(t);
        }
        None
    }

    fn inside_ball(&self, t: u32, p: DVec3) -> bool {
        let v = self.corners(t);
        insphere(c(v[0]), c(v[1]), c(v[2]), c(v[3]), c(p)) > 0.0
    }

    /// Add a point; its number, and the tetrahedra that are new in `fresh`.
    /// None where a point is already, or outside.
    pub fn insert(&mut self, p: DVec3, fresh: &mut Vec<u32>) -> Option<u32> {
        fresh.clear();
        let start = self.locate(p)?;
        if self.corners(start).contains(&p) {
            return None;
        }
        self.turn += 1;
        let mut cave = vec![start];
        self.mark[start as usize] = self.turn;
        let mut i = 0;
        while i < cave.len() {
            for n in self.next[cave[i] as usize] {
                if n != NONE && self.mark[n as usize] != self.turn && self.inside_ball(n, p) {
                    self.mark[n as usize] = self.turn;
                    cave.push(n);
                }
            }
            i += 1;
        }
        // Every side of the hollow must be seen from the point: where it is
        // in line with one, what lies behind goes too.
        loop {
            let before = cave.len();
            let mut i = 0;
            while i < cave.len() {
                let t = cave[i] as usize;
                for k in 0..4 {
                    let n = self.next[t][k];
                    if n != NONE && self.mark[n as usize] == self.turn {
                        continue;
                    }
                    let (v, s) = (self.corners(t as u32), SIDES[k]);
                    if orient(v[s[0]], v[s[1]], v[s[2]], p) <= 0.0 {
                        if n == NONE {
                            return None;
                        }
                        self.mark[n as usize] = self.turn;
                        cave.push(n);
                    }
                }
                i += 1;
            }
            if cave.len() == before {
                break;
            }
        }
        // (That may take in all around another point, which would be lost.)
        let id = self.points.len() as u32;
        let mut rim: Vec<([u32; 3], u32)> = vec![];
        for &t in &cave {
            for k in 0..4 {
                let n = self.next[t as usize][k];
                if n == NONE || self.mark[n as usize] != self.turn {
                    rim.push((SIDES[k].map(|j| self.tets[t as usize][j]), n));
                }
            }
        }
        let mut on: Vec<u32> = rim.iter().flat_map(|r| r.0).collect();
        on.sort_unstable();
        on.dedup();
        if cave.iter().any(|t| self.tets[*t as usize].iter().any(|v| on.binary_search(v).is_err())) || rim.len() + 4 != 2 * on.len() || on.iter().any(|v| self.points[*v as usize].distance(p) < self.near) {
            return None;
        }
        self.points.push(p);
        let mut open: Vec<((u32, u32), u32, usize)> = Vec::with_capacity(rim.len() * 3);
        // Neighbours are still told by the old numbers: change those first.
        for &t in &cave {
            self.live[t as usize] = false;
        }
        let made: Vec<u32> = rim
            .iter()
            .map(|_| match self.free.pop() {
                Some(t) => t,
                None => {
                    self.tets.push([0; 4]);
                    self.next.push([NONE; 4]);
                    self.live.push(false);
                    self.mark.push(0);
                    self.tets.len() as u32 - 1
                }
            })
            .collect();
        // Which side of the neighbour looks here, found by its corners.
        for ((s, n), &t) in rim.iter().zip(&made) {
            self.tets[t as usize] = [s[0], s[1], s[2], id];
            self.next[t as usize] = [NONE, NONE, NONE, *n];
            if *n != NONE {
                let k = (0..4).find(|&k| !s.contains(&self.tets[*n as usize][k])).unwrap();
                self.next[*n as usize][k] = t;
            }
            self.live[t as usize] = true;
            for k in 0..3 {
                let (a, b) = (s[(k + 1) % 3], s[(k + 2) % 3]);
                open.push(((a.min(b), a.max(b)), t, k));
            }
        }
        open.sort_unstable();
        for w in open.chunks_exact(2) {
            self.next[w[0].1 as usize][w[0].2] = w[1].1;
            self.next[w[1].1 as usize][w[1].2] = w[0].1;
        }
        self.free.extend(&cave);
        self.last = made[0];
        fresh.extend(made);
        Some(id)
    }
}

/// The middle of the ball through four points, and how large it is.
pub fn ball(v: [DVec3; 4]) -> Option<(DVec3, f64)> {
    let [a, b, c, d] = v;
    let (b, c, d) = (b - a, c - a, d - a);
    let det = 2.0 * b.dot(c.cross(d));
    let size = b.length() * c.length() * d.length();
    if det.abs() < 1e-14 * size {
        return None;
    }
    let m = (c.cross(d) * b.length_squared() + d.cross(b) * c.length_squared() + b.cross(c) * d.length_squared()) / det;
    Some((a + m, m.length()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_on_a_grid_fill_their_box() {
        // As flat and as round as can be.
        let mut d = Delaunay::new(DVec3::ZERO, DVec3::splat(4.0));
        let mut fresh = vec![];
        for i in 0..125 {
            let i = (i * 67) % 125;
            assert!(d.insert(DVec3::new((i % 5) as f64, (i / 5 % 5) as f64, (i / 25) as f64), &mut fresh).is_some());
        }
        let mut whole = 0.0;
        for t in 0..d.tets.len() as u32 {
            if d.live[t as usize] {
                let v = d.corners(t);
                assert!(orient(v[0], v[1], v[2], v[3]) > 0.0);
                for k in 0..4 {
                    let n = d.next[t as usize][k];
                    assert!(n == NONE || d.next[n as usize].contains(&t));
                }
                if d.tets[t as usize].iter().all(|i| *i > 3) {
                    whole += (v[1] - v[0]).cross(v[2] - v[0]).dot(v[3] - v[0]).abs() / 6.0;
                }
            }
        }
        assert!((whole - 64.0).abs() < 1e-9, "{whole}");
    }
}
