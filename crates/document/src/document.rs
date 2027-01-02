//! Part document: an ordered, parametric feature tree.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::sketch::{EntityId, Sketch};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureId(pub u32);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum StdPlane {
    Front,
    Top,
    Right,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum StdAxis {
    X,
    Y,
    Z,
}

impl StdAxis {
    pub fn dir(self) -> DVec3 {
        match self {
            StdAxis::X => DVec3::X,
            StdAxis::Y => DVec3::Y,
            StdAxis::Z => DVec3::Z,
        }
    }
}

/// An oriented plane with in-plane axes (a sketch's coordinate system).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Frame {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
}

impl Frame {
    pub fn normal(&self) -> DVec3 {
        self.x.cross(self.y).normalize()
    }
    pub fn to_world(&self, p: DVec2) -> DVec3 {
        self.origin + self.x * p.x + self.y * p.y
    }
    pub fn to_local(&self, p: DVec3) -> DVec2 {
        let d = p - self.origin;
        DVec2::new(d.dot(self.x), d.dot(self.y))
    }
    pub fn offset(&self, d: f64) -> Frame {
        Frame { origin: self.origin + self.normal() * d, ..*self }
    }
    pub fn flipped(&self) -> Frame {
        // Keep x, flip y so the normal reverses.
        Frame { origin: self.origin, x: -self.x, y: self.y }
    }
    /// Build a frame from a plane point + normal, choosing in-plane axes the
    /// way SolidWorks does for faces: x along the most "horizontal" world axis.
    pub fn from_normal(origin: DVec3, n: DVec3) -> Frame {
        let n = n.normalize();
        for (std, frame) in [StdPlane::Front, StdPlane::Top, StdPlane::Right].map(|p| (p, StdPlane::frame(p))) {
            let _ = std;
            if frame.normal().dot(n) > 0.9999 {
                return Frame { origin, ..frame };
            }
            if frame.normal().dot(n) < -0.9999 {
                return Frame { origin, x: -frame.x, y: frame.y };
            }
        }
        let up = if n.y.abs() < 0.9 { DVec3::Y } else { DVec3::Z };
        let x = up.cross(n).normalize();
        let y = n.cross(x).normalize();
        Frame { origin, x, y }
    }
}

impl StdPlane {
    /// SolidWorks conventions: Front = XY, Top = XZ (looking down -Y), Right = YZ.
    pub fn frame(self) -> Frame {
        match self {
            StdPlane::Front => Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y },
            StdPlane::Top => Frame { origin: DVec3::ZERO, x: DVec3::X, y: -DVec3::Z },
            StdPlane::Right => Frame { origin: DVec3::ZERO, x: -DVec3::Z, y: DVec3::Y },
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            StdPlane::Front => "Front Plane",
            StdPlane::Top => "Top Plane",
            StdPlane::Right => "Right Plane",
        }
    }
}

/// Geometric signature used to re-find a face after rebuilds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct FaceRef {
    pub point: DVec3,
    /// Outward normal for planar faces, zero otherwise.
    pub normal: DVec3,
    /// Radius of round faces (0: unknown), to tell coaxial ones apart.
    #[serde(default)]
    pub radius: f64,
}

/// Geometric signature used to re-find an edge after rebuilds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct EdgeRef {
    pub mid: DVec3,
    pub a: DVec3,
    pub b: DVec3,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum PlaneRef {
    Std(StdPlane),
    Face(FaceRef),
    Feature(FeatureId),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum AxisRef {
    Std(StdAxis),
    Edge(EdgeRef),
    /// A reference axis.
    Feature(FeatureId),
    /// A line of a sketch.
    Sketch(FeatureId, usize),
    /// Axis of a cylindrical/conical face.
    Face(FaceRef),
}

impl PlaneRef {
    /// The feature it is, if it is one.
    pub fn feature(&self) -> Option<FeatureId> {
        if let PlaneRef::Feature(id) = self { Some(*id) } else { None }
    }
}

impl AxisRef {
    /// The reference axis it is, or the sketch it is a line of.
    pub fn feature(&self) -> Option<FeatureId> {
        if let AxisRef::Feature(id) | AxisRef::Sketch(id, _) = self { Some(*id) } else { None }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EndCondition {
    Blind,
    ThroughAll,
    MidPlane,
    UpToSurface,
    /// Short of a surface, or beyond it.
    OffsetFromSurface,
    UpToVertex,
    /// As far as the first faces ahead that stop all of the profile.
    UpToNext,
    /// As far as a body.
    UpToBody,
    /// Through all to both sides of the sketch.
    ThroughAllBoth,
}

/// Target of an Up To end condition.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum UpTo {
    Surface(PlaneRef),
    Vertex(EdgeRef, crate::sketch::EdgeSpot),
    Body(BodyMark),
}

/// From: what an extrusion begins at.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FromKind {
    #[default]
    SketchPlane,
    Surface,
    Vertex,
    Offset,
}

/// What else a sweep can do.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SweepMore {
    /// Circular Profile: a circle of this diameter along the path, instead
    /// of a sketch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<f64>,
    /// Profile Orientation: Keep Normal Constant, rather than Follow Path.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_normal: bool,
    /// Profile Twist: Specify Twist Value, over all of the path.
    #[serde(default)]
    pub twist_deg: f64,
    /// Guide Curves: the profile turns and grows to stay on them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<FeatureId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin: Option<Thin>,
}

impl SweepMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// Thin Feature: a wall instead of a solid.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Thin {
    pub thickness: f64,
    pub mid_plane: bool,
    pub reverse: bool,
}

impl EndCondition {
    pub fn label(self) -> &'static str {
        match self {
            EndCondition::Blind => "Blind",
            EndCondition::ThroughAll => "Through All",
            EndCondition::MidPlane => "Mid Plane",
            EndCondition::UpToSurface => "Up To Surface",
            EndCondition::OffsetFromSurface => "Offset From Surface",
            EndCondition::UpToVertex => "Up To Vertex",
            EndCondition::UpToNext => "Up To Next",
            EndCondition::UpToBody => "Up To Body",
            EndCondition::ThroughAllBoth => "Through All - Both",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExtrudeParams {
    pub end: EndCondition,
    pub depth: f64,
    pub reverse: bool,
    pub dir2: Option<(EndCondition, f64)>,
    /// Cut only: remove material outside the profile.
    pub flip_side: bool,
    /// Boss only: join the bodies it touches.
    #[serde(default = "yes")]
    pub merge: bool,
    /// Start this far from the sketch plane.
    #[serde(default)]
    pub start_offset: f64,
    #[serde(default)]
    pub up_to: Option<UpTo>,
    /// Draft angle in degrees; 0 for none.
    #[serde(default)]
    pub draft_deg: f64,
    #[serde(default)]
    pub draft_outward: bool,
    #[serde(default)]
    pub thin: Option<Thin>,
    /// Offset From Surface, Up To Vertex: stop this far short of it; less
    /// than 0 goes beyond it. (Of Direction 2 it is the number in `dir2`.)
    #[serde(default)]
    pub up_to_offset: f64,
    /// Offset From Surface, Reverse offset: beyond the surface; of each
    /// direction.
    #[serde(default, skip_serializing_if = "neither")]
    pub beyond: [bool; 2],
    /// Offset From Surface, Translate surface: the surface is moved along
    /// the extrusion as it is, instead of grown or shrunk.
    #[serde(default, skip_serializing_if = "neither")]
    pub translate: [bool; 2],
    /// Selected Contours: a point of the sketch in each area picked. None:
    /// the whole sketch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<[f64; 2]>,
    /// From: a plane, a flat face or a vertex the extrusion begins at,
    /// instead of the sketch plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<UpTo>,
    /// Where Direction 2 ends, if at a surface or a vertex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to2: Option<UpTo>,
    /// Cap ends of a thin feature: how thick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<f64>,
    /// Which of these was chosen, before anything is picked for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_as: Option<FromKind>,
}

fn yes() -> bool {
    true
}

fn neither(x: &[bool; 2]) -> bool {
    *x == [false; 2]
}

impl EndCondition {
    /// Does it end at a surface that is picked?
    pub fn at_surface(self) -> bool {
        matches!(self, EndCondition::UpToSurface | EndCondition::OffsetFromSurface)
    }
}

impl ExtrudeParams {
    /// How far short of its surface a direction (0 or 1) ends.
    pub fn short_of(&self, direction: usize) -> f64 {
        let d = match (direction, self.dir2) {
            (0, _) => self.up_to_offset,
            (_, Some((EndCondition::OffsetFromSurface, d))) => d,
            _ => 0.0,
        };
        if self.beyond[direction] { -d } else { d }
    }

    /// Before 0.20.3 an offset was a check box of Up To Surface.
    pub fn offset_as_end(&mut self) {
        if self.end == EndCondition::UpToSurface && self.up_to_offset != 0.0 {
            self.end = EndCondition::OffsetFromSurface;
            self.beyond[0] = self.up_to_offset < 0.0;
            self.up_to_offset = self.up_to_offset.abs();
        }
    }

    /// Another end for Direction 1. The offset begins as the depth was.
    pub fn set_end(&mut self, end: EndCondition) {
        let offset = |e| e == EndCondition::OffsetFromSurface;
        if offset(end) && !offset(self.end) {
            self.up_to_offset = self.depth;
        } else if offset(self.end) && !offset(end) {
            (self.up_to_offset, self.beyond[0], self.translate[0]) = (0.0, false, false);
        }
        self.end = end;
    }

    pub fn from_kind(&self) -> FromKind {
        self.from_as.unwrap_or(match self.from {
            Some(UpTo::Vertex(..)) => FromKind::Vertex,
            Some(_) => FromKind::Surface,
            None if self.start_offset != 0.0 => FromKind::Offset,
            None => FromKind::SketchPlane,
        })
    }
}

impl Default for ExtrudeParams {
    fn default() -> Self {
        Self { end: EndCondition::Blind, depth: 10.0, reverse: false, dir2: None, flip_side: false, merge: true, start_offset: 0.0, up_to: None, draft_deg: 0.0, draft_outward: false, thin: None, up_to_offset: 0.0, beyond: [false; 2], translate: [false; 2], contours: vec![], from: None, up_to2: None, cap: None, from_as: None }
    }
}

/// Fillet parameters beyond one radius (SolidWorks' Multiple Radius and
/// Variable Size Fillet).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FilletMore {
    /// A radius of its own for each edge, in the order of `edges`; 0 or
    /// missing: the feature's radius.
    #[serde(default)]
    pub radii: Vec<f64>,
    /// Variable size: the radius at the end of each edge; at its start it
    /// is the edge's own radius.
    #[serde(default)]
    pub end_radius: Option<f64>,
    /// Fillet Type: constant size on edges, between two sets of faces, or
    /// a full round over a center face.
    #[serde(default, skip_serializing_if = "FilletKind::is_constant")]
    pub kind: FilletKind,
    /// Face Fillet: the second face set (the first is the feature's faces);
    /// Full Round: the second side face set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces2: Vec<FaceRef>,
    /// Full Round: the center face set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub center: Vec<FaceRef>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FilletKind {
    #[default]
    Constant,
    Face,
    FullRound,
}

impl FilletKind {
    pub fn is_constant(&self) -> bool {
        *self == FilletKind::Constant
    }
}

impl FilletMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// The radii at both ends of edge `i`.
    pub fn of(&self, i: usize, radius: f64) -> (f64, f64) {
        let r = self.radii.get(i).copied().filter(|r| *r > 0.0).unwrap_or(radius);
        (r, self.end_radius.filter(|r| *r > 0.0).unwrap_or(r))
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChamferKind {
    /// The same distance on both faces.
    #[default]
    Distance,
    /// A distance, and the angle the bevel makes with that face.
    AngleDistance,
    /// A distance on each face.
    DistanceDistance,
    /// The corner where three edges meet cut off, a distance along each.
    Vertex,
}

/// Chamfer types of SolidWorks.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChamferMore {
    pub kind: ChamferKind,
    /// Angle-Distance: the angle (degrees, 45 if 0); Distance-Distance: the
    /// second distance.
    pub second: f64,
    /// The distance is measured on the other face.
    pub flip: bool,
    /// Distance 3, and the vertex (an edge, near its end), for a corner.
    #[serde(default)]
    pub third: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex: Option<(EdgeRef, crate::sketch::EdgeSpot)>,
}

/// What an angle of a revolve goes up to, instead of a value.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum RevolveEnd {
    #[default]
    Blind,
    UpToVertex,
    UpToSurface,
}

