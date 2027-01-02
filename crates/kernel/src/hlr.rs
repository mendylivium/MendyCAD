//! Hidden line removal: the model as lines on a drawing.
//!
//! Edges come from the model itself. Where a curved face turns away from the
//! viewer its silhouette is traced over the shown triangles, corrected by
//! their normals. What lies in front is told by the triangles as well.

use mendy_document::{DVec2, DVec3, Frame, EdgeRef};
use std::collections::HashMap;

use crate::{BuildOutput, Kernel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Edge,
    /// Between faces that run into each other smoothly.
    Tangent,
    Silhouette,
}

#[derive(Clone, Copy, Debug)]
pub struct Circle {
    pub center: DVec3,
    pub normal: DVec3,
    pub radius: f64,
    /// Closed, rather than an arc.
    pub full: bool,
}

#[derive(Clone, Debug)]
pub struct Curve {
    pub pts: Vec<DVec3>,
    pub class: Class,
    pub straight: bool,
    pub circle: Option<Circle>,
    /// Radius and axis of the round face a straight silhouette belongs to.
    pub round: Option<f64>,
    solid: usize,
    faces: Vec<usize>,
}

impl Curve {
    pub fn edge_ref(&self) -> EdgeRef {
        EdgeRef { mid: crate::polyline_mid(&self.pts), a: self.pts[0], b: self.pts[self.pts.len() - 1] }
    }
}

