//! What a program uses: `Solid`, `Face` and `Edge`, with the operations on
//! them as methods. The names and meanings are those `mendy-kernel` builds
//! on, so that it can be built on this kernel without a change.

use crate::boolean::{self, Op};
use crate::curve::{Curve, Fine};
use crate::make::{self, Piece};
use crate::math::*;
use crate::nurbs::{End, Spline};
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DVec3};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Why something could not be made.
pub enum Error {
    Validation(String),
    Io(std::io::Error),
    Tesselation,
    Boolean(String),
    /// One solid was expected.
    NotOne(usize),
    Edge(String),
    Clean(String),
    Extrude(String),
    Revolve(String),
    Sweep(String),
    Shell(String),
    Fillet(String),
    Chamfer(String),
    Loft(String),
    Sew(String),
    Offset(String),
    Bspline(String),
}

/// What the user reads: a sentence.
impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let t = self.to_string();
        let mut c = t.chars();
        let first: String = c.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        write!(f, "{first}{}{}", c.as_str(), if t.ends_with('.') { "" } else { "." })
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Tesselation => write!(f, "the triangles could not be made"),
            Error::NotOne(n) => write!(f, "one solid was expected, not {n}"),
            Error::Validation(m) | Error::Boolean(m) | Error::Edge(m) | Error::Clean(m) | Error::Extrude(m) | Error::Revolve(m) | Error::Sweep(m) | Error::Shell(m) | Error::Fillet(m) | Error::Chamfer(m) | Error::Loft(m) | Error::Sew(m) | Error::Offset(m) | Error::Bspline(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// How finely to make triangles; `relative_linear` makes the first a part of
/// the size of each edge and face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tessellation {
    pub deflection_linear: f64,
    pub deflection_angular: f64,
    pub relative_linear: bool,
}

impl Default for Tessellation {
    fn default() -> Self {
        Tessellation { deflection_linear: 0.004, deflection_angular: 0.5, relative_linear: true }
    }
}

impl Tessellation {
    fn fine(&self) -> Fine {
        Fine { chord: self.deflection_linear, angle: self.deflection_angular, relative: self.relative_linear }
    }
}

/// How a spline through points ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BSplineEnd {
    Periodic,
    NotAKnot,
    Clamped { start: DVec3, end: DVec3 },
}

/// How a profile turns along a path.
#[derive(Clone, Copy)]
pub enum ProfileOrient<'a> {
    Fixed,
    Torsion,
    Up(DVec3),
    Auxiliary(&'a [Edge]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub origin: DVec3,
    pub axis_z: DVec3,
    pub axis_x: DVec3,
    pub kind: SurfaceKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SurfaceKind {
    Plane,
    Cylinder { radius: f64 },
    Cone { radius: f64, semi_angle: f64 },
    Sphere { radius: f64 },
    Torus { major_radius: f64, minor_radius: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// Triangles of some faces, three indices each.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<DVec3>,
    pub normals: Vec<DVec3>,
    pub indices: Vec<usize>,
    /// The face each triangle is of.
    pub face_ids: Vec<u64>,
    pub colormap: HashMap<u64, Color>,
    /// The edges as broken lines, a NaN point between them.
    pub edges: Vec<DVec3>,
}

impl Mesh {
    pub fn write_stl<W: std::io::Write>(&self, w: &mut W) -> Result<(), Error> {
        let mut out = vec![0u8; 80];
        out.extend(((self.indices.len() / 3) as u32).to_le_bytes());
        for t in self.indices.chunks_exact(3) {
            let p = [self.vertices[t[0]], self.vertices[t[1]], self.vertices[t[2]]];
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for v in [n, p[0], p[1], p[2]] {
                for x in v.to_array() {
                    out.extend((x as f32).to_le_bytes());
                }
            }
            out.extend([0, 0]);
        }
        Ok(w.write_all(&out)?)
    }
}

// ---------- edges ----------

pub struct Edge {
    pub(crate) e: E,
}

impl std::fmt::Debug for Edge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Edge({:?} to {:?})", self.start_point(), self.end_point())
    }
}

impl Clone for Edge {
    fn clone(&self) -> Self {
        Edge::of(self.piece())
    }
}

fn bad(m: impl Into<String>) -> Error {
    Error::Edge(m.into())
}

