//! What a command made, shown as it comes to be: a sketch is drawn line by
//! line, an extrusion grows out of it, new faces light up, components go to
//! their places and the views of a drawing appear one after another. The
//! model itself is finished already: only its picture is held back.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mendy_document::assembly::Pose;
use mendy_document::extra::{Extra, SurfOp};
use mendy_document::profile::{Region, fill_triangles, loop_polygon, regions};
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::{DQuat, DVec2, DVec3, EndCondition, FeatureId, FeatureKind, Frame};
use mendy_kernel::RenderMesh;

use super::plan::Step;
use super::wave::{self, Look, Wave};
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
    volume: f64,
    /// The names of the bodies, and which are surfaces.
    pub bodies: Vec<(String, bool)>,
    views: HashSet<(usize, u32)>,
    shape: u64,
}

/// The picture of the model as it was.
pub struct Old {
    mesh: RenderMesh,
    colors: Vec<[f32; 4]>,
    edges: Vec<Vec<Vec3>>,
    id: u64,
}

fn next_old() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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

#[cfg(test)]
impl Old {
    /// How far it goes.
    pub fn reach(&self) -> Vec3 {
        self.mesh.indices.iter().map(|i| Vec3::from(self.mesh.positions[*i as usize])).fold(Vec3::MIN, Vec3::max)
    }
}

impl Before {
    /// `grows`: the command makes something that is shown growing, for which
    /// the old picture is needed.
    pub fn of(cad: &Cad, grows: bool) -> Before {
        let plain = matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded) && cad.eval.section.is_none() && cad.eval.tri_colors.is_empty() && !cad.sim.showing() && !cad.cam.showing() && !cad.in_assembly();
        let n = cad.out.mesh.tri_face.len();
        let mesh = (grows && plain && n <= MOST_TRIS).then(|| {
            let m = &cad.out.mesh;
            // Without the bodies that are hidden.
            let seen: Vec<usize> = (0..n).filter(|t| cad.out.faces.get(m.tri_face[*t]).is_none_or(|f| !cad.body_hidden(f.solid))).collect();
            let plain = flat_color(cad);
            Old {
                id: next_old(),
                colors: if cad.tint.len() == n { seen.iter().map(|t| cad.tint[*t]).collect() } else { vec![plain; seen.len()] },
                edges: if cad.display == DisplayStyle::ShadedEdges { cad.out.edges.iter().filter(|e| !cad.body_hidden(e.solid)).map(|e| e.points.iter().map(|p| p.as_vec3()).collect()).collect() } else { vec![] },
                mesh: RenderMesh { positions: m.positions.clone(), normals: m.normals.clone(), indices: seen.iter().flat_map(|t| [0, 1, 2].map(|k| m.indices[t * 3 + k])).collect(), tri_face: seen.iter().map(|t| m.tri_face[*t]).collect() },
            }
        });
        Before {
            features: cad.doc.features.iter().map(|f| f.id).collect(),
            faces: if cad.in_assembly() { vec![] } else { cad.out.faces.iter().map(|f| (f.center, f.normal, f.radius, f.area)).collect() },
            mesh,
            poses: poses(cad),
            views: views(cad).into_iter().collect(),
            shape: cad.shape_version,
            volume: cad.out.volume,
            bodies: if cad.in_assembly() { vec![] } else { cad.out.bodies.iter().enumerate().map(|(i, b)| (cad.body_name(i), b.surface)).collect() },
        }
    }

    pub fn new_features(&self, cad: &Cad) -> Vec<FeatureId> {
        cad.doc.features.iter().map(|f| f.id).filter(|id| !self.features.contains(id)).collect()
    }

    pub fn into_old(self) -> Option<Old> {
        self.mesh
    }

    /// The faces that were not there: neither as they are now, nor larger or
    /// smaller (a face with a new hole in it is still that face).
    /// The faces that were not there. One that lost or gained a piece is still
    /// the same; one beside it in the same plane is not.
    fn new_faces(&self, cad: &Cad, split: bool) -> Vec<usize> {
        let size = cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b)).max(1e-6);
        let near = 1e-5 * size + 1e-6;
        let of = |m: &RenderMesh| {
            let mut by: HashMap<usize, Vec<usize>> = HashMap::new();
            m.tri_face.iter().enumerate().for_each(|(t, f)| by.entry(*f).or_default().push(t));
            by
        };
        let corners = |m: &RenderMesh, t: usize| [0, 1, 2].map(|k| Vec3::from(m.positions[m.indices[t * 3 + k] as usize]).as_dvec3());
        let old = self.mesh.as_ref().filter(|_| !split).map(|o| (&o.mesh, of(&o.mesh)));
        let now = of(&cad.out.mesh);
        // Is some of this face where one of those was?
        let over = |i: usize, like: &[usize]| {
            let (Some((m, by)), Some(mine)) = (&old, now.get(&i)) else { return true };
            let n = cad.out.faces[i].normal;
            let area = |[a, b, c]: [DVec3; 3]| (b - a).cross(c - a).length();
            let mut mine: Vec<[DVec3; 3]> = mine.iter().map(|t| corners(&cad.out.mesh, *t)).collect();
            mine.sort_by(|a, b| area(*b).total_cmp(&area(*a)));
            mine.iter().take(8).any(|[a, b, c]| {
                let p = (*a + *b + *c) / 3.0;
                like.iter().filter_map(|f| by.get(f)).flatten().any(|t| {
                    let [a, b, c] = corners(m, *t);
                    let s = [(a, b), (b, c), (c, a)].map(|(x, y)| (y - x).cross(p - x).dot(n));
                    s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
                })
            })
        };
        let was = |i: usize, f: &mendy_kernel::FaceInfo| {
            let like = self.faces.iter().enumerate().filter(|(_, (c, n, r, a))| match (f.radius, r) {
                (None, None) if f.planar => n.dot(f.normal) > 0.99999 && (*c - f.center).dot(f.normal).abs() < near,
                (Some(x), Some(y)) => (x - y).abs() < near && c.distance(f.center) < near.max(x * 0.05),
                (None, None) => c.distance(f.center) < near && (a - f.area).abs() < 1e-3 * a.abs().max(1e-6),
                _ => false,
            });
            let like: Vec<usize> = like.map(|x| x.0).collect();
            !like.is_empty() && (!f.planar || over(i, &like))
        };
        cad.out.faces.iter().enumerate().filter(|(i, f)| !was(*i, f)).map(|(i, _)| i).collect()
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
    /// What is taken away, seen through, as one sees it before OK.
    ghost: bool,
    color: [f32; 4],
}