/// A stretch of a curve, as it shows.
#[derive(Clone, Debug)]
pub struct Piece {
    pub curve: usize,
    pub pts: Vec<DVec2>,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Projection {
    pub curves: Vec<Curve>,
    pub pieces: Vec<Piece>,
    /// The cut faces, for hatching, with the body they belong to.
    pub caps: Vec<(usize, [DVec2; 3])>,
    /// Front faces from back to front, with their brightness.
    pub tris: Vec<([DVec2; 3], f32)>,
    pub lo: DVec2,
    pub hi: DVec2,
    /// Size of the model.
    pub extent: f64,
}

struct Tri {
    p: [DVec2; 3],
    /// Depth (towards the viewer) at the first corner, and its slope.
    z: f64,
    slope: DVec2,
    face: usize,
    solid: usize,
}

/// What a model was cut with: planes given by a point and a normal.
#[derive(Clone, Debug, Default)]
pub struct Cut {
    /// Their cut faces are hatched.
    pub planes: Vec<(DVec3, DVec3)>,
    /// Steps between those; they leave no line.
    pub steps: Vec<(DVec3, DVec3)>,
}

/// The bodies moved apart, away from the middle of the model.
pub fn explode(out: &BuildOutput, amount: f64) -> BuildOutput {
    let Some((lo, hi)) = out.bbox else { return out.clone() };
    let middle = (lo + hi) * 0.5;
    let shift: Vec<DVec3> = out.bodies.iter().map(|b| (b.center - middle) * amount).collect();
    let of = |solid: usize| shift.get(solid).copied().unwrap_or_default();
    let mut new = out.clone();
    let mut done = vec![false; new.mesh.positions.len()];
    for (ti, t) in out.mesh.indices.chunks_exact(3).enumerate() {
        let Some(f) = out.mesh.tri_face.get(ti).and_then(|f| out.faces.get(*f)) else { continue };
        let m = of(f.solid);
        for i in t {
            if !std::mem::replace(&mut done[*i as usize], true) {
                let p = &mut new.mesh.positions[*i as usize];
                *p = [p[0] + m.x as f32, p[1] + m.y as f32, p[2] + m.z as f32];
            }
        }
    }
    for e in &mut new.edges {
        let m = of(e.solid);
        e.points.iter_mut().chain(&mut e.fine).for_each(|p| *p += m);
    }
    for f in &mut new.faces {
        let m = of(f.solid);
        f.center += m;
        if let Some(a) = &mut f.axis {
            a.0 += m;
        }
    }
    new
}

pub fn project(out: &BuildOutput, right: DVec3, up: DVec3, cut: &Cut, hidden: &[bool]) -> Projection {
    let n = right.cross(up);
    let flat = |p: DVec3| DVec2::new(p.dot(right), p.dot(up));
    let at = |i: u32| DVec3::from(out.mesh.positions[i as usize].map(f64::from));
    let norm = |i: u32| DVec3::from(out.mesh.normals[i as usize].map(f64::from)).normalize_or_zero();
    let gone = |solid: usize| hidden.get(solid).copied().unwrap_or(false);
    let (mut lo3, mut hi3) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let mut corners: HashMap<usize, Vec<u32>> = HashMap::new();
    let mut silhouettes: HashMap<usize, Vec<(DVec3, DVec3)>> = HashMap::new();
    let mut tris: Vec<Tri> = vec![];
    let mut shaded: Vec<([DVec2; 3], f32, f64)> = vec![];
    let mut caps = vec![];
    for (ti, t) in out.mesh.indices.chunks_exact(3).enumerate() {
        let face = out.mesh.tri_face.get(ti).copied().unwrap_or(usize::MAX);
        let Some(info) = out.faces.get(face).filter(|f| !gone(f.solid)) else { continue };
        let p = [at(t[0]), at(t[1]), at(t[2])];
        for q in p {
            lo3 = lo3.min(q);
            hi3 = hi3.max(q);
        }
        corners.entry(face).or_default().extend_from_slice(t);
        let normal = (p[1] - p[0]).cross(p[2] - p[0]);
        let facing = normal.dot(n);
        let f = p.map(flat);
        let surface = out.bodies.get(info.solid).is_some_and(|b| b.surface);
        if info.planar {
            let on_cut = cut.planes.iter().any(|&(c, m)| info.normal.dot(m) > 0.9999 && (info.center - c).dot(m).abs() < 1e-4 * (1.0 + (info.center - c).length()));
            if on_cut {
                caps.push((info.solid, f));
            }
        } else {
            turning(p, [norm(t[0]), norm(t[1]), norm(t[2])], n, silhouettes.entry(face).or_default());
        }
        // The back of a solid hides nothing that its front does not.
        if normal.length() < 1e-14 || facing.abs() < 1e-9 * normal.length() || (facing < 0.0 && !surface) {
            continue;
        }
        let unit = normal / normal.length();
        shaded.push((f, unit.dot(n).abs() as f32, (p[0] + p[1] + p[2]).dot(n)));
        let q = if facing > 0.0 { f } else { [f[0], f[2], f[1]] };
        // On the plane: u·(p - p0) = 0, solved for the depth.
        let slope = DVec2::new(-unit.dot(right), -unit.dot(up)) / unit.dot(n);
        tris.push(Tri { p: q, z: p[0].dot(n), slope, face, solid: info.solid });
    }
    if lo3.x > hi3.x {
        return Projection::default();
    }
    let extent = (hi3 - lo3).length().max(1e-6);

    // ---- the curves ----
    let mut faces_of_edge: Vec<Vec<usize>> = vec![vec![]; out.edges.len()];
    for (fi, f) in out.faces.iter().enumerate() {
        for e in &f.edges {
            if let Some(l) = faces_of_edge.get_mut(*e) {
                l.push(fi);
            }
        }
    }
    // Of a round face, its corners from left to right: the nearest one is
    // looked for from where it would be, to both sides.
    for (face, list) in &mut corners {
        if !out.faces[*face].planar {
            list.sort_unstable();
            list.dedup();
            list.sort_by(|a, b| at(*a).x.total_cmp(&at(*b).x));
        }
    }
    let normal_at = |face: usize, q: DVec3| {
        let list = corners.get(&face)?;
        if out.faces[face].planar {
            return list.first().map(|i| norm(*i));
        }
        let from = list.partition_point(|i| at(*i).x < q.x);
        let mut best = (f64::INFINITY, None);
        let mut nearer = |i: u32| {
            let p = at(i);
            let d = p.distance_squared(q);
            if d < best.0 {
                best = (d, Some(i));
            }
            (p.x - q.x).powi(2) < best.0
        };
        let _ = list[from..].iter().all(|i| nearer(*i));
        let _ = list[..from].iter().rev().all(|i| nearer(*i));
        best.1.map(norm)
    };
    let mut curves: Vec<Curve> = vec![];
    for (ei, e) in out.edges.iter().enumerate() {
        if gone(e.solid) || e.fine.len() < 2 {
            continue;
        }
        // Where a jogged cut steps from one plane to the next.
        let within = |list: &[(DVec3, DVec3)]| list.iter().any(|(c, m)| e.points.iter().all(|p| (*p - *c).dot(*m).abs() < extent * 1e-5));
        if within(&cut.steps) && within(&cut.planes) {
            continue;
        }
        let faces = faces_of_edge[ei].clone();
        let q = e.points[e.points.len() / 2];
        let smooth = match faces[..] {
            [a, b] => match (normal_at(a, q), normal_at(b, q)) {
                (Some(x), Some(y)) => x.dot(y) > 0.9998,
                _ => false,
            },
            _ => false,
        };
        let straight = is_straight(&e.fine);
        let circle = if straight { None } else { circle_of(&e.fine) };
        curves.push(Curve { pts: e.fine.clone(), class: if smooth { Class::Tangent } else { Class::Edge }, straight, circle, round: None, solid: e.solid, faces });
    }
    let mut edges_on: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, c) in curves.iter().enumerate() {
        c.faces.iter().for_each(|f| edges_on.entry(*f).or_default().push(i));
    }
    let mut on: Vec<usize> = silhouettes.keys().copied().collect();
    on.sort_unstable();
    for face in on {
        for pts in chain(&silhouettes[&face], extent * 1e-6) {
            let len: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
            if len < extent * 1e-4 {
                continue;
            }
            // It may run along an edge, which is drawn anyway.
            let mid = crate::polyline_mid(&pts);
            let same = |c: &&Curve| near_polyline(&c.pts, mid) < extent * 1e-4 && near_polyline(&c.pts, pts[0]) < extent * 1e-4;
            if edges_on.get(&face).into_iter().flatten().map(|i| &curves[*i]).find(same).is_some_and(|c| c.class == Class::Edge) {
                continue;
            }
            let straight = is_straight(&pts);
            let info = &out.faces[face];
            let round = info.radius.filter(|_| straight && info.axis.is_some());
            let pts = if straight { vec![pts[0], pts[pts.len() - 1]] } else { pts };
            curves.push(Curve { pts, class: Class::Silhouette, straight, circle: None, round, solid: info.solid, faces: vec![face] });
        }
    }

