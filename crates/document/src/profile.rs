//! Turn sketch geometry into closed profile regions (outer loop + holes)
//! for extrude / revolve.
//!
//! Lines and arcs are stitched into a planar graph. Dangling edges are pruned,
//! then each connected component's outer boundary is traced with a
//! half-edge walk. Standalone circles are loops on their own. Loops nested at
//! even depth are solids, odd depth are holes — the same rule SolidWorks uses
//! when you extrude a sketch without picking contours.

use glam::DVec2;
use std::f64::consts::TAU;

use crate::sketch::{EntityKind, Sketch, angle_of};

mod areas;
pub use areas::{Areas, contours_cross, contours_cross_holes, region_at, selected_regions};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Seg {
    Line(DVec2, DVec2),
    /// Arc through three points (start, mid, end).
    Arc { start: DVec2, mid: DVec2, end: DVec2, center: DVec2 },
    Circle { center: DVec2, radius: f64 },
    /// Smooth curve through dense points; a closed one does not repeat its start.
    Spline { pts: Vec<DVec2>, closed: bool },
}

impl Seg {
    /// The same, moved.
    pub fn moved(&self, by: DVec2) -> Seg {
        match self {
            Seg::Line(a, b) => Seg::Line(*a + by, *b + by),
            Seg::Arc { start, mid, end, center } => Seg::Arc { start: *start + by, mid: *mid + by, end: *end + by, center: *center + by },
            Seg::Circle { center, radius } => Seg::Circle { center: *center + by, radius: *radius },
            Seg::Spline { pts, closed } => Seg::Spline { pts: pts.iter().map(|p| *p + by).collect(), closed: *closed },
        }
    }

    pub fn start(&self) -> DVec2 {
        match self {
            Seg::Line(a, _) => *a,
            Seg::Arc { start, .. } => *start,
            Seg::Circle { center, radius } => *center + DVec2::X * *radius,
            Seg::Spline { pts, .. } => pts[0],
        }
    }
}

pub type Loop = Vec<Seg>;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Region {
    pub outer: Loop,
    pub holes: Vec<Loop>,
}

#[derive(Clone, Debug)]
struct Edge {
    a: usize,
    b: usize,
    /// For arcs: center; traversal a→b is CCW.
    arc: Option<DVec2>,
    /// For splines: points from a to b.
    pts: Vec<DVec2>,
}

fn sample_edge(e: &Edge, verts: &[DVec2], forward: bool, out: &mut Vec<DVec2>) {
    if e.pts.len() >= 2 {
        let n = e.pts.len() - 1;
        if forward {
            out.extend(e.pts.iter().take(n));
        } else {
            out.extend(e.pts.iter().rev().take(n));
        }
        return;
    }
    let (a, b) = (verts[e.a], verts[e.b]);
    match e.arc {
        None => out.push(if forward { a } else { b }),
        Some(c) => {
            let r = a.distance(c);
            let a0 = angle_of(a - c);
            let mut sweep = (angle_of(b - c) - a0).rem_euclid(TAU);
            if sweep < 1e-9 {
                sweep = TAU;
            }
            let n = 24;
            for i in 0..n {
                let t = if forward { i as f64 / n as f64 } else { 1.0 - i as f64 / n as f64 };
                let ang = a0 + sweep * t;
                out.push(c + DVec2::new(ang.cos(), ang.sin()) * r);
            }
        }
    }
}

/// Outgoing tangent angle when leaving vertex along edge.
fn out_angle(e: &Edge, verts: &[DVec2], forward: bool) -> f64 {
    if e.pts.len() >= 2 {
        let n = e.pts.len();
        return angle_of(if forward { e.pts[1] - e.pts[0] } else { e.pts[n - 2] - e.pts[n - 1] });
    }
    let (from, to) = if forward { (verts[e.a], verts[e.b]) } else { (verts[e.b], verts[e.a]) };
    match e.arc {
        None => angle_of(to - from),
        Some(c) => {
            let r = from - c;
            let t = DVec2::new(-r.y, r.x); // CCW tangent
            angle_of(if forward { t } else { -t })
        }
    }
}

pub fn signed_area(poly: &[DVec2]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i].perp_dot(poly[(i + 1) % n])).sum::<f64>() * 0.5
}