impl Edge {
    pub(crate) fn of(p: Piece) -> Edge {
        let [a, b] = p.ends();
        let v = vert(a);
        let w = if a.distance(b) < 1e-9 { v.clone() } else { vert(b) };
        Edge { e: edge(p.c, p.a, p.b, v, w) }
    }
    pub(crate) fn piece(&self) -> Piece {
        Piece::of(&self.e)
    }
    pub fn id(&self) -> u64 {
        self.e.id
    }
    pub fn share(&self) -> Edge {
        Edge { e: self.e.clone() }
    }
    pub fn start_point(&self) -> DVec3 {
        self.e.c.p(self.e.a)
    }
    pub fn end_point(&self) -> DVec3 {
        self.e.c.p(self.e.b)
    }
    pub fn start_tangent(&self) -> DVec3 {
        self.e.c.tangent(self.e.a)
    }
    pub fn end_tangent(&self) -> DVec3 {
        self.e.c.tangent(self.e.b)
    }
    pub fn length(&self) -> f64 {
        self.e.length()
    }
    pub fn approximation_segments(&self, t: Tessellation) -> Vec<DVec3> {
        let mut p: Vec<DVec3> = self.e.sample(t.fine()).iter().map(|t| self.e.c.p(*t)).collect();
        let n = p.len();
        (p[0], p[n - 1]) = (self.e.v[0].p, self.e.v[1].p);
        p
    }
    /// The nearest point and the tangent there.
    pub fn project(&self, p: DVec3) -> (DVec3, DVec3) {
        let t = self.e.near(p).0;
        (self.e.c.p(t), self.e.c.tangent(t))
    }
    pub fn precision_distance() -> f64 {
        1e-7
    }
    pub fn is_loop<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> bool {
        let v: Vec<&Edge> = edges.into_iter().collect();
        !v.is_empty() && (0..v.len()).all(|i| v[i].end_point().distance(v[(i + 1) % v.len()].start_point()) < 1e-7)
    }
    pub fn line(a: DVec3, b: DVec3) -> Result<Edge, Error> {
        let (c, x, y) = Curve::line(a, b).ok_or_else(|| bad("a line between two equal points"))?;
        Ok(Edge::of(Piece { c, a: x, b: y }))
    }
    pub fn polygon<'a>(points: impl IntoIterator<Item = &'a DVec3>) -> Result<Vec<Edge>, Error> {
        let p: Vec<DVec3> = points.into_iter().copied().collect();
        if p.len() < 3 {
            return Err(bad("a polygon has three points at least"));
        }
        (0..p.len()).map(|i| Edge::line(p[i], p[(i + 1) % p.len()])).collect()
    }
    pub fn circle(r: f64, axis: DVec3) -> Result<Edge, Error> {
        if r <= 1e-9 || axis.length_squared() < 1e-24 {
            return Err(bad(format!("a circle of radius {r} about {axis}")));
        }
        Ok(Edge::of(Piece { c: Curve::Circle { f: Frame::new(DVec3::ZERO, axis), r }, a: 0.0, b: TAU }))
    }
    pub fn arc_3pts(a: DVec3, m: DVec3, b: DVec3) -> Result<Edge, Error> {
        let (u, v) = (m - a, b - a);
        let n = u.cross(v);
        let l = n.length_squared();
        if l < 1e-20 * u.length_squared() * v.length_squared() || l == 0.0 {
            return Err(bad("the points of the arc lie in one line"));
        }
        let o = a + (n.cross(u) * v.length_squared() + v.cross(n) * u.length_squared()) / (2.0 * l);
        // From the first through the second: turning about n.
        let f = Frame::with_x(o, n, a - o);
        let t = f.angle(b);
        Ok(Edge::of(Piece { c: Curve::Circle { f, r: a.distance(o) }, a: 0.0, b: t }))
    }
    pub fn helix(r: f64, pitch: f64, height: f64, axis: DVec3, x: DVec3) -> Result<Edge, Error> {
        if r <= 0.0 || pitch == 0.0 || height == 0.0 || axis.cross(x).length_squared() < 1e-24 {
            return Err(bad("that is no helix"));
        }
        let turns = height / pitch;
        let f = Frame::with_x(DVec3::ZERO, axis, x);
        Ok(Edge::of(Piece { c: Curve::Helix { f, r, dr: 0.0, rise: pitch / TAU }, a: 0.0, b: TAU * turns.abs() }))
    }
    pub fn bspline<'a>(points: impl IntoIterator<Item = &'a DVec3>, end: BSplineEnd) -> Result<Edge, Error> {
        let p: Vec<DVec3> = points.into_iter().copied().collect();
        let end = match end {
            BSplineEnd::Periodic => End::Periodic,
            BSplineEnd::NotAKnot => End::NotAKnot,
            BSplineEnd::Clamped { start, end } => End::Clamped(start, end),
        };
        if p.len() < 2 {
            return Err(bad("a spline has two points at least"));
        }
        let s = Spline::through(&p, end).ok_or_else(|| bad("no spline goes through those points"))?;
        let (a, b) = s.range();
        Ok(Edge::of(Piece { c: Curve::Spline(s), a, b }))
    }
    fn mapped(&self, t: &Tr) -> Edge {
        Edge::of(self.piece().map(t))
    }
    pub fn translate(self, by: DVec3) -> Edge {
        self.mapped(&Tr::translation(by))
    }
    pub fn rotate(self, o: DVec3, axis: DVec3, angle: f64) -> Edge {
        self.mapped(&Tr::rotation(o, axis, angle))
    }
    pub fn scale(self, o: DVec3, k: f64) -> Edge {
        self.mapped(&Tr::scaling(o, k))
    }
    pub fn mirror(self, o: DVec3, n: DVec3) -> Edge {
        self.mapped(&Tr::mirroring(o, n))
    }
}

