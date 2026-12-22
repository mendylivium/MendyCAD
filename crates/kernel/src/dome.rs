//! Dome, and Tab and Slot.

use super::*;

fn bool_of(s: &Solid) -> Boolean<Solid> {
    Boolean::<Solid>::from(s)
}

/// A box on a frame: `l` along x, `w` along y, from `from` to `to` along the normal.
fn block(f: &Frame, l: f64, w: f64, from: f64, to: f64) -> Result<Solid, String> {
    let q = [DVec2::ZERO, DVec2::new(l, 0.0), DVec2::new(l, w), DVec2::new(0.0, w)];
    let outer = (0..4).map(|i| Seg::Line(q[i], q[(i + 1) % 4])).collect();
    let n = f.normal();
    let edges = region_edges(&Region { outer, holes: vec![] }, f, n * from)?;
    Solid::extrude(&edges, k(n * (to - from))).map_err(|e| format!("{e:?}"))
}

/// One body, or say what went wrong.
fn one(v: Vec<Solid>, what: &str) -> Result<Solid, String> {
    let mut v = cleaned(v);
    match v.len() {
        1 => Ok(v.remove(0)),
        0 => Err(format!("{what}: nothing is left.")),
        _ => Err(format!("{what}: the body would fall apart.")),
    }
}

/// A dome on each face: a cap of a sphere through the edge of the face
/// farthest from its middle, or half an ellipsoid as wide as that.
pub(super) fn dome(state: &mut State, faces: &[FaceRef], height: f64, reverse: bool, elliptical: bool) -> Result<(), String> {
    if faces.is_empty() {
        return Err("Select flat faces for the dome.".into());
    }
    if height <= 1e-6 {
        return Err("The distance must be greater than zero.".into());
    }
    for r in faces {
        let info = faces_of(state.all());
        let fi = resolve_face(&info, r).ok_or("A selected face no longer exists. Edit the feature and select it again.")?.clone();
        if !fi.planar {
            return Err("A dome goes on a flat face.".into());
        }
        if fi.solid >= state.body.len() {
            return Err("A dome goes on a face of a solid body.".into());
        }
        let face = state.body[fi.solid].iter_face().find(|x| x.id() == fi.id).ok_or("A selected face no longer exists.")?;
        let edges: Vec<Edge> = face.iter_edge().cloned().collect();
        let n = if reverse { -fi.normal } else { fi.normal };
        let prism = Solid::extrude(&edges, k(n * (height * 1.5 + 1.0))).map_err(|e| format!("The dome could not be made: {e:?}"))?;
        // The middle of the face, also where that lies in a hole (the centre
        // of the picked place is always on the face).
        let m = d(prism.center());
        let c = m - fi.normal * (m - fi.center).dot(fi.normal);
        let mut reach: f64 = 0.0;
        for e in &edges {
            for p in e.approximation_segments(Tessellation::default()) {
                let v = d(p) - c;
                reach = reach.max((v - fi.normal * v.dot(fi.normal)).length());
            }
        }
        if reach < 1e-6 {
            return Err("The face has no size.".into());
        }
        let cap = if elliptical {
            // Half an ellipse turned about the normal.
            let x = Frame::from_normal(c, n).x;
            let pts: Vec<DVec3> = (0..=24).map(|i| {
                let a = std::f64::consts::FRAC_PI_2 * i as f64 / 24.0;
                if i == 24 { c + n * height } else { c + x * (reach * a.cos()) + n * (height * a.sin()) }
            }).collect();
            // Arcs through the points of the ellipse: a spline turned about
            // the axis makes a body that booleans fail on.
            let mut profile = vec![Edge::line(k(c), k(c + x * reach)).map_err(|e| format!("{e:?}"))?];
            for i in 0..12 {
                profile.push(Edge::arc_3pts(k(pts[2 * i]), k(pts[2 * i + 1]), k(pts[2 * i + 2])).map_err(|e| format!("{e:?}"))?);
            }
            profile.push(Edge::line(k(c + n * height), k(c)).map_err(|e| format!("{e:?}"))?);
            Solid::revolve(&profile, k(c), k(n), std::f64::consts::TAU).map_err(|e| format!("The dome could not be made: {e:?}"))?
        } else {
            let radius = (reach * reach + height * height) / (2.0 * height);
            Solid::sphere(radius).translate(k(c + n * (height - radius)))
        };
        let shape = cleaned(bodies_of(bool_of(&cap) * bool_of(&prism))?);
        if shape.is_empty() {
            return Err("The dome could not be made on this face.".into());
        }
        let tool = shape.iter().map(bool_of).reduce(|a, s| a + s).unwrap();
        let body = bool_of(&state.body[fi.solid]);
        let made = bodies_of(if reverse { body - tool } else { body + tool })?;
        state.body[fi.solid] = one(made, "The dome")?;
    }
    Ok(())
}

