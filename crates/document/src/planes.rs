//! A reference plane from up to three references, each with how the plane
//! stands to it: through it, square to it, tangent, at an angle and so on.
//! Works on plain geometry, so that the command can say what is missing
//! before the kernel is asked.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::document::Frame;

/// How the plane stands to a reference.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PlaneRel {
    Parallel,
    Perpendicular,
    Coincident,
    Angle,
    Distance,
    Mid,
    Tangent,
}

impl PlaneRel {
    pub fn label(self) -> &'static str {
        match self {
            PlaneRel::Parallel => "Parallel",
            PlaneRel::Perpendicular => "Perpendicular",
            PlaneRel::Coincident => "Coincident",
            PlaneRel::Angle => "Angle",
            PlaneRel::Distance => "Offset distance",
            PlaneRel::Mid => "Mid Plane",
            PlaneRel::Tangent => "Tangent",
        }
    }
}

/// What a reference is, in space.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaneGeo {
    Point(DVec3),
    /// Through `at` (its start), along `dir`; the normal of its sketch.
    Line { at: DVec3, dir: DVec3, sketch: Option<DVec3> },
    Plane(Frame),
    /// A round edge.
    Circle { center: DVec3, axis: DVec3, radius: f64 },
    /// A cylinder (`radius`), or a cone.
    Round { at: DVec3, axis: DVec3, radius: Option<f64> },
    /// A curve: its two ends, and which way it runs there.
    Curve([(DVec3, DVec3); 2]),
}

/// Points nearer than this are the same.
const NEAR: f64 = 1e-4;
/// Directions that differ by less are the same.
const SAME: f64 = 1e-5;

impl PlaneGeo {
    /// A straight or round edge, from the points along it.
    pub fn edge(points: &[DVec3]) -> Option<PlaneGeo> {
        let (a, b) = (*points.first()?, *points.last()?);
        let long = a.distance(b);
        if long > 1e-9 && points.iter().all(|p| (*p - a).cross(b - a).length() < 1e-6 * long * long.max(1.0)) {
            return Some(PlaneGeo::Line { at: a, dir: (b - a) / long, sketch: None });
        }
        if points.len() < 3 {
            return None;
        }
        // Closed edges repeat their first point.
        let n = if long < 1e-9 { points.len() - 1 } else { points.len() };
        let (b, c) = (points[n / 3], points[2 * n / 3]);
        let (ab, ac) = (b - a, c - a);
        let nrm = ab.cross(ac);
        let axis = nrm.try_normalize()?;
        let center = a + (nrm.cross(ab) * ac.length_squared() + ac.cross(nrm) * ab.length_squared()) / (2.0 * nrm.length_squared());
        let radius = center.distance(a);
        if points.iter().all(|p| (p.distance(center) - radius).abs() < 1e-3 * radius.max(1.0) && (*p - center).dot(axis).abs() < 1e-3 * radius.max(1.0)) {
            return Some(PlaneGeo::Circle { center, axis, radius });
        }
        // Any other curve: where it ends.
        let m = points.len();
        let way = |p: DVec3, q: DVec3| (q - p).normalize_or_zero();
        Some(PlaneGeo::Curve([(points[0], way(points[0], points[1])), (points[m - 1], way(points[m - 2], points[m - 1]))]))
    }

    /// The relations the plane can have to it.
    pub fn choices(&self) -> &'static [PlaneRel] {
        use PlaneRel::*;
        match self {
            PlaneGeo::Point(_) => &[Coincident],
            PlaneGeo::Line { .. } | PlaneGeo::Circle { .. } => &[Perpendicular, Coincident],
            PlaneGeo::Plane(_) => &[Parallel, Perpendicular, Coincident, Angle, Distance, Mid],
            PlaneGeo::Round { .. } => &[Tangent, Perpendicular, Coincident],
            PlaneGeo::Curve(_) => &[Perpendicular],
        }
    }

    /// Does the point lie on this line or round edge?
    fn holds(&self, p: DVec3) -> bool {
        match self {
            PlaneGeo::Line { at, dir, .. } => (p - *at).cross(*dir).length() < NEAR,
            PlaneGeo::Circle { center, axis, radius } => (p.distance(*center) - radius).abs() < 1e-3 * radius.max(1.0) && (p - *center).dot(*axis).abs() < NEAR,
            _ => false,
        }
    }
}

