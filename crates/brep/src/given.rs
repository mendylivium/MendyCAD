//! Bodies from what other programs know about them: triangles, or faces and
//! edges as plain numbers.

use crate::curve::Curve;
use crate::make::Res;
use crate::math::*;
use crate::nurbs::Spline;
use crate::surf::Surf;
use crate::topo::*;
use glam::DVec3;
use crate::hash::{HashMap, HashSet};

/// Triangles in one plane within this are one face.
const FLAT: f64 = 1e-5;
const TILT: f64 = 1e-4;

/// A body of triangles, its flat parts one face each.
pub fn triangles(points: &[DVec3], tri: &[[u32; 3]]) -> Res<Body> {
    if tri.iter().flatten().any(|i| *i as usize >= points.len()) {
        return Err("a triangle has no points".into());
    }
    let mut p = points.to_vec();
    let normal = |p: &[DVec3], t: &[u32; 3]| {
        let q = t.map(|i| p[i as usize]);
        (q[1] - q[0]).cross(q[2] - q[0])
    };
    let t: Vec<[u32; 3]> = tri.iter().copied().filter(|t| normal(&p, t).length() > 1e-14).collect();
    if t.is_empty() {
        return Err("there are no triangles".into());
    }
    let mut across: HashMap<(u32, u32), Vec<usize>> = HashMap::default();
    for (i, t) in t.iter().enumerate() {
        for k in 0..3 {
            across.entry((t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    // Over an edge, if it has one triangle on each side.
    let over = |i: usize, k: usize| {
        let (a, b) = (t[i][k], t[i][(k + 1) % 3]);
        match (across.get(&(b, a)).map(Vec::as_slice), across[&(a, b)].len()) {
            (Some([j]), 1) => Some(*j),
            _ => None,
        }
    };
    // Flat parts, from the biggest triangles on.
    let mut order: Vec<usize> = (0..t.len()).collect();
    let size: Vec<f64> = t.iter().map(|t| normal(&p, t).length()).collect();
    order.sort_by(|a, b| size[*b].total_cmp(&size[*a]));
    let mut part = vec![usize::MAX; t.len()];
    let mut parts: Vec<Vec<usize>> = vec![];
    for i in order {
        if part[i] != usize::MAX {
            continue;
        }
        let n = normal(&p, &t[i]) / size[i];
        let o = p[t[i][0] as usize];
        let id = parts.len();
        part[i] = id;
        let mut all = vec![i];
        let mut at = 0;
        while at < all.len() {
            for k in 0..3 {
                let Some(j) = over(all[at], k) else { continue };
                if part[j] != usize::MAX {
                    continue;
                }
                let m = normal(&p, &t[j]) / size[j];
                let in_it = t[j].iter().all(|v| (p[*v as usize] - o).dot(n).abs() < FLAT);
                // Slivers have no direction to speak of.
                if in_it && (m.dot(n) > 0.0 && m.cross(n).length() < TILT || size[j] < 1e-3 * size[i] && m.dot(n) > 0.0) {
                    part[j] = id;
                    all.push(j);
                }
            }
            at += 1;
        }
        parts.push(all);
    }
    // The planes of parts of several triangles, and the corners put on them.
    let plane = |p: &[DVec3], all: &[usize]| {
        let n: DVec3 = all.iter().map(|i| normal(p, &t[*i])).sum();
        let (mut c, mut w) = (DVec3::ZERO, 0.0);
        for i in all {
            let a = size[*i];
            c += t[*i].iter().map(|v| p[*v as usize]).sum::<DVec3>() * (a / 3.0);
            w += a;
        }
        (c / w, n.normalize())
    };
    let mut planes: Vec<(DVec3, DVec3)> = parts.iter().map(|a| plane(&p, a)).collect();
    let mut on: Vec<Vec<usize>> = vec![vec![]; p.len()];
    for (i, t) in t.iter().enumerate() {
        if parts[part[i]].len() > 1 {
            for v in t {
                if !on[*v as usize].contains(&part[i]) {
                    on[*v as usize].push(part[i]);
                }
            }
        }
    }
    for (v, on) in on.iter().enumerate() {
        let mut q = p[v];
        for _ in 0..200 {
            let mut far = 0.0f64;
            for k in on {
                let (o, n) = planes[*k];
                let d = (q - o).dot(n);
                far = far.max(d.abs());
                q -= n * d;
            }
            if far < 1e-12 {
                break;
            }
        }
        if q.distance(p[v]) < FLAT * 4.0 {
            p[v] = q;
        }
    }
    for (x, all) in planes.iter_mut().zip(&parts) {
        if all.len() == 1 {
            *x = plane(&p, all);
        }
    }
    // The rims: half edges with another part (or nothing) on the far side.
    let mut rim: Vec<(u32, u32, usize, usize)> = vec![];
    for i in 0..t.len() {
        for k in 0..3 {
            let other = over(i, k).map_or(usize::MAX, |j| part[j]);
            if other != part[i] {
                rim.push((t[i][k], t[i][(k + 1) % 3], part[i], other));
            }
        }
    }
    // Corners where only one straight edge passes are none.
    let mut meet: HashMap<u32, HashSet<u32>> = HashMap::default();
    let mut about: HashMap<u32, HashSet<(usize, usize)>> = HashMap::default();
    for (a, b, x, y) in &rim {
        meet.entry(*a).or_default().insert(*b);
        meet.entry(*b).or_default().insert(*a);
        for v in [a, b] {
            about.entry(*v).or_default().insert(((*x).min(*y), (*x).max(*y)));
        }
    }
    let passes = |v: u32| {
        let m: Vec<u32> = meet[&v].iter().copied().collect();
        let [a, b] = m[..] else { return false };
        if about[&v].len() != 1 {
            return false;
        }
        let (a, b, q) = (p[a as usize], p[b as usize], p[v as usize]);
        let d = b - a;
        let off = (q - a).cross(d).length() / d.length().max(1e-300);
        (q - a).dot(b - q) > 0.0 && off < 1e-6_f64.max(FLAT * 0.2)
    };
    let gone: HashSet<u32> = meet.keys().copied().filter(|v| passes(*v)).collect();
    // Loops of each part.
    let mut by: Vec<Vec<(u32, u32)>> = vec![vec![]; parts.len()];
    for (a, b, x, _) in &rim {
        by[*x].push((*a, *b));
    }
    let mut vs: HashMap<u32, V> = HashMap::default();
    let mut es: HashMap<(u32, u32), E> = HashMap::default();
    let mut faces = vec![];
    for (id, half) in by.iter().enumerate() {
        let (o, n) = planes[id];
        let mut out: HashMap<u32, Vec<u32>> = HashMap::default();
        for (a, b) in half {
            out.entry(*a).or_default().push(*b);
        }
        let mut left: HashSet<(u32, u32)> = half.iter().copied().collect();
        let mut loops: Vec<Loop> = vec![];
        for h in half {
            if !left.remove(h) {
                continue;
            }
            let mut run = vec![h.0];
            let mut at = *h;
            while at.1 != h.0 {
                run.push(at.1);
                // The sharpest turn to the left keeps loops that touch apart.
                let back = p[at.0 as usize] - p[at.1 as usize];
                let next = out[&at.1]
                    .iter()
                    .filter(|c| left.contains(&(at.1, **c)))
                    .min_by(|a, b| {
                        let k = |c: u32| angle_about(-n, back, p[c as usize] - p[at.1 as usize]);
                        let w = |x: f64| if x < 1e-9 { TAU } else { x };
                        w(k(**a)).total_cmp(&w(k(**b)))
                    })
                    .copied()
                    .ok_or("the rim of a flat part does not close")?;
                at = (at.1, next);
                left.remove(&at);
            }
            let kept: Vec<u32> = run.iter().copied().filter(|v| !gone.contains(v)).collect();
            let run = if kept.len() < 2 { run } else { kept };
            let mut l = vec![];
            for i in 0..run.len() {
                let (a, b) = (run[i], run[(i + 1) % run.len()]);
                let mut v = |i: u32| vs.entry(i).or_insert_with(|| vert(p[i as usize])).clone();
                let (x, y) = (v(a.min(b)), v(a.max(b)));
                if x.p.distance(y.p) < 1e-9 {
                    return Err("an edge is too short".into());
                }
                // Both ways of one edge, if one part goes each way.
                let e = es.entry((a.min(b), a.max(b))).or_insert_with(|| line_edge(&x, &y));
                l.push(Co::new(e, a < b));
            }
            loops.push(l);
        }
        faces.push(face(Surf::plane(o, n), false, loops));
    }
    let b = Body::new(faces);
    Ok(if b.closed() && b.volume() < 0.0 { b.turned() } else { b })
}

/// A body from its boundary as numbers; see `from_boundary`.
pub fn boundary(vertices: &[f64], edge_data: &[f64], edge_at: &[u32], face_data: &[f64], face_at: &[u32], tolerance: f64) -> Res<Body> {
    let short = || String::from("the numbers of the boundary end too soon");
    let v3 = |d: &[f64], i: usize| d.get(i..i + 3).map(DVec3::from_slice).ok_or_else(short);
    let one = |d: &[f64], i: usize| d.get(i).copied().ok_or_else(short);
    let tol = tolerance.max(1e-7);
    let vs: Vec<V> = vertices.chunks_exact(3).map(|p| vert(DVec3::from_slice(p))).collect();
    let mut es: Vec<E> = vec![];
    for at in edge_at {
        let d = edge_data.get(*at as usize..).ok_or_else(short)?;
        let (a, b) = (one(d, 1)? as usize, one(d, 2)? as usize);
        let (Some(va), Some(vb)) = (vs.get(a), vs.get(b)) else { return Err("an edge names a vertex that is not there".into()) };
        let e = match one(d, 0)? as i32 {
            0 => {
                if a == b {
                    return Err("a line ends where it begins".into());
                }
                line_edge(va, vb)
            }
            1 => {
                let f = Frame::with_x(v3(d, 3)?, v3(d, 6)?, v3(d, 9)?);
                let s = f.angle(va.p);
                let mut t = if a == b { s + TAU } else { f.angle(vb.p) };
                while t <= s + 1e-12 {
                    t += TAU;
                }
                edge(Curve::Circle { f, r: one(d, 12)? }, s, t, va.clone(), vb.clone())
            }
            2 => {
                let (deg, np, nk) = (one(d, 3)? as usize, one(d, 4)? as usize, one(d, 5)? as usize);
                if deg < 1 || np < 2 || nk != np + deg + 1 {
                    return Err("a spline edge is not whole".into());
                }
                let cps = (0..np).map(|k| v3(d, 6 + 3 * k)).collect::<Res<Vec<_>>>()?;
                let knots = d.get(6 + 3 * np..6 + 3 * np + nk).ok_or_else(short)?.to_vec();
                let s = Spline { deg, knots, cps, w: vec![] };
                let (x, y) = s.range();
                edge(Curve::Spline(s), x, y, va.clone(), vb.clone())
            }
            _ => return Err("an edge of an unknown kind".into()),
        };
        if e.c.p(e.a).distance(va.p) > tol * 2.0 || e.c.p(e.b).distance(vb.p) > tol * 2.0 {
            return Err("an edge does not end at its vertices".into());
        }
        es.push(e);
    }
    let mut faces = vec![];
    for at in face_at {
        let d = face_data.get(*at as usize..).ok_or_else(short)?;
        let f = Frame::with_x(v3(d, 2)?, v3(d, 5)?, v3(d, 8)?);
        let (p, q) = (one(d, 11)?, one(d, 12)?);
        let s = match one(d, 0)? as i32 {
            0 => Surf::Plane { f },
            1 => Surf::Cylinder { f, r: p },
            2 => Surf::Cone { f, r: p, k: q.tan() },
            3 => Surf::Sphere { f, r: p },
            4 => Surf::Torus { f, r: p, t: q },
            _ => return Err("a face of an unknown kind".into()),
        };
        let mut at = 14;
        let mut loops = vec![];
        for _ in 0..one(d, 13)? as usize {
            let n = one(d, at)? as usize;
            at += 1;
            let mut l: Loop = vec![];
            for _ in 0..n {
                let e = es.get(one(d, at)? as usize).ok_or("a face names an edge that is not there")?;
                l.push(Co::new(e, one(d, at + 1)? > 0.5));
                at += 2;
            }
            // A seam gone along and back is no edge here.
            while let Some(i) = (0..l.len()).find(|i| l.len() > 2 && { let j = (i + 1) % l.len(); std::sync::Arc::ptr_eq(&l[*i].e, &l[j].e) && l[*i].fwd != l[j].fwd }) {
                let j = (i + 1) % l.len();
                l.remove(i.max(j));
                l.remove(i.min(j));
            }
            loops.push(l);
        }
        faces.push(face(s, one(d, 1)? <= 0.5, loops));
    }
    Ok(Body::new(faces))
}
