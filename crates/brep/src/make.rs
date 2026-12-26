//! Bodies from scratch: blocks, balls, rings, and profiles moved or turned.

use crate::curve::Curve;
use crate::math::*;
use crate::nurbs::Sheet;
use crate::surf::Surf;
use crate::topo::*;
use glam::DVec3;
use crate::hash::HashMap;
use std::sync::Arc;

pub type Res<T> = Result<T, String>;

fn ring(f: &Frame, r: f64) -> E {
    let v = vert(f.o + f.x * r);
    edge(Curve::Circle { f: *f, r }, 0.0, TAU, v.clone(), v)
}

pub fn sphere(o: DVec3, r: f64) -> Body {
    Body::new(vec![face(Surf::Sphere { f: Frame { o, ..Frame::WORLD }, r }, false, vec![])])
}

pub fn torus(f: Frame, r: f64, t: f64) -> Body {
    Body::new(vec![face(Surf::Torus { f, r, t }, false, vec![])])
}

/// Radius `r1` at the frame, `r2` at `h` along z; one of them may be zero.
pub fn cone(f: Frame, r1: f64, r2: f64, h: f64) -> Body {
    let top = Frame { o: f.o + f.z * h, ..f };
    let s = if (r1 - r2).abs() < 1e-12 { Surf::Cylinder { f, r: r1 } } else { Surf::Cone { f, r: r1, k: (r2 - r1) / h } };
    let mut loops = vec![];
    let mut faces = vec![];
    if r1 > TOL {
        let e = ring(&f, r1);
        loops.push(vec![Co::new(&e, true)]);
        faces.push(face(Surf::plane(f.o, -f.z), false, vec![vec![Co::new(&e, false)]]));
    }
    if r2 > TOL {
        let e = ring(&top, r2);
        loops.push(vec![Co::new(&e, false)]);
        faces.push(face(Surf::plane(top.o, f.z), false, vec![vec![Co::new(&e, true)]]));
    }
    faces.insert(0, face(s, false, loops));
    Body::new(faces)
}

pub fn block(lo: DVec3, hi: DVec3) -> Body {
    let b = Bbox { lo, hi };
    let v = b.corners().map(vert);
    let mut es: HashMap<(usize, usize), E> = HashMap::default();
    let quads = [([0, 2, 3, 1], -DVec3::Z), ([4, 5, 7, 6], DVec3::Z), ([0, 1, 5, 4], -DVec3::Y), ([2, 6, 7, 3], DVec3::Y), ([0, 4, 6, 2], -DVec3::X), ([1, 3, 7, 5], DVec3::X)];
    let faces = quads
        .iter()
        .map(|(q, n)| {
            let l = (0..4)
                .map(|i| {
                    let (a, b) = (q[i], q[(i + 1) % 4]);
                    let e = es.entry((a.min(b), a.max(b))).or_insert_with(|| line_edge(&v[a.min(b)], &v[a.max(b)]));
                    Co::new(e, a < b)
                })
                .collect();
            face(Surf::plane(v[q[0]].p, *n), false, vec![l])
        })
        .collect();
    Body::new(faces)
}

/// A curve to make loops from: no vertices of its own yet.
#[derive(Clone, Debug)]
pub struct Piece {
    pub c: Curve,
    pub a: f64,
    pub b: f64,
}

