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
    PartialEllipse,
    Parabola,
    Conic,
    /// A line with a step put into it.
    JogLine,
}

/// A click: position, and the existing point it snapped to.
pub type Click = (DVec2, Option<PointId>);

impl Shape {
    pub fn clicks(self) -> usize {
        match self {
            Shape::MidpointLine | Shape::Polygon | Shape::JogLine => 2,
            Shape::SlotArc3 | Shape::SlotArc | Shape::PartialEllipse | Shape::Parabola | Shape::Conic => 4,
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
            Shape::PartialEllipse => "Partial Ellipse",
            Shape::Parabola => "Parabola",
            Shape::Conic => "Conic",
            Shape::JogLine => "Jog Line",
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
            Shape::PartialEllipse => "Click the center, the end of one axis, the start of the curve, then its end (counterclockwise).",
            Shape::Parabola => "Click the focus, the apex, then where the curve starts and ends.",
            Shape::Conic => "Click the start, the end, the top vertex where the tangents meet, then a point the curve goes through (its shoulder).",
            Shape::JogLine => "Click on a line where the jog begins, then its opposite corner.",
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

/// A curve given by a formula, as a spline through points of it, with the
/// curve's own tangents. `ends`: clicks it begins and ends at.
pub fn curve(s: &mut Sketch, from: f64, to: f64, spans: usize, ends: [Option<Click>; 2], mut at: impl FnMut(f64) -> DVec2) -> EntityId {
    let t = |i: usize| from + (to - from) * i as f64 / spans as f64;
    let step = (to - from) * 1e-5;
    let p: Vec<DVec2> = (0..=spans).map(|i| at(t(i))).collect();
    let pts: Vec<PointId> = (0..=spans)
        .map(|i| match (i, ends) {
            (0, [Some(c), _]) if c.0.distance(p[0]) < 1e-6 => id(s, c),
            (i, [_, Some(c)]) if i == spans && c.0.distance(p[spans]) < 1e-6 => id(s, c),
            _ => s.add_point(p[i]),
        })
        .collect();
    let e = s.add_spline(pts, false, false);
    // The way the curve goes at each. (At its ends measured inward: a formula
    // may have no value beyond them.)
    let ways: Vec<Option<DVec2>> = (0..=spans)
        .map(|i| {
            let (a, b) = if i == 0 { (0.0, 1.0) } else if i == spans { (-1.0, 0.0) } else { (-1.0, 1.0) };
            (at(t(i) + b * step) - at(t(i) + a * step)).try_normalize()
        })
        .collect();
    if let EntityKind::Spline { id } = s.entities[e].kind {
        s.splines[id].handles = ways;
    }
    e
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
        Shape::PartialEllipse => {
            let u = c[1].0 - c[0].0;
            let (x, a) = (u.try_normalize().ok_or_else(flat)?, u.length());
            let y = x.perp();
            let p = DVec2::new((c[2].0 - c[0].0).dot(x), (c[2].0 - c[0].0).dot(y));
            // The other axis so that the curve goes through the third click.
            let k = 1.0 - (p.x / a).powi(2);
            if k <= 1e-9 || p.y.abs() < 1e-6 {
                return Err("The curve cannot start past the end of its axis. Click nearer the center.".into());
            }
            let b = p.y.abs() / k.sqrt();
            let from = (p.y / b).atan2(p.x / a);
            let q = DVec2::new((c[3].0 - c[0].0).dot(x) / a, (c[3].0 - c[0].0).dot(y) / b);
            let mut to = q.y.atan2(q.x);
            while to <= from + 1e-6 {
                to += std::f64::consts::TAU;
            }
            let center = id(s, c[0]);
            s.add_entity(EntityKind::Point { p: center }, true);
            let spans = ((to - from) / 0.2).ceil().max(3.0) as usize;
            curve(s, from, to, spans, [Some(c[2]), None], |t| c[0].0 + x * (a * t.cos()) + y * (b * t.sin()));
        }
        Shape::Parabola => {
            let axis = c[0].0 - c[1].0;
            let (f, y) = (axis.length(), axis.try_normalize().ok_or_else(flat)?);
            let x = -y.perp();
            let (from, to) = ((c[2].0 - c[1].0).dot(x), (c[3].0 - c[1].0).dot(x));
            if (from - to).abs() < 1e-6 {
                return Err(flat());
            }
            let focus = id(s, c[0]);
            s.add_entity(EntityKind::Point { p: focus }, true);
            let spans = ((to - from).abs() / f / 0.6).ceil().clamp(4.0, 40.0) as usize;
            curve(s, from, to, spans, [None, None], |t| c[1].0 + x * t + y * (t * t / (4.0 * f)));
        }
        Shape::Conic => {
            let (a, b, top) = (c[0].0, c[1].0, c[2].0);
            let mid = (a + b) / 2.0;
            let up = top - mid;
            if (b - a).perp_dot(top - a).abs() < 1e-9 || up.length() < 1e-6 {
                return Err(flat());
            }
            // Rho: how far toward the top the curve comes over its middle.
            let rho = ((c[3].0 - mid).dot(up) / up.length_squared()).clamp(0.05, 0.95);
            let w = rho / (1.0 - rho);
            curve(s, 0.0, 1.0, 16, [Some(c[0]), Some(c[1])], |u| {
                let (p, q, r) = ((1.0 - u).powi(2), 2.0 * w * u * (1.0 - u), u * u);
                (a * p + top * q + b * r) / (p + q + r)
            });
        }
        Shape::JogLine => {
            let near = |e: EntityId| s.line_points(e).map(|(a, b)| {
                let (a, b) = (s.p(a), s.p(b));
                let t = ((c[0].0 - a).dot(b - a) / (b - a).length_squared().max(1e-18)).clamp(0.0, 1.0);
                (a + (b - a) * t).distance(c[0].0)
            });
            let line = s.live_entities().filter_map(|(e, _)| near(e).map(|d| (e, d))).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((e, _)) = line.filter(|l| l.1 < 1e-3 * (1.0 + (c[1].0 - c[0].0).length())) else { return Err("Start the jog on a line.".into()) };
            let (pa, pb) = s.line_points(e).ok_or("Start the jog on a line.")?;
            let (a, b) = (s.p(pa), s.p(pb));
            let u = (b - a).normalize_or(DVec2::X);
            let mut at = [(c[0].0 - a).dot(u), (c[1].0 - a).dot(u)];
            at.sort_by(f64::total_cmp);
            let h = u.perp() * u.perp().dot(c[1].0 - c[0].0);
            if h.length() < 1e-6 || at[1] - at[0] < 1e-6 || at[0] < -1e-6 || at[1] > a.distance(b) + 1e-6 {
                return Err("The jog must lie along the line, and stand off from it.".into());
            }
            let construction = s.entities[e].construction;
            s.delete_entity(e);
            let q = [a + u * at[0], a + u * at[0] + h, a + u * at[1] + h, a + u * at[1]].map(|p| s.add_point(p));
            let chain = [pa, q[0], q[1], q[2], q[3], pb];
            let l: Vec<EntityId> = chain.windows(2).filter(|w| s.p(w[0]).distance(s.p(w[1])) > 1e-9).map(|w| (w[0], w[1])).collect::<Vec<_>>().into_iter().map(|w| s.add_line(w.0, w.1, construction)).collect();
            // As a jogged line stays: its parts parallel, the steps square.
            if l.len() == 5 {
                s.add_constraint(Constraint::Collinear(l[0], l[4]), DVec2::ZERO);
                s.add_constraint(Constraint::Parallel(l[0], l[2]), DVec2::ZERO);
                s.add_constraint(Constraint::Perpendicular(l[0], l[1]), DVec2::ZERO);
                s.add_constraint(Constraint::Perpendicular(l[0], l[3]), DVec2::ZERO);
            }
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

#[cfg(test)]
mod curve_tests {
    use super::*;

    fn drawn(shape: Shape, c: &[(f64, f64)]) -> (Sketch, Vec<DVec2>) {
        let mut s = Sketch::new();
        let clicks: Vec<Click> = c.iter().map(|p| (DVec2::new(p.0, p.1), None)).collect();
        build(&mut s, shape, &clicks, 6).unwrap();
        let e = s.live_entities().find(|(_, e)| matches!(e.kind, EntityKind::Spline { .. })).unwrap().0;
        let p = s.spline_samples(e);
        (s, p)
    }

    #[test]
    fn partial_ellipse_parabola_and_conic() {
        // Axes 20 and 10, from 60 degrees round to the far end.
        let start = (10.0, 10.0 * 3f64.sqrt() / 2.0);
        let (_, p) = drawn(Shape::PartialEllipse, &[(0., 0.), (20., 0.), start, (-20., 0.)]);
        assert!(p.iter().all(|q| ((q.x / 20.0).powi(2) + (q.y / 10.0).powi(2) - 1.0).abs() < 3e-4), "{p:?}");
        assert!(p[0].distance(DVec2::new(start.0, start.1)) < 1e-9 && p[p.len() - 1].distance(DVec2::new(-20., 0.)) < 1e-9);
        // y = x^2 / 20 from -15 to 30.
        let (_, p) = drawn(Shape::Parabola, &[(0., 5.), (0., 0.), (-15., 3.), (30., 80.)]);
        assert!(p.iter().all(|q| (q.y - q.x * q.x / 20.0).abs() < 2e-3), "{p:?}");
        assert!((p[0].x + 15.0).abs() < 1e-9 && (p[p.len() - 1].x - 30.0).abs() < 1e-9);
        // Rho √2 - 1 between square tangents is a quarter of a circle.
        let k = 1.0 - (2f64.sqrt() - 1.0);
        let shoulder = (5.0 + 5.0 * (1.0 - k), 5.0 + 5.0 * (1.0 - k));
        let (_, p) = drawn(Shape::Conic, &[(10., 0.), (0., 10.), (10., 10.), shoulder]);
        assert!(p.iter().all(|q| (q.length() - 10.0).abs() < 2e-3), "{p:?}");
    }

    #[test]
    fn jog_line() {
        let mut s = Sketch::new();
        let (a, b) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(100., 0.)));
        s.add_line(a, b, false);
        build(&mut s, Shape::JogLine, &[(DVec2::new(30., 0.), None), (DVec2::new(60., 20.), None)], 6).unwrap();
        let long: f64 = s.live_entities().filter_map(|(e, _)| s.line_points(e)).map(|(a, b)| s.p(a).distance(s.p(b))).sum();
        assert_eq!(s.live_entities().filter(|e| matches!(e.1.kind, EntityKind::Line { .. })).count(), 5);
        assert!((long - 140.0).abs() < 1e-6, "{long}");
        assert!(build(&mut s, Shape::JogLine, &[(DVec2::new(30., 50.), None), (DVec2::new(60., 70.), None)], 6).is_err());
    }

    #[test]
    fn equations_in_radians() {
        use crate::define::equation_curve_with;
        let mut none = |n: &str| -> Result<crate::equation::Value, String> { Err(format!("{n}?")) };
        let points = |s: &Sketch| { let e = s.live_entities().next().unwrap().0; s.spline_samples(e) };
        // One wave of a sine 5 high.
        let mut s = Sketch::new();
        equation_curve_with(&mut s, None, "5*sin(x)", 0.0, std::f64::consts::TAU, true, &mut none).unwrap();
        assert!(points(&s).iter().all(|q| (q.y - 5.0 * q.x.sin()).abs() < 1e-2));
        // A spiral, x and y by t; and the root of x from its very start.
        let mut s = Sketch::new();
        equation_curve_with(&mut s, Some("2*t*cos(t)"), "2*t*sin(t)", 1.0, 12.0, true, &mut none).unwrap();
        assert!(points(&s).iter().all(|q| { let t = q.length() / 2.0; (q.y.atan2(q.x) - t).sin().abs() < 2e-3 }));
        let mut s = Sketch::new();
        equation_curve_with(&mut s, None, "sqrt(x)", 0.01, 4.0, true, &mut none).unwrap();
        assert!(points(&s).iter().all(|q| (q.y - q.x.sqrt()).abs() < 2e-2));
        assert!(equation_curve_with(&mut s, None, "1/x", -1.0, 1.0, true, &mut none).is_err());
    }

    #[test]
    fn segments() {
        use crate::define::segment;
        let base = |k: usize| {
            let mut s = Sketch::new();
            let (o, a, b) = (s.add_point(DVec2::new(5., 0.)), s.add_point(DVec2::new(15., 0.)), s.add_point(DVec2::new(5., 10.)));
            let e = match k {
                0 => s.add_line(a, b, false),
                1 => s.add_entity(EntityKind::Arc { center: o, start: a, end: b }, false),
                _ => s.add_entity(EntityKind::Circle { center: o, radius: 10. }, false),
            };
            (s, e)
        };
        let count = |s: &Sketch, f: fn(&EntityKind) -> bool| s.live_entities().filter(|x| f(&x.1.kind)).count();
        for k in 0..3 {
            let (mut s, e) = base(k);
            segment(&mut s, e, 4, false).unwrap();
            assert_eq!(count(&s, |k| matches!(k, EntityKind::Point { .. })), if k == 2 { 4 } else { 3 });
            let (mut s, e) = base(k);
            segment(&mut s, e, 4, true).unwrap();
            assert_eq!(count(&s, |k| matches!(k, EntityKind::Line { .. } | EntityKind::Arc { .. })), 4);
            // All as long.
            let sizes: Vec<f64> = s.live_entities().filter_map(|(_, e)| match e.kind { EntityKind::Line { a, b } => Some(s.p(a).distance(s.p(b))), EntityKind::Arc { start, end, .. } => Some(s.p(start).distance(s.p(end))), _ => None }).collect();
            assert!(sizes.iter().all(|x| (x - sizes[0]).abs() < 1e-6), "{sizes:?}");
            assert!(segment(&mut s, e, 1, true).is_err());
        }
    }
}
