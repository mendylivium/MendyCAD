//! Weldments: structural members along the lines of sketches, with their
//! corners mitered or butted; trimming and extending them to a plane;
//! gussets; end caps. Each makes bodies of its own, as in SolidWorks.

use super::*;
use mendy_document::extra::{EndCapHow, GussetAt, GussetHow, GussetTabs, MemberHow, RibSide, TrimCorner, TrimHow};
pub use mendy_kernel_types::weld::Member;
use mendy_document::extra::Corner;
use mendy_document::weld::Profile;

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
fn reach_along(x: DVec3, y: DVec3, (lo, hi): (DVec2, DVec2), w: DVec3) -> f64 {
    let far = |a: f64, lo: f64, hi: f64| (a * lo).max(a * hi);
    far(w.dot(x), lo.x, hi.x) + far(w.dot(y), lo.y, hi.y)
}

/// What is on the side `away` of the plane through `at` taken off.
pub(super) fn cut(s: Solid, at: DVec3, away: DVec3) -> Result<Solid, String> {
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

pub(super) fn member(doc: &Document, state: &mut State, sketches: &[FeatureId], profile: &Profile, corner: Corner, angle_deg: f64, mirror: bool, how: &MemberHow) -> Result<(), String> {
    let segs = segments(doc, state, sketches)?;
    let half = profile.bounds()?;
    let reach = half.0.abs().max(half.1.abs()).length();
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
                    cuts.push((p + n * (how.gap / 2.0), -n));
                }
                Corner::Butt if (i < j) != how.other_through => {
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
                    cuts.push((p + m * (h + how.gap), -m));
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

/// The structural member a body is, by its axis.
fn member_of(state: &State, i: usize) -> Option<Member> {
    let c = state.info[i].center;
    let off = |m: &Member| (c - m.frame.origin).cross(m.dir).length();
    state.members.iter().filter(|m| off(m) < m.reach * 1.01).min_by(|a, b| off(a).total_cmp(&off(b))).cloned()
}

/// How far a body reaches along the axis of its member.
fn span(body: &Solid, m: &Member) -> (f64, f64) {
    faces_of([body]).iter().map(|f| (f.center - m.frame.origin).dot(m.dir)).fold((f64::MAX, f64::MIN), |(a, b), t| (a.min(t), b.max(t)))
}

/// The member with more of its profile from `a` to `b` along its axis.
fn longer(body: &Solid, m: &Member, a: f64, b: f64) -> Result<Solid, String> {
    let piece = prism(&m.profile, m.frame.x, m.frame.y, m.frame.origin + m.dir * a, m.frame.origin + m.dir * b)?;
    // (One wall, without lines where the pieces met.)
    cleaned(bodies_of(Boolean::<Solid>::from(body) + Boolean::<Solid>::from(&piece))?).into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume())).ok_or("The member could not be extended.".into())
}

