//! Sketch editing operations that need geometry: Power Trim, intersections.

use glam::{DVec2, DVec3};
use std::f64::consts::TAU;

use crate::document::{EdgeRef, Frame, PlaneRef};
use crate::sketch::{Constraint, EdgeSpot, EntityId, EntityKind, OffsetItem, PointId, Sketch, angle_of};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Curve {
    Seg(DVec2, DVec2),
    /// center, radius, start angle, sweep (CCW, TAU for full circle)
    Arc(DVec2, f64, f64, f64),
}

fn curve_of(s: &Sketch, e: EntityId) -> Option<Curve> {
    match s.entities[e].kind {
        EntityKind::Line { a, b } => Some(Curve::Seg(s.p(a), s.p(b))),
        EntityKind::Circle { center, radius } => Some(Curve::Arc(s.p(center), radius, 0.0, TAU)),
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let a0 = angle_of(s.p(start) - c);
            let mut sw = (angle_of(s.p(end) - c) - a0).rem_euclid(TAU);
            if sw < 1e-9 {
                sw = TAU;
            }
            Some(Curve::Arc(c, s.p(start).distance(c), a0, sw))
        }
        EntityKind::Point { .. } | EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => None,
    }
}

/// Parameter of point `p` on curve: t∈[0,1] for segments, angle offset
/// from the start for arcs.
fn param(c: &Curve, p: DVec2) -> f64 {
    match *c {
        Curve::Seg(a, b) => {
            let d = b - a;
            (p - a).dot(d) / d.length_squared().max(1e-18)
        }
        Curve::Arc(ctr, _, a0, _) => (angle_of(p - ctr) - a0).rem_euclid(TAU),
    }
}

fn on_curve(c: &Curve, p: DVec2, tol: f64) -> bool {
    match *c {
        Curve::Seg(..) => {
            let t = param(c, p);
            t >= -tol && t <= 1.0 + tol
        }
        Curve::Arc(_, _, _, sw) => {
            if sw >= TAU - 1e-9 {
                return true;
            }
            let t = param(c, p);
            t <= sw + tol || t >= TAU - tol
        }
    }
}

/// How far a point is from a curve between its ends.
fn distance_to(c: &Curve, p: DVec2) -> f64 {
    match *c {
        Curve::Seg(a, b) => {
            let d = b - a;
            let t = ((p - a).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
            p.distance(a + d * t)
        }
        Curve::Arc(m, r, a0, sweep) => {
            if on_curve(c, p, 0.0) {
                return (p.distance(m) - r).abs();
            }
            let end = |a: f64| p.distance(m + DVec2::from_angle(a) * r);
            end(a0).min(end(a0 + sweep))
        }
    }
}

pub(crate) fn intersect(a: &Curve, b: &Curve) -> Vec<DVec2> {
    let mut pts = vec![];
    match (*a, *b) {
        (Curve::Seg(p, q), Curve::Seg(r, s)) => {
            let d1 = q - p;
            let d2 = s - r;
            let den = d1.perp_dot(d2);
            if den.abs() > 1e-12 {
                let t = (r - p).perp_dot(d2) / den;
                pts.push(p + d1 * t);
            }
        }
        (Curve::Seg(p, q), Curve::Arc(c, r, ..)) | (Curve::Arc(c, r, ..), Curve::Seg(p, q)) => {
            let d = q - p;
            let f = p - c;
            let (aa, bb, cc) = (d.dot(d), 2.0 * f.dot(d), f.dot(f) - r * r);
            let disc = bb * bb - 4.0 * aa * cc;
            if disc >= -1e-12 && aa > 1e-18 {
                let sq = disc.max(0.0).sqrt();
                for t in [(-bb - sq) / (2.0 * aa), (-bb + sq) / (2.0 * aa)] {
                    pts.push(p + d * t);
                }
            }
        }
        (Curve::Arc(c1, r1, ..), Curve::Arc(c2, r2, ..)) => {
            let dv = c2 - c1;
            let dd = dv.length();
            if dd > 1e-12 && dd <= r1 + r2 + 1e-9 && dd >= (r1 - r2).abs() - 1e-9 {
                let a = (r1 * r1 - r2 * r2 + dd * dd) / (2.0 * dd);
                let h = (r1 * r1 - a * a).max(0.0).sqrt();
                let m = c1 + dv * (a / dd);
                let perp = DVec2::new(-dv.y, dv.x) / dd;
                pts.push(m + perp * h);
                pts.push(m - perp * h);
            }
        }
    }
    let tol = 1e-7;
    pts.into_iter().filter(|p| on_curve(a, *p, tol) && on_curve(b, *p, tol)).collect()
}

/// All intersection points between entity `e` and other live entities, with
/// the entity they hit.
pub fn intersections(s: &Sketch, e: EntityId) -> Vec<(DVec2, EntityId)> {
    let Some(c) = curve_of(s, e) else { return vec![] };
    let mut out = vec![];
    for (o, _) in s.live_entities() {
        if o == e {
            continue;
        }
        let Some(oc) = curve_of(s, o) else { continue };
        for p in intersect(&c, &oc) {
            out.push((p, o));
        }
    }
    out
}

fn new_point_on(s: &mut Sketch, p: DVec2, other: Option<EntityId>) -> PointId {
    // Reuse an existing point when the intersection is at one.
    if let Some((i, _)) = s.points.iter().enumerate().find(|(_, q)| !q.deleted && q.pos.distance(p) < 1e-7) {
        return i;
    }
    let id = s.add_point(p);
    if let Some(o) = other {
        match s.entities[o].kind {
            EntityKind::Line { .. } => {
                s.add_constraint(Constraint::PointOnLine(id, o), p);
            }
            EntityKind::Circle { .. } | EntityKind::Arc { .. } => {
                s.add_constraint(Constraint::PointOnCircle(id, o), p);
            }
            _ => {}
        }
    }
    id
}

/// Remove constraints that reference a point that is no longer used by
/// entity `e` but was before (SolidWorks drops relations on trimmed ends).
fn drop_point_constraints_for(s: &mut Sketch, e: EntityId, p: PointId) {
    for c in s.constraints.iter_mut() {
        if c.deleted {
            continue;
        }
        let hits_e = c.kind.entities().contains(&e);
        let hits_p = c.kind.points().contains(&p);
        if hits_e && hits_p {
            c.deleted = true;
        }
    }
}

fn cleanup_point(s: &mut Sketch, p: PointId) {
    if p == crate::sketch::ORIGIN {
        return;
    }
    let used = s.live_entities().any(|(id, _)| s.entity_points(id).contains(&p));
    if !used {
        s.points[p].deleted = true;
        for c in s.constraints.iter_mut() {
            if !c.deleted && c.kind.points().contains(&p) {
                c.deleted = true;
            }
        }
    }
}

/// Power Trim: remove the piece of entity `e` around `click` that is bounded
/// by its nearest intersections. Returns `true` when something changed.
pub fn trim(s: &mut Sketch, e: EntityId, click: DVec2) -> bool {
    let hits = intersections(s, e);
    trim_at(s, e, click, hits)
}

/// The piece of `e` around `click` that `trim` would remove.
pub fn trim_piece(s: &Sketch, e: EntityId, click: DVec2) -> Vec<DVec2> {
    trim_split(s, e, click).0
}

/// What an operation does to an entity, to be shown before it is done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    /// Pieces that go.
    pub gone: Vec<Vec<DVec2>>,
    /// Pieces that stay.
    pub kept: Vec<Vec<DVec2>>,
    /// Pieces that are new.
    pub added: Vec<Vec<DVec2>>,
}

/// The runs of a curve that are on one of `others` (true) and that are not.
fn runs(c: &Curve, others: &[Curve]) -> Vec<(bool, Vec<DVec2>)> {
    const N: usize = 96;
    let at = |t: f64| match *c {
        Curve::Seg(a, b) => a + (b - a) * t,
        Curve::Arc(m, r, a0, sweep) => m + DVec2::from_angle(a0 + sweep * t) * r,
    };
    let size = match *c {
        Curve::Seg(a, b) => a.distance(b),
        Curve::Arc(_, r, ..) => r,
    };
    // (Solving afterwards moves things by a hair.)
    let near = 1e-6 * size.max(1.0);
    let on = |t: f64| others.iter().any(|o| distance_to(o, at(t)) < near);
    let mut out: Vec<(bool, Vec<DVec2>)> = vec![(on(0.0), vec![at(0.0)])];
    for i in 1..=N {
        let t = i as f64 / N as f64;
        let now = on(t);
        let last = out.len() - 1;
        if now != out[last].0 {
            // Where it changes, closely.
            let (mut a, mut b) = ((i - 1) as f64 / N as f64, t);
            for _ in 0..40 {
                let m = (a + b) / 2.0;
                if on(m) == now { b = m } else { a = m }
            }
            out[last].1.push(at(a));
            out.push((now, vec![at(b)]));
        }
        let last = out.len() - 1;
        out[last].1.push(at(t));
    }
    out
}

/// What `op` does to the entities of `list` (lines, arcs and circles);
/// None if it cannot be done.
pub fn effect(s: &Sketch, list: &[EntityId], op: impl FnOnce(&mut Sketch) -> bool) -> Option<Effect> {
    let mut after = s.clone();
    if !op(&mut after) {
        return None;
    }
    let mut e = Effect::default();
    // What is left of one is itself, and pieces that are new entities.
    let new: Vec<Curve> = after.live_entities().filter(|(i, _)| *i >= s.entities.len()).filter_map(|(i, _)| curve_of(&after, i)).collect();
    for &i in list {
        let Some(before) = curve_of(s, i) else { continue };
        let own = if after.entities[i].deleted { None } else { curve_of(&after, i) };
        let now: Vec<Curve> = own.into_iter().chain(new.iter().copied()).collect();
        for (stays, run) in runs(&before, &now) {
            if stays { e.kept.push(run) } else { e.gone.push(run) }
        }
        if let Some(own) = own {
            e.added.extend(runs(&own, &[before]).into_iter().filter(|r| !r.0).map(|r| r.1));
        }
    }
    let long = |r: &Vec<DVec2>| r.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() > 1e-6;
    e.gone.retain(long);
    e.kept.retain(long);
    e.added.retain(long);
    Some(e)
}

/// The piece of `e` around `click` that `trim` would remove, and what of `e`
/// stays (none when all of it goes).
pub fn trim_split(s: &Sketch, e: EntityId, click: DVec2) -> (Vec<DVec2>, Vec<Vec<DVec2>>) {
    let whole = crate::silhouette::sample(s, e);
    let (Some(curve), true) = (curve_of(s, e), whole.len() > 1) else { return (whole, vec![]) };
    let (end, ring) = match curve {
        Curve::Seg(..) => (1.0, false),
        Curve::Arc(_, _, _, sw) => (sw, matches!(s.entities[e].kind, EntityKind::Circle { .. })),
    };
    let tc = param(&curve, click);
    let tc = if !ring && matches!(curve, Curve::Arc(..)) && tc > end { if tc - end > (TAU - end) / 2.0 { 0.0 } else { end } } else { tc };
    let mut t: Vec<f64> = intersections(s, e).into_iter().map(|h| param(&curve, h.0)).filter(|t| ring || (*t > 1e-6 * end && *t < end * (1.0 - 1e-6))).collect();
    t.sort_by(f64::total_cmp);
    t.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    if ring && t.len() < 2 {
        return (whole, vec![]);
    }
    let lo = t.iter().rev().find(|x| **x < tc).copied();
    let hi = t.iter().find(|x| **x > tc).copied();
    let (lo, hi) = if ring {
        let lo = lo.unwrap_or(t[t.len() - 1] - TAU);
        (lo, hi.unwrap_or(t[0] + TAU))
    } else {
        (lo.unwrap_or(0.0), hi.unwrap_or(end))
    };
    let at = |t: f64| match curve {
        Curve::Seg(a, b) => a + (b - a) * t,
        Curve::Arc(c, r, a0, _) => c + DVec2::from_angle(a0 + t) * r,
    };
    let span = |from: f64, to: f64| {
        let n = if matches!(curve, Curve::Seg(..)) { 1 } else { ((to - from).abs() / TAU * 96.0).ceil().max(2.0) as usize };
        (0..=n).map(|i| at(from + (to - from) * i as f64 / n as f64)).collect::<Vec<_>>()
    };
    let piece = span(lo, hi);
    let rest = if ring {
        vec![span(hi, lo + TAU)]
    } else {
        [(0.0, lo), (hi, end)].into_iter().filter(|(a, b)| b - a > 1e-9 * end.max(1e-9)).map(|(a, b)| span(a, b)).collect()
    };
    (piece, rest)
}

/// What a path crosses, and where (Power trim).
pub fn crossed(s: &Sketch, from: DVec2, to: DVec2) -> Vec<(EntityId, DVec2)> {
    if from.distance(to) < 1e-12 {
        return vec![];
    }
    let path = Curve::Seg(from, to);
    let mut out = vec![];
    for (e, x) in s.live_entities().filter(|(_, x)| x.reference.is_none()) {
        if matches!(x.kind, EntityKind::Point { .. }) {
            continue;
        }
        match curve_of(s, e) {
            Some(c) => out.extend(intersect(&path, &c).into_iter().map(|p| (e, p))),
            None => {
                let pts = s.spline_samples(e);
                out.extend(pts.windows(2).flat_map(|w| intersect(&path, &Curve::Seg(w[0], w[1]))).map(|p| (e, p)).take(1));
            }
        }
    }
    out.sort_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)));
    out
}

