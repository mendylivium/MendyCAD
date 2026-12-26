//! Open surfaces: joined along their edges, trimmed, carried on, filled in
//! and made thick.

use crate::bent;
use crate::blend::{self, Cut};
use crate::boolean::{At, broken, broken_in, sound};
use crate::curve::Curve;
use crate::make::{Piece, Res, back, chains, flat_faces, plane_of};
use crate::math::*;
use crate::moved;
use crate::nurbs::{End, Spline, slopes};
use crate::skin::{self, strip};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DVec2, DVec3};
use crate::hash::{HashMap, HashSet};
use std::sync::Arc;

type From = Vec<[u64; 2]>;

// ---------- joined ----------

/// Faces whose edges lie on each other made to share them, and to look the
/// same way.
pub fn knit(all: &[F], tol: f64) -> (Body, From) {
    let b = Body::new(all.to_vec());
    let uses = b.uses();
    let es = b.edges();
    let free = |e: &E| uses[&Arc::as_ptr(e)].len() == 1;
    // Vertices of open edges that are as good as one.
    let mut rep: HashMap<*const Vert, V> = HashMap::default();
    let mut loose: Vec<V> = vec![];
    for e in es.iter().filter(|e| free(e)) {
        for v in &e.v {
            if !loose.iter().any(|w| Arc::ptr_eq(v, w)) {
                loose.push(v.clone());
            }
        }
    }
    loose.sort_by(|a, b| a.p.x.total_cmp(&b.p.x));
    for i in 0..loose.len() {
        let near = loose[..i].iter().rev().take_while(|w| loose[i].p.x - w.p.x <= tol).filter(|w| w.p.distance(loose[i].p) <= tol).min_by(|a, b| a.p.distance(loose[i].p).total_cmp(&b.p.distance(loose[i].p)));
        let r = near.map_or(loose[i].clone(), |w| rep[&Arc::as_ptr(w)].clone());
        rep.insert(Arc::as_ptr(&loose[i]), r);
    }
    let at = |v: &V| rep.get(&Arc::as_ptr(v)).unwrap_or(v).clone();
    let mut kept: Vec<V> = loose.iter().map(&at).collect();
    kept.dedup_by(|a, b| Arc::ptr_eq(a, b));
    // Edges that know best what they are come first.
    let mut order: Vec<&E> = es.iter().collect();
    order.sort_by_key(|e| matches!(e.c, Curve::Spline(_)));
    let mut pool: HashMap<(u64, u64), Vec<(E, usize)>> = HashMap::default();
    let mut now: HashMap<*const Edg, Vec<(E, bool)>> = HashMap::default();
    for e in order {
        let ends = [at(&e.v[0]), at(&e.v[1])];
        let same = Arc::ptr_eq(&ends[0], &e.v[0]) && Arc::ptr_eq(&ends[1], &e.v[1]);
        if !free(e) {
            let n = if same { e.clone() } else { edge(e.c.clone(), e.a, e.b, ends[0].clone(), ends[1].clone()) };
            now.insert(Arc::as_ptr(e), vec![(n, true)]);
            continue;
        }
        let bounds = e.bbox().grow(tol);
        let mut cut: Vec<(f64, V)> = vec![(e.a, ends[0].clone()), (e.b, ends[1].clone())];
        for v in kept.iter().filter(|v| bounds.has(v.p) && !ends.iter().any(|w| Arc::ptr_eq(v, w))) {
            let (t, d) = e.near(v.p);
            if d <= tol {
                cut.push((t, v.clone()));
            }
        }
        cut.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = vec![];
        for w in cut.windows(2) {
            let [(a, p), (b, q)] = w else { continue };
            if Arc::ptr_eq(p, q) && !e.closed() && e.c.length(*a, *b) < tol * 4.0 {
                continue;
            }
            let list = pool.entry((p.id.min(q.id), p.id.max(q.id))).or_default();
            let hit = list.iter_mut().find(|(o, n)| *n == 1 && o.c.same_path(o.a, o.b, &e.c, *a, *b, tol * 2.0) && e.c.same_path(*a, *b, &o.c, o.a, o.b, tol * 2.0));
            if let Some((o, n)) = hit {
                *n += 1;
                let m = 0.5 * (a + b);
                let fwd = if Arc::ptr_eq(p, q) { o.c.tangent(o.near(e.c.p(m)).0).dot(e.c.tangent(m)) > 0.0 } else { Arc::ptr_eq(&o.v[0], p) };
                out.push((o.clone(), fwd));
                continue;
            }
            let n = if same && cut.len() == 2 { e.clone() } else { edge(e.c.clone(), *a, *b, p.clone(), q.clone()) };
            list.push((n.clone(), 1));
            out.push((n, true));
        }
        now.insert(Arc::as_ptr(e), out);
    }
    let faces: Vec<F> = all
        .iter()
        .map(|f| {
            let same = f.cos().all(|c| matches!(&now[&Arc::as_ptr(&c.e)][..], [(e, true)] if Arc::ptr_eq(e, &c.e)));
            if same {
                return f.clone();
            }
            let turn = |c: &Co| {
                let mut v: Loop = now[&Arc::as_ptr(&c.e)].iter().map(|(e, d)| Co::new(e, *d == c.fwd)).collect();
                if !c.fwd {
                    v.reverse();
                }
                v
            };
            face(f.s.clone(), f.flip, f.loops.iter().map(|l| l.iter().flat_map(turn).collect::<Loop>()).filter(|l| !l.is_empty()).collect())
        })
        .collect();
    let b = agreed(Body::new(faces));
    let from = b.faces.iter().zip(all).map(|(n, o)| [n.id, o.id]).collect();
    (b, from)
}

/// Neighbours turned to look the same way; what closes looks out.
pub fn agreed(b: Body) -> Body {
    let n = b.faces.len();
    let uses = b.uses();
    let mut turned: Vec<Option<bool>> = vec![None; n];
    let mut faces = b.faces.clone();
    for s in 0..n {
        if turned[s].is_some() {
            continue;
        }
        turned[s] = Some(false);
        let (mut todo, mut part) = (vec![s], vec![]);
        while let Some(i) = todo.pop() {
            part.push(i);
            for c in b.faces[i].cos() {
                let u = &uses[&Arc::as_ptr(&c.e)];
                for u in u.iter().filter(|_| u.len() == 2) {
                    if u.0 != i && turned[u.0].is_none() {
                        turned[u.0] = Some((b.co(*u).fwd == c.fwd) != turned[i].unwrap());
                        todo.push(u.0);
                    }
                }
            }
        }
        for i in &part {
            if turned[*i] == Some(true) {
                faces[*i] = b.faces[*i].turned();
            }
        }
        let one = Body::new(part.iter().map(|i| faces[*i].clone()).collect());
        if one.closed() && one.volume() < 0.0 {
            for i in part {
                faces[i] = faces[i].turned();
            }
        }
    }
    Body::new(faces)
}

/// The parts that hang together.
pub fn parts(b: &Body) -> Vec<Body> {
    b.shells().into_iter().map(|s| Body::new(s.into_iter().map(|i| b.faces[i].clone()).collect())).collect()
}