/// Trim/Extend: members cut back to a plane or to other bodies, or run on to
/// them; or two members made into a corner.
pub(super) fn trim(doc: &Document, state: &mut State, marks: &[BodyMark], boundary: &Option<PlaneRef>, how: &TrimHow) -> Result<(), String> {
    if marks.is_empty() {
        return Err("Select the bodies to trim.".into());
    }
    if how.gap < 0.0 {
        return Err("The gap must not be less than zero.".into());
    }
    let tools = if how.tools.is_empty() { vec![] } else { extra::bodies(state, &how.tools)? };
    let picked = extra::bodies(state, marks)?;
    if picked.iter().any(|i| tools.contains(i)) {
        return Err("A body cannot trim itself. Select another trimming body.".into());
    }
    if how.corner != TrimCorner::Trim {
        let ([a], [b]) = (&picked[..], &tools[..]) else { return Err("This corner type joins two members: select one body to trim, and one trimming body.".into()) };
        return corner(state, *a, *b, how);
    }
    if !tools.is_empty() {
        for i in picked {
            let mut body = state.body[i].clone();
            for j in &tools {
                let tool = &state.body[*j];
                if let Some(m) = member_of(state, i) {
                    // Where the other body lies along the member; one that
                    // does not reach it runs on through it first.
                    let (lo, hi) = span(&body, &m);
                    let (tl, th) = tool.points_on().into_iter().map(|p| (d(p) - m.frame.origin).dot(m.dir)).fold((f64::MAX, f64::MIN), |(a, b), t| (a.min(t), b.max(t)));
                    if tl > hi - m.reach {
                        body = longer(&body, &m, hi - m.reach, th + m.reach)?;
                    } else if th < lo + m.reach {
                        body = longer(&body, &m, tl - m.reach, lo + m.reach)?;
                    }
                }
                let was = body.volume();
                let left = bodies_of(Boolean::<Solid>::from(&body) - Boolean::<Solid>::from(tool))?;
                // The part that was there.
                let one = left.into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume())).ok_or("A member was cut away entirely.")?;
                if (was - one.volume()).abs() < 1e-9 * was.max(1.0) {
                    return Err("A member does not meet the trimming body.".into());
                }
                body = one;
            }
            state.body[i] = body;
        }
        return Ok(());
    }
    let plane = plane_frame(doc, state, boundary.as_ref().ok_or("Select the face, plane or bodies to trim to.")?)?;
    let (o, n) = (plane.origin, plane.normal());
    for i in picked {
        let c = state.info[i].center;
        let side = (c - o).dot(n).signum();
        let side = if side == 0.0 { 1.0 } else { side };
        let mut body = state.body[i].clone();
        // A member that does not reach it runs on to it.
        if let Some(m) = member_of(state, i).filter(|m| m.dir.dot(n).abs() > 1e-6) {
            let t = (o - m.frame.origin).dot(n) / m.dir.dot(n);
            let (lo, hi) = span(&body, &m);
            let pad = m.reach * 12.0;
            if t > hi {
                body = longer(&body, &m, hi - m.reach, t + pad)?;
            } else if t < lo {
                body = longer(&body, &m, t - pad, lo + m.reach)?;
            }
        }
        state.body[i] = cut(body, o + n * (side * how.gap), -n * side)?;
    }
    Ok(())
}

/// Two members that were made on their own joined at a corner: where their
/// axes come nearest each other.
fn corner(state: &mut State, a: usize, b: usize, how: &TrimHow) -> Result<(), String> {
    let not = "Miter and butt corners join structural members.";
    let (ma, mb) = (member_of(state, a).ok_or(not)?, member_of(state, b).ok_or(not)?);
    let (oa, ob, da, db) = (ma.frame.origin, mb.frame.origin, ma.dir, mb.dir);
    let c = da.dot(db);
    let den = 1.0 - c * c;
    if den < 1e-9 {
        return Err("The members are parallel: they make no corner.".into());
    }
    let r = ob - oa;
    let (ta, tb) = ((r.dot(da) - r.dot(db) * c) / den, (r.dot(da) * c - r.dot(db)) / den);
    let (pa, pb) = (oa + da * ta, ob + db * tb);
    if pa.distance(pb) > ma.reach + mb.reach {
        return Err("The members pass each other too far apart to make a corner.".into());
    }
    let p = (pa + pb) / 2.0;
    // From the corner along each.
    let away = |i: usize, dir: DVec3| if (state.info[i].center - p).dot(dir) < 0.0 { -dir } else { dir };
    let (ua, ub) = (away(a, da), away(b, db));
    // Both on past the corner, as far as a sharp one needs.
    let long = |i: usize, m: &Member, t: f64, u: DVec3| -> Result<Solid, String> {
        let (lo, hi) = span(&state.body[i], m);
        let pad = (ma.reach + mb.reach) * 6.0;
        if u.dot(m.dir) < 0.0 { longer(&state.body[i], m, (hi - m.reach).min(t), hi.max(t) + pad) } else { longer(&state.body[i], m, lo.min(t) - pad, (lo + m.reach).max(t)) }
    };
    let (sa, sb) = (long(a, &ma, ta, ua)?, long(b, &mb, tb, ub)?);
    let (na, nb) = match how.corner {
        TrimCorner::Miter => {
            let n = (ua - ub).normalize();
            (cut(sa, p + n * (how.gap / 2.0), -n)?, cut(sb, p - n * (how.gap / 2.0), n)?)
        }
        _ => {
            // `x` runs over `y`, to its far side, and `y` ends at it.
            let over = |x: Solid, ux: DVec3, mx: &Member, y: Solid, uy: DVec3, my: &Member| -> Result<(Solid, Solid), String> {
                let far = reach_along(my.frame.x, my.frame.y, my.profile.bounds()?, ux);
                let m = (uy - mx.dir * mx.dir.dot(uy)).normalize();
                let near = reach_along(mx.frame.x, mx.frame.y, mx.profile.bounds()?, m);
                Ok((cut(x, p - ux * far, -ux)?, cut(y, p + m * (near + how.gap), -m)?))
            };
            if how.corner == TrimCorner::Butt1 {
                over(sa, ua, &ma, sb, ub, &mb)?
            } else {
                let (y, x) = over(sb, ub, &mb, sa, ua, &ma)?;
                (x, y)
            }
        }
    };
    state.body[a] = na;
    state.body[b] = nb;
    Ok(())
}

