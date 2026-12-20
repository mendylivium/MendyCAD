//! Bodies put together, taken from each other, or what they share.
//!
//! Both are broken up where they meet: edges at the points, faces along the
//! curves. Every piece is then wholly in, out of, or on the other body, and
//! the result is the pieces with material on one side only.

use crate::curve::Curve;
use crate::isect::{self, Meet};
use crate::make::{Piece, Res};
use crate::math::*;
use crate::surf::Surf;
use crate::topo::*;
use crate::trim::Trim;
use glam::DVec3;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Join,
    Cut,
    Common,
}

impl Op {
    fn solid(self, a: bool, b: bool) -> bool {
        match self {
            Op::Join => a || b,
            Op::Cut => a && !b,
            Op::Common => a && b,
        }
    }
}

/// Where a piece of one body lies, as the other sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    In,
    Out,
    /// On its skin, looking the same way, or against it.
    Same,
    Against,
}

type Ek = *const Edg;
type Fk = *const Fac;

/// Two bodies broken up where they meet.
pub struct Broken {
    /// The pieces of each, with the face they come from.
    pub parts: [Vec<(F, F)>; 2],
    pub at: [Vec<At>; 2],
    /// The edges along which the two meet.
    pub seams: HashSet<Ek>,
    /// Those that run within each face.
    pub inner: [Vec<Vec<E>>; 2],
    /// Curves on which faces cross, that yet do not part a face in two: some
    /// of the curve they belong to was not found.
    pub loose: usize,
}

struct Pool {
    v: Vec<V>,
    grid: HashMap<[i64; 3], Vec<usize>>,
    cell: f64,
}

impl Pool {
    fn key(&self, p: DVec3) -> [i64; 3] {
        (p / self.cell).to_array().map(|x| x.floor() as i64)
    }
    fn find(&self, p: DVec3, tol: f64) -> Option<usize> {
        let k = self.key(p);
        let mut best: Option<(f64, usize)> = None;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for i in self.grid.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                        let d = self.v[*i].p.distance(p);
                        if d < tol && best.is_none_or(|b| d < b.0) {
                            best = Some((d, *i));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }
    fn put(&mut self, v: V) -> usize {
        let k = self.key(v.p);
        self.v.push(v);
        self.grid.entry(k).or_default().push(self.v.len() - 1);
        self.v.len() - 1
    }
    fn at(&mut self, p: DVec3, tol: f64) -> usize {
        self.find(p, tol).unwrap_or_else(|| self.put(vert(p)))
    }
}

/// Where two edges cross (not where they run together).
pub(crate) fn crossings(a: &Edg, b: &Edg, tol: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    let (ta, tb) = (a.c.pieces(a.a, a.b), b.c.pieces(b.a, b.b));
    let (pa, pb): (Vec<DVec3>, Vec<DVec3>) = (ta.iter().map(|t| a.c.p(*t)).collect(), tb.iter().map(|t| b.c.p(*t)).collect());
    let straight = |c: &crate::curve::Curve| matches!(c, crate::curve::Curve::Line { .. });
    for i in 0..pa.len() - 1 {
        for j in 0..pb.len() - 1 {
            let (d, e) = (pa[i + 1] - pa[i], pb[j + 1] - pb[j]);
            let sag = if straight(&a.c) { 0.0 } else { d.length() * 0.15 } + if straight(&b.c) { 0.0 } else { e.length() * 0.15 };
            let x = Bbox::of([pa[i], pa[i + 1]]).grow(sag + tol);
            if !x.touches(&Bbox::of([pb[j], pb[j + 1]])) {
                continue;
            }
            // Newton on the distance, from the nearest of the two chords.
            let r = pb[j] - pa[i];
            let (dd, de, ee) = (d.dot(d), d.dot(e), e.dot(e));
            let det = dd * ee - de * de;
            let (s, t) = if det > 1e-12 * dd * ee { ((r.dot(d) * ee - r.dot(e) * de) / det, (r.dot(d) * de - r.dot(e) * dd) / det) } else { (0.5, 0.5) };
            let mut s = ta[i] + (ta[i + 1] - ta[i]) * s.clamp(0.0, 1.0);
            let mut t = tb[j] + (tb[j + 1] - tb[j]) * t.clamp(0.0, 1.0);
            for _ in 0..25 {
                let (x, y) = (a.c.eval(s), b.c.eval(t));
                let r = y[0] - x[0];
                let (dd, de, ee) = (x[1].dot(x[1]), x[1].dot(y[1]), y[1].dot(y[1]));
                let det = dd * ee - de * de;
                if det < 1e-12 * dd * ee {
                    break;
                }
                let (ds, dt) = ((r.dot(x[1]) * ee - r.dot(y[1]) * de) / det, (r.dot(x[1]) * de - r.dot(y[1]) * dd) / det);
                s = (s + ds).clamp(a.a, a.b);
                t = (t + dt).clamp(b.a, b.b);
                if ds.abs() * dd.sqrt() + dt.abs() * ee.sqrt() < 1e-12 {
                    break;
                }
            }
            let (x, y) = (a.c.eval(s), b.c.eval(t));
            if x[0].distance(y[0]) < tol && x[1].normalize_or_zero().cross(y[1].normalize_or_zero()).length() > 1e-6 && !out.iter().any(|o| a.c.p(o.0).distance(x[0]) < tol) {
                out.push((s, t));
            }
        }
    }
    out
}

/// An edge of the result, and the points it runs between.
#[derive(Clone)]
struct Sub {
    e: E,
    v: [usize; 2],
}

struct Work {
    pool: Pool,
    of: HashMap<*const Vert, usize>,
    /// Where each edge is to be broken.
    cuts: HashMap<Ek, Vec<(f64, usize)>>,
    /// Points on faces, their rims left out.
    on: HashMap<Fk, HashSet<usize>>,
    subs: Vec<Sub>,
    by_ends: HashMap<(usize, usize), Vec<usize>>,
    tol: f64,
}

impl Work {
    fn cuts_of(&self, e: &E) -> &[(f64, usize)] {
        self.cuts.get(&Arc::as_ptr(e)).map_or(&[], |c| &c[..])
    }
    fn cut(&mut self, e: &E, t: f64, v: usize) {
        let ends = [self.of[&Arc::as_ptr(&e.v[0])], self.of[&Arc::as_ptr(&e.v[1])]];
        if ends.contains(&v) {
            return;
        }
        let c = self.cuts.entry(Arc::as_ptr(e)).or_default();
        if !c.iter().any(|x| x.1 == v) {
            c.push((t, v));
        }
    }
    /// The point for a place on an edge: one of its own if near, else any.
    fn point(&mut self, p: DVec3) -> usize {
        let t = self.tol;
        self.pool.at(p, t)
    }
    /// The shared edge for a stretch of curve: one that runs there already,
    /// or a new one. With whether it goes the same way.
    fn sub(&mut self, c: &crate::curve::Curve, a: f64, b: f64, v: [usize; 2], own: Option<&E>) -> (usize, bool) {
        let key = (v[0].min(v[1]), v[0].max(v[1]));
        for k in self.by_ends.get(&key).into_iter().flatten() {
            let s = &self.subs[*k];
            if s.e.c.same_path(s.e.a, s.e.b, c, a, b, self.tol * 2.0) && c.same_path(a, b, &s.e.c, s.e.a, s.e.b, self.tol * 2.0) {
                let fwd = if v[0] != v[1] {
                    s.v[0] == v[0]
                } else {
                    let m = 0.5 * (a + b);
                    let t = s.e.nearest(c.p(m));
                    s.e.c.tangent(t).dot(c.tangent(m)) > 0.0
                };
                return (*k, fwd);
            }
        }
        let (p, q) = (self.pool.v[v[0]].clone(), self.pool.v[v[1]].clone());
        let e = match own {
            Some(e) if Arc::ptr_eq(&e.v[0], &p) && Arc::ptr_eq(&e.v[1], &q) && e.a == a && e.b == b => e.clone(),
            _ => edge(c.clone(), a, b, p, q),
        };
        self.subs.push(Sub { e, v });
        self.by_ends.entry(key).or_default().push(self.subs.len() - 1);
        (self.subs.len() - 1, true)
    }
}

impl Body {
    /// Is a point in the body? By what a line from it meets first.
    pub fn at(&self, p: DVec3) -> Side {
        self.at_tol(p, TOL)
    }
    pub fn at_tol(&self, p: DVec3, tol: f64) -> Side {
        let all = self.bbox();
        if !all.grow(tol).has(p) {
            return Side::Out;
        }
        for f in &self.faces {
            if f.bbox().grow(tol).has(p) {
                let q = f.s.foot(p);
                if q.distance(p) < tol && f.trim().has(f, q, tol) != Side::Out {
                    return Side::On;
                }
            }
        }
        let dirs = [DVec3::new(0.577, 0.211, 0.789), DVec3::new(-0.371, 0.853, 0.367), DVec3::new(0.129, -0.417, 0.9), DVec3::new(-0.811, -0.293, -0.507), DVec3::new(0.911, -0.391, -0.131), DVec3::new(0.05, 0.31, -0.95), DVec3::new(-0.47, 0.11, 0.87)];
        let mut votes = [0, 0];
        for d in dirs {
            let d = d.normalize();
            let reach = (all.size() + all.dist(p)) * 1.5 + 1.0;
            let line = crate::curve::Curve::Line { o: p, d };
            let mut best: Option<(f64, f64)> = None;
            let mut sure = true;
            for f in &self.faces {
                let b = f.bbox().grow(tol);
                let Some((t0, t1)) = through_box(p, d, &b) else { continue };
                if best.is_some_and(|x| t0 > x.0) {
                    continue;
                }
                let h = isect::hits(&line, t0.max(0.0), t1.min(reach).max(t0.max(0.0) + 1e-9), &f.s, 1e-9);
                for t in h.t {
                    if best.is_some_and(|x| t > x.0) {
                        continue;
                    }
                    let q = p + d * t;
                    match f.trim().has(f, f.s.foot(q), tol * 2.0) {
                        Side::Out => {}
                        Side::On => sure = false,
                        Side::In => {
                            let k = f.normal(q).dot(d);
                            if k.abs() < 1e-3 {
                                sure = false;
                            }
                            best = Some((t, k));
                        }
                    }
                }
            }
            let inside = best.is_some_and(|b| b.1 > 0.0);
            if sure {
                return if inside { Side::In } else { Side::Out };
            }
            votes[inside as usize] += 1;
        }
        if votes[1] > votes[0] { Side::In } else { Side::Out }
    }
    /// The separate solids, each with the voids that lie in it.
    pub fn solids(&self) -> Vec<Body> {
        let s: Vec<Body> = self.shells().into_iter().map(|s| Body::new(s.into_iter().map(|i| self.faces[i].clone()).collect())).collect();
        if s.len() == 1 {
            return s;
        }
        let vol: Vec<f64> = s.iter().map(|b| b.volume()).collect();
        let mut out: Vec<(usize, Body)> = s.iter().enumerate().filter(|(i, _)| vol[*i] > 0.0).map(|(i, b)| (i, b.clone())).collect();
        for (i, b) in s.iter().enumerate().filter(|(i, _)| vol[*i] <= 0.0) {
            let p = b.faces[0].inner();
            let mut best: Option<(f64, usize)> = None;
            for (k, (j, _)) in out.iter().enumerate() {
                if vol[*j] > -vol[i] && best.is_none_or(|x| vol[*j] < x.0) && s[*j].at(p) != Side::Out {
                    best = Some((vol[*j], k));
                }
            }
            if let Some((_, k)) = best {
                out[k].1.faces.extend(b.faces.iter().cloned());
            }
        }
        out.into_iter().map(|x| x.1).collect()
    }
}

fn through_box(p: DVec3, d: DVec3, b: &Bbox) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-14 {
            if p[i] < b.lo[i] || p[i] > b.hi[i] {
                return None;
            }
        } else {
            let (x, y) = ((b.lo[i] - p[i]) / d[i], (b.hi[i] - p[i]) / d[i]);
            (t0, t1) = (t0.max(x.min(y)), t1.min(x.max(y)));
        }
    }
    (t0 <= t1).then_some((t0, t1))
}