/// Some faces of a body as a surface of their own.
fn copied(b: &Body, ids: &[u64]) -> Res<(Body, From)> {
    let own: Vec<&F> = b.faces.iter().filter(|f| ids.contains(&f.id)).collect();
    if own.is_empty() {
        return Err("there are no faces".into());
    }
    let new: Vec<F> = own.iter().map(|f| face(f.s.clone(), f.flip, f.loops.clone())).collect();
    let from = new.iter().zip(own).map(|(n, o)| [n.id, o.id]).collect();
    Ok((Body::new(new), from))
}

fn then(new: From, from: &From) -> From {
    let m: HashMap<u64, u64> = from.iter().map(|x| (x[0], x[1])).collect();
    new.into_iter().filter_map(|[n, o]| m.get(&o).map(|x| [n, *x])).collect()
}

/// Faces at a distance along their normals.
pub fn offset(b: &Body, ids: &[u64], by: f64) -> Res<(Body, From)> {
    let (own, from) = copied(b, ids)?;
    if by.abs() < 1e-9 {
        return Ok((own, from));
    }
    let mut out = (Body::default(), vec![]);
    for p in parts(&own) {
        let m = moved::offset(&p, &|_| by).map_err(|_| "the faces cannot be offset so far")?;
        out.0.faces.extend(m.body.faces);
        out.1.extend(then(m.from, &from));
    }
    Ok(out)
}

// ---------- made thick ----------

/// What lies between two surfaces of one make: each edge of the first along
/// which it is open joined to the same one of the other. The faces of the
/// first come first, then those of the second.
pub fn filled(s: &Body, t: &Body) -> Res<Body> {
    let lost = || "the two sides do not go together".to_string();
    if s.faces.len() != t.faces.len() {
        return Err(lost());
    }
    let mut other: HashMap<*const Edg, &E> = HashMap::default();
    let mut vs: HashMap<*const Vert, &V> = HashMap::default();
    for (f, g) in s.faces.iter().zip(&t.faces) {
        if f.loops.len() != g.loops.len() || f.loops.iter().zip(&g.loops).any(|(a, b)| a.len() != b.len()) {
            return Err(lost());
        }
        for (c, d) in f.cos().zip(g.cos()) {
            if c.fwd != d.fwd {
                return Err(lost());
            }
            other.insert(Arc::as_ptr(&c.e), &d.e);
            for i in 0..2 {
                vs.insert(Arc::as_ptr(&c.e.v[i]), &d.e.v[i]);
            }
        }
    }
    let mut faces: Vec<F> = s.turned().faces;
    faces.extend(t.faces.iter().cloned());
    let uses = s.uses();
    let mut rails: HashMap<*const Vert, E> = HashMap::default();
    for c in s.faces.iter().flat_map(|f| f.cos()) {
        if uses[&Arc::as_ptr(&c.e)].len() != 1 {
            continue;
        }
        let (e, f) = (&c.e, other[&Arc::as_ptr(&c.e)]);
        let (surf, flip) = strip(&Piece::of(e), &Piece::of(f))?;
        let smooth = e.closed() && (surf.period_u().is_some() || matches!(surf, Surf::Plane { .. }));
        let mut loops = if smooth {
            vec![vec![Co::new(e, true)], vec![Co::new(f, false)]]
        } else {
            let mut rail = |v: &V| rails.entry(Arc::as_ptr(v)).or_insert_with(|| line_edge(v, vs[&Arc::as_ptr(v)])).clone();
            let (a, b) = (rail(&e.v[0]), rail(&e.v[1]));
            vec![vec![Co::new(e, true), Co::new(&b, true), Co::new(f, false), Co::new(&a, false)]]
        };
        if !c.fwd {
            loops = loops.iter().map(back).collect();
        }
        faces.push(face(surf, flip == c.fwd, loops));
    }
    let b = skin::outward(Body::new(faces));
    sound(&b)?;
    if !(b.volume() > 0.0) {
        return Err("there is nothing between the two sides".into());
    }
    Ok(b)
}

/// A surface made this thick, along its normals or against them.
pub fn thicken(b: &Body, t: f64) -> Res<Vec<(Body, From)>> {
    if t.abs() < 1e-9 {
        return Err("the thickness must not be zero".into());
    }
    parts(b)
        .into_iter()
        .map(|p| {
            let m = moved::offset(&p, &|_| t).map_err(|e| format!("the surface cannot be thickened so much: {e}"))?;
            let s = filled(&p, &m.body)?;
            let n = p.faces.len();
            let from = s.faces.iter().take(2 * n).enumerate().map(|(i, f)| [f.id, p.faces[i % n].id]).collect();
            Ok((s, from))
        })
        .collect()
}

/// Each face moved along, as the solid it passes through.
pub fn prism(b: &Body, by: DVec3) -> Res<Vec<Body>> {
    if by.length() < 1e-9 {
        return Err("no way to go".into());
    }
    b.faces
        .iter()
        .map(|f| {
            let s = Body::new(vec![f.clone()]);
            filled(&s, &s.map(&Tr::translation(by), false))
        })
        .collect()
}

/// Edges within a surface rounded or beveled.
pub fn blended(b: &Body, cuts: &[(E, Cut)]) -> Res<(Body, From)> {
    if b.closed() {
        return blend::blend(b, cuts).map(|m| (m.body, m.from));
    }
    let uses = b.uses();
    let size = cuts.iter().map(|c| match c.1 { Cut::Round(a, b) | Cut::Slope(a, b) => a.max(b) }).fold(0.0, f64::max);
    let s = blend::seam(b, &uses, &cuts[0].0).ok_or("the faces go on smoothly at one of the edges")?;
    let mut why = String::new();
    // The same on a solid that has it as its skin.
    for (k, side) in [(0.8, 1.0), (1.6, 1.0), (0.45, 1.0), (3.0, 1.0), (0.8, -1.0)] {
        let t = size * k * side * if s.convex { -1.0 } else { 1.0 };
        let go = || -> Res<(Body, From)> {
            let m = moved::offset(b, &|_| t)?;
            let solid = filled(b, &m.body)?;
            let n = b.faces.len();
            let own: HashMap<u64, u64> = (0..n).map(|i| (solid.faces[i].id, b.faces[i].id)).collect();
            let rest: HashSet<u64> = solid.faces[n..].iter().map(|f| f.id).collect();
            let against = solid.faces[0].flip != b.faces[0].flip;
            let m = blend::blend(&solid, cuts)?;
            let from: HashMap<u64, u64> = m.from.iter().map(|x| (x[0], x[1])).collect();
            let (mut out, mut f2) = (Body::default(), vec![]);
            for f in &m.body.faces {
                let src = from.get(&f.id);
                if src.is_some_and(|s| rest.contains(s)) {
                    continue;
                }
                let n = if against { f.turned() } else { f.clone() };
                if let Some(o) = src.and_then(|s| own.get(s)) {
                    f2.push([n.id, *o]);
                }
                out.faces.push(n);
            }
            Ok((out, f2))
        };
        match go() {
            Ok(x) => return Ok(x),
            Err(e) if why.is_empty() => why = e,
            Err(_) => {}
        }
    }
    Err(why)
}

// ---------- cut by a surface ----------

