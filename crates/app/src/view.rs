//! Screen ↔ world math for the orthographic and perspective views, and picking.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use mendy_document::sketch::{EdgeSpot, EntityKind, Sketch};
use mendy_document::*;

use crate::camera::CadCamera;
use crate::state::{Cad, Sel};
use crate::ui::UiLayout;

#[derive(Resource, Default, Clone)]
pub struct ViewInfo {
    pub target: Vec3,
    pub rot: Quat,
    pub scale: f32,
    /// Perspective: distance from the eye to the target plane.
    pub eye: Option<f32>,
    pub viewport: Rect,
    pub cursor: Option<Vec2>,
    pub over_viewport: bool,
    /// How much farther than a mouse picks and snaps reach: a finger.
    pub reach: f32,
}

impl ViewInfo {
    pub fn right(&self) -> Vec3 {
        self.rot * Vec3::X
    }
    pub fn up(&self) -> Vec3 {
        self.rot * Vec3::Y
    }
    pub fn forward(&self) -> Vec3 {
        self.rot * -Vec3::Z
    }
    /// How much smaller things look at this depth behind the target plane.
    pub fn magnify(&self, depth: f32) -> f32 {
        // Nothing at or behind the eye can be projected.
        self.eye.map_or(1.0, |e| (1.0 + depth / e).max(1e-3))
    }
    pub fn to_screen(&self, p: Vec3) -> Vec2 {
        let d = p - self.target;
        self.viewport.center() + Vec2::new(d.dot(self.right()), -d.dot(self.up())) / (self.scale * self.magnify(d.dot(self.forward())))
    }
    pub fn to_screen_d(&self, p: DVec3) -> Vec2 {
        self.to_screen(p.as_vec3())
    }
    /// Depth along the view direction (larger = farther).
    pub fn depth(&self, p: Vec3) -> f32 {
        (p - self.target).dot(self.forward())
    }
    /// Ray through a screen point: (origin on the target plane, direction).
    /// The direction advances the depth by one per unit, so it is longer than
    /// one away from the middle of a perspective view.
    pub fn ray(&self, s: Vec2) -> (Vec3, Vec3) {
        let off = s - self.viewport.center();
        let o = self.target + self.right() * off.x * self.scale - self.up() * off.y * self.scale;
        match self.eye {
            Some(e) => (o, (o - (self.target - self.forward() * e)) / e),
            None => (o, self.forward()),
        }
    }
    /// Intersect the cursor ray with a sketch frame → sketch coords.
    pub fn on_frame(&self, s: Vec2, f: &Frame) -> Option<DVec2> {
        let (o, d) = self.ray(s);
        let (o, d) = (o.as_dvec3(), d.as_dvec3());
        let n = f.normal();
        let den = d.dot(n);
        if den.abs() < 1e-9 {
            return None;
        }
        let t = (f.origin - o).dot(n) / den;
        if self.eye.is_some_and(|e| t <= -e as f64) {
            // Behind the eye.
            return None;
        }
        Some(f.to_local(o + d * t))
    }
    /// Size of one pixel in mm.
    pub fn px(&self) -> f64 {
        self.scale as f64
    }
    /// Size of one pixel in mm for picks and snaps: larger for a finger.
    pub fn tol(&self) -> f64 {
        self.scale as f64 * self.reach.max(1.0) as f64
    }
}

pub fn update_view_info(mut vi: ResMut<ViewInfo>, layout: Res<UiLayout>, touch: Res<crate::touch::TouchNav>, window: Single<&Window, With<PrimaryWindow>>, q: Query<&CadCamera>) {
    let Ok(cam) = q.single() else { return };
    vi.target = cam.target;
    vi.rot = cam.rot;
    vi.scale = cam.scale;
    vi.eye = cam.eye;
    vi.viewport = layout.viewport;
    vi.cursor = touch.cursor.or(window.cursor_position());
    vi.over_viewport = vi.cursor.is_some_and(|c| layout.viewport.contains(c)) && !layout.pointer_over_ui;
    vi.reach = if touch.finger() { 2.0 } else { 1.0 };
}

