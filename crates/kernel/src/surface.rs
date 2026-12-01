//! Surface bodies, Delete Face, Wrap and Fill Pattern.

use super::*;
use mendy_document::extra::{Extra, FillLayout, SeedShape};
use std::f64::consts::{PI, TAU};

fn b(s: &Solid) -> Boolean<Solid> {
    Boolean::<Solid>::from(s)
}

pub(super) fn apply(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    match e {
        Extra::SurfaceExtrude { sketch, depth, mid_plane, reverse, second, depth2 } => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            let mut chains = profile::open_chains(s)?;
            for r in profile::regions(s) {
                chains.push(r.outer);
                chains.extend(r.holes);
            }
            if chains.is_empty() {
                return Err("The sketch has no lines to extrude.".into());
            }
            let dir = if *reverse { -frame.normal() } else { frame.normal() };
            let (from, to) = match (mid_plane, second) {
                (true, _) => (-depth / 2.0, depth / 2.0),
                (false, true) => (-depth2, *depth),
                _ => (0.0, *depth),
            };
            if to - from < 1e-6 {
                return Err("Depth must be greater than zero".into());
            }
            let mut made = vec![];
            for c in &chains {
                let edges: Vec<Edge> = c.iter().map(|x| seg_edges(x, &frame, dir * from)).collect::<Result<_, _>>()?;
                made.extend(Solid::extrude_surface(&edges, k(dir * (to - from))).map_err(|e| format!("{e:?}"))?);
            }
            state.surf.extend(made.iter().cloned());
            state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
            Ok(())
        }
        Extra::DeleteFace { faces, patch } => delete_face(state, faces, *patch),
        Extra::Wrap { sketch, face, thickness, deboss } => {
            let face = face.as_ref().ok_or("Select the cylindrical face to wrap on.")?;
            wrap(doc, f, state, *sketch, face, *thickness, *deboss)
        }
        Extra::Thicken { bodies: marks, thickness, reverse, both } => thicken(f, state, marks, *thickness, *reverse, *both),
        Extra::FillPattern { .. } => fill(doc, f, e, state),
        _ => Ok(()),
    }
}

fn delete_face(state: &mut State, faces: &[FaceRef], patch: bool) -> Result<(), String> {
    if faces.is_empty() {
        return Err("Select the faces to delete.".into());
    }
    let info = faces_of(state.all());
    let mut per: HashMap<usize, Vec<u64>> = HashMap::new();
    for r in faces {
        let x = resolve_face(&info, r).ok_or("A referenced face no longer exists. Edit the feature and reselect it.")?;
        let v = per.entry(x.solid).or_default();
        if !v.contains(&x.id) {
            v.push(x.id);
        }
    }
    let n = state.body.len();
    let (mut body, mut surf) = (vec![], vec![]);
    for (i, s) in state.all().into_iter().enumerate() {
        let pieces = match per.get(&i) {
            None => vec![s.clone()],
            Some(_) if patch && i >= n => return Err("Delete and Patch works on solid bodies.".into()),
            Some(ids) if patch => s.heal_faces(ids).map_err(|_| "The faces around it cannot be extended to close the gap. Select the whole feature (all of its faces), or use Delete.")?,
            Some(ids) => s.without_faces(ids).map_err(|e| format!("{e:?}"))?,
        };
        for p in pieces {
            if p.is_closed() { body.push(p) } else { surf.push(p) }
        }
    }
    if body.is_empty() && surf.is_empty() {
        return Err("Nothing is left of the model.".into());
    }
    state.body = body;
    state.surf = surf;
    Ok(())
}

// ---------------------------------------------------------------------
// Wrap
// ---------------------------------------------------------------------

/// The pieces of a loop, as points; two points stand for a straight line.
fn pieces(l: &profile::Loop) -> Vec<Vec<DVec2>> {
    let mut out: Vec<Vec<DVec2>> = vec![];
    for s in l {
        if let Seg::Line(a, b) = s {
            out.push(vec![*a, *b]);
            continue;
        }
        let mut p = profile::loop_polygon(&vec![s.clone()]);
        match s {
            Seg::Arc { end, .. } => p.push(*end),
            Seg::Spline { pts, closed: false } => p.push(pts[pts.len() - 1]),
            _ => {
                // A closed curve, in two halves.
                p.push(p[0]);
                let half = p.len() / 2;
                out.push(p[..=half].to_vec());
                p.drain(..half);
            }
        }
        out.push(p);
    }
    for p in &mut out {
        p.dedup_by(|a, b| a.distance(*b) < 1e-9);
    }
    out.retain(|p| p.len() >= 2);
    out
}

