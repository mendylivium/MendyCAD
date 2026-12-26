//! Faces as triangles. Each edge is broken up in one way for all the faces
//! that meet there, so that the triangles of a closed body close as well.

use crate::cdt::Cdt;
use crate::curve::Fine;
use crate::math::*;
use crate::surf::Surf;
use crate::topo::*;
use crate::trim::{Bay, Round, unroll};
use glam::{DVec2, DVec3};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Node {
    q: DVec2,
    /// Which point in space; several nodes may be one point.
    id: usize,
}

/// A loop for the triangulation, the face to its left.
#[derive(Clone)]
struct Ring {
    n: Vec<Node>,
    wind: DVec2,
}

impl Ring {
    fn at(&self, i: usize) -> DVec2 {
        let n = self.n.len();
        self.n[i % n].q + self.wind * (i / n) as f64
    }
}

impl Fac {
    /// The triangles of the face, kept for the next time.
    pub fn tris(&self, fine: Fine) -> Arc<Tris> {
        let dense = self.cos().map(|c| c.e.dense() as u32).sum();
        if let Some((f, d, t)) = &*self.tris.lock().unwrap() {
            if *f == fine && *d == dense {
                return t.clone();
            }
        }
        let t = Arc::new(triangulate(self, fine));
        *self.tris.lock().unwrap() = Some((fine, dense, t.clone()));
        t
    }
}

/// A loop may touch the middle of a side of another (a hole as wide as the
/// face). Such a point is moved a hair inwards in the parameters, not in
/// space: were it on the side itself, that side would be broken up there and
/// not in the face beyond.
fn apart(rings: &mut [Ring]) {
    // (One loop may touch itself as well, where it comes by a point twice.)
    let pinched: Vec<bool> = rings
        .iter()
        .map(|r| {
            let mut v: Vec<DVec2> = r.n.iter().map(|n| n.q).collect();
            v.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
            v.windows(2).any(|w| w[0].distance_squared(w[1]) < 1e-18)
        })
        .collect();
    if rings.len() < 2 && !pinched.contains(&true) {
        return;
    }
    let boxes: Vec<(DVec2, DVec2)> = rings.iter().map(|r| r.n.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |b, n| (b.0.min(n.q), b.1.max(n.q)))).collect();
    let size = boxes.iter().map(|b| (b.1 - b.0).length()).fold(0.0, f64::max);
    let eps = size * 1e-9;
    let mut moves = vec![];
    for i in 0..rings.len() {
        for j in 0..rings.len() {
            if (i == j && !pinched[i]) || rings[i].wind != DVec2::ZERO || rings[j].wind != DVec2::ZERO || boxes[i].0.cmpgt(boxes[j].1 + eps).any() || boxes[j].0.cmpgt(boxes[i].1 + eps).any() {
                continue;
            }
            for k in 0..rings[j].n.len() {
                let (a, b) = (rings[j].at(k), rings[j].at(k + 1));
                let d = b - a;
                let l = d.length();
                if l < eps {
                    continue;
                }
                let (lo, hi) = (a.min(b) - eps, a.max(b) + eps);
                for (m, n) in rings[i].n.iter().enumerate() {
                    if n.q.cmplt(lo).any() || n.q.cmpgt(hi).any() {
                        continue;
                    }
                    let t = (n.q - a).dot(d) / l;
                    if t > eps && t < l - eps && ((n.q - a).perp_dot(d) / l).abs() < eps {
                        moves.push((i, m, d.perp() / l * size * 1e-7));
                    }
                }
            }
        }
    }
    for (i, m, by) in moves {
        rings[i].n[m].q += by;
    }
}

fn step(bend: f64, chord: f64, angle: f64) -> f64 {
    if bend < 1e-12 { f64::INFINITY } else { (8.0 * chord / bend).sqrt().min(angle / bend) }
}