/// The relation each reference has: the one chosen for it, or else the one
/// that makes sense beside the others.
pub fn relations(refs: &[(PlaneGeo, Option<PlaneRel>)]) -> Vec<PlaneRel> {
    use PlaneRel::*;
    let points: Vec<DVec3> = refs.iter().filter_map(|r| if let PlaneGeo::Point(p) = r.0 { Some(p) } else { None }).collect();
    let planes = refs.iter().filter(|r| matches!(r.0, PlaneGeo::Plane(_))).count();
    let set = |geo: &PlaneGeo, chosen: Option<PlaneRel>| chosen.filter(|c| geo.choices().contains(c));
    let lone_mid = planes == 2 && refs.iter().all(|r| !matches!(r.0, PlaneGeo::Plane(_)) || set(&r.0, r.1).is_none_or(|c| c == Mid)) && refs.len() == 2;
    refs.iter()
        .map(|(geo, chosen)| {
            if let Some(c) = set(geo, *chosen) {
                // Half of a mid plane is nothing.
                if c != Mid || lone_mid {
                    return c;
                }
            }
            match geo {
                PlaneGeo::Point(_) => Coincident,
                PlaneGeo::Curve(_) => Perpendicular,
                PlaneGeo::Round { .. } => Tangent,
                // Picked with a point that lies on it: square to it there.
                PlaneGeo::Line { .. } | PlaneGeo::Circle { .. } => {
                    if points.iter().any(|p| geo.holds(*p)) { Perpendicular } else { Coincident }
                }
                PlaneGeo::Plane(_) if refs.len() == 1 => Distance,
                PlaneGeo::Plane(_) if lone_mid => Mid,
                PlaneGeo::Plane(_) if refs.len() == 2 && points.len() == 1 => Parallel,
                PlaneGeo::Plane(_) => Perpendicular,
            }
        })
        .collect()
}

