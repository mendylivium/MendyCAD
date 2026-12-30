//! Hardware in assemblies, as SolidWorks' Toolbox and Smart Fasteners: a
//! piece dropped on a hole is sized for it, put in, and mated; Smart
//! Fasteners fills holes with screws, washers and nuts.

use bevy::math::{DQuat, DVec3, Vec3};
use mendy_document::hardware::{Kind, Spec};

use super::*;

/// A round hole of the assembly, seen from the side a screw goes in.
#[derive(Clone, Debug)]
pub struct Hole {
    /// The round face that sizes what goes in.
    pub cyl: usize,
    pub radius: f64,
    /// A point of the axis, and the direction out of the hole on the side
    /// it is entered from.
    pub o: DVec3,
    pub n: DVec3,
    /// The flat face where a head sits (a counterbore's floor, or the face
    /// around the hole), and where on the axis.
    pub seat: usize,
    pub seat_at: DVec3,
    pub cbore: bool,
    pub csk: bool,
    /// Material under the seat, along the hole.
    pub grip: f64,
    /// A blind hole: how deep from the seat, and its bottom.
    pub bottom: Option<(f64, usize)>,
    /// A hole that goes through: the flat face where it comes out.
    pub exit: Option<usize>,
    /// A drilled blind hole, which ends in a drill point: how deep its
    /// round wall goes from the seat.
    pub drilled: Option<f64>,
    /// The seat is a floor inside the hole (a bearing's shoulder).
    pub shoulder: bool,
}