fn boxes_near(f: &F, p: DVec3) -> bool {
    f.bbox().grow(1e-3).has(p)
}

/// Does an edge stay `on` something all the way from here to one of its
/// ends, or to where it is already cut? Then it only comes away there.
/// `Some(Some(v))` if it is cut there at `v`.
fn slides(e: &Edg, cuts: &[(f64, usize)], t: f64, on: impl Fn(DVec3) -> bool) -> Option<Option<usize>> {
    let at = |x: f64| on(e.c.p(x));
    let all = [e.a, e.b].into_iter().map(|x| (x, None)).chain(cuts.iter().map(|c| (c.0, Some(c.1))));
    all.into_iter().find(|(x, _)| at(*x) && [0.5, 0.2, 0.8].iter().all(|k| at(t + (x - t) * k))).map(|x| x.1)
}

/// Break both bodies up where they meet.
pub fn broken(a: &Body, b: &Body, tol: f64) -> Broken {
    broken_in(a, b, tol, None, &[])
}

/// The same, dividing only the named faces of `a` (its edges still are
/// divided where those need it).
pub fn broken_in(a: &Body, b: &Body, tol: f64, only: Option<&[usize]>, more: &[E]) -> Broken {
    let bodies = [a, b];
    let es = [a, b].map(|x| x.edges().into_iter().chain(more.iter().cloned()).collect::<Vec<E>>());
    let boxes: [Vec<Bbox>; 2] = [0, 1].map(|i| bodies[i].faces.iter().map(|f| f.bbox().grow(tol)).collect());
    let eb: [Vec<Bbox>; 2] = [0, 1].map(|i| es[i].iter().map(|e| e.bbox().grow(tol)).collect());
    let whole: [Bbox; 2] = [0, 1].map(|i| boxes[i].iter().fold(Bbox::EMPTY, |x, y| x.join(*y)));
    let mut w = Work { pool: Pool { v: vec![], grid: HashMap::new(), cell: (tol * 4.0).max(1e-3) }, of: HashMap::new(), cuts: HashMap::new(), on: HashMap::new(), subs: vec![], by_ends: HashMap::new(), tol };
    for v in a.verts() {
        // The same body may have points closer than that; they stay apart.
        let k = w.pool.put(v.clone());
        w.of.insert(Arc::as_ptr(&v), k);
    }
    // (Not so the ends of further curves: several may begin at one place.)
    for v in more.iter().flat_map(|e| e.v.clone()) {
        let k = w.pool.find(v.p, tol).unwrap_or_else(|| w.pool.put(v.clone()));
        w.of.insert(Arc::as_ptr(&v), k);
    }
    for v in b.verts().into_iter().chain(more.iter().flat_map(|e| e.v.clone())) {
        let k = w.pool.find(v.p, tol).unwrap_or_else(|| w.pool.put(v.clone()));
        w.of.insert(Arc::as_ptr(&v), k);
    }
    // Edges that lie on edges, and cross them.
    for (i, e) in es[0].iter().enumerate() {
        if !eb[0][i].touches(&whole[1]) {
            continue;
        }
        for (j, f) in es[1].iter().enumerate() {
            if !eb[0][i].touches(&eb[1][j]) {
                continue;
            }
            for (x, y) in [(e, f), (f, e)] {
                for v in &x.v {
                    let (t, d) = y.near(v.p);
                    if d < tol {
                        let k = w.of[&Arc::as_ptr(v)];
                        w.cut(y, t, k);
                    }
                }
            }
            for (s, t) in crossings(e, f, tol) {
                // Almost along each other: they part at the end already cut.
                if slides(e, w.cuts_of(e), s, |p| f.near(p).1 < tol).is_some() || slides(f, w.cuts_of(f), t, |p| e.near(p).1 < tol).is_some() {
                    continue;
                }
                let k = w.point(e.c.p(s));
                w.cut(e, s, k);
                w.cut(f, t, k);
            }
        }
    }
    // Edges through faces.
    for side in 0..2 {
        for (i, e) in es[side].iter().enumerate() {
            if !eb[side][i].touches(&whole[1 - side]) {
                continue;
            }
            for (j, f) in bodies[1 - side].faces.iter().enumerate() {
                if !eb[side][i].touches(&boxes[1 - side][j]) {
                    continue;
                }
                let fk = Arc::as_ptr(f);
                let h = isect::hits(&e.c, e.a, e.b, &f.s, tol);
                for v in &e.v {
                    if boxes[1 - side][j].has(v.p) && f.s.sd(v.p).abs() < tol && f.trim().has(f, f.s.foot(v.p), tol) != Side::Out {
                        let k = w.of[&Arc::as_ptr(v)];
                        w.on.entry(fk).or_default().insert(k);
                    }
                }
                if h.on {
                    continue;
                }
                for t in h.t {
                    let (mut t, mut p) = (t, e.c.p(t));
                    // Where the edge only just touches the surface, a hair's
                    // breadth of it moves the place far along: the point where
                    // the surface touches a face beside the edge is meant.
                    if matches!(e.c, crate::curve::Curve::Spline(_)) && e.c.tangent(t).dot(f.s.normal_at(p)).abs() < 2e-3 {
                        let beside = bodies[side].faces.iter().enumerate().filter(|(n, g)| boxes[side][*n].has(p) && g.cos().any(|c| Arc::ptr_eq(&c.e, e)));
                        for (_, g) in beside {
                            let Some(q) = isect::touching(&f.s, &g.s, p, 2e-3) else { continue };
                            let (x, d) = e.near(q);
                            if d < tol {
                                (t, p) = (x, q);
                                break;
                            }
                        }
                    }
                    if !boxes[1 - side][j].has(p) || f.s.sd(p).abs() > tol.max(1e-5) || e.v.iter().any(|v| v.p.distance(p) < tol) {
                        continue;
                    }
                    let s = f.trim().has(f, f.s.foot(p), tol);
                    if s == Side::Out {
                        continue;
                    }
                    if let Some(k) = slides(e, w.cuts_of(e), t, |p| f.s.sd(p).abs() < tol) {
                        if let Some(k) = k.filter(|k| f.trim().has(f, f.s.foot(w.pool.v[*k].p), tol) != Side::Out) {
                            w.on.entry(fk).or_default().insert(k);
                        }
                        continue;
                    }
                    let k = w.point(p);
                    w.cut(e, t, k);
                    w.on.entry(fk).or_default().insert(k);
                    if s == Side::On {
                        for c in f.cos() {
                            let (t, d) = c.e.near(p);
                            if d < tol {
                                w.cut(&c.e, t, k);
                            }
                        }
                    }
                }
            }
        }
    }
    // A body may touch itself: a corner of it, or a point where one of its
    // edges goes through the other body, on another of its own edges.
    for side in 0..2 {
        let own: HashSet<usize> = bodies[1 - side].verts().iter().map(|v| w.of[&Arc::as_ptr(v)]).collect();
        let at: Vec<(usize, DVec3)> = w.pool.v.iter().enumerate().map(|(k, v)| (k, v.p)).filter(|(k, p)| !own.contains(k) && whole[1 - side].has(*p)).collect();
        for (i, e) in es[side].iter().enumerate() {
            if !eb[side][i].touches(&whole[1 - side]) {
                continue;
            }
            for (k, p) in &at {
                if !eb[side][i].has(*p) || e.v.iter().any(|x| x.p.distance(*p) < tol * 4.0) || w.cuts_of(e).iter().any(|c| c.1 == *k) {
                    continue;
                }
                let (t, d) = e.near(*p);
                if d < tol {
                    w.cut(e, t, *k);
                }
            }
        }
    }
    // The edges in pieces.
    let mut pieces: HashMap<Ek, Vec<(usize, bool)>> = HashMap::new();
    for e in es.iter().flatten() {
        // (A body may be broken up by itself.)
        if pieces.contains_key(&Arc::as_ptr(e)) {
            continue;
        }
        let ends = [w.of[&Arc::as_ptr(&e.v[0])], w.of[&Arc::as_ptr(&e.v[1])]];
        let mut c = w.cuts.remove(&Arc::as_ptr(e)).unwrap_or_default();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut v = vec![(e.a, ends[0])];
        v.extend(c);
        v.push((e.b, ends[1]));
        let mut out = vec![];
        for x in v.windows(2) {
            if x[0].1 == x[1].1 && v.len() > 2 && e.c.length(x[0].0, x[1].0) < tol * 4.0 {
                continue;
            }
            if ends[0] == ends[1] && !e.closed() && v.len() == 2 {
                // So short that its ends have become one.
                continue;
            }
            out.push(w.sub(&e.c, x[0].0, x[1].0, [x[0].1, x[1].1], Some(e)));
        }
        pieces.insert(Arc::as_ptr(e), out);
    }
    let rim = |pieces: &HashMap<Ek, Vec<(usize, bool)>>, f: &F| -> HashSet<usize> { f.cos().flat_map(|c| pieces[&Arc::as_ptr(&c.e)].iter().map(|x| x.0)).collect() };
    let rims: [Vec<HashSet<usize>>; 2] = [0, 1].map(|i| bodies[i].faces.iter().map(|f| rim(&pieces, f)).collect());
    // Edges of one body that run in a face of the other.
    let mut inner: [Vec<HashSet<usize>>; 2] = [0, 1].map(|i| vec![HashSet::new(); bodies[i].faces.len()]);
    let mut seams: HashSet<usize> = HashSet::new();
    let mut crossing: HashMap<usize, Vec<[usize; 2]>> = HashMap::new();
    let mut onto: [Vec<HashSet<usize>>; 2] = [0, 1].map(|i| {
        bodies[i]
            .faces
            .iter()
            .zip(&rims[i])
            .map(|(f, r)| {
                let mut s = w.on.get(&Arc::as_ptr(f)).cloned().unwrap_or_default();
                s.extend(r.iter().flat_map(|k| w.subs[*k].v));
                s
            })
            .collect()
    });
    for side in 0..2 {
        let mut own: HashSet<usize> = HashSet::new();
        for (i, e) in es[1 - side].iter().enumerate() {
            if eb[1 - side][i].touches(&whole[side]) {
                own.extend(pieces[&Arc::as_ptr(e)].iter().map(|x| x.0));
            }
        }
        let mut own: Vec<usize> = own.into_iter().collect();
        own.sort();
        for k in own {
            let s = &w.subs[k];
            let m = s.e.mid();
            for (j, f) in bodies[side].faces.iter().enumerate() {
                if rims[side][j].contains(&k) {
                    seams.insert(k);
                    continue;
                }
                if !boxes[side][j].has(m) || f.s.sd(m).abs() > tol {
                    continue;
                }
                // Its ends may come from elsewhere than this face.
                let ends = s.v.iter().all(|v| {
                    let p = w.pool.v[*v].p;
                    onto[side][j].contains(v) || (f.s.sd(p).abs() < tol && f.trim().has(f, f.s.foot(p), tol) != Side::Out)
                });
                if !ends {
                    continue;
                }
                onto[side][j].extend(s.v);
                let lies = [0.5, 0.23, 0.81].iter().all(|x| f.s.sd(s.e.c.p(s.e.a + (s.e.b - s.e.a) * x)).abs() < tol);
                if lies && f.trim().has(f, f.s.foot(m), tol) == Side::In {
                    inner[side][j].insert(k);
                    seams.insert(k);
                }
            }
        }
    }
    // Faces through faces. Where they meet is looked for on all cores at once,
    // for it takes the most time; what is made of it goes in order.
    let mut twins: Vec<(usize, usize, bool)> = vec![];
    let pairs: Vec<[usize; 2]> = (0..a.faces.len()).filter(|i| boxes[0][*i].touches(&whole[1])).flat_map(|i| (0..b.faces.len()).map(move |j| [i, j])).filter(|[i, j]| boxes[0][*i].touches(&boxes[1][*j])).collect();
    let (rims, onto) = (&rims, &onto);
    // Edges along which they are known to touch: there is nothing to look for.
    let touch = |[i, j]: [usize; 2], inner: &[Vec<HashSet<usize>>; 2], subs: &[Sub]| -> Vec<usize> {
        let (f, g) = (&a.faces[i], &b.faces[j]);
        let mut v: Vec<usize> = rims[0][i]
            .union(&inner[0][i])
            .filter(|k| rims[1][j].contains(k) || inner[1][j].contains(k))
            .copied()
            .filter(|k| {
                let e = &subs[*k].e;
                [0.3, 0.5, 0.8].iter().all(|x| {
                    let p = e.c.p(e.a + (e.b - e.a) * x);
                    f.s.normal_at(p).cross(g.s.normal_at(p)).length() < 3e-3
                })
            })
            .collect();
        v.sort();
        v
    };
    let both = |[i, j]: [usize; 2]| boxes[0][i].meet(boxes[1][j]);
    let shared = |[i, j]: [usize; 2]| {
        let mut v: Vec<usize> = onto[0][i].intersection(&onto[1][j]).copied().collect();
        v.sort();
        v
    };
    let find = |at: [usize; 2], known: &[usize], subs: &[Sub], pts: &[V]| -> Meet {
        let (f, g, both) = (&a.faces[at[0]], &b.faces[at[1]], both(at));
        let touching = known
            .iter()
            .map(|k| {
                let e = &subs[*k].e;
                let mut p: Vec<DVec3> = e.c.sample(e.a, e.b, crate::curve::Fine { chord: 0.002, angle: 0.2, relative: true }).iter().map(|t| e.c.p(*t)).collect();
                let on = both.size() * 0.1;
                p.insert(0, p[0] - e.c.tangent(e.a) * on);
                p.push(*p.last().unwrap() + e.c.tangent(e.b) * on);
                p
            })
            .collect();
        let starts: Vec<DVec3> = shared(at).iter().map(|v| pts[*v].p).collect();
        isect::meet_but(&f.s, &g.s, &both, [f.trim().span(), g.trim().span()], touching, &starts)
    };
    let first = |at: &[usize; 2]| -> Result<bool, (Vec<usize>, Meet)> {
        let (f, g, both) = (&a.faces[at[0]], &b.faces[at[1]], both(*at));
        let look: Vec<DVec3> = if let (Surf::Plane { .. }, Surf::Plane { .. }) = (&f.s, &g.s) {
            both.corners().iter().map(|p| f.s.foot(*p)).filter(|p| both.grow(tol * 10.0).has(*p)).collect()
        } else if matches!(f.s, Surf::Sheet(_)) || matches!(g.s, Surf::Sheet(_)) {
            // Where both faces are, if they are one surface there.
            let mut p: Vec<DVec3> = vec![];
            for (x, y) in [(f, g), (g, f)] {
                let near: Vec<DVec3> = x.trim().inside.iter().copied().filter(|p| boxes_near(y, *p)).collect();
                if !near.is_empty() && near.iter().filter(|p| y.s.foot(**p).distance(**p) < tol).count() * 4 >= near.len() {
                    p.extend(near.into_iter().filter(|p| {
                        let q = y.s.foot(*p);
                        q.distance(*p) < tol && y.trim().has(y, q, tol) != Side::Out
                    }));
                }
            }
            if p.len() > 12 {
                let k = p.len() / 12 + 1;
                p = p.into_iter().step_by(k).collect();
            }
            p
        } else {
            both.corners().to_vec()
        };
        if let Some(same) = f.s.same(&g.s, &look) {
            return Ok(same != (f.flip != g.flip));
        }
        let known = touch(*at, &inner, &w.subs);
        let m = find(*at, &known, &w.subs, &w.pool.v);
        Err((known, m))
    };
    // (Flat faces and round ones alone are done sooner than others wake.)
    let hard = pairs.len() > 40 || pairs.iter().any(|[i, j]| matches!((&a.faces[*i].s, &b.faces[*j].s), (Surf::Sheet(_) | Surf::Torus { .. }, _) | (_, Surf::Sheet(_) | Surf::Torus { .. })));
    let met: Vec<Result<bool, (Vec<usize>, Meet)>> = if hard { crate::many::spread(&pairs, first) } else { pairs.iter().map(first).collect() };
    for (at, met) in pairs.into_iter().zip(met) {
        let [i, j] = at;
        let (f, g) = (&a.faces[i], &b.faces[j]);
        {
            let (known, mut m) = match met {
                Ok(way) => {
                    twins.push((i, j, way));
                    continue;
                }
                Err(m) => m,
            };
            // Has more come to light meanwhile?
            let now = touch(at, &inner, &w.subs);
            if now != known {
                m = find(at, &now, &w.subs, &w.pool.v);
            }
            let both = both(at);
            let mut shared = shared(at);
            for n in m.nodes {
                if [f, g].iter().all(|f| f.trim().has(f, f.s.foot(n), tol) == Side::In) {
                    shared.push(w.point(n));
                }
            }
            // Points of other faces that happen to be on both of these.
            if !m.c.is_empty() && !matches!(f.s, Surf::Sheet(_)) && !matches!(g.s, Surf::Sheet(_)) {
                let room = both.grow(tol);
                for (k, v) in w.pool.v.iter().enumerate() {
                    if room.has(v.p) && f.s.sd(v.p).abs() < tol && g.s.sd(v.p).abs() < tol {
                        shared.push(k);
                    }
                }
            }
            shared.sort();
            shared.dedup();
            for c in &m.c {
                let c = &begun(c, &shared, &w);
                for (s, rimmed) in stretches(c, f, g, &mut w, &shared) {
                    let k = w.sub(&c.c, s.0, s.1, s.2, None).0;
                    // Where they only touch it need not divide anything.
                    let e = &w.subs[k].e;
                    let across = [0.3, 0.5, 0.8].iter().any(|x| {
                        let p = e.c.p(e.a + (e.b - e.a) * x);
                        f.s.normal_at(p).cross(g.s.normal_at(p)).length() > 1e-2
                    });
                    if !rimmed && across {
                        crossing.entry(k).or_default().push([i, j]);
                    }
                    if !rims[0][i].contains(&k) {
                        inner[0][i].insert(k);
                    }
                    if !rims[1][j].contains(&k) {
                        inner[1][j].insert(k);
                    }
                    seams.insert(k);
                }
            }
        }
    }
    if let Some(o) = only {
        for (i, s) in inner[0].iter_mut().enumerate() {
            if !o.contains(&i) {
                s.clear();
            }
        }
    }
    // The faces in pieces.
    let mut parts: [Vec<(F, F)>; 2] = [vec![], vec![]];
    let mut loose = 0;
    for side in 0..2 {
        for (j, f) in bodies[side].faces.iter().enumerate() {
            let mut changed = !inner[side][j].is_empty();
            let loops: Vec<Vec<(usize, bool)>> = f
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .flat_map(|c| {
                            let p = &pieces[&Arc::as_ptr(&c.e)];
                            if p.len() != 1 || !Arc::ptr_eq(&w.subs[p[0].0].e, &c.e) {
                                changed = true;
                            }
                            let mut v: Vec<(usize, bool)> = p.iter().map(|(k, fwd)| (*k, *fwd == c.fwd)).collect();
                            if !c.fwd {
                                v.reverse();
                            }
                            v
                        })
                        .collect()
                })
                .collect();
            if !changed {
                parts[side].push((f.clone(), f.clone()));
                continue;
            }
            let mut inn: Vec<usize> = inner[side][j].iter().copied().collect();
            inn.sort();
            if inn.is_empty() {
                let l = loops.iter().map(|l| l.iter().map(|(k, d)| Co::new(&w.subs[*k].e, *d)).collect()).collect();
                parts[side].push((face(f.s.clone(), f.flip, l), f.clone()));
                continue;
            }
            let new = divided(f, &loops, &inn, &w.subs);
            // Where two faces of the other body touch, and so end on this one
            // along the same edge, there is nothing between them to divide.
            let once = |k: &&usize| crossing.get(*k).is_some_and(|p| p.iter().filter(|p| p[side] == j).count() == 1);
            let mut uses: HashMap<Ek, Vec<usize>> = HashMap::new();
            for (n, p) in new.iter().enumerate() {
                for c in p.cos() {
                    uses.entry(Arc::as_ptr(&c.e)).or_default().push(n);
                }
            }
            loose += inn.iter().filter(once).filter(|k| !uses.get(&Arc::as_ptr(&w.subs[**k].e)).is_some_and(|u| u.len() == 2 && u[0] != u[1])).count();
            for p in new {
                parts[side].push((p, f.clone()));
            }
        }
    }
    let seams: HashSet<Ek> = seams.iter().map(|k| Arc::as_ptr(&w.subs[*k].e)).collect();
    let at = [0, 1].map(|side| places(&parts[side], bodies[side], bodies[1 - side], &seams, &twins, side, tol));
    let inner = inner.map(|v| v.into_iter().map(|s| { let mut s: Vec<usize> = s.into_iter().collect(); s.sort(); s.into_iter().map(|k| w.subs[k].e.clone()).collect() }).collect());
    if !a.closed() || !b.closed() || only.is_some() {
        loose = 0;
    }
    Broken { parts, at, seams, inner, loose }
}

