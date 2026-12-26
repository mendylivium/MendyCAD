//! Splines that are something plainer: many programs write every face as a
//! spline, flat and round ones too. As what they are they are worked on
//! exactly, and far faster.

use crate::curve::Curve;
use crate::math::*;
use crate::nurbs::Sheet;
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DVec3};

/// No point of an edge may be farther than this from what it is taken for.
const SAME: f64 = 5e-7;
/// Nor one of a surface: some programs cannot write a round face but nearly.
/// (The edges are brought to it afterwards: see `tight`.)
const NEAR: f64 = 1e-5;

/// Some of the parameters between knots, and those of the ends.
fn along(knots: &[f64], most: usize) -> Vec<f64> {
    let mut k = knots.to_vec();
    k.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let each = if k.len() < 5 { 5 } else { 3 };
    let v: Vec<f64> = k.windows(2).flat_map(|w| (0..each).map(move |i| w[0] + (w[1] - w[0]) * (i as f64 + 0.13) / each as f64)).chain(k.last().copied()).collect();
    let step = v.len().div_ceil(most);
    let last = v[v.len() - 1];
    v.into_iter().step_by(step).chain([last]).collect()
}

/// The surface it is, if it is flat or round all over; and whether that looks
/// the other way.
pub fn plain(s: &Sheet) -> Option<(Surf, bool)> {
    plain_like(s, &[])
}

/// The same; one of those `known` already, if it is that as well: the two
/// halves of a hole are to lie on one surface, and not nearly on one.
pub fn plain_like(s: &Sheet, known: &[Surf]) -> Option<(Surf, bool)> {
    let far = s.extent();
    // Flat: all that holds it is.
    let [(u0, u1), (v0, v1)] = s.range();
    let mid = s.eval((u0 + u1) * 0.5, (v0 + v1) * 0.5);
    let n = mid[1].cross(mid[2]).try_normalize()?;
    if s.cps.iter().all(|p| (*p - mid[0]).dot(n).abs() < NEAR) {
        return Some((Surf::Plane { f: Frame::with_x(mid[0], n, mid[1]) }, false));
    }
    if s.du < 2 && s.dv < 2 {
        return None;
    }
    let look = |most: usize| -> Vec<(DVec3, DVec3)> {
        let (us, vs) = (along(&s.ku[s.du..=s.nu], most), along(&s.kv[s.dv..=s.nv], most));
        let mut out = vec![];
        for u in &us {
            for v in &vs {
                let e = s.eval(*u, *v);
                // (Not at a point it shrinks to.)
                if let Some(n) = e[1].cross(e[2]).try_normalize()
                    && e[1].length().min(e[2].length()) > 1e-6 * far
                {
                    out.push((e[0], n));
                }
            }
        }
        out
    };
    let few = look(7);
    if few.len() < 9 {
        return None;
    }
    let is = |x: Surf, all: &[(DVec3, DVec3)], wide: f64| -> Option<(Surf, bool)> {
        let turned = x.normal_at(few[0].0).dot(few[0].1) < 0.0;
        let sign = if turned { -1.0 } else { 1.0 };
        // (What is written for a circle without weights strays by a part of
        // its size: some 1e-6 in eighth degree over half a turn. Not of a wide
        // round of which it is only a little: that one is all but flat.)
        let size = |p: DVec3| match &x {
            Surf::Cylinder { f, .. } | Surf::Cone { f, .. } => { let l = f.local(p); l.x.hypot(l.y) }
            Surf::Sphere { r, .. } => *r,
            Surf::Torus { r, t, .. } => r + t,
            _ => 0.0,
        };
        let near = |p: DVec3| NEAR.max(2e-6 * size(p).min(far)).min(1e-3);
        all.iter().all(|(p, n)| x.sd(*p).abs() < near(*p) * wide && x.normal_at(*p).dot(*n) * sign > 0.9999).then_some((x, turned))
    };
    let one = |v: &[(DVec3, DVec3)], wide: f64| ball(v).into_iter().chain(cone(v)).chain(ring(s, v)).find_map(|x| is(x, v, wide));
    // (A few points find where it is only nearly, if it strays itself: then
    // all of them.)
    let found = one(&few, 40.0)?;
    let all = look(40);
    if let Some(x) = known.iter().find_map(|x| is(x.clone(), &few, 1.0).and_then(|_| is(x.clone(), &all, 1.0))) {
        return Some(x);
    }
    let x = is(found.0, &all, 1.0).or_else(|| one(&all, 1.0))?;
    // (In round numbers, if it is that as well: most are drawn so.)
    Some(rounded(&x.0).and_then(|r| is(r, &all, 1.0)).unwrap_or(x))
}

