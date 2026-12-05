//! Sketch shapes drawn by clicking a fixed number of points. The same code
//! builds the real geometry and the preview.

use glam::DVec2;

use crate::sketch::{Constraint, EntityId, EntityKind, PointId, Sketch};
use crate::sketch_ops::settle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    MidpointLine,
    Rect3Corner,
    Rect3Center,
    Parallelogram,
    PerimeterCircle,
    Arc3,
    SlotCenter,
    SlotArc3,
    SlotArc,
    Polygon,
    Ellipse,
}

/// A click: position, and the existing point it snapped to.
pub type Click = (DVec2, Option<PointId>);

impl Shape {
    pub fn clicks(self) -> usize {
        match self {
            Shape::MidpointLine | Shape::Polygon => 2,
            Shape::SlotArc3 | Shape::SlotArc => 4,
            _ => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shape::MidpointLine => "Midpoint Line",
            Shape::Rect3Corner => "3 Point Corner Rectangle",
            Shape::Rect3Center => "3 Point Center Rectangle",
            Shape::Parallelogram => "Parallelogram",
            Shape::PerimeterCircle => "Perimeter Circle",
            Shape::Arc3 => "3 Point Arc",
            Shape::SlotCenter => "Centerpoint Straight Slot",
            Shape::SlotArc3 => "3 Point Arc Slot",
            Shape::SlotArc => "Centerpoint Arc Slot",
            Shape::Polygon => "Polygon",
            Shape::Ellipse => "Ellipse",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Shape::MidpointLine => "Click the midpoint, then an end.",
            Shape::Rect3Corner => "Click two corners of one side, then the width.",
            Shape::Rect3Center => "Click the center, the middle of a side, then a corner.",
            Shape::Parallelogram => "Click three corners.",
            Shape::PerimeterCircle => "Click three points on the circle.",
            Shape::Arc3 => "Click the start, the end, then a point on the arc.",
            Shape::SlotCenter => "Click the center, an end center, then the width.",
            Shape::SlotArc3 => "Click the start, the end, a point on the arc, then the width.",
            Shape::SlotArc => "Click the arc center, the start, the end, then the width.",
            Shape::Ellipse => "Click the center, the end of one axis, then the length of the other.",
            Shape::Polygon => "Click the center, then a corner. Set the sides in the PropertyManager.",
        }
    }
}

pub fn circumcenter(a: DVec2, b: DVec2, c: DVec2) -> Option<DVec2> {
    let (ab, ac) = (b - a, c - a);
    let den = 2.0 * ab.perp_dot(ac);
    if den.abs() < 1e-9 * ab.length() * ac.length() {
        return None;
    }
    Some(a + DVec2::new(ac.y * ab.length_squared() - ab.y * ac.length_squared(), ab.x * ac.length_squared() - ac.x * ab.length_squared()) / den)
}

fn id(s: &mut Sketch, c: Click) -> PointId {
    match c.1 {
        Some(p) => p,
        None => s.add_point(c.0),
    }
}

fn quad(s: &mut Sketch, p: [PointId; 4]) -> [EntityId; 4] {
    [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4], false))
}

/// Slot along an arc around `c`, counter-clockwise from `a` to `b`.
fn arc_slot(s: &mut Sketch, c: PointId, a: PointId, b: PointId, r: f64) -> Result<(), String> {
    let (pc, pa, pb) = (s.p(c), s.p(a), s.p(b));
    let big = pa.distance(pc);
    if r >= big - 1e-6 {
        return Err("The slot is wider than its arc.".into());
    }
    let (ua, ub) = ((pa - pc).normalize_or(DVec2::X), (pb - pc).normalize_or(DVec2::X));
    let ao = s.add_point(pc + ua * (big + r));
    let ai = s.add_point(pc + ua * (big - r));
    let bo = s.add_point(pc + ub * (big + r));
    let bi = s.add_point(pc + ub * (big - r));
    let outer = s.add_entity(EntityKind::Arc { center: c, start: ao, end: bo }, false);
    let inner = s.add_entity(EntityKind::Arc { center: c, start: ai, end: bi }, false);
    let cap_b = s.add_entity(EntityKind::Arc { center: b, start: bo, end: bi }, false);
    let cap_a = s.add_entity(EntityKind::Arc { center: a, start: ai, end: ao }, false);
    s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, true);
    for (x, y) in [(outer, cap_b), (inner, cap_b), (outer, cap_a), (inner, cap_a)] {
        s.add_constraint(Constraint::Tangent(x, y), DVec2::ZERO);
    }
    Ok(())
}

/// Build a shape from its clicks.
pub fn build(s: &mut Sketch, shape: Shape, c: &[Click], sides: u32) -> Result<(), String> {
    build_with(s, shape, c, sides, true)
}

