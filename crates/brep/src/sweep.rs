//! Profiles moved along a path. Where the path is straight or an arc the
//! faces are exact; elsewhere splines run along it.

use crate::blend::half;
use crate::boolean::{Op, combine};
use crate::curve::Curve;
use crate::make::*;
use crate::math::*;
use crate::nurbs::{Sheet, Spline};
use crate::skin::{Grid, Rail, cap, flat, outward, weave};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DQuat, DVec3};

/// How the profile turns on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turning {
    /// It only moves.
    None,
    /// About this direction only, as the path turns seen along it.
    About(DVec3),
    /// With the path, not about it.
    With,
}

/// How far what is moved may be from where it should be.
const NEAR: f64 = 2e-6;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Move,
    /// About an axis, by an angle.
    Turn(DVec3, DVec3, f64),
    Free,
}

/// A piece of the path with how things turn along it.
struct Leg {
    p: Piece,
    kind: Kind,
    /// The rotation where it begins.
    r: DMat3,
    law: Turning,
    /// For `With`: rotations from the beginning at even steps.
    steps: Vec<DMat3>,
    /// More turning about the path: radians at the beginning and the end.
    twist: (f64, f64),
}

fn tangent(p: &Piece, t: f64) -> DVec3 {
    p.c.tangent(t)
}

/// `t` without its part along `up`, as a unit vector.
fn level(t: DVec3, up: DVec3) -> Option<DVec3> {
    let l = t - up * t.dot(up);
    (l.length() > 1e-7).then(|| l.normalize())
}

/// The rotation about `up` between two ways to go.
fn about(a: DVec3, b: DVec3, up: DVec3) -> DMat3 {
    match (level(a, up), level(b, up)) {
        (Some(x), Some(y)) => {
            let m = |x: DVec3| DMat3::from_cols(x, up.cross(x), up);
            m(y) * m(x).transpose()
        }
        _ => DMat3::IDENTITY,
    }
}

/// The frame carried from a point of a curve to another by two reflections.
fn carried(p0: DVec3, t0: DVec3, p1: DVec3, t1: DVec3) -> DMat3 {
    let flip = |n: DVec3| {
        let l = n.length_squared();
        if l < 1e-30 { DMat3::IDENTITY } else { DMat3::IDENTITY - DMat3::from_cols(n * n.x, n * n.y, n * n.z) * (2.0 / l) }
    };
    let a = flip(p1 - p0);
    flip(t1 - a * t0) * a
}

/// The frame's rotation at even steps along a curve.
fn steps(p: &Piece) -> Vec<DMat3> {
    let n = (p.c.pieces(p.a, p.b).len() * 12).max(128);
    let at = |i: usize| p.a + (p.b - p.a) * i as f64 / n as f64;
    let mut v = vec![DMat3::IDENTITY];
    for i in 0..n {
        let (a, b) = (at(i), at(i + 1));
        v.push(carried(p.c.p(a), tangent(p, a), p.c.p(b), tangent(p, b)) * v[i]);
    }
    v
}