// ---------- faces ----------

pub struct Face {
    pub(crate) f: F,
    edges: OnceLock<Vec<Edge>>,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Face({}, {:?})", self.f.id, self.surface().map(|s| s.kind))
    }
}

impl Face {
    pub(crate) fn of(f: F) -> Face {
        Face { f, edges: OnceLock::new() }
    }
    pub fn id(&self) -> u64 {
        self.f.id
    }
    pub fn area(&self) -> f64 {
        self.f.props().area()
    }
    pub fn center(&self) -> DVec3 {
        self.f.props().center()
    }
    pub fn surface(&self) -> Option<Surface> {
        let (f, kind) = match &self.f.s {
            Surf::Plane { f } => (f, SurfaceKind::Plane),
            Surf::Cylinder { f, r } => (f, SurfaceKind::Cylinder { radius: *r }),
            Surf::Cone { f, r, k } => (f, SurfaceKind::Cone { radius: *r, semi_angle: k.atan() }),
            Surf::Sphere { f, r } => (f, SurfaceKind::Sphere { radius: *r }),
            Surf::Torus { f, r, t } => (f, SurfaceKind::Torus { major_radius: *r, minor_radius: *t }),
            Surf::Sheet(_) => return None,
        };
        Some(Surface { origin: f.o, axis_z: f.z, axis_x: f.x, kind })
    }
    /// The nearest point of the face and the outward normal there.
    pub fn project(&self, p: DVec3) -> (DVec3, DVec3) {
        let q = self.f.nearest(p);
        (q, self.f.normal(q))
    }
    /// The points of its edges that are nearest to `p`, all that are as near
    /// as each other (one from each edge).
    pub fn rim_nearest(&self, p: DVec3) -> Vec<DVec3> {
        let near: Vec<(DVec3, f64)> = self.f.cos().map(|c| c.e.near(p)).zip(self.f.cos()).map(|((t, d), c)| (c.e.c.p(t), d)).collect();
        let least = near.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        let mut out: Vec<DVec3> = vec![];
        for (q, d) in near {
            if d < least + 1e-6 && out.iter().all(|o| o.distance(q) > 1e-6) {
                out.push(q);
            }
        }
        out
    }
    pub fn iter_edge(&self) -> impl Iterator<Item = &Edge> + '_ {
        self.edges.get_or_init(|| Body::new(vec![self.f.clone()]).edges().into_iter().map(|e| Edge { e }).collect()).iter()
    }
    /// Faces close on themselves without an edge here.
    pub fn is_seam(&self, _edge: &Edge) -> bool {
        false
    }
}

// ---------- solids ----------

pub struct Solid {
    pub(crate) body: Body,
    id: u64,
    colors: HashMap<u64, Color>,
    pub(crate) history: Vec<[u64; 2]>,
    faces: OnceLock<Vec<Face>>,
    edges: OnceLock<Vec<Edge>>,
}

impl std::fmt::Debug for Solid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Solid({} faces)", self.body.faces.len())
    }
}

impl Clone for Solid {
    /// A copy whose parts have ids of their own; see [`Solid::share`].
    fn clone(&self) -> Self {
        self.mapped(&Tr::translation(DVec3::ZERO), false)
    }
}

impl From<Body> for Solid {
    fn from(body: Body) -> Solid {
        Solid::new(body)
    }
}