    // ---- what hides what ----
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for c in &curves {
        for p in &c.pts {
            lo = lo.min(flat(*p));
            hi = hi.max(flat(*p));
        }
    }
    // Long lines are taken in steps, so that each asks a small place only.
    let step = 2.0 * (hi - lo).max_element().max(1e-9) / (tris.len() as f64).sqrt().clamp(1.0, 300.0);
    let tree = Tree::new(&tris, extent * 1e-6, step);
    let shown = |ci: usize, c: &Curve| -> Vec<Piece> {
        let (mut l3, mut h3) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for p in &c.pts {
            l3 = l3.min(*p);
            h3 = h3.max(*p);
        }
        let size = (h3 - l3).length();
        let eps = extent * 5e-4;
        // Near the faces it lies on, triangles are only close to the surface.
        let own: Vec<(usize, f64)> = c
            .faces
            .iter()
            .map(|f| {
                let info = &out.faces[*f];
                (*f, if info.planar { eps } else { eps.max((size * 0.02).min(info.radius.map_or(f64::INFINITY, |r| r * 0.05))) })
            })
            .collect();
        // Along the curve: where it turns hidden or visible.
        let mut parts: Vec<(DVec2, DVec2, bool)> = vec![];
        let mut dark: Vec<(f64, f64)> = vec![];
        for w in c.pts.windows(2) {
            let (a, b) = (flat(w[0]), flat(w[1]));
            let (za, zb) = (w[0].dot(n), w[1].dot(n));
            let steps = (a.distance(b) / step).ceil().clamp(1.0, 4096.0) as usize;
            for k in 0..steps {
                let (s, t) = (k as f64 / steps as f64, (k + 1) as f64 / steps as f64);
                let (p, q) = (a.lerp(b, s), a.lerp(b, t));
                let (zp, zq) = (za + (zb - za) * s, za + (zb - za) * t);
                dark.clear();
                let mut look = 2;
                let near = DVec2::splat(extent * 1e-6);
                tree.each(p.min(q) - near, p.max(q) + near, zp.min(zq) + eps, |ti| {
                    let tri = &tris[ti];
                    let margin = if tri.solid == c.solid { own.iter().find(|o| o.0 == tri.face).map_or(eps, |o| o.1) } else { eps };
                    if let Some(r) = covered(tri, p, q, zp, zq, margin, extent * 5e-7) {
                        dark.push(r);
                        // All of it hidden: what else is before it does not
                        // matter, and in a large assembly that is a lot.
                        if r.0 <= 1e-6 && r.1 >= 1.0 - 1e-6 {
                            return true;
                        }
                        if dark.len() >= look {
                            look = dark.len() + dark.len() / 2 + 1;
                            return all_dark(&mut dark);
                        }
                    }
                    false
                });
                dark.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut pos = 0.0;
                for &(d0, d1) in &dark {
                    if d1 <= pos {
                        continue;
                    }
                    if d0 > pos + 1e-6 {
                        parts.push((p.lerp(q, pos), p.lerp(q, d0), false));
                        pos = d0;
                    }
                    // (To the very end, so that the next one goes on from it.)
                    let d1 = if d1 >= 1.0 - 1e-6 { 1.0 } else { d1 };
                    parts.push((p.lerp(q, pos), p.lerp(q, d1), true));
                    pos = d1;
                }
                if pos < 1.0 - 1e-6 {
                    parts.push((p.lerp(q, pos), q, false));
                }
            }
        }
        let mut pieces: Vec<Piece> = vec![];
        for (a, b, h) in settle(parts, extent * 4e-4) {
            match pieces.last_mut() {
                Some(Piece { hidden, pts, .. }) if *hidden == h && pts.last().is_some_and(|l: &DVec2| l.distance(a) < extent * 1e-9) => pts.push(b),
                _ => pieces.push(Piece { curve: ci, pts: vec![a, b], hidden: h }),
            }
        }
        for p in &mut pieces {
            simplify(&mut p.pts, extent * 1e-7);
        }
        pieces
    };
    let mut pieces: Vec<Piece> = each_curve(&curves, shown).into_iter().flatten().collect();
    // A curve seen end-on is a point.
    pieces.retain(|p| p.pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() > extent * 1e-6);
    shaded.sort_by(|a, b| a.2.total_cmp(&b.2));
    Projection { curves, pieces, caps, tris: shaded.into_iter().map(|t| (t.0, t.1)).collect(), lo, hi, extent }
}