fn wrap(doc: &Document, f: &Feature, state: &mut State, sketch: FeatureId, face: &FaceRef, thickness: f64, deboss: bool) -> Result<(), String> {
    let (s, frame) = get_sketch(doc, state, sketch)?;
    let info = faces_of(state.all());
    let hit = resolve_face(&info, face).ok_or("The face no longer exists. Edit the feature and reselect it.")?;
    let at = hit.solid;
    if at >= state.body.len() {
        return Err("Wrap works on solid bodies.".into());
    }
    let fc = state.body[at].iter_face().find(|x| x.id() == hit.id).ok_or("The face no longer exists.")?;
    let surface = fc.surface();
    if thickness <= 1e-6 {
        return Err("The thickness must be greater than zero.".into());
    }
    let (r, semi) = match surface.map(|s| s.kind) {
        Some(SurfaceKind::Cylinder { radius }) => (radius, 0.0),
        Some(SurfaceKind::Cone { radius, semi_angle }) => (radius, semi_angle),
        // Anything else cannot be unrolled: the sketch goes straight onto it.
        _ => return project_onto(f, state, s, &frame, at, hit.id, thickness, deboss),
    };
    let surface = surface.ok_or("The face no longer exists.")?;
    let (o, z) = (d(surface.origin), d(surface.axis_z).normalize());
    let n = frame.normal();
    if n.dot(z).abs() > 1e-4 {
        return Err("The sketch plane must be parallel to the axis of the face.".into());
    }
    // Angle zero of the wrapping faces the sketch plane.
    let x0 = (n - z * n.dot(z)).normalize() * if (frame.origin - o).dot(n) >= 0.0 { 1.0 } else { -1.0 };
    let y0 = z.cross(x0);
    // Shaft or hole?
    let rim = fc.iter_edge().next().map(|e| e.start_point()).ok_or("The face has no edges.")?;
    let (p, out) = fc.project(rim);
    let radial = d(p) - o;
    let convex = d(out).dot(radial - z * radial.dot(z)) > 0.0;
    // Reach slightly past the face, so that the two shapes overlap.
    let lap = (thickness * 0.5).min(0.1);
    let (r1, r2) = if convex != deboss { (r - lap, r + thickness) } else { (r - thickness, r + lap) };
    if r1 - lap <= 1e-3 {
        return Err("The thickness is too large for this cylinder.".into());
    }
    if semi.abs() > 1e-9 {
        return wrap_cone(f, state, s, &frame, (o, z, x0, y0), (r, semi), (r1 - r, r2 - r), lap, at, deboss);
    }
    let solid = |l: &profile::Loop, a: f64, c: f64| -> Result<Solid, String> {
        let mut data = vec![];
        for piece in pieces(l) {
            data.push(piece.len() as f64);
            for q in piece {
                let v = frame.to_world(q) - o;
                let u = PI + v.dot(y0) / r;
                if u <= 1e-3 || u >= TAU - 1e-3 {
                    return Err("The sketch goes more than all the way round the cylinder.".into());
                }
                data.extend([u, v.dot(z)]);
            }
        }
        Solid::wrapped(k(o), k(z), k(-x0), a, c, &data).map_err(|e| format!("The sketch could not be wrapped: {e}"))
    };
    let regions = profile::regions(s);
    if regions.is_empty() {
        return Err("The sketch has no closed contours.".into());
    }
    let mut tool = vec![];
    for g in &regions {
        let mut t = b(&solid(&g.outer, r1, r2)?);
        for h in &g.holes {
            t = t - b(&solid(h, r1 - lap * 0.5, r2 + lap * 0.5)?);
        }
        tool.extend(bodies_of(t)?);
    }
    let op = if deboss { Op::Cut } else { Op::Add };
    let mut one = vec![state.body.remove(at)];
    apply_op(&mut one, &tool, op)?;
    for (i, x) in one.into_iter().enumerate() {
        state.body.insert(at + i, x);
    }
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
    Ok(())
}