impl Solid {
    pub fn new(body: Body) -> Solid {
        Solid { body, id: new_id(), colors: HashMap::new(), history: vec![], faces: OnceLock::new(), edges: OnceLock::new() }
    }
    pub fn body(&self) -> &Body {
        &self.body
    }
    /// The colors that faces of another had, on those that come from them.
    pub(crate) fn colored_as(&mut self, o: &Solid, from: &[[u64; 2]]) {
        let own: std::collections::HashSet<u64> = self.body.faces.iter().map(|f| f.id).collect();
        for [n, s] in from {
            if let (true, Some(c)) = (own.contains(n), o.colors.get(s)) {
                self.colors.insert(*n, *c);
            }
        }
    }
    /// One color for all of it, and others for some faces.
    pub(crate) fn paint(&mut self, all: Option<Color>, of: impl Fn(u64) -> Option<Color>) {
        for f in &self.body.faces {
            if let Some(c) = of(f.id).or(all) {
                self.colors.insert(f.id, c);
            }
        }
    }
    /// Made from this one, its faces from those `from` says.
    pub(crate) fn made(&self, body: Body, from: Vec<[u64; 2]>) -> Solid {
        let mut s = Solid::new(body);
        for p in &from {
            if let Some(c) = self.colors.get(&p[1]) {
                s.colors.entry(p[0]).or_insert(*c);
            }
        }
        if let Some(c) = self.colors.get(&self.id) {
            s.colors.insert(s.id, *c);
        }
        s.history = from;
        s
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    /// The same solid once more, its parts with it.
    pub fn share(&self) -> Solid {
        Solid { body: self.body.clone(), id: self.id, colors: self.colors.clone(), history: self.history.clone(), faces: OnceLock::new(), edges: OnceLock::new() }
    }
    pub fn is_same(&self, o: &Solid) -> bool {
        self.body.faces.len() == o.body.faces.len() && self.body.faces.iter().zip(&o.body.faces).all(|(a, b)| Arc::ptr_eq(a, b))
    }
    pub fn is_closed(&self) -> bool {
        self.body.closed()
    }
    pub fn cube(a: DVec3, b: DVec3) -> Solid {
        make::block(a.min(b), a.max(b)).into()
    }
    pub fn sphere(r: f64) -> Solid {
        make::sphere(DVec3::ZERO, r).into()
    }
    pub fn cylinder(r: f64, h: DVec3) -> Solid {
        make::cone(Frame::new(DVec3::ZERO, h), r, r, h.length()).into()
    }
    pub fn cone(r1: f64, r2: f64, h: DVec3) -> Solid {
        make::cone(Frame::new(DVec3::ZERO, h), r1, r2, h.length()).into()
    }
    pub fn torus(r1: f64, r2: f64, axis: DVec3) -> Solid {
        make::torus(Frame::new(DVec3::ZERO, axis), r1, r2).into()
    }
    /// Everything on the side of a plane that its normal points to, as far as
    /// any part will reach.
    pub fn half_space(o: DVec3, n: DVec3) -> Solid {
        let s = 2e4;
        let b = make::block(DVec3::new(-s, -s, 0.0), DVec3::new(s, s, s));
        let f = Frame::new(o, n);
        b.map(&Tr { m: DMat3::from_cols(f.x, f.y, f.z), s: 1.0, t: o }, false).into()
    }
    pub fn iter_edge(&self) -> impl Iterator<Item = &Edge> + '_ {
        self.edges.get_or_init(|| self.body.edges().into_iter().map(|e| Edge { e }).collect()).iter()
    }
    pub fn iter_face(&self) -> impl Iterator<Item = &Face> + '_ {
        self.faces.get_or_init(|| self.body.faces.iter().map(|f| Face::of(f.clone())).collect()).iter()
    }
    /// `[face, the one it was made from]`
    pub fn iter_history(&self) -> impl Iterator<Item = [u64; 2]> + '_ {
        self.history.iter().copied()
    }
    pub fn volume(&self) -> f64 {
        self.body.volume()
    }
    pub fn area(&self) -> f64 {
        self.body.area()
    }
    pub fn center(&self) -> DVec3 {
        self.body.mass().center
    }
    pub fn volume_and_center(&self) -> (f64, DVec3) {
        let m = self.body.mass();
        (m.volume, m.center)
    }
    pub fn inertia(&self) -> DMat3 {
        self.body.mass().inertia()
    }
    pub fn mass(&self) -> Result<(f64, f64, DVec3, [[f64; 3]; 3]), Error> {
        let m = self.body.mass();
        Ok((m.volume, m.area, m.center, m.inertia().to_cols_array_2d()))
    }
    pub fn face_properties(&self) -> Vec<(f64, DVec3)> {
        self.iter_face().map(|f| (f.area(), f.center())).collect()
    }
    pub fn face_properties_where(&self, keep: impl Fn(&Face) -> bool) -> Vec<Option<(f64, DVec3)>> {
        self.iter_face().map(|f| keep(f).then(|| (f.area(), f.center()))).collect()
    }
    /// Its volume less that of another, which shares most of its faces.
    pub fn volume_change(&self, o: &Solid) -> f64 {
        let p = |b: &Body| b.faces.iter().map(Arc::as_ptr).collect::<std::collections::HashSet<_>>();
        let (a, b) = (p(&self.body), p(&o.body));
        let v = |b: &Body, not: &std::collections::HashSet<*const Fac>| b.faces.iter().filter(|f| !not.contains(&Arc::as_ptr(f))).map(|f| f.props().0[4]).sum::<f64>();
        v(&self.body, &b) - v(&o.body, &a)
    }
    pub fn contains(&self, p: DVec3) -> bool {
        self.body.at(p) != Side::Out
    }
    pub fn bounding_box(&self) -> [DVec3; 2] {
        // Free forms last: those within the box of the others need no look.
        let (free, plain): (Vec<&F>, Vec<&F>) = self.body.faces.iter().partition(|f| matches!(f.s, crate::surf::Surf::Sheet(_)));
        let b = plain.into_iter().chain(free).fold(Bbox::EMPTY, |b, f| {
            let g = f.bbox();
            if !b.is_empty() && b.has(g.lo) && b.has(g.hi) { b } else { b.join(f.tight_bbox()) }
        });
        if b.is_empty() { [DVec3::ZERO; 2] } else { [b.lo, b.hi] }
    }
    pub fn colormap(&self) -> &HashMap<u64, Color> {
        &self.colors
    }
    pub fn colormap_mut(&mut self) -> &mut HashMap<u64, Color> {
        &mut self.colors
    }
    pub(crate) fn mapped(&self, t: &Tr, keep: bool) -> Solid {
        let body = self.body.map(t, keep);
        let mut s = Solid::new(body);
        for (a, b) in self.body.faces.iter().zip(&s.body.faces) {
            if let Some(c) = self.colors.get(&a.id) {
                s.colors.insert(b.id, *c);
            }
        }
        if keep {
            s.id = self.id;
            s.history = self.history.clone();
        }
        if let Some(c) = self.colors.get(&self.id) {
            s.colors.insert(s.id, *c);
        }
        s
    }
    pub fn translate(self, by: DVec3) -> Solid {
        self.mapped(&Tr::translation(by), true)
    }
    pub fn rotate(self, o: DVec3, axis: DVec3, angle: f64) -> Solid {
        self.mapped(&Tr::rotation(o, axis, angle), true)
    }
    pub fn scale(self, o: DVec3, k: f64) -> Solid {
        self.mapped(&Tr::scaling(o, k), false)
    }
    pub fn mirror(self, o: DVec3, n: DVec3) -> Solid {
        self.mapped(&Tr::mirroring(o, n), false)
    }
    pub fn clean(&self) -> Result<Solid, Error> {
        let (b, from) = crate::clean::clean(&self.body);
        Ok(self.made(b, from))
    }
    pub fn extrude<'a>(profile: impl IntoIterator<Item = &'a Edge>, dir: DVec3) -> Result<Solid, Error> {
        let f = profile_faces(profile).map_err(Error::Extrude)?;
        if dir.length() < 1e-9 {
            return Err(Error::Extrude("no way to go".into()));
        }
        if f.iter().any(|f| f.s.normal_at(DVec3::ZERO).dot(dir).abs() < 1e-9 * dir.length()) {
            return Err(Error::Extrude("the profile cannot be moved within its own plane".into()));
        }
        Ok(Body::new(f.iter().flat_map(|f| make::prism(f, dir).faces).collect()).into())
    }
    pub fn revolve<'a>(profile: impl IntoIterator<Item = &'a Edge>, o: DVec3, axis: DVec3, angle: f64) -> Result<Solid, Error> {
        if axis.length() < 1e-12 || angle == 0.0 || angle.abs() > TAU + 1e-9 {
            return Err(Error::Revolve(format!("not a turn: {angle} about {axis}")));
        }
        let f = profile_faces(profile).map_err(Error::Revolve)?;
        let mut v = vec![];
        for f in &f {
            v.extend(make::turn(f, o, axis, angle).map_err(Error::Revolve)?.faces);
        }
        Ok(Body::new(v).into())
    }
    pub fn boolean<'a>(solids: impl IntoIterator<Item = &'a Solid>, clauses: impl IntoIterator<Item = i64>) -> Boolean<Solid> {
        Boolean { solids: solids.into_iter().map(Solid::share).collect(), clauses: clauses.into_iter().collect() }
    }
    pub fn mesh<'a>(solids: impl IntoIterator<Item = &'a Solid>, t: Tessellation) -> Result<Mesh, Error> {
        let v: Vec<&Solid> = solids.into_iter().collect();
        let faces: Vec<&F> = v.iter().flat_map(|s| &s.body.faces).collect();
        let mut m = mesh_of(&faces, t)?;
        for s in v {
            m.colormap.extend(s.colors.iter().map(|(k, c)| (*k, *c)));
        }
        Ok(m)
    }
    /// For display. Faces keep their triangles, so those another body shares
    /// are not made again.
    pub fn mesh_shown<'a>(solids: impl IntoIterator<Item = &'a Solid>, t: Tessellation, _fresh: bool) -> Result<Mesh, Error> {
        Solid::mesh(solids, t)
    }
    pub fn mesh_faces<'a>(faces: impl IntoIterator<Item = &'a Face>, t: Tessellation) -> Result<Mesh, Error> {
        mesh_of(&faces.into_iter().map(|f| &f.f).collect::<Vec<_>>(), t)
    }
    /// Is it whole?
    pub fn is_valid(&self) -> bool {
        boolean::sound(&self.body).is_ok() && self.volume() > 0.0
    }
    pub fn fixed(&self) -> Result<Vec<Solid>, Error> {
        if self.is_valid() { Ok(vec![self.share()]) } else { Err(Error::Validation("the body cannot be mended".into())) }
    }
    /// Points all over it.
    pub fn points_on(&self) -> Vec<DVec3> {
        self.body.points()
    }
    /// The shortest way to another body: how long, and its ends.
    pub fn distance_to(&self, o: &Solid) -> Result<(f64, DVec3, DVec3), Error> {
        Ok(self.body.gap(&o.body))
    }
    /// The way out of the body where it is nearest, and how far that is.
    pub fn normal_near(&self, p: DVec3) -> Result<(f64, DVec3), Error> {
        let (q, _) = self.body.nearest(p);
        let d = q.distance(p);
        let mut n = DVec3::ZERO;
        for f in &self.body.faces {
            if f.bbox().grow(1e-5).has(q) && f.nearest(q).distance(q) < 1e-5 {
                n += f.normal(q);
            }
        }
        Ok((d, n.normalize_or_zero()))
    }
}

