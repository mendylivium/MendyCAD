//! Repair Sketch: what keeps a sketch from being a clean, closed contour.

use glam::DVec2;

use crate::define::split_entity;
use crate::sketch::{Constraint, DefinitionState, EntityId, EntityKind, PointId, Sketch};
use crate::sketch_ops::intersections;

/// Ends closer than this are the same place for a contour.
const SAME: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Two ends that do not quite meet.
    Gap(PointId, PointId),
    /// An end that does not quite reach another entity.
    Short(PointId, EntityId),
    /// An end on the middle of another entity, which has no corner there.
    Middle(PointId, EntityId),
    /// So short that it was hardly meant.
    Tiny(EntityId),
    /// The second one lies on the first.
    Overlap(EntityId, EntityId),
    /// Two that cross without a common point.
    Crossing(EntityId, EntityId),
    /// Three or more ends at one place.
    Branch(usize),
    /// An end with nothing near it.
    Open(PointId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub kind: Kind,
    pub at: DVec2,
    /// Width of a gap, length of an entity.
    pub size: f64,
    pub entities: Vec<EntityId>,
}

impl Problem {
    pub fn title(&self) -> &'static str {
        match self.kind {
            Kind::Gap(..) => "Two point gap",
            Kind::Short(..) => "Gap to an entity",
            Kind::Middle(..) => "End on the middle of an entity",
            Kind::Tiny(_) => "Small entity",
            Kind::Overlap(..) => "Overlapping entities",
            Kind::Crossing(..) => "Crossing entities",
            Kind::Branch(_) => "More than two ends meet",
            Kind::Open(_) => "Open end",
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.kind {
            Kind::Gap(..) => "Fix joins the two ends.",
            Kind::Short(..) => "Fix puts the end onto the entity.",
            Kind::Middle(..) => "Fix divides the entity there.",
            Kind::Tiny(_) => "Fix deletes it and joins what it connected.",
            Kind::Overlap(..) => "Fix deletes the one that lies on the other.",
            Kind::Crossing(..) => "Trim one of them, or split both.",
            Kind::Branch(_) => "A contour has two ends at each corner: trim or delete the one too many.",
            Kind::Open(_) => "Extend it, or draw what is missing.",
        }
    }

    pub fn fixable(&self) -> bool {
        !matches!(self.kind, Kind::Crossing(..) | Kind::Branch(_) | Kind::Open(_))
    }
}

/// The two ends of an open entity.
fn ends(s: &Sketch, e: EntityId) -> Option<(PointId, PointId)> {
    match s.entities[e].kind {
        EntityKind::Line { a, b } | EntityKind::Arc { start: a, end: b, .. } => Some((a, b)),
        EntityKind::Spline { .. } => s.spline(e).filter(|d| !d.closed && d.points.len() >= 2).map(|d| (d.points[0], d.points[d.points.len() - 1])),
        _ => None,
    }
}

fn length(s: &Sketch, e: EntityId) -> f64 {
    match s.entities[e].kind {
        EntityKind::Line { a, b } => s.p(a).distance(s.p(b)),
        EntityKind::Circle { radius, .. } => radius * std::f64::consts::TAU,
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let (u, v) = (s.p(start) - c, s.p(end) - c);
            let sweep = (v.to_angle() - u.to_angle()).rem_euclid(std::f64::consts::TAU);
            u.length() * if sweep < 1e-9 { std::f64::consts::TAU } else { sweep }
        }
        EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => s.spline_samples(e).windows(2).map(|w| w[0].distance(w[1])).sum(),
        EntityKind::Point { .. } => f64::INFINITY,
    }
}