pub fn ray_tri(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

/// Closest face under the cursor: (face index, ray parameter / depth).
pub fn pick_face(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<(usize, f32)> {
    let (o, d) = vi.ray(s);
    // Start the ray far in front of the target so every visible face is hit.
    let back = vi.eye.unwrap_or(1e5);
    let o = o - d * back;
    let m = &cad.out.mesh;
    let mut best: Option<(usize, f32)> = None;
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
        // Hidden, or seen through: clicks go past it (Change Transparency).
        if cad.out.faces.get(m.tri_face[ti]).is_some_and(|f| cad.body_hidden(f.solid) || cad.body_see_through(f.solid)) {
            continue;
        }
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        if let Some(t) = ray_tri(o, d, v(tri[0]), v(tri[1]), v(tri[2])) {
            let cut = cad.eval.section.as_ref().is_some_and(|s| s.removed((o + d * t).as_dvec3()));
            if t > 0.0 && !cut && best.is_none_or(|b| t < b.1) {
                best = Some((m.tri_face[ti], t));
            }
        }
    }
    best.filter(|b| b.0 != usize::MAX).map(|(f, t)| (f, t - back))
}

/// While a part is edited in its assembly: the flat face of another
/// component under the cursor, as its center and outward normal, and its
/// depth as [`pick_face`] gives it.
pub fn pick_ghost_face(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<(DVec3, DVec3, f32, usize)> {
    let g = cad.ghost.as_ref()?;
    let (o, d) = vi.ray(s);
    let back = vi.eye.unwrap_or(1e5);
    let o = o - d * back;
    let m = &g.mesh;
    let mut best: Option<(usize, f32)> = None;
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        if let Some(t) = ray_tri(o, d, v(tri[0]), v(tri[1]), v(tri[2])) {
            if t > 0.0 && best.is_none_or(|b| t < b.1) {
                best = Some((m.tri_face[ti], t));
            }
        }
    }
    let (f, t) = best?;
    let face = g.faces.get(f).filter(|x| x.planar)?;
    Some((face.center, face.normal, t - back, f))
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-9 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    (p.distance(a + ab * t), t)
}

/// Closest visible edge within `tol` pixels.
pub fn pick_edge(cad: &Cad, vi: &ViewInfo, s: Vec2, tol: f32, face_depth: Option<f32>) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (ei, e) in cad.out.edges.iter().enumerate() {
        if cad.body_hidden(e.solid) || cad.body_see_through(e.solid) {
            continue;
        }
        for w in e.points.windows(2) {
            if cad.eval.section.as_ref().is_some_and(|s| s.removed(w[0].lerp(w[1], 0.5))) {
                continue;
            }
            let (a, b) = (w[0].as_vec3(), w[1].as_vec3());
            let (dist, t) = seg_dist(s, vi.to_screen(a), vi.to_screen(b));
            if dist < tol * vi.reach.max(1.0) && best.is_none_or(|bb| dist < bb.1) {
                // Occlusion: the edge must not be behind the face under the cursor.
                let depth = vi.depth(a.lerp(b, t));
                let visible = face_depth.is_none_or(|fd| depth <= fd + cad.model_extent() * 0.01 + 0.05);
                if visible {
                    best = Some((ei, dist));
                }
            }
        }
    }
    best.map(|b| b.0)
}

/// Planes that are currently drawn in the viewport, with their frames.
/// What the mates selected or pointed at in the tree are made of, to be
/// lit in the view: (what, pointed at rather than selected).
pub fn mate_lit(cad: &Cad) -> Vec<(Sel, bool)> {
    cad.asm.as_ref().map(|a| a.mates_lit(&cad.selection, cad.hover)).unwrap_or_default()
}

/// Lit as selected or as pointed at, through a mate too.
pub fn lit(cad: &Cad, mates: &[(Sel, bool)], sel: Sel) -> Option<bool> {
    if cad.is_selected(sel) || mates.contains(&(sel, false)) {
        Some(false)
    } else if cad.hover == Some(sel) || mates.contains(&(sel, true)) {
        Some(true)
    } else {
        None
    }
}

pub fn visible_planes(cad: &Cad, waiting_for_plane: bool) -> Vec<(Sel, Frame, f32)> {
    let mates = mate_lit(cad);
    let ext = cad.model_extent();
    let mut v = vec![];
    for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
        let sel = Sel::Plane(p);
        if cad.show_planes || waiting_for_plane || lit(cad, &mates, sel).is_some() {
            v.push((sel, p.frame(), ext));
        }
    }
    if let Some(a) = cad.asm.as_ref().filter(|a| a.editing.is_none()) {
        // Planes of components show while they are pointed at or selected.
        let mut seen = vec![];
        for s in cad.selection.iter().chain(&cad.hover).chain(mates.iter().map(|m| &m.0)) {
            if seen.contains(s) {
                continue;
            }
            seen.push(*s);
            if let Sel::CompPlane(c, p) = s {
                v.extend(a.plane_frame(*c, *p).map(|f| (*s, f, ext * 0.6)));
            }
        }
    }
    for f in &cad.doc.features[..cad.doc.active_len()] {
        if f.kind.is_plane() {
            let sel = Sel::Feature(f.id);
            let seen = waiting_for_plane || cad.show_ref_planes && cad.doc.visible(f.id) || cad.is_selected(sel) || cad.hover == Some(sel);
            if let Some(fr) = cad.out.frames.get(&f.id).filter(|_| seen) {
                v.push((Sel::Feature(f.id), *fr, ext));
            }
        }
    }
    v
}