impl Body {
    /// The nearest point of its skin, and the face it is on.
    pub fn nearest(&self, p: DVec3) -> (DVec3, usize) {
        let mut by: Vec<(f64, usize)> = self.faces.iter().enumerate().map(|(i, f)| (f.bbox().dist(p), i)).collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = (f64::INFINITY, p, 0);
        for (d, i) in by {
            if d > best.0 {
                break;
            }
            let q = self.faces[i].nearest(p);
            if q.distance(p) < best.0 {
                best = (q.distance(p), q, i);
            }
        }
        (best.1, best.2)
    }
    pub fn points(&self) -> Vec<DVec3> {
        let mut p: Vec<DVec3> = self.verts().iter().map(|v| v.p).collect();
        for e in self.edges() {
            p.extend([0.25, 0.5, 0.75].map(|k| e.c.p(e.a + (e.b - e.a) * k)));
        }
        for f in &self.faces {
            let t = f.tris(Fine { chord: 0.01, angle: 0.4, relative: true });
            p.extend(t.p.iter().copied());
            p.extend(t.t.iter().map(|k| f.s.foot(k.iter().map(|i| t.p[*i as usize]).sum::<DVec3>() / 3.0)));
        }
        p
    }
    /// How far apart two bodies are, and where.
    pub fn gap(&self, o: &Body) -> (f64, DVec3, DVec3) {
        let (a, b) = (self.points(), o.points());
        for p in &a {
            if o.at(*p) != Side::Out {
                return (0.0, *p, *p);
            }
        }
        for p in &b {
            if self.at(*p) != Side::Out {
                return (0.0, *p, *p);
            }
        }
        // To and fro between the two from the likeliest places.
        let mut c: Vec<(f64, DVec3)> = a.iter().map(|p| (b.iter().map(|q| q.distance_squared(*p)).fold(f64::INFINITY, f64::min), *p)).collect();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = (f64::INFINITY, DVec3::ZERO, DVec3::ZERO);
        let mut tried: Vec<DVec3> = vec![];
        let apart = self.bbox().size() * 0.05;
        for (_, p) in c {
            if tried.len() >= 12 {
                break;
            }
            if tried.iter().any(|t| t.distance(p) < apart) {
                continue;
            }
            tried.push(p);
            let (mut p, mut last) = (p, f64::INFINITY);
            for _ in 0..200 {
                let q = o.nearest(p).0;
                p = self.nearest(q).0;
                let d = p.distance(q);
                if d < best.0 {
                    best = (d, p, q);
                }
                if last - d < 1e-12 * (1.0 + d) {
                    break;
                }
                last = d;
            }
        }
        best
    }
}