fn triangulate(f: &Fac, fine: Fine) -> Tris {
    let (s, mut rounds) = unroll(f, fine, true);
    let bays = Bay::all(&s, f, &rounds);
    if f.flip {
        for r in &mut rounds {
            r.pts.reverse();
            let w = r.wind;
            // It begins where it ended before.
            if w != DVec2::ZERO {
                for p in &mut r.pts {
                    p.q -= w;
                }
            }
            r.wind = -w;
        }
    }
    let mut pts: Vec<DVec3> = vec![];
    // Which edges the points are of, at first.
    let mut own: Vec<(usize, usize)> = vec![];
    let mut rings: Vec<Ring> = rounds
        .iter()
        .enumerate()
        .map(|(li, r)| {
            let mut n: Vec<Node> = vec![];
            for p in &r.pts {
                let id = if let Some(k) = n.last().filter(|k| pts[k.id] == p.p) {
                    k.id
                } else {
                    pts.push(p.p);
                    own.push((li, p.co));
                    pts.len() - 1
                };
                n.push(Node { q: p.q, id });
            }
            Ring { n, wind: r.wind }
        })
        .collect();
    let size = f.bbox().size();
    apart(&mut rings);
    let chord = if fine.relative { fine.chord * size / 3f64.sqrt() } else { fine.chord }.max(1e-6);
    let angle = fine.angle.clamp(0.02, 1.0);
    if let Surf::Plane { .. } = s {
        return finish(f, &s, &rings, pts, &own, DVec2::ONE, chord, angle, None);
    }
    // How far apart points may be in each parameter.
    let (lo, hi) = f.trim().span();
    let mut h = DVec2::INFINITY;
    let (mut most, mut long) = (DVec2::ZERO, DVec2::ZERO);
    let m = if let Surf::Sheet(_) = s { 9 } else { 4 };
    for i in 0..m {
        for j in 0..m {
            let q = lo + (hi - lo) * DVec2::new((i as f64 + 0.5) / m as f64, (j as f64 + 0.5) / m as f64);
            let (e, b) = (s.eval(q.x, q.y), s.bend(q));
            let x = |bend: f64, d: DVec3| step(bend, chord, angle) / d.length().max(1e-12);
            h = h.min(DVec2::new(x(b[0], e[1]), x(b[1], e[2])));
            most = most.max(DVec2::new(b[0], b[1]));
            long = long.max(DVec2::new(e[1].length(), e[2].length()));
        }
    }
    // Rows close together want points as close along them: a piece that
    // strays from the surface by as much as the rows are apart stands up from
    // it (small rounds along large circles).
    let row = (h * long).min((hi - lo) * long);
    let x = |bend: f64, row: f64, long: f64| if row.is_finite() { (8.0 * 0.15 * row / bend.max(1e-12)).sqrt() / long.max(1e-12) } else { f64::INFINITY };
    h = h.min(DVec2::new(x(most.x, row.y, long.x), x(most.y, row.x, long.y)));
    h.x = h.x.max((hi.x - lo.x) / 400.0);
    h.y = h.y.max((hi.y - lo.y) / 400.0);
    let mid = (lo + hi) * 0.5;
    let e = s.eval(mid.x, mid.y);
    let (lu, lv) = (e[1].length().max(1e-12), e[2].length().max(1e-12));
    if !h.x.is_finite() && !h.y.is_finite() {
        // A flat spline: square pieces.
        let l = ((hi.x - lo.x) * lu).max((hi.y - lo.y) * lv);
        h = DVec2::new(l / lu, l / lv);
    }
    if !h.y.is_finite() {
        h.y = (h.x * lu * 8.0 / lv).min((hi.y - lo.y).max(1e-9));
    }
    if !h.x.is_finite() {
        h.x = (h.y * lv * 8.0 / lu).min((hi.x - lo.x).max(1e-9));
    }
    // (No wider than the face by much: what is measured by them would come to
    // nothing. Along the lines of a cone, rounding makes them endless.)
    h = h.min((hi - lo).max(DVec2::splat(1e-9)) * 4.0);
    if !f.trim().sliver {
        close(&s, &mut rings, &mut pts, h);
    }
    // Straight lines from rim to rim need no points on the way.
    let level = |r: &Ring| r.wind != DVec2::ZERO && r.n.iter().all(|n| (n.q.y - r.n[0].q.y).abs() < 1e-7 * (hi.y - lo.y));
    if matches!(s, Surf::Cylinder { .. } | Surf::Cone { .. }) && rings.len() == 2 && rings.iter().all(level) {
        h.y = h.y.max(4.0 * (hi.y - lo.y));
    }
    if rings.iter().any(|r| r.wind != DVec2::ZERO) && !unwind(&s, &mut rings, &mut pts, h) {
        return Tris::default();
    }
    nest(&s, &mut rings);
    finish(f, &s, &rings, pts, &own, h, chord, angle, Some(&bays))
}

/// Put in what bounds the face only in its parameters: poles, and a cut
/// where it goes right round.
fn close(s: &Surf, rings: &mut Vec<Ring>, pts: &mut Vec<DVec3>, h: DVec2) {
    let (mu, mv) = (s.period_u(), s.period_v());
    // (All of a pole is one point: it is given the places of those of the loops,
    // so that a cut from one of them comes straight in.)
    let mut ring = |v: f64, sign: f64, pole: bool, round: &[f64]| {
        let m = mu.unwrap();
        let u0 = if let Surf::Sheet(x) = s { x.range()[0].0 } else { 0.0 };
        if pole && round.len() > 2 {
            pts.push(s.p(u0, v));
            let mut u: Vec<f64> = round.iter().map(|u| wrap(*u, u0, m) * sign).collect();
            u.sort_by(f64::total_cmp);
            u.dedup();
            return Ring { n: u.into_iter().map(|u| Node { q: DVec2::new(u * sign, v), id: pts.len() - 1 }).collect(), wind: DVec2::new(m * sign, 0.0) };
        }
        let n = ((m / h.x).ceil() as usize).clamp(8, 400);
        let mut r = Ring { n: vec![], wind: DVec2::new(m * sign, 0.0) };
        for i in 0..n {
            let u = u0 + sign * m * i as f64 / n as f64;
            if i == 0 || !pole {
                pts.push(s.p(u, v));
            }
            r.n.push(Node { q: DVec2::new(u, v), id: pts.len() - 1 });
        }
        r
    };
    let net: f64 = rings.iter().map(|r| r.wind.x.signum() * ((r.wind.x != 0.0) as i32 as f64)).sum();
    let (low, high) = s.ends();
    let round: Vec<f64> = rings.iter().flat_map(|r| &r.n).map(|n| n.q.x).collect();
    if mu.is_some() && net > 0.0 {
        if let Some(v) = high {
            rings.push(ring(v, -1.0, true, &round));
        }
    } else if mu.is_some() && net < 0.0 {
        if let Some(v) = low {
            rings.push(ring(v, 1.0, true, &round));
        }
    } else if mu.is_some() && rings.iter().all(|r| r.wind == DVec2::ZERO && area(r) <= 0.0) {
        if let (Some(a), Some(b)) = (low, high) {
            rings.push(ring(a, 1.0, true, &[]));
            rings.push(ring(b, -1.0, true, &[]));
        } else if let Some(m) = mv {
            // A whole ring: cut it where nothing is in the way, along one
            // parameter, or the other, or both together.
            let n = mu.unwrap();
            let free = [DVec2::new(n, 0.0), DVec2::new(0.0, m), DVec2::new(n, m), DVec2::new(n, -m)].into_iter().find_map(|w| {
                // How many turns of the cut a point is past it.
                let past = |q: DVec2| cross2(w, q) / (n * m);
                let room = 0.2 * (w.x.abs() * h.y + w.y.abs() * h.x) / (n * m);
                let ends: Vec<(f64, f64)> = rings.iter().map(|r| r.n.iter().map(|k| past(k.q)).fold((f64::INFINITY, f64::NEG_INFINITY), |b, x| (b.0.min(x), b.1.max(x)))).collect();
                (0..64).map(|i| ((i * 37 % 64) as f64 + 0.5) / 64.0).find(|c| ends.iter().all(|(a, b)| (a - room - c).floor() == (b + room - c).floor())).map(|c| (w, c))
            });
            let (w, c) = free.unwrap_or((DVec2::new(n, 0.0), 0.1));
            let d = if w.x == 0.0 { DVec2::new(-n, 0.0) } else { DVec2::new(0.0, m) };
            // (`d` is one turn past it.)
            let from = d * c;
            let k = ((w.abs() / h).max_element().ceil() as usize).clamp(8, 400);
            let mut a = Ring { n: vec![], wind: w };
            for i in 0..k {
                let q = from + w * (i as f64 / k as f64);
                pts.push(s.p(q.x, q.y));
                a.n.push(Node { q, id: pts.len() - 1 });
            }
            let b = Ring { n: (0..k).map(|i| Node { q: a.at(k - i) + d, id: a.n[(k - i) % k].id }).collect(), wind: -w };
            rings.push(a);
            rings.push(b);
        }
    }
}

