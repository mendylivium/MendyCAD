//! Shapes of other programs, whose edges and corners lie beside their faces
//! by hundredths of a millimetre: brought to where the faces really meet.
//! What is done to a body afterwards counts on that.

use crate::curve::Curve;
use crate::hash::{HashMap, HashSet};
use crate::isect;
use crate::math::*;
use crate::moved::{circle, piece, traced};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DVec2, DVec3};
use std::sync::Arc;

/// Nearer than this an edge is on its faces.
const GOOD: f64 = 1e-6;
/// Farther off than this it is no edge of theirs, and is left alone.
const FAR: f64 = 0.5;
/// Faces that meet at less than this (its sine) only touch.
const FLAT: f64 = 0.03;

/// The axes of a symmetric matrix, and how long they are.
pub(crate) fn axes(mut m: DMat3) -> [(f64, DVec3); 3] {
    let mut v = DMat3::IDENTITY;
    for _ in 0..12 {
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let (a, b, c) = (m.col(i)[i], m.col(j)[j], m.col(j)[i]);
            if c.abs() < 1e-18 * (a.abs() + b.abs()).max(1e-300) {
                continue;
            }
            let t = 0.5 * (2.0 * c).atan2(b - a);
            let (s, k) = t.sin_cos();
            let mut r = DMat3::IDENTITY;
            r.col_mut(i)[i] = k;
            r.col_mut(j)[j] = k;
            r.col_mut(j)[i] = s;
            r.col_mut(i)[j] = -s;
            m = r.transpose() * m * r;
            v *= r;
        }
    }
    std::array::from_fn(|i| (m.col(i)[i], v.col(i)))
}

/// The place nearest `p` that lies on all of these, or as well between them
/// as can be where they only touch; and how far it is from them. `cut` is a
/// plane it must be in.
fn settled(p: DVec3, near: &mut [isect::Near], cut: Option<(DVec3, DVec3)>, reach: f64, flat: f64) -> Option<(DVec3, f64)> {
    let mut x = p;
    for i in 0..30 {
        let (mut m, mut r) = (DMat3::ZERO, DVec3::ZERO);
        let mut put = |n: DVec3, d: f64| {
            m += DMat3::from_cols(n * n.x, n * n.y, n * n.z);
            r += n * d;
        };
        for s in near.iter_mut() {
            let (d, n) = s.away(x);
            put(n, -d);
        }
        if let Some((o, n)) = cut {
            put(n, (o - x).dot(n));
        }
        // Only along the ways they really tell of.
        let step: DVec3 = axes(m).iter().filter(|(l, _)| *l > flat * flat).map(|(l, a)| *a * (r.dot(*a) / l)).sum();
        x += step.clamp_length_max(reach);
        if !x.is_finite() || x.distance(p) > 4.0 * reach {
            return None;
        }
        if step.length() < 1e-11 || (i > 5 && step.length() < 1e-9) {
            break;
        }
    }
    let off = near.iter_mut().map(|s| s.sd(x).0.abs()).fold(0.0, f64::max);
    Some((x, off))
}

/// How far an edge is from these surfaces, and its ends from its vertices.
pub(crate) fn off(e: &Edg, on: &[&Surf]) -> f64 {
    let mut near: Vec<isect::Near> = on.iter().map(|s| isect::Near::new(s)).collect();
    let mut out = (e.c.p(e.a).distance(e.v[0].p)).max(e.c.p(e.b).distance(e.v[1].p));
    // (Not at even parts of it: splines were often fitted right there.)
    for i in 0..13 {
        let p = e.c.p(e.a + (e.b - e.a) * (i as f64 + 0.37) / 13.0);
        out = near.iter_mut().map(|s| s.sd(p).0.abs()).fold(out, f64::max);
    }
    out
}

