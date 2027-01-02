//! Sheet metal. Besides its body, a sheet is known as flat panels and the
//! bends between them. Unbending moves what the body has in each panel, so
//! whatever was cut there comes along.

use super::*;
pub use mendy_kernel_types::sheet::{BendNote, Flat};
use glam::{DMat3, DQuat};
use mendy_document::extra::{BendAllow, Extra, FlangeHow, FlangeMeasure, FlangePlace, FormShape, GussetAt, HemKind, ReliefShape, SheetGussetHow};

#[derive(Clone, Debug)]
struct Bend {
    parent: usize,
    /// Where it begins on the parent, and the directions along and away.
    a: DVec2,
    e: DVec2,
    w: DVec2,
    width: f64,
    up: bool,
    angle: f64,
    radius: f64,
    /// Laid flat by Unfold: how long it is so.
    flat: Option<f64>,
    /// Stretches along it that a gusset is pressed over.
    over: Vec<Over>,
    /// Its two ends where they do not run square to it, as lines one after
    /// the other: how far along it, and where round it, from 0 to 1.
    ends: Option<[Side; 2]>,
    /// Those of its ends that a plane cuts off. (Laid flat they are square to
    /// the sheet, as `ends` has them: what stays clear of the plane all the
    /// way through.)
    cut: [Option<Cut>; 2],
}

/// A plane at the end of a bend: a point on it and where the bend is from it,
/// along the bend, away from its parent and along the normal; and how far it
/// reaches at most.
#[derive(Clone, Copy, Debug)]
struct Cut {
    at: DVec3,
    facing: DVec3,
    far: f64,
}

type Side = Vec<Vec<DVec2>>;

/// A gusset over a bend: from where to where it may have taken the bend
/// away, and its outline on the parent's side and on the other one.
#[derive(Clone, Copy, Debug)]
struct Over {
    wide: (f64, f64),
    ends: [(f64, f64); 2],
}

impl Over {
    fn map(self, f: impl Fn((f64, f64)) -> (f64, f64)) -> Over {
        Over { wide: f(self.wide), ends: self.ends.map(f) }
    }
}

/// Something pressed into a panel.
#[derive(Clone, Debug)]
struct Pressed {
    /// Its outline.
    line: Vec<DVec2>,
    /// What is whole again when it is flat, if more than that.
    fill: Option<Vec<DVec2>>,
}

impl Pressed {
    fn map(&self, f: impl Fn(DVec2) -> DVec2) -> Pressed {
        let all = |v: &Vec<DVec2>| v.iter().map(|q| f(*q)).collect();
        Pressed { line: all(&self.line), fill: self.fill.as_ref().map(all) }
    }
}

#[derive(Clone, Debug)]
struct Panel {
    /// One side; the other one lies a thickness along its normal.
    frame: Frame,
    /// Counterclockwise.
    outline: Vec<DVec2>,
    /// Stretches of the outline that have a bend.
    bent: Vec<(DVec2, DVec2)>,
    from: Option<Bend>,
    /// Where something is pressed into it.
    forms: Vec<Pressed>,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    t: f64,
    r: f64,
    calc: Calc,
    panels: Vec<Panel>,
}

/// How long the flat of a bend is.
#[derive(Clone, Copy, Debug)]
struct Calc {
    k: f64,
    how: BendAllow,
}

impl Calc {
    fn len(&self, angle: f64, r: f64, t: f64) -> f64 {
        match self.how {
            BendAllow::KFactor => angle * (r + self.k * t),
            BendAllow::Allowance(v) => v,
            BendAllow::Deduction(v) => 2.0 * (r + t) * tan_half(angle) - v,
        }
        // (Never quite nothing: the flat has to hang together.)
        .max(t * 0.01)
    }
}

fn b(s: &Solid) -> Boolean<Solid> {
    Boolean::<Solid>::from(s)
}

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.perp_dot(b)
}

/// The part of a polygon where `w·p >= at`.
fn clip(poly: &[DVec2], w: DVec2, at: f64) -> Vec<DVec2> {
    let mut out = vec![];
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let (a, b) = (w.dot(p) - at, w.dot(q) - at);
        if a >= 0.0 {
            out.push(p);
        }
        if (a > 0.0) != (b > 0.0) && (a - b).abs() > 1e-15 && a != 0.0 && b != 0.0 {
            out.push(p.lerp(q, a / (a - b)));
        }
    }
    out.dedup_by(|a, b| a.distance(*b) < 1e-9);
    if out.len() > 1 && out[0].distance(out[out.len() - 1]) < 1e-9 {
        out.pop();
    }
    out
}

fn place(s: &Solid, from: &Frame, to: &Frame) -> Solid {
    let m = |f: &Frame| DMat3::from_cols(f.x, f.y, f.normal());
    let q = DQuat::from_mat3(&(m(to) * m(from).transpose())).normalize();
    let (axis, angle) = q.to_axis_angle();
    let mut s = s.clone();
    if angle.abs() > 1e-12 {
        s = s.rotate(cadrum::DVec3::ZERO, k(axis), angle);
    }
    s.translate(k(to.origin - q * from.origin))
}

impl Bend {
    fn allowance(&self, s: &Sheet) -> f64 {
        self.flat.unwrap_or_else(|| s.calc.len(self.angle, self.radius, s.t))
    }

    /// The panel after it, beside a parent that lies like this.
    fn next(&self, parent: &Frame, t: f64) -> Frame {
        if let Some(l) = self.flat {
            let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
            return Frame { origin: parent.to_world(self.a + self.w * l), x: dir(self.e), y: dir(self.w) };
        }
        let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
        let (e, w, n) = (dir(self.e), dir(self.w), parent.normal());
        let (sin, cos) = self.angle.sin_cos();
        let o = parent.to_world(self.a);
        let (origin, y) = if self.up {
            (o + n * (t + self.radius) + (w * sin - n * cos) * (self.radius + t), w * cos + n * sin)
        } else {
            (o - n * self.radius + (w * sin + n * cos) * self.radius, w * cos - n * sin)
        };
        Frame { origin, x: e, y }
    }

    /// The same, laid flat.
    fn unrolled(&self, parent: &Frame, s: &Sheet) -> Frame {
        let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
        Frame { origin: parent.to_world(self.a + self.w * self.allowance(s)), x: dir(self.e), y: dir(self.w) }
    }

    /// The strip it is when flat, on its parent; counterclockwise.
    fn strip(&self, l: f64) -> Vec<DVec2> {
        let mut v: Vec<DVec2> = self.around(l).into_iter().flatten().map(|q| self.a + self.e * q.x + self.w * q.y).collect();
        v.dedup_by(|a, b| a.distance(*b) < 1e-9);
        if v[0].distance(v[v.len() - 1]) < 1e-9 {
            v.pop();
        }
        if profile::signed_area(&v) < 0.0 {
            v.reverse();
        }
        v
    }

    /// That strip as a plate, its curved ends smooth.
    fn laid(&self, f: &Frame, l: f64, t: f64) -> Result<Solid, String> {
        if self.ends.is_none() {
            return slab(&self.strip(l), f, 0.0, t);
        }
        let at = |q: DVec2| self.a + self.e * q.x + self.w * q.y;
        let mut lines: Side = self.around(l).into_iter().map(|v| thinned(v).into_iter().map(at).collect::<Vec<_>>()).filter(|v| v.len() > 2 || v[0].distance(v[1]) > 1e-9).collect();
        if profile::signed_area(&lines.concat()) < 0.0 {
            lines.reverse();
            lines.iter_mut().for_each(|v| v.reverse());
        }
        let outer = lines.into_iter().map(|v| if v.len() > 2 { Seg::Spline { pts: v, closed: false } } else { Seg::Line(v[0], v[1]) }).collect();
        let edges = region_edges(&Region { outer, holes: vec![] }, f, DVec3::ZERO)?;
        Solid::extrude(&edges, k(f.normal() * t)).map_err(|e| format!("{e:?}"))
    }

    /// The lines round that strip: along it, and away from its parent.
    fn around(&self, l: f64) -> Side {
        let [u, v] = match &self.ends {
            Some(e) => e.clone(),
            None => [0.0, self.width].map(|x| vec![vec![DVec2::new(x, 0.0), DVec2::new(x, 1.0)]]),
        };
        let (first, last) = (|s: &Side| s[0][0], |s: &Side| *s[s.len() - 1].last().unwrap());
        let mut out = vec![vec![first(&u), first(&v)]];
        out.extend(v.iter().cloned());
        out.push(vec![last(&v), last(&u)]);
        out.extend(u.iter().rev().map(|x| x.iter().rev().copied().collect()));
        for q in out.iter_mut().flatten() {
            q.y *= l;
        }
        out
    }

    /// From where to where it reaches, at its widest and in its middle.
    fn reach(&self) -> [(f64, f64); 2] {
        let Some([u, v]) = &self.ends else { return [(0.0, self.width); 2] };
        let all = || u.iter().chain(v).flatten().map(|q| q.x);
        let mid = |s: &Side| {
            let pts: Vec<DVec2> = s.iter().flatten().copied().collect();
            pts.windows(2).find(|w| w[0].y <= 0.5 && w[1].y >= 0.5 && w[1].y > w[0].y).map_or(pts[0].x, |w| w[0].lerp(w[1], (0.5 - w[0].y) / (w[1].y - w[0].y)).x)
        };
        [(all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max)), (mid(u), mid(v))]
    }

    /// Lines on its strip, which is `l` long, wrapped round it: what they go
    /// round, from one radius to another.
    fn wrapped(&self, folded: &Frame, t: f64, l: f64, line: &[Vec<DVec2>], from: f64, to: f64) -> Result<Solid, String> {
        let dir = |v: DVec2| folded.x * v.x + folded.y * v.y;
        let (e, w, n) = (dir(self.e), dir(self.w), folded.normal());
        let center = folded.to_world(self.a) + if self.up { n * (t + self.radius) } else { n * -self.radius };
        let down = if self.up { -n } else { n };
        // Angle zero in the middle of it.
        let (sin, cos) = (self.angle / 2.0).sin_cos();
        let x0 = down * cos + w * sin;
        let axis = down.cross(w);
        let along = axis.dot(e).signum();
        let uv = line.iter().map(|p| p.iter().map(|q| [std::f64::consts::PI + (q.y / l - 0.5) * self.angle, q.x * along]).collect()).collect();
        Solid::wrapped(k(center), k(axis), k(-x0), from, to, &super::surface::counterclockwise(uv)).map_err(|e| format!("The bend could not be folded: {e}"))
    }

    fn solid(&self, parent: &Frame, t: f64) -> Result<Solid, String> {
        if let Some(l) = self.flat {
            return self.laid(parent, l, t);
        }
        let (o, e, w, n) = (parent.to_world(self.a), parent.x * self.e.x + parent.y * self.e.y, parent.x * self.w.x + parent.y * self.w.y, parent.normal());
        let space = |v: DVec3| e * v.x + w * v.y + n * v.z;
        self.cut.iter().flatten().try_fold(self.uncut(parent, t)?, |s, c| super::weld::cut(s, o + space(c.at), -space(c.facing)))
    }

    /// Without the planes at its ends: on to where they reach.
    fn uncut(&self, parent: &Frame, t: f64) -> Result<Solid, String> {
        let whole = Bend { ends: self.ends.as_ref().map(|e| beyond(e, &self.cut)), ..self.clone() };
        let ends = whole.ends.as_ref().map_or([0.0, self.width], |[u, v]| [u[0][0].x, v[0][0].x]);
        if whole.ends.iter().flatten().flatten().flatten().any(|q| !ends.contains(&q.x)) {
            let l = self.angle * (self.radius + t / 2.0);
            let line: Side = whole.around(l).into_iter().map(thinned).collect();
            return self.wrapped(parent, t, l, &line, self.radius, self.radius + t);
        }
        let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
        let f = Frame { origin: parent.to_world(self.a), x: dir(self.w), y: parent.normal() };
        let at = |rho: f64, q: f64| if self.up { DVec2::new(rho * q.sin(), t + self.radius - rho * q.cos()) } else { DVec2::new(rho * q.sin(), rho * q.cos() - self.radius) };
        let center = at(0.0, 0.0);
        let (r, o, a) = (self.radius, self.radius + t, self.angle);
        let outer = vec![Seg::Line(at(r, 0.0), at(o, 0.0)), Seg::Arc { start: at(o, 0.0), mid: at(o, a / 2.0), end: at(o, a), center }, Seg::Line(at(o, a), at(r, a)), Seg::Arc { start: at(r, a), mid: at(r, a / 2.0), end: at(r, 0.0), center }];
        let edges = region_edges(&Region { outer, holes: vec![] }, &f, DVec3::ZERO)?;
        let made = Solid::extrude(&edges, k(dir(self.e) * (ends[1] - ends[0]))).map_err(|e| format!("{e:?}"))?;
        Ok(if ends[0] == 0.0 { made } else { made.translate(k(dir(self.e) * ends[0])) })
    }
}

/// A smooth curve with every third of its points, which will do and is lighter.
fn thinned(v: Vec<DVec2>) -> Vec<DVec2> {
    if v.len() <= 6 {
        return v;
    }
    let last = v.len() - 1;
    v.into_iter().enumerate().filter(|(i, _)| i % 3 == 0 || *i == last).map(|x| x.1).collect()
}

fn slab(poly: &[DVec2], f: &Frame, from: f64, to: f64) -> Result<Solid, String> {
    if poly.len() < 3 {
        return Err("A panel has no area.".into());
    }
    let outer = (0..poly.len()).map(|i| Seg::Line(poly[i], poly[(i + 1) % poly.len()])).collect();
    let n = f.normal();
    let edges = region_edges(&Region { outer, holes: vec![] }, f, n * from)?;
    Solid::extrude(&edges, k(n * (to - from))).map_err(|e| format!("{e:?}"))
}

impl Sheet {
    pub(crate) fn same(&self, o: &Sheet) -> bool {
        self.panels.len() == o.panels.len() && self.panels.iter().zip(&o.panels).all(|(a, b)| a.frame.origin == b.frame.origin && a.frame.x == b.frame.x && a.outline == b.outline)
    }

    /// Move all of it. The function is told whether it gets a direction.
    pub(crate) fn carry(&mut self, f: &dyn Fn(DVec3, bool) -> DVec3) {
        for p in &mut self.panels {
            p.frame = Frame { origin: f(p.frame.origin, false), x: f(p.frame.x, true), y: f(p.frame.y, true) };
        }
    }

    pub(crate) fn scale(&mut self, c: DVec3, f: f64) {
        self.t *= f;
        self.r *= f;
        match &mut self.calc.how {
            BendAllow::KFactor => {}
            BendAllow::Allowance(v) | BendAllow::Deduction(v) => *v *= f,
        }
        for p in &mut self.panels {
            p.frame.origin = c + (p.frame.origin - c) * f;
            p.outline.iter_mut().for_each(|q| *q *= f);
            p.forms.iter_mut().for_each(|x| *x = x.map(|q| q * f));
            p.bent.iter_mut().for_each(|b| *b = (b.0 * f, b.1 * f));
            if let Some(b) = &mut p.from {
                b.a *= f;
                b.width *= f;
                b.radius *= f;
                b.flat = b.flat.map(|l| l * f);
                b.ends.iter_mut().flatten().flatten().flatten().for_each(|q| q.x *= f);
                b.cut.iter_mut().flatten().for_each(|c| (c.at, c.far) = (c.at * f, c.far * f));
                b.over.iter_mut().for_each(|o| *o = o.map(|x| (x.0 * f, x.1 * f)));
            }
        }
    }

    /// On the other side of a plane. Every panel is seen turned over, so that
    /// its normal still points to where it has its thickness.
    pub(crate) fn mirrored(&self, o: DVec3, n: DVec3) -> Sheet {
        let dir = |v: DVec3| v - n * (2.0 * v.dot(n));
        let shift: Vec<f64> = self.panels.iter().map(|p| p.from.as_ref().map_or(0.0, |b| b.width)).collect();
        let mut out = self.clone();
        for (i, p) in out.panels.iter_mut().enumerate() {
            let w = shift[i];
            let flip = |q: DVec2| DVec2::new(w - q.x, q.y);
            let at = p.frame.origin + p.frame.x * w;
            p.frame = Frame { origin: o + dir(at - o), x: -dir(p.frame.x), y: dir(p.frame.y) };
            p.outline = p.outline.iter().rev().map(|q| flip(*q)).collect();
            p.bent = p.bent.iter().map(|b| (flip(b.0), flip(b.1))).collect();
            for f in &mut p.forms {
                *f = f.map(flip);
                f.line.reverse();
                f.fill.iter_mut().for_each(|v| v.reverse());
            }
            if let Some(b) = &mut p.from {
                let pw = shift[b.parent];
                let end = b.a + b.e * b.width;
                b.a = DVec2::new(pw - end.x, end.y);
                b.e = DVec2::new(b.e.x, -b.e.y);
                b.w = DVec2::new(-b.w.x, b.w.y);
                b.over.iter_mut().for_each(|o| *o = o.map(|x| (b.width - x.1, b.width - x.0)));
                b.cut.swap(0, 1);
                for c in b.cut.iter_mut().flatten() {
                    (c.at.x, c.far, c.facing.x) = (b.width - c.at.x, b.width - c.far, -c.facing.x);
                }
                if let Some(e) = &mut b.ends {
                    e.swap(0, 1);
                    e.iter_mut().flatten().flatten().for_each(|q| q.x = b.width - q.x);
                }
            }
        }
        out
    }

    /// The body that has most of its panels.
    pub(crate) fn body(&self, state: &State) -> Option<usize> {
        let mut spots = vec![];
        for p in &self.panels {
            let n = p.frame.normal() * (self.t / 2.0);
            let (lo, hi) = p.outline.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, c), q| (a.min(*q), c.max(*q)));
            for (x, y) in [(0.5, 0.5), (0.03, 0.04), (0.96, 0.95), (0.04, 0.96), (0.95, 0.03), (0.3, 0.7), (0.5, 0.02), (0.02, 0.5)] {
                spots.push(p.frame.to_world(lo + (hi - lo) * DVec2::new(x, y)) + n);
            }
        }
        let hits = |s: &Solid| {
            let [lo, hi] = s.bounding_box();
            let (lo, hi) = (d(lo), d(hi));
            spots.iter().filter(|p| p.cmpge(lo).all() && p.cmple(hi).all() && s.contains(k(**p))).count()
        };
        (0..state.body.len()).map(|i| (i, hits(&state.body[i]))).filter(|x| x.1 > 0).max_by_key(|x| x.1).map(|x| x.0)
    }

    /// What the body has in this panel.
    fn piece(&self, body: &Solid, i: usize) -> Result<Vec<Solid>, String> {
        let p = &self.panels[i];
        if profile::signed_area(&p.outline).abs() < 1e-12 {
            return Ok(vec![]);
        }
        bodies_of(b(body) * b(&slab(&p.outline, &p.frame, 0.0, self.t)?))
    }

    fn flat_frames(&self) -> Vec<Frame> {
        let mut out: Vec<Frame> = vec![];
        for p in &self.panels {
            let f = match &p.from {
                Some(c) => c.unrolled(&out[c.parent], self),
                None => p.frame,
            };
            out.push(f);
        }
        out
    }

    /// The panel and the side an edge lies on: from, along, away, length, and
    /// whether on the far side.
    fn side(&self, r: &EdgeRef) -> Option<(usize, DVec2, DVec2, bool, usize)> {
        let tol = self.t * 1e-3 + 1e-4;
        for (i, p) in self.panels.iter().enumerate() {
            let n = p.frame.normal();
            let high = |q: DVec3| (q - p.frame.origin).dot(n);
            let (za, zb) = (high(r.a), high(r.b));
            let far = (za - self.t).abs() < tol && (zb - self.t).abs() < tol;
            if !far && !(za.abs() < tol && zb.abs() < tol) {
                continue;
            }
            let (a, c) = (p.frame.to_local(r.a), p.frame.to_local(r.b));
            let dir = (c - a).normalize_or_zero();
            if profile::signed_area(&p.outline).abs() < 1e-12 {
                continue;
            }
            for j in 0..p.outline.len() {
                let (u, v) = (p.outline[j], p.outline[(j + 1) % p.outline.len()]);
                let s = (v - u).normalize_or_zero();
                if cross(s, dir).abs() < 1e-6 && cross(s, a - u).abs() < tol {
                    // The stretch they share.
                    let (x, y) = ((a - u).dot(s), (c - u).dot(s));
                    let (from, to) = (x.min(y).max(0.0), x.max(y).min(u.distance(v)));
                    // What has a bend already is not free.
                    let taken = p.bent.iter().any(|(m, n)| {
                        let (x, y) = ((*m - u).dot(s), (*n - u).dot(s));
                        cross(s, *m - u).abs() < tol && cross(s, *n - u).abs() < tol && x.max(y).min(to) - x.min(y).max(from) > tol
                    });
                    if to - from > tol && !taken {
                        return Some((i, u + s * from, u + s * to, far, j));
                    }
                }
            }
        }
        None
    }

    /// Does the edge lie on a side of a panel, bent or not?
    fn lies_on(&self, r: &EdgeRef) -> bool {
        let tol = self.t * 1e-3 + 1e-4;
        self.panels.iter().any(|p| {
            let n = p.frame.normal();
            let high = |q: DVec3| (q - p.frame.origin).dot(n);
            let (za, zb) = (high(r.a), high(r.b));
            let flat = ((za - self.t).abs() < tol && (zb - self.t).abs() < tol) || (za.abs() < tol && zb.abs() < tol);
            let (a, c) = (p.frame.to_local(r.a), p.frame.to_local(r.b));
            let dir = (c - a).normalize_or_zero();
            flat && (0..p.outline.len()).any(|j| {
                let (u, v) = (p.outline[j], p.outline[(j + 1) % p.outline.len()]);
                let s = (v - u).normalize_or_zero();
                cross(s, dir).abs() < 1e-6 && cross(s, a - u).abs() < tol
            })
        })
    }

    /// When the model changed and no side is where the edge was: the free
    /// side that runs the same way and is nearest to where it was, if one
    /// is near enough, and how far it is.
    fn side_near(&self, r: &EdgeRef) -> Option<(f64, (usize, DVec2, DVec2, bool, usize))> {
        let want = (r.b - r.a).normalize_or_zero();
        let was = r.a.distance(r.b);
        let tol = self.t * 1e-3 + 1e-4;
        let mut best: Option<(f64, (usize, DVec2, DVec2, bool, usize))> = None;
        for (i, p) in self.panels.iter().enumerate() {
            if profile::signed_area(&p.outline).abs() < 1e-12 {
                continue;
            }
            let n = p.frame.normal();
            for j in 0..p.outline.len() {
                let (u, v) = (p.outline[j], p.outline[(j + 1) % p.outline.len()]);
                let (wu, wv) = (p.frame.to_world(u), p.frame.to_world(v));
                if want == DVec3::ZERO || ((wv - wu).normalize_or_zero().dot(want)).abs() < 1.0 - 1e-6 {
                    continue;
                }
                let s = (v - u).normalize_or_zero();
                let taken = p.bent.iter().any(|(m, q)| cross(s, *m - u).abs() < tol && cross(s, *q - u).abs() < tol);
                if taken {
                    continue;
                }
                for far in [false, true] {
                    let lift = if far { n * self.t } else { DVec3::ZERO };
                    let gap = ((wu + wv) / 2.0 + lift).distance(r.mid);
                    // Moved by less than the edge is long: still the same side.
                    if gap < was.max(wu.distance(wv)) && best.as_ref().is_none_or(|b| gap < b.0) {
                        best = Some((gap, (i, u, v, far, j)));
                    }
                }
            }
        }
        best
    }
}