fn area(r: &Ring) -> f64 {
    (0..r.n.len()).map(|i| cross2(r.at(i) - r.n[0].q, r.at(i + 1) - r.n[0].q)).sum()
}

fn crosses(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let o = crate::cdt::orient;
    let (x, y) = (o(a, b, c), o(a, b, d));
    let (z, w) = (o(c, d, a), o(c, d, b));
    x * y <= 0.0 && z * w <= 0.0 && !(x == 0.0 && y == 0.0 && z == 0.0 && w == 0.0 && {
        let e = b - a;
        let (p, q) = ((c - a).dot(e), (d - a).dot(e));
        p.max(q) < 0.0 || p.min(q) > e.length_squared()
    })
}

fn flat_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0))
}

/// A way across the face between points of two rings: their places, and by
/// how much the second is moved to be there.
fn bridge(s: &Surf, rings: &[Ring], a: usize, b: usize, h: DVec2) -> Option<(usize, usize, DVec2, f64)> {
    let (mu, mv) = (s.period_u(), s.period_v());
    let (ra, rb) = (&rings[a], &rings[b]);
    let mut c: Vec<(f64, usize, usize, DVec2)> = vec![];
    // A ring that goes round across the other way is met once in each turn.
    let up = mv.is_some() && ra.wind != DVec2::ZERO && rb.wind != DVec2::ZERO;
    for i in 0..ra.n.len() {
        let p = ra.n[i].q;
        for j in 0..rb.n.len() {
            let q = rb.n[j].q;
            let mut d = DVec2::new(mu.map_or(0.0, |m| near(q.x, p.x, m) - q.x), mv.map_or(0.0, |m| near(q.y, p.y, m) - q.y));
            if up {
                // Beyond the first, on its left side.
                let left = DVec2::new(-ra.wind.y, ra.wind.x);
                if (q + d - p).dot(left) <= 1e-12 {
                    d += DVec2::new(mu.map_or(0.0, |m| if left.x != 0.0 { m * left.x.signum() } else { 0.0 }), mv.map_or(0.0, |m| if left.y != 0.0 { m * left.y.signum() } else { 0.0 }));
                }
            }
            c.push((((q + d - p) / h).length_squared(), i, j, d));
        }
    }
    c.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut tries = 0;
    'next: for (l, i, j, d) in c {
        let (p, q) = (ra.n[i].q, rb.n[j].q + d);
        if l < 1e-18 {
            return None;
        }
        let left = |r: &Ring, i: usize, to: DVec2| {
            let n = r.n.len();
            let x = r.at(i + n);
            let (din, dout, v) = (x - r.at(i + n - 1), r.at(i + n + 1) - x, to);
            let (a, b) = (cross2(din, v), cross2(dout, v));
            if cross2(din, dout) >= 0.0 { a > 0.0 && b > 0.0 } else { a > 0.0 || b > 0.0 }
        };
        if !left(ra, i, q - p) || !left(rb, j, p - q) {
            continue;
        }
        tries += 1;
        if tries > 400 {
            return None;
        }
        for (k, r) in rings.iter().enumerate() {
            let n = r.n.len();
            for e in 0..n {
                let (x, y) = (r.at(e), r.at(e + 1));
                let m = (x + y) * 0.5;
                let c = (p + q) * 0.5;
                let base = DVec2::new(mu.map_or(0.0, |m2| near(m.x, c.x, m2) - m.x), mv.map_or(0.0, |m2| near(m.y, c.y, m2) - m.y));
                for (du, dv) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if (du != 0 && mu.is_none()) || (dv != 0 && mv.is_none()) {
                        continue;
                    }
                    let o = base + DVec2::new(du as f64 * mu.unwrap_or(0.0), dv as f64 * mv.unwrap_or(0.0));
                    let (x, y) = (x + o, y + o);
                    let same = |z: DVec2, w: DVec2| (z - w).abs().max_element() < 1e-11;
                    // (Of the two sides of a cut one lies on the other.)
                    if (k == a || k == b || r.wind != DVec2::ZERO) && (same(x, p) || same(y, p) || same(x, q) || same(y, q)) {
                        continue;
                    }
                    // (Along an edge, rounding says it is beside it.)
                    if crosses(p, q, x, y) || flat_dist(x / h, p / h, q / h) < 1e-7 {
                        continue 'next;
                    }
                }
            }
        }
        return Some((i, j, d, l.sqrt()));
    }
    None
}