impl ChamferMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// How a loft leaves its first profile or reaches its last.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum LoftEndKind {
    /// No constraint.
    #[default]
    None,
    /// Square to the profile's plane. At a point profile: rounded, the
    /// surface leaving the point in its plane, like a dome.
    NormalToProfile,
    /// Along a line, an edge or an axis.
    DirectionVector,
    /// On from the faces of the body that the profile's edges lie on.
    TangencyToFace,
}

/// A start or end constraint of a loft.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LoftEnd {
    #[serde(default)]
    pub kind: LoftEndKind,
    /// Tangent length: how far the surface holds the direction (1 is the
    /// usual).
    #[serde(default = "one")]
    pub length: f64,
    /// Normal To Profile and Direction Vector: opening out (or in, below
    /// zero) by this angle.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub draft_deg: f64,
    /// Direction Vector: which way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<AxisRef>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn one() -> f64 {
    1.0
}

impl Default for LoftEnd {
    fn default() -> Self {
        Self { kind: LoftEndKind::None, length: 1.0, draft_deg: 0.0, along: None }
    }
}

/// Loft options beyond the profiles: guide curves, a centerline, and how
/// the loft leaves the first profile and reaches the last.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LoftMore {
    /// Curves the loft follows between the profiles (sketches, 3D sketches
    /// or curves); each should touch every profile.
    #[serde(default)]
    pub guides: Vec<FeatureId>,
    /// A curve the middles of the sections follow.
    #[serde(default)]
    pub centerline: Option<FeatureId>,
    #[serde(default)]
    pub start: LoftEnd,
    #[serde(default)]
    pub end: LoftEnd,
    /// Thin Feature: a wall of this thickness instead of a solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thin: Option<LoftThin>,
    /// Close loft: from the last profile on to the first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// The wall of a thin loft.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LoftThin {
    pub thickness: f64,
    /// Outside the profiles (Reverse Direction) instead of inside.
    #[serde(default)]
    pub outward: bool,
    /// Close the first and the last profile with a wall too.
    #[serde(default)]
    pub cap_ends: bool,
}

impl Default for LoftThin {
    fn default() -> Self {
        Self { thickness: 1.0, outward: false, cap_ends: false }
    }
}

impl LoftMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// Pattern parameters beyond the counts, as in SolidWorks.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PatternMore {
    /// Instances left out, as (step in direction 1, step in direction 2),
    /// the seed being (0, 0). For circular patterns the second is 0, or 1
    /// for the instances of Direction 2.
    #[serde(default)]
    pub skip: Vec<(u32, u32)>,
    /// Bodies to Pattern: each copy is a body of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<BodyMark>,
    /// Linear, Direction 2: Pattern seed only, not the instances of
    /// Direction 1.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub seed_only: bool,
    /// Linear: Up to reference, for Direction 1 and 2: the instances reach
    /// as far as a plane or a flat face, the spacing following.
    #[serde(default, skip_serializing_if = "no_reach")]
    pub reach: [Option<Reach>; 2],
    /// Circular: Direction 2, the other way round the axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round2: Option<Round2>,
    /// Geometry pattern is off: features that end at a surface or a vertex
    /// are built again at each instance, to end there. (Else, and always
    /// before there was a choice, every instance is a copy of the seed.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solve: bool,
    /// Propagate visual properties: the instances look as the seed does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub visual: bool,
    /// Vary sketch: Direction 1 is this dimension of the seed's sketch, which
    /// grows by the spacing, the sketch being solved again for each instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vary: Option<crate::equation::DimKey>,
    /// Instances to Vary: how much the spacing grows from one instance to the
    /// next (in degrees round an axis), for Direction 1 and 2.
    #[serde(default, skip_serializing_if = "no_growth")]
    pub grow: [f64; 2],
    /// And how much dimensions of the seed grow, in each direction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dims: Vec<(crate::equation::DimKey, [f64; 2])>,
}

fn no_growth(g: &[f64; 2]) -> bool {
    *g == [0.0; 2]
}

/// The second plane of a Mirror, and its options. (Merge solids is in the
/// feature's scope.)
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct MirrorMore {
    /// Secondary Mirror Face/Plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<PlaneRef>,
    /// Mirror seed only: the second plane does not mirror what the first made.
    #[serde(default)]
    pub seed_only: bool,
    /// Propagate visual properties.
    #[serde(default)]
    pub visual: bool,
}

impl MirrorMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

impl PatternMore {
    /// What a pattern made now begins with.
    pub fn new() -> Self {
        PatternMore { solve: true, visual: true, ..Default::default() }
    }

    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// Up to reference: the last instance this far short of a plane or a flat
/// face, measured from the middle of what is patterned.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Reach {
    /// None until a plane or face is picked.
    #[serde(default)]
    pub to: Option<PlaneRef>,
    /// Offset distance, back from the reference.
    #[serde(default)]
    pub offset: f64,
    /// Reverse offset: beyond the reference.
    #[serde(default)]
    pub flip: bool,
}

/// Circular Direction 2: instances the other way round the axis.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Round2 {
    pub angle_deg: f64,
    pub count: u32,
    pub equal_spacing: bool,
    /// Symmetric: as Direction 1, mirrored.
    pub symmetric: bool,
}

fn no_reach(r: &[Option<Reach>; 2]) -> bool {
    r.iter().all(Option::is_none)
}

/// Revolve parameters of SolidWorks beyond one direction.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RevolveMore {
    /// Direction 2: an angle the other way.
    #[serde(default)]
    pub angle2_deg: Option<f64>,
    /// Thin Feature: a wall along the sketch.
    #[serde(default)]
    pub thin: Option<Thin>,
    /// Selected Contours, as in Extrude.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contours: Vec<[f64; 2]>,
    /// Up To Vertex or Surface, for Direction 1 and 2.
    #[serde(default)]
    pub ends: [RevolveEnd; 2],
    #[serde(default)]
    pub up_to: [Option<UpTo>; 2],
}

