//! Bodies whose points go somewhere else: flexed, deformed, pushed. What
//! moves as a whole keeps its kind of surface; the rest becomes splines
//! that follow it closely.

use crate::boolean::{broken_in, sound};
use crate::curve::{Curve, Fine};
use crate::make::Res;
use crate::math::*;
use crate::nurbs::{End, Sheet, Spline, slopes};
use crate::skin::flat;
use crate::surf::{Surf, fitted};
use crate::topo::*;
use glam::{DMat3, DVec3};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Change<'a> {
    pub to: &'a dyn Fn(DVec3) -> DVec3,
    /// Is anything in a box moved at all?
    pub moves: &'a dyn Fn(&Bbox) -> bool,
    /// What is moved is looked at no farther apart than this.
    pub step: f64,
    pub tol: f64,
    /// Do straight lines stay straight? Then what is round can stay round.
    pub straight: bool,
}

/// A cylinder or cone where its points go, when straight lines stay straight
/// and its circles stay circles.
fn round(s: &Surf, to: &dyn Fn(DVec3) -> DVec3) -> Option<Surf> {
    let f = match s {
        Surf::Cylinder { f, .. } | Surf::Cone { f, .. } => f,
        _ => return None,
    };
    let o = to(DVec3::ZERO);
    let [x, y, z] = [f.x, f.y, f.z].map(|v| to(v) - o);
    let (wide, long) = (x.length(), z.length());
    if wide < 1e-9 || long < 1e-9 || (wide - y.length()).abs() > 1e-9 * wide || x.dot(y).abs() > 1e-9 * wide * wide || x.dot(z).abs() + y.dot(z).abs() > 1e-9 * wide * long {
        return None;
    }
    let g = Frame { o: to(f.o), x: x / wide, y: y / wide, z: z / long };
    Some(match s {
        Surf::Cone { r, k, .. } => Surf::Cone { f: g, r: r * wide, k: k * wide / long },
        Surf::Cylinder { r, .. } => Surf::Cylinder { f: g, r: r * wide },
        _ => return None,
    })
}

/// The move that takes some points to others, if one does.
fn rigid(a: &[DVec3], b: &[DVec3]) -> Option<Tr> {
    let far = |p: &[DVec3], o: DVec3| (0..p.len()).max_by(|x, y| p[*x].distance_squared(o).total_cmp(&p[*y].distance_squared(o)));
    let i = far(a, a[0])?;
    let j = far(a, a[i])?;
    let d = (a[j] - a[i]).try_normalize()?;
    let out = |k: usize| (a[k] - a[i] - d * (a[k] - a[i]).dot(d)).length();
    let k = (0..a.len()).max_by(|x, y| out(*x).total_cmp(&out(*y)))?;
    if out(k) < 1e-6 * a[i].distance(a[j]) {
        return None;
    }
    let f = |p: &[DVec3]| Frame::with_x(p[i], (p[j] - p[i]).cross(p[k] - p[i]), p[j] - p[i]);
    if (b[j] - b[i]).cross(b[k] - b[i]).length() < 1e-12 {
        return None;
    }
    let (f, g) = (f(a), f(b));
    let m = DMat3::from_cols(g.x, g.y, g.z) * DMat3::from_cols(f.x, f.y, f.z).transpose();
    let t = Tr { m, s: 1.0, t: g.o - m * f.o };
    a.iter().zip(b).all(|(p, q)| t.p(*p).distance(*q) < 1e-8 * (1.0 + a[i].distance(a[j]))).then_some(t)
}

fn cuts(breaks: &[f64], per: usize) -> Vec<f64> {
    let mut v: Vec<f64> = breaks.windows(2).flat_map(|w| (0..per).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / per as f64)).collect();
    v.push(*breaks.last().unwrap());
    v
}

/// A smooth curve through where a function goes, as close as asked.
pub(crate) fn line_fit(f: &dyn Fn(f64) -> DVec3, breaks: &[f64], least: usize, closed: bool, tol: f64) -> Option<Spline> {
    let mut per = least.max(1);
    loop {
        let t = cuts(breaks, per);
        let mut p: Vec<DVec3> = t.iter().map(|t| f(*t)).collect();
        if closed {
            *p.last_mut()? = p[0];
        }
        let s = Spline::hermite(&t, &p, &slopes(&t, &p, if closed { End::Periodic } else { End::NotAKnot })?);
        let off = t.windows(2).map(|w| { let m = 0.5 * (w[0] + w[1]); s.eval(m)[0].distance(f(m)) }).fold(0.0, f64::max);
        if off < tol || t.len() > 600 {
            return Some(s);
        }
        per *= 2;
    }
}

