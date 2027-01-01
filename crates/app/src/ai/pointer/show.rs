//! What a command made, shown as it comes to be: a sketch is drawn line by
//! line, an extrusion grows out of it, new faces light up, components go to
//! their places and the views of a drawing appear one after another. The
//! model itself is finished already: only its picture is held back.

use std::collections::HashSet;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mendy_document::assembly::Pose;
use mendy_document::profile::{Region, fill_triangles, loop_polygon, regions};
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::{DQuat, DVec2, DVec3, EndCondition, FeatureId, FeatureKind, Frame};
use mendy_kernel::RenderMesh;

use crate::scene::{Dashed, Dims, Overlay, dim_geometry, entity_polyline, solid_head};
use crate::state::{Cad, DisplayStyle};
use crate::view::ViewInfo;

/// More triangles than this are not drawn twice.
const MOST_TRIS: usize = 300_000;

/// The model before a command, to tell what is new.
pub struct Before {
    features: HashSet<FeatureId>,
    faces: Vec<(DVec3, DVec3, Option<f64>, f64)>,
    mesh: Option<Old>,
    poses: Vec<(u32, Pose)>,
    views: HashSet<(usize, u32)>,
    shape: u64,
}

/// The picture of the model as it was.
pub struct Old {
    mesh: RenderMesh,
    colors: Vec<[f32; 4]>,
    edges: Vec<Vec<Vec3>>,
}

fn sheet(cad: &Cad) -> usize {
    cad.drawing.as_ref().map_or(0, |d| d.d.active)
}

fn views(cad: &Cad) -> Vec<(usize, u32)> {
    let n = sheet(cad);
    cad.drawing.as_ref().filter(|_| cad.in_drawing).map_or(vec![], |d| d.d.sheet().views.iter().map(|v| (n, v.id)).collect())
}

fn flat_color(cad: &Cad) -> [f32; 4] {
    let [r, g, b] = cad.doc.color;
    let c = Color::srgb(r, g, b).to_linear();
    [c.red, c.green, c.blue, 1.0]
}

fn poses(cad: &Cad) -> Vec<(u32, Pose)> {
    cad.asm.as_ref().filter(|_| cad.in_assembly()).map_or(vec![], |a| a.a.comps.iter().map(|c| (c.id, c.pose)).collect())
}

impl Before {
    /// `grows`: the command makes something that is shown growing, for which
    /// the old picture is needed.
    pub fn of(cad: &Cad, grows: bool) -> Before {
        let plain = matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded) && cad.eval.section.is_none() && cad.eval.tri_colors.is_empty() && !cad.sim.showing() && !cad.cam.showing() && !cad.hidden.contains(&true) && !cad.in_assembly();
        let n = cad.out.mesh.tri_face.len();
        let mesh = (grows && plain && n <= MOST_TRIS).then(|| Old {
            colors: if cad.tint.len() == n { cad.tint.clone() } else { vec![flat_color(cad); n] },
            edges: if cad.display == DisplayStyle::ShadedEdges { cad.out.edges.iter().map(|e| e.points.iter().map(|p| p.as_vec3()).collect()).collect() } else { vec![] },
            mesh: RenderMesh { positions: cad.out.mesh.positions.clone(), normals: cad.out.mesh.normals.clone(), indices: cad.out.mesh.indices.clone(), tri_face: cad.out.mesh.tri_face.clone() },
        });
        Before {
            features: cad.doc.features.iter().map(|f| f.id).collect(),
            faces: if cad.in_assembly() { vec![] } else { cad.out.faces.iter().map(|f| (f.center, f.normal, f.radius, f.area)).collect() },
            mesh,
            poses: poses(cad),
            views: views(cad).into_iter().collect(),
            shape: cad.shape_version,
        }
    }

    pub fn into_old(self) -> Option<Old> {
        self.mesh
    }

    /// The faces that were not there: neither as they are now, nor larger or
    /// smaller (a face with a new hole in it is still that face).
    fn new_faces(&self, cad: &Cad) -> Vec<usize> {
        let size = cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b)).max(1e-6);
        let near = 1e-5 * size + 1e-6;
        let was = |f: &mendy_kernel::FaceInfo| {
            self.faces.iter().any(|(c, n, r, a)| match (f.radius, r) {
                (None, None) if f.planar => n.dot(f.normal) > 0.99999 && (*c - f.center).dot(f.normal).abs() < near,
                (Some(x), Some(y)) => (x - y).abs() < near && c.distance(f.center) < near.max(x * 0.05),
                (None, None) => c.distance(f.center) < near && (a - f.area).abs() < 1e-3 * a.abs().max(1e-6),
                _ => false,
            })
        };
        cad.out.faces.iter().enumerate().filter(|(_, f)| !was(f)).map(|(i, _)| i).collect()
    }
}

