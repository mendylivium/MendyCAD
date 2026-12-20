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
use std::collections::{HashMap, HashSet};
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
    for i in 0..40 {
        let mut rows: Vec<(DVec3, f64)> = near.iter_mut().map(|s| s.sd(x)).map(|(d, n)| (n, -d)).collect();
        if let Some((o, n)) = cut {
            rows.push((n * 10.0, (o - x).dot(n) * 10.0));
        }
        rows.extend(DVec3::AXES.map(|a| (a * HOLD, (p - x).dot(a) * HOLD)));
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
    // How the faces that go may close up, the likely first.
    for choice in 0..if gone.iter().any(|g| *g) { 4 } else { 1 } {
        let made = plan(b, to, &gone, choice).and_then(|p| build(b, to, p));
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

fn plan(b: &Body, to: &[To], gone: &[bool], choice: usize) -> Res<Plan> {
    let uses = b.uses();
    let verts = b.verts();
    let vi: HashMap<*const Vert, usize> = verts.iter().enumerate().map(|(i, v)| (Arc::as_ptr(v), i)).collect();
    let mut sets = Sets((0..verts.len()).collect());
    let mut p = Plan { to: vec![], lines: vec![], of: HashMap::new(), class: HashMap::new(), without: HashSet::new() };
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
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in (0..b.faces.len()).filter(|i| gone[*i]) {
        groups.entry(group.get(i)).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort();
    for g in &groups {
        // Whole loops of the faces that stay: holes and bosses, which close.
        let mut whole: Vec<(usize, usize)> = vec![];
        let mut part = false;
        let mut around: HashSet<usize> = HashSet::new();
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
            _ => return Err("an edge has more than two faces".into()),
        };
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
    for i in g {
        let f = &b.faces[*i];
        // Its edges in runs, by what is across them.
        let mut sides: Vec<Side> = vec![];
        for l in &f.loops {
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
    let mut faces: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut guess: HashMap<usize, Vec<(DVec3, DVec3)>> = HashMap::new();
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
    let mut at: HashMap<usize, V> = HashMap::new();
    let mut ends: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, l) in p.lines.iter().enumerate() {
        l.v.iter().for_each(|v| ends.entry(*v).or_default().push(i));
    }
    let old: HashMap<usize, Vec<V>> = {
        let mut m: HashMap<usize, Vec<V>> = HashMap::new();
        for v in b.verts() {
            m.entry(p.class[&Arc::as_ptr(&v)]).or_default().push(v);
        }
        m
    };
    let changed = |i: usize| !matches!(to[i], To::Same);
    // Where a corner came apart: the ends of the lines there, and the new
    // edges between them on each face.
    let mut tips: HashMap<(usize, usize), V> = HashMap::new();
    let mut corners: HashMap<(usize, usize), Vec<E>> = HashMap::new();
    for (k, ls) in &ends {
        let fs = &faces[k];
        let was = &old[k];
        if was.len() == 1 && !fs.iter().any(|f| changed(*f) || surf(*f).sd(was[0].p).abs() > 1e-7) {
            at.insert(*k, was[0].clone());
            continue;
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
    let mut edges: Vec<E> = vec![];
    for (i, l) in p.lines.iter().enumerate() {
        let (v0, v1) = (tip(i, 0), tip(i, 1));
        let same = !changed(l.f[0]) && !changed(l.f[1]) && Arc::ptr_eq(&v0, &l.guide.v[0]) && Arc::ptr_eq(&v1, &l.guide.v[1]);
        if same && b.uses()[&Arc::as_ptr(&l.guide)].iter().all(|u| l.f.contains(&u.0)) {
            edges.push(l.guide.clone());
            continue;
        }
        let even = along(l);
        edges.push(drawn(l, surf(l.f[0]), surf(l.f[1]), &v0, &v1, &|p| even.then(|| across(l, p)), &|q| goes(&l.f, q), rides[i].as_ref(), size)?);
    }
    // The faces.
    let mut out = vec![];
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
            let n = face(s.clone(), f.flip, loops);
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
    if body.faces.iter().any(|f| entangled(f)) {
        return Err("!the edges of a face run into each other".into());
    }
    Ok(Made { body, from, loose: 0 })
}

/// Do the edges of a face go through each other anywhere but at their ends?
fn entangled(f: &F) -> bool {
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
    let mut met: HashMap<[usize; 3], Option<V>> = HashMap::new();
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
        return traced(full, q, &find, true, s, t, v0, v0);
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
    let e = traced(ts, q, &find, false, s, t, v0, v1)?;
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
fn traced(mut ts: Vec<f64>, mut q: Vec<DVec3>, find: &dyn Fn(f64) -> Option<DVec3>, closed: bool, s: &Surf, t: &Surf, v0: &V, v1: &V) -> Res<E> {
    let lost = || "!two faces do not meet any more".to_string();
    let end = if closed { End::Periodic } else { End::NotAKnot };
    // No closer than the surfaces come to each other.
    let off = |p: DVec3| s.sd(p).abs().max(t.sd(p).abs());
    let near = q.iter().map(|p| off(*p) * 1.5).fold(3e-7, f64::max);
    let near = if near > 1e-6 { near.max(1e-5) } else { near };
    loop {
        let c = Spline::hermite(&ts, &q, &slopes(&ts, &q, end).ok_or_else(lost)?);
        let mut more = vec![];
        for w in ts.windows(2) {
            let m = 0.5 * (w[0] + w[1]);
            let p = c.eval(m)[0];
            if off(p) > near {
                more.push((m, find(m).ok_or_else(lost)?));
            }
        }
        if more.is_empty() || ts.len() > 400 {
            return Ok(edge(Curve::Spline(c), ts[0], *ts.last().unwrap(), v0.clone(), v1.clone()));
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
        let clear = |m: &Made| {
            let fixed: std::collections::HashSet<u64> = b.faces.iter().filter(|f| stays(f)).map(|f| f.id).collect();
            let of: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
            m.body.faces.iter().filter(|f| of.get(&f.id).is_none_or(|o| !fixed.contains(o))).all(|f| f.inners(4).into_iter().all(|p| b.nearest(p).0.distance(p) > t * 0.999))
        };
        return match moved {
            Ok(m) if clear(&m) => Ok(m),
            m => around(b, t, stays).map_err(|_| m.err().unwrap_or(cross)),
        };
    }
    let walls = crate::hollow::Walls::new(b, -t, stays);
    let room = |m: &Body| {
        let step = (t * -1e-3).max(1e-4);
        m.faces.iter().all(|f| f.inners(4).into_iter().all(|p| walls.hollow(p - f.normal(p) * step)))
    };
    match moved {
        Ok(m) if room(&m.body) => Ok(m),
        m => walls.cut().map_err(|e| m.err().unwrap_or(e)),
    }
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
    let rest = crate::hollow::Walls::new(&free.body, t, &keep).cut()?;
    let mut m = combine(&all, &rest.body, Op::Cut)?;
    let via: HashMap<u64, u64> = rest.from.iter().map(|p| (p[0], p[1])).collect();
    for p in &mut m.from {
        let o = via.get(&p[1]).copied().unwrap_or(p[1]);
        p[1] = of.get(&o).copied().unwrap_or(o);
    }
    Ok(m)
}

/// Faces turned about where they meet the neutral plane, away from the pull.
pub fn draft(b: &Body, faces: &dyn Fn(&F) -> bool, pull: DVec3, o: DVec3, n: DVec3, angle: f64) -> Res<Made> {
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
                let frame = Frame { o: g.o + g.z * h, ..*g };
                if k.abs() < 1e-12 { Surf::Cylinder { f: frame, r } } else { Surf::Cone { f: frame, r, k } }
            }
            _ => return Err("only flat faces and round ones about the pull can be drafted".into()),
        };
        to.push(To::Surf(s));
    }
    change(b, &to).or_else(|e| leant(b, &to).map_err(|_| e))
}

/// The same where edges vanish or faces run into each other on the way: what
/// lies between the faces and where they go is taken off, or put on.
fn leant(b: &Body, to: &[To]) -> Res<Made> {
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
    let mut at = Made { body: b.clone(), from: b.faces.iter().map(|f| [f.id, f.id]).collect(), loose: 0 };
    let mut origin: HashMap<u64, u64> = b.faces.iter().map(|f| (f.id, f.id)).collect();
    let mut next = |m: Made, via: &HashMap<u64, u64>| -> Made {
        for p in &m.from {
            let o = via.get(&p[1]).copied().unwrap_or(p[1]);
            if let Some(x) = origin.get(&o).copied() {
                origin.insert(p[0], x);
            }
        }
        m
    };
    if most[1] > 1e-7 {
        let x = b.bbox().grow(most[1] * 10.0 + 1.0);
        let all = crate::make::block(x.lo, x.hi);
        let free = combine(&all, b, Op::Cut)?;
        let of: HashMap<u64, u64> = free.from.iter().map(|p| (p[0], p[1])).collect();
        let was = |f: &F| of.get(&f.id).and_then(|o| by.get(o)).copied();
        let ends = free.body.faces.iter().map(|f| was(f).map_or_else(|| f.s.clone(), |i| new[i].clone())).collect();
        let rest = Walls::between(&free.body, ends, most[1], &|f| was(f).is_none_or(same)).cut()?;
        let via: HashMap<u64, u64> = rest.from.iter().map(|p| (p[0], of.get(&p[1]).copied().unwrap_or(p[1]))).collect();
        at = next(combine(&all, &rest.body, Op::Cut)?, &via);
    }
    if most[0] > 1e-7 {
        let rest = Walls::between(b, new.clone(), most[0], &|f| same(by[&f.id])).cut()?;
        let via: HashMap<u64, u64> = rest.from.iter().map(|p| (p[0], p[1])).collect();
        let off = combine(b, &rest.body, Op::Cut)?;
        let via: HashMap<u64, u64> = off.from.iter().map(|p| (p[0], via.get(&p[1]).copied().unwrap_or(p[1]))).collect();
        at = next(combine(&at.body, &off.body, Op::Cut)?, &via);
    }
    at.from = at.body.faces.iter().filter_map(|f| origin.get(&f.id).map(|o| [f.id, *o])).collect();
    // As much must have come and gone as the faces sweep on their way, but
    // for what happens at their edges.
    let fine = crate::curve::Fine { chord: 1e-3, angle: 0.15, relative: true };
    let (mut want, mut swept) = (0.0, 0.0);
    for (i, f) in b.faces.iter().enumerate().filter(|x| !same(x.0)) {
        let t = f.tris(fine);
        for q in &t.t {
            let p = q.map(|i| t.p[i as usize]);
            let m = (p[0] + p[1] + p[2]) / 3.0;
            let d = if f.flip { new[i].sd(m) } else { -new[i].sd(m) } * (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
            (want, swept) = (want + d, swept + d.abs());
        }
    }
    if (at.body.volume() - b.volume() - want).abs() > swept * 0.1 {
        return Err("the faces sweep over each other".into());
    }
    Ok(at)
}