/// A closed spline, begun at one of the points on it instead.
fn begun(c: &Piece, shared: &[usize], w: &Work) -> Piece {
    let crate::curve::Curve::Spline(s) = &c.c else { return c.clone() };
    if c.c.p(c.a).distance(c.c.p(c.b)) > 1e-7 {
        return c.clone();
    }
    for v in shared {
        let p = w.pool.v[*v].p;
        let t = c.c.nearest(p, c.a, c.b);
        if c.c.p(t).distance(p) < w.tol * 2.0 {
            if t < c.a + 1e-9 || t > c.b - 1e-9 {
                return c.clone();
            }
            let s = s.part(t, c.b).then(&s.part(c.a, t));
            return Piece { c: crate::curve::Curve::Spline(s), a: t, b: t + c.b - c.a };
        }
    }
    c.clone()
}

type Stretch = ((f64, f64, [usize; 2]), bool);

/// The stretches of a curve that run within both faces.
fn stretches(c: &Piece, f: &F, g: &F, w: &mut Work, shared: &[usize]) -> Vec<Stretch> {
    let closed = c.c.p(c.a).distance(c.c.p(c.b)) < 1e-7;
    let mut at: Vec<(f64, usize)> = vec![];
    for v in shared {
        let p = w.pool.v[*v].p;
        let t = c.c.nearest(p, c.a, c.b);
        if c.c.p(t).distance(p) < w.tol * 2.0 {
            at.push((t, *v));
        }
    }
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    if closed && matches!(c.c, crate::curve::Curve::Spline(_)) {
        if let Some(x) = at.iter().find(|x| x.0 < c.a + 1e-9 || x.0 > c.b - 1e-9).copied() {
            at.retain(|y| y.1 != x.1);
            at.insert(0, (c.a, x.1));
            at.push((c.b, x.1));
        }
    }
    // Is it in both, all along? Where the surfaces only touch it is no cut.
    let within = |t0: f64, t1: f64| {
        let mut n = 0;
        for x in [0.5, 0.17, 0.83] {
            let p = c.c.p(t0 + (t1 - t0) * x);
            // A spline ends where the curve may go on.
            if f.s.foot(p).distance(p) > w.tol || g.s.foot(p).distance(p) > w.tol {
                return None;
            }
            let (s, t) = (f.trim().has(f, f.s.foot(p), w.tol), g.trim().has(g, g.s.foot(p), w.tol));
            if s == Side::Out || t == Side::Out {
                return None;
            }
            if s == Side::On || t == Side::On {
                n += 1;
            }
        }
        Some(n >= 2)
    };
    let mut out = vec![];
    if at.is_empty() {
        if closed && within(c.a, c.b) == Some(false) {
            let v = w.pool.put(vert(c.c.p(c.a)));
            out.push(((c.a, c.b, [v, v]), false));
        }
        return out;
    }
    for x in at.windows(2) {
        // (From a point and back to it within a hair's breadth: no curve, the
        // surfaces only touch there.)
        let same = x[0].1 == x[1].1;
        if (same && at.len() > 2) || c.c.length(x[0].0, x[1].0) < if same { w.tol * 20.0 } else { w.tol } {
            continue;
        }
        if let Some(r) = within(x[0].0, x[1].0) {
            out.push(((x[0].0, x[1].0, [x[0].1, x[1].1]), r));
        }
    }
    if closed {
        // Over the place where the curve begins.
        let (a, z) = (at[0], *at.last().unwrap());
        let m = c.b - c.a;
        if z.0 < c.b - 1e-9 || a.0 > c.a + 1e-9 {
            // (A spline has been turned to begin at one of the points.)
            let round = matches!(c.c, crate::curve::Curve::Circle { .. } | crate::curve::Curve::Ellipse { .. });
            if round && c.c.length(z.0, a.0 + m) > w.tol {
                if let Some(r) = within(z.0, a.0 + m) {
                    out.push(((z.0, a.0 + m, [z.1, a.1]), r));
                }
            }
        }
    }
    out
}