/// How a profile goes as it grows.
#[derive(Clone, Debug)]
pub enum Way {
    /// Along the normal of its plane, from one distance to another.
    Line(f64, f64),
    /// About an axis (a point and a direction), from one angle to another.
    Turn(DVec3, DVec3, f64, f64),
}

pub struct Solid {
    pub frame: Frame,
    /// The outlines, closed, and the area between them.
    loops: Vec<Vec<DVec2>>,
    area: Vec<[DVec2; 3]>,
    pub way: Way,
    cut: bool,
    color: [f32; 4],
}

impl Solid {
    fn of(frame: Frame, list: &[Region], way: Way, cut: bool, color: [f32; 4]) -> Option<Solid> {
        let loops: Vec<Vec<DVec2>> = list.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).map(loop_polygon).filter(|l| l.len() > 2).collect();
        let area: Vec<[DVec2; 3]> = list.iter().flat_map(fill_triangles).collect();
        (!loops.is_empty() && !area.is_empty() && loops.iter().map(Vec::len).sum::<usize>() < 6000).then_some(Solid { frame, loops, area, way, cut, color })
    }

    /// The two ends so far, `e` from 0 to 1.
    fn ends(&self, e: f64) -> (f64, f64) {
        let (Way::Line(a, b) | Way::Turn(_, _, a, b)) = self.way;
        // From the sketch plane, or from where it begins.
        let from = 0f64.clamp(a.min(b), a.max(b));
        (from + (a - from) * e, from + (b - from) * e)
    }

    fn at(&self, p: DVec2, s: f64) -> DVec3 {
        let w = self.frame.to_world(p);
        match self.way {
            Way::Line(..) => w + self.frame.normal() * s,
            Way::Turn(o, d, ..) => o + DQuat::from_axis_angle(d, s) * (w - o),
        }
    }

    /// The middle of its front end, for the pointer.
    pub fn tip(&self, e: f64) -> DVec3 {
        let (a, b) = self.ends(e);
        let s = if a.abs() > b.abs() { a } else { b };
        let [p, q, r] = self.area[self.area.len() / 2];
        self.at((p + q + r) / 3.0, s)
    }

    /// Its triangles now, and the lines along its edges.
    pub fn grown(&self, e: f64) -> (Vec<[DVec3; 3]>, Vec<Vec<Vec3>>) {
        let (a, b) = self.ends(e);
        let mut tris = vec![];
        let mut lines = vec![];
        let cap = |s: f64, tris: &mut Vec<[DVec3; 3]>| tris.extend(self.area.iter().map(|t| t.map(|p| self.at(p, s))));
        let ring = |s: f64, lines: &mut Vec<Vec<Vec3>>| {
            lines.extend(self.loops.iter().map(|l| l.iter().chain(l.first()).map(|p| self.at(*p, s).as_vec3()).collect()));
        };
        if self.cut {
            // What is still to be taken out fills the cut up to here.
            for s in [a, b] {
                if s.abs() > 1e-9 || a == b {
                    cap(s, &mut tris);
                    ring(s, &mut lines);
                }
            }
            return (tris, lines);
        }
        cap(a, &mut tris);
        cap(b, &mut tris);
        ring(a, &mut lines);
        ring(b, &mut lines);
        let n = match self.way {
            Way::Line(..) => 1,
            Way::Turn(..) => (((b - a).abs() / 0.15).ceil() as usize).clamp(1, 48),
        };
        for l in &self.loops {
            for (p, q) in l.iter().zip(l.iter().cycle().skip(1)) {
                for i in 0..n {
                    let (s, t) = (a + (b - a) * i as f64 / n as f64, a + (b - a) * (i + 1) as f64 / n as f64);
                    let c = [self.at(*p, s), self.at(*q, s), self.at(*q, t), self.at(*p, t)];
                    tris.push([c[0], c[1], c[2]]);
                    tris.push([c[0], c[2], c[3]]);
                }
            }
            // The edges between two walls that meet at a corner.
            for i in 0..l.len() {
                let (p, q, r) = (l[(i + l.len() - 1) % l.len()], l[i], l[(i + 1) % l.len()]);
                if (q - p).normalize_or_zero().dot((r - q).normalize_or_zero()) < 0.9 {
                    lines.push((0..=n).map(|k| self.at(q, a + (b - a) * k as f64 / n as f64).as_vec3()).collect());
                }
            }
        }
        (tris, lines)
    }
}

