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
use crate::hash::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// Beside an open face turned in no more than this (the cosine), a wall ends
/// square to its face: the open one going on straight would cut it to a wedge
/// far longer than the wall is thick.
const SLIGHT: f64 = 0.866;

/// More patches than this are looked through first for those that count.
const MANY: usize = 40;

/// How much is cut before it is given up: about a minute. It goes with the
/// square of how many seams there are. (Counted and not timed, so that the
/// answer is the same on every computer.)
const ENOUGH: f64 = 16.0;
/// And how much more once there is an answer that will do, to be surer of it.
const SURER: f64 = 2.0;
/// How much where faces are moved: what has not come of it by then never did.
const MOVED: f64 = 6.0;

/// And how much for all the ways one move is tried.
const TOGETHER: f64 = 12.0;

thread_local! {
    /// What the ways to make one move have spent so far.
    static SHARED: std::cell::RefCell<Option<Arc<std::sync::atomic::AtomicU64>>> = const { std::cell::RefCell::new(None) };
}

/// Runs what makes one move, all ways it is tried counted as one.
pub fn together<T>(f: impl FnOnce() -> T) -> T {
    struct Back(Option<Arc<std::sync::atomic::AtomicU64>>);
    impl Drop for Back {
        fn drop(&mut self) {
            SHARED.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    // (One within another belongs to it.)
    let before = SHARED.with(|s| s.borrow().clone());
    let now = before.clone().unwrap_or_default();
    let _back = Back(SHARED.with(|s| s.replace(Some(now))));
    f()
}

/// Places in a face to ask at, its middle among them: of a narrow one (the top
/// of a tooth) that is where the walls beside it do not reach.
fn places(f: &F, n: usize) -> Vec<DVec3> {
    let mut at = f.inners(n);
    let q = f.s.foot(f.props().center());
    if f.trim().has(f, q, TOL) == Side::In {
        at.push(q);
    }
    at
}

/// Where the body is cut in so sharply (the cosine between the outward normals)
/// that two walls going on until they meet would go farther than any wall is
/// followed, they end round about the edge between them.
const FOLDED: f64 = -0.94;
/// Why there is no shell where an open face is narrower than the walls beside it.
pub const SHUT: &str = "the walls beside the open face are so thick that they cover all of it";
/// How wrong a hollow counts whose walls are too thin somewhere: more than any
/// that will do.
const THIN: f64 = 0.02;

/// A body with walls of one thickness within, but for its open faces.
pub struct Walls<'a> {
    b: &'a Body,
    t: f64,
    open: Vec<bool>,
    /// Where each wall ends, if not at one depth everywhere: then `t` is the
    /// greatest.
    to: Option<Vec<Surf>>,
    /// The face across each edge, and the box each wall lies in.
    uses: HashMap<usize, Vec<(usize, usize, usize)>>,
    boxes: Vec<Bbox>,
    cells: Cells,
    /// The edges where the body turns only slightly from an open face.
    slight: HashSet<usize>,
    /// The edges where the body folds back on itself, the surface the walls
    /// end in about each, and between which faces that is.
    folds: Vec<(E, Surf, [usize; 2])>,
    /// The walls themselves are asked for, not what they leave.
    walls: bool,
    soon: bool,
    /// The wall's end under each face that has it there and nowhere else.
    /// And where it ends square, from an edge to an open face.
    /// (By where the edge is.)
    short: OnceLock<(Vec<Option<F>>, HashMap<usize, F>)>,
    /// What has been cut already, in millionths of `ENOUGH`'s units.
    spent: std::sync::atomic::AtomicU64,
    /// The same of all ways one move is tried (see `together`).
    shared: Option<Arc<std::sync::atomic::AtomicU64>>,
    /// And how much may be, in those units (its bits).
    most: std::sync::atomic::AtomicU64,
    /// What that was before there was an answer.
    cap: f64,
    /// What the last cut was.
    last: std::sync::atomic::AtomicU64,
    /// Did more walls around it change nothing the last time?
    agreed: std::sync::atomic::AtomicBool,
    /// Where two patches (by their ids) go through each other.
    known: Mutex<HashMap<[u64; 2], Vec<E>>>,
}

impl<'a> Walls<'a> {
    pub fn new(b: &'a Body, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        // One answer for all of an edge, however the angle changes along it.
        let uses = b.uses();
        let slight = b.edges().iter().filter(|e| {
            let Some([x, y]) = uses.get(&Arc::as_ptr(e)).map(|u| &u[..]) else { return false };
            let (f, g) = (&b.faces[x.0], &b.faces[y.0]);
            open(f) != open(g) && (0..=4).all(|k| { let p = e.c.p(e.a + (e.b - e.a) * k as f64 / 4.0); f.normal(p).dot(g.normal(p)) > SLIGHT })
        }).map(|e| Arc::as_ptr(e) as usize).collect();
        let boxes: Vec<Bbox> = b.faces.iter().map(|f| f.bbox().grow(t * 6.0)).collect();
        let folds = b.edges().into_iter().filter_map(|e| {
            let [x, y] = uses.get(&Arc::as_ptr(&e))?[..] else { return None };
            let (f, g) = (&b.faces[x.0], &b.faces[y.0]);
            if x.0 == y.0 || open(f) || open(g) {
                return None;
            }
            let c = &f.loops[x.1][x.2];
            let folded = |k: usize| {
                let s = e.a + (e.b - e.a) * (k as f64 + 0.5) / 5.0;
                let p = e.c.p(s);
                let (n, m) = (f.normal(p), g.normal(p));
                // (A little way off, where the faces only touch in the edge: is
                // it the body that goes round it, or what is beside?)
                let out = c.dir(s).cross(n).normalize_or_zero();
                n.dot(m) < FOLDED && b.at(p + out * (t * 0.01).max(1e-4)) == crate::topo::Side::In
            };
            if !(0..5).all(folded) {
                return None;
            }
            let s = match &e.c {
                Curve::Line { o, d } => Surf::Cylinder { f: Frame::new(*o, *d), r: t },
                Curve::Circle { f, r } => Surf::Torus { f: *f, r: *r, t },
                _ => return None,
            };
            Some((e, s, [x.0, y.0]))
        }).collect();
        Walls { folds, slight, cells: Cells::new(&boxes), b, t, open: b.faces.iter().map(open).collect(), to: None, uses: b.uses().into_iter().map(|(e, u)| (e as usize, u)).collect(), boxes, walls: false, soon: false, short: OnceLock::new(), spent: Default::default(), shared: None, most: ENOUGH.to_bits().into(), cap: ENOUGH, last: Default::default(), agreed: Default::default(), known: Default::default() }
    }
    /// Walls between the faces and the surfaces they are to have; those that
    /// keep theirs are open. `t`: how far apart they come at the most.
    pub fn between(b: &'a Body, to: Vec<Surf>, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        Walls { to: Some(to), ..Walls::pushing(b, t, open) }
    }
    /// The same as `new` where faces are only moved, which must not take long.
    pub fn pushing(b: &'a Body, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        Walls { folds: vec![], most: MOVED.to_bits().into(), cap: MOVED, shared: SHARED.with(|s| s.borrow().clone()), ..Walls::new(b, t, open) }
    }
    /// Whichever of the two it is for: a move is made within `together`.
    pub fn suited(b: &'a Body, t: f64, open: &dyn Fn(&F) -> bool) -> Self {
        if SHARED.with(|s| s.borrow().is_some()) { Walls::pushing(b, t, open) } else { Walls::new(b, t, open) }
    }
    /// Pays for some cutting; what was paid before that.
    fn pay(&self, units: f64) -> f64 {
        let units = (units * 1e6) as u64;
        if let Some(s) = &self.shared {
            s.fetch_add(units, std::sync::atomic::Ordering::Relaxed);
        }
        self.spent.fetch_add(units, std::sync::atomic::Ordering::Relaxed) as f64 * 1e-6
    }
    /// How far past its wall, seen from the face.
    fn deep(&self, i: usize, p: DVec3) -> f64 {
        let f = &self.b.faces[i];
        match &self.to {
            None => self.under(f, p) - self.t,
            Some(to) => if f.flip { to[i].sd(p) } else { -to[i].sd(p) },
        }
    }
    /// Is a face rounded so tightly that nothing is left of it that deep?
    fn curled(&self, i: usize) -> bool {
        let f = &self.b.faces[i];
        self.to.is_none() && !self.open[i] && matches!(f.s, Surf::Cylinder { .. } | Surf::Sphere { .. } | Surf::Torus { .. }) && f.s.offset(if f.flip { self.t } else { -self.t }).is_none()
    }
    /// How far under a face, or its surface where that goes on past it.
    fn under(&self, f: &F, p: DVec3) -> f64 {
        if f.flip { f.s.sd(p) } else { -f.s.sd(p) }
    }
    /// Is a point of the body in the wall of one of its faces?
    pub fn wall(&self, i: usize, p: DVec3) -> bool {
        self.wall_past(i, p, &[])
    }
    /// The same, asked by the walls of others that would go on past it.
    fn wall_past(&self, i: usize, p: DVec3, by: &[usize]) -> bool {
        let f = &self.b.faces[i];
        let d = self.under(f, p);
        if d < -TOL || self.deep(i, p) >= 0.0 {
            return false;
        }
        let q = f.s.foot(p);
        let on = f.trim().has(f, q, TOL) != Side::Out;
        // (A spline ends with its face: of a point past that the end of it is
        // the nearest, though it is not under it. Where the body goes on
        // smoothly there, it lies under the next one.)
        if self.to.is_none() && matches!(f.s, Surf::Sheet(_)) {
            let n = f.normal(q);
            let aside = (p - q - n * (p - q).dot(n)).length();
            if aside > 1e-4 + 1e-3 * d.abs() {
                let c = f.cos().min_by(|a, b| a.e.near(q).1.total_cmp(&b.e.near(q).1));
                let next = c.and_then(|c| self.uses[&(Arc::as_ptr(&c.e) as usize)].iter().map(|u| u.0).find(|g| *g != i));
                if next.is_some_and(|g| self.b.faces[g].normal(q).distance(n) < 2e-3) {
                    return false;
                }
            }
        }
        // Within that wall were it to go on, which it does not so far: it has
        // come to the next one before (around a hole with many sides).
        let ends = |g: usize, e: f64| e >= 0.0 && !by.contains(&g) && by.len() < 12 && {
            let by: Vec<usize> = by.iter().copied().chain([i]).collect();
            !self.wall_past(g, p, &by)
        };
        // The edges it is nearest to and those beside them, and what is across
        // each: where the body is cut in there, both walls go on until they
        // meet. (An open face goes on straight, as far as the wall.)
        // (Those farther off than any wall goes, as below, have no say: the end
        // face of a gear has hundreds.)
        let reach = self.t * 6.0 + p.distance(q) + 1e-6;
        let far: Vec<Vec<f64>> = f.loops.iter().map(|l| l.iter().map(|c| if c.e.bbox().dist(q) > reach { f64::INFINITY } else { c.e.near(q).1 }).collect()).collect();
        let least = far.iter().flatten().copied().fold(f64::INFINITY, f64::min);
        if least > reach {
            return on;
        }
        let mut on_past = false;
        for (l, far) in f.loops.iter().zip(&far) {
            let n = l.len();
            let near = |k: usize| far[k] <= least + 1e-7;
            // Do the faces across two edges that follow each other go on into
            // each other smoothly at the corner between them? Then the one
            // farther off has no say: its surface does not come here.
            let across = |k: usize| self.uses[&(Arc::as_ptr(&l[k].e) as usize)].iter().map(|u| u.0).find(|g| *g != i);
            // (Of walls that lean they may part there.)
            let on_into = |j: usize, k: usize, v: DVec3| self.to.is_none() && match (across(j), across(k)) {
                (Some(g), Some(h)) => g != h && self.b.faces[g].normal(v).distance(self.b.faces[h].normal(v)) < 2e-3,
                _ => false,
            };
            let beside = |k: usize| n > 2 && {
                let (next, last) = ((k + 1) % n, (k + n - 1) % n);
                near(next) && !on_into(k, next, l[next].from().p) || near(last) && !on_into(last, k, l[k].from().p)
            } || n <= 2;
            // Of each such edge: is the foot past it, and is the point then
            // out of the wall?
            let of = |k: usize| -> Option<(bool, bool)> {
                // (The one at the other end of a long edge has none either.)
                if !near(k) && (!beside(k) || self.to.is_none() && far[k] > self.t * 2.0) {
                    return None;
                }
                let c = &l[k];
                if self.folds.iter().any(|x| Arc::ptr_eq(&x.0, &c.e)) {
                    return None;
                }
                let g = self.uses[&(Arc::as_ptr(&c.e) as usize)].iter().map(|u| u.0).find(|g| *g != i)?;
                let t = c.e.nearest(q);
                let at = c.e.c.p(t);
                let turn = self.b.faces[g].normal(at).dot(f.normal(at).cross(c.dir(t)));
                if at.distance(p) > self.t * 6.0 {
                    return None;
                }
                let e = self.under(&self.b.faces[g], p);
                // Where it comes to an open face at a slant, the wall goes on
                // as far as that: between the end of the face and it lies a
                // wedge that is not under the face. (Not where it turns away
                // only slightly: that wedge would lie all along under the open
                // one, and shut it again. There the wall ends square.)
                if self.to.is_none() && self.open[g] && turn < -1e-3 {
                    if self.slight.contains(&(Arc::as_ptr(&c.e) as usize)) {
                        return None;
                    }
                    return (near(k) && !on && e > -TOL && e < self.t && self.under(&self.b.faces[g], q) < -TOL).then_some((true, false));
                }
                // Past a round that is smaller than the wall is thick there
                // is nothing left of it: the walls beside it go on until they
                // meet, as if it were not there.
                // (That is: up to the face on the other side of the round, and not
                // out behind it, as past the bend of a thin sheet.)
                if turn.abs() < 1e-3 && near(k) && !on && self.curled(g) {
                    let across = self.b.faces[g].cos().flat_map(|c| &self.uses[&(Arc::as_ptr(&c.e) as usize)]).map(|u| u.0).filter(|h| *h != g && *h != i);
                    let behind = |h: usize| self.under(&self.b.faces[h], p) < -TOL && self.b.faces[g].cos().any(|c| {
                        let m = c.e.mid();
                        self.uses[&(Arc::as_ptr(&c.e) as usize)].iter().any(|u| u.0 == h) && self.b.faces[h].normal(m).distance(self.b.faces[g].normal(m)) < 2e-3
                    });
                    return if across.into_iter().any(behind) { None } else { Some((true, false)) };
                }
                // Going on past one edge, it ends where the wall of a face
                // that turns off from it at the next begins, and not already
                // at that face: there it is for that wall to say.
                if self.to.is_none() && turn < -1e-3 && !on && !near(k) && e >= 0.0 && self.deep(g, p) < 0.0 && ends(g, e) {
                    return Some((false, true));
                }
                if turn < 1e-3 {
                    return None;
                }
                let square = self.slight.contains(&(Arc::as_ptr(&c.e) as usize));
                // (In the face it is past none, but the point may lie behind
                // an open face all the same.)
                let past = self.under(&self.b.faces[g], q) > TOL;
                // (And behind it where it is, not where a round one comes back on
                // the other side of its axis.)
                let behind = || matches!(self.b.faces[g].s, Surf::Plane { .. }) || (at - p).dot(self.b.faces[g].normal(at)) >= TOL;
                Some((past, past != on && if self.open[g] { if square { past } else { e >= TOL && (!on || behind()) } } else { !on && (self.deep(g, p) >= 0.0 || ends(g, e)) }))
            };
            let all: Vec<_> = (0..n).map(of).collect();
            // Does the face come to a corner inwards between two edges?
            let inward = |x: usize, y: usize| n > 1 && {
                let v = l[y].from().p;
                let turn = |c: &Co, end: bool| c.dir(if c.fwd == end { c.e.b } else { c.e.a });
                turn(&l[x], true).cross(turn(&l[y], false)).dot(f.normal(v)) < -1e-3
            };
            for k in 0..n {
                let Some((past, out)) = all[k] else { continue };
                if out {
                    // Where the face comes to a corner inwards it takes both.
                    let held = [(k, (k + 1) % n), ((k + n - 1) % n, k)].into_iter().any(|(x, y)| inward(x, y) && all[if x == k { y } else { x }].is_some_and(|o| !o.1));
                    if !held {
                        return false;
                    }
                }
                // (At such a corner it is enough to be past either edge, also
                // the one farther off.)
                let corner = || self.to.is_none() && ((near((k + 1) % n) && inward(k, (k + 1) % n)) || (near((k + n - 1) % n) && inward((k + n - 1) % n, k)));
                on_past |= past != on && (near(k) || !out && corner());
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
        !self.folds.iter().any(|x| x.0.bbox().dist(p) < self.t && x.0.near(p).1 < self.t) && self.cells.there(p).all(|i| self.open[i] || !self.boxes[i].has(p) || !self.wall(i, p))
    }

    /// The hollow itself.
    pub fn cut(&self) -> Res<Made> {
        // A body no thicker anywhere than two walls (a plate shelled by half
        // its thickness) has nothing to hollow: told at a glance, not after
        // cutting all the walls through each other.
        if self.to.is_none() && !self.some_hollow() {
            return Err("there is nothing left to hollow out between walls so thick".into());
        }
        // Nor does a face open anything that the walls beside it cover all of.
        if self.to.is_none() && !self.walls && self.open.contains(&true) {
            let opens = |f: &F| places(f, 9).into_iter().any(|p| [0.1, 0.5].iter().any(|k| self.sought(p - f.normal(p) * (self.t * k))));
            let shut: Vec<&F> = self.b.faces.iter().zip(&self.open).filter(|(f, o)| **o && !opens(f)).map(|x| x.0).collect();
            if shut.len() == self.open.iter().filter(|o| **o).count() || shut.iter().any(|f| f.props().area().abs() > 4.0 * self.t * self.t) {
                return Err(SHUT.into());
            }
        }
        // Past the faces as far as walls go as a rule; then further; then as
        // far as the body does, which costs the most.
        let mut best: Option<(f64, Made)> = None;
        let mut why = None;
        // (Against thin walls alone the same few points weigh far more than
        // against all of the body.)
        // (What a hollow is wrong by may be ten times that: better none.)
        let much = if self.walls { 0.25 } else if self.to.is_none() { 0.01 } else { 0.1 };
        let (near, far) = (self.t * 4.37, (self.b.bbox().size() * 1.03).max(self.t * 9.0));
        let some = (near * far).sqrt();
        for past in [near, some, far].into_iter().filter(|p| *p != some || far > near * 5.0) {
            self.agreed.store(false, std::sync::atomic::Ordering::Relaxed);
            match self.cut_by(past) {
                // (What speaks against it may still be a piece too many or too
                // few: it is looked at once more from farther on.)
                Ok((odd, m)) if odd < 1e-3 => return Ok(m),
                Ok(x) => {
                    // Going further brought nothing new to what will do: nor will the next.
                    let same = best.as_ref().is_some_and(|b| {
                        let [p, q] = [&b.1, &x.1].map(|m| m.body.volume());
                        (p - q).abs() <= if self.walls { 1e-5 } else { 1e-7 } * p.abs()
                    });
                    if same && self.soon && best.as_ref().is_some_and(|b| b.0 < much) {
                        break;
                    }
                    let first = best.is_none();
                    let before = best.as_ref().map(|b| b.0);
                    let clear = x.0 < 0.03 && self.agreed.load(std::sync::atomic::Ordering::Relaxed);
                    best = [best, Some(x)].into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0));
                    if clear && self.soon {
                        break;
                    }
                    if self.to.is_none() && best.as_ref().is_some_and(|b| b.0 < 0.01) {
                        // Another look from farther on, if that is soon done.
                        if !first {
                            // (It was no better there: nor will it be yet farther on.)
                            if before.is_some_and(|b| best.as_ref().is_some_and(|x| x.0 >= b)) {
                                break;
                            }
                            continue;
                        }
                        let spent = self.spent.load(std::sync::atomic::Ordering::Relaxed) as f64 * 1e-6;
                        self.most.store((spent + SURER).min(self.cap).to_bits(), std::sync::atomic::Ordering::Relaxed);
                    }
                    if same && self.to.is_none() && best.as_ref().is_some_and(|b| b.0 < 0.01) {
                        break;
                    }
                }
                Err(e) => why = why.or(Some(e)),
            }
        }
        match best {
            Some((odd, m)) if odd < much => Ok(m),
            Some(_) => Err("the walls run into each other in a way that cannot be told apart".into()),
            None => Err(why.unwrap_or_default()),
        }
    }
    /// The walls themselves, and not what they leave: only the faces near them
    /// bound those, however many more the body has.
    /// `soon`: what two ways of cutting them agree on will do, the first of
    /// them; else the clearest of all is looked for, which takes longer.
    pub fn taken(&mut self, soon: bool) -> Res<Made> {
        (self.walls, self.soon) = (true, soon);
        self.cut()
    }
    /// Is a point in what is asked for?
    fn sought(&self, p: DVec3) -> bool {
        if self.walls { !self.free(p) && self.b.at(p) == Side::In } else { self.hollow(p) }
    }
    /// Is any point a little deeper than a wall under some face hollow?
    fn some_hollow(&self) -> bool {
        self.b.faces.iter().any(|f| {
            f.inners(5).into_iter().any(|p| {
                let n = f.normal(p);
                [1.02, 1.3, 2.0, 4.0].iter().any(|k| self.hollow(p - n * (self.t * k)))
            })
        })
    }
    /// And how much of it speaks against it.
    fn cut_by(&self, past: f64) -> Res<(f64, Made)> {
        let (patches, of) = self.patches(past)?;
        // Of the walls of many small faces (the teeth of a gear, fins) most
        // are drowned in one another, and cutting each through all the others
        // makes a hundred thousand pieces for the hundred that are wanted.
        // So those first that are seen to have the hollow on one side only;
        // where what comes of it still lies in a wall, that one is missed
        // and is put in as well, until none is.
        if self.to.is_none() && patches.len() > MANY {
            let mut used = crate::many::spread(&patches, |f| self.bounds(f, &of[&f.id]));
            let (mut best, mut why): (Option<(f64, Made)>, Option<String>) = (None, None);
            // (Few times only when it is a second look.)
            let sure = f64::from_bits(self.most.load(std::sync::atomic::Ordering::Relaxed)) < self.cap;
            let mut worse = 0;
            for _ in 0..if sure { 3 } else { 16 } {
                // (With nearly all of them, all of them.)
                let most = used.iter().filter(|u| **u).count() * 10 > patches.len() * 9;
                if most {
                    used.fill(true);
                }
                let some: Vec<F> = patches.iter().zip(&used).filter(|x| *x.1).map(|x| x.0.clone()).collect();
                let mut missed = Missed::default();
                let made = self.cut_through(some, &of, past, Some(&mut missed));
                // Points in no wall that was cut away tell most: the wall each
                // is deepest in is missed. Else a wall that was goes on past
                // its face, up to that of a face beside it, and it is that
                // one; or one that crosses it.
                let Missed { walls: missed, odd, next } = &missed;
                let there: HashSet<usize> = patches.iter().zip(&used).filter(|x| *x.1).flat_map(|x| &of[&x.0.id]).copied().collect();
                let mut want: HashSet<usize> = missed.iter().filter(|w| !w.iter().any(|i| there.contains(i))).filter_map(|w| w.first()).copied().collect();
                // (Of the corners of what is left nothing more: they lie on
                // the ends of walls.)
                let odd = &missed[..(*odd).min(missed.len())];
                if want.is_empty() {
                    want = next.iter().filter(|i| !self.open[**i] && !there.contains(i)).copied().collect();
                }
                if want.is_empty() {
                    want = odd.iter().filter_map(|w| w.iter().find(|i| !there.contains(i))).copied().collect();
                }
                // (All those beside them, when nothing else tells.)
                want.retain(|i| !there.contains(i) && patches.iter().any(|f| of[&f.id].contains(i)));
                if want.is_empty() && made.as_ref().is_ok_and(|m| m.0 > 0.01) {
                    want = odd.iter().flatten().flat_map(|i| self.b.faces[*i].cos().flat_map(|c| &self.uses[&(Arc::as_ptr(&c.e) as usize)])).map(|u| u.0).filter(|i| !self.open[*i]).collect();
                }
                // (A wall may have no surface of its own there, curled up.)
                want.retain(|i| !there.contains(i) && patches.iter().any(|f| of[&f.id].contains(i)));
                for (f, u) in patches.iter().zip(&mut used) {
                    *u |= of[&f.id].iter().any(|i| want.contains(i));
                }
                // (More of them may only have run into each other. Or some of
                // those beside them are missed still: that shows by the third
                // time.)
                worse = if matches!((&best, &made), (Some(b), Ok(m)) if m.0 > b.0 * 0.9 && (b.0 < 0.01 || m.0 > 0.1)) { worse + 1 } else { 0 };
                let made = made.map_err(|e| why = Some(e)).ok();
                best = [best, made].into_iter().flatten().min_by(|a, b| a.0.total_cmp(&b.0));
                // (That was all of them: the same once more tells nothing new.)
                if most {
                    return best.ok_or(why.unwrap_or_default());
                }
                if want.is_empty() || worse > 2 || crate::many::stopped() {
                    break;
                }
            }
            // With all of them there is seldom more to be had, and it takes long.
            let some = used.iter().filter(|u| **u).count().max(1);
            let all = self.last.load(std::sync::atomic::Ordering::Relaxed) as f64 * 1e-6 * (patches.len() as f64 / some as f64).powf(1.5);
            let will_do = best.as_ref().is_some_and(|b| b.0 < 0.01);
            if will_do || sure || all > self.cap {
                return best.ok_or("the walls run through each other in too many places".into());
            }
        }
        // Between faces and where they go: again only what bounds the wall on
        // one side, if that alone parts it cleanly (the strips of a long bend
        // cut each other into tens of thousands of pieces).
        if self.to.is_some() && patches.len() > 12 {
            // (With the faces around those that go, for the wall ends at them;
            // then with those around these, where narrow ones are run over.)
            let seen = crate::many::spread(&patches, |f| self.bounds(f, &of[&f.id]));
            let mut there: Vec<bool> = self.open.iter().map(|o| !o).collect();
            let (mut before, mut best): (usize, Option<(f64, Made)>) = (0, None);
            for _ in 0..8 {
                let ends: HashSet<*const Vert> = self.b.faces.iter().zip(&there).filter(|x| *x.1).flat_map(|x| x.0.cos()).flat_map(|c| &c.e.v).map(Arc::as_ptr).collect();
                there = self.b.faces.iter().map(|f| f.cos().flat_map(|c| &c.e.v).any(|v| ends.contains(&Arc::as_ptr(v)))).collect();
                let some: Vec<F> = patches.iter().zip(&seen).filter(|(f, s)| **s || of[&f.id].iter().any(|i| there[*i])).map(|x| x.0.clone()).collect();
                if some.len() * 10 >= patches.len() * 9 {
                    break;
                }
                if some.len() > before {
                    before = some.len();
                    if let Ok(m) = self.cut_through(some, &of, past, None) {
                        // (Without a doubt, or the same with more of them.)
                        let agreed = best.as_ref().is_some_and(|b| m.0 < 0.25 && b.0 < 0.25 && (b.1.body.volume() - m.1.body.volume()).abs() < 1e-6 * m.1.body.volume().abs());
                        if agreed || m.0 < 1e-3 {
                            self.agreed.store(agreed, std::sync::atomic::Ordering::Relaxed);
                            return Ok(m);
                        }
                        best = Some(m);
                    }
                }
            }
        }
        self.cut_through(patches, &of, past, None)
    }
    /// Whose walls a point is in; out of the body, the open faces.
    fn held_by(&self, p: DVec3) -> Vec<usize> {
        let mut by: Vec<(f64, usize)> = self.cells.there(p).filter(|i| !self.open[*i] && self.boxes[*i].has(p)).map(|i| (self.deep(i, p), i)).filter(|(d, i)| *d < -1e-5 && self.wall(*i, p)).collect();
        // (That it is deepest in first.)
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        if by.is_empty() && self.b.at(p) == Side::Out { (0..self.open.len()).filter(|i| self.open[*i]).collect() } else { by.into_iter().map(|x| x.1).collect() }
    }
    /// How much of the walls of a hollow has not the hollow under it, or has
    /// it over it as well; and points where that is so, with what is there.
    /// (Hollow on both sides: the wall whose end it is goes on too far.)
    fn looked_over(&self, m: &Made) -> (f64, Vec<(DVec3, Vec<usize>)>) {
        let at: HashMap<u64, usize> = self.b.faces.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
        let of: HashMap<u64, usize> = m.from.iter().filter_map(|p| Some((p[0], *at.get(&p[1])?))).collect();
        let step = (self.t * 1e-3).max(1e-4);
        let look = |f: &F| {
            let (w, at) = f.about(7);
            // (Both from a step off and from nearer by, as before.)
            let is = |q: DVec3, side: f64, yes: bool| { let n = f.normal(q) * side; self.sought(q + n * step) == yes || self.sought(q + n * step * 0.05) == yes };
            let mut by = vec![];
            let mut n = 0;
            for q in &at {
                let (under, over) = (is(*q, -1.0, true), is(*q, 1.0, false));
                n += (!under || !over) as usize;
                if by.len() < 6 && !under {
                    let q = *q - f.normal(*q) * step;
                    by.push((q, self.held_by(q)));
                } else if by.len() < 6 && !over {
                    by.push((*q + f.normal(*q) * step, of.get(&f.id).copied().into_iter().collect()));
                }
            }
            // (One nearer than that to a face it is the wall of, at more than one
            // place, is wrong however small it is beside the rest. Not beside
            // an open face, where the wall ends.)
            let near = |q: &DVec3| {
                let over = |i: usize| { let g = &self.b.faces[i]; let p = g.s.foot(*q); p.distance(*q) < self.t * 0.93 && self.under(g, *q) > self.t * 0.05 && g.trim().has(g, p, TOL) == Side::In };
                let ends = || (0..self.open.len()).any(|j| self.open[j] && self.b.faces[j].bbox().dist(*q) < self.t * 1.2 && self.b.faces[j].nearest(*q).distance(*q) < self.t * 1.2);
                self.cells.there(*q).any(|i| !self.open[i] && self.boxes[i].has(*q) && over(i)) && !ends()
            };
            let whole = n > 0 && self.to.is_none() && !self.walls && at.iter().filter(|q| near(q)).count() > 1;
            (w, w * n as f64 / at.len().max(1) as f64, by, whole)
        };
        let all = crate::many::spread(&m.body.faces, look);
        let (whole, wrong) = all.iter().fold((0.0, 0.0), |(a, b), x| (a + x.0, b + x.1));
        // That only tells of where there is something. A whole wall left out
        // shows in the middle of it: under each face, at some depths.
        let under: Vec<usize> = (0..self.open.len()).filter(|i| !self.open[*i]).collect();
        let deep = |i: &usize| {
            let f = &self.b.faces[*i];
            let at = places(f, 7);
            let w = f.props().area().abs() / (at.len().max(1) * 4) as f64;
            let (mut by, mut thin) = (vec![], 0usize);
            for q in at.iter().flat_map(|q| { let n = f.normal(*q) * self.t; [0.35, 0.93, 1.07, 1.6].map(|k| *q - n * k) }) {
                let is = m.body.at(q);
                if is != Side::On && (is == Side::In) != self.sought(q) {
                    // (Beside an open face the wall ends, one way or another.)
                    let ends = || (0..self.open.len()).any(|j| self.open[j] && self.b.faces[j].bbox().dist(q) < self.t * 1.2 && self.b.faces[j].nearest(q).distance(q) < self.t * 1.2);
                    thin += (is == Side::In && f.s.foot(q).distance(q) < self.t * 0.95 && !ends()) as usize;
                    by.push((q, if is == Side::In { self.held_by(q) } else { vec![] }));
                }
            }
            (w * by.len() as f64, by, thin)
        };
        let deep = crate::many::spread(&under, deep);
        let left: f64 = deep.iter().map(|x| x.0).sum();
        let mut odd = f64::max(wrong / f64::max(whole, 1e-12), left / f64::max(whole, 1e-12));
        // A wall thinner right under its face than it is to be is none, however
        // little of all the walls that is (behind letters cut into one).
        if deep.iter().any(|x| x.2 > 0) || !self.walls && all.iter().any(|x| x.3) {
            odd = odd.max(THIN);
        }
        // Nor is an open face one that has a wall before it after all: what is
        // hollow right under it must be so.
        let gone: Vec<usize> = (0..self.open.len()).filter(|i| self.open[*i]).collect();
        let shut = |i: &usize| {
            let f = &self.b.faces[*i];
            let q: Vec<DVec3> = f.inners(7).into_iter().flat_map(|p| [0.1, 0.5].map(|k| p - f.normal(p) * (self.t * k))).filter(|q| self.sought(*q)).collect();
            let not: Vec<DVec3> = q.iter().copied().filter(|q| m.body.at(*q) == Side::Out).collect();
            if not.len() * 4 > q.len() { not } else { vec![] }
        };
        let shut = if self.walls { vec![] } else { crate::many::spread(&gone, shut) };
        if shut.iter().any(|x| !x.is_empty()) {
            odd = odd.max(THIN);
        }
        (odd, all.into_iter().flat_map(|x| x.2).chain(deep.into_iter().flat_map(|x| x.1)).chain(shut.into_iter().flatten().map(|q| (q, vec![]))).collect())
    }
    /// The faces across the two edges of a face that a point is nearest to.
    fn beside(&self, i: usize, p: DVec3) -> Vec<usize> {
        let f = &self.b.faces[i];
        let q = f.s.foot(p);
        let mut all: Vec<(f64, usize)> = f.cos().filter_map(|c| Some((c.e.near(q).1, self.uses[&(Arc::as_ptr(&c.e) as usize)].iter().map(|u| u.0).find(|g| *g != i)?))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().take(2).map(|x| x.1).collect()
    }
    /// Is the hollow (or what is asked for) anywhere on one side only of a
    /// patch: under the faces it is the wall of, or farther on?
    fn bounds(&self, f: &F, of: &[usize]) -> bool {
        let step = (self.t * 1e-3).max(1e-4);
        let side = |q: DVec3| { let n = f.normal(q) * step; self.sought(q - n) != self.sought(q + n) };
        of.iter().flat_map(|i| places(&self.b.faces[*i], 7)).any(|p| side(f.s.foot(p))) || f.inners(16).into_iter().any(side)
    }
    /// `missed`: gets the walls that points of it still lie in.
    fn cut_through(&self, patches: Vec<F>, of: &HashMap<u64, Vec<usize>>, past: f64, mut missed: Option<&mut Missed>) -> Res<(f64, Made)> {
        // (Measured: one of these units takes three to four seconds on four cores.
        // Splines that bend both ways take some three times as long.)
        let knots = patches.iter().map(|f| if let Surf::Sheet(x) = &f.s { f.s.knots().iter().map(|k| k.len() as f64).product::<f64>() * if x.du > 1 && x.dv > 1 { 3.5 } else { 1.0 } } else { 0.0 });
        let splines = patches.iter().filter(|f| matches!(f.s, Surf::Sheet(_))).count();
        let units = |x: &std::sync::atomic::AtomicU64| x.load(std::sync::atomic::Ordering::Relaxed) as f64 * 1e-6;
        let most = f64::from_bits(self.most.load(std::sync::atomic::Ordering::Relaxed));
        let much = || -> Res<(f64, Made)> { Err("the walls run through each other in too many places".into()) };
        // (Between splines and where they go they all but lie on each other, which
        // takes the longer the more there are.)
        // (Then it is how many there are, not how fine one of them is.)
        let (bent, each) = if self.to.is_some() { (knots.map(|k| k.min(4000.0)).sum::<f64>() / 20000.0, 450.0) } else { (knots.sum::<f64>() / 52000.0, 5000.0) };
        // (Where the splines alone are too much, their seams are not looked for.)
        if units(&self.spent) + bent > most {
            self.last.store((bent * 1e6) as u64, std::sync::atomic::Ordering::Relaxed);
            return much();
        }
        let seams = self.seams(&patches, of, past);
        // (Long seams of splines take longer to find than what they cut does.)
        let long = if self.cap < ENOUGH { seams.iter().map(|e| if let Curve::Spline(x) = &e.c { x.cps.len() } else { 0 }).sum::<usize>() as f64 / 4000.0 } else { 0.0 };
        let cost = (seams.len() as f64 / 3000.0).powi(2) + (splines * seams.len()) as f64 / each + bent + long;
        self.last.store((cost * 1e6) as u64, std::sync::atomic::Ordering::Relaxed);
        if self.pay(cost) + cost > most || self.shared.as_ref().is_some_and(|s| units(s) > TOGETHER) {
            return much();
        }
        let soup = Body::new(patches);
        let mut why = None;
        let mut paid = cost;
        for tol in [5e-6, 2e-5, 1e-6] {
            let x = broken_in(&soup, &soup, tol, None, &seams);
            // (The same piece twice, of two patches that lie on each other: one
            // will do. The two caps of a ball, and what lies across it, have
            // the same rim as well.)
            let mut seen: HashMap<Vec<*const Edg>, Vec<usize>> = HashMap::default();
            let (mut pieces, mut srcs): (Vec<(&F, &Vec<usize>)>, Vec<u64>) = (vec![], vec![]);
            for (p, src) in &x.parts[0] {
                let Some(group) = of.get(&src.id) else { continue };
                let mut rim: Vec<_> = p.cos().map(|c| Arc::as_ptr(&c.e)).collect();
                rim.sort();
                let same = seen.entry(rim).or_default();
                let again = !same.is_empty() && p.inners(1).first().is_some_and(|q| same.iter().any(|i| pieces[*i].0.nearest(*q).distance(*q) < 1e-4));
                if !again {
                    same.push(pieces.len());
                    pieces.push((p, group));
                    srcs.push(src.id);
                }
            }
            // (Few seams that all cross each other make many pieces, and it is
            // these that take long then: about five thousand to a unit where
            // faces are moved, more of them for a shell's flat walls.)
            let per = if self.cap < ENOUGH { 5000.0 } else if splines > 0 { 3000.0 } else { 12000.0 };
            // (And where a spline all but lies on others it is asking for the
            // nearest places on it: some six hundred thousand times to a unit.)
            self.pay(((pieces.len() as f64 / per).max(x.asked as f64 / 6e5) - paid).max(0.0));
            paid = 0.0;
            // The rooms the pieces part space into: each is hollow or it is
            // not, as most of the points along its walls say.
            let rooms = rooms(&pieces.iter().map(|p| p.0).collect::<Vec<_>>(), &srcs, self.t * 0.02);
            let mut votes = vec![0.0; rooms.len()];
            let mut asked = votes.clone();
            let step = (self.t * 1e-3).max(1e-4);
            let of = |i: &usize| -> (f64, Vec<[bool; 2]>) {
                let (p, (area, at)) = (pieces[*i].0, pieces[*i].0.about(3));
                let w = area / at.len() as f64;
                (w, at.into_iter().map(|q| { let n = p.normal(q) * step; [q - n, q + n].map(|q| self.sought(q)) }).collect())
            };
            let each: Vec<usize> = (0..pieces.len()).collect();
            let said = if pieces.len() > 40 { crate::many::spread(&each, of) } else { each.iter().map(of).collect() };
            for (i, (w, all)) in said.iter().enumerate() {
                for (side, yes) in all.iter().flat_map(|q| q.iter().copied().enumerate()) {
                    votes[rooms[2 * i + side]] += if yes { *w } else { -*w };
                    asked[rooms[2 * i + side]] += *w;
                }
            }
            // Were a room of two minds, something is not parted that should be.
            if let Some(missed) = missed.as_deref_mut() {
                *missed = Missed::default();
                // (Some points of each tell enough.)
                let mut told = vec![0; rooms.len()];
                for (i, (p, _)) in pieces.iter().enumerate() {
                    for side in 0..2 {
                        let r = rooms[2 * i + side];
                        if asked[r] - votes[r].abs() > 0.0 && told[r] < 60 {
                            // (What was asked before is not asked again.)
                            for (q, yes) in p.inners(3).into_iter().zip(&said[i].1) {
                                let n = p.normal(q) * if side == 0 { -step } else { step };
                                let nearer = q + n * 0.05;
                                let q = q + n;
                                if !yes[side] && !self.sought(nearer) {
                                    told[r] += 1;
                                    let by = self.held_by(q);
                                    missed.next.extend(by.iter().flat_map(|i| self.beside(*i, q)));
                                    missed.walls.push(by);
                                }
                            }
                        }
                    }
                }
                missed.odd = missed.walls.len();
            }
            // (Asked once more from nearer by: beside a surface that all but
            // touches this one, a step off it may be over both.)
            let one = |i: &usize| {
                let i = *i;
                let ((p, _), (w, all)) = (&pieces[i], &said[i]);
                all.iter().enumerate().flat_map(|(k, q)| [0, 1].map(|side| (k, side, q[side]))).filter(|(k, side, yes)| {
                    let most = votes[rooms[2 * i + side]] > 0.0;
                    *yes != most && {
                        let q = p.inners(3)[*k];
                        self.sought(q + p.normal(q) * step * if *side == 0 { -0.05 } else { 0.05 }) != most
                    }
                }).count() as f64 * w
            };
            let odd: f64 = if pieces.len() > 40 { crate::many::spread(&each, one).into_iter().sum() } else { each.iter().map(one).sum() };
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
            // What looks right by a few points of each piece is looked at
            // closely: is there hollow under every part of it, and none over?
            let mut odd = odd / hollow.max(1e-12);
            if self.to.is_none() && odd < 0.01 && !m.body.faces.is_empty() {
                let (wrong, by) = self.looked_over(&m);
                odd = odd.max(wrong);
                if let Some(missed) = missed.as_deref_mut() {
                    for (q, by) in by {
                        missed.next.extend(by.iter().flat_map(|i| self.beside(*i, q)));
                        if !by.is_empty() && !self.sought(q) {
                            missed.walls.push(by);
                        }
                    }
                    missed.odd = missed.walls.len();
                }
            }
            if let Some(missed) = missed.as_deref_mut() {
                missed.walls.extend(crate::many::spread(&m.body.verts(), |v| self.held_by(v.p)).into_iter().filter(|w| !w.is_empty()));
            }
            if m.body.faces.is_empty() {
                return Err("there is nothing left to hollow out between walls so thick".into());
            }
            let snd = sound(&m.body);
            match snd {
                Ok(()) => {
                    let (body, new) = crate::clean::clean(&m.body);
                    let was: HashMap<u64, u64> = m.from.iter().map(|p| (p[0], p[1])).collect();
                    let mut from: Vec<[u64; 2]> = new.iter().filter_map(|p| was.get(&p[1]).map(|o| [p[0], *o])).collect();
                    from.extend(m.from.iter().copied());
                    return Ok((odd, Made { body, from, loose: 0 }));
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
        let mut whole: Vec<(F, usize)> = vec![];
        for (i, f) in self.b.faces.iter().enumerate() {
            // One all of whose edges go on smoothly (a fillet) has its wall
            // under it and nowhere else: made longer, it would only run beside
            // those it goes on into.
            if let Some(g) = &self.short().0[i] {
                whole.push((g.clone(), i));
                continue;
            }
            if self.walls && !(0..self.open.len()).any(|j| !self.open[j] && self.boxes[j].touches(&f.bbox())) {
                continue;
            }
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
        // Beside an open face that goes on smoothly the wall ends square, and
        // so where the body turns there only slightly.
        for e in self.b.edges() {
            let [x, y] = self.uses[&(Arc::as_ptr(&e) as usize)][..] else { continue };
            let (x, y) = if self.open[y.0] { (x.0, y.0) } else { (y.0, x.0) };
            let p = e.mid();
            let n = self.b.faces[x].normal(p);
            let m = self.b.faces[y].normal(p);
            if self.open[x] || !self.open[y] || !(n.cross(m).length() <= 2e-3 || self.slight.contains(&(Arc::as_ptr(&e) as usize))) {
                continue;
            }
            match &e.c {
                Curve::Line { d, .. } => all.push((Surf::plane(p, n.cross(*d)), vec![x])),
                Curve::Circle { f, r } if f.z.cross(n).length() < 1e-6 => all.push((Surf::Cylinder { f: *f, r: *r }, vec![x])),
                // (The rim of a round face: the wall ends in its plane.)
                Curve::Circle { f, .. } if f.z.dot(n).abs() < 1e-6 => all.push((Surf::plane(f.o, f.z), vec![x])),
                // (Any other: from the edge to where it is under the face.)
                _ => whole.extend(self.short().1.get(&(Arc::as_ptr(&e) as usize)).map(|f| (f.clone(), x))),
            }
        }
        // (A small face going far past itself drags in most of the body: that
        // would take minutes, and has never led anywhere.)
        if self.walls && all.len() > 150 {
            return Err("the walls reach too much of the body".into());
        }
        let mut out = vec![];
        let mut of = HashMap::default();
        for (e, s, g) in &self.folds {
            let q = [e.v[0].p, e.v[1].p].map(|p| s.uv(p));
            let f = crate::sheets::past(s, q[0].min(q[1]), q[0].max(q[1]), 0.0);
            of.insert(f.id, g.to_vec());
            out.push(f);
        }
        for (f, i) in whole {
            of.insert(f.id, vec![i]);
            out.push(f);
        }
        for (s, g) in all {
            let pts = || g.iter().flat_map(|i| &self.b.faces[*i].trim().rounds).flat_map(|r| &r.pts).map(|p| s.uv(p.p));
            let (lo, hi) = pts().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(q), b.max(q)));
            if !(hi - lo).is_finite() && !matches!(s, Surf::Sphere { .. } | Surf::Torus { .. } | Surf::Sheet(_)) {
                return Err("a face has no end".into());
            }
            let f = crate::sheets::past(&s, lo, hi, past);
            of.insert(f.id, g);
            out.push(f);
        }
        Ok((out, of))
    }

    /// Places along an edge, close enough to draw it anew through them.
    fn along(&self, e: &Edg) -> Vec<f64> {
        let n = (e.sample(crate::curve::Fine { chord: 1e-4, angle: 0.1, relative: true }).len() * 2).clamp(16, 400);
        (0..=n).map(|i| e.a + (e.b - e.a) * i as f64 / n as f64).collect()
    }
    /// An edge where it comes to under one of its faces, `by` deep.
    fn carried(&self, e: &Edg, i: usize, by: f64) -> Option<(Curve, f64, f64)> {
        let go = |t: f64| { let p = e.c.p(t); p - self.b.faces[i].normal(p) * by };
        let m = e.b - e.a;
        let same = |c: &Curve, f: &dyn Fn(f64) -> f64| (1..8).all(|k| { let x = k as f64 / 8.0; c.p(f(x)).distance(go(e.a + m * x)) < 1e-6 });
        match &e.c {
            Curve::Line { .. } => {
                if let Some((c, a, b)) = Curve::line(go(e.a), go(e.b))
                    && same(&c, &|x| a + (b - a) * x)
                {
                    return Some((c, a, b));
                }
            }
            Curve::Circle { .. } => {
                if let Some((f, r)) = crate::moved::circle(go(e.a), go(e.a + m * 0.31), go(e.a + m * 0.64)) {
                    let c = Curve::Circle { f, r };
                    // (It begins there, and goes the same way round.)
                    if same(&c, &|x| m * x) {
                        return Some((c, 0.0, m));
                    }
                }
            }
            _ => {}
        }
        let ts = self.along(e);
        let q: Vec<DVec3> = ts.iter().map(|t| go(*t)).collect();
        let d = slopes(&ts, &q, if e.closed() { End::Periodic } else { End::NotAKnot })?;
        Some((Curve::Spline(Spline::hermite(&ts, &q, &d)), e.a, e.b))
    }
    fn short(&self) -> &(Vec<Option<F>>, HashMap<usize, F>) {
        self.short.get_or_init(|| {
            // (Those beside each other share their edges and corners.)
            let mut met = (HashMap::default(), vec![]);
            let ends = (0..self.open.len()).map(|i| self.under_it(i, &mut met)).collect();
            let mut square = HashMap::default();
            for e in self.b.edges().into_iter().filter(|e| !matches!(e.c, Curve::Line { .. } | Curve::Circle { .. })) {
                let [x, y] = self.uses[&(Arc::as_ptr(&e) as usize)][..] else { continue };
                if self.to.is_none() && self.open[x.0] != self.open[y.0]
                    && let Some(f) = self.square(&e, if self.open[x.0] { y.0 } else { x.0 }, &mut met)
                {
                    square.insert(Arc::as_ptr(&e) as usize, f);
                }
            }
            (ends, square)
        })
    }
    /// From an edge to where it is under a face.
    fn square(&self, e: &E, i: usize, (edges, corners): &mut (HashMap<*const Edg, E>, Vec<V>)) -> Option<F> {
        let ts = self.along(e);
        let vs = [0.0, 0.5, 1.0];
        let at = ts.iter().flat_map(|k| { let p = e.c.p(*k); let q = p - self.b.faces[i].normal(p) * self.t; vs.map(|v| p.lerp(q, v)) }).collect();
        let s = Surf::Sheet(crate::surf::through(&ts, &vs, e.closed(), false, at)?.into());
        if e.closed() {
            return Some(crate::sheets::patch(&s, false, DVec2::new(e.a, 0.0), DVec2::new(e.b, 1.0)));
        }
        let [v, w] = [e.a, e.b].map(|t| corner(corners, e.c.p(t)));
        let low = edge(e.c.clone(), e.a, e.b, v.clone(), w.clone());
        let top = match edges.get(&Arc::as_ptr(e)) {
            Some(x) => x.clone(),
            None => { let (c, a, b) = self.carried(e, i, self.t)?; let [v, w] = [a, b].map(|t| corner(corners, c.p(t))); edge(c, a, b, v, w) }
        };
        let (up, down) = (line_edge(&w, &top.v[1]), line_edge(&v, &top.v[0]));
        Some(face(s, false, vec![vec![Co::new(&low, true), Co::new(&up, true), Co::new(&top, false), Co::new(&down, false)]]))
    }
    /// The wall's end under a face whose edges all go on smoothly, or into an
    /// open one: bounded by them as the face is.
    fn under_it(&self, i: usize, (edges, corners): &mut (HashMap<*const Edg, E>, Vec<V>)) -> Option<F> {
        let f = &self.b.faces[i];
        if self.to.is_some() || self.open[i] || f.loops.is_empty() {
            return None;
        }
        let smooth = |c: &Co| {
            let [x, y] = self.uses[&(Arc::as_ptr(&c.e) as usize)][..] else { return false };
            let e = &c.e;
            x.0 != y.0 && (0..=4).all(|k| { let p = e.c.p(e.a + (e.b - e.a) * k as f64 / 4.0); self.b.faces[x.0].normal(p).cross(self.b.faces[y.0].normal(p)).length() <= 2e-3 })
        };
        if !f.cos().all(smooth) {
            return None;
        }
        let s = f.s.offset(if f.flip { self.t } else { -self.t })?;
        let mut loops = vec![];
        let mut mine = vec![];
        for l in &f.loops {
            let mut new = vec![];
            for c in l {
                let (k, a, b) = self.carried(&c.e, i, self.t)?;
                // (None may have turned about or shrunk to nothing.)
                if (1..4).any(|j| { let x = j as f64 / 4.0; k.tangent(a + (b - a) * x).dot(c.e.c.tangent(c.e.a + (c.e.b - c.e.a) * x)) <= 0.0 }) {
                    return None;
                }
                let ends = [corner(corners, k.p(a)), corner(corners, k.p(b))];
                // (Of a file it may be a little off for one of the two.)
                let there = edges.get(&Arc::as_ptr(&c.e)).filter(|x| x.v[0].id == ends[0].id && x.v[1].id == ends[1].id && x.near(k.p((a + b) * 0.5)).1 < 5e-5).cloned();
                let e = there.unwrap_or_else(|| { let [v, w] = ends; edge(k, a, b, v, w) });
                mine.push((Arc::as_ptr(&c.e), e.clone()));
                new.push(Co::new(&e, c.fwd));
            }
            loops.push(new);
        }
        edges.extend(mine);
        Some(face(s, f.flip, loops))
    }

    /// Where the surfaces go through each other, and where they only touch, as
    /// they do beside a round.
    fn seams(&self, patches: &[F], of: &HashMap<u64, Vec<usize>>, past: f64) -> Vec<E> {
        // (Not those that end where their face does: the rest of their surface
        // is not there to go through anything, and close beside others.)
        let long: Vec<F> = patches.iter().filter(|f| !of[&f.id].iter().any(|i| self.short().0[*i].as_ref().is_some_and(|g| g.id == f.id))).cloned().collect();
        let mut out = crossed_but(&long, &self.known);
        let mut put = |c: Curve, a: f64, b: f64| out.push(strand(c, a, b));
        if self.to.is_some() {
            return out;
        }
        // Where a round one only touches another along a line there is a room on
        // either side of it, though neither goes through the other.
        let mut lines: Vec<(DVec3, DVec3)> = vec![];
        for (i, f) in long.iter().enumerate() {
            for g in &long[i + 1..] {
                let Some((q, d)) = touching_line(&f.s, &g.s) else { continue };
                let both = f.bbox().grow(TOL).meet(g.bbox().grow(TOL));
                if both.is_empty() {
                    continue;
                }
                let q = q + d * d.dot(both.mid() - q);
                if both.dist(q) < 1e-5 && !lines.iter().any(|(p, e)| (q - *p).cross(*e).length() < 1e-5 && e.cross(d).length() < 1e-9) {
                    lines.push((q, d));
                }
            }
        }
        for e in self.b.edges() {
            let [x, y] = self.uses[&(Arc::as_ptr(&e) as usize)][..] else { continue };
            let (x, y) = (x.0, y.0);
            let at = |p: DVec3| [x, y].map(|i| self.b.faces[i].normal(p));
            if x == y || self.open[x] != self.open[y] || of.values().any(|g| g.contains(&x) && g.contains(&y)) || (0..=4).any(|k| { let [n, m] = at(e.c.p(e.a + (e.b - e.a) * k as f64 / 4.0)); n.cross(m).length() > 2e-3 }) {
                continue;
            }
            // (Open ones stay where they are.)
            let by = if self.open[x] { 0.0 } else { self.t };
            // No longer than the edge beside a face whose wall ends with it.
            if [x, y].iter().any(|i| self.short().0[*i].is_some()) {
                if let Some((c, a, b)) = self.carried(&e, x, by) {
                    put(c, a, b);
                }
                continue;
            }
            let go = |t: f64| { let p = e.c.p(t); p - at(p)[0] * by };
            match &e.c {
                Curve::Line { .. } => {
                    let (p, q) = (go(e.a), go(e.b));
                    // (Farther than the surfaces are made to go, or it would
                    // end within them and part nothing.)
                    let d = (q - p).normalize_or_zero() * (past + self.t) * 1.1;
                    if let Some((c, a, b)) = Curve::line(p - d, q + d) {
                        lines.retain(|(o, e)| (*o - p).cross(d.normalize_or_zero()).length() > 1e-5 || e.cross(d.normalize_or_zero()).length() > 1e-6);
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
                    let ts = self.along(&e);
                    let q: Vec<DVec3> = ts.iter().map(|t| go(*t)).collect();
                    if let Some(d) = slopes(&ts, &q, if e.closed() { End::Periodic } else { End::NotAKnot }) {
                        put(Curve::Spline(Spline::hermite(&ts, &q, &d)), e.a, e.b);
                    }
                }
            }
        }
        // (The others were lines along an edge: there already.)
        let far = self.b.bbox().size() + (past + self.t) * 1.1;
        for (q, d) in lines {
            if let Some((c, a, b)) = Curve::line(q - d * far, q + d * far) {
                put(c, a, b);
            }
        }
        out
    }
}

/// The line along which a cylinder touches a plane, or another beside it or
/// around it: a point of it, and its way.
fn touching_line(s: &Surf, t: &Surf) -> Option<(DVec3, DVec3)> {
    match (s, t) {
        (Surf::Cylinder { f, r }, Surf::Plane { f: g }) | (Surf::Plane { f: g }, Surf::Cylinder { f, r }) => {
            let h = g.z.dot(f.o - g.o);
            (f.z.dot(g.z).abs() < 1e-9 && (h.abs() - r).abs() < TOL).then(|| (f.o - g.z * h, f.z))
        }
        (Surf::Cylinder { f, r }, Surf::Cylinder { f: g, r: k }) if f.z.cross(g.z).length() < 1e-9 => {
            let way = (g.o - f.o) - f.z * f.z.dot(g.o - f.o);
            let l = way.length();
            // (Beside it; around it, or within.)
            let at = if (l - r - k).abs() < TOL { *r } else if (l - (r - k).abs()).abs() < TOL && l > 1e-6 { r.copysign(r - k) } else { return None };
            Some((f.o + way / l * at, f.z))
        }
        _ => None,
    }
}

/// What tells which walls were left out of a cut.
#[derive(Default)]
struct Missed {
    /// The walls each point still lies in that should lie in none: first
    /// `odd` points of rooms of two minds, then corners of what is left.
    walls: Vec<Vec<usize>>,
    odd: usize,
    /// The faces beside those, where the points of the former are.
    next: Vec<usize>,
}

/// The corner there is at a place, or a new one.
fn corner(all: &mut Vec<V>, p: DVec3) -> V {
    match all.iter().find(|v| v.p.distance(p) < 1e-5) {
        Some(v) => v.clone(),
        None => {
            all.push(vert(p));
            all[all.len() - 1].clone()
        }
    }
}

/// An edge of its own along a curve.
fn strand(c: Curve, a: f64, b: f64) -> E {
    let v = vert(c.p(a));
    let w = if c.p(b).distance(v.p) < 1e-7 { v.clone() } else { vert(c.p(b)) };
    edge(c, a, b, v, w)
}

/// Where faces go through each other.
pub fn crossed(faces: &[F]) -> Vec<E> {
    crossed_but(faces, &Mutex::default())
}

/// The same, those of two faces looked for before being taken from there.
fn crossed_but(faces: &[F], known: &Mutex<HashMap<[u64; 2], Vec<E>>>) -> Vec<E> {
    let boxes: Vec<Bbox> = faces.iter().map(|f| f.bbox()).collect();
    let pairs: Vec<(usize, usize)> = (0..faces.len()).flat_map(|i| (i + 1..faces.len()).map(move |j| (i, j))).filter(|(i, j)| !boxes[*i].meet(boxes[*j]).is_empty()).collect();
    let one = |&(i, j): &(usize, usize)| -> Vec<E> {
        let (f, g) = (&faces[i], &faces[j]);
        if let Some(e) = known.lock().unwrap_or_else(|e| e.into_inner()).get(&[f.id, g.id]) {
            return e.clone();
        }
        let e: Vec<E> = isect::meet(&f.s, &g.s, &boxes[i].meet(boxes[j]), [f.trim().span(), g.trim().span()]).c.into_iter().map(|p| strand(p.c, p.a, p.b)).collect();
        if !crate::many::stopped() {
            known.lock().unwrap_or_else(|e| e.into_inner()).insert([f.id, g.id], e.clone());
        }
        e
    };
    // (Flat ones and round ones are done before the work is handed out.)
    let hard = faces.iter().any(|f| matches!(f.s, Surf::Sheet(_))) || pairs.len() > 200;
    (if hard { crate::many::spread(&pairs, one) } else { pairs.iter().map(one).collect() }).concat()
}

/// Which room lies under each face (at twice its place) and over it (one
/// further), where the faces may meet any number at an edge.
/// `of`: which surface each is of; the pieces of one do not overlap.
fn rooms(faces: &[&F], of: &[u64], step: f64) -> Vec<usize> {
    let mut to: Vec<usize> = (0..faces.len() * 2).collect();
    fn root(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    let mut at: HashMap<*const Edg, Vec<(usize, &Co)>> = HashMap::default();
    for (i, f) in faces.iter().enumerate() {
        for c in f.cos() {
            at.entry(Arc::as_ptr(&c.e)).or_default().push((i, c));
        }
    }
    let boxes: Vec<Bbox> = faces.iter().map(|f| f.bbox().grow(1e-4)).collect();
    let cells = Cells::new(&boxes);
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
        let mine: Vec<u64> = uses.iter().map(|u| of[u.0]).collect();
        let mut lies: Vec<(u64, bool)> = vec![];
        for i in cells.near(p) {
            let f = faces[i];
            if !boxes[i].has(p) || uses.iter().any(|u| u.0 == i) || mine.contains(&of[i]) {
                continue;
            }
            // (The surface asked once for all its pieces.)
            let on = match lies.iter().find(|x| x.0 == of[i]) {
                Some(x) => x.1,
                None => {
                    let on = f.s.foot(p).distance(p) < 2e-5;
                    lies.push((of[i], on));
                    on
                }
            };
            if on && f.trim().has(f, p, TOL) == Side::In {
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

/// Boxes sorted into the cells of a grid, to find those that may hold a
/// point without asking all of them (a cut may leave tens of thousands of
/// pieces).
struct Cells {
    lo: DVec3,
    size: f64,
    at: HashMap<[i64; 3], Vec<usize>>,
    /// Those that would be in too many cells.
    big: Vec<usize>,
}

impl Cells {
    fn new(boxes: &[Bbox]) -> Cells {
        let Some(all) = boxes.iter().copied().reduce(Bbox::join) else { return Cells { lo: DVec3::ZERO, size: 1.0, at: HashMap::default(), big: vec![] } };
        let k = ((boxes.len() as f64).cbrt() * 2.0).ceil().max(1.0);
        let size = ((all.hi - all.lo).max_element() / k).max(1e-9);
        let mut c = Cells { lo: all.lo, size, at: HashMap::default(), big: vec![] };
        for (i, b) in boxes.iter().enumerate() {
            let (a, z) = (c.cell(b.lo), c.cell(b.hi));
            if (0..3).map(|j| (z[j] - a[j] + 1) as f64).product::<f64>() > 512.0 {
                c.big.push(i);
                continue;
            }
            for x in a[0]..=z[0] {
                for y in a[1]..=z[1] {
                    for w in a[2]..=z[2] {
                        c.at.entry([x, y, w]).or_default().push(i);
                    }
                }
            }
        }
        c
    }
    fn cell(&self, p: DVec3) -> [i64; 3] {
        let q = (p - self.lo) / self.size;
        [q.x.floor() as i64, q.y.floor() as i64, q.z.floor() as i64]
    }
    /// Those that may hold the point.
    fn there(&self, p: DVec3) -> impl Iterator<Item = usize> + '_ {
        self.big.iter().copied().chain(self.at.get(&self.cell(p)).into_iter().flatten().copied())
    }
    /// The same, in their order.
    fn near(&self, p: DVec3) -> Vec<usize> {
        let mut out: Vec<usize> = self.there(p).collect();
        out.sort_unstable();
        out
    }
}
