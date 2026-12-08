//! Offset of any outline, however it overlaps itself or others, and the outer
//! silhouette of several of them: what lies at a distance from the shapes.

use crate::sketch::{Constraint, EntityId, EntityKind, PointId, Sketch};
use crate::{profile::point_in_poly, DVec2};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// What to offset. Closed loops enclose material, loops inside them are
/// holes; an open path is a line without a width.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub loops: Vec<Vec<DVec2>>,
    pub open: Vec<Vec<DVec2>>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Out,
    In,
}

/// A part of an outline. An arc goes `sweep` radians from angle `from`.
#[derive(Clone, Copy, Debug)]
pub enum Piece {
    Line(DVec2, DVec2),
    Arc { center: DVec2, radius: f64, from: f64, sweep: f64 },
}

/// Ends closer than this are one point.
const JOIN: f64 = 1e-5;
/// On a curve.
const ON: f64 = 1e-7;

impl Piece {
    /// The point at `t`, from 0 to 1.
    pub fn at(&self, t: f64) -> DVec2 {
        match *self {
            Piece::Line(a, b) => a + (b - a) * t,
            Piece::Arc { center, radius, from, sweep } => center + DVec2::from_angle(from + sweep * t) * radius,
        }
    }

    fn part(&self, t: f64, u: f64) -> Piece {
        match *self {
            Piece::Line(..) => Piece::Line(self.at(t), self.at(u)),
            Piece::Arc { center, radius, from, sweep } => Piece::Arc { center, radius, from: from + sweep * t, sweep: sweep * (u - t) },
        }
    }

    /// Where `p`, which is on the curve, is along it; None beyond its ends.
    fn along(&self, p: DVec2) -> Option<f64> {
        let (t, slack) = match *self {
            Piece::Line(a, b) => ((p - a).dot(b - a) / (b - a).length_squared(), ON / a.distance(b)),
            Piece::Arc { center, radius, from, sweep } => {
                let mut x = ((p - center).to_angle() - from).rem_euclid(TAU);
                if x > sweep + (TAU - sweep) / 2.0 {
                    x -= TAU;
                }
                (x / sweep, ON / (radius * sweep))
            }
        };
        (t > -slack && t < 1.0 + slack).then(|| t.clamp(0.0, 1.0))
    }

    /// Is it on the endless curve?
    fn has(&self, p: DVec2) -> bool {
        match *self {
            Piece::Line(a, b) => ((b - a).normalize_or_zero().perp_dot(p - a)).abs() < ON,
            Piece::Arc { center, radius, .. } => (p.distance(center) - radius).abs() < ON,
        }
    }

    fn dir(&self, t: f64) -> DVec2 {
        match *self {
            Piece::Line(a, b) => (b - a).normalize_or_zero(),
            Piece::Arc { from, sweep, .. } => DVec2::from_angle(from + sweep * t).perp() * sweep.signum(),
        }
    }

    fn bounds(&self) -> (DVec2, DVec2) {
        match *self {
            Piece::Line(a, b) => (a.min(b), a.max(b)),
            Piece::Arc { center, radius, .. } => (center - DVec2::splat(radius), center + DVec2::splat(radius)),
        }
    }

    fn line_of(&self) -> Vec<DVec2> {
        let n = match *self {
            Piece::Line(..) => 4,
            Piece::Arc { sweep, .. } => ((sweep.abs() / 0.08).ceil() as usize).max(2),
        };
        (0..=n).map(|i| self.at(i as f64 / n as f64)).collect()
    }
}

/// Where the endless curves meet.
fn meet(a: &Piece, b: &Piece) -> Vec<DVec2> {
    match (*a, *b) {
        (Piece::Line(p, q), Piece::Line(r, s)) => {
            let (d, e) = (q - p, s - r);
            let den = d.perp_dot(e);
            if den.abs() < 1e-12 * d.length() * e.length() { vec![] } else { vec![p + d * ((r - p).perp_dot(e) / den)] }
        }
        (Piece::Line(p, q), Piece::Arc { center, radius, .. }) | (Piece::Arc { center, radius, .. }, Piece::Line(p, q)) => {
            let d = (q - p).normalize_or_zero();
            let foot = p + d * d.dot(center - p);
            let h = radius * radius - foot.distance_squared(center);
            if h < -ON * radius { vec![] } else { [-1.0, 1.0].map(|s| foot + d * (h.max(0.0).sqrt() * s)).to_vec() }
        }
        (Piece::Arc { center: c, radius: r, .. }, Piece::Arc { center: k, radius: s, .. }) => {
            let d = c.distance(k);
            if d < 1e-9 || d > r + s + ON {
                return vec![];
            }
            let x = (d * d + r * r - s * s) / (2.0 * d);
            let h = r * r - x * x;
            if h < -ON * r {
                return vec![];
            }
            let u = (k - c) / d;
            [-1.0, 1.0].map(|g| c + u * x + u.perp() * (h.max(0.0).sqrt() * g)).to_vec()
        }
    }
}

fn to_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0))
}

/// Without repeated points and points along a line.
fn clean(line: &[DVec2], closed: bool) -> Vec<DVec2> {
    let mut v: Vec<DVec2> = vec![];
    for p in line {
        if v.last().is_none_or(|l| l.distance(*p) > JOIN) {
            v.push(*p);
        }
    }
    while closed && v.len() > 1 && v[0].distance(v[v.len() - 1]) <= JOIN {
        v.pop();
    }
    let mut i = 0;
    while v.len() > 2 && i < v.len() {
        let n = v.len();
        if closed || (i > 0 && i + 1 < n) {
            let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
            if a.distance(c) > JOIN && to_segment(b, a, c) < ON {
                v.remove(i);
                continue;
            }
        }
        i += 1;
    }
    v
}

