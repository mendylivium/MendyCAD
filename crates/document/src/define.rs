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

/// Segment: `n` equal parts of a line, an arc or a circle, marked by points on
/// it, or (`divide`) made into entities of their own.
pub fn segment(s: &mut Sketch, e: EntityId, n: usize, divide: bool) -> Result<(), String> {
    if !(2..=200).contains(&n) {
        return Err("Between 2 and 200 parts can be made.".into());
    }
    if s.entities[e].converted.is_some() || s.entities[e].reference.is_some() {
        return Err("Converted entities cannot be divided.".into());
    }
    let construction = s.entities[e].construction;
    let kind = s.entities[e].kind;
    // Where the parts meet; round a circle, that is as many as there are.
    let at: Vec<DVec2> = match kind {
        EntityKind::Line { a, b } => (1..n).map(|i| s.p(a).lerp(s.p(b), i as f64 / n as f64)).collect(),
        EntityKind::Arc { center, start, end } => {
            let c = s.p(center);
            let (u, v) = (s.p(start) - c, s.p(end) - c);
            let sweep = u.perp_dot(v).atan2(u.dot(v)).rem_euclid(std::f64::consts::TAU);
            (1..n).map(|i| c + DVec2::from_angle(sweep * i as f64 / n as f64).rotate(u)).collect()
        }
        EntityKind::Circle { center, radius } => (0..n).map(|i| s.p(center) + DVec2::from_angle(std::f64::consts::TAU * i as f64 / n as f64) * radius).collect(),
        _ => return Err("Select a line, an arc or a circle.".into()),
    };
    let mid: Vec<PointId> = at.into_iter().map(|p| s.add_point(p)).collect();
    if !divide {
        for p in mid {
            s.add_entity(EntityKind::Point { p }, construction);
            s.add_constraint(if matches!(kind, EntityKind::Line { .. }) { Constraint::PointOnLine(p, e) } else { Constraint::PointOnCircle(p, e) }, DVec2::ZERO);
        }
        s.solve();
        return Ok(());
    }
    let parts: Vec<EntityId> = match kind {
        EntityKind::Line { a, b } => {
            let ends: Vec<PointId> = std::iter::once(a).chain(mid).chain([b]).collect();
            s.entities[e].kind = EntityKind::Line { a, b: ends[1] };
            std::iter::once(e).chain((1..n).map(|i| s.add_line(ends[i], ends[i + 1], construction)).collect::<Vec<_>>()).collect()
        }
        EntityKind::Arc { center, start, end } => {
            let ends: Vec<PointId> = std::iter::once(start).chain(mid).chain([end]).collect();
            s.entities[e].kind = EntityKind::Arc { center, start, end: ends[1] };
            std::iter::once(e).chain((1..n).map(|i| s.add_entity(EntityKind::Arc { center, start: ends[i], end: ends[i + 1] }, construction)).collect::<Vec<_>>()).collect()
        }
        EntityKind::Circle { center, .. } => {
            s.entities[e].kind = EntityKind::Arc { center, start: mid[0], end: mid[1] };
            std::iter::once(e).chain((1..n).map(|i| s.add_entity(EntityKind::Arc { center, start: mid[i], end: mid[(i + 1) % n] }, construction)).collect::<Vec<_>>()).collect()
        }
        _ => vec![],
    };
    for p in &parts[1..] {
        // As long as the first, and lines straight on from it.
        if matches!(kind, EntityKind::Line { .. }) {
            s.add_constraint(Constraint::Parallel(e, *p), DVec2::ZERO);
            s.add_constraint(Constraint::Equal(e, *p), DVec2::ZERO);
        }
    }
    s.solve();
    Ok(())
}

/// The trigonometry of an expression taken in radians, as an Equation Driven
/// Curve has it (equations have it in degrees).
fn in_radians(e: &str) -> String {
    let c: Vec<char> = e.chars().collect();
    let mut out = String::new();
    // What each open parenthesis still needs before it is closed.
    let mut open: Vec<&str> = vec![];
    let mut i = 0;
    while i < c.len() {
        if c[i].is_alphabetic() {
            let from = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let word: String = c[from..i].iter().collect();
            let mut k = i;
            while k < c.len() && c[k] == ' ' {
                k += 1;
            }
            let call = c.get(k) == Some(&'(');
            match word.to_lowercase().as_str() {
                "sin" | "cos" | "tan" if call => {
                    out += &format!("{word}(57.29577951308232*(");
                    open.push(")");
                    i = k + 1;
                }
                "arcsin" | "asin" | "arccos" | "acos" | "atn" | "atan" | "arctan" if call => {
                    out += &format!("(0.017453292519943295*{word}(");
                    open.push(")");
                    i = k + 1;
                }
                _ => out += &word,
            }
            continue;
        }
        if c[i] == '(' {
            open.push("");
        } else if c[i] == ')' {
            out += open.pop().unwrap_or("");
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Equation Driven Curve: explicit, y = f(x), or parametric with `fx` as
/// well, x = f(t) and y = g(t); angles in radians if asked.
pub fn equation_curve_with(s: &mut Sketch, fx: Option<&str>, fy: &str, from: f64, to: f64, radians: bool, vars: &mut dyn FnMut(&str) -> Result<Value, String>) -> Result<EntityId, String> {
    if (to - from).abs() < 1e-9 {
        return Err("The start and the end are the same.".into());
    }
    let own = |e: &str| if radians { in_radians(e) } else { e.to_string() };
    let (fx, fy) = (fx.map(own), own(fy));
    let name = if fx.is_some() { "t" } else { "x" };
    let mut value = |e: &str, t: f64| eval(e, &mut |n: &str| if n.eq_ignore_ascii_case(name) { Ok(Value::Num(t)) } else { vars(n) })?.num();
    let mut at = |t: f64| -> Result<DVec2, String> {
        let p = DVec2::new(match &fx { Some(e) => value(e, t)?, None => t }, value(&fy, t)?);
        if p.is_finite() { Ok(p) } else { Err(format!("The curve has no value at {name} = {t:.4}.")) }
    };
    // Its points where it bends: a sixth of a right angle at the most from
    // one to the next, and none too far from the others.
    const FINE: usize = 1024;
    let t = |u: f64| from + (to - from) * u;
    let probe: Vec<DVec2> = (0..=FINE).map(|i| at(t(i as f64 / FINE as f64))).collect::<Result<_, _>>()?;
    let long: f64 = probe.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>().max(1e-12);
    let mut run = vec![0.0];
    for i in 0..FINE {
        let turn = |i: usize| if i == 0 || i >= FINE { 0.0 } else { (probe[i] - probe[i - 1]).angle_to(probe[i + 1] - probe[i]).abs() };
        let bend = [turn(i), turn(i + 1)].into_iter().filter(|a| a.is_finite()).sum::<f64>() / 2.0;
        run.push(run[i] + bend / 0.26 + probe[i].distance(probe[i + 1]) / long * 8.0);
    }
    let total = run[FINE];
    let spans = total.ceil().clamp(8.0, 200.0) as usize;
    // Which place of the curve is so far along that measure.
    let place = |s: f64| {
        let s = s * total;
        let i = run.partition_point(|r| *r < s).clamp(1, FINE);
        t((i as f64 - 1.0 + (s - run[i - 1]) / (run[i] - run[i - 1]).max(1e-15)) / FINE as f64)
    };
    let last = probe[FINE];
    let e = crate::shapes::curve(s, 0.0, 1.0, spans, [None, None], |u| at(if u <= 0.0 { from } else if u >= 1.0 { to } else { place(u) }).unwrap_or(last));
    s.solve();
    Ok(e)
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