impl Leg {
    fn new(p: Piece, law: Turning) -> Leg {
        let mut l = Leg { kind: Kind::Free, r: DMat3::IDENTITY, law, steps: vec![], twist: (0.0, 0.0), p };
        let span = l.p.b - l.p.a;
        l.kind = match (&l.p.c, law) {
            (Curve::Line { .. }, _) => Kind::Move,
            (_, Turning::None) => Kind::Free,
            (Curve::Circle { f, .. }, Turning::With) => Kind::Turn(f.o, f.z, span),
            (Curve::Circle { f, .. }, Turning::About(u)) if f.z.cross(u).length() < ANG => Kind::Turn(f.o, f.z, span),
            _ => Kind::Free,
        };
        if l.kind == Kind::Free && law == Turning::With {
            l.steps = steps(&l.p);
        }
        l
    }
    /// The rotation at a parameter.
    fn at(&self, t: f64) -> DMat3 {
        let (a, b) = (self.p.a, self.p.b);
        let m = match (self.kind, self.law) {
            (Kind::Move, _) | (_, Turning::None) => DMat3::IDENTITY,
            (Kind::Turn(_, z, w), _) => DMat3::from_axis_angle(z, w * (t - a) / (b - a)),
            (_, Turning::About(u)) => about(tangent(&self.p, a), tangent(&self.p, t), u),
            _ => {
                let n = self.steps.len() - 1;
                let i = ((((t - a) / (b - a)) * n as f64).floor().max(0.0) as usize).min(n);
                let s = a + (b - a) * i as f64 / n as f64;
                carried(self.p.c.p(s), tangent(&self.p, s), self.p.c.p(t), tangent(&self.p, t)) * self.steps[i]
            }
        };
        let m = m * self.r;
        let w = self.twist.0 + (self.twist.1 - self.twist.0) * (t - a) / (b - a);
        if w == 0.0 { m } else { DMat3::from_axis_angle(tangent(&self.p, t), w) * m }
    }
    /// How fast it turns there.
    fn spin(&self, t: f64) -> DVec3 {
        let [_, d, e] = self.p.c.eval(t);
        let l = d.length();
        let g = d / l;
        let dg = (e - g * e.dot(g)) / l;
        let w = match (self.kind, self.law) {
            (Kind::Move, _) | (_, Turning::None) => DVec3::ZERO,
            (Kind::Turn(_, z, w), _) => z * (w / (self.p.b - self.p.a)),
            (_, Turning::About(u)) => {
                let (x, dx) = (g - u * g.dot(u), dg - u * dg.dot(u));
                let q = x.length_squared();
                if q < 1e-14 { DVec3::ZERO } else { u * (u.dot(x.cross(dx)) / q) }
            }
            _ => g.cross(dg),
        };
        w + g * ((self.twist.1 - self.twist.0) / (self.p.b - self.p.a))
    }
    fn end_tangent(&self) -> DVec3 {
        tangent(&self.p, self.p.b)
    }
    fn start_tangent(&self) -> DVec3 {
        tangent(&self.p, self.p.a)
    }
    /// Where the profile is at a parameter; `o` is where the path begins.
    fn place(&self, o: DVec3, t: f64) -> Tr {
        let m = self.at(t);
        Tr { m, s: 1.0, t: self.p.c.p(t) - m * o }
    }
}

/// Parameters close enough for the points to be where they should.
fn stations(l: &Leg, o: DVec3, pts: &[DVec3]) -> Vec<f64> {
    let turn = match &l.p.c {
        Curve::Spline(_) => 0.0,
        _ => l.p.b - l.p.a,
    };
    let first = match &l.p.c {
        Curve::Spline(s) => {
            let mut v: Vec<f64> = s.breaks().into_iter().filter(|t| *t > l.p.a + 1e-9 && *t < l.p.b - 1e-9).collect();
            v.insert(0, l.p.a);
            v.push(l.p.b);
            v
        }
        _ => {
            let n = (turn / 0.35).ceil().max(2.0) as usize;
            (0..=n).map(|i| if i == n { l.p.b } else { l.p.a + turn * i as f64 / n as f64 }).collect()
        }
    };
    let state = |t: f64| {
        let (m, w, c) = (l.place(o, t), l.spin(t), l.p.c.eval(t));
        pts.iter().map(|p| { let q = m.p(*p); (q, w.cross(q - c[0]) + c[1]) }).collect::<Vec<_>>()
    };
    let mut out = vec![first[0]];
    let mut left: Vec<(f64, f64, u32)> = first.windows(2).rev().map(|w| (w[0], w[1], 0)).collect();
    while let Some((a, b, depth)) = left.pop() {
        let (x, y, m) = (state(a), state(b), 0.5 * (a + b));
        let off = state(m)
            .iter()
            .zip(x.iter().zip(&y))
            .map(|(p, (x, y))| ((x.0 + y.0) * 0.5 + (x.1 - y.1) * ((b - a) / 8.0)).distance(p.0))
            .fold(0.0, f64::max);
        if off > NEAR && depth < 7 {
            left.push((m, b, depth + 1));
            left.push((a, m, depth + 1));
        } else {
            out.push(b);
        }
    }
    out
}