impl RevolveMore {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum HoleType {
    Simple,
    Counterbore,
    Countersink,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HoleParams {
    pub kind: HoleType,
    pub diameter: f64,
    pub depth: f64,
    pub through_all: bool,
    pub cbore_diameter: f64,
    pub cbore_depth: f64,
    pub csk_diameter: f64,
    pub csk_angle_deg: f64,
    /// Cone left by the drill (blind holes).
    #[serde(default)]
    pub drill_tip: bool,
    /// Screw size from the table ("M6"); empty when sized by hand.
    #[serde(default)]
    pub size: String,
    /// How loosely a screw fits (ISO 273): 0 close, 1 normal, 2 loose.
    #[serde(default = "normal_fit")]
    pub fit: u8,
    /// Up To Next: only through the first wall, instead of all of them.
    #[serde(default)]
    pub up_to_next: bool,
    /// Head clearance of a counterbore: so much deeper.
    #[serde(default)]
    pub head_clearance: f64,
    /// Near side and far side countersinks: diameter and angle.
    #[serde(default)]
    pub near_csk: Option<[f64; 2]>,
    #[serde(default)]
    pub far_csk: Option<[f64; 2]>,
    /// A plain hole drilled for a tap, not to let a screw through.
    #[serde(default)]
    pub tapped: bool,
    /// How deep the thread of a tapped blind hole goes; 0 is twice the
    /// screw's size, as far as the drill goes.
    #[serde(default)]
    pub thread_depth: f64,
    /// Sizes of the ANSI Inch standard ("1/4", "#10") rather than ISO.
    #[serde(default)]
    pub inch: bool,
    /// 3D printing: so much wider than its size (holes come out small), and
    /// its counterbore too.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clearance: f64,
    /// 3D printing: a roof that prints without support, for a hole that lies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teardrop: Option<Teardrop>,
    /// A plain hole for a brass insert that is melted in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub insert: bool,
}

/// The roof of a teardrop hole.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Teardrop {
    /// Cut off level with the top of the circle, rather than pointed.
    pub flat: bool,
    /// How far its sides lean from upright.
    pub angle_deg: f64,
    /// Which way is up as it is printed: +X, -X, +Y, -Y, +Z, -Z.
    pub up: u8,
}

impl Default for Teardrop {
    fn default() -> Self {
        Teardrop { flat: false, angle_deg: 45.0, up: 2 }
    }
}

impl Teardrop {
    pub const UPS: [&'static str; 6] = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];

    pub fn up_dir(&self) -> DVec3 {
        [DVec3::X, -DVec3::X, DVec3::Y, -DVec3::Y, DVec3::Z, -DVec3::Z][self.up.min(5) as usize]
    }
}

fn normal_fit() -> u8 {
    1
}

impl Default for HoleParams {
    fn default() -> Self {
        Self { kind: HoleType::Simple, diameter: 6.6, depth: 10.0, through_all: true, cbore_diameter: 11.0, cbore_depth: 6.4, csk_diameter: 13.0, csk_angle_deg: 90.0, drill_tip: false, size: "M6".into(), fit: 1, tapped: false, thread_depth: 0.0, inch: false, up_to_next: false, head_clearance: 0.0, near_csk: None, far_csk: None, clearance: 0.0, teardrop: None, insert: false }
    }
}

impl HoleParams {
    /// Set the sizes from the screw size, fit and type, as the Hole Wizard
    /// does. Nothing changes for a hole sized by hand.
    pub fn apply_size(&mut self) {
        if self.insert && self.kind == HoleType::Simple {
            // Other sizes have no insert: the most common one instead.
            let all = crate::extra::INSERT_SIZES;
            let r = all.iter().find(|r| r.0 == self.size).unwrap_or(&all[2]);
            (self.size, self.inch, self.diameter, self.depth) = (r.0.into(), false, r.1, r.2 + 1.0);
            return;
        }
        if let Some(r) = crate::extra::HOLE_SIZES_INCH.iter().find(|r| r.0 == self.size.trim()) {
            let mm = |inch: f64| (inch * 25.4 * 1e4).round() / 1e4;
            self.inch = true;
            self.diameter = mm(if self.tapped && self.kind == HoleType::Simple { r.3 } else { r.2[self.fit.min(2) as usize] });
            self.cbore_diameter = mm(r.4);
            self.cbore_depth = mm(r.5);
            self.csk_diameter = mm(r.6);
            self.csk_angle_deg = 82.0;
            return;
        }
        let Some(i) = crate::extra::HOLE_SIZES.iter().position(|r| r.0 == self.size) else { return };
        let (_, _, drill, cb, cb_depth, cs) = crate::extra::HOLE_SIZES[i];
        let clear = crate::extra::HOLE_FITS[i][self.fit.min(2) as usize];
        self.inch = false;
        self.diameter = if self.tapped && self.kind == HoleType::Simple { drill } else { clear };
        self.cbore_diameter = cb;
        self.cbore_depth = cb_depth;
        self.csk_diameter = cs;
        self.csk_angle_deg = 90.0;
    }

    /// How wide it is made: its size and what is added for printing.
    pub fn bore(&self) -> f64 {
        self.diameter + self.clearance
    }

    /// The screw's size in mm ("M6" is 6), if it has one.
    pub fn nominal(&self) -> Option<f64> {
        let n = self.size.trim();
        // Inch: "#10" by its number, "1/4" and "1" as they read.
        if let Some(k) = n.strip_prefix('#') {
            return k.parse::<f64>().ok().map(|k| (0.060 + 0.013 * k) * 25.4);
        }
        if let Some((a, b)) = n.split_once('/') {
            return Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b > 0.0)? * 25.4);
        }
        if crate::extra::HOLE_SIZES_INCH.iter().any(|r| r.0 == n) {
            return n.parse::<f64>().ok().map(|x| x * 25.4);
        }
        n.strip_prefix(['M', 'm'])?.parse::<f64>().ok().filter(|d| *d > 0.0)
    }