/// Does a point lie in front of a surface (outside of it, if it closes)?
/// Also how far off it is.
pub fn front(tool: &Body, p: DVec3) -> (bool, f64) {
    let all: Vec<(f64, f64)> = tool
        .faces
        .iter()
        .map(|f| {
            let q = f.nearest(p);
            let d = q.distance(p);
            (d, if d > 1e-12 { f.normal(q).dot(p - q) / d } else { 0.0 })
        })
        .collect();
    let far = all.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
    if tool.closed() {
        return (tool.at(p) != Side::In, far);
    }
    // By an edge, the face looked at most squarely tells.
    let k = all.iter().filter(|x| x.0 < far + 1e-6).map(|x| x.1).fold(0.0f64, |a, b| if b.abs() > a.abs() { b } else { a });
    (k > 0.0, far)
}

/// The part of a surface in front of another, or behind it.
pub fn trim(b: &Body, tool: &Body, other: bool) -> Res<(Body, From)> {
    let (all, from) = bent::split(b, tool, None).map_err(|_| "the tool does not cut it cleanly")?;
    let keep: Vec<F> = all.faces.iter().filter(|f| front(tool, f.inner()).0 != other).cloned().collect();
    if keep.len() == all.faces.len() && all.faces.len() == b.faces.len() {
        return Err("the tool does not reach the surface".into());
    }
    if keep.is_empty() {
        return Err("nothing is left on this side".into());
    }
    Ok((Body::new(keep), from))
}

/// The parts a surface divides a solid into, each with whether it lies in
/// front.
pub fn divided(b: &Body, tool: &Body) -> Res<(Vec<(Body, Option<bool>)>, From)> {
    let mut why = String::from("the surface does not pass all the way through the body");
    // (A spline through many splines takes long each time, and what is not
    // parted by the first two is not by the others.)
    let spline = |f: &F| matches!(f.s, Surf::Sheet(_));
    let mut ends = 0;
    let slow = tool.faces.iter().any(spline) && b.faces.iter().filter(|f| spline(f)).count() >= 10;
    for tol in if slow { &[ON, 2e-5][..] } else { &[ON, 2e-5, 1e-6, 1e-4] } {
        let tol = *tol;
        let x = broken(b, tool, tol);
        // (It does not come near: no more does it with another tolerance.)
        if x.loose == 0 && x.inner.iter().flatten().all(|e| e.is_empty()) && x.seams.is_empty() {
            break;
        }
        let from: From = x.parts[0].iter().map(|p| [p.0.id, p.1.id]).collect();
        let mut within: Vec<(F, F)> = x.parts[1].iter().zip(&x.at[1]).filter(|(_, a)| **a == At::In).map(|(p, _)| (p.0.clone(), p.0.turned())).collect();
        // Nothing of it is inside, and that without a doubt: nor will it be
        // with another tolerance.
        if within.is_empty() && x.loose == 0 {
            break;
        }
        // What ends inside of the solid divides nothing.
        let some = !within.is_empty();
        loop {
            let all = Body::new(x.parts[0].iter().map(|p| p.0.clone()).chain(within.iter().flat_map(|w| [w.0.clone(), w.1.clone()])).collect());
            if within.is_empty() || !all.closed() {
                break;
            }
            let v = all.solids();
            let home = |f: &F| v.iter().position(|b| b.faces.iter().any(|g| Arc::ptr_eq(f, g)));
            let n = within.len();
            within.retain(|w| home(&w.0) != home(&w.1));
            if within.len() < n {
                continue;
            }
            if let Some(e) = v.iter().find_map(|b| sound(b).err()) {
                why = e;
                break;
            }
            let sum: f64 = v.iter().map(|b| b.volume()).sum();
            if (sum - b.volume()).abs() > 1e-5 * b.volume() {
                why = "the surface does not cut the body cleanly".into();
                break;
            }
            let v = v
                .into_iter()
                .map(|b| {
                    let (mut behind, mut ahead) = (false, false);
                    for f in &b.faces {
                        behind |= within.iter().any(|w| Arc::ptr_eq(&w.0, f));
                        ahead |= within.iter().any(|w| Arc::ptr_eq(&w.1, f));
                    }
                    let side = if ahead != behind { Some(ahead) } else { None };
                    (b, side)
                })
                .collect();
            return Ok((v, from));
        }
        // (It ends inside, with the one tolerance as with the other.)
        ends += (some && within.is_empty() && x.loose == 0) as usize;
        if ends == 2 {
            break;
        }
    }
    Err(why)
}