/// The surface a curve makes along a leg.
fn swept(l: &Leg, c: &Piece, o: DVec3, at: &[f64]) -> Option<Sheet> {
    let s = c.c.spline(c.a, c.b);
    let state: Vec<(Tr, DVec3, [DVec3; 3])> = at.iter().map(|t| (l.place(o, *t), l.spin(*t), l.p.c.eval(*t))).collect();
    let (mut cps, mut w, mut kv) = (vec![], vec![], vec![]);
    for (i, p) in s.cps.iter().enumerate() {
        let q: Vec<DVec3> = state.iter().map(|m| m.0.p(*p)).collect();
        let d: Vec<DVec3> = state.iter().zip(&q).map(|(m, q)| m.1.cross(*q - m.2[0]) + m.2[1]).collect();
        let x = Spline::hermite(at, &q, &d);
        kv = x.knots;
        w.extend(vec![s.w.get(i).copied().unwrap_or(1.0); x.cps.len()]);
        cps.extend(x.cps);
    }
    Some(Sheet::new(s.deg, 3, s.knots.clone(), kv, cps, if s.w.is_empty() { vec![] } else { w }))
}

/// Does some of a curve go back where the path goes on? Then what it makes
/// folds over: the path bends about a place within the profile.
fn back(l: &Leg, c: &Piece, o: DVec3, at: &[f64]) -> bool {
    let k = c.c.pieces(c.a, c.b);
    let pts: Vec<DVec3> = k.windows(2).flat_map(|w| [0.0, 0.25, 0.5, 0.75].map(|x| w[0] + (w[1] - w[0]) * x)).chain([c.b]).map(|t| c.c.p(t)).collect();
    at.windows(2).flat_map(|w| [w[0], 0.5 * (w[0] + w[1])]).chain(at.last().copied()).any(|t| {
        let (m, w, e) = (l.place(o, t), l.spin(t), l.p.c.eval(t));
        pts.iter().any(|p| (w.cross(m.p(*p) - e[0]) + e[1]).dot(e[1]) < -1e-6 * e[1].length_squared())
    })
}

struct Way {
    legs: Vec<Leg>,
    o: DVec3,
    /// Does the profile come back to where it began?
    whole: bool,
    /// For each joint (between a leg and the next): the plane of a mitre.
    mitre: Vec<Option<(DVec3, DVec3)>>,
}

fn way(spine: &[Piece], closed: bool, law: Turning) -> Res<Way> {
    let mut law = law;
    // Along screws it goes with them.
    if let (Turning::With, Some(Curve::Helix { f, .. })) = (law, spine.first().map(|p| &p.c)) {
        if spine.iter().all(|p| matches!(&p.c, Curve::Helix { f: g, .. } if g.z.cross(f.z).length() < 1e-9)) {
            law = Turning::About(f.z);
        }
    }
    let mut spine = spine.to_vec();
    if closed && spine.len() == 1 {
        let p = spine.remove(0);
        let m = 0.5 * (p.a + p.b);
        spine = vec![Piece { c: p.c.clone(), a: p.a, b: m }, Piece { c: p.c, a: m, b: p.b }];
    }
    let mut legs: Vec<Leg> = spine.into_iter().map(|p| Leg::new(p, law)).collect();
    let n = legs.len();
    let joint = |a: DVec3, b: DVec3| match law {
        Turning::None => DMat3::IDENTITY,
        Turning::About(u) => about(a, b, u),
        Turning::With => DMat3::from_quat(DQuat::from_rotation_arc(a, b)),
    };
    let mut mitre = vec![];
    for i in 0..n {
        let end = legs[i].end_tangent();
        let r = legs[i].at(legs[i].p.b);
        let last = i + 1 == n;
        if last && !closed {
            break;
        }
        let j = (i + 1) % n;
        let start = legs[j].start_tangent();
        let c = end.dot(start);
        if c < -0.97 {
            return Err("the path turns back on itself".into());
        }
        mitre.push((c < 1.0 - 1e-9).then(|| (legs[i].p.c.p(legs[i].p.b), (end + start).normalize())));
        if !last {
            legs[j].r = joint(end, start) * r;
        } else {
            // What is missing to come back as it set out.
            let m = joint(end, start) * r;
            let q = m * start.any_orthonormal_vector();
            let off = angle_about(start, start.any_orthonormal_vector(), q);
            let off = if off > PI { off - TAU } else { off };
            if off.abs() > 1e-9 {
                if law != Turning::With {
                    return Err("the profile does not come back as it set out".into());
                }
                let l: Vec<f64> = legs.iter().map(|l| l.p.length()).collect();
                let all: f64 = l.iter().sum();
                let mut s = 0.0;
                for (leg, l) in legs.iter_mut().zip(l) {
                    leg.twist = (-off * s / all, -off * (s + l) / all);
                    s += l;
                    leg.steps = steps(&leg.p);
                    leg.kind = Kind::Free;
                }
            }
        }
    }
    let o = legs[0].p.c.p(legs[0].p.a);
    Ok(Way { legs, o, whole: closed, mitre })
}