/// An edge where its faces meet, from one vertex to the other.
fn again(e: &Edg, s: &Surf, t: &Surf, v: [&V; 2], loose: f64) -> Option<E> {
    let long = e.length();
    let closed = Arc::ptr_eq(v[0], v[1]);
    let reach = (loose * 100.0).max(0.05).min(long * 0.1);
    if long < 4.0 * loose {
        return None;
    }
    // Between flat faces it is straight, however nearly they are one.
    if let (Surf::Plane { .. }, Surf::Plane { .. }, false) = (s, t, closed) {
        return Some(line_edge(v[0], v[1]));
    }
    let on: Vec<&Surf> = if std::ptr::eq(s, t) { vec![s] } else { vec![s, t] };
    // (Looked up from where the last point was, as long as it goes on.)
    let near = std::cell::RefCell::new((f64::INFINITY, vec![]));
    // Where they cross at one end and only touch at the other, as pipes of
    // one size do at a mitre: as far as they cross at all.
    let sine = |k: usize| { let p = e.c.p(e.a + (e.b - e.a) * (k as f64 + 0.5) / 12.0); s.normal_at(p).cross(t.normal_at(p)).length() };
    let (lo, hi) = (0..12).map(sine).fold((f64::INFINITY, 0.0f64), |(a, b), x| (a.min(x), b.max(x)));
    let flat = if lo < FLAT * 1.5 && hi > FLAT * 1.5 { 1e-3 } else { FLAT };
    let find = |x: f64| -> Option<DVec3> {
        let mut near = near.borrow_mut();
        if x < near.0 || x - near.0 > 0.05 * (e.b - e.a) {
            near.1 = on.iter().map(|s| isect::Near::new(s)).collect::<Vec<_>>();
        }
        near.0 = x;
        let d = e.c.tangent(x);
        settled(e.c.p(x), &mut near.1, Some((e.c.p(x), d)), reach, flat).map(|r| r.0)
    };
    let at = |p: DVec3| if closed { e.a } else { e.c.nearest(p, e.a, e.b) };
    let (ta, tb) = if closed { (e.a, e.b) } else { (at(v[0].p), at(v[1].p)) };
    if tb - ta < 0.2 * (e.b - e.a) {
        return None;
    }
    let ts: Vec<f64> = (0..=8).map(|i| ta + (tb - ta) * i as f64 / 8.0).collect();
    let mut q: Vec<DVec3> = ts[1..8].iter().map(|t| find(*t)).collect::<Option<_>>()?;
    q.insert(0, v[0].p);
    q.push(v[1].p);
    let real = q.iter().map(|p| on.iter().map(|s| s.sd(*p).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    let d = (v[1].p - v[0].p).normalize_or_zero();
    if !closed && q.iter().all(|p| (*p - v[0].p - d * (*p - v[0].p).dot(d)).length() < real.max(1e-8)) {
        return Some(line_edge(v[0], v[1]));
    }
    let plain = |s: &Surf| !matches!(s, Surf::Sheet(_));
    if closed {
        if let Some((f, r)) = circle(q[0], q[3], q[6])
            && q.iter().all(|p| (p.distance(f.o) - r).abs() < 1e-7 && (*p - f.o).dot(f.z).abs() < 1e-7)
        {
            let a = f.angle(v[0].p);
            return Some(edge(Curve::Circle { f, r }, a, a + TAU, v[0].clone(), v[0].clone()));
        }
    } else {
        if let Some((f, r)) = circle(q[0], q[4], q[8])
            && let Some(e) = piece(&Curve::Circle { f, r }, &q, v[0], v[1])
        {
            return Some(e);
        }
        // (Conics lie in a plane.)
        let n = (q[4] - q[0]).cross(q[8] - q[0]).normalize_or_zero();
        let level = q.iter().all(|p| (*p - q[0]).dot(n).abs() < 2e-7);
        let cross = s.normal_at(q[4]).cross(t.normal_at(q[4])).length() > FLAT;
        if on.len() == 2 && real < 1e-7 && level && cross && plain(s) && plain(t) {
            let around = Bbox::of(q.iter().copied()).grow(v[0].p.distance(v[1].p) * 0.2 + 1e-3);
            for c in isect::meet(s, t, &around, [(DVec2::splat(-1e3), DVec2::splat(1e3)); 2]).c {
                if !matches!(c.c, Curve::Spline(_))
                    && let Some(e) = piece(&c.c, &q, v[0], v[1])
                {
                    return Some(e);
                }
            }
        }
    }
    let made = traced(ts, q, &find, closed, s, t, v[0], v[1], 1.5e-6).ok()?;
    // No wilder than it was.
    ((made.length() / long - 1.0).abs() < 0.05).then_some(made)
}

/// Edges that are splines, but straight or round, as what they are.
fn plainer(b: &Body) -> Body {
    let es: Vec<E> = b.edges().into_iter().filter(|e| matches!(e.c, Curve::Spline(_))).collect();
    let made = crate::many::spread(&es, crate::plain::edge);
    let now: HashMap<*const Edg, E> = es.iter().zip(made).filter_map(|(e, m)| Some((Arc::as_ptr(e), m?))).collect();
    if now.is_empty() {
        return b.clone();
    }
    let one = |f: &F| {
        if !f.cos().any(|c| now.contains_key(&Arc::as_ptr(&c.e))) {
            return f.clone();
        }
        let l = f.loops.iter().map(|l| l.iter().map(|c| Co { e: now.get(&Arc::as_ptr(&c.e)).unwrap_or(&c.e).clone(), fwd: c.fwd }).collect()).collect();
        face_id(f.id, f.s.clone(), f.flip, l)
    };
    Body::new(b.faces.iter().map(one).collect())
}

/// Spline faces whose surfaces end a little before their edges do, made to
/// reach them: straight on, at the sides where it is so.
fn reaching(b: &Body) -> Body {
    let list: Vec<F> = b.faces.clone();
    let faces = crate::many::spread(&list, |f| {
        let Surf::Sheet(s) = &f.s else { return f.clone() };
        let [(u0, u1), (v0, v1)] = s.range();
        let mut past = [0.0f64; 4];
        for c in f.cos() {
            let mut near = isect::Near::new(&f.s);
            for i in 0..=11 {
                let p = c.e.c.p(c.e.a + (c.e.b - c.e.a) * i as f64 / 11.0);
                let (d, _) = near.sd(p);
                let (u, v) = s.nearest(p);
                let e = s.eval(u, v);
                let d = p.distance(e[0]) - d.abs();
                if d < GOOD || d > FAR {
                    continue;
                }
                // (How far along the surface it is past the side, not how
                // far above it.)
                for (k, at, open) in [(0, u <= u0, !s.closed_u), (1, u >= u1, !s.closed_u), (2, v <= v0, !s.closed_v), (3, v >= v1, !s.closed_v)] {
                    let way = e[1 + k / 2].normalize_or_zero() * if k % 2 == 0 { -1.0 } else { 1.0 };
                    if at && open {
                        past[k] = past[k].max((p - e[0]).dot(way));
                    }
                }
            }
        }
        if past.iter().all(|p| *p < GOOD) {
            return f.clone();
        }
        let mut x = (**s).clone();
        for (k, by) in past.iter().enumerate().filter(|x| *x.1 >= GOOD) {
            x = x.longer_at(k > 1, k % 2 == 1, by * 1.5 + 1e-4);
        }
        face_id(f.id, Surf::Sheet(x.into()), f.flip, f.loops.clone())
    });
    Body::new(faces)
}

/// The same body with its edges and vertices where its faces meet.
pub fn tightened(b: &Body) -> Body {
    let b = &reaching(&plainer(b));
    // Faces that would come out quite another are left as they are, with all
    // that bounds them.
    let mut left = HashSet::default();
    let mut done = Done::default();
    for _ in 0..6 {
        match pulled(b, &left, &mut done) {
            Ok(b) => return b,
            Err(bad) => left.extend(bad),
        }
    }
    b.clone()
}

/// What was made the time before, with other faces left: most of it is the same
/// again, and an edge between two fine splines takes long.
#[derive(Default)]
struct Done {
    /// The vertices that moved.
    verts: HashMap<u64, V>,
    /// Edges, by where they were, each with the ends it was made between.
    edges: HashMap<usize, ([u64; 2], E)>,
    faces: HashMap<usize, F>,
}

/// The same but for some of its faces; or the faces that this spoils.
fn pulled(b: &Body, left: &HashSet<usize>, done: &mut Done) -> Result<Body, Vec<usize>> {
    let uses = b.uses();
    let es = b.edges();
    let faces = |e: &E| -> Vec<usize> { uses.get(&Arc::as_ptr(e)).map_or(vec![], |u| u.iter().map(|x| x.0).collect()) };
    let list: Vec<(E, Vec<usize>)> = es.iter().map(|e| (e.clone(), faces(e))).collect();
    let loose: Vec<f64> = crate::many::spread(&list, |(e, f)| off(e, &f.iter().map(|i| &b.faces[*i].s).collect::<Vec<_>>()));
    if loose.iter().all(|l| *l < GOOD) {
        return Ok(b.clone());
    }
    // The vertices of loose edges.
    let mut at: HashMap<u64, (V, Vec<usize>, f64)> = HashMap::default();
    for ((e, f), l) in list.iter().zip(&loose) {
        for v in &e.v {
            let x = at.entry(v.id).or_insert_with(|| (v.clone(), vec![], 0.0));
            f.iter().for_each(|i| if !x.1.contains(i) { x.1.push(*i) });
            x.2 = x.2.max(*l);
        }
    }
    let mut loosely: Vec<(V, Vec<usize>, f64)> = at.into_values().filter(|x| x.2 >= GOOD && x.2 < FAR && !x.1.iter().any(|i| left.contains(i))).collect();
    loosely.sort_by_key(|x| x.0.id);
    let to: HashMap<u64, V> = crate::many::spread(&loosely, |(v, f, l)| {
        if let Some(x) = done.verts.get(&v.id) {
            return Some((v.id, x.clone()));
        }
        let on: Vec<&Surf> = f.iter().map(|i| &b.faces[*i].s).collect();
        let was = on.iter().map(|s| s.sd(v.p).abs()).fold(0.0, f64::max);
        if was < GOOD * 0.1 {
            return None;
        }
        settled(v.p, &mut on.iter().map(|s| isect::Near::new(s)).collect::<Vec<_>>(), None, (l * 4.0).max(1e-4), FLAT).filter(|x| x.1 < was).map(|x| (v.id, vert(x.0)))
    })
    .into_iter()
    .flatten()
    .collect();
    let made: Vec<(E, Vec<usize>, f64)> = list
        .into_iter()
        .zip(&loose)
        .filter(|((e, f), l)| (**l >= GOOD && **l < FAR && !f.iter().any(|i| left.contains(i))) || e.v.iter().any(|v| to.contains_key(&v.id)))
        .map(|((e, f), l)| (e, f, *l))
        .collect();
    let new = crate::many::spread(&made, |(e, f, l)| {
        let v = [0, 1].map(|i| to.get(&e.v[i].id).unwrap_or(&e.v[i]));
        if let Some((_, x)) = done.edges.get(&(Arc::as_ptr(e) as usize)).filter(|x| (0..2).all(|i| x.0[i] == v[i].id)) {
            return x.clone();
        }
        let shift = [0, 1].map(|i| v[i].p.distance(e.v[i].p)).into_iter().fold(*l, f64::max);
        let drawn = f.first().zip(f.last()).and_then(|(i, j)| again(e, &b.faces[*i].s, &b.faces[*j].s, v, shift));
        drawn.unwrap_or_else(|| edge(e.c.clone(), e.a, e.b, v[0].clone(), v[1].clone()))
    });
    let now: HashMap<*const Edg, E> = made.iter().zip(new).map(|(x, e)| (Arc::as_ptr(&x.0), e)).collect();
    done.edges = made.iter().filter_map(|x| { let k = Arc::as_ptr(&x.0); Some((k as usize, ([0, 1].map(|i| to.get(&x.0.v[i].id).unwrap_or(&x.0.v[i]).id), now.get(&k)?.clone()))) }).collect();
    done.verts = to;
    let faces: Vec<F> = b
        .faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if !f.cos().any(|c| now.contains_key(&Arc::as_ptr(&c.e))) {
                return f.clone();
            }
            let l: Vec<Loop> = f.loops.iter().map(|l| l.iter().map(|c| Co { e: now.get(&Arc::as_ptr(&c.e)).unwrap_or(&c.e).clone(), fwd: c.fwd }).collect()).collect();
            match done.faces.get(&i) {
                Some(g) if g.cos().zip(l.iter().flatten()).all(|(a, b)| Arc::ptr_eq(&a.e, &b.e)) => g.clone(),
                _ => face_id(f.id, f.s.clone(), f.flip, l),
            }
        })
        .collect();
    done.faces = faces.iter().cloned().enumerate().collect();
    let out = Body::new(faces);
    let far = 0.1 * loose.iter().copied().filter(|l| *l < FAR).fold(0.0, f64::max);
    let all: Vec<usize> = (0..b.faces.len()).collect();
    let bad = crate::many::spread(&all, |i| {
            let (f, g) = (&b.faces[*i], &out.faces[*i]);
            !Arc::ptr_eq(f, g) && {
                let (x, y) = (f.props().area(), g.props().area());
                !((x - y).abs() <= 0.02 * x.abs() + far * f.cos().map(|c| c.e.length()).sum::<f64>())
            }
        });
    let bad: Vec<usize> = all.into_iter().zip(bad).filter(|x| x.1).map(|x| x.0).collect();
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}
