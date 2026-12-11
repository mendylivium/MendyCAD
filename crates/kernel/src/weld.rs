//! Weldments: structural members along the lines of sketches, with their
//! corners mitered or butted; trimming and extending them to a plane;
//! gussets; end caps. Each makes bodies of its own, as in SolidWorks.

use super::*;
use mendy_document::extra::Corner;
use mendy_document::weld::Profile;

/// A structural member as made: what the cut list says of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub description: String,
    pub profile: Profile,
    /// Its line: start and direction; the profile's axes.
    pub frame: Frame,
    pub dir: DVec3,
    /// Half the size of the box around the profile.
    pub reach: f64,
}

struct Seg3 {
    a: DVec3,
    b: DVec3,
    /// Out of the plane of its sketch: where the profile's top looks.
    up: DVec3,
}

fn segments(doc: &Document, state: &State, sketches: &[FeatureId]) -> Result<Vec<Seg3>, String> {
    let mut out = vec![];
    for id in sketches {
        // A 3D sketch: its lines, the profile's top looking up.
        if let Some(FeatureKind::Extra(mendy_document::extra::Extra::Sketch3d { pts, breaks, closed, sketch, .. })) = doc.get(*id).map(|f| &f.kind) {
            let chains = match sketch {
                Some(s) => s.chains(),
                None => mendy_document::extra::chains3d(pts, breaks, *closed),
            };
            for c in chains {
                for w in c.windows(2) {
                    let d = w[1] - w[0];
                    if d.length() > 1e-6 {
                        let up = if d.normalize().dot(DVec3::Y).abs() > 0.999 { DVec3::Z } else { DVec3::Y };
                        out.push(Seg3 { a: w[0], b: w[1], up });
                    }
                }
            }
            continue;
        }
        let (s, f) = get_sketch(doc, state, *id)?;
        for (_, e) in s.live_entities() {
            if let (mendy_document::sketch::EntityKind::Line { a, b }, false) = (&e.kind, e.construction) {
                let (a, b) = (f.to_world(s.p(*a)), f.to_world(s.p(*b)));
                if a.distance(b) > 1e-6 {
                    out.push(Seg3 { a, b, up: f.normal() });
                }
            }
        }
    }
    if out.is_empty() {
        return Err("The sketches have no lines for members. Draw the frame with lines (not construction lines).".into());
    }
    Ok(out)
}

/// The axes of the profile of a member along `d`: y away from its sketch.
fn axes(d: DVec3, up: DVec3, angle_deg: f64, mirror: bool) -> (DVec3, DVec3) {
    let y = (up - d * up.dot(d)).try_normalize().or_else(|| (DVec3::Z - d * d.z).try_normalize()).unwrap_or_else(|| (DVec3::Y - d * d.y).normalize());
    let x = y.cross(d);
    let (s, c) = angle_deg.to_radians().sin_cos();
    let (x, y) = (x * c + y * s, y * c - x * s);
    (if mirror { -x } else { x }, y)
}

/// How far the box around a profile reaches in direction `w`.
fn reach_along(x: DVec3, y: DVec3, half: DVec2, w: DVec3) -> f64 {
    w.dot(x).abs() * half.x + w.dot(y).abs() * half.y
}

/// What is on the side `away` of the plane through `at` taken off.
fn cut(s: Solid, at: DVec3, away: DVec3) -> Result<Solid, String> {
    // A block beyond the plane, larger than the body: OCCT does better with
    // it than with an endless half-space.
    let [lo, hi] = s.bounding_box();
    let size = (d(hi) - d(lo)).length() * 2.0 + d(lo).distance(at) + d(hi).distance(at) + 1.0;
    let f = Frame::from_normal(at, away.normalize());
    let square = vec![Seg::Line(DVec2::new(-size, -size), DVec2::new(size, -size)), Seg::Line(DVec2::new(size, -size), DVec2::new(size, size)), Seg::Line(DVec2::new(size, size), DVec2::new(-size, size)), Seg::Line(DVec2::new(-size, size), DVec2::new(-size, -size))];
    let edges = region_edges(&Region { outer: square, holes: vec![] }, &f, DVec3::ZERO)?;
    let beyond = Solid::extrude(&edges, k(f.normal() * size)).map_err(|e| format!("{e:?}"))?;
    let left = bodies_of(Boolean::<Solid>::from(&s) - Boolean::<Solid>::from(&beyond))?;
    left.into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume())).ok_or_else(|| "A member was cut away entirely.".into())
}