/// Do these stretches, which get sorted, leave nothing of 0 to 1?
fn all_dark(dark: &mut [(f64, f64)]) -> bool {
    dark.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut pos = 0.0f64;
    for d in dark.iter() {
        if d.0 > pos + 1e-6 {
            return false;
        }
        pos = pos.max(d.1);
    }
    pos >= 1.0 - 1e-6
}

/// The stretch of the segment p-q that lies behind a triangle.
fn covered(t: &Tri, p: DVec2, q: DVec2, zp: f64, zq: f64, margin: f64, grow: f64) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    // Keep where a value running from a to b is positive.
    let mut keep = |a: f64, b: f64| {
        if a <= 0.0 && b <= 0.0 {
            return false;
        }
        if a < 0.0 {
            t0 = t0.max(a / (a - b));
        } else if b < 0.0 {
            t1 = t1.min(a / (a - b));
        }
        t1 - t0 > 1e-9
    };
    let depth = |x: DVec2| t.z + t.slope.dot(x - t.p[0]);
    if !keep(depth(p) - zp - margin, depth(q) - zq - margin) {
        return None;
    }
    for i in 0..3 {
        let a = t.p[i];
        let e = t.p[(i + 1) % 3] - a;
        // A little larger: a line may run exactly between two triangles.
        let k = grow * e.length();
        if !keep(e.perp_dot(p - a) + k, e.perp_dot(q - a) + k) {
            return None;
        }
    }
    Some((t0, t1))
}

