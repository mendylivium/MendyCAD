//! Faces given other surfaces, or taken away, the faces around them
//! following: the engine behind Shell, Offset, Draft, Move Face and Delete
//! Face. What meets what stays as it is; where the edges and vertices are
//! is worked out again.

use crate::boolean::{Made, sound};
use crate::curve::Curve;
use crate::isect;
use crate::make::Res;
use crate::math::*;
use crate::nurbs::{End, Spline, slopes};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DVec2, DVec3};
use std::cell::Cell;
use crate::hash::{HashMap, HashSet};
use std::sync::Arc;

/// Two surfaces that touch along a line, `b` being across it.
#[derive(Clone, Copy)]
struct Touch<'a>(&'a Surf, &'a Surf, DVec3);

/// The place near `p` that lies on all of these. What they leave open stays
/// as near as it can. `cut` is a plane it must be in.
fn place(p: DVec3, on: &[&Surf], touch: &[Touch], cut: Option<(DVec3, DVec3)>, reach: f64) -> Option<DVec3> {
    // The edge of one surface alone, which may end right there.
    if let (Some(s @ Surf::Sheet(_)), true) = (on.first(), touch.is_empty() && on.iter().all(|s| std::ptr::eq(*s, on[0]))) {
        let x = s.foot(p);
        return (x.distance(p) < reach).then_some(x);
    }
    // Each looked up from where it was last.
    let seen: Vec<(*const Surf, Cell<Option<(f64, f64)>>)> = on.iter().map(|s| *s as *const Surf).chain(touch.iter().flat_map(|t| [t.0 as *const Surf, t.1 as *const Surf])).map(|s| (s, Cell::new(None))).collect();
    let look = |s: &Surf, x: DVec3| -> (f64, DVec3) {
        let Surf::Sheet(k) = s else { return (s.sd(x), s.grad(x)) };
        let was = &seen.iter().find(|y| std::ptr::eq(y.0, s)).unwrap().1;
        let (u, v) = match was.get() {
            Some((u, v)) => k.nearest_from(x, u, v),
            None => k.nearest(x),
        };
        was.set(Some((u, v)));
        let (d, n) = (x - k.eval(u, v)[0], s.normal(u, v));
        (if d.dot(n) < 0.0 { -d.length() } else { d.length() }, n)
    };
    // Faces that touch there already, as they do when all went as far.
    if !touch.is_empty() && cut.is_none_or(|(o, n)| (p - o).dot(n).abs() < 1e-9) && on.iter().all(|s| look(s, p).0.abs() < 1e-9) && touch.iter().all(|t| look(t.0, p).1.cross(look(t.1, p).1).length() < 1e-6) {
        return Some(p);
    }
    let mut x = p;
    let mut ok = false;
    for _ in 0..60 {
        let mut rows: Vec<(DVec3, f64)> = on.iter().map(|s| look(s, x)).map(|(d, n)| (n, -d)).collect();
        if let Some((o, n)) = cut {
            rows.push((n, (o - x).dot(n)));
        }
        for Touch(s, t, b) in touch {
            let n = look(s, x).1;
            let Some(b) = (*b - n * b.dot(n)).try_normalize() else { continue };
            // Their normals part as fast as their bends differ.
            let off = |p: DVec3| {
                let (n, m) = (look(s, p).1, look(t, p).1);
                (n - m * m.dot(n).signum()).dot(b)
            };
            let h = 1e-4 * reach;
            let k = (off(x + b * h) - off(x - b * h)) / (2.0 * h);
            if k.abs() * reach > 1e-6 {
                rows.push((b, (-off(x) / k).clamp(-0.3 * reach, 0.3 * reach)));
            }
        }
        // The least step that does it; rows that say nothing new are left.
        let (mut basis, mut step): (Vec<DVec3>, DVec3) = (vec![], DVec3::ZERO);
        while basis.len() < 3 && !rows.is_empty() {
            let rest = |n: DVec3| basis.iter().fold(n, |n, b| n - *b * n.dot(*b));
            let i = (0..rows.len()).max_by(|a, b| rest(rows[*a].0).length().total_cmp(&rest(rows[*b].0).length()))?;
            let (n, d) = rows.swap_remove(i);
            let r = rest(n);
            if r.length() < 3e-5 {
                break;
            }
            step += r * ((d - step.dot(n)) / r.length_squared());
            basis.push(r.normalize());
        }
        if ok {
            x += step.clamp_length_max(1e-7);
            return on.iter().all(|s| s.sd(x).abs() < 1e-7).then_some(x);
        }
        let l = step.length();
        x += step.clamp_length_max(reach);
        if !x.is_finite() || x.distance(p) > 60.0 * reach {
            return None;
        }
        ok = l < 1e-11 * (1.0 + reach);
        if l < 1e-9 && on.iter().all(|s| look(s, x).0.abs() < 1e-9) {
            ok = true;
        }
    }
    on.iter().all(|s| s.sd(x).abs() < 1e-8).then_some(x)
}

/// Where faces meet that hardly turn from one to the next: a spline among them
/// is only as good as it was fitted, so that no place may be on all of them,
/// or one far off. Near to all, and no further along them than it must.
fn soft(p: DVec3, on: &[&Surf], cut: Option<(DVec3, DVec3)>, reach: f64) -> Option<DVec3> {
    let mut near: Vec<isect::Near> = on.iter().map(|s| isect::Near::new(s)).collect();
    const HOLD: f64 = 1e-3;
    let mut x = p;
    // (Held to where it began it stays a little short of them, the more the
    // farther it had to go: so from where it came to once more, and again.)
    let mut held = p;
    for round in 0..4 {
        for i in 0..40 {
            let mut rows: Vec<(DVec3, f64)> = near.iter_mut().map(|s| s.sd(x)).map(|(d, n)| (n, -d)).collect();
            if let Some((o, n)) = cut {
                rows.push((n * 10.0, (o - x).dot(n) * 10.0));
            }
            rows.extend(DVec3::AXES.map(|a| (a * HOLD, (held - x).dot(a) * HOLD)));
            let mut m = glam::DMat3::ZERO;
            let mut r = DVec3::ZERO;
            for (n, d) in rows {
                m += glam::DMat3::from_cols(n * n.x, n * n.y, n * n.z);
                r += n * d;
            }
            let step = (m.inverse() * r).clamp_length_max(reach);
            x += step;
            if !x.is_finite() || x.distance(p) > 3.0 * reach {
                return None;
            }
            if step.length() < 1e-11 || (i > 15 && step.length() < 1e-9) {
                break;
            }
        }
        if round > 0 && x.distance(held) < 1e-9 {
            break;
        }
        held = x;
    }
    near.iter_mut().all(|s| s.sd(x).0.abs() < 2e-5).then_some(x)
}

/// What a face becomes.
#[derive(Clone, Debug)]
pub enum To {
    Same,
    /// Another surface, oriented as the one it had.
    Surf(Surf),
    Gone,
}

/// An edge between two faces that were not neighbours, or were.
struct Line {
    f: [usize; 2],
    /// Its ends, as classes of vertices, along the guide.
    v: [usize; 2],
    guide: E,
    smooth: bool,
}

/// A smooth edge moved along the normals of its faces, straight on past its
/// ends.
struct Ride {
    e: E,
    f: F,
    d: f64,
}

impl Ride {
    fn inside(&self, t: f64) -> DVec3 {
        let p = self.e.c.p(t);
        p + self.f.normal(p) * self.d
    }
    /// Where it is, and how fast it goes.
    fn eval(&self, t: f64) -> (DVec3, DVec3) {
        let (a, b) = (self.e.a, self.e.b);
        let x = t.clamp(a, b);
        let h = 1e-4 * (b - a);
        let p = self.inside(x);
        // (Second order at the ends too.)
        let d = if x - h < a {
            (self.inside(x + h) * 4.0 - self.inside(x + 2.0 * h) - p * 3.0) / (2.0 * h)
        } else if x + h > b {
            (p * 3.0 - self.inside(x - h) * 4.0 + self.inside(x - 2.0 * h)) / (2.0 * h)
        } else {
            (self.inside(x + h) - self.inside(x - h)) / (2.0 * h)
        };
        (p + d * (t - x), d)
    }
    fn at(&self, t: f64) -> DVec3 {
        if t >= self.e.a && t <= self.e.b { self.inside(t) } else { self.eval(t).0 }
    }
    fn nearest(&self, p: DVec3, mut t: f64) -> f64 {
        for _ in 0..20 {
            let (q, d) = self.eval(t);
            let x = (p - q).dot(d) / d.length_squared().max(1e-300);
            t += x.clamp(self.e.a - self.e.b, self.e.b - self.e.a);
            if x.abs() < 1e-12 * (self.e.b - self.e.a) {
                break;
            }
        }
        t
    }
    /// Where it comes to this surface, from one of its ends.
    fn meets(&self, mut t: f64, s: Option<&Surf>) -> Option<f64> {
        let Some(s) = s else { return Some(t) };
        let mut near = isect::Near::new(s);
        for _ in 0..30 {
            let (q, d) = self.eval(t);
            let (x, n) = near.sd(q);
            let k = n.dot(d);
            if k.abs() < 1e-3 * d.length() {
                return None;
            }
            let x = -x / k;
            t += x.clamp(self.e.a - self.e.b, self.e.b - self.e.a);
            if x.abs() * d.length() < 1e-11 {
                return Some(t);
            }
        }
        None
    }
}

struct Plan {
    to: Vec<Option<Surf>>,
    lines: Vec<Line>,
    /// The lines an edge becomes, along it. None: it goes.
    of: HashMap<*const Edg, Vec<(usize, bool)>>,
    class: HashMap<*const Vert, usize>,
    /// Loops that go.
    without: HashSet<(usize, usize)>,
}

fn smooth(b: &Body, u: &[(usize, usize, usize)], e: &Edg) -> bool {
    let [x, y] = u else { return false };
    [0.5, 0.2, 0.8].iter().all(|k| {
        let p = e.c.p(e.a + (e.b - e.a) * k);
        let (n, m) = (b.faces[x.0].normal(p), b.faces[y.0].normal(p));
        n.cross(m).length() < 2e-3 && n.dot(m) > 0.0
    })
}

