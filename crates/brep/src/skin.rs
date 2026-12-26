//! Bodies drawn through one section after the other: faces woven between the
//! sections' edges and the rails along them, and lofts.

use crate::curve::Curve;
use crate::make::*;
use crate::math::*;
use crate::nurbs::{Sheet, Spline};
use crate::surf::Surf;
use crate::topo::*;
use glam::DVec3;

/// What runs from a corner of one section to that of the next.
#[derive(Clone, Debug)]
pub enum Rail {
    Along(Piece),
    /// Both are one point.
    Still,
    /// The face goes round and has no edge here.
    Smooth,
}

/// Faces in rows: `cross[i][k]` is edge `k` of section `i` (`None` where that
/// is one point), `side[i][k]` the face from there to the next section with
/// "is the way out against its normal, if that is cross x rail".
pub struct Grid {
    pub cross: Vec<Vec<Option<Piece>>>,
    /// The corners, for sections that have no edge to tell.
    pub corner: Vec<Vec<DVec3>>,
    pub side: Vec<Vec<Option<(Surf, bool)>>>,
    pub rail: Vec<Vec<Rail>>,
    /// Is each section closed? Are the last and the first the same?
    pub round: bool,
    pub whole: bool,
}

pub struct Woven {
    pub faces: Vec<F>,
    /// The edges of the first and the last section as its faces go along them.
    pub ends: [Loop; 2],
}

pub fn weave(g: &Grid) -> Woven {
    let n = g.cross[0].len();
    let cols = if g.round { n } else { n + 1 };
    let rows = g.cross.len();
    let own = if g.whole { rows - 1 } else { rows };
    let id = |i: usize, k: usize| (i % own) * cols + k % cols;
    let mut root: Vec<usize> = (0..own * cols).collect();
    fn find(r: &[usize], mut i: usize) -> usize {
        while r[i] != i {
            i = r[i];
        }
        i
    }
    for i in 0..rows {
        for k in 0..n {
            if g.cross[i][k].is_none() {
                let (a, b) = (find(&root, id(i, k)), find(&root, id(i, k + 1)));
                root[a] = b;
            }
        }
    }
    for i in 0..rows - 1 {
        for k in 0..cols {
            if let Rail::Still = g.rail[i][k] {
                let (a, b) = (find(&root, id(i, k)), find(&root, id(i + 1, k)));
                root[a] = b;
            }
        }
    }
    let vs: Vec<V> = (0..own * cols).map(|j| vert(g.corner[j / cols][j % cols])).collect();
    let v = |i: usize, k: usize| vs[find(&root, id(i, k))].clone();
    let cross: Vec<Vec<Option<E>>> = (0..own).map(|i| (0..n).map(|k| g.cross[i][k].as_ref().map(|p| edge(p.c.clone(), p.a, p.b, v(i, k), v(i, k + 1)))).collect()).collect();
    let rail: Vec<Vec<Option<E>>> = (0..rows - 1)
        .map(|i| (0..cols).map(|k| if let Rail::Along(p) = &g.rail[i][k] { Some(edge(p.c.clone(), p.a, p.b, v(i, k), v(i + 1, k))) } else { None }).collect())
        .collect();
    let mut faces = vec![];
    for i in 0..rows - 1 {
        for k in 0..n {
            let Some((s, flip)) = &g.side[i][k] else { continue };
            let a = cross[i][k].iter().map(|e| Co::new(e, true));
            let b = cross[(i + 1) % own][k].iter().map(|e| Co::new(e, false));
            let loops: Vec<Loop> = if let Rail::Smooth = g.rail[i][k] {
                [a.collect::<Loop>(), b.collect()].into_iter().filter(|l| !l.is_empty()).collect()
            } else {
                let mut l: Loop = a.collect();
                l.extend(rail[i][(k + 1) % cols].iter().map(|e| Co::new(e, true)));
                l.extend(b);
                l.extend(rail[i][k].iter().map(|e| Co::new(e, false)));
                vec![l]
            };
            faces.push(face(s.clone(), *flip, loops));
        }
    }
    let end = |i: usize, fwd: bool| {
        let mut l: Loop = cross[i % own].iter().flatten().map(|e| Co::new(e, fwd)).collect();
        if !fwd {
            l.reverse();
        }
        l
    };
    Woven { faces, ends: [end(0, true), end(rows - 1, false)] }
}