/// A gusset: a triangle where two flat faces meet, `d1` along the first and
/// `d2` along the second, as thick as given, halfway along where they meet.
pub(super) fn gusset(state: &mut State, faces: &[Option<FaceRef>; 2], d1: f64, d2: f64, thickness: f64, how: &GussetHow) -> Result<(), String> {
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
    // Into the face from that line: to where its middle is, or, should that
    // lie on the line, out of the other face.
    let along = |c: DVec3, n: DVec3, other: DVec3| {
        let out = (c - p) - e * (c - p).dot(e);
        out.try_normalize().filter(|_| out.length() > 1e-6).unwrap_or_else(|| { let v = n.cross(e).normalize(); if v.dot(other) < 0.0 { -v } else { v } })
    };
    let (u, v) = (along(fa.center, n1, n2), along(fb.center, n2, n1));
    let x = u;
    let y = (v - x * v.dot(x)).try_normalize().ok_or("The faces are folded flat onto each other.")?;
    let n = x.cross(y);
    // Where along the line the faces meet on: the part both have.
    let reach = |i: &FaceInfo| {
        let s = state.all()[i.solid];
        let f = s.iter_face().find(|f| f.id() == i.id);
        f.into_iter().flat_map(|f| f.iter_edge().flat_map(polyline).collect::<Vec<_>>()).map(|q| (q - p).dot(n)).fold((f64::MAX, f64::MIN), |(l, h), t| (l.min(t), h.max(t)))
    };
    let ((a0, a1), (b0, b1)) = (reach(fa), reach(fb));
    let (lo, hi) = (a0.max(b0), a1.min(b1));
    let half = thickness / 2.0;
    let along = match how.at {
        GussetAt::Middle => 0.0,
        GussetAt::Start => lo + half,
        GussetAt::End => hi - half,
    } + how.offset;
    let along = along + match how.side { RibSide::First => -half, RibSide::Both => 0.0, RibSide::Second => half };
    let frame = Frame { origin: p + n * (along - half), x, y };
    let (ux, vx) = (DVec2::X, DVec2::new(v.dot(x), v.dot(y)));
    let mut at = vec![ux * d1, vx * d2];
    if let Some([h1, h2]) = how.polygon {
        if h1 <= 0.0 || h2 <= 0.0 || h1 >= d2 || h2 >= d1 {
            return Err("The heights at the ends of the gusset must be less than its sides.".into());
        }
        at = vec![ux * d1, ux * d1 + vx * h1, ux * h2 + vx * d2, vx * d2];
    }
    match how.chamfer {
        Some(c) if c > 0.0 => {
            if c >= d1.min(d2) {
                return Err("The chamfer is larger than the gusset.".into());
            }
            at.extend([vx * c, ux * c]);
        }
        _ => at.push(DVec2::ZERO),
    }
    let mut slots = vec![];
    if let Some(tabs) = &how.tabs {
        let from = how.chamfer.filter(|c| *c > 0.0).unwrap_or(0.0);
        // The outline runs out along the first side and back along the second.
        let ends = [(ux, from, d1, fa), (vx, from, d2, fb)];
        let mut legs = vec![];
        for (dir, from, to, face) in ends {
            let (points, cuts) = tabs_on(state, &info, face, tabs, &frame, thickness, dir, from, to)?;
            legs.push(points);
            slots.extend(cuts);
        }
        let mut second = legs.remove(1);
        second.reverse();
        // Between the end of the second side and where the first begins, and
        // before the first one's end, which opens the outline.
        let tip = at.iter().position(|q| q.distance(vx * d2) < 1e-12).unwrap_or(1);
        at.splice(tip + 1..tip + 1, second);
        at.extend(legs.remove(0));
    }
    let tri: Vec<profile::Seg> = (0..at.len()).map(|i| profile::Seg::Line(at[i], at[(i + 1) % at.len()])).collect();
    let edges = region_edges(&Region { outer: tri, holes: vec![] }, &frame, DVec3::ZERO)?;
    let plate = Solid::extrude(&edges, k(n * thickness)).map_err(|e| format!("The gusset could not be made: {e:?}"))?;
    // The slots of all of them at once: both sides may stand on one body.
    for i in 0..state.body.len() {
        let Some(tool) = slots.iter().filter(|s| s.0 == i).map(|s| crate::dome::bool_of(&s.1)).reduce(|a, s| a + s) else { continue };
        state.body[i] = crate::dome::one(bodies_of(crate::dome::bool_of(&state.body[i]) - tool)?, "The slots")?;
    }
    state.body.push(plate);
    Ok(())
}

