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
use crate::hash::{HashMap, HashSet};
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
    /// How often the nearest place on a spline was asked for.
    pub asked: u64,
}

struct Pool {
    v: Vec<V>,
    /// The first that was in the very same place: a bend as tight as its pipe
    /// is thick touches itself in one, where several edges end that have
    /// nothing else to do with each other.
    like: Vec<usize>,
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
        self.like.push(self.find(v.p, 1e-9).map_or(self.v.len(), |i| self.like[i]));
        self.v.push(v);
        self.grid.entry(k).or_default().push(self.v.len() - 1);
        self.v.len() - 1
    }
    fn at(&mut self, p: DVec3, tol: f64) -> usize {
        self.find(p, tol).unwrap_or_else(|| self.put(vert(p)))
    }
}

/// An edge in short pieces, each with a box around it.
pub(crate) struct Short {
    t: Vec<f64>,
    p: Vec<DVec3>,
    b: Vec<Bbox>,
    /// Round every sixteen of them.
    r: Vec<Bbox>,
    /// How far it strays from the straight way between them, for the length
    /// of that.
    sag: f64,
}

pub(crate) fn short(a: &Edg) -> Short {
    let t = a.c.pieces(a.a, a.b);
    let p: Vec<DVec3> = t.iter().map(|t| a.c.p(*t)).collect();
    let sag = if matches!(a.c, crate::curve::Curve::Line { .. }) { 0.0 } else { 0.15 };
    let b: Vec<Bbox> = p.windows(2).map(|w| Bbox::of([w[0], w[1]]).grow(w[0].distance(w[1]) * sag)).collect();
    let r = b.chunks(16).map(|c| c.iter().fold(Bbox::EMPTY, |x, y| x.join(*y))).collect();
    Short { t, p, b, r, sag }
}

/// Where two edges cross (not where they run together).
pub(crate) fn crossings(a: &Edg, b: &Edg, tol: f64) -> Vec<(f64, f64)> {
    crossed(a, &short(a), b, &short(b), tol)
}