/// The parts of a solid in front of a surface, or behind it.
pub fn cut(b: &Body, tool: &Body, other: bool) -> Res<(Vec<Body>, From)> {
    let (all, from) = divided(b, tool)?;
    let mut out = vec![];
    for (p, side) in all {
        let ahead = side.unwrap_or_else(|| p.faces.iter().map(|f| front(tool, f.inner())).max_by(|a, b| a.1.total_cmp(&b.1)).is_some_and(|x| x.0));
        if ahead != other {
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err("nothing is left on this side".into());
    }
    Ok((out, from))
}

/// The rooms several surfaces part a body into together. One that ends within
/// it, as a flat face does where a bend begins, still bounds a room with the
/// others.
pub fn arranged(b: &Body, tools: &[Body]) -> Res<(Vec<Body>, From)> {
    let own: HashSet<u64> = b.faces.iter().map(|f| f.id).collect();
    let soup = Body::new(b.faces.iter().chain(tools.iter().flat_map(|t| &t.faces)).cloned().collect());
    // (Three of them may meet in a point that no edge goes through.)
    let seams = crate::hollow::crossed(&tools.iter().flat_map(|t| t.faces.clone()).collect::<Vec<_>>());
    let mut why = String::from("the surfaces do not part the body");
    for tol in [ON, 2e-5, 1e-6] {
        let x = broken_in(&soup, &soup, tol, None, &seams);
        let (skin, rest): (Vec<_>, Vec<_>) = x.parts[0].iter().partition(|p| own.contains(&p.1.id));
        let from: From = skin.iter().map(|p| [p.0.id, p.1.id]).collect();
        let mut within: Vec<[F; 2]> = rest.iter().filter(|p| b.at(p.0.inner()) == Side::In).map(|p| [p.0.clone(), p.0.turned()]).collect();
        loop {
            let all = Body::new(skin.iter().map(|p| p.0.clone()).chain(within.iter().flatten().cloned()).collect());
            if within.is_empty() || !all.closed() {
                break;
            }
            let v = all.solids();
            let home: HashMap<*const Fac, usize> = v.iter().enumerate().flat_map(|(i, b)| b.faces.iter().map(move |f| (Arc::as_ptr(f), i))).collect();
            let n = within.len();
            within.retain(|w| home.get(&Arc::as_ptr(&w[0])) != home.get(&Arc::as_ptr(&w[1])));
            if within.len() < n {
                continue;
            }
            if let Some(e) = v.iter().find_map(|b| sound(b).err()) {
                why = e;
                break;
            }
            let sum: f64 = v.iter().map(|b| b.volume()).sum();
            if (sum - b.volume()).abs() > 1e-5 * b.volume() {
                why = "the surfaces do not cut the body cleanly".into();
                break;
            }
            return Ok((v, from));
        }
    }
    Err(why)
}

/// All that several surfaces divide a solid into.
pub fn pieces(b: &Body, tools: &[Body]) -> (Vec<Body>, From) {
    pieces_with(b, tools, None)
}

/// The same; of the pieces only those that have some of one of these faces.
pub fn pieces_with(b: &Body, tools: &[Body], only: Option<&HashSet<u64>>) -> (Vec<Body>, From) {
    let mut all = vec![b.clone()];
    let mut from: HashMap<u64, u64> = b.faces.iter().map(|f| (f.id, f.id)).collect();
    for t in tools {
        // (Each by itself, on all cores.)
        let made = crate::many::spread(&all, |p| divided(p, t));
        let mut next = vec![];
        for (p, made) in all.into_iter().zip(made) {
            match made {
                Ok((v, f)) => {
                    let new: Vec<(u64, u64)> = f.into_iter().filter(|x| x[0] != x[1]).filter_map(|[n, o]| from.get(&o).map(|x| (n, *x))).collect();
                    from.extend(new);
                    next.extend(v.into_iter().map(|x| x.0));
                }
                Err(_) => next.push(p),
            }
        }
        // (What is dropped here would only be cut up further for nothing.)
        if let Some(o) = only {
            next.retain(|p: &Body| p.faces.iter().any(|f| from.get(&f.id).is_some_and(|x| o.contains(x))));
        }
        all = next;
    }
    (all, from.into_iter().map(|(n, o)| [n, o]).collect())
}

/// Where curves, carried along a direction (both ways), meet some faces.
pub fn projected(curves: &[Piece], faces: &[F], dir: DVec3) -> Res<Vec<E>> {
    let dir = dir.try_normalize().ok_or("no way to go")?;
    if faces.is_empty() {
        return Err("no face to project onto".into());
    }
    let onto = Body::new(faces.to_vec());
    let reach = onto.bbox();
    let mut out: Vec<E> = vec![];
    for c in curves {
        let b = c.c.bbox(c.a, c.b);
        let l = b.join(reach).size() * 1.1 + 1.0;
        let line = Curve::line(DVec3::ZERO, dir * 2.0 * l).map(|(c, a, b)| Piece { c, a, b }).unwrap();
        let start = c.map(&Tr::translation(-dir * l));
        let [p, q] = c.ends();
        if let (Curve::Line { .. }, true) = (&c.c, (q - p).cross(dir).length() < 1e-9) {
            continue;
        }
        let Ok(tool) = crate::sweep::surface(&[start], p.distance(q) < 1e-7, &[line], false, crate::sweep::Turning::None) else { continue };
        let x = broken(&onto, &tool, ON);
        let mut seen = HashSet::default();
        let rims = x.parts[0].iter().flat_map(|p| p.0.cos().map(|c| c.e.clone()).collect::<Vec<_>>()).filter(|e| x.seams.contains(&Arc::as_ptr(e)));
        for e in x.inner[0].iter().flatten().cloned().chain(rims) {
            // (Edges of the sheet's own sides are no part of the curve.)
            let m = e.mid();
            let on = m - dir * (m - p).dot(dir);
            let t = c.c.nearest(on + dir * p.dot(dir) * 0.0, c.a, c.b);
            let w = c.c.p(t) - m;
            if (w - dir * w.dot(dir)).length() < 1e-4 && seen.insert(Arc::as_ptr(&e)) {
                out.push(e);
            }
        }
    }
    if out.is_empty() {
        return Err("the sketch, carried along its normal, does not meet the faces".into());
    }
    Ok(out)
}

// ---------- whole again, and longer ----------

/// The line on a surface where one of its parameters stays.
fn iso(s: &Surf, along_v: bool, at: f64, a: f64, b: f64) -> Piece {
    let ring = |f: &Frame, h: f64, r: f64| Piece { c: Curve::Circle { f: Frame { o: f.o + f.z * h, ..*f }, r }, a, b };
    let up = |f: &Frame, o: DVec3, r: f64| {
        let x = f.at(at);
        Piece { c: Curve::Circle { f: Frame { o, x, y: f.z, z: x.cross(f.z) }, r }, a, b }
    };
    let line = |p: DVec3, q: DVec3| Curve::line(p, q).map_or(Piece { c: Curve::Line { o: p, d: DVec3::X }, a: 0.0, b: 0.0 }, |(c, a, b)| Piece { c, a, b });
    match s {
        Surf::Sheet(x) => {
            let c = x.iso(along_v, at).part(a, b);
            let (a, b) = c.range();
            Piece { c: Curve::Spline(c), a, b }
        }
        Surf::Cylinder { f, r } if !along_v => ring(f, at, *r),
        Surf::Cone { f, r, k } if !along_v => ring(f, at, r + k * at),
        Surf::Sphere { f, r } if !along_v => ring(f, r * at.sin(), r * at.cos()),
        Surf::Torus { f, r, t } if !along_v => ring(f, t * at.sin(), r + t * at.cos()),
        Surf::Sphere { f, r } => up(f, f.o, *r),
        Surf::Torus { f, r, t } => up(f, f.o + f.at(at) * *r, *t),
        _ if along_v => line(s.p(at, a), s.p(at, b)),
        _ => line(s.p(a, at), s.p(b, at)),
    }
}

/// All of a surface between some parameters.
pub fn patch(s: &Surf, flip: bool, lo: DVec2, hi: DVec2) -> F {
    let round = [s.period_u(), s.period_v()].map(|m| m);
    let whole = [0, 1].map(|i| round[i].is_some_and(|m| hi[i] - lo[i] > m - 1e-9));
    let dot = |p: &Piece| p.length() < 1e-7;
    let (bottom, top) = (iso(s, false, lo.y, lo.x, hi.x), iso(s, false, hi.y, lo.x, hi.x));
    let (left, right) = (iso(s, true, lo.x, lo.y, hi.y), iso(s, true, hi.x, lo.y, hi.y));
    let ring = |p: &Piece, fwd: bool| {
        let v = vert(p.ends()[0]);
        vec![Co::new(&edge(p.c.clone(), p.a, p.b, v.clone(), v), fwd)]
    };
    let mut loops: Vec<Loop> = match whole {
        [true, true] => vec![],
        [true, false] => [(bottom, true), (top, false)].iter().filter(|x| !dot(&x.0)).map(|(p, f)| ring(p, *f)).collect(),
        [false, true] => vec![ring(&right, true), ring(&left, false)],
        _ => {
            let a = vert(s.p(lo.x, lo.y));
            let b = if dot(&bottom) { a.clone() } else { vert(s.p(hi.x, lo.y)) };
            let c = if dot(&right) { b.clone() } else { vert(s.p(hi.x, hi.y)) };
            let d = if dot(&top) { c.clone() } else if dot(&left) { a.clone() } else { vert(s.p(lo.x, hi.y)) };
            let side = |p: &Piece, x: &V, y: &V, fwd: bool| (!dot(p)).then(|| Co::new(&edge(p.c.clone(), p.a, p.b, x.clone(), y.clone()), fwd));
            vec![[side(&bottom, &a, &b, true), side(&right, &b, &c, true), side(&top, &d, &c, false), side(&left, &a, &d, false)].into_iter().flatten().collect()]
        }
    };
    if flip {
        loops = loops.iter().map(back).collect();
    }
    face(s.clone(), flip, loops)
}

/// The same from a little before to a little after, all round where it goes
/// round, and all of it where it has an end of its own.
pub fn past(s: &Surf, lo: DVec2, hi: DVec2, by: f64) -> F {
    match s {
        Surf::Plane { .. } => patch(s, false, lo - by, hi + by),
        Surf::Cylinder { .. } => patch(s, false, DVec2::new(0.0, lo.y - by), DVec2::new(TAU, hi.y + by)),
        Surf::Cone { r, k, .. } => {
            let (mut lo, mut hi) = (lo.y - by, hi.y + by);
            let tip = -r / k;
            if *k > 0.0 { lo = lo.max(tip) } else { hi = hi.min(tip) }
            patch(s, false, DVec2::new(0.0, lo), DVec2::new(TAU, hi))
        }
        Surf::Sphere { .. } | Surf::Torus { .. } => face(s.clone(), false, vec![]),
        Surf::Sheet(_) => {
            let s = s.longer(by);
            let Surf::Sheet(x) = &s else { unreachable!() };
            let [u, v] = x.range();
            patch(&s, false, DVec2::new(u.0, v.0), DVec2::new(u.1, v.1))
        }
    }
}

/// Faces without their holes, or as far as their surface goes.
pub fn untrimmed(b: &Body, ids: &[u64], holes_only: bool) -> (Body, From) {
    let mut from = vec![];
    let mut made = vec![];
    for f in &b.faces {
        if !ids.contains(&f.id) {
            from.push([f.id, f.id]);
            made.push(f.clone());
            continue;
        }
        let t = f.trim();
        let sign = if f.flip { -1.0 } else { 1.0 };
        let n = if holes_only {
            let outer: Vec<Loop> = f.loops.iter().zip(&t.rounds).filter(|(_, r)| r.wind != DVec2::ZERO || r.area() * sign > 0.0).map(|x| x.0.clone()).collect();
            face(f.s.clone(), f.flip, outer)
        } else {
            let mut s = f.s.clone();
            let (mut lo, mut hi) = t.reach(f, true);
            match &f.s {
                Surf::Sheet(x) => {
                    let [(a, b), (c, d)] = x.range();
                    (lo, hi) = (DVec2::new(a, c), DVec2::new(b, d));
                }
                Surf::Plane { f: g } => {
                    // Along its longest straight edge.
                    let d = f.cos().filter_map(|c| if let Curve::Line { d, .. } = c.e.c { Some((c.e.length(), d)) } else { None }).max_by(|a, b| a.0.total_cmp(&b.0));
                    let g = d.map_or(*g, |d| Frame::with_x(g.o, g.z, d.1));
                    s = Surf::Plane { f: g };
                    (lo, hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
                    for c in f.cos() {
                        for t in c.e.c.sample(c.e.a, c.e.b, crate::curve::Fine { chord: 1e-5, angle: 0.05, relative: true }) {
                            let q = s.uv(c.e.c.p(t));
                            (lo, hi) = (lo.min(q), hi.max(q));
                        }
                    }
                    // What bulges farthest lies between two samples.
                    for x in DVec3::AXES.iter().take(2).map(|a| g.x * a.x + g.y * a.y) {
                        for c in f.cos() {
                            for way in [x, -x] {
                                let h = |t: f64| -c.e.c.p(t).dot(way);
                                let t = c.e.c.sample(c.e.a, c.e.b, crate::curve::Fine { chord: 0.002, angle: 0.2, relative: true });
                                let i = (0..t.len()).min_by(|a, b| h(t[*a]).total_cmp(&h(t[*b]))).unwrap_or(0);
                                let t = least(t[i.saturating_sub(1)], t[(i + 1).min(t.len() - 1)], h);
                                let q = s.uv(c.e.c.p(t));
                                (lo, hi) = (lo.min(q), hi.max(q));
                            }
                        }
                    }
                }
                _ => {}
            }
            patch(&s, f.flip, lo, hi)
        };
        from.push([n.id, f.id]);
        made.push(n);
    }
    let (k, f2) = knit(&made, 1e-5);
    let from = then(f2, &from);
    (k, from)
}

/// The curve through where a function goes from 0 to 1: a line or an arc if
/// it is one.
fn drawn(f: &dyn Fn(f64) -> DVec3, v0: &V, v1: &V) -> Res<E> {
    let q: Vec<DVec3> = (0..=12).map(|i| f(i as f64 / 12.0)).collect();
    let closed = Arc::ptr_eq(v0, v1);
    let d = (v1.p - v0.p).normalize_or_zero();
    if !closed && q.iter().all(|p| (*p - v0.p - d * (*p - v0.p).dot(d)).length() < 1e-8) {
        return Ok(line_edge(v0, v1));
    }
    if let Some((g, r)) = moved::circle(q[0], q[4], q[8]) {
        let c = Curve::Circle { f: g, r };
        if closed && q.iter().all(|p| (p.distance(g.o) - r).abs() < 1e-7 && (*p - g.o).dot(g.z).abs() < 1e-7) {
            return Ok(edge(c, 0.0, TAU, v0.clone(), v1.clone()));
        }
        if let Some(e) = (!closed).then(|| moved::piece(&c, &q, v0, v1)).flatten() {
            return Ok(e);
        }
    }
    let s = bent::line_fit(f, &[0.0, 1.0], 16, closed, 1e-6).ok_or("a curve could not be made")?;
    let (a, b) = s.range();
    Ok(edge(Curve::Spline(s), a, b, v0.clone(), v1.clone()))
}

/// Straight on over a surface from one of its points.
fn march(s: &Surf, p: DVec3, go: DVec3) -> DVec3 {
    if let Surf::Plane { .. } = s {
        return p + go;
    }
    const N: usize = 12;
    let h = go.length() / N as f64;
    if h == 0.0 {
        return p;
    }
    let on = |q: DVec2, d: DVec3| -> (DVec2, DVec3) {
        let e = s.eval(q.x, q.y);
        let n = s.normal(q.x, q.y);
        let d = (d - n * d.dot(n)).normalize_or_zero();
        let (a, b, c) = (e[1].dot(e[1]), e[1].dot(e[2]), e[2].dot(e[2]));
        let det = (a * c - b * b).max(1e-300);
        let (x, y) = (d.dot(e[1]), d.dot(e[2]));
        (DVec2::new(x * c - y * b, y * a - x * b) / det, d)
    };
    let (mut q, mut d) = (s.uv(p), go);
    for _ in 0..N {
        let (k, d1) = on(q, d);
        let (k, d2) = on(q + k * (h * 0.5), d1);
        q += k * h;
        d = d2;
    }
    s.at(q)
}

/// Away from a face at its edge, along it.
fn out_of(f: &F, c: &Co, t: f64) -> DVec3 {
    c.dir(t).cross(f.normal(c.e.c.p(t)))
}

/// Both of these ways as one, as far out from each.
fn mitre(u: DVec3, v: DVec3) -> Option<DVec3> {
    let k = 1.0 + u.dot(v);
    (k > 0.05).then(|| (u + v) / k)
}

/// A surface that goes on past some of its edges.
pub fn extended(b: &Body, edges: &[E], length: f64) -> Res<(Body, From)> {
    let uses = b.uses();
    let mut at: HashSet<(usize, usize, usize)> = HashSet::default();
    for e in edges {
        match uses.get(&Arc::as_ptr(e)).map(|u| &u[..]) {
            Some([u]) => at.insert(*u),
            Some(_) => return Err("the surface already goes on there".into()),
            None => return Err("an edge has no face".into()),
        };
    }
    let (mut faces, mut from) = (vec![], vec![]);
    for (i, f) in b.faces.iter().enumerate() {
        if !at.iter().any(|u| u.0 == i) {
            faces.push(f.clone());
            from.push([f.id, f.id]);
            continue;
        }
        let s = f.s.longer(length * 1.6);
        let mut loops = vec![];
        for (j, l) in f.loops.iter().enumerate() {
            let n = l.len();
            let far = |k: usize| at.contains(&(i, j, k % n));
            if !(0..n).any(far) {
                loops.push(l.clone());
                continue;
            }
            if let [c] = &l[..] {
                let (a, z) = c.t();
                let go = |x: f64| march(&s, c.e.c.p(a + (z - a) * x), out_of(f, c, a + (z - a) * x) * length);
                let v = vert(go(0.0));
                loops.push(vec![Co::new(&drawn(&go, &v, &v)?, true)]);
                continue;
            }
            // Where each corner goes, for the edge before it and after it.
            let out = |k: usize, end: bool| { let c = &l[k % n]; let t = c.t(); out_of(f, c, if end { t.1 } else { t.0 }) };
            let ways: Vec<[Option<DVec3>; 2]> = (0..n)
                .map(|k| {
                    let (x, y) = (far(k + n - 1).then(|| out(k + n - 1, true)), far(k).then(|| out(k, false)));
                    match (x, y) {
                        (Some(u), Some(v)) => mitre(u, v).map_or([Some(u), Some(v)], |m| [Some(m), Some(m)]),
                        _ => [x, y],
                    }
                })
                .collect();
            let tips: Vec<[Option<V>; 2]> = (0..n)
                .map(|k| {
                    let p = l[k].from().p;
                    let x = ways[k][0].map(|d| vert(march(&s, p, d * length)));
                    let one = ways[k][0].is_some() && ways[k][0] == ways[k][1];
                    let y = if one { x.clone() } else { ways[k][1].map(|d| vert(march(&s, p, d * length))) };
                    [x, y]
                })
                .collect();
            let mut new: Loop = vec![];
            for k in 0..n {
                if !far(k) {
                    new.push(l[k].clone());
                    continue;
                }
                let m = (k + 1) % n;
                let c = &l[k];
                let (v0, v1) = (tips[k][1].as_ref().unwrap(), tips[m][0].as_ref().unwrap());
                let (w0, w1) = (ways[k][1].unwrap(), ways[m][0].unwrap());
                let shared = |k: usize| matches!(&tips[k], [Some(a), Some(b)] if Arc::ptr_eq(a, b));
                let side = |p: DVec3, w: DVec3, a: &V, b: &V, way: bool| drawn(&|x| march(&s, p, w * (length * if way { x } else { 1.0 - x })), a, b);
                if !shared(k) {
                    new.push(Co::new(&side(c.from().p, w0, c.from(), v0, true)?, true));
                }
                let (a, z) = c.t();
                let (l0, l1) = (w0.dot(c.dir(a)), w1.dot(c.dir(z)));
                let go = |x: f64| {
                    let t = a + (z - a) * x;
                    march(&s, c.e.c.p(t), (out_of(f, c, t) + c.dir(t) * (l0 + (l1 - l0) * x)) * length)
                };
                new.push(Co::new(&drawn(&go, v0, v1)?, true));
                if !shared(m) {
                    new.push(Co::new(&side(c.to().p, w1, v1, c.to(), false)?, true));
                }
            }
            loops.push(new);
        }
        let n = face(s, f.flip, loops);
        if !(n.props().area() > f.props().area()) {
            return Err("the surface cannot be extended there".into());
        }
        from.push([n.id, f.id]);
        faces.push(n);
    }
    let (c, f2) = crate::clean::clean(&Body::new(faces));
    let from = then(f2, &from);
    Ok((c, from))
}

/// Straight strips from some edges: 0 square to their face, 1 going on from
/// it, 2 along a direction.
pub fn ruled(b: &Body, edges: &[E], length: f64, mode: u32, dir: DVec3) -> Res<Body> {
    let uses = b.uses();
    let mut made = vec![];
    for e in edges {
        let u = uses.get(&Arc::as_ptr(e)).ok_or("an edge has no face")?[0];
        let (f, c) = (&b.faces[u.0], b.co(u));
        let p = Piece::of(e);
        let q = if mode == 2 {
            p.map(&Tr::translation(dir * length))
        } else {
            let go = |x: f64| {
                let t = e.a + (e.b - e.a) * x;
                let p = e.c.p(t);
                p + if mode == 0 { f.normal(p) } else { out_of(f, c, t) } * length
            };
            let v = vert(go(0.0));
            let w = if e.closed() { v.clone() } else { vert(go(1.0)) };
            Piece::of(&*drawn(&go, &v, &w)?)
        };
        made.extend(skin::weave(&skin::loft(&[vec![p], vec![q]], e.closed(), true, [None; 2])?).faces);
    }
    Ok(knit(&made, 1e-4).0)
}

// ---------- filled in ----------

/// The face an edge is the rim of, and the edge as that goes along it.
fn face_along<'a>(around: &'a [Body], p: &Piece) -> Option<(&'a F, &'a Co)> {
    let m = p.c.p(0.5 * (p.a + p.b));
    around.iter().flat_map(|b| &b.faces).filter(|f| f.bbox().grow(1e-4).has(m)).find_map(|f| f.cos().find(|c| c.e.near(m).1 < 1e-5 && c.e.c.same_path(c.e.a, c.e.b, &p.c, p.a, p.b, 1e-5)).map(|c| (f, c)))
}

/// A closed rim filled in, going on from the faces around if `tangent`.
/// From faces that stand square to it, it rises like a dome, this high.
pub fn fill(rim: &[Piece], around: &[Body], tangent: bool, height: f64) -> Res<Body> {
    let mut c = chains(rim, 1e-5);
    if c.len() != 1 || !c[0].1 {
        return Err("the edges must form one closed loop".into());
    }
    let (l, _) = c.remove(0);
    let n = l.len();
    let with: Vec<Option<(&F, &Co)>> = l.iter().map(|c| if tangent { face_along(around, &Piece::of(&c.e)) } else { None }).collect();
    if tangent && with.iter().any(Option::is_none) {
        return Err("a smooth patch needs edges of faces".into());
    }
    // Part `x` of edge `k`: the place, and the way out of its face there.
    let spot = |k: usize, x: f64| -> (DVec3, Option<DVec3>) {
        let c = &l[k];
        let (a, z) = c.t();
        let p = c.e.c.p(a + (z - a) * x);
        let out = with[k].map(|(f, o)| out_of(f, o, o.e.near(p).0));
        (p, out)
    };
    const N: usize = 32;
    let (mut mid, mut all, mut up) = (DVec3::ZERO, 0.0, DVec3::ZERO);
    let weight: Vec<f64> = l.iter().map(|c| c.e.length()).collect();
    for k in 0..n {
        for i in 0..N {
            let (p, o) = spot(k, (i as f64 + 0.5) / N as f64);
            mid += p * weight[k];
            up += o.unwrap_or(DVec3::ZERO) * weight[k];
            all += weight[k];
        }
    }
    mid /= all;
    up /= all;
    let plane = plane_of(&l.iter().collect::<Vec<_>>());
    if let Some(g) = plane {
        let within = !tangent || (0..n).all(|k| (0..9).all(|i| spot(k, i as f64 / 8.0).1.is_some_and(|o| o.dot(g.z).abs() < 1e-6)));
        if within {
            return Ok(Body::new(flat_faces(vec![l.clone()], &g)?));
        }
    }
    let area: DVec3 = (0..n * N).map(|i| { let (p, q) = (spot(i / N, (i % N) as f64 / N as f64).0, spot((i + 1) / N % n, ((i + 1) % N) as f64 / N as f64).0); (p - mid).cross(q - mid) }).sum();
    let steep = up.length() > 0.98;
    let axis = if steep { up.normalize() } else { let a = area.try_normalize().ok_or("the edges enclose nothing")?; if a.dot(up) < 0.0 { -a } else { a } };
    // At a corner both sides set out the same way.
    let lean: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let at = |k: usize, m: usize, end: bool| -> f64 {
                let (c, o) = (&l[k], &l[m]);
                let t = if end { c.t().1 } else { c.t().0 };
                let (Some(u), Some(v)) = (spot(k, end as u32 as f64).1, spot(m, !end as u32 as f64).1) else { return 0.0 };
                let _ = o;
                if n == 1 { 0.0 } else { mitre(u, v).map_or(0.0, |m| m.dot(c.dir(t))) }
            };
            [at(k, (k + n - 1) % n, false), at(k, (k + 1) % n, true)]
        })
        .collect();
    let way = |k: usize, x: f64| -> (DVec3, DVec3) {
        let (p, o) = spot(k, x);
        let Some(o) = o else { return (p, (mid - p).normalize_or_zero()) };
        let c = &l[k];
        let t = c.t();
        (p, o + c.dir(t.0 + (t.1 - t.0) * x) * (lean[k][0] * (1.0 - x) + lean[k][1] * x))
    };
    let (mut reach, mut lift) = (0.0, DVec3::ZERO);
    for k in 0..n {
        for i in 0..N {
            let (p, d) = way(k, (i as f64 + 0.5) / N as f64);
            reach += p.distance(mid) * weight[k] / all;
            lift += d * (p.distance(mid) * weight[k] / all);
        }
    }
    let dome = tangent && (steep || (height > 1e-6 && up.length() > 0.1));
    let h = if height > 1e-6 { height } else { reach };
    let top = mid + lift * 0.5;
    let go = |k: usize, x: f64, q: f64| -> DVec3 {
        let (p, d) = way(k, x);
        if dome {
            let (s, c) = (q * PI / 2.0).sin_cos();
            return mid + (p - mid) * c + (d * (1.0 - s * s) + axis * (s * s)) * (h * s);
        }
        let l = p.distance(mid);
        let t0 = d * l;
        let t1 = (mid - p) * 1.5 - t0 * 0.5;
        let t1 = t1 - axis * t1.dot(axis);
        let (q2, q3) = (q * q, q * q * q);
        p * (2.0 * q3 - 3.0 * q2 + 1.0) + t0 * (q3 - 2.0 * q2 + q) + top * (3.0 * q2 - 2.0 * q3) + t1 * (q3 - q2)
    };
    let mut side = vec![];
    for k in 0..n {
        let c = &l[k];
        let mut bx = vec![0.0];
        if let Curve::Spline(s) = &c.e.c {
            let (a, z) = c.t();
            let mut v: Vec<f64> = s.breaks().into_iter().map(|t| (t - a) / (z - a)).filter(|x| *x > 1e-6 && *x < 1.0 - 1e-6).collect();
            v.sort_by(f64::total_cmp);
            bx.extend(v);
        }
        bx.push(1.0);
        let s = bent::fit(&|x, q| go(k, x, q), &bx, &[0.0, 1.0], [16usize.div_ceil(bx.len() - 1), 8], [n == 1, false], 2e-6).ok_or("the opening could not be filled")?;
        side.push(s);
    }
    let cross: Vec<Option<Piece>> = l.iter().map(|c| Some(if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() })).collect();
    let end = go(0, 0.0, 1.0);
    let rail = (0..n)
        .map(|k| {
            if n == 1 {
                return skin::Rail::Smooth;
            }
            let c = side[k].iso(true, 0.0);
            let (a, b) = c.range();
            skin::Rail::Along(Piece { c: Curve::Spline(c), a, b })
        })
        .collect();
    let g = skin::Grid {
        corner: vec![l.iter().map(|c| c.from().p).collect(), vec![end; n]],
        cross: vec![cross, vec![None; n]],
        side: vec![side.into_iter().map(|s| Some((Surf::Sheet(s.into()), false))).collect()],
        rail: vec![rail],
        round: true,
        whole: false,
    };
    let b = Body::new(skin::weave(&g).faces);
    // Its front is the outside.
    let m = b.faces[0].inner();
    Ok(if b.faces[0].normal(m).dot(axis) < 0.0 { b.turned() } else { b })
}