fn mesh_of(faces: &[&F], t: Tessellation) -> Result<Mesh, Error> {
    let fine = t.fine();
    let mut all = crate::many::spread(faces, |f| f.tris(fine));
    // Shorter pieces where those of some edges go across others.
    while all.iter().flat_map(|t| &t.crossed).fold(false, |any, e| e.denser() | any) {
        all = crate::many::spread(faces, |f| f.tris(fine));
    }
    let mut m = Mesh::default();
    for (f, t) in faces.iter().zip(all) {
        let at = m.vertices.len();
        m.vertices.extend(&t.p);
        m.normals.extend(&t.n);
        m.indices.extend(t.t.iter().flatten().map(|i| at + *i as usize));
        m.face_ids.extend(std::iter::repeat_n(f.id, t.t.len()));
    }
    Ok(m)
}

pub(crate) fn pieces_of<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Vec<Piece> {
    edges.into_iter().map(Edge::piece).collect()
}

/// Closed chains of edges in one plane, as faces.
pub(crate) fn profile_faces<'a>(profile: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<F>, String> {
    let c = make::chains(&pieces_of(profile), 1e-5);
    if c.is_empty() {
        return Err("there is no profile".into());
    }
    if c.iter().any(|c| !c.1) {
        return Err("the profile is open".into());
    }
    let l: Vec<Loop> = c.into_iter().map(|c| c.0).collect();
    let f = make::plane_of(&l.iter().flatten().collect::<Vec<_>>()).ok_or("the profile is not flat")?;
    make::flat_faces(l, &f)
}