/// The sheet and side of a picked edge: where it is, or else where it went
/// when the model changed.
fn find_side(state: &State, r: &EdgeRef) -> Option<(usize, (usize, DVec2, DVec2, bool, usize))> {
    if let Some(hit) = (0..state.sheets.len()).rev().find_map(|i| Some((i, state.sheets[i].side(r)?))) {
        return Some(hit);
    }
    // Still there, but bent already: that is a mistake, not a change.
    if state.sheets.iter().any(|s| s.lies_on(r)) {
        return None;
    }
    (0..state.sheets.len()).filter_map(|i| state.sheets[i].side_near(r).map(|(gap, hit)| (gap, (i, hit)))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// Mirrored sheets beside those that are there. Where a first panel runs on
/// into its mirror image, both become one.
pub(super) fn meet(state: &mut State, mirrored: Vec<Sheet>) {
    for (i, m) in mirrored.into_iter().enumerate() {
        let own = &state.sheets[i];
        let (a, c) = (&own.panels[0], &m.panels[0]);
        let flat = a.frame.normal().dot(c.frame.normal()) > 1.0 - 1e-9 && (c.frame.origin - a.frame.origin).dot(a.frame.normal()).abs() < 1e-6;
        let over = |q: DVec2| a.frame.to_local(c.frame.to_world(q));
        let dir = |v: DVec2| over(v) - over(DVec2::ZERO);
        let theirs: Vec<DVec2> = c.outline.iter().map(|q| over(*q)).collect();
        // A side of the one, the other way round in the other.
        let (n, k) = (a.outline.len(), theirs.len());
        let met = (0..n).flat_map(|p| (0..k).map(move |q| (p, q))).find(|(p, q)| flat && a.outline[*p].distance(theirs[(*q + 1) % k]) < 1e-6 && a.outline[(*p + 1) % n].distance(theirs[*q]) < 1e-6);
        let Some((p, q)) = met else {
            state.sheets.push(m);
            continue;
        };
        let mut outline: Vec<DVec2> = (1..=n).map(|j| a.outline[(p + j) % n]).collect();
        outline.extend((2..k).map(|j| theirs[(q + j) % k]));
        // Corners that are none any more.
        let mut clean: Vec<DVec2> = vec![];
        for j in 0..outline.len() {
            let (u, v, w) = (outline[(j + outline.len() - 1) % outline.len()], outline[j], outline[(j + 1) % outline.len()]);
            if cross((v - u).normalize_or_zero(), (w - v).normalize_or_zero()).abs() > 1e-9 {
                clean.push(v);
            }
        }
        let forms: Vec<Pressed> = c.forms.iter().map(|f| f.map(&over)).collect();
        let bent: Vec<(DVec2, DVec2)> = c.bent.iter().map(|b| (over(b.0), over(b.1))).collect();
        let base = own.panels.len();
        let mut more: Vec<Panel> = m.panels[1..].to_vec();
        for x in &mut more {
            if let Some(b) = &mut x.from {
                if b.parent == 0 {
                    (b.a, b.e, b.w) = (over(b.a), dir(b.e), dir(b.w));
                } else {
                    b.parent += base - 1;
                }
            }
        }
        let own = &mut state.sheets[i];
        own.panels[0].outline = clean;
        own.panels[0].forms.extend(forms);
        own.panels[0].bent.extend(bent);
        own.panels.extend(more);
    }
}

/// The sheet a picked edge or a sketch belongs to.
fn latest(state: &State) -> Result<usize, String> {
    state.sheets.len().checked_sub(1).ok_or("There is no sheet metal in this part yet. Begin with Base Flange/Tab, Lofted Bend or Convert to Sheet Metal.".into())
}

fn join(state: &mut State, at: Option<usize>, made: Vec<Solid>) -> Result<(), String> {
    let mut all = made;
    let i = match at {
        Some(i) => {
            all.insert(0, state.body.remove(i));
            i
        }
        None => state.body.len(),
    };
    let new = cleaned(prof::span("sheet: union", || union_all(all))?);
    for (n, s) in new.into_iter().enumerate() {
        state.body.insert(i + n, s);
    }
    Ok(())
}

pub(super) fn apply(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    match e {
        Extra::SheetBase { sketch, thickness, radius, k, depth, mid_plane, reverse, allow } => {
            if matches!(allow, BendAllow::Allowance(v) | BendAllow::Deduction(v) if *v < 0.0) {
                return Err("The bend allowance or deduction must not be less than zero.".into());
            }
            let there = state.sheets.len();
            base(doc, f, state, *sketch, (*thickness, *radius, *k), *depth, *mid_plane, *reverse)?;
            // (A tab takes the one of the sheet it is on.)
            state.sheets.iter_mut().skip(there).for_each(|s| s.calc.how = *allow);
            Ok(())
        }
        Extra::Unfold { fixed, bends } => refold(state, fixed, bends, true),
        Extra::Fold { fixed } => refold(state, fixed, &[], false),
        Extra::EdgeFlange { edges, length, angle_deg, radius, place, start, end, reverse, miter, relief, corner, how } => {
            let o = FlangeOptions { length: *length, angle_deg: *angle_deg, radius: *radius, place: *place, ends: (*start, *end), reverse: *reverse, relief: *relief, how: *how, chain: vec![] };
            // Which of them meet, before anything is cut.
            let mut sides = vec![];
            for r in edges {
                let (si, (pi, p, q, _, _)) = find_side(state, r).ok_or("Select a straight edge of a flat side of the sheet that has no bend yet.")?;
                sides.push((si, pi, p, q));
            }
            let mut holes = vec![];
            for (n, r) in edges.iter().enumerate() {
                let (si, pi, p, q) = sides[n];
                let meets = |c: DVec2| {
                    sides.iter().enumerate().find_map(|(m, (sj, pj, u, v))| {
                        let hit = u.distance(c) < 1e-5 || v.distance(c) < 1e-5;
                        (m != n && *sj == si && *pj == pi && hit).then(|| {
                            let d = (*v - *u).normalize();
                            (c, DVec2::new(d.y, -d.x))
                        })
                    })
                };
                let ends = [meets(p), meets(q)];
                if let Some((c, w2)) = ends[1].filter(|_| *corner > 1e-6) {
                    let d = (q - p).normalize();
                    holes.push((si, pi, c, DVec2::new(d.y, -d.x), w2));
                }
                let joined = if miter.is_some() { ends } else { [None, None] };
                flange(f, state, r, &o, joined, miter.unwrap_or(0.0), &mut vec![])?;
            }
            for (si, pi, c, w1, w2) in holes {
                corner_hole(state, si, pi, c, w1, w2, &o, *corner)?;
            }
            if edges.is_empty() { Err("Select edges of the sheet.".into()) } else { Ok(()) }
        }
        Extra::Hem { edges, open, length, gap, place, reverse, how } => {
            if edges.is_empty() {
                return Err("Select edges of the sheet.".into());
            }
            // A flange turned right back: open, its inside `gap` from the
            // sheet; closed, as near flat on it as a bend can be.
            let r = if *open {
                if *gap < 2e-3 {
                    return Err("The gap must be greater than zero.".into());
                }
                gap / 2.0
            } else {
                0.01
            };
            let mut o = FlangeOptions { length: *length, angle_deg: 180.0, radius: Some(r), place: *place, ends: (0.0, 0.0), reverse: *reverse, relief: true, how: Default::default(), chain: vec![] };
            if how.kind != HemKind::Flat {
                if how.radius < 1e-2 {
                    return Err("The radius must be greater than zero.".into());
                }
                // Turned on past half round; rolled, there is nothing but the roll.
                (o.radius, o.angle_deg, o.how.measure) = (Some(how.radius), how.angle_deg, FlangeMeasure::TangentBend);
                if how.kind == HemKind::Rolled {
                    o.length = 0.02;
                } else if !(180.0..270.0).contains(&how.angle_deg) {
                    return Err("A tear drop hem turns from 180 up to 270 degrees.".into());
                }
            }
            for e in edges {
                flange(f, state, e, &o, [None, None], 0.0, &mut vec![])?;
            }
            Ok(())
        }
        Extra::SketchedBend { sketch, angle_deg, radius, reverse, other_side } => {
            let (si, pi, u, v, up) = drawn_line(doc, state, *sketch, *other_side)?;
            bend(state, si, pi, (u, v), *angle_deg, *radius, up != *reverse).map(|_| ())
        }
        Extra::Jog { sketch, offset, angle_deg, radius, reverse, other_side } => {
            let (si, pi, u, v, up) = drawn_line(doc, state, *sketch, *other_side)?;
            let s = &state.sheets[si];
            let (t, r, calc) = (s.t, radius.unwrap_or(s.r), s.calc);
            let a = angle_deg.to_radians();
            if !(1.0..=179.0).contains(angle_deg) {
                return Err("The angle must be from 1 to 179 degrees, and the radius greater than zero.".into());
            }
            // Between the bends, so that the sides are as far apart as asked.
            let flat = (offset - 2.0 * (r + t / 2.0) * (1.0 - a.cos())) / a.sin();
            if flat < -1e-9 {
                return Err(format!("The offset is too small for these bends. The smallest is {:.3} mm.", 2.0 * (r + t / 2.0) * (1.0 - a.cos())));
            }
            let up = up != *reverse;
            let n = bend(state, si, pi, (u, v), *angle_deg, *radius, up)?;
            let p = &state.sheets[si].panels[n];
            let (lo, hi) = p.outline.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, q| (m.0.min(q.x), m.1.max(q.x)));
            let y = flat.max(1e-6) + calc.len(a, r, t) / 2.0;
            bend(state, si, n, (DVec2::new(hi, y), DVec2::new(lo, y)), *angle_deg, *radius, !up).map(|_| ())
        }
        Extra::Form { sketch, shape, length, width, height, angle_deg, reverse, part, .. } => form(doc, f, state, *sketch, *shape, (*length, *width, *height), *angle_deg, *reverse, part),
        Extra::LoftedBend { from, to, thickness, radius, k, gap, facets, reverse } => lofted(doc, f, state, *from, *to, (*thickness, *radius, *k), *gap, *facets, *reverse),
        Extra::FlatPattern {} => flatten(f, state),
        Extra::SweptFlange { sketch, edges, radius, place, reverse } => swept(doc, f, state, *sketch, edges, *radius, *place, *reverse),
        Extra::MiterFlange { sketch, edges, radius, place, gap, start, end, relief, how } => mitered(doc, f, state, *sketch, edges, *radius, *place, *gap, (*start, *end), *relief, *how),
        Extra::ClosedCorner { faces, gap } => closed_corner(state, faces, *gap),
        Extra::SheetGusset { faces, how } => gusset(f, state, faces, how),
        Extra::ConvertSheet { face, radius, k, gap } => convert(f, state, face, *radius, *k, *gap),
        _ => Ok(()),
    }
}

/// A strip along lines and arcs that run into each other: the arcs are its
/// bends, with the radius they have.
#[allow(clippy::too_many_arguments)]
fn rolled(f: &Feature, state: &mut State, chain: &profile::Loop, frame: Frame, (t, r, kf): (f64, f64, f64), depth: f64, mid: bool, reverse: bool) -> Result<(), String> {
    let side = if reverse { -1.0 } else { 1.0 };
    let n = frame.normal();
    let start = if mid { -depth / 2.0 } else { 0.0 };
    // Straight pieces and turns, in order; what begins with a turn has a
    // straight piece of no length before it.
    let way = |s: &Seg, end: bool| match s {
        Seg::Line(a, b) => (*b - *a).normalize(),
        Seg::Arc { start, end: e, mid, center } => {
            let left = cross(*mid - *start, *e - *start) > 0.0;
            let v = (if end { *e } else { *start }) - *center;
            (if left { v.perp() } else { -v.perp() }).normalize()
        }
        _ => DVec2::X,
    };
    for w in chain.windows(2) {
        if way(&w[0], true).dot(way(&w[1], false)) < 1.0 - 1e-6 {
            return Err("Lines and arcs of a base flange have to run into each other smoothly.".into());
        }
    }
    let mut panels: Vec<Panel> = vec![];
    let mut solids = vec![];
    let flat = |len: f64| vec![DVec2::ZERO, DVec2::new(depth, 0.0), DVec2::new(depth, len), DVec2::new(0.0, len)];
    // A turn needs a panel on either side, if only one of no length. At the
    // ends it has a little, for flanges.
    let thin = 1e-3f64.max(t * 1e-3);
    let d0 = way(&chain[0], false);
    let y = frame.x * d0.x + frame.y * d0.y;
    let up = n.cross(y) * side;
    let (x, o) = if y.cross(up).dot(n) > 0.0 { (n, start) } else { (-n, start + depth) };
    let mut at = Frame { origin: frame.to_world(chain[0].start()) + n * o, x, y };
    let mut pending: Option<Bend> = None;
    let mut push = |panels: &mut Vec<Panel>, pending: &mut Option<Bend>, at: &Frame, len: f64| -> Result<(), String> {
        let outline = flat(len);
        if len > 0.0 {
            solids.push(slab(&outline, at, 0.0, t)?);
        }
        let mut bent = vec![];
        if pending.is_some() {
            bent.push((DVec2::ZERO, DVec2::new(depth, 0.0)));
        }
        panels.push(Panel { frame: *at, outline, bent, from: pending.take(), forms: vec![] });
        Ok(())
    };
    let mut bends = vec![];
    for (i, seg) in chain.iter().enumerate() {
        match seg {
            Seg::Line(a, c) => push(&mut panels, &mut pending, &at, a.distance(*c))?,
            Seg::Arc { start: a, end: c, mid: m, center } => {
                // Arcs in a row, or at the beginning.
                if pending.is_some() || panels.is_empty() {
                    let len = if panels.is_empty() { thin } else { 0.0 };
                    push(&mut panels, &mut pending, &at, len)?;
                }
                let left = cross(*m - *a, *c - *a) > 0.0;
                let is_up = left == !reverse;
                let radius = center.distance(*a) - if is_up { t } else { 0.0 };
                if radius < 1e-3 {
                    return Err("An arc of the sketch is too small for the thickness.".into());
                }
                let mut angle = (*a - *center).angle_to(*c - *center);
                angle = if left { angle.rem_euclid(std::f64::consts::TAU) } else { (-angle).rem_euclid(std::f64::consts::TAU) };
                // A bend turns half way round at most.
                let parts = (angle / (std::f64::consts::PI * 0.5)).ceil().max(1.0) as usize;
                for part in 0..parts {
                    let last = panels.len() - 1;
                    let top = panels[last].outline[2].y;
                    let c = Bend { parent: last, a: DVec2::new(0.0, top), e: DVec2::X, w: DVec2::Y, width: depth, up: is_up, angle: angle / parts as f64, radius, flat: None, over: vec![], ends: None, cut: [None; 2] };
                    bends.push(c.solid(&panels[last].frame, t)?);
                    at = c.next(&panels[last].frame, t);
                    panels[last].bent.push((DVec2::new(0.0, top), DVec2::new(depth, top)));
                    pending = Some(c);
                    if part + 1 < parts {
                        push(&mut panels, &mut pending, &at, 0.0)?;
                    }
                }
                let _ = i;
                continue;
            }
            _ => return Err("An open sketch of a base flange must consist of lines and arcs.".into()),
        }
    }
    if pending.is_some() {
        push(&mut panels, &mut pending, &at, thin)?;
    }
    solids.extend(bends);
    let body = cleaned(union_all(solids)?);
    let [one] = &body[..] else { return Err("The strip does not hang together.".into()) };
    state.tools.insert(f.id, Rc::new(Tool { solids: vec![one.clone()], op: Op::Add }));
    state.body.push(one.clone());
    state.sheets.push(Sheet { t, r, calc: Calc { k: kf, how: BendAllow::KFactor }, panels });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn base(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, (t, r, kf): (f64, f64, f64), depth: f64, mid: bool, reverse: bool) -> Result<(), String> {
    if t <= 1e-6 || r < 1e-3 || !(0.0..=1.0).contains(&kf) {
        return Err("The thickness and the bend radius must be greater than zero, and the K-factor from 0 to 1.".into());
    }
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let regions = profile::regions(s);
    let mut made = vec![];
    if !regions.is_empty() {
        // The sketch plane is one side of it.
        let frame = if reverse { frame.flipped() } else { frame };
        let flip = |p: DVec2| if reverse { DVec2::new(-p.x, p.y) } else { p };
        // A tab of a sheet that is there joins its panel.
        for g in &regions {
            let edges = region_edges(g, &get_sketch(doc, state, sketch)?.1, DVec3::ZERO)?;
            let solid = Solid::extrude(&edges, k(frame.normal() * t)).map_err(|e| format!("{e:?}"))?;
            let mut outline: Vec<DVec2> = profile::loop_polygon(&g.outer).into_iter().map(flip).collect();
            if profile::signed_area(&outline) < 0.0 {
                outline.reverse();
            }
            made.push((solid, Panel { frame, outline, bent: vec![], from: None, forms: vec![] }));
        }
        for (solid, p) in made {
            let sheet = Sheet { t, r, calc: Calc { k: kf, how: BendAllow::KFactor }, panels: vec![p] };
            state.body.push(solid.clone());
            state.sheets.push(sheet);
            state.tools.insert(f.id, Rc::new(Tool { solids: vec![solid], op: Op::Add }));
        }
        return Ok(());
    }
    let chains = profile::open_chains(s)?;
    let [chain] = &chains[..] else { return Err("The sketch must have closed contours, or one open chain of lines.".into()) };
    if chain.iter().any(|s| matches!(s, Seg::Arc { .. })) {
        return rolled(f, state, chain, frame, (t, r, kf), depth, mid, reverse);
    }
    let mut pts = vec![];
    for seg in chain {
        let Seg::Line(a, c) = seg else { return Err("An open sketch of a base flange must consist of lines. The bends are made by themselves.".into()) };
        if pts.is_empty() {
            pts.push(*a);
        }
        pts.push(*c);
    }
    if depth <= 1e-6 {
        return Err("Depth must be greater than zero".into());
    }
    let side = if reverse { -1.0 } else { 1.0 };
    let n = frame.normal();
    let start = if mid { -depth / 2.0 } else { 0.0 };
    let turn = |i: usize| {
        let (u, v) = ((pts[i] - pts[i - 1]).normalize(), (pts[i + 1] - pts[i]).normalize());
        cross(u, v).atan2(u.dot(v)) * side
    };
    // How much of either line the bend between them takes.
    let back = |i: usize| {
        if i == 0 || i + 1 == pts.len() {
            return 0.0;
        }
        let a = turn(i);
        (if a > 0.0 { r + t } else { r }) * (a.abs() / 2.0).tan()
    };
    let mut panels: Vec<Panel> = vec![];
    let mut solids = vec![];
    for i in 0..pts.len() - 1 {
        let len = pts[i].distance(pts[i + 1]) - back(i) - back(i + 1);
        if len <= 1e-6 {
            return Err("A line of the sketch is too short for its bends.".into());
        }
        let outline = vec![DVec2::ZERO, DVec2::new(depth, 0.0), DVec2::new(depth, len), DVec2::new(0.0, len)];
        let mut panel = if i == 0 {
            let y2 = (pts[1] - pts[0]).normalize();
            let y = frame.x * y2.x + frame.y * y2.y;
            // x × y has to point to the side the material is on.
            let up = n.cross(y) * side;
            let (x, o) = if y.cross(up).dot(n) > 0.0 { (n, start) } else { (-n, start + depth) };
            Panel { frame: Frame { origin: frame.to_world(pts[0]) + n * o, x, y }, outline, bent: vec![], from: None, forms: vec![] }
        } else {
            let a = turn(i);
            if a.abs() < 1e-6 {
                return Err("Two lines of the sketch run straight on. Draw them as one.".into());
            }
            let last: &Panel = &panels[i - 1];
            let top = last.outline[2].y;
            let c = Bend { parent: i - 1, a: DVec2::new(0.0, top), e: DVec2::X, w: DVec2::Y, width: depth, up: a > 0.0, angle: a.abs(), radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
            solids.push(c.solid(&last.frame, t)?);
            let next = c.next(&last.frame, t);
            panels[i - 1].bent.push((DVec2::new(0.0, top), DVec2::new(depth, top)));
            Panel { frame: next, outline, bent: vec![], from: Some(c), forms: vec![] }
        };
        if i > 0 {
            panel.bent.push((DVec2::ZERO, DVec2::new(depth, 0.0)));
        }
        solids.push(slab(&panel.outline, &panel.frame, 0.0, t)?);
        panels.push(panel);
    }
    let body = union_all(solids)?;
    state.tools.insert(f.id, Rc::new(Tool { solids: body.clone(), op: Op::Add }));
    state.body.extend(cleaned(body));
    state.sheets.push(Sheet { t, r, calc: Calc { k: kf, how: BendAllow::KFactor }, panels });
    Ok(())
}

struct FlangeOptions {
    length: f64,
    angle_deg: f64,
    radius: Option<f64>,
    place: FlangePlace,
    ends: (f64, f64),
    reverse: bool,
    relief: bool,
    how: FlangeHow,
    /// All its bends and the flats after them, the first one too, where it
    /// follows a profile.
    chain: Vec<Turn>,
}

/// A bend, and how long the flat after it is.
#[derive(Clone, Copy, Debug)]
struct Turn {
    angle: f64,
    radius: f64,
    up: bool,
    len: f64,
}

/// Where a flange ends before another one at a corner: `gap / 2` from a plane
/// that faces it.
struct Miter {
    at: DVec3,
    facing: DVec3,
    gap: f64,
}

/// The ends of a bend or a panel, those with a plane straight on to where it
/// reaches.
fn beyond(ends: &[Side; 2], cut: &[Option<Cut>; 2]) -> [Side; 2] {
    [0, 1].map(|s| match cut[s] {
        Some(c) => vec![vec![DVec2::new(c.far, 0.0), DVec2::new(c.far, 1.0)]],
        None => ends[s].clone(),
    })
}

/// The side of a strip that has to keep clear of some limits: the one that
/// reaches farthest in at each place, as lines that are smooth in themselves.
/// `last`: whether the last limit was one of them.
fn side_of(limits: &dyn Fn(f64) -> [f64; 3], low: bool, last: &mut bool) -> Side {
    let worse = |a: f64, b: f64| if low { a > b } else { a < b };
    let most = |s: f64| {
        let v = limits(s);
        (0..3).reduce(|i, j| if worse(v[j], v[i] + if low { 1e-9 } else { -1e-9 }) { j } else { i }).unwrap()
    };
    const N: usize = 32;
    const M: usize = 24;
    let mut out: Side = vec![];
    let mut part = |i: usize, a: f64, b: f64| {
        *last |= i == 2;
        let pts: Vec<DVec2> = (0..=M).map(|n| { let s = a + (b - a) * n as f64 / M as f64; DVec2::new(limits(s)[i], s) }).collect();
        let (p, q) = (pts[0], pts[M]);
        let straight = pts.iter().all(|x| (p.lerp(q, (x.y - a) / (b - a)).x - x.x).abs() < 1e-9);
        let mut pts = if straight { vec![p, q] } else { pts };
        if let Some(l) = out.last().and_then(|l: &Vec<DVec2>| l.last()) {
            pts[0] = *l;
        }
        out.push(pts);
    };
    let (mut now, mut from) = (most(0.0), 0.0);
    for n in 1..=N {
        let s = n as f64 / N as f64;
        let next = most(s);
        let v = limits(s);
        if next == now || !worse(v[next], v[now] + if low { 1e-9 } else { -1e-9 }) {
            continue;
        }
        let (mut a, mut b) = ((n - 1) as f64 / N as f64, s);
        for _ in 0..50 {
            let m = (a + b) / 2.0;
            let v = limits(m);
            if worse(v[next], v[now]) { b = m } else { a = m }
        }
        // (One that ends where it begins is none.)
        if b - from > 1e-7 {
            part(now, from, b);
            from = b;
        }
        now = next;
    }
    part(now, from, 1.0);
    out
}

/// The bends of a profile along an edge and the flats after them, cut to the
/// miters at its two ends: each bend, and the panel it goes on into.
fn run(parent: &Frame, first: &Bend, sheet: &Sheet, chain: &[Turn], miters: &[Option<Miter>; 2]) -> Result<(Vec<(Bend, Panel)>, Solid), String> {
    let t = sheet.t;
    let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
    let (start, along, away) = (parent.to_world(first.a), dir(first.e), dir(first.w));
    // How far from where the first bend begins, when all is flat.
    let mut out_by = 0.0;
    let mut frame = *parent;
    // Where the flat decides, the end is no plane; and how far it reaches.
    let (by_flat, reach) = (std::cell::Cell::new([false; 2]), std::cell::Cell::new([0.0f64, first.width]));
    let mut made: Vec<(Bend, Panel)> = vec![];
    let mut flats: Vec<[Side; 2]> = vec![];
    for (i, turn) in chain.iter().enumerate() {
        let at = made.last().map_or(0.0, |_| chain[i - 1].len);
        let mut c = Bend { parent: 0, a: DVec2::new(0.0, at), e: DVec2::X, w: DVec2::Y, width: first.width, up: turn.up, angle: turn.angle, radius: turn.radius, flat: None, over: vec![], ends: None, cut: [None; 2] };
        if i == 0 {
            (c.a, c.e, c.w) = (first.a, first.e, first.w);
        }
        let l = c.allowance(sheet);
        let next = c.next(&frame, t);
        // Where the side is, for two points through the thickness, and for
        // the flat, where the neighbour lies beside it too.
        let side = |s: usize, points: &dyn Fn(f64) -> [DVec3; 2], flat: &dyn Fn(f64) -> f64| match &miters[s] {
            None => vec![vec![DVec2::new(if s == 0 { 0.0 } else { first.width }, 0.0), DVec2::new(if s == 0 { 0.0 } else { first.width }, 1.0)]],
            Some(m) => {
                let x = |p: DVec3| (m.gap / 2.0 - m.facing.dot(p - m.at)) / m.facing.dot(along);
                let (mut used, mut far) = (by_flat.get(), reach.get());
                let limits = |q: f64| { let [a, b] = points(q); [x(a), x(b), x(start + away * flat(q))] };
                let out = side_of(&limits, s == 0, &mut used[s]);
                for n in 0..=32 {
                    let [a, b, _] = limits(n as f64 / 32.0);
                    far[s] = if s == 0 { far[0].min(a).min(b) } else { far[1].max(a).max(b) };
                }
                by_flat.set(used);
                reach.set(far);
                out
            }
        };
        let n = frame.normal();
        let (o, w) = (frame.to_world(c.a), frame.x * c.w.x + frame.y * c.w.y);
        let round = |q: f64| {
            let (sin, cos) = (q * turn.angle).sin_cos();
            [turn.radius, turn.radius + t].map(|r| if turn.up { o + n * (t + turn.radius) + (w * sin - n * cos) * r } else { o - n * turn.radius + (w * sin + n * cos) * r })
        };
        if miters.iter().any(|m| m.is_some()) {
            let before = out_by;
            c.ends = Some([0, 1].map(|s| side(s, &round, &|q| before + q * l)));
        }
        out_by += l;
        let before = out_by;
        let flat = |q: f64| [0.0, t].map(|z| next.origin + next.y * (q * turn.len) + next.normal() * z);
        let sides = [0, 1].map(|s| side(s, &flat, &|q| before + q * turn.len));
        out_by += turn.len;
        let crossed = |[a, b]: &[Side; 2]| {
            let x = |s: &Side, y: f64| s.iter().flat_map(|v| v.windows(2)).find(|w| w[0].y <= y && w[1].y >= y).map_or(0.0, |w| w[0].lerp(w[1], (y - w[0].y) / (w[1].y - w[0].y)).x);
            (0..=16).any(|n| x(b, n as f64 / 16.0) - x(a, n as f64 / 16.0) < t * 0.05)
        };
        if c.ends.as_ref().is_some_and(&crossed) || crossed(&sides) {
            return Err("The miters at both ends of an edge meet before the profile ends. Make the profile shorter there.".into());
        }
        let sides2 = sides.clone();
        let edge = Bend { ends: Some(sides), ..c.clone() };
        let ring = edge.around(turn.len);
        let mut outline: Vec<DVec2> = ring.into_iter().flatten().collect();
        outline.dedup_by(|a, b| a.distance(*b) < 1e-9);
        if outline[0].distance(outline[outline.len() - 1]) < 1e-9 {
            outline.pop();
        }
        let span = |p: &Bend, s: f64| p.ends.as_ref().map_or((0.0, p.width), |[a, b]| if s == 0.0 { (a[0][0].x, b[0][0].x) } else { (a[a.len() - 1].last().unwrap().x, b[b.len() - 1].last().unwrap().x) });
        if let Some((_, p)) = made.last_mut() {
            let (u, v) = span(&c, 0.0);
            p.bent.push((DVec2::new(u, at), DVec2::new(v, at)));
        }
        let (u, v) = span(&c, 1.0);
        flats.push(sides2);
        made.push((c, Panel { frame: next, bent: vec![(DVec2::new(u, 0.0), DVec2::new(v, 0.0))], outline, from: None, forms: vec![] }));
        frame = next;
    }
    // All of it in one, and then cut once at each end.
    let planes = [0, 1].map(|s| miters[s].as_ref().filter(|_| !by_flat.get()[s]));
    let far = reach.get();
    let mut solids = vec![];
    let mut on = *parent;
    for ((c, p), ends) in made.iter_mut().zip(&flats) {
        let (o, x, y, z) = (on.to_world(c.a), on.x * c.e.x + on.y * c.e.y, on.x * c.w.x + on.y * c.w.y, on.normal());
        let local = |v: DVec3| DVec3::new(v.dot(x), v.dot(y), v.dot(z));
        c.cut = [0, 1].map(|s| planes[s].map(|m| Cut { at: local(m.at + m.facing * (m.gap / 2.0) - o), facing: local(m.facing), far: if s == 0 { far[0] - 1.0 } else { far[1] + 1.0 } }));
        solids.push(c.uncut(&on, t)?);
        let len = p.outline.iter().map(|q| q.y).fold(0.0, f64::max);
        let mut whole: Vec<DVec2> = Bend { ends: Some(beyond(ends, &c.cut)), ..c.clone() }.around(len).into_iter().flatten().collect();
        whole.dedup_by(|a, b| a.distance(*b) < 1e-9);
        if whole[0].distance(whole[whole.len() - 1]) < 1e-9 {
            whole.pop();
        }
        solids.push(slab(&whole, &p.frame, 0.0, t)?);
        on = p.frame;
    }
    let all = union_all(solids)?;
    let [one] = &all[..] else { return Err("The flange does not hang together. Check its profile.".into()) };
    let one = planes.iter().flatten().try_fold(one.clone(), |s, m| super::weld::cut(s, m.at + m.facing * (m.gap / 2.0), -m.facing))?;
    Ok((made, one))
}

/// How far before the outside corner a bend begins, for a radius of one: from
/// a square bend on, one radius.
fn tan_half(angle: f64) -> f64 {
    if angle >= std::f64::consts::FRAC_PI_2 { 1.0 } else { (angle / 2.0).tan() }
}

impl FlangeOptions {
    /// How far the bend begins inside of the edge.
    fn inset(&self, t: f64, r: f64) -> f64 {
        let tan = tan_half(self.angle_deg.to_radians());
        match self.place {
            FlangePlace::BendOutside => 0.0,
            FlangePlace::MaterialInside => (r + t) * tan,
            FlangePlace::MaterialOutside => r * tan,
            FlangePlace::VirtualSharp => {
                let from = if self.how.measure == FlangeMeasure::InnerVirtualSharp { r } else { r + t };
                from * (self.angle_deg.to_radians() / 2.0).tan().clamp(0.0, 1e4)
            }
            FlangePlace::TangentToBend => r + t,
        }
    }
}

/// The corner between two sides, as far inside as their bends begin.
fn inner_corner(c: DVec2, w1: DVec2, w2: DVec2, inset: f64) -> DVec2 {
    c - (w1 + w2) * (inset / (1.0 + w1.dot(w2)).max(1e-6))
}

/// A round hole where two bends meet, through all that is there.
#[allow(clippy::too_many_arguments)]
fn corner_hole(state: &mut State, si: usize, pi: usize, c: DVec2, w1: DVec2, w2: DVec2, o: &FlangeOptions, size: f64) -> Result<(), String> {
    let s = &state.sheets[si];
    let (t, r) = (s.t, o.radius.unwrap_or(s.r));
    let f = s.panels[pi].frame;
    let at = s.body(state).ok_or("The sheet no longer exists.")?;
    let q = inner_corner(c, w1, w2, o.inset(t, r));
    let reach = 2.0 * (r + t);
    let edges = region_edges(&Region { outer: vec![Seg::Circle { center: q, radius: size / 2.0 }], holes: vec![] }, &f, f.normal() * -reach)?;
    let tool = Solid::extrude(&edges, k(f.normal() * (t + 2.0 * reach))).map_err(|e| format!("{e:?}"))?;
    let left = bodies_of(b(&state.body[at]) - b(&tool))?;
    let [one] = &left[..] else { return Err("The hole at the corner would cut the sheet in two.".into()) };
    state.body[at] = one.clone();
    Ok(())
}

fn flange(f: &Feature, state: &mut State, edge: &EdgeRef, o: &FlangeOptions, joined: [Option<(DVec2, DVec2)>; 2], gap_at_miter: f64, later: &mut Vec<(usize, Solid)>) -> Result<(), String> {
    let FlangeOptions { length, angle_deg, radius, ends: (start, end), reverse, .. } = *o;
    latest(state)?;
    let Some((si, (pi, p, q, far, j))) = find_side(state, edge) else { return Err("Select a straight edge of a flat side of the sheet that has no bend yet.".into()) };
    let sheet = state.sheets[si].clone();
    let at = sheet.body(state).ok_or("The sheet this edge belongs to no longer exists.")?;
    let (t, r) = (sheet.t, radius.unwrap_or(sheet.r));
    let most = if o.how.measure == FlangeMeasure::TangentBend { 350.0 } else { 180.0 };
    if !(1.0..=most).contains(&angle_deg) || r < 1e-3 {
        return Err("The angle must be from 1 to 180 degrees, and the radius greater than zero.".into());
    }
    let angle = angle_deg.to_radians();
    // Length is up to where the outsides would meet, or the insides, or to
    // where the bend ends.
    let l = length - match o.how.measure {
        FlangeMeasure::OuterVirtualSharp => (r + t) * tan_half(angle),
        FlangeMeasure::InnerVirtualSharp => r * tan_half(angle),
        FlangeMeasure::TangentBend => 0.0,
    };
    if l <= 1e-6 {
        return Err("The flange is shorter than its bend.".into());
    }
    let panel = sheet.panels[pi].clone();
    let dir = (q - p).normalize();
    let w = DVec2::new(dir.y, -dir.x);
    let inset = o.inset(t, r);
    // Beside a bend that is there already, a small gap keeps them apart.
    let gap = (t * 0.1).max(0.1);
    let beside = |c: DVec2| panel.bent.iter().any(|(u, v)| c.distance(*u) < 1e-6 || c.distance(*v) < 1e-6);
    let (p_edge, q_edge) = (p, q);
    let (mut p, mut q) = (p + dir * start, q - dir * end);
    let corner = |j: &Option<(DVec2, DVec2)>| j.map(|(c, w2)| (inner_corner(c, w, w2, inset), w2));
    let (cp, cq) = (corner(&joined[0]), corner(&joined[1]));
    // The strip goes to the corner, the bend only to where the other begins.
    let (mut ep, mut eq) = (p, q);
    match cp {
        Some((c, _)) => p += dir * (c - p).dot(dir),
        None if beside(p) => {
            p += dir * gap;
            ep = p;
        }
        None => {}
    }
    match cq {
        Some((c, _)) => q += dir * (c - q).dot(dir),
        None if beside(q) => {
            q -= dir * gap;
            eq = q;
        }
        None => {}
    }
    if cp.is_some() {
        ep = if (p - ep).dot(dir) > 0.0 { ep } else { p };
    }
    if cq.is_some() {
        eq = if (eq - q).dot(dir) > 0.0 { eq } else { q };
    }
    if (q - p).dot(dir) <= 1e-6 {
        return Err("Nothing is left of the flange between its offsets.".into());
    }
    let mut body = state.body[at].clone();
    let mut new = panel.clone();
    if inset > 0.0 {
        // The strip that the bend takes the place of.
        let eps = t * 0.01;
        let strip = vec![ep - w * inset, eq - w * inset, eq + w * eps, ep + w * eps];
        let cut = slab(&strip, &panel.frame, -eps, t + eps)?;
        let left = bodies_of(b(&body) - b(&cut))?;
        let [one] = &left[..] else { return Err("The flange would cut the sheet in two.".into()) };
        body = one.clone();
        let n = new.outline.len();
        let (u, v) = (new.outline[j], new.outline[(j + 1) % n]);
        let mut o: Vec<DVec2> = vec![];
        for i in 0..n {
            o.push(new.outline[i]);
            if i == j {
                o.extend([ep, ep - w * inset, eq - w * inset, eq]);
            }
        }
        let _ = (u, v);
        o.dedup_by(|a, b| a.distance(*b) < 1e-7);
        if o[0].distance(o[o.len() - 1]) < 1e-7 {
            o.pop();
        }
        new.outline = spurs(o);
        (p, q) = (p - w * inset, q - w * inset);
    }
    // Beside a bend that does not reach the end of its edge.
    if o.relief {
        let size = t * o.how.ratio.clamp(0.05, 10.0);
        let (wide, deep) = match o.how.relief {
            ReliefShape::Tear => (t * 0.02, t * 0.02),
            _ => (size, size),
        };
        for (free, at_end, d) in [(cp.is_none() && (p - p_edge).dot(dir) > gap * 1.5 + 1e-6, p, dir), (cq.is_none() && (q_edge - q).dot(dir) > gap * 1.5 + 1e-6, q, -dir)] {
            if !free {
                continue;
            }
            let a = at_end;
            let mut cut = vec![a - w * deep, a - d * wide - w * deep, a - d * wide + w * (inset + t * 0.01), a + w * (inset + t * 0.01)];
            if profile::signed_area(&cut) < 0.0 {
                cut.reverse();
            }
            let mut tools = b(&body) - b(&slab(&cut, &panel.frame, -t * 0.01, t * 1.01)?);
            if o.how.relief == ReliefShape::Obround {
                // Its end round.
                let c = a - d * (wide / 2.0) - w * deep;
                let edges = region_edges(&Region { outer: vec![Seg::Circle { center: c, radius: wide / 2.0 }], holes: vec![] }, &panel.frame, panel.frame.normal() * (-t * 0.01))?;
                let end = Solid::extrude(&edges, k(panel.frame.normal() * (t * 1.02))).map_err(|e| format!("{e:?}"))?;
                tools = tools - b(&end);
            }
            let left = bodies_of(tools)?;
            if let [one] = &left[..] {
                body = one.clone();
            }
        }
    }
    new.bent.push((p, q));
    let up = far != reverse;
    if !o.chain.is_empty() {
        let c = Bend { parent: pi, a: q, e: -dir, w, width: p.distance(q), up, angle, radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
        let miters = [(cq, -dir), (cp, dir)].map(|(j, into)| {
            j.map(|(at, w2)| {
                let half = (w + w2).normalize_or_zero();
                let m = (into - half * into.dot(half)).normalize_or_zero();
                Miter { at: panel.frame.to_world(at), facing: panel.frame.x * m.x + panel.frame.y * m.y, gap: gap_at_miter }
            })
        });
        let (made, solid) = run(&panel.frame, &c, &sheet, &o.chain, &miters)?;
        state.body[at] = body;
        let mut tool = state.tools.get(&f.id).map(|t| t.solids.clone()).unwrap_or_default();
        tool.push(solid.clone());
        state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Add }));
        // (Joined all at once in the end, which is quicker.)
        later.push((at, solid));
        let s = &mut state.sheets[si];
        s.panels[pi] = new;
        let mut parent = pi;
        for (c, p) in made {
            s.panels.push(Panel { from: Some(Bend { parent, ..c }), ..p });
            parent = s.panels.len() - 1;
        }
        return Ok(());
    }
    let c = Bend { parent: pi, a: q, e: -dir, w, width: p.distance(q), up, angle, radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
    let frame = c.next(&panel.frame, t);
    let mut outline = vec![DVec2::ZERO, DVec2::new(c.width, 0.0), DVec2::new(c.width, l), DVec2::new(0.0, l)];
    // Cut, or grown, to the plane halfway to the next flange.
    for (side, j) in [(1, cp), (0, cq)] {
        let Some((at_corner, w2)) = j else { continue };
        let half = (w + w2).normalize_or_zero();
        let m2 = if side == 0 { -dir } else { dir };
        let m2 = (m2 - half * m2.dot(half)).normalize_or_zero();
        let m = panel.frame.x * m2.x + panel.frame.y * m2.y;
        let at3 = panel.frame.to_world(at_corner);
        let n = frame.normal();
        let x_at = |y: f64| {
            let a = m.dot(frame.x);
            let xs = [0.0, t].map(|z| (gap_at_miter / 2.0 - m.dot(frame.origin + frame.y * y + n * z - at3)) / a);
            if side == 0 { xs[0].max(xs[1]) } else { xs[0].min(xs[1]) }
        };
        let (x0, x1) = (x_at(0.0), x_at(l));
        // It may stand out beside its bend, if it does not run into the other
        // one when they are flat.
        let free = |y: f64| c.allowance(&sheet) + y - gap_at_miter / 2.0;
        if side == 0 {
            outline[0].x = x0.max(-free(0.0));
            outline[3].x = x1.max(-free(l));
        } else {
            outline[1].x = x0.min(c.width + free(0.0));
            outline[2].x = x1.min(c.width + free(l));
        }
    }
    if outline[0].x >= outline[1].x {
        return Err("Nothing is left of the flange between its neighbours.".into());
    }
    if outline[3].x >= outline[2].x - 1e-9 {
        // The miters meet before the flange ends.
        let (a, b0, c0, d0) = (outline[0], outline[1], outline[2], outline[3]);
        let k1 = (b0.x - a.x) / ((b0.x - a.x) - (c0.x - d0.x));
        outline = vec![a, b0, a.lerp(d0, k1)];
    }
    let solids = vec![c.solid(&panel.frame, t)?, slab(&outline, &frame, 0.0, t)?];
    state.body[at] = body;
    let mut tool = state.tools.get(&f.id).map(|t| t.solids.clone()).unwrap_or_default();
    tool.extend(solids.iter().cloned());
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Add }));
    join(state, Some(at), solids)?;
    let s = &mut state.sheets[si];
    s.panels[pi] = new;
    s.panels.push(Panel { frame, bent: vec![(DVec2::ZERO, DVec2::new(c.width, 0.0))], outline, from: Some(c), forms: vec![] });
    Ok(())
}

