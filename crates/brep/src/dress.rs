//! Operations on the edges and faces a solid already has.

use crate::api::*;
use crate::blend::{self, Cut};
use crate::make::Piece;
use crate::moved::{self, To};
use crate::curve::Curve;
use crate::math::{Frame, Tr, ON};
use crate::sheets;
use crate::skin;
use crate::surf::Surf;
use crate::sweep::{self, Turning};
use crate::topo::{Body, E, F, Side};
use glam::DVec3;
use crate::hash::HashSet;
use std::sync::Arc;

const APART: &str = "what they hold together would come apart";

impl Solid {
    fn own(&self, e: &Edge) -> Option<E> {
        self.body.edges().into_iter().find(|x| x.id == e.e.id)
    }
    fn blended(&self, cuts: Vec<(E, Cut)>) -> Result<Solid, String> {
        if cuts.is_empty() {
            return Err("no edges".into());
        }
        if cuts.iter().any(|c| matches!(c.1, Cut::Round(a, b) | Cut::Slope(a, b) if !(a > 1e-6 && b > 1e-6))) {
            return Err("the size must be above zero".into());
        }
        let m = blend::blend(&self.body, &cuts).map_err(|e| self.up_to(&cuts, e))?;
        // A band that goes over itself (where the two faces come to lie in one
        // plane): laid with triangles it covers more than it is.
        let all = self.body.area();
        for f in m.body.faces.iter().filter(|f| matches!(f.s, Surf::Sheet(_)) && !self.body.faces.iter().any(|g| Arc::ptr_eq(f, g))) {
            let w = f.props().area();
            let over = |fine: crate::curve::Fine| {
                let t = f.tris(fine);
                // (Where its edges seem to cross as well, a little more is enough.)
                let most = if t.crossed.is_empty() { 1.02 } else { 1.005 };
                t.area() > most * w + 1e-4 * all
            };
            // (Round a large ring that is narrow, few triangles leave out more
            // on its one side than on its other: looked at closer, then.)
            let wide = 2.0 * w / f.cos().map(|c| c.e.length()).sum::<f64>();
            if over(crate::curve::Fine { chord: 0.002, angle: 0.2, relative: true }) && over(crate::curve::Fine { chord: (0.005 * wide).max(1e-4), angle: 0.1, relative: false }) {
                return Err("the band goes over itself where the faces turn flat".into());
            }
        }
        Ok(self.made(m.body, m.from))
    }
    /// Why a blend cannot be, with the largest size that can.
    fn up_to(&self, cuts: &[(E, Cut)], why: String) -> String {
        // (Where trying takes long the reason alone must do.)
        if cuts.len() > 6 || cuts.len() * self.body.faces.len() > 1000 {
            return why;
        }
        let of = |k: f64| -> Vec<(E, Cut)> {
            cuts.iter().map(|(e, c)| (e.clone(), match *c { Cut::Round(a, b) => Cut::Round(a * k, b * k), Cut::Slope(a, b) => Cut::Slope(a * k, b * k) })).collect()
        };
        let (mut lo, mut hi) = (0.0, 1.0);
        #[cfg(not(target_arch = "wasm32"))]
        let began = std::time::Instant::now();
        for i in 0..9 {
            // (Nobody waits longer than that for it. None of the first few:
            // it is not the size then.)
            #[cfg(not(target_arch = "wasm32"))]
            if began.elapsed().as_secs_f64() > 2.0 {
                break;
            }
            if i == 5 && lo == 0.0 {
                break;
            }
            let k = (lo + hi) / 2.0;
            if blend::blend(&self.body, &of(k)).is_ok() { lo = k } else { hi = k }
        }
        if lo == 0.0 {
            return why;
        }
        // Three figures, rounded down.
        let short = |x: f64| { let t = 10f64.powf(2.0 - x.log10().floor()); (x * t).floor() / t };
        let (round, sizes) = (matches!(cuts[0].1, Cut::Round(..)), cuts.iter().map(|c| match c.1 { Cut::Round(a, b) | Cut::Slope(a, b) => (a, b) }));
        let one = sizes.clone().all(|(a, b)| a == b && a == sizes.clone().next().map_or(a, |x| x.0));
        let first = sizes.clone().next().map_or(0.0, |x| x.0);
        match (one, round) {
            (true, true) => format!("{why}; the largest that fits is about {} mm", short(first * lo)),
            (true, false) => format!("{why}; the largest that fits is about {} mm", short(first * lo)),
            _ => format!("{why}; {} % of the sizes given would", (lo * 100.0).floor()),
        }
    }
    pub fn fillet_edges<'a>(&self, radius: f64, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        self.fillet_edges_radii(edges.into_iter().map(|e| (e, radius, radius)))
    }
    /// A radius at the start and one at the end of each edge.
    pub fn fillet_edges_radii<'a>(&self, edges: impl IntoIterator<Item = (&'a Edge, f64, f64)>) -> Result<Solid, Error> {
        let cuts = edges.into_iter().map(|(e, a, b)| self.own(e).map(|e| (e, Cut::Round(a, b))).ok_or("an edge of another body"));
        let cuts = cuts.collect::<Result<_, _>>().map_err(|e| Error::Fillet(e.into()))?;
        self.blended(cuts).map_err(Error::Fillet)
    }
    pub fn chamfer_edges<'a>(&self, distance: f64, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        self.chamfer_edges_two(distance, distance, false, false, edges)
    }
    /// Two distances, or (`angle`) a distance and an angle in radians; the
    /// first is on the face that comes first in the body, with `flip` on the
    /// other.
    pub fn chamfer_edges_two<'a>(&self, d1: f64, d2: f64, angle: bool, flip: bool, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        let uses = self.body.uses();
        let (mut cuts, mut smooth) = (vec![], false);
        for e in edges {
            let e = self.own(e).ok_or_else(|| Error::Chamfer("an edge of another body".into()))?;
            let Some(s) = blend::seam(&self.body, &uses, &e) else {
                smooth = true;
                continue;
            };
            let at = |i: usize| self.body.faces.iter().position(|f| Arc::ptr_eq(f, &s.f[i]));
            let second = if angle {
                // The corner between the two faces, on the material's side or
                // the empty one, whichever is below half a turn.
                let p = e.mid();
                let c = s.f[0].normal(p).angle_between(s.f[1].normal(p));
                let inner = std::f64::consts::PI - c;
                let far = (inner + d2).sin();
                if inner + d2 >= std::f64::consts::PI || far < 1e-9 {
                    return Err(Error::Chamfer("the angle is too large for these faces".into()));
                }
                d1 * d2.sin() / far
            } else {
                d2
            };
            let first = at(0) < at(1);
            cuts.push((e, if first != flip { Cut::Slope(d1, second) } else { Cut::Slope(second, d1) }));
        }
        if cuts.is_empty() && smooth {
            return Err(Error::Chamfer("the faces go on smoothly there: there is no edge to work on".into()));
        }
        self.blended(cuts).map_err(Error::Chamfer)
    }

    fn ids<'a>(faces: impl IntoIterator<Item = &'a Face>) -> HashSet<u64> {
        faces.into_iter().map(|f| f.f.id).collect()
    }
    /// Each piece of a body made from this one, as a solid of its own.
    pub(crate) fn pieces(&self, body: Body, from: Vec<[u64; 2]>) -> Vec<Solid> {
        let (closed, open): (Vec<Body>, Vec<Body>) = body.shells().into_iter().map(|s| Body::new(s.into_iter().map(|i| body.faces[i].clone()).collect())).partition(|b| b.closed());
        // A shell of faces with nothing in them, closed on itself (a round
        // face pressed flat where two met), bounds nothing: it goes. That is
        // where every face of it is thinner than the tolerance; a shell with
        // room in it stays, however small it is beside the rest.
        let flat = |b: &Body| b.faces.iter().all(|f| f.props().area().abs() <= ON * f.cos().map(|c| c.e.length()).sum::<f64>());
        let closed = Body::new(closed.into_iter().filter(|b| !flat(b)).flat_map(|b| b.faces).collect());
        let mut solids = if closed.faces.is_empty() { vec![] } else { closed.solids() };
        // (A hollow in none of them is kept as it is: the result is then
        // not valid, rather than quietly larger.)
        let placed: HashSet<u64> = solids.iter().flat_map(|b| b.faces.iter().map(|f| f.id)).collect();
        let left: Vec<F> = closed.faces.iter().filter(|f| !placed.contains(&f.id)).cloned().collect();
        if !left.is_empty() {
            solids.push(Body::new(left));
        }
        solids.into_iter().chain(open).map(|b| self.made(b, from.clone())).collect()
    }
    /// Hollowed to walls of this thickness, inward if it is negative; the
    /// open faces go.
    pub fn shell<'a>(&self, thickness: f64, open: impl IntoIterator<Item = &'a Face>) -> Result<Solid, Error> {
        let open = Self::ids(open);
        let m = moved::shell(&self.body, thickness, &|f| open.contains(&f.id)).map_err(Error::Shell)?;
        Ok(self.made(m.body, m.from))
    }
    /// Faces moved along their normals, the faces around them following.
    pub fn offset<'a>(&self, by: f64, faces: impl IntoIterator<Item = &'a Face>) -> Result<Solid, Error> {
        let faces = Self::ids(faces);
        let m = moved::grown(&self.body, by, &|f| !faces.contains(&f.id)).map_err(Error::Offset)?;
        Ok(self.made(m.body, m.from))
    }
    pub fn offset_faces(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
        let made = crate::hollow::together(|| self.offset_by_all_ways(faces, by))?;
        Ok(self.without_crumbs(made, by.abs()))
    }
    /// What faces moved that far leave of the body: not the crumbs in the
    /// corners between them and those around them, smaller all across than
    /// the way they went. (Bodies that were apart before are not told here.)
    fn without_crumbs(&self, made: Vec<Solid>, way: f64) -> Vec<Solid> {
        if made.len() < 2 || self.body.shells().len() > 1 {
            return made;
        }
        let crumb = |s: &Solid| s.body.closed() && s.body.bbox().size() < way;
        if made.iter().all(crumb) { made } else { made.into_iter().filter(|s| !crumb(s)).collect() }
    }
    fn offset_by_all_ways(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
        // Moved in as far as the wall is thick, or farther, a face would come out
        // on the other side: the wall would be gone, and the body in pieces.
        if by < 0.0 && self.body.closed() {
            let through = |f: &&F| {
                let at = f.inners(5);
                !at.is_empty() && at.iter().all(|p| self.body.at(*p + f.normal(*p) * by) != Side::In)
            };
            if self.body.faces.iter().filter(|f| faces.contains(&f.id)).take(40).any(|f| through(&f)) {
                return Err(Error::Offset("the wall behind the face is no thicker than that".into()));
            }
        }
        // Out, faces only put on, and in, they only take off. (A round moved in
        // by its radius is nothing any more; were the faces beside it to meet
        // then, the body would be larger than before.)
        let was = std::cell::OnceCell::new();
        let right = |m: crate::boolean::Made| -> Result<crate::boolean::Made, String> {
            let was: f64 = *was.get_or_init(|| self.body.volume());
            if self.body.closed() && (m.body.volume() - was) * by.signum() < -1e-7 * was.abs() {
                return Err("a face would be gone before it is there".into());
            }
            Ok(m)
        };
        let faces = &moved::halves(&self.body, faces)[..];
        if let [id] = faces
            && let Some(i) = self.body.faces.iter().position(|f| f.id == *id)
            && let Some(m) = moved::level(&self.body, i, by)
        {
            return Ok(self.pieces(m.body, m.from));
        }
        // Faces that go on smoothly into others that stay part from them with
        // a step, which cannot always be made: those others go with them then.
        // Right away where all of them are round (a pipe made thinner where
        // one of its faces was given), else only when the step cannot be made
        // (a flat face moved keeps its own edge).
        let run = moved::smooth_run(&self.body, faces);
        let pipe = run.len() > faces.len() && self.body.faces.iter().filter(|f| run.contains(&f.id)).all(|f| !matches!(f.s, crate::surf::Surf::Plane { .. }));
        if pipe && let Ok(m) = moved::grown(&self.body, by, &|f| !run.contains(&f.id)).and_then(right) {
            return Ok(self.pieces(m.body, m.from));
        }
        // (Plainly first, both: what a wall takes is found far slower.)
        let (one, all) = (|f: &F| faces.contains(&f.id), |f: &F| run.contains(&f.id));
        let more = run.len() > faces.len() && !pipe;
        let m = moved::pushed_plainly(&self.body, by, &one).and_then(right).or_else(|e| {
            let plainly = if more { moved::pushed_plainly(&self.body, by, &all).and_then(right) } else { Err(e.clone()) };
            // (What all of a bent run could not be made of, its walls and all,
            // one face of it is not either.)
            if pipe && self.body.faces.iter().any(|f| run.contains(&f.id) && matches!(f.s, Surf::Sheet(_))) {
                return Err(e);
            }
            plainly.or_else(|_| moved::pushed_by_walls(&self.body, by, &one, e.clone()).and_then(right)).or_else(|_| if more { moved::pushed_by_walls(&self.body, by, &all, e.clone()).and_then(right) } else { Err(e.clone()) })
        });
        let m = m.map_err(Error::Offset)?;
        Ok(self.pieces(m.body, m.from))
    }
    /// Faces turned about an axis (a point of it, its direction, and an angle in
    /// radians) and carried by a vector, the faces around them reaching them
    /// there.
    pub fn place_faces(&self, faces: &[u64], turn: Option<(DVec3, DVec3, f64)>, by: DVec3) -> Result<Vec<Solid>, Error> {
        let made = crate::hollow::together(|| self.place_by_all_ways(faces, turn, by))?;
        // (A turn alone tells no one way for all of them.)
        Ok(if turn.is_none() { self.without_crumbs(made, by.length()) } else { made })
    }
    fn place_by_all_ways(&self, faces: &[u64], turn: Option<(DVec3, DVec3, f64)>, by: DVec3) -> Result<Vec<Solid>, Error> {
        let part = |x: f64| turn.map_or(Tr::translation(by * x), |(o, d, a)| {
            let t = Tr::rotation(o, d, a * x);
            Tr { t: t.t + by * x, ..t }
        });
        if moved::unchanged(&self.body, &|f| faces.contains(&f.id), &part(1.0)) {
            return Err(Error::Unchanged);
        }
        // (Or what lies between them and where they go is taken off, or put
        // on, where edges or faces vanish on the way.)
        let m = moved::placed(&self.body, &|f| faces.contains(&f.id), &part).or_else(|e| {
            let goal = self.body.map(&part(1.0), true);
            let to: Vec<To> = self.body.faces.iter().zip(&goal.faces).map(|(f, g)| if faces.contains(&f.id) { To::Surf(g.s.clone()) } else { To::Same }).collect();
            moved::leant(&self.body, &to).ok().filter(|m| moved::likely(self.swept(faces, turn, by), m.body.volume() - self.body.volume(), &|| moved::arrived(&self.body, &|f| faces.contains(&f.id), &part(1.0), &[&m.body]))).ok_or(e)
        });
        let m = m.map_err(Error::Offset)?;
        Ok(self.pieces(m.body, m.from))
    }
    /// About how much comes or goes when faces are placed so: in all, and both
    /// ways taken together (see `moved::likely`).
    pub fn swept(&self, faces: &[u64], turn: Option<(DVec3, DVec3, f64)>, by: DVec3) -> [f64; 4] {
        let end = turn.map_or(Tr::translation(by), |(o, d, a)| { let t = Tr::rotation(o, d, a); Tr { t: t.t + by, ..t } });
        moved::swept(&self.body, &|f| faces.contains(&f.id), &end)
    }
    /// How much of the faces placed so is there on what was made of the body:
    /// of the one of which there is the least, from 0 to 1.
    pub fn arrived(&self, made: &[Solid], faces: &[u64], turn: Option<(DVec3, DVec3, f64)>, by: DVec3) -> f64 {
        let end = turn.map_or(Tr::translation(by), |(o, d, a)| { let t = Tr::rotation(o, d, a); Tr { t: t.t + by, ..t } });
        moved::arrived(&self.body, &|f| faces.contains(&f.id), &end, &made.iter().map(|s| &s.body).collect::<Vec<_>>())
    }
    /// Draft: the faces turned by an angle (radians) about where they meet
    /// the neutral plane, away from the pull.
    pub fn draft_faces(&self, faces: &[u64], pull: DVec3, point: DVec3, normal: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
        let faces = moved::halves(&self.body, faces);
        let m = crate::hollow::together(|| moved::draft(&self.body, &|f| faces.contains(&f.id), pull, point, normal, angle)).map_err(Error::Validation)?;
        // Leaned in farther than the wall behind it is thick, it would come out on
        // the other side.
        if self.body.closed() {
            let now = |f: &F| m.from.iter().filter(|p| p[1] == f.id).find_map(|p| m.body.faces.iter().find(|g| g.id == p[0]));
            // (Of thin parts all of whose sides lean a face may be gone altogether:
            // only where the body goes through itself.)
            let out = self.body.faces.iter().filter(|f| faces.contains(&f.id)).take(40).filter_map(|f| now(f).map(|g| (f, g))).any(|(f, g)| {
                // (By its edges as well: only one end of it may, or it may reach far
                // past all of the body before it meets the next face.)
                let rim = g.cos().flat_map(|c| [c.from().p, c.e.mid()]).map(|q| (f.s.foot(q), q));
                f.inners(9).into_iter().map(|p| (p, g.s.foot(p))).chain(rim).any(|(p, q)| (q - p).dot(f.normal(p)) < -1e-3 && self.body.at(q) == Side::Out)
            });
            let out = out || moved::through(&m, &faces.iter().copied().collect());
            if out && crate::boolean::crosses_itself(&m.body, crate::math::TOL) {
                return Err(Error::Validation("the wall behind a face is no thicker than it would lean".into()));
            }
        }
        Ok(self.pieces(m.body, m.from))
    }
    /// The faces taken away; what is left may be open.
    pub fn without_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
        let left: Vec<F> = self.body.faces.iter().filter(|f| !ids.contains(&f.id)).cloned().collect();
        if left.is_empty() {
            return Err(Error::Validation("no face is left".into()));
        }
        let from = left.iter().map(|f| [f.id, f.id]).collect();
        Ok(self.pieces(Body::new(left), from))
    }
    /// The faces taken away, and those around them made to meet.
    pub fn heal_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
        let to: Vec<To> = self.body.faces.iter().map(|f| if ids.contains(&f.id) { To::Gone } else { To::Same }).collect();
        let whole = |m: crate::boolean::Made| self.whole(&m).then_some(m).ok_or_else(|| APART.to_string());
        let m = moved::change(&self.body, &to).and_then(whole).or_else(|e| crate::mend::closed_up(&self.body, ids).and_then(whole).map_err(|_| e)).map_err(Error::Validation)?;
        Ok(self.pieces(m.body, m.from))
    }
    /// Has it not come apart? Without the neck between two knobs each of them
    /// closes by itself, but that is not what was meant.
    fn whole(&self, m: &crate::boolean::Made) -> bool {
        let shells = |b: &Body| b.shells().len();
        let solids = |b: &Body| self.pieces(b.clone(), vec![]).len();
        shells(&m.body) <= shells(&self.body) || solids(&m.body) <= solids(&self.body)
    }
    /// The same where a wall of a pocket or of a boss is given, whose sides
    /// run on beside each other and never meet: all of it goes then, rather
    /// than that the gap is closed by faces from elsewhere.
    pub fn delete_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
        self.deleted(ids, &mut None)
    }
    /// What `delete_faces` and `heal_faces` give, in one go: what takes long is
    /// the same for both.
    pub fn delete_and_heal_faces(&self, ids: &[u64]) -> (Option<Vec<Solid>>, Result<Vec<Solid>, Error>) {
        let mut healed = None;
        let deleted = self.deleted(ids, &mut healed).ok();
        let healed = match healed {
            Some(m) => m.map(|m| self.pieces(m.body, m.from)).map_err(Error::Validation),
            None => deleted.clone().ok_or_else(|| Error::Validation("the faces around it cannot close the gap".into())),
        };
        (deleted, healed)
    }
    /// `healed`: gets what is there with the gap alone closed, if that is not
    /// what is given back.
    fn deleted(&self, ids: &[u64], healed: &mut Option<crate::make::Res<crate::boolean::Made>>) -> Result<Vec<Solid>, Error> {
        let b = &self.body;
        let met = |ids: &[u64]| {
            let to: Vec<To> = b.faces.iter().map(|f| if ids.contains(&f.id) { To::Gone } else { To::Same }).collect();
            moved::change(b, &to)
        };
        let why = match met(ids) {
            Ok(m) if self.whole(&m) => return Ok(self.pieces(m.body, m.from)),
            Ok(_) => APART.into(),
            Err(e) => e,
        };
        let closed = crate::mend::closed_up(b, ids).and_then(|m| self.whole(&m).then_some(m).ok_or_else(|| APART.into()));
        *healed = Some(closed.clone().map_err(|_| why.clone()));
        // They, and those that share an edge with them.
        let uses = b.uses();
        let meet: Vec<Vec<u64>> = uses.values().map(|u| u.iter().map(|x| b.faces[x.0].id).collect()).collect();
        let beside = |ids: &[u64]| -> HashSet<u64> { meet.iter().filter(|u| u.iter().any(|x| ids.contains(x))).flatten().copied().collect() };
        // All others are there still, and those not beside them as they were.
        // (`met`: those beside them may be gone, as the other walls of a slot
        // are that is filled, and further ones may be cut by what grew, but
        // not away.)
        let calmly = |m: &crate::boolean::Made, ids: &[u64], met: bool| {
            let beside = beside(ids);
            b.faces.iter().filter(|f| !ids.contains(&f.id)).all(|f| {
                let now: f64 = m.body.faces.iter().filter(|g| g.id == f.id || m.from.iter().any(|p| p[0] == g.id && p[1] == f.id)).map(|g| g.props().area()).sum();
                let was = f.props().area();
                if beside.contains(&f.id) { met || now > 0.0 } else if met { now > 0.0 } else { (now - was).abs() < 1e-6 * was.max(1e-3) }
            })
        };
        let calm = |m: &crate::boolean::Made, ids: &[u64]| calmly(m, ids, false);
        // (Only a closed body will do: the volume of one that is not says
        // nothing.)
        let shut = |m: &crate::boolean::Made| m.body.closed() && self.whole(m);
        if let Ok(m) = &closed
            && shut(m)
            && calm(m, ids)
        {
            return Ok(self.pieces(m.body.clone(), m.from.clone()));
        }
        // (Where the gap alone can be closed, what hangs together with it by
        // the dozen is not what was meant.)
        let most = if closed.as_ref().is_ok_and(|m| shut(m) && calmly(m, ids, true)) { 16 } else { usize::MAX };
        let mut sets: Vec<(Vec<u64>, bool)> = vec![];
        for smooth in [false, true] {
            for inward in [true, false] {
                let s = self.feature(ids, inward, smooth);
                if s.len() > ids.len() && s.len() <= most && s.len() * 2 <= b.faces.len() + 2 && !sets.iter().any(|x| x.0 == s) {
                    sets.push((s, inward));
                }
            }
        }
        // One wall of a groove that is cut open at its ends, where nearly all of
        // the body hangs together with it: its floor and the wall across.
        if sets.is_empty() && let [id] = ids && let Some(f) = b.faces.iter().find(|f| f.id == *id) && let Surf::Plane { .. } = f.s {
            let n = f.normal(f.inner());
            // The faces beside one over an edge where the body is cut in.
            let hollow = |f: &crate::topo::F| -> Vec<&crate::topo::F> {
                f.cos().filter_map(|c| blend::seam(b, &uses, &c.e)).filter(|s| !s.convex).filter_map(|s| s.f.iter().map(|g| g.id).find(|i| *i != f.id)).filter_map(|i| b.faces.iter().find(|g| g.id == i)).collect()
            };
            for floor in hollow(f) {
                for g in hollow(floor) {
                    let s = (vec![f.id, floor.id, g.id], true);
                    if matches!(g.s, Surf::Plane { .. }) && g.normal(g.inner()).dot(n) < -0.999 && (g.inner() - f.inner()).dot(n) > 0.0 && !sets.contains(&s) {
                        sets.push(s);
                    }
                }
            }
        }
        let area = |m: &crate::boolean::Made, f: &crate::topo::F| m.body.faces.iter().filter(|g| g.id == f.id || m.from.iter().any(|p| p[0] == g.id && p[1] == f.id)).map(|g| g.props().area()).sum::<f64>();
        // What grew up to a wall that lies in one plane with it is one face with
        // that now.
        let as_one = |m: crate::boolean::Made| -> crate::boolean::Made {
            let grew: HashSet<u64> = b.faces.iter().filter(|f| area(&m, f) > f.props().area() * (1.0 + 1e-6)).map(|f| f.id).collect();
            let of = |id: u64| m.from.iter().filter(move |p| p[0] == id).map(|p| p[1]);
            let (body, new) = crate::clean::clean_if(&m.body, &|f, g| of(f.id).chain(of(g.id)).any(|o| grew.contains(&o)));
            if grew.is_empty() || body.faces.len() == m.body.faces.len() || !body.closed() || (body.volume() - m.body.volume()).abs() > 1e-9 * m.body.volume() {
                return m;
            }
            let from: HashSet<[u64; 2]> = new.iter().flat_map(|n| of(n[1]).map(move |o| [n[0], o])).collect();
            crate::boolean::Made { body, from: from.into_iter().collect(), loose: m.loose }
        };
        // A pocket is filled and a boss taken off, not the other way about; nor
        // is another body made of it.
        let size = b.volume();
        let fits = |m: &crate::boolean::Made, s: &(Vec<u64>, bool)| {
            let more = m.body.volume() - size;
            shut(m) && calm(m, &s.0) && if s.1 { more > 0.0 && more < size * 4.0 } else { more < 0.0 && more > size * -0.5 }
        };
        // A hole is filled and a pin taken off if it is their round wall that
        // was given. Of the others that will do, the one that changes the least.
        // (The bottom of a groove round a rod is no pin.)
        let groove = |f: &crate::topo::F| !f.flip && f.cos().all(|c| blend::seam(b, &uses, &c.e).is_none_or(|s| !s.convex));
        let mut round = b.faces.iter().filter(|f| ids.contains(&f.id)).map(|f| (matches!(f.s, Surf::Cylinder { .. }) && !groove(f)).then_some(f.flip));
        let first = round.next().flatten().filter(|x| round.all(|y| y == Some(*x)));
        let more = |m: &crate::boolean::Made| m.body.volume() - size;
        let right = |m: &crate::boolean::Made| first.is_none_or(|hole| (more(m) > 0.0) == hole);
        let made = |s: &(Vec<u64>, bool)| met(&s.0).ok().filter(|m| fits(m, s)).or_else(|| crate::mend::closed_up_by(b, &s.0, &[if s.1 { crate::boolean::Op::Join } else { crate::boolean::Op::Cut }]).ok().filter(|m| fits(m, s)));
        // (Those that fill where a pin was given, or take off where a hole
        // was, count only when nothing else will do: they are worked out then.)
        let wrong = |s: &(Vec<u64>, bool)| first.is_some_and(|hole| s.1 != hole);
        let likely: Vec<(Vec<u64>, bool)> = sets.iter().filter(|s| !wrong(s)).cloned().collect();
        let all: Vec<crate::boolean::Made> = crate::many::spread(&likely, made).into_iter().flatten().collect();
        let (mut all, mut other): (Vec<_>, Vec<_>) = all.into_iter().partition(|m| right(m));
        // (That the gap alone is closed counts with them.)
        if let Ok(m) = &closed
            && shut(m)
            && right(m)
            && calmly(m, ids, true)
        {
            all.push(m.clone());
        }
        if all.is_empty() {
            other.extend(sets.iter().filter(|s| wrong(s)).filter_map(made));
            all = match closed {
                Ok(m) if shut(&m) && (right(&m) || other.is_empty()) => vec![m],
                _ => other,
            };
            // (Last, a gap filled as far as the next wall across it, which
            // covers a part of that and of what else it runs along. The hole of
            // a thin bush may be many times what is round it.)
            let limit = size * if first == Some(true) { 16.0 } else { 2.0 };
            if all.is_empty() {
                let across = |s: &(Vec<u64>, bool)| {
                    let mut ids = s.0.clone();
                    for _ in 0..4 {
                        let m = crate::mend::closed_up_by(b, &ids, &[crate::boolean::Op::Join]).ok()?;
                        let near = beside(&ids);
                        let grown = |f: &&crate::topo::F| !ids.contains(&f.id) && area(&m, f) > f.props().area() * (1.0 + 1e-6);
                        // (A hollow round that went on along the gap would stay as a
                        // tunnel through what was filled in: it goes as well.)
                        let round: Vec<u64> = b.faces.iter().filter(|f| near.contains(&f.id) && f.flip && matches!(f.s, Surf::Cylinder { .. })).filter(grown).map(|f| f.id).collect();
                        if !round.is_empty() {
                            ids.extend(round);
                            continue;
                        }
                        let more = m.body.volume() - size;
                        let good = shut(&m) && right(&m) && !b.faces.iter().filter(|f| !near.contains(&f.id)).any(|f| grown(&f)) && calmly(&m, &ids, true) && more > 0.0 && more < limit;
                        return good.then_some(m);
                    }
                    None
                };
                all = sets.iter().filter(|s| s.1).filter_map(across).collect();
            }
        }
        // A strip between a round and an edge, just as wide as the round: that
        // rolls on over it when the edge is rounded by as much.
        if all.is_empty() && let [id] = ids && let Some(f) = b.faces.iter().find(|f| f.id == *id) {
            let round = f.cos().flat_map(|c| &uses[&Arc::as_ptr(&c.e)]).map(|u| &b.faces[u.0]).find_map(|g| match g.s {
                Surf::Cylinder { r, .. } if !g.flip && f.cos().any(|c| g.cos().any(|d| Arc::ptr_eq(&c.e, &d.e)) && f.normal(c.e.mid()).dot(g.normal(c.e.mid())) > 1.0 - 1e-6) => Some(r),
                _ => None,
            });
            if let Some(r) = round {
                all = f.cos().filter(|c| blend::seam(b, &uses, &c.e).is_some_and(|s| s.convex)).filter_map(|c| blend::blend(b, &[(c.e.clone(), Cut::Round(r, r))]).ok()).filter(|m| shut(m) && calm(m, ids) && area(m, f) == 0.0).collect();
            }
        }
        let m = as_one(all.into_iter().min_by(|x, y| more(x).abs().total_cmp(&more(y).abs())).ok_or(Error::Validation(why))?);
        Ok(self.pieces(m.body, m.from))
    }
    /// The faces that hang together with these over edges where the body is cut
    /// in (the walls of a pocket), or over those where it stands out (the sides
    /// of a boss); and over smooth ones too, or not.
    fn feature(&self, ids: &[u64], inward: bool, smooth: bool) -> Vec<u64> {
        let (b, uses) = (&self.body, self.body.uses());
        let mut all: Vec<usize> = (0..b.faces.len()).filter(|i| ids.contains(&b.faces[*i].id)).collect();
        let mut k = 0;
        while k < all.len() {
            let f = &b.faces[all[k]];
            for c in f.cos() {
                let p = c.e.mid();
                let n = f.normal(p);
                for u in &uses[&Arc::as_ptr(&c.e)] {
                    if all.contains(&u.0) {
                        continue;
                    }
                    let m = b.faces[u.0].normal(p);
                    let turn = m.dot(n.cross(c.dir(c.e.nearest(p))));
                    if if turn.abs() < 2e-3 { smooth && m.dot(n) > 0.0 } else { (turn > 0.0) == inward } {
                        all.push(u.0);
                    }
                }
            }
            k += 1;
        }
        all.sort();
        all.into_iter().map(|i| b.faces[i].id).collect()
    }
}