impl Solid {
    fn of(frame: Frame, list: &[Region], way: Way, cut: bool, color: [f32; 4]) -> Option<Solid> {
        let loops: Vec<Vec<DVec2>> = list.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).map(loop_polygon).filter(|l| l.len() > 2).collect();
        let area: Vec<[DVec2; 3]> = list.iter().flat_map(fill_triangles).collect();
        (!loops.is_empty() && !area.is_empty() && loops.iter().map(Vec::len).sum::<usize>() < 6000).then_some(Solid { frame, loops, area, way, cut, ghost: false, color })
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

    /// It fills the cut in the new model, rather than being drawn with the
    /// old one.
    pub fn fills(&self) -> bool {
        self.cut && !self.ghost
    }

    /// How far it has come.
    pub fn value(&self, e: f64) -> String {
        let (a, b) = self.ends(e);
        match self.way {
            Way::Line(..) => crate::units::len((b - a).abs()),
            Way::Turn(..) => format!("{:.0}°", (b - a).abs().to_degrees()),
        }
    }

    /// The side it is best seen from, if that matters.
    fn face(&self) -> Option<DVec3> {
        let Way::Line(a, b) = self.way else { return None };
        let out = if b.abs() >= a.abs() { self.frame.normal() } else { -self.frame.normal() };
        // (One looks into a cut.)
        Some(if self.cut { -out } else { out })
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
        if self.fills() {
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

/// What is new, one kind of picture: whether it has to be drawn anew.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Solid,
    /// Seen through, on the faces.
    Skin,
    /// Seen through, and through all that is before it.
    Over,
}

pub enum What {
    /// The lines of a sketch: which, from when to when; and when the pointer
    /// goes for which tool (by the names its button may have).
    Sketch { id: FeatureId, lines: Vec<(usize, f32, f32)>, dims: Vec<(usize, f32)>, tools: Vec<(f32, Tool)> },
    Grow(Solid),
    /// Any other feature, from one end to the other.
    /// (The rest of the model, if that is not as it was.)
    Spread(Wave, Option<Old>),
    /// The faces that are new.
    Flash(Vec<[Vec3; 3]>),
    /// The same through the body as it was: where it will be divided.
    Through(Vec<[Vec3; 3]>),
    /// The pointer goes somewhere and clicks. How often it was looked for,
    /// and the time it still stays when it is there.
    Do { step: Step, tries: u8, rest: Option<f32> },
    /// Components on their way, from where they were; each begins when the
    /// one before it is so far, in seconds.
    Move(Vec<(u32, Pose)>, Vec<f32>),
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
    /// It has to be seen from this side.
    pub face: Option<DVec3>,
}

/// A sketch tool, by the names its button may have: what it shows is the
/// one of its group that was used last.
pub type Tool = &'static [&'static str];
const LINE: Tool = &["Line", "Centerline", "Midpoint Line", "Jog Line"];
const RECT: Tool = &["Corner Rectangle", "Center Rectangle", "3 Point Corner Rectangle", "3 Point Center Rectangle", "Parallelogram"];
const SLOT: Tool = &["Straight Slot", "Centerpoint Slot", "3 Point Arc Slot", "Centerpoint Arc Slot"];
const CIRCLE: Tool = &["Circle", "Perimeter Circle"];
const ARC: Tool = &["Centerpoint Arc", "Tangent Arc", "3 Point Arc"];
const ELLIPSE: Tool = &["Ellipse", "Partial Ellipse", "Parabola", "Conic"];
const SPLINE: Tool = &["Spline", "Equation Driven Curve"];
const DIMENSION: Tool = &["Smart Dimension"];
/// The time it takes to fetch a tool.
pub const FETCH: f32 = 0.8;

impl Show {
    fn new(what: What, total: f32) -> Show {
        Show { what, t: 0.0, total, about: None, square_to: None, face: None }
    }