/// A chain of curves as one, from 0 to 1 by its length.
struct Run {
    p: Vec<Piece>,
    l: Vec<f64>,
}

impl Run {
    fn at(&self, x: f64) -> DVec3 {
        let all = self.l.last().unwrap();
        let s = x.clamp(0.0, 1.0) * all;
        let k = self.l.partition_point(|y| *y <= s).clamp(1, self.p.len());
        let w = (s - self.l[k - 1]) / (self.l[k] - self.l[k - 1]);
        let p = &self.p[k - 1];
        p.c.p(p.a + (p.b - p.a) * w)
    }
    fn new(p: Vec<Piece>) -> Run {
        let mut l = vec![0.0];
        for x in &p {
            l.push(l.last().unwrap() + x.length());
        }
        Run { p, l }
    }
    fn turned(&self) -> Run {
        Run::new(self.p.iter().rev().map(Piece::turned).collect())
    }
}

fn crossing(a: &Run, b: &Run) -> Option<(f64, f64)> {
    const N: usize = 48;
    let pa: Vec<DVec3> = (0..=N).map(|i| a.at(i as f64 / N as f64)).collect();
    let pb: Vec<DVec3> = (0..=N).map(|i| b.at(i as f64 / N as f64)).collect();
    let (mut best, mut at) = (f64::INFINITY, (0, 0));
    for (i, p) in pa.iter().enumerate() {
        for (j, q) in pb.iter().enumerate() {
            if p.distance_squared(*q) < best {
                (best, at) = (p.distance_squared(*q), (i, j));
            }
        }
    }
    let (mut s, mut t) = (at.0 as f64 / N as f64, at.1 as f64 / N as f64);
    let mut w = 1.0 / N as f64;
    // Closer and closer, one and then the other.
    for _ in 0..60 {
        let was = (s, t);
        s = least((s - w).max(0.0), (s + w).min(1.0), |x| a.at(x).distance_squared(b.at(t)));
        t = least((t - w).max(0.0), (t + w).min(1.0), |x| a.at(s).distance_squared(b.at(x)));
        w = (w * 0.7).max(1e-6);
        if (s - was.0).abs() + (t - was.1).abs() < 1e-13 {
            break;
        }
    }
    for (x, r) in [(&mut s, a), (&mut t, b)] {
        // At an end, exactly there.
        for e in [0.0, 1.0] {
            if r.at(*x).distance(r.at(e)) < 1e-6 {
                *x = e;
            }
        }
    }
    let size = a.l.last().unwrap().max(*b.l.last().unwrap());
    (a.at(s).distance(b.at(t)) < 1e-4 * size).then_some((s, t))
}