/// Trim or extend two entities until they meet in a corner. What was clicked
/// of each stays.
pub fn trim_corner(s: &mut Sketch, one: (EntityId, DVec2), two: (EntityId, DVec2)) -> Result<(), String> {
    if one.0 == two.0 {
        return Err("Select two different entities.".into());
    }
    for e in [one.0, two.0] {
        if ends(s, e).is_none() {
            return Err("A corner can be made of lines and arcs only.".into());
        }
        if s.entities[e].converted.is_some() {
            return Err("Converted entities cannot be trimmed to a corner.".into());
        }
    }
    let full = |c: Curve| match c {
        Curve::Seg(a, b) => {
            let d = (b - a).normalize_or_zero() * 1e4;
            Curve::Seg(a - d, b + d)
        }
        Curve::Arc(c, r, ..) => Curve::Arc(c, r, 0.0, TAU),
    };
    let (a, b) = (curve_of(s, one.0).unwrap(), curve_of(s, two.0).unwrap());
    let reach = |p: &DVec2| p.distance(one.1) + p.distance(two.1);
    let x = intersect(&full(a), &full(b)).into_iter().min_by(|p, q| reach(p).total_cmp(&reach(q))).ok_or("These entities do not meet.")?;
    // The end that moves: the one beyond the corner, seen from the click.
    let mut moved = vec![];
    for (e, click) in [one, two] {
        let (pa, pb) = ends(s, e).unwrap();
        let c = curve_of(s, e).unwrap();
        let first = match c {
            Curve::Seg(..) => param(&c, x) < param(&c, click),
            Curve::Arc(_, _, _, sw) => {
                let (tx, tc) = (param(&c, x), param(&c, click));
                // Outside of the arc: the nearer end goes there.
                if tx > sw { TAU - tx < tx - sw } else { tx < tc }
            }
        };
        let other = s.p(if first { pb } else { pa });
        if other.distance(x) < 1e-7 {
            return Err("Nothing of this entity would be left.".into());
        }
        moved.push((e, first, if first { pa } else { pb }));
    }
    let n = s.constraints.len();
    let shared = moved[0].2 == moved[1].2;
    if shared && s.p(moved[0].2).distance(x) < 1e-7 {
        return Ok(());
    }
    let np = new_point_on(s, x, None);
    for (e, first, old) in moved {
        if old == np {
            continue;
        }
        drop_point_constraints_for(s, e, old);
        if first { set_start(s, e, np) } else { set_end(s, e, np) }
        cleanup_point(s, old);
    }
    settle(s, n);
    Ok(())
}

/// Remove what of `e` lies between two others, or all but that.
pub fn trim_between(s: &mut Sketch, e: EntityId, bounds: [EntityId; 2], inside: bool) -> Result<(), String> {
    if bounds.contains(&e) {
        return Err("This is one of the boundaries.".into());
    }
    let curve = curve_of(s, e).ok_or("Only lines, arcs and circles can be trimmed like this.")?;
    let hits: Vec<(DVec2, EntityId)> = intersections(s, e).into_iter().filter(|h| bounds.contains(&h.1)).collect();
    let ring = matches!(s.entities[e].kind, EntityKind::Circle { .. });
    let end = match curve {
        Curve::Seg(..) => 1.0,
        Curve::Arc(_, _, _, sw) => sw,
    };
    let mut on: Vec<(f64, DVec2, EntityId)> = hits.into_iter().map(|(p, o)| (param(&curve, p), p, o)).filter(|h| ring || (h.0 > 1e-6 * end && h.0 < end * (1.0 - 1e-6))).collect();
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    on.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    if on.len() < 2 || bounds.iter().any(|b| !on.iter().any(|h| h.2 == *b)) {
        return Err("The entity must cross both boundaries.".into());
    }
    let at = |t: f64| match curve {
        Curve::Seg(a, b) => a + (b - a) * t,
        Curve::Arc(c, r, a0, _) => c + DVec2::from_angle(a0 + t) * r,
    };
    if ring {
        return Err("A circle has no ends: use Trim to closest.".into());
    }
    // The nearest crossing of each.
    let pair = on.iter().zip(on.iter().skip(1)).find(|(a, b)| a.2 != b.2).map(|(a, b)| (*a, *b)).ok_or("The entity must cross both boundaries.")?;
    let (a, b) = pair;
    if inside {
        trim_at(s, e, at((a.0 + b.0) / 2.0), vec![(a.1, a.2), (b.1, b.2)]);
    } else {
        // The far end first: it does not move the parameters of the other.
        let late = at((b.0 + end) / 2.0);
        let early = at(a.0 / 2.0);
        trim_at(s, e, late, vec![(b.1, b.2)]);
        trim_at(s, e, early, vec![(a.1, a.2)]);
    }
    Ok(())
}

fn trim_at(s: &mut Sketch, e: EntityId, click: DVec2, hits: Vec<(DVec2, EntityId)>) -> bool {
    if s.entities[e].converted.is_some() {
        // Trimming breaks the On Edge link; the pieces stay fixed in place.
        let (np, nc) = (s.points.len(), s.constraints.len());
        s.entities[e].converted = None;
        let changed = trim_at(s, e, click, hits);
        s.points[np..].iter_mut().for_each(|p| p.fixed = true);
        s.constraints[nc..].iter_mut().for_each(|c| c.deleted = true);
        return changed;
    }
    let Some(curve) = curve_of(s, e) else {
        s.delete_entity(e);
        return true;
    };
    let tc = param(&curve, click);
    let kind = s.entities[e].kind;
    match (curve, kind) {
        (Curve::Seg(..), EntityKind::Line { a, b }) | (Curve::Arc(..), EntityKind::Arc { start: a, end: b, .. }) => {
            let end_param = match curve {
                Curve::Seg(..) => 1.0,
                Curve::Arc(_, _, _, sw) => sw,
            };
            let eps = 1e-6 * end_param.max(1.0);
            let mut lo: Option<(f64, DVec2, EntityId)> = None;
            let mut hi: Option<(f64, DVec2, EntityId)> = None;
            for (p, o) in hits {
                let t = param(&curve, p);
                let t = if matches!(curve, Curve::Arc(..)) && t > end_param + eps { t - TAU } else { t };
                if t <= eps || t >= end_param - eps {
                    continue;
                }
                if t < tc && lo.is_none_or(|l| t > l.0) {
                    lo = Some((t, p, o));
                }
                if t > tc && hi.is_none_or(|h| t < h.0) {
                    hi = Some((t, p, o));
                }
            }
            match (lo, hi) {
                (None, None) => s.delete_entity(e),
                (None, Some((_, p, o))) => {
                    let np = new_point_on(s, p, Some(o));
                    drop_point_constraints_for(s, e, a);
                    set_start(s, e, np);
                    cleanup_point(s, a);
                }
                (Some((_, p, o)), None) => {
                    let np = new_point_on(s, p, Some(o));
                    drop_point_constraints_for(s, e, b);
                    set_end(s, e, np);
                    cleanup_point(s, b);
                }
                (Some((_, pl, ol)), Some((_, ph, oh))) => {
                    let p_lo = new_point_on(s, pl, Some(ol));
                    let p_hi = new_point_on(s, ph, Some(oh));
                    drop_point_constraints_for(s, e, b);
                    set_end(s, e, p_lo);
                    let construction = s.entities[e].construction;
                    let new_kind = match kind {
                        EntityKind::Line { .. } => EntityKind::Line { a: p_hi, b },
                        EntityKind::Arc { center, .. } => EntityKind::Arc { center, start: p_hi, end: b },
                        _ => unreachable!(),
                    };
                    let ne = s.add_entity(new_kind, construction);
                    // Keep straight pieces collinear / arc pieces concentric & equal.
                    match kind {
                        EntityKind::Line { .. } => {
                            s.add_constraint(Constraint::Collinear(e, ne), DVec2::ZERO);
                        }
                        _ => {
                            s.add_constraint(Constraint::Equal(e, ne), DVec2::ZERO);
                        }
                    }
                }
            }
            true
        }
        (Curve::Arc(..), EntityKind::Circle { center, .. }) => {
            let mut ts: Vec<(f64, DVec2, EntityId)> = hits.into_iter().map(|(p, o)| (param(&curve, p), p, o)).collect();
            ts.sort_by(|x, y| x.0.total_cmp(&y.0));
            ts.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-9);
            if ts.len() < 2 {
                s.delete_entity(e);
                return true;
            }
            // Neighbours of tc going around the circle.
            let hi = ts.iter().find(|t| t.0 > tc).copied().unwrap_or(ts[0]);
            let lo = ts.iter().rev().find(|t| t.0 < tc).copied().unwrap_or(*ts.last().unwrap());
            let p_hi = new_point_on(s, hi.1, Some(hi.2));
            let p_lo = new_point_on(s, lo.1, Some(lo.2));
            // Remaining arc runs CCW from hi to lo.
            s.entities[e].kind = EntityKind::Arc { center, start: p_hi, end: p_lo };
            true
        }
        _ => false,
    }
}

fn set_start(s: &mut Sketch, e: EntityId, p: PointId) {
    match &mut s.entities[e].kind {
        EntityKind::Line { a, .. } => *a = p,
        EntityKind::Arc { start, .. } => *start = p,
        _ => {}
    }
}

fn set_end(s: &mut Sketch, e: EntityId, p: PointId) {
    match &mut s.entities[e].kind {
        EntityKind::Line { b, .. } => *b = p,
        EntityKind::Arc { end, .. } => *end = p,
        _ => {}
    }
}


// ---------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------

fn ends(s: &Sketch, e: EntityId) -> Option<(PointId, PointId)> {
    match s.entities[e].kind {
        EntityKind::Line { a, b } | EntityKind::Arc { start: a, end: b, .. } => Some((a, b)),
        _ => None,
    }
}

/// Solve after adding relations from index `first` on. Redundant new ones are
/// dropped, so the geometry is always kept. Returns false if any were.
pub(crate) fn settle(s: &mut Sketch, first: usize) -> bool {
    let mut all = true;
    for _ in 0..8 {
        s.solve();
        let mut bad: Vec<usize> = s.report.bad_constraints.iter().chain(&s.report.repeated).copied().filter(|c| *c >= first).collect();
        bad.sort_unstable();
        bad.dedup();
        if bad.is_empty() {
            break;
        }
        all = false;
        bad.into_iter().for_each(|c| s.delete_constraint(c));
    }
    all
}

/// Direction in which a curve leaves the sketch at end point `p`
/// (continuing past the end), with the entity it belongs to.
pub fn exit_dir(s: &Sketch, p: PointId) -> Option<(DVec2, EntityId)> {
    let (e, ent) = s.entities.iter().enumerate().rev().find(|(i, e)| !e.deleted && !e.construction && ends(s, *i).is_some_and(|(a, b)| a == p || b == p))?;
    let d = match ent.kind {
        EntityKind::Line { a, b } => if b == p { s.p(b) - s.p(a) } else { s.p(a) - s.p(b) },
        EntityKind::Arc { center, start, .. } => {
            let t = (s.p(p) - s.p(center)).perp();
            if start == p { -t } else { t }
        }
        _ => return None,
    };
    Some((d.try_normalize()?, e))
}

/// A straight slot: two lines, the arcs at their ends and the centerline.
#[derive(Clone, Debug, PartialEq)]
pub struct StraightSlot {
    pub sides: [EntityId; 2],
    pub ends: [EntityId; 2],
    pub axis: Option<EntityId>,
}

impl StraightSlot {
    pub fn has(&self, e: EntityId) -> bool {
        self.sides.contains(&e) || self.ends.contains(&e) || self.axis == Some(e)
    }
}

/// The straight slots of a sketch, found by their shape and the tangent
/// relations that hold it.
pub fn straight_slots(s: &Sketch) -> Vec<StraightSlot> {
    let tangent = |a: EntityId, b: EntityId| s.live_constraints().any(|(_, c)| matches!(c.kind, Constraint::Tangent(x, y) if (x, y) == (a, b) || (y, x) == (a, b)));
    let arcs: Vec<(EntityId, PointId, PointId, PointId)> = s.live_entities().filter(|(_, e)| !e.construction).filter_map(|(i, e)| if let EntityKind::Arc { center, start, end } = e.kind { Some((i, center, start, end)) } else { None }).collect();
    let lines: Vec<(EntityId, PointId, PointId, bool)> = s.live_entities().filter_map(|(i, e)| if let EntityKind::Line { a, b } = e.kind { Some((i, a, b, e.construction)) } else { None }).collect();
    let joins = |x: (PointId, PointId), a: PointId, b: PointId| x == (a, b) || x == (b, a);
    // The arc on a point, and its other end.
    let cap = |p: PointId, l: EntityId| arcs.iter().find(|a| (a.2 == p || a.3 == p) && tangent(l, a.0)).map(|a| (a.0, a.1, if a.2 == p { a.3 } else { a.2 }));
    let mut out: Vec<StraightSlot> = vec![];
    for &(l, a, b, _) in lines.iter().filter(|l| !l.3) {
        if out.iter().any(|x| x.has(l)) {
            continue;
        }
        let (Some(x), Some(y)) = (cap(a, l), cap(b, l)) else { continue };
        let Some(m) = lines.iter().find(|m| m.0 != l && !m.3 && joins((m.1, m.2), x.2, y.2) && tangent(m.0, x.0) && tangent(m.0, y.0)) else { continue };
        let axis = lines.iter().find(|m| m.3 && joins((m.1, m.2), x.1, y.1)).map(|m| m.0);
        out.push(StraightSlot { sides: [l, m.0], ends: [x.0, y.0], axis });
    }
    out
}