/// Two rings that go round the surface are cut open and joined into one that
/// does not, through holes on the way if need be.
fn unwind(s: &Surf, rings: &mut Vec<Ring>, pts: &mut Vec<DVec3>, h: DVec2) -> bool {
    let w: Vec<usize> = (0..rings.len()).filter(|i| rings[*i].wind != DVec2::ZERO).collect();
    let [a, b] = w[..] else { return false };
    if (rings[a].wind + rings[b].wind).length() > 1e-9 {
        return false;
    }
    // The first is the one with the face toward larger v (its wind to +u).
    let (a, b) = if rings[a].wind.x > 0.0 || (rings[a].wind.x == 0.0 && rings[a].wind.y > 0.0) { (a, b) } else { (b, a) };
    let wind = rings[a].wind;
    type Step = (usize, usize, usize, usize, DVec2);
    let mut path: Vec<Step> = vec![];
    if let Some((i, j, d, _)) = bridge(s, rings, a, b, h) {
        path.push((a, b, i, j, d));
    } else {
        // Shortest way from ring to ring.
        let n = rings.len();
        let mut dist = vec![f64::INFINITY; n];
        let mut prev: Vec<Option<Step>> = vec![None; n];
        let mut done = vec![false; n];
        dist[a] = 0.0;
        while let Some(x) = (0..n).filter(|i| !done[*i] && dist[*i].is_finite()).min_by(|i, j| dist[*i].total_cmp(&dist[*j])) {
            done[x] = true;
            if x == b {
                break;
            }
            for y in 0..n {
                if !done[y] {
                    if let Some((i, j, d, l)) = bridge(s, rings, x, y, h) {
                        if dist[x] + l < dist[y] {
                            dist[y] = dist[x] + l;
                            prev[y] = Some((x, y, i, j, d));
                        }
                    }
                }
            }
        }
        let mut x = b;
        while x != a {
            let Some(p) = prev[x] else { return false };
            path.push(p);
            x = p.0;
        }
        path.reverse();
    }
    let mut out: Vec<Node> = vec![];
    let i0 = path[0].2;
    let ra = rings[a].clone();
    out.extend((0..=ra.n.len()).map(|k| Node { q: ra.at(i0 + k), id: ra.n[(i0 + k) % ra.n.len()].id }));
    // Across, with points on the way, kept for the way back.
    let mut at = DVec2::ZERO;
    let mut ways: Vec<(Vec<Node>, DVec2)> = vec![];
    for (k, (x, y, i, j, d)) in path.iter().enumerate() {
        let (p, q) = (rings[*x].n[*i].q + at, rings[*y].n[*j].q + at + *d);
        let l = ((q - p) / h).length();
        let m = (l - 1e-6).ceil().clamp(1.0, 400.0) as usize;
        let way: Vec<Node> = (1..m)
            .map(|i| {
                let q = p + (q - p) * i as f64 / m as f64;
                pts.push(s.at(q));
                Node { q, id: pts.len() - 1 }
            })
            .collect();
        out.extend(way.iter().map(|n| Node { q: n.q + wind, id: n.id }));
        at += *d;
        ways.push((way, at));
        let r = &rings[*y];
        let n = r.n.len();
        if *y == b {
            out.extend((0..=n).map(|e| Node { q: r.at(j + e) + at + wind, id: r.n[(j + e) % n].id }));
        } else {
            let i2 = path[k + 1].2;
            let m = (i2 + n - j) % n;
            out.extend((0..=m).map(|e| Node { q: r.n[(j + e) % n].q + at + wind, id: r.n[(j + e) % n].id }));
        }
    }
    for k in (0..path.len()).rev() {
        out.extend(ways[k].0.iter().rev());
        if k > 0 {
            let r = &rings[path[k].0];
            let n = r.n.len();
            let (i2, j) = (path[k].2, path[k - 1].3);
            let m = (j + n - i2) % n;
            let m = if m == 0 { n } else { m };
            out.extend((0..=m).map(|e| Node { q: r.n[(i2 + e) % n].q + ways[k - 1].1, id: r.n[(i2 + e) % n].id }));
        }
    }
    // Back at the first point: it is there already.
    let used: Vec<usize> = path.iter().flat_map(|p| [p.0, p.1]).collect();
    let mut k = 0;
    rings.retain(|_| {
        k += 1;
        !used.contains(&(k - 1))
    });
    rings.insert(0, Ring { n: out, wind: DVec2::ZERO });
    true
}