/// The way an edge sets out from one of its ends: its tangent, and where it
/// is a little way on, for telling apart those that begin alike.
fn set_out(e: &Edg, from_start: bool, reach: f64) -> (DVec3, DVec3) {
    let (t0, way) = if from_start { (e.a, 1.0) } else { (e.b, -1.0) };
    let p = e.c.p(t0);
    let d = e.c.tangent(t0) * way;
    // A point of the curve at that distance.
    let (mut lo, mut hi) = (0.0, e.b - e.a);
    if e.closed() {
        hi *= 0.5;
    }
    for _ in 0..40 {
        let m = 0.5 * (lo + hi);
        if e.c.p(t0 + way * m).distance(p) < reach { lo = m } else { hi = m }
    }
    (d, e.c.p(t0 + way * lo) - p)
}

/// A face divided along edges within it.
pub(crate) fn divided_by(f: &F, loops: &[Loop], inner: &[E]) -> Vec<F> {
    let mut subs: Vec<Sub> = vec![];
    let mut vs: HashMap<*const Vert, usize> = HashMap::new();
    let mut at: HashMap<Ek, usize> = HashMap::new();
    let mut put = |e: &E| {
        *at.entry(Arc::as_ptr(e)).or_insert_with(|| {
            let v = [0, 1].map(|i| {
                let n = vs.len();
                *vs.entry(Arc::as_ptr(&e.v[i])).or_insert(n)
            });
            subs.push(Sub { e: e.clone(), v });
            subs.len() - 1
        })
    };
    let l: Vec<Vec<(usize, bool)>> = loops.iter().map(|l| l.iter().map(|c| (put(&c.e), c.fwd)).collect()).collect();
    let i: Vec<usize> = inner.iter().map(&mut put).collect();
    divided(f, &l, &i, &subs)
}