pub enum What {
    /// The lines of a sketch: which, from when to when.
    Sketch { id: FeatureId, lines: Vec<(usize, f32, f32)>, dims: Vec<(usize, f32)> },
    Grow(Solid),
    /// The faces that are new.
    Flash(Vec<[Vec3; 3]>),
    /// Components on their way, from where they were.
    Move(Vec<(u32, Pose)>),
    /// The views of a sheet, one after another.
    Views(Vec<u32>),
}

pub struct Show {
    pub what: What,
    pub t: f32,
    pub total: f32,
    /// What it is about: for the view to follow. Without a turn of its own,
    /// it is looked at from where one is.
    pub about: Option<(DVec3, DVec3)>,
    pub square_to: Option<Frame>,
}

impl Show {
    fn new(what: What, total: f32) -> Show {
        Show { what, t: 0.0, total, about: None, square_to: None }
    }

    /// 0 to 1, slower at both ends.
    pub fn eased(&self) -> f64 {
        let x = (self.t / self.total.max(1e-3)).clamp(0.0, 1.0) as f64;
        x * x * (3.0 - 2.0 * x)
    }
}

/// The box around points.
pub fn around(points: impl Iterator<Item = DVec3>) -> Option<(DVec3, DVec3)> {
    points.fold(None, |b: Option<(DVec3, DVec3)>, p| Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p)))))
}

/// A line and its length on paper, to be drawn with a pen.
fn sketch_show(cad: &Cad, id: FeatureId) -> Option<Show> {
    let sk = cad.doc.sketch(id)?;
    let frame = *cad.out.frames.get(&id)?;
    let list: Vec<(usize, f64)> = sk.live_entities().filter(|(_, e)| e.reference.is_none() && !matches!(e.kind, EntityKind::Point { .. })).map(|(i, _)| (i, entity_polyline(sk, i).windows(2).map(|w| w[0].distance(w[1])).sum::<f64>())).collect();
    let all: f64 = list.iter().map(|l| l.1).sum();
    if list.is_empty() || !(all > 0.0) || !all.is_finite() {
        return None;
    }
    // Long lines take longer, but not in proportion; many are drawn faster.
    let mean = all / list.len() as f64;
    let mut times: Vec<f32> = list.iter().map(|l| ((l.1 / mean).sqrt() as f32).clamp(0.5, 1.8) * 0.34).collect();
    let sum: f32 = times.iter().sum();
    if sum > 5.0 {
        times.iter_mut().for_each(|t| *t *= 5.0 / sum);
    }
    let mut at = 0.0;
    let lines: Vec<(usize, f32, f32)> = list.iter().zip(&times).map(|((i, _), t)| { at += t; (*i, at - t, at) }).collect();
    let dims: Vec<usize> = sk.live_constraints().filter(|(_, c)| c.kind.is_dimension()).map(|(i, _)| i).collect();
    let step = (1.4 / dims.len().max(1) as f32).min(0.22);
    let dims: Vec<(usize, f32)> = dims.into_iter().enumerate().map(|(n, i)| (i, at + 0.1 + step * n as f32)).collect();
    let end = dims.last().map_or(at, |d| d.1) + 0.45;
    let about = around(list.iter().flat_map(|(i, _)| entity_polyline(sk, *i)).map(|p| frame.to_world(p)));
    Some(Show { about, square_to: Some(frame), ..Show::new(What::Sketch { id, lines, dims }, end) })
}

fn triangles(cad: &Cad, faces: &[usize]) -> Vec<[Vec3; 3]> {
    let m = &cad.out.mesh;
    let set: HashSet<usize> = faces.iter().copied().collect();
    (0..m.tri_face.len()).filter(|t| set.contains(&m.tri_face[*t])).take(MOST_TRIS).map(|t| [0, 1, 2].map(|k| Vec3::from(m.positions[m.indices[t * 3 + k] as usize]))).collect()
}