/// A flat face over a hole that is left by faces going along `rims`.
pub fn cap(rims: &[&Loop]) -> Res<F> {
    let loops: Vec<Loop> = rims.iter().map(|l| back(l)).collect();
    let f = plane_of(&loops.iter().flatten().collect::<Vec<_>>()).ok_or("an end is not flat")?;
    let z = if loop_area(&loops[0], f.z) < 0.0 { -f.z } else { f.z };
    Ok(face(Surf::plane(f.o, z), false, loops))
}

/// Turned the right way out, if it closes.
pub fn outward(b: Body) -> Body {
    if b.closed() && b.volume() < 0.0 { b.turned() } else { b }
}

// ---------- sections that go together ----------

/// How much a section encloses, as a vector across its plane.
fn area(s: &[Piece]) -> DVec3 {
    let p: Vec<DVec3> = s.iter().flat_map(samples).collect();
    let o = p[0];
    (0..p.len()).map(|i| (p[i] - o).cross(p[(i + 1) % p.len()] - o)).sum::<DVec3>() * 0.5
}

fn samples(p: &Piece) -> Vec<DVec3> {
    let mut t = p.c.pieces(p.a, p.b);
    t.pop();
    t.iter().map(|t| p.c.p(*t)).collect()
}

fn middle(s: &[Piece]) -> DVec3 {
    let l: f64 = s.iter().map(Piece::length).sum();
    s.iter()
        .map(|p| {
            let m: DVec3 = GAUSS8.iter().map(|(x, g)| { let e = p.c.eval(p.a + (p.b - p.a) * x); e[0] * (e[1].length() * g) }).sum();
            m * (p.b - p.a)
        })
        .sum::<DVec3>()
        / l
}

fn turned(s: &[Piece]) -> Vec<Piece> {
    s.iter().rev().map(Piece::turned).collect()
}

/// The stretch from one part of its length to another.
fn part(p: &Piece, from: f64, to: f64) -> Piece {
    let l = p.length();
    let at = |k: f64| {
        if k <= 0.0 {
            return p.a;
        }
        if k >= 1.0 {
            return p.b;
        }
        if let Curve::Line { .. } | Curve::Circle { .. } = p.c {
            return p.a + (p.b - p.a) * k;
        }
        bisect(p.a, p.b, -k * l, |t| p.c.length(p.a, t) - k * l)
    };
    let (a, b) = (at(from), at(to));
    match &p.c {
        Curve::Spline(_) => {
            let s = p.c.spline(a, b);
            let (a, b) = s.range();
            Piece { c: Curve::Spline(s), a, b }
        }
        c => Piece { c: c.clone(), a, b },
    }
}

/// A closed curve begun at another of its points.
fn begun(p: &Piece, t: f64) -> Piece {
    if t <= p.a + 1e-12 || t >= p.b - 1e-12 {
        return p.clone();
    }
    match &p.c {
        Curve::Spline(s) => {
            let s = s.part(t, p.b).then(&s.part(p.a, t));
            let (a, b) = s.range();
            Piece { c: Curve::Spline(s), a, b }
        }
        Curve::Circle { f, r } => Piece { c: Curve::Circle { f: Frame::with_x(f.o, f.z, f.at(t)), r: *r }, a: 0.0, b: TAU },
        c => Piece { c: c.clone(), a: t, b: t + p.b - p.a },
    }
}

/// Sections with as many edges each, running the same way round and
/// beginning where they face each other.
pub fn matched(sections: Vec<(Vec<Piece>, bool)>) -> Res<(Vec<Vec<Piece>>, bool)> {
    matched_by(sections, true)
}

