//! Vertices, edges, faces and bodies. All of them are shared and never
//! changed once made: an operation makes new ones and keeps the rest.
//!
//! Round faces have no seams: the side of a cylinder has two loops of one
//! edge each, a whole sphere has none.

use crate::curve::*;
use crate::math::*;
use crate::surf::Surf;
use crate::trim::Trim;
use glam::DVec3;
use crate::hash::HashMap;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
pub struct Vert {
    pub id: u64,
    pub p: DVec3,
}

pub type V = Arc<Vert>;

pub fn vert(p: DVec3) -> V {
    Arc::new(Vert { id: new_id(), p })
}

#[derive(Debug)]
pub struct Edg {
    pub id: u64,
    pub c: Curve,
    /// The stretch of the curve, `a < b`.
    pub a: f64,
    pub b: f64,
    pub v: [V; 2],
    looked: OnceLock<Looked>,
    bbox: OnceLock<Bbox>,
    tight: OnceLock<Bbox>,
    /// How many times its straight pieces were found too long for a face
    /// where another edge runs close by: see `Edg::sample`.
    dense: AtomicU8,
}

pub type E = Arc<Edg>;

pub fn edge(c: Curve, a: f64, b: f64, v0: V, v1: V) -> E {
    Arc::new(Edg { id: new_id(), c, a, b, v: [v0, v1], looked: OnceLock::new(), bbox: OnceLock::new(), tight: OnceLock::new(), dense: AtomicU8::new(0) })
}

pub fn line_edge(v0: &V, v1: &V) -> E {
    let l = v0.p.distance(v1.p).max(1e-300);
    edge(Curve::Line { o: v0.p, d: (v1.p - v0.p) / l }, 0.0, l, v0.clone(), v1.clone())
}