/// The faces these go on into smoothly, and those beyond them the same way:
/// all that would part from them with a step if only these moved.
pub fn smooth_run(b: &Body, ids: &[u64]) -> Vec<u64> {
    let uses = b.uses();
    let mut on: Vec<bool> = b.faces.iter().map(|f| ids.contains(&f.id)).collect();
    loop {
        let mut more = false;
        for u in uses.values() {
            let [x, y] = &u[..] else { continue };
            if on[x.0] != on[y.0] && smooth(b, u, &b.co(*x).e) {
                on[x.0] = true;
                on[y.0] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    b.faces.iter().zip(on).filter(|(_, o)| *o).map(|(f, _)| f.id).collect()
}

/// The faces, and with a round one those that go on around the same axis on the
/// very same surface: a hole of another program often comes in two halves,
/// which are one wall to whoever drafts or offsets it. (Not along the axis:
/// a wall split there was split to be treated apart.)
pub fn halves(b: &Body, ids: &[u64]) -> Vec<u64> {
    let axis = |f: &F| match &f.s {
        Surf::Cylinder { f, .. } | Surf::Cone { f, .. } => Some((f.o, f.z)),
        _ => None,
    };
    if !b.faces.iter().any(|f| ids.contains(&f.id) && axis(f).is_some()) {
        return ids.to_vec();
    }
    let uses = b.uses();
    let mut on: HashSet<usize> = (0..b.faces.len()).filter(|i| ids.contains(&b.faces[*i].id)).collect();
    let mut open: Vec<usize> = on.iter().copied().collect();
    let mut all = ids.to_vec();
    while let Some(i) = open.pop() {
        let f = &b.faces[i];
        let Some((o, z)) = axis(f) else { continue };
        for c in f.cos() {
            let Some([x, y]) = uses.get(&Arc::as_ptr(&c.e)).map(|u| &u[..]) else { continue };
            let j = if x.0 == i { y.0 } else { x.0 };
            if on.contains(&j) || axis(&b.faces[j]).is_none() {
                continue;
            }
            // An edge along the axis: all of it on one side.
            let [p, q, r] = [c.e.v[0].p, c.e.mid(), c.e.v[1].p].map(|p| ((p - o) - z * (p - o).dot(z)).normalize_or_zero());
            if p.distance(q) < 1e-4 && r.distance(q) < 1e-4 && crate::clean::one(f, &b.faces[j]) {
                on.insert(j);
                open.push(j);
                all.push(b.faces[j].id);
            }
        }
    }
    all
}

struct Sets(Vec<usize>);

impl Sets {
    fn get(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.get(a), self.get(b));
        self.0[a] = b;
    }
}

/// A run of the edges round a face that goes, all with faces that stay (or
/// all with faces that go), one after the other.
struct Side {
    cos: Vec<Co>,
    /// The face on the other side of each.
    f: Vec<usize>,
    gone: bool,
}

/// Give faces other surfaces, or take them away.
pub fn change(b: &Body, to: &[To]) -> Res<Made> {
    let gone: Vec<bool> = to.iter().map(|t| matches!(t, To::Gone)).collect();
    let mut why = String::new();
    if gone.contains(&true) && to.iter().all(|t| !matches!(t, To::Surf(_))) {
        // (The outside and the inside of a tube each for itself.)
        let made = elbow(b, &gone).or_else(|| {
            let mut m = Made { body: b.clone(), from: b.faces.iter().map(|f| [f.id, f.id]).collect(), loose: 0 };
            for g in together_gone(b, &gone)? {
                let now: Vec<bool> = m.body.faces.iter().map(|f| g.contains(&f.id)).collect();
                let next = elbow_of(&m.body, &now)?;
                let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
                m = Made { from: next.from.iter().filter_map(|p| Some([p[0], *was.get(&p[1])?])).collect(), body: next.body, loose: 0 };
            }
            sits(b, &m).then_some(m)
        });
        if let Some(m) = made {
            return Ok(m);
        }
    }
    // How the faces that go may close up, the likely first.
    for choice in 0..if gone.iter().any(|g| *g) { 4 } else { 1 } {
        let made = plan(b, to, &gone, choice).and_then(|p| {
            // Those closed over where they had a hole: a cone goes on to its
            // tip then, which may lie beyond other faces.
            let over: HashSet<u64> = p.without.iter().map(|x| &b.faces[x.0]).filter(|f| !matches!(f.s, Surf::Plane { .. })).map(|f| f.id).collect();
            let m = build(b, to, p)?;
            let good = !gone.iter().any(|g| *g) || settled(b, &m);
            if good && (over.is_empty() || !through(&m, &over)) { Ok(m) } else { Err("the faces around it run into each other".into()) }
        });
        match made {
            Ok(m) => return Ok(m),
            Err(e) => {
                if why.is_empty() || why.starts_with('!') {
                    why = e;
                }
            }
        }
    }
    Err(why.trim_start_matches('!').into())
}

/// The bend between two pipes of one size went: they go on until they meet, at
/// a mitre. (Where they do is far from both rims, and no plain end of either.)
fn elbow(b: &Body, gone: &[bool]) -> Option<Made> {
    elbow_of(b, gone).filter(|m| sits(b, m))
}

/// Is what bends became sound, and none of it through any other?
fn sits(b: &Body, m: &Made) -> bool {
    sound(&m.body).is_ok() && settled(b, m) && !crossed(&m.body)
}

/// The faces that go in groups that hang together, by their ids; `None` if
/// that is one, or more than a few.
fn together_gone(b: &Body, gone: &[bool]) -> Option<Vec<Vec<u64>>> {
    let uses = b.uses();
    let mut left: Vec<usize> = (0..gone.len()).filter(|i| gone[*i]).collect();
    let mut out = vec![];
    while let Some(i) = left.pop() {
        let mut one = vec![i];
        let mut k = 0;
        while k < one.len() {
            for c in b.faces[one[k]].cos() {
                for u in &uses[&Arc::as_ptr(&c.e)] {
                    if let Some(j) = left.iter().position(|x| *x == u.0) {
                        one.push(left.swap_remove(j));
                    }
                }
            }
            k += 1;
        }
        out.push(one.into_iter().map(|i| b.faces[i].id).collect());
    }
    (2..=8).contains(&out.len()).then_some(out)
}

fn elbow_of(b: &Body, gone: &[bool]) -> Option<Made> {
    let uses = b.uses();
    let mut rims: Vec<(usize, usize, Co)> = vec![];
    for (i, f) in b.faces.iter().enumerate().filter(|(i, _)| !gone[*i]) {
        for (l, lp) in f.loops.iter().enumerate() {
            let beside = |c: &Co| uses[&Arc::as_ptr(&c.e)].iter().any(|u| gone[u.0]);
            if lp.iter().any(beside) {
                let [c] = &lp[..] else { return None };
                rims.push((i, l, c.clone()));
            }
        }
    }
    let [p, q] = &rims[..] else { return None };
    if p.0 == q.0 || b.faces[p.0].flip != b.faces[q.0].flip {
        return None;
    }
    // Of each: its axis toward the bend, from the middle of its rim.
    let way = |r: &(usize, usize, Co)| {
        let f = &b.faces[r.0];
        let (Surf::Cylinder { f: g, r: size }, Curve::Circle { f: h, r: rim }) = (&f.s, &r.2.e.c) else { return None };
        let round = (size - rim).abs() < 1e-6 && g.z.cross(h.z).length() < 1e-6 && ((h.o - g.o) - g.z * (h.o - g.o).dot(g.z)).length() < 1e-6;
        round.then(|| (h.o, g.z * (h.o - f.inner()).dot(g.z).signum(), *size))
    };
    let ((o, a, r), (u, d, size)) = (way(p)?, way(q)?);
    let w = a.cross(d);
    if (r - size).abs() > 1e-6 || w.length() < 1e-2 || a.dot(d) > 0.999 {
        return None;
    }
    // Where the two axes cross.
    let (s, t) = ((u - o).cross(d).dot(w) / w.length_squared(), (u - o).cross(a).dot(w) / w.length_squared());
    let x = o + a * s;
    if x.distance(u + d * t) > 1e-5 {
        return None;
    }
    let (w, n) = (w.normalize(), (a - d).normalize());
    let cos = a.dot(n);
    // (The near side of the mitre must lie beyond both rims.)
    if s.min(t) < r * (1.0 - cos * cos).max(0.0).sqrt() / cos - 1e-6 {
        return None;
    }
    let c = Curve::Ellipse { f: Frame { o: x, x: w.cross(n), y: w, z: n }, a: r / cos, b: r };
    let v = vert(c.p(0.0));
    let e = edge(c, 0.0, std::f64::consts::TAU, v.clone(), v);
    let (mut out, mut from) = (vec![], vec![]);
    for (i, f) in b.faces.iter().enumerate().filter(|(i, _)| !gone[*i]) {
        let new = match rims.iter().find(|r| r.0 == i) {
            Some((_, l, c)) => {
                let (at, mid) = (c.t().0, if i == p.0 { o } else { u });
                let on = (c.e.c.p(at) - mid).cross(c.dir(at)).dot(n) > 0.0;
                let mut loops = f.loops.clone();
                loops[*l] = vec![Co::new(&e, on)];
                face(f.s.clone(), f.flip, loops)
            }
            None => f.clone(),
        };
        from.push([new.id, f.id]);
        out.push(new);
    }
    let m = Made { body: Body::new(out), from, loose: 0 };
    let fine = |f: &F| f.props().area() > 1e-9 && !entangled(f);
    rims.iter().all(|r| m.body.faces.iter().zip(&m.from).any(|(f, x)| x[1] == b.faces[r.0].id && fine(f))).then_some(m)
}

/// Faces went, and the body closed over them: those that are larger or smaller
/// now must have it on one side still and nothing on the other. (One grown over
/// where there was a hole in it may cover what lies in there.)
pub fn settled(b: &Body, m: &Made) -> bool {
    let size: HashMap<u64, f64> = b.faces.iter().map(|f| (f.id, f.props().area())).collect();
    let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
    let same = |f: &F| size.get(was.get(&f.id).unwrap_or(&f.id)).is_some_and(|a| (a - f.props().area()).abs() <= 1e-9 * a.abs());
    let mut all: HashSet<u64> = m.body.faces.iter().filter(|f| !same(f)).map(|f| f.id).collect();
    // And those beside them, and one of each shell there is now: the walls of
    // a pocket are left hanging in the air where what was around them went.
    let beside: Vec<u64> = m.body.uses().values().filter(|u| u.iter().any(|x| all.contains(&m.body.faces[x.0].id))).flatten().map(|x| m.body.faces[x.0].id).collect();
    all.extend(beside);
    let shells = m.body.shells();
    if shells.len() > 1 {
        let large = |s: &Vec<usize>| s.iter().map(|i| &m.body.faces[*i]).max_by(|a, b| a.props().area().total_cmp(&b.props().area())).map(|f| f.id);
        all.extend(shells.iter().filter_map(large));
    }
    if !lies_right(b, m, |f| all.contains(&f.id)) {
        return false;
    }
    // One closed over a hole: the walls of a pocket from the other side may
    // come through it there.
    let holes: HashMap<u64, usize> = b.faces.iter().map(|f| (f.id, f.loops.len())).collect();
    let over: HashSet<u64> = m.body.faces.iter().filter(|f| !same(f)).map(|f| (was.get(&f.id).copied().unwrap_or(f.id), f)).filter(|(o, f)| holes.get(o).is_some_and(|n| f.loops.len() < *n)).map(|x| x.0).collect();
    if !over.is_empty() && through(m, &over) {
        return false;
    }
    // Two that go on until they meet may do so past the wall behind them, as
    // the sides of a groove in a rim. (Of leaves that ran into each other
    // before, nothing can be told.)
    let grown: HashSet<u64> = m.body.faces.iter().filter(|f| !same(f)).map(|f| was.get(&f.id).copied().unwrap_or(f.id)).collect();
    !through(m, &grown) || !crossed(&m.body) || crossed(b)
}

/// Is the body under each of these faces, and nothing over it? (But where that
/// was not so before: the leaves of a spring that run into each other.)
fn lies_right(b: &Body, m: &Made, which: impl Fn(&F) -> bool) -> bool {
    use crate::topo::Side;
    let step = (b.bbox().size() * 1e-5).max(1e-4);
    let wrong = |x: &Body, p: DVec3, n: DVec3| x.at(p + n) == Side::In || x.at(p - n) == Side::Out;
    m.body.faces.iter().filter(|f| which(f)).all(|f| {
        f.inners(3).into_iter().all(|p| {
            let n = f.normal(p) * step;
            !wrong(&m.body, p, n) || b.at(p) == Side::On && wrong(b, p, n)
        })
    })
}

/// Does one of the faces made of these go through another?
pub fn through(m: &Made, of: &HashSet<u64>) -> bool {
    let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
    let f = &m.body.faces;
    let mine: Vec<bool> = f.iter().map(|f| of.contains(was.get(&f.id).unwrap_or(&f.id))).collect();
    (0..f.len()).filter(|i| mine[*i]).any(|i| {
        (0..f.len()).filter(|j| *j != i && (*j > i || !mine[*j])).any(|j| {
            let both = f[i].bbox().meet(f[j].bbox());
            !both.is_empty()
                && isect::meet(&f[i].s, &f[j].s, &both, [f[i].trim().span(), f[j].trim().span()]).c.iter().any(|c| {
                    (1..12).any(|k| {
                        let p = c.c.p(c.a + (c.b - c.a) * k as f64 / 12.0);
                        [i, j].iter().all(|i| f[*i].trim().has(&f[*i], p, 1e-5) == crate::topo::Side::In)
                    })
                })
        })
    })
}

fn plan(b: &Body, to: &[To], gone: &[bool], choice: usize) -> Res<Plan> {
    let uses = b.uses();
    let verts = b.verts();
    let vi: HashMap<*const Vert, usize> = verts.iter().enumerate().map(|(i, v)| (Arc::as_ptr(v), i)).collect();
    let mut sets = Sets((0..verts.len()).collect());
    let mut p = Plan { to: vec![], lines: vec![], of: HashMap::default(), class: HashMap::default(), without: HashSet::default() };
    for (f, t) in b.faces.iter().zip(to) {
        p.to.push(match t {
            To::Same => Some(f.s.clone()),
            To::Surf(s) => Some(s.clone()),
            To::Gone => None,
        });
    }
    let other = |c: &Co, f: usize| -> Option<usize> {
        let u = &uses[&Arc::as_ptr(&c.e)];
        match u[..] {
            [x, y] => Some(if x.0 == f { y.0 } else { x.0 }),
            _ => None,
        }
    };
    // Faces that go, in the groups that hang together.
    let mut group = Sets((0..b.faces.len()).collect());
    for u in uses.values() {
        if let [x, y] = u[..] {
            if gone[x.0] && gone[y.0] {
                group.join(x.0, y.0);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::default();
    for i in (0..b.faces.len()).filter(|i| gone[*i]) {
        groups.entry(group.get(i)).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort();
    for g in &groups {
        // Whole loops of the faces that stay: holes and bosses, which close.
        let mut whole: Vec<(usize, usize)> = vec![];
        let mut part = false;
        let mut around: HashSet<usize> = HashSet::default();
        for i in g {
            for c in b.faces[*i].cos() {
                let Some(o) = other(c, *i) else { return Err("the body is not closed there".into()) };
                if !gone[o] {
                    around.insert(o);
                }
            }
        }
        for o in &around {
            for (l, lp) in b.faces[*o].loops.iter().enumerate() {
                let n = lp.iter().filter(|c| other(c, *o).is_some_and(|x| g.contains(&x))).count();
                if n == lp.len() {
                    whole.push((*o, l));
                } else if n > 0 {
                    part = true;
                }
            }
        }
        let stays = |o: usize| {
            let f = &b.faces[o];
            let left: Vec<Loop> = f.loops.iter().enumerate().filter(|(l, _)| !whole.contains(&(o, *l))).map(|x| x.1.clone()).collect();
            bounded(&f.s, f.flip, &left)
        };
        if !part && choice < 2 && around.iter().all(|o| stays(*o)) {
            p.without.extend(whole);
            for i in g {
                for c in b.faces[*i].cos() {
                    p.of.insert(Arc::as_ptr(&c.e), vec![]);
                }
            }
            continue;
        }
        collapse(b, g, gone, choice, &uses, &other, &vi, &mut sets, &mut p)?;
    }
    for v in &verts {
        p.class.insert(Arc::as_ptr(v), sets.get(vi[&Arc::as_ptr(v)]));
    }
    for l in &mut p.lines {
        l.v = l.v.map(|v| sets.get(v));
    }
    // The rest of the edges stay.
    let mut es: Vec<E> = b.edges();
    es.sort_by_key(|e| e.id);
    for e in es {
        let k = Arc::as_ptr(&e);
        if p.of.contains_key(&k) {
            continue;
        }
        let u = &uses[&k];
        let f = match u[..] {
            [x, y] => [x.0, y.0],
            [x] => [x.0, x.0],
            // Where two parts of the body touch along an edge (leaves of a
            // spring, say), as long as none of the faces there change: the
            // edge stays where the two that cross most steeply meet.
            [..] if u.iter().all(|w| matches!(to[w.0], To::Same)) => {
                let p = e.mid();
                let n: Vec<DVec3> = u.iter().map(|w| b.faces[w.0].normal(p)).collect();
                let (i, j) = (0..u.len()).flat_map(|i| (i + 1..u.len()).map(move |j| (i, j))).max_by(|a, c| n[a.0].cross(n[a.1]).length().total_cmp(&n[c.0].cross(n[c.1]).length())).unwrap();
                [u[i].0, u[j].0]
            }
            _ => return Err("an edge has more than two faces".into()),
        };
        if f.iter().any(|f| gone[*f]) {
            if f.iter().all(|f| gone[*f]) {
                p.of.insert(k, vec![]);
                continue;
            }
            return Err("the faces around it cannot close the gap".into());
        }
        let v = [0, 1].map(|i| p.class[&Arc::as_ptr(&e.v[i])]);
        if v[0] == v[1] && !e.closed() {
            p.of.insert(k, vec![]);
            continue;
        }
        p.lines.push(Line { f, v, guide: e.clone(), smooth: f[0] == f[1] || smooth(b, u, &e) });
        p.of.insert(k, vec![(p.lines.len() - 1, true)]);
    }
    Ok(p)
}

/// Would a face with these loops end somewhere on all sides?
fn bounded(s: &Surf, flip: bool, loops: &[Loop]) -> bool {
    match s {
        Surf::Sphere { .. } | Surf::Torus { .. } => true,
        _ if loops.is_empty() => false,
        Surf::Plane { .. } => {
            let f = face(s.clone(), flip, loops.to_vec());
            f.props().area() > 1e-9
        }
        Surf::Cylinder { .. } => {
            let f = face(s.clone(), flip, loops.to_vec());
            let round = f.trim().rounds.iter().filter(|r| r.wind.x.abs() > 1.0).count();
            round != 1 && f.props().area() > 1e-9
        }
        _ => face(s.clone(), flip, loops.to_vec()).props().area() > 1e-9,
    }
}

/// Faces that go become edges between the faces on either side of them, or
/// points where three meet.
#[allow(clippy::too_many_arguments)]
fn collapse(b: &Body, g: &[usize], gone: &[bool], choice: usize, uses: &Uses, other: &dyn Fn(&Co, usize) -> Option<usize>, vi: &HashMap<*const Vert, usize>, sets: &mut Sets, p: &mut Plan) -> Res<()> {
    let cant = || "the faces around it cannot close the gap".to_string();
    let idx = |v: &V| vi[&Arc::as_ptr(v)];
    // Rings side by side, as about an axis: they go as one, from the first of
    // their edges to the last.
    let rings = g.len() > 1 && g.iter().all(|i| b.faces[*i].loops.len() == 2);
    let mut rims: Vec<Vec<Co>> = vec![];
    if rings {
        for i in g {
            for l in &b.faces[*i].loops {
                let live = l.iter().filter(|c| other(c, *i).is_some_and(|o| !gone[o])).count();
                if live == l.len() {
                    rims.push(l.clone());
                } else if live > 0 {
                    return Err(cant());
                }
                for c in l {
                    p.of.insert(Arc::as_ptr(&c.e), vec![]);
                }
            }
        }
        if rims.len() != 2 {
            return Err(cant());
        }
    }
    for i in if rings { &g[..1] } else { g } {
        let f = &b.faces[*i];
        // Its edges in runs, by what is across them.
        let mut sides: Vec<Side> = vec![];
        if rings {
            for l in &rims {
                let live = |c: &Co| uses[&Arc::as_ptr(&c.e)].iter().map(|u| u.0).find(|o| !gone[*o]);
                sides.push(Side { cos: l.clone(), f: l.iter().map(live).collect::<Option<_>>().ok_or_else(cant)?, gone: false });
            }
        }
        for l in if rings { &[][..] } else { &f.loops[..] } {
            let first = sides.len();
            for c in l {
                let o = other(c, *i).ok_or_else(cant)?;
                let go = gone[o];
                let sm = smooth(b, &uses[&Arc::as_ptr(&c.e)], &c.e);
                let on = sides.len() > first && {
                    let s: &Side = sides.last().unwrap();
                    let last = s.cos.last().unwrap();
                    let lsm = smooth(b, &uses[&Arc::as_ptr(&last.e)], &last.e);
                    // Along a blend the faces go on smoothly; its ends do not.
                    s.gone == go && !go && sm == lsm && last.dir(last.t().1).dot(c.dir(c.t().0)) > 0.95
                };
                if on {
                    let s = sides.last_mut().unwrap();
                    s.cos.push(c.clone());
                    s.f.push(o);
                } else {
                    sides.push(Side { cos: vec![c.clone()], f: vec![o], gone: go });
                }
            }
            // Round the end of the loop.
            if sides.len() > first + 1 {
                let (a, z) = (&sides[first], sides.last().unwrap());
                let (x, y) = (z.cos.last().unwrap(), &a.cos[0]);
                let sm = |c: &Co| smooth(b, &uses[&Arc::as_ptr(&c.e)], &c.e);
                if !a.gone && !z.gone && sm(x) == sm(y) && x.dir(x.t().1).dot(y.dir(y.t().0)) > 0.95 {
                    let mut z = sides.pop().unwrap();
                    let a = &mut sides[first];
                    z.cos.append(&mut a.cos);
                    z.f.append(&mut a.f);
                    *a = z;
                }
            }
        }
        // The two it lies between.
        let len = |s: &Side| s.cos.iter().map(|c| c.e.length()).sum::<f64>();
        let touching: Vec<usize> = (0..sides.len()).filter(|k| !sides[*k].gone && sides[*k].cos.iter().all(|c| smooth(b, &uses[&Arc::as_ptr(&c.e)], &c.e))).collect();
        let pair: Option<[usize; 2]> = if let [x, y] = touching[..] {
            if choice % 2 == 0 { Some([x, y]) } else { None }
        } else {
            None
        };
        let pair = pair.or_else(|| match sides.len() {
            2 if f.loops.len() == 2 => Some([0, 1]),
            4 => {
                let long = len(&sides[0]) + len(&sides[2]) >= len(&sides[1]) + len(&sides[3]);
                let free = |a: usize| !sides[a].gone && !sides[a + 2].gone;
                let a = if free(0) && free(1) { (long != (choice % 2 == 0)) as usize } else { !free(0) as usize };
                free(a).then_some([a, a + 2])
            }
            _ => None,
        });
        let Some([x, y]) = pair else {
            // To a point.
            let v: Vec<usize> = f.cos().map(|c| idx(c.from())).collect();
            v.windows(2).for_each(|w| sets.join(w[0], w[1]));
            for c in f.cos() {
                p.of.insert(Arc::as_ptr(&c.e), vec![]);
            }
            continue;
        };
        for (k, s) in sides.iter().enumerate() {
            if k == x || k == y {
                continue;
            }
            for c in &s.cos {
                sets.join(idx(c.from()), idx(c.to()));
                p.of.insert(Arc::as_ptr(&c.e), vec![]);
            }
        }
        // One long edge instead of the two. `x` runs against `y`.
        let (x, y) = if sides[x].cos.len() >= sides[y].cos.len() { (&sides[x], &sides[y]) } else { (&sides[y], &sides[x]) };
        if y.cos.len() != 1 {
            return Err(cant());
        }
        let (yc, yf) = (&y.cos[0], y.f[0]);
        if gone[yf] || x.f.iter().any(|f| gone[*f]) {
            return Err(cant());
        }
        let mut run = vec![];
        for (c, xf) in x.cos.iter().zip(&x.f) {
            if *xf == yf {
                return Err(cant());
            }
            let v = [idx(&c.e.v[0]), idx(&c.e.v[1])];
            p.lines.push(Line { f: [*xf, yf], v, guide: c.e.clone(), smooth: false });
            let k = p.lines.len() - 1;
            p.of.insert(Arc::as_ptr(&c.e), vec![(k, true)]);
            run.push((k, c.fwd));
        }
        if !yc.e.closed() {
            sets.join(idx(x.cos[0].from()), idx(yc.to()));
            sets.join(idx(x.cos.last().unwrap().to()), idx(yc.from()));
        } else if (yc.e.c.tangent(yc.t().0).dot(x.cos[0].e.c.tangent(x.cos[0].e.c.nearest(yc.from().p, x.cos[0].e.a, x.cos[0].e.b))) > 0.0) == (x.cos[0].fwd == yc.fwd) {
            // Both loops the same way round: it closes on itself.
            return Err(cant());
        } else {
            sets.join(idx(x.cos[0].from()), idx(yc.from()));
        }
        // Along `yc`, against `x`.
        let mut r: Vec<(usize, bool)> = run.iter().rev().map(|(k, d)| (*k, !d)).collect();
        if !yc.fwd {
            r = r.into_iter().rev().map(|(k, d)| (k, !d)).collect();
        }
        p.of.insert(Arc::as_ptr(&yc.e), r);
    }
    Ok(())
}

fn build(b: &Body, to: &[To], p: Plan) -> Res<Made> {
    let cant = || "the faces around it cannot close the gap".to_string();
    let size = b.bbox().size();
    // The faces and lines at each class of vertices.
    let mut faces: HashMap<usize, Vec<usize>> = HashMap::default();
    let mut guess: HashMap<usize, Vec<(DVec3, DVec3)>> = HashMap::default();
    for (i, f) in b.faces.iter().enumerate() {
        if p.to[i].is_none() {
            continue;
        }
        for (l, lp) in f.loops.iter().enumerate() {
            if p.without.contains(&(i, l)) {
                continue;
            }
            for v in lp.iter().flat_map(|c| &c.e.v) {
                let l = faces.entry(p.class[&Arc::as_ptr(v)]).or_default();
                if !l.contains(&i) {
                    l.push(i);
                }
            }
        }
    }
    let goes = |fs: &[usize], at: DVec3| -> DVec3 {
        // The step that moves every face as far as it goes.
        let mut rows: Vec<(DVec3, f64)> = fs.iter().filter(|i| !matches!(to[**i], To::Gone)).map(|i| {
            let n = b.faces[*i].normal(at);
            let s = p.to[*i].as_ref().unwrap();
            (n, if matches!(to[*i], To::Same) { 0.0 } else { (s.foot(at) - at).dot(n) })
        }).collect();
        let (mut basis, mut step): (Vec<DVec3>, DVec3) = (vec![], DVec3::ZERO);
        while basis.len() < 3 && !rows.is_empty() {
            let rest = |n: DVec3| basis.iter().fold(n, |n, b| n - *b * n.dot(*b));
            let i = (0..rows.len()).max_by(|a, b| rest(rows[*a].0).length().total_cmp(&rest(rows[*b].0).length())).unwrap();
            let (n, d) = rows.swap_remove(i);
            let r = rest(n);
            if r.length() < 0.02 {
                break;
            }
            step += r * ((d - step.dot(n)) / r.length_squared());
            basis.push(r.normalize());
        }
        step
    };
    for v in b.verts() {
        let k = p.class[&Arc::as_ptr(&v)];
        if let Some(f) = faces.get(&k) {
            guess.entry(k).or_default().push((v.p, goes(f, v.p)));
        }
    }
    let across = |l: &Line, at: DVec3| -> DVec3 {
        let t = l.guide.c.tangent(l.guide.nearest(at));
        t.cross(b.faces[l.f[0]].normal(at))
    };
    // Two faces may go on smoothly in places along an edge only.
    let along = |l: &Line| -> bool {
        l.smooth && l.f[0] != l.f[1] && (0..=8).all(|i| {
            let at = l.guide.c.p(l.guide.a + (l.guide.b - l.guide.a) * i as f64 / 8.0);
            b.faces[l.f[0]].normal(at).cross(b.faces[l.f[1]].normal(at)).length() < 2e-3
        })
    };
    let surf = |i: usize| p.to[i].as_ref().unwrap();
    // Smooth edges beside a spline whose faces went as far: they went so too.
    let rides: Vec<Option<Ride>> = p.lines.iter().map(|l| {
        if !l.smooth || ![l.f[0], l.f[1]].iter().any(|i| matches!(surf(*i), Surf::Sheet(_))) || !along(l) {
            return None;
        }
        let at = l.guide.mid();
        let far = [0, 1].map(|i| {
            let n = b.faces[l.f[i]].normal(at);
            (surf(l.f[i]).foot(at) - at).dot(n)
        });
        (far[0].abs() > 1e-9 && (far[0] - far[1]).abs() < 1e-5).then(|| Ride { e: l.guide.clone(), f: b.faces[l.f[0]].clone(), d: 0.5 * (far[0] + far[1]) })
    }).collect();
    let mut at: HashMap<usize, V> = HashMap::default();
    let mut ends: HashMap<usize, Vec<usize>> = HashMap::default();
    for (i, l) in p.lines.iter().enumerate() {
        l.v.iter().for_each(|v| ends.entry(*v).or_default().push(i));
    }
    let old: HashMap<usize, Vec<V>> = {
        let mut m: HashMap<usize, Vec<V>> = HashMap::default();
        for v in b.verts() {
            m.entry(p.class[&Arc::as_ptr(&v)]).or_default().push(v);
        }
        m
    };
    let changed = |i: usize| !matches!(to[i], To::Same);
    // Where a corner came apart: the ends of the lines there, and the new
    // edges between them on each face.
    let mut tips: HashMap<(usize, usize), V> = HashMap::default();
    let mut corners: HashMap<(usize, usize), Vec<E>> = HashMap::default();
    for (k, ls) in &ends {
        let fs = &faces[k];
        let was = &old[k];
        // (One of a file may be a little off its faces: it stays so.)
        if was.len() == 1 && !fs.iter().any(|f| changed(*f) || (surf(*f).sd(was[0].p).abs() - b.faces[*f].s.sd(was[0].p).abs().min(1e-3)).max(0.0) > 1e-7) {
            at.insert(*k, was[0].clone());
            continue;
        }
        // The point of a cone cut in two along it: the new one's.
        let tips_of = |s: &Surf| if let Surf::Cone { f, r, k } = s { Some(f.o - f.z * (r / k)) } else { None };
        if was.len() == 1 && fs.iter().all(|f| tips_of(&b.faces[*f].s).is_some_and(|q| q.distance(was[0].p) < 1e-4)) {
            let new: Vec<DVec3> = fs.iter().filter_map(|f| tips_of(surf(*f))).collect();
            if new.len() == fs.len() && new.iter().all(|q| q.distance(new[0]) < 1e-6) {
                at.insert(*k, vert(new[0]));
                continue;
            }
        }
        if ls.iter().all(|i| *i == ls[0]) && p.lines[ls[0]].guide.closed() {
            // Only where a ring begins: as its guide does.
            let l = &p.lines[ls[0]];
            let (o, d) = (l.guide.c.p(l.guide.a), l.guide.c.tangent(l.guide.a));
            let step = goes(&l.f, o);
            let touch: Vec<Touch> = if along(l) { vec![Touch(surf(l.f[0]), surf(l.f[1]), across(l, o))] } else { vec![] };
            let reach = (step.length() * 3.0).max(0.02 * l.guide.length()).max(1e-3);
            if let Some(r) = &rides[ls[0]] {
                at.insert(*k, vert(r.at(l.guide.a)));
                continue;
            }
            let q = place(o + step, &[surf(l.f[0]), surf(l.f[1])], &touch, Some((o, d)), reach).ok_or_else(|| "!two faces do not meet any more".to_string())?;
            at.insert(*k, vert(q));
            continue;
        }
        let g = &guess[k];
        let start = g.iter().map(|(p, d)| *p + *d).sum::<DVec3>() / g.len() as f64;
        let here = g.iter().map(|x| x.0).sum::<DVec3>() / g.len() as f64;
        let spread = g.iter().map(|x| x.0.distance(here) + x.1.length()).fold(0.0, f64::max);
        let on: Vec<&Surf> = fs.iter().map(|f| surf(*f)).collect();
        let bends: Vec<&Line> = ls.iter().map(|i| &p.lines[*i]).filter(|l| l.smooth && l.f[0] != l.f[1]).collect();
        let reach = spread.max(1e-3 * size).max(1e-3);
        // Along a smooth edge, as far as the other faces.
        let end = || -> Option<DVec3> {
            let r = ls.iter().find_map(|i| rides[*i].as_ref().map(|r| (r, &p.lines[*i])))?;
            let mut cuts: Vec<Option<&Surf>> = on.iter().zip(fs).filter(|(_, f)| !r.1.f.contains(f)).map(|x| Some(*x.0)).collect();
            if cuts.is_empty() {
                cuts.push(None);
            }
            cuts.into_iter().find_map(|cut| {
                let q = r.0.at(r.0.meets(if r.1.v[0] == *k { r.0.e.a } else { r.0.e.b }, cut)?);
                (q.distance(start) < 3.0 * reach && on.iter().all(|s| isect::Near::new(s).sd(q).0.abs() < 2e-5)).then_some(q)
            })
        };
        if let Some(q) = end() {
            at.insert(*k, vert(q));
            continue;
        }
        let touch: Vec<Touch> = bends.iter().filter(|l| along(l)).map(|l| Touch(surf(l.f[0]), surf(l.f[1]), across(l, here))).collect();
        if let Some(q) = place(start, &on, &touch, None, reach).or_else(|| (!bends.is_empty()).then(|| soft(start, &on, None, reach)).flatten()) {
            at.insert(*k, vert(q));
            continue;
        }
        // One face moved off another that went on smoothly from it, and
        // that stays: the corner goes along the edge between the faces that
        // stay to where it meets the moved one (the face beside is cut, or
        // the moved one goes on past it).
        let slide = || -> Option<DVec3> {
            let moved: Vec<usize> = fs.iter().copied().filter(|f| changed(*f)).collect();
            let [m] = moved[..] else { return None };
            let m = surf(m);
            ls.iter().map(|i| &p.lines[*i]).filter(|l| l.f[0] != l.f[1] && !changed(l.f[0]) && !changed(l.f[1]) && l.v[0] != l.v[1]).find_map(|l| {
                let e = &l.guide;
                let (t0, span) = (if l.v[0] == *k { e.a } else { e.b }, e.b - e.a);
                let sd = |t: f64| m.sd(e.c.p(t));
                // Out from the corner both ways, to twice the edge's length.
                const N: usize = 64;
                let near = [1.0, -1.0].iter().filter_map(|way| {
                    let at = |i: usize| t0 + way * span * 2.0 * i as f64 / N as f64;
                    (0..N).find(|i| sd(at(*i)).signum() != sd(at(i + 1)).signum()).map(|i| {
                        let (mut lo, mut hi) = (at(i), at(i + 1));
                        for _ in 0..80 {
                            let mid = 0.5 * (lo + hi);
                            if sd(mid).signum() == sd(lo).signum() { lo = mid } else { hi = mid }
                        }
                        0.5 * (lo + hi)
                    })
                }).min_by(|a, b| (a - t0).abs().total_cmp(&(b - t0).abs()))?;
                let q = e.c.p(near);
                on.iter().all(|s| s.sd(q).abs() < 1e-7).then_some(q)
            })
        };
        if !bends.is_empty() && let Some(q) = slide() {
            at.insert(*k, vert(q));
            continue;
        }
        let parted = if was.len() == 1 && bends.is_empty() { parted(b, &p, *k, &was[0], ls, start, reach) } else { None };
        let (first, ends, short) = parted.ok_or_else(|| "!the faces do not meet in one point any more".to_string())?;
        at.insert(*k, first);
        tips.extend(ends);
        for (f, v) in short {
            let l = Line { f, v: [*k, *k], guide: line_edge(&v[0], &v[1]), smooth: false };
            let e = drawn(&l, surf(f[0]), surf(f[1]), &v[0], &v[1], &|_| None, &|_| DVec3::ZERO, None, size)?;
            f.iter().for_each(|f| corners.entry((*f, *k)).or_default().push(e.clone()));
        }
    }
    let tip = |i: usize, end: usize| -> V { tips.get(&(i, end)).unwrap_or_else(|| &at[&p.lines[i].v[end]]).clone() };
    // The edges.
    let uses = b.uses();
    let mut edges: Vec<E> = vec![];
    for (i, l) in p.lines.iter().enumerate() {
        let (v0, v1) = (tip(i, 0), tip(i, 1));
        let same = !changed(l.f[0]) && !changed(l.f[1]) && Arc::ptr_eq(&v0, &l.guide.v[0]) && Arc::ptr_eq(&v1, &l.guide.v[1]);
        if same && uses[&Arc::as_ptr(&l.guide)].iter().all(|u| l.f.contains(&u.0) || !changed(u.0)) {
            edges.push(l.guide.clone());
            continue;
        }
        let even = along(l);
        edges.push(drawn(l, surf(l.f[0]), surf(l.f[1]), &v0, &v1, &|p| even.then(|| across(l, p)), &|q| goes(&l.f, q), rides[i].as_ref(), size)?);
    }
    // The faces.
    let mut out = vec![];
    let mut about: Vec<u64> = vec![];
    let mut from = vec![];
    for (i, f) in b.faces.iter().enumerate() {
        let Some(s) = &p.to[i] else { continue };
        let mut loops: Vec<Loop> = vec![];
        let mut same = !changed(i);
        for (l, lp) in f.loops.iter().enumerate() {
            if p.without.contains(&(i, l)) {
                same = false;
                continue;
            }
            let mut n: Loop = vec![];
            for c in lp {
                let mut r: Vec<(usize, bool)> = p.of[&Arc::as_ptr(&c.e)].clone();
                if !c.fwd {
                    r = r.into_iter().rev().map(|(k, d)| (k, !d)).collect();
                }
                n.extend(r.into_iter().map(|(k, d)| Co::new(&edges[k], d)));
            }
            same &= n.len() == lp.len() && n.iter().zip(lp).all(|(a, b)| Arc::ptr_eq(&a.e, &b.e));
            if n.is_empty() {
                return Err(cant());
            }
            if !corners.is_empty() {
                let short: Vec<E> = corners.iter().filter(|(k, _)| k.0 == i).flat_map(|x| x.1.clone()).collect();
                n = filled(n, &short).ok_or_else(cant)?;
            }
            loops.push(n);
        }
        if same {
            out.push(f.clone());
        } else {
            let mut n = face(s.clone(), f.flip, loops.clone());
            // A flat face between faces that moved past each other, such as
            // the step from a drafted shaft to a thinner one beside it once
            // the draft has made the shaft the thicker: it faces the other
            // way now, round the same edges. (Whether the body is still
            // sound is seen to below.)
            if n.props().area() < -1e-9 && !changed(i) && matches!(s, Surf::Plane { .. }) {
                n = face(s.clone(), !f.flip, loops);
                about.push(n.id);
            }
            if !n.props().area().is_finite() || n.props().area() < 1e-9 {
                return Err("!a face vanishes".into());
            }
            out.push(n);
        }
        from.push([out.last().unwrap().id, f.id]);
    }
    let body = Body::new(out);
    if b.closed() {
        sound(&body)?;
    }
    // (Those nobody touched are as they came.)
    if body.faces.iter().any(|f| !b.faces.iter().any(|g| Arc::ptr_eq(f, g)) && entangled(f)) {
        return Err("!the edges of a face run into each other".into());
    }
    let m = Made { body, from, loose: 0 };
    // (One turned about because a hole beside it became wider than the end of
    // what it is in: nothing is left there, and the hole comes out at the side.)
    if !about.is_empty() && b.closed() && !lies_right(b, &m, |f| about.contains(&f.id)) {
        return Err("!the edges of a face run into each other".into());
    }
    Ok(m)
}

/// Does one hole of a flat face lie in another, or past the outside of it?
fn nested(f: &F) -> bool {
    if f.loops.len() < 2 || !matches!(f.s, Surf::Plane { .. }) {
        return false;
    }
    // Each loop as a face of its own; those of the holes the other way round.
    let all: Vec<(F, bool)> = f.loops.iter().map(|l| {
        let g = face(f.s.clone(), f.flip, vec![l.clone()]);
        if g.props().area() < 0.0 { (face(f.s.clone(), !f.flip, vec![l.clone()]), true) } else { (g, false) }
    }).collect();
    let boxes: Vec<Bbox> = all.iter().map(|g| g.0.bbox().grow(TOL)).collect();
    let one = all.iter().filter(|g| !g.1).count() == 1;
    (0..all.len()).filter(|i| all[*i].1).any(|i| {
        let ps: Vec<DVec3> = all[i].0.cos().flat_map(|c| [c.from().p, c.e.mid()]).collect();
        (0..all.len()).filter(|j| *j != i && boxes[i].touches(&boxes[*j])).any(|j| {
            let (g, hole) = &all[j];
            let wrong = if *hole { crate::topo::Side::In } else { crate::topo::Side::Out };
            (*hole || one) && ps.iter().any(|p| g.trim().has(g, *p, 1e-5) == wrong)
        })
    })
}

/// Do the edges of a face go through each other anywhere but at their ends?
fn entangled(f: &F) -> bool {
    if nested(f) {
        return true;
    }
    let all: Vec<(&E, Bbox)> = f.cos().map(|c| (&c.e, c.e.bbox().grow(TOL))).collect();
    (1..all.len()).any(|i| {
        (0..i).any(|j| {
            let ((c, x), (d, y)) = (&all[i], &all[j]);
            let ends = |p: DVec3| c.v.iter().chain(&d.v).any(|v| v.p.distance(p) < 1e-4);
            !Arc::ptr_eq(c, d) && x.touches(y) && crate::boolean::crossings(c, d, 1e-6).iter().any(|t| !ends(c.c.p(t.0)))
        })
    })
}

/// A loop with the short edges put in where one edge does not begin where the
/// one before it ended.
fn filled(l: Loop, short: &[E]) -> Option<Loop> {
    let mut out: Loop = vec![];
    for i in 0..l.len() {
        out.push(l[i].clone());
        let next = l[(i + 1) % l.len()].from().clone();
        let mut left = short.to_vec();
        while !Arc::ptr_eq(out.last()?.to(), &next) {
            let v = out.last()?.to().clone();
            let k = left.iter().position(|e| e.v.iter().any(|w| Arc::ptr_eq(w, &v)))?;
            let e = left.swap_remove(k);
            out.push(Co::new(&e, Arc::ptr_eq(&e.v[0], &v)));
        }
    }
    Some(out)
}

/// The ends of the lines at a corner that came apart (line, end), and the
/// short edges between: their faces and ends.
type Parted = (V, Vec<((usize, usize), V)>, Vec<([usize; 2], [V; 2])>);

/// A corner of four faces or more, which after they moved is several corners
/// of three with short edges between them: such that on every face the edges
/// still go round without crossing.
fn parted(b: &Body, p: &Plan, k: usize, was: &V, ls: &[usize], start: DVec3, reach: f64) -> Option<Parted> {
    let n = ls.len();
    if !(4..=7).contains(&n) {
        return None;
    }
    // Round the corner: line i is between faces i and i + 1.
    let mut left = ls.to_vec();
    let mut round = vec![left.pop()?];
    let mut faces = vec![p.lines[round[0]].f[0], p.lines[round[0]].f[1]];
    while !left.is_empty() {
        let f = *faces.last()?;
        let i = left.iter().position(|i| p.lines[*i].f.contains(&f))?;
        let l = left.swap_remove(i);
        round.push(l);
        let g = p.lines[l].f;
        faces.push(if g[0] == f { g[1] } else { g[0] });
    }
    if faces.pop()? != faces[0] || (0..n).any(|i| faces[..i].contains(&faces[i])) {
        return None;
    }
    // Which way each line leaves it.
    let mut out = vec![];
    for i in &round {
        let l = &p.lines[*i];
        let end = match [0, 1].map(|e| l.v[e] == k) {
            [true, false] => 0,
            [false, true] => 1,
            _ => return None,
        };
        let t = l.guide.c.tangent(if end == 0 { l.guide.a } else { l.guide.b });
        out.push(((*i, end), if end == 0 { t } else { -t }));
    }
    let surf = |i: usize| p.to[faces[i]].as_ref().unwrap();
    let mut met: HashMap<[usize; 3], Option<V>> = HashMap::default();
    for a in 0..n {
        for c in a + 1..n {
            for d in c + 1..n {
                met.insert([a, c, d], place(start, &[surf(a), surf(c), surf(d)], &[], None, reach).map(vert));
            }
        }
    }
    'next: for cut in cuts(0, n - 1) {
        if cut.iter().any(|t| met[t].is_none()) {
            continue;
        }
        // The corner of three where the line between these faces ends.
        let of = |x: usize, y: usize| cut.iter().filter(|t| t.contains(&x) && t.contains(&y)).map(|t| met[t].clone().unwrap()).collect::<Vec<V>>();
        let mut short = vec![];
        for f in 0..n {
            // On this face: in along one line, over the corners, out again.
            let (x, y) = ((f + n - 1) % n, (f + 1) % n);
            let mut way = vec![of(x, f)[0].p];
            let mut at = x;
            while at != y {
                let t = cut.iter().find(|t| t.contains(&f) && t.contains(&at) && t.iter().all(|z| *z == f || *z == at || (*z + n - f) % n < (at + n - f) % n))?;
                at = *t.iter().find(|z| **z != f && **z != at)?;
                way.push(met[t].clone().unwrap().p);
                if at != y {
                    if f < at {
                        let e = of(f, at);
                        if e[0].p.distance(e[1].p) < 1e-6 {
                            continue 'next;
                        }
                        short.push(([faces[f], faces[at]], [e[0].clone(), e[1].clone()]));
                    }
                }
            }
            way.remove(0);
            way.insert(0, way[0] + out[x].1 * reach * 10.0);
            way.push(*way.last()? + out[f].1 * reach * 10.0);
            let m = b.faces[faces[f]].normal(was.p);
            if crosses(&way, m) {
                continue 'next;
            }
        }
        let ends: Vec<_> = (0..n).map(|i| (out[i].0, of(i, (i + 1) % n)[0].clone())).collect();
        return Some((ends[0].1.clone(), ends, short));
    }
    None
}

/// All ways to cut a polygon with corners `a` to `b` into triangles.
fn cuts(a: usize, b: usize) -> Vec<Vec<[usize; 3]>> {
    if b < a + 2 {
        return vec![vec![]];
    }
    (a + 1..b).flat_map(|m| cuts(a, m).into_iter().flat_map(move |x| cuts(m, b).into_iter().map(move |y| x.iter().copied().chain(y).chain([[a, m, b]]).collect()))).collect()
}

/// Does a line through these points cross itself, seen along `n`?
fn crosses(way: &[DVec3], n: DVec3) -> bool {
    let (x, y) = n.any_orthonormal_pair();
    let q: Vec<DVec2> = way.iter().map(|p| DVec2::new((*p - way[0]).dot(x), (*p - way[0]).dot(y))).collect();
    let side = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    (0..q.len() - 1).any(|i| {
        (i + 2..q.len() - 1).any(|j| {
            let (a, b, c, d) = (q[i], q[i + 1], q[j], q[j + 1]);
            (side(a, b, c) > 0.0) != (side(a, b, d) > 0.0) && (side(c, d, a) > 0.0) != (side(c, d, b) > 0.0)
        })
    })
}

/// The edge where two faces meet now, along where one was.
#[allow(clippy::too_many_arguments)]
fn drawn(l: &Line, s: &Surf, t: &Surf, v0: &V, v1: &V, across: &dyn Fn(DVec3) -> Option<DVec3>, goes: &dyn Fn(DVec3) -> DVec3, ride: Option<&Ride>, size: f64) -> Res<E> {
    let g = &l.guide;
    let gone = || "!an edge vanishes".to_string();
    let lost = || "!two faces do not meet any more".to_string();
    // Along the guide, and straight on past its ends.
    let on = |t: f64| -> (DVec3, DVec3) {
        let x = t.clamp(g.a, g.b);
        let e = g.c.eval(x);
        (e[0] + e[1] * (t - x), g.c.tangent(x))
    };
    let param = |p: DVec3| -> f64 {
        let x = g.nearest(p);
        let e = g.c.eval(x);
        let past = (p - e[0]).dot(e[1]) / e[1].length_squared();
        if (x - g.a < 1e-9 && past < 0.0) || (g.b - x < 1e-9 && past > 0.0) { x + past } else { x }
    };
    let closed = g.closed();
    let long = g.length();
    // Between the two halves of a round face, straight along it.
    let round = |s: &Surf| matches!(s, Surf::Cylinder { .. } | Surf::Cone { .. });
    if !closed && ride.is_none() && round(s) && round(t) && v0.p.distance(v1.p) > 1e-6 {
        let straight = |a: DVec3, b: DVec3, at: &dyn Fn(f64) -> DVec3| [0.25, 0.5, 0.75].iter().all(|k| { let p = at(*k) - a; let d = (b - a).normalize_or_zero(); (p - d * p.dot(d)).length() < 1e-5 });
        let on = |k: f64| { let p = v0.p.lerp(v1.p, k); s.sd(p).abs() < 1e-8 && t.sd(p).abs() < 1e-8 };
        if [0.25, 0.5, 0.75].iter().all(|k| on(*k)) && straight(g.c.p(g.a), g.c.p(g.b), &|k| g.c.p(g.a + (g.b - g.a) * k)) && (v1.p - v0.p).dot(g.c.p(g.b) - g.c.p(g.a)) > 0.0 {
            return Ok(line_edge(v0, v1));
        }
    }
    let find = |x: f64| -> Option<DVec3> {
        if let Some(r) = ride {
            return Some(r.at(x));
        }
        let (p, d) = on(x);
        let touch: Vec<Touch> = across(p).map(|b| Touch(s, t, b)).into_iter().collect();
        let step = goes(p);
        let reach = (step.length() * 3.0).max(0.02 * long).max(1e-3).min(size);
        if l.smooth && touch.is_empty() {
            return soft(p + step, &[s, t], Some((p, d)), reach);
        }
        place(p + step, &[s, t], &touch, Some((p, d)), reach).or_else(|| (!touch.is_empty()).then(|| soft(p + step, &[s, t], Some((p, d)), reach)).flatten())
    };
    if closed {
        let full: Vec<f64> = (0..=12).map(|i| g.a + (g.b - g.a) * i as f64 / 12.0).collect();
        let mut q: Vec<DVec3> = full[..12].iter().map(|t| find(*t)).collect::<Option<_>>().ok_or_else(lost)?;
        if let Some(f) = circle(q[0], q[4], q[8]) {
            let r = f.1;
            let f = f.0;
            if q.iter().all(|p| (p.distance(f.o) - r).abs() < 1e-8 && (*p - f.o).dot(f.z).abs() < 1e-8) {
                // It begins at its vertex.
                let a = f.angle(v0.p);
                if (f.o + f.at(a) * r).distance(v0.p) > 1e-6 {
                    return Err(lost());
                }
                return Ok(edge(Curve::Circle { f, r }, a, a + TAU, v0.clone(), v0.clone()));
            }
        }
        q.push(q[0]);
        if q[0].distance(v0.p) > 1e-6 {
            return Err(lost());
        }
        return traced(full, q, &find, true, s, t, v0, v0, 3e-7);
    }
    // Faces that went on smoothly from one to the other and now cross: the
    // edge where they do, from end to end, across the line between its ends.
    let parted = l.smooth && ride.is_none() && [v0.p, v1.p].iter().all(|p| s.normal_at(*p).cross(t.normal_at(*p)).length() > 1e-3);
    if parted {
        let d = v1.p - v0.p;
        let len = d.length();
        if len < 1e-9 {
            return Err(gone());
        }
        let n = d / len;
        let find = |u: f64| -> Option<DVec3> {
            let p = v0.p + d * u;
            place(p, &[s, t], &[], Some((p, n)), len)
        };
        let ts: Vec<f64> = (0..=8).map(|i| i as f64 / 8.0).collect();
        let mut q: Vec<DVec3> = ts[1..8].iter().map(|u| find(*u)).collect::<Option<_>>().ok_or_else(lost)?;
        q.insert(0, v0.p);
        q.push(v1.p);
        if q.iter().all(|p| (*p - v0.p - n * (*p - v0.p).dot(n)).length() < 1e-8) {
            return Ok(line_edge(v0, v1));
        }
        if !matches!(s, Surf::Sheet(_)) && !matches!(t, Surf::Sheet(_)) {
            let box_ = Bbox::of(q.iter().copied()).grow(len * 0.2 + 1e-3);
            for c in isect::meet(s, t, &box_, [(DVec2::splat(-1e3), DVec2::splat(1e3)); 2]).c {
                if let Some(e) = (!matches!(c.c, Curve::Spline(_))).then(|| piece(&c.c, &q, v0, v1)).flatten() {
                    return Ok(e);
                }
            }
        }
        return traced(ts, q, &find, false, s, t, v0, v1, 3e-7);
    }
    let (ta, tb) = match ride {
        Some(r) => (r.nearest(v0.p, g.a), r.nearest(v1.p, g.b)),
        None => (param(v0.p), param(v1.p)),
    };
    if tb - ta < 1e-9 * (g.b - g.a) {
        return Err(gone());
    }
    let ts: Vec<f64> = (0..=8).map(|i| ta + (tb - ta) * i as f64 / 8.0).collect();
    let mut q: Vec<DVec3> = ts[1..8].iter().map(|t| find(*t)).collect::<Option<_>>().ok_or_else(lost)?;
    q.insert(0, v0.p);
    q.push(v1.p);
    let d = (v1.p - v0.p).normalize_or_zero();
    if q.iter().all(|p| (*p - v0.p - d * (*p - v0.p).dot(d)).length() < 1e-8) {
        if d.dot(on(0.5 * (ta + tb)).1) <= 0.0 {
            return Err(gone());
        }
        return Ok(line_edge(v0, v1));
    }
    if !l.smooth && !matches!(s, Surf::Sheet(_)) && !matches!(t, Surf::Sheet(_)) {
        // Conics and the like, exactly.
        let box_ = Bbox::of(q.iter().copied()).grow(v0.p.distance(v1.p) * 0.2 + 1e-3);
        for c in isect::meet(s, t, &box_, [(DVec2::splat(-1e3), DVec2::splat(1e3)); 2]).c {
            if matches!(c.c, Curve::Spline(_)) {
                continue;
            }
            if let Some(e) = piece(&c.c, &q, v0, v1) {
                return Ok(e);
            }
        }
    }
    if let Some((f, r)) = circle(q[0], q[4], q[8]) {
        if let Some(e) = piece(&Curve::Circle { f, r }, &q, v0, v1) {
            return Ok(e);
        }
    }
    let e = traced(ts, q, &find, false, s, t, v0, v1, 3e-7)?;
    // Where it turns sharply the planes across the guide may find its points
    // out of order.
    let Curve::Spline(c) = &e.c else { return Ok(e) };
    let k = c.breaks();
    let fold = k.windows(3).any(|w| { let p = [0, 1, 2].map(|i| c.eval(w[i])[0]); (p[1] - p[0]).dot(p[2] - p[1]) <= 0.0 });
    if !fold || ride.is_some() {
        return Ok(e);
    }
    let around = Bbox::of(k.iter().map(|t| c.eval(*t)[0])).grow(v0.p.distance(v1.p) * 0.2 + 1e-3);
    for m in isect::meet(s, t, &around, [(DVec2::splat(-1e3), DVec2::splat(1e3)); 2]).c {
        let Curve::Spline(x) = &m.c else { continue };
        let (a, b) = (m.c.nearest(v0.p, m.a, m.b), m.c.nearest(v1.p, m.a, m.b));
        let off = |p: DVec3| p.distance(m.c.p(m.c.nearest(p, m.a, m.b)));
        if off(v0.p).max(off(v1.p)) > 1e-5 || (a - b).abs() < 1e-9 || k.iter().any(|t| off(c.eval(*t)[0]) > 1e-3) {
            continue;
        }
        return Ok(if a < b { edge(m.c.clone(), a, b, v0.clone(), v1.clone()) } else { edge(Curve::Spline(x.reversed()), m.a + m.b - a, m.a + m.b - b, v0.clone(), v1.clone()) });
    }
    Ok(e)
}

/// The circle through three points, and its radius.
pub(crate) fn circle(a: DVec3, b: DVec3, c: DVec3) -> Option<(Frame, f64)> {
    let (u, v) = (b - a, c - a);
    let n = u.cross(v);
    if n.length() < 1e-9 * u.length() * v.length() || n.length() < 1e-14 {
        return None;
    }
    let o = a + (v.cross(n) * u.length_squared() + n.cross(u) * v.length_squared()) / (2.0 * n.length_squared());
    let r = o.distance(a);
    (r < 1e7).then(|| (Frame::with_x(o, n, a - o), r))
}

/// The part of a curve that goes through these points in turn.
pub(crate) fn piece(c: &Curve, q: &[DVec3], v0: &V, v1: &V) -> Option<E> {
    let period = c.period();
    let lo = -1e6;
    let at = |p: DVec3| if period.is_some() { c.nearest(p, 0.0, TAU) } else { c.nearest(p, lo, -lo) };
    let mut t: Vec<f64> = q.iter().map(|p| at(*p)).collect();
    if q.iter().zip(&t).any(|(p, t)| c.p(*t).distance(*p) > 2e-7) {
        return None;
    }
    if let Some(k) = period {
        for i in 1..t.len() {
            t[i] = near(t[i], t[i - 1], k);
        }
    }
    let up = t[t.len() - 1] > t[0];
    if t.windows(2).any(|w| (w[1] > w[0]) != up) {
        return None;
    }
    if up {
        return Some(edge(c.clone(), t[0], t[t.len() - 1], v0.clone(), v1.clone()));
    }
    // The other way round, so that it goes as the guide does.
    let c = match c {
        Curve::Line { o, d } => Curve::Line { o: *o, d: -*d },
        Curve::Circle { f, r } => Curve::Circle { f: Frame { y: -f.y, z: -f.z, ..*f }, r: *r },
        Curve::Ellipse { f, a, b } => Curve::Ellipse { f: Frame { y: -f.y, z: -f.z, ..*f }, a: *a, b: *b },
        _ => return None,
    };
    Some(edge(c, -t[0], -t[t.len() - 1], v0.clone(), v1.clone()))
}

/// A spline along where two surfaces meet.
#[allow(clippy::too_many_arguments)]
pub(crate) fn traced(mut ts: Vec<f64>, mut q: Vec<DVec3>, find: &dyn Fn(f64) -> Option<DVec3>, closed: bool, s: &Surf, t: &Surf, v0: &V, v1: &V, fine: f64) -> Res<E> {
    let lost = || "!two faces do not meet any more".to_string();
    let end = if closed { End::Periodic } else { End::NotAKnot };
    // No closer than the surfaces come to each other.
    let near = q.iter().map(|p| s.sd(*p).abs().max(t.sd(*p).abs()) * 1.5).fold(fine, f64::max);
    let near = if near > fine.max(1e-6) { near.max(1e-5) } else { near };
    let held = fine > 1e-6;
    loop {
        let c = Spline::hermite(&ts, &q, &slopes(&ts, &q, end).ok_or_else(lost)?);
        // (Followed from one to the next along it.)
        let mut looked = [isect::Near::new(s), isect::Near::new(t)];
        let mut off = |p: DVec3| looked.iter_mut().map(|n| n.sd(p).0.abs()).fold(0.0, f64::max);
        let mut more = vec![];
        for w in ts.windows(2) {
            let m = 0.5 * (w[0] + w[1]);
            let p = c.eval(m)[0];
            let wide = off(p) > near;
            if wide || held {
                // (Unless there is a gap between them that no more points
                // will close. Where they only touch, or go on in each other,
                // it is the guide that says where the edge is.)
                let x = find(m).ok_or_else(lost)?;
                if wide && off(x) * 1.5 < off(p) || held && x.distance(p) > near.max(2e-6) * 4.0 {
                    more.push((m, x));
                }
            }
        }
        if more.is_empty() || ts.len() > 400 {
            return Ok(edge(Curve::Spline(c), ts[0], *ts.last().unwrap(), v0.clone(), v1.clone()));
        }
        // (Halved so often it is no curve but a jump: where two round faces
        // of nearly one size cross, they do not meet at their common point.)
        if held && ts.windows(2).any(|w| w[1] - w[0] < (ts[ts.len() - 1] - ts[0]) * 2e-4) {
            return Err(lost());
        }
        for (m, p) in more {
            let i = ts.partition_point(|x| *x < m);
            ts.insert(i, m);
            q.insert(i, p);
        }
    }
}

/// How these faces look once moved outward by `d`; those whose round would
/// vanish go. Splines, which end somewhere, go on past their sides by
/// `past` times as far.
pub fn offset_faces(b: &Body, d: &dyn Fn(usize) -> f64, past: f64) -> Vec<To> {
    let most = (0..b.faces.len()).map(|i| d(i).abs()).fold(0.0, f64::max);
    (0..b.faces.len())
        .map(|i| {
            let f = &b.faces[i];
            let d = d(i);
            if d == 0.0 {
                return match &f.s {
                    Surf::Sheet(_) if past > 0.0 => To::Surf(f.s.longer(past * most)),
                    _ => To::Same,
                };
            }
            let d = if f.flip { -d } else { d };
            if let Surf::Sheet(x) = &f.s {
                let (us, vs, _) = x.grid();
                let mut bent = us.iter().flat_map(|u| vs.iter().map(move |v| DVec2::new(*u, *v))).filter(|q| crate::surf::folded(x, q.x, q.y, d));
                if bent.any(|q| f.trim().inside_uv(q, f.flip)) {
                    return To::Gone;
                }
            }
            match f.s.offset(d) {
                Some(s) if past > 0.0 => To::Surf(s.longer(past * d.abs())),
                Some(s) => To::Surf(s),
                None => To::Gone,
            }
        })
        .collect()
}

/// Faces moved along their normals. Rounds too small for it go first.
pub fn offset(b: &Body, d: &dyn Fn(&F) -> f64) -> Res<Made> {
    let want = offset_faces(b, &|i| d(&b.faces[i]), 0.0);
    if !want.iter().any(|t| matches!(t, To::Gone)) {
        return change(b, &want).or_else(|e| {
            // A spline moved may end short of the faces beside it.
            if !b.faces.iter().any(|f| matches!(f.s, Surf::Sheet(_))) {
                return Err(e);
            }
            change(b, &offset_faces(b, &|i| d(&b.faces[i]), 4.0)).map_err(|_| e)
        });
    }
    let heal: Vec<To> = want.iter().map(|t| if matches!(t, To::Gone) { To::Gone } else { To::Same }).collect();
    let healed = change(b, &heal)?;
    let was: HashMap<u64, u64> = healed.from.iter().map(|p| (p[0], p[1])).collect();
    let by: HashMap<u64, f64> = b.faces.iter().map(|f| (f.id, d(f))).collect();
    let mut m = offset(&healed.body, &|f| was.get(&f.id).and_then(|o| by.get(o)).copied().unwrap_or(0.0))?;
    for p in &mut m.from {
        p[1] = was.get(&p[1]).copied().unwrap_or(p[1]);
    }
    Ok(m)
}

/// A solid hollowed to walls this thick: inward if negative. The open faces
/// go.
pub fn shell(b: &Body, t: f64, open: &dyn Fn(&F) -> bool) -> Res<Made> {
    use crate::boolean::{Op, combine};
    let m = grown(b, t, open)?;
    if t > 0.0 { combine(&m.body, b, Op::Cut) } else { combine(b, &m.body, Op::Cut) }
}

/// A solid with its faces moved out by `t`, or in if it is negative, but for
/// those that stay: also where they run into each other then, or vanish.
pub fn grown(b: &Body, t: f64, stays: &dyn Fn(&F) -> bool) -> Res<Made> {
    let moved = offset(b, &|f| if stays(f) { 0.0 } else { t });
    if !b.closed() {
        return moved;
    }
    let cross = "the faces run into each other".to_string();
    if t > 0.0 {
        // None may have come nearer to the body than that.
        let clear = |m: &Made| apart(b, m, t, stays) && stayed(b, m, stays);
        return match moved {
            Ok(m) if clear(&m) && !flush(&m.body) && !crossed(&m.body) => Ok(m),
            m => around(b, t, stays).map_err(|_| m.err().unwrap_or(cross)),
        };
    }
    let on = crate::hollow::carried_on(b, -t);
    let walls = crate::hollow::Walls::suited(&on, -t, stays);
    let room = |m: &Body| {
        let step = (t * -1e-3).max(1e-4);
        m.faces.iter().all(|f| f.inners(4).into_iter().all(|p| walls.hollow(p - f.normal(p) * step)))
    };
    match moved {
        Ok(m) if room(&m.body) && stayed(b, &m, stays) && !flush(&m.body) && !crossed(&m.body) => Ok(m),
        // (That the open face stays shut says more than why it could not be moved.)
        m => walls.cut().map_err(|e| if e == crate::hollow::SHUT { e } else { m.err().unwrap_or(e) }),
    }
}

/// Are the faces that stay where they were? (Two on one plane that meet in a
/// point only may have gone together, though one of them was to stay.)
fn stayed(b: &Body, m: &Made, stays: &dyn Fn(&F) -> bool) -> bool {
    let fixed: HashMap<u64, &F> = b.faces.iter().filter(|f| stays(f)).map(|f| (f.id, f)).collect();
    let of: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
    let now: Vec<(&F, &&F)> = m.body.faces.iter().filter_map(|f| Some((f, fixed.get(of.get(&f.id)?)?))).collect();
    // (One that is not there any more, or goes by the name of the other.)
    let there: HashSet<u64> = now.iter().map(|x| x.1.id).collect();
    fixed.keys().all(|id| there.contains(id)) && now.iter().all(|(f, o)| f.inners(2).into_iter().all(|p| o.s.foot(p).distance(p) < 1e-4))
}

/// Does it run through itself? (An edge may have gone through a face that
/// lies opposite, where the middle of neither tells.)
fn crossed(b: &Body) -> bool {
    crate::boolean::crosses_itself(b, TOL)
}

/// Do two faces lie flush on each other, back to back? Nothing is between
/// them then: a gap that has just closed, and the body goes on through it.
fn flush(b: &Body) -> bool {
    let within = |f: &F, g: &F| {
        let at = f.inners(9).into_iter().chain(f.cos().flat_map(|c| [0.3, 0.7].map(|k| c.e.c.p(c.e.a + (c.e.b - c.e.a) * k))));
        at.into_iter().any(|p| g.bbox().grow(TOL).has(p) && g.s.sd(p).abs() < TOL && g.trim().has(g, g.s.foot(p), TOL) == crate::topo::Side::In)
    };
    b.faces.iter().enumerate().any(|(i, f)| b.faces[..i].iter().any(|g| {
        std::mem::discriminant(&f.s) == std::mem::discriminant(&g.s) && !matches!(f.s, Surf::Sheet(_)) && f.bbox().touches(&g.bbox()) && {
            let at: Vec<DVec3> = f.cos().map(|c| c.e.mid()).take(8).collect();
            f.s.same(&g.s, &at).is_some_and(|s| s != (f.flip == g.flip)) && (within(f, g) || within(g, f))
        }
    }))
}

/// Are the faces of a solid that moved by `t` that far from all that did, and
/// on that side of it? (Beside one that stays they may come nearer to it.)
fn apart(b: &Body, m: &Made, t: f64, stays: &dyn Fn(&F) -> bool) -> bool {
    use crate::topo::Side;
    let fixed: crate::hash::HashSet<u64> = b.faces.iter().filter(|f| stays(f)).map(|f| f.id).collect();
    let of: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
    let off = |p: DVec3| b.faces.iter().filter(|f| !fixed.contains(&f.id)).all(|f| f.bbox().dist(p) > t.abs() || f.nearest(p).distance(p) > t.abs() * 0.999);
    let wrong = if t > 0.0 { Side::In } else { Side::Out };
    m.body.faces.iter().filter(|f| of.get(&f.id).is_none_or(|o| !fixed.contains(o))).all(|f| f.inners(4).into_iter().all(|p| off(p) && (fixed.is_empty() || b.at(p) != wrong)))
}

/// Some faces of a solid moved out by `t`, or in if it is negative, those
/// around them reaching them there; also where edges or faces vanish on the way.
pub fn pushed(b: &Body, t: f64, faces: &dyn Fn(&F) -> bool) -> Res<Made> {
    pushed_plainly(b, t, faces).or_else(|e| pushed_by_walls(b, t, faces, e))
}

/// The same, as far as edges and faces only move, or few of them vanish.
pub fn pushed_plainly(b: &Body, t: f64, faces: &dyn Fn(&F) -> bool) -> Res<Made> {
    let stays = |f: &F| !faces(f);
    let moved = offset(b, &|f| if faces(f) { t } else { 0.0 });
    if !b.closed() {
        return moved;
    }
    let e = match moved {
        // (A narrow groove in the wall behind one is not seen by points in the
        // middle of it.)
        Ok(m) if apart(b, &m, t, &stays) && stayed(b, &m, &stays) && !through(&m, &b.faces.iter().filter(|f| faces(f)).map(|f| f.id).collect()) => return Ok(m),
        Ok(_) => "the faces run into each other".to_string(),
        Err(e) => e,
    };
    // What lies between them and where they go is taken off, or put on.
    let to = offset_faces(b, &|i| if faces(&b.faces[i]) { t } else { 0.0 }, 0.0);
    if !to.iter().any(|t| matches!(t, To::Gone))
        && let Ok(m) = leant(b, &to)
    {
        return Ok(m);
    }
    Err(e)
}

/// The same by what a wall of them takes (which takes longer). `e` is why it
/// could not be done plainly.
pub fn pushed_by_walls(b: &Body, t: f64, faces: &dyn Fn(&F) -> bool, e: String) -> Res<Made> {
    if !b.closed() {
        return Err(e);
    }
    let stays = |f: &F| !faces(f);
    // Moved right through what is behind it, a face is gone: a wall thinner
    // than that would only be opened.
    let past = if t > 0.0 { crate::topo::Side::In } else { crate::topo::Side::Out };
    if b.faces.iter().filter(|f| faces(f)).all(|f| f.inners(9).into_iter().all(|p| b.at(p + f.normal(p) * t) == past)) {
        return Err(e);
    }
    // (That goes on past their edges, and may be far from
    // what was meant: only if about as much comes or goes as they sweep.)
    let m = if t > 0.0 { around(b, t, &stays) } else { crate::hollow::Walls::pushing(b, -t, &stays).cut() }.map_err(|_| e.clone())?;
    let swept: f64 = b.faces.iter().filter(|f| faces(f)).map(|f| f.props().area().abs()).sum::<f64>() * t;
    let part = (m.body.volume() - b.volume()) / swept;
    if (0.3..3.0).contains(&part) { Ok(m) } else { Err(e) }
}

/// The same outward where it has to be found by what is around the body: in a
/// box, what is left free there.
fn around(b: &Body, t: f64, stays: &dyn Fn(&F) -> bool) -> Res<Made> {
    use crate::boolean::{Op, combine};
    let x = b.bbox().grow(t * 10.0);
    let all = crate::make::block(x.lo, x.hi);
    let free = combine(&all, b, Op::Cut)?;
    let of: HashMap<u64, u64> = free.from.iter().map(|p| (p[0], p[1])).collect();
    let mine: HashMap<u64, bool> = b.faces.iter().map(|f| (f.id, stays(f))).collect();
    let keep = |f: &F| of.get(&f.id).and_then(|o| mine.get(o)).copied().unwrap_or(true);
    let rest = crate::hollow::Walls::suited(&crate::hollow::carried_on(&free.body, t), t, &keep).cut()?;
    let mut m = combine(&all, &rest.body, Op::Cut)?;
    // Out to the box itself: nothing there ends the moved face any more. (Told
    // by what is left of its sides: the box round a curve may be far too wide.)
    let side = |f: &F| (0..3).any(|k| { let c = f.bbox(); [x.lo[k], x.hi[k]].into_iter().any(|e| (c.lo[k] - e).abs().max((c.hi[k] - e).abs()) < 1e-6) });
    let sides = |b: &Body| b.faces.iter().filter(|f| side(f)).map(|f| f.props().area().abs()).sum::<f64>();
    if sides(&rest.body) < sides(&all) * (1.0 - 1e-9) {
        return Err("a face runs past everything that ended it".into());
    }
    let via: HashMap<u64, u64> = rest.from.iter().map(|p| (p[0], p[1])).collect();
    for p in &mut m.from {
        let o = via.get(&p[1]).copied().unwrap_or(p[1]);
        p[1] = of.get(&o).copied().unwrap_or(o);
    }
    Ok(m)
}

/// A flat face moved by `t` toward the faces it goes on into smoothly (rounds
/// mostly): they end sooner then, where the new plane crosses them. That is
/// far to the side of where they ended, and not where `change` looks. `None`
/// where there is no such round, or it does not bound all that goes or comes.
pub fn level(b: &Body, i: usize, t: f64) -> Option<Made> {
    use crate::boolean::{Op, combine};
    let f = &b.faces[i];
    let uses = b.uses();
    let Surf::Plane { .. } = &f.s else { return None };
    let round = |c: &Co| {
        let u = &uses[&Arc::as_ptr(&c.e)];
        smooth(b, u, &c.e) && u.iter().all(|u| u.0 == i || !matches!(b.faces[u.0].s, Surf::Plane { .. }))
    };
    if !b.closed() || !f.cos().any(round) {
        return None;
    }
    // All there is between the old plane and the new.
    let n = f.normal(f.inner());
    let (lo, hi) = b.bbox().corners().into_iter().map(|p| f.s.uv(p)).fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, z), q| (a.min(q), z.max(q)));
    let slab = crate::make::prism(&crate::sheets::past(&f.s, lo, hi, t.abs() * 2.0), n * t);
    let part = combine(&slab, b, if t > 0.0 { Op::Cut } else { Op::Common }).ok()?;
    // The piece of it at the face: nothing else may be at the old plane.
    let at = f.inner();
    let o = part.body.solids().into_iter().find(|s| s.nearest(at).0.distance(at) < 1e-6)?;
    let flat = |g: &F, p: DVec3| matches!(g.s, Surf::Plane { .. }) && g.normal(p).cross(n).length() < 1e-9 && g.s.sd(p).abs() < 1e-7;
    let area: f64 = o.faces.iter().filter(|g| flat(g, at)).map(|g| g.props().area()).sum();
    let most = f.props().area();
    let via: HashMap<u64, u64> = part.from.iter().map(|p| (p[0], p[1])).collect();
    let sides: HashSet<u64> = slab.faces.iter().filter(|g| !flat(g, at) && !flat(g, at + n * t)).map(|g| g.id).collect();
    let free = o.faces.iter().all(|g| !via.get(&g.id).is_some_and(|o| sides.contains(o)));
    if (area - most).abs() > 1e-6 * most || !free {
        return None;
    }
    let mut m = combine(b, &o, if t > 0.0 { Op::Join } else { Op::Cut }).ok()?;
    let own: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
    for p in &mut m.from {
        if !own.contains(&p[1]) {
            p[1] = via.get(&p[1]).copied().filter(|o| own.contains(o)).unwrap_or(f.id);
        }
    }
    Some(m)
}

/// Do the faces only slide along themselves there, so that nothing changes?
pub fn unchanged(b: &Body, faces: &dyn Fn(&F) -> bool, end: &crate::math::Tr) -> bool {
    let to = b.map(end, true);
    b.faces.iter().zip(&to.faces).filter(|(f, _)| faces(f)).all(|(f, g)| f.s.same(&g.s, &f.cos().map(|c| c.e.mid()).collect::<Vec<_>>()) == Some(true))
}

/// About what comes (or goes) when faces are at another place and those around
/// them reach them there: in all, and both ways taken together. Then how far
/// they go, times how large they are; and the most that a whole pocket or
/// boss they are the walls of could come to.
pub fn swept(b: &Body, faces: &dyn Fn(&F) -> bool, end: &crate::math::Tr) -> [f64; 4] {
    let to = b.map(end, true);
    let mut out = [0.0; 4];
    for (f, g) in b.faces.iter().zip(&to.faces).filter(|(f, _)| faces(f)) {
        let t = f.tris(crate::curve::Fine { chord: 5e-3, angle: 0.15, relative: true });
        let (mut far, size) = (0.0f64, f.bbox().size());
        for q in &t.t {
            let p = q.map(|i| t.p[i as usize]);
            let c = (p[0] + p[1] + p[2]) / 3.0;
            let area = (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
            let at = g.s.foot(c);
            // How high it lies there over where it was.
            let h = (at - c).dot(g.normal(at)) / f.normal(c).dot(g.normal(at)).max(0.2);
            out[0] += h * area;
            out[1] += h.abs() * area;
            let went = end.p(c).distance(c);
            out[2] += went * area;
            far = far.max(went);
        }
        out[3] += far * size * size;
    }
    out
}

/// Is that about what came of it? (Where as much comes as goes, a hole moved
/// aside, little may be left.) Faces that mostly slide along themselves, a
/// hole made deeper, say little by themselves: `arrived` tells whether they
/// are where they should be then.
pub fn likely(swept: [f64; 4], came: f64, arrived: &dyn Fn() -> f64) -> bool {
    let [net, all, way, most] = swept;
    if if net.abs() > all * 0.3 { (0.3..3.0).contains(&(came / net)) } else { came.abs() < all * 1.5 + 1e-6 } {
        return true;
    }
    all < way * 0.35 && came.abs() > way * 0.01 && came.abs() < most && arrived() > 0.95
}

/// How much of the faces at that other place lies on the bodies made, facing
/// the same way: of the one of which there is the least, from 0 to 1.
pub fn arrived(b: &Body, faces: &dyn Fn(&F) -> bool, end: &crate::math::Tr, made: &[&Body]) -> f64 {
    let goal = b.map(end, true);
    let mut least: f64 = 1.0;
    for g in b.faces.iter().zip(&goal.faces).filter(|(f, _)| faces(f)).map(|x| x.1) {
        let t = g.tris(crate::curve::Fine { chord: 5e-3, angle: 0.15, relative: true });
        let bx = g.bbox().grow(1e-4);
        let near: Vec<&F> = made.iter().flat_map(|m| &m.faces).filter(|f| !f.bbox().meet(bx).is_empty()).collect();
        let (mut all, mut there) = (0.0, 0.0);
        for q in &t.t {
            let p = q.map(|i| t.p[i as usize]);
            let area = (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
            let c = g.s.foot((p[0] + p[1] + p[2]) / 3.0);
            all += area;
            if near.iter().any(|f| f.s.sd(c).abs() < 1e-4 && f.normal(c).dot(g.normal(c)) > 0.999 && f.trim().has(f, c, 1e-5) != crate::topo::Side::Out) {
                there += area;
            }
        }
        if all > 0.0 {
            least = least.min(there / all);
        }
    }
    least
}

/// Faces carried to another place, those around them made to reach them there.
/// Not where they run into others on the way, or out of the body.
/// `by` gives where they are after a part of the way, from 0 to 1.
pub fn placed(b: &Body, faces: &dyn Fn(&F) -> bool, by: &dyn Fn(f64) -> crate::math::Tr) -> Res<Made> {
    if unchanged(b, faces, &by(1.0)) {
        return Err("the faces only slide along themselves: nothing changes".into());
    }
    // Edges are looked for about where they were. Where the way is longer than
    // a face is wide, they follow it in steps.
    let there = |n: usize| -> Res<Made> {
        let mut at = Made { body: b.clone(), from: b.faces.iter().map(|f| [f.id, f.id]).collect(), loose: 0 };
        for i in 1..=n {
            let goal = b.map(&by(i as f64 / n as f64), true);
            let was: HashMap<u64, u64> = at.from.iter().map(|p| (p[0], p[1])).collect();
            let to: Vec<To> = at.body.faces.iter().map(|f| b.faces.iter().position(|g| was.get(&f.id) == Some(&g.id)).filter(|k| faces(&b.faces[*k])).map_or(To::Same, |k| To::Surf(goal.faces[k].s.clone()))).collect();
            let mut m = change(&at.body, &to)?;
            for p in &mut m.from {
                p[1] = was.get(&p[1]).copied().unwrap_or(p[1]);
            }
            at = m;
        }
        Ok(at)
    };
    let m = there(1).or_else(|e| there(4).or_else(|_| there(16)).map_err(|_| e))?;
    crate::boolean::sound(&m.body)?;
    // They, and those beside them.
    let mut touched: HashSet<u64> = b.faces.iter().filter(|f| faces(f)).map(|f| f.id).collect();
    for u in b.uses().values() {
        if u.iter().any(|x| faces(&b.faces[x.0])) {
            touched.extend(u.iter().map(|x| b.faces[x.0].id));
        }
    }
    let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
    let right = lies_right(b, &m, |f| touched.contains(was.get(&f.id).unwrap_or(&f.id)));
    if !right || through(&m, &touched) {
        return Err("the faces run into others on the way".into());
    }
    Ok(m)
}

/// Faces turned about where they meet the neutral plane, away from the pull.
pub fn draft(b: &Body, faces: &dyn Fn(&F) -> bool, pull: DVec3, o: DVec3, n: DVec3, angle: f64) -> Res<Made> {
    drafted(b, faces, pull, o, n, angle, 4)
}

/// The same; `steps`: how many more step walls may be put in (see `stepped`).
fn drafted(b: &Body, faces: &dyn Fn(&F) -> bool, pull: DVec3, o: DVec3, n: DVec3, angle: f64, steps: usize) -> Res<Made> {
    let pull = pull.normalize();
    let n = n.normalize();
    let mut to = vec![];
    for f in &b.faces {
        if !faces(f) {
            to.push(To::Same);
            continue;
        }
        let s = match &f.s {
            Surf::Plane { .. } => {
                let m = f.normal(f.bbox().mid());
                let h = (m - pull * m.dot(pull)).try_normalize().ok_or("a face square to the pull cannot be drafted")?;
                // Where it meets the neutral plane.
                let p = f.s.foot(f.bbox().mid());
                let q = p + planes(&[m, n], &[0.0, (o - p).dot(n)]).ok_or("a face along the neutral plane cannot be drafted")?;
                let m = h * angle.cos() + pull * angle.sin();
                Surf::plane(q, if f.flip { -m } else { m })
            }
            Surf::Cylinder { f: g, .. } | Surf::Cone { f: g, .. } if g.z.cross(pull).length() < 1e-6 && g.z.cross(n).length() < 1e-6 => {
                // The radius at the neutral plane stays.
                let h = (o - g.o).dot(g.z);
                let r = match &f.s {
                    Surf::Cone { r, k, .. } => r + k * h,
                    Surf::Cylinder { r, .. } => *r,
                    _ => return Err("this face cannot be drafted".into()),
                };
                let k = angle.tan() * if f.flip { 1.0 } else { -1.0 } * g.z.dot(pull).signum();
                if r < TOL {
                    return Err("the neutral plane does not cross a drafted face".into());
                }
                // Past the point of the cone it would open out again.
                if f.cos().any(|c| [c.from().p, c.e.mid()].iter().any(|p| r + k * (*p - o).dot(g.z) < TOL)) {
                    return Err("a round face would come to a point on the way".into());
                }
                let frame = Frame { o: g.o + g.z * h, ..*g };
                if k.abs() < 1e-12 { Surf::Cylinder { f: frame, r } } else { Surf::Cone { f: frame, r, k } }
            }
            _ => return Err("only flat faces and round ones about the pull can be drafted".into()),
        };
        to.push(To::Surf(s));
    }
    change(b, &to).or_else(|e| {
        let step = if steps > 0 { stepped(b, faces, pull, o, n, angle, steps) } else { Err(String::new()) };
        step.or_else(|_| leant(b, &to)).map_err(|_| e)
    })
}

/// A flat face drafted beside one that goes on in the same plane and stays
/// (one face split in two): they no longer meet, and a step wall goes along
/// the edge between them, square to them, as where the one that stays turns
/// square from it. The body is cut there, near the edge, on the side of the
/// face that stays; the draft is made in what is left, where the face meets
/// the cut as it would meet such a wall; and the two are put together again.
fn stepped(b: &Body, faces: &dyn Fn(&F) -> bool, pull: DVec3, o: DVec3, n: DVec3, angle: f64, steps: usize) -> Res<Made> {
    use crate::boolean::{Op, combine};
    let uses = b.uses();
    let size = b.bbox().size().max(1e-3);
    // A straight edge between a flat face drafted and one beside it that stays.
    let twin = b.faces.iter().enumerate().filter(|(_, f)| faces(f) && matches!(f.s, Surf::Plane { .. })).find_map(|(i, f)| {
        f.cos().find_map(|c| {
            let u = uses.get(&Arc::as_ptr(&c.e))?;
            let [x, y] = u[..] else { return None };
            let j = if x.0 == i { y.0 } else { x.0 };
            let g = &b.faces[j];
            (j != i && !faces(g) && matches!(c.e.c, Curve::Line { .. }) && matches!(g.s, Surf::Plane { .. }) && smooth(b, u, &c.e)).then(|| (c.e.clone(), i, j))
        })
    });
    let (e, i, j) = twin.ok_or("no face beside one drafted goes on in its plane")?;
    let (p0, p1) = (e.v[0].p, e.v[1].p);
    let nf = b.faces[i].normal(e.mid());
    let t = (p1 - p0).try_normalize().ok_or("the edge is too short")?;
    // Into the face that stays.
    let g = &b.faces[j];
    let into = |d: DVec3| [1e-5, 1e-4, 1e-3].iter().any(|k| g.trim().has(g, e.mid() + d * (k * size), 1e-9) == crate::topo::Side::In);
    let (t, across) = if into(nf.cross(t)) { (t, nf.cross(t)) } else if into(-nf.cross(t)) { (-t, -nf.cross(t)) } else { return Err("the face that stays is not beside the edge".into()) };
    // As far as the faces go, and more.
    let tan = angle.tan().abs();
    let far = b.faces.iter().filter(|f| faces(f)).flat_map(|f| f.cos().map(|c| c.from().p)).map(|p| (p - o).dot(n.normalize()).abs()).fold(0.0, f64::max);
    let h = (far * tan * 2.0).max(1e-4 * size) + 1e-3;
    let along = (p1 - p0).dot(t);
    let (lo, hi) = (along.min(0.0), along.max(0.0));
    let m = glam::DMat3::from_cols(t, across, nf);
    let tool = crate::make::block(DVec3::new(lo - h, 0.0, -h), DVec3::new(hi + h, 2.0 * h, h)).map(&Tr { m, s: 1.0, t: p0 }, false);
    let rest = combine(b, &tool, Op::Cut)?;
    let near = combine(b, &tool, Op::Common)?;
    let by_id: HashMap<u64, &F> = b.faces.iter().map(|f| (f.id, f)).collect();
    let of_rest: HashMap<u64, u64> = rest.from.iter().map(|p| (p[0], p[1])).collect();
    let was = |f: &F| of_rest.get(&f.id).and_then(|o| by_id.get(o)).copied();
    let made = drafted(&rest.body, &|f| was(f).is_some_and(|x| faces(x)), pull, o, n, angle, steps - 1)?;
    let whole = combine(&made.body, &near.body, Op::Join)?;
    // Each face of the result, by the face of the body it came from.
    let of_made: HashMap<u64, u64> = made.from.iter().map(|p| (p[0], p[1])).collect();
    let of_near: HashMap<u64, u64> = near.from.iter().map(|p| (p[0], p[1])).collect();
    let back = |id: u64| of_made.get(&id).and_then(|x| of_rest.get(x)).or_else(|| of_near.get(&id)).copied().filter(|x| by_id.contains_key(x));
    let origin: HashMap<u64, Option<u64>> = whole.from.iter().map(|p| (p[0], back(p[1]))).collect();
    // Pieces of one face, cut apart above, are one again; so are those of the
    // wall.
    let (body, from) = crate::clean::clean_if(&whole.body, &|x, y| origin.get(&x.id).copied().flatten() == origin.get(&y.id).copied().flatten());
    crate::boolean::sound(&body)?;
    let from = from.iter().filter_map(|p| Some([p[0], origin.get(&p[1]).copied().flatten()?])).collect();
    Ok(Made { body, from, loose: 0 })
}

/// The same where edges vanish or faces run into each other on the way: what
/// lies between the faces and where they go is taken off, or put on.
pub fn leant(b: &Body, to: &[To]) -> Res<Made> {
    use crate::boolean::{Op, combine};
    use crate::hollow::Walls;
    if !b.closed() {
        return Err("only a solid".into());
    }
    let new: Vec<Surf> = b.faces.iter().zip(to).map(|(f, t)| if let To::Surf(s) = t { s.clone() } else { f.s.clone() }).collect();
    let by: HashMap<u64, usize> = b.faces.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
    // How far each goes in, and out.
    let mut most = [0f64; 2];
    for (f, s) in b.faces.iter().zip(&new) {
        for p in f.cos().flat_map(|c| [c.from().p, c.e.mid()]).chain(f.inners(4)) {
            let d = if f.flip { s.sd(p) } else { -s.sd(p) };
            most = [most[0].max(-d), most[1].max(d)];
        }
    }
    let same = |i: usize| matches!(to[i], To::Same);
    // As much must have come and gone as the faces sweep on their way, but
    // for what happens at their edges. What will come and go is known
    // before: what is taken off of the body where they go in, what is put on
    // beyond it where they go out. Far from what they sweep, the faces must
    // be running over each other, and all the cutting below is for nothing.
    let fine = crate::curve::Fine { chord: 1e-3, angle: 0.15, relative: true };
    // (Where each piece of them is, which way is out, how far it goes that
    // way and how large it is.)
    let steps: Vec<(DVec3, DVec3, f64, f64)> = b.faces.iter().enumerate().filter(|x| !same(x.0)).flat_map(|(i, f)| {
        let t = f.tris(fine);
        let s = &new[i];
        t.t.iter().map(|q| {
            let p = q.map(|i| t.p[i as usize]);
            let m = (p[0] + p[1] + p[2]) / 3.0;
            (m, f.normal(m), if f.flip { s.sd(m) } else { -s.sd(m) }, (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5)
        }).collect::<Vec<_>>()
    }).collect();
    // (A round face moved aside goes in on one side and out on the other: its
    // edges and a few points of it may all be on the one. A little more than
    // those told is not worth other walls.)
    let all = steps.iter().fold([0f64; 2], |m, (_, _, d, _)| [m[0].max(-d), m[1].max(*d)]);
    for (m, a) in most.iter_mut().zip(all) {
        if a > *m * 1.5 {
            *m = a;
        }
    }
    let (want, swept) = steps.iter().fold((0.0, 0.0), |(w, s), (_, _, d, a)| (w + d * a, s + d.abs() * a));
    const K: usize = 5;
    // (Some hundreds of them tell it well enough: each asks where five points
    // are, which takes long in a body of splines.)
    let some: Vec<(DVec3, DVec3, f64, f64)> = steps.iter().step_by(steps.len() / 600 + 1).copied().collect();
    let (want_some, swept_some) = some.iter().fold((0.0, 0.0), |(w, s), (_, _, d, a)| (w + d * a, s + d.abs() * a));
    let real: Vec<f64> = crate::many::spread(&some, |(m, n, d, a)| {
        let inside = (0..K).filter(|j| b.at(*m + *n * (*d * (*j as f64 + 0.5) / K as f64)) != crate::topo::Side::Out).count() as f64 / K as f64;
        d * a * if *d < 0.0 { inside } else { 1.0 - inside }
    });
    let comes: f64 = real.iter().sum();
    // How much of the way out was full already. (Where the way in was empty the
    // faces lean through the wall behind them: that is not made up for.)
    let scale = if swept_some > 0.0 { swept / swept_some } else { 1.0 };
    let already: f64 = some.iter().zip(&real).filter(|(s, _)| s.2 > 0.0).map(|(s, r)| (s.2 * s.3 - r).abs() * scale).sum();
    // And the wedges along the edges where a face beside leans: they come or
    // go besides what is over the faces themselves.
    let uses = b.uses();
    let wedges: f64 = uses.values().filter_map(|u| {
        let [x, y] = u[..] else { return None };
        let (i, j) = if same(x.0) { (y.0, x.0) } else { (x.0, y.0) };
        if same(i) || !same(j) {
            return None;
        }
        let f = &b.faces[i];
        let e = &f.loops[if i == x.0 { x.1 } else { y.1 }][if i == x.0 { x.2 } else { y.2 }].e;
        let p = e.mid();
        let (n, m) = (f.normal(p), b.faces[j].normal(p));
        let slant = (n.dot(m) / n.cross(m).length().max(1e-9)).abs().min(5.0);
        Some(0.5 * new[i].sd(p).powi(2) * e.length() * slant)
    }).sum::<f64>().min(swept);
    // Nor where they go much farther than they are large (a small face about
    // a plane far away): what they come through on the way is not known then.
    let large = b.faces.iter().enumerate().filter(|x| !same(x.0)).map(|(_, f)| f.tight_bbox().size()).fold(0.0, f64::max);
    if most[0].max(most[1]) > large * 2.0 {
        return Err("the faces go too far for their size".into());
    }
    if (comes - want_some).abs() > swept_some * 0.3 {
        return Err("the faces sweep over each other".into());
    }
    // What comes, and what goes, each with the faces its own are from.
    type Part = (Op, Body, HashMap<u64, u64>);
    // (All around the body: the body turned inside out, in a block.)
    let x = b.bbox().grow(most[1] * 10.0 + 1.0);
    let turned: Vec<F> = b.faces.iter().map(|f| f.turned()).collect();
    let was: HashMap<u64, usize> = turned.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
    let free = Body::new(crate::make::block(x.lo, x.hi).faces.into_iter().chain(turned).collect());
    let ends = free.faces.iter().map(|f| was.get(&f.id).map_or_else(|| f.s.clone(), |i| new[*i].clone())).collect();
    let mut comes = Walls::between(&free, ends, most[1], &|f| was.get(&f.id).is_none_or(|i| same(*i)));
    let mut goes = Walls::between(b, new.clone(), most[0], &|f| same(by[&f.id]));
    let mut parts = |soon: bool| -> Res<Vec<Part>> {
        let mut parts: Vec<Part> = vec![];
        // (Less than that is only how the faces were measured.)
        if most[1] > 1e-5 {
            let more = comes.taken(soon)?;
            let via = more.from.iter().filter_map(|p| Some((p[0], b.faces[*was.get(&p[1])?].id))).collect();
            parts.push((Op::Join, more.body, via));
        }
        if most[0] > 1e-5 {
            let less = goes.taken(soon)?;
            parts.push((Op::Cut, less.body, less.from.iter().map(|p| (p[0], p[1])).collect()));
        }
        Ok(parts)
    };
    // (Either first: where they touch, one way may leave a face of no width
    // that the other does not.)
    let put = |parts: &[Part]| -> Res<Made> {
        let mut at = Made { body: b.clone(), from: vec![], loose: 0 };
        let mut origin: HashMap<u64, u64> = b.faces.iter().map(|f| (f.id, f.id)).collect();
        for (op, part, via) in parts {
            at = combine(&at.body, part, *op)?;
            for p in &at.from {
                let o = via.get(&p[1]).copied().unwrap_or(p[1]);
                if let Some(x) = origin.get(&o).copied() {
                    origin.insert(p[0], x);
                }
            }
        }
        at.from = at.body.faces.iter().filter_map(|f| origin.get(&f.id).map(|o| [f.id, *o])).collect();
        Ok(at)
    };
    let steps = &steps;
    let right = |at: Made| -> Res<Made> {
        // Past their edges they may go on over faces that vanish under them: more
        // is then put on where they go out, or taken off where they go in, but
        // not more again than they sweep that way.
        let out: f64 = steps.iter().filter(|s| s.2 > 0.0).map(|s| s.2 * s.3).sum();
        let extra = at.body.volume() - b.volume() - want;
        // (What was there already does not come: a face may grow over a boss
        // beside it.)
        let (there, gone) = (already + wedges, wedges);
        if extra > out * 1.5 + swept * 0.1 + gone * 1.3 || extra < -(swept - out) * 1.5 - swept * 0.1 - there * 1.3 {
            return Err("the faces sweep over each other".into());
        }
        // And the body is bounded anew only between a face and where it goes
        // (or the surface it goes to, past its edges and near them): a wall cut
        // wrongly bounds it elsewhere, the more so where little is changed by it.
        let reach = most[0].max(most[1]) * 4.0 + 1e-6;
        let boxes: Vec<(usize, Bbox)> = (0..b.faces.len()).filter(|i| !same(*i)).map(|i| (i, b.faces[i].bbox().grow(reach))).collect();
        let between = |p: DVec3| boxes.iter().any(|(i, x)| x.has(p) && {
            let (u, v) = (b.faces[*i].s.sd(p), new[*i].sd(p));
            u * v <= 0.0 || u.abs() < 1e-6 || v.abs() < 1e-6
        });
        let stray = crate::many::spread(&at.body.faces, |g| g.inners(3).into_iter().any(|q| b.at(q) != crate::topo::Side::On && !between(q)));
        if stray.into_iter().any(|x| x) {
            return Err("the faces sweep over each other".into());
        }
        Ok(at)
    };
    let mut why = None;
    for soon in [true, false] {
        let mut parts = parts(soon)?;
        for _ in 0..parts.len() {
            match put(&parts).and_then(right) {
                Ok(m) => return Ok(m),
                Err(e) => why = why.or(Some(e)),
            }
            parts.reverse();
        }
    }
    Err(why.unwrap_or_default())
}