/// Center and CCW flag of the arc from `p` (leaving along `dir`) to `q`.
pub fn tangent_arc_center(p: DVec2, dir: DVec2, q: DVec2) -> Option<(DVec2, bool)> {
    let pq = q - p;
    let n = dir.perp();
    let h = n.dot(pq);
    if h.abs() < 1e-4 * pq.length() || pq.length() < 1e-9 {
        return None;
    }
    Some((p + n * (pq.length_squared() / (2.0 * h)), h > 0.0))
}

/// Add the arc tangent to whatever ends at `p`, running to point `q`.
pub fn tangent_arc(s: &mut Sketch, p: PointId, q: PointId) -> Option<EntityId> {
    let (dir, prev) = exit_dir(s, p)?;
    let (c, ccw) = tangent_arc_center(s.p(p), dir, s.p(q))?;
    let center = s.add_point(c);
    let (start, end) = if ccw { (p, q) } else { (q, p) };
    let e = s.add_entity(EntityKind::Arc { center, start, end }, false);
    let n = s.constraints.len();
    s.add_constraint(Constraint::Tangent(prev, e), DVec2::ZERO);
    settle(s, n);
    Some(e)
}

// ---------------------------------------------------------------------
// Sketch Fillet
// ---------------------------------------------------------------------

/// The two lines meeting at `p`, if exactly two do.
pub fn corner_lines(s: &Sketch, p: PointId) -> Option<(EntityId, EntityId)> {
    let l: Vec<EntityId> = s.live_entities().filter(|(i, e)| !e.construction && s.line_points(*i).is_some_and(|(a, b)| a == p || b == p)).map(|(i, _)| i).collect();
    (l.len() == 2).then(|| (l[0], l[1]))
}

/// Round the corner of two lines (meeting, or extended/trimmed to meet).
pub fn fillet(s: &mut Sketch, l1: EntityId, l2: EntityId, r: f64) -> Result<EntityId, String> {
    fillet_like(s, l1, l2, r, None)
}

/// The same, as large as the arc `like`: it has the radius dimension of
/// them all, as the corners of one Sketch Fillet belong together.
pub fn fillet_like(s: &mut Sketch, l1: EntityId, l2: EntityId, r: f64, like: Option<EntityId>) -> Result<EntityId, String> {
    let (Some((a1, b1)), Some((a2, b2))) = (s.line_points(l1), s.line_points(l2)) else { return Err("Select two lines or their corner.".into()) };
    if l1 == l2 || s.entities[l1].converted.is_some() || s.entities[l2].converted.is_some() {
        return Err("Converted entities cannot be filleted.".into());
    }
    let (u, v) = (s.p(b1) - s.p(a1), s.p(b2) - s.p(a2));
    let den = u.perp_dot(v);
    if den.abs() < 1e-9 * u.length() * v.length() || r <= 0.0 {
        return Err("Parallel lines cannot be filleted.".into());
    }
    let x = s.p(a1) + u * ((s.p(a2) - s.p(a1)).perp_dot(v) / den);
    let split = |s: &Sketch, a: PointId, b: PointId| if s.p(a).distance(x) < s.p(b).distance(x) { (a, b) } else { (b, a) };
    let (near1, far1) = split(s, a1, b1);
    let (near2, far2) = split(s, a2, b2);
    let (d1, d2) = ((s.p(far1) - x).normalize_or_zero(), (s.p(far2) - x).normalize_or_zero());
    let half = d1.dot(d2).clamp(-1.0, 1.0).acos() / 2.0;
    let t = r / half.tan();
    if t >= s.p(far1).distance(x) - 1e-9 || t >= s.p(far2).distance(x) - 1e-9 {
        return Err("The radius is too large for these lines.".into());
    }
    let center = s.add_point(x + (d1 + d2).normalize() * (r / half.sin()));
    let t1 = s.add_point(x + d1 * t);
    let t2 = s.add_point(x + d2 * t);
    let replace = |s: &mut Sketch, l: EntityId, old: PointId, new: PointId| {
        if let EntityKind::Line { a, b } = &mut s.entities[l].kind {
            if *a == old { *a = new } else { *b = new }
        }
    };
    replace(s, l1, near1, t1);
    replace(s, l2, near2, t2);
    let (start, end) = if d1.perp_dot(d2) > 0.0 { (t2, t1) } else { (t1, t2) };
    let e = s.add_entity(EntityKind::Arc { center, start, end }, false);
    let n = s.constraints.len();
    s.add_constraint(Constraint::Tangent(l1, e), DVec2::ZERO);
    s.add_constraint(Constraint::Tangent(l2, e), DVec2::ZERO);
    let mid = x - (d1 + d2).normalize() * r * 0.6;
    match like {
        Some(first) => s.add_constraint(Constraint::Equal(first, e), DVec2::ZERO),
        None => s.add_constraint(Constraint::Radius { e, value: r }, mid),
    };
    // Keep a virtual sharp when relations, dimensions or other geometry still
    // refer to the corner.
    for (l, p) in [(l1, near1), (l2, near2)] {
        let referenced = s.live_constraints().any(|(i, c)| i < n && c.kind.points().contains(&p));
        let used = s.live_entities().any(|(i, _)| s.entity_points(i).contains(&p));
        if referenced || used {
            if !used && p != crate::sketch::ORIGIN {
                s.add_entity(EntityKind::Point { p }, true);
            }
            s.add_constraint(Constraint::PointOnLine(p, l), DVec2::ZERO);
        } else {
            cleanup_point(s, p);
        }
    }
    settle(s, n);
    Ok(e)
}

// ---------------------------------------------------------------------
// Offset Entities
// ---------------------------------------------------------------------

/// Connected lines/arcs through `e`, in order, each with a flag telling
/// whether it is traversed start→end. The bool is true for closed chains.
pub fn chain(s: &Sketch, e: EntityId) -> (Vec<(EntityId, bool)>, bool) {
    chain_in(s, e, &|_| true)
}

/// The same, through some of the entities only.
pub fn chain_in(s: &Sketch, e: EntityId, allow: &dyn Fn(EntityId) -> bool) -> (Vec<(EntityId, bool)>, bool) {
    let Some((a, b)) = ends(s, e) else { return (vec![(e, true)], true) };
    let next = |p: PointId, not: EntityId| -> Option<EntityId> {
        let v: Vec<EntityId> = s.live_entities().filter(|(i, en)| *i != not && !en.construction && allow(*i) && ends(s, *i).is_some_and(|(x, y)| x == p || y == p)).map(|(i, _)| i).collect();
        (v.len() == 1).then(|| v[0])
    };
    let mut out = vec![(e, true)];
    let (mut cur, mut p) = (e, b);
    while let Some(n) = next(p, cur) {
        if n == e {
            return (out, true);
        }
        if out.iter().any(|o| o.0 == n) {
            break;
        }
        let (x, y) = ends(s, n).unwrap();
        out.push((n, x == p));
        p = if x == p { y } else { x };
        cur = n;
    }
    let (mut cur, mut p) = (e, a);
    while let Some(n) = next(p, cur) {
        if out.iter().any(|o| o.0 == n) {
            break;
        }
        let (x, y) = ends(s, n).unwrap();
        out.insert(0, (n, y == p));
        p = if x == p { y } else { x };
        cur = n;
    }
    (out, false)
}

/// A point on the other side of an entity than `side`, for [`offset`].
pub fn other_side(s: &Sketch, e: EntityId, side: DVec2) -> DVec2 {
    match s.entities[e].kind {
        EntityKind::Spline { id } => {
            let pts = s.splines[id].points.iter().map(|p| s.p(*p));
            let near = pts.min_by(|a, b| a.distance(side).total_cmp(&b.distance(side))).unwrap_or(side);
            near * 2.0 - side
        }
        _ => match curve_of(s, e) {
            Some(Curve::Seg(a, b)) => {
                let d = (b - a).normalize_or_zero();
                (a + d * d.dot(side - a)) * 2.0 - side
            }
            Some(Curve::Arc(c, r, ..)) => {
                let out = (side - c).try_normalize().unwrap_or(DVec2::X);
                c + out * if c.distance(side) < r { r * 2.0 } else { r * 0.5 }
            }
            _ => side,
        },
    }
}

/// Offset the chain through `e` by `dist`, towards `side`.
/// Ok(false) means the copy was made without a driving offset relation.
pub fn offset(s: &mut Sketch, e: EntityId, dist: f64, side: DVec2) -> Result<bool, String> {
    offset_in(s, e, dist, side, &|_| true)
}

/// The same, but of the chain only what `allow` lets through.
pub fn offset_in(s: &mut Sketch, e: EntityId, dist: f64, side: DVec2, allow: &dyn Fn(EntityId) -> bool) -> Result<bool, String> {
    if dist <= 0.0 {
        return Err("Enter a positive offset distance.".into());
    }
    let n0 = s.constraints.len();
    match s.entities[e].kind {
        EntityKind::Point { .. } => return Err("Points cannot be offset.".into()),
        EntityKind::Ellipse { .. } => return Err("Ellipses cannot be offset yet.".into()),
        EntityKind::Spline { id } => {
            // A free copy: each point moves square to the curve.
            let d = s.splines[id].clone();
            let pts: Vec<DVec2> = d.points.iter().map(|p| s.p(*p)).collect();
            let n = pts.len();
            let dir = |i: usize| if d.closed { pts[(i + 1) % n] - pts[(i + n - 1) % n] } else { pts[(i + 1).min(n - 1)] - pts[i.saturating_sub(1)] };
            let near = (0..n).min_by(|a, b| pts[*a].distance(side).total_cmp(&pts[*b].distance(side))).unwrap_or(0);
            let sign = if dir(near).perp_dot(side - pts[near]) >= 0.0 { dist } else { -dist };
            let moved: Vec<DVec2> = (0..n).map(|i| pts[i] + dir(i).normalize_or_zero().perp() * sign).collect();
            let ids = moved.into_iter().map(|p| s.add_point(p)).collect();
            s.add_spline(ids, d.closed, false);
            s.solve();
            return Ok(false);
        }
        EntityKind::Circle { center, radius } => {
            let sign = if s.p(center).distance(side) > radius { 1.0 } else { -1.0 };
            if radius + sign * dist <= 1e-9 {
                return Err("The offset is larger than the radius.".into());
            }
            let k = s.add_point(s.p(center));
            let dst = s.add_entity(EntityKind::Circle { center: k, radius: radius + sign * dist }, false);
            s.add_constraint(Constraint::Offset { items: vec![OffsetItem::Round { src: e, dst, sign }], value: dist }, s.p(center) + DVec2::X * (radius + sign * dist / 2.0));
            return Ok(settle(s, n0));
        }
        _ => {}
    }
    let (ch, closed) = chain_in(s, e, allow);
    // Left of travel = positive. Decide from the picked entity (never reversed).
    let left = match curve_of(s, e).unwrap() {
        Curve::Seg(a, b) => (b - a).perp_dot(side - a) > 0.0,
        Curve::Arc(c, r, ..) => c.distance(side) < r,
    };
    let off = if left { dist } else { -dist };
    // Signed change of radius for an arc: left of a CCW arc is inwards.
    let grow = |fwd: bool| if fwd { -off } else { off };
    let mut curves = vec![];
    for &(i, fwd) in &ch {
        curves.push(match curve_of(s, i).unwrap() {
            Curve::Seg(a, b) => {
                let n = (b - a).normalize_or_zero().perp() * if fwd { off } else { -off };
                Curve::Seg(a + n, b + n)
            }
            Curve::Arc(c, r, a0, sw) => {
                let r2 = r + grow(fwd);
                if r2 <= 1e-9 {
                    return Err("The offset is larger than an arc radius.".into());
                }
                Curve::Arc(c, r2, a0, sw)
            }
        });
    }
    let end_of = |c: &Curve, at_start: bool| match *c {
        Curve::Seg(a, b) => if at_start { a } else { b },
        Curve::Arc(k, r, a0, sw) => k + DVec2::from_angle(if at_start { a0 } else { a0 + sw }) * r,
    };
    // Infinite versions, for joining neighbours.
    let cross = |a: &Curve, b: &Curve, near: DVec2| -> Option<DVec2> {
        let full = |c: &Curve| match *c {
            Curve::Seg(p, q) => {
                let d = (q - p).normalize_or_zero() * 1e5;
                Curve::Seg(p - d, q + d)
            }
            Curve::Arc(k, r, ..) => Curve::Arc(k, r, 0.0, TAU),
        };
        intersect(&full(a), &full(b)).into_iter().min_by(|x, y| x.distance(near).total_cmp(&y.distance(near)))
    };
    let m = ch.len();
    // Joint i sits before element i; an open chain has m + 1 of them.
    let joints = if closed { m } else { m + 1 };
    let (mut pos, mut smooth) = (vec![], vec![]);
    for j in 0..joints {
        let before = if j > 0 { Some(j - 1) } else if closed { Some(m - 1) } else { None };
        let after = (j < m).then_some(j);
        let e_before = before.map(|b| end_of(&curves[b], !ch[b].1));
        let e_after = after.map(|a| end_of(&curves[a], ch[a].1));
        match (e_before, e_after) {
            (Some(x), Some(y)) if x.distance(y) < 1e-6 => {
                pos.push(x);
                smooth.push(true);
            }
            (Some(x), Some(y)) => {
                pos.push(cross(&curves[before.unwrap()], &curves[after.unwrap()], (x + y) * 0.5).ok_or("The offset curves do not meet at a corner.")?);
                smooth.push(false);
            }
            (x, y) => {
                pos.push(x.or(y).unwrap());
                smooth.push(true);
            }
        }
    }
    // An element that vanished or flipped means the offset is too large.
    for i in 0..m {
        let (p, q) = (pos[i], pos[(i + 1) % joints]);
        match curve_of(s, ch[i].0).unwrap() {
            Curve::Seg(a, b) => {
                let d = if ch[i].1 { b - a } else { a - b };
                if d.dot(q - p) <= 1e-9 {
                    return Err("The offset distance is too large.".into());
                }
            }
            Curve::Arc(c, _, _, sw) => {
                let (from, to) = if ch[i].1 { (p, q) } else { (q, p) };
                let nsw = (angle_of(to - c) - angle_of(from - c)).rem_euclid(TAU);
                if (nsw - sw).abs() > std::f64::consts::PI {
                    return Err("The offset distance is too large.".into());
                }
            }
        }
    }
    let ids: Vec<PointId> = pos.iter().map(|p| s.add_point(*p)).collect();
    let mut items = vec![];
    let mut label = DVec2::ZERO;
    for i in 0..m {
        let (src, fwd) = ch[i];
        let (j0, j1) = (i, (i + 1) % joints);
        let (sa, sb) = ends(s, src).unwrap();
        // (joint, source end) in travel order
        let pair = if fwd { [(j0, sa), (j1, sb)] } else { [(j0, sb), (j1, sa)] };
        let (a, b) = if fwd { (ids[j0], ids[j1]) } else { (ids[j1], ids[j0]) };
        match s.entities[src].kind {
            EntityKind::Line { .. } => {
                s.add_line(a, b, false);
                let sign = if fwd { off.signum() } else { -off.signum() };
                for (j, sp) in pair {
                    let neighbour_is_arc = smooth[j] && (closed || (j > 0 && j < m)) && {
                        let o = if j == i { (i + m - 1) % m } else { (i + 1) % m };
                        matches!(s.entities[ch[o].0].kind, EntityKind::Arc { .. })
                    };
                    let chain_end = !closed && (j == 0 || j == m);
                    // At a tangent arc the arc's own equations place the joint.
                    if !neighbour_is_arc {
                        items.push(OffsetItem::Line { src, p: ids[j], sign });
                    }
                    if chain_end {
                        items.push(OffsetItem::Foot { src, src_p: sp, p: ids[j] });
                    }
                }
                if src == e {
                    label = (s.p(sa) + s.p(sb) + s.p(a) + s.p(b)) / 4.0;
                }
            }
            EntityKind::Arc { center, .. } => {
                let k = s.add_point(s.p(center));
                let dst = s.add_entity(EntityKind::Arc { center: k, start: a, end: b }, false);
                items.push(OffsetItem::Round { src, dst, sign: grow(fwd).signum() });
                for (j, sp) in pair {
                    // A joint between two tangent arcs needs the ray only once.
                    let twice = items.iter().any(|it| matches!(it, OffsetItem::Radial { p, .. } if *p == ids[j]));
                    if smooth[j] && !twice {
                        items.push(OffsetItem::Radial { src, src_p: sp, p: ids[j] });
                    }
                }
                if src == e {
                    label = (s.p(sa) + s.p(a)) / 2.0;
                }
            }
            _ => unreachable!(),
        }
    }
    s.add_constraint(Constraint::Offset { items, value: dist }, label);
    Ok(settle(s, n0))
}

