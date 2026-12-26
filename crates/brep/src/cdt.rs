//! Triangles between points in the plane, with edges that must be there
//! (constrained Delaunay), by putting in one point after another.

use glam::DVec2;
use robust::{Coord, incircle, orient2d};
use crate::hash::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

const NONE: usize = usize::MAX;

/// Asked for very often, of small numbers that mean no harm.
#[derive(Default)]
pub struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_usize(*x as usize);
        }
    }
    fn write_usize(&mut self, x: usize) {
        self.0 = (self.0.rotate_left(5) ^ x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

pub struct Cdt {
    pub p: Vec<DVec2>,
    pub t: Vec<[usize; 3]>,
    /// The triangle across from each corner.
    adj: Vec<[usize; 3]>,
    fixed: std::collections::HashSet<(usize, usize), BuildHasherDefault<Quick>>,
    last: usize,
    at: Vec<usize>,
    /// Those within the rim, kept up as points are added (empty if not asked
    /// for: see `hold`), and which have changed since it was emptied.
    pub within: Vec<bool>,
    pub touched: Vec<usize>,
}

fn c(p: DVec2) -> Coord<f64> {
    Coord { x: p.x, y: p.y }
}

pub fn orient(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    orient2d(c(a), c(b), c(p))
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

impl Cdt {
    pub fn new(lo: DVec2, hi: DVec2) -> Cdt {
        let m = (lo + hi) * 0.5;
        let r = (hi - lo).max_element().max(1e-9) * 1000.0;
        let p = vec![m + DVec2::new(-r * 1.7, -r), m + DVec2::new(r * 1.7, -r), m + DVec2::new(0.0, r * 2.0)];
        Cdt { p, t: vec![[0, 1, 2]], adj: vec![[NONE; 3]], fixed: Default::default(), last: 0, at: vec![0, 0, 0], within: vec![], touched: vec![] }
    }
    fn find(&mut self, q: DVec2) -> (usize, Option<usize>) {
        let mut t = self.last;
        let mut from = NONE;
        for step in 0..4 * self.t.len() + 16 {
            let v = self.t[t];
            let mut go = NONE;
            for k in 0..3 {
                let i = (k + step) % 3;
                let n = self.adj[t][i];
                if n == from && n != NONE {
                    continue;
                }
                if n != NONE && orient(self.p[v[(i + 1) % 3]], self.p[v[(i + 2) % 3]], q) < 0.0 {
                    go = n;
                    break;
                }
            }
            if go == NONE {
                break;
            }
            from = t;
            t = go;
        }
        // (Among fixed edges the way there may go round in circles.)
        let holds = |t: usize| { let v = self.t[t]; (0..3).all(|i| orient(self.p[v[(i + 1) % 3]], self.p[v[(i + 2) % 3]], q) >= 0.0) };
        if !holds(t) {
            t = (0..self.t.len()).find(|t| holds(*t)).unwrap_or(t);
        }
        let v = self.t[t];
        let on = (0..3).find(|i| orient(self.p[v[(i + 1) % 3]], self.p[v[(i + 2) % 3]], q) == 0.0);
        (t, on)
    }
    /// The same, where it is known to be near a triangle.
    pub fn add_near(&mut self, q: DVec2, t: usize) -> usize {
        self.last = t;
        self.add(q)
    }
    /// The index of the point; that of one already there, if any.
    pub fn add(&mut self, q: DVec2) -> usize {
        if !q.is_finite() {
            return 0;
        }
        let (t, on) = self.find(q);
        self.last = t;
        for v in self.t[t] {
            if self.p[v] == q {
                return v;
            }
        }
        let n = self.p.len();
        self.p.push(q);
        self.at.push(t);
        let mut check = vec![];
        if let Some(i) = on {
            // On an edge: both triangles in two.
            let [a, b, d] = [self.t[t][i], self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]];
            let o = self.adj[t][i];
            let (n_ab, n_da) = (self.adj[t][(i + 2) % 3], self.adj[t][(i + 1) % 3]);
            let split = self.fixed.remove(&key(b, d));
            if split {
                self.fixed.insert(key(b, n));
                self.fixed.insert(key(n, d));
            }
            let t2 = self.t.len();
            self.t[t] = [a, b, n];
            self.t.push([a, n, d]);
            self.adj.push([NONE, n_da, t]);
            self.new_of(t);
            self.adj[t] = [NONE, t2, n_ab];
            self.relink(n_da, t, t2);
            if o != NONE {
                let j = self.adj[o].iter().position(|x| *x == t).unwrap();
                // o = [e, d, b]
                let e = self.t[o][j];
                let (o_ed, o_be) = (self.adj[o][(j + 2) % 3], self.adj[o][(j + 1) % 3]);
                let o2 = self.t.len();
                self.t[o] = [e, d, n];
                self.t.push([e, n, b]);
                self.adj.push([t, o_be, o]);
                self.new_of(o);
                self.adj[o] = [t2, o2, o_ed];
                self.relink(o_be, o, o2);
                self.adj[t][0] = o2;
                self.adj[t2][0] = o;
                for (v, x) in [(e, o), (d, o), (n, o), (b, o2)] {
                    self.at[v] = x;
                }
                check.extend([(o, 2), (o2, 1)]);
            }
            for (v, x) in [(a, t), (b, t), (n, t), (d, t2)] {
                self.at[v] = x;
            }
            check.extend([(t, 2), (t2, 1)]);
        } else {
            let [a, b, d] = self.t[t];
            let [na, nb, nd] = self.adj[t];
            let (t1, t2) = (self.t.len(), self.t.len() + 1);
            self.t[t] = [a, b, n];
            self.t.push([b, d, n]);
            self.t.push([d, a, n]);
            self.adj[t] = [t1, t2, nd];
            self.adj.push([t2, t, na]);
            self.adj.push([t, t1, nb]);
            self.new_of(t);
            self.new_of(t);
            self.relink(na, t, t1);
            self.relink(nb, t, t2);
            for (v, x) in [(a, t), (b, t), (d, t1), (n, t)] {
                self.at[v] = x;
            }
            check.extend([(t, 2), (t1, 2), (t2, 2)]);
        }
        self.legal(check);
        n
    }
    /// The triangle just made is a part of `t`.
    fn new_of(&mut self, t: usize) {
        if !self.within.is_empty() {
            self.within.push(self.within[t]);
            self.touched.extend([t, self.within.len() - 1]);
        }
    }
    fn relink(&mut self, t: usize, old: usize, new: usize) {
        if t != NONE {
            for x in &mut self.adj[t] {
                if *x == old {
                    *x = new;
                }
            }
        }
    }
    /// Turn the edge across from corner `i` of `t`. Both triangles keep their
    /// numbers; corner `i` of `t` becomes corner 0.
    fn flip(&mut self, t: usize, i: usize) -> usize {
        let o = self.adj[t][i];
        let j = self.adj[o].iter().position(|x| *x == t).unwrap();
        let (a, b, d, e) = (self.t[t][i], self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3], self.t[o][j]);
        let (t_da, t_ab) = (self.adj[t][(i + 1) % 3], self.adj[t][(i + 2) % 3]);
        let (o_be, o_ed) = (self.adj[o][(j + 1) % 3], self.adj[o][(j + 2) % 3]);
        // o was [e, d, b]
        self.t[t] = [a, b, e];
        self.t[o] = [a, e, d];
        self.adj[t] = [o_be, o, t_ab];
        self.adj[o] = [o_ed, t_da, t];
        self.relink(o_be, o, t);
        self.relink(t_da, t, o);
        self.at[a] = t;
        self.at[b] = t;
        self.at[e] = t;
        self.at[d] = o;
        if !self.within.is_empty() {
            self.touched.extend([t, o]);
        }
        o
    }
    fn legal(&mut self, mut check: Vec<(usize, usize)>) {
        while let Some((t, i)) = check.pop() {
            let o = self.adj[t][i];
            if o == NONE {
                continue;
            }
            let v = self.t[t];
            let (a, b, d) = (v[i], v[(i + 1) % 3], v[(i + 2) % 3]);
            if self.fixed.contains(&key(b, d)) {
                continue;
            }
            let Some(j) = self.adj[o].iter().position(|x| *x == t) else { continue };
            let e = self.t[o][j];
            if incircle(c(self.p[a]), c(self.p[b]), c(self.p[d]), c(self.p[e])) > 0.0 {
                let o = self.flip(t, i);
                check.push((t, 0));
                check.push((o, 0));
            }
        }
    }
    /// The triangles around a point, with its corner in each.
    fn around(&self, v: usize) -> Vec<(usize, usize)> {
        let s = self.at[v];
        let mut out = vec![];
        let mut t = s;
        loop {
            let i = self.t[t].iter().position(|x| *x == v).unwrap();
            out.push((t, i));
            t = self.adj[t][(i + 1) % 3];
            if t == s {
                return out;
            }
            if t == NONE {
                break;
            }
        }
        t = self.adj[s][(out[0].1 + 2) % 3];
        while t != NONE && t != s {
            let i = self.t[t].iter().position(|x| *x == v).unwrap();
            out.push((t, i));
            t = self.adj[t][(i + 2) % 3];
        }
        out
    }
    /// Have the edge there. False if another such edge is in its way.
    pub fn fix(&mut self, a: usize, b: usize) -> bool {
        self.fix_by(a, b, 0)
    }
    fn fix_by(&mut self, a: usize, b: usize, deep: usize) -> bool {
        if deep > 400 {
            return false;
        }
        if a == b {
            return true;
        }
        let (pa, pb) = (self.p[a], self.p[b]);
        let mut first = None;
        for (t, i) in self.around(a) {
            let (x, y) = (self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
            if x == b || y == b {
                self.fixed.insert(key(a, b));
                return true;
            }
            let (ox, oy) = (orient(pa, pb, self.p[x]), orient(pa, pb, self.p[y]));
            for (o, v) in [(ox, x), (oy, y)] {
                if o == 0.0 && (self.p[v] - pa).dot(pb - pa) > 0.0 {
                    // Through another point.
                    return self.fix_by(a, v, deep + 1) & self.fix_by(v, b, deep + 1);
                }
            }
            if ox < 0.0 && oy > 0.0 {
                first = Some((t, i));
            }
        }
        let Some((mut t, mut i)) = first else { return false };
        // The edges it crosses.
        let mut cross = std::collections::VecDeque::new();
        loop {
            let (x, y) = (self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
            if self.fixed.contains(&key(x, y)) {
                return false;
            }
            cross.push_back((x, y));
            let o = self.adj[t][i];
            let j = self.adj[o].iter().position(|q| *q == t).unwrap();
            let e = self.t[o][j];
            if e == b {
                break;
            }
            let s = orient(pa, pb, self.p[e]);
            if s == 0.0 {
                return self.fix_by(a, e, deep + 1) & self.fix_by(e, b, deep + 1);
            }
            // o = [e, y, x]; go on across [e, x] or [y, e].
            t = o;
            i = if s > 0.0 { (j + 1) % 3 } else { (j + 2) % 3 };
        }
        let mut made = vec![];
        let mut tries = 0;
        while let Some((x, y)) = cross.pop_front() {
            tries += 1;
            if tries > 100_000 {
                return false;
            }
            let Some((t, i)) = self.edge(x, y) else { continue };
            let o = self.adj[t][i];
            let j = self.adj[o].iter().position(|q| *q == t).unwrap();
            let (p, e) = (self.t[t][i], self.t[o][j]);
            // Only where the two triangles are convex together.
            if orient(self.p[p], self.p[e], self.p[x]) * orient(self.p[p], self.p[e], self.p[y]) >= 0.0 {
                cross.push_back((x, y));
                continue;
            }
            self.flip(t, i);
            if (p == a && e == b) || (p == b && e == a) {
                continue;
            }
            let (sp, se) = (orient(pa, pb, self.p[p]), orient(pa, pb, self.p[e]));
            if p != a && p != b && e != a && e != b && sp * se < 0.0 {
                cross.push_back((p, e));
            } else {
                made.push((p, e));
            }
        }
        self.fixed.insert(key(a, b));
        for (x, y) in made {
            if let Some(k) = self.edge(x, y) {
                self.legal(vec![k]);
            }
        }
        true
    }
    /// A triangle with the edge, and the corner across from it.
    fn edge(&self, x: usize, y: usize) -> Option<(usize, usize)> {
        self.around(x).into_iter().find_map(|(t, i)| {
            if self.t[t][(i + 1) % 3] == y {
                Some((t, (i + 2) % 3))
            } else if self.t[t][(i + 2) % 3] == y {
                Some((t, (i + 1) % 3))
            } else {
                None
            }
        })
    }
    pub fn is_fixed(&self, a: usize, b: usize) -> bool {
        self.fixed.contains(&key(a, b))
    }
    /// Which triangles lie within the fixed edges (crossed an odd number of
    /// times from outside).
    pub fn inside(&self) -> Vec<bool> {
        let mut depth = vec![u32::MAX; self.t.len()];
        let s = self.at[0];
        depth[s] = 0;
        let mut now = std::collections::VecDeque::from([s]);
        while let Some(t) = now.pop_front() {
            for i in 0..3 {
                let n = self.adj[t][i];
                if n == NONE {
                    continue;
                }
                let w = self.is_fixed(self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]) as u32;
                if depth[t] + w < depth[n] {
                    depth[n] = depth[t] + w;
                    if w == 0 { now.push_front(n) } else { now.push_back(n) }
                }
            }
        }
        depth.iter().map(|d| d % 2 == 1).collect()
    }
    pub fn across(&self, t: usize, i: usize) -> usize {
        self.adj[t][i]
    }
}

/// Which corner each edge of a list of triangles has across from it.
pub fn edge_map(t: &[[u32; 3]]) -> HashMap<(u32, u32), usize> {
    t.iter().enumerate().flat_map(|(k, t)| (0..3).map(move |i| ((t[i], t[(i + 1) % 3]), k))).collect()
}