pub fn pick_plane(cad: &Cad, vi: &ViewInfo, s: Vec2, waiting: bool) -> Option<(Sel, f32)> {
    let mut best: Option<(Sel, f32)> = None;
    for (sel, f, ext) in visible_planes(cad, waiting) {
        let Some(p) = vi.on_frame(s, &f) else { continue };
        let half = ext as f64 * 0.5;
        // Pick near the plane's border or inside its fill.
        if p.x.abs() <= half && p.y.abs() <= half {
            let w = f.to_world(p).as_vec3();
            let depth = vi.depth(w);
            if best.is_none_or(|b| depth < b.1) {
                best = Some((sel, depth));
            }
        }
    }
    best
}

/// Generic part-mode pick: edge > face > plane > origin.
pub fn pick_part(cad: &Cad, vi: &ViewInfo, s: Vec2, waiting_for_plane: bool) -> Option<Sel> {
    let lines = crate::extra_ui::wants_line(cad);
    // The Selection Filter: only what it lets through (planes always when one is asked for).
    let flt = cad.filter;
    let other = flt.takes_other() || waiting_for_plane || lines;
    // Visible sketches are drawn on top, so they are picked first.
    if other && cad.sketch.is_none() && !cad.awaiting_sketch_plane {
        for f in &cad.doc.features[..cad.doc.active_len()] {
            let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
            if !crate::extra_ui::sketch_shown(cad, f.id) {
                continue;
            }
            let Some(q) = cad.out.frames.get(&f.id).and_then(|fr| vi.on_frame(s, fr)) else { continue };
            if lines {
                let near = sketch
                    .live_entities()
                    .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }) && e.reference.is_none())
                    .map(|(i, _)| (i, sketch.distance_to_entity(i, q)))
                    .filter(|x| x.1 < vi.tol() * 6.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((e, _)) = near {
                    return Some(Sel::SketchLine(f.id, e));
                }
            }
            if sketch.live_entities().any(|(i, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none() && sketch.distance_to_entity(i, q) < vi.tol() * 5.0) {
                return Some(Sel::Feature(f.id));
            }
        }
    }
    if other && cad.sketch.is_none() && !cad.awaiting_sketch_plane {
        for (id, curves) in &cad.out.curves {
            let near = |w: &[DVec3]| seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1])).0 < 6.0;
            if (cad.doc.visible(*id) || cad.pm.is_some()) && curves.iter().any(|c| c.windows(2).any(near)) {
                return Some(Sel::Feature(*id));
            }
        }
    }
    // Reference points, and the arrows of coordinate systems.
    if other && cad.sketch.is_none() && !waiting_for_plane {
        for (id, p) in &cad.out.points {
            if cad.doc.visible(*id) && vi.to_screen_d(*p).distance(s) < 8.0 {
                return Some(Sel::Feature(*id));
            }
        }
        let l = vi.scale as f64 * 40.0;
        for (id, f) in &cad.out.triads {
            let o = f.origin;
            if cad.doc.visible(*id) && [f.x, f.y, f.normal()].iter().any(|d| seg_dist(s, vi.to_screen_d(o), vi.to_screen_d(o + *d * l)).0 < 5.0) {
                return Some(Sel::Feature(*id));
            }
        }
    }
    // Reference axes
    if other && cad.sketch.is_none() && !waiting_for_plane {
        let l = cad.model_extent() as f64 * 0.5;
        for (id, (p, dir)) in &cad.out.axes {
            if !cad.doc.visible(*id) {
                continue;
            }
            if seg_dist(s, vi.to_screen_d(*p - *dir * l), vi.to_screen_d(*p + *dir * l)).0 < 5.0 {
                return Some(Sel::Feature(*id));
            }
        }
    }
    // Origin
    let o = vi.to_screen(Vec3::ZERO);
    let face = pick_face(cad, vi, s);
    if flt.takes_edge() || flt.vertices {
        if let Some(e) = pick_edge(cad, vi, s, if flt.only_vertices() { 10.0 } else { 6.0 }, face.map(|f| f.1)) {
            // Vertices only: near one end of the edge.
            let at_end = cad.out.edges.get(e).is_some_and(|x| edge_spots(x).iter().any(|(k, p)| *k != EdgeSpot::Mid && vi.to_screen_d(*p).distance(s) < 10.0));
            if !waiting_for_plane && (!flt.only_vertices() || at_end) {
                return Some(Sel::Edge(e));
            }
        }
    }
    if !flt.takes_face() && !waiting_for_plane {
        return None;
    }
    let plane = if other { pick_plane(cad, vi, s, waiting_for_plane) } else { None };
    match (face, plane) {
        (Some(f), Some(p)) => {
            // Planes are drawn translucent: prefer the face unless the plane is in front.
            if p.1 < f.1 - 0.01 && waiting_for_plane { Some(p.0) } else { Some(Sel::Face(f.0)) }
        }
        (Some(f), None) => Some(Sel::Face(f.0)),
        (None, Some(p)) => Some(p.0),
        (None, None) => (other && crate::prefs::get().origin && o.distance(s) < 8.0).then_some(Sel::Origin),
    }
}