    /// What a tapped hole's thread is, as a callout gives it: "M6 - 6H" and
    /// how deep it goes (None: right through). None for a hole that is not
    /// tapped.
    pub fn thread(&self) -> Option<(String, Option<f64>)> {
        if !self.tapped || self.insert || self.kind != HoleType::Simple {
            return None;
        }
        let d = self.nominal()?;
        let size = match crate::extra::HOLE_SIZES_INCH.iter().find(|r| r.0 == self.size.trim()) {
            Some(r) => format!("{}-{} UNC - 2B", r.0, r.1),
            None => format!("{} - 6H", self.size.trim().to_uppercase()),
        };
        if self.through_all {
            return Some((size, None));
        }
        let deep = if self.thread_depth > 0.0 { self.thread_depth } else { 2.0 * d };
        Some((size, Some(deep.min(self.depth))))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum SplitTool {
    /// Open chains or closed contours of a sketch.
    Sketch(FeatureId),
    /// Plane or planar face.
    Plane(PlaneRef),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum FeatureKind {
    Sketch { plane: PlaneRef, sketch: Sketch },
    RefPlane { base: PlaneRef, offset: f64, flip: bool },
    Extrude { sketch: FeatureId, cut: bool, params: ExtrudeParams },
    Revolve {
        sketch: FeatureId,
        cut: bool,
        angle_deg: f64,
        /// A line of the profile sketch (a centerline or any line).
        #[serde(default)]
        axis: Option<EntityId>,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        mid_plane: bool,
        /// Instead of a line of the sketch: a model edge, a reference axis, a
        /// line of another sketch or a round face.
        #[serde(default)]
        edge_axis: Option<AxisRef>,
        /// Direction 2 and Thin Feature, as in SolidWorks.
        #[serde(default, skip_serializing_if = "RevolveMore::is_plain")]
        more: RevolveMore,
    },
    Fillet {
        radius: f64,
        edges: Vec<EdgeRef>,
        faces: Vec<FaceRef>,
        #[serde(default, skip_serializing_if = "FilletMore::is_plain")]
        more: FilletMore,
    },
    Chamfer {
        distance: f64,
        edges: Vec<EdgeRef>,
        faces: Vec<FaceRef>,
        #[serde(default, skip_serializing_if = "ChamferMore::is_plain")]
        more: ChamferMore,
    },
    Shell {
        thickness: f64,
        faces: Vec<FaceRef>,
        #[serde(default)]
        outward: bool,
        /// Multi-thickness Faces, each with the thickness of its wall.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        thick: Vec<(FaceRef, f64)>,
    },
    Extra(crate::extra::Extra),
    /// Helix on the circle of a sketch, for sweeping along.
    Helix { sketch: FeatureId, pitch: f64, revolutions: f64, start_deg: f64, reverse: bool, clockwise: bool },
    /// A profile swept along a sketch or a helix.
    Sweep { profile: FeatureId, path: FeatureId, cut: bool,
        #[serde(default, skip_serializing_if = "SweepMore::is_plain")]
        more: SweepMore,
    },
    /// Solid through several profiles.
    Loft {
        sketches: Vec<FeatureId>,
        cut: bool,
        ruled: bool,
        #[serde(default, skip_serializing_if = "LoftMore::is_plain")]
        more: LoftMore,
    },
    /// Move bodies, or make `count` copies, each one step further.
    CopyBody { bodies: Vec<BodyMark>, copy: bool, count: u32, delta: DVec3, origin: DVec3, angles_deg: DVec3 },
    /// Cut bodies apart; `remove` lists the resulting bodies to discard, and
    /// `marks` which those were: their order is not always the same.
    Split {
        tool: SplitTool,
        remove: Vec<usize>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marks: Vec<BodyMark>,
    },
    Hole { sketch: FeatureId, params: HoleParams },
    Mirror {
        features: Vec<FeatureId>,
        plane: PlaneRef,
        /// With no features: the mirrored bodies take the place of the
        /// ones there were, which makes the part its own opposite hand.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone: bool,
        /// Bodies to Mirror: these as they are, besides the features.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<BodyMark>,
        #[serde(default, skip_serializing_if = "MirrorMore::is_plain")]
        more: MirrorMore,
    },
    LinearPattern {
        features: Vec<FeatureId>,
        dir: AxisRef,
        reverse: bool,
        spacing: f64,
        count: u32,
        dir2: Option<(AxisRef, bool, f64, u32)>,
        #[serde(default, skip_serializing_if = "PatternMore::is_plain")]
        more: PatternMore,
    },
    CircularPattern {
        features: Vec<FeatureId>,
        axis: AxisRef,
        reverse: bool,
        angle_deg: f64,
        count: u32,
        equal_spacing: bool,
        #[serde(default, skip_serializing_if = "PatternMore::is_plain")]
        more: PatternMore,
    },
}

impl PartialEq for Sketch {
    fn eq(&self, other: &Self) -> bool {
        // Structural comparison through serialisation keeps this simple.
        serde_json::to_string(self).ok() == serde_json::to_string(other).ok()
    }
}

impl FeatureKind {
    pub fn base_name(&self) -> &'static str {
        match self {
            FeatureKind::Sketch { .. } => "Sketch",
            FeatureKind::RefPlane { .. } => "Plane",
            FeatureKind::Extrude { cut: false, .. } => "Boss-Extrude",
            FeatureKind::Extrude { cut: true, .. } => "Cut-Extrude",
            FeatureKind::Revolve { cut: false, .. } => "Revolve",
            FeatureKind::Revolve { cut: true, .. } => "Cut-Revolve",
            FeatureKind::Fillet { .. } => "Fillet",
            FeatureKind::Chamfer { .. } => "Chamfer",
            FeatureKind::Shell { .. } => "Shell",
            FeatureKind::Split { .. } => "Split",
            FeatureKind::CopyBody { .. } => "Body-Move/Copy",
            FeatureKind::Extra(e) => e.base_name(),
            FeatureKind::Helix { .. } => "Helix/Spiral",
            FeatureKind::Sweep { cut: false, .. } => "Sweep",
            FeatureKind::Sweep { cut: true, .. } => "Cut-Sweep",
            FeatureKind::Loft { cut: false, .. } => "Loft",
            FeatureKind::Loft { cut: true, .. } => "Cut-Loft",
            FeatureKind::Hole { .. } => "Hole",
            FeatureKind::Mirror { .. } => "Mirror",
            FeatureKind::LinearPattern { .. } => "LPattern",
            FeatureKind::CircularPattern { .. } => "CirPattern",
        }
    }

    /// Sketch consumed (absorbed) by this feature.
    pub fn sketch_input(&self) -> Option<FeatureId> {
        match self {
            FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } | FeatureKind::Hole { sketch, .. } => Some(*sketch),
            FeatureKind::Split { tool: SplitTool::Sketch(s), .. } => Some(*s),
            _ => None,
        }
    }

    /// Every feature absorbed by this one (shown under it in the tree).
    pub fn inputs(&self) -> Vec<FeatureId> {
        match self {
            FeatureKind::Helix { sketch, .. } => vec![*sketch],
            FeatureKind::Sweep { profile, path, more, .. } => [Some(*profile).filter(|_| more.circle.is_none()), Some(*path)].into_iter().flatten().chain(more.guides.iter().copied()).collect(),
            FeatureKind::Loft { sketches, more, .. } => {
                // (A direction picked before, for a constraint that is no longer it, is not used.)
                let along = [more.start, more.end].into_iter().filter(|e| e.kind == LoftEndKind::DirectionVector).filter_map(|e| e.along?.feature());
                sketches.iter().chain(&more.guides).chain(&more.centerline).copied().chain(along).collect()
            }
            FeatureKind::Extra(e) => e.inputs(),
            _ => self.sketch_input().into_iter().collect(),
        }
    }

    /// Every feature this one cannot be built without: what it absorbs, and
    /// the planes, axes and sketch lines it refers to. Not the features a
    /// pattern repeats, see `seeds`; nor what was picked for an option that
    /// is no longer the one chosen.
    pub fn depends(&self) -> Vec<FeatureId> {
        let surface = |t: &Option<UpTo>| if let Some(UpTo::Surface(p)) = t { p.feature() } else { None };
        let mut out = self.inputs();
        match self {
            FeatureKind::Extra(e) => return e.depends(),
            FeatureKind::Sketch { plane, .. } | FeatureKind::RefPlane { base: plane, .. } | FeatureKind::Split { tool: SplitTool::Plane(plane), .. } => out.extend(plane.feature()),
            FeatureKind::Extrude { params, .. } => {
                out.extend(surface(&params.from));
                if params.end.at_surface() {
                    out.extend(surface(&params.up_to));
                }
                if params.dir2.is_some_and(|d| d.0.at_surface()) && params.end != EndCondition::ThroughAllBoth {
                    out.extend(surface(&params.up_to2));
                }
            }
            FeatureKind::Revolve { edge_axis, more, .. } => {
                out.extend(edge_axis.and_then(|a| a.feature()));
                for (end, to) in more.ends.iter().zip(&more.up_to) {
                    if *end == RevolveEnd::UpToSurface {
                        out.extend(surface(to));
                    }
                }
            }
            FeatureKind::Mirror { plane, more, .. } => out.extend([Some(*plane), more.second].into_iter().flatten().filter_map(|p| p.feature())),
            FeatureKind::LinearPattern { dir, dir2, more, .. } => {
                out.extend(dir.feature());
                out.extend(dir2.and_then(|d| d.0.feature()));
                for (reach, used) in more.reach.iter().zip([true, dir2.is_some()]) {
                    out.extend(reach.as_ref().filter(|_| used).and_then(|r| r.to?.feature()));
                }
            }
            FeatureKind::CircularPattern { axis, .. } => out.extend(axis.feature()),
            _ => {}
        }
        out
    }

    /// The features and the bodies a pattern or mirror repeats.
    pub fn seeds(&self) -> Option<(&[FeatureId], &[BodyMark])> {
        match self {
            FeatureKind::Mirror { features, bodies, .. } => Some((features, bodies)),
            FeatureKind::LinearPattern { features, more, .. } | FeatureKind::CircularPattern { features, more, .. } => Some((features, &more.bodies)),
            FeatureKind::Extra(e) => e.seeds(),
            _ => None,
        }
    }

    pub fn is_plane(&self) -> bool {
        match self {
            FeatureKind::RefPlane { .. } => true,
            FeatureKind::Extra(e) => e.is_plane(),
            _ => false,
        }
    }

    /// Curves a sweep can follow, other than sketches.
    pub fn is_curve(&self) -> bool {
        match self {
            FeatureKind::Helix { .. } => true,
            FeatureKind::Extra(e) => e.is_curve(),
            _ => false,
        }
    }

    /// Can this feature be limited to some of the bodies?
    pub fn has_scope(&self) -> bool {
        use crate::extra::Extra;
        match self {
            FeatureKind::Extrude { .. } | FeatureKind::Revolve { .. } | FeatureKind::Hole { .. } | FeatureKind::Sweep { .. } | FeatureKind::Loft { .. } => true,
            FeatureKind::Mirror { .. } | FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } => true,
            FeatureKind::Extra(e) => matches!(e, Extra::Rib { .. } | Extra::Thread { .. } | Extra::SketchPattern { .. } | Extra::CurvePattern { .. } | Extra::FillPattern { .. } | Extra::Boundary { .. }),
            _ => false,
        }
    }

    /// Features that produce or remove body material (patternable).
    pub fn is_tool_feature(&self) -> bool {
        matches!(self, FeatureKind::Extrude { .. } | FeatureKind::Revolve { .. } | FeatureKind::Hole { .. } | FeatureKind::Sweep { .. } | FeatureKind::Loft { .. } | FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } | FeatureKind::Mirror { .. } | FeatureKind::Extra(crate::extra::Extra::Rib { .. } | crate::extra::Extra::Thread { .. } | crate::extra::Extra::Wrap { .. } | crate::extra::Extra::SurfaceExtrude { .. } | crate::extra::Extra::Flex { .. } | crate::extra::Extra::LoftedBend { .. })) || matches!(self, FeatureKind::Extra(crate::extra::Extra::Surf(s)) if s.op.makes())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Feature {
    pub id: FeatureId,
    pub name: String,
    pub kind: FeatureKind,
    #[serde(default)]
    pub suppressed: bool,
    #[serde(default, skip_serializing_if = "Scope::is_default")]
    pub scope: Scope,
}

/// Feature Scope: the bodies a feature may change.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scope {
    /// Every body the feature touches, rather than those listed.
    pub all: bool,
    /// Auto-select: shown as Selected bodies, but found by touch like `all`.
    #[serde(default)]
    pub auto: bool,
    pub bodies: Vec<BodyMark>,
    /// Keep the result as a body of its own (Merge result off).
    pub separate: bool,
}

impl Default for Scope {
    fn default() -> Self {
        Scope { all: true, auto: true, bodies: vec![], separate: false }
    }
}

impl Scope {
    /// Switch to the bodies listed (`false`) or to finding them by touch.
    pub fn set_auto(&mut self, auto: bool) {
        self.all = auto;
        self.auto = auto;
    }

    pub fn is_default(&self) -> bool {
        *self == Scope::default()
    }
}

/// How far a body is from a mark, or None when it cannot be the one. The
/// volume tells concentric bodies apart.
pub fn mark_gap(m: &BodyMark, center: DVec3, volume: f64) -> Option<f64> {
    let ratio = volume / m.volume;
    (0.5..2.0).contains(&ratio).then(|| center.distance(m.center) + ratio.ln().abs())
}

/// Which of the pieces of a Split (center and volume of each) are discarded:
/// those at the marks, or by number where there are none for them.
pub fn discarded(remove: &[usize], marks: &[BodyMark], pieces: &[(DVec3, f64)]) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    if marks.len() == remove.len() {
        for m in marks {
            let near = (0..pieces.len()).filter(|i| !out.contains(i)).filter_map(|i| Some((i, mark_gap(m, pieces[i].0, pieces[i].1)?)));
            out.extend(near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0));
        }
    }
    if out.len() != remove.len() {
        out = remove.to_vec();
    }
    out.sort();
    out
}