/// Unrolled, a cone is a sector about its apex. The middle of the sketch lies
/// where it is, and straight up it runs along the cone.
#[allow(clippy::too_many_arguments)]
fn wrap_cone(f: &Feature, state: &mut State, s: &Sketch, frame: &Frame, (o, z, x0, y0): (DVec3, DVec3, DVec3, DVec3), (r, semi): (f64, f64), (t1, t2): (f64, f64), lap: f64, at: usize, deboss: bool) -> Result<(), String> {
    let (sin, cos) = (semi.sin(), semi.cos());
    let (lo, hi) = s.bounds().ok_or("The sketch is empty.")?;
    let h0 = (frame.to_world((lo + hi) * 0.5) - o).dot(z);
    let (k1, g) = (sin.abs(), sin.signum());
    let rho0 = (r + h0 / cos * sin) / k1;
    if rho0 <= 1e-6 {
        return Err("The sketch lies beyond the tip of the cone.".into());
    }
    let solid = |l: &profile::Loop, a: f64, c: f64| -> Result<Solid, String> {
        let mut data = vec![];
        for piece in pieces(l) {
            // What is straight in the sketch is curved in the parameters.
            let piece: Vec<DVec2> = if piece.len() == 2 { (0..=16).map(|i| piece[0].lerp(piece[1], i as f64 / 16.0)).collect() } else { piece };
            data.push(piece.len() as f64);
            for q in piece {
                let v = frame.to_world(q) - o;
                let flat = DVec2::new(v.dot(y0), rho0 + g * (v.dot(z) - h0));
                let (rho, phi) = (flat.length(), flat.x.atan2(flat.y));
                let u = PI + phi / k1;
                if flat.y <= 0.0 || u <= 1e-3 || u >= TAU - 1e-3 {
                    return Err("The sketch goes more than all the way round the cone, or beyond its tip.".into());
                }
                data.extend([u, (rho * k1 - r) / sin]);
            }
        }
        Solid::wrapped_cone(k(o), k(z), k(-x0), r, semi, a, c, &data).map_err(|e| format!("The sketch could not be wrapped: {e}"))
    };
    let regions = profile::regions(s);
    if regions.is_empty() {
        return Err("The sketch has no closed contours.".into());
    }
    let mut tool = vec![];
    for g in &regions {
        let mut t = b(&solid(&g.outer, t1, t2)?);
        for h in &g.holes {
            t = t - b(&solid(h, t1 - lap * 0.5, t2 + lap * 0.5)?);
        }
        tool.extend(bodies_of(t)?);
    }
    put_on(f, state, at, tool, deboss)
}

/// Add or cut what was wrapped onto one body.
fn put_on(f: &Feature, state: &mut State, at: usize, tool: Vec<Solid>, deboss: bool) -> Result<(), String> {
    let op = if deboss { Op::Cut } else { Op::Add };
    let mut one = vec![state.body.remove(at)];
    apply_op(&mut one, &tool, op)?;
    for (i, x) in one.into_iter().enumerate() {
        state.body.insert(at + i, x);
    }
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
    Ok(())
}