/// Part of the model under the cursor while sketching.
#[derive(Clone, Copy, Debug)]
pub struct ModelHit {
    pub edge: usize,
    pub spot: EdgeSpot,
    pub pos: DVec2,
}

/// Points of an edge worth snapping to.
pub fn edge_spots(e: &mendy_kernel::EdgeInfo) -> Vec<(EdgeSpot, DVec3)> {
    let r = e.edge_ref();
    if r.a.distance(r.b) < 1e-6 {
        // Closed: its center. The last point repeats the first.
        let n = (e.points.len() - 1).max(1);
        let c = e.points[..n].iter().copied().sum::<DVec3>() / n as f64;
        vec![(EdgeSpot::Center, c)]
    } else {
        vec![(EdgeSpot::Start, r.a), (EdgeSpot::End, r.b), (EdgeSpot::Mid, r.mid)]
    }
}

/// The points of an edge worth snapping to from a sketch: those above, and
/// the quadrants of a round one, as the sketch's axes see them.
pub fn sketch_spots(e: &mendy_kernel::EdgeInfo, f: &Frame) -> Vec<(EdgeSpot, DVec3)> {
    let mut v = edge_spots(e);
    let r = e.edge_ref();
    // At the height of the edge, which may be off the sketch plane.
    let up = e.points.first().map_or(0.0, |p| (*p - f.origin).dot(f.normal()));
    for k in 0..4 {
        if let Some(p) = mendy_document::sketch_ops::reference_point(EdgeSpot::Quadrant(k), &r, &e.fine, f) {
            v.push((EdgeSpot::Quadrant(k), f.to_world(p) + f.normal() * up));
        }
    }
    v
}

/// While a part is edited in its assembly, the other components (seen
/// through): the vertex, middle or center, else the point of an edge, near
/// the cursor, on the sketch plane. Whether it is a vertex, middle or center,
/// the marks to show on that edge, and the edge (into the ghost's edges).
pub fn pick_ghost(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame) -> Option<(DVec2, bool, Vec<(DVec3, bool)>, usize)> {
    let g = cad.ghost.as_ref()?;
    let mut spot: Option<(f32, usize, DVec3)> = None;
    let mut near: Option<(f32, usize, DVec3)> = None;
    for (i, e) in g.edges.iter().enumerate() {
        for (_, p) in edge_spots(e) {
            let d = vi.to_screen_d(p).distance(s);
            if d < 9.0 * vi.reach.max(1.0) && spot.is_none_or(|b| d < b.0) {
                spot = Some((d, i, p));
            }
        }
        for w in e.fine.windows(2) {
            let (d, t) = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
            if d < 9.0 * vi.reach.max(1.0) && near.is_none_or(|b| d < b.0) {
                near = Some((d, i, w[0].lerp(w[1], t as f64)));
            }
        }
    }
    let (is_spot, (_, i, p)) = match (spot, near) {
        (Some(b), _) => (true, b),
        (None, Some(b)) => (false, b),
        _ => return None,
    };
    let marks = edge_spots(&g.edges[i]).into_iter().map(|(_, m)| (m, is_spot && m.distance(p) < 1e-9)).collect();
    Some((f.to_local(p), is_spot, marks, i))
}

