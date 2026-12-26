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
use glam::{DMat3, DVec2, DVec3};
use crate::hash::HashMap;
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
    /// The way along which it changes, and where it may do so suddenly: flat
    /// faces are measured along it and square to it.
    pub along: Option<DVec3>,
    /// Where it happens, and how far about that: however small on something
    /// large.
    pub about: Vec<(DVec3, f64)>,
    /// What a surface becomes, where that is known to be something plain.
    pub known: &'a dyn Fn(&Surf) -> Option<Surf>,
}

/// Parameters between which something happens within `r` of `p`, at `t` of a
/// line, which comes round again after `turn` if it is not 0.
fn close_by(breaks: &mut Vec<f64>, at: &dyn Fn(f64) -> [DVec3; 2], t: f64, (p, r): (DVec3, f64), turn: f64) {
    let [c, speed] = at(t);
    let (speed, off) = (speed.length(), c.distance(p));
    if speed < 1e-9 {
        return;
    }
    // (As the line goes: round a bend it is longer.)
    let end = |way: f64| {
        let want = (r * r - off * off).max(0.0).sqrt();
        let mut d = want / speed * way;
        for _ in 0..6 {
            let is = (at(t + d)[0].distance_squared(p) - off * off).max(0.0).sqrt();
            d = (d * (want / is.max(want * 0.1))).clamp(-3.0 * want / speed, 3.0 * want / speed);
        }
        t + d
    };
    let (a, b) = (breaks[0], *breaks.last().unwrap());
    let room = (b - a) * 1e-4;
    for x in [end(-1.0), end(1.0)].iter().flat_map(|x| [x - turn, *x, x + turn]) {
        if breaks.iter().all(|k| (k - x).abs() > room) && x > a && x < b {
            breaks.push(x);
        }
    }
    breaks.sort_by(f64::total_cmp);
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

/// A surface where its points go when straight lines stay straight, exactly.
fn stretched(s: &Surf, reach: impl Fn() -> (DVec2, DVec2), to: &dyn Fn(DVec3) -> DVec3) -> Option<(Surf, bool)> {
    let o = to(DVec3::ZERO);
    let way = |v: DVec3| to(v) - o;
    if way(DVec3::X).cross(way(DVec3::Y)).dot(way(DVec3::Z)) < 1e-12 {
        return None;
    }
    match s {
        Surf::Plane { f } => {
            let (x, y) = (way(f.x), way(f.y));
            Some((Surf::Plane { f: Frame::with_x(to(f.o), x.cross(y), x) }, false))
        }
        Surf::Sheet(s) => Some((Surf::Sheet(s.map(to).into()), false)),
        s => {
            let (lo, hi) = reach();
            Some((Surf::Sheet(s.sheet((lo.x, hi.x), (lo.y, hi.y)).map(to).into()), false))
        }
    }
}

/// A curve where its points go when straight lines stay straight: with the
/// parameters of its ends.
fn stretched_curve(c: &Curve, a: f64, b: f64, to: &dyn Fn(DVec3) -> DVec3) -> Option<(Curve, f64, f64)> {
    let way = |v: DVec3| to(v) - to(DVec3::ZERO);
    let (o, p, q) = match c {
        Curve::Circle { f, r } => (to(f.o), way(f.x) * *r, way(f.y) * *r),
        Curve::Ellipse { f, a, b } => (to(f.o), way(f.x) * *a, way(f.y) * *b),
        Curve::Spline(s) => return Some((Curve::Spline(s.map(to)), a, b)),
        _ => return None,
    };
    // Its longest and its shortest way out.
    let t = 0.5 * (2.0 * p.dot(q)).atan2(p.length_squared() - q.length_squared());
    let (s, k) = t.sin_cos();
    let (x, y) = (p * k + q * s, q * k - p * s);
    let (m, n) = (x.length(), y.length());
    if m < 1e-9 || n < 1e-9 {
        return None;
    }
    let f = Frame::with_x(o, x.cross(y), x);
    Some((if (m - n).abs() < 1e-12 * m { Curve::Circle { f, r: m } } else { Curve::Ellipse { f, a: m, b: n } }, a - t, b - t))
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

/// The breaks of a spline where it changes suddenly how it bends (as between
/// the quarters of a circle): what runs through there evenly would follow it
/// but slowly. `goes`: how fast it goes, and how it bends, at a parameter.
fn loose(breaks: &[f64], deg: usize, knots: &[f64], goes: &dyn Fn(f64) -> Vec<[DVec3; 2]>) -> Vec<f64> {
    let long = breaks[breaks.len() - 1] - breaks[0];
    let jumps = |t: f64| {
        let e = long * 1e-9;
        let (a, b) = (goes(t - e), goes(t + e));
        let far = |k: usize, off: f64| a.iter().zip(&b).any(|(a, b)| a[k].distance(b[k]) > off * (a[k].length() + b[k].length()));
        !far(0, 1e-7) && far(1, 1e-4)
    };
    let inner = &breaks[1..breaks.len() - 1];
    inner.iter().copied().filter(|t| deg <= knots.iter().filter(|k| (*k - t).abs() < 1e-12 * (1.0 + t.abs())).count() + 1 && jumps(*t)).collect()
}

/// How fast a function goes at a station, by what is on either side of it.
fn speed(f: &dyn Fn(f64) -> DVec3, t: &[f64], i: usize) -> DVec3 {
    let one = |h: f64| { let g = |k: f64| f(t[i] + h * k); (g(0.0) * -25.0 + g(1.0) * 48.0 - g(2.0) * 36.0 + g(3.0) * 16.0 - g(4.0) * 3.0) / (12.0 * h) };
    let (back, on) = ((i > 0).then(|| one((t[i - 1] - t[i]) * 0.1)), (i + 1 < t.len()).then(|| one((t[i + 1] - t[i]) * 0.1)));
    match (back, on) {
        (Some(a), Some(b)) => (a + b) * 0.5,
        (a, b) => a.or(b).unwrap_or(DVec3::ZERO),
    }
}

/// The cubic through points at stations that bends evenly but at those of
/// `at`, the ends among them: there its speed is `d`.
fn even_but(t: &[f64], at: &[usize], p: &[DVec3], d: &[DVec3]) -> Option<Spline> {
    let mut all: Option<Spline> = None;
    for (k, w) in at.windows(2).enumerate() {
        let (t, p) = (&t[w[0]..=w[1]], &p[w[0]..=w[1]]);
        let s = Spline::even(t, p, &slopes(t, p, End::Clamped(d[k], d[k + 1]))?);
        all = Some(match all { Some(a) => a.then(&s), None => s });
    }
    all
}

/// Which stations those are, with both ends; none if there is nothing sudden.
fn sudden(t: &[f64], loose: &[f64]) -> Vec<usize> {
    if loose.is_empty() {
        return vec![];
    }
    (0..t.len()).filter(|i| *i == 0 || i + 1 == t.len() || loose.contains(&t[*i])).collect()
}

/// A smooth curve through where a function goes, as close as asked.
pub(crate) fn line_fit(f: &dyn Fn(f64) -> DVec3, breaks: &[f64], least: usize, closed: bool, tol: f64) -> Option<Spline> {
    line_fit_but(f, breaks, &[], least, closed, tol)
}

/// The same where it bends suddenly at the breaks `loose`.
fn line_fit_but(f: &dyn Fn(f64) -> DVec3, breaks: &[f64], loose: &[f64], least: usize, closed: bool, tol: f64) -> Option<Spline> {
    let mut per = least.max(1);
    loop {
        let t = cuts(breaks, per);
        let mut p: Vec<DVec3> = t.iter().map(|t| f(*t)).collect();
        if closed {
            *p.last_mut()? = p[0];
        }
        let at = sudden(&t, loose);
        let s = if at.is_empty() {
            Spline::even(&t, &p, &slopes(&t, &p, if closed { End::Periodic } else { End::NotAKnot })?)
        } else {
            let mut d: Vec<DVec3> = at.iter().map(|i| speed(f, &t, *i)).collect();
            if closed {
                let m = (d[0] + *d.last()?) * 0.5;
                (d[0], *d.last_mut()?) = (m, m);
            }
            even_but(&t, &at, &p, &d)?
        };
        let off = t.windows(2).map(|w| { let m = 0.5 * (w[0] + w[1]); s.eval(m)[0].distance(f(m)) }).fold(0.0, f64::max);
        if off < tol || t.len() > 600 {
            return Some(s);
        }
        per = more(per, off, tol);
    }
}

/// How many pieces instead of `n` that are off by so much: that goes down
/// with the fourth power of them.
fn more(n: usize, off: f64, tol: f64) -> usize {
    ((n as f64 * ((off / tol).powf(0.25) * 1.1).clamp(1.25, 4.0)).ceil() as usize).max(n + 1)
}

/// The surface through where a function goes at stations, smooth but at the
/// `loose` ones of them.
fn through_but(us: &[f64], vs: &[f64], loose: [&[f64]; 2], closed: [bool; 2], f: &dyn Fn(f64, f64) -> DVec3) -> Option<Sheet> {
    let (lu, lv) = (sudden(us, loose[0]), sudden(vs, loose[1]));
    if lu.is_empty() && lv.is_empty() {
        return fitted(us, vs, closed[0], closed[1], f);
    }
    let along = |t: &[f64], at: &[usize], closed: bool, mut p: Vec<DVec3>, d: &dyn Fn(usize) -> DVec3| -> Option<Spline> {
        if closed {
            *p.last_mut()? = p[0];
        }
        if at.is_empty() {
            return Some(Spline::even(t, &p, &slopes(t, &p, if closed { End::Periodic } else { End::NotAKnot })?));
        }
        let mut d: Vec<DVec3> = (0..at.len()).map(d).collect();
        if closed {
            let m = (d[0] + *d.last()?) * 0.5;
            (d[0], *d.last_mut()?) = (m, m);
        }
        even_but(t, at, &p, &d)
    };
    let row = |g: &dyn Fn(f64) -> DVec3| along(vs, &lv, closed[1], vs.iter().map(|v| g(*v)).collect(), &|k| speed(g, vs, lv[k]));
    let rows: Vec<Spline> = us.iter().map(|u| row(&|v| f(*u, v))).collect::<Option<_>>()?;
    // How fast it goes across where it is sudden that way: rows as well.
    let fast: Vec<Spline> = lu.iter().map(|i| row(&|v| speed(&|u| f(u, v), us, *i))).collect::<Option<_>>()?;
    let mut cols = vec![];
    for j in 0..rows[0].cps.len() {
        cols.push(along(us, &lu, closed[0], rows.iter().map(|r| r.cps[j]).collect(), &|k| fast[k].cps[j])?);
    }
    let cps = (0..cols[0].cps.len()).flat_map(|i| cols.iter().map(move |c| c.cps[i])).collect();
    Some(Sheet::new(3, 3, cols[0].knots.clone(), rows[0].knots.clone(), cps, vec![]))
}

/// Stations: `per[i]` pieces between breaks `i` and `i + 1`.
fn cuts_by(breaks: &[f64], per: &[usize]) -> Vec<f64> {
    let mut v: Vec<f64> = breaks.windows(2).zip(per).flat_map(|(w, n)| (0..*n).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / *n as f64)).collect();
    v.push(*breaks.last().unwrap());
    v
}

/// The same for a surface; as many rows each way as it takes, more only
/// between those breaks where it is not yet close enough.
pub fn fit(f: &dyn Fn(f64, f64) -> DVec3, bu: &[f64], bv: &[f64], least: [usize; 2], closed: [bool; 2], tol: f64) -> Option<Sheet> {
    fit_but(f, bu, bv, [&[], &[]], least, closed, tol)
}

/// The same where it bends suddenly at the breaks `loose`.
fn fit_but(f: &dyn Fn(f64, f64) -> DVec3, bu: &[f64], bv: &[f64], loose: [&[f64]; 2], least: [usize; 2], closed: [bool; 2], tol: f64) -> Option<Sheet> {
    let mut pu = vec![least[0].max(1); bu.len() - 1];
    let mut pv = vec![least[1].max(1); bv.len() - 1];
    const MOST: usize = 260;
    // Which piece between breaks a station begins.
    let owner = |per: &[usize]| per.iter().enumerate().flat_map(|(k, n)| std::iter::repeat_n(k, *n)).collect::<Vec<usize>>();
    loop {
        let (us, vs) = (cuts_by(bu, &pu), cuts_by(bv, &pv));
        let s = through_but(&us, &vs, loose, closed, f)?;
        let (nu, nv) = (us.len() - 1, vs.len() - 1);
        let (ou, ov) = (owner(&pu), owner(&pv));
        let (mut du, mut dv) = (vec![0.0f64; pu.len()], vec![0.0f64; pv.len()]);
        // Every place one way, some the other way, and the ends.
        for i in 0..nu {
            for j in (0..=nv).filter(|j| j % (nv / 24 + 1) == 0 || *j == nv) {
                let u = 0.5 * (us[i] + us[i + 1]);
                du[ou[i]] = du[ou[i]].max(s.eval(u, vs[j])[0].distance(f(u, vs[j])));
            }
        }
        for j in 0..nv {
            for i in (0..=nu).filter(|i| i % (nu / 24 + 1) == 0 || *i == nu) {
                let v = 0.5 * (vs[j] + vs[j + 1]);
                dv[ov[j]] = dv[ov[j]].max(s.eval(us[i], v)[0].distance(f(us[i], v)));
            }
        }
        let mut again = false;
        for (per, d, n) in [(&mut pu, &du, nu), (&mut pv, &dv, nv)] {
            if n < MOST * 2 {
                for (k, x) in d.iter().enumerate() {
                    if *x > tol && per[k] < MOST {
                        per[k] = more(per[k], *x, tol);
                        again = true;
                    }
                }
            }
        }
        if !again {
            return Some(s);
        }
    }
}

const FINE: Fine = Fine { chord: 0.002, angle: 0.2, relative: true };

/// The surface of a face where its points go.
fn surface(f: &Fac, c: &Change) -> Res<(Surf, bool)> {
    // (A ball as its face has it, the poles out of the way.)
    let turned = matches!(f.s, Surf::Sphere { .. }).then(|| face(f.trim().s.clone(), f.flip, f.loops.clone()));
    let f = turned.as_deref().unwrap_or(f);
    let (lo, hi) = f.trim().reach(f, false);
    let mut from: Vec<DVec3> = f.cos().flat_map(|c| c.e.c.sample(c.e.a, c.e.b, FINE).into_iter().map(|t| c.e.c.p(t)).collect::<Vec<_>>()).collect();
    from.extend(&f.trim().inside);
    let mid = f.s.eval(0.5 * (lo.x + hi.x), 0.5 * (lo.y + hi.y));
    // As closely as something may happen in the middle of it.
    let [nu, nv] = [mid[1].length() * (hi.x - lo.x), mid[2].length() * (hi.y - lo.y)].map(|l| ((l / c.step * 2.0).ceil() as usize).clamp(6, 60));
    from.extend((0..nu * nv).map(|i| f.s.p(lo.x + (hi.x - lo.x) * ((i / nv) as f64 + 0.5) / nu as f64, lo.y + (hi.y - lo.y) * ((i % nv) as f64 + 0.5) / nv as f64)));
    // (Or right where it does.)
    let about: Vec<(DVec3, f64)> = c.about.iter().map(|(p, r)| { let q = f.s.foot(*p); (q, (r * r - q.distance_squared(*p)).max(0.0).sqrt()) }).filter(|x| x.1 > 0.0).collect();
    from.extend(about.iter().map(|x| x.0));
    let to: Vec<DVec3> = from.iter().map(|p| (c.to)(*p)).collect();
    if let Some(t) = rigid(&from, &to) {
        let (s, turned) = f.s.map(&t);
        return Ok((s, f.flip != turned));
    }
    if c.straight && let Some(s) = round(&f.s, c.to) {
        return Ok((s, f.flip));
    }
    if c.straight && let Some((s, turned)) = stretched(&f.s, || (lo, hi), c.to) {
        return Ok((s, f.flip != turned));
    }
    let mut aligned = None;
    if let (Surf::Plane { f: g }, Some(z)) = (&f.s, c.along) {
        let x = z - g.z * z.dot(g.z);
        if x.length() > 1e-6 && x.normalize().dot(g.x).abs().min(x.normalize().dot(g.y).abs()) > 1e-9 {
            aligned = Some(face(Surf::Plane { f: Frame::with_x(g.o, g.z, x) }, f.flip, f.loops.clone()));
        }
    }
    let f = aligned.as_deref().unwrap_or(f);
    let (lo, hi) = if aligned.is_some() { f.trim().reach(f, false) } else { (lo, hi) };
    let closed = [f.s.period_u().is_some_and(|m| hi.x - lo.x > m - 1e-9), f.s.period_v().is_some_and(|m| hi.y - lo.y > m - 1e-9)];
    let [ku, kv] = f.s.knots();
    let breaks = |a: f64, b: f64, k: &[f64]| {
        let mut v = vec![a];
        v.extend(k.iter().copied().filter(|t| *t > a + (b - a) * 1e-6 && *t < b - (b - a) * 1e-6));
        v.push(b);
        v
    };
    let (mut bu, mut bv) = (breaks(lo.x, hi.x, &ku), breaks(lo.y, hi.y, &kv));
    for (p, r) in &about {
        let q = f.s.uv_near(*p, (lo + hi) * 0.5);
        let of = |u: f64, v: f64, k: usize| { let e = f.s.eval(u, v); [e[0], e[k]] };
        close_by(&mut bu, &|u| of(u, q.y, 1), q.x, (*p, *r), f.s.period_u().unwrap_or(0.0));
        close_by(&mut bv, &|v| of(q.x, v, 2), q.y, (*p, *r), f.s.period_v().unwrap_or(0.0));
    }
    // How long it is each way.
    let mid = (lo + hi) * 0.5;
    let e = f.s.eval(mid.x, mid.y);
    let least = |long: f64, n: usize| ((long / c.step).ceil() as usize).min(128).max(8).div_ceil(n - 1).min(if about.is_empty() { 128 } else { 8 });
    let least = [least(e[1].length() * (hi.x - lo.x), bu.len()), least(e[2].length() * (hi.y - lo.y), bv.len())];
    let sudden = match &f.s {
        Surf::Sheet(s) => {
            let across = |b: &[f64]| (0..5).map(|i| b[0] + (b[b.len() - 1] - b[0]) * (0.07 + 0.21 * i as f64)).collect::<Vec<_>>();
            let (us, vs) = (across(&bu), across(&bv));
            [loose(&bu, s.du, &s.ku, &|u| vs.iter().map(|v| { let e = s.eval(u, *v); [e[1], e[3]] }).collect()), loose(&bv, s.dv, &s.kv, &|v| us.iter().map(|u| { let e = s.eval(*u, v); [e[2], e[5]] }).collect())]
        }
        _ => [vec![], vec![]],
    };
    if let Some(x) = (c.known)(&f.s) {
        let (us, vs) = (cuts(&bu, 24usize.div_ceil(bu.len() - 1)), cuts(&bv, 24usize.div_ceil(bv.len() - 1)));
        if us.iter().all(|u| vs.iter().all(|v| x.sd((c.to)(f.s.p(*u, *v))).abs() < 1e-7)) {
            let p = f.inner();
            let q = (c.to)(p);
            let out = (c.to)(p + f.normal(p) * 1e-4) - q;
            return Ok((x.clone(), x.normal_at(q).dot(out) < 0.0));
        }
    }
    let s = fit_but(&|u, v| (c.to)(f.s.p(u, v)), &bu, &bv, [&sudden[0], &sudden[1]], least, closed, c.tol).ok_or("a face cannot follow")?;
    if let Surf::Plane { .. } = f.s {
        if let Some((s, turned)) = flat(&s) {
            return Ok((s, f.flip != turned));
        }
    }
    Ok((Surf::Sheet(s.into()), f.flip))
}

fn new_edge(e: &Edg, c: &Change, v0: V, v1: V) -> Res<E> {
    let at = |t: f64| (c.to)(e.c.p(t));
    let near: Vec<(f64, (DVec3, f64))> = c.about.iter().map(|x| (e.near(x.0), *x)).filter(|(n, x)| n.1 < x.1).map(|(n, x)| (n.0, x)).collect();
    let t = {
        let mut v = e.c.sample(e.a, e.b, FINE);
        let n = ((e.length() / c.step * 2.0).ceil() as usize).clamp(8, 200);
        if v.len() <= n {
            v = (0..=n).map(|i| e.a + (e.b - e.a) * i as f64 / n as f64).collect();
        }
        for (p, _) in near.iter() {
            v.push(*p);
        }
        v.sort_by(f64::total_cmp);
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
    if c.straight && let Some((n, a, b)) = stretched_curve(&e.c, e.a, e.b, c.to) {
        return Ok(edge(n, a, b, v0, v1));
    }
    let (mut breaks, mut sudden) = (vec![e.a], vec![]);
    if let Curve::Spline(s) = &e.c {
        breaks.extend(s.breaks().into_iter().filter(|t| *t > e.a + (e.b - e.a) * 1e-6 && *t < e.b - (e.b - e.a) * 1e-6));
    }
    breaks.push(e.b);
    if let Curve::Spline(s) = &e.c {
        sudden = loose(&breaks, s.deg, &s.knots, &|t| { let e = s.eval(t); vec![[e[1], e[2]]] });
    }
    for (t, x) in &near {
        close_by(&mut breaks, &|t| { let e = e.c.eval(t); [e[0], e[1]] }, *t, *x, if e.closed() { e.b - e.a } else { 0.0 });
    }
    let least = ((e.length() / c.step).ceil() as usize).min(256).max(8).div_ceil(breaks.len() - 1).min(if near.is_empty() { 256 } else { 8 });
    let smooth = e.closed() && e.c.tangent(e.a).dot(e.c.tangent(e.b)) > 1.0 - 1e-9;
    let s = line_fit_but(&at, &breaks, &sudden, least, smooth, c.tol).ok_or("an edge cannot follow")?;
    let (a, b) = s.range();
    let e = edge(Curve::Spline(s), a, b, v0, v1);
    Ok(if c.along.is_some() { crate::plain::edge(&e).unwrap_or(e) } else { e })
}

/// The body with its points moved.
pub fn changed(b: &Body, c: &Change) -> Res<(Body, Vec<[u64; 2]>)> {
    let mut vs: HashMap<*const Vert, V> = HashMap::default();
    let mut es: HashMap<*const Edg, E> = HashMap::default();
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
    changed(b, &Change { to: &to, moves: &|_| true, step: f64::INFINITY, tol: 1e-6, straight: true, along: None, about: vec![], known: &|_| None })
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
    // (Where a plane lies at an end of the body nothing changes there: what
    // bulges past it by a hair goes on as the rest does.)
    let (from_z, to_z) = (if cut[0] { z1 } else { f64::NEG_INFINITY }, if cut[1] { z2 } else { f64::INFINITY });
    let to = |p: DVec3| {
        let d = p - o;
        let (a, b, h) = (d.dot(x), d.dot(y), d.dot(z));
        let c = h.clamp(from_z, to_z);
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
    // Bent, a round bar that runs along is part of a ring, and a flat face
    // square to the way it bends is round.
    let known = |s: &Surf| -> Option<Surf> {
        if kind != 0 {
            return None;
        }
        let r = (z2 - z1) / amount;
        let about = |p: DVec3| Frame::with_x(o + x * r + y * (p - o).dot(y) + z * hold, y, x);
        match s {
            Surf::Cylinder { f, r: t } if f.z.cross(z).length() < 1e-9 => {
                let far = (r - (f.o - o).dot(x)).abs();
                (far > t + TOL).then(|| Surf::Torus { f: about(f.o), r: far, t: *t })
            }
            Surf::Plane { f } if f.z.cross(x).length() < 1e-9 => Some(Surf::Cylinder { f: about(f.o), r: (r - (f.o - o).dot(x)).abs() }),
            _ => None,
        }
    };
    let (out, new) = changed(&body, &Change { to: &to, moves: &|_| true, step: f64::INFINITY, tol: 1e-6, straight: false, along: Some(z), about: vec![], known: &known })?;
    then(&mut from, new);
    Ok((out, from))
}

/// Does a flex keep all points apart, wherever they are in the body? Then
/// what it makes of a sound body cannot run into itself. Twisted, tapered and
/// stretched they stay apart; bent as well, on this side of the centre, until
/// the ends beyond it come round to each other.
#[allow(clippy::too_many_arguments)]
pub(crate) fn flex_parts(b: &Body, kind: u32, o: DVec3, x: DVec3, z: DVec3, [z1, z2]: [f64; 2], hold: f64, amount: f64) -> bool {
    let long = z2 - z1;
    match kind {
        0 => {
            let r = long / amount;
            let c = b.faces.iter().fold(Bbox::EMPTY, |b, f| b.join(f.tight_bbox())).corners();
            let (near, beyond) = (c.iter().map(|p| 1.0 - (*p - o).dot(x) / r).fold(f64::INFINITY, f64::min), c.iter().any(|p| { let h = (*p - o).dot(z); h < z1 - 1e-6 || h > z2 + 1e-6 }));
            near > 1e-6 && amount.abs() < if beyond { std::f64::consts::PI } else { TAU - 1e-3 }
        }
        1 => true,
        2 => [z1, z2].iter().all(|c| 1.0 + amount * (c - hold) / long > 1e-6),
        3 => long + amount > 1e-6,
        _ => false,
    }
}

/// The same for a push at a point: they stay apart while it falls off more
/// slowly than the way to the point grows.
pub(crate) fn push_parts(kind: u32, n: &[f64]) -> bool {
    if kind != 0 || n.len() < 8 {
        return false;
    }
    let steep = (0..400).map(|i| (left(i as f64 / 400.0, n[7]) - left((i + 1) as f64 / 400.0, n[7])) * 400.0).fold(0.0, f64::max);
    DVec3::from_slice(&n[3..6]).length() / n[6] * steep < 0.98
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
    let go = |to: &dyn Fn(DVec3) -> DVec3, reach: Bbox, radius: f64, near: &dyn Fn(&Bbox) -> bool, about: Vec<(DVec3, f64)>| {
        if !(radius > 1e-9) {
            return Err("enter a radius".into());
        }
        let reach = reach.grow(radius);
        changed(b, &Change { to, moves: &|b| b.touches(&reach) && near(b), step: radius / 6.0, tol: 2e-6, straight: false, along: None, about, known: &|_| None })
    };
    match kind {
        0 => {
            if n.len() < 8 {
                return Err(few());
            }
            let (c, v, r, k) = (at(0), at(3), n[6], n[7]);
            go(&|p| p + v * left(p.distance(c) / r, k), Bbox::of([c]), r, &|b| b.dist(c) < r, vec![(c, r)])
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
            go(&to, Bbox::of(pairs.iter().map(|a| a.0)), r, &|_| true, vec![])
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
    let (s, flip) = surface(f, &Change { to: &to, moves: &|_| true, step, tol: 2e-6, straight: false, along: None, about: all.iter().map(|a| (a.0, a.2)).collect(), known: &|_| None })?;
    let n = face(s, flip, f.loops.clone());
    let from = b.faces.iter().enumerate().map(|(j, g)| if i == j { [n.id, f.id] } else { [g.id, g.id] }).collect();
    let out = Body::new(b.faces.iter().enumerate().map(|(j, g)| if i == j { n.clone() } else { g.clone() }).collect());
    Ok((out, from))
}