/// Without corners that lead out and back on the same line.
fn spurs(mut o: Vec<DVec2>) -> Vec<DVec2> {
    let mut i = 0;
    while o.len() > 3 && i < o.len() {
        let n = o.len();
        let (a, c, e) = (o[(i + n - 1) % n], o[i], o[(i + 1) % n]);
        let (u, v) = ((c - a).normalize_or_zero(), (e - c).normalize_or_zero());
        if u == DVec2::ZERO || v == DVec2::ZERO || cross(u, v).abs() < 1e-9 {
            o.remove(i);
            i = i.saturating_sub(2);
        } else {
            i += 1;
        }
    }
    o
}

/// The one line of a sketch on a panel: the sheet, the panel, the line with
/// what stays to its left, and whether it was drawn on the far side.
fn drawn_line(doc: &Document, state: &State, sketch: FeatureId, other: bool) -> Result<(usize, usize, DVec2, DVec2, bool), String> {
    latest(state)?;
    let (s, fr) = get_sketch(doc, state, sketch)?;
    let mut lines = s.live_entities().filter_map(|(_, e)| match e.kind {
        EntityKind::Line { a, b } if !e.construction => Some((s.p(a), s.p(b))),
        _ => None,
    });
    let (Some((a, c)), None) = (lines.next(), lines.next()) else { return Err("The sketch must have one line: where to bend.".into()) };
    let (a, c) = (fr.to_world(a), fr.to_world(c));
    let mid = (a + c) * 0.5;
    let found = on_panel(state, mid, (c - a).normalize_or_zero());
    let Some((si, pi)) = found else { return Err("Draw the line on a flat face of the sheet.".into()) };
    let sheet = &state.sheets[si];
    let panel = &sheet.panels[pi];
    let (mut u, mut v) = (panel.frame.to_local(a), panel.frame.to_local(c));
    let far = (mid - panel.frame.origin).dot(panel.frame.normal()) > sheet.t * 0.5;
    // The larger side stays, unless it is to be the other one.
    let dir = (v - u).normalize();
    let out = DVec2::new(dir.y, -dir.x);
    let area = |p: &[DVec2]| profile::signed_area(p).abs();
    let smaller_stays = area(&clip(&panel.outline, out, out.dot(u))) > area(&panel.outline) * (0.5 + 1e-9);
    if other != smaller_stays {
        std::mem::swap(&mut u, &mut v);
    }
    Ok((si, pi, u, v, far))
}