/// Recognises a body again after a rebuild.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct BodyMark {
    pub center: DVec3,
    /// Area, for surface bodies.
    pub volume: f64,
    #[serde(default)]
    pub surface: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Document {
    pub name: String,
    pub features: Vec<Feature>,
    pub next_id: u32,
    /// Features at index >= rollback are rolled back (not built).
    pub rollback: Option<usize>,
    pub counters: HashMap<String, u32>,
    #[serde(default = "default_color")]
    pub color: [f32; 3],
    /// Global variables (Tools > Equations).
    #[serde(default)]
    pub globals: Vec<crate::equation::GlobalVar>,
    /// Equations driving dimensions.
    #[serde(default)]
    pub links: Vec<crate::equation::DimLink>,
    /// Equations deciding whether features are suppressed.
    #[serde(default)]
    pub suppress: Vec<crate::equation::SuppressLink>,
    #[serde(default)]
    pub material: Option<String>,
    /// Hidden solid bodies.
    #[serde(default)]
    pub hidden: Vec<BodyMark>,
    /// While some bodies are isolated: those hidden before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolated: Option<Vec<BodyMark>>,
    /// Bodies given a name of their own, in place of that of their feature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body_names: Vec<(BodyMark, String)>,
    /// Sketches, curves, planes and axes shown or hidden by hand.
    #[serde(default)]
    pub shown: Vec<(FeatureId, bool)>,
    /// In which lengths and the like are shown. Everything is kept in mm.
    #[serde(default)]
    pub units: crate::units::Units,
    /// How the whole part looks, if it is more than a color; what looks
    /// different; pictures; and what is around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<crate::looks::Appearance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paints: Vec<crate::looks::Paint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decals: Vec<crate::looks::Decal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<crate::looks::Scene>,
    /// Configurations and their table (ConfigurationManager).
    #[serde(default, skip_serializing_if = "crate::config::Configs::is_empty")]
    pub configs: crate::config::Configs,
    /// The line a pipe or a bar runs along, from its start: what a label on
    /// it in a drawing is written along. Of parts made by plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<(DVec3, DVec3)>,
    /// Custom properties (File > Properties).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<crate::config::Prop>,
    /// Views saved by name (View Orientation > New View).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<NamedView>,
    /// Folders of the FeatureManager tree: features next to each other,
    /// shown under one name. Nothing to the model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    /// The features made or changed last, the latest first (the History
    /// folder of the tree). Nothing to the model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<FeatureId>,
    /// Simulation studies. Nothing to the model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub studies: Vec<crate::simulation::Study>,
    /// How it is cut on a machine. Nothing to the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cam: Option<Box<crate::cam::Cam>>,
    /// What plugins keep in it, by plugin. Nothing to the model.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub plugin_data: std::collections::BTreeMap<String, serde_json::Value>,
    /// Features plugins made; what each made is a folder of the tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_features: Vec<crate::plugin::PluginFeature>,
    /// Where other parts connect to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<crate::plugin::Port>,
    /// While a plugin feature is made again: the numbers its features had,
    /// so that what is built on them finds them.
    #[serde(skip)]
    pub reuse: std::collections::VecDeque<FeatureId>,
}

/// A folder of the tree, as SolidWorks' Add to New Folder makes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub name: String,
    pub features: Vec<FeatureId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// The plugin feature (`Document::plugin_features`) that made what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<u32>,
}

/// A view saved by name: how the camera is turned, the point it looks at,
/// and its zoom (mm per pixel).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NamedView {
    pub name: String,
    pub rot: [f32; 4],
    pub target: [f32; 3],
    pub scale: f32,
}

fn default_color() -> [f32; 3] {
    [0.78, 0.80, 0.84]
}

impl Default for Document {
    fn default() -> Self {
        Self::new("Part1")
    }
}

impl Document {
    /// The same model: only its appearances, decals, scene or studies differ, so
    /// nothing needs to be built again.
    pub fn only_looks_differ(&self, o: &Document) -> bool {
        let mut a = self.clone();
        (a.look, a.paints, a.decals, a.scene, a.color) = (o.look.clone(), o.paints.clone(), o.decals.clone(), o.scene.clone(), o.color);
        a.studies = o.studies.clone();
        a.plugin_data = o.plugin_data.clone();
        a.plugin_features = o.plugin_features.clone();
        a.ports = o.ports.clone();
        a == *o
    }

    pub fn new(name: &str) -> Self {
        Document { name: name.into(), features: vec![], next_id: 1, rollback: None, counters: HashMap::new(), color: default_color(), globals: vec![], links: vec![], suppress: vec![], material: None, hidden: vec![], isolated: None, body_names: vec![], shown: vec![], units: Default::default(), look: None, paints: vec![], decals: vec![], scene: None, configs: Default::default(), run: None, props: vec![], views: vec![], folders: vec![], recent: vec![], studies: vec![], cam: None, plugin_data: Default::default(), plugin_features: vec![], ports: vec![], reuse: Default::default() }
    }

    /// The folder a feature is in.
    pub fn folder_of(&self, id: FeatureId) -> Option<usize> {
        self.folders.iter().position(|f| f.features.contains(&id))
    }

    /// A new folder holding these features (taken out of any other), named
    /// Folder1, Folder2...; its place in the list.
    pub fn add_folder(&mut self, ids: &[FeatureId]) -> usize {
        for f in &mut self.folders {
            f.features.retain(|x| !ids.contains(x));
        }
        self.folders.retain(|f| !f.features.is_empty());
        let mut ids = ids.to_vec();
        ids.sort_by_key(|i| self.index_of(*i));
        let name = self.make_name("Folder");
        self.folders.push(Folder { name, features: ids, closed: false, plugin: None });
        self.folders.len() - 1
    }

    /// Folders lose features that are gone, and go when empty.
    pub fn tidy_folders(&mut self) {
        let live: Vec<FeatureId> = self.features.iter().map(|f| f.id).collect();
        for f in &mut self.folders {
            f.features.retain(|x| live.contains(x));
        }
        self.folders.retain(|f| !f.features.is_empty());
        let folders = &self.folders;
        self.plugin_features.retain(|p| folders.iter().any(|f| f.plugin == Some(p.id)));
        let left = &self.plugin_features;
        self.ports.retain(|p| p.feature.is_none_or(|id| left.iter().any(|f| f.id == id)));
    }

    /// The features a plugin feature made.
    pub fn made_by_plugin(&self, id: u32) -> Vec<FeatureId> {
        self.folders.iter().find(|f| f.plugin == Some(id)).map_or(vec![], |f| f.features.clone())
    }