/// Carried along `d` onto a plane.
fn onto(p: &Piece, d: DVec3, (o, n): (DVec3, DVec3)) -> Piece {
    let f = |q: DVec3| q + d * ((o - q).dot(n) / d.dot(n));
    if let Curve::Line { .. } = p.c {
        let [a, b] = p.ends();
        if let Some((c, a, b)) = Curve::line(f(a), f(b)) {
            return Piece { c, a, b };
        }
    }
    let s = p.c.spline(p.a, p.b).map(f);
    let (a, b) = s.range();
    Piece { c: Curve::Spline(s), a, b }
}

/// The faces one chain of edges makes along the way.
fn grid(w: &Way, prof: &[Piece], round: bool) -> Res<Grid> {
    let (n, rows) = (prof.len(), w.legs.len() + 1);
    let cols = if round { n } else { n + 1 };
    let mut pts: Vec<DVec3> = prof.iter().map(|p| p.ends()[0]).collect();
    if !round {
        pts.push(prof[n - 1].ends()[1]);
    }
    let many: Vec<DVec3> = prof.iter().flat_map(|p| p.c.spline(p.a, p.b).cps).collect();
    // The sections at the joints.
    let mut cross: Vec<Vec<Option<Piece>>> = vec![];
    let mut corner: Vec<Vec<DVec3>> = vec![];
    for i in 0..rows {
        let (l, t) = if i + 1 == rows { (&w.legs[i - 1], w.legs[i - 1].p.b) } else { (&w.legs[i], w.legs[i].p.a) };
        let m = l.place(w.o, t);
        let cut = if i == 0 { if w.whole { w.mitre[rows - 2] } else { None } } else { w.mitre.get(i - 1).copied().flatten() };
        let d = tangent(&l.p, t);
        let set = |p: &Piece| match cut {
            Some(c) => onto(&p.map(&m), d, c),
            None => p.map(&m),
        };
        cross.push(prof.iter().map(|p| Some(set(p))).collect());
        corner.push(pts.iter().map(|p| { let q = m.p(*p); cut.map_or(q, |(o, n)| q + d * ((o - q).dot(n) / d.dot(n))) }).collect());
    }
    if w.whole {
        (cross[rows - 1], corner[rows - 1]) = (cross[0].clone(), corner[0].clone());
    }
    let (mut side, mut rail) = (vec![], vec![]);
    for (i, l) in w.legs.iter().enumerate() {
        let m = l.place(w.o, l.p.a);
        let here: Vec<Piece> = prof.iter().map(|p| p.map(&m)).collect();
        let at = if l.kind == Kind::Free { stations(l, w.o, &many) } else { vec![] };
        // Screws keep their shape.
        let screw = match (&l.p.c, l.law) {
            (Curve::Helix { f, dr, rise, .. }, Turning::About(u)) if *dr == 0.0 && l.twist == (0.0, 0.0) && f.z.cross(u).length() < 1e-9 => Some((*f, *rise)),
            _ => None,
        };
        let (mut f, mut sheets) = (vec![], vec![]);
        for c in &here {
            f.push(match l.kind {
                Kind::Move => {
                    let d = l.start_tangent();
                    let far = if w.mitre.iter().any(Option::is_some) { many.iter().map(|p| p.distance(w.o)).fold(0.0, f64::max) * 9.0 } else { 0.0 };
                    let c = c.map(&Tr::translation(-d * far));
                    if let Curve::Line { d: e, .. } = &c.c {
                        if e.cross(d).length() < 1e-9 {
                            return Err("an edge of the profile runs along the path".into());
                        }
                    }
                    // Here the axis of a round face runs along the path.
                    Some(match moved_surface(&c.c, c.a, c.b, d, l.p.length() + 2.0 * far) {
                        (Surf::Cylinder { f, r }, against) => (Surf::Cylinder { f: Frame::with_x(f.o, d, f.x), r }, against),
                        s => s,
                    })
                }
                Kind::Turn(o, z, a) => {
                    let off = |p: DVec3| p - o - z * (p - o).dot(z);
                    let x = off(l.p.c.p(l.p.a));
                    if c.c.pieces(c.a, c.b).iter().any(|t| off(c.c.p(*t)).dot(x) < -1e-6 * x.length()) {
                        return Err("the path bends more tightly than the profile is wide".into());
                    }
                    turned_surface(&c.c, c.a, c.b, o, z, a)
                }
                Kind::Free => {
                    let c = c.map(&back_to(&m));
                    if back(l, &c, w.o, &at) {
                        return Err("the path bends more tightly than the profile is wide".into());
                    }
                    let s = swept(l, &c, w.o, &at).ok_or("no surface runs along the path")?;
                    let x = match (&screw, &cross[i][sheets.len()]) {
                        (Some((g, _)), Some(Piece { c: Curve::Line { o, d }, .. })) if d.cross(g.z).length() < 1e-9 => {
                            let r = (*o - g.o - g.z * (*o - g.o).dot(g.z)).length();
                            let e = { let [(a, b), (c, d)] = s.range(); s.eval(0.5 * (a + b), 0.5 * (c + d)) };
                            let y = Surf::Cylinder { f: *g, r };
                            let against = y.normal_at(e[0]).dot(e[1].cross(e[2])) < 0.0;
                            (y, against)
                        }
                        _ => flat(&s).unwrap_or((Surf::Sheet(s.clone().into()), false)),
                    };
                    sheets.push(s);
                    Some(x)
                }
            });
        }
        let smooth = round && n == 1 && f[0].as_ref().is_some_and(|(s, _)| if let Kind::Turn(..) = l.kind { s.period_v().is_some() } else { s.period_u().is_some() });
        let mut r = vec![];
        for k in 0..cols {
            if smooth {
                r.push(Rail::Smooth);
                continue;
            }
            let (p, q) = (corner[i][k], corner[i + 1][k]);
            r.push(match l.kind {
                Kind::Move => {
                    let (c, a, b) = Curve::line(p, q).filter(|c| matches!(&c.0, Curve::Line { d, .. } if d.dot(l.start_tangent()) > 0.0)).ok_or("the path is too short between its corners for the profile")?;
                    Rail::Along(Piece { c, a, b })
                }
                Kind::Turn(o, z, a) => {
                    let h = o + z * (p - o).dot(z);
                    if p.distance(h) < TOL { Rail::Still } else { Rail::Along(Piece { c: Curve::Circle { f: Frame::with_x(h, z, p - h), r: p.distance(h) }, a: 0.0, b: a }) }
                }
                Kind::Free => {
                    if let Some((g, rise)) = screw {
                        let h = g.o + g.z * (p - g.o).dot(g.z);
                        let r = p.distance(h);
                        if r < TOL {
                            let (c, a, b) = Curve::line(p, q).ok_or("the path does not move on")?;
                            Rail::Along(Piece { c, a, b })
                        } else {
                            Rail::Along(Piece { c: Curve::Helix { f: Frame::with_x(h, g.z, p - h), r, dr: 0.0, rise }, a: 0.0, b: l.p.b - l.p.a })
                        }
                    } else {
                        let s: &Sheet = &sheets[k.min(n - 1)];
                        let [(a, b), _] = s.range();
                        let c = s.iso(true, if k < n { a } else { b });
                        let (a, b) = c.range();
                        Rail::Along(Piece { c: Curve::Spline(c), a, b })
                    }
                }
            });
        }
        side.push(f);
        rail.push(r);
    }
    Ok(Grid { cross, corner, side, rail, round, whole: w.whole })
}