fn crossed(a: &Edg, sa: &Short, b: &Edg, sb: &Short, tol: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    let (Short { t: ta, p: pa, b: ba, sag: ka, .. }, Short { t: tb, p: pb, b: bb, r: rb, sag: kb }) = (sa, sb);
    let all = rb.iter().fold(Bbox::EMPTY, |x, y| x.join(*y)).grow(tol);
    for i in 0..pa.len() - 1 {
        if !ba[i].touches(&all) {
            continue;
        }
        let x = ba[i].grow(tol);
        for j in (0..rb.len()).filter(|k| x.touches(&rb[*k])).flat_map(|k| k * 16..(k * 16 + 16).min(bb.len())) {
            if !x.touches(&bb[j]) {
                continue;
            }
            let (d, e) = (pa[i + 1] - pa[i], pb[j + 1] - pb[j]);
            // Newton on the distance, from the nearest of the two chords.
            let r = pb[j] - pa[i];
            let (dd, de, ee) = (d.dot(d), d.dot(e), e.dot(e));
            let det = dd * ee - de * de;
            // (The lines through both farther apart than the edges stray from
            // them: they do not meet here.)
            if r.dot(d.cross(e)).powi(2) > (tol + ka * dd.sqrt() + kb * ee.sqrt()).powi(2) * det * (1.0 + 1e-9) && det > 1e-12 * dd * ee {
                continue;
            }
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
    /// Which body's edge it was made of (2: of neither).
    side: usize,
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
        let like = &self.pool.like;
        if ends.iter().any(|x| like[*x] == like[v]) {
            return;
        }
        let c = self.cuts.entry(Arc::as_ptr(e)).or_default();
        if !c.iter().any(|x| like[x.1] == like[v]) {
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
    fn sub(&mut self, c: &crate::curve::Curve, a: f64, b: f64, v: [usize; 2], own: Option<&E>, side: usize) -> (usize, bool) {
        let like = v.map(|i| self.pool.like[i]);
        let key = (like[0].min(like[1]), like[0].max(like[1]));
        for k in self.by_ends.get(&key).into_iter().flatten() {
            let s = &self.subs[*k];
            // (Of one body two may run along each other that are not one: the
            // rim of a hole that only touches the outline, and that.)
            if s.side == side && side < 2 && s.v != v && s.v != [v[1], v[0]] {
                continue;
            }
            if s.e.c.same_path(s.e.a, s.e.b, c, a, b, self.tol * 2.0) && c.same_path(a, b, &s.e.c, s.e.a, s.e.b, self.tol * 2.0) {
                let fwd = if like[0] != like[1] {
                    self.pool.like[s.v[0]] == like[0]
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
        self.subs.push(Sub { e, v, side });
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
            // (Far from a spline is told sooner than where on it is nearest.)
            let away = || matches!(&f.s, Surf::Sheet(x) if x.farther(p, tol));
            if f.bbox().grow(tol).has(p) && !away() {
                let q = f.s.foot(p);
                if q.distance(p) < tol && f.trim().has(f, q, tol) != Side::Out {
                    return Side::On;
                }
            }
        }
        let dirs = [DVec3::new(0.577, 0.211, 0.789), DVec3::new(-0.371, 0.853, 0.367), DVec3::new(0.129, -0.417, 0.9), DVec3::new(-0.811, -0.293, -0.507), DVec3::new(0.911, -0.391, -0.131), DVec3::new(0.05, 0.31, -0.95), DVec3::new(-0.47, 0.11, 0.87)];
        let mut votes = [0, 0];
        let splines = self.faces.iter().any(|f| matches!(f.s, Surf::Sheet(_)));
        for d in dirs {
            let d = d.normalize();
            let reach = (all.size() + all.dist(p)) * 1.5 + 1.0;
            let line = crate::curve::Curve::Line { o: p, d };
            let mut best: Option<(f64, f64)> = None;
            let mut sure = true;
            for f in &self.faces {
                // (Its edges may lie beside it by a little more than that, as arcs
                // that all but touch a line leave them: all of a flat face is then
                // beside the box of its edges.)
                let b = f.bbox().grow(tol.max(1e-4));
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
                    // (A spline is followed a little past its edge.)
                    let on = f.s.foot(q);
                    if on.distance(q) > tol.max(1e-5) {
                        continue;
                    }
                    match f.trim().has(f, on, tol * 2.0) {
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
            // (Among splines two that are sure say it: one may have missed
            // something.)
            votes[inside as usize] += if !sure { 1 } else if splines { 4 } else { 8 };
            if votes[inside as usize] >= 8 {
                break;
            }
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

/// Where two faces' surfaces meet, kept for a while if a spline is one of them:
/// the same is asked again with every tolerance and every further wall that is
/// tried, and beside a spline it may take seconds.
fn met_before([f, g]: [&F; 2], both: &Bbox, touching: Vec<Vec<DVec3>>, starts: &[DVec3]) -> Meet {
    use std::hash::{Hash, Hasher};
    static KEPT: std::sync::Mutex<Option<HashMap<([u64; 2], u64), Meet>>> = std::sync::Mutex::new(None);
    let of = |touching, starts| isect::meet_but(&f.s, &g.s, both, [f.trim().span(), g.trim().span()], touching, starts);
    if !matches!((&f.s, &g.s), (Surf::Sheet(_), _) | (_, Surf::Sheet(_))) {
        return of(touching, starts);
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in [both.lo, both.hi].iter().chain(starts).chain(touching.iter().flatten()) {
        p.to_array().map(f64::to_bits).hash(&mut h);
    }
    (starts.len(), touching.iter().map(|v| v.len()).collect::<Vec<_>>()).hash(&mut h);
    let key = ([f.id, g.id], h.finish());
    let kept = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = kept().as_ref().and_then(|k| k.get(&key)) {
        return m.clone();
    }
    let m = of(touching, starts);
    if !crate::many::stopped() {
        let mut k = kept();
        let k = k.get_or_insert_default();
        if k.len() > 2000 {
            k.clear();
        }
        k.insert(key, m.clone());
    }
    m
}

/// Break both bodies up where they meet.
pub fn broken(a: &Body, b: &Body, tol: f64) -> Broken {
    broken_in(a, b, tol, None, &[])
}

/// The same, dividing only the named faces of `a` (its edges still are
/// divided where those need it).
pub fn broken_in(a: &Body, b: &Body, tol: f64, only: Option<&[usize]>, more: &[E]) -> Broken {
    broken_or_not(a, b, tol, only, more, false, &[])
}

/// Does a body run through itself: do any two of its faces go across each
/// other within them? (Faces that meet along their edges, or touch, do not.)
/// (Faces of other programs' bodies leave gaps between them, and go through
/// each other there by as much: that is not meant.)
pub fn crosses_itself(b: &Body, tol: f64) -> bool {
    if broken_or_not(b, b, tol, None, &[], true, &[]).loose == 0 {
        return false;
    }
    let l = looseness(b, b);
    l < 3e-6 || broken_or_not(b, b, tol.max(l * 2.0), None, &[], true, &[]).loose > 0
}

/// `broken_in`; or, with `ask`, no more than on how many curves faces go
/// across each other, in `loose`, and nothing else. `corners`: further points
/// on edges, where one is known to be wanted.
fn broken_or_not(a: &Body, b: &Body, tol: f64, only: Option<&[usize]>, more: &[E], ask: bool, corners: &[(E, DVec3)]) -> Broken {
    let bodies = [a, b];
    let es = [a, b].map(|x| x.edges().into_iter().chain(more.iter().cloned()).collect::<Vec<E>>());
    let boxes: [Vec<Bbox>; 2] = [0, 1].map(|i| bodies[i].faces.iter().map(|f| f.bbox().grow(tol)).collect());
    let eb: [Vec<Bbox>; 2] = [0, 1].map(|i| es[i].iter().map(|e| e.bbox().grow(tol)).collect());
    let whole: [Bbox; 2] = [0, 1].map(|i| boxes[i].iter().fold(Bbox::EMPTY, |x, y| x.join(*y)));
    let mut w = Work { pool: Pool { v: vec![], like: vec![], grid: HashMap::default(), cell: (tol * 4.0).max(1e-3) }, of: HashMap::default(), cuts: HashMap::default(), on: HashMap::default(), subs: vec![], by_ends: HashMap::default(), tol };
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
    for (e, p) in corners {
        let k = w.point(*p);
        w.cut(e, e.near(*p).0, k);
    }
    // Edges that lie on edges, and cross them.
    let itself = std::ptr::eq(a, b);
    let from = |i: usize| if itself { i + 1 } else { 0 };
    let near = |i: usize| -> Vec<usize> { if eb[0][i].touches(&whole[1]) { (from(i)..es[1].len()).filter(|j| eb[0][i].touches(&eb[1][*j])).collect() } else { vec![] } };
    // (What touches what, and where they cross, on all cores; what is made of
    // it in order.)
    let rows: Vec<Vec<usize>> = (0..es[0].len()).map(near).collect();
    let many = rows.iter().map(|r| r.len()).sum::<usize>() > 60;
    let used = [rows.iter().map(|r| !r.is_empty()).collect::<Vec<_>>(), { let mut u = vec![false; es[1].len()]; rows.iter().flatten().for_each(|j| u[*j] = true); u }];
    let shorts: [Vec<Option<Short>>; 2] = [0, 1].map(|k| es[k].iter().zip(&used[k]).map(|(e, u)| u.then(|| short(e))).collect());
    let row = |i: &usize| -> Vec<([Option<f64>; 4], Vec<(f64, f64)>)> {
        let e = &es[0][*i];
        rows[*i].iter().map(|j| {
            let f = &es[1][*j];
            // (An end that is not in the box of the other edge is not on it.)
            let on = |v: &V, y: &E, b: &Bbox| if b.has(v.p) { let (t, d) = y.near(v.p); (d < tol).then_some(t) } else { None };
            let ends = [on(&e.v[0], f, &eb[1][*j]), on(&e.v[1], f, &eb[1][*j]), on(&f.v[0], e, &eb[0][*i]), on(&f.v[1], e, &eb[0][*i])];
            let (Some(one), Some(two)) = (&shorts[0][*i], &shorts[1][*j]) else { return (ends, vec![]) };
            (ends, crossed(e, one, f, two, tol))
        }).collect()
    };
    let all: Vec<usize> = (0..es[0].len()).collect();
    let met: Vec<Vec<([Option<f64>; 4], Vec<(f64, f64)>)>> = if many { crate::many::spread(&all, row) } else { all.iter().map(row).collect() };
    for (i, ((e, js), met)) in es[0].iter().zip(&rows).zip(met).enumerate() {
        for (j, (ends, cross)) in js.iter().zip(met) {
            let f = &es[1][*j];
            for (v, y, t) in [(&e.v[0], f, ends[0]), (&e.v[1], f, ends[1]), (&f.v[0], e, ends[2]), (&f.v[1], e, ends[3])] {
                if let Some(t) = t {
                    let k = w.of[&Arc::as_ptr(v)];
                    w.cut(y, t, k);
                }
            }
            for (s, t) in cross {
                // Almost along each other: they part at the end already cut.
                if slides(e, w.cuts_of(e), s, |p| eb[1][*j].has(p) && f.near(p).1 < tol).is_some() || slides(f, w.cuts_of(f), t, |p| eb[0][i].has(p) && e.near(p).1 < tol).is_some() {
                    continue;
                }
                let k = w.point(e.c.p(s));
                w.cut(e, s, k);
                w.cut(f, t, k);
            }
        }
    }
    // Edges through faces. (Of a body broken up by itself, both ways are one.)
    let sides = if itself { 1 } else { 2 };
    // (Where an edge comes through a spline is what takes long: that on all
    // cores first, and what is made of it in order.)
    let slow = |i: usize, j: usize, side: usize| matches!(bodies[1 - side].faces[j].s, Surf::Sheet(_) | Surf::Torus { .. }) || matches!(es[side][i].c, crate::curve::Curve::Spline(_));
    let mut ahead: Vec<[usize; 3]> = vec![];
    for side in 0..sides {
        for i in (0..es[side].len()).filter(|i| eb[side][*i].touches(&whole[1 - side])) {
            ahead.extend((0..boxes[1 - side].len()).filter(|j| eb[side][i].touches(&boxes[1 - side][*j]) && slow(i, *j, side)).map(|j| [side, i, j]));
        }
    }
    // (And whether its ends lie in the face.)
    let ends = |side: usize, i: usize, j: usize| {
        let f = &bodies[1 - side].faces[j];
        es[side][i].v.each_ref().map(|v| boxes[1 - side][j].has(v.p) && f.s.sd(v.p).abs() < tol && f.trim().has(f, f.s.foot(v.p), tol) != Side::Out)
    };
    // Those within the face: where on the edge, the place, and whether it is
    // on the rim.
    let through = |side: usize, i: usize, j: usize| -> Vec<(f64, DVec3, Side)> {
        let (e, f) = (&es[side][i], &bodies[1 - side].faces[j]);
        let h = isect::hits(&e.c, e.a, e.b, &f.s, tol);
        if h.on {
            return vec![];
        }
        let place = |t: f64| {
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
                return None;
            }
            let s = f.trim().has(f, f.s.foot(p), tol);
            (s != Side::Out).then_some((t, p, s))
        };
        h.t.into_iter().filter_map(place).collect()
    };
    let hit = |[side, i, j]: &[usize; 3]| (through(*side, *i, *j), ends(*side, *i, *j));
    let hit = |x: &[usize; 3]| crate::nurbs::asked(|| hit(x));
    let hit: Vec<_> = if ahead.len() > 8 { crate::many::spread(&ahead, hit) } else { ahead.iter().map(hit).collect() };
    let mut asked: u64 = hit.iter().map(|h| h.1).sum();
    let mut hit: HashMap<[usize; 3], (Vec<(f64, DVec3, Side)>, [bool; 2])> = ahead.into_iter().zip(hit.into_iter().map(|h| h.0)).collect();
    for side in 0..sides {
        for (i, e) in es[side].iter().enumerate() {
            if !eb[side][i].touches(&whole[1 - side]) {
                continue;
            }
            for (j, f) in bodies[1 - side].faces.iter().enumerate() {
                if !eb[side][i].touches(&boxes[1 - side][j]) {
                    continue;
                }
                let fk = Arc::as_ptr(f);
                let (h, ends) = hit.remove(&[side, i, j]).unwrap_or_else(|| (through(side, i, j), ends(side, i, j)));
                for (v, on) in e.v.iter().zip(ends) {
                    if on {
                        let k = w.of[&Arc::as_ptr(v)];
                        w.on.entry(fk).or_default().insert(k);
                    }
                }
                for (t, p, s) in h {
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
    for side in 0..sides {
        let own: HashSet<usize> = bodies[1 - side].verts().iter().map(|v| w.of[&Arc::as_ptr(v)]).collect();
        let at: Vec<(usize, DVec3)> = w.pool.v.iter().enumerate().map(|(k, v)| (k, v.p)).filter(|(k, p)| !own.contains(k) && whole[1 - side].has(*p)).collect();
        // (Which of them are on each edge: on all cores.)
        let on = |i: &usize| {
            let e = &es[side][*i];
            if !eb[side][*i].touches(&whole[1 - side]) {
                return vec![];
            }
            at.iter().filter(|(_, p)| eb[side][*i].has(*p) && !e.v.iter().any(|x| x.p.distance(*p) < tol * 4.0)).filter_map(|(k, p)| { let (t, d) = e.near(*p); (d < tol).then_some((*k, t)) }).collect::<Vec<_>>()
        };
        let all: Vec<usize> = (0..es[side].len()).collect();
        let on: Vec<Vec<(usize, f64)>> = if all.len() * at.len() > 2000 { crate::many::spread(&all, on) } else { all.iter().map(on).collect() };
        for (e, on) in es[side].iter().zip(on) {
            for (k, t) in on {
                if !w.cuts_of(e).iter().any(|c| c.1 == k) {
                    w.cut(e, t, k);
                }
            }
        }
    }
    // Two round faces of one size touch at two points as they cross. Where such
    // a point is on the edge of one of them, the edge is in two there: what is
    // within both of them begins at it.
    for (i, f) in a.faces.iter().enumerate().filter(|(_, f)| matches!(f.s, Surf::Cylinder { .. })) {
        for (j, g) in b.faces.iter().enumerate().filter(|(j, g)| matches!(g.s, Surf::Cylinder { .. }) && boxes[0][i].touches(&boxes[1][*j])) {
            for n in isect::nodes(&f.s, &g.s) {
                let at = [(f, &boxes[0][i]), (g, &boxes[1][j])].map(|(f, b)| if b.has(n) { f.trim().has(f, f.s.foot(n), tol) } else { Side::Out });
                if at.contains(&Side::Out) || !at.contains(&Side::On) {
                    continue;
                }
                let k = w.point(n);
                for (f, at) in [f, g].into_iter().zip(at) {
                    w.on.entry(Arc::as_ptr(f)).or_default().insert(k);
                    if at == Side::On {
                        for c in f.cos() {
                            let (t, d) = c.e.near(n);
                            if d < tol && c.e.v.iter().all(|v| v.p.distance(n) > tol) && !w.cuts_of(&c.e).iter().any(|c| c.1 == k) {
                                w.cut(&c.e, t, k);
                            }
                        }
                    }
                }
            }
        }
    }
    // The edges in pieces.
    let mut pieces: HashMap<Ek, Vec<(usize, bool)>> = HashMap::default();
    for (side, e) in es.iter().enumerate().flat_map(|(i, v)| v.iter().map(move |e| (i, e))) {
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
            if ends[0] == ends[1] && !e.closed() && v.len() == 2 && e.length() < tol * 10.0 {
                // So short that its ends have become one. (One that goes all
                // the way round between two points at one place stays.)
                continue;
            }
            out.push(w.sub(&e.c, x[0].0, x[1].0, [x[0].1, x[1].1], Some(e), side));
        }
        pieces.insert(Arc::as_ptr(e), out);
    }
    let rim = |pieces: &HashMap<Ek, Vec<(usize, bool)>>, f: &F| -> HashSet<usize> { f.cos().flat_map(|c| pieces[&Arc::as_ptr(&c.e)].iter().map(|x| x.0)).collect() };
    let rims: [Vec<HashSet<usize>>; 2] = [0, 1].map(|i| bodies[i].faces.iter().map(|f| rim(&pieces, f)).collect());
    // Edges of one body that run in a face of the other.
    let mut inner: [Vec<HashSet<usize>>; 2] = [0, 1].map(|i| vec![HashSet::default(); bodies[i].faces.len()]);
    let mut seams: HashSet<usize> = HashSet::default();
    let mut crossing: HashMap<usize, Vec<[usize; 2]>> = HashMap::default();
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
        // (Of a body broken up by itself both are one.)
        if itself && side == 1 {
            inner[1] = inner[0].clone();
            onto[1] = onto[0].clone();
            break;
        }
        let mut own: HashSet<usize> = HashSet::default();
        for (i, e) in es[1 - side].iter().enumerate() {
            if eb[1 - side][i].touches(&whole[side]) {
                own.extend(pieces[&Arc::as_ptr(e)].iter().map(|x| x.0));
            }
        }
        let mut own: Vec<usize> = own.into_iter().collect();
        own.sort();
        let rimmed: HashSet<usize> = rims[side].iter().flatten().copied().collect();
        // (Which faces the middle of each lies on: on all cores.)
        let lie = |k: &usize| {
            let m = w.subs[*k].e.mid();
            bodies[side].faces.iter().enumerate().filter(|(j, f)| boxes[side][*j].has(m) && f.s.sd(m).abs() <= tol && !rims[side][*j].contains(k)).map(|x| x.0).collect::<Vec<usize>>()
        };
        let lie: Vec<Vec<usize>> = if own.len() > 200 { crate::many::spread(&own, lie) } else { own.iter().map(lie).collect() };
        for (k, lie) in own.into_iter().zip(lie) {
            if rimmed.contains(&k) {
                seams.insert(k);
            }
            let s = &w.subs[k];
            let m = s.e.mid();
            for j in lie {
                let f = &bodies[side].faces[j];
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
    let pairs: Vec<[usize; 2]> = (0..a.faces.len()).filter(|i| boxes[0][*i].touches(&whole[1])).flat_map(|i| (0..b.faces.len()).map(move |j| [i, j])).filter(|[i, j]| boxes[0][*i].touches(&boxes[1][*j]) && (!itself || i <= j)).collect();
    let (rims, onto) = (&rims, &onto);
    // The points there are by now that are on each of the faces that are no
    // splines (those that come later are looked at one by one).
    let so_far = w.pool.v.len();
    let on_it = |side: usize, among: &dyn Fn(usize) -> bool| -> Vec<Vec<usize>> {
        let all: Vec<usize> = (0..bodies[side].faces.len()).collect();
        let one = |j: &usize| {
            let (f, x) = (&bodies[side].faces[*j], &boxes[side][*j]);
            if matches!(f.s, Surf::Sheet(_)) { vec![] } else { (0..so_far).filter(|k| { let p = w.pool.v[*k].p; x.has(p) && f.s.sd(p).abs() < tol }).collect() }
        };
        if !all.iter().any(|j| among(*j)) { return vec![vec![]; all.len()]; }
        if so_far * all.len() > 20_000 { crate::many::spread(&all, one) } else { all.iter().map(one).collect() }
    };
    let on_a = on_it(0, &|i| pairs.iter().any(|p| p[0] == i));
    let on_b = if itself { None } else { Some(on_it(1, &|j| pairs.iter().any(|p| p[1] == j))) };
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
        let line = |k: &usize| -> Vec<DVec3> {
            let e = &subs[*k].e;
            e.c.sample(e.a, e.b, crate::curve::Fine { chord: 0.002, angle: 0.2, relative: true }).iter().map(|t| e.c.p(*t)).collect()
        };
        let mut touching: Vec<Vec<DVec3>> = known
            .iter()
            .map(|k| {
                let e = &subs[*k].e;
                let mut p = line(k);
                let on = both.size() * 0.1;
                p.insert(0, p[0] - e.c.tangent(e.a) * on);
                p.push(*p.last().unwrap() + e.c.tangent(e.b) * on);
                p
            })
            .collect();
        // (Asked only whether they cross: along the edges they share they
        // meet, and need not be followed to be told so. But where an edge
        // ends, they may go on through each other.)
        if ask && at[0] != at[1] && (matches!(f.s, Surf::Sheet(_)) || matches!(g.s, Surf::Sheet(_))) {
            let mut rim: Vec<usize> = rims[0][at[0]].intersection(&rims[1][at[1]]).filter(|k| !known.contains(k)).copied().collect();
            rim.sort();
            let on = |p: DVec3| [f, g].iter().all(|f| { let q = f.s.foot(p); q.distance(p) < both.size() * 1e-3 && f.trim().has(f, q, tol) == Side::In });
            let further = |p: DVec3, t: DVec3| [3e-3, 0.02, 0.06].iter().any(|x| on(p + t * (both.size() * x)));
            if !rim.iter().any(|k| { let e = &subs[*k].e; !e.closed() && (further(e.c.p(e.a), -e.c.tangent(e.a)) || further(e.c.p(e.b), e.c.tangent(e.b))) }) {
                touching.extend(rim.iter().map(line));
            }
        }
        let starts: Vec<DVec3> = shared(at).iter().map(|v| pts[*v].p).collect();
        met_before([f, g], &both, touching, &starts)
    };
    let first = |at: &[usize; 2]| -> Result<bool, Met> {
        let (f, g, both) = (&a.faces[at[0]], &b.faces[at[1]], both(*at));
        let look: Vec<DVec3> = if let (Surf::Plane { .. }, Surf::Plane { .. }) = (&f.s, &g.s) {
            both.corners().iter().map(|p| f.s.foot(*p)).filter(|p| both.grow(tol * 10.0).has(*p)).collect()
        } else if matches!(f.s, Surf::Sheet(_)) || matches!(g.s, Surf::Sheet(_)) {
            // Where both faces are, if they are one surface there.
            let mut p: Vec<DVec3> = vec![];
            for (x, y) in [(f, g), (g, f)] {
                let mut near: Vec<DVec3> = x.trim().inside.iter().copied().filter(|p| boxes_near(y, *p)).collect();
                if near.is_empty() {
                    // (A narrow one has none there.)
                    near.extend(x.inners(4).into_iter().filter(|p| boxes_near(y, *p)));
                }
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
        // (Along splines the stretches of it that count take long as well.)
        let shared = shared(*at);
        let cuts = (!m.c.is_empty() && (matches!(f.s, Surf::Sheet(_)) || matches!(g.s, Surf::Sheet(_)))).then(|| m.c.iter().map(|c| { let c = begun(c, &shared, &w.pool.v, tol); let s = stretches(&c, f, g, &w.pool.v, tol, &shared); (c, s) }).collect::<Vec<_>>());
        Err((known, m, cuts, shared))
    };
    // (Flat faces and round ones alone are done sooner than others wake.)
    let hard = pairs.len() > 40 || pairs.iter().any(|[i, j]| matches!((&a.faces[*i].s, &b.faces[*j].s), (Surf::Sheet(_) | Surf::Torus { .. }, _) | (_, Surf::Sheet(_) | Surf::Torus { .. })));
    let first = |at: &[usize; 2]| crate::nurbs::asked(|| first(at));
    let met: Vec<(Result<bool, Met>, u64)> = if hard { crate::many::spread(&pairs, first) } else { pairs.iter().map(first).collect() };
    asked += met.iter().map(|m| m.1).sum::<u64>();
    let met: Vec<Result<bool, Met>> = met.into_iter().map(|m| m.0).collect();
    // A curve may leave a face across an edge that lies on the other one, all
    // of it: two tubes that run on in each other until one turns off. Nothing
    // tells of that point before the curve is there. Then all over again,
    // with those points.
    if corners.is_empty() && !ask && !itself {
        let mut found: Vec<(E, DVec3)> = vec![];
        for ([i, j], m) in pairs.iter().zip(&met) {
            let Err((_, m, ..)) = m else { continue };
            for (f, g) in if m.c.is_empty() { vec![] } else { vec![(&a.faces[*i], &b.faces[*j]), (&b.faces[*j], &a.faces[*i])] } {
                for e in f.cos().map(|c| &c.e) {
                    if !(0..5).all(|k| g.s.sd(e.c.p(e.a + (e.b - e.a) * (k as f64 + 0.35) / 5.0)).abs() < tol) {
                        continue;
                    }
                    for c in &m.c {
                        let c = edge(c.c.clone(), c.a, c.b, vert(c.c.p(c.a)), vert(c.c.p(c.b)));
                        for (t, _) in crossings(e, &c, tol) {
                            let p = e.c.p(t);
                            let new = pieces[&Arc::as_ptr(e)].iter().all(|k| w.subs[k.0].v.iter().all(|v| w.pool.v[*v].p.distance(p) > tol * 4.0)) && !found.iter().any(|x| Arc::ptr_eq(&x.0, e) && x.1.distance(p) < tol * 4.0);
                            if new && g.trim().has(g, g.s.foot(p), tol) != Side::Out {
                                found.push((e.clone(), p));
                            }
                        }
                    }
                }
            }
        }
        if !found.is_empty() {
            let mut x = broken_or_not(a, b, tol, only, more, ask, &found);
            x.asked += asked;
            return x;
        }
    }
    let mut cut_off = 0;
    for (at, met) in pairs.into_iter().zip(met) {
        let [i, j] = at;
        let (f, g) = (&a.faces[i], &b.faces[j]);
        {
            let (known, mut m, cuts, before) = match met {
                Ok(way) => {
                    twins.push((i, j, way));
                    // (A body broken up by itself: each pair once, for both ways.)
                    if itself && i != j {
                        twins.push((j, i, way));
                    }
                    continue;
                }
                Err(m) => m,
            };
            // Has more come to light meanwhile?
            let now = touch(at, &inner, &w.subs);
            let again = now != known;
            if again {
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
                // (Both lists are in order.)
                let (x, y) = (&on_a[i], &on_b.as_ref().unwrap_or(&on_a)[j]);
                let mut n = 0;
                for k in x {
                    while n < y.len() && y[n] < *k {
                        n += 1;
                    }
                    if n < y.len() && y[n] == *k && room.has(w.pool.v[*k].p) {
                        shared.push(*k);
                    }
                }
                for (k, v) in w.pool.v.iter().enumerate().skip(so_far) {
                    if room.has(v.p) && f.s.sd(v.p).abs() < tol && g.s.sd(v.p).abs() < tol {
                        shared.push(k);
                    }
                }
            }
            shared.sort();
            shared.dedup();
            let done = cuts.filter(|_| !again && shared == before);
            let done = done.unwrap_or_else(|| m.c.iter().map(|c| { let c = begun(c, &shared, &w.pool.v, tol); let s = stretches(&c, f, g, &w.pool.v, tol, &shared); (c, s) }).collect());
            // One that stops amid both faces, where nothing ends, was lost on
            // the way: rather nothing than a body with a piece missing.
            for (c, _) in done.iter().filter(|c| !ask && matches!(c.0.c, crate::curve::Curve::Spline(_))) {
                let ends = [c.a, c.b].map(|t| c.c.p(t));
                if ends[0].distance(ends[1]) > tol * 4.0 {
                    let lost = |p: &DVec3| [f, g].iter().all(|f| { let q = f.s.foot(*p); q.distance(*p) < tol && f.trim().has(f, q, tol) == Side::In }) && f.s.normal_at(*p).cross(g.s.normal_at(*p)).length() > 0.05 && !shared.iter().any(|v| w.pool.v[*v].p.distance(*p) < tol * 4.0);
                    cut_off += ends.iter().filter(|p| lost(p)).count();
                }
            }
            for (c, all) in &done {
                for (mut s, rimmed, across) in all.iter().copied() {
                    if s.2[0] == NEW {
                        let v = w.pool.put(vert(c.c.p(c.a)));
                        s.2 = [v, v];
                    }
                    let k = w.sub(&c.c, s.0, s.1, s.2, None, 2).0;
                    if !rimmed && across {
                        crossing.entry(k).or_default().push([i, j]);
                        if itself && i != j {
                            crossing.entry(k).or_default().push([j, i]);
                        }
                    }
                    for (x, y) in if itself && i != j { vec![(i, j), (j, i)] } else { vec![(i, j)] } {
                        if !rims[0][x].contains(&k) {
                            inner[0][x].insert(k);
                        }
                        if !rims[1][y].contains(&k) {
                            inner[1][y].insert(k);
                        }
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
    if ask {
        // Only where faces go across each other: not where an edge alone is
        // cut, as where the body touches itself at a point of it (two round
        // faces of one size across a mitre), nor where faces only touch
        // along a curve, as shells of a body may.
        return Broken { parts: [vec![], vec![]], at: [vec![], vec![]], seams: HashSet::default(), inner: [vec![], vec![]], loose: crossing.len(), asked };
    }
    // The faces in pieces.
    let mut parts: [Vec<(F, F)>; 2] = [vec![], vec![]];
    let mut loose = cut_off;
    let mut cut = vec![];
    for side in 0..sides {
        for (j, f) in bodies[side].faces.iter().enumerate() {
            let mut changed = !inner[side][j].is_empty();
            let mut loops: Vec<Vec<(usize, bool)>> = f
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
            // A loop so small that all of its points have become one is gone,
            // and so is a face that had no other.
            loops.retain(|l| !l.is_empty());
            if loops.is_empty() && !f.loops.is_empty() {
                continue;
            }
            let mut inn: Vec<usize> = inner[side][j].iter().copied().collect();
            inn.sort();
            if inn.is_empty() {
                let l = loops.iter().map(|l| l.iter().map(|(k, d)| Co::new(&w.subs[*k].e, *d)).collect()).collect();
                parts[side].push((face(f.s.clone(), f.flip, l), f.clone()));
                continue;
            }
            cut.push((side, j, parts[side].len(), loops, inn));
        }
    }
    // (Many cuts through many faces: each face by itself, on all cores.)
    let many = cut.len() > 3 && cut.iter().map(|c| c.4.len()).sum::<usize>() > 100;
    let one = |c: &(usize, usize, usize, Vec<Vec<(usize, bool)>>, Vec<usize>)| divided(&bodies[c.0].faces[c.1], &c.3, &c.4, &w.subs);
    let made: Vec<Vec<F>> = if many { crate::many::spread(&cut, one) } else { cut.iter().map(one).collect() };
    let mut put = [0, 0];
    for ((side, j, at, _, inn), new) in cut.iter().zip(made) {
        {
            let (side, j, f) = (*side, *j, &bodies[*side].faces[*j]);
            // Where two faces of the other body touch, and so end on this one
            // along the same edge, there is nothing between them to divide.
            let once = |k: &&usize| crossing.get(*k).is_some_and(|p| p.iter().filter(|p| p[side] == j).count() == 1);
            let mut uses: HashMap<Ek, Vec<usize>> = HashMap::default();
            for (n, p) in new.iter().enumerate() {
                for c in p.cos() {
                    uses.entry(Arc::as_ptr(&c.e)).or_default().push(n);
                }
            }
            loose += inn.iter().filter(once).filter(|k| !uses.get(&Arc::as_ptr(&w.subs[**k].e)).is_some_and(|u| u.len() == 2 && u[0] != u[1])).count();
            let at = at + put[side];
            put[side] += new.len();
            parts[side].splice(at..at, new.into_iter().map(|p| (p, f.clone())));
        }
    }
    // (Of a body broken up by itself both are one.)
    if itself {
        parts[1] = parts[0].clone();
    }
    let seams: HashSet<Ek> = seams.iter().map(|k| Arc::as_ptr(&w.subs[*k].e)).collect();
    let at = [0, 1].map(|side| places(&parts[side], bodies[side], bodies[1 - side], &seams, &twins, side, tol));
    let inner = inner.map(|v| v.into_iter().map(|s| { let mut s: Vec<usize> = s.into_iter().collect(); s.sort(); s.into_iter().map(|k| w.subs[k].e.clone()).collect() }).collect());
    if !a.closed() || !b.closed() || only.is_some() {
        loose = 0;
    }
    Broken { parts, at, seams, inner, loose, asked }
}

/// A closed spline, begun at one of the points on it instead.
fn begun(c: &Piece, shared: &[usize], pts: &[V], tol: f64) -> Piece {
    let crate::curve::Curve::Spline(s) = &c.c else { return c.clone() };
    if c.c.p(c.a).distance(c.c.p(c.b)) > 1e-7 {
        return c.clone();
    }
    for v in shared {
        let p = pts[*v].p;
        let t = c.c.nearest(p, c.a, c.b);
        if c.c.p(t).distance(p) < tol * 2.0 {
            if t < c.a + 1e-9 || t > c.b - 1e-9 {
                return c.clone();
            }
            let s = s.part(t, c.b).then(&s.part(c.a, t));
            return Piece { c: crate::curve::Curve::Spline(s), a: t, b: t + c.b - c.a };
        }
    }
    c.clone()
}

/// What two faces have in common: the edges known before, where they go
/// through each other, the stretches of that, and the points they were found by.
type Met = (Vec<usize>, Meet, Option<Vec<(Piece, Vec<Stretch>)>>, Vec<usize>);

/// From where to where on the curve, between which points; does it run along
/// the rim of one of them, and do they go across each other there?
type Stretch = ((f64, f64, [usize; 2]), bool, bool);
const NEW: usize = usize::MAX;

/// The stretches of a curve that run within both faces.
/// (One with no corner yet: `NEW` is where it begins.)
fn stretches(c: &Piece, f: &F, g: &F, pts: &[V], tol: f64, shared: &[usize]) -> Vec<Stretch> {
    let closed = c.c.p(c.a).distance(c.c.p(c.b)) < 1e-7;
    let mut at: Vec<(f64, usize)> = vec![];
    for v in shared {
        let p = pts[*v].p;
        let t = c.c.nearest(p, c.a, c.b);
        if c.c.p(t).distance(p) < tol * 2.0 {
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
            if f.s.foot(p).distance(p) > tol || g.s.foot(p).distance(p) > tol {
                return None;
            }
            let (s, t) = (f.trim().has(f, f.s.foot(p), tol), g.trim().has(g, g.s.foot(p), tol));
            if s == Side::Out || t == Side::Out {
                return None;
            }
            if s == Side::On || t == Side::On {
                n += 1;
            }
        }
        Some(n >= 2)
    };
    // Where they only touch it need not divide anything.
    let across = |t0: f64, t1: f64| [0.3, 0.5, 0.8].iter().any(|x| { let p = c.c.p(t0 + (t1 - t0) * x); f.s.normal_at(p).cross(g.s.normal_at(p)).length() > 1e-2 });
    let mut out = vec![];
    if at.is_empty() {
        if closed && within(c.a, c.b) == Some(false) {
            out.push(((c.a, c.b, [NEW, NEW]), false, across(c.a, c.b)));
        }
        return out;
    }
    for x in at.windows(2) {
        // (From a point and back to it within a hair's breadth: no curve, the
        // surfaces only touch there.)
        let same = x[0].1 == x[1].1;
        if (same && at.len() > 2) || c.c.length(x[0].0, x[1].0) < if same { tol * 20.0 } else { tol } {
            continue;
        }
        if let Some(r) = within(x[0].0, x[1].0) {
            out.push(((x[0].0, x[1].0, [x[0].1, x[1].1]), r, across(x[0].0, x[1].0)));
        }
    }
    if closed {
        // Over the place where the curve begins.
        let (a, z) = (at[0], *at.last().unwrap());
        let m = c.b - c.a;
        if z.0 < c.b - 1e-9 || a.0 > c.a + 1e-9 {
            // (A spline has been turned to begin at one of the points.)
            let round = matches!(c.c, crate::curve::Curve::Circle { .. } | crate::curve::Curve::Ellipse { .. });
            if round && c.c.length(z.0, a.0 + m) > tol {
                if let Some(r) = within(z.0, a.0 + m) {
                    out.push(((z.0, a.0 + m, [z.1, a.1]), r, across(z.0, a.0 + m)));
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
    let mut vs: HashMap<*const Vert, usize> = HashMap::default();
    let mut at: HashMap<Ek, usize> = HashMap::default();
    let mut put = |e: &E| {
        *at.entry(Arc::as_ptr(e)).or_insert_with(|| {
            let v = [0, 1].map(|i| {
                let n = vs.len();
                *vs.entry(Arc::as_ptr(&e.v[i])).or_insert(n)
            });
            subs.push(Sub { e: e.clone(), v, side: 2 });
            subs.len() - 1
        })
    };
    let l: Vec<Vec<(usize, bool)>> = loops.iter().map(|l| l.iter().map(|c| (put(&c.e), c.fwd)).collect()).collect();
    let i: Vec<usize> = inner.iter().map(&mut put).collect();
    divided(f, &l, &i, &subs)
}

fn divided(f: &F, loops: &[Vec<(usize, bool)>], inner: &[usize], subs: &[Sub]) -> Vec<F> {
    // (In a place where a body touches itself there are several points, and a
    // curve that ends there may have been given any: here it is that of the
    // rim, if that has just one there.)
    let place = |k: usize, i: usize| subs[k].e.v[i].p;
    let mut rim: HashMap<usize, DVec3> = HashMap::default();
    loops.iter().flatten().for_each(|x| (0..2).for_each(|i| { rim.insert(subs[x.0].v[i], place(x.0, i)); }));
    let mut same: HashMap<usize, usize> = HashMap::default();
    let mut free: Vec<(usize, DVec3)> = vec![];
    for (k, i) in inner.iter().flat_map(|k| [(*k, 0), (*k, 1)]) {
        let (v, p) = (subs[k].v[i], place(k, i));
        if rim.contains_key(&v) || same.contains_key(&v) {
            continue;
        }
        let mut there = rim.iter().filter(|r| r.1.distance(p) < 1e-9).map(|r| *r.0);
        let to = match (there.next(), there.next()) {
            (Some(r), None) => r,
            _ => free.iter().find(|x| x.1.distance(p) < 1e-9).map_or(v, |x| x.0),
        };
        if to == v {
            free.push((v, p));
        }
        same.insert(v, to);
    }
    let ends_of = |k: usize| subs[k].v.map(|v| same.get(&v).copied().unwrap_or(v));
    // Edges that end in the middle of the face divide nothing.
    let mut inner: Vec<usize> = inner.to_vec();
    loop {
        let mut n: HashMap<usize, u32> = HashMap::default();
        for k in loops.iter().flatten().map(|x| x.0).chain(inner.iter().copied()) {
            for v in ends_of(k) {
                *n.entry(v).or_default() += 1;
            }
        }
        let before = inner.len();
        inner.retain(|k| ends_of(*k)[0] == ends_of(*k)[1] || ends_of(*k).iter().all(|v| n[v] > 1));
        if inner.len() == before {
            break;
        }
    }
    // Half edges: each with the face to its left.
    let mut half: Vec<(usize, bool)> = loops.iter().flatten().copied().collect();
    for k in &inner {
        half.extend([(*k, true), (*k, false)]);
    }
    let from = |h: (usize, bool)| ends_of(h.0)[!h.1 as usize];
    let to = |h: (usize, bool)| ends_of(h.0)[h.1 as usize];
    // At each point, all ends of edges in the order they lie around it.
    struct End {
        /// Its tangent's, and that of a point a little way on.
        angle: f64,
        chord: f64,
        half: (usize, bool),
        /// Is there a half edge that leaves this way?
        leaves: Option<usize>,
    }
    let mut ends: HashMap<usize, Vec<End>> = HashMap::default();
    let leaving: HashMap<(usize, bool), usize> = half.iter().enumerate().map(|(i, h)| (*h, i)).collect();
    let mut shortest: HashMap<usize, f64> = HashMap::default();
    let used: HashSet<usize> = half.iter().map(|h| h.0).collect();
    for k in &used {
        let e = &subs[*k].e;
        let l = if e.closed() { e.length() * 0.3 } else { e.v[0].p.distance(e.v[1].p) };
        for v in ends_of(*k) {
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
            // Two that run on top of each other (a seam made of two edges) have
            // the face on their far sides: first the one that arrives.
            for x in i + 1..j {
                if (l[x].chord - l[x - 1].chord).abs() < 1e-9 && l[x - 1].leaves.is_some() && l[x].leaves.is_none() {
                    l.swap(x - 1, x);
                }
            }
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
        // Only those about it can have it (around a cylinder nobody knows).
        let reach: Vec<(glam::DVec2, glam::DVec2)> = t.rounds.iter().map(|r| {
            let more = (r.hi - r.lo) * 0.1 + glam::DVec2::splat(TOL * 10.0);
            (r.lo - more, r.hi + more)
        }).collect();
        let flat = matches!(all.s, Surf::Plane { .. });
        let about = |o: usize, i: usize| {
            let (o, i) = (reach[o], reach[i]);
            (!flat || (o.0.x < i.1.x && i.0.x < o.1.x)) && o.0.y < i.1.y && i.0.y < o.1.y
        };
        for i in (0..a.len()).filter(|i| a[*i] <= 0.0) {
            let mut best: Option<(f64, usize)> = None;
            for (n, o) in outer.iter().enumerate() {
                if a[*o] <= -a[i] * (1.0 + 1e-9) || best.is_some_and(|b| b.0 < a[*o]) || !about(*o, i) {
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
    let mut by: HashMap<Ek, usize> = HashMap::default();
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
    let mut at: HashMap<usize, At> = HashMap::default();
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
    let mut members: HashMap<usize, Vec<usize>> = HashMap::default();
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
    let mut tols = vec![ON, 2e-5, 1e-6, 1e-4];
    let mut n = 0;
    while n < tols.len() {
        let tol = tols[n];
        n += 1;
        if crate::many::stopped() {
            return Err("stopped".into());
        }
        // Bodies of other programs, whose faces leave gaps between them: the
        // cut of one face ends as far from that of the next.
        if n == tols.len() && n == 4 {
            let l = looseness(a, b).max(looseness(b, a));
            if l > 3e-6 {
                tols.extend([1.2 * l, 4.0 * l].into_iter().filter(|t| *t > ON && *t < 0.03));
            }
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
        let m = zipped(m);
        match sound(&m.body).and_then(|_| likely(a, b, op, &m.body)) {
            Ok(()) => return Ok(if op == Op::Cut && a.closed() { swept(m) } else { m }),
            Err(e) => {
                if why.is_empty() {
                    why = e;
                }
            }
        }
    }
    Err(why)
}

/// Without the skins a cut leaves where it begins a hair inside a face: pieces
/// of their own, thinner than anything that is made.
fn swept(mut m: Made) -> Made {
    let shells = m.body.shells();
    if shells.len() < 2 {
        return m;
    }
    let skin = |s: &Vec<usize>| {
        if s.len() > 16 {
            return false;
        }
        let x = Body::new(s.iter().map(|i| m.body.faces[*i].clone()).collect());
        let (v, a) = (x.volume(), x.faces.iter().map(|f| f.props().area().abs()).sum::<f64>());
        v > 0.0 && v < 1e-4 * a
    };
    let gone: HashSet<usize> = shells.iter().filter(|s| skin(s)).flatten().copied().collect();
    if gone.is_empty() || gone.len() == m.body.faces.len() {
        return m;
    }
    let ids: HashSet<u64> = gone.iter().map(|i| m.body.faces[*i].id).collect();
    m.body = Body::new(m.body.faces.iter().filter(|f| !ids.contains(&f.id)).cloned().collect());
    m.from.retain(|p| !ids.contains(&p[0]));
    m
}

/// How far the edges of a body are from its faces, there where the other is.
fn looseness(a: &Body, b: &Body) -> f64 {
    let room = b.bbox().grow(1e-3);
    let uses = a.uses();
    let list: Vec<(E, Vec<usize>)> = a.edges().into_iter().filter(|e| e.bbox().touches(&room)).filter_map(|e| { let u = uses.get(&Arc::as_ptr(&e))?.iter().map(|x| x.0).collect(); Some((e, u)) }).collect();
    let off = |(e, f): &(E, Vec<usize>)| crate::tight::off(e, &f.iter().map(|i| &a.faces[*i].s).collect::<Vec<_>>());
    let v = if list.len() > 100 { crate::many::spread(&list, off) } else { list.iter().map(off).collect() };
    v.into_iter().filter(|l| *l < 0.03).fold(0.0, f64::max)
}

/// Faces of no width, whose two edges lie on each other, taken out: the edges
/// are one there. (Where two cuts end almost, but not quite, at one place.)
fn zipped(mut m: Made) -> Made {
    let flat = |f: &F| -> Option<[Co; 2]> {
        let [l] = &f.loops[..] else { return None };
        let [c, d] = &l[..] else { return None };
        if c.e.closed() || d.e.closed() {
            return None;
        }
        // (Forth and back along one edge: nothing, but for a ball with a seam.)
        if Arc::ptr_eq(&c.e, &d.e) {
            return (c.fwd != d.fwd && f.props().area().abs() < ON * c.e.length()).then(|| [c.clone(), d.clone()]);
        }
        let on = |a: &Edg, b: &Edg| (1..8).all(|k| b.near(a.c.p(a.a + (a.b - a.a) * k as f64 / 8.0)).1 < ON);
        (on(&c.e, &d.e) && on(&d.e, &c.e)).then(|| [c.clone(), d.clone()])
    };
    while let Some((i, [c, d])) = m.body.faces.iter().enumerate().find_map(|(i, f)| Some((i, flat(f)?))) {
        m.body.faces.remove(i);
        for f in &mut m.body.faces {
            if !Arc::ptr_eq(&c.e, &d.e) && f.cos().any(|x| Arc::ptr_eq(&x.e, &d.e)) {
                // What went on along the one goes along the other now.
                let swap = |x: &Co| if Arc::ptr_eq(&x.e, &d.e) { Co { e: c.e.clone(), fwd: if x.fwd == d.fwd { !c.fwd } else { c.fwd } } } else { x.clone() };
                *f = face_id(f.id, f.s.clone(), f.flip, f.loops.iter().map(|l| l.iter().map(swap).collect()).collect());
            }
        }
    }
    m
}

/// Does it hold no more than it can, and no less?
fn likely(a: &Body, b: &Body, op: Op, made: &Body) -> Res<()> {
    if !a.closed() || !b.closed() {
        return Ok(());
    }
    let was = 2.0 * (a.unclosed() + b.unclosed());
    let [a, b, v] = [a, b, made].map(|x| x.volume());
    if a < 0.0 || b < 0.0 {
        return Ok(());
    }
    let (lo, hi) = match op {
        Op::Join => (a.max(b), a + b),
        Op::Cut => ((a - b).max(0.0), a),
        Op::Common => (0.0, a.min(b)),
    };
    if made.unclosed() > 1e-4 + was {
        return Err("the faces of the result do not meet".into());
    }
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
            // (Where a body touches itself several points lie in one place, and
            // two edges that meet there may each have another of them.)
            let on = |x: &V, y: &V| Arc::ptr_eq(x, y) || x.p.distance(y.p) < 1e-9;
            if !(0..l.len()).all(|i| on(l[i].to(), l[(i + 1) % l.len()].from())) {
                return Err("a loop of the result is broken".into());
            }
        }
        if (f.props().area() < 0.0 && !f.trim().sliver) || !f.props().area().is_finite() {
            return Err("a face of the result is inside out".into());
        }
    }
    // What all the faces turn outward must come to nothing.
    if b.unclosed() > 5e-4 {
        return Err("the faces of the result do not meet".into());
    }
    Ok(())
}

/// All of what makes a solid, where `sound` is what is asked while working
/// (and `Body::closed` less again): beside that, no face is there twice, and
/// where the body has more than one shell, they touch at the most.
///
/// How many shells a point is in (a hollow counting against the one it is
/// in) must be 1 just within every face and 0 just without. Each shell is
/// cut where the skin of another crosses or touches it, so that no piece has
/// another's skin running through it; a point on the piece then tells how
/// many shells all of the piece lies in. Shells whose skins come nowhere
/// near each other are told about by one point. Nothing here is measured
/// against the size of the body: only the kernel's tolerance, as everywhere.
///
/// Nor may a shell go through itself: none of its faces or edges is
/// divided where it meets itself (`crosses_itself`).
pub fn valid(b: &Body) -> Res<()> {
    sound(b)?;
    // (Two faces round the same edges the same way: the edges are then used
    // four times, and the closed body seems to be twice as large.)
    let mut seen = HashSet::default();
    for f in &b.faces {
        let mut k: Vec<(*const Edg, bool)> = f.cos().map(|c| (Arc::as_ptr(&c.e), c.fwd)).collect();
        k.sort();
        // (Whole spheres and the like have no edges: shells of their own.)
        if !k.is_empty() && !seen.insert(k) {
            return Err("a face of the body is there twice".into());
        }
    }
    let shells = b.shells();
    let through = || -> Res<()> { Err("the body runs through itself".into()) };
    if shells.len() < 2 {
        return if crosses_itself(b, ON) { through() } else { Ok(()) };
    }
    // Each shell turned outward, and +1, or -1 for a hollow.
    let parts: Vec<(Body, Bbox, i32)> = shells
        .iter()
        .map(|s| {
            let x = Body::new(s.iter().map(|i| b.faces[*i].clone()).collect());
            let hollow = x.volume() < 0.0;
            let x = if hollow { x.turned() } else { x };
            let bb = x.bbox();
            (x, bb, if hollow { -1 } else { 1 })
        })
        .collect();
    // (And no shell runs through itself: each by itself, for where two only
    // touch along an edge that is no crossing.)
    let bad = crate::many::spread(&(0..parts.len()).collect::<Vec<_>>(), |&i| shell_fits(&parts, i).and_then(|_| if crosses_itself(&parts[i].0, ON) { through() } else { Ok(()) }));
    bad.into_iter().find_map(|x| x.err()).map_or(Ok(()), Err)
}

/// Is shell `i` where it should be among the others (see `valid`)?
fn shell_fits(parts: &[(Body, Bbox, i32)], i: usize) -> Res<()> {
    let (me, mine, sign) = &parts[i];
    // In how many of the others all of this shell must be: none, or for a
    // hollow the one it is in.
    let want = if *sign > 0 { 0 } else { 1 };
    let boxes: Vec<Bbox> = me.faces.iter().map(|f| f.bbox().grow(ON)).collect();
    let (mut far, mut near) = (0, vec![]);
    for (j, (o, ob, s)) in parts.iter().enumerate() {
        if j == i || !ob.grow(ON).touches(mine) {
            continue;
        }
        let meets = o.faces.iter().any(|g| {
            let gb = g.bbox();
            boxes.iter().any(|x| x.touches(&gb))
        });
        if meets {
            near.push(j);
        } else {
            // No face of either comes near the other: all of this shell is on
            // one side of that one, and further than the tolerance from it.
            let p = me.faces[0].inner();
            if o.at(p) == Side::In {
                far += s;
            }
        }
    }
    let wrong = || -> Res<()> { Err("shells of the body run into each other".into()) };
    if near.is_empty() {
        return if far == want { Ok(()) } else { wrong() };
    }
    let all = Body::new(near.iter().flat_map(|j| parts[*j].0.faces.iter().cloned()).collect());
    let x = broken(me, &all, ON);
    if x.loose > 0 {
        return Err("shells of the body cross where it cannot be told how".into());
    }
    for ((p, _), at) in x.parts[0].iter().zip(&x.at[0]) {
        if matches!(at, At::Same | At::Against) {
            // Faces of two shells lie on each other: what is between them is
            // nothing, or the same place twice.
            return Err("shells of the body lie on each other".into());
        }
        let count = |q: DVec3| -> Option<i32> {
            let mut w = far;
            for j in &near {
                match parts[*j].0.at(q) {
                    Side::On => return None,
                    Side::In => w += parts[*j].2,
                    Side::Out => {}
                }
            }
            Some(w)
        };
        // (Right on another's skin a point does not tell: another, then.)
        let w = std::iter::once(p.inner()).chain(p.inners(6)).find_map(count);
        match w {
            Some(w) if w == want => {}
            Some(_) => return wrong(),
            None => return Err("shells of the body touch where it cannot be told how".into()),
        }
    }
    Ok(())
}