// ---------- booleans ----------

/// Solids put together in some way, worked out at the end. The clauses are
/// joined; in each, the solids named (from 1, less than 0 for "not") are met.
pub struct Boolean<S = Solid> {
    solids: Vec<S>,
    clauses: Vec<i64>,
}

impl Default for Boolean<Solid> {
    fn default() -> Self {
        Boolean { solids: vec![], clauses: vec![] }
    }
}

impl Clone for Boolean<Solid> {
    fn clone(&self) -> Self {
        Boolean { solids: self.solids.iter().map(Solid::share).collect(), clauses: self.clauses.clone() }
    }
}

impl Boolean<Solid> {
    pub fn solids(&self) -> &[Solid] {
        &self.solids
    }
    pub fn clauses(&self) -> &[i64] {
        &self.clauses
    }
    pub fn build(self) -> Result<Solid, Error> {
        let mut v = self.build_vec()?;
        if v.len() == 1 { Ok(v.remove(0)) } else { Err(Error::NotOne(v.len())) }
    }
    fn split(c: &[i64]) -> Vec<Vec<i64>> {
        c.split(|x| *x == 0).filter(|c| !c.is_empty()).map(<[i64]>::to_vec).collect()
    }
    fn with(mut self, o: Self, f: impl Fn(&[Vec<i64>], &[Vec<i64>]) -> Vec<Vec<i64>>) -> Self {
        let by = self.solids.len() as i64;
        let b: Vec<Vec<i64>> = Self::split(&o.clauses).into_iter().map(|c| c.into_iter().map(|x| x + by * x.signum()).collect()).collect();
        let c = f(&Self::split(&self.clauses), &b);
        self.solids.extend(o.solids);
        self.clauses = c.into_iter().flat_map(|mut c| {
            c.push(0);
            c
        }).collect();
        self
    }
    pub fn build_vec(self) -> Result<Vec<Solid>, Error> {
        if self.solids.is_empty() || self.clauses.is_empty() {
            return Err(Error::NotOne(0));
        }
        let body = |i: i64| &self.solids[i.unsigned_abs() as usize - 1].body;
        let mut from: HashMap<u64, Vec<u64>> = HashMap::new();
        for s in &self.solids {
            for f in &s.body.faces {
                from.entry(f.id).or_insert_with(|| vec![f.id]);
            }
        }
        let mut step = |a: &Body, b: &Body, op: Op| -> Result<Body, Error> {
            let m = boolean::combine(a, b, op).map_err(Error::Boolean)?;
            for [n, o] in &m.from {
                if n != o {
                    let s = from.get(o).cloned().unwrap_or_else(|| vec![*o]);
                    let e = from.entry(*n).or_default();
                    for x in s {
                        if !e.contains(&x) {
                            e.push(x);
                        }
                    }
                }
            }
            Ok(m.body)
        };
        let mut parts: Vec<Body> = vec![];
        for c in Self::split(&self.clauses) {
            let Some(first) = c.iter().find(|x| **x > 0) else { return Err(Error::Boolean("a space without end".into())) };
            let mut b = body(*first).clone();
            let mut skip = true;
            for x in c.iter().filter(|x| **x > 0) {
                if skip && x == first {
                    skip = false;
                    continue;
                }
                b = step(&b, body(*x), Op::Common)?;
            }
            for t in apart(c.iter().filter(|x| **x < 0).map(|x| body(*x))) {
                b = step(&b, &t, Op::Cut)?;
            }
            if !b.faces.is_empty() {
                parts.push(b);
            }
        }
        let mut all = Body::default();
        for p in if parts.len() > 2 { apart(parts.iter()) } else { parts } {
            all = if all.faces.is_empty() { p } else { step(&all, &p, Op::Join)? };
        }
        // Copies of a body elsewhere have the ids of the first; here each
        // face needs its own.
        let mut seen = std::collections::HashSet::new();
        for f in &mut all.faces {
            if !seen.insert(f.id) {
                let n = new_id();
                if let Some(s) = from.get(&f.id).cloned() {
                    from.insert(n, s);
                }
                *f = face_id(n, f.s.clone(), f.flip, f.loops.clone());
            }
        }
        let history: Vec<[u64; 2]> = all.faces.iter().flat_map(|f| from.get(&f.id).into_iter().flatten().map(|s| [f.id, *s])).collect();
        let mut colors = HashMap::new();
        for [n, o] in &history {
            if let Some(c) = self.solids.iter().find_map(|s| s.colors.get(o)) {
                colors.entry(*n).or_insert(*c);
            }
        }
        let own = self.solids[0].colors.get(&self.solids[0].id).copied();
        Ok(all
            .solids()
            .into_iter()
            .map(|b| {
                let mut s = Solid::new(b);
                let ids: std::collections::HashSet<u64> = s.body.faces.iter().map(|f| f.id).collect();
                s.history = history.iter().filter(|h| ids.contains(&h[0])).copied().collect();
                s.colors = colors.clone();
                if let Some(c) = own {
                    s.colors.insert(s.id, c);
                }
                s
            })
            .collect())
    }
}