/// The panel a place is on.
fn on_panel(state: &State, at: DVec3, along: DVec3) -> Option<(usize, usize)> {
    let inside = |p: &Panel, t: f64| {
        let z = (at - p.frame.origin).dot(p.frame.normal());
        let q = p.frame.to_local(at);
        let flat = along.dot(p.frame.normal()).abs() < 1e-6;
        flat && z > -1e-3 && z < t + 1e-3 && (0..p.outline.len()).filter(|i| {
            let (u, v) = (p.outline[*i], p.outline[(*i + 1) % p.outline.len()]);
            (u.y > q.y) != (v.y > q.y) && q.x < (v.x - u.x) * (q.y - u.y) / (v.y - u.y) + u.x
        }).count() % 2 == 1
    };
    (0..state.sheets.len()).rev().find_map(|i| Some((i, state.sheets[i].panels.iter().position(|p| inside(p, state.sheets[i].t))?)))
}

/// Bend a panel along a line from `u` to `v`; what lies to its left stays.
/// Returns the panel that moved.
fn bend(state: &mut State, si: usize, pi: usize, (u, v): (DVec2, DVec2), angle_deg: f64, radius: Option<f64>, up: bool) -> Result<usize, String> {
    let old = state.sheets[si].clone();
    let at = old.body(state).ok_or("The sheet no longer exists.")?;
    let (t, r) = (old.t, radius.unwrap_or(old.r));
    if !(1.0..=179.0).contains(&angle_deg) || r < 1e-3 {
        return Err("The angle must be from 1 to 179 degrees, and the radius greater than zero.".into());
    }
    let panel = &old.panels[pi];
    let dir = (v - u).normalize();
    // Away from what stays.
    let w = DVec2::new(dir.y, -dir.x);
    let angle = angle_deg.to_radians();
    let allowance = old.calc.len(angle, r, t);
    let line = w.dot(u);
    let stays = clip(&panel.outline, -w, -(line - allowance / 2.0));
    let moves = clip(&panel.outline, w, line + allowance / 2.0);
    if stays.len() < 3 || moves.len() < 3 {
        return Err("There is too little on one side of the line.".into());
    }
    if panel.bent.iter().any(|(m, n)| {
        let (a, b) = (w.dot(*m) - line, w.dot(*n) - line);
        a.min(b) < -1e-6 && a.max(b) > 1e-6
    }) {
        return Err("The line runs across a bend of the sheet. Make this bend before the flange there.".into());
    }
    // How wide the sheet is there.
    let strip = clip(&clip(&panel.outline, w, line - allowance / 2.0), -w, -(line + allowance / 2.0));
    let span = strip.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, q| (m.0.min(dir.dot(*q)), m.1.max(dir.dot(*q))));
    let start = dir * span.1 + w * (line - allowance / 2.0);
    let c = Bend { parent: pi, a: start, e: -dir, w, width: span.1 - span.0, up, angle, radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
    let local = |q: DVec2| DVec2::new((q - start).dot(c.e), (q - start).dot(w) - allowance);
    let beyond = |q: DVec2| w.dot(q) > line;
    let mut new = old.clone();
    let n = new.panels.len();
    let mut own = panel.bent.clone();
    own.retain(|s| !beyond((s.0 + s.1) * 0.5));
    let gone: Vec<(DVec2, DVec2)> = panel.bent.iter().filter(|s| beyond((s.0 + s.1) * 0.5)).map(|s| (local(s.0), local(s.1))).collect();
    own.push((start, start - dir * c.width));
    new.panels[pi].bent = own;
    new.panels[pi].outline = stays;
    // The panel itself hangs on the side that stays: is that where it came from?
    if panel.from.is_some() && gone.len() > panel.bent.iter().filter(|s| !beyond((s.0 + s.1) * 0.5)).count() && panel.bent.first().is_some_and(|s| beyond((s.0 + s.1) * 0.5)) {
        return Err("The other side has to stay: this one hangs on a bend. Turn on Other side.".into());
    }
    let mut far_panel = Panel { frame: c.next(&panel.frame, t), outline: moves.iter().map(|q| local(*q)).collect(), bent: gone, from: Some(c.clone()), forms: vec![] };
    far_panel.bent.push((DVec2::ZERO, DVec2::new(c.width, 0.0)));
    let (there, here): (Vec<_>, Vec<_>) = panel.forms.iter().cloned().partition(|f| beyond(f.line.iter().copied().sum::<DVec2>() / f.line.len().max(1) as f64));
    far_panel.forms = there.iter().map(|f| f.map(local)).collect();
    new.panels[pi].forms = here;
    for p in new.panels.iter_mut() {
        if let Some(x) = p.from.as_mut().filter(|x| x.parent == pi && beyond(x.a + x.e * (x.width * 0.5))) {
            (x.parent, x.a, x.e, x.w) = (n, local(x.a), DVec2::new(x.e.dot(c.e), x.e.dot(w)), DVec2::new(x.w.dot(c.e), x.w.dot(w)));
        }
    }
    new.panels.push(far_panel);
    // Parents come first.
    let mut order: Vec<usize> = vec![];
    while order.len() < new.panels.len() {
        let more: Vec<usize> = (0..new.panels.len()).filter(|i| !order.contains(i) && new.panels[*i].from.as_ref().is_none_or(|x| order.contains(&x.parent))).collect();
        if more.is_empty() {
            return Err("The sheet could not be bent here.".into());
        }
        order.extend(more);
    }
    let mut frames: Vec<Frame> = new.panels.iter().map(|p| p.frame).collect();
    for i in &order {
        if let Some(x) = &new.panels[*i].from {
            frames[*i] = x.next(&frames[x.parent], t);
        }
    }
    let body = state.body[at].clone();
    let mut all = vec![];
    for i in 0..n {
        let was = &old.panels[i].frame;
        let shape = if i == pi { slab(&new.panels[pi].outline, was, 0.0, t)? } else { slab(&old.panels[i].outline, was, 0.0, t)? };
        all.extend(bodies_of(b(&body) * b(&shape))?.iter().map(|s| place(s, was, &frames[i])));
    }
    // What moves lay in the plane of the panel.
    let flat = Frame { origin: panel.frame.to_world(start + w * allowance), x: panel.frame.x * c.e.x + panel.frame.y * c.e.y, y: panel.frame.x * w.x + panel.frame.y * w.y };
    all.extend(bodies_of(b(&body) * b(&slab(&moves, &panel.frame, 0.0, t)?))?.iter().map(|s| place(s, &flat, &frames[n])));
    for (i, p) in new.panels.iter_mut().enumerate() {
        p.frame = frames[i];
    }
    for p in &new.panels {
        if let Some(x) = &p.from {
            all.push(x.solid(&frames[x.parent], t)?);
        }
    }
    let map: Vec<usize> = order.clone();
    let place_of = |i: usize| map.iter().position(|x| *x == i).unwrap();
    let mut sorted: Vec<Panel> = order.iter().map(|i| new.panels[*i].clone()).collect();
    for p in &mut sorted {
        if let Some(x) = &mut p.from {
            x.parent = place_of(x.parent);
        }
    }
    new.panels = sorted;
    let whole = cleaned(union_all(all)?);
    let [one] = &whole[..] else { return Err("The sheet could not be bent in one piece here.".into()) };
    state.body[at] = one.clone();
    state.sheets[si] = new;
    Ok(place_of(n))
}

/// A bend laid flat, with what was cut out of it.
fn unbent(body: &Solid, s: &Sheet, c: &Bend, folded: &Frame, flat: &Frame) -> Result<Vec<Solid>, String> {
    let l = c.allowance(s);
    if c.flat.is_some() {
        let there = bodies_of(b(body) * b(&c.laid(folded, l, s.t)?))?;
        return Ok(there.iter().map(|p| place(p, folded, flat)).collect());
    }
    let whole = c.solid(folded, s.t)?;
    let piece = bodies_of(b(body) * b(&whole))?;
    let volume: f64 = piece.iter().map(|p| p.volume()).sum();
    let l_strip = c.laid(flat, l, s.t)?;
    let ccw = |mut v: Vec<DVec2>| {
        if profile::signed_area(&v) < 0.0 {
            v.reverse();
        }
        v
    };
    let at = |x: f64, y: f64| c.a + c.e * x + c.w * y;
    let (lo, hi) = c.reach()[0];
    if (volume - whole.volume()).abs() < 1e-7 * whole.volume().max(1.0) {
        return Ok(vec![l_strip]);
    }
    // Its inside, unrolled: that is where holes are smallest.
    let dir = |v: DVec2| folded.x * v.x + folded.y * v.y;
    let (e, w, n) = (dir(c.e), dir(c.w), folded.normal());
    let center = folded.to_world(c.a) + if c.up { n * (s.t + c.radius) } else { n * -c.radius };
    let down = if c.up { -n } else { n };
    // Piece by piece what is missing of the bend, unrolled and cut out of the
    // strip. (Each has an outline of its own, also where a hole just touches
    // the side of the bend.)
    let missing = bodies_of(b(&whole) - b(body))?;
    let mut out = b(&l_strip);
    for p in &missing {
        for face in p.iter_face() {
            let Some(SurfaceKind::Cylinder { radius }) = face.surface().map(|s| s.kind) else { continue };
            let axis = face.surface().map(|s| d(s.axis_z)).unwrap_or(e);
            if (radius - c.radius).abs() > 1e-6 || axis.cross(e).length() > 1e-6 {
                continue;
            }
            let mut segs: Vec<Vec<DVec2>> = vec![];
            for edge in face.iter_edge() {
                let pts = edge.approximation_segments(Tessellation { deflection_linear: 0.0005, deflection_angular: 0.05, relative_linear: true });
                segs.push(pts.into_iter().map(|q| {
                    let q = d(q) - center;
                    DVec2::new(q.dot(e), q.dot(w).atan2(q.dot(down)) / c.angle * l)
                }).collect());
            }
            let mut loops: Vec<Vec<DVec2>> = vec![];
            while let Some(mut line) = segs.pop() {
                while let Some(i) = segs.iter().position(|g| [g[0], g[g.len() - 1]].iter().any(|x| x.distance(line[line.len() - 1]) < 1e-5)) {
                    let mut g = segs.remove(i);
                    if g[0].distance(line[line.len() - 1]) > 1e-5 {
                        g.reverse();
                    }
                    line.extend(g.into_iter().skip(1));
                }
                if line.len() > 3 && line[0].distance(line[line.len() - 1]) < 1e-4 {
                    line.pop();
                    loops.push(line);
                }
            }
            loops.sort_by(|a, b| profile::signed_area(b).abs().total_cmp(&profile::signed_area(a).abs()));
            let Some((outer, holes)) = loops.split_first() else { continue };
            let poly = |v: &Vec<DVec2>| ccw(v.iter().map(|q| at(q.x.clamp(lo, hi), if q.y < 1e-4 { 0.0 } else if q.y > l - 1e-4 { l } else { q.y })).collect());
            let mut tool = b(&slab(&poly(outer), flat, -s.t, 2.0 * s.t)?);
            for h in holes {
                tool = tool - b(&slab(&poly(h), flat, -2.0 * s.t, 3.0 * s.t)?);
            }
            for t in bodies_of(tool)? {
                out = out - b(&t);
            }
        }
    }
    bodies_of(out)
}

/// A strip that lies flat bent, with what was cut out of it.
fn rebent(body: &Solid, s: &Sheet, c: &Bend, flat: &Frame, folded: &Frame) -> Result<Vec<Solid>, String> {
    let l = c.allowance(s);
    let whole = c.laid(flat, l, s.t)?;
    let piece = bodies_of(b(body) * b(&whole))?;
    let bent = Bend { flat: None, ..c.clone() };
    let volume: f64 = piece.iter().map(|p| p.volume()).sum();
    if (volume - whole.volume()).abs() < 1e-7 * whole.volume().max(1.0) {
        return Ok(vec![bent.solid(folded, s.t)?]);
    }
    let wrapped = |line: &[Vec<DVec2>], from: f64, to: f64| bent.wrapped(folded, s.t, l, line, from, to);
    // What is missing of the strip, piece by piece, wrapped round the bend
    // and cut out of it. (Each has an outline of its own, also where a hole
    // just touches the side of the bend.)
    let missing = bodies_of(b(&whole) - b(body))?;
    let mut out = b(&bent.solid(folded, s.t)?);
    for p in &missing {
        for face in p.iter_face() {
            // The side its panel has its frame on.
            let (q, m) = face.project(face.center());
            if d(m).dot(flat.normal()).abs() < 1.0 - 1e-6 || (d(q) - flat.origin).dot(flat.normal()).abs() > 1e-6 || !matches!(face.surface().map(|s| s.kind), Some(SurfaceKind::Plane)) {
                continue;
            }
            let mut segs: Vec<Vec<DVec2>> = vec![];
            for edge in face.iter_edge() {
                let mut pts: Vec<DVec2> = polyline(edge)
                    .into_iter()
                    .map(|q| {
                        let q = flat.to_local(q) - c.a;
                        let (x, y) = (q.dot(c.e), q.dot(c.w));
                        DVec2::new(x, if y.abs() < 1e-6 { 0.0 } else if (y - l).abs() < 1e-6 { l } else { y })
                    })
                    .collect();
                pts.dedup_by(|a, b| a.distance(*b) < 1e-7);
                let (a, z) = (pts[0], pts[pts.len() - 1]);
                if a.distance(z) < 1e-7 {
                    // A closed curve, in two halves.
                    let half = pts.len() / 2;
                    segs.push(pts[..=half].to_vec());
                    segs.push(pts[half..].to_vec());
                } else if pts.iter().all(|q| cross((z - a).normalize(), *q - a).abs() < 1e-7) {
                    segs.push(vec![a, z]);
                } else {
                    segs.push(pts);
                }
            }
            let mut loops: Vec<Vec<Vec<DVec2>>> = vec![];
            while let Some(first) = segs.pop() {
                let mut line = vec![first];
                loop {
                    let end = *line[line.len() - 1].last().unwrap();
                    if end.distance(line[0][0]) < 1e-5 && line.len() > 1 {
                        loops.push(line);
                        break;
                    }
                    let Some(i) = segs.iter().position(|g| g[0].distance(end) < 1e-5 || g[g.len() - 1].distance(end) < 1e-5) else {
                        return Err("The bend could not be folded: its outline is open.".into());
                    };
                    let mut g = segs.remove(i);
                    if g[0].distance(end) > 1e-5 {
                        g.reverse();
                    }
                    g[0] = end;
                    line.push(g);
                }
            }
            let area = |v: &Vec<Vec<DVec2>>| profile::signed_area(&v.iter().flatten().copied().collect::<Vec<_>>()).abs();
            loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
            let Some((outer, holes)) = loops.split_first() else { continue };
            let (r1, r2) = (c.radius - (c.radius * 0.5).min(0.1), c.radius + s.t + 0.1);
            let mut tool = b(&wrapped(outer, r1, r2)?);
            for h in holes {
                // An island left standing.
                tool = tool - b(&wrapped(h, r1 * 0.9, r2 + 0.1)?);
            }
            for t in bodies_of(tool)? {
                out = out - b(&t);
            }
        }
    }
    bodies_of(out)
}