/// Does the whole outline lie on a face that was there?
fn on_the_body(old: &RenderMesh, s: &Solid) -> bool {
    let (o, n) = (s.frame.origin.as_vec3(), s.frame.normal().as_vec3());
    let v = |i: u32| Vec3::from(old.positions[i as usize]);
    let near = 1e-3 * old.positions.iter().take(2000).map(|p| Vec3::from(*p).distance(o)).fold(1.0, f32::max);
    let level: Vec<[DVec2; 3]> = old.indices.chunks_exact(3).map(|t| [v(t[0]), v(t[1]), v(t[2])]).filter(|t| t.iter().all(|p| (*p - o).dot(n).abs() < near)).map(|t| t.map(|p| s.frame.to_local(p.as_dvec3()))).collect();
    let inside = |p: DVec2| {
        level.iter().any(|[a, b, c]| {
            let side = |a: DVec2, b: DVec2| (b - a).perp_dot(p - a) / (b - a).length().max(1e-12);
            let (x, y, z) = (side(*a, *b), side(*b, *c), side(*c, *a));
            let near = near as f64;
            (x > -near && y > -near && z > -near) || (x < near && y < near && z < near)
        })
    };
    !level.is_empty() && s.loops.iter().all(|l| l.iter().step_by((l.len() / 12).max(1)).all(|p| inside(*p)))
}

/// The solid a new feature is shown to grow as, if it is a plain one.
fn growing(cad: &Cad, before: &Before, kind: &FeatureKind, fresh: &[[Vec3; 3]]) -> Option<Solid> {
    let old = before.mesh.as_ref()?;
    let (id, cut) = match kind {
        FeatureKind::Extrude { sketch, cut, params } if !params.flip_side && params.draft_deg == 0.0 && params.thin.is_none() && params.contours.is_empty() => (*sketch, *cut),
        FeatureKind::Revolve { sketch, cut: false, edge_axis: None, more, .. } if more.is_plain() => (*sketch, false),
        _ => return None,
    };
    let (sk, frame) = (cad.doc.sketch(id)?, *cad.out.frames.get(&id)?);
    if mendy_document::profile::contours_cross(sk).is_some() {
        return None;
    }
    let list = regions(sk);
    // How far the new faces are from the sketch, on both sides of it.
    let reach = |f: &dyn Fn(DVec3) -> f64| fresh.iter().flatten().map(|p| f(p.as_dvec3())).fold((0.0f64, 0.0f64), |(a, b), x| (a.min(x), b.max(x)));
    let way = match kind {
        FeatureKind::Extrude { params: p, .. } => {
            let n = frame.normal();
            let (lo, hi) = reach(&|q| (q - frame.origin).dot(n));
            if lo == hi {
                return None;
            }
            let plain = p.dir2.is_none() && p.start_offset == 0.0 && p.from.is_none();
            match p.end {
                EndCondition::Blind if plain => if hi >= -lo { Way::Line(0.0, p.depth) } else { Way::Line(-p.depth, 0.0) },
                EndCondition::MidPlane if plain => Way::Line(-p.depth / 2.0, p.depth / 2.0),
                _ if p.dir2.is_some() || p.end == EndCondition::ThroughAllBoth => Way::Line(lo, hi),
                _ => if hi >= -lo { Way::Line(0.0, hi) } else { Way::Line(lo, 0.0) },
            }
        }
        FeatureKind::Revolve { angle_deg, axis, mid_plane, .. } => {
            let e = axis.or_else(|| sk.live_entities().find(|(_, e)| e.construction && matches!(e.kind, EntityKind::Line { .. })).map(|(i, _)| i))?;
            let EntityKind::Line { a, b } = sk.entities.get(e)?.kind else { return None };
            let (a, b) = (frame.to_world(sk.p(a)), frame.to_world(sk.p(b)));
            let (d, full) = ((b - a).normalize_or_zero(), angle_deg.to_radians().clamp(0.0, std::f64::consts::TAU));
            if d == DVec3::ZERO {
                return None;
            }
            if *mid_plane {
                Way::Turn(a, d, -full / 2.0, full / 2.0)
            } else {
                // Which way it went: the side on which the new faces are.
                let out = d.cross(list.first().map(|r| frame.to_world(r.outer.first().map_or(DVec2::ZERO, |s| s.start())) - a)?).normalize_or_zero();
                let side: f64 = fresh.iter().flatten().map(|p| (p.as_dvec3() - a).dot(out)).sum();
                if full > 6.2 || side >= 0.0 { Way::Turn(a, d, 0.0, full) } else { Way::Turn(a, d, -full, 0.0) }
            }
        }
        _ => return None,
    };
    let s = Solid::of(frame, &list, way, cut, flat_color(cad))?;
    // A cut that goes past the edge of the body would hang in the air.
    (!cut || on_the_body(&old.mesh, &s)).then_some(s)
}