// ---------------------------------------------------------------------
// Mirror Entities
// ---------------------------------------------------------------------

/// Mirror `list` about line `axis` with Symmetric relations. Points on the
/// axis are shared. Returns the new entities.
pub fn mirror(s: &mut Sketch, list: &[EntityId], axis: EntityId) -> Result<Vec<EntityId>, String> {
    let (a, b) = s.line_points(axis).ok_or("Mirror about must be a line.")?;
    let (pa, dir) = (s.p(a), (s.p(b) - s.p(a)).try_normalize().ok_or("The mirror line has no length.")?);
    let n0 = s.constraints.len();
    let mut map: std::collections::HashMap<PointId, PointId> = Default::default();
    let mut made = vec![];
    let mut image = |s: &mut Sketch, p: PointId| -> PointId {
        if let Some(q) = map.get(&p) {
            return *q;
        }
        let d = s.p(p) - pa;
        let off = dir.perp().dot(d);
        let q = if off.abs() < 1e-6 {
            let linked = p == a || p == b || s.live_constraints().any(|(_, c)| matches!(c.kind, Constraint::PointOnLine(x, l) if x == p && l == axis));
            if !linked {
                s.add_constraint(Constraint::PointOnLine(p, axis), DVec2::ZERO);
            }
            p
        } else {
            let q = s.add_point(s.p(p) - dir.perp() * 2.0 * off);
            s.add_constraint(Constraint::Symmetric(p, q, axis), DVec2::ZERO);
            q
        };
        map.insert(p, q);
        q
    };
    for &e in list.iter().filter(|e| **e != axis) {
        let kind = match s.entities[e].kind {
            EntityKind::Point { p } => EntityKind::Point { p: image(s, p) },
            EntityKind::Ellipse { center, a, b } => EntityKind::Ellipse { center: image(s, center), a: image(s, a), b: image(s, b) },
            EntityKind::Spline { id } => {
                let old = s.splines[id].clone();
                let points = old.points.iter().map(|p| image(s, *p)).collect();
                s.splines.push(crate::sketch::SplineData::new(points, old.closed));
                EntityKind::Spline { id: s.splines.len() - 1 }
            }
            EntityKind::Line { a, b } => EntityKind::Line { a: image(s, a), b: image(s, b) },
            EntityKind::Circle { center, radius } => EntityKind::Circle { center: image(s, center), radius },
            EntityKind::Arc { center, start, end } => {
                let (c, st, en) = (image(s, center), image(s, start), image(s, end));
                EntityKind::Arc { center: c, start: en, end: st }
            }
        };
        // A line crossing nothing: both ends on the axis mirrors onto itself.
        if kind == s.entities[e].kind {
            continue;
        }
        let construction = s.entities[e].construction;
        let ne = s.add_entity(kind, construction);
        if matches!(kind, EntityKind::Circle { .. }) {
            s.add_constraint(Constraint::Equal(e, ne), DVec2::ZERO);
        }
        made.push(ne);
    }
    if made.is_empty() {
        return Err("Select entities to mirror and a centerline.".into());
    }
    settle(s, n0);
    Ok(made)
}

// ---------------------------------------------------------------------
// Convert Entities
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Projected {
    Line(DVec2, DVec2),
    Circle(DVec2, f64),
    /// center, start, end (CCW)
    Arc(DVec2, DVec2, DVec2),
    /// Any other curve (involute teeth, ellipses, curves of lofts): its
    /// dense points as the sketch sees them, and whether it is closed. It
    /// becomes a spline through some of them.
    Spline(Vec<DVec2>, bool),
}

impl Projected {
    /// Neither a line, a circle nor an arc.
    pub fn is_spline(&self) -> bool {
        matches!(self, Projected::Spline(..))
    }
}

/// `n` points spread evenly along a polyline (a closed one without its
/// first point again at the end).
fn spread(p: &[DVec2], n: usize, closed: bool) -> Vec<DVec2> {
    let mut run = vec![0.0];
    for w in p.windows(2) {
        run.push(run[run.len() - 1] + w[0].distance(w[1]));
    }
    let total = run[run.len() - 1];
    let steps = if closed { n } else { n - 1 };
    let mut k = 0;
    (0..n)
        .map(|i| {
            let want = total * i as f64 / steps.max(1) as f64;
            while k + 2 < run.len() && run[k + 1] < want {
                k += 1;
            }
            let span = run[k + 1] - run[k];
            let t = if span > 0.0 { ((want - run[k]) / span).clamp(0.0, 1.0) } else { 0.0 };
            p[k].lerp(p[k + 1], t)
        })
        .collect()
}

/// The points a spline goes through to follow a projected curve: as few
/// as keep it within a small part of its size.
pub fn spline_points(p: &[DVec2], closed: bool) -> Vec<DVec2> {
    let size = p.iter().fold(0.0f64, |m, q| m.max(q.distance(p[0])));
    let tol = (size * 1e-3).max(1e-4);
    let off = |pts: &[DVec2]| {
        let curve = crate::spline::sample(pts, closed);
        let mut line = curve.clone();
        if closed && !curve.is_empty() {
            line.push(curve[0]);
        }
        p.iter().map(|q| line.windows(2).map(|w| crate::sketch::segment_distance(*q, w[0], w[1])).fold(f64::INFINITY, f64::min)).fold(0.0f64, f64::max)
    };
    // Around a closed curve, back to where it began.
    let mut along = p.to_vec();
    if closed {
        along.push(p[0]);
    }
    for n in [4, 6, 8, 12, 16, 24, 32, 48] {
        let pts = spread(&along, n, closed);
        if off(&pts) <= tol {
            return pts;
        }
    }
    spread(&along, 64, closed)
}

/// Project a model edge (dense points on the curve) onto a sketch plane.
pub fn project_edge(points: &[DVec3], f: &Frame) -> Result<Projected, String> {
    let p: Vec<DVec2> = points.iter().map(|q| f.to_local(*q)).collect();
    let size = p.iter().fold(0.0f64, |m, q| m.max(q.distance(p[0])));
    if size < 1e-6 {
        return Err("The edge is perpendicular to the sketch plane.".into());
    }
    // Straight (including a circle seen edge-on)
    let far = *p.iter().max_by(|a, b| a.distance(p[0]).total_cmp(&b.distance(p[0]))).unwrap();
    let dir = (far - p[0]).normalize();
    if p.iter().all(|q| dir.perp_dot(*q - p[0]).abs() < 1e-6 * size.max(1.0)) {
        let t = |q: &DVec2| dir.dot(*q - p[0]);
        let lo = p.iter().map(t).fold(f64::INFINITY, f64::min);
        let hi = p.iter().map(t).fold(f64::NEG_INFINITY, f64::max);
        return Ok(Projected::Line(p[0] + dir * lo, p[0] + dir * hi));
    }
    let closed = p[0].distance(p[p.len() - 1]) < 1e-6 * size.max(1.0);
    let (a, b, c) = (p[0], p[p.len() / 3], p[if closed { 2 * p.len() / 3 } else { p.len() - 1 }]);
    let (ab, ac) = (b - a, c - a);
    let den = 2.0 * ab.perp_dot(ac);
    let o = a + DVec2::new(ac.y * ab.length_squared() - ab.y * ac.length_squared(), ab.x * ac.length_squared() - ac.x * ab.length_squared()) / den;
    let r = o.distance(a);
    if !r.is_finite() || p.iter().any(|q| (q.distance(o) - r).abs() > 1e-4 * r.max(1.0)) {
        let mut q = p;
        q.dedup_by(|a, b| a.distance(*b) < 1e-9);
        if closed && q.len() > 1 && q[0].distance(q[q.len() - 1]) < 1e-6 * size.max(1.0) {
            q.pop();
        }
        if q.len() < 2 {
            return Err("The edge is too small to convert.".into());
        }
        return Ok(Projected::Spline(q, closed));
    }
    Ok(if closed {
        Projected::Circle(o, r)
    } else if den > 0.0 {
        Projected::Arc(o, a, c)
    } else {
        Projected::Arc(o, c, a)
    })
}

/// Add a converted edge. Shares end points with earlier converted edges.
/// `None` when the same geometry was already converted.
pub fn add_converted(s: &mut Sketch, g: Projected, edge: EdgeRef) -> Option<EntityId> {
    let same = |x: DVec2, y: DVec2| x.distance(y) < 1e-5;
    let dup = s.live_entities().any(|(i, e)| {
        e.converted.is_some()
            && match (e.kind, &g) {
                (EntityKind::Line { a, b }, Projected::Line(x, y)) => same(s.p(a), *x) && same(s.p(b), *y) || same(s.p(a), *y) && same(s.p(b), *x),
                (EntityKind::Circle { center, radius }, Projected::Circle(c, r)) => same(s.p(center), *c) && (radius - r).abs() < 1e-5,
                (EntityKind::Arc { center, start, end }, Projected::Arc(c, x, y)) => same(s.p(center), *c) && same(s.p(start), *x) && same(s.p(end), *y),
                // The same edge again: its ends and its middle.
                (EntityKind::Spline { .. }, Projected::Spline(q, _)) => e.converted.is_some_and(|c| c.mid.distance(edge.mid) < 1e-6) && same(s.p(s.entity_points(i)[0]), q[0]),
                _ => false,
            }
    });
    if dup {
        return None;
    }
    let point = |s: &mut Sketch, q: DVec2| {
        let hit = s.live_entities().filter(|(_, e)| e.converted.is_some()).filter_map(|(i, _)| ends(s, i)).flat_map(|(a, b)| [a, b]).find(|p| same(s.p(*p), q));
        hit.unwrap_or_else(|| {
            let p = s.add_point(q);
            s.points[p].fixed = true;
            p
        })
    };
    let kind = match g {
        Projected::Line(a, b) => EntityKind::Line { a: point(s, a), b: point(s, b) },
        Projected::Circle(c, r) => {
            let center = s.add_point(c);
            s.points[center].fixed = true;
            EntityKind::Circle { center, radius: r }
        }
        Projected::Arc(c, a, b) => {
            let (start, end) = (point(s, a), point(s, b));
            let center = s.add_point(c);
            s.points[center].fixed = true;
            EntityKind::Arc { center, start, end }
        }
        Projected::Spline(q, closed) => {
            let e = spline_through(s, &q, closed, |s, x| point(s, x));
            s.entities[e].converted = Some(edge);
            return Some(e);
        }
    };
    let e = s.add_entity(kind, false);
    s.entities[e].converted = Some(edge);
    Some(e)
}