fn prism(profile: &Profile, x: DVec3, y: DVec3, from: DVec3, to: DVec3) -> Result<Solid, String> {
    let r = profile.region()?;
    let frame = Frame { origin: from, x, y };
    let edges = region_edges(&r, &frame, DVec3::ZERO)?;
    Solid::extrude(&edges, k(to - from)).map_err(|e| format!("The member could not be made: {e:?}"))
}

pub(super) fn member(doc: &Document, state: &mut State, sketches: &[FeatureId], profile: &Profile, corner: Corner, angle_deg: f64, mirror: bool) -> Result<(), String> {
    let segs = segments(doc, state, sketches)?;
    let half = profile.half()?;
    let reach = half.length();
    let scale = segs.iter().map(|s| s.a.length().max(s.b.length())).fold(1.0, f64::max);
    let same = |p: DVec3, q: DVec3| p.distance(q) < 1e-6 * scale;
    let frames: Vec<(DVec3, DVec3, DVec3)> = segs
        .iter()
        .map(|s| {
            let d = (s.b - s.a).normalize();
            let (x, y) = axes(d, s.up, angle_deg, mirror);
            (d, x, y)
        })
        .collect();
    for (i, s) in segs.iter().enumerate() {
        let (d, x, y) = frames[i];
        let mut from = s.a;
        let mut to = s.b;
        let mut cuts: Vec<(DVec3, DVec3)> = vec![];
        for (end, p) in [(false, s.a), (true, s.b)] {
            // Into the corner, along this member.
            let u = if end { d } else { -d };
            let others: Vec<usize> = (0..segs.len()).filter(|j| *j != i && (same(segs[*j].a, p) || same(segs[*j].b, p))).collect();
            let [j] = others[..] else { continue };
            let v = if same(segs[j].a, p) { frames[j].0 } else { -frames[j].0 };
            // Straight on: they simply meet.
            if u.dot(v) > 1.0 - 1e-9 || corner == Corner::None {
                continue;
            }
            if u.dot(v) < -1.0 + 1e-9 {
                return Err("Two members lie on top of each other.".into());
            }
            let ext = reach * 12.0;
            let grow = |from: &mut DVec3, to: &mut DVec3| if end { *to += d * ext } else { *from -= d * ext };
            match corner {
                Corner::Miter => {
                    // Where one would mirror onto the other.
                    let n = (-u - v).normalize();
                    grow(&mut from, &mut to);
                    cuts.push((p, -n));
                }
                Corner::Butt if i < j => {
                    // On over the other one, to its far side.
                    let (_, xj, yj) = frames[j];
                    let h = reach_along(xj, yj, half, u);
                    grow(&mut from, &mut to);
                    cuts.push((p + u * h, u));
                }
                Corner::Butt => {
                    // Back to the near side of the other one.
                    let (wj, xj, yj) = frames[j];
                    let m = ((-u) - wj * wj.dot(-u)).try_normalize().ok_or("A member runs along another.")?;
                    let h = reach_along(xj, yj, half, m);
                    grow(&mut from, &mut to);
                    cuts.push((p + m * h, -m));
                }
                Corner::None => {}
            }
        }
        let mut body = prism(profile, x, y, from, to)?;
        for (at, away) in cuts {
            body = cut(body, at, away)?;
        }
        state.body.push(body);
        state.members.push(Member { description: profile.description(), profile: profile.clone(), frame: Frame { origin: s.a, x, y }, dir: d, reach });
    }
    Ok(())
}