/// The thickness of a body across a flat face of it: to the nearest face
/// that looks the other way.
fn across(info: &[FaceInfo], solid: usize, f: &FaceInfo) -> Option<f64> {
    info.iter()
        .filter(|g| g.solid == solid && g.planar && g.normal.dot(f.normal) < -0.999)
        .map(|g| (f.center - g.center).dot(f.normal))
        .filter(|d| *d > 1e-6)
        .min_by(f64::total_cmp)
}

/// Tabs on the edge of a plate standing on a face, and slots for them.
#[allow(clippy::too_many_arguments)]
pub(super) fn tab_slot(state: &mut State, edge: &Option<EdgeRef>, face: &Option<FaceRef>, count: f64, length: f64, height: f64, clearance: f64, through: bool) -> Result<(), String> {
    let e = edge.as_ref().ok_or("Select the edge of the tab body that stands on the other body.")?;
    let r = face.as_ref().ok_or("Select the face of the slot body.")?;
    if e.mid.distance((e.a + e.b) / 2.0) > 1e-5 || e.a.distance(e.b) < 1e-6 {
        return Err("The tab edge must be straight.".into());
    }
    let info = faces_of(state.all());
    let fb = resolve_face(&info, r).ok_or("The slot face no longer exists. Edit the feature and select it again.")?.clone();
    if !fb.planar || fb.solid >= state.body.len() {
        return Err("The slot face must be a flat face of a solid body.".into());
    }
    let nb = fb.normal;
    let on = |p: DVec3, g: &FaceInfo| (p - g.center).dot(g.normal).abs() < 1e-4;
    if !on(e.a, &fb) || !on(e.b, &fb) {
        return Err("The tab edge must lie on the slot face: the tab body has to stand on it.".into());
    }
    let ed = (e.b - e.a).normalize();
    // The side of the plate that the edge is on.
    let side = info
        .iter()
        .filter(|g| g.planar && g.solid != fb.solid && g.solid < state.body.len() && g.normal.dot(nb).abs() < 1e-6 && on(e.a, g) && on(e.b, g))
        .min_by(|a, b| a.center.distance(e.mid).total_cmp(&b.center.distance(e.mid)))
        .ok_or("The edge is not an edge of another body's side face standing on the slot face.")?
        .clone();
    let ns = side.normal;
    let t = across(&info, side.solid, &side).ok_or("The tab body has no opposite side: it must be a plate.")?;
    let tb = across(&info, fb.solid, &fb);
    let h = if height > 1e-6 { height } else { tb.ok_or("Give the tab a height.")? };
    let n = count.round().max(1.0) as usize;
    let span = e.a.distance(e.b);
    if length <= 1e-6 || length * n as f64 > span + 1e-9 {
        return Err(format!("{n} tabs {length} long do not fit on an edge {span:.3} long."));
    }
    if clearance < 0.0 {
        return Err("The clearance cannot be less than zero.".into());
    }
    // x along the edge, y across the plate, the normal down into the slot body.
    let frame = Frame { origin: e.a, x: ed, y: -ns };
    let down = if frame.normal().dot(nb) < 0.0 { 1.0 } else { -1.0 };
    let deep = if through { tb.unwrap_or(h) + clearance + 1.0 } else { h + clearance };
    let (mut tabs, mut slots) = (vec![], vec![]);
    for i in 0..n {
        let s = span * (i as f64 + 0.5) / n as f64 - length / 2.0;
        let at = Frame { origin: e.a + ed * s, ..frame };
        let range = |a: f64, b: f64| if down > 0.0 { (a, b) } else { (-b, -a) };
        let (a, b) = range(-0.01, h);
        tabs.push(block(&at, length, t, a, b)?);
        let wide = Frame { origin: at.origin - ed * clearance + ns * clearance, ..at };
        let (a, b) = range(-0.5, deep);
        slots.push(block(&wide, length + 2.0 * clearance, t + 2.0 * clearance, a, b)?);
    }
    let (sa, sb) = (side.solid, fb.solid);
    let add = tabs.iter().map(bool_of).fold(bool_of(&state.body[sa]), |a, s| a + s);
    let tabbed = one(bodies_of(add)?, "The tabs")?;
    let cut = slots.iter().map(bool_of).reduce(|a, s| a + s).unwrap();
    let slotted = one(bodies_of(bool_of(&state.body[sb]) - cut)?, "The slots")?;
    state.body[sa] = tabbed;
    state.body[sb] = slotted;
    Ok(())
}
