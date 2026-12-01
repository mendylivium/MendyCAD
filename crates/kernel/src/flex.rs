//! Flex: bodies that are bent, twisted, tapered or stretched.

use super::*;
use mendy_document::extra::{Extra, FlexHold, FlexKind};

/// The axis of a flex, what it reaches from and to along it, and the trim planes.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub o: DVec3,
    pub x: DVec3,
    pub z: DVec3,
    pub from: f64,
    pub to: f64,
    pub trim: [f64; 2],
    pub size: f64,
}

pub(super) fn apply(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    let Extra::Flex { bodies, kind, angle_deg, factor, distance, axis, turn_deg, trim1, trim2, shift, hold, reverse } = e else { return Ok(()) };
    let (sheets, solids): (Vec<BodyMark>, Vec<BodyMark>) = bodies.iter().copied().partition(|m| m.surface);
    // None listed: what there is.
    let mut picked = if bodies.is_empty() { (0..state.body.len()).collect() } else { extra::bodies(state, &solids)? };
    let solid = state.body.len();
    picked.extend(if bodies.is_empty() { (0..if solid == 0 { state.surf.len() } else { 0 }).collect() } else { surface::sheets(state, &sheets)? }.into_iter().map(|i: usize| i + solid));
    if picked.is_empty() {
        return Err("There is no body to flex.".into());
    }
    let parts: Vec<Solid> = { let all = state.all(); picked.iter().map(|i| all[*i].share()).collect() };
    let points: Vec<DVec3> = parts.iter().flat_map(|s| s.points_on().into_iter().map(d)).collect();
    let span = |v: DVec3| points.iter().map(|p| p.dot(v)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, h| (m.0.min(h), m.1.max(h)));
    let size = DVec3::from_array([DVec3::X, DVec3::Y, DVec3::Z].map(|v| {
        let (a, b) = span(v);
        b - a
    }));
    let mut z = match axis {
        Some(a) => resolve_axis(doc, state, a)?.1.normalize_or_zero(),
        None if size.x >= size.y && size.x >= size.z => DVec3::X,
        None if size.y >= size.z => DVec3::Y,
        None => DVec3::Z,
    };
    if z == DVec3::ZERO {
        return Err("Select an axis or an edge.".into());
    }
    if *reverse {
        z = -z;
    }
    // Up, or else to the front: what is nearest to square to it.
    let up = [DVec3::Y, DVec3::Z, DVec3::X].into_iter().find(|u| u.dot(z).abs() < 0.8).unwrap_or(DVec3::Z);
    let x0 = (up - z * up.dot(z)).normalize();
    let x = glam::DQuat::from_axis_angle(z, turn_deg.to_radians()) * x0;
    let y = z.cross(x);
    let mid = |v: DVec3| {
        let (a, b) = span(v);
        (a + b) / 2.0
    };
    let o = x * (mid(x) + shift[0]) + y * (mid(y) + shift[1]);
    let (a, b) = span(z);
    let (z1, z2) = (a + trim1, b - trim2);
    state.flexed.insert(f.id, Reach { o, x, z, from: a, to: b, trim: [z1, z2], size: size.max_element() });
    if z2 - z1 < 1e-6 {
        return Err("The trim planes have nothing between them.".into());
    }
    let hold = match hold {
        FlexHold::Middle => (z1 + z2) / 2.0,
        FlexHold::First => z1,
        FlexHold::Second => z2,
    };
    let (way, amount) = match kind {
        FlexKind::Bending => (0, angle_deg.to_radians()),
        FlexKind::Twisting => (1, angle_deg.to_radians()),
        FlexKind::Tapering => (2, *factor),
        FlexKind::Stretching => (3, *distance),
    };
    if amount.abs() < 1e-9 {
        return Err("Enter how much to flex it.".into());
    }
    if way == 0 {
        if angle_deg.abs() > 360.0 {
            return Err("The angle must be within 360 degrees.".into());
        }
        // The center it is bent about has to lie beside the body.
        let r = (z2 - z1) / amount;
        let (a, b) = span(x);
        let reach = (a - o.dot(x), b - o.dot(x));
        if r > 0.0 && reach.1 > r - 1e-6 || r < 0.0 && reach.0 < r + 1e-6 {
            return Err(format!("The body is too thick to be bent so much: the radius would be {:.3} mm.", r.abs()));
        }
    }
    if way == 1 && angle_deg.abs() > 3600.0 {
        return Err("The angle must be within ten turns.".into());
    }
    if way == 2 {
        let at = |h: f64| 1.0 + amount * (h - hold) / (z2 - z1);
        if at(z1) < 0.01 || at(z2) < 0.01 {
            return Err("The factor tapers the body to nothing.".into());
        }
    }
    if way == 3 && z2 - z1 + amount < 1e-3 {
        return Err("The body cannot be shortened so much.".into());
    }
    // Where a plane lies at an end, there is nothing to divide.
    let cut = |t: f64| if t > 1e-6 { 1.0 } else { 0.0 };
    let n = [o.x, o.y, o.z, x.x, x.y, x.z, z.x, z.y, z.z, z1, z2, hold, amount, cut(*trim1), cut(*trim2)];
    let mut made = vec![];
    for s in &parts {
        let new = s.flex(way, &n).map_err(|e| format!("The body could not be flexed: {e}"))?;
        let [one] = &new[..] else { return Err("The body could not be flexed.".into()) };
        if s.is_closed() && (!one.is_closed() || one.volume() <= 0.0) {
            return Err("The body would run into itself.".into());
        }
        made.push(one.share());
    }
    for (i, s) in picked.iter().zip(&made) {
        if *i < solid { state.body[*i] = s.share() } else { state.surf[*i - solid] = s.share() }
    }
    state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
    Ok(())
}