/// The plane. `distance` and `angle_deg` are for the relations of those
/// names; `other` takes the other one where two planes would do (the far
/// side of a cylinder, the other end of a curve).
pub fn solve(refs: &[(PlaneGeo, PlaneRel)], distance: f64, angle_deg: f64, other: bool) -> Result<Frame, String> {
    use PlaneRel::*;
    if refs.is_empty() {
        return Err("Select a reference: a plane, face, edge, sketch line or point.".into());
    }
    let side = if other { -1.0 } else { 1.0 };
    let point = refs.iter().find_map(|r| if let PlaneGeo::Point(p) = r.0 { Some(p) } else { None });
    // Directions the normal is, directions that lie in the plane, points it
    // goes through, and points to fall back on.
    let (mut fixed, mut square, mut through, mut loose): (Vec<DVec3>, Vec<DVec3>, Vec<DVec3>, Vec<DVec3>) = Default::default();
    let mut tangent: Vec<(DVec3, DVec3, f64)> = vec![];
    let mut turned: Option<DVec3> = None;
    let mut mids: Vec<Frame> = vec![];
    let mut like: Option<Frame> = None;
    let mut along: Option<DVec3> = None;
    let mut sketch: Option<DVec3> = None;
    for (geo, rel) in refs {
        match (geo, rel) {
            (PlaneGeo::Point(p), _) => through.push(*p),
            (PlaneGeo::Line { at, dir, .. }, Perpendicular) => {
                fixed.push(*dir);
                loose.push(*at);
            }
            (PlaneGeo::Line { at, dir, sketch: s }, _) => {
                square.push(*dir);
                through.push(*at);
                along = along.or(Some(*dir));
                sketch = sketch.or(*s);
            }
            (PlaneGeo::Circle { center, axis, .. }, Perpendicular) => {
                let p = point.ok_or("Select a point on the round edge too: the plane is square to the edge there.")?;
                let out = (p - *center) - *axis * (p - *center).dot(*axis);
                fixed.push(axis.cross(out).try_normalize().ok_or("The point is the center of the round edge. Select one on it.")?);
            }
            (PlaneGeo::Circle { center, axis, .. }, _) => {
                fixed.push(*axis);
                // Its own plane, unless a point says how far along the axis.
                if point.is_none() { through.push(*center) } else { loose.push(*center) }
            }
            (PlaneGeo::Plane(f), rel) => match rel {
                Parallel => {
                    fixed.push(f.normal());
                    like = like.or(Some(*f));
                }
                Coincident => {
                    fixed.push(f.normal());
                    through.push(f.origin);
                    like = like.or(Some(*f));
                }
                Distance => {
                    fixed.push(f.normal());
                    through.push(f.origin + f.normal() * distance * side);
                    like = like.or(Some(*f));
                }
                Angle => turned = Some(f.normal()),
                Mid => mids.push(*f),
                _ => square.push(f.normal()),
            },
            (PlaneGeo::Round { at, axis, .. }, Perpendicular) => {
                fixed.push(*axis);
                loose.push(*at);
            }
            (PlaneGeo::Round { at, axis, .. }, Coincident) => {
                square.push(*axis);
                through.push(*at);
                along = along.or(Some(*axis));
            }
            (PlaneGeo::Round { at, axis, radius }, _) => {
                let r = radius.ok_or("A plane can be tangent to a cylinder, not to a cone.")?;
                square.push(*axis);
                tangent.push((*at, *axis, r));
                along = along.or(Some(*axis));
            }
            (PlaneGeo::Curve(ends), _) => {
                // At the end nearest the point, or else the start.
                let first = point.is_none_or(|p| p.distance(ends[0].0) <= p.distance(ends[1].0));
                let (p, way) = ends[if first != other { 0 } else { 1 }];
                fixed.push(way);
                loose.push(p);
            }
        }
    }
    if let [a, b] = mids[..] {
        let (na, nb) = (a.normal(), b.normal());
        if na.cross(nb).length() < 1e-6 {
            return Ok(a.offset(na.dot(b.origin - a.origin) / 2.0));
        }
        // Planes that cross: halfway between them, through where they meet.
        let dir = na.cross(nb);
        let (da, db) = (na.dot(a.origin), nb.dot(b.origin));
        let p = (nb.cross(dir) * da + dir.cross(na) * db) / dir.length_squared();
        return frame_at(p, dir, na - nb * side);
    }
    if !mids.is_empty() {
        return Err("Select the second plane or face for the Mid Plane.".into());
    }
    // From the first point to each other one lies in the plane.
    if let Some(p) = through.first().copied() {
        square.extend(through[1..].iter().map(|q| *q - p).filter(|v| v.length() > NEAR).map(|v| v.normalize()));
    }
    let clash = || "These relations cannot all be met. Change one of them, or remove a reference.".to_string();
    let n = if let Some(n) = fixed.first().copied() {
        if fixed.iter().any(|m| m.cross(n).length() > SAME) {
            return Err(clash());
        }
        n
    } else {
        // The two that differ most say it best.
        let mut best = (DVec3::ZERO, 0.0);
        for (i, a) in square.iter().enumerate() {
            for b in &square[i + 1..] {
                let c = a.cross(*b);
                if c.length() > best.1 {
                    best = (c, c.length());
                }
            }
        }
        match (best.1 > 1e-6, square.first().copied()) {
            (true, _) => best.0.normalize(),
            (false, v) => {
                if let Some(m) = turned {
                    let v = v.ok_or("Select the edge, axis or sketch line the plane turns about.")?;
                    let flat = m - v * m.dot(v);
                    let (long, want) = (flat.length(), angle_deg.to_radians().cos());
                    if long < 1e-6 || want.abs() > long + 1e-9 {
                        return Err("No plane through that line is at this angle to the other one.".into());
                    }
                    let u = flat / long;
                    let a = (want / long).clamp(-1.0, 1.0).acos() * side * if angle_deg < 0.0 { -1.0 } else { 1.0 };
                    u * a.cos() + v.cross(u) * a.sin()
                } else if let Some((c, axis, r)) = tangent.first().copied() {
                    // Tangent to one cylinder: through a point, or tangent to
                    // a second one beside it.
                    let (to, reach) = match (through.first(), tangent.get(1)) {
                        (Some(p), _) => (*p - c, r),
                        (None, Some((c2, _, r2))) => (*c2 - c, r - r2),
                        (None, None) => return Err("Select one more reference: a plane, a point, an edge or a sketch line.".into()),
                    };
                    let w = to - axis * to.dot(axis);
                    let l = w.length();
                    if l < reach.abs() * (1.0 - 1e-6) - 1e-6 || l < 1e-9 {
                        return Err("The point is inside the cylinder: no tangent plane goes through it.".into());
                    }
                    let u = w / l;
                    let a = (reach / l).clamp(-1.0, 1.0).acos() * side;
                    u * a.cos() + axis.cross(u) * a.sin()
                } else {
                    let v = v.ok_or("Select one more reference.")?;
                    // A sketch line on its own: the plane through it, square
                    // to its sketch.
                    match sketch.filter(|_| refs.len() == 1) {
                        Some(s) => v.cross(s).try_normalize().ok_or("The sketch line has no length.")?,
                        None if refs.len() >= 2 && through.len() >= 2 => return Err("The references lie in one line. Choose Perpendicular for the line, or select another reference.".into()),
                        None => return Err("Select one more reference.".into()),
                    }
                }
            }
        }
    };
    if square.iter().any(|v| v.dot(n).abs() > SAME) || turned.is_some_and(|m| (m.dot(n).abs() - angle_deg.to_radians().cos().abs()).abs() > SAME) {
        return Err(clash());
    }
    let p = match (through.first(), tangent.first(), loose.first()) {
        (Some(p), _, _) => *p,
        (None, Some((c, _, r)), _) => {
            // With a direction given, either side of the cylinder; else the
            // side was chosen above.
            let from_point = fixed.is_empty() && turned.is_none() && tangent.len() > 1;
            *c + n * *r * if from_point { 1.0 } else { side }
        }
        (None, None, Some(p)) => *p,
        (None, None, None) => return Err("Select a point, edge or face for the plane to go through.".into()),
    };
    if through.iter().any(|q| (*q - p).dot(n).abs() > NEAR) || tangent.iter().any(|(c, _, r)| ((*c - p).dot(n).abs() - r).abs() > 1e-3) {
        return Err(clash());
    }
    if let Some(f) = like.filter(|f| f.normal().dot(n) > 0.0) {
        return Ok(Frame { origin: f.origin + n * n.dot(p - f.origin), ..f });
    }
    // On a cylinder: beside its axis, where it touches.
    let o = match tangent.first() {
        Some((c, ..)) => *c + n * n.dot(p - *c),
        None => p,
    };
    if fixed.is_empty() {
        let x = along.or_else(|| square.first().copied()).unwrap_or(DVec3::ZERO);
        return frame_at(o, x, n);
    }
    Ok(Frame::from_normal(o, n))
}