/// An edge of the other components right under the cursor (on its line, not
/// at a center): over a face of the part edited it is the edge that is meant.
pub fn ghost_edge_at(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<usize> {
    let g = cad.ghost.as_ref()?;
    let reach = 6.0 * vi.reach.max(1.0);
    let mut best: Option<(f32, usize)> = None;
    for (i, e) in g.edges.iter().enumerate() {
        for w in e.fine.windows(2) {
            let d = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1])).0;
            if d < reach && best.is_none_or(|b| d < b.0) {
                best = Some((d, i));
            }
        }
    }
    best.map(|b| b.1)
}

/// `through`: when nothing visible is near, take edges behind the faces too.
pub fn pick_model(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame, through: bool) -> Option<ModelHit> {
    // In wireframe nothing is hidden.
    let face = if cad.display == crate::state::DisplayStyle::Wireframe { None } else { pick_face(cad, vi, s).map(|x| x.1) };
    let hit = pick_model_at(cad, vi, s, f, face);
    if hit.is_none() && through && face.is_some() { pick_model_at(cad, vi, s, f, None) } else { hit }
}

fn pick_model_at(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame, face: Option<f32>) -> Option<ModelHit> {
    use mendy_document::sketch_ops::{project_edge, reference_point};
    let slack = cad.model_extent() * 0.01 + 0.05;
    let visible = |p: DVec3| face.is_none_or(|d| vi.depth(p.as_vec3()) <= d + slack) && !cad.eval.section.as_ref().is_some_and(|c| c.removed(p));
    let mut spots: Vec<(f32, usize, EdgeSpot, DVec3)> = vec![];
    let mut edges: Vec<(f32, usize, DVec3)> = vec![];
    for (i, e) in cad.out.edges.iter().enumerate() {
        if cad.body_hidden(e.solid) {
            continue;
        }
        for (spot, p) in sketch_spots(e, f) {
            let dist = vi.to_screen_d(p).distance(s);
            if dist < 9.0 * vi.reach.max(1.0) && visible(p) {
                spots.push((dist, i, spot, p));
            }
        }
        let mut near: Option<(f32, DVec3)> = None;
        for w in e.fine.windows(2) {
            let (dist, t) = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
            let p = w[0].lerp(w[1], t as f64);
            if dist < 9.0 * vi.reach.max(1.0) && near.is_none_or(|n| dist < n.0) && visible(p) {
                near = Some((dist, p));
            }
        }
        if let Some((dist, p)) = near {
            edges.push((dist, i, p));
        }
    }
    // Some edges cannot be projected (seen end-on, splines): take the next.
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, edge, spot, _) in spots {
        let info = &cad.out.edges[edge];
        if let Some(pos) = reference_point(spot, &info.edge_ref(), &info.fine, f) {
            return Some(ModelHit { edge, spot, pos });
        }
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (_, edge, world) = edges.into_iter().find(|e| project_edge(&cad.out.edges[e.1].fine, f).is_ok())?;
    Some(ModelHit { edge, spot: EdgeSpot::Edge, pos: f.to_local(world) })
}

/// Sketch-mode pick of points, entities and dimensions (sketch coords `q`).
pub fn pick_sketch(s: &Sketch, q: DVec2, px: f64, labels: &[(usize, Rect)], screen: Vec2) -> Option<Sel> {
    for (c, r) in labels {
        if r.inflate(2.0).contains(screen) {
            return Some(Sel::SkConstraint(*c));
        }
    }
    let tol = px * 7.0;
    let mut best_p: Option<(usize, f64)> = None;
    for (i, p) in s.points.iter().enumerate() {
        if p.deleted {
            continue;
        }
        let d = p.pos.distance(q);
        if d < tol && best_p.is_none_or(|b| d < b.1) {
            best_p = Some((i, d));
        }
    }
    if let Some((p, _)) = best_p {
        return Some(Sel::SkPoint(p));
    }
    let mut best_e: Option<(usize, f64)> = None;
    for (i, e) in s.live_entities() {
        if matches!(e.kind, EntityKind::Point { .. }) {
            continue;
        }
        let d = s.distance_to_entity(i, q);
        if d < tol && best_e.is_none_or(|b| d < b.1) {
            best_e = Some((i, d));
        }
    }
    if let Some((e, _)) = best_e {
        return Some(Sel::SkEntity(e));
    }
    // Dimension and extension lines pick their dimension too.
    for (ci, c) in s.live_constraints().filter(|(_, c)| c.kind.is_dimension()) {
        let Some(g) = crate::scene::dim_geometry(s, &c.kind, c.label) else { continue };
        if g.lines.iter().any(|(a, b)| mendy_document::sketch::segment_distance(q, *a, *b) < tol) {
            return Some(Sel::SkConstraint(ci));
        }
    }
    None
}