/// Every curve that the result may be made of: along each edge on both sides,
/// and around each corner. The shape is on the left of all of them.
fn raw(shapes: &[Shape], d: f64) -> (Vec<Piece>, Vec<(DVec2, DVec2)>) {
    let (mut out, mut edges) = (vec![], vec![]);
    let mut arc = |c: DVec2, n0: DVec2, sweep: f64| {
        if sweep > 1e-9 {
            out.push(Piece::Arc { center: c, radius: d, from: n0.to_angle(), sweep });
        }
    };
    let mut both = vec![];
    for (line, closed) in shapes.iter().flat_map(|s| s.loops.iter().map(|l| (l, true)).chain(s.open.iter().map(|l| (l, false)))) {
        let v = clean(line, closed);
        let n = v.len();
        if n < 2 {
            continue;
        }
        let segs: Vec<(DVec2, DVec2)> = (0..if closed { n } else { n - 1 }).map(|i| (v[i], v[(i + 1) % n])).collect();
        for (a, b) in &segs {
            // The right side of the direction of travel.
            let off = -(*b - *a).normalize().perp() * d;
            both.push(Piece::Line(*a + off, *b + off));
            both.push(Piece::Line(*b - off, *a - off));
        }
        let m = segs.len();
        for i in 0..if closed { m } else { m - 1 } {
            let (p, q) = (segs[i], segs[(i + 1) % m]);
            let (u, w) = ((p.1 - p.0).normalize(), (q.1 - q.0).normalize());
            let turn = u.angle_to(w);
            if turn > 0.0 {
                arc(p.1, -u.perp(), turn);
            } else {
                arc(p.1, w.perp(), -turn);
            }
        }
        if !closed {
            let (u, w) = ((segs[0].1 - segs[0].0).normalize(), (segs[m - 1].1 - segs[m - 1].0).normalize());
            arc(segs[0].0, u.perp(), PI);
            arc(segs[m - 1].1, -w.perp(), PI);
        }
        edges.extend(segs);
    }
    out.extend(both);
    (out, edges)
}

/// Is it in the material?
fn inside(shapes: &[Shape], p: DVec2) -> bool {
    shapes.iter().any(|s| s.loops.iter().filter(|l| point_in_poly(p, l)).count() % 2 == 1)
}

/// The outlines at distance `d` from the shapes, outside of all of them or
/// within them. Corners are rounded.
pub fn outlines(shapes: &[Shape], d: f64, side: Side) -> Vec<Vec<Piece>> {
    if d <= 0.0 {
        return vec![];
    }
    let (all, edges) = raw(shapes, d);
    let boxes: Vec<(DVec2, DVec2)> = all.iter().map(|p| p.bounds()).collect();
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| boxes[*a].0.x.total_cmp(&boxes[*b].0.x));
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; all.len()];
    let slack = 2.0 * ON;
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if boxes[j].0.x > boxes[i].1.x + slack {
                break;
            }
            if boxes[j].0.y > boxes[i].1.y + slack || boxes[i].0.y > boxes[j].1.y + slack {
                continue;
            }
            let mut add = |p: DVec2| {
                if let (Some(t), Some(u)) = (all[i].along(p), all[j].along(p)) {
                    cuts[i].push(t);
                    cuts[j].push(u);
                }
            };
            meet(&all[i], &all[j]).into_iter().for_each(&mut add);
            // Where one runs along the other, or touches it.
            for (x, y) in [(i, j), (j, i)] {
                for p in [all[x].at(0.0), all[x].at(1.0)] {
                    if all[y].has(p) {
                        add(p);
                    }
                }
            }
        }
    }
    // Keep what is far enough from everything. Edges are found by their column.
    let lo = edges.iter().fold(f64::INFINITY, |m, e| m.min(e.0.x).min(e.1.x)) - 2.0 * d;
    let hi = edges.iter().fold(f64::NEG_INFINITY, |m, e| m.max(e.0.x).max(e.1.x)) + 2.0 * d;
    let count = (edges.len() / 4).clamp(1, 512);
    let column = |x: f64| (((x - lo) / (hi - lo) * count as f64).max(0.0) as usize).min(count - 1);
    let mut columns: Vec<Vec<usize>> = vec![vec![]; count];
    for (i, (a, b)) in edges.iter().enumerate() {
        for c in &mut columns[column(a.x.min(b.x) - d)..=column(a.x.max(b.x) + d)] {
            c.push(i);
        }
    }
    let eps = 1e-7 * d.max(1.0);
    let mut kept: Vec<Piece> = vec![];
    for (p, cut) in all.iter().zip(&mut cuts) {
        cut.sort_by(f64::total_cmp);
        let mut from = 0.0;
        for t in cut.iter().copied().skip(1) {
            if p.at(from).distance(p.at(t)) < ON && t - from < 0.9 {
                continue;
            }
            let mid = p.at((from + t) / 2.0);
            let clear = columns[column(mid.x)].iter().all(|e| to_segment(mid, edges[*e].0, edges[*e].1) >= d - eps);
            if clear && inside(shapes, mid) == (side == Side::In) {
                kept.push(p.part(from, t));
            }
            from = t;
        }
    }
    chain(kept)
}