    pub fn step(step: Step) -> Show {
        Show::new(What::Do { step, tries: 0, rest: None }, 1.0)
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

/// What one draws with which tool, in the order it is drawn: all of a kind
/// after each other, so that one does not go back and forth.
fn by_tool(sk: &Sketch, list: &[usize]) -> Vec<(Tool, Vec<usize>)> {
    let ends = |i: usize| match sk.entities[i].kind {
        EntityKind::Line { a, b } => Some((sk.p(a), sk.p(b))),
        EntityKind::Arc { start, end, .. } => Some((sk.p(start), sk.p(end))),
        _ => None,
    };
    let line = |i: usize| matches!(sk.entities[i].kind, EntityKind::Line { .. });
    // Four that close: a rectangle, or a slot.
    let four = |l: &[usize]| -> Option<Tool> {
        let e: Vec<(DVec2, DVec2)> = l.iter().map(|i| ends(*i)).collect::<Option<_>>()?;
        let size = e.iter().map(|(a, b)| a.distance(*b)).fold(0.0, f64::max);
        let all: Vec<DVec2> = e.iter().flat_map(|(a, b)| [*a, *b]).collect();
        let closed = all.iter().all(|p| all.iter().filter(|q| q.distance(*p) < 1e-6 * size).count() == 2);
        let lines: Vec<DVec2> = l.iter().filter(|i| line(**i)).filter_map(|i| ends(*i)).map(|(a, b)| (b - a).normalize_or_zero()).collect();
        match lines[..] {
            _ if !closed => None,
            [a, b, c, d] if [a.dot(b), b.dot(c), c.dot(d)].iter().all(|x| x.abs() < 1e-6) => Some(RECT),
            [a, b] if a.perp_dot(b).abs() < 1e-6 => Some(SLOT),
            _ => None,
        }
    };
    let mut out: Vec<(Tool, Vec<usize>)> = vec![];
    let mut i = 0;
    while i < list.len() {
        let (tool, n) = match list.get(i..i + 4).and_then(four) {
            Some(t) => (t, 4),
            None => (match sk.entities[list[i]].kind {
                EntityKind::Circle { .. } => CIRCLE,
                EntityKind::Arc { .. } => ARC,
                EntityKind::Ellipse { .. } => ELLIPSE,
                EntityKind::Spline { .. } => SPLINE,
                _ => LINE,
            }, 1),
        };
        match out.iter_mut().find(|o| o.0 == tool) {
            Some(o) => o.1.extend(&list[i..i + n]),
            None => out.push((tool, list[i..i + n].to_vec())),
        }
        i += n;
    }
    out
}

/// A sketch as it is drawn by hand: a tool, its lines, the next tool, and in
/// the end the dimensions. `fetch`: the tools can be seen being fetched.
fn sketch_show(cad: &Cad, id: FeatureId, fetch: bool) -> Option<Show> {
    let sk = cad.doc.sketch(id)?;
    let frame = *cad.out.frames.get(&id)?;
    let list: Vec<usize> = sk.live_entities().filter(|(_, e)| e.reference.is_none() && !matches!(e.kind, EntityKind::Point { .. })).map(|(i, _)| i).collect();
    let long = |i: usize| entity_polyline(sk, i).windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let all: f64 = list.iter().map(|i| long(*i)).sum();
    if list.is_empty() || !(all > 0.0) || !all.is_finite() {
        return None;
    }
    // Long lines take longer, but not in proportion; many are drawn faster.
    let mean = all / list.len() as f64;
    let time = |i: usize| ((long(i) / mean).sqrt() as f32).clamp(0.5, 1.8) * 0.34;
    let fast = (5.0 / list.iter().map(|i| time(*i)).sum::<f32>()).min(1.0);
    let wait = if fetch { FETCH } else { 0.0 };
    let (mut at, mut lines, mut tools) = (0.0, vec![], vec![]);
    for (tool, of) in by_tool(sk, &list) {
        tools.push((at, tool));
        at += wait;
        for i in of {
            lines.push((i, at, at + time(i) * fast));
            at += time(i) * fast;
        }
    }
    let dims: Vec<usize> = sk.live_constraints().filter(|(_, c)| c.kind.is_dimension()).map(|(i, _)| i).collect();
    if !dims.is_empty() {
        tools.push((at, DIMENSION));
        at += wait;
    }
    let step = (2.6 / dims.len().max(1) as f32).min(0.42);
    let dims: Vec<(usize, f32)> = dims.into_iter().enumerate().map(|(n, i)| (i, at + 0.05 + step * n as f32)).collect();
    let end = dims.last().map_or(at, |d| d.1) + 0.45;
    if !fetch {
        tools.clear();
    }
    let about = around(list.iter().flat_map(|i| entity_polyline(sk, *i)).map(|p| frame.to_world(p)));
    Some(Show { about, square_to: Some(frame), ..Show::new(What::Sketch { id, lines, dims, tools }, end) })
}

/// The side from which these faces are seen, if they look one way at all.
fn outlook(cad: &Cad, faces: &[usize]) -> Option<DVec3> {
    let m = &cad.out.mesh;
    let set: HashSet<usize> = faces.iter().copied().collect();
    let (mut sum, mut area) = (DVec3::ZERO, 0.0);
    for t in (0..m.tri_face.len()).filter(|t| set.contains(&m.tri_face[*t])).take(MOST_TRIS) {
        let i = [0, 1, 2].map(|k| m.indices[t * 3 + k] as usize);
        let [a, b, c] = i.map(|i| Vec3::from(m.positions[i]).as_dvec3());
        let of = (b - a).cross(c - a).length() / 2.0;
        sum += i.iter().map(|i| Vec3::from(m.normals[*i]).as_dvec3()).sum::<DVec3>().normalize_or_zero() * of;
        area += of;
    }
    (sum.length() > area * 0.25).then(|| sum.normalize_or_zero()).filter(|n| *n != DVec3::ZERO)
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
        FeatureKind::Revolve { sketch, cut, edge_axis: None, more, .. } if more.is_plain() => (*sketch, *cut),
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
    let mut s = Solid::of(frame, &list, way, cut, flat_color(cad))?;
    // A cut that goes past the edge of the body cannot be shown by filling
    // what is left: what it takes away is seen through instead.
    s.ghost = cut && (matches!(s.way, Way::Turn(..)) || !on_the_body(&old.mesh, &s));
    if s.ghost {
        let c = super::draw::ACCENT.to_linear();
        s.color = [c.red, c.green, c.blue, 0.42];
    }
    Some(s)
}

/// How the faces a feature made are shown to come.
fn spreading(cad: &Cad, before: &Before, kind: &FeatureKind, faces: &[usize], from: Option<DVec3>) -> Option<Wave> {
    let m = &cad.out.mesh;
    let set: HashSet<usize> = faces.iter().copied().collect();
    let corner = |i: u32| (Vec3::from(m.positions[i as usize]), Vec3::from(m.normals[i as usize]));
    let tris: Vec<[(Vec3, Vec3); 3]> = (0..m.tri_face.len()).filter(|t| set.contains(&m.tri_face[*t])).take(MOST_TRIS / 4).map(|t| [0, 1, 2].map(|k| corner(m.indices[t * 3 + k]))).collect();
    let (lo, hi) = around(tris.iter().flatten().map(|c| c.0.as_dvec3()))?;
    let look = match &before.mesh {
        // (A model that is bent, or scaled, is not shown beside itself.)
        Some(_) if before.faces.is_empty() || faces.len() * 20 < cad.out.faces.len() * 17 => if cad.out.volume < before.volume * (1.0 - 1e-9) { Look::Over } else { Look::Solid },
        _ => Look::Skin,
    };
    // (A surface is open at its front.)
    let solid = look == Look::Solid && faces.iter().all(|f| cad.out.bodies.get(cad.out.faces[*f].solid).is_none_or(|b| !b.surface));
    let solid = solid.then(|| (0..m.tri_face.len()).filter(|t| set.contains(&m.tri_face[*t])).take(tris.len()).map(|t| cad.out.faces[m.tri_face[t]].solid).collect::<Vec<usize>>());
    let color = match look {
        Look::Solid => flat_color(cad),
        _ => {
            let c = super::draw::ACCENT.to_linear();
            [c.red, c.green, c.blue, if look == Look::Over { 0.45 } else { 0.5 }]
        }
    };
    // Edges that were not there: of new material, which has no others yet.
    let lines: Vec<Vec<Vec3>> = match &before.mesh {
        Some(old) if look == Look::Solid && cad.display == DisplayStyle::ShadedEdges => {
            let ends = |l: &[Vec3]| (l[0], l[l.len() / 2], l[l.len() - 1]);
            let near = (hi - lo).length() as f32 * 1e-4;
            let was: Vec<_> = old.edges.iter().filter(|l| !l.is_empty()).map(|l| ends(l)).collect();
            let new = cad.out.edges.iter().filter(|e| e.points.len() > 1).map(|e| e.points.iter().map(|p| p.as_vec3()).collect::<Vec<_>>());
            new.filter(|l| {
                let n = ends(l);
                was.len() > 4000 || !was.iter().any(|w| w.0.distance(n.0) < near && w.1.distance(n.1) < near && w.2.distance(n.2) < near)
            })
            .collect()
        }
        _ => vec![],
    };
    // The lines of a sketch or a curve, in space.
    let curve = |id: FeatureId| -> Vec<Vec<DVec3>> {
        if let Some(l) = cad.out.curves.get(&id) {
            return l.clone();
        }
        let (Some(sk), Some(f)) = (cad.doc.sketch(id), cad.out.frames.get(&id)) else { return vec![] };
        sk.live_entities().filter(|(_, e)| !e.construction && !matches!(e.kind, EntityKind::Point { .. })).map(|(i, _)| entity_polyline(sk, i).into_iter().map(|p| f.to_world(p)).collect()).collect()
    };
    let middle = |id: FeatureId| around(curve(id).into_iter().flatten()).map(|(a, b)| (a + b) / 2.0);
    let between = |a: FeatureId, b: FeatureId| Some((middle(a)?, middle(b)?)).filter(|(a, b)| a.distance(*b) > 1e-6);
    let (path, ends) = match kind {
        FeatureKind::Sweep { profile, path, .. } => (Some((*path, *profile)), None),
        FeatureKind::Loft { sketches, .. } => (None, sketches.first().zip(sketches.last()).and_then(|(a, b)| between(*a, *b))),
        FeatureKind::Extra(Extra::LoftedBend { from, to, .. }) => (None, between(*from, *to)),
        FeatureKind::Extra(Extra::Boundary { one, .. }) => (None, one.first().zip(one.last()).and_then(|(a, b)| between(*a, *b))),
        FeatureKind::Extra(Extra::Surf(s)) => match (s.op, s.sketches.first(), s.sketches.last(), s.sketches2.first()) {
            (SurfOp::Sweep, Some(a), _, Some(p)) => (Some((*p, *a)), None),
            (SurfOp::Loft | SurfOp::Boundary, Some(a), Some(b), _) => (None, between(*a, *b)),
            _ => (None, None),
        },
        _ => (None, None),
    };
    if let Some((path, profile)) = path {
        let l = wave::chain(curve(path), middle(profile).unwrap_or(lo));
        if l.len() > 1 && tris.len() < 60_000 {
            return Wave::of(look, color, solid, &tris, &lines, |p| wave::along(&l, p));
        }
    }
    if let Some((a, b)) = ends {
        return Wave::of(look, color, solid, &tris, &lines, |p| (p - a).dot(b - a));
    }
    // Patterns, from what they repeat; others made of a sketch, from its
    // plane; the rest, from where it was picked.
    let sketch = match kind {
        FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. } | FeatureKind::Mirror { features, .. } => {
            let seed = features.first().and_then(|f| cad.doc.get(*f)).and_then(|f| f.kind.sketch_input()).and_then(middle);
            let o = seed.or(from).unwrap_or(lo);
            return Wave::of(look, color, solid, &tris, &lines, |p| p.distance(o));
        }
        FeatureKind::Extra(e) => e.inputs().first().copied(),
        k => k.sketch_input(),
    };
    if let Some(f) = sketch.and_then(|s| cad.out.frames.get(&s)) {
        let (o, n) = (f.origin, f.normal());
        let d = tris.iter().flatten().map(|c| (c.0.as_dvec3() - o).dot(n).abs()).fold(0.0, f64::max);
        if d > (hi - lo).length() * 0.02 {
            return Wave::of(look, color, solid, &tris, &lines, |p| (p - o).dot(n).abs());
        }
    }
    let o = from.unwrap_or(lo);
    Wave::of(look, color, solid, &tris, &lines, |p| p.distance(o))
}

/// A triangle of the model, or a piece of one: its number and its corners.
type Bit = (usize, [(Vec3, Vec3); 3]);

/// A triangle divided by a plane: its pieces, and whether they are beyond it.
fn divided(c: &[(Vec3, Vec3); 3], o: DVec3, out: DVec3, near: f64) -> Vec<(bool, [(Vec3, Vec3); 3])> {
    let far = c.map(|c| (c.0.as_dvec3() - o).dot(out));
    let mut all = vec![];
    for beyond in [false, true] {
        let is = |d: f64| if beyond { d > near } else { d < -near };
        if !far.iter().any(|d| is(*d)) {
            continue;
        }
        let mut poly: Vec<(Vec3, Vec3)> = vec![];
        for i in 0..3 {
            let (a, b, x, y) = (c[i], c[(i + 1) % 3], far[i], far[(i + 1) % 3]);
            if is(x) || x.abs() <= near {
                poly.push(a);
            }
            if (x > near && y < -near) || (x < -near && y > near) {
                poly.push((a.0.lerp(b.0, (x / (x - y)) as f32), a.1));
            }
        }
        all.extend((2..poly.len()).map(|i| (beyond, [poly[0], poly[i - 1], poly[i]])));
    }
    all
}

/// A bend takes the end of the sheet with it: beside the sheet as it was one
/// would see both. So the sheet is shown as it is now, and what is new comes
/// out of it, round the bend and on to its end.
fn bending(cad: &Cad, before: &Before, kind: &FeatureKind, faces: &[usize]) -> Option<(Wave, Old)> {
    let FeatureKind::Extra(Extra::EdgeFlange { .. } | Extra::SketchedBend { .. } | Extra::Jog { .. } | Extra::Hem { .. } | Extra::SweptFlange { .. } | Extra::MiterFlange { .. }) = kind else { return None };
    let was = &before.mesh.as_ref()?.mesh;
    let m = &cad.out.mesh;
    let n = m.tri_face.len();
    let set: HashSet<usize> = faces.iter().copied().collect();
    let size = cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b)).max(1e-6);
    let cell = |p: DVec3| (p / (size * 1e-5)).round().as_i64vec3();
    let corner = |i: u32| (Vec3::from(m.positions[i as usize]), Vec3::from(m.normals[i as usize]));
    let seen = (0..n).filter(|t| !cad.out.faces.get(m.tri_face[*t]).is_some_and(|f| cad.body_hidden(f.solid)));
    let all: Vec<Bit> = seen.map(|t| (t, [0, 1, 2].map(|k| corner(m.indices[t * 3 + k])))).collect();
    let (mut new, stays): (Vec<Bit>, Vec<Bit>) = all.into_iter().partition(|b| set.contains(&m.tri_face[b.0]));
    if stays.is_empty() || new.is_empty() || n > MOST_TRIS / 4 {
        return None;
    }
    // Where the bends begin: across the sheet, at the lines they share with
    // it. There the sides of the sheet are divided, which are one face with
    // those of the bend and of what follows it.
    let bends: Vec<(f64, DVec3, DVec3)> = faces.iter().filter_map(|f| { let f = &cad.out.faces[*f]; f.radius.zip(f.axis).map(|(r, (o, d))| (r, o, d.normalize_or(DVec3::X))) }).collect();
    let mut begins: Vec<(DVec3, DVec3, DVec3)> = vec![];
    for f in &cad.out.faces.iter().enumerate().filter(|(i, f)| !set.contains(i) && f.planar).map(|x| x.1).collect::<Vec<_>>() {
        for (r, o, d) in &bends {
            // (The sheet lies along the bend: a line of both.)
            let off = (*o - f.center).dot(f.normal);
            if f.normal.dot(*d).abs() > 1e-4 || (off.abs() - r).abs() > 1e-4 * size {
                continue;
            }
            let at = *o - f.normal * off;
            let out = d.cross(f.normal).normalize_or_zero();
            let out = if (f.center - at).dot(out) > 0.0 { -out } else { out };
            begins.push((at, out, *d));
        }
    }
    let side = |f: usize| cad.out.faces.get(f).filter(|f| f.planar).and_then(|f| begins.iter().filter(|b| f.normal.dot(b.2).abs() > 0.5).min_by(|a, b| (f.center - a.0).dot(a.1).abs().total_cmp(&(f.center - b.0).dot(b.1).abs())).map(|b| (b, f.normal)));
    // Was some of the sheet here?
    let old_at = |p: DVec3, n: DVec3| {
        was.indices.chunks_exact(3).any(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(was.positions[i as usize]).as_dvec3());
            let s = [(a, b), (b, c), (c, a)].map(|(x, y)| (y - x).cross(p - x).dot(n));
            (a - p).dot(n).abs() < 1e-4 * size && (b - a).cross(c - a).normalize_or_zero().dot(n).abs() > 0.999 && (s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0))
        })
    };
    let mut kept: Vec<Bit> = vec![];
    for (t, c) in stays {
        let Some(((o, out, _), normal)) = side(m.tri_face[t]) else {
            kept.push((t, c));
            continue;
        };
        for (beyond, bit) in divided(&c, *o, *out, 1e-6 * size) {
            let mid = (bit[0].0 + bit[1].0 + bit[2].0).as_dvec3() / 3.0;
            if beyond || !old_at(mid, normal) { new.push((t, bit)) } else { kept.push((t, bit)) }
        }
    }
    // And where they end, for the front to go on straight from there.
    let mut ends: Vec<(DVec3, DVec3, DVec3, DVec3)> = vec![];
    for f in faces.iter().map(|f| &cad.out.faces[*f]).filter(|f| f.planar) {
        for (r, o, d) in &bends {
            let off = (*o - f.center).dot(f.normal);
            if f.normal.dot(*d).abs() < 1e-4 && (off.abs() - r).abs() < 1e-4 * size && ends.len() < 64 {
                let n = -f.normal * off.signum();
                let e = (*o, d.cross(n).normalize_or_zero(), *d, n);
                if !ends.iter().any(|x| x.0.distance(e.0) < 1e-4 * size && x.3.dot(e.3) > 0.999) {
                    ends.push(e);
                }
            }
        }
    }
    for (o, out, d, _) in &ends {
        let side = |t: usize| cad.out.faces.get(m.tri_face[t]).is_some_and(|f| f.planar && f.normal.dot(*d).abs() > 0.999);
        new = new.into_iter().flat_map(|(t, c)| if side(t) { divided(&c, *o, *out, 1e-6 * size).into_iter().map(|b| (t, b.1)).collect() } else { vec![(t, c)] }).collect();
    }
    let old: HashSet<_> = kept.iter().flat_map(|b| b.1.map(|c| cell(c.0.as_dvec3()))).collect();
    // How far it is from the sheet to each corner, along what is new. Round a
    // bend the inside is as far as the outside, or the front would lean.
    let even = |f: usize| {
        let f = &cad.out.faces[f];
        let (r, (o, d)) = f.radius.zip(f.axis)?;
        let same: Vec<f64> = bends.iter().filter(|(_, p, e)| d.cross(*e).length() < 1e-4 && (*p - o).cross(d).length() < 1e-4 * size).map(|x| x.0).collect();
        Some(same.iter().sum::<f64>() / same.len().max(1) as f64 / r.max(1e-9))
    };
    let even: HashMap<usize, Option<f64>> = faces.iter().map(|f| (*f, even(*f))).collect();
    let mut links: HashMap<_, HashMap<_, (bool, f64)>> = HashMap::new();
    for (t, c) in &new {
        let c = c.map(|c| c.0.as_dvec3());
        let by = even.get(&m.tri_face[*t]).copied().flatten();
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            let l = (by.is_some(), a.distance(b) * by.unwrap_or(1.0));
            for (i, j) in [(cell(a), cell(b)), (cell(b), cell(a))] {
                let x = links.entry(i).or_default().entry(j).or_insert(l);
                // (The round face knows better.)
                if l.0 && !x.0 {
                    *x = l;
                }
            }
        }
    }
    // Across the end of a bend all is equally far.
    for (o, out, d, n) in &ends {
        let radii = || bends.iter().filter(|b| d.cross(b.2).length() < 1e-4 && (b.1 - *o).cross(*d).length() < 1e-4 * size).map(|b| b.0);
        let (lo, hi) = (radii().fold(f64::MAX, f64::min), radii().fold(0.0, f64::max));
        let on = |p: DVec3| {
            let (q, h) = (p - *o, (p - *o).dot(*n));
            q.dot(*out).abs() < 1e-5 * size && h > lo - 1e-4 * size && h < hi + 1e-4 * size
        };
        let level: Vec<_> = new.iter().flat_map(|b| b.1).map(|c| c.0.as_dvec3()).filter(|p| on(*p)).map(cell).collect();
        for w in level.windows(2).filter(|w| w[0] != w[1]) {
            links.entry(w[0]).or_default().insert(w[1], (true, 0.0));
            links.entry(w[1]).or_default().insert(w[0], (true, 0.0));
        }
    }
    let mut far: HashMap<_, f64> = links.keys().filter(|c| old.contains(c)).map(|c| (*c, 0.0)).collect();
    let mut next: std::collections::BTreeSet<(u64, [i64; 3])> = far.keys().map(|c| (0, c.to_array())).collect();
    if far.is_empty() {
        return None;
    }
    while let Some((d, c)) = next.pop_first() {
        let (d, c) = (f64::from_bits(d), bevy::math::I64Vec3::from_array(c));
        if far[&c] < d {
            continue;
        }
        for (to, (_, l)) in &links[&c] {
            if far.get(to).is_none_or(|x| d + l < *x) {
                far.insert(*to, d + l);
                // (Lengths sort as their bits do.)
                next.insert(((d + l).to_bits(), to.to_array()));
            }
        }
    }
    let most = far.values().copied().fold(0.0, f64::max);
    let key = |p: DVec3| {
        let c = cell(p);
        far.get(&c).copied().unwrap_or_else(|| if links.contains_key(&c) { most } else { far.iter().min_by_key(|(x, _)| (**x - c).length_squared()).map_or(0.0, |x| *x.1) })
    };
    let tris: Vec<[(Vec3, Vec3); 3]> = new.iter().map(|b| b.1).collect();
    let solids = new.iter().map(|b| cad.out.faces[m.tri_face[b.0]].solid).collect();
    let lines: Vec<Vec<Vec3>> = if cad.display == DisplayStyle::ShadedEdges { cad.out.edges.iter().filter(|e| e.points.len() > 1 && !cad.body_hidden(e.solid)).map(|e| e.points.iter().map(|p| p.as_vec3()).collect()).collect() } else { vec![] };
    let (still, lines): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.iter().all(|p| old.contains(&cell(p.as_dvec3()))));
    let plain = flat_color(cad);
    let rest = Old {
        id: next_old(),
        colors: if cad.tint.len() == n { kept.iter().map(|b| cad.tint[b.0]).collect() } else { vec![plain; kept.len()] },
        edges: still,
        mesh: RenderMesh {
            positions: kept.iter().flat_map(|b| b.1.map(|c| c.0.to_array())).collect(),
            normals: kept.iter().flat_map(|b| b.1.map(|c| c.1.to_array())).collect(),
            indices: (0..kept.len() as u32 * 3).collect(),
            tri_face: kept.iter().map(|b| m.tri_face[b.0]).collect(),
        },
    };
    let color = if cad.tint.len() == n { cad.tint[new[0].0] } else { plain };
    Some((Wave::of(Look::Solid, color, Some(solids), &tris, &lines, key)?, rest))
}