pub fn point_in_poly(p: DVec2, poly: &[DVec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Where a closed polygon crosses itself, if it does: two of its sides that
/// do not follow each other cross (touching does not count).
pub fn crossing(poly: &[DVec2]) -> Option<DVec2> {
    let n = poly.len();
    if n < 4 {
        return None;
    }
    let size = poly.iter().fold(0.0f64, |m, p| m.max(p.abs().max_element())).max(1.0);
    let eps = 1e-9 * size * size;
    let side = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    // Sides sorted by their lowest x, so that only those that overlap in x are compared.
    let mut order: Vec<usize> = (0..n).collect();
    let lo = |i: usize| poly[i].x.min(poly[(i + 1) % n].x);
    let hi = |i: usize| poly[i].x.max(poly[(i + 1) % n].x);
    order.sort_by(|a, b| lo(*a).total_cmp(&lo(*b)));
    for (k, &i) in order.iter().enumerate() {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        for &j in &order[k + 1..] {
            if lo(j) > hi(i) {
                break;
            }
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            let (c, d) = (poly[j], poly[(j + 1) % n]);
            let (d1, d2, d3, d4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
            if ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps)) && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps)) {
                let t = d3 / (d3 - d4);
                return Some(a + (b - a) * t);
            }
        }
    }
    None
}

/// Polygonal approximation of a loop (for containment tests and previews).
pub fn loop_polygon(l: &Loop) -> Vec<DVec2> {
    let mut out = vec![];
    for s in l {
        match s {
            Seg::Line(a, _) => out.push(*a),
            Seg::Spline { pts, closed } => out.extend(pts.iter().take(if *closed { pts.len() } else { pts.len() - 1 })),
            Seg::Arc { start, end, center, .. } => {
                let r = start.distance(*center);
                let a0 = angle_of(*start - *center);
                let a1 = angle_of(*end - *center);
                // Direction: decide by the mid point.
                let mut sweep = (a1 - a0).rem_euclid(TAU);
                let Seg::Arc { mid, .. } = s else { unreachable!() };
                let am = (angle_of(*mid - *center) - a0).rem_euclid(TAU);
                if am > sweep {
                    sweep -= TAU;
                }
                for i in 0..24 {
                    let ang = a0 + sweep * i as f64 / 24.0;
                    out.push(*center + DVec2::new(ang.cos(), ang.sin()) * r);
                }
            }
            Seg::Circle { center, radius } => {
                for i in 0..64 {
                    let ang = TAU * i as f64 / 64.0;
                    out.push(*center + DVec2::new(ang.cos(), ang.sin()) * *radius);
                }
            }
        }
    }
    out
}