/// Trim/Extend: members cut back to a plane, or run on to it.
pub(super) fn trim(doc: &Document, state: &mut State, marks: &[BodyMark], boundary: &Option<PlaneRef>) -> Result<(), String> {
    let plane = plane_frame(doc, state, boundary.as_ref().ok_or("Select the face or plane to trim to.")?)?;
    let (o, n) = (plane.origin, plane.normal());
    if marks.is_empty() {
        return Err("Select the bodies to trim.".into());
    }
    for i in extra::bodies(state, marks)? {
        let c = state.info[i].center;
        let side = (c - o).dot(n).signum();
        let side = if side == 0.0 { 1.0 } else { side };
        let mut body = state.body[i].clone();
        // A member that does not reach it runs on to it.
        let near = state.members.iter().filter(|m| (c - m.frame.origin).cross(m.dir).length() < m.reach * 1.01).min_by(|a, b| (c - a.frame.origin).cross(a.dir).length().total_cmp(&(c - b.frame.origin).cross(b.dir).length())).cloned();
        if let Some(m) = near.filter(|m| m.dir.dot(n).abs() > 1e-6) {
            let t = (o - m.frame.origin).dot(n) / m.dir.dot(n);
            let pts: Vec<f64> = faces_of([&body]).iter().map(|f| (f.center - m.frame.origin).dot(m.dir)).collect();
            let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), t| (a.min(*t), b.max(*t)));
            let pad = m.reach * 12.0;
            let more = if t > hi { Some((hi - m.reach, t + pad)) } else if t < lo { Some((t - pad, lo + m.reach)) } else { None };
            if let Some((a, b)) = more {
                let piece = prism(&m.profile, m.frame.x, m.frame.y, m.frame.origin + m.dir * a, m.frame.origin + m.dir * b)?;
                body = bodies_of(Boolean::<Solid>::from(&body) + Boolean::<Solid>::from(&piece))?.into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume())).ok_or("The member could not be extended.")?;
            }
        }
        state.body[i] = cut(body, o, -n * side)?;
    }
    Ok(())
}

/// A gusset: a triangle where two flat faces meet, `d1` along the first and
/// `d2` along the second, as thick as given, halfway along where they meet.
pub(super) fn gusset(state: &mut State, faces: &[Option<FaceRef>; 2], d1: f64, d2: f64, thickness: f64) -> Result<(), String> {
    let info = faces_of(state.all());
    let [Some(a), Some(b)] = faces else { return Err("Select two flat faces that meet.".into()) };
    let (fa, fb) = (resolve_face(&info, a).ok_or("A selected face no longer exists.")?, resolve_face(&info, b).ok_or("A selected face no longer exists.")?);
    if !fa.planar || !fb.planar {
        return Err("Gussets go between flat faces.".into());
    }
    if d1 <= 0.0 || d2 <= 0.0 || thickness <= 0.0 {
        return Err("The sizes must be greater than zero.".into());
    }
    let (n1, n2) = (fa.normal, fb.normal);
    let e = n1.cross(n2);
    if e.length() < 1e-6 {
        return Err("The faces are parallel: they do not meet.".into());
    }
    let (p1, p2) = (n1.dot(fa.center), n2.dot(fb.center));
    let on = (n2.cross(e) * p1 + e.cross(n1) * p2) / e.length_squared();
    let e = e.normalize();
    let mid = (fa.center + fb.center) / 2.0;
    let p = on + e * (mid - on).dot(e);
    let along = |c: DVec3| ((c - p) - e * (c - p).dot(e)).try_normalize();
    let (u, v) = (along(fa.center).ok_or("The first face lies on the line where they meet.")?, along(fb.center).ok_or("The second face lies on the line where they meet.")?);
    let x = u;
    let y = (v - x * v.dot(x)).try_normalize().ok_or("The faces are folded flat onto each other.")?;
    let n = x.cross(y);
    let frame = Frame { origin: p - n * thickness / 2.0, x, y };
    let q = DVec2::new(v.dot(x), v.dot(y)) * d2;
    let tri = vec![profile::Seg::Line(DVec2::ZERO, DVec2::new(d1, 0.0)), profile::Seg::Line(DVec2::new(d1, 0.0), q), profile::Seg::Line(q, DVec2::ZERO)];
    let edges = region_edges(&Region { outer: tri, holes: vec![] }, &frame, DVec3::ZERO)?;
    let plate = Solid::extrude(&edges, k(n * thickness)).map_err(|e| format!("The gusset could not be made: {e:?}"))?;
    state.body.push(plate);
    Ok(())
}