impl Piece {
    pub fn ends(&self) -> [DVec3; 2] {
        [self.c.p(self.a), self.c.p(self.b)]
    }
    pub fn of(e: &Edg) -> Piece {
        Piece { c: e.c.clone(), a: e.a, b: e.b }
    }
    pub fn length(&self) -> f64 {
        self.c.length(self.a, self.b)
    }
    /// The same stretch gone along the other way.
    pub fn turned(&self) -> Piece {
        let back = |f: &Frame| Frame { o: f.o, x: f.x, y: -f.y, z: -f.z };
        let (a, b) = (-self.b, -self.a);
        match &self.c {
            Curve::Line { o, d } => Piece { c: Curve::Line { o: *o, d: -*d }, a, b },
            Curve::Circle { f, r } => Piece { c: Curve::Circle { f: back(f), r: *r }, a, b },
            Curve::Ellipse { f, a: p, b: q } => Piece { c: Curve::Ellipse { f: back(f), a: *p, b: *q }, a, b },
            c => {
                let s = c.spline(self.a, self.b).reversed();
                let (a, b) = s.range();
                Piece { c: Curve::Spline(s), a, b }
            }
        }
    }
    pub fn map(&self, t: &Tr) -> Piece {
        let (a, b) = self.c.map_range(t, self.a, self.b);
        Piece { c: self.c.map(t), a, b }
    }
}

/// Pieces that follow one another, joined at shared vertices; the edges and
/// which way each is gone along. A chain that comes back to where it began
/// ends (and closes); the next piece begins another.
pub fn chains(pieces: &[Piece], tol: f64) -> Vec<(Loop, bool)> {
    let mut left: Vec<&Piece> = pieces.iter().collect();
    let mut out = vec![];
    while !left.is_empty() {
        let first = left.remove(0);
        let [p, q] = first.ends();
        let mut run: Vec<(&Piece, bool)> = vec![(first, true)];
        let (mut start, mut end) = (p, q);
        while start.distance(end) > tol {
            // The next one in the list if it fits, else any.
            let Some(k) = left.iter().position(|x| x.ends().iter().any(|e| e.distance(end) <= tol)) else { break };
            let x = left.remove(k);
            let e = x.ends();
            let fwd = e[0].distance(end) <= tol;
            end = e[fwd as usize];
            run.push((x, fwd));
        }
        // An open chain may go on before its beginning.
        while start.distance(end) > tol {
            let Some(k) = left.iter().position(|x| x.ends().iter().any(|e| e.distance(start) <= tol)) else { break };
            let x = left.remove(k);
            let e = x.ends();
            let fwd = e[1].distance(start) <= tol;
            start = e[!fwd as usize];
            run.insert(0, (x, fwd));
        }
        let closed = start.distance(end) <= tol;
        let n = run.len();
        let mut vs: Vec<V> = run.iter().map(|(x, f)| vert(x.ends()[!*f as usize])).collect();
        if !closed {
            let (x, f) = run[n - 1];
            vs.push(vert(x.ends()[f as usize]));
        }
        let l = run
            .iter()
            .enumerate()
            .map(|(i, (x, f))| {
                let (a, b) = (vs[i].clone(), vs[(i + 1) % vs.len()].clone());
                Co { e: if *f { edge(x.c.clone(), x.a, x.b, a, b) } else { edge(x.c.clone(), x.a, x.b, b, a) }, fwd: *f }
            })
            .collect();
        out.push((l, closed));
    }
    out
}

/// The same where they bound a face: every loop goes through a point once at
/// the most, and those that touch in one share it (a hole whose edge touches
/// the outline is a loop of its own, whichever way its curve runs). None if
/// one is open.
pub fn rings(pieces: &[Piece], tol: f64) -> Option<Vec<Loop>> {
    let mut vs: Vec<V> = vec![];
    let mut at = |p: DVec3| vs.iter().position(|v| v.p.distance(p) <= tol).unwrap_or_else(|| { vs.push(vert(p)); vs.len() - 1 });
    let mut left: Vec<(&Piece, [usize; 2])> = pieces.iter().map(|x| (x, x.ends().map(&mut at))).collect();
    let mut out = vec![];
    while !left.is_empty() {
        let first = left.remove(0);
        let mut nodes = vec![first.1[0], first.1[1]];
        let mut run = vec![(first, true)];
        while let Some(end) = nodes.last().copied() {
            if let Some(j) = nodes[..nodes.len() - 1].iter().position(|n| *n == end) {
                nodes.truncate(j + 1);
                let l = run.split_off(j).into_iter().map(|((x, [p, q]), fwd)| Co { e: edge(x.c.clone(), x.a, x.b, vs[p].clone(), vs[q].clone()), fwd });
                out.push(l.collect());
                if run.is_empty() {
                    break;
                }
                continue;
            }
            // The next one in the list if it fits, else any.
            let next = left.remove(left.iter().position(|x| x.1.contains(&end))?);
            let fwd = next.1[0] == end;
            nodes.push(next.1[fwd as usize]);
            run.push((next, fwd));
        }
    }
    Some(out)
}