/// Where a triangle with these corner normals turns away from the viewer.
fn turning(p: [DVec3; 3], m: [DVec3; 3], n: DVec3, out: &mut Vec<(DVec3, DVec3)>) {
    // Exactly edge-on counts as facing, on both sides of the turn alike.
    let s = m.map(|x| {
        let v = x.dot(n);
        if v.abs() < 1e-9 { 1e-9 } else { v }
    });
    let mut hit: Vec<DVec3> = vec![];
    for i in 0..3 {
        let j = (i + 1) % 3;
        if (s[i] > 0.0) != (s[j] > 0.0) {
            // The same curve from both triangles that share this side.
            let (a, b) = if lower(p[i], p[j]) { (i, j) } else { (j, i) };
            let t = s[a] / (s[a] - s[b]);
            let (pa, pb) = (p[a], p[b]);
            let b1 = (pa * 2.0 + pb - m[a] * (pb - pa).dot(m[a])) / 3.0;
            let b2 = (pb * 2.0 + pa - m[b] * (pa - pb).dot(m[b])) / 3.0;
            let u = 1.0 - t;
            hit.push(pa * (u * u * u) + b1 * (3.0 * u * u * t) + b2 * (3.0 * u * t * t) + pb * (t * t * t));
        }
    }
    if let [a, b] = hit[..] {
        out.push((a, b));
    }
}

fn lower(a: DVec3, b: DVec3) -> bool {
    (a.x, a.y, a.z).partial_cmp(&(b.x, b.y, b.z)) == Some(std::cmp::Ordering::Less)
}

/// Join segments end to end.
fn chain(segs: &[(DVec3, DVec3)], tol: f64) -> Vec<Vec<DVec3>> {
    let key = |p: DVec3| ((p.x / tol).round() as i64, (p.y / tol).round() as i64, (p.z / tol).round() as i64);
    let mut ends: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        ends.entry(key(*a)).or_default().push(i);
        ends.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let next = |p: DVec3, used: &mut Vec<bool>| {
        // Rounding may put the same point into the neighbouring cell.
        let (x, y, z) = key(p);
        for d in 0..27 {
            let k = (x + d % 3 - 1, y + (d / 3) % 3 - 1, z + d / 9 - 1);
            let Some(i) = ends.get(&k).and_then(|l| l.iter().copied().find(|i| !used[*i])) else { continue };
            used[i] = true;
            let (a, b) = segs[i];
            return Some(if a.distance(p) <= b.distance(p) { b } else { a });
        }
        None
    };
    let mut out = vec![];
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut line = vec![segs[i].0, segs[i].1];
        for _ in 0..2 {
            while let Some(p) = next(line[line.len() - 1], &mut used) {
                line.push(p);
            }
            line.reverse();
        }
        line.dedup_by(|a, b| a.distance(*b) < tol);
        if line.len() >= 2 {
            out.push(line);
        }
    }
    out
}

fn near_polyline(pts: &[DVec3], q: DVec3) -> f64 {
    pts.windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let t = ((q - w[0]).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0);
            q.distance(w[0] + d * t)
        })
        .fold(f64::INFINITY, f64::min)
}