/// An end cap: a plate the shape of the outside of a tube's end, made
/// smaller by `inset`, outward (or inward) from the end face.
pub(super) fn end_cap(state: &mut State, face: &Option<FaceRef>, thickness: f64, inset: f64, inward: bool) -> Result<(), String> {
    let info = faces_of(state.all());
    let r = face.as_ref().ok_or("Select the end face of a tube.")?;
    let f = resolve_face(&info, r).ok_or("The selected face no longer exists.")?;
    if !f.planar {
        return Err("Select the flat end face of a tube.".into());
    }
    if thickness <= 0.0 {
        return Err("The thickness must be greater than zero.".into());
    }
    let frame = Frame::from_normal(f.center, f.normal);
    let solid = state.all()[f.solid];
    let face = solid.iter_face().find(|x| x.id() == f.id).ok_or("The selected face no longer exists.")?;
    let mut pts: Vec<DVec2> = vec![];
    for e in face.iter_edge() {
        for p in e.approximation_segments(Tessellation::default()) {
            let p = d(p) - frame.origin;
            pts.push(DVec2::new(p.dot(frame.x), p.dot(frame.y)));
        }
    }
    if pts.len() < 3 {
        return Err("The end face has no outline.".into());
    }
    // Measured from the middle of its outline (its center may be in a hole).
    let (lo, hi) = pts.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
    let mid = (lo + hi) / 2.0;
    pts.iter_mut().for_each(|p| *p -= mid);
    let frame = Frame { origin: frame.to_world(mid), ..frame };
    let far = pts.iter().map(|p| p.length()).fold(0.0, f64::max);
    let rim: Vec<&DVec2> = pts.iter().filter(|p| p.length() > far * 0.5).collect();
    let round = rim.len() >= 16 && rim.iter().all(|p| (p.length() - far).abs() < far * 1e-3);
    let outer = if round {
        if far - inset <= 1e-6 {
            return Err("The offset is larger than the tube.".into());
        }
        vec![profile::Seg::Circle { center: DVec2::ZERO, radius: far - inset }]
    } else {
        let hull = convex_hull(&pts);
        let hull = if inset.abs() > 1e-9 { inset_convex(&hull, inset).ok_or("The offset is larger than the tube.")? } else { hull };
        (0..hull.len()).map(|i| profile::Seg::Line(hull[i], hull[(i + 1) % hull.len()])).collect()
    };
    let n = frame.normal();
    let (start, dir) = if inward { (-n * thickness, n * thickness) } else { (DVec3::ZERO, n * thickness) };
    let edges = region_edges(&Region { outer, holes: vec![] }, &frame, start)?;
    let cap = Solid::extrude(&edges, k(dir)).map_err(|e| format!("The end cap could not be made: {e:?}"))?;
    state.body.push(cap);
    Ok(())
}

/// Counterclockwise, without points in a line.
pub(super) fn convex_hull(p: &[DVec2]) -> Vec<DVec2> {
    let mut p: Vec<DVec2> = p.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.distance(*b) < 1e-9);
    let cross = |o: DVec2, a: DVec2, b: DVec2| (a - o).perp_dot(b - o);
    let mut h: Vec<DVec2> = vec![];
    for pass in 0..2 {
        let start = h.len();
        let list: Vec<DVec2> = if pass == 0 { p.clone() } else { p.iter().rev().copied().collect() };
        for q in list {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

/// Each side moved inwards by `by`; None if nothing is left.
pub(super) fn inset_convex(p: &[DVec2], by: f64) -> Option<Vec<DVec2>> {
    let n = p.len();
    let lines: Vec<(DVec2, DVec2)> = (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let t = (b - a).normalize();
            // Inwards of a counterclockwise outline is to the left.
            (a + t.perp() * by, t)
        })
        .collect();
    let mut out = vec![];
    for i in 0..n {
        let ((a, t), (b, s)) = (lines[(i + n - 1) % n], lines[i]);
        let den = t.perp_dot(s);
        if den.abs() < 1e-12 {
            continue;
        }
        let k = (b - a).perp_dot(s) / den;
        out.push(a + t * k);
    }
    let area: f64 = (0..out.len()).map(|i| out[i].perp_dot(out[(i + 1) % out.len()])).sum();
    (out.len() >= 3 && area > 0.0).then_some(out)
}