fn divided(f: &F, loops: &[Vec<(usize, bool)>], inner: &[usize], subs: &[Sub]) -> Vec<F> {
    // Edges that end in the middle of the face divide nothing.
    let mut inner: Vec<usize> = inner.to_vec();
    loop {
        let mut n: HashMap<usize, u32> = HashMap::new();
        for k in loops.iter().flatten().map(|x| x.0).chain(inner.iter().copied()) {
            for v in subs[k].v {
                *n.entry(v).or_default() += 1;
            }
        }
        let before = inner.len();
        inner.retain(|k| subs[*k].v[0] == subs[*k].v[1] || subs[*k].v.iter().all(|v| n[v] > 1));
        if inner.len() == before {
            break;
        }
    }
    // Half edges: each with the face to its left.
    let mut half: Vec<(usize, bool)> = loops.iter().flatten().copied().collect();
    for k in &inner {
        half.extend([(*k, true), (*k, false)]);
    }
    let from = |h: (usize, bool)| subs[h.0].v[!h.1 as usize];
    let to = |h: (usize, bool)| subs[h.0].v[h.1 as usize];
    // At each point, all ends of edges in the order they lie around it.
    struct End {
        /// Its tangent's, and that of a point a little way on.
        angle: f64,
        chord: f64,
        half: (usize, bool),
        /// Is there a half edge that leaves this way?
        leaves: Option<usize>,
    }
    let mut ends: HashMap<usize, Vec<End>> = HashMap::new();
    let leaving: HashMap<(usize, bool), usize> = half.iter().enumerate().map(|(i, h)| (*h, i)).collect();
    let mut shortest: HashMap<usize, f64> = HashMap::new();
    let used: HashSet<usize> = half.iter().map(|h| h.0).collect();
    for k in &used {
        let e = &subs[*k].e;
        let l = if e.closed() { e.length() * 0.3 } else { e.v[0].p.distance(e.v[1].p) };
        for v in subs[*k].v {
            let s = shortest.entry(v).or_insert(f64::INFINITY);
            *s = s.min(l);
        }
    }
    for k in &used {
        for way in [true, false] {
            let h = (*k, way);
            let v = from(h);
            let p = subs[*k].e.v[!way as usize].p;
            let n = f.normal(p);
            let n = if n == DVec3::ZERO { DVec3::Z } else { n };
            let x = n.any_orthonormal_vector();
            let (d, c) = set_out(&subs[*k].e, way, shortest[&v] * 0.05);
            let (angle, chord) = (angle_about(n, x, d), angle_about(n, x, c));
            // Where two surfaces only touch, the way the curve between them
            // begins is not known well: then as it goes on.
            let angle = if wrap(angle - chord, -PI, TAU).abs() > 0.5 { chord } else { angle };
            ends.entry(v).or_default().push(End { angle, chord, half: h, leaves: leaving.get(&h).copied() });
        }
    }
    for l in ends.values_mut() {
        l.sort_by(|a, b| a.angle.total_cmp(&b.angle));
        // Those that begin alike lie as they go on: where two surfaces meet
        // is known only so well, and its direction less so.
        let n = l.len();
        let alike = |x: &End, y: &End| (y.angle - x.angle).rem_euclid(TAU) < 2e-3;
        // (All of them may set out one way.)
        let s = (0..n).find(|i| !alike(&l[(i + n - 1) % n], &l[*i])).unwrap_or(0);
        l.rotate_left(s);
        let mut i = 0;
        while i < n {
            let mut j = i + 1;
            while j < n && alike(&l[j - 1], &l[j]) {
                j += 1;
            }
            let o = l[i].angle;
            if j > i + 1 {
                // As far out as it takes to see them apart: what is known of
                // where the surfaces meet is not exact.
                let v = from(l[i].half);
                let short = l[i..j].iter().map(|e| { let e = &subs[e.half.0].e; if e.closed() { e.length() * 0.3 } else { e.v[0].p.distance(e.v[1].p) } }).fold(f64::INFINITY, f64::min);
                let mut best = 0.0;
                for k in [0.05, 0.15, 0.4, 0.8] {
                    if best > 0.0 && short * k <= shortest[&v] * 0.05 {
                        continue;
                    }
                    let c: Vec<DVec3> = l[i..j].iter().map(|e| set_out(&subs[e.half.0].e, e.half.1, short * k).1).collect();
                    let apart = (0..c.len()).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| c[a].distance(c[b])).fold(f64::INFINITY, f64::min);
                    if apart > best {
                        best = apart;
                        for (e, c) in l[i..j].iter_mut().zip(&c) {
                            let n = f.normal(subs[e.half.0].e.v[!e.half.1 as usize].p);
                            let n = if n == DVec3::ZERO { DVec3::Z } else { n };
                            e.chord = angle_about(n, n.any_orthonormal_vector(), *c);
                        }
                    }
                    if best > 2e-5 {
                        break;
                    }
                }
            }
            l[i..j].sort_by(|a, b| wrap(a.chord - o, -PI, TAU).total_cmp(&wrap(b.chord - o, -PI, TAU)));
            i = j;
        }
    }
    let next = |h: usize| -> Option<usize> {
        let (k, way) = half[h];
        let v = to((k, way));
        let l = &ends[&v];
        let i = l.iter().position(|e| e.half == (k, !way))?;
        (1..=l.len()).find_map(|j| l[(i + l.len() * 2 - j) % l.len()].leaves)
    };
    let mut seen = vec![false; half.len()];
    let mut out: Vec<Loop> = vec![];
    for s in 0..half.len() {
        if seen[s] {
            continue;
        }
        let mut l = vec![];
        let mut h = s;
        loop {
            if seen[h] {
                break;
            }
            seen[h] = true;
            l.push(Co::new(&subs[half[h].0].e, half[h].1));
            let Some(n) = next(h) else { break };
            h = n;
        }
        if h == s || l.last().is_some_and(|c| Arc::ptr_eq(c.to(), l[0].from())) {
            out.push(l);
        }
    }
    // Which loops go together.
    let all = face(f.s.clone(), f.flip, out);
    let groups = if all.loops.len() == 1 { vec![vec![0]] } else { apart(&all).unwrap_or_else(|| group(&all)) };
    groups.into_iter().map(|g| face(f.s.clone(), f.flip, g.into_iter().map(|i| all.loops[i].clone()).collect())).collect()
}