fn through(t: &[f64], p: &[DVec3], x: f64) -> DVec3 {
    let d = slopes(t, p, End::NotAKnot).unwrap_or_else(|| vec![DVec3::ZERO; t.len()]);
    Spline::hermite(t, p, &d).eval(x)[0]
}

/// Goes up from one of these to the next, smoothly and never down.
fn rising(t: &[f64], y: &[f64], x: f64) -> f64 {
    let n = t.len();
    let k = t.partition_point(|a| *a <= x).clamp(1, n - 1);
    let m = |i: usize| (y[i + 1] - y[i]) / (t[i + 1] - t[i]);
    let d = |i: usize| if i == 0 { m(0) } else if i == n - 1 { m(n - 2) } else { let (a, b) = (m(i - 1), m(i)); if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) } };
    let h = t[k] - t[k - 1];
    let q = (x - t[k - 1]) / h;
    let (q2, q3) = (q * q, q * q * q);
    y[k - 1] * (2.0 * q3 - 3.0 * q2 + 1.0) + d(k - 1) * h * (q3 - 2.0 * q2 + q) + y[k] * (3.0 * q2 - 2.0 * q3) + d(k) * h * (q3 - q2)
}

/// Through curves of two directions that cross each other.
pub fn network(one: Vec<Vec<Piece>>, two: Vec<Vec<Piece>>) -> Res<Body> {
    let miss = || "the curves of the two directions do not all cross".to_string();
    let (mut a, mut b): (Vec<Run>, Vec<Run>) = (one.into_iter().map(Run::new).collect(), two.into_iter().map(Run::new).collect());
    if a.len() < 2 || b.len() < 2 {
        return Err("each direction needs two curves at least".into());
    }
    // In order along each other, and all going the same way.
    for swap in [false, true] {
        let (x, y) = if swap { (&mut b, &mut a) } else { (&mut a, &mut b) };
        let first: Vec<f64> = y.iter().map(|c| crossing(&x[0], c).map(|t| t.0)).collect::<Option<_>>().ok_or_else(miss)?;
        let mut order: Vec<usize> = (0..y.len()).collect();
        order.sort_by(|i, j| first[*i].total_cmp(&first[*j]));
        let mut own: Vec<Option<Run>> = y.drain(..).map(Some).collect();
        y.extend(order.iter().map(|i| own[*i].take().unwrap()));
        let last = y.len() - 1;
        for c in x.iter_mut().skip(1) {
            let (p, q) = (crossing(c, &y[0]).ok_or_else(miss)?, crossing(c, &y[last]).ok_or_else(miss)?);
            if p.0 > q.0 {
                *c = c.turned();
            }
        }
    }
    let at: Vec<Vec<(f64, f64)>> = a.iter().map(|x| b.iter().map(|y| crossing(x, y)).collect::<Option<_>>()).collect::<Option<_>>().ok_or_else(miss)?;
    let (n, m) = (a.len(), b.len());
    let unit = |v: Vec<f64>| -> Vec<f64> { let (p, q) = (v[0], v[v.len() - 1]); v.iter().map(|x| (x - p) / (q - p)).collect() };
    let us = unit((0..m).map(|j| (0..n).map(|i| at[i][j].0).sum::<f64>() / n as f64).collect());
    let vs = unit((0..n).map(|i| (0..m).map(|j| at[i][j].1).sum::<f64>() / m as f64).collect());
    if us.windows(2).chain(vs.windows(2)).any(|w| !(w[1] > w[0] + 1e-6)) {
        return Err(miss());
    }
    let cross: Vec<Vec<DVec3>> = (0..n).map(|i| (0..m).map(|j| (a[i].at(at[i][j].0) + b[j].at(at[i][j].1)) * 0.5).collect()).collect();
    let sa: Vec<Vec<f64>> = (0..n).map(|i| (0..m).map(|j| at[i][j].0).collect()).collect();
    let tb: Vec<Vec<f64>> = (0..m).map(|j| (0..n).map(|i| at[i][j].1).collect()).collect();
    let go = |u: f64, v: f64| {
        let x: Vec<DVec3> = (0..n).map(|i| a[i].at(rising(&us, &sa[i], u))).collect();
        let y: Vec<DVec3> = (0..m).map(|j| b[j].at(rising(&vs, &tb[j], v))).collect();
        let z: Vec<DVec3> = (0..n).map(|i| through(&us, &cross[i], u)).collect();
        through(&vs, &x, v) + through(&us, &y, u) - through(&vs, &z, v)
    };
    let s = bent::fit(&go, &us, &vs, [8usize.div_ceil(m - 1), 8usize.div_ceil(n - 1)], [false, false], 5e-6).ok_or("no surface runs through the curves")?;
    let [(p, q), (r, t)] = s.range();
    Ok(Body::new(vec![patch(&Surf::Sheet(s.into()), false, DVec2::new(p, r), DVec2::new(q, t))]))
}