/// The closed loops of the sketch: outer boundaries of its connected
/// lines and arcs, circles, closed curves and text.
fn loops_of(s: &Sketch) -> Vec<Loop> {
    let tol = 1e-6;
    let mut verts: Vec<DVec2> = vec![];
    let vid = |p: DVec2, verts: &mut Vec<DVec2>| -> usize {
        if let Some(i) = verts.iter().position(|v| v.distance(p) < tol) {
            i
        } else {
            verts.push(p);
            verts.len() - 1
        }
    };
    let mut edges: Vec<Edge> = vec![];
    let mut loops: Vec<Loop> = vec![];
    for (ei, e) in s.live_entities() {
        if e.construction {
            continue;
        }
        match e.kind {
            EntityKind::Line { a, b } => {
                let (pa, pb) = (s.p(a), s.p(b));
                if pa.distance(pb) < tol {
                    continue;
                }
                let a = vid(pa, &mut verts);
                let b = vid(pb, &mut verts);
                edges.push(Edge { a, b, arc: None, pts: vec![] });
            }
            EntityKind::Arc { center, start, end } => {
                let a = vid(s.p(start), &mut verts);
                let b = vid(s.p(end), &mut verts);
                if a == b {
                    continue;
                }
                edges.push(Edge { a, b, arc: Some(s.p(center)), pts: vec![] });
            }
            EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => {
                let mut pts = s.spline_samples(ei);
                // A sketch spline is sampled 12 times between two of its
                // points; a curve through each sample has as many poles,
                // and lofts, booleans and meshes of it are slow. Every third
                // keeps its points and stays within a few thousandths of a
                // millimetre. An ellipse is left as it is.
                if matches!(e.kind, EntityKind::Spline { .. }) {
                    pts = thinned(pts);
                }
                if pts.len() < 2 {
                    continue;
                }
                let (pa, pb) = (pts[0], pts[pts.len() - 1]);
                if pa.distance(pb) < tol {
                    pts.pop();
                    if pts.len() >= 3 {
                        loops.push(vec![Seg::Spline { pts, closed: true }]);
                    }
                    continue;
                }
                let a = vid(pa, &mut verts);
                let b = vid(pb, &mut verts);
                let n = pts.len();
                (pts[0], pts[n - 1]) = (verts[a], verts[b]);
                edges.push(Edge { a, b, arc: None, pts });
            }
            EntityKind::Circle { center, radius } if radius > tol => {
                loops.push(vec![Seg::Circle { center: s.p(center), radius }]);
            }
            _ => {}
        }
    }

    // Prune dangling edges.
    let mut alive = vec![true; edges.len()];
    loop {
        let mut deg = vec![0usize; verts.len()];
        for (i, e) in edges.iter().enumerate() {
            if alive[i] {
                deg[e.a] += 1;
                deg[e.b] += 1;
            }
        }
        let mut changed = false;
        for (i, e) in edges.iter().enumerate() {
            if alive[i] && (deg[e.a] < 2 || deg[e.b] < 2) {
                alive[i] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Half-edges: 2*i = forward (a→b), 2*i+1 = backward.
    let he_from = |h: usize| if h % 2 == 0 { edges[h / 2].a } else { edges[h / 2].b };
    let he_to = |h: usize| if h % 2 == 0 { edges[h / 2].b } else { edges[h / 2].a };
    let mut outgoing: Vec<Vec<(f64, usize)>> = vec![vec![]; verts.len()];
    for (i, e) in edges.iter().enumerate() {
        if !alive[i] {
            continue;
        }
        outgoing[e.a].push((out_angle(e, &verts, true), 2 * i));
        outgoing[e.b].push((out_angle(e, &verts, false), 2 * i + 1));
    }
    for o in outgoing.iter_mut() {
        o.sort_by(|x, y| x.0.total_cmp(&y.0));
    }
    let next = |h: usize| -> usize {
        let v = he_to(h);
        let twin = h ^ 1;
        let list = &outgoing[v];
        let idx = list.iter().position(|(_, x)| *x == twin).unwrap();
        list[(idx + list.len() - 1) % list.len()].1
    };

    let mut visited = vec![false; edges.len() * 2];
    for start in 0..edges.len() * 2 {
        if !alive[start / 2] || visited[start] {
            continue;
        }
        let mut cycle = vec![];
        let mut h = start;
        while !visited[h] {
            visited[h] = true;
            cycle.push(h);
            h = next(h);
            if cycle.len() > edges.len() * 2 {
                break;
            }
        }
        if h != start {
            continue;
        }
        let mut poly = vec![];
        for &h in &cycle {
            sample_edge(&edges[h / 2], &verts, h % 2 == 0, &mut poly);
        }
        // Negative area = outer boundary of a component (traversed CW).
        if signed_area(&poly) < -1e-9 {
            // Emit CCW: reverse the cycle.
            let mut l: Loop = vec![];
            for &h in cycle.iter().rev() {
                let twin = h ^ 1;
                let e = &edges[twin / 2];
                let fwd = twin % 2 == 0;
                let (a, b) = (verts[he_from(twin)], verts[he_to(twin)]);
                if e.pts.len() >= 2 {
                    let mut pts = e.pts.clone();
                    if !fwd {
                        pts.reverse();
                    }
                    l.push(Seg::Spline { pts, closed: false });
                    continue;
                }
                match e.arc {
                    None => l.push(Seg::Line(a, b)),
                    Some(c) => {
                        let mut pts = vec![];
                        sample_edge(e, &verts, true, &mut pts);
                        let mid_fwd = {
                            let r = verts[e.a].distance(c);
                            let a0 = angle_of(verts[e.a] - c);
                            let mut sw = (angle_of(verts[e.b] - c) - a0).rem_euclid(TAU);
                            if sw < 1e-9 {
                                sw = TAU;
                            }
                            c + DVec2::new((a0 + sw / 2.0).cos(), (a0 + sw / 2.0).sin()) * r
                        };
                        let _ = fwd;
                        l.push(Seg::Arc { start: a, mid: mid_fwd, end: b, center: c });
                    }
                }
            }
            loops.push(l);
        }
    }

    loops.extend(s.text_loops());
    loops
}

/// Extract closed regions from all non-construction sketch geometry.
pub fn regions(s: &Sketch) -> Vec<Region> {
    nest(loops_of(s))
}

/// How many loops each loop lies in.
fn depths(polys: &[Vec<DVec2>]) -> Vec<usize> {
    (0..polys.len()).map(|i| (0..polys.len()).filter(|&k| k != i && point_in_poly(polys[i][0], &polys[k]) && signed_area(&polys[k]).abs() > signed_area(&polys[i]).abs()).count()).collect()
}

/// Loops nested at even depth are solids, at odd depth holes.
fn nest(loops: Vec<Loop>) -> Vec<Region> {
    // Nesting.
    let polys: Vec<Vec<DVec2>> = loops.iter().map(loop_polygon).collect();
    let probe: Vec<DVec2> = polys
        .iter()
        .map(|p| {
            // A point just inside the loop near its first vertex.
            let c = p.iter().copied().sum::<DVec2>() / p.len() as f64;
            if point_in_poly(c, p) { c } else { p[0] + (p[1 % p.len()] - p[0]) * 0.5 }
        })
        .collect();
    let _ = probe;
    let depth = depths(&polys);
    let mut out = vec![];
    for i in 0..loops.len() {
        if depth[i] % 2 != 0 {
            continue;
        }
        let holes = (0..loops.len())
            .filter(|&k| depth[k] == depth[i] + 1 && point_in_poly(polys[k][0], &polys[i]))
            .map(|k| loops[k].clone())
            .collect();
        out.push(Region { outer: loops[i].clone(), holes });
    }
    out
}

/// Open chains of lines and arcs (used as splitting tools).
pub fn open_chains(s: &Sketch) -> Result<Vec<Loop>, String> {
    let mut verts: Vec<DVec2> = vec![];
    let mut segs: Vec<(usize, usize, Seg)> = vec![];
    for (ei, e) in s.live_entities() {
        if e.construction {
            continue;
        }
        let (seg, a, b) = match e.kind {
            EntityKind::Line { a, b } => (Seg::Line(s.p(a), s.p(b)), s.p(a), s.p(b)),
            EntityKind::Arc { center, start, end } => {
                let (c, a, b) = (s.p(center), s.p(start), s.p(end));
                let a0 = angle_of(a - c);
                let sweep = (angle_of(b - c) - a0).rem_euclid(TAU);
                let mid = c + DVec2::from_angle(a0 + sweep / 2.0) * a.distance(c);
                (Seg::Arc { start: a, mid, end: b, center: c }, a, b)
            }
            EntityKind::Spline { .. } => {
                let pts = s.spline_samples(ei);
                if pts.len() < 2 {
                    continue;
                }
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                (Seg::Spline { pts, closed: false }, a, b)
            }
            _ => continue,
        };
        if a.distance(b) < 1e-6 {
            continue;
        }
        let mut id = |p: DVec2| match verts.iter().position(|v| v.distance(p) < 1e-6) {
            Some(i) => i,
            None => {
                verts.push(p);
                verts.len() - 1
            }
        };
        let (ia, ib) = (id(a), id(b));
        segs.push((ia, ib, seg));
    }
    let degree = |v: usize| segs.iter().map(|s| (s.0 == v) as usize + (s.1 == v) as usize).sum::<usize>();
    let mut used = vec![false; segs.len()];
    let mut out = vec![];
    for v in 0..verts.len() {
        if degree(v) != 1 {
            continue;
        }
        let mut chain: Loop = vec![];
        let mut at = v;
        while let Some(i) = (0..segs.len()).find(|i| !used[*i] && (segs[*i].0 == at || segs[*i].1 == at)) {
            if degree(at) > 2 {
                return Err("The chain branches. Use a single chain of lines and arcs.".into());
            }
            used[i] = true;
            let (a, b, seg) = &segs[i];
            if *a == at {
                chain.push(seg.clone());
                at = *b;
            } else {
                chain.push(match seg {
                    Seg::Line(p, q) => Seg::Line(*q, *p),
                    Seg::Arc { start, mid, end, center } => Seg::Arc { start: *end, mid: *mid, end: *start, center: *center },
                    Seg::Spline { pts, closed } => Seg::Spline { pts: pts.iter().rev().copied().collect(), closed: *closed },
                    other => other.clone(),
                });
                at = *a;
            }
        }
        if !chain.is_empty() {
            out.push(chain);
        }
    }
    Ok(out)
}

/// Extend an open chain straight past both ends to a square of half size `r`
/// around `c`, and close it along the square: the region on one side.
pub fn close_chain(chain: &Loop, c: DVec2, r: f64) -> Result<Loop, String> {
    let tangent = |start: DVec2, mid: DVec2, end: DVec2, center: DVec2, at: DVec2| {
        let t = (at - center).perp().normalize_or_zero();
        if (mid - start).perp_dot(end - mid) >= 0.0 { t } else { -t }
    };
    let (first, last) = (chain.first().ok_or("The chain is empty.")?, chain.last().ok_or("The chain is empty.")?);
    let (p0, d0) = match first {
        Seg::Spline { pts, .. } => (pts[0], (pts[0] - pts[1]).normalize_or_zero()),
        Seg::Line(a, b) => (*a, (*a - *b).normalize_or_zero()),
        Seg::Arc { start, mid, end, center } => (*start, -tangent(*start, *mid, *end, *center, *start)),
        Seg::Circle { .. } => return Err("A circle is not an open chain.".into()),
    };
    let (p1, d1) = match last {
        Seg::Spline { pts, .. } => (pts[pts.len() - 1], (pts[pts.len() - 1] - pts[pts.len() - 2]).normalize_or_zero()),
        Seg::Line(a, b) => (*b, (*b - *a).normalize_or_zero()),
        Seg::Arc { start, mid, end, center } => (*end, tangent(*start, *mid, *end, *center, *end)),
        Seg::Circle { .. } => return Err("A circle is not an open chain.".into()),
    };
    // Exit point of a ray from inside the square (relative to c).
    let exit = |p: DVec2, d: DVec2| {
        let q = p - c;
        let axis = |q: f64, d: f64| if d.abs() < 1e-12 { f64::INFINITY } else { (r * d.signum() - q) / d };
        q + d * axis(q.x, d.x).min(axis(q.y, d.y))
    };
    let (e0, e1) = (exit(p0, d0), exit(p1, d1));
    let side = 2.0 * r;
    let eps = r * 1e-9;
    let param = |p: DVec2| {
        if (p.y + r).abs() < eps {
            p.x + r
        } else if (p.x - r).abs() < eps {
            side + p.y + r
        } else if (p.y - r).abs() < eps {
            2.0 * side + r - p.x
        } else {
            3.0 * side + r - p.y
        }
    };
    let total = 4.0 * side;
    let from = param(e1);
    let span = (param(e0) - from).rem_euclid(total);
    let mut corners: Vec<(f64, DVec2)> = [DVec2::new(-r, -r), DVec2::new(r, -r), DVec2::new(r, r), DVec2::new(-r, r)].into_iter().enumerate().map(|(i, p)| ((i as f64 * side - from).rem_euclid(total), p)).filter(|(t, _)| *t > 1e-6 && *t < span - 1e-6).collect();
    corners.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut path = vec![p1, e1 + c];
    path.extend(corners.into_iter().map(|x| x.1 + c));
    path.push(e0 + c);
    path.push(p0);
    let mut out = chain.clone();
    for w in path.windows(2) {
        if w[0].distance(w[1]) > 1e-7 {
            out.push(Seg::Line(w[0], w[1]));
        }
    }
    // The extensions must not run back into the chain.
    let poly = loop_polygon(&out);
    let n = poly.len();
    let crosses = |a: DVec2, b: DVec2, p: DVec2, q: DVec2| {
        let side = |u: DVec2, v: DVec2, w: DVec2| (v - u).perp_dot(w - u);
        side(a, b, p) * side(a, b, q) < -1e-12 && side(p, q, a) * side(p, q, b) < -1e-12
    };
    for i in 0..n {
        for j in i + 2..n {
            if (i, j) != (0, n - 1) && crosses(poly[i], poly[(i + 1) % n], poly[j], poly[(j + 1) % n]) {
                return Err("The chain crosses itself when extended. Draw its ends past the body, pointing away from each other.".into());
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// Offsetting (thin features, draft)
// ---------------------------------------------------------------------

pub fn reversed(l: &Loop) -> Loop {
    l.iter()
        .rev()
        .map(|s| match s {
            Seg::Line(a, b) => Seg::Line(*b, *a),
            Seg::Arc { start, mid, end, center } => Seg::Arc { start: *end, mid: *mid, end: *start, center: *center },
            Seg::Circle { center, radius } => Seg::Circle { center: *center, radius: *radius },
            Seg::Spline { pts, closed } => Seg::Spline { pts: pts.iter().rev().copied().collect(), closed: *closed },
        })
        .collect()
}

pub fn seg_end(s: &Seg) -> DVec2 {
    match s {
        Seg::Line(_, b) => *b,
        Seg::Arc { end, .. } => *end,
        Seg::Circle { .. } => s.start(),
        Seg::Spline { pts, closed } => if *closed { pts[0] } else { pts[pts.len() - 1] },
    }
}

fn arc_is_ccw(start: DVec2, mid: DVec2, end: DVec2) -> bool {
    (mid - start).perp_dot(end - mid) > 0.0
}

/// Offset a chain to its left by `d` (negative: right). Keeps the number of
/// segments, so the result can be lofted with the original.
pub fn offset_chain(l: &Loop, d: f64, closed: bool) -> Result<Loop, String> {
    use crate::sketch_ops::{Curve, intersect};
    let too_big = || "The offset is too large for this profile.".to_string();
    let m = l.len();
    let mut out: Loop = vec![];
    for s in l {
        out.push(match s {
            Seg::Line(a, b) => {
                let n = (*b - *a).normalize_or_zero().perp() * d;
                Seg::Line(*a + n, *b + n)
            }
            Seg::Arc { start, mid, end, center } => {
                let r = start.distance(*center);
                let r2 = if arc_is_ccw(*start, *mid, *end) { r - d } else { r + d };
                if r2 <= 1e-6 {
                    return Err(too_big());
                }
                let at = |p: DVec2| *center + (p - *center) * (r2 / r);
                Seg::Arc { start: at(*start), mid: at(*mid), end: at(*end), center: *center }
            }
            // Circles run counter-clockwise: left is inside.
            Seg::Circle { center, radius } => {
                if radius - d <= 1e-6 {
                    return Err(too_big());
                }
                Seg::Circle { center: *center, radius: radius - d }
            }
            Seg::Spline { pts, closed } => {
                let n = pts.len();
                let shifted = (0..n)
                    .map(|i| {
                        let (p, q) = if *closed { (pts[(i + n - 1) % n], pts[(i + 1) % n]) } else { (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]) };
                        pts[i] + (q - p).normalize_or_zero().perp() * d
                    })
                    .collect();
                Seg::Spline { pts: shifted, closed: *closed }
            }
        });
    }
    // Join neighbours where their offsets meet.
    let curve = |s: &Seg| match s {
        Seg::Line(a, b) => {
            let u = (*b - *a).normalize_or_zero() * 1e5;
            Some(Curve::Seg(*a - u, *b + u))
        }
        Seg::Arc { start, center, .. } => Some(Curve::Arc(*center, start.distance(*center), 0.0, TAU)),
        _ => None,
    };
    let mut joint: Vec<Option<DVec2>> = vec![None; m];
    for i in 0..m {
        if m == 1 || (i == 0 && !closed) {
            continue;
        }
        let (p, n) = (&out[(i + m - 1) % m], &out[i]);
        let (x, y) = (seg_end(p), n.start());
        joint[i] = Some(if x.distance(y) < 1e-7 {
            x
        } else if let (Some(a), Some(b)) = (curve(p), curve(n)) {
            let near = (x + y) * 0.5;
            intersect(&a, &b).into_iter().min_by(|u, v| u.distance(near).total_cmp(&v.distance(near))).ok_or_else(too_big)?
        } else {
            (x + y) * 0.5
        });
    }
    for i in 0..m {
        let from = joint[i];
        let to = if i + 1 < m { joint[i + 1] } else if closed && m > 1 { joint[0] } else { None };
        let original = &l[i];
        match &mut out[i] {
            Seg::Line(a, b) => {
                *a = from.unwrap_or(*a);
                *b = to.unwrap_or(*b);
                let Seg::Line(oa, ob) = original else { unreachable!() };
                if (*b - *a).dot(*ob - *oa) <= 1e-9 {
                    return Err(too_big());
                }
            }
            Seg::Arc { start, mid, end, center } => {
                let ccw = arc_is_ccw(*start, *mid, *end);
                *start = from.unwrap_or(*start);
                *end = to.unwrap_or(*end);
                let (a0, a1) = (angle_of(*start - *center), angle_of(*end - *center));
                let sweep = if ccw { (a1 - a0).rem_euclid(TAU) } else { -(a0 - a1).rem_euclid(TAU) };
                *mid = *center + DVec2::from_angle(a0 + sweep / 2.0) * start.distance(*center);
            }
            Seg::Spline { pts, closed: false } => {
                let n = pts.len();
                pts[0] = from.unwrap_or(pts[0]);
                pts[n - 1] = to.unwrap_or(pts[n - 1]);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Grow (positive) or shrink a closed loop, whichever way it runs.
pub fn grow(l: &Loop, d: f64) -> Result<Loop, String> {
    let ccw = signed_area(&loop_polygon(l)) > 0.0;
    offset_chain(l, if ccw { -d } else { d }, true)
}

/// Wall between `a` and `b` (signed distances to the left) along an open chain.
pub fn ribbon(chain: &Loop, a: f64, b: f64) -> Result<Loop, String> {
    let left = offset_chain(chain, a.max(b), false)?;
    let mut out = offset_chain(chain, a.min(b), false)?;
    let back = reversed(&left);
    out.push(Seg::Line(seg_end(&out[out.len() - 1]), back[0].start()));
    let home = out[0].start();
    let last = seg_end(&back[back.len() - 1]);
    out.extend(back);
    out.push(Seg::Line(last, home));
    Ok(out)
}

#[cfg(test)]
mod crossing_tests {
    use super::*;

    #[test]
    fn a_profile_that_crosses_itself_is_found() {
        let p = |x: f64, y: f64| DVec2::new(x, y);
        // The drum of a hub drawn with one side across another.
        let bad = [p(740.0, 60.0), p(740.0, 160.0), p(830.0, 160.0), p(830.0, 30.0), p(846.0, 30.0), p(846.0, 100.0), p(835.0, 100.0), p(835.0, 145.0), p(750.0, 145.0), p(750.0, 60.0)];
        let at = crossing(&bad).expect("it crosses");
        assert!((at - p(830.0, 145.0)).length() < 1e-6, "{at}");
        let good = [p(740.0, 60.0), p(740.0, 160.0), p(836.0, 160.0), p(836.0, 100.0), p(846.0, 100.0), p(846.0, 30.0), p(826.0, 30.0), p(826.0, 145.0), p(750.0, 145.0), p(750.0, 60.0)];
        assert!(crossing(&good).is_none());
        // Touching at a corner is not crossing.
        let touch = [p(0.0, 0.0), p(2.0, 0.0), p(1.0, 1.0), p(2.0, 2.0), p(0.0, 2.0), p(1.0, 1.0)];
        assert!(crossing(&touch).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::Sketch;

    #[test]
    fn rect_with_hole() {
        let mut s = Sketch::new();
        let p: Vec<_> = [(0., 0.), (10., 0.), (10., 10.), (0., 10.)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        // dangling line should be ignored
        let q = s.add_point(DVec2::new(20.0, 20.0));
        s.add_line(p[2], q, false);
        let c = s.add_point(DVec2::new(5.0, 5.0));
        s.add_entity(EntityKind::Circle { center: c, radius: 2.0 }, false);
        let r = regions(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].outer.len(), 4);
        assert_eq!(r[0].holes.len(), 1);
        assert!(signed_area(&loop_polygon(&r[0].outer)) > 0.0);
    }

    #[test]
    fn slot_with_arcs() {
        let mut s = Sketch::new();
        let a = s.add_point(DVec2::new(0.0, -1.0));
        let b = s.add_point(DVec2::new(10.0, -1.0));
        let c = s.add_point(DVec2::new(10.0, 1.0));
        let d = s.add_point(DVec2::new(0.0, 1.0));
        let c1 = s.add_point(DVec2::new(10.0, 0.0));
        let c0 = s.add_point(DVec2::new(0.0, 0.0));
        s.add_line(a, b, false);
        s.add_entity(EntityKind::Arc { center: c1, start: b, end: c }, false);
        s.add_line(c, d, false);
        s.add_entity(EntityKind::Arc { center: c0, start: d, end: a }, false);
        let r = regions(&s);
        assert_eq!(r.len(), 1);
        let area = signed_area(&loop_polygon(&r[0].outer));
        assert!((area - (20.0 + std::f64::consts::PI)).abs() < 0.05, "{area}");
    }
}

/// Every third sample of a sketch spline, with both ends (see `regions`).
fn thinned(pts: Vec<DVec2>) -> Vec<DVec2> {
    const KEEP: usize = 3;
    let n = pts.len();
    if n <= 4 * KEEP {
        return pts;
    }
    let mut out: Vec<DVec2> = pts.iter().step_by(KEEP).copied().collect();
    if (n - 1) % KEEP != 0 {
        if (n - 1) % KEEP == 1 {
            out.pop();
        }
        out.push(pts[n - 1]);
    }
    out
}

// ---------------------------------------------------------------------
// Fill of closed contours (shown shaded in a sketch, as in SolidWorks)
// ---------------------------------------------------------------------

/// Triangles that fill a region: its outer loop less its holes.
pub fn fill_triangles(r: &Region) -> Vec<[DVec2; 3]> {
    let clean = |mut p: Vec<DVec2>, ccw: bool| {
        p.dedup_by(|a, b| a.distance(*b) < 1e-9);
        while p.len() > 1 && p[0].distance(p[p.len() - 1]) < 1e-9 {
            p.pop();
        }
        if (signed_area(&p) > 0.0) != ccw {
            p.reverse();
        }
        p
    };
    let mut poly = clean(loop_polygon(&r.outer), true);
    if poly.len() < 3 {
        return vec![];
    }
    // Each hole joined to the outline by a cut to its right-most point, the
    // right-most holes first (a common way of making one polygon of them).
    let mut holes: Vec<Vec<DVec2>> = r.holes.iter().map(|h| clean(loop_polygon(h), false)).filter(|h| h.len() >= 3).collect();
    holes.sort_by(|a, b| {
        let mx = |h: &Vec<DVec2>| h.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        mx(b).total_cmp(&mx(a))
    });
    for h in holes {
        let (mi, m) = h.iter().enumerate().max_by(|a, b| a.1.x.total_cmp(&b.1.x)).map(|(i, p)| (i, *p)).unwrap();
        // The nearest point of the outline that can be seen from it.
        let crosses = |a: DVec2, b: DVec2, poly: &[DVec2]| {
            let n = poly.len();
            (0..n).any(|i| {
                let (c, d) = (poly[i], poly[(i + 1) % n]);
                if c.distance(a) < 1e-9 || d.distance(a) < 1e-9 || c.distance(b) < 1e-9 || d.distance(b) < 1e-9 {
                    return false;
                }
                let s = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
                (s(a, b, c) > 0.0) != (s(a, b, d) > 0.0) && (s(c, d, a) > 0.0) != (s(c, d, b) > 0.0)
            })
        };
        let mut order: Vec<usize> = (0..poly.len()).collect();
        order.sort_by(|a, b| poly[*a].distance(m).total_cmp(&poly[*b].distance(m)));
        let Some(pi) = order.into_iter().find(|&i| !crosses(m, poly[i], &poly) && !crosses(m, poly[i], &h)) else { continue };
        let mut joined: Vec<DVec2> = poly[..=pi].to_vec();
        joined.extend((0..=h.len()).map(|k| h[(mi + k) % h.len()]));
        joined.push(poly[pi]);
        joined.extend_from_slice(&poly[pi + 1..]);
        poly = joined;
    }
    ear_clip(&poly)
}

/// Ear clipping of a counterclockwise polygon (it may touch itself where
/// holes were joined in).
fn ear_clip(p: &[DVec2]) -> Vec<[DVec2; 3]> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    let mut guard = 0;
    while left.len() > 3 && guard < 4 * p.len() * p.len() + 16 {
        guard += 1;
        let n = left.len();
        let side = |x: DVec2, y: DVec2, q: DVec2| (y - x).perp_dot(q - x);
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [p[left[(i + n - 1) % n]], p[left[i]], p[left[(i + 1) % n]]];
            side(a, b, c) > 1e-12
                && left.iter().map(|&q| p[q]).all(|q| q.distance(a) < 1e-9 || q.distance(b) < 1e-9 || q.distance(c) < 1e-9 || side(a, b, q) < 0.0 || side(b, c, q) < 0.0 || side(c, a, q) < 0.0)
        });
        // No ear (a bad polygon): drop a point and go on, rather than stop.
        let i = ear.unwrap_or(0);
        if ear.is_some() {
            out.push([p[left[(i + n - 1) % n]], p[left[i]], p[left[(i + 1) % n]]]);
        }
        left.remove(i);
    }
    if left.len() == 3 && side3(p[left[0]], p[left[1]], p[left[2]]) > 1e-12 {
        out.push([p[left[0]], p[left[1]], p[left[2]]]);
    }
    out
}

fn side3(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn a_square_with_a_round_hole_is_filled_around_it() {
        let sq = |x0: f64, y0: f64, x1: f64, y1: f64| vec![Seg::Line(DVec2::new(x0, y0), DVec2::new(x1, y0)), Seg::Line(DVec2::new(x1, y0), DVec2::new(x1, y1)), Seg::Line(DVec2::new(x1, y1), DVec2::new(x0, y1)), Seg::Line(DVec2::new(x0, y1), DVec2::new(x0, y0))];
        let area = |t: &[[DVec2; 3]]| t.iter().map(|[a, b, c]| (b - a).perp_dot(c - a) / 2.0).sum::<f64>();
        let plain = Region { outer: sq(0., 0., 10., 10.), holes: vec![] };
        assert!((area(&fill_triangles(&plain)) - 100.0).abs() < 1e-9);
        let holed = Region { outer: sq(0., 0., 10., 10.), holes: vec![vec![Seg::Circle { center: DVec2::new(5., 5.), radius: 2. }], sq(7., 7., 9., 9.)] };
        let circle = 64.0 / 2.0 * 4.0 * (std::f64::consts::TAU / 64.0).sin();
        let a = area(&fill_triangles(&holed));
        assert!((a - (100.0 - circle - 4.0)).abs() < 1e-6, "{a}");
    }
}
