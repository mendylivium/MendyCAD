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
    vi.over_viewport = vi.cursor.is_some_and(|c| layout.viewport.contains(c)) && !layout.pointer_over_ui && !layout.over_selector;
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
    let index = cad.pick_index.get(&cad.out, cad.out_version);
    // Start the ray in front of every face, so that each can be hit.
    let back = index.ray_back(vi);
    let o = o - d * back;
    let m = &cad.out.mesh;
    // Hidden, or seen through: clicks go past it (Change Transparency),
    // unless Shift is held or nothing else is behind it.
    let cut = |t: f32| cad.eval.section.as_ref().is_some_and(|s| s.removed((o + d * t).as_dvec3()));
    let hit = |through: bool| {
        let skip = |ti: usize| cad.out.faces.get(m.tri_face[ti]).is_some_and(|f| cad.body_hidden(f.solid) || (through && cad.clicked_through(f.solid)));
        index.nearest_hit(m, o, d, |ti, t| !skip(ti) && !cut(t)).map(|(ti, t)| (m.tri_face[ti], t)).filter(|b| b.0 != usize::MAX)
    };
    let best = hit(true).or_else(|| if see_through_any(cad) { hit(false) } else { None });
    best.map(|(f, t)| (f, t - back))
}

/// Are transparent components clicked through here at all?
fn see_through_any(cad: &Cad) -> bool {
    !cad.shift_pick && cad.see_through.contains(&true)
}

/// May the edges of transparent components be picked at this point: Shift
/// is held, or no other face is under the cursor.
fn see_through_edges(cad: &Cad, vi: &ViewInfo, s: Vec2) -> bool {
    !see_through_any(cad) || pick_face(cad, vi, s).is_none_or(|(f, _)| cad.out.faces.get(f).is_some_and(|f| cad.body_see_through(f.solid)))
}