/// Move the holes by whole periods to where the outer ring is.
fn nest(s: &Surf, rings: &mut [Ring]) {
    let (mu, mv) = (s.period_u(), s.period_v());
    if (mu.is_none() && mv.is_none()) || rings.len() < 2 {
        return;
    }
    let o = (0..rings.len()).max_by(|a, b| area(&rings[*a]).total_cmp(&area(&rings[*b]))).unwrap();
    let outer = rings[o].clone();
    let within = |p: DVec2| {
        let n = outer.n.len();
        (0..n).filter(|i| {
            let (a, b) = (outer.n[*i].q, outer.n[(i + 1) % n].q);
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
        }).count() % 2 == 1
    };
    for (i, r) in rings.iter_mut().enumerate() {
        if i == o {
            continue;
        }
        let p = r.n.iter().fold(DVec2::ZERO, |s, n| s + n.q) / r.n.len() as f64;
        let mut best = None;
        for a in -3..=3 {
            for b in -3..=3 {
                let d = DVec2::new(a as f64 * mu.unwrap_or(0.0), b as f64 * mv.unwrap_or(0.0));
                if best.is_none() && within(p + d) && within(r.n[0].q + d) {
                    best = Some(d);
                }
            }
        }
        if let Some(d) = best {
            for n in &mut r.n {
                n.q += d;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(f: &Fac, s: &Surf, rings: &[Ring], mut pts: Vec<DVec3>, own: &[(usize, usize)], h: DVec2, chord: f64, angle: f64, bays: Option<&[Bay]>) -> Tris {
    let curved = bays.is_some();
    // Beyond the edges, though not beyond the straight pieces of them.
    let beyond = |q: DVec2| bays.is_some_and(|b| b.iter().any(|b| b.holds(s, q)));
    // A cone that comes near its tip is laid out flat instead. (Not a slender
    // one, which bends much more across than its length shows.)
    let mut tip = None;
    if let Surf::Cone { r, k, .. } = s {
        let (mut lo, mut hi, mut a, mut b) = (f64::INFINITY, 0f64, f64::INFINITY, f64::NEG_INFINITY);
        for n in rings.iter().flat_map(|r| &r.n) {
            let q = r + k * n.q.y;
            (lo, hi, a, b) = (lo.min(q), hi.max(q), a.min(n.q.x), b.max(n.q.x));
        }
        if lo < k.abs().min(0.3) * hi {
            // (One nearly flat fills the whole turn: a little less of it, or
            // its two sides could lie over each other.)
            let l = (1.0 + k * k).sqrt();
            tip = Some((*r, *k, l, 0.5 * (a + b), (k.abs() / l).min(6.0 / (b - a)) * k.signum()));
        }
    }
    // So is a dome of a ring that goes over its axis, about the point there:
    // which of the two, how wide the tube, the middle, how much of a turn.
    let mut dome = None;
    if let (Some(w), Surf::Torus { t, .. }) = (s.waist(), s) {
        let q = || rings.iter().flat_map(|r| &r.n).map(|n| n.q);
        let (a, b) = q().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.x), b.max(q.x)));
        let far = |side: f64| q().map(|q| w - side * q.y).fold((f64::INFINITY, 0f64), |(a, b), d| (a.min(d), b.max(d)));
        dome = [-1.0, 1.0].into_iter().find(|side| far(*side).0 < 0.3 * far(*side).1 && far(-*side).0 > 0.1 * w.min(1.0)).map(|side| (side * w, *t, 0.5 * (a + b), (6.0 / (b - a)).min(1.0)));
    }
    // (The point in the middle is one, not some a rounding apart.)
    let still = |d: f64| if d.abs() < 1e-10 { 0.0 } else { d };
    let there = |q: DVec2| match tip {
        None => match dome {
            None => q / h,
            Some((w, t, m, k)) => DVec2::from_angle((q.x - m) * k * w.signum()) * still((w - q.y).abs() * t),
        },
        Some((r, k, l, m, turn)) => DVec2::from_angle(-(q.x - m) * turn) * still((r + k * q.y) / k.abs() * l),
    };
    let back = |p: DVec2| match tip {
        None => match dome {
            None => p * h,
            Some((w, t, m, k)) => DVec2::new(p.to_angle() * w.signum() / k + m, w - w.signum() * p.length() / t),
        },
        Some((r, k, l, m, turn)) => DVec2::new(-p.to_angle() / turn + m, (p.length() / l * k.abs() - r) / k),
    };
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for n in rings.iter().flat_map(|r| &r.n) {
        (lo, hi) = (lo.min(there(n.q)), hi.max(there(n.q)));
    }
    if !(hi - lo).is_finite() {
        return Tris::default();
    }
    let mut c = Cdt::new(lo, hi);
    let mut ids: Vec<usize> = vec![usize::MAX; 3];
    let set = |c: &mut Cdt, ids: &mut Vec<usize>, n: &Node| {
        let k = c.add(there(n.q));
        if ids.len() < c.p.len() {
            ids.push(n.id);
        }
        k
    };
    let mut lines = vec![];
    for r in rings {
        let k: Vec<usize> = r.n.iter().map(|n| set(&mut c, &mut ids, n)).collect();
        lines.extend((0..k.len()).map(|i| (k[i], k[(i + 1) % k.len()])));
    }
    let bad: Vec<usize> = (0..lines.len()).filter(|i| !c.fix(lines[*i].0, lines[*i].1)).collect();
    let mut crossed: Vec<E> = vec![];
    let mut open = false;
    if !bad.is_empty() {
        open = true;
        let mut p = c.p.clone();
        for (a, b) in across(&p, &lines, &bad).into_iter().flat_map(|i| [lines[i]]) {
            for e in [a, b].iter().filter_map(|i| own.get(ids[*i])).map(|o| &f.loops[o.0][o.1].e) {
                if !crossed.iter().any(|c| Arc::ptr_eq(c, e)) {
                    crossed.push(e.clone());
                }
            }
        }
        untangle(&mut p, &lines, bad);
        let mut d = Cdt::new(lo, hi);
        // (Every point has to be one still.)
        if (3..p.len()).all(|i| d.add(p[i]) == i) {
            c = d;
            open = lines.iter().filter(|(a, b)| !c.fix(*a, *b)).count() > 0;
        }
    }
    // Is a piece of the rim still missing, what is within cannot be had by
    // going from one triangle to the next: each is asked for itself.
    let within_rim = |c: &Cdt| -> Vec<bool> {
        if !open {
            return c.inside();
        }
        let in_rim = |m: DVec2| {
            let over = |(a, b): &&(usize, usize)| {
                let (a, b) = (c.p[*a], c.p[*b]);
                (a.y > m.y) != (b.y > m.y) && m.x < a.x + (b.x - a.x) * (m.y - a.y) / (b.y - a.y)
            };
            lines.iter().filter(over).count() % 2 == 1
        };
        c.t.iter().map(|v| v.iter().all(|i| *i >= 3) && in_rim((c.p[v[0]] + c.p[v[1]] + c.p[v[2]]) / 3.0)).collect()
    };
    if curved {
        c.within = within_rim(&c);
        // Rows of points within, each half a step off the last.
        let d = hi - lo;
        let plain = rings.len() == 1 && rings[0].n.len() < 4096;
        let (nu, nv) = ((d.x - 1e-6).ceil().max(1.0) as usize, (d.y - 1e-6).ceil().max(1.0) as usize);
        // Square across its lines it needs none: they run from rim to rim.
        let square = rings.len() == 1 && matches!(s, Surf::Cylinder { .. } | Surf::Cone { .. }) && rings[0].n.iter().all(|n| { let y = there(n.q).y; (y - lo.y).min(hi.y - y) < 1e-7 * d.y });
        if !square && tip.is_none() && dome.is_none() && nu * nv < 200_000 && (nu > 1 || nv > 1) {
            let g = DVec2::new(d.x / nu as f64, d.y / nv as f64);
            let mut add = vec![];
            for j in 1..nv.max(1) {
                for i in 0..=nu {
                    let q = lo + DVec2::new((i as f64 + if j % 2 == 0 { 0.5 } else { 0.0 }) * g.x, j as f64 * g.y);
                    if q.x > lo.x && q.x < hi.x {
                        add.push(q);
                    }
                }
            }
            if nv == 1 && !plain {
                add.extend((1..nu).map(|i| lo + DVec2::new(i as f64 * g.x, 0.5 * d.y)));
            }
            // Not too near the rim.
            let cell = 1.0;
            let mut near: crate::hash::HashMap<(i64, i64), Vec<(DVec2, DVec2)>> = Default::default();
            for (a, b) in &lines {
                let (p, q) = (c.p[*a], c.p[*b]);
                let (x0, x1) = ((p.x.min(q.x) / cell).floor() as i64 - 1, (p.x.max(q.x) / cell).floor() as i64 + 1);
                let (y0, y1) = ((p.y.min(q.y) / cell).floor() as i64 - 1, (p.y.max(q.y) / cell).floor() as i64 + 1);
                if (x1 - x0) * (y1 - y0) > 100_000 {
                    continue;
                }
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        near.entry((x, y)).or_default().push((p, q));
                    }
                }
            }
            for q in add {
                let k = ((q.x / cell).floor() as i64, (q.y / cell).floor() as i64);
                let free = near.get(&k).is_none_or(|v| {
                    v.iter().all(|(a, b)| {
                        let e = *b - *a;
                        let t = ((q - *a).dot(e) / e.length_squared().max(1e-300)).clamp(0.0, 1.0);
                        (*a + e * t).distance(q) > 0.45
                    })
                });
                if free && within(rings, h, q) && !beyond(q * h) {
                    let n = c.p.len();
                    if c.add(q) == n {
                        pts.push(s.at(q * h));
                        ids.push(pts.len() - 1);
                    }
                }
            }
        }
        // Then wherever a triangle still strays from the surface.
        let waist = s.waist();
        // (A dome has no rows of points that bring it nearer already.)
        let loose = if dome.is_some() { 1.0 } else { 2.5 };
        let mut look: Vec<usize> = (0..c.t.len()).collect();
        let mut seen = vec![0u8; c.t.len()];
        for round in 1..=40 {
            let mut add = vec![];
            // (After the first time only those that have changed.)
            seen.resize(c.t.len(), 0);
            for t in &look {
                seen[*t] = round;
            }
            for &t in &look {
                let v = &c.t[t];
                if !c.within[t] {
                    continue;
                }
                for i in 0..3 {
                    let (a, b) = (v[(i + 1) % 3], v[(i + 2) % 3]);
                    let o = c.across(t, i);
                    if o < t && seen[o] == round || ids[a] == ids[b] || c.is_fixed(a, b) {
                        continue;
                    }
                    let pm = (c.p[a] + c.p[b]) * 0.5;
                    let (mut qa, mut qb) = (back(c.p[a]), back(c.p[b]));
                    let l = pts[ids[a]].distance(pts[ids[b]]);
                    if l < 1e-4 {
                        continue;
                    }
                    let m = s.at(back(pm));
                    if beyond(back(pm)) {
                        continue;
                    }
                    if let Some(w) = waist {
                        // From a point on the axis it goes straight out,
                        // whatever angle stands there for that point.
                        if qa.y.abs() > w - 1e-9 {
                            qa.x = qb.x;
                        } else if qb.y.abs() > w - 1e-9 {
                            qb.x = qa.x;
                        }
                        let n = s.at((qa + qb) * 0.5);
                        if n.distance((pts[ids[a]] + pts[ids[b]]) * 0.5) <= chord * loose && qa.x == qb.x {
                            continue;
                        }
                    }
                    if m.distance((pts[ids[a]] + pts[ids[b]]) * 0.5) > chord * loose || (s.normal(qa.x, qa.y).angle_between(s.normal(qb.x, qb.y)) > angle * 2.0 && m.distance((pts[ids[a]] + pts[ids[b]]) * 0.5) > chord * 0.2) {
                        add.push((pm, m, t));
                    }
                }
            }
            if add.is_empty() || c.p.len() + add.len() > 60_000 {
                break;
            }
            c.touched.clear();
            for (q, m, t) in add {
                let n = c.p.len();
                if c.add_near(q, t) == n {
                    pts.push(m);
                    ids.push(pts.len() - 1);
                }
            }
            look = std::mem::take(&mut c.touched);
            look.sort_unstable();
            look.dedup();
            if open {
                // (Where a piece of the rim is missing a turned edge may join
                // what is within to what is not.)
                c.within = within_rim(&c);
                look = (0..c.t.len()).collect();
            }
        }
    }
    let inside = within_rim(&c);
    let mut out = Tris { crossed, ..Tris::default() };
    let mut at: Vec<u32> = vec![u32::MAX; pts.len()];
    // At a pole every triangle has a normal of its own.
    for (t, v) in c.t.iter().enumerate() {
        if !inside[t] || v.iter().any(|i| *i < 3) {
            continue;
        }
        let id = v.map(|i| ids[i]);
        if id[0] == id[1] || id[1] == id[2] || id[0] == id[2] {
            continue;
        }
        let mut k = [0u32; 3];
        for i in 0..3 {
            let at_waist = || s.waist().is_some_and(|w| back(c.p[v[i]]).y.abs() > w - 1e-9);
            if (tip.is_some() && c.p[v[i]].length_squared() < 1e-18) || at_waist() {
                let q = back((c.p[v[(i + 1) % 3]] + c.p[v[(i + 2) % 3]]) * 0.5);
                let n = s.normal(q.x, q.y);
                k[i] = out.p.len() as u32;
                out.p.push(pts[id[i]]);
                out.n.push(if f.flip { -n } else { n });
                continue;
            }
            if at[id[i]] == u32::MAX {
                at[id[i]] = out.p.len() as u32;
                out.p.push(pts[id[i]]);
                let q = back(c.p[v[i]]);
                let n = s.normal(q.x, q.y);
                out.n.push(if f.flip { -n } else { n });
            }
            k[i] = at[id[i]];
        }
        if f.flip {
            k.swap(1, 2);
        }
        out.t.push(k);
    }
    if curved {
        turn_over(&mut out);
    }
    let (mut all, mut steep) = (0.0, 0.0);
    for k in &out.t {
        let (a, w) = lies(&out, *k);
        all += a;
        if w < 0.6 {
            steep += a;
        }
    }
    // Triangles that stand up from the surface: the rim's straight pieces
    // stray from it by as much as the face is wide there (a small round along
    // a large circle).
    if curved && steep > 0.02 * all {
        for c in f.cos().filter(|c| !matches!(c.e.c, crate::curve::Curve::Line { .. })) {
            if !out.crossed.iter().any(|x| Arc::ptr_eq(x, &c.e)) {
                out.crossed.push(c.e.clone());
            }
        }
    }
    out
}