/// Do the two lie on each other in the sketch?
pub fn same_projected(a: &Projected, b: &Projected) -> bool {
    let on = |p: &DVec2, q: &DVec2| p.distance(*q) < 1e-6;
    match (a, b) {
        (Projected::Line(a, b), Projected::Line(c, d)) => on(a, c) && on(b, d) || on(a, d) && on(b, c),
        (Projected::Circle(a, r), Projected::Circle(b, s)) => on(a, b) && (r - s).abs() < 1e-6,
        (Projected::Arc(a, b, c), Projected::Arc(d, e, f)) => on(a, d) && on(b, e) && on(c, f),
        (Projected::Spline(a, c), Projected::Spline(b, d)) => c == d && a.len() == b.len() && (a.iter().zip(b).all(|(p, q)| on(p, q)) || a.iter().zip(b.iter().rev()).all(|(p, q)| on(p, q))),
        _ => false,
    }
}

/// Geometry copied from elsewhere (an edge of another component of the
/// assembly), fixed where it is: nothing links it to where it came from.
/// Shares ends with earlier copies.
pub fn add_fixed(s: &mut Sketch, g: Projected) -> EntityId {
    let point = |s: &mut Sketch, q: DVec2| {
        let mine = s.live_entities().filter(|(_, e)| e.converted.is_none()).flat_map(|(i, _)| s.entity_points(i)).find(|p| *p != 0 && s.points[*p].fixed && s.p(*p).distance(q) < 1e-5);
        mine.unwrap_or_else(|| {
            let p = s.add_point(q);
            s.points[p].fixed = true;
            p
        })
    };
    let kind = match g {
        Projected::Line(a, b) => EntityKind::Line { a: point(s, a), b: point(s, b) },
        Projected::Circle(c, r) => EntityKind::Circle { center: point(s, c), radius: r },
        Projected::Arc(c, a, b) => {
            let (start, end) = (point(s, a), point(s, b));
            EntityKind::Arc { center: point(s, c), start, end }
        }
        Projected::Spline(q, closed) => return spline_through(s, &q, closed, |s, x| point(s, x)),
    };
    s.add_entity(kind, false)
}

/// A spline of fixed points following a projected curve; its ends come
/// from `end`, so that they may be shared with geometry next to it.
fn spline_through(s: &mut Sketch, q: &[DVec2], closed: bool, mut end: impl FnMut(&mut Sketch, DVec2) -> PointId) -> EntityId {
    let pts = spline_points(q, closed);
    let n = pts.len();
    let ids: Vec<PointId> = pts
        .into_iter()
        .enumerate()
        .map(|(i, x)| {
            if !closed && (i == 0 || i + 1 == n) {
                end(s, x)
            } else {
                let p = s.add_point(x);
                s.points[p].fixed = true;
                p
            }
        })
        .collect();
    s.add_spline(ids, closed, false)
}

/// Breaks an entity's link to the model or to another sketch: it stays
/// where it is, as geometry of the sketch's own (SolidWorks: the On Edge
/// relation deleted). Helper geometry that relations and dimensions use
/// keeps its place with a Fix relation. False when it had no link.
pub fn unlink(s: &mut Sketch, e: EntityId) -> bool {
    let x = &s.entities[e];
    if x.deleted || (x.converted.is_none() && x.plane.is_none()) {
        return false;
    }
    let helper = x.reference.is_some() || x.plane.is_some();
    let x = &mut s.entities[e];
    (x.converted, x.reference, x.plane, x.from_sketch, x.dangling) = (None, None, None, false, false);
    for p in s.entity_points(e) {
        if p == 0 || !s.points[p].fixed {
            continue;
        }
        // An end shared with geometry still on the model stays with it.
        let held = s.live_entities().any(|(i, y)| i != e && (y.converted.is_some() || y.plane.is_some()) && s.entity_points(i).contains(&p));
        if held {
            continue;
        }
        s.points[p].fixed = false;
        if helper {
            let at = s.p(p);
            s.add_constraint(Constraint::FixPoint(p, at), at);
        }
    }
    true
}

/// What keeps points of an entity in place without a relation or a link to
/// the model that would say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Fixed where they are: what was left of a trimmed edge, geometry taken
    /// from another component, a drawing with many lines.
    Fixed,
    /// A copy of a sketch pattern, held where its seed puts it.
    Patterned,
}

/// The points of `e` that are held so. (Not those of a model edge, nor what
/// shares them with one.)
fn held_points(s: &Sketch, e: EntityId) -> Vec<PointId> {
    let linked = |i: EntityId| s.entities[i].converted.is_some() || s.entities[i].plane.is_some();
    if linked(e) {
        return vec![];
    }
    let mut own: Vec<PointId> = s.entity_points(e).into_iter().filter(|p| *p != 0 && s.points[*p].fixed).collect();
    own.retain(|p| !s.live_entities().any(|(i, _)| linked(i) && s.entity_points(i).contains(p)));
    own
}

pub fn hold_of(s: &Sketch, e: EntityId) -> Option<Hold> {
    let own = held_points(s, e);
    if own.is_empty() {
        return None;
    }
    let copy = s.linked.iter().any(|l| l.points.iter().any(|x| own.contains(&x.1)));
    Some(if copy { Hold::Patterned } else { Hold::Fixed })
}

/// Lets go of the points of `e` that `hold_of` tells of. A copy of a pattern
/// no longer follows its seed then.
pub fn let_go(s: &mut Sketch, e: EntityId) {
    let own = held_points(s, e);
    for l in &mut s.linked {
        l.points.retain(|x| !own.contains(&x.1));
    }
    for p in own {
        s.points[p].fixed = false;
    }
}

/// Every link of the sketch to the model and to other sketches broken
/// (Break External Links). Returns how many entities it freed.
pub fn unlink_all(s: &mut Sketch) -> usize {
    let linked: Vec<EntityId> = s.live_entities().filter(|(_, x)| x.converted.is_some() || x.plane.is_some()).map(|(i, _)| i).collect();
    linked.into_iter().filter(|e| unlink(s, *e)).count()
}

/// Sketch geometry standing for part of a model edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RefHit {
    Point(PointId),
    Entity(EntityId),
}

/// Where an edge goes through the sketch plane, in order along it. Nothing
/// for one that lies in the plane, or only ends on it.
pub fn piercings(fine: &[DVec3], f: &Frame) -> Vec<DVec3> {
    let up = |p: DVec3| (p - f.origin).dot(f.normal());
    let n = fine.len();
    if n < 2 || fine.iter().all(|p| up(*p).abs() < 1e-6) {
        return vec![];
    }
    let closed = fine[0].distance(fine[n - 1]) < 1e-6;
    let mut round = None;
    let mut out: Vec<DVec3> = vec![];
    for w in fine.windows(2) {
        let (a, b) = (up(w[0]), up(w[1]));
        if a.abs() < 1e-9 && b.abs() < 1e-9 || a * b > 0.0 && a.abs().min(b.abs()) > 1e-9 {
            continue;
        }
        let mut p = w[0].lerp(w[1], (a / (a - b)).clamp(0.0, 1.0));
        // On the circle itself, not on the chord between two of its points.
        if let Some((c, axis, r)) = *round.get_or_insert_with(|| round_of(fine)) {
            // Both planes share a line through `p`: where it meets the circle.
            let along = f.normal().cross(axis).normalize_or_zero();
            let q = p - along * (p - c).dot(along);
            let h = r * r - q.distance_squared(c);
            if along != DVec3::ZERO && h >= 0.0 {
                p = q + along * h.sqrt() * (p - q).dot(along).signum();
            }
        }
        if !closed && (p.distance(fine[0]) < 1e-6 || p.distance(fine[n - 1]) < 1e-6) {
            continue;
        }
        if out.iter().all(|o| o.distance(p) > 1e-5) {
            out.push(p);
        }
    }
    out
}

/// The one place an edge of no length (a point of another sketch) is at.
fn point_of(fine: &[DVec3]) -> Option<DVec3> {
    let p = *fine.first()?;
    fine.iter().all(|q| q.distance(p) < 1e-9).then_some(p)
}

/// Center, axis and radius of points on a circle or an arc, in space.
fn round_of(fine: &[DVec3]) -> Option<(DVec3, DVec3, f64)> {
    let n = fine.len();
    if n < 5 {
        return None;
    }
    let closed = fine[0].distance(fine[n - 1]) < 1e-6;
    let (a, b, c) = (fine[0], fine[n / 3], fine[if closed { 2 * n / 3 } else { n - 1 }]);
    let (u, v) = (b - a, c - a);
    let w = u.cross(v);
    let l = w.length_squared();
    if l < 1e-18 {
        return None;
    }
    let o = a + (w.cross(u) * v.length_squared() + v.cross(w) * u.length_squared()) / (2.0 * l);
    let (r, axis) = (o.distance(a), w.normalize());
    let tol = 1e-4 * r.max(1.0);
    (r.is_finite() && fine.iter().all(|p| (p.distance(o) - r).abs() < tol && (*p - o).dot(axis).abs() < tol)).then_some((o, axis, r))
}

/// Where a point of a model edge lies in the sketch.
pub fn reference_point(spot: EdgeSpot, edge: &EdgeRef, fine: &[DVec3], f: &Frame) -> Option<DVec2> {
    match spot {
        EdgeSpot::Start => Some(f.to_local(edge.a)),
        EdgeSpot::End => Some(f.to_local(edge.b)),
        // The middle of the edge as the sketch sees it: of the line or arc it
        // projects to, so that it is the midpoint of the converted entity too
        // (an edge bending out of the plane has its own middle elsewhere).
        EdgeSpot::Mid => match project_edge(fine, f).ok() {
            Some(Projected::Line(a, b)) => Some((a + b) * 0.5),
            Some(Projected::Arc(c, s, e)) => {
                let ang = |v: DVec2| v.y.atan2(v.x);
                let (a0, mut a1) = (ang(s - c), ang(e - c));
                if a1 <= a0 {
                    a1 += std::f64::consts::TAU;
                }
                let m = (a0 + a1) * 0.5;
                Some(c + DVec2::new(m.cos(), m.sin()) * (s - c).length())
            }
            _ => Some(f.to_local(edge.mid)),
        },
        EdgeSpot::Center if point_of(fine).is_some() => point_of(fine).map(|p| f.to_local(p)),
        EdgeSpot::Center => match project_edge(fine, f).ok()? {
            Projected::Circle(c, _) | Projected::Arc(c, _, _) => Some(c),
            // A circle seen from its side, or slanted, has its center still.
            Projected::Line(..) | Projected::Spline(..) => round_of(fine).map(|r| f.to_local(r.0)),
        },
        EdgeSpot::Pierce(k) => piercings(fine, f).get(k as usize).map(|p| f.to_local(*p)),
        EdgeSpot::Quadrant(k) => {
            let dir = [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y][(k % 4) as usize];
            match project_edge(fine, f).ok()? {
                Projected::Circle(c, r) => Some(c + dir * r),
                // Only where the arc is.
                Projected::Arc(c, s, e) => {
                    let turn = |v: DVec2| v.y.atan2(v.x).rem_euclid(std::f64::consts::TAU);
                    let (from, to, at) = (turn(s - c), turn(e - c), turn(dir));
                    let span = (to - from).rem_euclid(std::f64::consts::TAU);
                    ((at - from).rem_euclid(std::f64::consts::TAU) <= span + 1e-9).then(|| c + dir * (s - c).length())
                }
                // A whole circle seen from its side: the ends of that line.
                Projected::Line(a, b) if edge.a.distance(edge.b) < 1e-6 => {
                    round_of(fine)?;
                    [a, b].into_iter().find(|p| (*p - (a + b) * 0.5).normalize_or_zero().dot(dir) > 1.0 - 1e-9)
                }
                Projected::Line(..) | Projected::Spline(..) => None,
            }
        }
        EdgeSpot::Edge => None,
    }
}

/// Get (or make) fixed geometry for part of a model edge, so relations and
/// dimensions can refer to it. It follows the model on rebuild.
pub fn add_reference(s: &mut Sketch, spot: EdgeSpot, edge: EdgeRef, fine: &[DVec3], f: &Frame) -> Option<RefHit> {
    let known = s.live_entities().find(|(_, e)| e.converted.is_some_and(|c| c.mid.distance(edge.mid) < 1e-6) && (e.reference == Some(spot) || (spot == EdgeSpot::Edge && e.reference.is_none()))).map(|(i, e)| (i, e.kind));
    if spot == EdgeSpot::Edge {
        if let Some((i, _)) = known {
            return Some(RefHit::Entity(i));
        }
        let e = add_converted(s, project_edge(fine, f).ok()?, edge)?;
        s.entities[e].construction = true;
        s.entities[e].reference = Some(spot);
        return Some(RefHit::Entity(e));
    }
    if let Some((_, EntityKind::Point { p })) = known {
        return Some(RefHit::Point(p));
    }
    let p = s.add_point(reference_point(spot, &edge, fine, f)?);
    s.points[p].fixed = true;
    let e = s.add_entity(EntityKind::Point { p }, true);
    s.entities[e].converted = Some(edge);
    s.entities[e].reference = Some(spot);
    Some(RefHit::Point(p))
}

