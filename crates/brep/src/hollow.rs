//! What is left to hollow out within walls, where moving the faces alone will
//! not do: walls that run into each other, ribs no thicker than two of them,
//! faces that vanish. The moved surfaces are cut where they go through each
//! other, and of the pieces those are kept with the hollow on one side of
//! them only.

use crate::boolean::{Made, broken_in, sound};
use crate::curve::Curve;
use crate::isect;
use crate::make::Res;
use crate::math::*;
use crate::nurbs::{End, Spline, slopes};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DVec2, DVec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A body with walls of one thickness within, but for its open faces.
pub struct Walls<'a> {
    b: &'a Body,
    t: f64,
    open: Vec<bool>,
    /// Where each wall ends, if not at one depth everywhere: then `t` is the
    /// greatest.
    to: Option<Vec<Surf>>,
    /// The face across each edge, and the box each wall lies in.
    uses: Uses,
    boxes: Vec<Bbox>,
}

impl<'a> Walls<'a> {
    pub fn new(b: &'a Body, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        Walls { b, t, open: b.faces.iter().map(open).collect(), to: None, uses: b.uses(), boxes: b.faces.iter().map(|f| f.bbox().grow(t * 6.0)).collect() }
    }
    /// Walls between the faces and the surfaces they are to have; those that
    /// keep theirs are open. `t`: how far apart they come at the most.
    pub fn between(b: &'a Body, to: Vec<Surf>, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        Walls { to: Some(to), ..Walls::new(b, t, open) }
    }
    /// How far past its wall, seen from the face.
    fn deep(&self, i: usize, p: DVec3) -> f64 {
        let f = &self.b.faces[i];
        match &self.to {
            None => self.under(f, p) - self.t,
            Some(to) => if f.flip { to[i].sd(p) } else { -to[i].sd(p) },
        }
    }
    /// How far under a face, or its surface where that goes on past it.
    fn under(&self, f: &F, p: DVec3) -> f64 {
        if f.flip { f.s.sd(p) } else { -f.s.sd(p) }
    }
    /// Is a point of the body in the wall of one of its faces?
    fn wall(&self, i: usize, p: DVec3) -> bool {
        let f = &self.b.faces[i];
        let d = self.under(f, p);
        if d < -TOL || self.deep(i, p) >= 0.0 {
            return false;
        }
        let q = f.s.foot(p);
        let on = f.trim().has(f, q, TOL) != Side::Out;
        // The edges it is nearest to and those beside them, and what is across
        // each: where the body is cut in there, both walls go on until they
        // meet. (An open face goes on straight, as far as the wall.)
        let far: Vec<Vec<f64>> = f.loops.iter().map(|l| l.iter().map(|c| c.e.near(q).1).collect()).collect();
        let least = far.iter().flatten().copied().fold(f64::INFINITY, f64::min);
        let mut on_past = false;
        for (l, far) in f.loops.iter().zip(&far) {
            let n = l.len();
            let near = |k: usize| far[k] <= least + 1e-7;
            // Of each such edge: is the foot past it, and is the point then
            // out of the wall?
            let of = |k: usize| -> Option<(bool, bool)> {
                if !near(k) && !near((k + 1) % n) && !near((k + n - 1) % n) {
                    return None;
                }
                let c = &l[k];
                let g = self.uses[&Arc::as_ptr(&c.e)].iter().map(|u| u.0).find(|g| *g != i)?;
                let t = c.e.nearest(q);
                let at = c.e.c.p(t);
                if self.b.faces[g].normal(at).dot(f.normal(at).cross(c.dir(t))) < 1e-3 || at.distance(p) > self.t * 6.0 {
                    return None;
                }
                let e = self.under(&self.b.faces[g], p);
                // (In the face it is past none, but the point may lie behind
                // an open face all the same.)
                let past = self.under(&self.b.faces[g], q) > TOL;
                Some((past, past != on && if self.open[g] { e >= TOL } else { !on && self.deep(g, p) >= 0.0 }))
            };
            let all: Vec<_> = (0..n).map(of).collect();
            for k in 0..n {
                let Some((past, out)) = all[k] else { continue };
                if out {
                    // Where the face comes to a corner inwards it takes both.
                    let held = [(k, (k + 1) % n), ((k + n - 1) % n, k)].into_iter().any(|(x, y)| {
                        let v = l[y].from().p;
                        let turn = |c: &Co, end: bool| c.dir(if c.fwd == end { c.e.b } else { c.e.a });
                        let inward = turn(&l[x], true).cross(turn(&l[y], false)).dot(f.normal(v)) < -1e-3;
                        n > 1 && inward && all[if x == k { y } else { x }].is_some_and(|o| !o.1)
                    });
                    if !held {
                        return false;
                    }
                }
                on_past |= near(k) && past != on;
            }
        }
        on || on_past
    }
    /// Is a point in what is hollowed out?
    pub fn hollow(&self, p: DVec3) -> bool {
        self.free(p) && self.b.at(p) == Side::In
    }
    /// Is it in no wall?
    pub fn free(&self, p: DVec3) -> bool {
        (0..self.open.len()).all(|i| self.open[i] || !self.boxes[i].has(p) || !self.wall(i, p))
    }