/// The plane some curves lie in, its normal either way.
pub fn plane_of(cos: &[&Co]) -> Option<Frame> {
    let mut p = vec![];
    for c in cos {
        for t in c.e.c.pieces(c.e.a, c.e.b) {
            p.push(c.e.c.p(t));
        }
    }
    let o = *p.first()?;
    let a = p.iter().max_by(|a, b| a.distance_squared(o).total_cmp(&b.distance_squared(o)))?;
    let d = (*a - o).try_normalize()?;
    let out = |q: &DVec3| (*q - o - d * (*q - o).dot(d)).length();
    let b = p.iter().max_by(|x, y| out(x).total_cmp(&out(y)))?;
    if out(b) < 1e-7 {
        return None;
    }
    let mut n = d.cross(*b - o).normalize();
    // A circle or a straight frame knows better.
    for c in cos {
        if let Curve::Circle { f, .. } | Curve::Ellipse { f, .. } = &c.e.c {
            n = if f.z.dot(n) < 0.0 { -f.z } else { f.z };
            break;
        }
    }
    let size = p.iter().map(|q| q.distance(o)).fold(1.0, f64::max);
    p.iter().all(|q| (*q - o).dot(n).abs() < 1e-5 * size.min(10.0)).then(|| Frame::with_x(o, n, d))
}

/// How much a closed loop in a plane encloses, seen against `n`.
pub fn loop_area(l: &Loop, n: DVec3) -> f64 {
    let f = Frame::new(l[0].from().p, n);
    let mut s = 0.0;
    for c in l {
        let (a, b) = c.t();
        let t = c.e.c.pieces(c.e.a, c.e.b);
        let k = if a < b { 1.0 } else { -1.0 };
        for w in t.windows(2) {
            for (x, g) in GAUSS8 {
                let e = c.e.c.eval(w[0] + (w[1] - w[0]) * x);
                let (p, d) = (f.local(e[0]), e[1]);
                s += k * g * (w[1] - w[0]) * (p.x * d.dot(f.y) - p.y * d.dot(f.x));
            }
        }
    }
    s * 0.5
}