/// Twice the area of a triangle, and how well it lies along its surface (the
/// cosine).
fn lies(t: &Tris, k: [u32; 3]) -> (f64, f64) {
    let ([a, b, c], x) = (k.map(|i| t.p[i as usize]), k.iter().map(|i| t.n[*i as usize]).sum::<DVec3>());
    let n = (b - a).cross(c - a);
    let l = n.length();
    (l, if l > 0.0 { n.dot(x) / (l * x.length().max(1e-300)) } else { -1.0 })
}

/// Long thin triangles of a bent face may come to lie across it or even with
/// their back up: three points nearly in line. Each such one goes together
/// with the one beside it, and the two are cut apart the other way, where that
/// is better.
fn turn_over(out: &mut Tris) {
    let bad = |out: &Tris, k| lies(out, k).1 < 0.3;
    let mut look: Vec<usize> = (0..out.t.len()).filter(|i| bad(out, out.t[*i])).collect();
    if look.is_empty() {
        return;
    }
    let mut of: crate::hash::HashMap<(u32, u32), usize> = Default::default();
    for (i, k) in out.t.iter().enumerate() {
        (0..3).for_each(|j| { of.insert((k[j], k[(j + 1) % 3]), i); });
    }
    for _ in 0..6 {
        let mut again = vec![];
        for t in look {
            let k = out.t[t];
            let w = lies(out, k).1;
            if w >= 0.3 {
                continue;
            }
            // Which of its sides to turn: how good, beside which, the two new, where.
            type Turn = (f64, usize, [[u32; 3]; 2], (u32, u32));
            let mut best: Option<Turn> = None;
            for j in 0..3 {
                let (c, a, b) = (k[j], k[(j + 1) % 3], k[(j + 2) % 3]);
                let Some(&u) = of.get(&(b, a)) else { continue };
                let Some(d) = out.t[u].iter().copied().find(|x| *x != a && *x != b) else { continue };
                if c == d || of.contains_key(&(c, d)) || of.contains_key(&(d, c)) {
                    continue;
                }
                let new = [[c, a, d], [c, d, b]];
                let (x, was) = (lies(out, new[0]).1.min(lies(out, new[1]).1), w.min(lies(out, out.t[u]).1));
                if x > was + 1e-3 && best.as_ref().is_none_or(|(y, ..)| x > *y) {
                    best = Some((x, u, new, (a, b)));
                }
            }
            let Some((x, u, new, (a, b))) = best else { continue };
            of.remove(&(a, b));
            of.remove(&(b, a));
            for (i, k) in [(t, new[0]), (u, new[1])] {
                out.t[i] = k;
                (0..3).for_each(|j| { of.insert((k[j], k[(j + 1) % 3]), i); });
            }
            if x < 0.3 {
                again.extend([t, u]);
            }
        }
        if again.is_empty() {
            break;
        }
        look = again;
    }
}

