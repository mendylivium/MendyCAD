//! Plastic part features (SolidWorks' Fastening Features): mounting bosses,
//! snap hooks, vents, and lips and grooves.

use super::*;

/// The flat face picked, and the frame on it at `at`.
fn place(state: &State, face: &Option<FaceRef>, at: DVec3) -> Result<(FaceInfo, Frame), String> {
    let info = faces_of(state.all());
    let r = face.as_ref().ok_or("Select a flat face.")?;
    let f = resolve_face(&info, r).ok_or("The selected face no longer exists. Edit the feature and reselect it.")?.clone();
    if !f.planar {
        return Err("Select a flat face.".into());
    }
    let n = f.normal;
    let p = at - n * (at - f.center).dot(n);
    Ok((f, Frame::from_normal(p, n)))
}

fn rect(c: DVec2, along: DVec2, l: f64, w: f64) -> Vec<Seg> {
    let a = along.normalize();
    let b = a.perp();
    let q = [c - a * l / 2.0 - b * w / 2.0, c + a * l / 2.0 - b * w / 2.0, c + a * l / 2.0 + b * w / 2.0, c - a * l / 2.0 + b * w / 2.0];
    (0..4).map(|i| Seg::Line(q[i], q[(i + 1) % 4])).collect()
}

fn prism(outer: Vec<Seg>, holes: Vec<Vec<Seg>>, f: &Frame, from: f64, by: f64) -> Result<Solid, String> {
    let n = f.normal();
    let edges = region_edges(&Region { outer, holes }, f, n * from)?;
    Solid::extrude(&edges, k(n * by)).map_err(|e| format!("{e:?}"))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn mounting_boss(state: &mut State, face: &Option<FaceRef>, at: DVec3, diameter: f64, height: f64, hole: f64, hole_depth: f64, fins: f64, fin_length: f64, fin_height: f64, fin_thickness: f64) -> Result<(), String> {
    let (_, f) = place(state, face, at)?;
    if diameter <= 0.0 || height <= 0.0 {
        return Err("The boss needs a diameter and a height.".into());
    }
    if hole >= diameter {
        return Err("The hole must be smaller than the boss.".into());
    }
    let r = diameter / 2.0;
    // A little into the face, so that it joins the part.
    let mut tools = vec![prism(vec![Seg::Circle { center: DVec2::ZERO, radius: r }], vec![], &f, -0.01, height + 0.01)?];
    let count = fins.round().max(0.0) as usize;
    if count > 0 && fin_length > 0.0 && fin_height > 0.0 && fin_thickness > 0.0 {
        let n = f.normal();
        for i in 0..count {
            let a = std::f64::consts::TAU * i as f64 / count as f64;
            let u = f.x * a.cos() + f.y * a.sin();
            // A triangle standing on the face against the boss.
            let fin = Frame { origin: f.origin - (n.cross(u)) * fin_thickness / 2.0, x: u, y: n };
            let tri = vec![Seg::Line(DVec2::new(r - 0.2, -0.01), DVec2::new(r + fin_length, -0.01)), Seg::Line(DVec2::new(r + fin_length, -0.01), DVec2::new(r - 0.2, fin_height.min(height))), Seg::Line(DVec2::new(r - 0.2, fin_height.min(height)), DVec2::new(r - 0.2, -0.01))];
            tools.push(prism(tri, vec![], &fin, 0.0, fin_thickness)?);
        }
    }
    apply_to(state, &tools, Op::Add)?;
    if hole > 0.0 && hole_depth > 0.0 {
        let cut = prism(vec![Seg::Circle { center: DVec2::ZERO, radius: hole / 2.0 }], vec![], &f, height - hole_depth, hole_depth + 0.5)?;
        apply_to(state, &[cut], Op::Cut)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn snap_hook(state: &mut State, face: &Option<FaceRef>, at: DVec3, angle_deg: f64, height: f64, thickness: f64, width: f64, overhang: f64, lip: f64) -> Result<(), String> {
    let (_, f) = place(state, face, at)?;
    if height <= 0.0 || thickness <= 0.0 || width <= 0.0 {
        return Err("The beam needs a height, a thickness and a width.".into());
    }
    if lip >= height {
        return Err("The lip must be lower than the beam.".into());
    }
    let n = f.normal();
    let (s, c) = angle_deg.to_radians().sin_cos();
    let dir = f.x * c + f.y * s;
    let e = n.cross(dir);
    // The side view: the beam, and the hook leaning out at its top.
    let t = thickness / 2.0;
    let pts = [DVec2::new(-t, -0.01), DVec2::new(t, -0.01), DVec2::new(t, height - lip), DVec2::new(t + overhang, height - lip), DVec2::new(t, height), DVec2::new(-t, height)];
    let side = (0..pts.len()).map(|i| Seg::Line(pts[i], pts[(i + 1) % pts.len()])).collect();
    // Its normal is dir × n = -e: from +width/2 across to -width/2.
    let frame = Frame { origin: f.origin + e * width / 2.0, x: dir, y: n };
    let hook = prism(side, vec![], &frame, 0.0, width)?;
    apply_to(state, &[hook], Op::Add)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn vent(state: &mut State, face: &Option<FaceRef>, at: DVec3, angle_deg: f64, width: f64, length: f64, slot: f64, rib: f64, depth: f64) -> Result<(), String> {
    let (fi, f) = place(state, face, at)?;
    if slot <= 0.0 || length <= 0.0 || width < slot {
        return Err("The slots need a width and a length, and the vent must be wider than one slot.".into());
    }
    let count = ((width + rib) / (slot + rib)).floor().max(1.0) as usize;
    let total = count as f64 * slot + (count - 1) as f64 * rib;
    let along = DVec2::from_angle(angle_deg.to_radians());
    let across = along.perp();
    // Left at 0: through the wall, to its other side and no further.
    let deep = if depth > 0.0 {
        depth
    } else {
        let n = f.normal();
        faces_of(state.all())
            .iter()
            .filter(|o| o.solid == fi.solid && o.planar && o.normal.dot(n) < -0.999)
            .map(|o| (f.origin - o.center).dot(n))
            .filter(|t| *t > 1e-6)
            .fold(f64::MAX, f64::min)
            .min(1e5)
            + 0.1
    };
    let mut cuts = vec![];
    for i in 0..count {
        let c = across * (-total / 2.0 + slot / 2.0 + i as f64 * (slot + rib));
        cuts.push(prism(rect(c, along, length, slot), vec![], &f, 0.5, -(deep + 0.5))?);
    }
    let before: f64 = state.body.iter().map(|b| b.volume()).sum();
    apply_to(state, &cuts, Op::Cut)?;
    let after: f64 = state.body.iter().map(|b| b.volume()).sum();
    if (before - after).abs() < 1e-9 {
        return Err("The vent cuts nothing: place it on the face.".into());
    }
    Ok(())
}

pub(super) fn lip_groove(state: &mut State, face: &Option<FaceRef>, lip: bool, height: f64, width: f64, clearance: f64) -> Result<(), String> {
    let info = faces_of(state.all());
    let r = face.as_ref().ok_or("Select the rim face of a shelled part.")?;
    let fi = resolve_face(&info, r).ok_or("The selected face no longer exists.")?;
    if !fi.planar {
        return Err("Select the flat rim face of a shelled part.".into());
    }
    if height <= 0.0 || width <= 0.0 {
        return Err("The height and width must be greater than zero.".into());
    }
    let frame = Frame::from_normal(fi.center, fi.normal);
    let solid = state.all()[fi.solid];
    let face = solid.iter_face().find(|x| x.id() == fi.id).ok_or("The selected face no longer exists.")?;
    let grow = width + if lip { 0.0 } else { clearance };
    // The largest of its inner edges, and the same grown outward.
    let exact = crate::weld::outlines(&face, &frame).into_iter().nth(1).and_then(|l| Some((profile::offset_chain(&l, -grow, true).ok()?, mendy_document::weld::reversed(l))));
    let (outer, hole) = match exact {
        Some(x) => x,
        None => round_hull(&face, &frame, grow)?,
    };
    if lip {
        let tool = prism(outer, vec![hole], &frame, -0.01, height + 0.01)?;
        apply_to(state, &[tool], Op::Add)
    } else {
        let tool = prism(outer, vec![hole], &frame, 0.5, -(height + clearance + 0.5))?;
        apply_to(state, &[tool], Op::Cut)
    }
}

/// The same roughly, for a rim whose inner edge is in pieces: round all of
/// its points.
fn round_hull(face: &cadrum::Face, frame: &Frame, grow: f64) -> Result<(Vec<Seg>, Vec<Seg>), String> {
    let mut pts: Vec<DVec2> = vec![];
    for e in face.iter_edge() {
        for p in e.approximation_segments(Tessellation::default()) {
            let p = d(p) - frame.origin;
            pts.push(DVec2::new(p.dot(frame.x), p.dot(frame.y)));
        }
    }
    let hull = crate::weld::convex_hull(&pts);
    // Points well inside the outline belong to the inner edge of the rim.
    let gap = |q: DVec2| (0..hull.len()).map(|i| (q - hull[i]).perp_dot((hull[(i + 1) % hull.len()] - hull[i]).normalize()).abs()).fold(f64::MAX, f64::min);
    let inner_pts: Vec<DVec2> = pts.iter().copied().filter(|q| gap(*q) > 1e-4).collect();
    if inner_pts.len() < 3 {
        return Err("The face has no inner edge: select the rim of a shelled part.".into());
    }
    let inner = crate::weld::convex_hull(&inner_pts);
    let outer = crate::weld::inset_convex(&inner, -grow).ok_or("The rim is too small for this width.")?;
    let ring = |p: &[DVec2]| -> Vec<Seg> { (0..p.len()).map(|i| Seg::Line(p[i], p[(i + 1) % p.len()])).collect() };
    let mut r = inner;
    r.reverse();
    Ok((ring(&outer), ring(&r)))
}