/// Unfold and Fold: the bends of the round faces picked (none: all of them)
/// laid flat, or the flat ones bent again. The panel of `fixed` stays.
fn refold(state: &mut State, fixed: &Option<FaceRef>, picks: &[FaceRef], flat: bool) -> Result<(), String> {
    latest(state)?;
    let info = faces_of(state.all());
    // Which bend a picked round face belongs to.
    let mut picked: Vec<(usize, usize)> = vec![];
    for r in picks {
        let hit = resolve_face(&info, r).ok_or("A referenced face no longer exists. Edit the feature and reselect it.")?;
        let all = state.all();
        let face = all[hit.solid].iter_face().find(|x| x.id() == hit.id).ok_or("The face no longer exists.")?;
        let surface = face.surface();
        let Some(SurfaceKind::Cylinder { radius }) = surface.map(|s| s.kind) else { return Err("Select the round faces of bends.".into()) };
        let (o, z) = surface.map(|s| (d(s.origin), d(s.axis_z))).unwrap();
        let on = state.sheets.iter().enumerate().find_map(|(si, s)| {
            s.panels.iter().position(|p| {
                p.from.as_ref().is_some_and(|c| {
                    let f = &s.panels[c.parent].frame;
                    let center = f.to_world(c.a) + if c.up { f.normal() * (s.t + c.radius) } else { f.normal() * -c.radius };
                    let e = f.x * c.e.x + f.y * c.e.y;
                    c.flat.is_none() && z.normalize().cross(e).length() < 1e-6 && (o - center).cross(e).length() < 1e-5 && (radius - c.radius).min((radius - c.radius - s.t).abs()).abs() < 1e-5
                })
            }).map(|i| (si, i))
        });
        picked.push(on.ok_or("Select the round faces of bends that are not flat.")?);
    }
    let stays = match fixed {
        Some(r) => {
            let hit = resolve_face(&info, r).ok_or("The fixed face no longer exists. Edit the feature and reselect it.")?;
            state.sheets.iter().enumerate().find_map(|(si, s)| {
                s.panels.iter().position(|p| {
                    let (q, z) = (p.frame.to_local(r.point), (r.point - p.frame.origin).dot(p.frame.normal()));
                    let inside = (0..p.outline.len()).filter(|i| { let (a, b) = (p.outline[*i], p.outline[(i + 1) % p.outline.len()]); (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x }).count() % 2 == 1;
                    hit.planar && inside && hit.normal.dot(p.frame.normal()).abs() > 1.0 - 1e-6 && (z.abs() < 1e-4 || (z - s.t).abs() < 1e-4)
                }).map(|i| (si, i))
            }).ok_or("Select a flat face of the sheet as the fixed face.")?.into()
        }
        None => None::<(usize, usize)>,
    };
    let mut any = false;
    for si in 0..state.sheets.len() {
        let old = state.sheets[si].clone();
        let mut new = old.clone();
        let mut turned = vec![false; old.panels.len()];
        for (i, p) in new.panels.iter_mut().enumerate() {
            let Some(c) = &mut p.from else { continue };
            if flat && c.flat.is_none() && (picks.is_empty() || picked.contains(&(si, i))) {
                c.flat = Some(old.calc.len(c.angle, c.radius, old.t));
                c.cut = [None; 2];
                turned[i] = true;
            } else if !flat && c.flat.is_some() {
                c.flat = None;
                turned[i] = true;
            }
        }
        if !turned.contains(&true) {
            continue;
        }
        any = true;
        let at = old.body(state).ok_or("The sheet no longer exists.")?;
        if old.panels.iter().any(|p| !p.forms.is_empty()) {
            return Err("A sheet with forms pressed into it cannot be unfolded. Put the forms after Fold.".into());
        }
        for i in 0..new.panels.len() {
            if let Some(c) = &new.panels[i].from {
                new.panels[i].frame = c.next(&new.panels[c.parent].frame, new.t);
            }
        }
        if let Some((_, i)) = stays.filter(|s| s.0 == si) {
            // All of it moved so that this panel is where it was.
            let (from, to) = (new.panels[i].frame, old.panels[i].frame);
            let m = |f: &Frame| DMat3::from_cols(f.x, f.y, f.normal());
            let q = m(&to) * m(&from).transpose();
            for p in &mut new.panels {
                p.frame = Frame { origin: to.origin + q * (p.frame.origin - from.origin), x: q * p.frame.x, y: q * p.frame.y };
            }
        }
        let body = state.body[at].clone();
        let mut all = vec![];
        for (i, p) in old.panels.iter().enumerate() {
            all.extend(old.piece(&body, i)?.iter().map(|x| place(x, &p.frame, &new.panels[i].frame)));
            let Some(c) = &p.from else { continue };
            let (f, g) = (&old.panels[c.parent].frame, &new.panels[c.parent].frame);
            all.extend(match (c.flat.is_some(), turned[i]) {
                (false, true) => unbent(&body, &old, c, f, g)?,
                (true, true) => rebent(&body, &old, c, f, g)?,
                _ => bodies_of(b(&body) * b(&c.solid(f, old.t)?))?.iter().map(|x| place(x, f, g)).collect(),
            });
        }
        let whole = cleaned(union_all(all)?);
        let [one] = &whole[..] else { return Err("The sheet does not hang together there. A cut may go all the way through a bend.".into()) };
        state.body[at] = one.clone();
        state.sheets[si] = new;
    }
    match (any, flat) {
        (true, _) => Ok(()),
        (_, true) => Err("There is no bend to unfold.".into()),
        _ => Err("There is no bend to fold: put it after Unfold.".into()),
    }
}

fn unrolled(state: &State, s: &Sheet, at: usize) -> Result<(Solid, Vec<(DVec3, DVec3)>, Vec<BendNote>), String> {
    let frames = s.flat_frames();
    let body = &state.body[at];
    let (mut all, mut lines, mut notes) = (vec![], vec![], vec![]);
    for (i, p) in s.panels.iter().enumerate() {
        all.extend(s.piece(body, i)?.iter().map(|x| place(x, &p.frame, &frames[i])));
        if let Some(c) = &p.from {
            let f = &frames[c.parent];
            let l = c.allowance(s);
            let middle = c.reach()[1];
            all.extend(unbent(body, s, c, &s.panels[c.parent].frame, f)?);
            let m = f.normal() * s.t;
            // Whole again where a gusset is pressed over it, with its sides.
            for x in &c.over {
                let at = |x: f64, y: f64| c.a + c.e * x + c.w * y;
                let (u, v) = (x.wide.0.max(0.0), x.wide.1.min(c.width));
                let mut part = vec![at(u, 0.0), at(v, 0.0), at(v, l), at(u, l)];
                if profile::signed_area(&part) < 0.0 {
                    part.reverse();
                }
                all.push(slab(&part, f, 0.0, s.t)?);
                let [a, b] = x.ends;
                lines.extend([(a.0, b.0), (a.1, b.1)].map(|(a, b)| (f.to_world(at(a, 0.0)) + m, f.to_world(at(b, l)) + m)));
            }
            lines.push((f.to_world(c.a + c.e * middle.0 + c.w * (l / 2.0)) + m, f.to_world(c.a + c.e * middle.1 + c.w * (l / 2.0)) + m));
            // Seen from the side with the thickness of the first panel.
            let same = f.normal().dot(frames[0].normal()) > 0.0;
            notes.push(BendNote { line: (DVec2::ZERO, DVec2::ZERO), up: c.up == same, angle_deg: c.angle.to_degrees(), radius: c.radius });
        }
    }
    // What is pressed in shows as its outline, on a whole sheet.
    for (i, p) in s.panels.iter().enumerate() {
        for form in &p.forms {
            all.push(slab(form.fill.as_ref().unwrap_or(&form.line), &frames[i], 0.0, s.t)?);
            let form = &form.line;
            let n = frames[i].normal() * s.t;
            // (Not where a gusset goes on over a bend.)
            let bends = s.panels.iter().filter_map(|q| q.from.as_ref().filter(|c| c.parent == i)).map(|c| (c.a, c.w)).chain(p.from.as_ref().map(|_| (DVec2::ZERO, DVec2::Y))).collect::<Vec<_>>();
            let open = |a: DVec2, b: DVec2| bends.iter().any(|(o, w)| (a - *o).dot(*w).abs() < 1e-6 && (b - *o).dot(*w).abs() < 1e-6);
            lines.extend((0..form.len()).map(|j| (form[j], form[(j + 1) % form.len()])).filter(|(a, b)| !open(*a, *b)).map(|(a, b)| (frames[i].to_world(a) + n, frames[i].to_world(b) + n)));
        }
    }
    let whole = cleaned(union_all(all)?);
    let [one] = &whole[..] else { return Err("The sheet does not hang together when it is flat.".into()) };
    Ok((one.clone(), lines, notes))
}

/// A body that is pressed into sheets: its Z axis goes into them.
struct Press {
    body: Solid,
    /// What breaks through, as faces and the way they look.
    open: Vec<(u64, DVec3)>,
}

impl Press {
    fn of(part: &Document) -> Result<Press, String> {
        if part.features.is_empty() {
            return Err("Choose the part that is pressed into the sheet.".into());
        }
        let state = Kernel::new().build(part, &hashes(part, part.active_len()));
        let [body] = &state.body[..] else { return Err("The part that presses must have one body.".into()) };
        let info = faces_of([body]);
        let mut open = vec![];
        for p in &part.paints {
            let mendy_document::looks::Target::Face(r) = &p.on else { continue };
            let [red, green, blue] = p.look.color;
            if red > 0.8 && green < 0.2 && blue < 0.2 {
                let f = resolve_face(&info, r).ok_or("A red face of the part that presses no longer exists.")?;
                open.push((f.id, f.normal.normalize_or_zero()));
            }
        }
        let [lo, hi] = body.bounding_box();
        if lo.z > 1e-3 || hi.z < 1e-3 {
            return Err("The part that presses must stand on its Front Plane, or reach through it.".into());
        }
        Ok(Press { body: body.share(), open })
    }

    /// What it adds to a sheet there, what it takes, its outline on the sheet
    /// (in the frame), and what breaks through.
    #[allow(clippy::type_complexity)]
    fn at(&self, f: &Frame, t: f64) -> Result<(Solid, Solid, Vec<DVec2>, Vec<Solid>), String> {
        let own = Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
        let [lo, hi] = self.body.bounding_box();
        let big = (d(hi) - d(lo)).length() * 2.0 + t * 8.0;
        let above = |z: f64| -> Result<Solid, String> { slab(&[DVec2::new(-big, -big), DVec2::new(big, -big), DVec2::new(big, big), DVec2::new(-big, big)], &own, z, big) };
        let one = |mut v: Vec<Solid>, what: &str| if v.len() == 1 { Ok(v.remove(0)) } else { Err(what.to_string()) };
        let fat = extra::grown(&self.body, t).map_err(|_| "The part that presses cannot be thickened by the sheet. Round its edges.")?;
        let add = one(bodies_of(b(&fat) * b(&above(t - 1e-3)?))?, "The part that presses does not rise above the sheet in one piece.")?;
        let cut = one(bodies_of(b(&self.body) * b(&above(-t * 0.2 - 0.01)?))?, "The part that presses falls into pieces at the sheet.")?;
        // The rim of what it adds, on the sheet.
        let info = faces_of([&add]);
        let base = info.iter().filter(|x| x.planar && x.normal.z < -0.999 && (x.center.z - t + 1e-3).abs() < 1e-5).max_by(|a, c| a.area.total_cmp(&c.area)).ok_or("The part that presses does not stand on the sheet.")?;
        let face = add.iter_face().find(|x| x.id() == base.id).ok_or("The part that presses does not stand on the sheet.")?;
        let mut left: Vec<Vec<DVec2>> = face.iter_edge().map(|e| polyline(e).into_iter().map(|p| DVec2::new(p.x, p.y)).collect()).collect();
        let mut rims: Vec<Vec<DVec2>> = vec![];
        while let Some(mut line) = left.pop() {
            while let Some(i) = left.iter().position(|g| [g[0], g[g.len() - 1]].iter().any(|x| x.distance(line[line.len() - 1]) < 1e-5)) {
                let mut g = left.remove(i);
                if g[0].distance(line[line.len() - 1]) > 1e-5 {
                    g.reverse();
                }
                line.extend(g.into_iter().skip(1));
            }
            if line.len() > 3 {
                line.pop();
                rims.push(line);
            }
        }
        let foot = rims.into_iter().max_by(|a, c| profile::signed_area(a).abs().total_cmp(&profile::signed_area(c).abs())).ok_or("The part that presses does not stand on the sheet.")?;
        let mut open = vec![];
        for (id, n) in &self.open {
            for piece in self.body.surf_offset(&[*id], 0.0).map_err(|e| format!("{e}"))? {
                for s in piece.surf_prism(k(*n * (t * 1.5 + 0.01))).map_err(|e| format!("{e}"))? {
                    open.push(place(&s, &own, f));
                }
            }
        }
        Ok((place(&add, &own, f), place(&cut, &own, f), foot, open))
    }
}

#[allow(clippy::too_many_arguments)]
fn form(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, shape: FormShape, (length, width, height): (f64, f64, f64), angle_deg: f64, reverse: bool, part: &Document) -> Result<(), String> {
    latest(state)?;
    let (s, fr) = get_sketch(doc, state, sketch)?;
    let press = if shape == FormShape::Own { Some(Press::of(part)?) } else { None };
    let pts: Vec<DVec3> = s.live_entities().filter_map(|(_, e)| match e.kind {
        EntityKind::Point { p } if !e.construction => Some(fr.to_world(s.p(p))),
        _ => None,
    }).collect();
    if pts.is_empty() {
        return Err("The sketch has no points. Put one wherever the shape is to be pressed in.".into());
    }
    let mut tool = vec![];
    for p in pts {
        let (si, pi) = on_panel(state, p, DVec3::ZERO).ok_or("The points must lie on a flat face of the sheet.")?;
        let sheet = &state.sheets[si];
        let t = sheet.t;
        let at = sheet.body(state).ok_or("The sheet no longer exists.")?;
        let panel = &sheet.panels[pi];
        let far = (p - panel.frame.origin).dot(panel.frame.normal()) > t * 0.5;
        let up = far != reverse;
        let turn = DVec2::from_angle(angle_deg.to_radians());
        // Upwards is where it is raised to.
        let n = panel.frame.normal() * if up { 1.0 } else { -1.0 };
        let dir = |v: DVec2| panel.frame.x * v.x + panel.frame.y * v.y;
        let o2 = panel.frame.to_local(p);
        let o = panel.frame.to_world(o2) + if up { DVec3::ZERO } else { panel.frame.normal() * t };
        let x = dir(turn);
        let y = n.cross(x);
        let local = Frame { origin: o, x, y };
        let y2 = DVec2::new(y.dot(panel.frame.x), y.dot(panel.frame.y));
        let (a, c) = (length / 2.0, width / 2.0);
        if press.is_none() && (height <= 1e-6 || length <= 2.2 * t || (shape != FormShape::Dimple && width <= 2.2 * t)) {
            return Err("The shape is too small for this thickness.".into());
        }
        let pill = |by: f64| -> Vec<Seg> {
            match shape {
                FormShape::Dimple => vec![Seg::Circle { center: DVec2::ZERO, radius: a - by }],
                _ => {
                    let (r, m) = (c - by, (a - c).max(0.0));
                    let q = |x: f64, y: f64| DVec2::new(x, y);
                    vec![Seg::Line(q(-m, -r), q(m, -r)), Seg::Arc { start: q(m, -r), mid: q(m + r, 0.0), end: q(m, r), center: q(m, 0.0) }, Seg::Line(q(m, r), q(-m, r)), Seg::Arc { start: q(-m, r), mid: q(-m - r, 0.0), end: q(-m, -r), center: q(-m, 0.0) }]
                }
            }
        };
        let prism = |outer: Vec<Seg>, from: f64, to: f64| -> Result<Solid, String> {
            let edges = region_edges(&Region { outer, holes: vec![] }, &local, n * from)?;
            Solid::extrude(&edges, k(n * (to - from))).map_err(|e| format!("{e:?}"))
        };
        let mut holes = vec![];
        let (add, cut, foot) = if let Some(p) = &press {
            let (add, cut, foot, open) = p.at(&local, t)?;
            holes = open;
            (add, cut, foot)
        } else if shape == FormShape::Louver {
            // A sloped roof, closed at its ends and open in front.
            let side = |x0: f64| Frame { origin: o + x * x0, x: y, y: n };
            let roof = |x0: f64, x1: f64, p: [DVec2; 3]| -> Result<Solid, String> {
                let outer = (0..3).map(|i| Seg::Line(p[i], p[(i + 1) % 3])).collect();
                let edges = region_edges(&Region { outer, holes: vec![] }, &side(x0), DVec3::ZERO)?;
                Solid::extrude(&edges, k(x * (x1 - x0))).map_err(|e| format!("{e:?}"))
            };
            let slope = height / width;
            let drop = t * (1.0 + slope * slope).sqrt();
            let out = roof(-a, a, [DVec2::new(-c, t - 1e-3), DVec2::new(c, t - 1e-3), DVec2::new(c, t + height)])?;
            let eps = t * 0.2 + 0.01;
            let z = |y: f64| t + (y + c) * slope - drop;
            let y0 = -c + (drop - t - eps) / slope;
            let hollow = roof(-a + t, a - t, [DVec2::new(y0, -eps), DVec2::new(c, -eps), DVec2::new(c, z(c))])?;
            (out, hollow, vec![DVec2::new(-a, -c), DVec2::new(a, -c), DVec2::new(a, c), DVec2::new(-a, c)])
        } else if shape == FormShape::DomedLouver {
            // Part of a ball: it stands on the sheet in an arc from one end
            // over the back to the other, and is cut off flat in front, where
            // it is as high as asked. Everywhere as thick as the sheet.
            if width > a + 1e-9 || height > a + 1e-9 {
                return Err("The width and the height of a domed louver can be half its length at most.".into());
            }
            // The arc on the sheet: its radius, and how far before the front
            // its middle lies; then how deep under the sheet the ball's is.
            let foot_r = (a * a + width * width) / (2.0 * width);
            let before = foot_r - width;
            let deep = (a * a - height * height) / (2.0 * height);
            let ball = foot_r.hypot(deep);
            // (The sheet must be cut through below, and open in front.)
            let within = |z: f64| (ball - t).powi(2) - z * z;
            if within(deep).max(0.0).sqrt() < before + 0.1 * t || within(before).max(0.0).sqrt() - deep < 0.05 * t {
                return Err("The shape is too small for this thickness.".into());
            }
            let middle = o + y * (c + before) + n * (t - deep);
            let big = 2.0 * ball + length;
            let part = |r: f64, z: f64| -> Result<Solid, String> {
                let room = [DVec2::new(-big, -c - t), DVec2::new(big, -c - t), DVec2::new(big, c), DVec2::new(-big, c)];
                let room = prism((0..4).map(|i| Seg::Line(room[i], room[(i + 1) % 4])).collect(), z, big)?;
                let v = bodies_of(b(&Solid::sphere(r).translate(k(middle))) * b(&room))?;
                let [one] = &v[..] else { return Err("The shape does not fit there.".into()) };
                Ok(one.clone())
            };
            let turn = (a / foot_r).asin();
            let foot = (0..=32).map(|i| { let q = turn * (i as f64 / 16.0 - 1.0); DVec2::new(foot_r * q.sin(), c + before - foot_r * q.cos()) }).collect();
            (part(ball, t - 1e-3)?, part(ball - t, -t * 0.2 - 0.01)?, foot)
        } else {
            let foot = profile::loop_polygon(&pill(0.0));
            (prism(pill(0.0), t - 1e-3, t + height)?, prism(pill(t), -t * 0.2 - 0.01, height)?, foot)
        };
        let mut body = b(&state.body[at]) + b(&add) - b(&cut);
        for h in &holes {
            body = body - b(h);
        }
        let body = bodies_of(body)?;
        let [one] = &body[..] else { return Err("The shape does not fit there.".into()) };
        state.body[at] = cleaned(vec![one.clone()]).remove(0);
        let mut foot: Vec<DVec2> = foot.into_iter().map(|q| o2 + turn * q.x + y2 * q.y).collect();
        if profile::signed_area(&foot) < 0.0 {
            foot.reverse();
        }
        state.sheets[si].panels[pi].forms.push(Pressed { line: foot, fill: None });
        tool.push(add);
    }
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Add }));
    Ok(())
}

/// What a gusset looks like cut across its ridge, which is at the top of it
/// at zero: straight sides, and round or flat above.
struct Ridge {
    /// Half its width, had it sharp corners.
    half: f64,
    top: f64,
    draft: f64,
    /// The radius of its corners, and how much of the sides they take.
    round: f64,
    tangent: f64,
}

impl Ridge {
    fn of(width: f64, flat: Option<f64>, draft: f64) -> Result<Ridge, String> {
        let half = width / 2.0;
        let turn = ((std::f64::consts::FRAC_PI_2 - draft) / 2.0).tan();
        let round = flat.unwrap_or(half / turn);
        if round * turn > half + 1e-9 {
            return Err("The edge fillet is larger than half the width of the gusset.".into());
        }
        Ok(Ridge { half, top: 0.0, draft, round, tangent: round * turn })
    }

    /// Its inside, for a wall so thick.
    fn inner(&self, th: f64) -> Result<Ridge, String> {
        let half = self.half + th * self.draft.tan() - th / self.draft.cos();
        let all_round = self.half - self.tangent < 1e-9;
        if half < 0.02 * self.half || (all_round && self.round <= th * 1.001) {
            return Err("The indent is too narrow for this thickness.".into());
        }
        let round = (self.round - th).max(0.0);
        let turn = ((std::f64::consts::FRAC_PI_2 - self.draft) / 2.0).tan();
        Ok(Ridge { half, top: -th, draft: self.draft, round, tangent: if all_round { half } else { round * turn } })
    }

    fn wide(&self, deep: f64) -> f64 {
        self.half + (deep + self.top) * self.draft.tan()
    }