// ---------- through sections ----------

/// Each section's edges in order, and whether it closes.
fn sections<'a>(s: impl IntoIterator<Item = Vec<&'a Edge>>) -> Result<Vec<(Vec<Piece>, bool)>, String> {
    s.into_iter()
        .map(|e| {
            let p: Vec<Piece> = e.into_iter().map(Edge::piece).collect();
            let mut c = crate::make::chains(&p, 1e-5);
            if c.len() != 1 {
                return Err(format!("a section is {} chains of edges, not one", c.len()));
            }
            let (l, closed) = c.remove(0);
            Ok((l.iter().map(|c| if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() }).collect(), closed))
        })
        .collect()
}

/// The chains some edges make, each with whether it closes.
pub(crate) fn chained<'a>(e: impl IntoIterator<Item = &'a Edge>) -> Vec<(Vec<Piece>, bool)> {
    let p: Vec<Piece> = e.into_iter().map(Edge::piece).collect();
    crate::make::chains(&p, 1e-5).into_iter().map(|(l, closed)| (l.iter().map(|c| if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() }).collect(), closed)).collect()
}

fn path<'a>(e: impl IntoIterator<Item = &'a Edge>) -> Result<(Vec<Piece>, bool), String> {
    let mut c = chained(e);
    if c.len() != 1 {
        return Err(format!("the path is {} chains, not one", c.len()));
    }
    Ok(c.remove(0))
}