/// The same; a polygon `inscribed` in its circle (the click is a corner) or
/// circumscribed about it (the click is the middle of a side), as SolidWorks
/// offers.
pub fn build_with(s: &mut Sketch, shape: Shape, c: &[Click], sides: u32, inscribed: bool) -> Result<(), String> {
    if c.len() < shape.clicks() {
        return Err("More points are needed.".into());
    }
    let first = s.constraints.len();
    let flat = || "The points are in line or coincide.".to_string();
    match shape {
        Shape::MidpointLine => {
            if c[0].0.distance(c[1].0) < 1e-6 {
                return Err(flat());
            }
            let (m, b) = (id(s, c[0]), id(s, c[1]));
            let a = s.add_point(c[0].0 * 2.0 - c[1].0);
            let l = s.add_line(a, b, false);
            s.add_constraint(Constraint::Midpoint(m, l), DVec2::ZERO);
            s.add_entity(EntityKind::Point { p: m }, true);
        }
        Shape::Rect3Corner => {
            let u = (c[1].0 - c[0].0).try_normalize().ok_or_else(flat)?;
            let h = u.perp() * u.perp().dot(c[2].0 - c[1].0);
            if h.length() < 1e-6 {
                return Err(flat());
            }
            let p = [id(s, c[0]), id(s, c[1]), s.add_point(c[1].0 + h), s.add_point(c[0].0 + h)];
            let l = quad(s, p);
            s.add_constraint(Constraint::Perpendicular(l[0], l[1]), DVec2::ZERO);
            s.add_constraint(Constraint::Parallel(l[0], l[2]), DVec2::ZERO);
            s.add_constraint(Constraint::Parallel(l[1], l[3]), DVec2::ZERO);
        }
        Shape::Rect3Center => {
            let u = c[1].0 - c[0].0;
            let n = u.try_normalize().ok_or_else(flat)?.perp();
            let v = n * n.dot(c[2].0 - c[1].0);
            if v.length() < 1e-6 {
                return Err(flat());
            }
            let o = c[0].0;
            let mid = id(s, c[0]);
            let p = [o + u + v, o - u + v, o - u - v, o + u - v].map(|q| s.add_point(q));
            let l = quad(s, p);
            s.add_constraint(Constraint::Perpendicular(l[0], l[1]), DVec2::ZERO);
            s.add_constraint(Constraint::Parallel(l[0], l[2]), DVec2::ZERO);
            s.add_constraint(Constraint::Parallel(l[1], l[3]), DVec2::ZERO);
            let d = s.add_line(p[0], p[2], true);
            s.add_line(p[1], p[3], true);
            s.add_constraint(Constraint::Midpoint(mid, d), DVec2::ZERO);
            s.add_entity(EntityKind::Point { p: mid }, true);
        }
        Shape::Parallelogram => {
            if (c[1].0 - c[0].0).perp_dot(c[2].0 - c[1].0).abs() < 1e-9 {
                return Err(flat());
            }
            let p = [id(s, c[0]), id(s, c[1]), id(s, c[2]), s.add_point(c[0].0 + c[2].0 - c[1].0)];
            let l = quad(s, p);
            s.add_constraint(Constraint::Parallel(l[0], l[2]), DVec2::ZERO);
            s.add_constraint(Constraint::Parallel(l[1], l[3]), DVec2::ZERO);
        }
        Shape::PerimeterCircle => {
            let o = circumcenter(c[0].0, c[1].0, c[2].0).ok_or_else(flat)?;
            let center = s.add_point(o);
            let e = s.add_entity(EntityKind::Circle { center, radius: o.distance(c[0].0) }, false);
            for p in c.iter().filter_map(|x| x.1) {
                s.add_constraint(Constraint::PointOnCircle(p, e), DVec2::ZERO);
            }
        }
        Shape::Arc3 => {
            let (a, b, m) = (c[0].0, c[1].0, c[2].0);
            let o = circumcenter(a, b, m).ok_or_else(flat)?;
            let (pa, pb) = (id(s, c[0]), id(s, c[1]));
            let center = s.add_point(o);
            let (start, end) = if (m - a).perp_dot(b - m) > 0.0 { (pa, pb) } else { (pb, pa) };
            s.add_entity(EntityKind::Arc { center, start, end }, false);
        }
        Shape::SlotCenter => {
            let r = crate::sketch::point_line_distance(c[2].0, c[0].0, c[1].0).abs();
            if r < 1e-6 || c[0].0.distance(c[1].0) < 1e-6 {
                return Err(flat());
            }
            let (m, b) = (id(s, c[0]), id(s, c[1]));
            let a = s.add_point(c[0].0 * 2.0 - c[1].0);
            s.add_slot(a, b, r);
            let axis = s.entities.len() - 1;
            s.add_constraint(Constraint::Midpoint(m, axis), DVec2::ZERO);
            s.add_entity(EntityKind::Point { p: m }, true);
        }
        Shape::SlotArc3 => {
            let (a, b, m) = (c[0].0, c[1].0, c[2].0);
            let o = circumcenter(a, b, m).ok_or_else(flat)?;
            let r = (c[3].0.distance(o) - a.distance(o)).abs();
            if r < 1e-6 {
                return Err(flat());
            }
            let (pa, pb) = (id(s, c[0]), id(s, c[1]));
            let center = s.add_point(o);
            let (from, to) = if (m - a).perp_dot(b - m) > 0.0 { (pa, pb) } else { (pb, pa) };
            arc_slot(s, center, from, to, r)?;
        }
        Shape::SlotArc => {
            let (o, a) = (c[0].0, c[1].0);
            let big = a.distance(o);
            let r = (c[3].0.distance(o) - big).abs();
            let ub = (c[2].0 - o).try_normalize().ok_or_else(flat)?;
            if r < 1e-6 || big < 1e-6 || ub.distance((a - o) / big) < 1e-6 {
                return Err(flat());
            }
            let (pc, pa) = (id(s, c[0]), id(s, c[1]));
            let pb = s.add_point(o + ub * big);
            let (from, to) = if (a - o).perp_dot(ub) > 0.0 { (pa, pb) } else { (pb, pa) };
            arc_slot(s, pc, from, to, r)?;
        }
        Shape::Ellipse => {
            let u = c[1].0 - c[0].0;
            let n = u.try_normalize().ok_or_else(flat)?.perp();
            let h = n.dot(c[2].0 - c[0].0).abs();
            if h < 1e-6 {
                return Err(flat());
            }
            let (center, a) = (id(s, c[0]), id(s, c[1]));
            let b = s.add_point(c[0].0 + n * h);
            s.add_entity(EntityKind::Ellipse { center, a, b }, false);
        }
        Shape::Polygon => {
            let n = sides.clamp(3, 100) as usize;
            let v = c[1].0 - c[0].0;
            if v.length() < 1e-6 {
                return Err(flat());
            }
            let center = id(s, c[0]);
            let step = std::f64::consts::TAU / n as f64;
            if !inscribed {
                // The click is the middle of a side: corners half a step
                // round from it, farther out; the circle touches the sides.
                let corner = DVec2::from_angle(-step / 2.0).rotate(v) / (step / 2.0).cos();
                let p: Vec<PointId> = (0..n).map(|i| s.add_point(c[0].0 + DVec2::from_angle(step * i as f64).rotate(corner))).collect();
                let l: Vec<EntityId> = (0..n).map(|i| s.add_line(p[i], p[(i + 1) % n], false)).collect();
                let circle = s.add_entity(EntityKind::Circle { center, radius: v.length() }, true);
                for e in &l {
                    s.add_constraint(Constraint::Tangent(*e, circle), DVec2::ZERO);
                }
                for e in &l[1..] {
                    s.add_constraint(Constraint::Equal(l[0], *e), DVec2::ZERO);
                }
                settle(s, first);
                return Ok(());
            }
            let mut p = vec![id(s, c[1])];
            for i in 1..n {
                p.push(s.add_point(c[0].0 + DVec2::from_angle(step * i as f64).rotate(v)));
            }
            let l: Vec<EntityId> = (0..n).map(|i| s.add_line(p[i], p[(i + 1) % n], false)).collect();
            let circle = s.add_entity(EntityKind::Circle { center, radius: v.length() }, true);
            for q in p {
                s.add_constraint(Constraint::PointOnCircle(q, circle), DVec2::ZERO);
            }
            for e in &l[1..] {
                s.add_constraint(Constraint::Equal(l[0], *e), DVec2::ZERO);
            }
        }
    }
    settle(s, first);
    Ok(())
}

#[cfg(test)]
mod polygon_kinds {
    use super::*;

    #[test]
    fn circumscribed_sides_touch_the_circle() {
        let mut s = Sketch::new();
        build_with(&mut s, Shape::Polygon, &[(DVec2::ZERO, None), (DVec2::new(10., 0.), None)], 6, false).unwrap();
        assert!(s.solve());
        // The middle of each side lies 10 from the center; the corners farther.
        let lines: Vec<(DVec2, DVec2)> = s.live_entities().filter(|(_, e)| !e.construction).filter_map(|(i, _)| s.line_points(i)).map(|(a, b)| (s.p(a), s.p(b))).collect();
        assert_eq!(lines.len(), 6);
        for (a, b) in lines {
            assert!((((a + b) / 2.).length() - 10.).abs() < 1e-6);
            assert!((a.length() - 10. / (std::f64::consts::PI / 6.).cos()).abs() < 1e-6);
        }
    }
}