/// Remove model references nothing uses any more.
pub fn drop_unused_references(s: &mut Sketch) -> bool {
    drop_unused_references_except(s, |_, _| false)
}

/// Same, keeping those `keep(entity, its points)` says are in use elsewhere.
pub fn drop_unused_references_except(s: &mut Sketch, keep: impl Fn(EntityId, &[PointId]) -> bool) -> bool {
    let refs: Vec<EntityId> = s.live_entities().filter(|(i, e)| e.reference.is_some() && !keep(*i, &s.entity_points(*i))).map(|(i, _)| i).collect();
    let mut changed = false;
    for e in refs {
        let pts = s.entity_points(e);
        let constrained = s.live_constraints().any(|(_, c)| c.kind.entities().contains(&e) || c.kind.points().iter().any(|p| pts.contains(p)));
        let shared = s.live_entities().any(|(i, x)| x.reference.is_none() && s.entity_points(i).iter().any(|p| pts.contains(p)));
        if !constrained && !shared {
            s.delete_entity(e);
            changed = true;
        }
    }
    changed
}

/// Follow a moved edge with a reference point.
pub fn update_reference(s: &mut Sketch, e: EntityId, fine: &[DVec3], edge: EdgeRef, f: &Frame) -> Result<bool, String> {
    let (Some(spot), EntityKind::Point { p }) = (s.entities[e].reference, s.entities[e].kind) else { return Ok(false) };
    let pos = reference_point(spot, &edge, fine, f).ok_or("A referenced edge changed shape.")?;
    let changed = s.p(p).distance(pos) > 1e-9;
    s.points[p].pos = pos;
    s.entities[e].converted = Some(edge);
    Ok(changed)
}

/// Move a converted entity onto its edge's new projection. Returns whether
/// anything changed.
pub fn update_converted(s: &mut Sketch, e: EntityId, g: Projected, edge: EdgeRef) -> Result<bool, String> {
    let targets = match (s.entities[e].kind, &g) {
        (EntityKind::Line { a, b }, Projected::Line(x, y)) => {
            // The edge may come back reversed.
            let (pa, pb, x, y) = (s.p(a), s.p(b), *x, *y);
            if pa.distance(x) + pb.distance(y) <= pa.distance(y) + pb.distance(x) { vec![(a, x), (b, y)] } else { vec![(a, y), (b, x)] }
        }
        (EntityKind::Circle { center, .. }, Projected::Circle(c, _)) => vec![(center, *c)],
        (EntityKind::Arc { center, start, end }, Projected::Arc(c, x, y)) => vec![(center, *c), (start, *x), (end, *y)],
        (EntityKind::Spline { id }, Projected::Spline(q, closed)) if s.splines.get(id).is_some_and(|d| d.closed == *closed && d.points.len() >= 2) => {
            // As many points as it has, spread along the curve again; the
            // curve may come back reversed.
            let ids = s.splines[id].points.clone();
            let mut along = q.clone();
            if *closed {
                along.push(q[0]);
            }
            let mut to = spread(&along, ids.len(), *closed);
            let first = s.p(ids[0]);
            if !*closed && first.distance(to[to.len() - 1]) < first.distance(to[0]) {
                to.reverse();
            }
            ids.into_iter().zip(to).collect()
        }
        _ => return Err("A converted edge changed shape. Convert it again.".into()),
    };
    let mut changed = false;
    for (p, q) in targets {
        changed |= s.p(p).distance(q) > 1e-9;
        s.points[p].pos = q;
    }
    if let (EntityKind::Circle { radius, .. }, Projected::Circle(_, r)) = (&mut s.entities[e].kind, &g) {
        changed |= (*radius - r).abs() > 1e-9;
        *radius = *r;
    }
    s.entities[e].converted = Some(edge);
    Ok(changed)
}

// ---------------------------------------------------------------------
// Sketch Chamfer, Extend
// ---------------------------------------------------------------------

/// Cut the corner of two lines back by `d` on both.
pub fn chamfer(s: &mut Sketch, l1: EntityId, l2: EntityId, d: f64) -> Result<EntityId, String> {
    chamfer_with(s, l1, l2, d, d)
}

/// Sketch chamfer of a distance along the first line and an angle (degrees)
/// to it, as SolidWorks' Angle-Distance.
pub fn chamfer_angle(s: &mut Sketch, l1: EntityId, l2: EntityId, d: f64, angle_deg: f64) -> Result<EntityId, String> {
    let (Some((a1, b1)), Some((a2, b2))) = (s.line_points(l1), s.line_points(l2)) else { return Err("Select two lines or their corner.".into()) };
    let (u, v) = (s.p(b1) - s.p(a1), s.p(b2) - s.p(a2));
    let den = u.perp_dot(v);
    if den.abs() < 1e-9 * u.length() * v.length() {
        return Err("Parallel lines cannot be chamfered.".into());
    }
    let x = s.p(a1) + u * ((s.p(a2) - s.p(a1)).perp_dot(v) / den);
    let far = |a: PointId, b: PointId| if s.p(a).distance(x) < s.p(b).distance(x) { s.p(b) } else { s.p(a) };
    let (d1, d2) = ((far(a1, b1) - x).normalize_or_zero(), (far(a2, b2) - x).normalize_or_zero());
    // In the triangle of the corner: its angle, the chamfer's angle at the
    // first line, and so the distance along the second.
    let phi = d1.dot(d2).clamp(-1.0, 1.0).acos();
    let alpha = angle_deg.to_radians();
    let rest = std::f64::consts::PI - phi - alpha;
    if alpha <= 0.0 || rest <= 1e-6 {
        return Err("This angle does not fit the corner.".into());
    }
    chamfer_with(s, l1, l2, d, d * alpha.sin() / rest.sin())
}

/// Sketch chamfer of distance `d1` along the first line and `d2` along the
/// second (SolidWorks' Distance-Distance).
pub fn chamfer_with(s: &mut Sketch, l1: EntityId, l2: EntityId, d1: f64, d2: f64) -> Result<EntityId, String> {
    let d = d1.min(d2);
    let (Some((a1, b1)), Some((a2, b2))) = (s.line_points(l1), s.line_points(l2)) else { return Err("Select two lines or their corner.".into()) };
    if l1 == l2 || s.entities[l1].converted.is_some() || s.entities[l2].converted.is_some() {
        return Err("Converted entities cannot be chamfered.".into());
    }
    let (u, v) = (s.p(b1) - s.p(a1), s.p(b2) - s.p(a2));
    let den = u.perp_dot(v);
    if den.abs() < 1e-9 * u.length() * v.length() || d <= 0.0 {
        return Err("Parallel lines cannot be chamfered.".into());
    }
    let x = s.p(a1) + u * ((s.p(a2) - s.p(a1)).perp_dot(v) / den);
    let split = |s: &Sketch, a: PointId, b: PointId| if s.p(a).distance(x) < s.p(b).distance(x) { (a, b) } else { (b, a) };
    let (near1, far1) = split(s, a1, b1);
    let (near2, far2) = split(s, a2, b2);
    if d1 >= s.p(far1).distance(x) - 1e-9 || d2 >= s.p(far2).distance(x) - 1e-9 {
        return Err("The chamfer is too large for these lines.".into());
    }
    let n = s.constraints.len();
    // The corner stays as a virtual sharp, from which the chamfer is measured.
    let corner = if near1 == near2 { near1 } else { s.add_point(x) };
    if corner != crate::sketch::ORIGIN {
        s.add_entity(EntityKind::Point { p: corner }, true);
    }
    let mut ends = vec![];
    for (l, near, far, d) in [(l1, near1, far1, d1), (l2, near2, far2, d2)] {
        let dir = (s.p(far) - x).normalize_or_zero();
        let t = s.add_point(x + dir * d);
        if let EntityKind::Line { a, b } = &mut s.entities[l].kind {
            if *a == near { *a = t } else { *b = t }
        }
        s.add_constraint(Constraint::PointOnLine(corner, l), DVec2::ZERO);
        s.add_constraint(Constraint::Distance { a: corner, b: t, value: d, orient: crate::sketch::DistOrient::Aligned }, x + dir * d * 0.5 + dir.perp() * d * 0.6);
        if near != corner {
            cleanup_point(s, near);
        }
        ends.push(t);
    }
    let e = s.add_line(ends[0], ends[1], false);
    settle(s, n);
    Ok(e)
}

fn extend_arc(s: &mut Sketch, e: EntityId, center: PointId, start: PointId, end: PointId, click: DVec2) -> Result<(), String> {
    if s.entities[e].converted.is_some() {
        return Err("Converted entities cannot be extended.".into());
    }
    let c = s.p(center);
    let r = s.p(start).distance(c);
    let at_end = s.p(end).distance(click) < s.p(start).distance(click);
    let (a0, a1) = (angle_of(s.p(start) - c), angle_of(s.p(end) - c));
    let gap = TAU - (a1 - a0).rem_euclid(TAU);
    let full = Curve::Arc(c, r, 0.0, TAU);
    let mut best: Option<(f64, DVec2, EntityId)> = None;
    for (o, _) in s.live_entities().filter(|(o, x)| *o != e && x.reference.is_none()) {
        let Some(k) = curve_of(s, o) else { continue };
        for p in intersect(&full, &k) {
            let a = angle_of(p - c);
            let t = if at_end { (a - a1).rem_euclid(TAU) } else { (a0 - a).rem_euclid(TAU) };
            if t > 1e-6 && t < gap - 1e-6 && best.is_none_or(|b| t < b.0) {
                best = Some((t, p, o));
            }
        }
    }
    let (_, p, o) = best.ok_or("There is nothing to extend to.")?;
    let old = if at_end { end } else { start };
    let n = s.constraints.len();
    let np = new_point_on(s, p, Some(o));
    drop_point_constraints_for(s, e, old);
    if at_end { set_end(s, e, np) } else { set_start(s, e, np) }
    cleanup_point(s, old);
    settle(s, n);
    Ok(())
}

/// Extend the end of a line nearest `click` to the next entity it meets.
pub fn extend(s: &mut Sketch, e: EntityId, click: DVec2) -> Result<(), String> {
    if let EntityKind::Arc { center, start, end } = s.entities[e].kind {
        return extend_arc(s, e, center, start, end, click);
    }
    let Some((a, b)) = s.line_points(e) else { return Err("Only lines and arcs can be extended.".into()) };
    if s.entities[e].converted.is_some() || s.entities[e].reference.is_some() {
        return Err("Converted entities cannot be extended.".into());
    }
    let (end, other) = if s.p(a).distance(click) < s.p(b).distance(click) { (a, b) } else { (b, a) };
    let from = s.p(end);
    let dir = (from - s.p(other)).try_normalize().ok_or("The line has no length.")?;
    let ray = Curve::Seg(from, from + dir * 1e5);
    let mut best: Option<(f64, DVec2, EntityId)> = None;
    for (o, _) in s.live_entities().filter(|(o, x)| *o != e && x.reference.is_none()) {
        let Some(c) = curve_of(s, o) else { continue };
        for p in intersect(&ray, &c) {
            let t = (p - from).dot(dir);
            if t > 1e-6 && best.is_none_or(|b| t < b.0) {
                best = Some((t, p, o));
            }
        }
    }
    let (_, p, o) = best.ok_or("There is nothing to extend to.")?;
    let n = s.constraints.len();
    let np = new_point_on(s, p, Some(o));
    drop_point_constraints_for(s, e, end);
    if end == a { set_start(s, e, np) } else { set_end(s, e, np) }
    cleanup_point(s, end);
    settle(s, n);
    Ok(())
}

// ---------------------------------------------------------------------
// Move, Copy, Rotate, Scale, Pattern
// ---------------------------------------------------------------------

/// Rotation, uniform scale and translation in the sketch.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub center: DVec2,
    pub angle: f64,
    pub scale: f64,
    pub shift: DVec2,
}

impl Placement {
    pub fn apply(&self, p: DVec2) -> DVec2 {
        self.center + DVec2::from_angle(self.angle).rotate(p - self.center) * self.scale + self.shift
    }
}

/// Add a free copy of `list`, placed by `t`. Round copies keep their size
/// linked to the original unless they are scaled.
pub fn duplicate(s: &mut Sketch, list: &[EntityId], t: &Placement) -> Vec<EntityId> {
    duplicate_mapped(s, list, t).0
}

/// A copy of a sketch pattern that follows its seed: its points are held
/// where the placement puts the seed's (see [`Sketch::sync_linked`]).
pub fn duplicate_linked(s: &mut Sketch, list: &[EntityId], t: &Placement, center: Option<PointId>) -> Vec<EntityId> {
    let (made, map) = duplicate_mapped(s, list, t);
    let mut points: Vec<(PointId, PointId)> = map.into_iter().collect();
    points.sort_unstable();
    for (_, c) in &points {
        s.points[*c].fixed = true;
    }
    s.linked.push(crate::sketch::LinkedCopy { place: *t, center, points, entities: made.clone() });
    made
}