/// The loops of what are several bounded faces, sorted into those of each:
/// two are of the same one if they lie on the same side of every loop.
/// `None` where that says nothing or would take long.
fn apart(all: &F) -> Option<Vec<Vec<usize>>> {
    let n = all.loops.len();
    let each = match &all.s {
        Surf::Sphere { .. } | Surf::Cone { .. } | Surf::Cylinder { .. } => true,
        Surf::Sheet(x) if !x.closed_v => true,
        // What closes both ways is divided by each loop that goes round nothing.
        Surf::Sheet(_) | Surf::Torus { .. } => n <= 24 && Trim::of_loops(all).rounds.iter().all(|r| r.wind == glam::DVec2::ZERO),
        _ => false,
    };
    if !each || n > 24 {
        return None;
    }
    let alone: Vec<F> = all.loops.iter().map(|l| face(all.s.clone(), all.flip, vec![l.clone()])).collect();
    let mut sides: Vec<Vec<bool>> = vec![];
    for (i, l) in all.loops.iter().enumerate() {
        // Places just within this loop, by its longest edges.
        let mut c: Vec<&Co> = l.iter().collect();
        c.sort_by(|a, b| b.e.length().total_cmp(&a.e.length()));
        let mut at: Vec<DVec3> = vec![];
        for (c, x) in c.iter().take(4).flat_map(|c| [(c, 0.47), (c, 0.21), (c, 0.78)]) {
            let t = c.e.a + (c.e.b - c.e.a) * x;
            let p = c.e.c.p(t);
            let way = all.normal(p).cross(c.dir(t)).normalize_or_zero();
            let mut step = c.e.length() * 0.01;
            for _ in 0..4 {
                let q = all.s.foot(p + way * step);
                // Nothing in between.
                if alone[i].trim().has(&alone[i], q, 1e-9) == Side::In && all.cos().all(|o| Arc::ptr_eq(&o.e, &c.e) || o.e.near(p).1 > step * 2.0) {
                    at.push(q);
                    break;
                }
                step *= 0.2;
            }
            if at.len() == 3 {
                break;
            }
        }
        if at.is_empty() {
            return None;
        }
        sides.push((0..n).map(|j| j == i || at.iter().filter(|p| alone[j].trim().has(&alone[j], **p, 1e-9) == Side::In).count() * 2 > at.len()).collect());
    }
    let mut out: Vec<Vec<usize>> = vec![];
    for i in 0..n {
        match out.iter_mut().find(|g| sides[g[0]] == sides[i]) {
            Some(g) => g.push(i),
            None => out.push(vec![i]),
        }
    }
    Some(out)
}