fn is_straight(p: &[DVec3]) -> bool {
    let (a, b) = (p[0], p[p.len() - 1]);
    let len = a.distance(b);
    len > 1e-9 && p.iter().all(|q| (*q - a).cross(b - a).length() < 1e-4 * len * len)
}

fn circle_of(p: &[DVec3]) -> Option<Circle> {
    let (center, normal) = crate::circle_from_polyline(p)?;
    let radius = center.distance(p[0]);
    let round = p.iter().all(|q| (q.distance(center) - radius).abs() < 1e-4 * radius.max(1e-6) && (*q - center).dot(normal).abs() < 1e-4 * radius.max(1e-6));
    round.then(|| Circle { center, normal, radius, full: p[0].distance(p[p.len() - 1]) < 1e-6 * radius.max(1.0) })
}

/// Let stretches too short to be real take the state of what is around them.
fn settle(parts: Vec<(DVec2, DVec2, bool)>, short: f64) -> Vec<(DVec2, DVec2, bool)> {
    let mut runs: Vec<(usize, usize, bool, f64)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let len = p.0.distance(p.1);
        match runs.last_mut() {
            Some(r) if r.2 == p.2 => {
                r.1 = i + 1;
                r.3 += len;
            }
            _ => runs.push((i, i + 1, p.2, len)),
        }
    }
    let mut out = parts;
    let total: f64 = runs.iter().map(|r| r.3).sum();
    if runs.len() > 1 && total > short * 2.0 {
        for r in &runs {
            if r.3 < short {
                for p in &mut out[r.0..r.1] {
                    p.2 = !r.2;
                }
            }
        }
    }
    out
}

/// Drop points in the middle of straight stretches.
fn simplify(pts: &mut Vec<DVec2>, tol: f64) {
    if pts.len() < 3 {
        return;
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (out[out.len() - 1], pts[i], pts[i + 1]);
        let d = c - a;
        let off = if d.length() < 1e-12 { f64::INFINITY } else { (d.perp_dot(b - a) / d.length()).abs() };
        if off > tol || (b - a).dot(c - b) < 0.0 {
            out.push(b);
        }
    }
    out.push(pts[pts.len() - 1]);
    *pts = out;
}

/// What `f` gives for each curve, in their order, worked out by all cores.
fn each_curve(curves: &[Curve], f: impl Fn(usize, &Curve) -> Vec<Piece> + Sync) -> Vec<Vec<Piece>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        const PART: usize = 32;
        let many = std::thread::available_parallelism().map_or(1, |n| n.get()).min(curves.len() / (2 * PART));
        if many > 1 {
            let next = AtomicUsize::new(0);
            let work = || {
                let mut done = vec![];
                loop {
                    let from = next.fetch_add(PART, Ordering::Relaxed);
                    if from >= curves.len() {
                        return done;
                    }
                    let to = (from + PART).min(curves.len());
                    done.push((from, (from..to).map(|i| f(i, &curves[i])).collect::<Vec<_>>()));
                }
            };
            let mut all = std::thread::scope(|s| {
                let hands: Vec<_> = (0..many).map(|_| s.spawn(work)).collect();
                hands.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect::<Vec<_>>()
            });
            all.sort_unstable_by_key(|p| p.0);
            return all.into_iter().flat_map(|p| p.1).collect();
        }
    }
    curves.iter().enumerate().map(|(i, c)| f(i, c)).collect()
}

/// The triangles in boxes within boxes, to find those before a line at once,
/// also where a small part of the sheet has most of them.
struct Tree {
    nodes: Vec<Node>,
    order: Vec<u32>,
}

struct Node {
    lo: DVec2,
    hi: DVec2,
    /// The nearest to the viewer that any of it is.
    top: f64,
    /// Of a leaf: its first triangle and how many; otherwise the second of
    /// its two nodes, the first comes right after it, and 0.
    at: u32,
    count: u32,
}