/// A plane at `o` facing `n`, with X as near to `x` as can be.
fn frame_at(o: DVec3, x: DVec3, n: DVec3) -> Result<Frame, String> {
    let n = n.try_normalize().ok_or("These references do not make a plane.")?;
    let x = (x - n * x.dot(n)).try_normalize().unwrap_or_else(|| Frame::from_normal(o, n).x);
    Ok(Frame { origin: o, x, y: n.cross(x) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::StdPlane;

    fn v(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }
    fn line(a: DVec3, b: DVec3, sketch: Option<DVec3>) -> PlaneGeo {
        PlaneGeo::Line { at: a, dir: (b - a).normalize(), sketch }
    }
    fn auto(refs: &[PlaneGeo]) -> (Vec<PlaneRel>, Result<Frame, String>) {
        with(&refs.iter().map(|g| (g.clone(), None)).collect::<Vec<_>>(), 10.0, 45.0, false)
    }
    fn with(refs: &[(PlaneGeo, Option<PlaneRel>)], distance: f64, angle: f64, other: bool) -> (Vec<PlaneRel>, Result<Frame, String>) {
        let rels = relations(refs);
        let given: Vec<_> = refs.iter().zip(&rels).map(|(r, k)| (r.0.clone(), *k)).collect();
        (rels, solve(&given, distance, angle, other))
    }
    /// It faces `n` one way or the other, and goes through `p`.
    #[track_caller]
    fn is(f: &Frame, n: DVec3, p: DVec3) {
        assert!(f.normal().cross(n.normalize()).length() < 1e-9, "faces {:?}, not {n:?}", f.normal());
        assert!((p - f.origin).dot(f.normal()).abs() < 1e-9, "{p:?} is off it: {f:?}");
        assert!(f.x.dot(f.y).abs() < 1e-9 && (f.x.length() - 1.0).abs() < 1e-9 && (f.y.length() - 1.0).abs() < 1e-9);
    }

    use PlaneRel::*;

    /// Issue 13: a sketch line on the top of a cylinder, tangent to its edge.
    #[test]
    fn on_a_line_tangent_to_a_cylinder() {
        // Radius 10 along Z, 30 tall; the line at x = 10 along Y.
        let l = line(v(10., -15., 30.), v(10., 15., 30.), Some(DVec3::Z));
        let end = PlaneGeo::Point(v(10., 15., 30.));
        let cyl = PlaneGeo::Round { at: DVec3::ZERO, axis: DVec3::Z, radius: Some(10.0) };
        // The line alone: through it, square to its sketch: tangent.
        let (r, f) = auto(&[l.clone()]);
        assert_eq!(r, [Coincident]);
        is(&f.unwrap(), DVec3::X, v(10., 0., 0.));
        // Square to it, where it starts.
        let f = with(&[(l.clone(), Some(Perpendicular))], 0., 0., false).1.unwrap();
        is(&f, DVec3::Y, v(10., -15., 30.));
        // With an end of it picked: square to it there, with no more asked.
        for refs in [[l.clone(), end.clone()], [end.clone(), l.clone()]] {
            let (r, f) = auto(&refs);
            assert!(r.contains(&Perpendicular) && r.contains(&Coincident));
            let f = f.unwrap();
            is(&f, DVec3::Y, v(0., 15., 0.));
            assert!(f.origin.distance(v(10., 15., 30.)) < 1e-9);
        }
        // The line and the cylinder: along the one, tangent to the other.
        let (r, f) = auto(&[l.clone(), cyl.clone()]);
        assert_eq!(r, [Coincident, Tangent]);
        is(&f.unwrap(), DVec3::X, v(10., 0., 0.));
        // Through the line on the axis side, it would cut the cylinder.
        assert!(auto(&[line(v(5., 0., 30.), v(5., 9., 30.), None), cyl]).1.is_err());
    }

    #[test]
    fn from_planes() {
        let (front, top) = (PlaneGeo::Plane(StdPlane::Front.frame()), PlaneGeo::Plane(StdPlane::Top.frame()));
        let (r, f) = auto(&[front.clone()]);
        assert_eq!(r, [Distance]);
        assert_eq!(f.unwrap(), StdPlane::Front.frame().offset(10.0));
        is(&with(&[(front.clone(), None)], 10.0, 0.0, true).1.unwrap(), DVec3::Z, v(0., 0., -10.));
        // Through a point, parallel: as the plane lies.
        let (r, f) = auto(&[PlaneGeo::Point(v(3., 4., 7.)), front.clone()]);
        assert_eq!(r, [Coincident, Parallel]);
        assert_eq!(f.unwrap(), StdPlane::Front.frame().offset(7.0));
        // Halfway between two, parallel or not.
        let far = PlaneGeo::Plane(StdPlane::Front.frame().offset(20.0));
        assert_eq!(auto(&[front.clone(), far]), (vec![Mid, Mid], Ok(StdPlane::Front.frame().offset(10.0))));
        let f = auto(&[front.clone(), top.clone()]).1.unwrap();
        let g = with(&[(front.clone(), None), (top.clone(), None)], 0., 0., true).1.unwrap();
        is(&f, StdPlane::Front.frame().normal() - StdPlane::Top.frame().normal(), DVec3::ZERO);
        assert!(f.normal().dot(g.normal()).abs() < 1e-9);
        // Turned about an edge that lies in it.
        let edge = line(DVec3::ZERO, v(20., 0., 0.), None);
        let f = with(&[(front.clone(), Some(Angle)), (edge.clone(), None)], 0., 30., false).1.unwrap();
        is(&f, f.normal(), v(20., 0., 0.));
        assert!((f.normal().dot(DVec3::Z) - 30f64.to_radians().cos()).abs() < 1e-9);
        let g = with(&[(front.clone(), Some(Angle)), (edge.clone(), None)], 0., 30., true).1.unwrap();
        assert!((f.normal().dot(g.normal()) - 60f64.to_radians().cos()).abs() < 1e-9);
        // Square to it through an edge; nothing to turn about; one half of a pair.
        is(&auto(&[edge, front.clone()]).1.unwrap(), DVec3::Y, DVec3::ZERO);
        assert!(with(&[(front.clone(), Some(Angle))], 0., 30., false).1.is_err());
        assert!(with(&[(front.clone(), Some(Parallel))], 0., 30., false).1.is_err());
        // Square to two planes, through a point.
        let (r, f) = auto(&[front, top, PlaneGeo::Point(v(5., 6., 7.))]);
        assert_eq!(r, [Perpendicular, Perpendicular, Coincident]);
        is(&f.unwrap(), DVec3::X, v(5., 0., 0.));
    }

    #[test]
    fn on_a_cylinder() {
        let cyl = PlaneGeo::Round { at: v(5., 0., 0.), axis: DVec3::Z, radius: Some(4.0) };
        let right = PlaneGeo::Plane(StdPlane::Right.frame());
        // Tangent and parallel to a plane, on either side.
        for (other, x) in [(false, 9.0), (true, 1.0)] {
            let f = with(&[(cyl.clone(), None), (right.clone(), Some(Parallel))], 0., 0., other).1.unwrap();
            is(&f, DVec3::X, v(x, 0., 0.));
        }
        // Tangent and square to it.
        is(&auto(&[cyl.clone(), right.clone()]).1.unwrap(), DVec3::Y, v(0., 4., 0.));
        // Through a point beside it, one way or the other; on it; inside it.
        for other in [false, true] {
            let f = with(&[(cyl.clone(), None), (PlaneGeo::Point(v(13., 0., 3.)), None)], 0., 0., other).1.unwrap();
            is(&f, f.normal(), v(13., 0., 3.));
            assert!(((v(5., 0., 0.) - f.origin).dot(f.normal()).abs() - 4.0).abs() < 1e-9 && f.normal().z.abs() < 1e-9);
        }
        is(&auto(&[cyl.clone(), PlaneGeo::Point(v(5., 4., 3.))]).1.unwrap(), DVec3::Y, v(0., 4., 0.));
        assert!(auto(&[cyl.clone(), PlaneGeo::Point(v(6., 0., 3.))]).1.is_err());
        // Tangent to two of them.
        let small = PlaneGeo::Round { at: v(25., 0., 0.), axis: DVec3::Z, radius: Some(2.0) };
        let f = auto(&[cyl.clone(), small]).1.unwrap();
        for (c, r) in [(5.0, 4.0), (25.0, 2.0)] {
            assert!(((v(c, 0., 0.) - f.origin).dot(f.normal()).abs() - r).abs() < 1e-9);
        }
        // At an angle to a plane, about its axis or tangent to it.
        let f = with(&[(right.clone(), Some(Angle)), (cyl.clone(), Some(Coincident))], 0., 30., false).1.unwrap();
        is(&f, f.normal(), v(5., 0., 9.));
        let f = with(&[(right, Some(Angle)), (cyl.clone(), None)], 0., 30., false).1.unwrap();
        assert!(((v(5., 0., 0.) - f.origin).dot(f.normal()).abs() - 4.0).abs() < 1e-9);
        // Not on its own, nor to a cone.
        assert!(auto(&[cyl]).1.is_err());
        assert!(auto(&[PlaneGeo::Round { at: DVec3::ZERO, axis: DVec3::Z, radius: None }, PlaneGeo::Point(v(9., 0., 0.))]).1.is_err());
    }

    #[test]
    fn through_points_lines_and_curves() {
        let p = |x, y, z| PlaneGeo::Point(v(x, y, z));
        is(&auto(&[p(0., 0., 5.), p(10., 0., 5.), p(0., 10., 5.)]).1.unwrap(), DVec3::Z, v(9., 9., 5.));
        assert!(auto(&[p(0., 0., 0.), p(1., 0., 0.), p(2., 0., 0.)]).1.is_err());
        assert!(auto(&[p(0., 0., 0.), p(1., 0., 0.)]).1.is_err());
        let (a, b) = (line(DVec3::ZERO, v(5., 0., 0.), None), line(v(0., 3., 0.), v(5., 3., 0.), None));
        is(&auto(&[a.clone(), b]).1.unwrap(), DVec3::Z, DVec3::ZERO);
        is(&auto(&[a.clone(), p(0., 0., 8.)]).1.unwrap(), DVec3::Y, DVec3::ZERO);
        // Lines that pass each other have no plane.
        assert!(auto(&[a.clone(), line(v(0., 0., 5.), v(0., 5., 5.), None)]).1.is_err());
        // A point on the line, both kept on the plane: not enough.
        assert!(with(&[(a, Some(Coincident)), (p(5., 0., 0.), None)], 0., 0., false).1.is_err());
        // A round edge: its plane; at a point on it, square to it.
        let ring: Vec<DVec3> = (0..=24).map(|i| (i as f64 / 24.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| v(6. * c, 6. * s, 2.)).collect();
        let ring = PlaneGeo::edge(&ring).unwrap();
        assert!(matches!(ring, PlaneGeo::Circle { radius, .. } if (radius - 6.0).abs() < 1e-9));
        is(&auto(&[ring.clone()]).1.unwrap(), DVec3::Z, v(0., 0., 2.));
        is(&auto(&[ring.clone(), p(0., 6., 2.)]).1.unwrap(), DVec3::X, DVec3::ZERO);
        is(&auto(&[ring, p(0., 1., 9.)]).1.unwrap(), DVec3::Z, v(0., 0., 9.));
        // A curve: at its start, its other end, or the end a point is at.
        let c = PlaneGeo::Curve([(DVec3::ZERO, DVec3::X), (v(9., 9., 0.), DVec3::Y)]);
        is(&auto(&[c.clone()]).1.unwrap(), DVec3::X, DVec3::ZERO);
        is(&with(&[(c.clone(), None)], 0., 0., true).1.unwrap(), DVec3::Y, v(0., 9., 0.));
        is(&auto(&[c, p(9., 9., 0.)]).1.unwrap(), DVec3::Y, v(0., 9., 0.));
    }
}