/// The other way about.
fn back_to(m: &Tr) -> Tr {
    let r = m.m.transpose();
    Tr { m: r, s: 1.0, t: -(r * m.t) }
}

/// Flat faces moved along a path.
pub fn sweep(profile: &[F], spine: &[Piece], closed: bool, law: Turning) -> Res<Body> {
    let mut out: Vec<F> = vec![];
    for f in profile {
        out.extend(one(f, spine, closed, law)?.faces);
    }
    Ok(Body::new(out))
}

fn one(f: &F, spine: &[Piece], closed: bool, law: Turning) -> Res<Body> {
    // All the way round an arc's axis.
    if let [Piece { c: Curve::Circle { f: g, .. }, a, b }] = spine {
        let turns = match law {
            Turning::With => true,
            Turning::About(u) => u.cross(g.z).length() < ANG,
            Turning::None => false,
        };
        if closed && turns && b - a > TAU - 1e-9 {
            if let Ok(b) = turn(f, g.o, g.z, TAU) {
                return Ok(b);
            }
        }
    }
    let w = way(spine, closed, law)?;
    // Corners that are not between two lines: the runs up to them, cut at
    // the plane halfway and put together.
    let n = w.legs.len();
    let hard = |i: usize| w.mitre.get(i).copied().flatten().filter(|_| !(w.legs[i].kind == Kind::Move && w.legs[(i + 1) % n].kind == Kind::Move));
    if (0..n).any(|i| hard(i).is_some()) {
        if closed {
            return Err("a closed path may have corners between straight lines only".into());
        }
        return runs(f, &w, law, &hard);
    }
    let mut rims = [vec![], vec![]];
    let mut faces = vec![];
    for l in &f.loops {
        let prof: Vec<Piece> = l.iter().map(|c| if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() }).collect();
        let v = weave(&grid(&w, &prof, true)?);
        faces.extend(v.faces);
        for (r, e) in rims.iter_mut().zip(v.ends) {
            r.push(e);
        }
    }
    let mut all = vec![];
    if !w.whole {
        for r in &rims {
            all.push(cap(&r.iter().collect::<Vec<_>>())?);
        }
    }
    all.extend(faces);
    let b = outward(Body::new(all));
    crate::boolean::sound(&b)?;
    Ok(b)
}