fn turning(o: ProfileOrient<'_>) -> Result<Turning, String> {
    Ok(match o {
        ProfileOrient::Fixed => Turning::None,
        ProfileOrient::Torsion => Turning::With,
        ProfileOrient::Up(u) => u.try_normalize().map_or(Turning::With, Turning::About),
        ProfileOrient::Auxiliary(_) => return Err("a path beside the path is not in this kernel".into()),
    })
}

impl Solid {
    /// Through closed sections, smoothly or (`ruled`) straight from one to
    /// the next.
    pub fn loft<'a, I: IntoIterator<Item = &'a Edge>, S: IntoIterator<Item = I>>(s: S, ruled: bool) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.into_iter().map(|s| s.into_iter().collect()))?)?;
            skin::lofted(&s, round, ruled, [None; 2])
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// The same, perhaps from a point or to one.
    pub fn loft_tips(s: &[Vec<Edge>], ruled: bool, start: Option<DVec3>, end: Option<DVec3>) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.iter().map(|s| s.iter().collect()))?)?;
            skin::lofted(&s, round, ruled, [start, end])
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// The wall between two lofts, the second within the first.
    pub fn thin_loft(outer: &[Vec<Edge>], inner: &[Vec<Edge>], ruled: bool, cap_ends: bool) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let side = |s: &[Vec<Edge>], all| Ok::<_, String>(skin::matched_by(sections(s.iter().map(|s| s.iter().collect()))?, all)?.0);
            let (mut a, mut b) = (side(outer, true)?, side(inner, true)?);
            if a[0].len() != b[0].len() {
                (a, b) = (side(outer, false)?, side(inner, false)?);
            }
            skin::wall(&a, &b, ruled, cap_ends)
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// A body of triangles, its flat parts one face each; open if they do
    /// not enclose a space. `points` are coordinates, three for each.
    pub fn from_triangles(points: &[f64], triangles: &[u32]) -> Result<Vec<Solid>, Error> {
        let p: Vec<DVec3> = points.chunks_exact(3).map(DVec3::from_slice).collect();
        let t: Vec<[u32; 3]> = triangles.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
        Ok(vec![crate::given::triangles(&p, &t).map_err(Error::Validation)?.into()])
    }
    /// Solids from their boundary as numbers. `vertices`: x y z each. An edge
    /// begins at each of `edge_at` in `edge_data`: its kind (0 line, 1
    /// circle, 2 spline), start, end, then a line's origin, direction and
    /// length; a circle's centre, axis, reference direction and radius; a
    /// spline's degree, counts of points and knots, points and knots. So do
    /// faces: kind (0 plane, 1 cylinder, 2 cone, 3 sphere, 4 torus), is its
    /// normal the way out, origin, axis, reference direction, two numbers
    /// (radius and half angle, or major and minor radius), the count of
    /// loops, and each as its count of edges and (edge, forward) of each.
    pub fn from_boundary(vertices: &[f64], edge_data: &[f64], edge_at: &[u32], face_data: &[f64], face_at: &[u32], tolerance: f64) -> Result<Vec<Solid>, Error> {
        let b = crate::given::boundary(vertices, edge_data, edge_at, face_data, face_at, tolerance).map_err(Error::Validation)?;
        let s: Solid = b.into();
        let v = s.pieces(s.body.clone(), vec![]);
        v.iter().map(Solid::clean).collect()
    }
    /// A closed profile along a path.
    pub fn sweep<'a, 'b>(profile: impl IntoIterator<Item = &'a Edge>, spine: impl IntoIterator<Item = &'b Edge>, orient: ProfileOrient<'_>) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (p, closed) = path(spine)?;
            sweep::sweep(&crate::api::profile_faces(profile)?, &p, closed, turning(orient)?)
        };
        Ok(go().map_err(Error::Sweep)?.into())
    }
    pub fn surf_sweep<'a>(profile: impl IntoIterator<Item = &'a Edge>, spine: impl IntoIterator<Item = &'a Edge>, up: DVec3) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Vec<Solid>, String> {
            let (p, closed) = path(spine)?;
            chained(profile).iter().map(|(c, round)| Ok(sweep::surface(c, *round, &p, closed, turning(ProfileOrient::Up(up))?)?.into())).collect()
        };
        go().map_err(Error::Sweep)
    }
    /// Open surfaces, one for each chain of the profile.
    pub fn extrude_surface<'a>(profile: impl IntoIterator<Item = &'a Edge>, dir: DVec3) -> Result<Vec<Solid>, Error> {
        let (c, a, b) = Curve::line(DVec3::ZERO, dir).ok_or_else(|| Error::Extrude("no way to go".into()))?;
        let line = [Piece { c, a, b }];
        chained(profile).iter().map(|(c, round)| Ok(sweep::surface(c, *round, &line, false, Turning::None).map_err(Error::Extrude)?.into())).collect()
    }
    pub fn surf_revolve<'a>(profile: impl IntoIterator<Item = &'a Edge>, o: DVec3, d: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
        chained(profile).iter().map(|(c, round)| Ok(sweep::turned(c, *round, o, d, angle).map_err(Error::Revolve)?.into())).collect()
    }
    /// Closed loops in one plane filled.
    pub fn surf_planar<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<Solid>, Error> {
        Ok(crate::api::profile_faces(edges).map_err(Error::Validation)?.into_iter().map(|f| Body::new(vec![f]).into()).collect())
    }
    /// A square of a plane, this far to each side.
    pub fn surf_plane(o: DVec3, n: DVec3, size: f64) -> Result<Solid, Error> {
        if n.length() < 1e-12 || !(size > 1e-9) {
            return Err(Error::Validation("that is no plane".into()));
        }
        let f = Frame::new(o, n);
        let s = size;
        let p = [(-s, -s), (s, -s), (s, s), (-s, s)].map(|(x, y)| f.world(DVec3::new(x, y, 0.0)));
        Ok(Solid::surf_planar(&Edge::polygon(&p)?)?.remove(0))
    }
    /// An open surface through sections, closed or open ones.
    pub fn surf_loft(s: &[Vec<Edge>], ruled: bool) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.iter().map(|s| s.iter().collect()))?)?;
            Ok(Body::new(skin::weave(&skin::loft(&s, round, ruled, [None; 2])?).faces))
        };
        Ok(vec![go().map_err(Error::Loft)?.into()])
    }
}