    fn side(&self) -> DVec2 {
        DVec2::new(self.draft.sin(), -self.draft.cos())
    }

    /// The middle of its corner on the right.
    fn center(&self) -> DVec2 {
        DVec2::new(self.half - self.tangent, self.top - self.round)
    }

    /// Down to so deep.
    fn outline(&self, deep: f64) -> Vec<Seg> {
        let flip = |q: DVec2| DVec2::new(-q.x, q.y);
        let foot = DVec2::new(self.wide(deep), -deep);
        let corner = DVec2::new(self.half, self.top);
        let (p, q, c) = (corner + self.side() * self.tangent, corner - DVec2::X * self.tangent, self.center());
        let mut v = vec![Seg::Line(flip(foot), foot), Seg::Line(foot, p)];
        if q.x < 1e-9 && self.round > 0.0 {
            v.push(Seg::Arc { start: p, mid: DVec2::new(0.0, self.top), end: flip(p), center: DVec2::new(0.0, c.y) });
        } else {
            let mid = |c: DVec2, a: DVec2, b: DVec2| c + ((a - c) + (b - c)).normalize() * self.round;
            if self.round > 1e-6 {
                v.push(Seg::Arc { start: p, mid: mid(c, p, q), end: q, center: c });
            }
            v.push(Seg::Line(q, flip(q)));
            if self.round > 1e-6 {
                v.push(Seg::Arc { start: flip(q), mid: flip(mid(c, p, q)), end: flip(p), center: flip(c) });
            }
        }
        v.push(Seg::Line(flip(p), flip(foot)));
        v
    }

    /// Is a point on its outline (which goes on downward)?
    fn has(&self, q: DVec2) -> bool {
        let q = DVec2::new(q.x.abs(), q.y);
        let from = q - DVec2::new(self.half, self.top);
        let low = from.dot(self.side());
        const NEAR: f64 = 1e-4;
        (low > self.tangent - NEAR && cross(from, self.side()).abs() < NEAR)
            || (q.y - self.top).abs() < NEAR && q.x < self.half - self.tangent + NEAR
            || self.round > 1e-6 && low < self.tangent + NEAR && ((q - self.center()).length() - self.round).abs() < NEAR
    }
}

/// Gussets pressed over a bend from outside: on its inner side they stand
/// between the two flanges like a rib, on the outer side they are hollow, so
/// that the sheet stays as thick all over.
fn gusset(f: &Feature, state: &mut State, faces: &[Option<FaceRef>; 2], how: &SheetGussetHow) -> Result<(), String> {
    latest(state)?;
    let [Some(fa), Some(fb)] = faces else { return Err("Select the flat faces on the two sides of a bend.".into()) };
    let info = faces_of(state.all());
    let mut on = vec![];
    for r in [fa, fb] {
        let face = resolve_face(&info, r).ok_or("A selected face no longer exists.")?;
        let found = if face.planar { on_panel(state, r.point, DVec3::ZERO).or_else(|| on_panel(state, face.center, DVec3::ZERO)) } else { None };
        on.push(found.ok_or("The faces must be flat faces of the sheet, on the two sides of a bend.")?);
    }
    let ((si, p1), (sj, p2)) = (on[0], on[1]);
    let sheet = state.sheets[si].clone();
    let between = |parent: usize, child: usize| sheet.panels[child].from.as_ref().is_some_and(|c| c.parent == parent);
    let (child, turned) = match (between(p1, p2), between(p2, p1)) {
        _ if si != sj => return Err("The faces belong to different sheets.".into()),
        (true, _) => (p2, false),
        (_, true) => (p1, true),
        _ => return Err("There is no bend between these faces.".into()),
    };
    let at = sheet.body(state).ok_or("The sheet no longer exists.")?;
    let c = sheet.panels[child].from.clone().unwrap();
    if c.flat.is_some() {
        return Err("The bend is laid flat. Put the gusset after Fold.".into());
    }
    let (t, r, turn) = (sheet.t, c.radius, c.angle);
    let th = how.thickness.unwrap_or(t);
    if turn > 170f64.to_radians() || turn < 5f64.to_radians() {
        return Err("The bend must turn by 5 to 170 degrees for a gusset.".into());
    }
    if !(how.width > 0.0 && th > 0.0) {
        return Err("The sizes must be greater than zero.".into());
    }
    let draft = how.draft_deg.unwrap_or(0.0);
    if !(0.0..=60.0).contains(&draft) {
        return Err("The side face draft must be from 0 to 60 degrees.".into());
    }
    // Seen along the bend, from its middle: x away from the first flange, y
    // to the inner side.
    let parent = sheet.panels[c.parent].frame;
    let dir = |v: DVec2| parent.x * v.x + parent.y * v.y;
    let (e, w, n) = (dir(c.e), dir(c.w), parent.normal());
    let inward = if c.up { n } else { -n };
    let start = parent.to_world(c.a) + if c.up { n * t } else { DVec3::ZERO };
    let axis = start + inward * r;
    let ahead = DVec2::new(turn.cos(), turn.sin());
    let last = DVec2::new(turn.sin(), -turn.cos());
    let tangent = r * (turn / 2.0).tan();
    let sharp = DVec2::new(tangent, -r);
    let (l1, l2) = match how.depth {
        Some(d) => (d / (turn / 2.0).sin(), d / (turn / 2.0).sin()),
        None if turned => (how.d2, how.d1),
        None => (how.d1, how.d2),
    };
    if l1.min(l2) <= tangent + 0.01 {
        return Err("The gusset does not reach beyond the bend. Make it larger.".into());
    }
    let (from, to) = (sharp - DVec2::X * l1, sharp + ahead * l2);
    let along = (to - from).normalize();
    let up = { let v = DVec2::new(-along.y, along.x); if v.dot(from - sharp) < 0.0 { -v } else { v } };
    let high = (from - sharp).dot(up);
    let ridge = Ridge::of(how.width, how.flat, draft.to_radians())?;
    let inner = ridge.inner(th)?;
    // Past the outside of the sheet.
    let deep = from.dot(up) + r + 1.5 * t + 1.0;
    let big = (l1.max(l2) + deep) * 3.0;
    let reach = ridge.wide(deep) + 1.0;
    let seen = |s: f64| Frame { origin: axis + e * s, x: w, y: inward };
    let side = seen(0.0).normal();
    // The room inside of the sheet's inner face set so far into it.
    let room = |s: f64, off: f64| -> Result<Solid, String> {
        let rho = r + off;
        let (a, b) = (DVec2::new(0.0, -rho), last * rho);
        let mid = DVec2::new((turn / 2.0).sin(), -(turn / 2.0).cos()) * rho;
        let (p, q) = (a - DVec2::X * big, b + ahead * big);
        let outer = vec![Seg::Line(p, a), Seg::Arc { start: a, mid, end: b, center: DVec2::ZERO }, Seg::Line(b, q), Seg::Line(q, p)];
        let edges = region_edges(&Region { outer, holes: vec![] }, &seen(s), side * -reach)?;
        Solid::extrude(&edges, k(side * (2.0 * reach))).map_err(|e| format!("{e:?}"))
    };
    let world = |s: f64, q: DVec2| seen(s).to_world(q);
    let beam = |s: f64, ridge: &Ridge| -> Result<Solid, String> {
        let origin = world(s, from);
        let g = world(s, to) - origin;
        let g = g.normalize();
        let f = Frame { origin, x: side, y: world(s, from + up) - origin };
        let edges = region_edges(&Region { outer: ridge.outline(deep), holes: vec![] }, &f, g * -big)?;
        Solid::extrude(&edges, k(g * (2.0 * big + from.distance(to)))).map_err(|e| format!("{e:?}"))
    };
    let count = how.count.round().max(1.0) as usize;
    let span = how.spacing * (count - 1) as f64;
    if count > 1 && how.spacing < 2.0 * ridge.wide(from.dot(up) + r + t) {
        return Err("The gussets run into each other. Set them further apart.".into());
    }
    // (Its width at the bend, where it is widest.)
    let near = from.dot(up) + r + t;
    let half = ridge.wide(near);
    let first = match how.at {
        GussetAt::Start => half,
        GussetAt::Middle => (c.width - span) / 2.0,
        GussetAt::End => c.width - span - half,
    } + how.offset;
    let within = |p: &Panel, q: DVec2| (0..p.outline.len()).filter(|i| {
        let (u, v) = (p.outline[*i], p.outline[(*i + 1) % p.outline.len()]);
        (u.y > q.y) != (v.y > q.y) && q.x < (v.x - u.x) * (q.y - u.y) / (v.y - u.y) + u.x
    }).count() % 2 == 1;
    let round = profile::loop_polygon(&ridge.outline(deep));
    let mut body = b(&state.body[at]);
    let mut tool = vec![];
    let mut spots = vec![];
    for i in 0..count {
        let s = first + how.spacing * i as f64;
        if s - half < -1e-6 || s + half > c.width + 1e-6 {
            return Err("The gusset does not fit on the bend there.".into());
        }
        // Its outline on each flange, and where it meets the bend.
        let mut ends = [(0.0, 0.0); 2];
        for (which, (l, out, panel)) in [(l1, -DVec2::X, c.parent), (l2, ahead, child)].into_iter().enumerate() {
            let slope = high / l;
            let floor = (l - tangent) * slope;
            let mut v: Vec<DVec2> = round.iter().copied().filter(|q| -q.y < floor - 1e-9).collect();
            // (Beginning after the gap that leaves below.)
            let gap = (0..v.len()).max_by(|a, b| v[*a].distance(v[(*a + 1) % v.len()]).total_cmp(&v[*b].distance(v[(*b + 1) % v.len()]))).map_or(0, |g| g + 1);
            let len = v.len().max(1);
            v.rotate_left(gap % len);
            let edge = ridge.wide(floor) * v.first().map_or(1.0, |q| q.x.signum());
            v.insert(0, DVec2::new(edge, -floor));
            v.push(DVec2::new(-edge, -floor));
            ends[which] = (s - edge.abs(), s + edge.abs());
            let p = &mut state.sheets[si].panels[panel];
            let mut foot: Vec<DVec2> = v.iter().map(|q| p.frame.to_local(world(s, sharp + out * (l + q.y / slope)) + side * q.x)).collect();
            let middle = foot.iter().copied().sum::<DVec2>() / foot.len() as f64;
            if !foot.iter().all(|q| within(p, q.lerp(middle, 1e-4))) {
                return Err("The gusset does not fit on the flanges there. Make it smaller, or move it.".into());
            }
            if profile::signed_area(&foot) < 0.0 {
                foot.reverse();
            }
            // On the outside of the sheet its hollow may reach further.
            let more = how.outer_fillet.unwrap_or(0.0) + (t * (1.0 - slope * slope).max(0.0).sqrt() / slope - th / slope).max(0.0) + 0.01;
            let away = p.frame.to_local(world(s, sharp + out * l)) - p.frame.to_local(world(s, sharp));
            let away = away.normalize();
            let bend_at = p.frame.to_local(world(s, sharp + out * tangent)).dot(away);
            let (lo, hi) = p.outline.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, c), q| (a.min(*q), c.max(*q)));
            let mut fill = vec![lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)];
            for i in 0..24 {
                let w = -DVec2::from_angle(std::f64::consts::TAU * i as f64 / 24.0).rotate(away);
                let reach = foot.iter().map(|q| w.dot(*q)).fold(f64::MAX, f64::min) - more;
                fill = clip(&fill, w, reach);
            }
            fill = clip(&fill, away, bend_at);
            p.forms.push(Pressed { line: foot, fill: Some(fill) });
        }
        let one = |v: Vec<Solid>| if v.len() == 1 { Ok(v.into_iter().next().unwrap()) } else { Err("The gusset does not fit there.".to_string()) };
        let add = one(bodies_of(b(&beam(s, &ridge)?) * b(&room(s, 1e-3)?))?)?;
        let cut = one(bodies_of(b(&beam(s, &inner)?) * b(&room(s, t * 1.2 + 0.01)?))?)?;
        body = body + b(&add) - b(&cut);
        tool.push(add);
        spots.push(s);
        if let Some(c) = &mut state.sheets[si].panels[child].from {
            let wide = half + how.outer_fillet.unwrap_or(0.0);
            c.over.push(Over { wide: (s - wide, s + wide), ends });
        }
    }
    let made = cleaned(bodies_of(body)?);
    let [one] = &made[..] else { return Err("The gusset does not fit there.".into()) };
    let mut made = one.clone();
    // Where they meet the sheet: inside the bend, and around the hollow.
    let from_inner = |q: DVec2| if q.x < 0.0 { r + q.y } else if cross(last, q) < 0.0 { r - q.length() } else { r - q.dot(last) };
    for (radius, ridge, off) in [(how.inner_fillet, &ridge, 0.0), (how.outer_fillet, &inner, -t)] {
        let Some(radius) = radius.filter(|r| *r > 1e-6) else { continue };
        let meets = |q: DVec3| spots.iter().any(|s| {
            let q = q - (axis + e * *s);
            let flat = DVec2::new(q.dot(w), q.dot(inward));
            (from_inner(flat) - off).abs() < 1e-4 && ridge.has(DVec2::new(q.dot(side), (flat - from).dot(up)))
        });
        let next = {
            // (Between their points too: a straight edge has only its ends.)
            let along = |e: &Edge| { let p = polyline(e); p.len() != 2 || meets((p[0] + p[1]) / 2.0) };
            let picked: Vec<&Edge> = made.iter_edge().filter(|e| polyline(e).into_iter().all(meets) && along(e)).collect();
            if picked.is_empty() {
                return Err("The fillet of the gusset found no edges.".into());
            }
            let long: f64 = picked.iter().map(|e| polyline(e).windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()).sum();
            // (A round fills a corner, or takes an edge off, by about a fifth
            // of its square. What is far from that is a broken body.)
            let more = |s: &Solid| (s.volume() - made.volume()) * if off < 0.0 { -1.0 } else { 1.0 };
            made.fillet_edges(radius, picked).ok().and_then(|s| sound(s, "fillet").ok()).filter(|s| (0.0..long * radius * radius).contains(&more(s))).ok_or("The gusset cannot be rounded by that radius where it meets the sheet. Try a smaller fillet.")?
        };
        made = next;
    }
    state.body[at] = made;
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Add }));
    Ok(())
}