/// The same for a surface; as many rows each way as it takes.
pub fn fit(f: &dyn Fn(f64, f64) -> DVec3, bu: &[f64], bv: &[f64], least: [usize; 2], closed: [bool; 2], tol: f64) -> Option<Sheet> {
    let (mut pu, mut pv) = (least[0].max(1), least[1].max(1));
    const MOST: usize = 260;
    loop {
        let (us, vs) = (cuts(bu, pu), cuts(bv, pv));
        let s = fitted(&us, &vs, closed[0], closed[1], f)?;
        let (mut du, mut dv) = (0.0f64, 0.0f64);
        let (nu, nv) = (us.len() - 1, vs.len() - 1);
        for i in 0..nu {
            for j in 0..nv {
                let (u, v) = (0.5 * (us[i] + us[i + 1]), 0.5 * (vs[j] + vs[j + 1]));
                // Every place one way, some the other way.
                if j % (nv / 24 + 1) == 0 {
                    du = du.max(s.eval(u, vs[j])[0].distance(f(u, vs[j])));
                }
                if i % (nu / 24 + 1) == 0 {
                    dv = dv.max(s.eval(us[i], v)[0].distance(f(us[i], v)));
                }
            }
        }
        let more = [du > tol && nu < MOST, dv > tol && nv < MOST];
        if more == [false, false] {
            return Some(s);
        }
        if more[0] {
            pu *= 2;
        }
        if more[1] {
            pv *= 2;
        }
    }
}

const FINE: Fine = Fine { chord: 0.002, angle: 0.2, relative: true };

/// The surface of a face where its points go.
fn surface(f: &Fac, c: &Change) -> Res<(Surf, bool)> {
    let (lo, hi) = f.trim().span();
    let mut from: Vec<DVec3> = f.cos().flat_map(|c| c.e.c.sample(c.e.a, c.e.b, FINE).into_iter().map(|t| c.e.c.p(t)).collect::<Vec<_>>()).collect();
    from.extend(&f.trim().inside);
    let mid = f.s.eval(0.5 * (lo.x + hi.x), 0.5 * (lo.y + hi.y));
    // As closely as something may happen in the middle of it.
    let [nu, nv] = [mid[1].length() * (hi.x - lo.x), mid[2].length() * (hi.y - lo.y)].map(|l| ((l / c.step * 2.0).ceil() as usize).clamp(6, 60));
    from.extend((0..nu * nv).map(|i| f.s.p(lo.x + (hi.x - lo.x) * ((i / nv) as f64 + 0.5) / nu as f64, lo.y + (hi.y - lo.y) * ((i % nv) as f64 + 0.5) / nv as f64)));
    let to: Vec<DVec3> = from.iter().map(|p| (c.to)(*p)).collect();
    if let Some(t) = rigid(&from, &to) {
        let (s, turned) = f.s.map(&t);
        return Ok((s, f.flip != turned));
    }
    if c.straight && let Some(s) = round(&f.s, c.to) {
        return Ok((s, f.flip));
    }
    let closed = [f.s.period_u().is_some_and(|m| hi.x - lo.x > m - 1e-9), f.s.period_v().is_some_and(|m| hi.y - lo.y > m - 1e-9)];
    let [ku, kv] = f.s.knots();
    let breaks = |a: f64, b: f64, k: &[f64]| {
        let mut v = vec![a];
        v.extend(k.iter().copied().filter(|t| *t > a + (b - a) * 1e-6 && *t < b - (b - a) * 1e-6));
        v.push(b);
        v
    };
    let (bu, bv) = (breaks(lo.x, hi.x, &ku), breaks(lo.y, hi.y, &kv));
    // How long it is each way.
    let mid = (lo + hi) * 0.5;
    let e = f.s.eval(mid.x, mid.y);
    let least = |long: f64, n: usize| ((long / c.step).ceil() as usize).min(128).max(8).div_ceil(n - 1);
    let least = [least(e[1].length() * (hi.x - lo.x), bu.len()), least(e[2].length() * (hi.y - lo.y), bv.len())];
    let s = fit(&|u, v| (c.to)(f.s.p(u, v)), &bu, &bv, least, closed, c.tol).ok_or("a face cannot follow")?;
    if let Surf::Plane { .. } = f.s {
        if let Some((s, turned)) = flat(&s) {
            return Ok((s, f.flip != turned));
        }
    }
    Ok((Surf::Sheet(s), f.flip))
}