/// Distances along a ray to the triangles of the picture it crosses, with
/// their faces.
fn crossings(cad: &Cad, from: DVec3, dir: DVec3, far: f64) -> Vec<(f64, usize)> {
    let m = &cad.out.mesh;
    let (o, d) = (from.as_vec3(), dir.as_vec3());
    let mut hits = vec![];
    for (ti, t) in m.indices.chunks_exact(3).enumerate() {
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
        let (e1, e2) = (b - a, c - a);
        let p = d.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-12 {
            continue;
        }
        let inv = 1.0 / det;
        let s = o - a;
        let u = s.dot(p) * inv;
        if !(-1e-6..=1.0 + 1e-6).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let w = d.dot(q) * inv;
        if w < -1e-6 || u + w > 1.0 + 1e-6 {
            continue;
        }
        let dist = e2.dot(q) * inv;
        if dist > 0.0 && (dist as f64) < far {
            hits.push((dist as f64, m.tri_face[ti]));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A ray through an edge between two triangles of a face crosses both;
    // faces of parts that touch are both kept.
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<(f64, usize)> = vec![];
    for h in hits {
        if !out.iter().rev().take_while(|o| (o.0 - h.0).abs() < 1e-5).any(|o| o.1 == h.1) {
            out.push(h);
        }
    }
    let hits = out;
    hits
}

/// Is a round face the inside of a hole (it faces its axis)?
fn concave(cad: &Cad, f: usize) -> bool {
    let Some((o, d)) = cad.out.faces[f].axis else { return false };
    let m = &cad.out.mesh;
    for (t, tf) in m.indices.chunks_exact(3).zip(&m.tri_face) {
        if *tf != f {
            continue;
        }
        let p = DVec3::from(Vec3::from(m.positions[t[0] as usize]));
        let n = DVec3::from(Vec3::from(m.normals[t[0] as usize]));
        let out = (p - o) - d * (p - o).dot(d);
        if out.length() > 1e-6 {
            return n.dot(out) < 0.0;
        }
    }
    false
}

fn line_gap(p: DVec3, o: DVec3, d: DVec3) -> f64 {
    let q = p - o;
    (q - d * q.dot(d)).length()
}

/// Along the axis, from `o` towards `n`: where a round face starts and
/// ends, from its edges (a round face may be cut into halves).
fn extent_in(out: &BuildOutput, f: &mendy_kernel::FaceInfo, o: DVec3, n: DVec3) -> (f64, f64) {
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    for e in &f.edges {
        for p in &out.edges[*e].points {
            let t = (*p - o).dot(n);
            lo = lo.min(t);
            hi = hi.max(t);
        }
    }
    if lo > hi {
        let t = (f.center - o).dot(n);
        return (t, t);
    }
    (lo, hi)
}

/// The hole at a face (the face around it, or its round wall), where the
/// pointer is, entered from the side the eye is on.
pub fn hole_at(cad: &Cad, face: usize, hit: DVec3, eye: DVec3, bearing: bool) -> Option<Hole> {
    let out = &cad.out;
    let f = out.faces.get(face)?;
    let size = out.bbox.map_or(1.0, |(a, b)| a.distance(b));
    // The round wall and which way is out.
    let (cyl, n, top) = if f.planar {
        let near = out
            .faces
            .iter()
            .enumerate()
            .filter(|(i, g)| !g.planar && g.edges.iter().any(|e| f.edges.contains(e)) && g.axis.is_some_and(|(_, d)| d.cross(f.normal).length() < 1e-3) && g.radius.is_some() && concave(cad, *i))
            .min_by(|a, b| {
                let gap = |g: &mendy_kernel::FaceInfo| g.axis.map_or(f64::MAX, |(o, d)| line_gap(hit, o, d) - g.radius.unwrap_or(0.0));
                gap(a.1).total_cmp(&gap(b.1))
            })
            // Near the hole: within its size of its edge.
            .filter(|(_, g)| g.axis.is_some_and(|(o, d)| line_gap(hit, o, d) <= 2.0 * g.radius.unwrap_or(0.0) + 2.0))?;
        (near.0, f.normal, Some(face))
    } else {
        if f.radius.is_none() || !concave(cad, face) {
            return None;
        }
        let d = f.axis?.1;
        (face, if d.dot(eye) >= 0.0 { d } else { -d }, None)
    };
    let (o, _) = out.faces[cyl].axis?;
    let tol = 1e-3 + size * 1e-7;
    // The walls along the same axis, and the flat rings across it.
    let coaxial: Vec<usize> = (0..out.faces.len()).filter(|i| out.faces[*i].axis.is_some_and(|(p, d)| d.cross(n).length() < 1e-4 && line_gap(p, o, n) < tol) && concave(cad, *i)).collect();
    // A cone is wider at one end than at the other.
    let cone = |i: usize| {
        let gaps: Vec<f64> = out.faces[i].edges.iter().flat_map(|e| out.edges[*e].points.iter()).map(|p| line_gap(*p, o, n)).collect();
        gaps.iter().copied().fold(f64::MIN, f64::max) - gaps.iter().copied().fold(f64::MAX, f64::min) > 0.01
    };
    let cones: Vec<usize> = coaxial.iter().copied().filter(|i| out.faces[*i].radius.is_none() || cone(*i)).collect();
    let walls: Vec<usize> = coaxial.iter().copied().filter(|i| !cones.contains(i)).collect();
    // Flat faces across the axis that border its walls (they may be cut in
    // halves, so their middles need not be on the axis).
    let rims: HashSet<usize> = walls.iter().flat_map(|w| out.faces[*w].edges.iter().copied()).collect();
    let rings: Vec<usize> = (0..out.faces.len()).filter(|i| out.faces[*i].planar && out.faces[*i].normal.dot(n) > 0.9999 && out.faces[*i].edges.iter().any(|e| rims.contains(e))).collect();
    // The top: the face around the hole, or the open end of its walls.
    // Walls and cones along the axis, with where they start and end.
    let parts: Vec<(usize, f64, f64)> = walls.iter().chain(&cones).map(|w| {
        let (lo, hi) = extent_in(out, &out.faces[*w], o, n);
        (*w, lo, hi)
    }).collect();
    // The open end: the face around it, or up from the wall the pointer is
    // on, one wall or cone after another, as far as they go.
    let (top_t, top_part) = match top {
        Some(t) => ((out.faces[t].center - o).dot(n), None),
        None => {
            let start = parts.iter().find(|p| p.0 == cyl).copied()?;
            // Up the walls, through the parts the hole goes on in; if that
            // ends in another part's blind hole (a dowel's), with no face
            // around it, only up this part's.
            let climb = |own: bool| {
                let mut at = start;
                while let Some(next) = parts.iter().copied().filter(|p| (!own || same_part(cad, p.0, cyl)) && (p.1 - at.2).abs() < 0.3 && p.2 > at.2 + 1e-6).max_by(|a, b| a.2.total_cmp(&b.2)) {
                    at = next;
                }
                at
            };
            let all = climb(false);
            let at = if face_around(cad, all.0, n).is_some() { all } else { climb(true) };
            (at.2, Some(at.0))
        }
    };
    // Walls and cones that run down from the top, one after another.
    let mut chain = parts.clone();
    chain.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut series = vec![];
    let mut reach = top_t;
    for (w, lo, hi) in chain {
        if hi > reach + 0.3 || hi < reach - 0.3 {
            continue;
        }
        series.push((w, lo, hi));
        reach = lo;
    }
    // A countersink: a cone that opens at the top.
    let csk = series.iter().any(|s| cones.contains(&s.0) && (s.2 - top_t).abs() < 0.3);
    // How deep the countersink goes: beside the hole the material starts
    // that far down.
    let lead = series.iter().filter(|s| cones.contains(&s.0)).map(|s| top_t - s.1).fold(0.0, f64::max) + 0.3;
    let series: Vec<(usize, f64, f64)> = series.into_iter().filter(|s| walls.contains(&s.0)).collect();
    let top = top.or_else(|| top_part.and_then(|p| face_around(cad, p, n)));
    // A counterbore: a ring facing out below the top, where a wider wall
    // gives way to a narrower one.
    // It borders the wider wall above it (a face of another part that only
    // touches there is no floor).
    let floor = rings
        .iter()
        .copied()
        .map(|r| (r, (out.faces[r].center - o).dot(n)))
        .filter(|(r, t)| {
            *t < top_t - 1e-4
                && series.iter().any(|s| (s.1 - t).abs() < 0.05 && out.faces[s.0].edges.iter().any(|e| out.faces[*r].edges.contains(e)) && series.iter().any(|b| (b.2 - t).abs() < 0.05 && out.faces[b.0].radius < out.faces[s.0].radius))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let (seat_t, seat, shoulder) = match (bearing, floor) {
        // A bearing in a pocket sits on its shoulder.
        (true, _) => {
            let low = extent_in(out, &out.faces[cyl], o, n).0;
            match rings.iter().copied().find(|r| ((out.faces[*r].center - o).dot(n) - low).abs() < 0.05) {
                Some(r) => (low, r, true),
                None => (top_t, top?, false),
            }
        }
        (false, Some((r, t))) => (t, r, false),
        (false, None) => (top_t, top?, false),
    };
    // The wall just below the seat sizes the screw.
    let (cyl, radius) = if bearing {
        (cyl, out.faces[cyl].radius?)
    } else {
        let below = series.iter().find(|s| (s.2 - seat_t).abs() < 0.05).map_or(cyl, |s| s.0);
        (below, out.faces[below].radius?)
    };
    let seat_at = o + n * seat_t;
    // How deep: straight down the middle, and through the material beside it.
    let far = size * 2.0 + 100.0;
    let middle = crossings(cad, seat_at + n * 1e-3, -n, far);
    let side = n.any_orthonormal_vector();
    let mut grip: f64 = 0.0;
    for k in 0..4 {
        let side = DQuat::from_axis_angle(n, k as f64 * std::f64::consts::FRAC_PI_2) * side;
        let start = seat_at + side * (radius + (0.25 * radius).clamp(0.2, 1.0)) + n * 0.01;
        let hits = crossings(cad, start, -n, far);
        // In and out, in pairs; touching parts are one stack.
        let mut end = 0.0;
        let mut i = 0;
        while i + 1 < hits.len() {
            let (enter, leave) = (hits[i].0 - 0.01, hits[i + 1].0 - 0.01);
            if enter > if i == 0 { lead } else { end + 0.3 } {
                break;
            }
            end = leave;
            i += 2;
        }
        grip = grip.max(end);
    }
    let bottom = middle.first().filter(|h| h.0 - 1e-3 < grip - 1e-3 && out.faces[h.1].planar && out.faces[h.1].normal.dot(n) > 0.99).map(|h| (h.0 - 1e-3, h.1));
    // Where a through hole comes out: the face that ends the stack.
    let exit = if bottom.is_none() {
        let at = seat_at - n * grip;
        out.faces.iter().enumerate().filter(|(_, g)| g.planar && g.normal.dot(-n) > 0.9999 && ((g.center - at).dot(n)).abs() < 0.05).min_by(|a, b| a.1.center.distance(at).total_cmp(&b.1.center.distance(at))).map(|g| g.0)
    } else {
        None
    };
    // Where this part's walls end below the seat: in a flat floor (a ray
    // down the middle may slip between its triangles) or a drill point.
    let mut bottom = bottom;
    let mut drilled = None;
    if bottom.is_none() && !bearing {
        let mine = |f: usize| same_part(cad, f, cyl);
        let own: Vec<(usize, f64, f64)> = series.iter().copied().filter(|s| mine(s.0)).collect();
        let low = own.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
        if low.is_finite() && seat_t - low > 1e-3 && seat_t - low < grip - 0.05 {
            let lowest: Vec<usize> = own.iter().filter(|s| (s.1 - low).abs() < 0.05).flat_map(|s| out.faces[s.0].edges.iter().copied()).collect();
            let floor = rings.iter().copied().filter(|r| mine(*r) && out.faces[*r].edges.iter().any(|e| lowest.contains(e))).find(|r| ((out.faces[*r].center - o).dot(n) - low).abs() < 0.05);
            let pointed = cones.iter().any(|c| mine(*c) && { let (lo, hi) = extent_in(out, &out.faces[*c], o, n); (hi - low).abs() < 0.05 && lo < hi - 0.01 });
            match floor {
                Some(f) => bottom = Some((seat_t - low, f)),
                None if pointed => drilled = Some(seat_t - low),
                None => {}
            }
        }
    }
    let exit = if bottom.is_some() { None } else { exit };
    Some(Hole { cyl, radius, o, n, seat, seat_at, cbore: floor.is_some() && !bearing, csk, grip, bottom, exit, shoulder, drilled })
}

/// Two faces of one part (one component of an assembly, else one body).
fn same_part(cad: &Cad, a: usize, b: usize) -> bool {
    let (x, y) = (cad.out.faces[a].solid, cad.out.faces[b].solid);
    if cad.out.labels.is_empty() { x == y } else { cad.one_component(x, y) }
}

/// The flat face around the open end of a round wall.
fn face_around(cad: &Cad, cyl: usize, n: DVec3) -> Option<usize> {
    let w = &cad.out.faces[cyl];
    cad.out.faces.iter().enumerate().filter(|(_, g)| g.planar && g.normal.dot(n) > 0.9999 && g.edges.iter().any(|e| w.edges.contains(e))).max_by(|a, b| a.1.center.dot(n).total_cmp(&b.1.center.dot(n))).map(|g| g.0)
}

/// What a stack of hardware on a hole has, beside the piece itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub top_washer: Option<Kind>,
    pub bottom_washer: Option<Kind>,
    pub nut: Option<Kind>,
    /// Sizes of this standard only; None: whichever fits the hole best.
    pub standard: Option<mendy_document::hardware::Standard>,
}

impl Stack {
    pub fn alone() -> Stack {
        Stack { top_washer: None, bottom_washer: None, nut: None, standard: None }
    }
}

/// A face of a piece of hardware, in its own space, as a mate holds it.
fn local_face(point: DVec3, normal: DVec3, radius: f64) -> Geo {
    Geo::Face(FaceRef { point, normal, radius })
}

/// The flat face of a piece at height z, facing up or down.
fn flat(z: f64, up: bool) -> Geo {
    local_face(DVec3::new(0.0, 0.0, z), if up { DVec3::Z } else { -DVec3::Z }, 0.0)
}

fn round(s: &Spec, bore: bool) -> Geo {
    let (r, z) = s.axis_face(bore);
    local_face(DVec3::new(0.0, 0.0, z), DVec3::ZERO, r)
}

/// One piece to put in, where, and what to mate it with: its own face, and
/// a face of the model (`Err`) or of a piece put in before it (`Ok`, by its
/// number in the list), and whether their normals or axes agree.
pub struct Fit {
    pub spec: Spec,
    pub pose: Pose,
    pub mates: Vec<(MateKind, Geo, Result<(usize, Geo), usize>)>,
}

fn standing(at: DVec3, up: DVec3) -> Pose {
    Pose { t: at, q: DQuat::from_rotation_arc(DVec3::Z, up.normalize()) }
}

/// The pieces for a hole: `kind`, sized for it, with its stack.
/// `size`: the one asked for (like M8); else the one the hole is made for.
pub fn fits(h: &Hole, kind: Kind, stack: &Stack, length: Option<f64>, size: Option<&str>) -> Result<Vec<Fit>, String> {
    let d = 2.0 * h.radius;
    let size = match size.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            if !kind.sizes().contains(&s) {
                return Err(format!("{} is not made in size {s}. Sizes: {}.", kind.label(), kind.sizes().join(", ")));
            }
            s.to_string()
        }
        None => {
            let (size, off) = Spec::size_for(kind, d, stack.standard, Some(h.bottom.is_some())).ok_or("No size fits this hole.")?;
            if off > 0.06 * d + 0.2 {
                return Err(format!("No {} fits a hole of {:.2} mm.", kind.label(), d));
            }
            size
        }
    };
    let mut out: Vec<Fit> = vec![];
    let cyl = |g: Geo| (MateKind::Concentric, g, Err(h.cyl));
    match kind.category() {
        mendy_document::hardware::Category::Screws => {
            let mut lift = 0.0;
            let mut under: Result<(usize, Geo), usize> = Err(h.seat);
            if let Some(w) = stack.top_washer.filter(|_| !kind.flush()) {
                let ws = Spec::new(w, &size, 0.0).in_std_opt(stack.standard);
                ws.valid()?;
                out.push(Fit { spec: ws.clone(), pose: standing(h.seat_at, h.n), mates: vec![cyl(round(&ws, true)), (MateKind::Coincident, flat(0.0, false), Err(h.seat))] });
                lift = ws.height();
                under = Ok((0, flat(lift, true)));
            }
            let probe = Spec::new(kind, &size, 0.0).in_std_opt(stack.standard);
            let pitch = probe.pitch().unwrap_or(1.0);
            let nut = stack.nut.filter(|_| h.bottom.is_none() && h.exit.is_some()).map(|k| Spec::new(k, &size, 0.0).in_std_opt(stack.standard));
            let bottom_washer = stack.bottom_washer.filter(|_| nut.is_some()).map(|k| Spec::new(k, &size, 0.0).in_std_opt(stack.standard));
            let below = nut.as_ref().map_or(0.0, |n| n.height()) + bottom_washer.as_ref().map_or(0.0, |w| w.height());
            let l = match (length, h.bottom) {
                (Some(l), _) => l,
                // Into a blind (tapped) hole: as long as it can be.
                (None, Some((depth, _))) => probe.length_for(lift + depth - pitch.max(0.5), true).ok_or("No length fits.")?,
                (None, None) => probe.length_for(lift + h.grip + below + 2.0 * pitch, false).ok_or("No length fits.")?,
            };
            let screw = Spec::new(kind, &size, l).in_std_opt(stack.standard);
            screw.valid()?;
            let seat_mate = if kind.flush() { (MateKind::Coincident, flat(0.0, true), Err(h.seat)) } else { (MateKind::Coincident, flat(0.0, false), under) };
            out.push(Fit { spec: screw.clone(), pose: standing(h.seat_at + h.n * lift, h.n), mates: vec![cyl(round(&screw, true)), seat_mate] });
            // Washer and nut where it comes out.
            if let (Some(n), Some(exit)) = (nut, h.exit) {
                let at = h.seat_at - h.n * h.grip;
                let mut on: Result<(usize, Geo), usize> = Err(exit);
                let mut drop = 0.0;
                if let Some(w) = bottom_washer {
                    w.valid()?;
                    out.push(Fit { spec: w.clone(), pose: standing(at, -h.n), mates: vec![cyl(round(&w, true)), (MateKind::Coincident, flat(0.0, false), Err(exit))] });
                    drop = w.height();
                    on = Ok((out.len() - 1, flat(drop, true)));
                }
                n.valid()?;
                out.push(Fit { spec: n.clone(), pose: standing(at - h.n * drop, -h.n), mates: vec![cyl(round(&n, true)), (MateKind::Coincident, flat(0.0, false), on)] });
            }
        }
        mendy_document::hardware::Category::Nuts | mendy_document::hardware::Category::Washers => {
            let s = Spec::new(kind, &size, 0.0).in_std_opt(stack.standard);
            s.valid()?;
            out.push(Fit { spec: s.clone(), pose: standing(h.seat_at, h.n), mates: vec![cyl(round(&s, true)), (MateKind::Coincident, flat(0.0, false), Err(h.seat))] });
        }
        mendy_document::hardware::Category::Pins => {
            let probe = Spec::new(kind, &size, 0.0).in_std_opt(stack.standard);
            match h.bottom {
                // A drilled hole: down to where the drill point begins,
                // standing out of it (into the part beside, as a dowel).
                None if h.drilled.is_some() => {
                    let depth = h.drilled.unwrap_or(0.0);
                    let l = length.or_else(|| probe.length_for(depth * 1.6, false)).ok_or("No length fits.")?;
                    let s = Spec::new(kind, &size, l).in_std_opt(stack.standard);
                    s.valid()?;
                    out.push(Fit { spec: s.clone(), pose: standing(h.seat_at - h.n * depth + h.n * l, h.n), mates: vec![cyl(round(&s, true)), (MateKind::Coincident, flat(depth - l, true), Err(h.seat))] });
                }
                // Down to the bottom of a blind hole, standing out of it.
                Some((depth, bottom)) => {
                    let l = length.or_else(|| probe.length_for(depth * 1.6, false)).ok_or("No length fits.")?;
                    let s = Spec::new(kind, &size, l).in_std_opt(stack.standard);
                    s.valid()?;
                    out.push(Fit { spec: s.clone(), pose: standing(h.seat_at - h.n * depth + h.n * l, h.n), mates: vec![cyl(round(&s, true)), (MateKind::Coincident, flat(-l, false), Err(bottom))] });
                }
                None => {
                    let l = length.or_else(|| probe.length_for(h.grip, true)).ok_or("No length fits.")?;
                    let s = Spec::new(kind, &size, l).in_std_opt(stack.standard);
                    s.valid()?;
                    out.push(Fit { spec: s.clone(), pose: standing(h.seat_at, h.n), mates: vec![cyl(round(&s, true)), (MateKind::Coincident, flat(0.0, true), Err(h.seat))] });
                }
            }
        }
        mendy_document::hardware::Category::Bearings => {
            let s = Spec::new(kind, &size, 0.0).in_std_opt(stack.standard);
            s.valid()?;
            let w = s.height();
            if h.shoulder {
                out.push(Fit { spec: s.clone(), pose: standing(h.seat_at, h.n), mates: vec![cyl(round(&s, false)), (MateKind::Coincident, flat(0.0, false), Err(h.seat))] });
            } else {
                // Flush with the face, in the bore.
                out.push(Fit { spec: s.clone(), pose: standing(h.seat_at - h.n * w, h.n), mates: vec![cyl(round(&s, false)), (MateKind::Coincident, flat(w, true), Err(h.seat))] });
            }
        }
    }
    Ok(out)
}

/// Puts the pieces in, as one step to undo, mates them, and rebuilds.
/// Returns the components made.
pub fn put(cad: &mut Cad, kernel: &mut Kernel, fits: Vec<Fit>) -> Result<Vec<u32>, String> {
    if fits.is_empty() {
        return Ok(vec![]);
    }
    // Their faces of the model, as mates hold them, before anything moves.
    let targets: Vec<Vec<Option<MateRef>>> = {
        let asm = cad.asm.as_ref().ok_or("No assembly is open.")?;
        fits.iter().map(|f| f.mates.iter().map(|m| m.2.err().and_then(|face| asm.reference(&Sel::Face(face), None))).collect()).collect()
    };
    let mut made: Vec<u32> = vec![];
    let mut failed = None;
    change(cad, |asm| {
        for f in &fits {
            match asm.a.hardware_part(&f.spec) {
                Ok(part) => made.push(asm.a.add_comp(part, f.pose)),
                Err(e) => {
                    failed = Some(e);
                    return;
                }
            }
        }
    });
    if let Some(e) = failed {
        undo_last(cad);
        return Err(e);
    }
    rebuild(cad, kernel);
    // Now that they are built: the mates, their directions as they stand.
    with(cad, |asm, _| {
        for (i, f) in fits.iter().enumerate() {
            for (j, (kind, own, other)) in f.mates.iter().enumerate() {
                let a = MateRef { comp: Some(made[i]), geo: *own };
                let b = match other {
                    Ok((k, geo)) => Some(MateRef { comp: Some(made[*k]), geo: *geo }),
                    Err(_) => targets[i][j],
                };
                let Some(b) = b else { continue };
                let dir = |r: &MateRef| match asm.geom(r).map(|g| g.placed(&asm.pose_of(r))) {
                    Some(Geom::Plane(_, n)) | Some(Geom::Cylinder(_, n, _)) => Some(n),
                    _ => None,
                };
                let align = dir(&a).zip(dir(&b)).is_some_and(|(x, y)| x.dot(y) > 0.0);
                let (id, name) = (asm.a.new_id(), asm.a.new_name(kind.label()));
                asm.a.mates.push(Mate { id, name, kind: *kind, a, b, align, flip: false, value: 0.0, limit: None, turn: None, held: None, more: None, teeth: (1.0, 1.0), suppressed: false, misaligned: None });
            }
        }
    });
    cad.needs_rebuild = true;
    rebuild(cad, kernel);
    Ok(made)
}

/// Takes back the step `change` just made.
fn undo_last(cad: &mut Cad) {
    with(cad, |asm, _| {
        asm.step(true);
    });
    cad.needs_rebuild = true;
}

/// The hardware of a component, if it is a piece of hardware.
pub fn spec_of(cad: &Cad, comp: u32) -> Option<Spec> {
    let a = &cad.asm.as_ref()?.a;
    a.slot(a.comp(comp)?.part)?.hardware.clone()
}

/// The faces of a piece that its mates hold, by what they are for.
fn roles(s: &Spec) -> Vec<Geo> {
    let mut v = vec![round(s, true), round(s, false), flat(0.0, false), flat(0.0, true)];
    if s.kind.has_length() {
        v.push(flat(-s.length, false));
    }
    v.push(flat(s.height(), true));
    v
}

/// Another size or length for a piece put in: its mates follow.
pub fn change_spec(cad: &mut Cad, kernel: &mut Kernel, comp: u32, spec: Spec) -> Result<(), String> {
    spec.valid()?;
    let old = spec_of(cad, comp).ok_or("This component is not hardware.")?;
    if old == spec {
        return Ok(());
    }
    let (from, to) = (roles(&old), roles(&spec));
    let mut failed = None;
    change(cad, |asm| {
        let part = match asm.a.hardware_part(&spec) {
            Ok(p) => p,
            Err(e) => {
                failed = Some(e);
                return;
            }
        };
        if let Some(c) = asm.a.comp_mut(comp) {
            c.part = part;
        }
        for m in asm.a.mates.iter_mut() {
            for r in [&mut m.a, &mut m.b] {
                if r.comp == Some(comp) {
                    if let Some(i) = from.iter().position(|g| *g == r.geo) {
                        r.geo = to[i];
                    }
                }
            }
        }
        asm.a.parts.retain(|s| s.hardware.is_none() || asm.a.comps.iter().any(|c| c.part == s.id));
    });
    if let Some(e) = failed {
        undo_last(cad);
        return Err(e);
    }
    rebuild(cad, kernel);
    Ok(())
}

/// Every round hole of the assembly that a screw could go into, once each,
/// entered from the side the eye is on (or the side of a counterbore).
pub fn all_holes(cad: &Cad, eye: DVec3, comps: &[u32]) -> Vec<Hole> {
    let out = &cad.out;
    let Some(asm) = cad.asm.as_ref() else { return vec![] };
    let mut seen: Vec<(DVec3, DVec3)> = vec![];
    let mut holes = vec![];
    let hardware: Vec<u32> = asm.a.comps.iter().filter(|c| asm.a.slot(c.part).is_some_and(|s| s.hardware.is_some())).map(|c| c.id).collect();
    for (i, f) in out.faces.iter().enumerate() {
        let Some((o, d)) = f.axis else { continue };
        if f.radius.is_none_or(|r| r > 15.0) || f.planar {
            continue;
        }
        let comp = asm.comp_of(&Sel::Face(i));
        if comp.is_some_and(|c| hardware.contains(&c) || (!comps.is_empty() && !comps.contains(&c))) {
            continue;
        }
        if seen.iter().any(|(p, q)| q.cross(d).length() < 1e-4 && line_gap(o, *p, *q) < 1e-3) || !concave(cad, i) {
            continue;
        }
        seen.push((o, d));
        // From the side of a counterbore, or else the side the eye is on.
        let pick = |up: DVec3| hole_at(cad, i, f.center, up, false);
        let a = pick(if d.dot(eye) >= 0.0 { d } else { -d });
        let b = pick(if d.dot(eye) >= 0.0 { -d } else { d });
        let h = match (a, b) {
            (Some(a), Some(b)) if b.cbore && !a.cbore => Some(b),
            (Some(a), _) => Some(a),
            (None, b) => b,
        };
        // Holes already filled are left alone.
        if let Some(h) = h.filter(|h| !filled(cad, h, &hardware)) {
            holes.push(h);
        }
    }
    holes
}

/// Is there hardware in this hole already?
fn filled(cad: &Cad, h: &Hole, hardware: &[u32]) -> bool {
    let Some(asm) = cad.asm.as_ref() else { return false };
    hardware.iter().any(|c| asm.a.comp(*c).is_some_and(|c| line_gap(c.pose.t, h.o, h.n) < 1e-3 && (c.pose.q * DVec3::Z).cross(h.n).length() < 1e-4))
}

/// The kind Smart Fasteners puts in a hole: countersunk screws in
/// countersinks, socket head cap screws in counterbores and blind holes, hex
/// screws through plain holes.
pub fn kind_for(h: &Hole) -> Kind {
    if h.csk {
        Kind::CountersunkScrew
    } else if h.cbore || h.bottom.is_some() {
        Kind::SocketHeadCapScrew
    } else {
        Kind::HexScrew
    }
}

/// Smart Fasteners: hardware in every free round hole (of the components
/// given, or all). Returns how many holes were filled, and why others were
/// not.
pub fn smart(cad: &mut Cad, kernel: &mut Kernel, kind: Option<Kind>, stack: &Stack, comps: &[u32], eye: DVec3) -> Result<(usize, Vec<String>), String> {
    let holes = all_holes(cad, eye, comps);
    let mut all: Vec<Fit> = vec![];
    let mut skipped = vec![];
    let mut filled = 0;
    for h in &holes {
        let k = kind.unwrap_or_else(|| kind_for(h));
        // A head in a counterbore or a countersink needs no washer.
        let st = Stack { top_washer: stack.top_washer.filter(|_| !h.cbore && !h.csk), ..stack.clone() };
        match fits(h, k, &st, None, None) {
            Ok(list) => {
                let base = all.len();
                for mut f in list {
                    for m in &mut f.mates {
                        if let Ok((i, _)) = &mut m.2 {
                            *i += base;
                        }
                    }
                    all.push(f);
                }
                filled += 1;
            }
            Err(e) => skipped.push(e),
        }
    }
    if all.is_empty() {
        return Err(if holes.is_empty() { "There are no free round holes.".into() } else { skipped.join(" ") });
    }
    put(cad, kernel, all)?;
    Ok((filled, skipped))
}