impl Edg {
    pub fn mid(&self) -> DVec3 {
        self.c.p(0.5 * (self.a + self.b))
    }
    pub fn closed(&self) -> bool {
        Arc::ptr_eq(&self.v[0], &self.v[1])
    }
    pub fn bbox(&self) -> Bbox {
        *self.bbox.get_or_init(|| self.c.bbox(self.a, self.b))
    }
    /// The box it fills, with nothing to spare.
    pub fn tight_bbox(&self) -> Bbox {
        *self.tight.get_or_init(|| self.c.tight_bbox(self.a, self.b))
    }
    /// Points along it, for the triangles of all the faces that meet there.
    pub fn sample(&self, fine: Fine) -> Vec<f64> {
        let k = 0.4f64.powi(self.dense() as i32);
        self.c.sample(self.a, self.b, Fine { chord: fine.chord * k, angle: fine.angle * k, ..fine })
    }
    pub fn dense(&self) -> u8 {
        self.dense.load(Ordering::Relaxed)
    }
    /// Shorter pieces from now on. False if they are as short as they get.
    pub fn denser(&self) -> bool {
        let d = self.dense();
        d < 3 && self.dense.compare_exchange(d, d + 1, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    }
    /// The parameter of its nearest point.
    pub fn nearest(&self, p: DVec3) -> f64 {
        match self.c {
            Curve::Line { .. } | Curve::Circle { .. } => self.c.nearest(p, self.a, self.b),
            _ => self.c.nearest_by(self.looked.get_or_init(|| self.c.looked(self.a, self.b)), p),
        }
    }
    pub fn near(&self, p: DVec3) -> (f64, f64) {
        let t = self.nearest(p);
        (t, self.c.p(t).distance(p))
    }
    pub fn length(&self) -> f64 {
        self.c.length(self.a, self.b)
    }
}

/// An edge as a loop goes along it.
#[derive(Clone, Debug)]
pub struct Co {
    pub e: E,
    pub fwd: bool,
}

impl Co {
    pub fn new(e: &E, fwd: bool) -> Co {
        Co { e: e.clone(), fwd }
    }
    pub fn from(&self) -> &V {
        &self.e.v[if self.fwd { 0 } else { 1 }]
    }
    pub fn to(&self) -> &V {
        &self.e.v[if self.fwd { 1 } else { 0 }]
    }
    /// The parameter where it begins, and where it ends.
    pub fn t(&self) -> (f64, f64) {
        if self.fwd { (self.e.a, self.e.b) } else { (self.e.b, self.e.a) }
    }
    /// The way it goes at a parameter.
    pub fn dir(&self, t: f64) -> DVec3 {
        let d = self.e.c.tangent(t);
        if self.fwd { d } else { -d }
    }
    pub fn back(&self) -> Co {
        Co { e: self.e.clone(), fwd: !self.fwd }
    }
}

pub type Loop = Vec<Co>;

/// Triangles of one face; points, normals (outward).
#[derive(Debug, Default)]
pub struct Tris {
    pub p: Vec<DVec3>,
    pub n: Vec<DVec3>,
    pub t: Vec<[u32; 3]>,
    /// Edges whose straight pieces go across others though they do not.
    pub crossed: Vec<E>,
}

impl Tris {
    pub fn area(&self) -> f64 {
        self.t.iter().map(|t| { let [a, b, c] = t.map(|i| self.p[i as usize]); (b - a).cross(c - a).length() / 2.0 }).sum()
    }
}

#[derive(Debug)]
pub struct Fac {
    pub id: u64,
    pub s: Surf,
    /// Is the outside against the surface's normal?
    pub flip: bool,
    /// The face lies left of each, seen from outside.
    pub loops: Vec<Loop>,
    pub(crate) trim: OnceLock<Trim>,
    pub(crate) tight: OnceLock<Bbox>,
    pub(crate) props: OnceLock<crate::mass::Props>,
    pub(crate) tris: Mutex<Option<(Fine, u32, Arc<Tris>)>>,
}

pub type F = Arc<Fac>;

pub fn face(s: Surf, flip: bool, loops: Vec<Loop>) -> F {
    face_id(new_id(), s, flip, loops)
}

pub fn face_id(id: u64, s: Surf, flip: bool, loops: Vec<Loop>) -> F {
    Arc::new(Fac { id, s, flip, loops, trim: OnceLock::new(), tight: OnceLock::new(), props: OnceLock::new(), tris: Mutex::new(None) })
}

impl Fac {
    pub fn trim(&self) -> &Trim {
        self.trim.get_or_init(|| Trim::of(self))
    }
    pub fn cos(&self) -> impl Iterator<Item = &Co> {
        self.loops.iter().flatten()
    }
    /// Outward, at a point of it.
    pub fn normal(&self, p: DVec3) -> DVec3 {
        let n = self.s.normal_at(p);
        if self.flip { -n } else { n }
    }
    pub fn bbox(&self) -> Bbox {
        self.trim().bbox
    }
    pub fn turned(&self) -> F {
        face(self.s.clone(), !self.flip, self.loops.iter().map(|l| l.iter().rev().map(Co::back).collect()).collect())
    }
    /// The nearest point of the face.
    pub fn nearest(&self, p: DVec3) -> DVec3 {
        let q = self.s.foot(p);
        if self.trim().has(self, q, TOL) != Side::Out {
            return q;
        }
        let mut best = (f64::INFINITY, q);
        for c in self.cos() {
            let (t, d) = c.e.near(p);
            if d < best.0 {
                best = (d, c.e.c.p(t));
            }
        }
        // A bulge may come nearer than its rim elsewhere than at the foot.
        if let Surf::Sheet(_) | Surf::Torus { .. } | Surf::Cone { .. } | Surf::Cylinder { .. } | Surf::Sphere { .. } = self.s {
            for r in self.trim().inside.iter() {
                let d = r.distance(p);
                if d < best.0 {
                    best = (d, *r);
                }
            }
        }
        best.1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    In,
    On,
    Out,
}

/// Faces that belong together: a solid when they close, else a surface.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub faces: Vec<F>,
}

/// Where an edge is used: the face, the loop, the place in it.
pub type Uses = HashMap<*const Edg, Vec<(usize, usize, usize)>>;

impl Body {
    pub fn new(faces: Vec<F>) -> Body {
        Body { faces }
    }
    /// The edges, each once, in the order they are met.
    pub fn edges(&self) -> Vec<E> {
        let mut seen = crate::hash::HashSet::default();
        self.faces.iter().flat_map(|f| f.cos()).filter(|c| seen.insert(Arc::as_ptr(&c.e))).map(|c| c.e.clone()).collect()
    }
    pub fn verts(&self) -> Vec<V> {
        let mut seen = crate::hash::HashSet::default();
        self.faces.iter().flat_map(|f| f.cos()).flat_map(|c| c.e.v.iter()).filter(|v| seen.insert(Arc::as_ptr(v))).cloned().collect()
    }
    pub fn uses(&self) -> Uses {
        let mut m: Uses = HashMap::default();
        for (i, f) in self.faces.iter().enumerate() {
            for (j, l) in f.loops.iter().enumerate() {
                for (k, c) in l.iter().enumerate() {
                    m.entry(Arc::as_ptr(&c.e)).or_default().push((i, j, k));
                }
            }
        }
        m
    }
    pub fn co(&self, u: (usize, usize, usize)) -> &Co {
        &self.faces[u.0].loops[u.1][u.2]
    }
    /// Is every edge used as often one way as the other?
    pub fn closed(&self) -> bool {
        let mut m: HashMap<*const Edg, i32> = HashMap::default();
        for c in self.faces.iter().flat_map(|f| f.cos()) {
            *m.entry(Arc::as_ptr(&c.e)).or_default() += if c.fwd { 1 } else { -1 };
        }
        !self.faces.is_empty() && m.values().all(|n| *n == 0)
    }
    pub fn bbox(&self) -> Bbox {
        self.faces.iter().fold(Bbox::EMPTY, |b, f| b.join(f.bbox()))
    }
    pub fn turned(&self) -> Body {
        Body { faces: self.faces.iter().map(|f| f.turned()).collect() }
    }
    /// The same body elsewhere. `keep`: its parts keep their ids.
    pub fn map(&self, t: &Tr, keep: bool) -> Body {
        let id = |i: u64| if keep { i } else { new_id() };
        let mut vs: HashMap<*const Vert, V> = HashMap::default();
        let mut es: HashMap<*const Edg, E> = HashMap::default();
        let mirror = t.mirrors();
        let faces = self
            .faces
            .iter()
            .map(|f| {
                let (s, turned) = f.s.map(t);
                let loops = f
                    .loops
                    .iter()
                    .map(|l| {
                        let mut n: Loop = l
                            .iter()
                            .map(|c| {
                                let e = es.entry(Arc::as_ptr(&c.e)).or_insert_with(|| {
                                    let mut v = |v: &V| vs.entry(Arc::as_ptr(v)).or_insert_with(|| Arc::new(Vert { id: id(v.id), p: t.p(v.p) })).clone();
                                    let (a, b) = c.e.c.map_range(t, c.e.a, c.e.b);
                                    Arc::new(Edg { id: id(c.e.id), c: c.e.c.map(t), a, b, v: [v(&c.e.v[0]), v(&c.e.v[1])], looked: OnceLock::new(), bbox: OnceLock::new(), tight: OnceLock::new(), dense: AtomicU8::new(0) })
                                });
                                Co { e: e.clone(), fwd: c.fwd != mirror }
                            })
                            .collect();
                        if mirror {
                            n.reverse();
                        }
                        n
                    })
                    .collect();
                face_id(id(f.id), s, f.flip != turned, loops)
            })
            .collect();
        Body { faces }
    }
    /// Groups of faces that hang together by their edges.
    pub fn shells(&self) -> Vec<Vec<usize>> {
        let mut root: Vec<usize> = (0..self.faces.len()).collect();
        fn find(r: &mut [usize], mut i: usize) -> usize {
            while r[i] != i {
                r[i] = r[r[i]];
                i = r[i];
            }
            i
        }
        for u in self.uses().values() {
            if u.len() > 3 && u.len() % 2 == 0 {
                // Two bodies touch along it: only the faces of each go together.
                for (a, b) in self.around(u) {
                    let (a, b) = (find(&mut root, a), find(&mut root, b));
                    root[a] = b;
                }
                continue;
            }
            for w in u.windows(2) {
                let (a, b) = (find(&mut root, w[0].0), find(&mut root, w[1].0));
                root[a] = b;
            }
        }
        let mut at: HashMap<usize, usize> = HashMap::default();
        let mut out: Vec<Vec<usize>> = vec![];
        for i in 0..self.faces.len() {
            let r = find(&mut root, i);
            let k = *at.entry(r).or_insert_with(|| {
                out.push(vec![]);
                out.len() - 1
            });
            out[k].push(i);
        }
        out
    }
    /// Many faces about an edge: which two bound the same material.
    fn around(&self, u: &[(usize, usize, usize)]) -> Vec<(usize, usize)> {
        let e = &self.co(u[0]).e;
        let t = 0.5 * (e.a + e.b);
        let (p, d) = (e.c.p(t), e.c.tangent(t));
        let x = d.any_orthonormal_vector();
        // The way into each face, and whether material follows it going round.
        let round = |h: f64| -> Vec<(f64, bool, usize)> {
            let mut a: Vec<_> = u
                .iter()
                .map(|k| {
                    let (f, c) = (&self.faces[k.0], self.co(*k));
                    let w = f.normal(p).cross(c.dir(t));
                    let w = if h > 0.0 { f.s.foot(p + w.normalize_or_zero() * h) - p } else { w };
                    (angle_about(d, x, w), c.fwd, k.0)
                })
                .collect();
            a.sort_by(|a, b| a.0.total_cmp(&b.0));
            a
        };
        let mut a = round(0.0);
        let mut same = 1e-7;
        // Those that begin the same way, as a flat face beside a round one it
        // touches, part only further on.
        if (0..a.len()).any(|i| { let g = (a[(i + 1) % a.len()].0 - a[i].0).rem_euclid(TAU); g < 1e-4 || g > TAU - 1e-4 }) {
            let h = (e.length() * 0.1).min(1e-2);
            let b = round(h);
            if b.iter().all(|x| x.0.is_finite()) {
                (a, same) = (b, (1e-9 / h).max(1e-6));
            }
        }
        // Two that lie on each other have nothing between them: the one with
        // its material before it comes first.
        let m = a.len();
        let gap = |i: usize| (a[(i + 1) % m].0 - a[i].0).rem_euclid(TAU);
        let widest = (0..m).max_by(|i, j| gap(*i).total_cmp(&gap(*j))).unwrap_or(0);
        a.rotate_left((widest + 1) % m);
        let first = a[0].0;
        a.iter_mut().for_each(|x| x.0 = (x.0 - first + 1e-5).rem_euclid(TAU));
        for _ in 0..m {
            for i in 1..m {
                if a[i].0 - a[i - 1].0 < same && a[i].1 && !a[i - 1].1 {
                    a.swap(i, i - 1);
                }
            }
        }
        // Going round +d: a face used forward (its inside to the left, its
        // normal ahead of w x ...) has its material behind its normal.
        (0..a.len())
            .filter_map(|i| {
                let j = (i + 1) % a.len();
                // Between i and j there is material if i's normal looks back.
                (!a[i].1 && a[j].1 || a[i].1 == a[j].1).then_some((a[i].2, a[j].2))
            })
            .collect()
    }
}
