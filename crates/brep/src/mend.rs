//! Faces taken away where those around them do not simply come to meet: a
//! clip that stands against a ribbed wall, say. The surfaces around it go on
//! through it, and of the rooms they part it into those go (or are filled)
//! that one of its faces bounds.

use crate::boolean::{Made, Op, combine, sound};
use crate::make::{Res, block};
use crate::math::*;
use crate::sheets;
use crate::surf::Surf;
use crate::topo::*;
use glam::{DVec2, DVec3};
use std::collections::{HashMap, HashSet};

/// The body without these faces, closed again.
pub fn closed_up(b: &Body, ids: &[u64]) -> Res<Made> {
    if !b.closed() {
        return Err("only a solid".into());
    }
    let mut at = b.clone();
    // What each face was at first.
    let mut was: HashMap<u64, u64> = b.faces.iter().map(|f| (f.id, f.id)).collect();
    for _ in 0..ids.len() {
        let Some(first) = at.faces.iter().position(|f| was.get(&f.id).is_some_and(|o| ids.contains(o))) else { break };
        let (group, around) = group(&at, first, &|f| was.get(&f.id).is_some_and(|o| ids.contains(o)));
        // Taken off or filled: what changes less, if both would do. In a
        // close box, else a wide one, as a sharp corner may lie far out.
        let made = [0.07, 1.3].into_iter().find_map(|room| {
            let v = at.volume();
            [Op::Cut, Op::Join].into_iter().filter_map(|op| without(&at, &group, &around, op, room).ok()).min_by(|a, b| (a.body.volume() - v).abs().total_cmp(&(b.body.volume() - v).abs()))
        });
        let m = made.ok_or("the faces around it cannot close the gap")?;
        let mut now = HashMap::new();
        for f in &m.body.faces {
            if let Some(o) = m.from.iter().filter(|p| p[0] == f.id).find_map(|p| was.get(&p[1])) {
                now.insert(f.id, *o);
            }
        }
        (at, was) = (m.body, now);
    }
    if at.faces.iter().any(|f| was.get(&f.id).is_some_and(|o| ids.contains(o))) {
        return Err("some of the faces are left".into());
    }
    // What was cut apart on the way comes together again, and only that.
    let (body, new) = crate::clean::clean_if(&at, &|f, g| was.get(&f.id).is_some_and(|o| was.get(&g.id) == Some(o)));
    let from = new.into_iter().filter_map(|p| was.get(&p[1]).map(|o| [p[0], *o])).collect::<HashSet<_>>().into_iter().collect();
    Ok(Made { body, from, loose: 0 })
}

/// The faces that go and hang together with one of them, and those they end at.
fn group(b: &Body, first: usize, goes: &dyn Fn(&F) -> bool) -> (HashSet<usize>, Vec<usize>) {
    let uses = b.uses();
    let (mut all, mut around) = (HashSet::from([first]), HashSet::new());
    let mut look = vec![first];
    while let Some(i) = look.pop() {
        for c in b.faces[i].cos() {
            for u in &uses[&std::sync::Arc::as_ptr(&c.e)] {
                if !goes(&b.faces[u.0]) {
                    around.insert(u.0);
                } else if all.insert(u.0) {
                    look.push(u.0);
                }
            }
        }
    }
    let mut around: Vec<usize> = around.into_iter().collect();
    around.sort();
    (all, around)
}

fn without(b: &Body, group: &HashSet<usize>, around: &[usize], op: Op, room: f64) -> Res<Made> {
    let gone: HashSet<u64> = group.iter().map(|i| b.faces[*i].id).collect();
    let near = group.iter().fold(Bbox::EMPTY, |x, i| x.join(b.faces[*i].tight_bbox()));
    let by = near.size() * room + 1e-3;
    // (Not by the same on all sides, so as to lie on nothing else.)
    let x = block(near.lo - DVec3::new(1.0, 1.031, 1.057) * by, near.hi + DVec3::new(1.043, 1.011, 1.019) * by);
    let held = if op == Op::Cut { combine(b, &x, Op::Common)? } else { combine(&x, b, Op::Cut)? };
    let mut tools: Vec<F> = vec![];
    let corners: Vec<DVec3> = (0..8).map(|i| { let b = x.bbox(); DVec3::new(if i & 1 == 0 { b.lo.x } else { b.hi.x }, if i & 2 == 0 { b.lo.y } else { b.hi.y }, if i & 4 == 0 { b.lo.z } else { b.hi.z }) }).collect();
    for i in around {
        let f = &b.faces[*i];
        let at: Vec<DVec3> = f.cos().map(|c| c.e.mid()).take(12).collect();
        if tools.iter().any(|t| t.s.same(&f.s, &at).is_some()) {
            continue;
        }
        let (lo, hi) = if let Surf::Sheet(_) = f.s { (DVec2::ZERO, DVec2::ZERO) } else { corners.iter().map(|p| f.s.uv(*p)).fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(q), b.max(q))) };
        tools.push(sheets::past(&f.s, lo, hi, by));
    }
    let of: HashMap<u64, u64> = held.from.iter().map(|p| (p[0], p[1])).collect();
    let (rooms, from) = sheets::pieces(&held.body, &tools.iter().map(|t| Body::new(vec![t.clone()])).collect::<Vec<_>>());
    let from: HashMap<u64, u64> = from.into_iter().filter_map(|p| of.get(&p[1]).map(|o| (p[0], *o))).collect();
    let walls: HashSet<u64> = x.faces.iter().map(|f| f.id).collect();
    let mut made = Made { body: b.clone(), from: b.faces.iter().map(|f| [f.id, f.id]).collect(), loose: 0 };
    let mut any = false;
    for r in &rooms {
        let is = |set: &HashSet<u64>| r.faces.iter().any(|f| from.get(&f.id).is_some_and(|o| set.contains(o)));
        if !is(&gone) {
            continue;
        }
        if is(&walls) {
            return Err("it has no end".into());
        }
        any = true;
        let m = combine(&made.body, r, op)?;
        let old: HashMap<u64, u64> = made.from.iter().map(|p| (p[0], p[1])).collect();
        made = Made { from: m.from.iter().filter_map(|p| old.get(&p[1]).map(|o| [p[0], *o])).collect(), body: m.body, loose: 0 };
    }
    if !any || made.body.faces.is_empty() {
        return Err("nothing is left".into());
    }
    sound(&made.body)?;
    if made.body.solids().len() > b.solids().len() {
        return Err("it comes apart".into());
    }
    // New faces go on from those around, from one they touch if they can.
    let of: HashMap<u64, u64> = made.from.iter().map(|p| (p[0], p[1])).collect();
    let uses = made.body.uses();
    for f in made.body.faces.iter().filter(|f| !of.contains_key(&f.id)) {
        let at = [f.inner()];
        let beside: HashSet<u64> = f.cos().flat_map(|c| &uses[&std::sync::Arc::as_ptr(&c.e)]).filter_map(|u| of.get(&made.body.faces[u.0].id).copied()).collect();
        let on = |i: &&usize| b.faces[**i].s.same(&f.s, &at).is_some();
        if let Some(i) = around.iter().filter(on).max_by_key(|i| beside.contains(&b.faces[**i].id)) {
            made.from.push([f.id, b.faces[*i].id]);
        }
    }
    let left = made.from.iter().any(|p| gone.contains(&p[1]) && made.body.faces.iter().any(|f| f.id == p[0]));
    if left { Err("some of it is left".into()) } else { Ok(made) }
}
