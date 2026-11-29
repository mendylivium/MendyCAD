//! Whole-sketch helpers: Fully Define, Repair, Split Entities and
//! equation-driven curves.

use glam::DVec2;

use crate::equation::{Value, eval};
use crate::sketch::{Constraint, DefinitionState, DistOrient, EntityId, EntityKind, ORIGIN, PointId, Sketch};

/// Add relations and dimensions until nothing can move. Returns how many.
pub fn fully_define(s: &mut Sketch) -> usize {
    s.solve();
    let mut added = 0;
    // Simple relations first, then sizes, then positions from the origin.
    let mut todo: Vec<(Constraint, DVec2)> = vec![];
    let free = |s: &Sketch, p: PointId| !s.points[p].fixed && !s.points[p].deleted;
    let ids: Vec<EntityId> = s.live_entities().filter(|(_, e)| e.reference.is_none() && e.converted.is_none()).map(|(i, _)| i).collect();
    for &e in &ids {
        if let Some(d) = s.line_dir(e) {
            let l = d.length().max(1e-9);
            if d.y.abs() < 1e-4 * l {
                todo.push((Constraint::Horizontal(e), DVec2::ZERO));
            } else if d.x.abs() < 1e-4 * l {
                todo.push((Constraint::Vertical(e), DVec2::ZERO));
            }
        }
    }
    for &e in &ids {
        match s.entities[e].kind {
            EntityKind::Circle { center, radius } => todo.push((Constraint::Diameter { e, value: radius * 2.0 }, s.p(center) + DVec2::splat(radius * 1.3))),
            EntityKind::Arc { center, .. } => {
                let r = s.radius(e).unwrap_or(0.0);
                todo.push((Constraint::Radius { e, value: r }, s.p(center) + DVec2::splat(r * 1.3)));
            }
            EntityKind::Line { a, b } => {
                let d = s.p(b) - s.p(a);
                let at = (s.p(a) + s.p(b)) * 0.5 + d.perp().normalize_or(DVec2::Y) * 8.0;
                todo.push((Constraint::Distance { a, b, value: d.length(), orient: DistOrient::Aligned }, at));
            }
            _ => {}
        }
    }
    for p in 1..s.points.len() {
        if free(s, p) {
            let q = s.p(p);
            todo.push((Constraint::Distance { a: ORIGIN, b: p, value: q.x.abs(), orient: DistOrient::Horizontal }, DVec2::new(q.x * 0.5, q.y - 8.0)));
            todo.push((Constraint::Distance { a: ORIGIN, b: p, value: q.y.abs(), orient: DistOrient::Vertical }, DVec2::new(q.x + 8.0, q.y * 0.5)));
        }
    }
    for (mut c, label) in todo {
        if s.report.dof == 0 || s.state() == DefinitionState::OverDefined {
            break;
        }
        // Zero distances are better said as a relation.
        if let Constraint::Distance { b, value, orient, .. } = c {
            if value < 1e-6 && orient == DistOrient::Horizontal {
                c = Constraint::VerticalPoints(ORIGIN, b);
            } else if value < 1e-6 && orient == DistOrient::Vertical {
                c = Constraint::HorizontalPoints(ORIGIN, b);
            }
        }
        let before = s.clone();
        s.add_constraint(c, label);
        s.solve();
        if s.state() == DefinitionState::OverDefined || s.report.dof >= before.report.dof {
            *s = before;
        } else {
            added += 1;
        }
    }
    added
}

/// Loose ends of the profile, and pairs of them that nearly meet.
pub fn open_ends(s: &Sketch) -> (Vec<DVec2>, Vec<(PointId, PointId)>) {
    let mut ends: Vec<PointId> = vec![];
    for (i, e) in s.live_entities().filter(|(_, e)| !e.construction) {
        match e.kind {
            EntityKind::Line { a, b } | EntityKind::Arc { start: a, end: b, .. } => ends.extend([a, b]),
            EntityKind::Spline { .. } => {
                if let Some(d) = s.spline(i).filter(|d| !d.closed && d.points.len() >= 2) {
                    ends.extend([d.points[0], d.points[d.points.len() - 1]]);
                }
            }
            _ => {}
        }
    }
    let meets = |p: PointId| ends.iter().filter(|q| s.p(**q).distance(s.p(p)) < 1e-6).count();
    let loose: Vec<PointId> = ends.iter().copied().filter(|p| meets(*p) == 1).collect();
    let mut pairs = vec![];
    for (i, a) in loose.iter().enumerate() {
        for b in &loose[i + 1..] {
            if s.p(*a).distance(s.p(*b)) < 0.5 {
                pairs.push((*a, *b));
            }
        }
    }
    (loose.iter().map(|p| s.p(*p)).collect(), pairs)
}

/// Divide a line or arc in two at `q`.
pub fn split_entity(s: &mut Sketch, e: EntityId, q: DVec2) -> Result<(), String> {
    if s.entities[e].converted.is_some() || s.entities[e].reference.is_some() {
        return Err("Converted entities cannot be split.".into());
    }
    let construction = s.entities[e].construction;
    match s.entities[e].kind {
        EntityKind::Line { a, b } => {
            let (pa, pb) = (s.p(a), s.p(b));
            let d = pb - pa;
            let t = (q - pa).dot(d) / d.length_squared().max(1e-18);
            if !(0.001..=0.999).contains(&t) {
                return Err("Click between the ends of the line.".into());
            }
            let m = s.add_point(pa + d * t);
            s.entities[e].kind = EntityKind::Line { a, b: m };
            let n = s.add_line(m, b, construction);
            s.add_constraint(Constraint::Parallel(e, n), DVec2::ZERO);
        }
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let m = s.add_point(c + (q - c).normalize_or(DVec2::X) * s.p(start).distance(c));
            s.entities[e].kind = EntityKind::Arc { center, start, end: m };
            s.add_entity(EntityKind::Arc { center, start: m, end }, construction);
        }
        _ => return Err("Only lines and arcs can be split.".into()),
    }
    s.solve();
    Ok(())
}

/// Spline following y = f(x) from `x0` to `x1`.
pub fn equation_curve(s: &mut Sketch, expr: &str, x0: f64, x1: f64, vars: &mut dyn FnMut(&str) -> Result<Value, String>) -> Result<EntityId, String> {
    if (x1 - x0).abs() < 1e-9 {
        return Err("The start and the end are the same.".into());
    }
    const N: usize = 32;
    let mut pts = vec![];
    for i in 0..=N {
        let x = x0 + (x1 - x0) * i as f64 / N as f64;
        let y = eval(expr, &mut |n: &str| if n.eq_ignore_ascii_case("x") { Ok(Value::Num(x)) } else { vars(n) })?.num()?;
        pts.push(DVec2::new(x, y));
    }
    let ids = pts.into_iter().map(|p| s.add_point(p)).collect();
    let e = s.add_spline(ids, false, false);
    s.solve();
    Ok(e)
}