    /// What Copy takes of a feature: a sketch, or a feature with the
    /// sketch it uses (extrude, revolve); None for others.
    pub fn copyable(&self, id: FeatureId) -> Option<Vec<Feature>> {
        let f = self.get(id)?;
        match &f.kind {
            FeatureKind::Sketch { .. } => Some(vec![f.clone()]),
            FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } => Some(vec![self.get(*sketch)?.clone(), f.clone()]),
            _ => None,
        }
    }

    /// Why `clip` cannot be pasted: from another document, a sketch that
    /// was on a face or a plane of that one needs a face or plane here.
    pub fn paste_problem(clip: &[Feature], plane: Option<&PlaneRef>, other: bool) -> Option<String> {
        if !other || plane.is_some() {
            return None;
        }
        let f = clip.iter().find(|f| matches!(&f.kind, FeatureKind::Sketch { plane, .. } if !matches!(plane, PlaneRef::Std(_))))?;
        Some(format!("{} was on a face or plane of the other part: select a face or plane here, then paste (Ctrl+V).", f.name))
    }

    /// Pastes copied features at the end (or the rollback bar), each sketch
    /// on `plane` when one is given, as SolidWorks pastes onto a selected
    /// face or plane. Pasted sketches have no links to the model (Convert
    /// Entities, references): their geometry stays where it was. From
    /// another document (`other`), a sketch that was on a face or a plane
    /// of that one needs `plane`. Returns the new features.
    pub fn paste_features(&mut self, clip: &[Feature], plane: Option<PlaneRef>, other: bool) -> Result<Vec<FeatureId>, String> {
        if let Some(e) = Self::paste_problem(clip, plane.as_ref(), other) {
            return Err(e);
        }
        let mut map: HashMap<FeatureId, FeatureId> = HashMap::new();
        let mut out = vec![];
        for f in clip {
            let mut kind = f.kind.clone();
            match &mut kind {
                FeatureKind::Sketch { plane: p, sketch } => {
                    if let Some(q) = &plane {
                        *p = q.clone();
                        (sketch.plane_lost, sketch.last_plane) = (false, None);
                    }
                    crate::sketch_ops::unlink_all(sketch);
                    sketch.solve();
                }
                FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } => match map.get(sketch) {
                    Some(n) => *sketch = *n,
                    None => continue,
                },
                _ => continue,
            }
            let id = self.add_feature(kind);
            if let Some(n) = self.get_mut(id) {
                n.suppressed = f.suppressed;
                n.scope = f.scope.clone();
            }
            map.insert(f.id, id);
            out.push(id);
        }
        Ok(out)
    }

    fn make_name(&mut self, base: &str) -> String {
        let c = self.counters.entry(base.to_string()).or_insert(0);
        *c += 1;
        format!("{base}{c}")
    }

    /// Insert a feature at the rollback position (or the end).
    pub fn add_feature(&mut self, kind: FeatureKind) -> FeatureId {
        let id = self.reuse.pop_front().unwrap_or_else(|| {
            self.next_id += 1;
            FeatureId(self.next_id - 1)
        });
        let name = self.make_name(kind.base_name());
        let at = self.rollback.unwrap_or(self.features.len());
        self.features.insert(at, Feature { id, name, kind, suppressed: false, scope: Scope::default() });
        if let Some(r) = &mut self.rollback {
            *r += 1;
        }
        id
    }

    pub fn index_of(&self, id: FeatureId) -> Option<usize> {
        self.features.iter().position(|f| f.id == id)
    }

    pub fn get(&self, id: FeatureId) -> Option<&Feature> {
        self.features.iter().find(|f| f.id == id)
    }

    pub fn get_mut(&mut self, id: FeatureId) -> Option<&mut Feature> {
        self.features.iter_mut().find(|f| f.id == id)
    }

    pub fn sketch(&self, id: FeatureId) -> Option<&Sketch> {
        match &self.get(id)?.kind {
            FeatureKind::Sketch { sketch, .. } => Some(sketch),
            _ => None,
        }
    }

    pub fn sketch_mut(&mut self, id: FeatureId) -> Option<&mut Sketch> {
        match &mut self.get_mut(id)?.kind {
            FeatureKind::Sketch { sketch, .. } => Some(sketch),
            _ => None,
        }
    }

    /// The feature that absorbs a sketch, if any.
    pub fn consumer_of(&self, sketch: FeatureId) -> Option<FeatureId> {
        self.features.iter().find(|f| f.kind.inputs().contains(&sketch)).map(|f| f.id)
    }

    /// Is a sketch, curve, plane or axis displayed? A feature hides the
    /// sketches it uses, unless they are shown by hand.
    pub fn visible(&self, id: FeatureId) -> bool {
        self.shown.iter().find(|s| s.0 == id).map_or_else(|| self.consumer_of(id).is_none(), |s| s.1)
    }

    pub fn set_visible(&mut self, id: FeatureId, on: bool) {
        self.shown.retain(|s| s.0 != id);
        if self.visible(id) != on {
            self.shown.push((id, on));
        }
    }

    /// The pieces each Split came to, as they were just built: what it
    /// discards is noted by where it is as well (`discarded`).
    pub fn note_split(&mut self, split: &HashMap<FeatureId, Vec<(DVec3, f64)>>) {
        for f in &mut self.features {
            let (FeatureKind::Split { remove, marks, .. }, Some(pieces)) = (&mut f.kind, split.get(&f.id)) else { continue };
            let gone = discarded(remove, marks, pieces);
            if gone.is_empty() || gone.iter().any(|i| *i >= pieces.len()) {
                continue;
            }
            let now: Vec<BodyMark> = gone.iter().map(|i| BodyMark { center: pieces[*i].0, volume: pieces[*i].1, surface: false }).collect();
            // (Not for the last digits of a number.)
            let same = marks.len() == now.len() && marks.iter().zip(&now).all(|(a, b)| a.center.distance(b.center) < 1e-6 && (a.volume - b.volume).abs() < 1e-6 * b.volume.abs());
            if !same || *remove != gone {
                (*remove, *marks) = (gone, now);
            }
        }
    }

    /// The ports of the Connection Points, where they were just built. Those
    /// of one that was not (behind the rollback bar, or lost) stay as they are.
    pub fn note_ports(&mut self, places: &HashMap<FeatureId, Vec<crate::connect::Place>>) {
        use crate::plugin::Port;
        let same = |a: &Port, b: &Port| {
            let near = |x: [f64; 3], y: [f64; 3]| DVec3::from(x).distance(DVec3::from(y)) < 1e-6;
            near(a.at, b.at) && near(a.direction, b.direction) && Port { at: b.at, direction: b.direction, ..a.clone() } == *b
        };
        let mut all: Vec<Port> = self.ports.iter().filter(|p| p.from.is_none()).cloned().collect();
        for f in self.features.iter().filter(|f| !f.suppressed) {
            let FeatureKind::Extra(crate::extra::Extra::ConnectPoint(c)) = &f.kind else { continue };
            let old = self.ports.iter().filter(|p| p.from == Some(f.id));
            let Some(places) = places.get(&f.id) else {
                all.extend(old.cloned());
                continue;
            };
            let depth = if c.kind.deep() || c.kind == crate::connect::ConnectKind::Flange { c.depth.max(0.0) } else { 0.0 };
            for (n, p) in places.iter().enumerate() {
                let name = if n == 0 { f.name.clone() } else { format!("{} {}", f.name, n + 1) };
                let port = Port { name, at: p.at.to_array(), direction: p.out.to_array(), size: c.size.trim().into(), kind: c.kind.name().into(), depth, feature: None, from: Some(f.id) };
                // (Not for the last digits of a number.)
                all.push(old.clone().find(|o| same(o, &port)).cloned().unwrap_or(port));
            }
        }
        if all != self.ports {
            self.ports = all;
        }
    }

    /// What the tree shows under these features, used by nothing else: the
    /// sketches and curves that go along when they are moved.
    fn with_absorbed(&self, ids: &[FeatureId]) -> Vec<FeatureId> {
        let mut all: Vec<FeatureId> = ids.to_vec();
        loop {
            let more = self.features.iter().filter(|f| !all.contains(&f.id) && (matches!(f.kind, FeatureKind::Sketch { .. }) || f.kind.is_curve())).find(|s| {
                let mut users = self.features.iter().filter(|f| f.kind.inputs().contains(&s.id)).peekable();
                users.peek().is_some() && users.all(|f| all.contains(&f.id))
            });
            match more {
                Some(s) => all.push(s.id),
                None => return all,
            }
        }
    }

    /// The order of the features with `ids` moved to before another (None:
    /// to the end), and the folder they are in then. What the tree shows
    /// under them goes along. An error when one would come before what it is
    /// built on.
    pub fn moved(&self, ids: &[FeatureId], before: Option<FeatureId>) -> Result<(Vec<FeatureId>, Option<usize>), String> {
        let order: Vec<FeatureId> = self.features.iter().map(|f| f.id).collect();
        let block = self.with_absorbed(ids);
        if before.is_some_and(|b| block.contains(&b)) {
            return Ok((order, ids.first().and_then(|i| self.folder_of(*i))));
        }
        let mut left: Vec<FeatureId> = order.iter().copied().filter(|i| !block.contains(i)).collect();
        let mut at = before.and_then(|b| left.iter().position(|i| *i == b)).unwrap_or(left.len());
        // Above the sketches shown under that one, too.
        if let Some(b) = before {
            let under = self.with_absorbed(&[b]);
            while at > 0 && under.contains(&left[at - 1]) {
                at -= 1;
            }
        }
        // Between two of a folder: in it. At its edge, one of it stays in.
        let folder = |i: Option<&FeatureId>| i.and_then(|i| self.folder_of(*i));
        let top = |i: &&FeatureId| self.get(**i).is_some_and(|f| !(matches!(f.kind, FeatureKind::Sketch { .. }) || f.kind.is_curve()) || self.consumer_of(f.id).is_none());
        let (prev, next) = (folder(left[..at].iter().rev().find(top)), folder(left[at..].iter().find(top)));
        let was = ids.first().and_then(|i| self.folder_of(*i));
        let now = if prev == next { prev } else { was.filter(|w| prev == Some(*w) || next == Some(*w)) };
        let made = |k: Option<usize>| k.and_then(|k| self.folders[k].plugin).is_some();
        if ids.iter().any(|i| made(self.folder_of(*i))) || made(now) {
            return Err("The features a plugin made stay together in its folder.".into());
        }
        left.splice(at..at, order.iter().copied().filter(|i| block.contains(i)));
        let place = |list: &[FeatureId], i: FeatureId| list.iter().position(|x| *x == i);
        for f in &self.features {
            let seeds = f.kind.seeds().map(|s| s.0.to_vec()).unwrap_or_default();
            for d in f.kind.depends().into_iter().chain(f.kind.inputs()).chain(seeds) {
                // (One that was before it already is no fault of this move.)
                if place(&order, d) < place(&order, f.id) && place(&left, d) > place(&left, f.id) {
                    let name = |i| self.get(i).map_or(String::new(), |f: &Feature| f.name.clone());
                    return Err(format!("{} is built on {}: it cannot come before it.", f.name, name(d)));
                }
            }
        }
        Ok((left, now))
    }

    /// Moves features in the tree (see `moved`): the first place in the list
    /// that changed, or None when all stays as it is.
    pub fn move_features(&mut self, ids: &[FeatureId], before: Option<FeatureId>) -> Result<Option<usize>, String> {
        let (order, folder) = self.moved(ids, before)?;
        let first = self.features.iter().zip(&order).position(|(f, i)| f.id != *i);
        let tops: Vec<FeatureId> = ids.to_vec();
        if first.is_none() && tops.iter().all(|i| self.folder_of(*i) == folder) {
            return Ok(None);
        }
        // The bar stays above the same feature: what is put right at it is
        // built.
        let below = self.rollback.map(|r| self.features.iter().skip(r).find(|f| !self.with_absorbed(ids).contains(&f.id)).map(|f| f.id));
        let place = |i: FeatureId| order.iter().position(|x| *x == i).unwrap_or(usize::MAX);
        self.features.sort_by_key(|f| place(f.id));
        if let Some(b) = below {
            self.rollback = b.and_then(|b| self.index_of(b));
        }
        for (k, f) in self.folders.iter_mut().enumerate() {
            if Some(k) != folder {
                f.features.retain(|x| !tops.contains(x));
            } else {
                f.features.extend(tops.iter().filter(|x| !f.features.contains(x)).copied().collect::<Vec<_>>());
            }
            f.features.sort_by_key(|x| place(*x));
        }
        self.folders.retain(|f| !f.features.is_empty());
        Ok(Some(first.unwrap_or(self.features.len())))
    }

    /// Delete a feature and everything that depends on it.
    pub fn delete(&mut self, id: FeatureId) -> Vec<String> {
        self.delete_opts(&[id], true, true)
    }

    /// What deleting `ids` takes along: the absorbed sketches (used by
    /// nothing else) and the child features, in that order, each only when
    /// asked for.
    pub fn going_with(&self, ids: &[FeatureId], absorbed: bool, children: bool) -> (Vec<FeatureId>, Vec<FeatureId>) {
        let mut doomed: Vec<FeatureId> = ids.iter().copied().filter(|id| self.get(*id).is_some()).collect();
        let mut taken = vec![];
        // A consumed sketch goes with its feature only when nothing else
        // uses it: deleting a sketch that another feature still needs would
        // take that feature, and the model, along.
        let mut i = 0;
        while absorbed && i < doomed.len() {
            // (What goes as a child needs nothing any more.)
            let mut gone = doomed.clone();
            if children {
                self.add_children(&mut gone);
            }
            for s in self.get(doomed[i]).map(|f| f.kind.inputs()).unwrap_or_default() {
                let shared = self.features.iter().any(|f| !gone.contains(&f.id) && f.id != s && f.kind.depends().contains(&s));
                if !doomed.contains(&s) && !shared {
                    doomed.push(s);
                    taken.push(s);
                }
            }
            i += 1;
        }
        let before = doomed.len();
        if children {
            self.add_children(&mut doomed);
        }
        (taken, doomed[before..].to_vec())
    }

    /// Delete features. Absorbed: with the sketches only they use.
    /// Children: with the features built on them (else those are left to
    /// fail, and show why).
    pub fn delete_opts(&mut self, ids: &[FeatureId], absorbed: bool, children: bool) -> Vec<String> {
        let (taken, kids) = self.going_with(ids, absorbed, children);
        let doomed: Vec<FeatureId> = ids.iter().copied().chain(taken).chain(kids).collect();
        self.remove(doomed)
    }

    fn add_children(&self, doomed: &mut Vec<FeatureId>) {
        loop {
            let before = doomed.len();
            for f in &self.features {
                if doomed.contains(&f.id) {
                    continue;
                }
                // A pattern or mirror goes with the last of its features. One
                // of bodies has no features to lose.
                let seeds_gone = f.kind.seeds().is_some_and(|(features, bodies)| !features.is_empty() && bodies.is_empty() && features.iter().all(|x| doomed.contains(x)));
                let depends = seeds_gone || f.kind.depends().iter().any(|x| doomed.contains(x));
                if depends {
                    doomed.push(f.id);
                }
            }
            if doomed.len() == before {
                break;
            }
        }
    }

    fn remove(&mut self, doomed: Vec<FeatureId>) -> Vec<String> {
        let names = self.features.iter().filter(|f| doomed.contains(&f.id)).map(|f| f.name.clone()).collect();
        for f in self.features.iter_mut() {
            match &mut f.kind {
                FeatureKind::Mirror { features, .. } | FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. } => features.retain(|x| !doomed.contains(x)),
                FeatureKind::Extra(e) => {
                    if let Some(v) = e.features_mut() {
                        v.retain(|x| !doomed.contains(x));
                    }
                }
                _ => {}
            }
        }
        // The bar stays above the same feature: the first one below it that
        // is left.
        let below = self.rollback.and_then(|r| self.features.iter().skip(r).find(|f| !doomed.contains(&f.id)).map(|f| f.id));
        let was_rolled = self.rollback.is_some();
        self.features.retain(|f| !doomed.contains(&f.id));
        self.rollback = if was_rolled { below.and_then(|id| self.index_of(id)) } else { None };
        self.shown.retain(|s| !doomed.contains(&s.0));
        self.links.retain(|l| !doomed.contains(&l.key.feature));
        names
    }

    /// Number of features currently active (not rolled back).
    /// Puts what is new or no longer as it `was` at the top of `recent`. (To
    /// ask twice about the same edit changes nothing.)
    pub fn note_recent(&mut self, was: &Document) {
        let changed: Vec<FeatureId> = self.features.iter().filter(|f| was.get(f.id) != Some(f)).map(|f| f.id).collect();
        if changed.is_empty() {
            return;
        }
        self.touch_recent(&changed);
    }

    /// Puts these at the top of `recent`, the last of them first.
    pub fn touch_recent(&mut self, changed: &[FeatureId]) {
        let there: Vec<FeatureId> = self.features.iter().map(|f| f.id).collect();
        self.recent.retain(|id| !changed.contains(id) && there.contains(id));
        for id in changed {
            self.recent.insert(0, *id);
        }
        self.recent.truncate(20);
    }

    /// The feature, and the patterns and mirrors that carry its appearance on
    /// to what they make of it (Propagate visual properties).
    pub fn looks_with(&self, id: FeatureId) -> Vec<FeatureId> {
        let mut out = vec![id];
        for f in &self.features {
            let on = match &f.kind {
                FeatureKind::LinearPattern { features, more, .. } | FeatureKind::CircularPattern { features, more, .. } if more.visual => features,
                FeatureKind::Mirror { features, more, .. } if more.visual => features,
                _ => continue,
            };
            if on.iter().any(|x| out.contains(x)) {
                out.push(f.id);
            }
        }
        out
    }

    pub fn active_len(&self) -> usize {
        self.rollback.unwrap_or(self.features.len()).min(self.features.len())
    }

    pub fn to_json(&self) -> String {
        // The active configuration's row holds what the part is now.
        if !self.configs.is_empty() {
            let mut d = self.clone();
            d.capture_config();
            return serde_json::to_string_pretty(&d).unwrap();
        }
        serde_json::to_string_pretty(self).unwrap()
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        let mut d: Document = serde_json::from_str(s).map_err(|e| e.to_string())?;
        d.solve_sketches();
        Ok(d)
    }

    pub fn solve_sketches(&mut self) {
        for f in self.features.iter_mut() {
            if let FeatureKind::Sketch { sketch, .. } = &mut f.kind {
                sketch.solve();
            }
        }
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;

    fn extrude(sketch: FeatureId) -> FeatureKind {
        FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams::default() }
    }

    #[test]
    fn features_are_moved_in_the_tree() {
        let mut doc = Document::new("t");
        let sketch = |plane| FeatureKind::Sketch { plane, sketch: Sketch::new() };
        let ext = |sketch| FeatureKind::Extrude { sketch, cut: false, params: Default::default() };
        let s1 = doc.add_feature(sketch(PlaneRef::Std(StdPlane::Top)));
        let e1 = doc.add_feature(ext(s1));
        let p = doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 3.0, flip: false });
        let s2 = doc.add_feature(sketch(PlaneRef::Feature(p)));
        let e2 = doc.add_feature(ext(s2));
        let free = doc.add_feature(sketch(PlaneRef::Std(StdPlane::Top)));
        let order = |d: &Document| d.features.iter().map(|f| f.id).collect::<Vec<_>>();
        // With its sketch, above the other and its sketch.
        assert!(doc.clone().move_features(&[e2], Some(e1)).unwrap_err().contains("is built on Plane"));
        assert_eq!(doc.move_features(&[p], Some(e1)), Ok(Some(0)));
        assert_eq!(order(&doc), [p, s1, e1, s2, e2, free]);
        assert_eq!(doc.move_features(&[e2], Some(e1)), Ok(Some(1)));
        assert_eq!(order(&doc), [p, s2, e2, s1, e1, free]);
        assert_eq!(doc.move_features(&[free], Some(e1)), Ok(Some(3)));
        assert_eq!(order(&doc), [p, s2, e2, free, s1, e1]);
        // To the end, and nowhere.
        assert_eq!(doc.move_features(&[free], None), Ok(Some(3)));
        assert_eq!(doc.move_features(&[free], None), Ok(None));
        assert_eq!(doc.move_features(&[e1], Some(e1)), Ok(None));
        assert_eq!(order(&doc), [p, s2, e2, s1, e1, free]);
        // A sketch alone: no farther than what is made of it.
        assert!(doc.clone().move_features(&[s1], None).unwrap_err().contains("is built on Sketch"));
        assert_eq!(doc.move_features(&[s1], Some(e2)), Ok(Some(1)));
        assert_eq!(order(&doc), [p, s1, s2, e2, e1, free]);
        // The bar stays above the same one.
        doc.rollback = doc.index_of(e1);
        assert!(doc.move_features(&[free], Some(e1)).is_ok());
        assert_eq!((order(&doc), doc.rollback), (vec![p, s1, s2, e2, free, e1], Some(5)));
        // Into a folder, and out of it.
        doc.rollback = None;
        doc.add_folder(&[e2, free]);
        assert!(doc.move_features(&[e1], Some(free)).is_ok());
        assert_eq!(doc.folders[0].features, [e2, e1, free]);
        // (At its end, one of it stays in it.)
        assert!(doc.move_features(&[e2], None).is_ok());
        assert_eq!(doc.folders[0].features, [e1, free, e2]);
        assert!(doc.move_features(&[free], Some(p)).is_ok());
        assert_eq!((doc.folders[0].features.clone(), order(&doc)[0]), (vec![e1, e2], free));
    }

    #[test]
    fn deleting_below_the_rollback_keeps_what_is_above() {
        let mut doc = Document::new("Part1");
        let plane = PlaneRef::Std(StdPlane::Front);
        let s1 = doc.add_feature(FeatureKind::Sketch { plane, sketch: crate::sketch::Sketch::new() });
        let e1 = doc.add_feature(extrude(s1));
        let s2 = doc.add_feature(FeatureKind::Sketch { plane, sketch: crate::sketch::Sketch::new() });
        let e2 = doc.add_feature(extrude(s2));
        // A second feature on the first sketch, below the bar.
        let e3 = doc.add_feature(extrude(s1));
        doc.rollback = doc.index_of(e2);
        doc.delete(e3);
        // The shared sketch and what uses it above the bar stay.
        assert!(doc.get(s1).is_some() && doc.get(e1).is_some());
        assert_eq!(doc.rollback, doc.index_of(e2));
        doc.delete(e1);
        // Now nothing else uses the first sketch, so it goes along.
        assert!(doc.get(s1).is_none());
        assert_eq!(doc.rollback, doc.index_of(e2));
        assert_eq!(doc.active_len(), 1);
        doc.delete(e2);
        assert_eq!(doc.rollback, None);
        assert!(doc.get(s2).is_none());
    }

    #[test]
    fn patterns_of_bodies_are_no_children_of_what_is_deleted() {
        let mut doc = Document::new("Part1");
        let plane = PlaneRef::Std(StdPlane::Front);
        let blank = || FeatureKind::Sketch { plane, sketch: crate::sketch::Sketch::new() };
        let s1 = doc.add_feature(blank());
        let e1 = doc.add_feature(extrude(s1));
        let body = vec![BodyMark { center: DVec3::ZERO, volume: 1.0, surface: false }];
        let linear = |features: Vec<FeatureId>, bodies: Vec<BodyMark>| FeatureKind::LinearPattern { features, dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10.0, count: 3, dir2: None, more: PatternMore { bodies, ..Default::default() } };
        let round = |features: Vec<FeatureId>, bodies: Vec<BodyMark>| FeatureKind::CircularPattern { features, axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360.0, count: 3, equal_spacing: true, more: PatternMore { bodies, ..Default::default() } };
        let mirror = |features: Vec<FeatureId>, bodies: Vec<BodyMark>| FeatureKind::Mirror { features, plane, alone: false, bodies, more: Default::default() };
        // Of bodies, of the whole part, and of a feature and a body.
        for k in [linear(vec![], body.clone()), round(vec![], body.clone()), mirror(vec![], body.clone()), mirror(vec![], vec![]), linear(vec![e1], body.clone())] {
            doc.add_feature(k);
        }
        // Those of the feature alone go with it.
        let own: Vec<FeatureId> = [linear(vec![e1], vec![]), round(vec![e1], vec![]), mirror(vec![e1], vec![])].into_iter().map(|k| doc.add_feature(k)).collect();
        let last = doc.add_feature(blank());
        assert_eq!(doc.going_with(&[last], true, true), (vec![], vec![]));
        assert_eq!(doc.going_with(&[e1], false, true).1, own);
        assert_eq!(doc.delete(last).len(), 1);
    }

    #[test]
    fn what_a_feature_refers_to_makes_it_a_child() {
        use crate::extra::{Extra, FillLayout, SeedShape};
        let mut doc = Document::new("Part1");
        let front = PlaneRef::Std(StdPlane::Front);
        let blank = || FeatureKind::Sketch { plane: front, sketch: crate::sketch::Sketch::new() };
        let s = doc.add_feature(blank());
        let e = doc.add_feature(extrude(s));
        let lines = doc.add_feature(blank());
        let axis = doc.add_feature(FeatureKind::Extra(Extra::Axis { along: Some(AxisRef::Std(StdAxis::X)), planes: [None; 2] }));
        let plane = doc.add_feature(FeatureKind::RefPlane { base: front, offset: 10.0, flip: false });
        let to = Some(UpTo::Surface(PlaneRef::Feature(plane)));
        let up = |p: ExtrudeParams| FeatureKind::Extrude { sketch: s, cut: false, params: p };
        let x = AxisRef::Std(StdAxis::X);
        let linear = |dir: AxisRef, dir2: Option<AxisRef>, reach: [Option<Reach>; 2]| FeatureKind::LinearPattern { features: vec![], dir, reverse: false, spacing: 10.0, count: 3, dir2: dir2.map(|d| (d, false, 5.0, 2)), more: PatternMore { reach, ..Default::default() } };
        let reach = || Some(Reach { to: Some(PlaneRef::Feature(plane)), offset: 0.0, flip: false });
        let round = |axis: AxisRef| FeatureKind::CircularPattern { features: vec![], axis, reverse: false, angle_deg: 360.0, count: 3, equal_spacing: true, more: Default::default() };
        let turn = |edge_axis: Option<AxisRef>, more: RevolveMore| FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 90.0, axis: None, reverse: false, mid_plane: false, edge_axis, more };
        let mirror = |plane: PlaneRef, second: Option<PlaneRef>| FeatureKind::Mirror { features: vec![], plane, alone: false, bodies: vec![], more: MirrorMore { second, ..Default::default() } };
        let fill = |create: bool| FeatureKind::Extra(Extra::FillPattern { face: None, sketch: FeatureId(0), features: vec![e], create, shape: SeedShape::Circle, size: 5.0, sides: 6.0, through: true, depth: 5.0, reverse: false, layout: FillLayout::Perforation, spacing: 10.0, loop_spacing: 10.0, stagger_deg: 60.0, angle_deg: 0.0, margin: 0.0 });
        // What is deleted, a feature, and whether it is a child of that.
        let cases = [
            (plane, up(ExtrudeParams { end: EndCondition::UpToSurface, up_to: to, ..Default::default() }), true),
            (plane, up(ExtrudeParams { end: EndCondition::OffsetFromSurface, up_to: to, ..Default::default() }), true),
            // Picked once, but the end is Blind now.
            (plane, up(ExtrudeParams { up_to: to, up_to2: to, ..Default::default() }), false),
            (plane, up(ExtrudeParams { dir2: Some((EndCondition::UpToSurface, 0.0)), up_to2: to, ..Default::default() }), true),
            (plane, up(ExtrudeParams { from: to, ..Default::default() }), true),
            (axis, turn(Some(AxisRef::Feature(axis)), Default::default()), true),
            (lines, turn(Some(AxisRef::Sketch(lines, 0)), Default::default()), true),
            (plane, turn(None, RevolveMore { ends: [RevolveEnd::Blind, RevolveEnd::UpToSurface], up_to: [None, to], ..Default::default() }), true),
            (plane, turn(None, RevolveMore { up_to: [to, None], ..Default::default() }), false),
            (axis, linear(AxisRef::Feature(axis), None, [None, None]), true),
            (lines, linear(x, Some(AxisRef::Sketch(lines, 0)), [None, None]), true),
            (plane, linear(x, None, [reach(), None]), true),
            (plane, linear(x, None, [None, reach()]), false),
            (axis, round(AxisRef::Feature(axis)), true),
            (axis, round(x), false),
            (plane, mirror(PlaneRef::Feature(plane), None), true),
            (plane, mirror(front, Some(PlaneRef::Feature(plane))), true),
            // The features the other patterns repeat.
            (e, FeatureKind::Extra(Extra::SketchPattern { features: vec![e], sketch: lines, bodies: vec![] }), true),
            (e, FeatureKind::Extra(Extra::CurvePattern { features: vec![], sketch: lines, count: 3.0, bodies: vec![] }), false),
            (e, FeatureKind::Extra(Extra::TablePattern { features: vec![e], bodies: vec![], coords: None, points: vec![] }), true),
            (e, FeatureKind::Extra(Extra::VariablePattern { features: vec![e], dims: vec![], rows: vec![] }), true),
            (e, fill(false), true),
            (e, fill(true), false),
        ];
        for (n, (gone, kind, child)) in cases.into_iter().enumerate() {
            let mut d = doc.clone();
            let id = d.add_feature(kind);
            assert_eq!(d.going_with(&[gone], false, true).1.contains(&id), child, "case {n}");
        }
        // An absorbed sketch stays while a pattern goes along a line of it,
        // unless that pattern goes too.
        let other = doc.add_feature(linear(AxisRef::Sketch(s, 0), None, [None, None]));
        assert_eq!(doc.going_with(&[e], true, true), (vec![], vec![]));
        if let FeatureKind::LinearPattern { features, .. } = &mut doc.get_mut(other).unwrap().kind {
            features.push(e);
        }
        assert_eq!(doc.going_with(&[e], true, true), (vec![s], vec![other]));
    }
}