/// Bodies that do not come near each other, as one.
fn apart<'a>(b: impl Iterator<Item = &'a Body>) -> Vec<Body> {
    let mut out: Vec<(Vec<Bbox>, Body)> = vec![];
    for b in b {
        let x = b.bbox().grow(1e-3);
        match out.iter_mut().find(|o| !o.0.iter().any(|y| y.touches(&x))) {
            Some(o) => {
                o.0.push(x);
                o.1.faces.extend(b.faces.iter().cloned());
            }
            None => out.push((vec![x], b.clone())),
        }
    }
    out.into_iter().map(|x| x.1).collect()
}

impl From<Solid> for Boolean<Solid> {
    fn from(s: Solid) -> Self {
        Boolean { solids: vec![s], clauses: vec![1, 0] }
    }
}

impl From<&Solid> for Boolean<Solid> {
    fn from(s: &Solid) -> Self {
        s.share().into()
    }
}

impl From<&Boolean<Solid>> for Boolean<Solid> {
    fn from(s: &Boolean<Solid>) -> Self {
        s.clone()
    }
}

macro_rules! ops {
    ($($l:ty),*) => { $(
        impl<T: Into<Boolean<Solid>>> std::ops::Add<T> for $l {
            type Output = Boolean<Solid>;
            fn add(self, o: T) -> Boolean<Solid> {
                Boolean::<Solid>::from(self).with(o.into(), |a, b| [a, b].concat())
            }
        }
        impl<T: Into<Boolean<Solid>>> std::ops::Mul<T> for $l {
            type Output = Boolean<Solid>;
            fn mul(self, o: T) -> Boolean<Solid> {
                Boolean::<Solid>::from(self).with(o.into(), |a, b| a.iter().flat_map(|x| b.iter().map(move |y| [x.clone(), y.clone()].concat())).collect())
            }
        }
        impl<T: Into<Boolean<Solid>>> std::ops::Sub<T> for $l {
            type Output = Boolean<Solid>;
            fn sub(self, o: T) -> Boolean<Solid> {
                Boolean::<Solid>::from(self).with(o.into(), |a, b| {
                    // Not (p and q) or ...: one of each clause, turned round.
                    let mut not: Vec<Vec<i64>> = vec![vec![]];
                    for c in b {
                        not = not.iter().flat_map(|n| c.iter().map(move |x| [n.clone(), vec![-x]].concat())).collect();
                    }
                    a.iter().flat_map(|x| not.iter().map(move |y| [x.clone(), y.clone()].concat())).collect()
                })
            }
        }
    )* };
}
ops!(Solid, &Solid, Boolean<Solid>);