/// Where edges of the loops cross or touch other than at the corners they
/// share, if they do anywhere: a profile so drawn is no face.
fn crossing_itself(loops: &[&Loop]) -> Option<DVec3> {
    let es: Vec<&E> = loops.iter().flat_map(|l| l.iter().map(|c| &c.e)).collect();
    let boxes: Vec<Bbox> = es.iter().map(|e| e.bbox().grow(ON)).collect();
    for i in 0..es.len() {
        for j in i + 1..es.len() {
            if !boxes[i].touches(&boxes[j]) {
                continue;
            }
            for (s, _) in crate::boolean::crossings(es[i], es[j], ON) {
                let p = es[i].c.p(s);
                // (At a corner of both: where they join.)
                let corner = |e: &E| e.v.iter().any(|v| v.p.distance(p) < 1e-5);
                if !(corner(es[i]) && corner(es[j])) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn back(l: &Loop) -> Loop {
    l.iter().rev().map(Co::back).collect()
}

/// Closed loops in one plane as faces, holes in the loop they lie in, their
/// normals along `n`.
pub fn flat_faces(loops: Vec<Loop>, f: &Frame) -> Res<Vec<F>> {
    let mut l: Vec<(f64, Loop)> = loops
        .into_iter()
        .map(|l| {
            let a = loop_area(&l, f.z);
            (a.abs(), if a < 0.0 { back(&l) } else { l })
        })
        .collect();
    if l.iter().any(|x| x.0 < 1e-12) {
        return Err("a loop encloses nothing".into());
    }
    if let Some(p) = crossing_itself(&l.iter().map(|x| &x.1).collect::<Vec<_>>()) {
        return Err(format!("the profile crosses itself at {:.4} {:.4} {:.4}", p.x, p.y, p.z));
    }
    l.sort_by(|a, b| b.0.total_cmp(&a.0));
    let s = Surf::Plane { f: *f };
    let alone: Vec<F> = l.iter().map(|x| face(s.clone(), false, vec![x.1.clone()])).collect();
    let mut depth = vec![0usize; l.len()];
    let mut own: Vec<Option<usize>> = vec![None; l.len()];
    for i in 0..l.len() {
        let e = &l[i].1[0].e;
        let p = e.c.p(e.a + (e.b - e.a) * 0.4142);
        for j in 0..i {
            match alone[j].trim().has(&alone[j], p, TOL) {
                Side::In => {
                    depth[i] += 1;
                    own[i] = Some(j);
                }
                Side::On => return Err("loops touch each other".into()),
                Side::Out => {}
            }
        }
    }
    let mut out = vec![];
    for i in 0..l.len() {
        if depth[i] % 2 == 0 {
            let mut v = vec![l[i].1.clone()];
            v.extend((0..l.len()).filter(|j| own[*j] == Some(i) && depth[*j] % 2 == 1).map(|j| back(&l[j].1)));
            out.push(face(s.clone(), false, v));
        }
    }
    Ok(out)
}

/// The surface a curve makes moving along `d` (a unit vector), and whether
/// its normal is against `tangent x d`.
pub fn moved_surface(c: &Curve, a: f64, b: f64, d: DVec3, l: f64) -> (Surf, bool) {
    match c {
        Curve::Line { o, d: e } => (Surf::Plane { f: Frame::with_x(*o, e.cross(d), *e) }, false),
        Curve::Circle { f, r } if f.z.cross(d).length() < ANG => {
            // The axis points back to where it came from, as in files made with
            // OpenCASCADE: the mates on it tell by that what is aligned.
            let z = if f.z.dot(d) > 0.0 { -f.z } else { f.z };
            // Going round with z = d, outward is tangent x d.
            (Surf::Cylinder { f: Frame::with_x(f.o, z, f.x), r: *r }, f.z.dot(d) < 0.0)
        }
        _ => (Surf::Sheet(Sheet::extruded(&c.spline(a, b), d * l).into()), false),
    }
}

/// Faces moved along `by`: solids between them and where they arrive.
pub fn prism(base: &F, by: DVec3) -> Body {
    let n = if base.flip { -base.s.normal_at(base.s.p(0.0, 0.0)) } else { base.s.normal_at(base.s.p(0.0, 0.0)) };
    let l = by.length();
    let d = by / l;
    // The bottom looks away from where it goes.
    let bottom = if n.dot(by) > 0.0 { base.turned() } else { base.clone() };
    let t = Tr::translation(by);
    let mut vs: HashMap<*const Vert, (V, E)> = HashMap::default();
    let mut es: HashMap<*const Edg, E> = HashMap::default();
    let mut sides = vec![];
    let mut tops = vec![];
    for lp in &bottom.loops {
        let mut top = vec![];
        for c in lp {
            let mut up = |v: &V| {
                vs.entry(Arc::as_ptr(v))
                    .or_insert_with(|| {
                        let w = vert(v.p + by);
                        let e = line_edge(v, &w);
                        (w, e)
                    })
                    .clone()
            };
            let (v0, e0) = up(&c.e.v[0]);
            let (v1, e1) = up(&c.e.v[1]);
            let e2 = es.entry(Arc::as_ptr(&c.e)).or_insert_with(|| edge(c.e.c.map(&t), c.e.a, c.e.b, v0.clone(), v1.clone())).clone();
            top.insert(0, Co::new(&e2, !c.fwd));
            // Seen from outside, the bottom edge runs against the bottom's way.
            let (s, against) = moved_surface(&c.e.c, c.e.a, c.e.b, d, l);
            let closed = c.e.closed() && s.period_u().is_some();
            let mut loops = if closed {
                vec![vec![Co::new(&c.e, true)], vec![Co::new(&e2, false)]]
            } else {
                vec![vec![Co::new(&c.e, true), Co::new(&e1, true), Co::new(&e2, false), Co::new(&e0, false)]]
            };
            // That is right for a normal along tangent x d.
            let out = !c.fwd;
            if !out {
                loops = loops.iter().map(back).collect();
            }
            sides.push(face(s, against == out, loops));
        }
        tops.push(top);
    }
    let (s, turned) = bottom.s.map(&t);
    let top = face(s, bottom.flip == turned, tops);
    let mut faces = vec![bottom, top];
    faces.extend(sides);
    Body::new(faces)
}

/// The surface a curve makes turning about an axis by `angle` (more than
/// zero), and whether its normal is against `tangent x way it turns`.
/// `None` for a curve on the axis.
pub fn turned_surface(c: &Curve, a: f64, b: f64, o: DVec3, z: DVec3, angle: f64) -> Option<(Surf, bool)> {
    let (p, q) = (c.p(a), c.p(b));
    let m = c.p(a + (b - a) * 0.437);
    let off = |p: DVec3| p - o - z * (p - o).dot(z);
    let far = [p, m, q].iter().map(|p| off(*p).length()).fold(0.0, f64::max);
    if far < TOL && matches!(c, Curve::Line { .. }) {
        return None;
    }
    let side = |s: Surf| {
        let way = c.tangent(a + (b - a) * 0.437).cross(z.cross(off(m)));
        let n = s.normal_at(m);
        let w = n.dot(way) < 0.0;
        (s, w)
    };
    let x = off(if off(p).length() > off(q).length() { p } else { q }).normalize_or(z.any_orthonormal_vector());
    let plane = |d: DVec3| (p - o).cross(z).dot(d).abs() < 1e-9 * (1.0 + (p - o).length());
    match c {
        Curve::Line { d, .. } if plane(*d) => {
            let h = d.dot(z);
            if h.abs() < ANG {
                return Some(side(Surf::Plane { f: Frame::with_x(o + z * (p - o).dot(z), z, x) }));
            }
            let (rp, rq) = (off(p).dot(x), off(q).dot(x));
            // The axis of the face runs as the line does (see `moved_surface`).
            let z = z * h.signum();
            if (rp - rq).abs() < 1e-9 * (1.0 + rp) {
                return Some(side(Surf::Cylinder { f: Frame::with_x(o, z, x), r: rp }));
            }
            let (hp, hq) = ((p - o).dot(z), (q - o).dot(z));
            let k = (rq - rp) / (hq - hp);
            Some(side(Surf::Cone { f: Frame::with_x(o + z * hp, z, x), r: rp, k }))
        }
        Curve::Circle { f, r } if f.z.dot(z).abs() < ANG && (f.o - o).dot(f.z).abs() < 1e-9 * (1.0 + r) => {
            let e = off(f.o);
            if e.length() < 1e-9 {
                return Some(side(Surf::Sphere { f: Frame::with_x(f.o, z, x), r: *r }));
            }
            // (Where the middle is past the axis, the radius is below zero.)
            let w = if off(m).dot(e) >= 0.0 || e.length() > *r { e.length() } else { -e.length() };
            Some(side(Surf::Torus { f: Frame::with_x(o + z * (f.o - o).dot(z), z, x), r: w, t: *r }))
        }
        _ => Some(side(Surf::Sheet(Sheet::revolved(&c.spline(a, b), o, z, angle).into()))),
    }
}

/// A flat face turned about an axis in its plane.
pub fn turn(base: &F, o: DVec3, z: DVec3, angle: f64) -> Res<Body> {
    let z = if angle < 0.0 { -z.normalize() } else { z.normalize() };
    let angle = angle.abs();
    let whole = angle > TAU - 1e-9;
    let angle = if whole { TAU } else { angle };
    let off = |p: DVec3| p - o - z * (p - o).dot(z);
    let n = if base.flip { -base.s.normal_at(o) } else { base.s.normal_at(o) };
    // The side the profile is on, and which way its plane sets off.
    let mut sum = DVec3::ZERO;
    for c in base.cos() {
        for t in c.e.c.pieces(c.e.a, c.e.b) {
            sum += off(c.e.c.p(t));
        }
    }
    let x = sum.try_normalize().ok_or("the profile lies on the axis")?;
    if base.cos().any(|c| c.e.c.pieces(c.e.a, c.e.b).iter().any(|t| off(c.e.c.p(*t)).dot(x) < -1e-5)) {
        return Err("the profile crosses the axis".into());
    }
    if (n.dot(z.cross(x)).abs() - 1.0).abs() > 1e-4 {
        return Err("the axis is not in the profile's plane".into());
    }
    let bottom = if n.dot(z.cross(x)) > 0.0 { base.turned() } else { base.clone() };
    let t = Tr::rotation(o, z, angle);
    let on = |v: &V| off(v.p).length() < TOL;
    let mut vs: HashMap<*const Vert, (V, Option<E>)> = HashMap::default();
    let mut es: HashMap<*const Edg, E> = HashMap::default();
    let mut sides = vec![];
    let mut tops = vec![];
    for lp in &bottom.loops {
        let mut top = vec![];
        for c in lp {
            let mut up = |v: &V| {
                vs.entry(Arc::as_ptr(v))
                    .or_insert_with(|| {
                        if on(v) {
                            return (v.clone(), None);
                        }
                        let w = if whole { v.clone() } else { vert(t.p(v.p)) };
                        let h = (v.p - o).dot(z);
                        let e = off(v.p);
                        let f = Frame::with_x(o + z * h, z, e);
                        (w.clone(), Some(edge(Curve::Circle { f, r: e.length() }, 0.0, angle, v.clone(), w)))
                    })
                    .clone()
            };
            let (v0, e0) = up(&c.e.v[0]);
            let (v1, e1) = up(&c.e.v[1]);
            let axis = matches!(c.e.c, Curve::Line { .. }) && e0.is_none() && e1.is_none();
            let e2 = if whole || axis { c.e.clone() } else { es.entry(Arc::as_ptr(&c.e)).or_insert_with(|| edge(c.e.c.map(&t), c.e.a, c.e.b, v0.clone(), v1.clone())).clone() };
            top.insert(0, Co::new(&e2, !c.fwd));
            if axis {
                continue;
            }
            let Some((s, against)) = turned_surface(&c.e.c, c.e.a, c.e.b, o, z, angle) else { continue };
            let along = |e: &Option<E>, f: bool| e.iter().map(|e| Co::new(e, f)).collect::<Vec<_>>();
            let mut loops: Vec<Loop> = if whole {
                // Two rings; none where the curve ends on the axis or closes.
                if c.e.closed() { vec![] } else { vec![along(&e1, true), along(&e0, false)] }
            } else if c.e.closed() && s.period_v().is_some() {
                vec![vec![Co::new(&c.e, true)], vec![Co::new(&e2, false)]]
            } else {
                let mut l = vec![Co::new(&c.e, true)];
                l.extend(along(&e1, true));
                l.push(Co::new(&e2, false));
                l.extend(along(&e0, false));
                vec![l]
            };
            loops.retain(|l| !l.is_empty());
            let out = !c.fwd;
            if !out {
                loops = loops.iter().map(back).collect();
            }
            sides.push(face(s, against == out, loops));
        }
        tops.push(top);
    }
    let mut faces = vec![];
    if !whole {
        let (s, turned) = bottom.s.map(&t);
        let top = face(s, bottom.flip == turned, tops);
        faces.extend([bottom, top]);
    }
    faces.extend(sides);
    Ok(Body::new(faces))
}