    /// The hollow itself.
    pub fn cut(&self) -> Res<Made> {
        // Past the faces as far as walls go as a rule; then as far as the
        // body does, which costs more.
        let mut best: Option<(f64, Made)> = None;
        let mut why = None;
        for past in [self.t * 4.37, (self.b.bbox().size() * 1.03).max(self.t * 9.0)] {
            match self.cut_by(past) {
                Ok((odd, m)) if odd < 0.001 => return Ok(m),
                Ok(x) => best = [best, Some(x)].into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0)),
                Err(e) => why = why.or(Some(e)),
            }
        }
        match best {
            Some((odd, m)) if odd < 0.1 => Ok(m),
            Some(_) => Err("the walls run into each other in a way that cannot be told apart".into()),
            None => Err(why.unwrap_or_default()),
        }
    }
    /// And how much of it speaks against it.
    fn cut_by(&self, past: f64) -> Res<(f64, Made)> {
        let (patches, of) = self.patches(past)?;
        let seams = self.seams(&patches, &of);
        let soup = Body::new(patches);
        let mut why = None;
        for tol in [5e-6, 2e-5, 1e-6] {
            let x = broken_in(&soup, &soup, tol, None, &seams);
            let mut seen: HashSet<Vec<*const Edg>> = HashSet::new();
            let mut pieces = vec![];
            for (p, src) in &x.parts[0] {
                let Some(group) = of.get(&src.id) else { continue };
                let mut rim: Vec<_> = p.cos().map(|c| Arc::as_ptr(&c.e)).collect();
                rim.sort();
                if seen.insert(rim) {
                    pieces.push((p, group));
                }
            }
            // The rooms the pieces part space into: each is hollow or it is
            // not, as most of the points along its walls say.
            let rooms = rooms(&pieces.iter().map(|p| p.0).collect::<Vec<_>>(), self.t * 0.02);
            let mut votes = vec![0.0; rooms.len()];
            let mut asked = votes.clone();
            let step = (self.t * 1e-3).max(1e-4);
            for (i, (p, _)) in pieces.iter().enumerate() {
                let at = p.inners(3);
                let w = p.props().area().abs() / at.len() as f64;
                for q in at {
                    let n = p.normal(q) * step;
                    for (side, q) in [q - n, q + n].into_iter().enumerate() {
                        votes[rooms[2 * i + side]] += if self.hollow(q) { w } else { -w };
                        asked[rooms[2 * i + side]] += w;
                    }
                }
            }
            // Were a room of two minds, something is not parted that should be.
            let odd: f64 = votes.iter().zip(&asked).map(|(v, a): (&f64, &f64)| (a - v.abs()) * 0.5).sum();
            let hollow: f64 = votes.iter().zip(&asked).map(|(v, a)| (a + v) * 0.5).sum();
            let mut m = Made::default();
            for (i, (p, group)) in pieces.iter().enumerate() {
                let [under, over] = [0, 1].map(|s| votes[rooms[2 * i + s]] > 0.0);
                if under == over {
                    continue;
                }
                let f = if under { (*p).clone() } else { p.turned() };
                // Of the faces on that surface, the one it is the wall of.
                let best = p.inners(1).first().copied().unwrap_or(DVec3::ZERO);
                let from = group.iter().min_by(|a, b| { let d = |i: usize| self.b.faces[i].nearest(best).distance(best); d(**a).total_cmp(&d(**b)) }).unwrap();
                m.from.push([f.id, self.b.faces[*from].id]);
                m.body.faces.push(f);
            }
            if m.body.faces.is_empty() {
                return Err("there is nothing left to hollow out between walls so thick".into());
            }
            match sound(&m.body) {
                Ok(()) => {
                    let (body, new) = crate::clean::clean(&m.body);
                    let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
                    let mut from: Vec<[u64; 2]> = new.iter().filter_map(|p| was.get(&p[1]).map(|o| [p[0], *o])).collect();
                    from.extend(m.from.iter().copied());
                    return Ok((odd / hollow.max(1e-12), Made { body, from, loose: 0 }));
                }
                Err(e) => {
                    why = why.or(Some(e));
                }
            }
        }
        Err(why.unwrap_or_default())
    }

    /// The surfaces that may bound it, each once and well past its faces; and
    /// which faces each is of.
    fn patches(&self, past: f64) -> Res<(Vec<F>, HashMap<u64, Vec<usize>>)> {
        let mut all: Vec<(Surf, Vec<usize>)> = vec![];
        for (i, f) in self.b.faces.iter().enumerate() {
            // (One that curls up within its wall leaves nothing. A wall may
            // end on both sides of its face: then that bounds it as well.)
            let its = match &self.to {
                _ if self.open[i] => vec![f.s.clone()],
                None => f.s.offset(if f.flip { self.t } else { -self.t }).into_iter().collect(),
                Some(to) => vec![to[i].clone(), f.s.clone()],
            };
            for s in its {
                let at: Vec<DVec3> = f.trim().rounds.iter().flat_map(|r| &r.pts).step_by(3).map(|p| s.foot(p.p)).take(12).collect();
                match all.iter_mut().find(|x| !matches!(s, Surf::Sheet(_)) && x.0.same(&s, &at).is_some()) {
                    Some(x) => x.1.push(i),
                    None => all.push((s, vec![i])),
                }
            }
        }
        // Beside an open face that goes on smoothly the wall ends square.
        for e in self.b.edges() {
            let [x, y] = self.uses[&Arc::as_ptr(&e)][..] else { continue };
            let (x, y) = if self.open[y.0] { (x.0, y.0) } else { (y.0, x.0) };
            let p = e.mid();
            let n = self.b.faces[x].normal(p);
            if self.open[x] || !self.open[y] || n.cross(self.b.faces[y].normal(p)).length() > 2e-3 {
                continue;
            }
            match &e.c {
                Curve::Line { d, .. } => all.push((Surf::plane(p, n.cross(*d)), vec![x])),
                Curve::Circle { f, r } if f.z.cross(n).length() < 1e-6 => all.push((Surf::Cylinder { f: *f, r: *r }, vec![x])),
                _ => {}
            }
        }
        let mut out = vec![];
        let mut of = HashMap::new();
        for (s, g) in all {
            let pts = || g.iter().flat_map(|i| &self.b.faces[*i].trim().rounds).flat_map(|r| &r.pts).map(|p| s.uv(p.p));
            let (mut lo, mut hi) = pts().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(q), b.max(q)));
            if !(hi - lo).is_finite() && !matches!(s, Surf::Sphere { .. } | Surf::Torus { .. } | Surf::Sheet(_)) {
                return Err("a face has no end".into());
            }
            let f = match &s {
                Surf::Plane { .. } => crate::sheets::patch(&s, false, lo - past, hi + past),
                Surf::Cylinder { .. } => crate::sheets::patch(&s, false, DVec2::new(0.0, lo.y - past), DVec2::new(TAU, hi.y + past)),
                Surf::Cone { r, k, .. } => {
                    (lo.y, hi.y) = (lo.y - past, hi.y + past);
                    let tip = -r / k;
                    if *k > 0.0 { lo.y = lo.y.max(tip) } else { hi.y = hi.y.min(tip) }
                    crate::sheets::patch(&s, false, DVec2::new(0.0, lo.y), DVec2::new(TAU, hi.y))
                }
                Surf::Sphere { .. } | Surf::Torus { .. } => face(s.clone(), false, vec![]),
                Surf::Sheet(_) => {
                    let s = s.longer(past);
                    let Surf::Sheet(x) = &s else { unreachable!() };
                    let [u, v] = x.range();
                    crate::sheets::patch(&s, false, DVec2::new(u.0, v.0), DVec2::new(u.1, v.1))
                }
            };
            of.insert(f.id, g);
            out.push(f);
        }
        Ok((out, of))
    }

    /// Where the surfaces go through each other, and where they only touch, as
    /// they do beside a round.
    fn seams(&self, patches: &[F], of: &HashMap<u64, Vec<usize>>) -> Vec<E> {
        let mut out = vec![];
        let mut put = |c: Curve, a: f64, b: f64| {
            let v = vert(c.p(a));
            let w = if c.p(b).distance(v.p) < 1e-7 { v.clone() } else { vert(c.p(b)) };
            out.push(edge(c, a, b, v, w));
        };
        for (i, f) in patches.iter().enumerate() {
            for g in &patches[i + 1..] {
                let both = f.bbox().meet(g.bbox());
                if !both.is_empty() {
                    for p in isect::meet(&f.s, &g.s, &both, [f.trim().span(), g.trim().span()]).c {
                        put(p.c, p.a, p.b);
                    }
                }
            }
        }
        if self.to.is_some() {
            return out;
        }
        for e in self.b.edges() {
            let [x, y] = self.uses[&Arc::as_ptr(&e)][..] else { continue };
            let (x, y) = (x.0, y.0);
            let at = |p: DVec3| [x, y].map(|i| self.b.faces[i].normal(p));
            if x == y || self.open[x] || self.open[y] || of.values().any(|g| g.contains(&x) && g.contains(&y)) || (0..=4).any(|k| { let [n, m] = at(e.c.p(e.a + (e.b - e.a) * k as f64 / 4.0)); n.cross(m).length() > 2e-3 }) {
                continue;
            }
            let go = |t: f64| { let p = e.c.p(t); p - at(p)[0] * self.t };
            match &e.c {
                Curve::Line { .. } => {
                    let (p, q) = (go(e.a), go(e.b));
                    let d = (q - p).normalize_or_zero() * self.t * 4.0;
                    if let Some((c, a, b)) = Curve::line(p - d, q + d) {
                        put(c, a, b);
                    }
                }
                Curve::Circle { .. } => {
                    let m = e.b - e.a;
                    if let Some((f, r)) = crate::moved::circle(go(e.a), go(e.a + m * 0.31), go(e.a + m * 0.64)) {
                        put(Curve::Circle { f, r }, 0.0, TAU);
                    }
                }
                _ => {
                    let n = (e.sample(crate::curve::Fine { chord: 1e-4, angle: 0.1, relative: true }).len() * 2).clamp(16, 400);
                    let ts: Vec<f64> = (0..=n).map(|i| e.a + (e.b - e.a) * i as f64 / n as f64).collect();
                    let q: Vec<DVec3> = ts.iter().map(|t| go(*t)).collect();
                    if let Some(d) = slopes(&ts, &q, if e.closed() { End::Periodic } else { End::NotAKnot }) {
                        put(Curve::Spline(Spline::hermite(&ts, &q, &d)), e.a, e.b);
                    }
                }
            }
        }
        out
    }
}