/// Tabs along one side of a gusset, which runs along `dir` on a flat face:
/// their corners, in the outline of the gusset, and their slots with the
/// body each is cut from.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn tabs_on(state: &State, info: &[FaceInfo], face: &FaceInfo, tabs: &GussetTabs, frame: &Frame, thickness: f64, dir: DVec2, from: f64, to: f64) -> Result<(Vec<DVec2>, Vec<(usize, Solid)>), String> {
    if face.solid >= state.body.len() {
        return Err("Tabs go into solid bodies.".into());
    }
    let wall = crate::dome::across(info, face.solid, face);
    let height = if tabs.height > 1e-6 { tabs.height } else { wall.ok_or("Give the tabs a height.")? };
    let n = tabs.count.round().max(1.0) as usize;
    if tabs.length <= 1e-6 || tabs.length * n as f64 > to - from + 1e-9 {
        return Err(format!("{n} tabs {} long do not fit on a side {:.3} long.", tabs.length, to - from));
    }
    if tabs.clearance < 0.0 {
        return Err("The clearance cannot be less than zero.".into());
    }
    let into = DVec2::new(-face.normal.dot(frame.x), -face.normal.dot(frame.y));
    let deep = if tabs.through { wall.unwrap_or(height) + 0.5 } else { height + tabs.clearance };
    let (mut points, mut slots) = (vec![], vec![]);
    for i in 0..n {
        let middle = from + (to - from) * (i as f64 + 0.5) / n as f64;
        let (a, b) = (middle - tabs.length / 2.0, middle + tabs.length / 2.0);
        points.extend([dir * a, dir * a + into * height, dir * b + into * height, dir * b]);
        let (a, b) = (dir * (a - tabs.clearance), dir * (b + tabs.clearance));
        let up = into * -0.01;
        let q = [a + up, a + into * deep, b + into * deep, b + up];
        let outer = (0..4).map(|i| profile::Seg::Line(q[i], q[(i + 1) % 4])).collect();
        let edges = region_edges(&Region { outer, holes: vec![] }, frame, frame.normal() * -tabs.clearance)?;
        slots.push((face.solid, Solid::extrude(&edges, k(frame.normal() * (thickness + 2.0 * tabs.clearance))).map_err(|e| format!("The slots could not be made: {e:?}"))?));
    }
    Ok((points, slots))
}