impl Tree {
    /// `step`: how long the pieces of lines are that are asked for.
    fn new(tris: &[Tri], near: f64, step: f64) -> Tree {
        let mut boxes: Vec<(DVec2, DVec2, f64)> = Vec::with_capacity(tris.len());
        let mut of: Vec<u32> = Vec::with_capacity(tris.len());
        // So many boxes more than triangles at most, for the memory.
        let mut more = tris.len() + 200_000;
        for (i, t) in tris.iter().enumerate() {
            let (lo, hi) = (t.p[0].min(t.p[1]).min(t.p[2]), t.p[0].max(t.p[1]).max(t.p[2]));
            let size = hi - lo;
            let double = (t.p[1] - t.p[0]).perp_dot(t.p[2] - t.p[0]).abs();
            // A long thin one that runs aslant, as along a pipe, fills little
            // of its box: a box for each piece of its length.
            let n = if size.min_element() > step && double < 0.4 * size.x * size.y { ((size.max_element() / step).ceil() as usize).min(32).min(more + 1) } else { 1 };
            more -= n - 1;
            // (A little beyond its sides, as lines are taken to be on it.)
            let beyond = t.slope.length() * near;
            let across = size.x > size.y;
            let along = |p: DVec2| if across { p.x - lo.x } else { p.y - lo.y };
            let long = size.max_element();
            for k in 0..n {
                let (a, b) = (long * k as f64 / n as f64, long * (k + 1) as f64 / n as f64);
                let (mut lo, mut hi, mut top) = (DVec2::INFINITY, DVec2::NEG_INFINITY, f64::NEG_INFINITY);
                let mut add = |p: DVec2| {
                    (lo, hi, top) = (lo.min(p), hi.max(p), top.max(t.z + t.slope.dot(p - t.p[0])));
                };
                for c in 0..3 {
                    let (p, q) = (t.p[c], t.p[(c + 1) % 3]);
                    let (u, v) = (along(p), along(q));
                    if n == 1 || (u >= a && u <= b) {
                        add(p);
                    }
                    if n > 1 {
                        for cut in [a, b] {
                            if (u - cut) * (v - cut) < 0.0 {
                                add(p.lerp(q, (cut - u) / (v - u)));
                            }
                        }
                    }
                }
                if n > 1 {
                    (lo, hi) = (lo - DVec2::splat(near), hi + DVec2::splat(near));
                }
                boxes.push((lo, hi, top + beyond));
                of.push(i as u32);
            }
        }
        let mut tree = Tree { nodes: vec![], order: (0..boxes.len() as u32).collect() };
        if !boxes.is_empty() {
            tree.split(&boxes, 0, boxes.len());
        }
        tree.order.iter_mut().for_each(|o| *o = of[*o as usize]);
        tree
    }

    fn split(&mut self, boxes: &[(DVec2, DVec2, f64)], from: usize, to: usize) {
        let middle = |i: &u32| (boxes[*i as usize].0 + boxes[*i as usize].1) * 0.5;
        let mut node = Node { lo: DVec2::INFINITY, hi: DVec2::NEG_INFINITY, top: f64::NEG_INFINITY, at: from as u32, count: (to - from) as u32 };
        let (mut a, mut b) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        for i in &self.order[from..to] {
            let x = &boxes[*i as usize];
            (node.lo, node.hi, node.top) = (node.lo.min(x.0), node.hi.max(x.1), node.top.max(x.2));
            (a, b) = (a.min(middle(i)), b.max(middle(i)));
        }
        let me = self.nodes.len();
        self.nodes.push(node);
        if to - from <= 6 {
            return;
        }
        let half = (from + to) / 2;
        let across = b.x - a.x > b.y - a.y;
        self.order[from..to].select_nth_unstable_by(half - from, |i, j| {
            let (p, q) = (middle(i), middle(j));
            if across { p.x.total_cmp(&q.x) } else { p.y.total_cmp(&q.y) }
        });
        self.split(boxes, from, half);
        (self.nodes[me].at, self.nodes[me].count) = (self.nodes.len() as u32, 0);
        self.split(boxes, half, to);
    }