/// Which room lies under each face (at twice its place) and over it (one
/// further), where the faces may meet any number at an edge.
fn rooms(faces: &[&F], step: f64) -> Vec<usize> {
    let mut to: Vec<usize> = (0..faces.len() * 2).collect();
    fn root(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    let mut at: HashMap<*const Edg, Vec<(usize, &Co)>> = HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        for c in f.cos() {
            at.entry(Arc::as_ptr(&c.e)).or_default().push((i, c));
        }
    }
    let boxes: Vec<Bbox> = faces.iter().map(|f| f.bbox().grow(1e-4)).collect();
    for uses in at.values() {
        let e = &uses[0].1.e;
        let t = (e.a + e.b) / 2.0;
        let p = e.c.p(t);
        let d = uses[0].1.dir(t).normalize_or_zero();
        let h = step.min(e.length() * 0.1);
        // Going round the edge, each face is come to from one of its sides and
        // left from the other.
        let x = d.any_orthonormal_vector();
        let y = d.cross(x);
        let mut round: Vec<(f64, usize, usize)> = uses
            .iter()
            .map(|(i, c)| {
                let f = faces[*i];
                let along = c.dir(t);
                let w = f.s.foot(p + f.normal(p).cross(along).normalize_or_zero() * h) - p;
                let ahead = (along.dot(d) > 0.0) as usize;
                (w.dot(y).atan2(w.dot(x)), 2 * i + 1 - ahead, 2 * i + ahead)
            })
            .collect();
        // A face it only lies in, not cut through there, is gone through twice.
        for (i, f) in faces.iter().enumerate() {
            if boxes[i].has(p) && uses.iter().all(|u| u.0 != i) && f.s.foot(p).distance(p) < 2e-5 && f.trim().has(f, p, TOL) == Side::In {
                let n = f.normal(p);
                let w = n.cross(d).normalize_or_zero() * h;
                for (w, ahead) in [(w, 1), (-w, 0)] {
                    let w = f.s.foot(p + w) - p;
                    round.push((w.dot(y).atan2(w.dot(x)), 2 * i + 1 - ahead, 2 * i + ahead));
                }
            }
        }
        round.sort_by(|a, b| a.0.total_cmp(&b.0));
        for k in 0..round.len() {
            let (a, b) = (root(&mut to, round[k].2), root(&mut to, round[(k + 1) % round.len()].1));
            to[a] = b;
        }
    }
    (0..to.len()).map(|i| root(&mut to, i)).collect()
}