/// Its sizes and its place to a ten-thousandth, along the axis they lie on.
fn rounded(s: &Surf) -> Option<Surf> {
    let r4 = |x: f64| (x * 1e4).round() / 1e4;
    let p4 = |p: DVec3| DVec3::new(r4(p.x), r4(p.y), r4(p.z));
    let about = |f: &Frame| -> Option<Frame> {
        let z = DVec3::AXES.into_iter().find(|a| f.z.dot(*a).abs() > 1.0 - 1e-9)? * 1.0;
        let z = z * f.z.dot(z).signum();
        Some(Frame::with_x(p4(f.o), z, f.x - z * f.x.dot(z)))
    };
    Some(match s {
        Surf::Cylinder { f, r } => Surf::Cylinder { f: about(f)?, r: r4(*r) },
        Surf::Sphere { f, r } => Surf::Sphere { f: Frame { o: p4(f.o), ..*f }, r: r4(*r) },
        Surf::Torus { f, r, t } => Surf::Torus { f: about(f)?, r: r4(*r), t: r4(*t) },
        // (Given from its middle: how wide it is there goes with it.)
        Surf::Cone { f, r, k } => { let g = about(f)?; Surf::Cone { r: r + k * (g.o - f.o).dot(f.z), f: g, k: *k } }
        _ => return None,
    })
}

fn middle(v: impl Iterator<Item = DVec3> + Clone) -> DVec3 {
    let n = v.clone().count().max(1) as f64;
    v.sum::<DVec3>() / n
}

/// The axes along which these lie apart, the least of them first.
fn spread(v: impl Iterator<Item = DVec3> + Clone) -> [(f64, DVec3); 3] {
    let c = middle(v.clone());
    let n = v.clone().count().max(1) as f64;
    let m = v.fold(DMat3::ZERO, |m, p| { let d = p - c; m + DMat3::from_cols(d * d.x, d * d.y, d * d.z) });
    let mut a = crate::tight::axes(m * (1.0 / n));
    a.sort_by(|x, y| x.0.total_cmp(&y.0));
    a
}

fn ball(v: &[(DVec3, DVec3)]) -> Option<Surf> {
    let fit = |v: &[(DVec3, DVec3)]| {
        let (p, n) = (middle(v.iter().map(|x| x.0)), middle(v.iter().map(|x| x.1)));
        let (mut a, mut b) = (0.0, 0.0);
        for x in v {
            a += (x.0 - p).dot(x.1 - n);
            b += (x.1 - n).length_squared();
        }
        let r = a / b.max(1e-300);
        (p - n * r, r)
    };
    let (mut o, mut r) = fit(v);
    // (Which way it looks strays more than where it is: once it is known
    // about where the middle lies, the points alone tell.)
    for _ in 0..3 {
        if !(r.abs() > 1e-3 && r.abs() < 1e5) {
            return None;
        }
        let w: Vec<_> = v.iter().map(|x| (x.0, (x.0 - o).normalize_or(x.1) * r.signum())).collect();
        (o, r) = fit(&w);
    }
    (r.abs() > 1e-3 && r.abs() < 1e5).then(|| Surf::Sphere { f: Frame::with_x(o, DVec3::Z, DVec3::X), r: r.abs() })
}

/// A cylinder or a cone: the normals all lean as much to the axis, and point
/// away from it.
fn cone(v: &[(DVec3, DVec3)]) -> Option<Surf> {
    let a = spread(v.iter().map(|x| x.1));
    // (Its normals must really go round something.)
    if a[1].0 < 1e-6 || a[0].0 > 1e-8 {
        return None;
    }
    let z = a[0].1.normalize();
    let c = middle(v.iter().map(|x| x.0));
    let (x, y) = z.any_orthonormal_pair();
    // p = o + (r + k h) e, square to the axis: o, r and k by least squares.
    // (Which way it looks strays more than where it is: once it is known
    // about where the axis lies, the points alone tell.)
    let (mut o, mut r, mut k) = (c, 0.0, 0.0);
    for round in 0..4 {
        let mut m = vec![vec![0.0; 4]; 4];
        let mut q = vec![DVec3::ZERO; 4];
        for (p, n) in v {
            let d = *p - c;
            let h = d.dot(z);
            let mut e = (*n - z * n.dot(z)).try_normalize()?;
            if round > 0 {
                let w = *p - o;
                let w = (w - z * w.dot(z)).normalize_or(e);
                e = if w.dot(e) < 0.0 { -w } else { w };
            }
            for (w, at) in [(x, 0), (y, 1)] {
                let mut row = [0.0; 4];
                row[at] = 1.0;
                row[2] = e.dot(w);
                row[3] = e.dot(w) * h;
                for i in 0..4 {
                    for j in 0..4 {
                        m[i][j] += row[i] * row[j];
                    }
                    q[i].x += row[i] * d.dot(w);
                }
            }
        }
        if !solve(&mut m, &mut q) {
            return None;
        }
        (o, r, k) = (c + x * q[0].x + y * q[1].x, q[2].x, q[3].x);
    }
    let toward = v[0].0 - o;
    let f = Frame::with_x(o, z, toward - z * toward.dot(z));
    if k.abs() < 1e-7 {
        return (r.abs() > 1e-3 && r.abs() < 1e5).then_some(Surf::Cylinder { f, r: r.abs() });
    }
    // (Both signs turned is the same cone.)
    let (r, k) = if r < 0.0 { (-r, -k) } else { (r, k) };
    (r < 1e5 && k.abs() > 1e-7 && k.abs() < 1e4).then_some(Surf::Cone { f, r, k })
}