fn runs(f: &F, w: &Way, law: Turning, hard: &dyn Fn(usize) -> Option<(DVec3, DVec3)>) -> Res<Body> {
    let far = f.cos().flat_map(|c| c.e.c.spline(c.e.a, c.e.b).cps).map(|p| p.distance(w.o)).fold(0.0, f64::max);
    let n = w.legs.len();
    let mut whole: Option<Body> = None;
    let mut first = 0;
    for i in 0..n {
        let end = hard(i);
        if end.is_none() && i + 1 < n {
            continue;
        }
        let begin = if first > 0 { hard(first - 1) } else { None };
        let mut p: Vec<Piece> = w.legs[first..=i].iter().map(|l| l.p.clone()).collect();
        let more = |cut: (DVec3, DVec3), t: DVec3| far * (1.0 - cut.1.dot(t).powi(2)).max(0.0).sqrt() / cut.1.dot(t) * 1.05 + 0.01 * far;
        // Straight on past the corners.
        let (a, b) = (w.legs[first].start_tangent(), w.legs[i].end_tangent());
        let mut start = w.legs[first].place(w.o, w.legs[first].p.a);
        if let Some(c) = begin {
            let l = more(c, a);
            let o = p[0].ends()[0];
            let (c, x, y) = Curve::line(o - a * l, o).ok_or("the path cannot be followed")?;
            p.insert(0, Piece { c, a: x, b: y });
            start.t -= a * l;
        }
        if let Some(c) = end {
            let l = more(c, b);
            let o = p.last().unwrap().ends()[1];
            let (c, x, y) = Curve::line(o, o + b * l).ok_or("the path cannot be followed")?;
            p.push(Piece { c, a: x, b: y });
        }
        let g = Body::new(vec![f.clone()]).map(&start, false).faces[0].clone();
        let mut b = one(&g, &p, false, law)?;
        let room = b.bbox().grow(far);
        for (c, s) in [(begin, -1.0), (end, 1.0)] {
            if let Some((o, n)) = c {
                b = combine(&b, &half(o, n * s, &room), Op::Cut)?.body;
            }
        }
        whole = Some(match whole {
            None => b,
            Some(a) => combine(&a, &b, Op::Join)?.body,
        });
        first = i + 1;
    }
    whole.ok_or("there is no path".into())
}