/// Join directed pieces into loops.
fn chain(pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut nodes: Vec<DVec2> = vec![];
    let mut node = |p: DVec2| {
        let (x, y) = ((p.x / JOIN).floor() as i64, (p.y / JOIN).floor() as i64);
        for i in -1..=1 {
            for j in -1..=1 {
                if let Some(n) = grid.get(&(x + i, y + j)).and_then(|v| v.iter().find(|n| nodes[**n].distance(p) < JOIN)) {
                    return *n;
                }
            }
        }
        nodes.push(p);
        grid.entry((x, y)).or_default().push(nodes.len() - 1);
        nodes.len() - 1
    };
    let mut list: Vec<(usize, usize, Piece)> = vec![];
    let mut at: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let mut dead: Vec<bool> = vec![];
    for p in pieces {
        let (a, b) = (node(p.at(0.0)), node(p.at(1.0)));
        if a == b {
            continue;
        }
        let same = |i: &&usize| list[**i].2.at(0.5).distance(p.at(0.5)) < JOIN;
        // Twice the same is once; there and back is nothing.
        if at.get(&(a, b)).is_some_and(|v| v.iter().any(|i| same(&i))) {
            continue;
        }
        let back = at.get(&(b, a)).and_then(|v| v.iter().find(same).copied());
        at.entry((a, b)).or_default().push(list.len());
        list.push((a, b, p));
        dead.push(back.is_some());
        if let Some(i) = back {
            dead[i] = true;
        }
    }
    // Ends that lead nowhere.
    loop {
        let (mut starts, mut stops) = (vec![0; nodes.len()], vec![0; nodes.len()]);
        for (_, (a, b, _)) in list.iter().enumerate().filter(|x| !dead[x.0]) {
            starts[*a] += 1;
            stops[*b] += 1;
        }
        let mut done = true;
        for (i, (a, b, _)) in list.iter().enumerate() {
            if !dead[i] && (stops[*a] == 0 || starts[*b] == 0) {
                dead[i] = true;
                done = false;
            }
        }
        if done {
            break;
        }
    }
    let mut leaving: Vec<Vec<usize>> = vec![vec![]; nodes.len()];
    for (i, (a, ..)) in list.iter().enumerate().filter(|x| !dead[x.0]) {
        leaving[*a].push(i);
    }
    let mut out = vec![];
    for i in 0..list.len() {
        if dead[i] {
            continue;
        }
        let (start, mut cur, mut path) = (list[i].0, i, vec![]);
        loop {
            dead[cur] = true;
            path.push(list[cur].2);
            let (b, d) = (list[cur].1, list[cur].2.dir(1.0));
            if b == start {
                out.push(path);
                break;
            }
            let next = leaving[b].iter().copied().filter(|n| !dead[*n]).max_by(|x, y| d.angle_to(list[*x].2.dir(0.0)).total_cmp(&d.angle_to(list[*y].2.dir(0.0))));
            match next {
                Some(n) => cur = n,
                None => break,
            }
        }
    }
    // Slivers.
    out.retain(|l| area(l).abs() > 1e-6);
    out
}

pub fn polygon(l: &[Piece]) -> Vec<DVec2> {
    l.iter()
        .flat_map(|p| {
            let mut v = p.line_of();
            v.pop();
            v
        })
        .collect()
}

fn area(l: &[Piece]) -> f64 {
    crate::profile::signed_area(&polygon(l))
}

/// The outermost outlines around all of the shapes, without any holes.
pub fn silhouette(shapes: &[Shape], d: f64) -> Vec<Vec<Piece>> {
    let mut all: Vec<Vec<Piece>> = outlines(shapes, d, Side::Out).into_iter().filter(|l| area(l) > 0.0).collect();
    all.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let mut out: Vec<(Vec<Piece>, Vec<DVec2>)> = vec![];
    for l in all {
        let p = l[0].at(0.5);
        if !out.iter().any(|(_, poly)| point_in_poly(p, poly)) {
            let poly = polygon(&l);
            out.push((l, poly));
        }
    }
    out.into_iter().map(|x| x.0).collect()
}

/// Corners as they were, instead of rounded, where that is possible.
pub fn sharpen(l: &[Piece]) -> Vec<Piece> {
    let n = l.len();
    let mut v = l.to_vec();
    if n < 3 {
        return v;
    }
    for i in 0..n {
        let (a, b) = ((i + n - 1) % n, (i + 1) % n);
        let (Piece::Arc { sweep, .. }, Piece::Line(p, q), Piece::Line(r, s)) = (l[i], v[a], v[b]) else { continue };
        if !(0.25..1.8).contains(&sweep) || l[a].dir(1.0).dot(l[i].dir(0.0)) < 0.999 || l[b].dir(0.0).dot(l[i].dir(1.0)) < 0.999 {
            continue;
        }
        let Some(x) = meet(&Piece::Line(p, q), &Piece::Line(r, s)).first().copied() else { continue };
        v[a] = Piece::Line(p, x);
        v[b] = Piece::Line(x, s);
        v[i] = Piece::Line(x, x);
    }
    v.retain(|p| !matches!(p, Piece::Line(a, b) if a == b));
    if crosses(&polygon(&v)) { l.to_vec() } else { v }
}

/// Does a closed polygon cross itself?
pub fn crosses(poly: &[DVec2]) -> bool {
    let v = clean(poly, true);
    let n = v.len();
    let side = |a: DVec2, b: DVec2, p: DVec2| (b - a).perp_dot(p - a);
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (v[j], v[(j + 1) % n]);
            if a.x.max(b.x) < c.x.min(d.x) || c.x.max(d.x) < a.x.min(b.x) || a.y.max(b.y) < c.y.min(d.y) || c.y.max(d.y) < a.y.min(b.y) {
                continue;
            }
            if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
                return true;
            }
        }
    }
    false
}