/// What to show of a command that was run, one after another.
pub fn shows(cad: &Cad, before: &Before) -> Vec<Show> {
    let mut out = vec![];
    if cad.in_drawing {
        let new: Vec<u32> = views(cad).into_iter().filter(|v| !before.views.contains(v)).map(|v| v.1).collect();
        if !new.is_empty() {
            let each = (3.2 / new.len() as f32).min(0.7);
            out.push(Show::new(What::Views(new.iter().copied().take(40).collect()), each * new.len().min(40) as f32));
        }
        return out;
    }
    if cad.in_assembly() {
        let size = cad.out.bbox.map_or(100.0, |(a, b)| a.distance(b));
        let now = poses(cad);
        let mut from = vec![];
        for (id, p) in &now {
            match before.poses.iter().find(|b| b.0 == *id) {
                Some((_, was)) => {
                    if was.t.distance(p.t) > 1e-6 * size || was.q.angle_between(p.q) > 1e-6 {
                        from.push((*id, *was));
                    }
                }
                // A new one comes in from above.
                None => from.push((*id, Pose { t: p.t + DVec3::Y * size * 0.45, q: p.q })),
            }
        }
        if !from.is_empty() && from.len() <= 400 {
            let about = cad.asm.as_ref().and_then(|a| around(from.iter().filter_map(|f| crate::assembly::middle_of(a, f.0))));
            out.push(Show { about, ..Show::new(What::Move(from), 0.9) });
        }
        return out;
    }
    let new: Vec<_> = cad.doc.features.iter().filter(|f| !before.features.contains(&f.id)).collect();
    for f in new.iter().filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })) {
        out.extend(sketch_show(cad, f.id));
    }
    if cad.shape_version == before.shape {
        return out;
    }
    let fresh = triangles(cad, &before.new_faces(cad));
    if fresh.is_empty() {
        return out;
    }
    let about = around(fresh.iter().flatten().map(|p| p.as_dvec3()));
    let mut made = new.iter().filter(|f| !matches!(f.kind, FeatureKind::Sketch { .. }));
    if let (Some(f), None) = (made.next(), made.next()) {
        if let Some(s) = growing(cad, before, &f.kind, &fresh) {
            out.push(Show { about, ..Show::new(What::Grow(s), 0.95) });
        }
    }
    out.push(Show { about, ..Show::new(What::Flash(fresh), 0.55) });
    out
}

// ---------------------------------------------------------------------
// Drawing it
// ---------------------------------------------------------------------

/// The part of a line that is drawn when `t` of its length is.
pub fn part_of(l: &[DVec2], t: f64) -> Vec<DVec2> {
    let all: f64 = l.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = all * t.clamp(0.0, 1.0);
    let mut out: Vec<DVec2> = l.first().copied().into_iter().collect();
    for w in l.windows(2) {
        let d = w[0].distance(w[1]);
        if d >= left {
            out.push(w[0] + (w[1] - w[0]) * if d > 0.0 { left / d } else { 0.0 });
            break;
        }
        out.push(w[1]);
        left -= d;
    }
    out
}

/// Where the pen is.
pub fn pen(sk: &Sketch, lines: &[(usize, f32, f32)], t: f32) -> Option<DVec2> {
    let (i, a, b) = lines.iter().rev().find(|l| l.1 <= t).or(lines.first())?;
    part_of(&entity_polyline(sk, *i), ((t - a) / (b - a).max(1e-4)) as f64).last().copied()
}

#[derive(Component)]
pub struct Grown(bool);

fn soup(tris: &[[DVec3; 3]], color: [f32; 4]) -> Mesh {
    let n = tris.len() * 3;
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, tris.iter().flatten().map(|p| p.as_vec3().to_array()).collect::<Vec<_>>());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, tris.iter().flat_map(|[a, b, c]| [(*b - *a).cross(*c - *a).normalize_or(DVec3::Z).as_vec3().to_array(); 3]).collect::<Vec<_>>());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; n]);
    mesh.insert_indices(Indices::U32((0..n as u32).collect()));
    mesh
}