/// The loops of what may be several faces, sorted into those of each.
pub(crate) fn group(all: &F) -> Vec<Vec<usize>> {
    // Slivers first: so thin that straight pieces say nothing of them.
    let t = Trim::of_loops(all);
    let mut thin: Vec<Vec<usize>> = vec![];
    for (i, r) in t.rounds.iter().enumerate() {
        if r.wind != glam::DVec2::ZERO || all.loops.len() == 1 {
            continue;
        }
        let n = r.pts.len();
        // (Straight edges do not stray.)
        let bent = |j: usize| !matches!(all.loops[i][r.pts[j].co].e.c, Curve::Line { .. });
        let sag: f64 = (0..n).filter(|j| bent(*j)).map(|j| r.pts[j].p.distance_squared(r.pts[(j + 1) % n].p)).sum::<f64>() * 0.05;
        let [du, dv] = { let d = all.s.eval(r.pts[0].q.x, r.pts[0].q.y); [d[1], d[2]] };
        if r.area().abs() * du.cross(dv).length() * 0.5 < sag {
            let a = face(all.s.clone(), all.flip, vec![all.loops[i].clone()]).props().area();
            if a > 0.0 && a < sag * 2.0 {
                thin.push(vec![i]);
            }
        }
    }
    if !thin.is_empty() && thin.len() < all.loops.len() {
        let rest: Vec<usize> = (0..all.loops.len()).filter(|i| !thin.iter().any(|t| t[0] == *i)).collect();
        let others = face(all.s.clone(), all.flip, rest.iter().map(|i| all.loops[*i].clone()).collect());
        let groups = if rest.len() == 1 { vec![vec![0]] } else { group(&others) };
        thin.extend(groups.into_iter().map(|g| g.into_iter().map(|i| rest[i]).collect()));
        return thin;
    }
    let plain = match &all.s {
        Surf::Plane { .. } | Surf::Cylinder { .. } => true,
        Surf::Sheet(x) => !x.closed_v && (!x.closed_u || all.s.poles().is_empty()),
        _ => false,
    };
    if plain && t.rounds.iter().all(|r| r.wind == glam::DVec2::ZERO) {
        // Outer loops, and the holes in the smallest that has them.
        let k = if all.flip { -1.0 } else { 1.0 };
        let a: Vec<f64> = t.rounds.iter().map(|r| r.area() * k).collect();
        let outer: Vec<usize> = (0..a.len()).filter(|i| a[*i] > 0.0).collect();
        let alone: Vec<F> = outer.iter().map(|i| face(all.s.clone(), all.flip, vec![all.loops[*i].clone()])).collect();
        let mut out: Vec<Vec<usize>> = outer.iter().map(|i| vec![*i]).collect();
        for i in (0..a.len()).filter(|i| a[*i] <= 0.0) {
            let mut best: Option<(f64, usize)> = None;
            for (n, o) in outer.iter().enumerate() {
                if a[*o] <= -a[i] * (1.0 + 1e-9) || best.is_some_and(|b| b.0 < a[*o]) {
                    continue;
                }
                // Loops may touch at points: ask at several places.
                let mut vote = 0i32;
                for c in &all.loops[i] {
                    for x in [0.31, 0.72] {
                        match alone[n].trim().has(&alone[n], c.e.c.p(c.e.a + (c.e.b - c.e.a) * x), TOL) {
                            Side::In => vote += 1,
                            Side::Out => vote -= 1,
                            Side::On => {}
                        }
                    }
                }
                if vote > 0 {
                    best = Some((a[*o], n));
                }
            }
            if let Some((_, n)) = best {
                out[n].push(i);
            }
        }
        return out;
    }
    t.regions(all)
}