/// The circle through three points.
fn circle(a: DVec2, b: DVec2, c: DVec2) -> Option<(DVec2, f64)> {
    let (ab, ac) = (b - a, c - a);
    let den = 2.0 * ab.perp_dot(ac);
    let o = a + DVec2::new(ac.y * ab.length_squared() - ab.y * ac.length_squared(), ab.x * ac.length_squared() - ac.x * ab.length_squared()) / den;
    let r = o.distance(a);
    (r.is_finite() && r < 1e4).then_some((o, r))
}

/// One line or arc for a row of points, if there is one within `tol`.
fn fit(p: &[DVec2], tol: f64) -> Option<Piece> {
    let (a, b) = (p[0], p[p.len() - 1]);
    if p.iter().all(|q| to_segment(*q, a, b) <= tol) {
        return Some(Piece::Line(a, b));
    }
    // The point of the middle of its length.
    let len: f64 = p.windows(2).map(|w| w[0].distance(w[1])).sum();
    let (mut run, mut mid) = (0.0, p[p.len() / 2]);
    for w in p.windows(2) {
        let l = w[0].distance(w[1]);
        if run + l >= len / 2.0 {
            mid = w[0] + (w[1] - w[0]) * ((len / 2.0 - run) / l);
            break;
        }
        run += l;
    }
    let (c, r) = circle(a, mid, b)?;
    if p.iter().any(|q| (q.distance(c) - r).abs() > tol) || p.windows(2).any(|w| (((w[0] + w[1]) / 2.0).distance(c) - r).abs() > tol) {
        return None;
    }
    let from = (a - c).to_angle();
    let ccw = (b - a).perp_dot(mid - a) < 0.0;
    let mut sweep = ((b - c).to_angle() - from).rem_euclid(TAU);
    if !ccw {
        sweep -= TAU;
    }
    // Always onwards.
    let turn: f64 = p.windows(2).map(|w| (w[0] - c).angle_to(w[1] - c)).sum();
    (sweep.abs() < 5.5 && (turn - sweep).abs() < 0.1).then_some(Piece::Arc { center: c, radius: r, from, sweep })
}

/// As few lines and arcs as follow the outline within `tol`. Curves come as
/// many short lines, which nobody wants in a sketch.
pub fn simplify(l: &[Piece], tol: f64) -> Vec<Piece> {
    let n = l.len();
    if n == 0 {
        return vec![];
    }
    // Begin at a corner, or else at the longest piece.
    let bend = |i: usize| l[(i + n - 1) % n].dir(1.0).angle_to(l[i].dir(0.0)).abs();
    let size = |i: usize| l[i].line_of().windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let first = (0..n).find(|i| bend(*i) > 0.4).unwrap_or_else(|| (0..n).max_by(|a, b| size(*a).total_cmp(&size(*b))).unwrap());
    let l: Vec<Piece> = (0..n).map(|i| l[(i + first) % n]).collect();
    let mut out = vec![];
    let mut i = 0;
    while i < n {
        let mut best = (l[i], i + 1);
        let mut pts: Vec<DVec2> = l[i].line_of();
        let mut j = i + 1;
        let mut misses = 0;
        while j < n && l[j - 1].dir(1.0).angle_to(l[j].dir(0.0)).abs() <= 0.4 {
            pts.extend(l[j].line_of().into_iter().skip(1));
            j += 1;
            match fit(&pts, tol) {
                Some(p) => (best, misses) = ((p, j), 0),
                None => misses += 1,
            }
            if misses > 3 {
                break;
            }
        }
        // An exact arc or line stays as it is.
        out.push(best.0);
        i = best.1;
    }
    out
}

/// Draw an outline. Its points are fixed: it does not follow what it was made
/// from, and nothing is left to define.
pub fn draw(s: &mut Sketch, l: &[Piece]) {
    let n = l.len();
    if n == 0 {
        return;
    }
    // All of it one circle.
    if let Piece::Arc { center, radius, .. } = l[0] {
        let one = |p: &Piece| matches!(p, Piece::Arc { center: c, radius: r, .. } if c.distance(center) < 0.005 && (r - radius).abs() < 0.005);
        if l.iter().all(one) {
            let c = s.add_point(center);
            s.points[c].fixed = true;
            let e = s.add_entity(EntityKind::Circle { center: c, radius }, false);
            s.add_constraint(Constraint::Radius { e, value: radius }, center + DVec2::splat(radius));
            return;
        }
    }
    let point = |s: &mut Sketch, p: DVec2| {
        let i = s.add_point(p);
        s.points[i].fixed = true;
        i
    };
    let ends: Vec<_> = l.iter().map(|p| point(s, p.at(0.0))).collect();
    for (i, p) in l.iter().enumerate() {
        let (a, b) = (ends[i], ends[(i + 1) % n]);
        let (pa, pb) = (s.p(a), s.p(b));
        match *p {
            Piece::Line(..) => {
                s.add_line(a, b, false);
            }
            Piece::Arc { center, sweep, .. } => {
                // Equally far from both ends, to the last digit.
                let m = (pa + pb) / 2.0;
                let u = (pb - pa).normalize_or_zero().perp();
                let c = point(s, if sweep.abs() > 6.2 { center } else { m + u * u.dot(center - m) });
                let (start, end) = if sweep > 0.0 { (a, b) } else { (b, a) };
                s.add_entity(EntityKind::Arc { center: c, start, end }, false);
            }
        }
    }
}