/// A sheet between two closed outlines. Polygons with as many corners are
/// joined side by side; a circle is divided, and joined by triangles.
#[allow(clippy::too_many_arguments)]
fn lofted(doc: &Document, f: &Feature, state: &mut State, from: FeatureId, to: FeatureId, (t, r, kf): (f64, f64, f64), gap: f64, facets: f64, reverse: bool) -> Result<(), String> {
    if t <= 1e-6 || r < 1e-3 || gap < 0.0 || !(0.0..=1.0).contains(&kf) {
        return Err("The thickness and the bend radius must be greater than zero, and the K-factor from 0 to 1.".into());
    }
    let n = facets.round().clamp(1.0, 32.0) as usize;
    enum Outline {
        Corners(Vec<DVec3>),
        Round(DVec3, f64, DVec3),
    }
    let read = |id: FeatureId| -> Result<Outline, String> {
        let (s, fr) = get_sketch(doc, state, id)?;
        let g = profile::regions(s);
        let [g] = &g[..] else { return Err("Either sketch must have one closed contour.".into()) };
        match &g.outer[..] {
            [Seg::Circle { center, radius }] => Ok(Outline::Round(fr.to_world(*center), *radius, fr.normal())),
            l if l.iter().all(|x| matches!(x, Seg::Line(..))) => Ok(Outline::Corners(l.iter().map(|x| fr.to_world(x.start())).collect())),
            // Arcs and splines in pieces, as many as a quarter turn has.
            l => {
                let mut pts: Vec<DVec3> = vec![];
                for x in l {
                    let fine = match x {
                        Seg::Line(p, _) => vec![*p],
                        Seg::Circle { .. } => profile::loop_polygon(&vec![x.clone()]),
                        _ => {
                            let line = profile::loop_polygon(&vec![x.clone()]);
                            let mut all = line.clone();
                            all.push(profile::seg_end(x));
                            all.dedup_by(|a, c| a.distance(*c) < 1e-9);
                            // How much it turns.
                            let turn: f64 = all.windows(3).map(|w| cross((w[1] - w[0]).normalize_or_zero(), (w[2] - w[1]).normalize_or_zero()).abs().min(1.0).asin()).sum();
                            let many = ((turn / (std::f64::consts::PI / 2.0) * n as f64).round() as usize).max(1);
                            let len: f64 = all.windows(2).map(|w| w[0].distance(w[1])).sum();
                            let at = |want: f64| {
                                let mut left = want;
                                for w in all.windows(2) {
                                    let step = w[0].distance(w[1]);
                                    if left <= step {
                                        return w[0].lerp(w[1], left / step.max(1e-12));
                                    }
                                    left -= step;
                                }
                                all[all.len() - 1]
                            };
                            (0..many).map(|j| at(len * j as f64 / many as f64)).collect()
                        }
                    };
                    pts.extend(fine.into_iter().map(|q| fr.to_world(q)));
                }
                Ok(Outline::Corners(pts))
            }
        }
    };
    let (one, two) = (read(from)?, read(to)?);
    let normal = |p: &[DVec3]| (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()])).sum::<DVec3>().normalize_or_zero();
    // Counted the same way round, and from the corner that is nearest.
    let alike = |a: &[DVec3], b: &mut Vec<DVec3>| {
        if normal(a).dot(normal(b)) < 0.0 {
            b.reverse();
        }
        let m = b.len();
        let far = |s: usize| (0..m).map(|i| a[i].distance_squared(b[(i + s) % m])).sum::<f64>();
        let s = (0..m).min_by(|x, y| far(*x).total_cmp(&far(*y))).unwrap_or(0);
        b.rotate_left(s);
    };
    // Facets in order: each shares its last side with the next one's first.
    // A facet is [first low, first high, last high, last low] or a triangle.
    let mut faces: Vec<Vec<DVec3>> = vec![];
    let round = |corners: &[DVec3], c: DVec3, radius: f64, faces: &mut Vec<Vec<DVec3>>, low: bool| -> Result<(), String> {
        let m = corners.len();
        let nn = normal(corners);
        let on = |p: DVec3| {
            let v = p - c;
            (v - nn * v.dot(nn)).normalize_or_zero()
        };
        let mids: Vec<DVec3> = (0..m).map(|i| on((corners[i] + corners[(i + 1) % m]) * 0.5)).collect();
        for i in 0..m {
            let (p, q) = (corners[i], corners[(i + 1) % m]);
            let (u, v) = (mids[i], mids[(i + 1) % m]);
            let angle = u.cross(v).dot(nn).atan2(u.dot(v));
            if angle <= 1e-6 {
                return Err("The circle has to lie within the other outline.".into());
            }
            faces.push(if low { vec![p, c + u * radius, q] } else { vec![c + u * radius, p, q] });
            for j in 0..n {
                let at = |j: usize| c + (glam::DQuat::from_axis_angle(nn, angle * j as f64 / n as f64) * u) * radius;
                faces.push(if low { vec![q, at(j), at(j + 1)] } else { vec![at(j), q, at(j + 1)] });
            }
        }
        Ok(())
    };
    match (&one, &two) {
        (Outline::Corners(a), Outline::Corners(c)) => {
            let mut c = c.clone();
            if a.len() == c.len() {
                alike(a, &mut c);
            } else if normal(a).dot(normal(&c)) < 0.0 {
                c.reverse();
            }
            let m = a.len();
            if m != c.len() {
                // Round both, always the shorter way across.
                let h = c.len();
                let first = (0..h).min_by(|x, y| a[0].distance(c[*x]).total_cmp(&a[0].distance(c[*y]))).unwrap_or(0);
                c.rotate_left(first);
                let (mut i, mut j) = (0, 0);
                while i < m || j < h {
                    let (p, q) = (a[i % m], c[j % h]);
                    let (p2, q2) = (a[(i + 1) % m], c[(j + 1) % h]);
                    if j == h || (i < m && p2.distance(q) <= p.distance(q2)) {
                        faces.push(vec![p, q, p2]);
                        i += 1;
                    } else {
                        faces.push(vec![p, q, q2]);
                        j += 1;
                    }
                }
            }
            for i in 0..if m == c.len() { m } else { 0 } {
                let j = (i + 1) % m;
                let quad = vec![a[i], c[i], c[j], a[j]];
                let nn = normal(&quad.iter().map(|p| *p - a[i]).collect::<Vec<_>>());
                if (c[j] - a[i]).dot(nn).abs() > 1e-6 * a[i].distance(c[j]) || (a[j] - a[i]).dot(nn).abs() > 1e-6 * a[i].distance(c[j]) {
                    faces.push(vec![a[i], c[i], a[j]]);
                    faces.push(vec![a[j], c[i], c[j]]);
                } else {
                    faces.push(quad);
                }
            }
        }
        (Outline::Corners(a), Outline::Round(c, radius, _)) => round(a, *c, *radius, &mut faces, true)?,
        (Outline::Round(c, radius, _), Outline::Corners(a)) => round(a, *c, *radius, &mut faces, true)?,
        (Outline::Round(c1, r1, n1), Outline::Round(c2, r2, _)) => {
            let m = 4 * n;
            let x = n1.any_orthonormal_vector();
            let y = n1.cross(x);
            let at = |c: &DVec3, r: f64, i: usize| {
                let a = i as f64 / m as f64 * std::f64::consts::TAU;
                *c + (x * a.cos() + y * a.sin()) * r
            };
            for i in 0..m {
                faces.push(vec![at(c1, *r1, i), at(c2, *r2, i), at(c2, *r2, i + 1), at(c1, *r1, i + 1)]);
            }
        }
    }
    // Facets in one plane are one.
    let mut i = 0;
    while faces.len() > 3 && i + 1 < faces.len() {
        let (p, q) = (&faces[i], &faces[i + 1]);
        let nn = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if q.iter().all(|x| (*x - p[0]).dot(nn).abs() < 1e-7 * (1.0 + x.distance(p[0]))) {
            let mut all = p.clone();
            all.extend(q.iter().filter(|x| !p.iter().any(|y| y.distance(**x) < 1e-7)));
            // In order round the middle.
            let mid = all.iter().copied().sum::<DVec3>() / all.len() as f64;
            let x = (all[0] - mid).normalize_or_zero();
            let y = nn.cross(x);
            all.sort_by(|a, c| (*a - mid).dot(y).atan2((*a - mid).dot(x)).total_cmp(&(*c - mid).dot(y).atan2((*c - mid).dot(x))));
            faces[i] = all;
            faces.remove(i + 1);
        } else {
            i += 1;
        }
    }
    // Which way is out, as seen from the middle.
    let all: Vec<DVec3> = faces.iter().flatten().copied().collect();
    let middle = all.iter().copied().sum::<DVec3>() / all.len() as f64;
    let m = faces.len();
    // The line between a facet and the next one: the two points they share.
    let shared = |i: usize| -> Option<(DVec3, DVec3)> {
        let (p, q) = (&faces[i], &faces[(i + 1) % m]);
        let both: Vec<DVec3> = p.iter().copied().filter(|x| q.iter().any(|y| x.distance(*y) < 1e-7)).collect();
        (both.len() == 2).then(|| (both[0], both[1]))
    };
    let plane = |p: &[DVec3]| {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if (n.dot(p[0] - middle) > 0.0) != reverse { n } else { -n }
    };
    let mut panels: Vec<Panel> = vec![];
    let mut solids = vec![];
    for i in 0..m {
        let n = plane(&faces[i]);
        let side = |line: (DVec3, DVec3)| {
            // Into the facet, square to a line of it.
            let e = (line.1 - line.0).normalize();
            let c = faces[i].iter().copied().sum::<DVec3>() / faces[i].len() as f64;
            let v = c - line.0;
            (e, (v - e * v.dot(e)).normalize_or_zero())
        };
        let before = if i == 0 { None } else { Some(shared(i - 1).ok_or("These outlines cannot be joined by flat facets.")?) };
        let after = if i + 1 == m { None } else { Some(shared(i).ok_or("These outlines cannot be joined by flat facets.")?) };
        let seam = shared(m - 1);
        let fold = |other: DVec3, e: DVec3| n.cross(other).dot(e).abs().atan2(n.dot(other));
        // How far a fold takes from the facet.
        let take = |j: usize, e: DVec3| -> (f64, bool) {
            let o = plane(&faces[j]);
            let a = fold(o, e);
            // Towards the outside or the inside?
            let c = faces[j].iter().copied().sum::<DVec3>() / faces[j].len() as f64;
            let c0 = faces[i].iter().copied().sum::<DVec3>() / faces[i].len() as f64;
            let up = (c - c0).dot(n) > 0.0;
            ((if up { r + t } else { r }) * (a / 2.0).tan(), up)
        };
        // The facet's own frame: along the line it comes from, away from it.
        let base_line = before.or(seam).unwrap_or((faces[i][0], faces[i][1]));
        let (_, w0) = side(base_line);
        let e0 = w0.cross(n);
        let frame0 = Frame { origin: base_line.0, x: e0, y: w0 };
        let mut poly: Vec<DVec2> = faces[i].iter().map(|p| frame0.to_local(*p)).collect();
        if profile::signed_area(&poly) < 0.0 {
            poly.reverse();
        }
        let trim = |line: (DVec3, DVec3), by: f64, poly: &mut Vec<DVec2>| {
            let (_, w) = side(line);
            let w2 = DVec2::new(w.dot(e0), w.dot(w0));
            *poly = clip(poly, w2, w2.dot(frame0.to_local(line.0)) + by);
        };
        match before {
            Some(l) => trim(l, take(i - 1, side(l).0).0, &mut poly),
            None => if let Some(l) = seam { trim(l, gap / 2.0, &mut poly) },
        }
        match after {
            Some(l) => trim(l, take(i + 1, side(l).0).0, &mut poly),
            None => if let Some(l) = seam { trim(l, gap / 2.0, &mut poly) },
        }
        if poly.len() < 3 {
            return Err("A facet is too small for its bends. Use fewer facets or a smaller radius.".into());
        }
        match before {
            None => {
                solids.push(slab(&poly, &frame0, 0.0, t)?);
                panels.push(Panel { frame: frame0, outline: poly, bent: vec![], from: None, forms: vec![] });
            }
            Some(line) => {
                let (e, _) = side(line);
                let angle = fold(plane(&faces[i - 1]), e);
                let (by, up) = take(i - 1, e);
                let last: &Panel = &panels[i - 1];
                if angle < 1e-4 {
                    return Err("Two facets run straight on. Use fewer of them.".into());
                }
                // On the one before: away from it, across the line.
                let lf = last.frame;
                let into = {
                    let c = last.outline.iter().copied().sum::<DVec2>() / last.outline.len() as f64;
                    let (p, q) = (lf.to_local(line.0), lf.to_local(line.1));
                    let d2 = (q - p).normalize();
                    let w = DVec2::new(d2.y, -d2.x);
                    if w.dot(c - p) < 0.0 { w } else { -w }
                };
                let ed = DVec2::new(-into.y, into.x);
                let ed = if cross(ed, into) > 0.0 { ed } else { -ed };
                let start = lf.to_local(line.0);
                // Where both facets have it, along the line.
                let span = |poly: &[DVec2], w: DVec2, at: f64, f: &Frame| {
                    let on: Vec<f64> = poly.iter().filter(|q| (w.dot(**q) - at).abs() < 1e-6 * (1.0 + at.abs()) + 1e-7).map(|q| lf.to_local(f.to_world(*q)).dot(ed)).collect();
                    (on.iter().copied().fold(f64::INFINITY, f64::min), on.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                };
                let edge = into.dot(start) - by;
                let s1 = span(&last.outline, into, edge, &lf);
                let s2 = span(&poly, DVec2::Y, by, &frame0);
                let (lo, hi) = (s1.0.max(s2.0), s1.1.min(s2.1));
                if hi - lo < 1e-6 {
                    return Err("Two facets do not meet along their bend. Use a smaller radius or fewer facets.".into());
                }
                let a = ed * lo + into * edge;
                let c = Bend { parent: i - 1, a, e: ed, w: into, width: hi - lo, up, angle, radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
                let next = c.next(&lf, t);
                // The facet as seen from where the bend leaves off.
                let outline: Vec<DVec2> = poly.iter().map(|q| next.to_local(frame0.to_world(*q))).collect();
                let off = poly.iter().map(|q| (frame0.to_world(*q) - next.origin).dot(next.normal()).abs()).fold(0.0, f64::max);
                if off > 1e-4 {
                    return Err(format!("The facets could not be joined ({off:.4})."));
                }
                solids.push(c.solid(&lf, t)?);
                let mut outline = outline;
                if profile::signed_area(&outline) < 0.0 {
                    outline.reverse();
                }
                solids.push(slab(&outline, &next, 0.0, t)?);
                panels[i - 1].bent.push((a, a + ed * (hi - lo)));
                panels.push(Panel { frame: next, outline, bent: vec![(DVec2::ZERO, DVec2::new(hi - lo, 0.0))], from: Some(c), forms: vec![] });
            }
        }
    }
    let body = cleaned(union_all(solids)?);
    let [one] = &body[..] else { return Err("The facets do not hang together.".into()) };
    state.tools.insert(f.id, Rc::new(Tool { solids: vec![one.clone()], op: Op::Add }));
    state.body.push(one.clone());
    state.sheets.push(Sheet { t, r, calc: Calc { k: kf, how: BendAllow::KFactor }, panels });
    Ok(())
}

fn flatten(f: &Feature, state: &mut State) -> Result<(), String> {
    latest(state)?;
    let mut all_lines = vec![];
    for s in std::mem::take(&mut state.sheets) {
        let Some(at) = s.body(state) else { continue };
        let (flat, lines, _) = unrolled(state, &s, at)?;
        state.body[at] = flat;
        all_lines.extend(lines);
    }
    let edges: Vec<Edge> = all_lines.iter().map(|(a, c)| Edge::line(k(*a), k(*c)).map_err(|e| format!("{e:?}"))).collect::<Result<_, _>>()?;
    if !edges.is_empty() {
        state.paths.insert(f.id, edges);
    }
    Ok(())
}

impl Kernel {
    /// Is there sheet metal in the part as it is now?
    pub fn has_sheet(&self) -> bool {
        !self.last.sheets.is_empty()
    }

    /// The flat patterns of the sheets, side by side, as lines from above.
    pub fn flat_pattern(&self) -> Result<Flat, String> {
        guarded(|| {
            if self.last.sheets.is_empty() {
                return Err("There is no sheet metal in this part, or it is flat already. Fold it with Flatten first.".into());
            }
            let mut out = Flat::default();
            let mut end = None;
            for s in &self.last.sheets {
                let Some(at) = s.body(&self.last) else { continue };
                let (flat, lines, notes) = unrolled(&self.last, s, at)?;
                let f = s.panels[0].frame;
                let n = f.normal();
                let mut one = Flat { outlines: vec![], bends: lines.iter().map(|(a, c)| (f.to_local(*a), f.to_local(*c))).collect(), table: notes };
                for (i, note) in one.table.iter_mut().enumerate() {
                    note.line = one.bends[i];
                }
                for e in flat.iter_edge() {
                    let pts = polyline(e);
                    if pts.iter().all(|p| ((*p - f.origin).dot(n) - s.t).abs() < 1e-5) {
                        one.outlines.push(pts.into_iter().map(|p| f.to_local(p)).collect());
                    }
                }
                let xs = || one.outlines.iter().flatten().map(|p| p.x);
                let (lo, hi) = (xs().fold(f64::INFINITY, f64::min), xs().fold(f64::NEG_INFINITY, f64::max));
                let by = DVec2::new(end.map_or(0.0, |e| e + 10.0 - lo), 0.0);
                end = Some(hi + by.x);
                out.outlines.extend(one.outlines.into_iter().map(|l| l.into_iter().map(|p| p + by).collect()));
                out.bends.extend(one.bends.into_iter().map(|(a, c)| (a + by, c + by)));
                out.table.extend(one.table.into_iter().map(|mut b| {
                    b.line = (b.line.0 + by, b.line.1 + by);
                    b
                }));
            }
            if out.outlines.is_empty() { Err("The sheet no longer exists.".into()) } else { Ok(out) }
        })
    }
}

/// Swept Flange: the lines of an open profile become flanges one after the
/// other along each edge, with a bend at every corner of the profile.
#[allow(clippy::too_many_arguments)]
fn swept(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, edges: &[EdgeRef], radius: Option<f64>, place: FlangePlace, reverse: bool) -> Result<(), String> {
    latest(state)?;
    let first = edges.first().ok_or("Select edges of the sheet to carry the profile along.")?;
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let chains = profile::open_chains(s)?;
    let [chain] = &chains[..] else { return Err("The profile must be one open chain of lines.".into()) };
    let mut pts = vec![];
    for seg in chain {
        let Seg::Line(a, c) = seg else { return Err("Draw the profile with lines: the bends are made at its corners.".into()) };
        if pts.is_empty() {
            pts.push(frame.to_world(*a));
        }
        pts.push(frame.to_world(*c));
    }
    let ed = (first.b - first.a).normalize_or_zero();
    if frame.normal().dot(ed).abs() < 0.99 {
        return Err("Draw the profile on a plane square to the first edge, starting at it.".into());
    }
    // It begins at the end nearer to the edge.
    let off = |p: DVec3| (p - first.a - ed * (p - first.a).dot(ed)).length();
    if off(pts[pts.len() - 1]) < off(pts[0]) {
        pts.reverse();
    }
    let dirs: Vec<DVec3> = pts.windows(2).map(|w| w[1] - w[0]).collect();
    if dirs.iter().any(|v| v.length() < 1e-6) {
        return Err("A line of the profile has no length.".into());
    }
    let lens: Vec<f64> = dirs.iter().map(|v| v.length()).collect();
    let dirs: Vec<DVec3> = dirs.iter().map(|v| v.normalize()).collect();
    // The first turn, from the sheet out over the edge.
    let (si, (pi, p, q, _, _)) = find_side(state, first).ok_or("Select a straight edge of a flat side of the sheet that has no bend yet.")?;
    let pf = state.sheets[si].panels[pi].frame;
    let dir = (q - p).normalize();
    let w2 = DVec2::new(dir.y, -dir.x);
    let out = pf.x * w2.x + pf.y * w2.y;
    let n = pf.normal();
    let a0 = dirs[0].dot(n).atan2(dirs[0].dot(out));
    if a0.abs().to_degrees() < 1.0 {
        return Err("The first line of the profile must turn away from the sheet.".into());
    }
    let sense = |u: DVec3, v: DVec3| u.cross(v).dot(ed) > 0.0;
    let mut turns = vec![(a0.abs().to_degrees(), (a0 > 0.0) != reverse)];
    let mut was = sense(out, dirs[0]);
    for i in 1..dirs.len() {
        let angle = dirs[i - 1].dot(dirs[i]).clamp(-1.0, 1.0).acos().to_degrees();
        if angle < 1e-3 {
            return Err("Two lines of the profile run straight on. Draw them as one.".into());
        }
        let now = sense(dirs[i - 1], dirs[i]);
        let up = if now == was { turns[i - 1].1 } else { !turns[i - 1].1 };
        turns.push((angle, up));
        was = now;
    }
    for r in edges {
        let mut cur = *r;
        for (i, (angle, up)) in turns.iter().enumerate() {
            let (si, (_, _, _, far, _)) = find_side(state, &cur).ok_or("Select straight edges of flat sides of the sheet that have no bend yet.")?;
            let o = FlangeOptions { length: lens[i], angle_deg: *angle, radius, place: if i == 0 { place } else { FlangePlace::MaterialInside }, ends: (0.0, 0.0), reverse: far != *up, relief: true, how: Default::default(), chain: vec![] };
            flange(f, state, &cur, &o, [None, None], 0.0, &mut vec![])?;
            let p = state.sheets[si].panels.last().unwrap();
            let (a, b) = (p.frame.to_world(p.outline[3]), p.frame.to_world(p.outline[2]));
            cur = EdgeRef { a, b, mid: (a + b) / 2.0 };
        }
    }
    Ok(())
}

/// Miter Flange: a profile of lines and arcs along edges that meet, mitered
/// at their corners. The profile is where the face of the sheet it begins on
/// goes; corners of it get a bend, arcs are bends.
#[allow(clippy::too_many_arguments)]
fn mitered(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, edges: &[EdgeRef], radius: Option<f64>, place: FlangePlace, gap: f64, (start, end): (f64, f64), relief: bool, how: FlangeHow) -> Result<(), String> {
    latest(state)?;
    let first = edges.first().ok_or("Select edges of the sheet to carry the profile along.")?;
    if gap < 0.0 || start < 0.0 || end < 0.0 {
        return Err("The gap and the offsets cannot be less than zero.".into());
    }
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let chains = profile::open_chains(s)?;
    let [chain] = &chains[..] else { return Err("The profile must be one open chain of lines and arcs.".into()) };
    let ed = (first.b - first.a).normalize_or_zero();
    if frame.normal().dot(ed).abs() < 1.0 - 1e-6 {
        return Err("Draw the profile on a plane square to the first edge, starting at it.".into());
    }
    // Its pieces in space, from the end nearer to the edge: from, to, and the
    // center of an arc.
    let mut parts: Vec<(DVec3, DVec3, Option<(DVec3, DVec3)>)> = vec![];
    for seg in chain {
        let w = |p: &DVec2| frame.to_world(*p);
        parts.push(match seg {
            Seg::Line(a, c) => (w(a), w(c), None),
            Seg::Arc { start, mid, end, center } => (w(start), w(end), Some((w(center), w(mid)))),
            _ => return Err("Draw the profile with lines and arcs.".into()),
        });
    }
    let off = |p: DVec3| (p - first.a - ed * (p - first.a).dot(ed)).length();
    if off(parts[parts.len() - 1].1) < off(parts[0].0) {
        parts.reverse();
        parts.iter_mut().for_each(|p| (p.0, p.1) = (p.1, p.0));
    }
    let begin = parts[0].0;
    let (si, (pi, p, q, far0, _)) = find_side(state, first).ok_or("Select a straight edge of a flat side of the sheet that has no bend yet.")?;
    let (t, own) = (state.sheets[si].t, radius.unwrap_or(state.sheets[si].r));
    if own < 1e-3 {
        return Err("The radius must be greater than zero.".into());
    }
    if off(begin) > t * 1.5 + 1e-6 {
        return Err("The profile must start at the first edge.".into());
    }
    let pf = state.sheets[si].panels[pi].frame;
    let d0 = (q - p).normalize();
    let w0 = DVec2::new(d0.y, -d0.x);
    let out = pf.x * w0.x + pf.y * w0.y;
    let n = pf.normal();
    // The face of the sheet it begins on is the one it goes on along.
    let on_far = (begin - pf.origin).dot(n) > t / 2.0;
    // Every turn: how far, its radius on the face of the profile if it is an
    // arc, and to which side; with how long the line after it is.
    let turn = |u: DVec3, v: DVec3| u.cross(v).dot(out.cross(n)).atan2(u.dot(v));
    let mut heading = out;
    let mut turns: Vec<(f64, Option<f64>, f64)> = vec![];
    for (a, c, arc) in &parts {
        match arc {
            None => {
                if a.distance(*c) < 1e-6 {
                    return Err("A line of the profile has no length.".into());
                }
                let v = (*c - *a).normalize();
                let by = turn(heading, v);
                if by.abs() > 1e-4 {
                    if by.abs().to_degrees() > 179.0 {
                        return Err("The profile turns back on itself. Draw an arc there.".into());
                    }
                    turns.push((by, None, 0.0));
                }
                let Some(last) = turns.last_mut() else { return Err("The first line of the profile must turn away from the sheet.".into()) };
                last.2 += a.distance(*c);
                heading = v;
            }
            Some((center, mid)) => {
                // Along it at its ends, the way it goes.
                let (u, m) = ((*a - *center).normalize(), (*mid - *center).normalize());
                let sense = turn(u, m).signum();
                let side = out.cross(n) * sense;
                let (t0, t1) = (side.cross(u), side.cross((*c - *center).normalize()));
                if turn(heading, t0).abs() > 1e-3 {
                    return Err("An arc of the profile must be tangent to the line before it; the first one, to the sheet.".into());
                }
                let mut by = turn(u, (*c - *center).normalize());
                if by * sense < 0.0 {
                    by += sense * std::f64::consts::TAU;
                }
                if by.abs().to_degrees() > 350.0 {
                    return Err("An arc of the profile turns too far.".into());
                }
                turns.push((by, Some(a.distance(*center)), 0.0));
                heading = t1;
            }
        }
    }
    // Arcs take no length of the lines, corners do.
    let mut chain: Vec<Turn> = vec![];
    for (by, arc, len) in &turns {
        let up = *by > 0.0;
        // Inside of the bend, on the face of the profile?
        let inside = up == on_far;
        let radius = match arc {
            Some(r) => if inside { *r } else { r - t },
            None => own,
        };
        if radius < 1e-3 {
            return Err("An arc of the profile is too small for the thickness of the sheet.".into());
        }
        let back = if arc.is_some() { 0.0 } else { (if inside { radius } else { radius + t }) * (by.abs() / 2.0).tan() };
        if let Some(last) = chain.last_mut() {
            last.len -= back;
        }
        chain.push(Turn { angle: by.abs(), radius, up, len: len - back });
    }
    if chain.iter().any(|c| c.len < 1e-3) {
        return Err("A line of the profile is too short for its bends, or there is none after an arc.".into());
    }
    // Which edges meet, before anything is cut.
    let mut sides = vec![];
    for r in edges {
        let (si, (pi, p, q, far, _)) = find_side(state, r).ok_or("Select straight edges of flat sides of the sheet that have no bend yet.")?;
        sides.push((si, pi, p, q, far));
    }
    // The offset at the start is where the profile is.
    let from_q = { let at = pf.to_local(begin); at.distance(q) < at.distance(p) };
    let mut later = vec![];
    for (i, r) in edges.iter().enumerate() {
        let (si, pi, p, q, far) = sides[i];
        let meets = |c: DVec2| {
            sides.iter().enumerate().find_map(|(m, (sj, pj, u, v, _))| {
                let hit = u.distance(c) < 1e-5 || v.distance(c) < 1e-5;
                (m != i && *sj == si && *pj == pi && hit).then(|| {
                    let d = (*v - *u).normalize();
                    (c, DVec2::new(d.y, -d.x))
                })
            })
        };
        let joined = [meets(p), meets(q)];
        let (a, b) = if from_q { (end, start) } else { (start, end) };
        let ends = (if joined[0].is_none() { a } else { 0.0 }, if joined[1].is_none() { b } else { 0.0 });
        // On another panel the edge says which face is that of the profile.
        let other = (si, pi) != (sides[0].0, sides[0].1) && far != far0;
        let chain: Vec<Turn> = chain.iter().map(|c| Turn { up: c.up != other, ..*c }).collect();
        let o = FlangeOptions { length: chain[0].len, angle_deg: chain[0].angle.to_degrees(), radius: Some(chain[0].radius), place, ends, reverse: far != chain[0].up, relief, how: FlangeHow { measure: FlangeMeasure::TangentBend, ..how }, chain };
        flange(f, state, r, &o, joined, gap, &mut later)?;
    }
    while let Some(at) = later.iter().map(|x| x.0).max() {
        let (now, rest): (Vec<_>, Vec<_>) = later.into_iter().partition(|x| x.0 == at);
        later = rest;
        join(state, Some(at), now.into_iter().map(|x| x.1).collect())?;
    }
    Ok(())
}

/// Closed Corner: each flange of a picked face, and every flange it meets
/// at a corner, run on to the plane halfway between them.
fn closed_corner(state: &mut State, faces: &[FaceRef], gap: f64) -> Result<(), String> {
    latest(state)?;
    if faces.is_empty() {
        return Err("Select faces of flanges whose corners are to be closed.".into());
    }
    if gap < 0.0 {
        return Err("The gap cannot be less than zero.".into());
    }
    let mut done: Vec<(usize, usize, usize)> = vec![];
    for r in faces {
        let along = r.normal.any_orthonormal_vector();
        let (si, pi) = on_panel(state, r.point, along).ok_or("Select a flat face of a flange.")?;
        let sheet = state.sheets[si].clone();
        let Some(ca) = sheet.panels[pi].from.clone() else { return Err("Select a face of a flange, not of the base.".into()) };
        let reach = 3.0 * (ca.radius + sheet.t) + 1.0;
        let mut found = false;
        for (pj, other) in sheet.panels.iter().enumerate() {
            let Some(cb) = &other.from else { continue };
            if pj == pi || cb.parent != ca.parent {
                continue;
            }
            let det = cross(ca.e, cb.e);
            if det.abs() < 1e-6 {
                continue;
            }
            let s = cross(cb.a - ca.a, cb.e) / det;
            let corner = ca.a + ca.e * s;
            let near = |c: &Bend| corner.distance(c.a).min(corner.distance(c.a + c.e * c.width)) < reach;
            if !near(&ca) || !near(cb) {
                continue;
            }
            found = true;
            let key = (si, pi.min(pj), pi.max(pj));
            if done.contains(&key) {
                continue;
            }
            done.push(key);
            for (x, y) in [(pi, pj), (pj, pi)] {
                close_one(state, si, x, y, corner, gap)?;
            }
        }
        if !found {
            return Err("The flange of a selected face meets no other flange at a corner.".into());
        }
    }
    Ok(())
}

/// Grow one flange to the plane halfway to the other.
fn close_one(state: &mut State, si: usize, x: usize, y: usize, corner: DVec2, gap: f64) -> Result<(), String> {
    let sheet = &state.sheets[si];
    let (t, calc) = (sheet.t, sheet.calc);
    let p = sheet.panels[x].clone();
    let c = p.from.clone().unwrap();
    let w2 = sheet.panels[y].from.as_ref().unwrap().w;
    let parent = sheet.panels[c.parent].frame;
    if p.outline.len() != 4 {
        return Err("A flange at this corner has been shaped already: its corner cannot be closed.".into());
    }
    // Which end is at the corner: x = 0 is at `a`.
    let side0 = corner.distance(c.a) < corner.distance(c.a + c.e * c.width);
    let toward = if side0 { -c.e } else { c.e };
    let half = (c.w + w2).normalize_or_zero();
    let m2 = -toward;
    let m2 = (m2 - half * m2.dot(half)).normalize_or_zero();
    let m = parent.x * m2.x + parent.y * m2.y;
    let at3 = parent.to_world(corner);
    let f = p.frame;
    let n = f.normal();
    let l = p.outline[2].y;
    let along = m.dot(f.x);
    if along.abs() < 1e-9 {
        return Err("The flanges at this corner do not meet.".into());
    }
    let x_at = |yy: f64| {
        let xs = [0.0, t].map(|z| (gap / 2.0 - m.dot(f.origin + f.y * yy + n * z - at3)) / along);
        if side0 { xs[0].max(xs[1]) } else { xs[0].min(xs[1]) }
    };
    let free = |yy: f64| c.flat.unwrap_or_else(|| calc.len(c.angle, c.radius, t)) + yy - gap / 2.0;
    let mut o = p.outline.clone();
    let grown = if side0 {
        let (n0, n3) = (x_at(0.0).max(-free(0.0)), x_at(l).max(-free(l)));
        if n0 >= o[0].x - 1e-9 && n3 >= o[3].x - 1e-9 {
            return Ok(());
        }
        let g = vec![DVec2::new(n0.min(o[0].x), 0.0), o[0], o[3], DVec2::new(n3.min(o[3].x), l)];
        o[0].x = o[0].x.min(n0);
        o[3].x = o[3].x.min(n3);
        g
    } else {
        let (n1, n2) = (x_at(0.0).min(c.width + free(0.0)), x_at(l).min(c.width + free(l)));
        if n1 <= o[1].x + 1e-9 && n2 <= o[2].x + 1e-9 {
            return Ok(());
        }
        let g = vec![o[1], DVec2::new(n1.max(o[1].x), 0.0), DVec2::new(n2.max(o[2].x), l), o[2]];
        o[1].x = o[1].x.max(n1);
        o[2].x = o[2].x.max(n2);
        g
    };
    let slab = slab(&grown, &f, 0.0, t)?;
    let at = state.sheets[si].body(state).ok_or("The sheet no longer exists.")?;
    join(state, Some(at), vec![slab])?;
    state.sheets[si].panels[x].outline = o;
    Ok(())
}

/// The outer loop of a flat face, as points.
fn outer_loop(body: &Solid, id: u64, n: DVec3) -> Option<Vec<DVec3>> {
    let face = body.iter_face().find(|x| x.id() == id)?;
    let mut segs: Vec<Vec<DVec3>> = face.iter_edge().map(polyline).filter(|v| v.len() >= 2).collect();
    let tol = 1e-5;
    let mut loops = vec![];
    while let Some(mut cur) = segs.pop() {
        loop {
            let end = *cur.last().unwrap();
            if cur.len() > 2 && end.distance(cur[0]) < tol {
                break;
            }
            let Some(i) = segs.iter().position(|s| s[0].distance(end) < tol || s[s.len() - 1].distance(end) < tol) else { break };
            let mut s = segs.swap_remove(i);
            if s[0].distance(end) >= tol {
                s.reverse();
            }
            cur.extend(s.into_iter().skip(1));
        }
        if cur[0].distance(cur[cur.len() - 1]) < tol {
            cur.pop();
        }
        if cur.len() >= 3 {
            loops.push(cur);
        }
    }
    loops.into_iter().max_by(|a, b| area3(a, n).total_cmp(&area3(b, n)))
}

fn area3(p: &[DVec3], n: DVec3) -> f64 {
    (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()]).dot(n)).sum::<f64>().abs() / 2.0
}