    /// The triangles that may be before something in this box as deep as `z`,
    /// those nearest to the viewer about first, until `f` has enough.
    fn each(&self, lo: DVec2, hi: DVec2, z: f64, mut f: impl FnMut(usize) -> bool) {
        if self.nodes.is_empty() {
            return;
        }
        // It is halved each time: never deeper than this.
        let mut stack = [0u32; 64];
        let mut left = 1;
        while left > 0 {
            left -= 1;
            let k = stack[left] as usize;
            let n = &self.nodes[k];
            if n.top < z || n.lo.x > hi.x || n.lo.y > hi.y || n.hi.x < lo.x || n.hi.y < lo.y {
                continue;
            }
            if n.count > 0 {
                if self.order[n.at as usize..(n.at + n.count) as usize].iter().any(|i| f(*i as usize)) {
                    return;
                }
            } else {
                let (a, b) = (n.at, k as u32 + 1);
                let swap = self.nodes[a as usize].top > self.nodes[b as usize].top;
                (stack[left], stack[left + 1]) = if swap { (b, a) } else { (a, b) };
                left += 2;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is found before a line is the same whether all triangles are
    /// looked at, or those of the tree until there are enough.
    #[test]
    fn the_tree_misses_nothing() {
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let mut tris = vec![];
        for i in 0..3000 {
            let a = DVec2::new(next(), next()) * 1000.0;
            // Every other one is long and thin, and aslant.
            let far = if i % 2 == 0 { 300.0 } else { 40.0 };
            let d = DVec2::new(next() - 0.5, next() - 0.5) * far;
            let side = d.perp().normalize_or(DVec2::X) * if i % 2 == 0 { 4.0 } else { 30.0 };
            tris.push(Tri { p: [a, a + d, a + side], z: next() * 500.0, slope: DVec2::new(next() - 0.5, next() - 0.5) * 2.0, face: i, solid: i });
        }
        let union = |mut v: Vec<(f64, f64)>| {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (mut pos, mut sum) = (0.0f64, 0.0);
            for (a, b) in v {
                sum += (b - a.max(pos)).max(0.0);
                pos = pos.max(b);
            }
            sum
        };
        let tree = Tree::new(&tris, 1e-3, 20.0);
        assert!(tree.order.len() > tris.len() + 1000, "the long ones have several boxes");
        let mut hidden = 0;
        for _ in 0..4000 {
            let p = DVec2::new(next(), next()) * 1000.0;
            let q = p + DVec2::new(next() - 0.5, next() - 0.5) * 40.0;
            let (zp, zq) = (next() * 600.0 - 50.0, next() * 600.0 - 50.0);
            let all: Vec<_> = tris.iter().filter_map(|t| covered(t, p, q, zp, zq, 0.0, 1e-4)).collect();
            let mut some = vec![];
            tree.each(p.min(q), p.max(q), zp.min(zq), |i| {
                some.extend(covered(&tris[i], p, q, zp, zq, 0.0, 1e-4));
                !some.is_empty() && all_dark(&mut some)
            });
            let (a, b) = (union(all), union(some));
            assert!((a - b).abs() < 1e-5, "{a} {b}");
            hidden += (a > 0.999) as usize;
        }
        assert!(hidden > 50 && hidden < 3800, "{hidden}");
    }
}

impl Kernel {
    /// The model without what lies on the side `dir` of a line drawn on a view
    /// with these axes. The line goes on beyond its ends.
    pub fn cut_along(&self, right: DVec3, up: DVec3, line: &[DVec2], dir: DVec2, hidden: &[bool]) -> Result<BuildOutput, String> {
        self.cut_by_line(right, up, line, dir, hidden).map(|s| crate::output(&s))
    }

    /// The model without what lies on the positive side of a plane.
    pub fn cut_away(&self, f: &Frame, hidden: &[bool]) -> Result<BuildOutput, String> {
        self.cut_bodies(f, hidden).map(|s| crate::output(&s))
    }
}