/// The same as [`pick_face`], one triangle after another: what the boxes
/// must agree with.
#[cfg(test)]
pub fn pick_face_slowly(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<(usize, f32)> {
    let (o, d) = vi.ray(s);
    let back = cad.pick_index.get(&cad.out, cad.out_version).ray_back(vi);
    let o = o - d * back;
    let m = &cad.out.mesh;
    let mut best: Option<(usize, f32)> = None;
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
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

/// Every face under the cursor, nearest first, also those behind others
/// and those of transparent components (Select Other).
pub fn faces_under(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Vec<usize> {
    let (o, d) = vi.ray(s);
    let back = cad.pick_index.get(&cad.out, cad.out_version).ray_back(vi);
    let o = o - d * back;
    let m = &cad.out.mesh;
    let mut hits: Vec<(usize, f32)> = vec![];
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
        let f = m.tri_face[ti];
        if cad.out.faces.get(f).is_none_or(|x| cad.body_hidden(x.solid)) {
            continue;
        }
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        if let Some(t) = ray_tri(o, d, v(tri[0]), v(tri[1]), v(tri[2])) {
            let cut = cad.eval.section.as_ref().is_some_and(|c| c.removed((o + d * t).as_dvec3()));
            if t > 0.0 && !cut {
                hits.push((f, t));
            }
        }
    }
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<usize> = vec![];
    for (f, _) in hits {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// [`PickIndex`] of the model shown, made when it is first wanted after the
/// model changed.
#[derive(Default)]
pub struct PickCache(std::sync::Mutex<Option<std::sync::Arc<PickIndex>>>, std::sync::Mutex<Option<(PickKey, bevy::platform::time::Instant, Vec2)>>);

type PickKey = (u64, usize, usize, usize, usize);

impl PickCache {
    /// Should what is under a cursor that stays where it is wait? Right
    /// after a change of the model, yes: when an AI puts one component after
    /// another into a big assembly, making the index anew for each took
    /// longer than all the rest.
    pub fn wait(&self, out: &mendy_kernel::BuildOutput, version: u64, cur: Vec2) -> bool {
        let key = PickIndex::key_of(out, version);
        if self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|i| i.key == key) {
            return false;
        }
        let mut seen = self.1.lock().unwrap_or_else(|e| e.into_inner());
        match *seen {
            Some((k, since, at)) if k == key => at == cur && since.elapsed().as_millis() < 150,
            // The user is pointing at something.
            Some((_, _, at)) if at != cur => false,
            _ => {
                *seen = Some((key, bevy::platform::time::Instant::now(), cur));
                true
            }
        }
    }

    pub fn get(&self, out: &mendy_kernel::BuildOutput, version: u64) -> std::sync::Arc<PickIndex> {
        let key = PickIndex::key_of(out, version);
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref().filter(|i| i.key == key) {
            Some(i) => i.clone(),
            None => {
                let i = std::sync::Arc::new(PickIndex::new(out, key));
                *slot = Some(i.clone());
                i
            }
        }
    }
}

/// A box tree over the triangles of the model, and a box around each edge,
/// so that a pick looks only at what is near the ray or the cursor instead
/// of at every triangle and every edge segment.
pub struct PickIndex {
    key: PickKey,
    nodes: Vec<BoxNode>,
    /// Triangles in the order of the leaves.
    tris: Vec<u32>,
    edges: Vec<(Vec3, Vec3)>,
}

/// A leaf (`n > 0`) holds `tris[first..first + n]`; an inner node has its
/// two children at `first` and `first + 1`.
struct BoxNode {
    lo: Vec3,
    hi: Vec3,
    first: u32,
    n: u32,
}

impl PickIndex {
    fn key_of(out: &mendy_kernel::BuildOutput, version: u64) -> (u64, usize, usize, usize, usize) {
        (version, out.mesh.positions.as_ptr() as usize, out.mesh.positions.len(), out.mesh.indices.len(), out.edges.len())
    }

    fn new(out: &mendy_kernel::BuildOutput, key: (u64, usize, usize, usize, usize)) -> PickIndex {
        let m = &out.mesh;
        let n = m.indices.len() / 3;
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        let boxes: Vec<(Vec3, Vec3)> = m.indices.chunks_exact(3).map(|t| (v(t[0]).min(v(t[1])).min(v(t[2])), v(t[0]).max(v(t[1])).max(v(t[2])))).collect();
        let mid: Vec<Vec3> = boxes.iter().map(|b| (b.0 + b.1) * 0.5).collect();
        let mut tris: Vec<u32> = (0..n as u32).collect();
        let mut nodes = vec![BoxNode { lo: Vec3::ZERO, hi: Vec3::ZERO, first: 0, n: 0 }];
        let mut todo = vec![(0usize, 0usize, n)];
        while let Some((at, s, e)) = todo.pop() {
            let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            let (mut clo, mut chi) = (lo, hi);
            for &t in &tris[s..e] {
                lo = lo.min(boxes[t as usize].0);
                hi = hi.max(boxes[t as usize].1);
                clo = clo.min(mid[t as usize]);
                chi = chi.max(mid[t as usize]);
            }
            // A little larger than the triangles, so that rounding never
            // turns away a ray that the triangle test takes.
            let pad = (hi - lo).max_element() * 1e-4 + lo.abs().max(hi.abs()).max_element() * 1e-5 + 1e-9;
            let (lo, hi) = (lo - Vec3::splat(pad), hi + Vec3::splat(pad));
            let spread = chi - clo;
            let axis = if spread.x >= spread.y && spread.x >= spread.z { 0 } else if spread.y >= spread.z { 1 } else { 2 };
            if e - s <= 4 || spread[axis] <= 0.0 {
                nodes[at] = BoxNode { lo, hi, first: s as u32, n: (e - s) as u32 };
                continue;
            }
            let half = (s + e) / 2;
            tris[s..e].select_nth_unstable_by(half - s, |a, b| mid[*a as usize][axis].total_cmp(&mid[*b as usize][axis]));
            let kids = nodes.len();
            nodes.push(BoxNode { lo: Vec3::ZERO, hi: Vec3::ZERO, first: 0, n: 0 });
            nodes.push(BoxNode { lo: Vec3::ZERO, hi: Vec3::ZERO, first: 0, n: 0 });
            nodes[at] = BoxNode { lo, hi, first: kids as u32, n: 0 };
            todo.push((kids, s, half));
            todo.push((kids + 1, half, e));
        }
        if n == 0 {
            nodes.clear();
        }
        let edges = out
            .edges
            .iter()
            .map(|e| e.points.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(p.as_vec3()), hi.max(p.as_vec3()))))
            .collect();
        PickIndex { key, nodes, tris, edges }
    }

    /// How far before the target plane a ray starts so that it is in front
    /// of every triangle: from the eye in a perspective view; in a parallel
    /// one just before the nearest corner of the model, not so far that the
    /// sums lose their precision (from 100 000 away, a ray could meet a
    /// triangle it passes by).
    pub fn ray_back(&self, vi: &ViewInfo) -> f32 {
        if let Some(e) = vi.eye {
            return e;
        }
        let Some(root) = self.nodes.first() else { return 1.0 };
        let near = (0..8)
            .map(|k| Vec3::new(if k & 1 == 0 { root.lo.x } else { root.hi.x }, if k & 2 == 0 { root.lo.y } else { root.hi.y }, if k & 4 == 0 { root.lo.z } else { root.hi.z }))
            .map(|p| -vi.depth(p))
            .fold(0.0f32, f32::max);
        near + 1.0 + (root.hi - root.lo).length() * 0.01
    }

    /// The nearest triangle the ray `o + d·t` meets at `t > 0` that `take`
    /// lets through: (triangle, t). Of two as near, the first triangle, as a
    /// scan of all of them in order would give.
    pub fn nearest_hit(&self, m: &mendy_kernel::RenderMesh, o: Vec3, d: Vec3, take: impl Fn(usize, f32) -> bool) -> Option<(usize, f32)> {
        let mut best: Option<(usize, f32)> = None;
        let Some(root) = self.nodes.first() else { return None };
        let mut todo: Vec<&BoxNode> = Vec::with_capacity(64);
        if ray_box(o, d, root.lo, root.hi, f32::INFINITY).is_some() {
            todo.push(root);
        }
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        while let Some(node) = todo.pop() {
            let far = best.map_or(f32::INFINITY, |b| b.1);
            if node.n > 0 {
                for &t in &self.tris[node.first as usize..(node.first + node.n) as usize] {
                    let ti = t as usize;
                    let tri = &m.indices[ti * 3..ti * 3 + 3];
                    let Some(h) = ray_tri(o, d, v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
                    let nearer = best.is_none_or(|b| h < b.1 || (h == b.1 && ti < b.0));
                    if h > 0.0 && nearer && take(ti, h) {
                        best = Some((ti, h));
                    }
                }
                continue;
            }
            let a = &self.nodes[node.first as usize];
            let b = &self.nodes[node.first as usize + 1];
            let (ta, tb) = (ray_box(o, d, a.lo, a.hi, far), ray_box(o, d, b.lo, b.hi, far));
            // The nearer box last, so that it is looked at first.
            match (ta, tb) {
                (Some(x), Some(y)) if x <= y => todo.extend([b, a]),
                (Some(_), Some(_)) => todo.extend([a, b]),
                (Some(_), None) => todo.push(a),
                (None, Some(_)) => todo.push(b),
                (None, None) => {}
            }
        }
        best
    }

    /// Whether no segment of edge `e` can come within `reach` pixels of `s`:
    /// its box, seen from the camera, is that far away. Never true for a box
    /// that reaches to or behind the eye.
    pub fn edge_far(&self, e: usize, vi: &ViewInfo, s: Vec2, reach: f32) -> bool {
        let Some(&(lo, hi)) = self.edges.get(e) else { return false };
        if lo.x > hi.x {
            return true;
        }
        let (mut a, mut b) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for k in 0..8 {
            let p = Vec3::new(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z });
            if vi.eye.is_some_and(|e| 1.0 + vi.depth(p) / e <= 2e-3) {
                return false;
            }
            let q = vi.to_screen(p);
            a = a.min(q);
            b = b.max(q);
        }
        let gap = Vec2::new((a.x - s.x).max(s.x - b.x).max(0.0), (a.y - s.y).max(s.y - b.y).max(0.0));
        gap.length() >= reach
    }
}

/// Where the ray `o + d·t` enters the box, if it meets it at a `t` below `far`
/// (and not wholly behind its start).
fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3, far: f32) -> Option<f32> {
    let (mut t0, mut t1) = (f32::NEG_INFINITY, far);
    for k in 0..3 {
        if d[k] == 0.0 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    (t0 <= t1 && t1 >= 0.0).then_some(t0)
}

/// While a part is edited in its assembly: the flat face of another
/// component under the cursor, as its center and outward normal, and its
/// depth as [`pick_face`] gives it.
pub fn pick_ghost_face(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<(DVec3, DVec3, f32, usize)> {
    let (f, t) = pick_ghost_face_any(cad, vi, s)?;
    let face = cad.ghost.as_ref()?.faces.get(f).filter(|x| x.planar)?;
    Some((face.center, face.normal, t, f))
}

/// The face of another component under the cursor, flat or not, and its
/// depth as [`pick_face`] gives it. Components made transparent in the
/// assembly are looked through, as there, unless Shift is held or nothing
/// else is behind them.
pub fn pick_ghost_face_any(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<(usize, f32)> {
    let g = cad.ghost.as_ref()?;
    let (o, d) = vi.ray(s);
    let index = cad.ghost_index.get(g, 0);
    let back = index.ray_back(vi);
    let o = o - d * back;
    let m = &g.mesh;
    let clear = ghost_clear(cad, g);
    let hit = |through: bool| {
        let skip = |ti: usize| g.faces.get(m.tri_face[ti]).is_none_or(|f| through && clear.get(f.solid).copied().unwrap_or(false));
        index.nearest_hit(m, o, d, |ti, _| !skip(ti)).map(|(ti, t)| (m.tri_face[ti], t - back))
    };
    let look_through = !cad.shift_pick && clear.contains(&true);
    hit(look_through).or_else(|| if look_through { hit(false) } else { None })
}

/// Which bodies around the part edited are of transparent components.
fn ghost_clear(cad: &Cad, g: &mendy_kernel::BuildOutput) -> Vec<bool> {
    let Some(a) = cad.asm.as_ref() else { return vec![] };
    g.labels.iter().map(|l| a.a.comp(l.comp).is_some_and(|c| c.transparent)).collect()
}

/// The flat face of another component that a click here is for, editing a
/// part in its assembly. The others are seen through there, so a click goes
/// through them to the part itself, and is for one of them where the part is
/// not behind it, or with Shift. An edge of the part comes first.
pub fn ghost_face_meant(cad: &Cad, vi: &ViewInfo, s: Vec2, hit: Option<Sel>) -> Option<(usize, DVec3, DVec3)> {
    if cad.ghost.is_none() || cad.replane.is_some() || cad.sketch.is_some() || matches!(hit, Some(Sel::Edge(_))) {
        return None;
    }
    let own = pick_face(cad, vi, s).map(|f| f.1);
    pick_ghost_face(cad, vi, s).filter(|g| own.is_none_or(|o| cad.shift_pick && g.2 < o)).map(|g| (g.3, g.0, g.1))
}

/// Convert Entities, editing a part in its assembly: the edges of the other
/// components (into the ghost's edges) that a click here takes, or why it
/// takes none. None when the click is for the part itself.
pub fn ghost_convert_at(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame, hit: Option<Sel>) -> Option<Result<Vec<usize>, String>> {
    use mendy_document::sketch_ops::project_edge;
    let g = cad.ghost.as_ref()?;
    let project = |i: usize| g.edges.get(i).map_or(Err(String::new()), |e| project_edge(&e.fine, f).map(|_| ()));
    let over = match hit {
        Some(Sel::Edge(_)) => return None,
        Some(Sel::Face(_)) => true,
        _ => false,
    };
    // An edge over a face of this part: the edge.
    if let Some(i) = ghost_edge_at(cad, vi, s).filter(|i| over && project(*i).is_ok()) {
        return Some(Ok(vec![i]));
    }
    let near = pick_ghost(cad, vi, s, f).map(|g| g.3);
    // A face in front of this part's and away from the edges: all its edges.
    if near.is_none() {
        let own = pick_face(cad, vi, s).map(|f| f.1);
        if let Some((face, _)) = pick_ghost_face_any(cad, vi, s).filter(|g| own.is_none_or(|o| g.1 < o)) {
            let edges: Vec<usize> = g.faces[face].edges.iter().copied().filter(|e| project(*e).is_ok()).collect();
            return Some(if edges.is_empty() { Err("None of the edges of this face can be converted to this sketch.".into()) } else { Ok(edges) });
        }
    }
    near.filter(|_| !over).map(|i| project(i).map(|_| vec![i]))
}

pub fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-9 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    (p.distance(a + ab * t), t)
}

/// Closest visible edge within `tol` pixels.
pub fn pick_edge(cad: &Cad, vi: &ViewInfo, s: Vec2, tol: f32, face_depth: Option<f32>) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    let index = cad.pick_index.get(&cad.out, cad.out_version);
    let reach = tol * vi.reach.max(1.0);
    let see = see_through_edges(cad, vi, s);
    for (ei, e) in cad.out.edges.iter().enumerate() {
        if cad.body_hidden(e.solid) || (!see && cad.body_see_through(e.solid)) {
            continue;
        }
        // Too far from the cursor, or from what is already nearer.
        if index.edge_far(ei, vi, s, best.map_or(reach, |b| b.1.min(reach))) {
            continue;
        }
        for w in e.points.windows(2) {
            if cad.eval.section.as_ref().is_some_and(|s| s.removed(w[0].lerp(w[1], 0.5))) {
                continue;
            }
            let (a, b) = (w[0].as_vec3(), w[1].as_vec3());
            let (dist, t) = seg_dist(s, vi.to_screen(a), vi.to_screen(b));
            if dist < reach && best.is_none_or(|bb| dist < bb.1) {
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

/// What the view turns about, picked with a middle click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
    Point(Vec3),
    /// A straight edge: a point of it and its direction.
    Axis(Vec3, Vec3),
}

/// The pivot under the cursor: a vertex, a straight edge (turned about as
/// an axis), the nearest point of a curved edge, or the point of a face.
pub fn pick_pivot(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<Pivot> {
    let face = pick_face(cad, vi, s);
    if let Some(e) = pick_edge(cad, vi, s, 6.0, face.map(|f| f.1)).and_then(|e| cad.out.edges.get(e)) {
        let (Some(a), Some(b)) = (e.points.first(), e.points.last()) else { return None };
        for p in [a, b] {
            if vi.to_screen_d(*p).distance(s) < 8.0 * vi.reach {
                return Some(Pivot::Point(p.as_vec3()));
            }
        }
        let len = a.distance(*b);
        let straight = len > 1e-9 && e.points.iter().all(|p| (*p - *a).cross(*b - *a).length() <= 1e-6 * len * len);
        if straight {
            return Some(Pivot::Axis(a.as_vec3(), (*b - *a).normalize().as_vec3()));
        }
        let near = e.points.windows(2).map(|w| {
            let (d, t) = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
            (d, w[0].lerp(w[1], t as f64))
        });
        return near.min_by(|x, y| x.0.total_cmp(&y.0)).map(|n| Pivot::Point(n.1.as_vec3()));
    }
    let (_, t) = face?;
    let (o, d) = vi.ray(s);
    Some(Pivot::Point(o + d * t))
}

/// The same as [`pick_edge`], every segment of every edge: what the boxes
/// must agree with.
#[cfg(test)]
pub fn pick_edge_slowly(cad: &Cad, vi: &ViewInfo, s: Vec2, tol: f32, face_depth: Option<f32>) -> Option<usize> {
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
            let seen = waiting_for_plane && (cad.doc.visible(f.id) || !crate::assembly::layout::active(cad)) || cad.show_ref_planes && cad.doc.visible(f.id) || cad.is_selected(sel) || cad.hover == Some(sel);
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
    let points = crate::extra_ui::wants_point(cad);
    // The Plane command takes planes, and edges, axes and points as well; a
    // miter flange begins at an edge too.
    let only_planes = waiting_for_plane && !crate::extra_ui::wants_any(cad) && !crate::extra_ui::begins_at_edge(cad);
    // Visible sketches are drawn on top, so they are picked first.
    if other && cad.sketch.is_none() && !cad.awaiting_sketch_plane {
        for f in &cad.doc.features[..cad.doc.active_len()] {
            let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
            if !crate::extra_ui::sketch_shown(cad, f.id) {
                continue;
            }
            let Some(q) = cad.out.frames.get(&f.id).and_then(|fr| vi.on_frame(s, fr)) else { continue };
            if points {
                // The ends and centers of what is drawn, and points.
                let near = sketch.live_entities().filter(|(_, e)| e.reference.is_none()).flat_map(|(i, _)| sketch.entity_points(i)).map(|p| (p, sketch.p(p).distance(q))).filter(|x| x.1 < vi.tol() * 7.0).min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((p, _)) = near {
                    return Some(Sel::SketchPoint(f.id, p));
                }
            }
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
    if other && cad.sketch.is_none() && !only_planes {
        for (id, p) in &cad.out.points {
            if cad.doc.visible(*id) && vi.to_screen_d(*p).distance(s) < 8.0 {
                return Some(Sel::Feature(*id));
            }
        }
        if let Some(id) = crate::connect_ui::hit(cad, vi, s) {
            return Some(Sel::Feature(id));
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
    if other && cad.sketch.is_none() && !only_planes {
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
            if !only_planes && (!flt.only_vertices() || at_end) {
                return Some(Sel::Edge(e));
            }
        }
    }
    if !flt.takes_face() && !waiting_for_plane {
        return None;
    }
    let plane = if other { pick_plane(cad, vi, s, waiting_for_plane) } else { None };
    if waiting_for_plane && !only_planes {
        // The outline of a plane, where it is drawn over the model; inside
        // it the model comes first.
        let edge = |f: &Frame, ext: f32| vi.on_frame(s, f).is_some_and(|p| (p.x.abs().max(p.y.abs()) - ext as f64 * 0.5).abs() < vi.tol() * 5.0);
        if let Some((sel, ..)) = visible_planes(cad, true).into_iter().find(|(_, f, ext)| edge(f, *ext)) {
            return Some(sel);
        }
    }
    match (face, plane) {
        (Some(f), Some(p)) => {
            // Planes are drawn translucent: prefer the face unless the plane is in front.
            if p.1 < f.1 - 0.01 && only_planes { Some(p.0) } else { Some(Sel::Face(f.0)) }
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

/// The points of an edge worth snapping to from a sketch: those above, where
/// it goes through the sketch plane, and the quadrants of a round one, as the
/// sketch's axes see them.
pub fn sketch_spots(e: &mendy_kernel::EdgeInfo, f: &Frame) -> Vec<(EdgeSpot, DVec3)> {
    let mut v = edge_spots(e);
    let r = e.edge_ref();
    let through = mendy_document::sketch_ops::piercings(&e.fine, f);
    // At the height of the edge, which may be off the sketch plane; seen from
    // its side, at that of its middle.
    let (lo, hi) = e.points.iter().map(|p| (*p - f.origin).dot(f.normal())).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), h| (a.min(h), b.max(h)));
    let up = if lo <= hi { (lo + hi) * 0.5 } else { 0.0 };
    for k in 0..4 {
        if let Some(p) = mendy_document::sketch_ops::reference_point(EdgeSpot::Quadrant(k), &r, &e.fine, f) {
            let p = f.to_world(p) + f.normal() * up;
            if through.iter().all(|q| q.distance(p) > 1e-5) {
                v.push((EdgeSpot::Quadrant(k), p));
            }
        }
    }
    v.extend(through.into_iter().take(250).enumerate().map(|(k, p)| (EdgeSpot::Pierce(k as u8), p)));
    v
}

/// Can a place on what is around be picked at the cursor? Components that are
/// not seen through (around a sketch of the assembly) hide what is behind.
fn ghost_seen<'a>(cad: &'a Cad, vi: &'a ViewInfo, s: Vec2) -> impl Fn(DVec3) -> bool + 'a {
    let front = if cad.ghost_tint.is_empty() || cad.display == crate::state::DisplayStyle::Wireframe { None } else { pick_ghost_face_any(cad, vi, s).map(|f| f.1) };
    let slack = cad.model_extent() * 0.01 + 0.05;
    move |p| front.is_none_or(|d| vi.depth(p.as_vec3()) <= d + slack)
}

/// While a part is edited in its assembly, the other components (seen
/// through): the vertex, middle or center, else the point of an edge, near
/// the cursor, on the sketch plane. Whether it is a vertex, middle or center,
/// the marks to show on that edge, and the edge (into the ghost's edges).
pub fn pick_ghost(cad: &Cad, vi: &ViewInfo, s: Vec2, f: &Frame) -> Option<(DVec2, bool, Vec<(DVec3, bool)>, usize)> {
    let g = cad.ghost.as_ref()?;
    let seen = ghost_seen(cad, vi, s);
    let mut spot: Option<(f32, usize, DVec3)> = None;
    let mut near: Option<(f32, usize, DVec3)> = None;
    for (i, e) in g.edges.iter().enumerate() {
        for (_, p) in edge_spots(e) {
            let d = vi.to_screen_d(p).distance(s);
            if d < 9.0 * vi.reach.max(1.0) && spot.is_none_or(|b| d < b.0) && seen(p) {
                spot = Some((d, i, p));
            }
        }
        for w in e.fine.windows(2) {
            let (d, t) = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
            if d < 9.0 * vi.reach.max(1.0) && near.is_none_or(|b| d < b.0) && seen(w[0].lerp(w[1], t as f64)) {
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
    let seen = ghost_seen(cad, vi, s);
    let reach = 6.0 * vi.reach.max(1.0);
    let mut best: Option<(f32, usize)> = None;
    for (i, e) in g.edges.iter().enumerate() {
        for w in e.fine.windows(2) {
            let (d, t) = seg_dist(s, vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
            if d < reach && best.is_none_or(|b| d < b.0) && seen(w[0].lerp(w[1], t as f64)) {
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
    // Splines are converted, but not snapped on.
    let (_, edge, world) = edges.into_iter().find(|e| project_edge(&cad.out.edges[e.1].fine, f).is_ok_and(|g| !g.is_spline()))?;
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