/// Does the entity `b` lie on `a`, all of it?
fn covers(s: &Sketch, a: EntityId, b: EntityId) -> bool {
    let on = |p: DVec2| s.distance_to_entity(a, p) < SAME;
    match (s.entities[a].kind, s.entities[b].kind) {
        (EntityKind::Line { .. }, EntityKind::Line { a: p, b: q }) => on(s.p(p)) && on(s.p(q)),
        (EntityKind::Circle { center: c, radius: r }, EntityKind::Circle { center: d, radius: t }) => s.p(c).distance(s.p(d)) < SAME && (r - t).abs() < SAME,
        (EntityKind::Circle { center: c, .. } | EntityKind::Arc { center: c, .. }, EntityKind::Arc { center: d, start, end }) => {
            if s.p(c).distance(s.p(d)) > SAME {
                return false;
            }
            let o = s.p(d);
            let (u, sweep) = (s.p(start) - o, (s.p(end) - o).to_angle() - (s.p(start) - o).to_angle());
            let sweep = sweep.rem_euclid(std::f64::consts::TAU);
            on(s.p(start)) && on(s.p(end)) && (1..8).all(|k| on(o + DVec2::from_angle(sweep * k as f64 / 8.0).rotate(u)))
        }
        _ => false,
    }
}

/// Do two lines lie on each other in part?
fn shares(s: &Sketch, a: EntityId, b: EntityId) -> Option<DVec2> {
    let ((a0, a1), (b0, b1)) = (s.line_points(a)?, s.line_points(b)?);
    let (o, d) = (s.p(a0), (s.p(a1) - s.p(a0)).try_normalize()?);
    let len = s.p(a0).distance(s.p(a1));
    let along = |p: PointId| (s.p(p) - o).dot(d);
    if [b0, b1].iter().any(|p| (s.p(*p) - o).perp_dot(d).abs() > SAME) {
        return None;
    }
    let (lo, hi) = (along(b0).min(along(b1)).max(0.0), along(b0).max(along(b1)).min(len));
    (hi - lo > 1e-4).then(|| o + d * (lo + hi) / 2.0)
}