/// What the pointer did already, before the command was run.
#[derive(Clone, Copy, Default)]
pub struct Told {
    /// It is on the plane of the sketch, and has pressed Sketch.
    pub began: bool,
    /// It has pressed the button of the feature.
    pub pressed: bool,
    /// The ribbon may be changed, and the tools are seen being fetched.
    pub fetch: bool,
    /// It has a card, with so many values to type.
    pub card: Option<usize>,
    /// What was picked last.
    pub from: Option<DVec3>,
}

/// What to show of a command that was run, one after another: as one does it
/// by hand, the sketch first, and the model only after that.
pub fn shows(cad: &Cad, before: &Before, told: Told) -> Vec<Show> {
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
        let (mut from, mut begins) = (vec![], vec![]);
        // Many new ones come one after another.
        let new = now.iter().filter(|n| !before.poses.iter().any(|b| b.0 == n.0)).count();
        let each = (3.0 / new.max(1) as f32).min(0.3);
        let mut next = 0.0;
        for (id, p) in &now {
            match before.poses.iter().find(|b| b.0 == *id) {
                Some((_, was)) => {
                    if was.t.distance(p.t) > 1e-6 * size || was.q.angle_between(p.q) > 1e-6 {
                        from.push((*id, *was));
                        begins.push(0.0);
                    }
                }
                // A new one comes in from above; many from less far, or one
                // would not see what belongs to what.
                None => {
                    let far = if new > 1 { 0.16 } else { 0.45 };
                    from.push((*id, Pose { t: p.t + DVec3::Y * size * far, q: p.q }));
                    begins.push(next);
                    next += each;
                }
            }
        }
        if !from.is_empty() && from.len() <= 400 {
            let about = cad.asm.as_ref().and_then(|a| around(from.iter().filter_map(|f| crate::assembly::middle_of(a, f.0))));
            out.push(Show { about, ..Show::new(What::Move(from, begins), 0.9 + (next - each).max(0.0)) });
        }
        // The sketches of the assembly itself.
        let mut began = told.began;
        for f in cad.doc.features.iter().filter(|f| !before.features.contains(&f.id)).take(4) {
            let FeatureKind::Sketch { plane, .. } = &f.kind else { continue };
            let Some(s) = sketch_show(cad, f.id, told.fetch) else { continue };
            if !std::mem::take(&mut began) {
                out.extend(super::plan::to_sketch(cad, plane, None, s.square_to).into_iter().map(Show::step));
            }
            out.push(s);
            if told.fetch {
                out.push(Show::step(Step::Press("Exit Sketch".into())));
            }
        }
        out.extend(told.card.map(|_| Show::step(Step::Accept)));
        return out;
    }
    let new: Vec<_> = cad.doc.features.iter().filter(|f| !before.features.contains(&f.id)).collect();
    let changed = cad.shape_version != before.shape;
    let made: Vec<_> = new.iter().filter(|f| !matches!(f.kind, FeatureKind::Sketch { .. })).collect();
    // The model as it was has to be there while its sketch is drawn.
    let mut began = told.began;
    if before.mesh.is_some() || !changed {
        for f in new.iter().filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).take(4) {
            let FeatureKind::Sketch { plane, .. } = &f.kind else { continue };
            let Some(s) = sketch_show(cad, f.id, told.fetch) else { continue };
            if !std::mem::take(&mut began) {
                out.extend(super::plan::to_sketch(cad, plane, None, s.square_to).into_iter().map(Show::step));
            }
            out.push(s);
        }
    }
    if let ([f], false) = (&made[..], told.pressed) {
        out.extend(super::plan::label_of(&f.kind).map(|l| Show::step(Step::Press(l))));
        out.extend(super::plan::typing(told.card.unwrap_or(0)).map(Show::step));
    }
    let accept = told.card.filter(|_| !made.is_empty()).map(|_| Show::step(Step::Accept));
    // A sketch that nothing is made of yet is closed.
    if made.is_empty() && told.fetch && out.iter().any(|s| matches!(s.what, What::Sketch { .. })) {
        out.push(Show::step(Step::Press("Exit Sketch".into())));
    }
    if !changed {
        out.extend(accept);
        return out;
    }
    let faces = before.new_faces(cad, matches!(&made[..], [f] if matches!(f.kind, FeatureKind::Split { .. })));
    let fresh = triangles(cad, &faces);
    if fresh.is_empty() {
        out.extend(accept);
        return out;
    }
    let about = around(fresh.iter().flatten().map(|p| p.as_dvec3()));
    let mut face = outlook(cad, &faces);
    if let [f] = &made[..] {
        if let Some(s) = growing(cad, before, &f.kind, &fresh) {
            // (Seen from there, what it left is seen as well.)
            face = s.face();
            // A ghost reaches further than what it leaves.
            let about = if s.ghost { around(s.grown(1.0).0.into_iter().flatten()) } else { about };
            out.push(Show { about, face, ..Show::new(What::Grow(s), 1.1) });
        } else if matches!(f.kind, FeatureKind::Split { .. }) && before.mesh.is_some() {
            out.push(Show { about, ..Show::new(What::Through(fresh.clone()), 1.0) });
        } else if let Some((w, rest)) = bending(cad, before, &f.kind, &faces) {
            out.push(Show { about, face, ..Show::new(What::Spread(w, Some(rest)), 1.3) });
        } else if let Some(w) = spreading(cad, before, &f.kind, &faces, told.from) {
            out.push(Show { about, face, ..Show::new(What::Spread(w, None), 1.1) });
        }
    }
    out.extend(accept);
    out.push(Show { about, face, ..Show::new(What::Flash(fresh), 0.6) });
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