fn new_edge(e: &Edg, c: &Change, v0: V, v1: V) -> Res<E> {
    let at = |t: f64| (c.to)(e.c.p(t));
    let t = {
        let mut v = e.c.sample(e.a, e.b, FINE);
        let n = ((e.length() / c.step * 2.0).ceil() as usize).clamp(8, 200);
        if v.len() <= n {
            v = (0..=n).map(|i| e.a + (e.b - e.a) * i as f64 / n as f64).collect();
        }
        v
    };
    let (from, to): (Vec<DVec3>, Vec<DVec3>) = t.iter().map(|t| (e.c.p(*t), at(*t))).unzip();
    if let Some(m) = rigid(&from, &to) {
        let (a, b) = e.c.map_range(&m, e.a, e.b);
        return Ok(edge(e.c.map(&m), a, b, v0, v1));
    }
    let long = v0.p.distance(v1.p);
    if long > 1e-9 {
        let d = (v1.p - v0.p) / long;
        if to.iter().all(|p| (*p - v0.p - d * (*p - v0.p).dot(d)).length() < 1e-9 * (1.0 + long)) && (0..to.len() - 1).all(|i| (to[i + 1] - to[i]).dot(d) > 0.0) {
            return Ok(line_edge(&v0, &v1));
        }
    }
    let mut breaks = vec![e.a];
    if let Curve::Spline(s) = &e.c {
        breaks.extend(s.breaks().into_iter().filter(|t| *t > e.a + (e.b - e.a) * 1e-6 && *t < e.b - (e.b - e.a) * 1e-6));
    }
    breaks.push(e.b);
    let least = ((e.length() / c.step).ceil() as usize).min(256).max(8).div_ceil(breaks.len() - 1);
    let smooth = e.closed() && e.c.tangent(e.a).dot(e.c.tangent(e.b)) > 1.0 - 1e-9;
    let s = line_fit(&at, &breaks, least, smooth, c.tol).ok_or("an edge cannot follow")?;
    let (a, b) = s.range();
    Ok(edge(Curve::Spline(s), a, b, v0, v1))
}

/// The body with its points moved.
pub fn changed(b: &Body, c: &Change) -> Res<(Body, Vec<[u64; 2]>)> {
    let mut vs: HashMap<*const Vert, V> = HashMap::new();
    let mut es: HashMap<*const Edg, E> = HashMap::new();
    let (mut faces, mut from) = (vec![], vec![]);
    for f in &b.faces {
        let mut loops: Vec<Loop> = vec![];
        let mut same = true;
        for l in &f.loops {
            let mut n: Loop = vec![];
            for co in l {
                let e = match es.get(&Arc::as_ptr(&co.e)) {
                    Some(e) => e.clone(),
                    None => {
                        let mut v = |v: &V| {
                            vs.entry(Arc::as_ptr(v))
                                .or_insert_with(|| {
                                    let p = (c.to)(v.p);
                                    if p == v.p { v.clone() } else { vert(p) }
                                })
                                .clone()
                        };
                        let (v0, v1) = (v(&co.e.v[0]), v(&co.e.v[1]));
                        let e = if (c.moves)(&co.e.c.tight_bbox(co.e.a, co.e.b)) { new_edge(&co.e, c, v0, v1)? } else { co.e.clone() };
                        es.insert(Arc::as_ptr(&co.e), e.clone());
                        e
                    }
                };
                same &= Arc::ptr_eq(&e, &co.e);
                n.push(Co { e, fwd: co.fwd });
            }
            loops.push(n);
        }
        let moved = (c.moves)(&f.tight_bbox());
        if same && !moved {
            faces.push(f.clone());
            from.push([f.id, f.id]);
            continue;
        }
        let (s, flip) = if moved { surface(f, c)? } else { (f.s.clone(), f.flip) };
        let n = face(s, flip, loops);
        from.push([n.id, f.id]);
        faces.push(n);
    }
    let out = Body::new(faces);
    if b.closed() {
        sound(&out)?;
        if !(out.volume() > 0.0) {
            return Err("the body would be inside out".into());
        }
    }
    Ok((out, from))
}