/// The sketch, seen along its normal, raised from or sunk into a face.
#[allow(clippy::too_many_arguments)]
fn project_onto(f: &Feature, state: &mut State, s: &Sketch, frame: &Frame, at: usize, face: u64, thickness: f64, deboss: bool) -> Result<(), String> {
    let body = &state.body[at];
    let regions = profile::regions(s);
    if regions.is_empty() {
        return Err("The sketch has no closed contours.".into());
    }
    let fc = body.iter_face().find(|x| x.id() == face).ok_or("The face no longer exists.")?;
    let (on, normal) = fc.project(fc.center());
    let n = frame.normal();
    let mut tool = vec![];
    if matches!(fc.surface().map(|s| s.kind), Some(SurfaceKind::Plane)) {
        let (on, normal) = (d(on), d(normal).normalize());
        if normal.dot(n).abs() < 1e-3 {
            return Err("The sketch plane must not be square to the face.".into());
        }
        // Along the normal of the face, from the place the sketch falls on.
        let drop = |q: DVec2| {
            let p = frame.to_world(q);
            p + n * ((on - p).dot(normal) / n.dot(normal))
        };
        let lap = (thickness * 0.5).min(0.1);
        let (a, c) = if deboss { (-thickness, lap) } else { (-lap, thickness) };
        if normal.dot(n).abs() < 1.0 - 1e-9 {
            return Err("The sketch plane must be parallel to the face.".into());
        }
        let base = Frame { origin: drop(DVec2::ZERO), x: frame.x, y: frame.y };
        for g in &regions {
            let edges = region_edges(g, &base, normal * a)?;
            tool.push(Solid::extrude(&edges, k(normal * (c - a))).map_err(|e| format!("{e:?}"))?);
        }
    } else {
        let shell = if deboss {
            let small = body.offset(-thickness, body.iter_face()).map_err(|_| "The body cannot be offset by this thickness.")?;
            bodies_of(b(body) - b(&small))?
        } else {
            bodies_of(b(&extra::grown(body, thickness)?) - b(body))?
        };
        let reach = through_len(state, s.bounds().map_or(0.0, |(lo, hi)| (hi - lo).length()));
        for g in &regions {
            let edges = region_edges(g, frame, -n * reach)?;
            let prism = Solid::extrude(&edges, k(n * (2.0 * reach))).map_err(|e| format!("{e:?}"))?;
            for skin in &shell {
                tool.extend(bodies_of(b(skin) * b(&prism))?);
            }
        }
        // Only what is on that face, not the far side of the body.
        tool.retain(|t| {
            let c = t.center();
            t.volume() > 1e-9 && t.iter_edge().any(|e| fc.project(e.start_point()).0.distance(e.start_point()) < thickness * 0.02 + 1e-4) && fc.project(c).0.distance(c) < thickness * 3.0 + t.bounding_box()[0].distance(t.bounding_box()[1])
        });
        if tool.is_empty() {
            return Err("The sketch does not fall onto this face.".into());
        }
    }
    put_on(f, state, at, tool, deboss)
}

fn thicken(f: &Feature, state: &mut State, marks: &[BodyMark], thickness: f64, reverse: bool, both: bool) -> Result<(), String> {
    if thickness <= 1e-6 {
        return Err("The thickness must be greater than zero.".into());
    }
    let picked = sheets(state, marks)?;
    if picked.is_empty() {
        return Err("Select the surface to thicken.".into());
    }
    let made = thickened(state, &picked, thickness, reverse, both)?;
    let mut i = 0;
    state.surf.retain(|_| {
        i += 1;
        !picked.contains(&(i - 1))
    });
    state.body.extend(made.iter().cloned());
    state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
    Ok(())
}

/// Surface bodies that are referred to.
pub(super) fn sheets(state: &State, marks: &[BodyMark]) -> Result<Vec<usize>, String> {
    let mut picked: Vec<usize> = vec![];
    for m in marks {
        let hit = (0..state.surf_info.len())
            .filter(|i| !picked.contains(i) && m.surface && (0.5..2.0).contains(&(state.surf_info[*i].volume / m.volume)))
            .min_by(|a, b| state.surf_info[*a].center.distance(m.center).total_cmp(&state.surf_info[*b].center.distance(m.center)))
            .ok_or("Select surface bodies. One that was selected may no longer exist.")?;
        picked.push(hit);
    }
    Ok(picked)
}

pub(super) fn thickened(state: &State, picked: &[usize], thickness: f64, reverse: bool, both: bool) -> Result<Vec<Solid>, String> {
    let mut made = vec![];
    for i in picked {
        let side = |t: f64| state.surf[*i].thicken(t).map_err(|e| format!("The surface cannot be thickened so much: {e}"));
        let t = if reverse { -thickness } else { thickness };
        let mut v = side(t)?;
        if both {
            v.extend(side(-t)?);
            v = union_all(v)?;
        }
        made.extend(v.into_iter().filter(|s| s.is_closed()).map(|s| if s.volume() < 0.0 { s.clone() } else { s }));
    }
    if made.is_empty() {
        return Err("The surface cannot be thickened so much.".into());
    }
    Ok(made)
}