/// The same. Where they have not as many corners each: all sections divided
/// at the corners of all others (`all_corners`), or only those with fewer, at
/// what is nearest.
pub fn matched_by(sections: Vec<(Vec<Piece>, bool)>, all_corners: bool) -> Res<(Vec<Vec<Piece>>, bool)> {
    let round = sections[0].1;
    if sections.iter().any(|s| s.1 != round) {
        return Err("some of the sections are closed and some are open".into());
    }
    let mut s: Vec<Vec<Piece>> = sections.into_iter().map(|s| s.0).collect();
    let n = s.iter().map(Vec::len).max().unwrap_or(0);
    let m = s.len();
    let mid: Vec<DVec3> = s.iter().map(|s| middle(s)).collect();
    let mut way: Vec<DVec3> = s.iter().map(|s| area(s)).collect();
    if round {
        for i in 1..m {
            let on = (mid[i] - mid[i - 1]).normalize_or_zero();
            let (a, b) = (way[i - 1].normalize_or_zero(), way[i].normalize_or_zero());
            let k = if a.dot(b).abs() > 0.2 { a.dot(b) } else { a.dot(on) * b.dot(on) };
            if k < 0.0 {
                s[i] = turned(&s[i]);
                way[i] = -way[i];
            }
        }
    } else {
        for i in 1..m {
            let ends = |s: &[Piece]| (s[0].ends()[0], s[s.len() - 1].ends()[1]);
            let ((a, b), (p, q)) = (ends(&s[i - 1]), ends(&s[i]));
            if a.distance(p) + b.distance(q) > a.distance(q) + b.distance(p) + 1e-9 {
                s[i] = turned(&s[i]);
            }
        }
    }
    // From the one with the most corners to both sides.
    let best = (0..m).find(|i| s[*i].len() == n).unwrap_or(0);
    let order: Vec<(usize, usize)> = (best + 1..m).map(|i| (i, i - 1)).chain((0..best).rev().map(|i| (i, i + 1))).collect();
    if all_corners && s.iter().filter(|s| s.len() > 1 && s.len() != n).count() > 0 {
        shared_out(&mut s, &mid, &way, round, best, &order);
        return Ok((s, round));
    }
    for (i, j) in order {
        let like: Vec<DVec3> = if round {
            // As it would lie here.
            let q = glam::DQuat::from_rotation_arc(way[j].normalize_or(DVec3::Z), way[i].normalize_or(DVec3::Z));
            s[j].iter().map(|p| mid[i] + q * (p.ends()[0] - mid[j])).collect()
        } else {
            s[j].iter().map(|p| p.ends()[0]).chain([s[j][n - 1].ends()[1]]).collect()
        };
        let l: Vec<f64> = s[j].iter().map(Piece::length).collect();
        let all: f64 = l.iter().sum();
        let mut g = vec![0.0];
        for x in &l {
            g.push(g.last().unwrap() + x / all);
        }
        let fit = |own: &[Piece]| -> (f64, Vec<Piece>) {
            let v = divided(own, &g);
            let cost = v.iter().zip(&like).map(|(p, q)| p.ends()[0].distance_squared(*q)).sum();
            (cost, v)
        };
        let own = s[i].clone();
        let mut got = fit(&own);
        if round && own.len() > 1 {
            for k in 1..own.len() {
                let x = fit(&own[k..].iter().chain(&own[..k]).cloned().collect::<Vec<_>>());
                if x.0 < got.0 - 1e-9 * (1.0 + got.0) {
                    got = x;
                }
            }
        } else if round {
            let p = &own[0];
            let cost = |t: f64| fit(&[begun(p, p.a + (t - p.a).rem_euclid(p.b - p.a))]).0;
            const N: usize = 48;
            let step = (p.b - p.a) / N as f64;
            let mut at = (got.0, p.a);
            for k in 1..N {
                let t = p.a + step * k as f64;
                let c = cost(t);
                if c < at.0 - 1e-9 * (1.0 + at.0) {
                    at = (c, t);
                }
            }
            let t = least(at.1 - step, at.1 + step, &cost);
            if cost(t) < got.0 - 1e-9 * (1.0 + got.0) {
                got = fit(&[begun(p, p.a + (t - p.a).rem_euclid(p.b - p.a))]);
            }
        }
        s[i] = got.1;
    }
    Ok((s, round))
}