// ---------- points moved ----------

impl Solid {
    /// A face pushed out here and there, its rim staying as it is. Seven
    /// numbers each: the place in its parameters, from 0 to 1, how far, how
    /// widely, and a point that, unless NaN, gives the place instead.
    pub fn freeform(&self, face: u64, bumps: &[f64]) -> Result<Vec<Solid>, Error> {
        let i = self.body.faces.iter().position(|f| f.id == face).ok_or_else(|| Error::Validation("select one face".into()))?;
        let (b, from) = crate::bent::freeform(&self.body, i, bumps).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// Faces (all if none are given) divided where a surface crosses them.
    pub fn split_faces(&self, faces: &[u64], tool: &Solid) -> Result<Vec<Solid>, Error> {
        let only: Vec<usize> = (0..self.body.faces.len()).filter(|i| faces.is_empty() || faces.contains(&self.body.faces[*i].id)).collect();
        let (b, from) = crate::bent::split(&self.body, &tool.body, Some(&only)).map_err(Error::Validation)?;
        if b.faces.len() == self.body.faces.len() {
            return Err(Error::Validation("the sketch does not cross the faces".into()));
        }
        Ok(self.pieces(b, from))
    }
    /// 0 bend, 1 twist, 2 taper, 3 stretch. `n`: origin, x, z (nine numbers),
    /// then the planes it happens between, the one that stays, the amount,
    /// and whether faces end at each of the two planes.
    /// 4 larger or smaller along x, y and z: three factors instead of the planes.
    pub fn flex(&self, kind: u32, n: &[f64; 15]) -> Result<Vec<Solid>, Error> {
        let v = |i: usize| DVec3::from_slice(&n[i..i + 3]);
        if kind == 4 {
            let (b, from) = crate::bent::scale(&self.body, v(0), v(3), v(6), v(9)).map_err(Error::Validation)?;
            return Ok(self.pieces(b, from));
        }
        let (b, from) = crate::bent::flex(&self.body, kind, v(0), v(3), v(6), [n[9], n[10]], n[11], n[12], [n[13] != 0.0, n[14] != 0.0]).map_err(Error::Validation)?;
        // (Bent far enough, what lies beyond the bend comes round into itself.
        // To look for that takes long where all faces are splines.)
        if !crate::bent::flex_parts(&self.body, kind, v(0), v(3), v(6), [n[9], n[10]], n[11], n[12]) && crate::boolean::crosses_itself(&b, ON) {
            return Err(Error::Validation("the body would run into itself. Bend less, or over a longer span".into()));
        }
        Ok(self.pieces(b, from))
    }
    /// 0 point: the point, the push (a vector), the radius and the stiffness
    /// power. 1 curve to curve: the radius, the power, the spacing of the
    /// samples, then pairs of samples, six numbers each: where a curve is and
    /// where it goes.
    pub fn deform(&self, kind: u32, n: &[f64]) -> Result<Vec<Solid>, Error> {
        let (b, from) = crate::bent::deform(&self.body, kind, n).map_err(Error::Validation)?;
        if !crate::bent::push_parts(kind, n) && crate::boolean::crosses_itself(&b, ON) {
            return Err(Error::Validation("the body would run into itself. Push less, or over a larger radius".into()));
        }
        Ok(self.pieces(b, from))
    }
}

// ---------- surfaces ----------

impl Solid {
    fn listed<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<E>, Error> {
        let v: Option<Vec<E>> = edges.into_iter().map(|e| self.own(e)).collect();
        v.filter(|v| !v.is_empty()).ok_or_else(|| Error::Validation("an edge of another body".into()))
    }
    /// What a loop drawn on a cylinder encloses, from radius `r1` to `r2`.
    /// `data`: for each piece of it the count of its points, then those, as
    /// an angle and a height each. It goes round counterclockwise.
    pub fn wrapped(origin: DVec3, axis_z: DVec3, axis_x: DVec3, r1: f64, r2: f64, data: &[f64]) -> Result<Solid, Error> {
        let f = Frame::with_x(origin, axis_z.normalize(), axis_x);
        let s = [r1, r2].map(|r| Surf::Cylinder { f, r });
        Ok(sheets::wrapped(s, data, r1.max(1e-3)).map_err(Error::Validation)?.into())
    }
    /// The same on a cone, from `t1` to `t2` away from it. The second of each
    /// pair goes along the cone.
    #[allow(clippy::too_many_arguments)]
    pub fn wrapped_cone(origin: DVec3, axis_z: DVec3, axis_x: DVec3, radius: f64, semi: f64, t1: f64, t2: f64, data: &[f64]) -> Result<Solid, Error> {
        let z = axis_z.normalize();
        let (sin, cos) = semi.sin_cos();
        let s = [t1, t2].map(|t| Surf::Cone { f: Frame::with_x(origin - z * (t * sin), z, axis_x), r: radius + t * cos, k: sin / cos });
        let mut d = data.to_vec();
        let mut i = 0;
        while i < d.len() {
            let n = d[i] as usize;
            (0..n).for_each(|j| if let Some(v) = d.get_mut(i + 2 + 2 * j) { *v *= cos });
            i += 1 + 2 * n;
        }
        Ok(sheets::wrapped(s, &d, radius.max(1e-3)).map_err(Error::Validation)?.into())
    }
    /// Edges of an open surface rounded or beveled.
    pub fn surface_fillet<'a>(&self, radius: f64, chamfer: bool, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        if !(radius > 1e-6) {
            return Err(Error::Fillet("the size must be above zero".into()));
        }
        let cuts: Vec<(E, Cut)> = self.listed(edges)?.into_iter().map(|e| (e, if chamfer { Cut::Slope(radius, radius) } else { Cut::Round(radius, radius) })).collect();
        let (b, from) = sheets::blended(&self.body, &cuts).map_err(if chamfer { Error::Chamfer } else { Error::Fillet })?;
        Ok(self.made(b, from))
    }
    /// What lies between a surface and the one at this distance from it.
    pub fn thicken(&self, thickness: f64) -> Result<Vec<Solid>, Error> {
        Ok(sheets::thicken(&self.body, thickness).map_err(Error::Validation)?.into_iter().map(|(b, from)| self.made(b, from)).collect())
    }
    /// Through curves of two directions that cross each other.
    pub fn surf_network(one: &[Vec<Edge>], two: &[Vec<Edge>]) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Body, String> {
            let side = |s: &[Vec<Edge>]| s.iter().map(|s| Ok(path(s)?.0)).collect::<Result<Vec<_>, String>>();
            sheets::network(side(one)?, side(two)?)
        };
        Ok(vec![go().map_err(Error::Validation)?.into()])
    }
    /// A closed rim filled in, `tangent` to the faces around it. If those
    /// stand square to it, it rises like a dome: `height` (0: as it comes).
    pub fn surf_fill<'a>(edges: impl IntoIterator<Item = &'a Edge>, around: &[Solid], tangent: bool, height: f64) -> Result<Vec<Solid>, Error> {
        let rim: Vec<Piece> = edges.into_iter().map(Edge::piece).collect();
        let around: Vec<Body> = around.iter().map(|s| s.body.clone()).collect();
        Ok(vec![sheets::fill(&rim, &around, tangent, height).map_err(Error::Validation)?.into()])
    }
    /// Some of its faces as surfaces, this far along their normals.
    pub fn surf_offset(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::offset(&self.body, faces, by).map_err(Error::Offset)?;
        Ok(self.pieces(b, from))
    }
    /// 0: square to the faces, 1: going on from them, 2: along `dir`.
    pub fn surf_ruled<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64, mode: u32, dir: DVec3) -> Result<Vec<Solid>, Error> {
        let b = sheets::ruled(&self.body, &self.listed(edges)?, length, mode, dir).map_err(Error::Validation)?;
        Ok(self.pieces(b, vec![]))
    }
    /// A surface that goes on past these of its edges.
    pub fn surf_extend<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::extended(&self.body, &self.listed(edges)?, length).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// Surfaces joined where their edges are no farther apart than this.
    pub fn surf_knit(bodies: &[Solid], tolerance: f64) -> Result<Vec<Solid>, Error> {
        let all: Vec<F> = bodies.iter().flat_map(|b| b.body.faces.iter().cloned()).collect();
        if all.is_empty() {
            return Err(Error::Validation("there is nothing to knit".into()));
        }
        let (b, from) = sheets::knit(&all, tolerance);
        let mut v = Solid::from(Body::default()).pieces(b, vec![]);
        for s in &mut v {
            for b in bodies {
                s.colored_as(b, &from);
            }
        }
        Ok(v)
    }
    /// What lies in front of the tool (outside of it, if it closes), or the
    /// other part.
    pub fn surf_trim(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::trim(&self.body, &tool.body, other).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// The same of a solid: closed where it was cut.
    pub fn surf_cut(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
        let (v, from) = sheets::cut(&self.body, &tool.body, other).map_err(Error::Validation)?;
        Ok(v.into_iter().map(|b| self.made(b, from.clone())).collect())
    }
    /// Faces without their holes, or as far as their surfaces go.
    pub fn surf_untrim(&self, faces: &[u64], holes_only: bool) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::untrimmed(&self.body, faces, holes_only);
        Ok(self.pieces(b, from))
    }
    /// All that some surfaces divide it into.
    pub fn surf_pieces(&self, tools: &[Solid]) -> Result<Vec<Solid>, Error> {
        let (v, from) = sheets::pieces(&self.body, &tools.iter().map(|t| t.body.clone()).collect::<Vec<_>>());
        Ok(v.into_iter().map(|b| self.made(b, from.clone())).collect())
    }
    /// The solid each face passes through on its way.
    pub fn surf_prism(&self, by: DVec3) -> Result<Vec<Solid>, Error> {
        Ok(sheets::prism(&self.body, by).map_err(Error::Extrude)?.into_iter().map(Solid::from).collect())
    }
    /// Curves carried along a direction, both ways, onto some faces.
    pub fn project_edges<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, faces: &[u64], dir: DVec3) -> Result<Vec<Edge>, Error> {
        let curves: Vec<Piece> = edges.into_iter().map(Edge::piece).collect();
        let faces: Vec<F> = self.body.faces.iter().filter(|f| faces.contains(&f.id)).cloned().collect();
        Ok(sheets::projected(&curves, &faces, dir).map_err(Error::Validation)?.into_iter().map(|e| Edge { e }).collect())
    }
}