/// Larger or smaller along x, y (square to x and z) and z, about `o`.
pub fn scale(b: &Body, o: DVec3, x: DVec3, z: DVec3, by: DVec3) -> Res<(Body, Vec<[u64; 2]>)> {
    let y = z.cross(x);
    let to = |p: DVec3| {
        let d = p - o;
        o + x * (d.dot(x) * by.x) + y * (d.dot(y) * by.y) + z * (d.dot(z) * by.z)
    };
    changed(b, &Change { to: &to, moves: &|_| true, step: f64::INFINITY, tol: 1e-6, straight: true })
}

/// Bend (0), twist (1), taper (2) or stretch (3) between two planes across
/// `z`, at `span`; `hold` stays. `cut`: do faces end at each of them?
#[allow(clippy::too_many_arguments)]
pub fn flex(b: &Body, kind: u32, o: DVec3, x: DVec3, z: DVec3, span: [f64; 2], hold: f64, amount: f64, cut: [bool; 2]) -> Res<(Body, Vec<[u64; 2]>)> {
    let y = z.cross(x);
    let [z1, z2] = span;
    if !(z2 - z1 > 1e-9) {
        return Err("the trim planes are in one place".into());
    }
    let bounds = b.faces.iter().fold(Bbox::EMPTY, |b, f| b.join(f.tight_bbox()));
    let h: Vec<f64> = b.verts().iter().map(|v| v.p).chain(bounds.corners()).map(|p| (p - o).dot(z)).collect();
    let (lo, hi) = (h.iter().copied().fold(f64::INFINITY, f64::min), h.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let mut body = b.clone();
    let mut from: Vec<[u64; 2]> = b.faces.iter().map(|f| [f.id, f.id]).collect();
    let then = |from: &mut Vec<[u64; 2]>, new: Vec<[u64; 2]>| {
        *from = new.iter().flat_map(|n| from.iter().filter(move |f| f[0] == n[1]).map(move |f| [n[0], f[1]])).collect();
    };
    for k in 0..2 {
        if !cut[k] || span[k] <= lo + 1e-6 || span[k] >= hi - 1e-6 {
            continue;
        }
        let size = bounds.size() * 4.0;
        let f = Frame::with_x(bounds.mid() + z * (span[k] - (bounds.mid() - o).dot(z)), z, x);
        let p = [(-size, -size), (size, -size), (size, size), (-size, size)].map(|(x, y)| vert(f.world(DVec3::new(x, y, 0.0))));
        let l = (0..4).map(|i| Co::new(&line_edge(&p[i], &p[(i + 1) % 4]), true)).collect();
        let (b, new) = split(&body, &Body::new(vec![face(Surf::Plane { f }, false, vec![l])]), None)?;
        body = b;
        then(&mut from, new);
    }
    let to = |p: DVec3| {
        let d = p - o;
        let (a, b, h) = (d.dot(x), d.dot(y), d.dot(z));
        let c = h.clamp(z1, z2);
        let q = (c - hold) / (z2 - z1);
        let (u, v, w) = match kind {
            0 => {
                let (t, r) = (amount * q, (z2 - z1) / amount);
                let (s, k) = t.sin_cos();
                (r - (r - a) * k + (h - c) * s, b, hold + (r - a) * s + (h - c) * k)
            }
            1 => {
                let (s, k) = (amount * q).sin_cos();
                (a * k - b * s, a * s + b * k, h)
            }
            2 => (a * (1.0 + amount * q), b * (1.0 + amount * q), h),
            _ => (a, b, h + amount * q),
        };
        o + x * u + y * v + z * w
    };
    let (out, new) = changed(&body, &Change { to: &to, moves: &|_| true, step: f64::INFINITY, tol: 1e-6, straight: false })?;
    then(&mut from, new);
    Ok((out, from))
}

/// Faces (all, or those named by their place) divided where a surface
/// crosses them.
pub fn split(b: &Body, tool: &Body, only: Option<&[usize]>) -> Res<(Body, Vec<[u64; 2]>)> {
    let mut why = String::from("the body cannot be divided there");
    for tol in [ON, 2e-5, 1e-6, 1e-4] {
        let x = broken_in(b, tool, tol, only, &[]);
        let out = Body::new(x.parts[0].iter().map(|p| p.0.clone()).collect());
        let from = x.parts[0].iter().map(|p| [p.0.id, p.1.id]).collect();
        let good = if b.closed() { sound(&out) } else { Ok(()) };
        match good {
            Ok(()) if (out.area() - b.area()).abs() < 1e-5 * b.area() => return Ok((out, from)),
            Ok(()) => {}
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// How much of a push is left at a part of the radius: the higher `k`, the
/// more pointed.
fn left(s: f64, k: f64) -> f64 {
    if s >= 1.0 { 0.0 } else { (1.0 - s * s).powf(k) }
}

/// Pushed at a point (0) or from curves to others (1); see `Solid::deform`.
pub fn deform(b: &Body, kind: u32, n: &[f64]) -> Res<(Body, Vec<[u64; 2]>)> {
    let few = || String::from("too few numbers");
    let at = |i: usize| DVec3::from_slice(&n[i..i + 3]);
    let go = |to: &dyn Fn(DVec3) -> DVec3, reach: Bbox, radius: f64, near: &dyn Fn(&Bbox) -> bool| {
        if !(radius > 1e-9) {
            return Err("enter a radius".into());
        }
        let reach = reach.grow(radius);
        changed(b, &Change { to, moves: &|b| b.touches(&reach) && near(b), step: radius / 6.0, tol: 2e-6, straight: false })
    };
    match kind {
        0 => {
            if n.len() < 8 {
                return Err(few());
            }
            let (c, v, r, k) = (at(0), at(3), n[6], n[7]);
            go(&|p| p + v * left(p.distance(c) / r, k), Bbox::of([c]), r, &|b| b.dist(c) < r)
        }
        1 => {
            if n.len() < 9 {
                return Err(few());
            }
            let (r, k, gap) = (n[0], n[1], n[2]);
            let pairs: Vec<(DVec3, DVec3)> = (0..(n.len() - 3) / 6).map(|i| (at(3 + 6 * i), at(6 + 6 * i))).collect();
            let s2 = (gap * gap * 4.0).max(1e-12);
            let to = |p: DVec3| {
                let least = pairs.iter().map(|a| p.distance_squared(a.0)).fold(f64::INFINITY, f64::min);
                if least >= r * r {
                    return p;
                }
                // Those near count most.
                let (mut sum, mut all) = (DVec3::ZERO, 0.0);
                for (a, b) in &pairs {
                    let w = (-(p.distance_squared(*a) - least) / s2).exp();
                    if w >= 1e-12 {
                        sum += (*b - *a) * w;
                        all += w;
                    }
                }
                p + sum * (left(least.sqrt() / r, k) / all)
            };
            go(&to, Bbox::of(pairs.iter().map(|a| a.0)), r, &|_| true)
        }
        _ => Err("an unknown kind of deform".into()),
    }
}

/// One face pushed out here and there, its rim staying. Seven numbers each:
/// the place in its parameters from 0 to 1, how far, how widely, and a point
/// that gives the place instead unless it is NaN.
pub fn freeform(b: &Body, i: usize, bumps: &[f64]) -> Res<(Body, Vec<[u64; 2]>)> {
    let f = &b.faces[i];
    let (lo, hi) = f.trim().span();
    let mut all: Vec<(DVec3, DVec3, f64)> = vec![];
    for n in bumps.chunks_exact(7) {
        let q = if n[4].is_nan() { f.s.at(lo + (hi - lo) * glam::DVec2::new(n[0], n[1])) } else { f.s.foot(DVec3::new(n[4], n[5], n[6])) };
        if f.trim().has(f, q, TOL) != Side::In {
            return Err("a point lies in a hole of the face, or beside it".into());
        }
        let far = f.cos().map(|c| c.e.near(q).1).fold(1e9, f64::min);
        let r = if n[3] > 1e-9 { n[3].min(far) } else { far };
        if r < 1e-4 {
            return Err("a point lies on the rim of the face".into());
        }
        if r > 1e8 {
            return Err("enter how widely the face is pushed".into());
        }
        all.push((q, f.normal(q) * n[2], r));
    }
    if all.is_empty() {
        return Err("there is nothing to push".into());
    }
    let to = |p: DVec3| p + all.iter().map(|(c, by, r)| *by * left(p.distance(*c) / r, 3.0)).sum::<DVec3>();
    let step = all.iter().map(|a| a.2).fold(f64::INFINITY, f64::min) / 8.0;
    let (s, flip) = surface(f, &Change { to: &to, moves: &|_| true, step, tol: 2e-6, straight: false })?;
    let n = face(s, flip, f.loops.clone());
    let from = b.faces.iter().enumerate().map(|(j, g)| if i == j { [n.id, f.id] } else { [g.id, g.id] }).collect();
    let out = Body::new(b.faces.iter().enumerate().map(|(j, g)| if i == j { n.clone() } else { g.clone() }).collect());
    Ok((out, from))
}