/// The normals of a closed solid all point outwards, whichever way its
/// outline goes: turned by where its middle is.
fn outward(tris: &mut [[DVec3; 3]]) {
    let volume: f64 = tris.iter().map(|[a, b, c]| a.dot(b.cross(*c))).sum();
    if volume < 0.0 {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
}

/// Draws what the pilot shows now.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    cad: Res<Cad>,
    vi: Res<ViewInfo>,
    pilot: Res<super::Pilot>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    made: Query<(Entity, &Mesh3d, &Grown)>,
    mut g: Gizmos,
    mut ov: Gizmos<Overlay>,
    mut dash: Gizmos<Dashed>,
    mut dims: Gizmos<Dims>,
) {
    let old = pilot.old();
    let now = pilot.show();
    // The model as it was, in place of the one that is done.
    let has_old = made.iter().any(|m| !m.2.0);
    match old {
        Some(o) if !has_old && !o.mesh.tri_face.is_empty() => {
            let look = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() };
            commands.spawn((Mesh3d(meshes.add(crate::scene::colored(&o.mesh, &o.colors))), MeshMaterial3d(mats.add(look)), Transform::IDENTITY, Grown(false)));
        }
        None if has_old => made.iter().filter(|m| !m.2.0).for_each(|m| commands.entity(m.0).despawn()),
        _ => {}
    }
    for l in old.iter().flat_map(|o| &o.edges) {
        g.linestrip(l.iter().copied(), crate::prefs::edge());
    }
    let mut mesh = None;
    match now.map(|s| (&s.what, s)) {
        Some((What::Grow(solid), s)) => {
            let (mut tris, lines) = solid.grown(s.eased().max(0.002));
            if !solid.cut {
                outward(&mut tris);
            }
            mesh = Some((soup(&tris, solid.color), false));
            if cad.display == DisplayStyle::ShadedEdges {
                lines.into_iter().for_each(|l| g.linestrip(l, crate::prefs::edge()));
            }
        }
        Some((What::Flash(tris), s)) => {
            let fade = (1.0 - s.t / s.total).clamp(0.0, 1.0);
            let c = super::draw::ACCENT.to_linear();
            let tris: Vec<[DVec3; 3]> = tris.iter().map(|t| t.map(|p| p.as_dvec3())).collect();
            mesh = Some((soup(&tris, [c.red, c.green, c.blue, 0.5 * fade]), true));
        }
        Some((What::Sketch { id, lines, dims: numbers }, s)) => {
            if let (Some(sk), Some(frame)) = (cad.doc.sketch(*id), cad.out.frames.get(id)) {
                let w = |p: DVec2| frame.to_world(p).as_vec3();
                for (i, a, b) in lines.iter().filter(|l| l.1 <= s.t) {
                    let l = part_of(&entity_polyline(sk, *i), ((s.t - a) / (b - a).max(1e-4)) as f64);
                    let c = if sk.entity_defined(*i) { crate::prefs::fully() } else { crate::prefs::under() };
                    if sk.entities[*i].construction { dash.linestrip(l.into_iter().map(w), c) } else { ov.linestrip(l.into_iter().map(w), c) }
                }
                for (i, _) in numbers.iter().filter(|d| d.1 <= s.t) {
                    let Some(c) = sk.constraints.get(*i) else { continue };
                    let Some(d) = dim_geometry(sk, &c.kind, c.label) else { continue };
                    let col = crate::prefs::dims();
                    d.lines.iter().for_each(|(a, b)| dims.line(w(*a), w(*b), col));
                    let px = vi.px() * 9.0;
                    for (tip, dir) in &d.arrows {
                        let (t3, n) = (w(*tip), DVec2::new(-dir.y, dir.x));
                        solid_head(&mut dims, t3, w(*tip - *dir * px) - t3, w(*tip + n * px * 0.32) - t3, vi.scale, col);
                    }
                }
            }
        }
        _ => {}
    }
    let has = made.iter().find(|m| m.2.0);
    match (mesh, has) {
        (Some((m, light)), None) => {
            let look = if light {
                StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: crate::scene::LIFT, ..default() }
            } else {
                StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() }
            };
            commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(mats.add(look)), Transform::IDENTITY, bevy::camera::visibility::NoFrustumCulling, Grown(true)));
        }
        // (One kind of show never follows another without a frame between.)
        (Some((m, _)), Some((_, h, _))) => {
            if let Some(mut x) = meshes.get_mut(&h.0) {
                *x = m;
            }
        }
        (None, Some((e, ..))) => commands.entity(e).despawn(),
        (None, None) => {}
    }
}