/// The edges of a flat face as lines, arcs and curves in `frame`.
pub(super) fn rim_segments(face: &cadrum::Face, frame: &Frame) -> Vec<profile::Seg> {
    let fine = Tessellation { deflection_linear: 1e-5, deflection_angular: 0.05, relative_linear: true };
    face.iter_edge()
        .filter_map(|e| {
            let p: Vec<DVec2> = e.approximation_segments(fine).into_iter().map(|p| frame.to_local(d(p))).collect();
            let (a, b) = (*p.first()?, *p.last()?);
            let (closed, size) = (a.distance(b) < 1e-7, p.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>());
            let u = (b - a).normalize_or_zero();
            if !closed && p.iter().all(|q| (*q - a).perp_dot(u).abs() < 1e-7 * size.max(1.0)) {
                return Some(profile::Seg::Line(a, b));
            }
            let (m, o) = if closed { (p[p.len() / 3], p[2 * p.len() / 3]) } else { (p[p.len() / 2], b) };
            let (m1, o1) = (m - a, o - a);
            let k = 2.0 * m1.perp_dot(o1);
            if k.abs() > 1e-12 {
                let c = a + DVec2::new(o1.y * m1.length_squared() - m1.y * o1.length_squared(), m1.x * o1.length_squared() - o1.x * m1.length_squared()) / k;
                let r = c.distance(a);
                if p.iter().all(|q| (q.distance(c) - r).abs() < 1e-6 * r.max(1.0)) {
                    return Some(if closed { profile::Seg::Circle { center: c, radius: r } } else { profile::Seg::Arc { start: a, mid: m, end: b, center: c } });
                }
            }
            Some(profile::Seg::Spline { pts: if closed { p[..p.len() - 1].to_vec() } else { p }, closed })
        })
        .collect()
}