// ---------------------------------------------------------------------
// Fill Pattern
// ---------------------------------------------------------------------

/// Boundary of the area to fill, as loose segments.
struct Area(Vec<(DVec2, DVec2)>);

impl Area {
    fn contains(&self, p: DVec2) -> bool {
        self.0.iter().filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x).count() % 2 == 1
    }
    fn distance(&self, p: DVec2) -> f64 {
        let to = |(a, b): &(DVec2, DVec2)| {
            let v = *b - *a;
            let t = ((p - *a).dot(v) / v.length_squared().max(1e-18)).clamp(0.0, 1.0);
            p.distance(*a + v * t)
        };
        self.0.iter().map(to).fold(f64::INFINITY, f64::min)
    }
    fn bounds(&self) -> (DVec2, DVec2) {
        self.0.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), (a, _)| (lo.min(*a), hi.max(*a)))
    }
}

fn fill(doc: &Document, f: &Feature, e: &Extra, state: &mut State) -> Result<(), String> {
    let Extra::FillPattern { face, sketch, features, create, shape, size, sides, through, depth, reverse, layout, spacing, loop_spacing, stagger_deg, angle_deg, margin } = e else { return Ok(()) };
    let (frame, mut area) = match face {
        Some(r) => {
            let info = faces_of(state.all());
            let hit = resolve_face(&info, r).filter(|x| x.planar).ok_or("The boundary face no longer exists. Edit the feature and reselect it.")?;
            let frame = hit.frame();
            let all = state.all();
            let fc = all[hit.solid].iter_face().find(|x| x.id() == hit.id).ok_or("The boundary face no longer exists.")?;
            let mut segs = vec![];
            for edge in fc.iter_edge() {
                let p: Vec<DVec2> = polyline(edge).into_iter().map(|q| frame.to_local(q)).collect();
                segs.extend(p.windows(2).map(|w| (w[0], w[1])));
            }
            (frame, Area(segs))
        }
        None => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            let mut segs = vec![];
            for g in profile::regions(s) {
                for l in std::iter::once(&g.outer).chain(&g.holes) {
                    let p = profile::loop_polygon(l);
                    segs.extend((0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])));
                }
            }
            (frame, Area(segs))
        }
    };
    if area.0.is_empty() {
        return Err("The boundary has no closed contour.".into());
    }
    let (lo, hi) = area.bounds();
    // The seed: its place and its size.
    let (seed, reach) = if *create {
        ((lo + hi) * 0.5, if *shape == SeedShape::Square { size * 0.5f64.sqrt() } else { size / 2.0 })
    } else {
        let (mut a, mut c) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        for id in features {
            for s in &state.tools.get(id).ok_or("feature to pattern has no geometry")?.solids {
                let [p, q] = s.bounding_box();
                let (p, q) = (d(p), d(q));
                for i in 0..8 {
                    let v = frame.to_local(DVec3::new(if i & 1 == 0 { p.x } else { q.x }, if i & 2 == 0 { p.y } else { q.y }, if i & 4 == 0 { p.z } else { q.z }));
                    a = a.min(v);
                    c = c.max(v);
                }
            }
        }
        if features.is_empty() {
            return Err("Select the features to fill with, or choose Create seed cut.".into());
        }
        ((a + c) * 0.5, (c - a).max_element() * 0.5)
    };
    if !*create {
        // The seed's own outline on the face is not a boundary.
        let near = |p: DVec2| p.distance(seed) <= reach * 1.42 + 1e-3;
        area.0.retain(|(p, q)| !(near(*p) && near(*q)));
    }
    if *spacing < 1e-3 || *loop_spacing < 1e-3 || (*create && *size < 1e-3) {
        return Err("The spacing and the size must be greater than zero.".into());
    }
    // Far enough from the seed to cover the whole boundary.
    let far = [lo, hi, DVec2::new(lo.x, hi.y), DVec2::new(hi.x, lo.y)].into_iter().map(|p| p.distance(seed)).fold(0.0, f64::max);
    let row = if *layout == FillLayout::Perforation { *spacing } else { *loop_spacing };
    if (far / spacing) * (far / row) > 2e5 {
        return Err("The spacing is too small for this boundary.".into());
    }
    let angle = angle_deg.to_radians();
    let mut pts = vec![DVec2::ZERO];
    match layout {
        FillLayout::Perforation => {
            let lean = stagger_deg.clamp(10.0, 170.0).to_radians();
            let (u, v) = (DVec2::from_angle(angle) * *spacing, DVec2::from_angle(angle + lean) * *spacing);
            let rows = (far / (spacing * lean.sin())).ceil() as i64;
            let wide = (far / spacing).ceil() as i64 + 1;
            for j in -rows..=rows {
                let mid = (-(j as f64) * lean.cos()).round() as i64;
                for i in mid - wide..=mid + wide {
                    if (i, j) != (0, 0) {
                        pts.push(u * i as f64 + v * j as f64);
                    }
                }
            }
        }
        FillLayout::Circular => {
            for ring in 1..=(far / loop_spacing).ceil() as usize {
                let r = loop_spacing * ring as f64;
                let n = (TAU * r / spacing).floor().max(1.0) as usize;
                pts.extend((0..n).map(|i| DVec2::from_angle(angle + TAU * i as f64 / n as f64) * r));
            }
        }
        FillLayout::Square | FillLayout::Polygon => {
            let n = if *layout == FillLayout::Square { 4 } else { sides.round().clamp(3.0, 24.0) as usize };
            let half = PI / n as f64;
            for ring in 1..=(far / (loop_spacing * half.cos())).ceil() as usize + 1 {
                let r = loop_spacing * ring as f64 / half.cos();
                let corner = |i: usize| DVec2::from_angle(angle + half + TAU * i as f64 / n as f64) * r;
                let each = (2.0 * r * half.sin() / spacing).round().max(1.0) as usize;
                for i in 0..n {
                    pts.extend((0..each).map(|j| corner(i).lerp(corner(i + 1), j as f64 / each as f64)));
                }
            }
        }
    }
    let room = reach + margin - 1e-6;
    // The polygon stands for curved boundaries: allow for its flat sides.
    pts.retain(|p| area.contains(seed + *p) && area.distance(seed + *p) >= room - 1e-3 * reach);
    if pts.len() > 1500 {
        return Err(format!("{} instances are too many. Use a larger spacing.", pts.len()));
    }
    if pts.is_empty() || (!*create && !pts.iter().any(|p| p.length() > 1e-9)) {
        return Err("No instance fits in the boundary with this spacing and margin.".into());
    }
    let world = |p: &DVec2| frame.x * p.x + frame.y * p.y;
    if !*create {
        return pattern(state, features, |t| pts.iter().filter(|p| p.length() > 1e-9).map(|p| t.clone().translate(k(world(p)))).collect());
    }
    let outer = match shape {
        SeedShape::Circle => vec![Seg::Circle { center: seed, radius: size / 2.0 }],
        _ => {
            let (n, turn) = match shape {
                SeedShape::Square => (4, angle + PI / 4.0),
                SeedShape::Diamond => (4, angle),
                _ => (sides.round().clamp(3.0, 24.0) as usize, angle),
            };
            let c = |i: usize| seed + DVec2::from_angle(turn + TAU * i as f64 / n as f64) * reach;
            (0..n).map(|i| Seg::Line(c(i), c((i + 1) % n))).collect()
        }
    };
    let dir = if *reverse { frame.normal() } else { -frame.normal() };
    let deep = if *through { through_len(state, far) } else { *depth };
    let eps = 0.01;
    let edges = region_edges(&Region { outer, holes: vec![] }, &frame, dir * -eps)?;
    let one = Solid::extrude(&edges, k(dir * (deep + eps))).map_err(|e| format!("{e:?}"))?;
    let tool: Vec<Solid> = pts.iter().map(|p| one.clone().translate(k(world(p)))).collect();
    apply_to(state, &tool, Op::Cut)?;
    state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Cut }));
    Ok(())
}