/// How closely what is drawn may follow the outline. Where that is made of
/// short lines, it is as coarse as they are.
pub fn tolerance(shapes: &[Shape]) -> f64 {
    let mut sag: f64 = 0.0;
    for l in shapes.iter().flat_map(|s| &s.loops) {
        let v = clean(l, true);
        let n = v.len();
        for i in 0..n {
            let (u, w) = (v[i] - v[(i + n - 1) % n], v[(i + 1) % n] - v[i]);
            let turn = u.angle_to(w).abs();
            if (0.02..0.4).contains(&turn) {
                sag = sag.max(u.length().min(w.length()) * turn / 8.0);
            }
        }
    }
    (sag * 1.5).clamp(0.004, 0.05)
}

/// A sketch entity as a fine line of points.
pub fn sample(s: &Sketch, e: EntityId) -> Vec<DVec2> {
    let round = |c: DVec2, r: f64, from: f64, sweep: f64| -> Vec<DVec2> {
        let n = ((sweep / (8.0 * 0.0005 / r.max(1e-6)).sqrt()).ceil() as usize).clamp(16, 720);
        (0..=n).map(|i| c + DVec2::from_angle(from + sweep * i as f64 / n as f64) * r).collect()
    };
    match s.entities[e].kind {
        EntityKind::Line { a, b } => vec![s.p(a), s.p(b)],
        EntityKind::Circle { center, radius } => round(s.p(center), radius, 0.0, TAU),
        EntityKind::Arc { center, start, end } => {
            let (c, a, b) = (s.p(center), s.p(start), s.p(end));
            let mut v = round(c, a.distance(c), (a - c).to_angle(), ((b - c).to_angle() - (a - c).to_angle()).rem_euclid(TAU));
            *v.last_mut().unwrap() = b;
            v
        }
        _ => vec![],
    }
}

/// A chain of entities as a shape.
pub fn chain_shape(s: &Sketch, ch: &[(EntityId, bool)], closed: bool) -> Shape {
    let mut v: Vec<DVec2> = vec![];
    for (e, fwd) in ch {
        let mut p = sample(s, *e);
        if !fwd {
            p.reverse();
        }
        v.extend(p);
    }
    if closed { Shape { loops: vec![v], open: vec![] } } else { Shape { loops: vec![], open: vec![v] } }
}

/// Loops from edges in any order, such as those of a face.
pub fn join(edges: Vec<Vec<DVec2>>) -> Shape {
    let mut rest: Vec<Vec<DVec2>> = edges.into_iter().filter(|e| e.len() > 1).collect();
    let mut shape = Shape::default();
    while let Some(mut v) = rest.pop() {
        loop {
            let (a, b) = (v[0], v[v.len() - 1]);
            if v.len() > 2 && a.distance(b) < 1e-4 {
                v.pop();
                shape.loops.push(v);
                break;
            }
            let near = |p: &[DVec2]| b.distance(p[0]).min(b.distance(p[p.len() - 1]));
            let next = (0..rest.len()).min_by(|x, y| near(&rest[*x]).total_cmp(&near(&rest[*y]))).filter(|i| near(&rest[*i]) < 1e-4);
            let Some(i) = next else {
                shape.open.push(v);
                break;
            };
            let mut p = rest.swap_remove(i);
            if b.distance(p[p.len() - 1]) < b.distance(p[0]) {
                p.reverse();
            }
            v.extend(p.into_iter().skip(1));
        }
    }
    shape
}

/// Offset a shape by itself, holes and all, with its corners kept.
pub fn plain(shape: &Shape, d: f64, side: Side) -> Vec<Vec<Piece>> {
    let tol = tolerance(std::slice::from_ref(shape));
    outlines(std::slice::from_ref(shape), d, side).iter().map(|l| simplify(&sharpen(l), tol)).collect()
}