/// What is drawn for it: the model as it was (None), or what is new.
#[derive(Component)]
pub struct Grown(Option<Paint>, u64);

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
    let is = old.map_or(0, |o| o.id);
    let has_old = made.iter().any(|m| m.2.0.is_none() && m.2.1 == is);
    made.iter().filter(|m| m.2.0.is_none() && m.2.1 != is).for_each(|m| commands.entity(m.0).despawn());
    match old {
        Some(o) if !has_old && !o.mesh.tri_face.is_empty() => {
            let look = StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() };
            commands.spawn((Mesh3d(meshes.add(crate::scene::colored(&o.mesh, &o.colors))), MeshMaterial3d(mats.add(look)), Transform::IDENTITY, Grown(None, o.id)));
        }
        _ => {}
    }
    for l in old.iter().flat_map(|o| &o.edges) {
        g.linestrip(l.iter().copied(), crate::prefs::edge());
    }
    let mut mesh = None;
    let accent = |a: f32| {
        let c = super::draw::ACCENT.to_linear();
        [c.red, c.green, c.blue, a]
    };
    let flat = |tris: &[[Vec3; 3]], color| soup(&tris.iter().map(|t| t.map(|p| p.as_dvec3())).collect::<Vec<_>>(), color);
    // What is made stays as it is while it is accepted.
    let (what, e, t) = match now {
        Some(s) if !matches!(s.what, What::Do { .. }) => (Some(&s.what), s.eased(), (s.t / s.total).clamp(0.0, 1.0)),
        _ => (pilot.grown(), 1.0, 1.0),
    };
    let mut edges = vec![];
    match what {
        Some(What::Grow(solid)) => {
            let (mut tris, lines) = solid.grown(e.max(0.002));
            if !solid.cut {
                outward(&mut tris);
            }
            mesh = Some((soup(&tris, solid.color), if solid.ghost { Paint::Skin } else { Paint::Solid }));
            edges = lines;
        }
        Some(What::Spread(w, _)) => {
            let paint = match w.look {
                Look::Solid => Paint::Solid,
                Look::Over => Paint::Over,
                Look::Skin => Paint::Skin,
            };
            mesh = Some((smooth(&w.there(e), w.color), paint));
            edges = w.edges(e);
        }
        Some(What::Flash(tris)) => mesh = Some((flat(tris, accent(0.5 * (1.0 - t))), Paint::Skin)),
        // It comes, and stays a moment.
        Some(What::Through(tris)) => mesh = Some((flat(tris, accent(0.6 * (t * 2.0).clamp(0.0, 1.0))), Paint::Over)),
        _ => {}
    }
    if cad.display == DisplayStyle::ShadedEdges {
        edges.into_iter().for_each(|l| g.linestrip(l, crate::prefs::edge()));
    }
    // The sketch that is drawn, or that was, until it is made something of.
    let whole = (vec![], vec![]);
    let paper = match now.map(|s| (&s.what, s.t)) {
        Some((What::Sketch { id, lines, dims, .. }, t)) => Some((*id, lines, dims, t)),
        _ => pilot.paper().map(|id| (id, &whole.0, &whole.1, f32::MAX)),
    };
    if let Some((id, lines, numbers, t)) = paper {
        if let (Some(sk), Some(frame)) = (cad.doc.sketch(id), cad.out.frames.get(&id)) {
            let w = |p: DVec2| frame.to_world(p).as_vec3();
            let all: Vec<(usize, f32, f32)> = if t == f32::MAX { sk.live_entities().filter(|(_, e)| e.reference.is_none()).map(|(i, _)| (i, 0.0, 1.0)).collect() } else { lines.clone() };
            for (i, a, b) in all.iter().filter(|l| l.1 <= t) {
                let l = part_of(&entity_polyline(sk, *i), ((t - a) / (b - a).max(1e-4)) as f64);
                let c = if sk.entity_defined(*i) { crate::prefs::fully() } else { crate::prefs::under() };
                if sk.entities[*i].construction { dash.linestrip(l.into_iter().map(w), c) } else { ov.linestrip(l.into_iter().map(w), c) }
            }
            for (i, _) in numbers.iter().filter(|d| d.1 <= t) {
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
    let has = made.iter().find(|m| m.2.0.is_some());
    match (mesh, has) {
        // The same kind of picture: only its shape is another.
        (Some((m, paint)), Some((_, h, k))) if k.0 == Some(paint) => {
            if let Some(mut x) = meshes.get_mut(&h.0) {
                *x = m;
            }
        }
        (new, has) => {
            if let Some((e, ..)) = has {
                commands.entity(e).despawn();
            }
            let Some((m, paint)) = new else { return };
            let look = match paint {
                Paint::Solid => StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() },
                _ => StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: if paint == Paint::Over { crate::scene::BEFORE_ALL } else { crate::scene::LIFT }, ..default() },
            };
            commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(mats.add(look)), Transform::IDENTITY, bevy::camera::visibility::NoFrustumCulling, Grown(Some(paint), 0)));
        }
    }
}

/// Triangles with the normals of the model.
fn smooth(tris: &[[(Vec3, Vec3); 3]], color: [f32; 4]) -> Mesh {
    let n = tris.len() * 3;
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, tris.iter().flatten().map(|c| c.0.to_array()).collect::<Vec<_>>());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, tris.iter().flatten().map(|c| c.1.to_array()).collect::<Vec<_>>());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; n]);
    mesh.insert_indices(Indices::U32((0..n as u32).collect()));
    mesh
}