/// A ring: as far in from it as its tube is thick lies a circle.
fn ring(s: &Sheet, v: &[(DVec3, DVec3)]) -> Option<Surf> {
    let all = Surf::Sheet(s.clone().into());
    let bends: Vec<[f64; 2]> = v.iter().take(12).map(|x| all.bend(all.uv(x.0))).collect();
    for i in 0..2 {
        let k = bends[0][i];
        if k.abs() < 1e-5 || !bends.iter().all(|b| b.iter().any(|x| (x - k).abs() < 1e-4 * k.abs())) {
            continue;
        }
        for t in [1.0 / k, -1.0 / k] {
            let c: Vec<DVec3> = v.iter().map(|x| x.0 - x.1 * t).collect();
            let a = spread(c.iter().copied());
            if a[1].0 < 1e-8 || a[0].0 > 1e-9 {
                continue;
            }
            let z = a[0].1.normalize();
            // The circle through three of them, far apart.
            let p = c[0];
            let q = *c.iter().max_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))?;
            let w = *c.iter().max_by(|a, b| (a.distance(p).min(a.distance(q))).total_cmp(&b.distance(p).min(b.distance(q))))?;
            let Some((f, r)) = crate::moved::circle(p, w, q) else { continue };
            if c.iter().all(|x| (x.distance(f.o) - r).abs() < NEAR * 4.0) {
                // The tube's own thickness, as well as it can be told.
                let f = Frame::with_x(f.o, z, p - f.o);
                let t = v.iter().map(|x| { let l = f.local(x.0); (l.x.hypot(l.y) - r).hypot(l.z) }).sum::<f64>() / v.len() as f64;
                return (r > t + 1e-6).then_some(Surf::Torus { f, r, t });
            }
        }
    }
    None
}

/// An edge as a straight line or part of a circle, if it is.
pub fn edge(e: &E) -> Option<E> {
    let Curve::Spline(s) = &e.c else { return None };
    let (v0, v1) = (&e.v[0], &e.v[1]);
    if e.closed() {
        let q: Vec<DVec3> = along(&s.breaks(), 40).into_iter().map(|t| e.c.p(t.clamp(e.a, e.b))).collect();
        let n = q.len();
        let (f, r) = crate::moved::circle(q[0], q[n / 3], q[2 * n / 3])?;
        let a = f.angle(v0.p);
        return (q.iter().all(|p| (p.distance(f.o) - r).abs() < SAME && (*p - f.o).dot(f.z).abs() < SAME) && (f.o + f.at(a) * r).distance(v0.p) < 1e-6).then(|| crate::topo::edge(Curve::Circle { f, r }, a, a + TAU, v0.clone(), v0.clone()));
    }
    let d = (v1.p - v0.p).try_normalize()?;
    if s.cps.iter().all(|p| { let x = *p - v0.p; (x - d * x.dot(d)).length() < SAME * 0.5 }) {
        return Some(line_edge(v0, v1));
    }
    let ts: Vec<f64> = (0..=24).map(|i| e.a + (e.b - e.a) * i as f64 / 24.0).collect();
    let q: Vec<DVec3> = ts.iter().map(|t| e.c.p(*t)).collect();
    let (f, r) = crate::moved::circle(q[0], q[12], q[24])?;
    if r > 1e5 {
        return None;
    }
    crate::moved::piece(&Curve::Circle { f, r }, &q, v0, v1)
}