#[cfg(test)]
mod folder_and_paste_tests {
    use super::*;

    #[test]
    fn folders_and_pasted_features() {
        let mut d = Document::new("t");
        let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: crate::sketch::Sketch::new() });
        let e = d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams::default() });
        let s2 = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: crate::sketch::Sketch::new() });
        let k = d.add_folder(&[e, s2]);
        assert_eq!(d.folders[k].name, "Folder1");
        assert_eq!(d.folder_of(s2), Some(k));
        // A feature in a new folder leaves the old one; empty folders go.
        let k2 = d.add_folder(&[s2]);
        assert_eq!(d.folder_of(e), Some(0));
        assert_eq!(d.folder_of(s2), Some(k2));
        d.features.retain(|f| f.id != s2);
        d.tidy_folders();
        assert_eq!(d.folders.len(), 1);
        // Copy an extrude: its sketch comes along; pasted onto the Right plane.
        let clip = d.copyable(e).unwrap();
        assert_eq!(clip.len(), 2);
        let made = d.paste_features(&clip, Some(PlaneRef::Std(StdPlane::Right)), false).unwrap();
        assert_eq!(made.len(), 2);
        assert!(matches!(d.get(made[0]).unwrap().kind, FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), .. }));
        assert!(matches!(d.get(made[1]).unwrap().kind, FeatureKind::Extrude { sketch, .. } if sketch == made[0]));
        assert!(d.copyable(made[1]).is_some());
    }
}