/// Sections with corners of their own, each divided where any of them has one,
/// as far along (as parts of its length).
fn shared_out(s: &mut [Vec<Piece>], mid: &[DVec3], way: &[DVec3], round: bool, best: usize, order: &[(usize, usize)]) {
    /// So near to each other (as parts of the length) two corners are one.
    const ONE: f64 = 0.01;
    let corners = |s: &[Piece]| {
        let l: Vec<f64> = s.iter().map(Piece::length).collect();
        let all: f64 = l.iter().sum();
        l.iter().scan(0.0, |at, l| { let x = *at; *at += l / all; Some(x) }).collect::<Vec<f64>>()
    };
    // A place so far along a section.
    let at = |s: &[Piece], c: &[f64], x: f64| -> DVec3 {
        let x = if round { x.rem_euclid(1.0) } else { x.clamp(0.0, 1.0) };
        let i = c.partition_point(|c| *c <= x).saturating_sub(1);
        let end = c.get(i + 1).copied().unwrap_or(1.0);
        part(&s[i], 0.0, ((x - c[i]) / (end - c[i])).clamp(0.0, 1.0)).ends()[1]
    };
    // How far along the first of each one's corners lies, in those of `best`.
    let own: Vec<Vec<f64>> = s.iter().map(|s| corners(s)).collect();
    let mut off = vec![0.0; s.len()];
    if round {
        for &(i, j) in order {
            let q = glam::DQuat::from_rotation_arc(way[j].normalize_or(DVec3::Z), way[i].normalize_or(DVec3::Z));
            let there: Vec<f64> = own[j].iter().map(|c| (c + off[j]).rem_euclid(1.0)).collect();
            let like = |x: f64| mid[i] + q * (at(&s[j], &own[j], x - off[j]) - mid[j]);
            let even: Vec<(f64, DVec3)> = (0..24).map(|k| k as f64 / 24.0).map(|x| (x, like(x))).collect();
            let cost = |o: f64| even.iter().map(|(x, p)| at(&s[i], &own[i], x - o).distance_squared(*p)).sum::<f64>();
            let mut got = (f64::INFINITY, 0.0);
            if s[i].len() > 1 && s[j].len() > 1 {
                for a in &there {
                    for b in &own[i] {
                        let c = cost(a - b);
                        if c < got.0 - 1e-9 * (1.0 + got.0.min(1e9)) {
                            got = (c, a - b);
                        }
                    }
                }
            } else {
                const N: usize = 48;
                got = (0..N).map(|k| k as f64 / N as f64).map(|o| (cost(o), o)).fold(got, |a, b| if b.0 < a.0 - 1e-9 * (1.0 + a.0.min(1e9)) { b } else { a });
                let o = least(got.1 - 1.0 / N as f64, got.1 + 1.0 / N as f64, cost);
                if cost(o) < got.0 - 1e-9 * (1.0 + got.0) {
                    got.1 = o;
                }
            }
            off[i] = got.1.rem_euclid(1.0);
        }
    }
    // All corners in a row; those of different ones side by side are one.
    let mut all: Vec<(f64, usize)> = vec![];
    for (i, c) in own.iter().enumerate().filter(|(i, _)| s[*i].len() > 1 || *i == best || !round) {
        all.extend(c.iter().map(|c| {
            let x = if round { (c + off[i]).rem_euclid(1.0) } else { *c };
            (if round && x > 1.0 - ONE { x - 1.0 } else { x }, i)
        }));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut groups: Vec<Vec<(f64, usize)>> = vec![];
    for x in all {
        match groups.last_mut() {
            Some(g) if x.0 - g[0].0 < ONE && !g.iter().any(|y| y.1 == x.1) => g.push(x),
            _ => groups.push(vec![x]),
        }
    }
    for (i, pieces) in s.iter_mut().enumerate() {
        let c = &own[i];
        let cut: Vec<f64> = groups.iter().map(|g| g.iter().find(|x| x.1 == i).map_or_else(|| g.iter().map(|x| x.0).sum::<f64>() / g.len() as f64, |x| x.0)).collect();
        let mut out = vec![];
        for (k, from) in cut.iter().enumerate() {
            let to = cut.get(k + 1).copied().unwrap_or(if round { cut[0] + 1.0 } else { 1.0 });
            if pieces.len() == 1 && round {
                let p = &pieces[0];
                let (x, w) = ((from - off[i]).rem_euclid(1.0), to - from);
                let t = { let q = part(p, 0.0, x); if x < 1e-12 { p.a } else if matches!(p.c, Curve::Spline(_)) { bisect(p.a, p.b, -x * p.length(), |t| p.c.length(p.a, t) - x * p.length()) } else { q.b } };
                out.push(part(&begun(p, t), 0.0, w));
                continue;
            }
            // (In one edge, as its own corners are all among these.)
            let m = (from + to) * 0.5 - off[i];
            let m = if round { m.rem_euclid(1.0) } else { m };
            let j = c.partition_point(|c| *c <= m).saturating_sub(1);
            let (lo, hi) = (c[j], c.get(j + 1).copied().unwrap_or(1.0));
            let (a, b) = ((m - (to - from) * 0.5 - lo) / (hi - lo), (m + (to - from) * 0.5 - lo) / (hi - lo));
            let near = |x: f64| if x < 1e-9 { 0.0 } else if x > 1.0 - 1e-9 { 1.0 } else { x };
            let (a, b) = (near(a), near(b));
            out.push(if (a, b) == (0.0, 1.0) { pieces[j].clone() } else { part(&pieces[j], a, b) });
        }
        *pieces = out;
    }
}

/// Edges divided to be as many as there are spans in `g` (parts of the whole
/// length, from 0 to 1), their own corners staying.
fn divided(own: &[Piece], g: &[f64]) -> Vec<Piece> {
    let (n, m) = (g.len() - 1, own.len());
    if n == m {
        return own.to_vec();
    }
    let all: f64 = own.iter().map(Piece::length).sum();
    let mut idx = vec![0];
    let mut at = 0.0;
    for j in 1..m {
        at += own[j - 1].length() / all;
        let (lo, hi) = (idx[j - 1] + 1, n - (m - j));
        let k = (lo..=hi).min_by(|a, b| (g[*a] - at).abs().total_cmp(&(g[*b] - at).abs())).unwrap_or(lo);
        idx.push(k);
    }
    idx.push(n);
    let mut out = vec![];
    for j in 0..m {
        let (a, b) = (idx[j], idx[j + 1]);
        let w = g[b] - g[a];
        for k in a..b {
            out.push(if b - a == 1 { own[j].clone() } else { part(&own[j], (g[k] - g[a]) / w, (g[k + 1] - g[a]) / w) });
        }
    }
    out
}

/// A flat surface, if all of these points are in one.
pub(crate) fn flat(s: &Sheet) -> Option<(Surf, bool)> {
    let o = s.cps[0];
    let a = s.cps.iter().copied().max_by(|a, b| a.distance_squared(o).total_cmp(&b.distance_squared(o)))? - o;
    let n = s.cps.iter().map(|p| a.cross(*p - o)).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?.try_normalize()?;
    if s.cps.iter().any(|p| (*p - o).dot(n).abs() > 1e-9 * (1.0 + a.length())) {
        return None;
    }
    let [(a, b), (c, d)] = s.range();
    // The way its own normal goes, all over.
    let mut k = 0.0;
    for x in [0.21, 0.5, 0.83] {
        for y in [0.21, 0.5, 0.83] {
            let e = s.eval(a + (b - a) * x, c + (d - c) * y);
            let m = e[1].cross(e[2]).dot(n);
            if m * k < 0.0 {
                return None;
            }
            k += m;
        }
    }
    Some((Surf::plane(o, if k < 0.0 { -n } else { n }), false))
}

/// The surface straight from one edge to another, as simple as it can be.
fn between(a: &Option<Piece>, b: &Option<Piece>, at: [DVec3; 2]) -> Option<(Surf, bool)> {
    if let (Some(p), q) | (q, Some(p)) = (a, b) {
        if let Curve::Circle { f, r } = &p.c {
            let z = f.z;
            let o = if a.is_some() { at } else { [at[1], at[0]] };
            let other = match q {
                Some(Piece { c: Curve::Circle { f: g, r: s }, a: x, b: y }) => {
                    (g.z.dot(z) > 1.0 - 1e-12 && (y - x - p.b + p.a).abs() < 1e-9 && (o[0] - f.o).normalize().distance((o[1] - g.o).normalize()) < 1e-8).then_some((g.o, *s))
                }
                Some(_) => None,
                None => Some((o[1], 0.0)),
            };
            if let Some((c, _)) = other.filter(|(c, _)| { let d = *c - f.o; (d - z * d.dot(z)).length() < 1e-8 * (1.0 + r) }) {
                let (from, to) = (if a.is_some() { o[0] } else { o[1] }, if a.is_some() { o[1] } else { o[0] });
                if c.distance(f.o) > 1e-9 {
                    let (l, x, y) = Curve::line(from, to)?;
                    let (s, against) = turned_surface(&l, x, y, f.o, z, p.b - p.a)?;
                    return Some((s, !against));
                }
            }
        }
    }
    None
}

fn straight(a: &Spline, b: &Spline) -> Res<(Surf, bool)> {
    let c = Spline::alike(&[a.clone(), b.clone()]);
    let s = Sheet::skinned(&c, &[0.0, 1.0], true, false).ok_or("no surface runs through the sections")?;
    Ok(flat(&s).unwrap_or((Surf::Sheet(s.into()), false)))
}

/// The surface straight from one edge to another, and whether its outside is
/// against its normal if that is the first edge's way x the way across.
pub(crate) fn strip(a: &Piece, b: &Piece) -> Res<(Surf, bool)> {
    let at = [a.ends()[0], b.ends()[0]];
    match between(&Some(a.clone()), &Some(b.clone()), at) {
        Some(x) => Ok(x),
        None => straight(&a.c.spline(a.a, a.b), &b.c.spline(b.a, b.b)),
    }
}

/// The faces through sections, smoothly or straight from one to the next.
pub fn loft(s: &[Vec<Piece>], round: bool, ruled: bool, tips: [Option<DVec3>; 2]) -> Res<Grid> {
    let n = s[0].len();
    let m = s.len() + tips.iter().flatten().count();
    if m < 2 {
        return Err("a loft goes through two sections at least".into());
    }
    let lead = tips[0].is_some() as usize;
    let cols = if round { n } else { n + 1 };
    let tip = |i: usize| if i == 0 && lead == 1 { tips[0] } else if i + 1 == m { tips[1] } else { None };
    let cross: Vec<Vec<Option<Piece>>> = (0..m).map(|i| (0..n).map(|k| if tip(i).is_some() { None } else { Some(s[i - lead][k].clone()) }).collect()).collect();
    let corner: Vec<Vec<DVec3>> = (0..m).map(|i| (0..cols).map(|k| tip(i).unwrap_or_else(|| if k < n { s[i - lead][k].ends()[0] } else { s[i - lead][n - 1].ends()[1] })).collect()).collect();
    // The curves of each column, made alike.
    let mut rows: Vec<Vec<Spline>> = vec![];
    for k in 0..n {
        let c: Vec<Spline> = s.iter().map(|s| s[k].c.spline(s[k].a, s[k].b)).collect();
        let mut c = if ruled && s.len() > 2 { c } else { Spline::alike(&c) };
        for (end, t) in tips.iter().enumerate() {
            if let Some(t) = t {
                let like = if end == 0 { &c[0] } else { c.last().unwrap() };
                let p = Spline { cps: vec![*t; like.cps.len()], ..like.clone() };
                if end == 0 { c.insert(0, p) } else { c.push(p) }
            }
        }
        rows.push(c);
    }
    let mut at = vec![0.0];
    for i in 1..m {
        let far = |x: &Spline, y: &Spline| {
            let ((a, b), (c, d)) = (x.range(), y.range());
            [0.1, 0.5, 0.9].iter().map(|k| x.eval(a + (b - a) * k)[0].distance(y.eval(c + (d - c) * k)[0])).sum::<f64>() / 3.0
        };
        let d = rows.iter().map(|c| far(&c[i - 1], &c[i])).sum::<f64>() / n as f64;
        if d < 1e-7 {
            return Err("two of the sections are in one place".into());
        }
        at.push(at[i - 1] + d);
    }
    let line = |a: DVec3, b: DVec3| Curve::line(a, b).map_or(Rail::Still, |(c, a, b)| Rail::Along(Piece { c, a, b }));
    let closed = |x: &Surf| round && n == 1 && x.period_u().is_some();
    if ruled || m == 2 {
        let (mut side, mut rail) = (vec![], vec![]);
        for i in 0..m - 1 {
            let mut f = vec![];
            for k in 0..n {
                let found = match between(&cross[i][k], &cross[i + 1][k], [corner[i][k], corner[i + 1][k]]) {
                    Some(x) => x,
                    None => straight(&rows[k][i], &rows[k][i + 1])?,
                };
                f.push(Some(found));
            }
            let smooth = closed(&f[0].as_ref().unwrap().0);
            rail.push((0..cols).map(|k| if smooth { Rail::Smooth } else { line(corner[i][k], corner[i + 1][k]) }).collect());
            side.push(f);
        }
        return Ok(Grid { cross, corner, side, rail, round, whole: false });
    }
    let mut side = vec![];
    let mut sheets = vec![];
    for c in &rows {
        let s = Sheet::skinned(c, &at, false, false).ok_or("no surface runs through the sections")?;
        side.push(Some(flat(&s).unwrap_or((Surf::Sheet(s.clone().into()), false))));
        sheets.push(s);
    }
    let smooth = closed(&side[0].as_ref().unwrap().0);
    let rail = (0..cols)
        .map(|k| {
            if smooth {
                return Rail::Smooth;
            }
            let s = &sheets[k.min(n - 1)];
            let [(a, b), _] = s.range();
            let c = s.iso(true, if k < n { a } else { b });
            let (a, b) = c.range();
            // Straight ones as lines.
            let (p, q) = (c.cps[0], *c.cps.last().unwrap());
            let d = (q - p).normalize_or_zero();
            if c.cps.iter().all(|x| (*x - p - d * (*x - p).dot(d)).length() < 1e-9 * (1.0 + p.distance(q))) {
                return line(p, q);
            }
            Rail::Along(Piece { c: Curve::Spline(c), a, b })
        })
        .collect();
    let pick = |v: &Vec<Vec<Option<Piece>>>| vec![v[0].clone(), v[m - 1].clone()];
    Ok(Grid { cross: pick(&cross), corner: vec![corner[0].clone(), corner[m - 1].clone()], side: vec![side], rail: vec![rail], round, whole: false })
}

/// A solid through closed sections, its ends flat or points.
pub fn lofted(s: &[Vec<Piece>], round: bool, ruled: bool, tips: [Option<DVec3>; 2]) -> Res<Body> {
    if !round {
        return Err("each section must close a loop".into());
    }
    let w = weave(&loft(s, round, ruled, tips)?);
    let mut f = vec![];
    for (end, t) in w.ends.iter().zip(tips) {
        if t.is_none() {
            f.push(cap(&[end])?);
        }
    }
    f.extend(w.faces);
    let b = outward(Body::new(f));
    crate::boolean::sound(&b)?;
    Ok(b)
}

/// The wall between two lofts: with its ends closed, the inner one a space
/// within, or open.
pub fn wall(outer: &[Vec<Piece>], inner: &[Vec<Piece>], ruled: bool, closed: bool) -> Res<Body> {
    if closed {
        let (a, b) = (lofted(outer, true, ruled, [None; 2])?, lofted(inner, true, ruled, [None; 2])?);
        return Ok(Body::new(a.faces.iter().cloned().chain(b.turned().faces).collect()));
    }
    let (a, b) = (weave(&loft(outer, true, ruled, [None; 2])?), weave(&loft(inner, true, ruled, [None; 2])?));
    let b: (Vec<F>, [Loop; 2]) = (Body::new(b.faces).turned().faces, b.ends.map(|l| back(&l)));
    let mut f = vec![cap(&[&a.ends[0], &b.1[0]])?, cap(&[&a.ends[1], &b.1[1]])?];
    f.extend(a.faces);
    f.extend(b.0);
    let b = outward(Body::new(f));
    crate::boolean::sound(&b)?;
    Ok(b)
}