/// What of a polygon in space lies on the side of a plane its normal points to.
fn clip3(poly: &[DVec3], at: DVec3, nrm: DVec3) -> Vec<DVec3> {
    let f = |p: DVec3| (p - at).dot(nrm);
    let mut out = vec![];
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let (fp, fq) = (f(p), f(q));
        if fp >= 0.0 {
            out.push(p);
        }
        if (fp >= 0.0) != (fq >= 0.0) {
            out.push(p + (q - p) * (fp / (fp - fq)));
        }
    }
    out
}

fn inside3(poly: &[DVec3], n: DVec3, p: DVec3) -> bool {
    let f = Frame::from_normal(poly[0], n);
    let q = f.to_local(p);
    let pts: Vec<DVec2> = poly.iter().map(|x| f.to_local(*x)).collect();
    (0..pts.len()).filter(|i| {
        let (u, v) = (pts[*i], pts[(*i + 1) % pts.len()]);
        (u.y > q.y) != (v.y > q.y) && q.x < (v.x - u.x) * (q.y - u.y) / (v.y - u.y) + u.x
    }).count() % 2 == 1
}

fn gap3(poly: &[DVec3], p: DVec3) -> f64 {
    (0..poly.len()).map(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let v = b - a;
        let s = ((p - a).dot(v) / v.length_squared().max(1e-18)).clamp(0.0, 1.0);
        p.distance(a + v * s)
    }).fold(f64::MAX, f64::min)
}

/// Convert to Sheet Metal: thin flat walls of one thickness become panels;
/// where the fixed wall, and walls reached from it, meet another at a sharp
/// corner, the corner becomes a bend; other corners are ripped.
fn convert(f: &Feature, state: &mut State, face: &Option<FaceRef>, r: f64, kf: f64, gap: f64) -> Result<(), String> {
    let rf = face.as_ref().ok_or("Select a flat face of the wall that stays put.")?;
    if r < 1e-3 || !(0.0..=1.0).contains(&kf) || gap < 0.0 {
        return Err("The bend radius must be greater than zero, the K-factor from 0 to 1, and the gap not less than zero.".into());
    }
    let info = faces_of(state.all());
    let fixed = resolve_face(&info, rf).ok_or("The fixed face no longer exists. Edit the feature and select it again.")?.clone();
    if !fixed.planar || fixed.solid >= state.body.len() {
        return Err("The fixed face must be a flat face of a solid body.".into());
    }
    let bi = fixed.solid;
    // Face ids belong to the body itself: a copy has others.
    let faces: Vec<(FaceInfo, Vec<DVec3>)> = info.iter().filter(|g| g.solid == bi && g.planar).filter_map(|g| Some((g.clone(), outer_loop(&state.body[bi], g.id, g.normal)?))).collect();
    let body = state.body[bi].clone();
    let me = faces.iter().position(|(g, _)| g.id == fixed.id).ok_or("The fixed face has no outline.")?;
    // The thickness: to the face opposite the fixed one.
    let overlap = |i: usize, j: usize| {
        let (gi, li) = &faces[i];
        let (gj, lj) = &faces[j];
        let c = |l: &[DVec3]| l.iter().copied().sum::<DVec3>() / l.len() as f64;
        let tries = |g: &FaceInfo, l: &[DVec3]| {
            let m = c(l);
            std::iter::once(g.center).chain(std::iter::once(m)).chain(l.iter().map(move |p| p.lerp(m, 0.02))).collect::<Vec<_>>()
        };
        tries(gi, li).into_iter().any(|p| inside3(lj, gj.normal, p)) || tries(gj, lj).into_iter().any(|p| inside3(li, gi.normal, p))
    };
    let t = (0..faces.len())
        .filter(|&j| faces[j].0.normal.dot(fixed.normal) < -0.999)
        .map(|j| (j, (fixed.center - faces[j].0.center).dot(fixed.normal)))
        .filter(|(j, d)| *d > 1e-6 && overlap(me, *j))
        .map(|x| x.1)
        .min_by(f64::total_cmp)
        .ok_or("The fixed face has no face opposite it: the body must have thin walls.")?;
    // Walls: faces t apart that look at each other.
    let mut partner: Vec<Option<usize>> = vec![None; faces.len()];
    for i in 0..faces.len() {
        for j in i + 1..faces.len() {
            let (gi, gj) = (&faces[i].0, &faces[j].0);
            if partner[i].is_some() || partner[j].is_some() || gi.normal.dot(gj.normal) > -0.999 {
                continue;
            }
            if ((gi.center - gj.center).dot(gi.normal) - t).abs() < 1e-4 && overlap(i, j) {
                partner[i] = Some(j);
                partner[j] = Some(i);
            }
        }
    }
    let walls: Vec<[usize; 2]> = (0..faces.len()).filter_map(|i| partner[i].filter(|j| *j > i).map(|j| [i, j])).collect();
    let wall_of = |i: usize| walls.iter().position(|w| w.contains(&i));
    let root = wall_of(me).ok_or("The fixed face is not on a thin wall.")?;
    let on_plane = |p: DVec3, g: &FaceInfo| (p - g.center).dot(g.normal).abs() < 1e-4;
    // A side of one loop that lies on a face of the other wall, near it.
    let shared = |lp: &[DVec3], g: usize| -> Option<(DVec3, DVec3)> {
        let (gi, li) = &faces[g];
        (0..lp.len()).map(|k| (lp[k], lp[(k + 1) % lp.len()])).find(|(a, b)| {
            let mid = (*a + *b) / 2.0;
            a.distance(*b) > 1e-6 && on_plane(*a, gi) && on_plane(*b, gi) && (inside3(li, gi.normal, mid) || gap3(li, mid) < 2.0 * t)
        })
    };
    // Which face of each wall is its side 0, how it was reached, and in what order.
    let mut z0: Vec<Option<usize>> = vec![None; walls.len()];
    z0[root] = Some(me);
    let mut order = vec![root];
    let mut from: Vec<Option<(usize, DVec3, DVec3)>> = vec![None; walls.len()];
    let mut k = 0;
    while k < order.len() {
        let pw = order[k];
        k += 1;
        let fp = z0[pw].unwrap();
        for cw in 0..walls.len() {
            if z0[cw].is_some() || faces[walls[cw][0]].0.normal.dot(faces[fp].0.normal).abs() > 0.999 {
                continue;
            }
            for g in walls[cw] {
                if let Some((a, b)) = shared(&faces[fp].1, g) {
                    z0[cw] = Some(g);
                    from[cw] = Some((pw, a, (b - a).normalize()));
                    order.push(cw);
                    break;
                }
            }
        }
    }
    if order.len() < walls.len() {
        return Err(format!("{} wall(s) do not meet the others at a sharp corner. Convert to Sheet Metal needs flat walls of one thickness, {t:.3} mm, that meet at sharp corners.", walls.len() - order.len()));
    }
    let side0 = |w: usize| z0[w].unwrap();
    let inward = |w: usize| -faces[side0(w)].0.normal;
    let centroid = |l: &[DVec3]| l.iter().copied().sum::<DVec3>() / l.len() as f64;
    let mut polys: Vec<Vec<DVec3>> = (0..walls.len()).map(|w| faces[side0(w)].1.clone()).collect();
    let mut clips: Vec<Vec<(DVec3, DVec3)>> = vec![vec![]; walls.len()];
    struct Joint {
        e0: DVec3,
        ed: DVec3,
        out: DVec3,
        dc: DVec3,
        angle: f64,
        up: bool,
        back: f64,
    }
    let mut joints: Vec<Option<Joint>> = (0..walls.len()).map(|_| None).collect();
    for &cw in &order[1..] {
        let (pw, e0, ed) = from[cw].unwrap();
        let (lp, lc) = (&polys[pw], &polys[cw]);
        let np = inward(pw);
        let mut out = ed.cross(np);
        if (centroid(lp) - e0).dot(out) > 0.0 {
            out = -out;
        }
        let mut dc = ed.cross(faces[side0(cw)].0.normal);
        if (centroid(lc) - e0).dot(dc) < 0.0 {
            dc = -dc;
        }
        let angle = out.dot(dc).clamp(-1.0, 1.0).acos();
        if angle.to_degrees() > 179.0 {
            return Err("Two walls fold back onto each other: they cannot be bent.".into());
        }
        let up = dc.dot(np) > 0.0;
        let back = (r + if up { t } else { 0.0 }) * (angle / 2.0).tan();
        clips[pw].push((e0 - out * back, -out));
        clips[cw].push((e0 + dc * back, dc));
        joints[cw] = Some(Joint { e0, ed, out, dc, angle, up, back });
    }
    // Rips: walls that meet but are not bent to each other.
    for (i, &aw) in order.iter().enumerate() {
        for &bw in &order[i + 1..] {
            let tree = from[bw].is_some_and(|x| x.0 == aw) || from[aw].is_some_and(|x| x.0 == bw);
            if tree {
                continue;
            }
            let meets = walls[bw].iter().any(|g| shared(&polys[aw], *g).is_some()) || walls[aw].iter().any(|g| shared(&polys[bw], *g).is_some());
            if !meets {
                continue;
            }
            let (o, na) = (polys[aw][0], inward(aw));
            let h = (centroid(&polys[bw]) - o).dot(na);
            if h > t / 2.0 {
                clips[bw].push((o + na * (t + gap), na));
            } else {
                clips[bw].push((o - na * gap, -na));
            }
        }
    }
    for w in 0..walls.len() {
        for (at, nrm) in &clips[w] {
            polys[w] = clip3(&polys[w], *at, *nrm);
        }
        if polys[w].len() < 3 || area3(&polys[w], inward(w)) < 1e-9 {
            return Err("A wall is too small for its bends. Try a smaller bend radius.".into());
        }
    }
    // Panels, in the order they were reached.
    let mut panel_of = vec![usize::MAX; walls.len()];
    let mut panels: Vec<Panel> = vec![];
    let mut solids = vec![];
    let ccw = |mut o: Vec<DVec2>| {
        if profile::signed_area(&o) < 0.0 {
            o.reverse();
        }
        o
    };
    for &w in &order {
        let n = inward(w);
        let frame = match &joints[w] {
            None => {
                let x = (polys[w][1] - polys[w][0]).normalize();
                Frame { origin: polys[w][0], x, y: n.cross(x) }
            }
            Some(j) => {
                let pw = from[w].unwrap().0;
                let pi = panel_of[pw];
                let pf = panels[pi].frame;
                let w2 = DVec2::new(j.out.dot(pf.x), j.out.dot(pf.y));
                let e2 = -w2.perp();
                let e3 = pf.x * e2.x + pf.y * e2.y;
                let span = |poly: &[DVec3], on: &dyn Fn(DVec3) -> bool| {
                    poly.iter().filter(|p| on(**p)).map(|p| (*p - j.e0).dot(e3)).fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)))
                };
                let (lo1, hi1) = span(&polys[pw], &|p| ((p - j.e0).dot(j.out) + j.back).abs() < 1e-6);
                let (lo2, hi2) = span(&polys[w], &|p| ((p - j.e0).dot(j.dc) - j.back).abs() < 1e-6);
                let (lo, hi) = (lo1.max(lo2), hi1.min(hi2));
                if hi - lo < 1e-6 {
                    return Err("Two walls leave no room for the bend between them. Try a smaller bend radius.".into());
                }
                let a = pf.to_local(j.e0 - j.out * j.back + e3 * lo);
                let c = Bend { parent: pi, a, e: e2, w: w2, width: hi - lo, up: j.up, angle: j.angle, radius: r, flat: None, over: vec![], ends: None, cut: [None; 2] };
                let next = c.next(&pf, t);
                if next.normal().dot(n) < 0.999 || (polys[w][0] - next.origin).dot(n).abs() > 1e-4 {
                    return Err("The walls could not be unfolded from the fixed face.".into());
                }
                let _ = j.ed;
                solids.push(c.solid(&pf, t)?);
                panels[pi].bent.push((a, a + e2 * c.width));
                let mut p = Panel { frame: next, outline: vec![], bent: vec![(DVec2::ZERO, DVec2::new(c.width, 0.0))], from: Some(c), forms: vec![] };
                p.frame = next;
                panel_of[w] = panels.len();
                panels.push(p);
                let o = ccw(polys[w].iter().map(|q| next.to_local(*q)).collect());
                solids.push(slab(&o, &next, 0.0, t)?);
                panels[panel_of[w]].outline = o;
                continue;
            }
        };
        let o = ccw(polys[w].iter().map(|q| frame.to_local(*q)).collect());
        solids.push(slab(&o, &frame, 0.0, t)?);
        panel_of[w] = panels.len();
        panels.push(Panel { frame, outline: o, bent: vec![], from: None, forms: vec![] });
    }
    let mut made = cleaned(union_all(solids)?);
    // What was cut out of the walls is cut out again.
    let mut holes = vec![];
    for w in 0..walls.len() {
        let l = &faces[side0(w)].1;
        let frame = Frame::from_normal(l[0], inward(w));
        let o = ccw(l.iter().map(|q| frame.to_local(*q)).collect());
        let full = slab(&o, &frame, 0.0, t)?;
        holes.extend(bodies_of(b(&full) - b(&body))?.into_iter().filter(|s| s.volume() > 1e-9));
    }
    if !holes.is_empty() {
        let cut = holes.iter().map(b).reduce(|a, s| a + s).unwrap();
        let all = made.iter().map(b).reduce(|a, s| a + s).ok_or("Nothing was made.")?;
        made = cleaned(bodies_of(all - cut)?);
    }
    let [one] = &made[..] else { return Err("The walls do not hang together as one sheet.".into()) };
    state.tools.insert(f.id, Rc::new(Tool { solids: vec![one.clone()], op: Op::Add }));
    state.body[bi] = one.clone();
    state.sheets.push(Sheet { t, r, calc: Calc { k: kf, how: BendAllow::KFactor }, panels });
    Ok(())
}