/// Where each piece of one body is, as the other sees it.
fn places(parts: &[(F, F)], own: &Body, other: &Body, seams: &HashSet<Ek>, twins: &[(usize, usize, bool)], side: usize, tol: f64) -> Vec<At> {
    let n = parts.len();
    if !other.closed() {
        // It has no inside.
        return vec![At::Out; n];
    }
    let mut root: Vec<usize> = (0..n).collect();
    fn find(r: &mut [usize], mut i: usize) -> usize {
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    // Pieces that meet where the other body is not lie on the same side.
    let mut by: HashMap<Ek, usize> = HashMap::new();
    for (i, (p, _)) in parts.iter().enumerate() {
        for c in p.cos() {
            let k = Arc::as_ptr(&c.e);
            if seams.contains(&k) {
                continue;
            }
            if let Some(j) = by.insert(k, i) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a] = b;
            }
        }
    }
    // (By address: that may go to other threads.)
    let index: HashMap<usize, usize> = own.faces.iter().enumerate().map(|(i, f)| (Arc::as_ptr(f) as usize, i)).collect();
    let far = other.bbox().grow(tol);
    let mut at: HashMap<usize, At> = HashMap::new();
    for (i, (p, _)) in parts.iter().enumerate() {
        if !p.bbox().touches(&far) {
            at.insert(find(&mut root, i), At::Out);
        }
    }
    let twin = |i: usize, q: DVec3| -> Option<At> {
        let k = index[&(Arc::as_ptr(&parts[i].1) as usize)];
        twins.iter().find_map(|t| {
            let (mine, its) = if side == 0 { (t.0, t.1) } else { (t.1, t.0) };
            let g = (mine == k).then(|| &other.faces[its])?;
            let p = g.s.foot(q);
            let on = g.bbox().grow(tol).has(q) && p.distance(q) < tol * 10.0 && g.trim().has(g, p, tol) != Side::Out;
            on.then_some(if t.2 { At::Same } else { At::Against })
        })
    };
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        members.entry(find(&mut root, i)).or_default().push(i);
    }
    let left: Vec<(usize, Vec<usize>)> = members.into_iter().filter(|m| !at.contains_key(&m.0)).collect();
    let sides = crate::many::spread(&left, |(_, m)| {
        let look = |i: &usize| parts[*i].0.inner();
        let mut a = twin(m[0], look(&m[0]));
        if a.is_none() {
            // Where the other is touched there is no telling: elsewhere, then.
            let side = |q: DVec3| match other.at_tol(q, tol) {
                Side::Out => Some(At::Out),
                Side::In => Some(At::In),
                Side::On => None,
            };
            a = m.iter().take(6).find_map(|i| side(look(i)));
            a = a.or_else(|| m.iter().take(6).flat_map(|i| parts[*i].0.inners(6)).find_map(side));
        }
        a.unwrap_or_else(|| if other.at_tol(look(&m[0]), tol * 0.1) == Side::Out { At::Out } else { At::In })
    });
    at.extend(left.iter().map(|x| x.0).zip(sides));
    (0..n).map(|i| at[&find(&mut root, i)]).collect()
}

/// A body made of others, and which of their faces each of its faces is from.
#[derive(Clone, Debug, Default)]
pub struct Made {
    pub body: Body,
    /// As in [`Broken`].
    pub loose: usize,
    pub from: Vec<[u64; 2]>,
}

pub fn joined(a: &Body, b: &Body, op: Op, tol: f64) -> Made {
    let x = broken(a, b, tol);
    let mut m = Made { loose: x.loose, ..Made::default() };
    for side in 0..2 {
        for ((p, src), at) in x.parts[side].iter().zip(&x.at[side]) {
            let (back, front) = match at {
                At::In => (true, true),
                At::Out => (false, false),
                At::Same => (true, false),
                At::Against => (false, true),
            };
            if side == 1 && matches!(at, At::Same | At::Against) {
                // The first body has that piece as well.
                continue;
            }
            let has = |own: bool, o: bool| if side == 0 { op.solid(own, o) } else { op.solid(o, own) };
            let (back, front) = (has(true, back), has(false, front));
            if back == front {
                continue;
            }
            let f = if front { p.turned() } else { p.clone() };
            m.from.push([f.id, src.id]);
            m.body.faces.push(f);
        }
    }
    m
}

/// The same for two that nowhere touch: each shell stays whole, or goes.
fn clear(a: &Body, b: &Body, op: Op) -> Option<Made> {
    let room = 1e-3;
    let whole = [a.bbox().grow(room), b.bbox()];
    if whole[0].touches(&whole[1]) {
        let near: Vec<Bbox> = b.faces.iter().map(|f| f.bbox()).filter(|x| x.touches(&whole[0])).collect();
        if a.faces.iter().any(|f| { let x = f.bbox().grow(room); x.touches(&whole[1]) && near.iter().any(|y| y.touches(&x)) }) || !a.closed() || !b.closed() {
            return None;
        }
    }
    // Is a shell of one in the other?
    let within = |of: &Body, s: &[usize], other: &Body, o: &Bbox| {
        let p = of.faces[s[0]].loops.iter().flatten().next().map_or_else(|| of.faces[s[0]].inner(), |c| c.from().p);
        o.has(p) && other.at(p) != Side::Out
    };
    let mut faces: Vec<F> = vec![];
    for (side, (x, y)) in [(a, b), (b, a)].into_iter().enumerate() {
        for s in x.shells() {
            let inside = within(x, &s, y, &whole[1 - side].grow(room));
            let keep = match op {
                Op::Join => !inside,
                Op::Common => inside,
                Op::Cut if side == 0 => !inside,
                // A void: its faces would turn round.
                Op::Cut if inside => return None,
                Op::Cut => false,
            };
            if keep {
                faces.extend(s.iter().map(|i| x.faces[*i].clone()));
            }
        }
    }
    Some(Made { from: faces.iter().map(|f| [f.id, f.id]).collect(), body: Body::new(faces), loose: 0 })
}

/// One of the three on two solids.
pub fn combine(a: &Body, b: &Body, op: Op) -> Res<Made> {
    if a.faces.is_empty() || b.faces.is_empty() {
        let body = match op {
            Op::Join => Body::new(a.faces.iter().chain(&b.faces).cloned().collect()),
            Op::Cut => a.clone(),
            Op::Common => Body::default(),
        };
        return Ok(Made { from: body.faces.iter().map(|f| [f.id, f.id]).collect(), body, loose: 0 });
    }
    if let Some(m) = clear(a, b, op) {
        return Ok(m);
    }
    let mut why = String::new();
    for tol in [ON, 2e-5, 1e-6, 1e-4] {
        if crate::many::stopped() {
            return Err("stopped".into());
        }
        let m = joined(a, b, op, tol);
        if m.loose > 0 {
            if why.is_empty() {
                why = format!("the faces could not be cut all the way through ({} loose)", m.loose);
            }
            continue;
        }
        if m.body.faces.is_empty() {
            return Ok(m);
        }
        match sound(&m.body).and_then(|_| likely(a, b, op, &m.body)) {
            Ok(()) => return Ok(m),
            Err(e) => {
                if why.is_empty() {
                    why = e;
                }
            }
        }
    }
    Err(why)
}

/// Does it hold no more than it can, and no less?
fn likely(a: &Body, b: &Body, op: Op, made: &Body) -> Res<()> {
    if !a.closed() || !b.closed() {
        return Ok(());
    }
    let [a, b, v] = [a, b, made].map(|x| x.volume());
    if a < 0.0 || b < 0.0 {
        return Ok(());
    }
    let (lo, hi) = match op {
        Op::Join => (a.max(b), a + b),
        Op::Cut => ((a - b).max(0.0), a),
        Op::Common => (0.0, a.min(b)),
    };
    let room = 1e-4 * (a + b);
    if v < lo - room || v > hi + room { Err("the result cannot be right: its volume is not possible".into()) } else { Ok(()) }
}

/// Does it close, and are its faces whole?
pub fn sound(b: &Body) -> Res<()> {
    if !b.closed() {
        let n = b.uses().values().filter(|u| u.len() % 2 == 1).count();
        return Err(format!("the faces of the result do not close ({n} open edges)"));
    }
    b.area();
    for f in &b.faces {
        for l in &f.loops {
            if !(0..l.len()).all(|i| Arc::ptr_eq(l[i].to(), l[(i + 1) % l.len()].from())) {
                return Err("a loop of the result is broken".into());
            }
        }
        if (f.props().area() < 0.0 && !f.trim().sliver) || !f.props().area().is_finite() {
            return Err("a face of the result is inside out".into());
        }
    }
    Ok(())
}