/// Everything wrong with the contours. Gaps wider than `tolerance`, and
/// entities longer, are taken as meant.
pub fn find(s: &Sketch, tolerance: f64) -> Vec<Problem> {
    let ids: Vec<EntityId> = s.live_entities().filter(|(_, e)| !e.construction && e.reference.is_none() && !matches!(e.kind, EntityKind::Point { .. })).map(|(i, _)| i).collect();
    let mut out: Vec<Problem> = vec![];
    let mut tiny = vec![];
    for &e in &ids {
        let len = length(s, e);
        if len < tolerance {
            let pts = s.entity_points(e);
            let at = pts.iter().map(|p| s.p(*p)).sum::<DVec2>() / pts.len().max(1) as f64;
            out.push(Problem { kind: Kind::Tiny(e), at, size: len, entities: vec![e] });
            tiny.push(e);
        }
    }
    // Who ends where. Tiny ones are a problem of their own.
    let tips: Vec<(PointId, EntityId)> = ids.iter().filter(|e| !tiny.contains(e)).filter_map(|e| ends(s, *e).map(|(a, b)| [(a, *e), (b, *e)])).flatten().collect();
    let here = |p: DVec2| tips.iter().filter(|t| s.p(t.0).distance(p) < SAME).count();
    let by_tiny = |p: DVec2| tiny.iter().filter_map(|e| ends(s, *e)).any(|(a, b)| s.p(a).distance(p) < SAME || s.p(b).distance(p) < SAME);
    // What lies on another entity goes as a whole; its ends are no matter.
    let covered: Vec<EntityId> = ids.iter().copied().filter(|b| ids.iter().any(|a| a != b && covers(s, *a, *b))).collect();
    let loose: Vec<(PointId, EntityId)> = tips.iter().copied().filter(|t| here(s.p(t.0)) == 1 && !by_tiny(s.p(t.0)) && !covered.contains(&t.1)).collect();
    // The nearest ends belong together.
    let mut pairs: Vec<(f64, usize, usize)> = vec![];
    for i in 0..loose.len() {
        for j in i + 1..loose.len() {
            let d = s.p(loose[i].0).distance(s.p(loose[j].0));
            // Not the two ends of one short arc or line.
            if d < tolerance && loose[i].1 != loose[j].1 || (d < tolerance && length(s, loose[i].1) > 4.0 * tolerance) {
                pairs.push((d, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = vec![false; loose.len()];
    for (d, i, j) in pairs {
        if !used[i] && !used[j] {
            (used[i], used[j]) = (true, true);
            let (a, b) = (loose[i], loose[j]);
            let mut entities = vec![a.1, b.1];
            entities.dedup();
            out.push(Problem { kind: Kind::Gap(a.0, b.0), at: (s.p(a.0) + s.p(b.0)) / 2.0, size: d, entities });
        }
    }
    for (p, own) in loose.iter().enumerate().filter(|(i, _)| !used[*i]).map(|(_, t)| t) {
        let at = s.p(*p);
        let near = ids.iter().filter(|e| *e != own && !tiny.contains(e)).map(|e| (s.distance_to_entity(*e, at), *e)).min_by(|a, b| a.0.total_cmp(&b.0));
        let problem = match near {
            Some((d, e)) if d < SAME => Problem { kind: Kind::Middle(*p, e), at, size: 0.0, entities: vec![*own, e] },
            Some((d, e)) if d < tolerance => Problem { kind: Kind::Short(*p, e), at, size: d, entities: vec![*own, e] },
            _ => Problem { kind: Kind::Open(*p), at, size: 0.0, entities: vec![*own] },
        };
        out.push(problem);
    }
    let mut corners: Vec<DVec2> = vec![];
    for (p, _) in &tips {
        let at = s.p(*p);
        let n = here(at);
        if n > 2 && !corners.iter().any(|c| c.distance(at) < SAME) {
            corners.push(at);
            out.push(Problem { kind: Kind::Branch(n), at, size: 0.0, entities: tips.iter().filter(|t| s.p(t.0).distance(at) < SAME).map(|t| t.1).collect() });
        }
    }
    let mut lying: Vec<(EntityId, EntityId)> = vec![];
    for (i, &a) in ids.iter().enumerate() {
        for &b in &ids[i + 1..] {
            let found = if covers(s, a, b) {
                Some((a, b, middle(s, b)))
            } else if covers(s, b, a) {
                Some((b, a, middle(s, a)))
            } else {
                shares(s, a, b).map(|p| (a, b, p))
            };
            if let Some((x, y, at)) = found {
                lying.push((a, b));
                out.push(Problem { kind: Kind::Overlap(x, y), at, size: length(s, y), entities: vec![x, y] });
            }
        }
    }
    for &a in &ids {
        for (p, b) in intersections(s, a) {
            let known = |x: EntityId| ends(s, x).is_some_and(|(u, v)| s.p(u).distance(p) < tolerance.min(1e-3) || s.p(v).distance(p) < tolerance.min(1e-3));
            if b > a && ids.contains(&b) && !lying.contains(&(a, b)) && !known(a) && !known(b) {
                out.push(Problem { kind: Kind::Crossing(a, b), at: p, size: 0.0, entities: vec![a, b] });
            }
        }
    }
    out
}

fn middle(s: &Sketch, e: EntityId) -> DVec2 {
    match s.entities[e].kind {
        EntityKind::Circle { center, radius } => s.p(center) + DVec2::X * radius,
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let (u, v) = (s.p(start) - c, s.p(end) - c);
            c + DVec2::from_angle((v.to_angle() - u.to_angle()).rem_euclid(std::f64::consts::TAU) / 2.0).rotate(u)
        }
        _ => {
            let p = s.entity_points(e);
            p.iter().map(|p| s.p(*p)).sum::<DVec2>() / p.len().max(1) as f64
        }
    }
}

/// Add a relation, unless the sketch then contradicts itself.
fn relate(s: &mut Sketch, c: Constraint) -> Result<(), String> {
    let before = s.clone();
    let was_over = s.state() == DefinitionState::OverDefined;
    s.add_constraint(c, DVec2::ZERO);
    s.solve();
    if !was_over && s.state() == DefinitionState::OverDefined {
        *s = before;
        return Err("Dimensions or relations hold them apart. Change or delete those first.".into());
    }
    Ok(())
}

/// Make two ends one place.
fn join(s: &mut Sketch, a: PointId, b: PointId) -> Result<(), String> {
    relate(s, Constraint::Coincident(a, b))?;
    if s.p(a).distance(s.p(b)) > SAME { Err("They could not be brought together.".into()) } else { Ok(()) }
}

/// Mend one problem. If that fails, the sketch is as it was.
pub fn fix(s: &mut Sketch, p: &Problem) -> Result<(), String> {
    let before = s.clone();
    let foreign = |s: &Sketch, e: EntityId| s.entities[e].converted.is_some() || s.entities[e].reference.is_some();
    let done = (|| match p.kind {
        Kind::Gap(a, b) => join(s, a, b),
        Kind::Short(a, e) => {
            let c = match s.entities[e].kind {
                EntityKind::Line { .. } => Constraint::PointOnLine(a, e),
                EntityKind::Circle { .. } | EntityKind::Arc { .. } => Constraint::PointOnCircle(a, e),
                _ => return Err("An end cannot be put onto a spline or an ellipse.".into()),
            };
            relate(s, c)?;
            if s.distance_to_entity(e, s.p(a)) > SAME { Err("It could not be brought there.".into()) } else { Ok(()) }
        }
        Kind::Middle(a, e) => {
            if foreign(s, e) {
                return Err("Converted entities cannot be divided.".into());
            }
            // What the end was held by says less than the corner it becomes.
            for c in s.constraints.iter_mut().filter(|c| !c.deleted) {
                if matches!(c.kind, Constraint::PointOnLine(x, y) | Constraint::PointOnCircle(x, y) | Constraint::Midpoint(x, y) if x == a && y == e) {
                    c.deleted = true;
                }
            }
            let n = s.points.len();
            let at = s.p(a);
            split_entity(s, e, at)?;
            join(s, n, a)
        }
        Kind::Tiny(e) => {
            if foreign(s, e) {
                return Err("Converted entities cannot be deleted here.".into());
            }
            let tips = ends(s, e);
            s.delete_entity(e);
            s.solve();
            match tips.filter(|(a, b)| !s.points[*a].deleted && !s.points[*b].deleted && a != b) {
                Some((a, b)) => join(s, a, b),
                None => Ok(()),
            }
        }
        Kind::Overlap(a, b) => {
            if !covers(s, a, b) {
                return Err("They overlap only in part: trim one of them.".into());
            }
            // Of two that are equal, the converted one stays.
            let gone = if foreign(s, b) && covers(s, b, a) { a } else { b };
            if foreign(s, gone) {
                return Err("Converted entities cannot be deleted here.".into());
            }
            s.delete_entity(gone);
            s.solve();
            Ok(())
        }
        Kind::Crossing(..) | Kind::Branch(_) | Kind::Open(_) => Err("This needs a decision of yours.".into()),
    })();
    if done.is_err() {
        *s = before;
    }
    done
}

/// Mend what can be mended. Returns how many were, and what is left.
pub fn fix_all(s: &mut Sketch, tolerance: f64) -> (usize, Vec<Problem>) {
    let mut done = 0;
    let mut failed: Vec<(DVec2, std::mem::Discriminant<Kind>)> = vec![];
    // Each mending can change the others.
    for _ in 0..500 {
        let list = find(s, tolerance);
        // What lies on another entity first: it moves apart from it otherwise.
        let rank = |p: &&Problem| match p.kind {
            Kind::Overlap(..) => 0,
            Kind::Tiny(_) => 1,
            Kind::Gap(..) => 2,
            Kind::Short(..) => 3,
            _ => 4,
        };
        let next = list.iter().filter(|p| p.fixable() && !failed.iter().any(|f| f.0.distance(p.at) < SAME && f.1 == std::mem::discriminant(&p.kind))).min_by_key(rank).cloned();
        let Some(p) = next else { return (done, list) };
        match fix(s, &p) {
            Ok(()) => done += 1,
            Err(_) => failed.push((p.at, std::mem::discriminant(&p.kind))),
        }
    }
    (done, find(s, tolerance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::regions;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// Lines, each with points of its own where the ends differ.
    fn lines(list: &[(DVec2, DVec2)]) -> Sketch {
        let mut s = Sketch::new();
        for (a, b) in list {
            let mut p = |q: DVec2| s.points.iter().skip(1).position(|x| x.pos == q).map_or_else(|| s.add_point(q), |i| i + 1);
            let (a, b) = (p(*a), p(*b));
            s.add_line(a, b, false);
        }
        s.solve();
        s
    }

    fn kinds(s: &Sketch) -> Vec<&'static str> {
        find(s, 0.5).iter().map(|p| p.title()).collect()
    }

    #[test]
    fn clean_ones_have_none() {
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30., 10.), v(30., 20.)), (v(30., 20.), v(10., 20.)), (v(10., 20.), v(10., 10.))]);
        let c = s.add_point(v(20., 15.));
        s.add_entity(EntityKind::Circle { center: c, radius: 3.0 }, false);
        // Construction may cross what it likes.
        let (a, b) = (s.add_point(v(0., 15.)), s.add_point(v(50., 15.)));
        s.add_line(a, b, true);
        assert!(kinds(&s).is_empty(), "{:?}", find(&s, 0.5));
        // Joined by a relation rather than by a common point.
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30.001, 10.), v(20., 30.)), (v(20., 30.), v(10., 10.))]);
        s.add_constraint(Constraint::Coincident(2, 3), DVec2::ZERO);
        s.solve();
        assert!(kinds(&s).is_empty(), "{:?}", find(&s, 0.5));
    }

    #[test]
    fn gap_is_found_and_closed() {
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30.2, 10.1), v(20., 30.)), (v(20., 30.), v(10., 10.))]);
        assert!(regions(&s).is_empty());
        let l = find(&s, 0.5);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(matches!(l[0].kind, Kind::Gap(..)) && (l[0].size - 0.05f64.sqrt()).abs() < 1e-9);
        // A smaller tolerance takes it for meant: two open ends.
        assert_eq!(find(&s, 0.1).iter().map(|p| p.title()).collect::<Vec<_>>(), ["Open end", "Open end"]);
        fix(&mut s, &l[0]).unwrap();
        assert!(kinds(&s).is_empty() && regions(&s).len() == 1);
    }

    #[test]
    fn held_apart_stays() {
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30.2, 10.), v(20., 30.)), (v(20., 30.), v(10., 10.))]);
        for p in 1..s.points.len() {
            s.add_constraint(Constraint::FixPoint(p, s.p(p)), DVec2::ZERO);
        }
        s.solve();
        let before = serde_json::to_string(&s).unwrap();
        let l = find(&s, 0.5);
        assert!(fix(&mut s, &l[0]).is_err());
        assert_eq!(serde_json::to_string(&s).unwrap(), before);
        let (n, left) = fix_all(&mut s, 0.5);
        assert_eq!((n, left.len()), (0, 1));
    }

    #[test]
    fn short_and_middle() {
        // The middle line stops 0.2 short of the right side.
        let outline = [(v(0.5, 0.5), v(40., 0.5)), (v(40., 0.5), v(40., 20.)), (v(40., 20.), v(0.5, 20.)), (v(0.5, 20.), v(0.5, 0.5))];
        let mut s = lines(&[&outline[..], &[(v(0.5, 10.), v(39.8, 10.))]].concat());
        assert_eq!(kinds(&s), ["End on the middle of an entity", "Gap to an entity"]);
        let (n, left) = fix_all(&mut s, 0.5);
        // Put there, the end is on the middle of the side, which is divided.
        assert_eq!(n, 3, "{left:?}");
        assert!(left.iter().all(|p| matches!(p.kind, Kind::Branch(3))), "{left:?}");
        assert_eq!(left.len(), 2);
    }

    #[test]
    fn tiny_overlap_crossing_branch() {
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30., 10.), v(30.1, 10.1)), (v(30.1, 10.1), v(20., 30.)), (v(20., 30.), v(10., 10.))]);
        assert_eq!(kinds(&s), ["Small entity"]);
        assert_eq!(fix_all(&mut s, 0.5).0, 1);
        assert!(kinds(&s).is_empty() && regions(&s).len() == 1, "{:?}", find(&s, 0.5));

        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30., 10.), v(20., 30.)), (v(20., 30.), v(10., 10.))]);
        let (a, b) = (s.add_point(v(10., 10.)), s.add_point(v(30., 10.)));
        s.add_line(a, b, false);
        assert!(kinds(&s).contains(&"Overlapping entities"));
        fix_all(&mut s, 0.5);
        assert!(kinds(&s).is_empty(), "{:?}", find(&s, 0.5));

        // One within another is a single problem, and leaves the long one whole.
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(30., 10.), v(20., 30.)), (v(20., 30.), v(10., 10.)), (v(15., 10.), v(25., 10.))]);
        assert_eq!(kinds(&s), ["Overlapping entities"]);
        assert_eq!(fix_all(&mut s, 0.5).0, 1);
        assert_eq!(s.live_entities().count(), 3);

        let s = lines(&[(v(0.5, 0.5), v(20., 20.)), (v(0.5, 20.), v(20., 0.5))]);
        assert_eq!(kinds(&s).iter().filter(|k| **k == "Crossing entities").count(), 1, "{:?}", kinds(&s));
        let mut s = lines(&[(v(10., 10.), v(30., 10.)), (v(20., 10.), v(50., 10.))]);
        let l = find(&s, 0.5);
        let o = l.iter().find(|p| matches!(p.kind, Kind::Overlap(..))).unwrap();
        assert!(fix(&mut s, o).unwrap_err().contains("part"));
    }

    /// Closing the gap moves the bottom line, on which a short one lies.
    #[test]
    fn in_the_right_order() {
        let mut s = lines(&[(v(5., 5.), v(60., 5.)), (v(60.2, 5.1), v(60., 45.)), (v(60., 45.), v(59.9, 45.1)), (v(59.9, 45.1), v(5., 45.)), (v(5., 45.), v(5., 5.)), (v(20., 5.), v(40., 5.))]);
        assert_eq!(fix_all(&mut s, 0.5), (3, vec![]));
        assert_eq!((s.live_entities().count(), regions(&s).len()), (4, 1));
    }

    #[test]
    fn circles_and_arcs() {
        let mut s = Sketch::new();
        let c = s.add_point(v(20., 20.));
        s.add_entity(EntityKind::Circle { center: c, radius: 5.0 }, false);
        s.add_entity(EntityKind::Circle { center: c, radius: 5.0 }, false);
        let (a, b) = (s.add_point(v(25., 20.)), s.add_point(v(20., 25.)));
        s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
        assert_eq!(kinds(&s).iter().filter(|k| **k == "Overlapping entities").count(), 3);
        fix_all(&mut s, 0.5);
        assert_eq!(s.live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Circle { .. })).count(), 1);
        assert!(kinds(&s).is_empty(), "{:?}", find(&s, 0.5));
    }
}
