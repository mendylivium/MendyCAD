//! Screen ↔ world math for the orthographic view, and picking.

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
    pub viewport: Rect,
    pub cursor: Option<Vec2>,
    pub over_viewport: bool,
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
    pub fn to_screen(&self, p: Vec3) -> Vec2 {
        let d = p - self.target;
        self.viewport.center() + Vec2::new(d.dot(self.right()), -d.dot(self.up())) / self.scale
    }
    pub fn to_screen_d(&self, p: DVec3) -> Vec2 {
        self.to_screen(p.as_vec3())
    }
    /// Depth along the view direction (larger = farther).
    pub fn depth(&self, p: Vec3) -> f32 {
        (p - self.target).dot(self.forward())
    }
    /// Ray through a screen point: (origin on the target plane, direction).
    pub fn ray(&self, s: Vec2) -> (Vec3, Vec3) {
        let off = s - self.viewport.center();
        let o = self.target + self.right() * off.x * self.scale - self.up() * off.y * self.scale;
        (o, self.forward())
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
        Some(f.to_local(o + d * t))
    }
    /// Size of one pixel in mm.
    pub fn px(&self) -> f64 {
        self.scale as f64
    }
}

pub fn update_view_info(mut vi: ResMut<ViewInfo>, layout: Res<UiLayout>, window: Single<&Window, With<PrimaryWindow>>, q: Query<&CadCamera>) {
    let Ok(cam) = q.single() else { return };
    vi.target = cam.target;
    vi.rot = cam.rot;
    vi.scale = cam.scale;
    vi.viewport = layout.viewport;
    vi.cursor = window.cursor_position();
    vi.over_viewport = vi.cursor.is_some_and(|c| layout.viewport.contains(c)) && !layout.pointer_over_ui;
}

fn ray_tri(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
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
    let o = o - d * 1e5;
    let m = &cad.out.mesh;
    let mut best: Option<(usize, f32)> = None;
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
        if cad.out.faces.get(m.tri_face[ti]).is_some_and(|f| cad.body_hidden(f.solid)) {
            continue;
        }
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        if let Some(t) = ray_tri(o, d, v(tri[0]), v(tri[1]), v(tri[2])) {
            if t > 0.0 && best.is_none_or(|b| t < b.1) {
                best = Some((m.tri_face[ti], t));
            }
        }
    }
    best.filter(|b| b.0 != usize::MAX).map(|(f, t)| (f, t - 1e5))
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
        if cad.body_hidden(e.solid) {
            continue;
        }
        for w in e.points.windows(2) {
            let (a, b) = (w[0].as_vec3(), w[1].as_vec3());
            let (dist, t) = seg_dist(s, vi.to_screen(a), vi.to_screen(b));
            if dist < tol && best.is_none_or(|bb| dist < bb.1) {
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
pub fn visible_planes(cad: &Cad, waiting_for_plane: bool) -> Vec<(Sel, Frame, f32)> {
    let ext = cad.model_extent();
    let mut v = vec![];
    for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
        let sel = Sel::Plane(p);
        if cad.show_planes || waiting_for_plane || cad.is_selected(sel) || cad.hover == Some(sel) {
            v.push((sel, p.frame(), ext));
        }
    }
    for f in &cad.doc.features[..cad.doc.active_len()] {
        if let FeatureKind::RefPlane { .. } = f.kind {
            if let Some(fr) = cad.out.frames.get(&f.id) {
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
    // Visible sketches are drawn on top, so they are picked first.
    if cad.sketch.is_none() && !cad.awaiting_sketch_plane {
        for f in &cad.doc.features[..cad.doc.active_len()] {
            let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
            if cad.doc.consumer_of(f.id).is_some() {
                continue;
            }
            let Some(q) = cad.out.frames.get(&f.id).and_then(|fr| vi.on_frame(s, fr)) else { continue };
            if sketch.live_entities().any(|(i, e)| !matches!(e.kind, EntityKind::Point { .. }) && e.reference.is_none() && sketch.distance_to_entity(i, q) < vi.px() * 5.0) {
                return Some(Sel::Feature(f.id));
            }
        }
    }
    if cad.sketch.is_none() && !cad.awaiting_sketch_plane {
        for (id, curves) in &cad.out.curves {
            let near = |w: &[DVec3]| seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1])).0 < 6.0;
            if (cad.doc.consumer_of(*id).is_none() || cad.pm.is_some()) && curves.iter().any(|c| c.windows(2).any(near)) {
                return Some(Sel::Feature(*id));
            }
        }
    }
    // Origin
    let o = vi.to_screen(Vec3::ZERO);
    let face = pick_face(cad, vi, s);
    if let Some(e) = pick_edge(cad, vi, s, 6.0, face.map(|f| f.1)) {
        if !waiting_for_plane {
            return Some(Sel::Edge(e));
        }
    }
    let plane = pick_plane(cad, vi, s, waiting_for_plane);
    match (face, plane) {
        (Some(f), Some(p)) => {
            // Planes are drawn translucent: prefer the face unless the plane is in front.
            if p.1 < f.1 - 0.01 && waiting_for_plane { Some(p.0) } else { Some(Sel::Face(f.0)) }
        }
        (Some(f), None) => Some(Sel::Face(f.0)),
        (None, Some(p)) => Some(p.0),
        (None, None) => (o.distance(s) < 8.0).then_some(Sel::Origin),
    }
}

/// Part of the model under the cursor while sketching.
#[derive(Clone, Copy, Debug)]
pub struct ModelHit {
    pub edge: usize,
    pub spot: EdgeSpot,
    pub pos: DVec2,
    pub world: DVec3,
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

pub fn pick_model(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame) -> Option<ModelHit> {
    let face = pick_face(cad, vi, s).map(|x| x.1);
    let slack = cad.model_extent() * 0.01 + 0.05;
    let mut best: Option<(f32, usize, EdgeSpot, DVec3)> = None;
    for (i, e) in cad.out.edges.iter().enumerate() {
        if cad.body_hidden(e.solid) {
            continue;
        }
        for (spot, p) in edge_spots(e) {
            let dist = vi.to_screen_d(p).distance(s);
            let visible = face.is_none_or(|d| vi.depth(p.as_vec3()) <= d + slack);
            if dist < 8.0 && visible && best.is_none_or(|b| dist < b.0 - 0.01) {
                best = Some((dist, i, spot, p));
            }
        }
    }
    if let Some((_, edge, spot, world)) = best {
        let info = &cad.out.edges[edge];
        if let Some(pos) = mendy_document::sketch_ops::reference_point(spot, &info.edge_ref(), &info.fine, f) {
            return Some(ModelHit { edge, spot, pos, world });
        }
    }
    let edge = pick_edge(cad, vi, s, 6.0, face)?;
    let info = &cad.out.edges[edge];
    mendy_document::sketch_ops::project_edge(&info.fine, f).ok()?;
    let q = vi.on_frame(s, f)?;
    let mut near: Option<(f64, DVec2, DVec3)> = None;
    for w in info.fine.windows(2) {
        let (a, b) = (f.to_local(w[0]), f.to_local(w[1]));
        let t = ((q - a).dot(b - a) / (b - a).length_squared().max(1e-18)).clamp(0.0, 1.0);
        let p = a + (b - a) * t;
        if near.is_none_or(|n| p.distance(q) < n.0) {
            near = Some((p.distance(q), p, w[0].lerp(w[1], t)));
        }
    }
    let (_, pos, world) = near?;
    Some(ModelHit { edge, spot: EdgeSpot::Edge, pos, world })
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