/// The open surface a chain of edges makes.
pub fn surface(prof: &[Piece], round: bool, spine: &[Piece], closed: bool, law: Turning) -> Res<Body> {
    let w = way(spine, closed, law)?;
    Ok(Body::new(weave(&grid(&w, prof, round)?).faces))
}

/// The surface a chain of edges makes turning about an axis.
pub fn turned(prof: &[Piece], round: bool, o: DVec3, z: DVec3, angle: f64) -> Res<Body> {
    let z = z.try_normalize().ok_or("that is no axis")? * if angle < 0.0 { -1.0 } else { 1.0 };
    let whole = angle.abs() > TAU - 1e-9;
    let angle = if whole { TAU } else { angle.abs() };
    if angle < 1e-9 {
        return Err("no angle to turn by".into());
    }
    let off = |p: DVec3| p - o - z * (p - o).dot(z);
    let all: Vec<DVec3> = prof.iter().flat_map(|c| c.c.pieces(c.a, c.b).into_iter().map(|t| off(c.c.p(t))).collect::<Vec<_>>()).collect();
    let x = all.iter().copied().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).filter(|x| x.length() > TOL).ok_or("the profile lies on the axis")?;
    if all.iter().any(|p| p.dot(x) < -1e-6 * x.length()) {
        return Err("the profile crosses the axis".into());
    }
    let n = prof.len();
    let mut pts: Vec<DVec3> = prof.iter().map(|p| p.ends()[0]).collect();
    if !round {
        pts.push(prof[n - 1].ends()[1]);
    }
    if whole {
        // Rings instead of the profile itself.
        let on: Vec<Option<(V, E)>> = pts
            .iter()
            .map(|p| {
                let h = o + z * (*p - o).dot(z);
                (p.distance(h) > TOL).then(|| {
                    let v = vert(*p);
                    (v.clone(), edge(Curve::Circle { f: Frame::with_x(h, z, *p - h), r: p.distance(h) }, 0.0, TAU, v.clone(), v))
                })
            })
            .collect();
        let mut f = vec![];
        for (k, c) in prof.iter().enumerate() {
            let Some((s, flip)) = turned_surface(&c.c, c.a, c.b, o, z, TAU) else { continue };
            let mut l: Vec<Loop> = vec![];
            if !(round && n == 1) {
                l.extend(on[(k + 1) % on.len()].iter().map(|e| vec![Co::new(&e.1, true)]));
                l.extend(on[k].iter().map(|e| vec![Co::new(&e.1, false)]));
            }
            f.push(face(s, flip, l));
        }
        return Ok(Body::new(f));
    }
    let leg = |angle: f64| Leg { p: Piece { c: Curve::Circle { f: Frame::with_x(o, z, x), r: 1.0 }, a: 0.0, b: angle }, kind: Kind::Turn(o, z, angle), r: DMat3::IDENTITY, law: Turning::About(z), steps: vec![], twist: (0.0, 0.0) };
    let w = Way { o: o + Frame::with_x(o, z, x).x, legs: vec![leg(angle)], whole: false, mitre: vec![] };
    Ok(Body::new(weave(&grid(&w, prof, round)?).faces))
}