fn duplicate_mapped(s: &mut Sketch, list: &[EntityId], t: &Placement) -> (Vec<EntityId>, std::collections::HashMap<PointId, PointId>) {
    let mut map: std::collections::HashMap<PointId, PointId> = Default::default();
    let mut made = vec![];
    for &e in list {
        for p in s.entity_points(e) {
            if !map.contains_key(&p) {
                let q = s.add_point(t.apply(s.p(p)));
                map.insert(p, q);
            }
        }
        let kind = match s.entities[e].kind {
            EntityKind::Point { p } => EntityKind::Point { p: map[&p] },
            EntityKind::Ellipse { center, a, b } => EntityKind::Ellipse { center: map[&center], a: map[&a], b: map[&b] },
            EntityKind::Line { a, b } => EntityKind::Line { a: map[&a], b: map[&b] },
            EntityKind::Circle { center, radius } => EntityKind::Circle { center: map[&center], radius: radius * t.scale },
            EntityKind::Arc { center, start, end } => EntityKind::Arc { center: map[&center], start: map[&start], end: map[&end] },
            EntityKind::Spline { id } => {
                let old = s.splines[id].clone();
                s.splines.push(crate::sketch::SplineData { points: old.points.iter().map(|p| map[p]).collect(), closed: old.closed, handles: old.handles.iter().map(|h| h.map(|v| (t.apply(v) - t.apply(DVec2::ZERO)) / t.scale.max(1e-12))).collect(), before: old.before.clone() });
                EntityKind::Spline { id: s.splines.len() - 1 }
            }
        };
        let construction = s.entities[e].construction;
        let n = s.add_entity(kind, construction);
        if matches!(kind, EntityKind::Circle { .. } | EntityKind::Arc { .. }) && (t.scale - 1.0).abs() < 1e-12 {
            s.add_constraint(Constraint::Equal(e, n), DVec2::ZERO);
        }
        made.push(n);
    }
    (made, map)
}

/// Insert DXF into a sketch: the lines and curves of `src` added
/// to `s`, placed by `t`, with the ends they share still shared. Returns the
/// entities made.
pub fn insert_sketch(s: &mut Sketch, src: &Sketch, t: &Placement) -> Vec<EntityId> {
    let mut map: std::collections::HashMap<PointId, PointId> = Default::default();
    let mut point = |s: &mut Sketch, p: PointId| -> PointId {
        *map.entry(p).or_insert_with(|| s.add_point(t.apply(src.p(p))))
    };
    let mut made = vec![];
    for (_, x) in src.live_entities() {
        if x.reference.is_some() || x.plane.is_some() || x.converted.is_some() {
            continue;
        }
        let kind = match x.kind {
            EntityKind::Point { p } => EntityKind::Point { p: point(s, p) },
            EntityKind::Ellipse { center, a, b } => EntityKind::Ellipse { center: point(s, center), a: point(s, a), b: point(s, b) },
            EntityKind::Line { a, b } => EntityKind::Line { a: point(s, a), b: point(s, b) },
            EntityKind::Circle { center, radius } => EntityKind::Circle { center: point(s, center), radius: radius * t.scale },
            EntityKind::Arc { center, start, end } => EntityKind::Arc { center: point(s, center), start: point(s, start), end: point(s, end) },
            EntityKind::Spline { id } => {
                let Some(old) = src.splines.get(id) else { continue };
                let pts = old.points.iter().map(|p| point(s, *p)).collect();
                s.splines.push(crate::sketch::SplineData::new(pts, old.closed));
                EntityKind::Spline { id: s.splines.len() - 1 }
            }
        };
        made.push(s.add_entity(kind, x.construction));
    }
    // A fixed point stays fixed (a drawing with many lines comes in fixed).
    for (from, to) in &map {
        if src.points.get(*from).is_some_and(|p| p.fixed) && *from != 0 {
            s.points[*to].fixed = true;
        }
    }
    made
}

/// Entities drawn from the origin get a point of their own there, so that
/// they can be moved off it. Their sizes and relations among themselves stay.
fn leave_origin(s: &mut Sketch, list: &[EntityId]) {
    use crate::sketch::ORIGIN;
    let pts: Vec<PointId> = list.iter().flat_map(|e| s.entity_points(*e)).collect();
    if !pts.contains(&ORIGIN) {
        return;
    }
    let q = s.add_point(s.p(ORIGIN));
    let swap = |p: &mut PointId| if *p == ORIGIN { *p = q };
    for &e in list {
        match &mut s.entities[e].kind {
            EntityKind::Point { p } => swap(p),
            EntityKind::Line { a, b } => [a, b].into_iter().for_each(swap),
            EntityKind::Circle { center, .. } => swap(center),
            EntityKind::Arc { center, start, end } => [center, start, end].into_iter().for_each(swap),
            EntityKind::Ellipse { center, a, b } => [center, a, b].into_iter().for_each(swap),
            EntityKind::Spline { id } => s.splines[*id].points.iter_mut().for_each(swap),
        }
    }
    for c in s.constraints.iter_mut().filter(|c| !c.deleted) {
        if !(c.kind.entities().iter().all(|e| list.contains(e)) && c.kind.points().iter().all(|p| pts.contains(p))) {
            continue;
        }
        match &mut c.kind {
            Constraint::Coincident(a, b) | Constraint::HorizontalPoints(a, b) | Constraint::VerticalPoints(a, b) | Constraint::Symmetric(a, b, _) | Constraint::Distance { a, b, .. } => [a, b].into_iter().for_each(swap),
            Constraint::Between(a, b, m) => [a, b, m].into_iter().for_each(swap),
            Constraint::Midpoint(p, _) | Constraint::PointOnLine(p, _) | Constraint::PointOnCircle(p, _) | Constraint::PointLineDistance { p, .. } => swap(p),
            Constraint::Offset { items, .. } => {
                for i in items {
                    match i {
                        crate::sketch::OffsetItem::Line { p, .. } => swap(p),
                        crate::sketch::OffsetItem::Foot { src_p, p, .. } | crate::sketch::OffsetItem::Radial { src_p, p, .. } => [src_p, p].into_iter().for_each(swap),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// Move, rotate or scale entities in place. Relations that tie them to other
/// geometry, or that the change breaks, are removed.
pub fn transform(s: &mut Sketch, list: &[EntityId], t: &Placement) -> Result<(), String> {
    leave_origin(s, list);
    let pts: Vec<PointId> = list.iter().flat_map(|e| s.entity_points(*e)).collect();
    if pts.iter().any(|p| s.points[*p].fixed) || list.iter().any(|e| s.entities[*e].converted.is_some()) {
        return Err("Entities on the origin or on model edges cannot be moved. Use Copy instead.".into());
    }
    let turned = t.angle.abs() > 1e-12;
    for c in s.constraints.iter_mut().filter(|c| !c.deleted) {
        let (ce, cp) = (c.kind.entities(), c.kind.points());
        let touches = ce.iter().any(|e| list.contains(e)) || cp.iter().any(|p| pts.contains(p));
        if !touches {
            continue;
        }
        let inside = ce.iter().all(|e| list.contains(e)) && cp.iter().all(|p| pts.contains(p));
        let survives = match &mut c.kind {
            Constraint::FixPoint(..) => false,
            Constraint::Horizontal(_) | Constraint::Vertical(_) => !turned,
            Constraint::HorizontalPoints(..) | Constraint::VerticalPoints(..) => inside && !turned,
            Constraint::Parallel(..) | Constraint::Perpendicular(..) | Constraint::Angle { .. } => inside || !turned,
            Constraint::Equal(..) => inside || (t.scale - 1.0).abs() < 1e-12,
            Constraint::Distance { value, orient, .. } => {
                *value *= if inside { t.scale } else { 1.0 };
                inside && (!turned || *orient == crate::sketch::DistOrient::Aligned)
            }
            Constraint::PointLineDistance { value, .. } | Constraint::Offset { value, .. } => {
                *value *= if inside { t.scale } else { 1.0 };
                inside
            }
            Constraint::Radius { value, .. } | Constraint::Diameter { value, .. } => {
                *value *= t.scale;
                true
            }
            _ => inside,
        };
        c.deleted |= !survives;
        if inside {
            c.label = t.apply(c.label);
        }
    }
    let mut done: Vec<PointId> = vec![];
    for p in pts {
        if !done.contains(&p) {
            s.points[p].pos = t.apply(s.points[p].pos);
            done.push(p);
        }
    }
    for e in list {
        if let EntityKind::Circle { radius, .. } = &mut s.entities[*e].kind {
            *radius *= t.scale;
        }
    }
    s.solve();
    Ok(())
}

// ---------------------------------------------------------------------
// Planes as references
// ---------------------------------------------------------------------

/// Where plane `pf` crosses the sketch plane `f`: two points 100 mm apart.
pub fn plane_line(pf: &Frame, f: &Frame) -> Option<(DVec2, DVec2)> {
    let (n1, n2) = (pf.normal(), f.normal());
    let dir = n1.cross(n2);
    let l2 = dir.length_squared();
    if l2 < 1e-10 {
        return None;
    }
    let (d1, d2) = (n1.dot(pf.origin), n2.dot(f.origin));
    let on = (n2.cross(dir) * d1 + dir.cross(n1) * d2) / l2;
    let u = (f.to_local(on + dir) - f.to_local(on)).normalize_or(DVec2::X);
    let p = f.to_local(on);
    // Center it on the part of the line nearest the sketch origin.
    let o = p - u * u.dot(p);
    Some((o - u * 50.0, o + u * 50.0))
}

/// Get (or make) the reference line of a plane or planar face.
pub fn add_plane_reference(s: &mut Sketch, plane: PlaneRef, pf: &Frame, f: &Frame) -> Option<EntityId> {
    if let Some((i, _)) = s.live_entities().find(|(_, e)| e.plane == Some(plane)) {
        return Some(i);
    }
    let (a, b) = plane_line(pf, f)?;
    let (a, b) = (s.add_point(a), s.add_point(b));
    s.points[a].fixed = true;
    s.points[b].fixed = true;
    let e = s.add_line(a, b, true);
    s.entities[e].reference = Some(EdgeSpot::Edge);
    s.entities[e].plane = Some(plane);
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A round model edge has four quadrant points, along the sketch's axes;
    /// an arc only those it passes through.
    #[test]
    fn quadrants_of_round_edges() {
        let f = Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
        let ring = |from: f64, to: f64, n: usize| -> Vec<DVec3> { (0..=n).map(|i| from + (to - from) * i as f64 / n as f64).map(|a| DVec3::new(3.0 + 5.0 * a.cos(), 5.0 * a.sin(), 2.0)).collect() };
        let circle = ring(0.0, TAU, 96);
        let r = EdgeRef { mid: circle[48], a: circle[0], b: circle[96] };
        let q = |k: u8, fine: &[DVec3], r: &EdgeRef| reference_point(EdgeSpot::Quadrant(k), r, fine, &f);
        for (k, want) in [(0, DVec2::new(8.0, 0.0)), (1, DVec2::new(3.0, 5.0)), (2, DVec2::new(-2.0, 0.0)), (3, DVec2::new(3.0, -5.0))] {
            assert!(q(k, &circle, &r).unwrap().distance(want) < 1e-6, "{k}");
        }
        // A quarter, from +X to +Y: those two only.
        let arc = ring(0.0, TAU / 4.0, 24);
        let r = EdgeRef { mid: arc[12], a: arc[0], b: arc[24] };
        assert!(q(0, &arc, &r).is_some() && q(1, &arc, &r).is_some());
        assert!(q(2, &arc, &r).is_none() && q(3, &arc, &r).is_none());
    }

    /// Two circles about the same center: the dimension between them is the
    /// gap, and it holds with the Concentric relation that keeps them there.
    #[test]
    fn gap_between_concentric_circles() {
        let mut s = Sketch::new();
        let (c1, c2) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(0.001, 0.0)));
        let small = s.add_entity(EntityKind::Circle { center: c1, radius: 10.0 }, false);
        let big = s.add_entity(EntityKind::Circle { center: c2, radius: 15.0 }, false);
        s.add_constraint(Constraint::Concentric(small, big), DVec2::ZERO);
        s.add_constraint(Constraint::Diameter { e: small, value: 20.0 }, DVec2::ZERO);
        s.solve();
        let gap = Constraint::Offset { items: vec![OffsetItem::Gap { src: small, dst: big, sign: 1.0 }], value: 8.0 };
        assert!((s.measure(&gap).unwrap() - 5.0).abs() < 1e-3);
        s.add_constraint(gap, DVec2::new(20.0, 0.0));
        s.solve();
        assert!((s.radius(big).unwrap() - 18.0).abs() < 1e-6, "{:?}", s.radius(big));
        assert_ne!(s.state(), crate::sketch::DefinitionState::OverDefined);
    }

    /// An edge bending out of the sketch plane projects to a straight line:
    /// its Mid reference is the middle of that line, the same place as the
    /// midpoint of the converted line (before, they were apart, and a
    /// Coincident between them could never hold).
    #[test]
    fn mid_reference_is_the_midpoint_of_the_converted_line() {
        let fine = vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 5.0), DVec3::new(10.0, 0.0, 5.0)];
        // Along its length, the middle is near x = 3, not 5.
        let edge = EdgeRef { mid: DVec3::new(2.95, 0.0, 5.0), a: fine[0], b: fine[2] };
        let f = Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y };
        let mut s = Sketch::new();
        let line = match add_reference(&mut s, EdgeSpot::Edge, edge, &fine, &f) {
            Some(RefHit::Entity(e)) => e,
            _ => panic!("no line"),
        };
        let mid = match add_reference(&mut s, EdgeSpot::Mid, edge, &fine, &f) {
            Some(RefHit::Point(p)) => p,
            _ => panic!("no point"),
        };
        assert!(s.p(mid).distance(DVec2::new(5.0, 0.0)) < 1e-9, "{}", s.p(mid));
        let a = s.add_point(DVec2::new(-20.0, 10.0));
        let b = s.add_point(DVec2::new(4.0, 2.0));
        s.add_line(a, b, true);
        s.add_constraint(Constraint::Midpoint(b, line), DVec2::ZERO);
        s.solve();
        assert_ne!(s.state(), crate::sketch::DefinitionState::OverDefined);
        assert!(s.p(b).distance(s.p(mid)) < 1e-6);
    }

    #[test]
    fn trim_cross() {
        let mut s = Sketch::new();
        let a = s.add_point(DVec2::new(-10.0, 0.0));
        let b = s.add_point(DVec2::new(10.0, 0.0));
        let c = s.add_point(DVec2::new(0.0, -10.0));
        let d = s.add_point(DVec2::new(0.0, 10.0));
        let l1 = s.add_line(a, b, false);
        s.add_line(c, d, false);
        assert!(trim(&mut s, l1, DVec2::new(-5.0, 0.0)));
        let (pa, pb) = s.line_points(l1).unwrap();
        assert!(s.p(pa).distance(DVec2::ZERO) < 1e-9 || s.p(pb).distance(DVec2::ZERO) < 1e-9);
    }

    #[test]
    fn what_holds_a_line_is_told_and_can_be_let_go() {
        let v = DVec2::new;
        let mut s = Sketch::new();
        let a = add_fixed(&mut s, Projected::Line(v(0.0, 0.0), v(10.0, 0.0)));
        let b = add_fixed(&mut s, Projected::Line(v(10.0, 0.0), v(10.0, 5.0)));
        let free = { let (p, q) = (s.add_point(v(20.0, 0.0)), s.add_point(v(30.0, 0.0))); s.add_line(p, q, false) };
        s.solve();
        assert!(s.entity_defined(a) && !s.entity_defined(free));
        assert_eq!([a, b, free].map(|e| hold_of(&s, e)), [Some(Hold::Fixed), Some(Hold::Fixed), None]);
        // One let go, the end it shares with it; the other end of `b` stays.
        let_go(&mut s, a);
        s.solve();
        assert!(!s.entity_defined(a) && !s.entity_defined(b));
        assert_eq!((hold_of(&s, a), hold_of(&s, b)), (None, Some(Hold::Fixed)));
        // A copy of a pattern goes with its seed until it is let go.
        let copy = duplicate_linked(&mut s, &[free], &Placement { center: v(0.0, 0.0), angle: 0.0, scale: 1.0, shift: v(0.0, 8.0) }, None)[0];
        s.solve();
        assert_eq!(hold_of(&s, copy), Some(Hold::Patterned));
        let_go(&mut s, copy);
        s.sync_linked();
        s.solve();
        assert!(hold_of(&s, copy).is_none() && !s.entity_defined(copy) && s.linked.is_empty());
    }

    #[test]
    fn what_a_click_changes_is_known_before() {
        let mut s = Sketch::default();
        let v = DVec2::new;
        let line = |s: &mut Sketch, a: DVec2, b: DVec2| {
            let (a, b) = (s.add_point(a), s.add_point(b));
            s.add_entity(EntityKind::Line { a, b }, false)
        };
        let l = line(&mut s, v(0.0, 0.0), v(10.0, 0.0));
        let near = line(&mut s, v(20.0, -5.0), v(20.0, 5.0));
        let far = line(&mut s, v(-20.0, -5.0), v(-20.0, 5.0));
        let ends = |r: &Vec<DVec2>| (r[0], *r.last().unwrap());
        // Extend: only what is added, at the end that was clicked.
        let e = effect(&s, &[l], |k| extend(k, l, v(9.0, 0.0)).is_ok()).unwrap();
        assert!(e.gone.is_empty() && e.added.len() == 1);
        let (a, b) = ends(&e.added[0]);
        assert!(a.distance(v(10.0, 0.0)) < 1e-4 && b.distance(v(20.0, 0.0)) < 1e-4, "{a} {b}");
        extend(&mut s, l, v(9.0, 0.0)).unwrap();
        extend(&mut s, l, v(1.0, 0.0)).unwrap();
        // Trim away inside of two lines that cross it, and outside.
        let other = line(&mut s, v(-30.0, 3.0), v(30.0, 3.0));
        let e = effect(&s, &[other], |k| trim_between(k, other, [near, far], true).is_ok()).unwrap();
        assert_eq!((e.gone.len(), e.kept.len(), e.added.len()), (1, 2, 0), "{e:?}");
        let (a, b) = ends(&e.gone[0]);
        assert!(a.distance(v(-20.0, 3.0)) < 1e-3 && b.distance(v(20.0, 3.0)) < 1e-3, "{a} {b}");
        let e = effect(&s, &[other], |k| trim_between(k, other, [near, far], false).is_ok()).unwrap();
        assert_eq!((e.gone.len(), e.kept.len()), (2, 1));
        // What cannot be done is told.
        assert!(effect(&s, &[near], |k| extend(k, near, v(20.0, 100.0)).is_ok()).is_none());
    }

    #[test]
    fn trim_circle_to_arc() {
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::ZERO);
        let circ = s.add_entity(EntityKind::Circle { center: c, radius: 5.0 }, false);
        let a = s.add_point(DVec2::new(-10.0, 0.0));
        let b = s.add_point(DVec2::new(10.0, 0.0));
        s.add_line(a, b, false);
        assert!(trim(&mut s, circ, DVec2::new(0.0, 5.0)));
        assert!(matches!(s.entities[circ].kind, EntityKind::Arc { .. }));
        // remaining arc is the lower half
        assert!(s.distance_to_entity(circ, DVec2::new(0.0, -5.0)) < 1e-6);
        assert!(s.distance_to_entity(circ, DVec2::new(0.0, 5.0)) > 1.0);
    }
}