/// The lines that could not be had and go across others, and those.
fn across(p: &[DVec2], lines: &[(usize, usize)], bad: &[usize]) -> Vec<usize> {
    let o = crate::cdt::orient;
    let mut out = vec![];
    for i in bad {
        let (a, b) = lines[*i];
        let at = out.len();
        out.extend((0..lines.len()).filter(|j| {
            let (x, y) = lines[*j];
            // (Two that run along each other cross where their edges touch:
            // shorter pieces do not part them.)
            let (u, w) = ((p[b] - p[a]).normalize_or_zero(), (p[y] - p[x]).normalize_or_zero());
            o(p[a], p[b], p[x]) * o(p[a], p[b], p[y]) < 0.0 && o(p[x], p[y], p[a]) * o(p[x], p[y], p[b]) < 0.0 && u.perp_dot(w).abs() > 0.03
        }));
        if out.len() > at {
            out.push(*i);
        }
    }
    out
}

/// Where two edges touch, or come very near each other, the straight pieces
/// they are made of may cross though the edges do not. The points past the
/// other edge are brought back, a hair within it: in the plane of the
/// triangulation only, not in space. `lines` have the face to their left.
fn untangle(p: &mut [DVec2], lines: &[(usize, usize)], bad: Vec<usize>) {
    let o = crate::cdt::orient;
    let mut of: crate::hash::HashMap<usize, Vec<usize>> = Default::default();
    for (i, (a, b)) in lines.iter().enumerate() {
        of.entry(*a).or_default().push(i);
        of.entry(*b).or_default().push(i);
    }
    let mut look = bad;
    for _ in 0..4000 {
        let Some(i) = look.pop() else { return };
        let (a, b) = lines[i];
        if a == b {
            continue;
        }
        // The least move of those that help.
        let mut best: Option<(f64, usize, DVec2)> = None;
        let (lo, hi) = (p[a].min(p[b]), p[a].max(p[b]));
        for &(x, y) in lines {
            if x == y || [x, y].iter().any(|v| *v == a || *v == b) || p[x].max(p[y]).cmplt(lo).any() || p[x].min(p[y]).cmpgt(hi).any() {
                continue;
            }
            let (sx, sy, sa, sb) = (o(p[a], p[b], p[x]), o(p[a], p[b], p[y]), o(p[x], p[y], p[a]), o(p[x], p[y], p[b]));
            if sx * sy >= 0.0 || sa * sb >= 0.0 {
                continue;
            }
            for (v, side, (s, t)) in [(x, sx, (a, b)), (y, sy, (a, b)), (a, sa, (x, y)), (b, sb, (x, y))] {
                let e = p[t] - p[s];
                let l = e.length();
                let along = (p[v] - p[s]).dot(e) / l;
                if side >= 0.0 || along <= 0.0 || along >= l {
                    continue;
                }
                let to = p[s] + e * (along / l) + e.perp() / l * (1e-7 * (1.0 + l));
                let d = to.distance(p[v]);
                if d < 0.4 * l && best.is_none_or(|b| d < b.0) {
                    best = Some((d, v, to));
                }
            }
        }
        if let Some((_, v, to)) = best {
            p[v] = to;
            look.push(i);
            look.extend(&of[&v]);
        }
    }
}

fn within(rings: &[Ring], h: DVec2, p: DVec2) -> bool {
    let mut n = 0;
    for r in rings {
        for i in 0..r.n.len() {
            let (a, b) = (r.n[i].q / h, r.n[(i + 1) % r.n.len()].q / h);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                n += 1;
            }
        }
    }
    n % 2 == 1
}

impl crate::trim::Trim {
    pub fn rounds(&self) -> &[Round] {
        &self.rounds
    }
}