/// [`crate::sketch_ops::offset_in`], and what that cannot do: a chain that
/// would run into itself, such as a letter with a narrow gap, or one of very
/// many parts. Those are drawn without a relation to the original.
pub fn offset(s: &mut Sketch, e: EntityId, dist: f64, side: DVec2, allow: &dyn Fn(EntityId) -> bool) -> Result<bool, String> {
    use crate::sketch_ops::{chain_in, offset_in};
    let many = 60;
    let (ch, closed) = chain_in(s, e, allow);
    if !closed || dist <= 0.0 || !matches!(s.entities[e].kind, EntityKind::Line { .. } | EntityKind::Arc { .. }) {
        return offset_in(s, e, dist, side, allow);
    }
    let shape = chain_shape(s, &ch, true);
    if crosses(&shape.loops[0]) {
        return offset_in(s, e, dist, side, allow);
    }
    let mut failed = None;
    if ch.len() <= many {
        let (mut copy, n) = (s.clone(), s.entities.len());
        match offset_in(&mut copy, e, dist, side, allow) {
            Ok(linked) => {
                let made: Vec<EntityId> = (n..copy.entities.len()).collect();
                let poly: Vec<DVec2> = made.iter().zip(&ch).flat_map(|(i, (_, fwd))| {
                    let mut p = sample(&copy, *i);
                    if !fwd {
                        p.reverse();
                    }
                    p
                }).collect();
                if !crosses(&poly) {
                    *s = copy;
                    return Ok(linked);
                }
            }
            Err(m) => failed = Some(m),
        }
    }
    // Which side of the picked one.
    let at = {
        let p = sample(s, e);
        let (i, _) = (0..p.len() - 1).map(|i| (i, to_segment(side, p[i], p[i + 1]))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let (a, b) = (p[i], p[i + 1]);
        let u = (b - a).normalize_or_zero();
        let n = u.perp() * u.perp_dot(side - a).signum();
        (a + b) / 2.0 + n * (a.distance(b) * 1e-3).max(1e-5)
    };
    let within = point_in_poly(at, &shape.loops[0]);
    let l = plain(&shape, dist, if within { Side::In } else { Side::Out });
    if l.is_empty() {
        return Err(failed.unwrap_or("The offset distance is too large.".into()));
    }
    l.iter().for_each(|l| draw(s, l));
    Ok(false)
}

/// After an open chain was offset to both sides: close the two ends, with an
/// arc around each end of the chain, or a straight line ("Cap ends"). The
/// offsets begin at point `first`; their ends are used, so all is joined.
pub fn cap_ends(s: &mut Sketch, e: EntityId, allow: &dyn Fn(EntityId) -> bool, first: usize, dist: f64, arcs: bool) {
    use crate::sketch_ops::chain_in;
    let (ch, closed) = chain_in(s, e, allow);
    if closed {
        return;
    }
    let ends = |i: EntityId| match s.entities[i].kind {
        EntityKind::Line { a, b } => Some((a, b)),
        EntityKind::Arc { start, end, .. } => Some((start, end)),
        _ => None,
    };
    // The ends of the chain: points that only one of its entities has.
    let mut count: Vec<(PointId, usize, EntityId)> = vec![];
    for (i, _) in &ch {
        let Some((a, b)) = ends(*i) else { return };
        for p in [a, b] {
            match count.iter_mut().find(|c| c.0 == p) {
                Some(c) => c.1 += 1,
                None => count.push((p, 1, *i)),
            }
        }
    }
    let tol = dist.max(1.0) * 1e-6;
    for (p, _, at) in count.into_iter().filter(|c| c.1 == 1) {
        let c = s.p(p);
        let near: Vec<PointId> = (first..s.points.len()).filter(|q| !s.points[*q].deleted && (s.p(*q).distance(c) - dist).abs() < tol).collect();
        let [a, b] = near[..] else { continue };
        if !arcs {
            s.add_line(a, b, false);
            continue;
        }
        // Outwards: away from the rest of the chain.
        let line = sample(s, at);
        let next = if line[0].distance(c) < line[line.len() - 1].distance(c) { line[1] } else { line[line.len() - 2] };
        let across = (s.p(b) - s.p(a)).normalize_or_zero();
        let away = c - next;
        let away = (away - across * away.dot(across)).normalize_or_zero();
        // An arc runs counterclockwise from its start; its middle must be outside.
        let (va, vb) = (s.p(a) - c, s.p(b) - c);
        let mut turn = vb.y.atan2(vb.x) - va.y.atan2(va.x);
        if turn <= 0.0 {
            turn += std::f64::consts::TAU;
        }
        let middle = DVec2::from_angle(turn / 2.0).rotate(va);
        let (start, end) = if middle.dot(away) > 0.0 { (a, b) } else { (b, a) };
        s.add_entity(EntityKind::Arc { center: p, start, end }, false);
    }
}

/// Cap Ends of an offset to one side: each end of the open chain joined to
/// the end of its offset (points made from `first` on), by a line or by a
/// half circle bulging away from the chain.
pub fn cap_one_side(s: &mut Sketch, e: EntityId, allow: &dyn Fn(EntityId) -> bool, first: usize, dist: f64, arcs: bool) {
    use crate::sketch_ops::chain_in;
    let (ch, closed) = chain_in(s, e, allow);
    if closed {
        return;
    }
    let ends = |i: EntityId| match s.entities[i].kind {
        EntityKind::Line { a, b } => Some((a, b)),
        EntityKind::Arc { start, end, .. } => Some((start, end)),
        _ => None,
    };
    let mut count: Vec<(PointId, usize, EntityId)> = vec![];
    for (i, _) in &ch {
        let Some((a, b)) = ends(*i) else { return };
        for p in [a, b] {
            match count.iter_mut().find(|c| c.0 == p) {
                Some(c) => c.1 += 1,
                None => count.push((p, 1, *i)),
            }
        }
    }
    let tol = dist.max(1.0) * 1e-6;
    for (p, _, at) in count.into_iter().filter(|c| c.1 == 1) {
        let c = s.p(p);
        let Some(q) = (first..s.points.len()).filter(|q| !s.points[*q].deleted && (s.p(*q).distance(c) - dist).abs() < tol).min_by(|x, y| s.p(*x).distance(c).total_cmp(&s.p(*y).distance(c))) else { continue };
        if !arcs {
            s.add_line(p, q, false);
            continue;
        }
        // A half circle between the two ends, outwards: away from the chain.
        let line = sample(s, at);
        let next = if line[0].distance(c) < line[line.len() - 1].distance(c) { line[1] } else { line[line.len() - 2] };
        let middle = (c + s.p(q)) / 2.0;
        let center = s.add_point(middle);
        let (va, vb) = (c - middle, s.p(q) - middle);
        let mut turn = vb.y.atan2(vb.x) - va.y.atan2(va.x);
        if turn <= 0.0 {
            turn += std::f64::consts::TAU;
        }
        let mid = middle + DVec2::from_angle(turn / 2.0).rotate(va);
        let (start, end) = if (mid - middle).dot(c - next) > 0.0 { (p, q) } else { (q, p) };
        s.add_entity(EntityKind::Arc { center, start, end }, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::SketchText;

    /// A line offset to one side and capped: a closed outline (a slot with arcs).
    #[test]
    fn caps_on_one_side() {
        for arcs in [true, false] {
            let mut s = Sketch::new();
            let (a, b) = (s.add_point(DVec2::new(0.0, 0.0)), s.add_point(DVec2::new(20.0, 0.0)));
            let l = s.add_line(a, b, false);
            let first = s.points.len();
            let before = s.entities.len();
            offset(&mut s, l, 4.0, DVec2::new(10.0, 1.0), &|_| true).unwrap();
            cap_one_side(&mut s, l, &|i| i < before, first, 4.0, arcs);
            let regions = crate::profile::regions(&s);
            assert_eq!(regions.len(), 1, "closed (arcs: {arcs})");
            let area = crate::profile::signed_area(&crate::profile::loop_polygon(&regions[0].outer)).abs();
            let want = 80.0 + if arcs { std::f64::consts::PI * 4.0 } else { 0.0 };
            assert!((area - want).abs() < 0.05 * want, "{area} {want}");
        }
    }

    /// An L, offset to both sides and closed at its two ends.
    #[test]
    fn caps_close_an_open_chain() {
        for arcs in [true, false] {
            let mut s = Sketch::new();
            let (a, b, c) = (s.add_point(DVec2::new(0.0, 0.0)), s.add_point(DVec2::new(10.0, 0.0)), s.add_point(DVec2::new(10.0, 10.0)));
            let l1 = s.add_line(a, b, false);
            s.add_line(b, c, false);
            let first = s.points.len();
            let before = s.entities.len();
            offset(&mut s, l1, 2.0, DVec2::new(5.0, 1.0), &|_| true).unwrap();
            offset(&mut s, l1, 2.0, DVec2::new(5.0, -1.0), &|_| true).unwrap();
            let made = s.entities.len();
            cap_ends(&mut s, l1, &|i| i < before, first, 2.0, arcs);
            let caps: Vec<&EntityKind> = s.entities[made..].iter().map(|e| &e.kind).collect();
            assert_eq!(caps.len(), 2, "{caps:?}");
            for k in caps {
                match (arcs, k) {
                    (true, EntityKind::Arc { center, start, end }) => {
                        let c0 = s.p(*center);
                        // Around an end of the L, bulging away from it.
                        assert!(c0 == DVec2::ZERO || c0 == DVec2::new(10.0, 10.0), "{c0}");
                        let mid = {
                            let (va, vb) = (s.p(*start) - c0, s.p(*end) - c0);
                            let mut t = vb.y.atan2(vb.x) - va.y.atan2(va.x);
                            if t <= 0.0 {
                                t += std::f64::consts::TAU;
                            }
                            c0 + DVec2::from_angle(t / 2.0).rotate(va)
                        };
                        if c0 == DVec2::ZERO {
                            assert!(mid.x < -1.9, "{mid}");
                        } else {
                            assert!(mid.y > 11.9, "{mid}");
                        }
                    }
                    (false, EntityKind::Line { a, b }) => assert!((s.p(*a).distance(s.p(*b)) - 4.0).abs() < 1e-9),
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    fn text(t: &str, at: DVec2) -> Shape {
        let s = SketchText { text: t.into(), resolved: t.into(), height: 10.0, ..SketchText::new(0) };
        Shape { loops: crate::text::outlines(&s, at), open: vec![] }
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
        Shape { loops: vec![vec![DVec2::new(x, y), DVec2::new(x + w, y), DVec2::new(x + w, y + h), DVec2::new(x, y + h)]], open: vec![] }
    }

    #[test]
    fn rectangles() {
        let l = silhouette(&[rect(0., 0., 10., 6.)], 2.0);
        assert_eq!(l.len(), 1);
        assert!((area(&l[0]) - (60. + 64. + 4. * PI)).abs() < 0.02, "{}", area(&l[0]));
        // Sharp again, and inwards.
        let l = plain(&rect(0., 0., 10., 6.), 2.0, Side::Out);
        assert!((area(&l[0]).abs() - 140.0).abs() < 1e-6 && l[0].len() == 4, "{l:?}");
        let l = plain(&rect(0., 0., 10., 6.), 2.0, Side::In);
        assert!((area(&l[0]).abs() - 12.0).abs() < 1e-6 && l[0].len() == 4);
        assert!(plain(&rect(0., 0., 10., 6.), 3.1, Side::In).is_empty());
        // Overlapping, touching, in line, the same twice, and too far apart.
        for (x, n) in [(5., 1), (10., 1), (13., 1), (0., 1), (14.5, 2)] {
            assert_eq!(silhouette(&[rect(0., 0., 10., 6.), rect(x, 0., 10., 6.)], 2.0).len(), n, "{x}");
        }
        let l = silhouette(&[rect(0., 0., 10., 6.), rect(5., 0., 10., 6.)], 2.0);
        assert!((area(&l[0]) - (90. + 84. + 4. * PI)).abs() < 0.02);
        assert!(simplify(&l[0], 0.004).len() == 8, "{:?}", simplify(&l[0], 0.004));
        // Around a line.
        let l = silhouette(&[Shape { loops: vec![], open: vec![vec![DVec2::ZERO, DVec2::X * 10.0]] }], 1.0);
        assert!((area(&l[0]) - (20. + PI)).abs() < 0.01);
    }

    #[test]
    fn letters() {
        for t in ["e", "O", "i", "B", "g", "Mendy", "Keychain", "&@8%", "LEVEL", "ñ", "ffi", "Rommel 2026"] {
            for d in [0.05, 0.3, 0.7, 1.0, 1.5, 2.0, 2.5, 4.0] {
                let s = text(t, DVec2::ZERO);
                let tol = tolerance(std::slice::from_ref(&s));
                let l = silhouette(std::slice::from_ref(&s), d);
                assert!(!l.is_empty(), "{t} {d}");
                for x in &l {
                    let p = polygon(x);
                    assert!(!crosses(&p), "{t} {d} crosses");
                    // All of it is at the distance.
                    for q in &p {
                        let m = s.loops.iter().flat_map(|l| (0..l.len()).map(|i| to_segment(*q, l[i], l[(i + 1) % l.len()]))).fold(f64::INFINITY, f64::min);
                        assert!((m - d).abs() < 1e-4, "{t} {d}: {m}");
                    }
                    let few = simplify(x, tol);
                    for w in 0..few.len() {
                        assert!(few[w].at(1.0).distance(few[(w + 1) % few.len()].at(0.0)) < 1e-4, "{t} {d} gap");
                    }
                    assert!(!crosses(&polygon(&few)), "{t} {d} crosses once simple");
                    let len: f64 = x.iter().flat_map(|p| p.line_of().windows(2).map(|w| w[0].distance(w[1])).collect::<Vec<_>>()).sum();
                    assert!((area(&few) - area(x)).abs() < len * tol + 0.01, "{t} {d}: {} {}", area(&few), area(x));
                    assert!(few.len() <= x.len() && few.len() < 45 * t.len(), "{t} {d}: {} of {}", few.len(), x.len());
                }
                // Every letter is inside one of them.
                for p in s.loops.iter().flatten() {
                    assert!(l.iter().any(|x| point_in_poly(*p, &polygon(x))), "{t} {d}");
                }
                // Both ways for the plain offset too.
                for side in [Side::Out, Side::In] {
                    for x in plain(&s, d, side) {
                        assert!(!crosses(&polygon(&x)), "{t} {d} plain");
                    }
                }
            }
        }
        // Letters side by side become one outline; the dot of an i joins.
        assert_eq!(silhouette(&[text("Mendy", DVec2::ZERO)], 1.5).len(), 1);
        assert_eq!(silhouette(&[text("i", DVec2::ZERO)], 0.2).len(), 2);
        assert_eq!(silhouette(&[text("i", DVec2::ZERO)], 1.5).len(), 1);
        assert_eq!(outlines(&[text("O", DVec2::ZERO)], 0.5, Side::Out).len(), 2, "an O has a hole");
        assert_eq!(silhouette(&[text("O", DVec2::ZERO)], 0.5).len(), 1);
    }

    #[test]
    fn circles_come_back_as_circles() {
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::new(3., 4.));
        let e = s.add_entity(EntityKind::Circle { center: c, radius: 5.0 }, false);
        let l = plain(&chain_shape(&s, &[(e, true)], true), 2.0, Side::Out);
        assert_eq!(l.len(), 1);
        draw(&mut s, &l[0]);
        assert!(s.entities.len() <= 4, "{}", s.entities.len());
    }

    /// The letter as a chain of lines, as Convert Entities makes it.
    fn drawn(t: &str) -> Sketch {
        let mut s = Sketch::new();
        for l in text(t, DVec2::ZERO).loops {
            let p: Vec<_> = l.iter().map(|p| s.add_point(*p)).collect();
            for i in 0..p.len() {
                s.add_line(p[i], p[(i + 1) % p.len()], false);
            }
        }
        s
    }

    #[test]
    fn offset_of_drawn_letters() {
        for t in ["e", "E", "a", "g", "O", "S", "H"] {
            for d in [0.1, 0.3, 0.6, 1.0, 2.0, 5.0] {
                let mut s = drawn(t);
                let n = s.entities.len();
                let time = std::time::Instant::now();
                let old = crate::sketch_ops::offset(&mut s.clone(), 0, d, DVec2::new(1e4, 1e4)).map_err(|e| e.len());
                let old_time = time.elapsed();
                let time = std::time::Instant::now();
                // Just outside of the first line.
                let (a, b) = s.line_points(0).map(|(a, b)| (s.p(a), s.p(b))).unwrap();
                let side = (a + b) / 2.0 - (b - a).perp() * 0.01;
                let r = offset(&mut s, 0, d, side, &|_| true);
                println!("{t} {d}: old {old:?} {old_time:?}, new {r:?} {:?} {} of {n}", time.elapsed(), s.entities.len() - n);
                assert!(r.is_ok(), "{t} {d} {r:?}");
                assert!(s.entities[n..].iter().all(|e| !e.deleted));
                assert!(s.solve(), "{t} {d}");
                // It closes: an area larger than the letter's.
                let ids: Vec<_> = (n..s.entities.len()).filter(|i| !matches!(s.entities[*i].kind, EntityKind::Point { .. })).collect();
                let shape = join(ids.iter().map(|i| sample(&s, *i)).collect());
                assert!(shape.open.is_empty() && !shape.loops.is_empty(), "{t} {d} open");
            }
        }
    }

    #[test]
    fn speed() {
        let t = std::time::Instant::now();
        let l = silhouette(&[text("Keychain Keychain", DVec2::ZERO)], 1.5);
        println!("17 letters: {:?}, {} pieces, {} simple", t.elapsed(), l[0].len(), simplify(&l[0], tolerance(&[text("e", DVec2::ZERO)])).len());
    }
}