// ---------------------------------------------------------------------
// Other sketches as references
// ---------------------------------------------------------------------

/// Points along a sketch entity, in the sketch.
pub fn entity_samples(s: &Sketch, e: EntityId) -> Vec<DVec2> {
    let arc = |c: DVec2, r: f64, a0: f64, sweep: f64, n: usize| (0..=n).map(|i| c + DVec2::from_angle(a0 + sweep * i as f64 / n as f64) * r).collect::<Vec<_>>();
    match s.entities[e].kind {
        EntityKind::Point { .. } => vec![],
        EntityKind::Line { a, b } => vec![s.p(a), s.p(b)],
        EntityKind::Circle { center, radius } => arc(s.p(center), radius, 0.0, std::f64::consts::TAU, 96),
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let a0 = crate::sketch::angle_of(s.p(start) - c);
            let mut sweep = (crate::sketch::angle_of(s.p(end) - c) - a0).rem_euclid(std::f64::consts::TAU);
            if sweep < 1e-9 {
                sweep = std::f64::consts::TAU;
            }
            arc(c, s.p(start).distance(c), a0, sweep, 64)
        }
        EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => s.spline_samples(e),
    }
}

/// The entities of the visible sketches among the first `upto` features
/// (not sketch `except`), as lines in space: what a sketch being edited can
/// convert, snap to and relate to, as it can to model edges (SolidWorks lets
/// it use other sketches).
/// `hidden`: also sketches that are not shown (a converted entity follows its
/// sketch after a feature has used it).
pub fn sketch_edges(doc: &crate::Document, frames: &std::collections::HashMap<crate::FeatureId, Frame>, upto: usize, except: crate::FeatureId, hidden: bool) -> Vec<Vec<DVec3>> {
    let mut out = vec![];
    for f in doc.features.iter().take(upto) {
        let crate::FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
        if f.id == except || f.suppressed || !(hidden || doc.visible(f.id)) {
            continue;
        }
        let Some(frame) = frames.get(&f.id) else { continue };
        for (e, x) in sketch.live_entities() {
            if x.reference.is_some() || x.converted.is_some() {
                continue;
            }
            let mut pts: Vec<DVec3> = entity_samples(sketch, e).into_iter().map(|p| frame.to_world(p)).collect();
            // A point: an edge of no length.
            if let EntityKind::Point { p } = x.kind {
                pts = vec![frame.to_world(sketch.p(p)); 2];
            }
            if pts.len() >= 2 {
                out.push(pts);
            }
        }
    }
    out
}

#[cfg(test)]
mod pierce_tests {
    use super::*;

    fn circle(c: DVec3, r: f64) -> Vec<DVec3> {
        // On the Top plane.
        (0..=96).map(|i| std::f64::consts::TAU * i as f64 / 96.0 + 0.01).map(|a| c + DVec3::new(a.cos(), 0.0, a.sin()) * r).collect()
    }
    fn ends(p: &[DVec3]) -> EdgeRef {
        EdgeRef { mid: p[p.len() / 2], a: p[0], b: p[p.len() - 1] }
    }

    #[test]
    fn a_circle_of_another_sketch_seen_from_its_side() {
        let f = crate::StdPlane::Right.frame();
        // 6 off the plane, 10 in radius: through it at z = ±8.
        let p = circle(DVec3::new(6.0, 5.0, 0.0), 10.0);
        let hits = piercings(&p, &f);
        assert_eq!(hits.len(), 2);
        for h in &hits {
            assert!(h.x.abs() < 1e-9 && (h.y - 5.0).abs() < 1e-9 && (h.z.abs() - 8.0).abs() < 1e-9, "{h}");
        }
        let r = ends(&p);
        let at = |s| reference_point(s, &r, &p, &f);
        assert!(at(EdgeSpot::Center).unwrap().distance(f.to_local(DVec3::new(0.0, 5.0, 0.0))) < 1e-9);
        assert!(at(EdgeSpot::Pierce(1)).is_some() && at(EdgeSpot::Pierce(2)).is_none());
        // Its outermost points, where the plane's axes are along it.
        let q: Vec<DVec2> = (0..4).filter_map(|k| at(EdgeSpot::Quadrant(k))).collect();
        assert_eq!(q.len(), 2, "{q:?}");
        // In its own plane it goes through nowhere, and beside it neither.
        assert!(piercings(&p, &Frame { origin: DVec3::Y * 5.0, ..crate::StdPlane::Top.frame() }).is_empty());
        assert!(piercings(&circle(DVec3::X * 20.0, 10.0), &f).is_empty());
    }

    #[test]
    fn a_line_goes_through_once_unless_it_ends_there() {
        let f = crate::StdPlane::Right.frame();
        let l = [DVec3::new(-3.0, 1.0, 2.0), DVec3::new(9.0, 1.0, 2.0)];
        assert_eq!(piercings(&l, &f), vec![DVec3::new(0.0, 1.0, 2.0)]);
        assert!(piercings(&[DVec3::new(0.0, 1.0, 2.0), DVec3::new(9.0, 1.0, 2.0)], &f).is_empty());
        // Followed when it moves.
        let mut s = Sketch::new();
        let Some(RefHit::Point(p)) = add_reference(&mut s, EdgeSpot::Pierce(0), ends(&l), &l, &f) else { panic!() };
        let moved = l.map(|p| p + DVec3::Y * 4.0);
        let e = s.entities.len() - 1;
        assert_eq!(update_reference(&mut s, e, &moved, ends(&moved), &f), Ok(true));
        assert!(s.p(p).distance(f.to_local(DVec3::new(0.0, 5.0, 2.0))) < 1e-9);
    }
}

#[cfg(test)]
mod chamfer_kinds {
    use super::*;

    fn corner() -> (Sketch, EntityId, EntityId) {
        let mut s = Sketch::new();
        let (a, b, c) = (s.add_point(DVec2::new(10., 0.)), s.add_point(DVec2::new(0., 0.)), s.add_point(DVec2::new(0., 10.)));
        let (l1, l2) = (s.add_line(a, b, false), s.add_line(b, c, false));
        (s, l1, l2)
    }

    #[test]
    fn two_distances_and_an_angle() {
        let (mut s, l1, l2) = corner();
        let e = chamfer_with(&mut s, l1, l2, 2., 3.).unwrap();
        let (a, b) = s.line_points(e).unwrap();
        let mut ends = [s.p(a), s.p(b)];
        ends.sort_by(|p, q| p.x.total_cmp(&q.x));
        assert!(ends[0].abs_diff_eq(DVec2::new(0., 3.), 1e-6) && ends[1].abs_diff_eq(DVec2::new(2., 0.), 1e-6), "{ends:?}");
        // 30° from the first line, 2 along it: tan 30° × 2 along the other.
        let (mut s, l1, l2) = corner();
        let e = chamfer_angle(&mut s, l1, l2, 2., 30.).unwrap();
        let (a, b) = s.line_points(e).unwrap();
        let up = s.p(a).y.max(s.p(b).y);
        assert!((up - 2. * 30f64.to_radians().tan()).abs() < 1e-6, "{up}");
    }
}