/// The loops those make, each counterclockwise, the largest first. (None, if
/// they do not close.)
pub(super) fn outlines(face: &cadrum::Face, frame: &Frame) -> Vec<profile::Loop> {
    let mut segs = rim_segments(face, frame);
    let end = |s: &profile::Seg| match s {
        profile::Seg::Line(_, b) => *b,
        profile::Seg::Arc { end, .. } => *end,
        profile::Seg::Circle { .. } => s.start(),
        profile::Seg::Spline { pts, closed } => if *closed { pts[0] } else { pts[pts.len() - 1] },
    };
    let mut loops: Vec<(f64, DVec2, profile::Loop)> = vec![];
    while let Some(s) = segs.pop() {
        let mut l = vec![s];
        while end(&l[l.len() - 1]).distance(l[0].start()) > 1e-5 {
            let at = end(&l[l.len() - 1]);
            let Some(i) = segs.iter().position(|s| s.start().distance(at) < 1e-5 || end(s).distance(at) < 1e-5) else { return vec![] };
            let s = segs.swap_remove(i);
            l.push(if s.start().distance(at) < 1e-5 { s } else { mendy_document::weld::reversed(vec![s]).remove(0) });
        }
        let p = profile::loop_polygon(&l);
        let area = (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0;
        let mid = p.iter().sum::<DVec2>() / p.len() as f64;
        loops.push((area.abs(), mid, if area < 0.0 { mendy_document::weld::reversed(l) } else { l }));
    }
    // (Of some as large as each other always the same one.)
    let much = |x: f64| (x * 1e4).round();
    loops.sort_by(|a, b| if (a.0 - b.0).abs() > 1e-6 * a.0 { b.0.total_cmp(&a.0) } else { much(a.1.x).total_cmp(&much(b.1.x)).then(much(a.1.y).total_cmp(&much(b.1.y))) });
    loops.into_iter().map(|l| l.2).collect()
}

/// Nowhere bent inward?
fn convex(l: &profile::Loop) -> bool {
    let p = profile::loop_polygon(l);
    let area = |p: &[DVec2]| (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>().abs();
    let hull = area(&convex_hull(&p));
    hull - area(&p) < 1e-6 * hull
}

/// An end cap: a plate the shape of the outside of a tube's end, made
/// smaller by `inset`, outward (or inward) from the end face.
pub(super) fn end_cap(state: &mut State, face: &Option<FaceRef>, thickness: f64, inset: f64, inward: bool, how: &EndCapHow) -> Result<(), String> {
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
    // As it is, if nothing of it is bent inward.
    let exact = outlines(&face, &frame).into_iter().next().filter(convex);
    let outer = if let Some(l) = exact {
        if inset.abs() > 1e-9 { profile::offset_chain(&l, inset, true).map_err(|_| "The offset is larger than the tube.")? } else { l }
    } else if round {
        if far - inset <= 1e-6 {
            return Err("The offset is larger than the tube.".into());
        }
        vec![profile::Seg::Circle { center: DVec2::ZERO, radius: far - inset }]
    } else {
        let hull = convex_hull(&pts);
        let hull = if inset.abs() > 1e-9 { inset_convex(&hull, inset).ok_or("The offset is larger than the tube.")? } else { hull };
        (0..hull.len()).map(|i| profile::Seg::Line(hull[i], hull[(i + 1) % hull.len()])).collect()
    };
    let outer = if how.corner > 1e-9 { corners_off(outer, how.corner, how.round)? } else { outer };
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

/// An outline of lines with its sharp corners cut off, or rounded, by `c`.
fn corners_off(l: profile::Loop, c: f64, round: bool) -> Result<profile::Loop, String> {
    let n = l.len();
    let ends: Vec<Option<(DVec2, DVec2)>> = l.iter().map(|s| if let profile::Seg::Line(a, b) = s { Some((*a, *b)) } else { None }).collect();
    let mut out = vec![];
    for i in 0..n {
        let next = (i + 1) % n;
        let sharp = |a: usize, b: usize| match (ends[a], ends[b]) {
            (Some((p, q)), Some((r, s))) => (q - p).normalize_or_zero().dot((s - r).normalize_or_zero()) < 0.99,
            _ => false,
        };
        let Some((a, b)) = ends[i] else { out.push(l[i].clone()); continue };
        let u = (b - a).normalize_or_zero();
        let from = if sharp((i + n - 1) % n, i) { a + u * c } else { a };
        let to = if sharp(i, next) { b - u * c } else { b };
        if (to - from).dot(u) <= 1e-6 {
            return Err("The corners cut off meet each other. Use a smaller size.".into());
        }
        out.push(profile::Seg::Line(from, to));
        if sharp(i, next) {
            let (r, s) = ends[next].unwrap_or((b, b));
            let on = r + (s - r).normalize_or_zero() * c;
            if round {
                // Touching both sides.
                let w = (s - r).normalize_or_zero();
                let half = (-u).angle_to(w).abs() / 2.0;
                let radius = c * half.tan();
                let m = (w - u).normalize_or_zero();
                let center = b + m * (c / half.cos());
                out.push(profile::Seg::Arc { start: to, mid: center - m * radius, end: on, center });
            } else {
                out.push(profile::Seg::Line(to, on));
            }
        }
    }
    Ok(out)
}