// ---------- laid round ----------

/// What a loop drawn in the parameters of a round surface encloses between
/// that and another one. `data`: for each piece the count of its points,
/// then the points.
pub fn wrapped(s: [Surf; 2], data: &[f64], scale: f64) -> Res<Body> {
    let mut runs: Vec<Vec<DVec2>> = vec![];
    let mut i = 0;
    while i < data.len() {
        let n = data[i] as usize;
        if n < 2 || i + 1 + 2 * n > data.len() {
            return Err("malformed loop".into());
        }
        runs.push(data[i + 1..i + 1 + 2 * n].chunks(2).map(|p| DVec2::new(p[0], p[1])).collect());
        i += 1 + 2 * n;
    }
    if runs.is_empty() {
        return Err("malformed loop".into());
    }
    // Curves are fitted where an angle counts as the arc it makes.
    let even = |q: &DVec2| DVec3::new(q.x * scale, q.y, 0.0);
    let curves: Vec<Spline> = runs
        .iter()
        .map(|r| {
            let p: Vec<DVec3> = r.iter().map(even).collect();
            if p.len() == 2 { Some(Spline { deg: 1, knots: vec![0.0, 0.0, 1.0, 1.0], cps: p, w: vec![] }) } else { Spline::through(&p, End::NotAKnot) }
        })
        .collect::<Option<_>>()
        .ok_or("a curve could not be wrapped")?;
    let k = runs.len();
    let sides = s.iter().map(|s| {
        let vs: Vec<V> = runs.iter().map(|r| vert(s.at(r[0]))).collect();
        let l: Loop = (0..k)
            .map(|i| {
                let c = &curves[i];
                let (a, b) = c.range();
                let go = |x: f64| { let q = c.eval(a + (b - a) * x)[0]; s.p(q.x / scale, q.y) };
                Ok(Co::new(&drawn(&go, &vs[i], &vs[(i + 1) % k])?, true))
            })
            .collect::<Res<_>>()?;
        let f = face(s.clone(), false, vec![l]);
        if !(f.props().area() > 0.0) {
            return Err("the loop crosses itself".to_string());
        }
        Ok(Body::new(vec![f]))
    });
    let v: Vec<Body> = sides.collect::<Res<_>>()?;
    filled(&v[0], &v[1])
}
