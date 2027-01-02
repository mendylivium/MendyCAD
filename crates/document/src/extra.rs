//! Less common features, kept apart from the main feature list.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::document::{AxisRef, BodyMark, EdgeRef, FaceRef, FeatureId, PlaneRef};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum CombineOp {
    Add,
    Subtract,
    Common,
}

/// How a fill pattern spreads its instances.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FillLayout {
    Perforation,
    Circular,
    Square,
    Polygon,
}

/// Cut made by a fill pattern without a seed feature.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SeedShape {
    Circle,
    Square,
    Diamond,
    Polygon,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FormShape {
    Dimple,
    Bead,
    Louver,
    /// The body of another part.
    Own,
    /// Part of a ball, cut open in front.
    DomedLouver,
}

/// Where a flange stands at its edge.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FlangePlace {
    /// Its bend begins at the edge.
    BendOutside,
    /// Its outside lies where the edge was.
    MaterialInside,
    /// Its inside lies where the edge was.
    MaterialOutside,
    /// Where its length is measured from, the virtual sharp, lies at the edge.
    VirtualSharp,
    /// Its bend, of a right angle or more, touches the plane of the edge.
    TangentToBend,
}

/// How long the flat of a bend is: by the K-factor, as given for each bend
/// (its allowance), or as much shorter than both sides out to their virtual
/// sharp (its deduction).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum BendAllow {
    #[default]
    KFactor,
    Allowance(f64),
    Deduction(f64),
}

impl BendAllow {
    pub fn is_k(&self) -> bool {
        *self == BendAllow::KFactor
    }
}

/// What a surface feature does.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum SurfOp {
    Revolve,
    Sweep,
    Loft,
    Boundary,
    Fill,
    Planar,
    Offset,
    Ruled,
    Knit,
    Extend,
    Trim,
    Untrim,
    MidSurface,
    ReplaceFace,
    CutWith,
    ThickenCut,
    Freeform,
    Radiate,
}

impl SurfOp {
    pub const ALL: [SurfOp; 18] = [SurfOp::Revolve, SurfOp::Sweep, SurfOp::Loft, SurfOp::Boundary, SurfOp::Fill, SurfOp::Planar, SurfOp::Offset, SurfOp::Ruled, SurfOp::Knit, SurfOp::Extend, SurfOp::Trim, SurfOp::Untrim, SurfOp::MidSurface, SurfOp::ReplaceFace, SurfOp::CutWith, SurfOp::ThickenCut, SurfOp::Freeform, SurfOp::Radiate];

    pub fn label(self) -> &'static str {
        match self {
            SurfOp::Revolve => "Surface-Revolve",
            SurfOp::Sweep => "Surface-Sweep",
            SurfOp::Loft => "Surface-Loft",
            SurfOp::Boundary => "Boundary-Surface",
            SurfOp::Fill => "Surface-Fill",
            SurfOp::Planar => "Surface-Plane",
            SurfOp::Offset => "Surface-Offset",
            SurfOp::Ruled => "Ruled Surface",
            SurfOp::Knit => "Surface-Knit",
            SurfOp::Extend => "Surface-Extend",
            SurfOp::Trim => "Surface-Trim",
            SurfOp::Untrim => "Surface-Untrim",
            SurfOp::MidSurface => "Surface-MidSurface",
            SurfOp::ReplaceFace => "Replace Face",
            SurfOp::CutWith => "SurfaceCut",
            SurfOp::ThickenCut => "Thicken Cut",
            SurfOp::Freeform => "Freeform",
            SurfOp::Radiate => "Radiate Surface",
        }
    }

    /// Does it make a surface of its own, that can be repeated?
    pub fn makes(self) -> bool {
        matches!(self, SurfOp::Revolve | SurfOp::Sweep | SurfOp::Loft | SurfOp::Boundary | SurfOp::Fill | SurfOp::Planar | SurfOp::Offset | SurfOp::Ruled | SurfOp::MidSurface | SurfOp::Radiate)
    }

    /// Its selection boxes: what they take, a title, and a hint.
    pub fn slots(self) -> &'static [(Pick, &'static str, &'static str)] {
        match self {
            SurfOp::Revolve => &[(Pick::Sketch, "Sketch", "A sketch with a centerline")],
            SurfOp::Sweep => &[(Pick::Sketch, "Profile", "The sketch to sweep"), (Pick::Path, "Path", "A sketch or a curve")],
            SurfOp::Loft => &[(Pick::Sketches, "Profiles", "Sketches, in order")],
            SurfOp::Boundary => &[(Pick::Sketches, "Direction 1", "Curves in one direction"), (Pick::Sketches2, "Direction 2", "Curves that cross them")],
            SurfOp::Fill => &[(Pick::Edges, "Patch Boundary", "Click the edges around the opening"), (Pick::Sketches, "Boundary Sketches", "Or a closed sketch")],
            SurfOp::Planar => &[(Pick::Sketches, "Bounding Entities", "Closed sketches"), (Pick::Edges, "Edges", "Or edges that form a loop in one plane")],
            SurfOp::Offset => &[(Pick::Faces, "Faces", "Click the faces to offset")],
            SurfOp::Ruled => &[(Pick::Edges, "Edges", "Click edges of a body"), (Pick::Plane, "Reference Plane", "Only for Perpendicular to Plane")],
            SurfOp::Radiate => &[(Pick::Plane, "Reference Plane", "A plane the surface lies parallel to"), (Pick::Edges, "Edges to Radiate", "Click edges that lie parallel to the plane")],
            SurfOp::Knit => &[(Pick::Surfaces, "Surfaces", "Click the surfaces to join")],
            SurfOp::Extend => &[(Pick::Edges, "Edges/Faces to Extend", "Click open edges of a surface"), (Pick::Point, "Up To Point", "A vertex, a point, or an edge near its end"), (Pick::Tools, "Up To Surface", "Click the surface or body to go on to"), (Pick::Plane, "Plane", "Or a plane or flat face")],
            SurfOp::Trim => &[(Pick::Surfaces, "Surfaces to Trim", "Click the surfaces"), (Pick::Tools, "Trim Tool", "A surface or a body"), (Pick::Plane, "Plane", "Or a plane"), (Pick::Sketch, "Sketch", "Or a sketch, as seen along its normal")],
            SurfOp::Untrim => &[(Pick::Faces, "Faces", "Click faces of a surface")],
            SurfOp::MidSurface => &[(Pick::Faces, "Face Pair", "Click two faces that lie opposite each other")],
            SurfOp::ReplaceFace => &[(Pick::Faces, "Face to Replace", "Click a face of a solid body"), (Pick::Tools, "Replacement Surface", "Click a surface")],
            SurfOp::CutWith => &[(Pick::Tools, "Cutting Surface", "Click a surface"), (Pick::Plane, "Plane", "Or a plane")],
            SurfOp::Freeform => &[(Pick::Faces, "Face to Deform", "Click a face")],
            SurfOp::ThickenCut => &[(Pick::Surfaces, "Surface to Thicken", "Click the surfaces")],
        }
    }
}

/// What a selection box of a surface feature takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Sketch,
    Path,
    Sketches,
    Sketches2,
    Edges,
    Faces,
    Surfaces,
    Tools,
    Plane,
    Point,
}

/// A surface feature. What it refers to depends on `op`; what does not matter
/// for that is empty.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Surf {
    pub op: SurfOp,
    #[serde(default)]
    pub sketches: Vec<FeatureId>,
    /// The path, or the curves of the second direction.
    #[serde(default)]
    pub sketches2: Vec<FeatureId>,
    #[serde(default)]
    pub edges: Vec<EdgeRef>,
    #[serde(default)]
    pub faces: Vec<FaceRef>,
    #[serde(default)]
    pub bodies: Vec<BodyMark>,
    #[serde(default)]
    pub tools: Vec<BodyMark>,
    #[serde(default)]
    pub plane: Option<PlaneRef>,
    /// Angle, distance, thickness or tolerance.
    #[serde(default)]
    pub value: f64,
    /// The other direction, or the other side.
    #[serde(default)]
    pub flip: bool,
    /// Revolve: both ways. Loft: straight. Fill: tangent. Ruled: see `mode`.
    /// Knit: a solid, if closed. Extend: straight on. Untrim: only holes.
    /// Trim: both. Thicken: both sides.
    #[serde(default)]
    pub option: bool,
    /// Ruled: 0 normal, 1 tangent, 2 square to the plane. Extend: 1 by the
    /// distance, 2 up to the point, 3 up to a surface or plane. Trim: 0 or 1
    /// for the side of the tool, 2 keeps all pieces of the surfaces.
    #[serde(default)]
    pub mode: u32,
    /// Fill: join it to the surfaces around.
    #[serde(default)]
    pub merge: bool,
    /// Extend: the point it goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<PointRef>,
    /// Freeform: where it is pushed, in percent of the face both ways, how
    /// far, and how widely (0: as far as the edges allow).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bumps: Vec<[f64; 4]>,
    /// Freeform: where on the face each point was clicked; with one, its
    /// percent of the face is found from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<Option<DVec3>>,
}

impl Surf {
    pub fn new(op: SurfOp) -> Surf {
        let value = match op {
            SurfOp::Revolve => 360.0,
            SurfOp::Knit => 0.01,
            SurfOp::MidSurface => 50.0,
            SurfOp::Fill => 0.0,
            SurfOp::ThickenCut => 2.0,
            _ => 10.0,
        };
        Surf { op, sketches: vec![], sketches2: vec![], edges: vec![], faces: vec![], bodies: vec![], tools: vec![], plane: None, value, flip: false, option: matches!(op, SurfOp::Knit | SurfOp::Untrim), mode: 1, merge: false, point: None, bumps: if op == SurfOp::Freeform { vec![[50.0, 50.0, 5.0, 0.0]] } else { vec![] }, at: vec![] }
    }

    /// Freeform: where point `i` was clicked, if it was.
    pub fn bump_at(&self, i: usize) -> Option<DVec3> {
        self.at.get(i).copied().flatten()
    }

    /// Freeform: point `i` removed, with where it was clicked.
    pub fn remove_bump(&mut self, i: usize) {
        if i < self.bumps.len() {
            self.bumps.remove(i);
        }
        if i < self.at.len() {
            self.at.remove(i);
        }
    }

    /// Freeform: a point where the face was clicked, as high and wide as the
    /// last one.
    pub fn add_bump_at(&mut self, p: DVec3) {
        let [_, _, h, r] = self.bumps.last().copied().unwrap_or([50.0, 50.0, 5.0, 0.0]);
        self.at.resize(self.bumps.len(), None);
        self.bumps.push([50.0, 50.0, h, r]);
        self.at.push(Some(p));
    }

    /// The name of `value`, if it matters.
    pub fn value_name(&self) -> Option<&'static str> {
        match self.op {
            SurfOp::Revolve => Some("Angle"),
            SurfOp::Offset | SurfOp::Ruled | SurfOp::Extend | SurfOp::Radiate => Some("Distance"),
            SurfOp::Knit => Some("Tolerance"),
            SurfOp::Fill => Some("Height"),
            SurfOp::MidSurface => Some("Position"),
            SurfOp::ThickenCut => Some("Thickness"),
            _ => None,
        }
    }

    fn unfinished(&self) -> bool {
        match self.op {
            SurfOp::Revolve => self.sketches.is_empty(),
            SurfOp::Sweep => self.sketches.is_empty() || self.sketches2.is_empty(),
            SurfOp::Loft => self.sketches.len() < 2,
            SurfOp::Boundary => self.sketches.len() < 2,
            SurfOp::Fill | SurfOp::Planar => self.edges.is_empty() && self.sketches.is_empty(),
            SurfOp::Ruled => self.edges.is_empty() || (self.mode == 2 && self.plane.is_none()),
            SurfOp::Radiate => self.edges.is_empty() || self.plane.is_none(),
            SurfOp::Extend => self.edges.is_empty() || (self.mode == 2 && self.point.is_none()) || (self.mode == 3 && self.tools.is_empty() && self.plane.is_none()),
            SurfOp::Offset | SurfOp::Untrim | SurfOp::Freeform => self.faces.is_empty(),
            SurfOp::MidSurface => self.faces.len() != 2,
            SurfOp::Knit | SurfOp::ThickenCut => self.bodies.is_empty(),
            SurfOp::Trim => self.bodies.is_empty() || (self.tools.is_empty() && self.plane.is_none() && self.sketches.is_empty()),
            SurfOp::ReplaceFace => self.faces.is_empty() || self.tools.is_empty(),
            SurfOp::CutWith => self.tools.is_empty() && self.plane.is_none(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FlexKind {
    Bending,
    Twisting,
    Tapering,
    Stretching,
}

/// What a Deform does: push at a point, or carry curves onto others.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum DeformKind {
    #[default]
    Point,
    CurveToCurve,
}

/// How a deformed body gives: the stiffer, the more widely and roundly.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Stiffness {
    Minimum,
    #[default]
    Medium,
    Maximum,
}

impl Stiffness {
    /// The power of the falloff the kernel uses: the higher, the more pointed.
    pub fn power(self) -> f64 {
        match self {
            Stiffness::Minimum => 4.0,
            Stiffness::Medium => 3.0,
            Stiffness::Maximum => 2.0,
        }
    }
}

/// Which end stays where it is.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FlexHold {
    #[default]
    Middle,
    First,
    Second,
}

/// Kinds of extra features, for commands and menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtraKind {
    Combine,
    DeleteBody,
    Scale,
    Rib,
    Thread,
    SketchPattern,
    CurvePattern,
    Axis,
    PlaneAngle,
    PlaneMid,
    PlaneNormal,
    Curve,
    TaperHelix,
    FillPattern,
    Wrap,
    Indent,
    Thicken,
    SheetBase,
    EdgeFlange,
    SketchedBend,
    MiterFlange,
    Jog,
    Form,
    LoftedBend,
    FlatPattern,
    Surf(SurfOp),
    Flex,
    Deform,
    SurfaceExtrude,
    DeleteFace,
    Stock,
    Imported,
    Draft,
    SplitLine,
    RefPoint,
    ConnectPoint,
    PlaneThrough,
    CoordSys,
    Member,
    TrimExtend,
    Gusset,
    EndCap,
    Sketch3d,
    MountingBoss,
    SnapHook,
    Vent,
    LipGroove,
    MoveFace,
    ProjectedCurve,
    Dome,
    TabSlot,
    SweptFlange,
    ClosedCorner,
    SheetGusset,
    Unfold,
    Fold,
    ConvertSheet,
    TablePattern,
    VariablePattern,
    Cavity,
    CurveRefs,
    Composite,
    BoundaryBoss,
    BoundaryCut,
    Intersect,
    Hem,
    InsertPart,
    MirrorPart,
    WeldBead,
}

/// How Move Face moves the faces.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FaceMove {
    /// Along their normals, the faces around following.
    #[default]
    Offset,
    /// By a distance in X, Y and Z.
    Translate,
    /// About an axis.
    Rotate,
}

/// How two structural members meet at a corner.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Corner {
    /// Both cut along the line halfway between them.
    #[default]
    Miter,
    /// The first runs on to cover the corner; the second stops against it.
    Butt,
    /// Both stop where their lines meet.
    None,
}

/// A place: for reference points, planes and coordinate systems.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum PointRef {
    Origin,
    At(DVec3),
    /// The start, end, middle or center of an edge.
    Edge(EdgeRef, crate::sketch::EdgeSpot),
    /// The middle of a face.
    Face(crate::document::FaceRef),
    /// A reference point.
    Feature(FeatureId),
    /// A point of a sketch: the end of a line, a center.
    Sketch(FeatureId, crate::sketch::PointId),
}

impl PointRef {
    /// The reference point it is, or the sketch it is a point of.
    pub fn feature(&self) -> Option<FeatureId> {
        if let PointRef::Feature(id) | PointRef::Sketch(id, _) = self { Some(*id) } else { None }
    }
}

/// What a plane can be made from.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum GeoRef {
    Point(PointRef),
    Edge(EdgeRef),
    Plane(PlaneRef),
    /// A sketch line, or a reference axis.
    Line(AxisRef),
    /// A cylinder or cone.
    Round(FaceRef),
    /// A sketch, or a curve: the plane stands at one end of it.
    Curve(FeatureId),
}

/// What else a thread can do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadHow {
    /// How far from the edge it begins.
    #[serde(default)]
    pub offset: f64,
    #[serde(default)]
    pub start_deg: f64,
    /// End condition Revolutions, instead of a length.
    #[serde(default)]
    pub revolutions: Option<f64>,
    /// Multiple start: so many threads beside each other.
    #[serde(default = "one_start")]
    pub starts: u32,
    /// Extrude thread: put on, rather than cut in.
    #[serde(default)]
    pub extrude: bool,
    /// 3D printing: a shaft's thread is so much thinner all over, a hole's
    /// so much wider (on the diameter).
    #[serde(default, skip_serializing_if = "no_clearance")]
    pub clearance: f64,
}

fn no_clearance(v: &f64) -> bool {
    *v == 0.0
}

fn one_start() -> u32 {
    1
}

impl Default for ThreadHow {
    fn default() -> Self {
        ThreadHow { offset: 0.0, start_deg: 0.0, revolutions: None, starts: 1, extrude: false, clearance: 0.0 }
    }
}

/// Face propagation of a draft: which faces beside the neutral face go too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftHow {
    #[default]
    None,
    /// All that share an edge with the neutral face.
    AllFaces,
    /// Those around holes and pockets in it, and those around its outside.
    InnerFaces,
    OuterFaces,
}

/// Where a gusset stands along the line where its faces meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GussetAt {
    Start,
    #[default]
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GussetHow {
    #[serde(default)]
    pub side: RibSide,
    #[serde(default)]
    pub at: GussetAt,
    #[serde(default)]
    pub offset: f64,
    /// Polygonal Profile: how high it stands at the end of each side,
    /// instead of a triangle.
    #[serde(default)]
    pub polygon: Option<[f64; 2]>,
    /// Chamfer: the inner corner cut off, for a weld bead.
    #[serde(default)]
    pub chamfer: Option<f64>,
    /// Tabs on both sides, and slots for them in the bodies it stands on.
    #[serde(default)]
    pub tabs: Option<GussetTabs>,
}

/// Tabs that hold a gusset in place: so many on each side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GussetTabs {
    pub count: f64,
    pub length: f64,
    /// Zero: as high as the wall is thick.
    pub height: f64,
    /// Around each tab, in its slot.
    pub clearance: f64,
    /// The slots go through the wall, else only as deep as the tabs.
    pub through: bool,
}

impl Default for GussetTabs {
    fn default() -> Self {
        GussetTabs { count: 1.0, length: 15.0, height: 0.0, clearance: 0.1, through: true }
    }
}

/// How a gusset pressed over a bend of a sheet is made.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetGussetHow {
    /// Where it is along the bend.
    pub at: GussetAt,
    pub offset: f64,
    /// So many along the bend, their middles so far apart.
    pub count: f64,
    pub spacing: f64,
    /// Indent depth: from the sharp inner corner to the ridge, which leans
    /// alike on both flanges. (None: by the profile dimensions.)
    pub depth: Option<f64>,
    /// Along the two flanges, from the sharp inner corner.
    pub d1: f64,
    pub d2: f64,
    /// Flat gusset: with a flat ridge, its edges rounded so much. (None: a
    /// rounded gusset.)
    pub flat: Option<f64>,
    /// Over all, at the ridge.
    pub width: f64,
    /// None: as thick as the sheet.
    pub thickness: Option<f64>,
    /// Side face draft.
    pub draft_deg: Option<f64>,
    /// Rounds where it meets the flanges: inside the bend, and outside.
    pub inner_fillet: Option<f64>,
    pub outer_fillet: Option<f64>,
}

impl Default for SheetGussetHow {
    fn default() -> Self {
        SheetGussetHow { at: GussetAt::Middle, offset: 0.0, count: 1.0, spacing: 40.0, depth: Some(10.0), d1: 15.0, d2: 15.0, flat: None, width: 8.0, thickness: None, draft_deg: None, inner_fillet: None, outer_fillet: None }
    }
}

/// The corners of an end cap cut off by so much, or rounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndCapHow {
    #[serde(default)]
    pub corner: f64,
    #[serde(default)]
    pub round: bool,
}

/// A hem beyond Closed and Open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HemKind {
    #[default]
    Flat,
    TearDrop,
    Rolled,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HemHow {
    #[serde(default)]
    pub kind: HemKind,
    #[serde(default = "hem_angle")]
    pub angle_deg: f64,
    #[serde(default = "one_mm")]
    pub radius: f64,
}

fn hem_angle() -> f64 {
    225.0
}

fn one_mm() -> f64 {
    1.0
}

impl Default for HemHow {
    fn default() -> Self {
        HemHow { kind: HemKind::Flat, angle_deg: hem_angle(), radius: 1.0 }
    }
}

/// From where the length of an edge flange is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlangeMeasure {
    #[default]
    OuterVirtualSharp,
    InnerVirtualSharp,
    TangentBend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReliefShape {
    #[default]
    Rectangle,
    Obround,
    Tear,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlangeHow {
    #[serde(default)]
    pub measure: FlangeMeasure,
    #[serde(default)]
    pub relief: ReliefShape,
    /// How wide and deep the relief is, against the thickness.
    #[serde(default = "half")]
    pub ratio: f64,
}

fn half() -> f64 {
    0.5
}

impl Default for FlangeHow {
    fn default() -> Self {
        FlangeHow { measure: FlangeMeasure::OuterVirtualSharp, relief: ReliefShape::Rectangle, ratio: 0.5 }
    }
}

/// Corners of structural members: the gap for the weld, and End Butt2 (the
/// other member runs through).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemberHow {
    #[serde(default)]
    pub gap: f64,
    #[serde(default)]
    pub other_through: bool,
}

/// Corner types of Trim/Extend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrimCorner {
    /// The members end at a plane, a face or other bodies.
    #[default]
    Trim,
    /// Two members meet at the plane halfway between them.
    Miter,
    /// The member trimmed runs over the other one, which ends at it.
    Butt1,
    /// The other member runs through.
    Butt2,
}

/// Trim/Extend: its corner type, the trimming bodies, and the gap a weld
/// needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrimHow {
    #[serde(default)]
    pub corner: TrimCorner,
    #[serde(default)]
    pub tools: Vec<BodyMark>,
    #[serde(default)]
    pub gap: f64,
}

impl TrimHow {
    pub fn is_plain(&self) -> bool {
        *self == TrimHow::default()
    }
}

/// Which side of its sketch a rib is thick on, and which way it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RibHow {
    #[serde(default)]
    pub side: RibSide,
    /// Extrusion direction: Normal to Sketch, rather than Parallel to it.
    #[serde(default)]
    pub normal: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RibSide {
    First,
    #[default]
    Both,
    Second,
}

/// How a Projected Curve is made.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Projection {
    /// Sketch on sketch, rather than on faces.
    #[serde(default)]
    pub on_sketch: bool,
    /// The other sketch, for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onto: Option<FeatureId>,
    /// Direction of projection, if not square to the sketch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<AxisRef>,
    /// Reverse projection: to the other side of the sketch.
    #[serde(default)]
    pub reverse: bool,
    /// Bi-directional: to both sides. (Always so before there was a choice.)
    #[serde(default = "yes")]
    pub both: bool,
}

fn yes() -> bool {
    true
}

impl Default for Projection {
    fn default() -> Self {
        Projection { on_sketch: false, onto: None, along: None, reverse: false, both: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Extra {
    Combine { target: Option<BodyMark>, tools: Vec<BodyMark>, op: CombineOp },
    /// Delete the bodies, or (keep) all the others.
    DeleteBody { bodies: Vec<BodyMark>, keep: bool },
    /// No bodies listed: all of them.
    Scale {
        bodies: Vec<BodyMark>,
        factor: f64,
        about_center: bool,
        /// Not uniform: factors of their own along X, Y and Z, instead.
        #[serde(default)]
        each: Option<[f64; 3]>,
    },
    Rib {
        sketch: FeatureId,
        thickness: f64,
        flip: bool,
        #[serde(default)]
        how: RibHow,
    },
    /// Cut thread starting at a circular edge.
    Thread { edge: Option<EdgeRef>, pitch: f64, length: f64, reverse: bool, left_hand: bool,
        #[serde(default)]
        how: ThreadHow,
    },
    /// Copies of features at the points of a sketch.
    SketchPattern { features: Vec<FeatureId>, sketch: FeatureId, #[serde(default, skip_serializing_if = "Vec::is_empty")] bodies: Vec<BodyMark> },
    /// Copies of features spaced along a sketch chain.
    CurvePattern { features: Vec<FeatureId>, sketch: FeatureId, count: f64, #[serde(default, skip_serializing_if = "Vec::is_empty")] bodies: Vec<BodyMark> },
    /// Axis of a cylinder or edge, or where two planes cross.
    Axis { along: Option<AxisRef>, planes: [Option<PlaneRef>; 2] },
    PlaneAngle { base: Option<PlaneRef>, axis: Option<AxisRef>, angle_deg: f64 },
    PlaneMid { a: Option<PlaneRef>, b: Option<PlaneRef> },
    /// Plane square to the end of a sketch chain or a curve.
    PlaneNormal {
        curve: FeatureId,
        at_end: bool,
        /// One line of the sketch, rather than its first chain.
        #[serde(default)]
        line: Option<usize>,
    },
    /// Smooth curve through points.
    Curve { points: Vec<DVec3>, closed: bool },
    /// Helix that widens (taper), or a flat spiral.
    TaperHelix { sketch: FeatureId, pitch: f64, revolutions: f64, taper_deg: f64, spiral: bool, clockwise: bool, reverse: bool },
    /// Copies of features, or of a new cut, filling a face or a closed sketch.
    FillPattern { face: Option<FaceRef>, sketch: FeatureId, features: Vec<FeatureId>, create: bool, shape: SeedShape, size: f64, sides: f64, through: bool, depth: f64, reverse: bool, layout: FillLayout, spacing: f64, loop_spacing: f64, stagger_deg: f64, angle_deg: f64, margin: f64 },
    /// Closed contours rolled onto a cylinder, raised or sunk.
    Wrap { sketch: FeatureId, face: Option<FaceRef>, thickness: f64, deboss: bool,
        #[serde(default)]
        scribe: bool,
    },
    /// A pocket in the target, shaped by the bodies that `faces` belong to. The
    /// material goes round the part of them that is picked (keep), or the rest.
    Indent { target: Option<BodyMark>, faces: Vec<FaceRef>, keep: bool, cut: bool, thickness: f64, clearance: f64 },
    /// Solids from surface bodies. `both`: the thickness to either side.
    Thicken { bodies: Vec<BodyMark>, thickness: f64, reverse: bool, both: bool },
    /// Sheet metal: a plate from closed contours, or a bent strip along an open
    /// chain. `k` is the K-factor all its bends have.
    SheetBase {
        sketch: FeatureId,
        thickness: f64,
        radius: f64,
        k: f64,
        depth: f64,
        mid_plane: bool,
        reverse: bool,
        #[serde(default, skip_serializing_if = "BendAllow::is_k")]
        allow: BendAllow,
    },
    /// Flanges along edges of a sheet. An angle of 180 degrees makes a hem.
    EdgeFlange { edges: Vec<EdgeRef>, length: f64, angle_deg: f64, radius: Option<f64>, place: FlangePlace, start: f64, end: f64, reverse: bool,
        /// Neighbouring flanges meet along a miter, this far apart.
        #[serde(default)]
        miter: Option<f64>,
        /// Cuts beside a bend that is shorter than its edge.
        #[serde(default)]
        relief: bool,
        /// Diameter of a round hole where the bends of two flanges meet; 0 for none.
        #[serde(default)]
        corner: f64,
        #[serde(default)]
        how: FlangeHow,
    },
    /// A sheet bent along a line drawn on it.
    SketchedBend { sketch: FeatureId, angle_deg: f64, radius: Option<f64>, reverse: bool, other_side: bool },
    /// Two bends that set a part of the sheet off by a distance.
    Jog { sketch: FeatureId, offset: f64, angle_deg: f64, radius: Option<f64>, reverse: bool, other_side: bool },
    /// Shapes pressed into the sheet, at the points of a sketch on it.
    Form {
        sketch: FeatureId,
        shape: FormShape,
        length: f64,
        width: f64,
        height: f64,
        angle_deg: f64,
        reverse: bool,
        /// What presses, for a shape of one's own: its Z axis goes into the
        /// sheet, its origin to the point. Red faces break through.
        #[serde(default, with = "crate::assembly::shared", skip_serializing_if = "no_part")]
        part: std::sync::Arc<crate::document::Document>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        path: String,
    },
    /// A sheet from one closed outline to another, bent along straight lines.
    LoftedBend { from: FeatureId, to: FeatureId, thickness: f64, radius: f64, k: f64, gap: f64, facets: f64, reverse: bool },
    /// The sheet as it is before it is bent.
    FlatPattern {},
    /// `cap`: closed contours get flat ends, and so make a solid.
    SurfaceExtrude { sketch: FeatureId, depth: f64, mid_plane: bool, reverse: bool, second: bool, depth2: f64, #[serde(default, skip_serializing_if = "std::ops::Not::not")] cap: bool },
    Surf(Surf),
    /// Bodies pushed at a point, or carried from curves onto others, and
    /// smoothly around them.
    Deform {
        kind: DeformKind,
        /// None listed: all of them.
        #[serde(default)]
        bodies: Vec<BodyMark>,
        /// Point: where it is pushed.
        #[serde(default)]
        point: Option<PointRef>,
        /// The face the point was picked on: pushed square to it, unless `dir`.
        #[serde(default)]
        face: Option<FaceRef>,
        #[serde(default)]
        dir: Option<AxisRef>,
        #[serde(default)]
        distance: f64,
        /// How far around the point, or the curves, the bodies give.
        radius: f64,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        stiffness: Stiffness,
        /// Curve to curve: sketches or curves, each carried onto the one of
        /// `to` in the same place.
        #[serde(default)]
        from: Vec<FeatureId>,
        #[serde(default)]
        to: Vec<FeatureId>,
    },
    /// Bodies bent, twisted, tapered or stretched between two planes.
    Flex {
        #[serde(default)]
        bodies: Vec<BodyMark>,
        kind: FlexKind,
        /// Bending and twisting, in degrees.
        #[serde(default)]
        angle_deg: f64,
        #[serde(default)]
        factor: f64,
        #[serde(default)]
        distance: f64,
        /// Along which it happens: the longest way through the bodies, if there is none.
        #[serde(default)]
        axis: Option<AxisRef>,
        /// Turns the way it is bent about the axis.
        #[serde(default)]
        turn_deg: f64,
        /// Of the trim planes, from the ends of the bodies.
        #[serde(default)]
        trim1: f64,
        #[serde(default)]
        trim2: f64,
        /// Of the axis, from the middle of the bodies: the way it is bent, and across.
        #[serde(default)]
        shift: [f64; 2],
        #[serde(default)]
        hold: FlexHold,
        #[serde(default)]
        reverse: bool,
    },
    /// Delete faces (the body becomes a surface), or close the gap they leave.
    DeleteFace { faces: Vec<FaceRef>, patch: bool },
    /// A body of another part (Save Bodies). A copy of that part comes along,
    /// without its name counters.
    Stock {
        #[serde(with = "crate::assembly::shared")]
        part: std::sync::Arc<crate::document::Document>,
        path: Option<String>,
        body: BodyMark,
        /// The feature of that part that made the body.
        from: FeatureId,
    },
    /// Bodies from a file of another program.
    Imported { file: String, data: crate::import::Blob },
    /// Faces turned by an angle about where they meet the neutral plane.
    Draft { neutral: Option<PlaneRef>, faces: Vec<crate::document::FaceRef>, angle_deg: f64, reverse: bool,
        #[serde(default)]
        how: DraftHow,
    },
    /// Split Line: faces divided where a sketch, projected along its normal, crosses them.
    SplitLine { sketch: FeatureId, faces: Vec<crate::document::FaceRef> },
    /// Projected Curve: a sketch carried along its normal onto faces, as curves in space.
    /// Or, with `how.onto`, the curve that looks like one sketch from its
    /// plane and like the other from that one's.
    ProjectedCurve {
        sketch: FeatureId,
        faces: Vec<crate::document::FaceRef>,
        #[serde(default)]
        how: Projection,
    },
    /// A reference point, moved by `offset` from where it is.
    RefPoint { at: Option<PointRef>, offset: DVec3 },
    /// Connection Point: where something else connects to the part.
    ConnectPoint(crate::connect::Connect),
    /// A plane through points, edges and planes: three points; an edge and a
    /// point; two edges; a point and a plane (parallel to it); an edge and a
    /// plane (square to it).
    PlaneThrough {
        refs: Vec<GeoRef>,
        /// How far from the reference it has that relation to. Without `rels`:
        /// how far from where the references put it.
        offset: f64,
        /// It faces the other way.
        flip: bool,
        /// How it stands to each reference; None: as the others suggest.
        /// Empty in documents from before there was a choice.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rels: Vec<Option<crate::planes::PlaneRel>>,
        #[serde(default = "forty_five")]
        angle_deg: f64,
        /// The other plane, where two would do.
        #[serde(default)]
        other: bool,
    },
    /// A coordinate system: an origin, and the directions of X and Z.
    CoordSys { origin: Option<PointRef>, x: Option<AxisRef>, z: Option<AxisRef>, flip_x: bool, flip_z: bool },
    /// Weldments: a profile along every line of the sketches, a body each.
    Member { sketches: Vec<FeatureId>, profile: crate::weld::Profile, corner: Corner, angle_deg: f64, #[serde(default)] mirror: bool,
        #[serde(default)]
        how: MemberHow,
    },
    /// Weldments: bodies cut back to a plane or a flat face.
    TrimExtend {
        bodies: Vec<BodyMark>,
        boundary: Option<PlaneRef>,
        #[serde(default, skip_serializing_if = "TrimHow::is_plain")]
        how: TrimHow,
    },
    /// Weldments: a triangular plate where two flat faces meet.
    Gusset { faces: [Option<crate::document::FaceRef>; 2], d1: f64, d2: f64, thickness: f64,
        #[serde(default)]
        how: GussetHow,
    },
    /// Weldments: a plate closing the open end of a tube.
    EndCap { face: Option<crate::document::FaceRef>, thickness: f64, inset: f64, inward: bool,
        #[serde(default)]
        how: EndCapHow,
    },
    /// A 3D sketch: lines between points in space, chain after chain (a new
    /// one begins at each index in `breaks`), their corners rounded by
    /// `radius` (0: sharp).
    /// The old kind keeps its points in `pts` (chains split at `breaks`);
    /// one drawn or edited now has them in `sketch`, with its relations.
    Sketch3d {
        pts: Vec<DVec3>,
        breaks: Vec<usize>,
        closed: bool,
        radius: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sketch: Option<Box<crate::sketch3d::Sketch3>>,
    },
    /// Plastic parts: a round boss for a screw, standing on a flat face at
    /// `at`, with a hole down it and fins round it.
    MountingBoss { face: Option<crate::document::FaceRef>, at: DVec3, diameter: f64, height: f64, hole: f64, hole_depth: f64, fins: f64, fin_length: f64, fin_height: f64, fin_thickness: f64 },
    /// Plastic parts: a beam standing on a flat face, with a hook at its top
    /// pointing `angle_deg` round from the face's x direction.
    SnapHook { face: Option<crate::document::FaceRef>, at: DVec3, angle_deg: f64, height: f64, thickness: f64, width: f64, overhang: f64, lip: f64 },
    /// Plastic parts: parallel slots cut through a flat face, `length` long,
    /// filling `width` across, `slot` wide with `rib` between them.
    Vent { face: Option<crate::document::FaceRef>, at: DVec3, angle_deg: f64, width: f64, length: f64, slot: f64, rib: f64, depth: f64 },
    /// Plastic parts: on the rim face of a shelled part, a lip standing along
    /// its inner edge (or a groove cut there, `clearance` wider and deeper).
    LipGroove { face: Option<crate::document::FaceRef>, lip: bool, height: f64, width: f64, clearance: f64 },
    /// Move Face: faces of a solid offset, moved or turned, the faces around them following.
    MoveFace { faces: Vec<FaceRef>, how: FaceMove, distance: f64, reverse: bool, delta: DVec3, axis: Option<AxisRef>, angle_deg: f64 },
    /// A dome on flat faces, `height` high: round, or the shape of half an
    /// ellipse on a round face. `reverse` presses it in.
    Dome { faces: Vec<FaceRef>, height: f64, reverse: bool, elliptical: bool },
    /// Tabs along an edge of one body where it stands on a face of another,
    /// `count` of them spaced evenly, and slots cut for them in that body,
    /// `clearance` larger all round (through it, or as deep as the tabs).
    TabSlot { edge: Option<EdgeRef>, face: Option<FaceRef>, count: f64, length: f64, height: f64, clearance: f64, through: bool },
    /// Sheet metal: an open profile of lines carried along edges of the sheet,
    /// a flange for each line and a bend at each corner.
    SweptFlange { sketch: FeatureId, edges: Vec<EdgeRef>, radius: Option<f64>, place: FlangePlace, reverse: bool },
    /// Sheet metal: a profile of lines and arcs along edges that meet, `gap`
    /// apart at every corner. `start` and `end` are kept free where a run of
    /// edges begins and ends.
    MiterFlange { sketch: FeatureId, edges: Vec<EdgeRef>, radius: Option<f64>, place: FlangePlace, gap: f64, start: f64, end: f64, relief: bool,
        #[serde(default)]
        how: FlangeHow,
    },
    /// Sheet metal: flanges beside the picked faces run on to the flanges
    /// they meet at a corner, `gap` apart.
    ClosedCorner { faces: Vec<FaceRef>, gap: f64 },
    /// A gusset pressed into a sheet over a bend, between the flat faces on
    /// its two sides.
    SheetGusset { faces: [Option<FaceRef>; 2], how: SheetGussetHow },
    /// Bends laid flat, so that cuts can be made across them, and folded
    /// again by Fold: those of the round faces, or all of them. The flat of
    /// `fixed` stays where it is.
    Unfold { fixed: Option<FaceRef>, bends: Vec<FaceRef> },
    Fold { fixed: Option<FaceRef> },
    /// Sheet metal from a solid with thin flat walls of one thickness (a
    /// shelled box): the wall of the fixed face stays, sharp corners between
    /// walls become bends, and other corners are ripped `gap` wide.
    ConvertSheet { face: Option<FaceRef>, radius: f64, k: f64, gap: f64 },
    /// Copies of features and bodies at the X Y points of a table, in a
    /// coordinate system (the part origin when there is none). The points
    /// are where the middle of the seed goes; the seed itself is not listed.
    TablePattern {
        features: Vec<FeatureId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bodies: Vec<BodyMark>,
        coords: Option<FeatureId>,
        points: Vec<[f64; 2]>,
    },
    /// Copies of features, each built again with its own values of the
    /// seed's dimensions: a row of `values` per instance, a value per
    /// dimension of `dims`.
    VariablePattern { features: Vec<FeatureId>, dims: Vec<crate::equation::DimKey>, rows: Vec<Vec<f64>> },
    /// A mold: the design bodies, grown by a percentage for shrinkage, taken
    /// out of the mold body. The design bodies stay.
    Cavity { target: Option<BodyMark>, tools: Vec<BodyMark>, scale_pct: f64, about_center: bool },
    /// Curve Through Reference Points: a smooth curve through sketch points,
    /// vertices and reference points.
    CurveRefs { points: Vec<PointRef>, closed: bool },
    /// One curve from sketches, curves and edges that join end to end.
    Composite { curves: Vec<FeatureId>, edges: Vec<EdgeRef> },
    /// Boundary Boss/Base or Boundary Cut: through the profiles of
    /// Direction 1, following the curves of Direction 2.
    Boundary { one: Vec<FeatureId>, two: Vec<FeatureId>, cut: bool },
    /// Intersect: the picked solids, surfaces and planes divide space into
    /// regions; all but the excluded ones (by their number) are kept.
    Intersect {
        picks: Vec<BodyMark>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        planes: Vec<PlaneRef>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude: Vec<usize>,
        merge: bool,
        consume: bool,
    },
    /// Sheet metal: the edge folded back on the sheet, closed (flat on it)
    /// or open (`gap` from it).
    Hem { edges: Vec<EdgeRef>, open: bool, length: f64, gap: f64, place: FlangePlace, reverse: bool,
        #[serde(default)]
        how: HemHow,
    },
    /// Insert Part: the bodies of another part, linked to its file, turned
    /// about the origin by `angles_deg` (X, then Y, then Z) and moved by `at`;
    /// Mirror Part: first mirrored about a plane (a point and its normal).
    InsertPart {
        #[serde(with = "crate::assembly::shared")]
        part: std::sync::Arc<crate::document::Document>,
        path: Option<String>,
        #[serde(default)]
        at: DVec3,
        #[serde(default)]
        angles_deg: DVec3,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mirror: Option<[DVec3; 2]>,
        #[serde(default)]
        surfaces: bool,
    },
    /// Weld Bead: a fillet weld of leg `size` along each inside corner where
    /// a face of the first set meets one of the second, a body of its own.
    WeldBead { faces1: Vec<FaceRef>, faces2: Vec<FaceRef>, size: f64 },
}

/// The chains of a 3D sketch, each a list of points.
pub fn chains3d(pts: &[DVec3], breaks: &[usize], closed: bool) -> Vec<Vec<DVec3>> {
    let mut out: Vec<Vec<DVec3>> = vec![];
    for (i, p) in pts.iter().enumerate() {
        if i == 0 || breaks.contains(&i) {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(*p);
    }
    out.retain(|c| c.len() >= 2);
    if closed {
        for c in &mut out {
            if c.len() >= 3 && c[0].distance(c[c.len() - 1]) > 1e-9 {
                c.push(c[0]);
            }
        }
    }
    out
}

fn no_part(p: &std::sync::Arc<crate::document::Document>) -> bool {
    p.features.is_empty()
}

const NONE: FeatureId = FeatureId(0);

impl ExtraKind {
    pub fn label(self) -> &'static str {
        match self {
            ExtraKind::Combine => "Combine",
            ExtraKind::DeleteBody => "Delete/Keep Body",
            ExtraKind::Scale => "Scale",
            ExtraKind::Rib => "Rib",
            ExtraKind::Thread => "Thread",
            ExtraKind::SketchPattern => "Sketch Driven Pattern",
            ExtraKind::CurvePattern => "Curve Driven Pattern",
            ExtraKind::Axis => "Axis",
            ExtraKind::PlaneAngle => "Plane at Angle",
            ExtraKind::PlaneMid => "Mid Plane",
            ExtraKind::PlaneNormal => "Plane Normal to Curve",
            ExtraKind::Curve => "Curve Through XYZ Points",
            ExtraKind::TaperHelix => "Tapered Helix / Spiral",
            ExtraKind::FillPattern => "Fill Pattern",
            ExtraKind::Wrap => "Wrap",
            ExtraKind::Indent => "Indent",
            ExtraKind::Thicken => "Thicken",
            ExtraKind::SheetBase => "Base Flange/Tab",
            ExtraKind::EdgeFlange => "Edge Flange",
            ExtraKind::SketchedBend => "Sketched Bend",
            ExtraKind::MiterFlange => "Miter Flange",
            ExtraKind::Jog => "Jog",
            ExtraKind::Form => "Forming Tool",
            ExtraKind::LoftedBend => "Lofted-Bend",
            ExtraKind::FlatPattern => "Flat-Pattern",
            ExtraKind::Surf(op) => op.label(),
            ExtraKind::Flex => "Flex",
            ExtraKind::Deform => "Deform",
            ExtraKind::SurfaceExtrude => "Surface-Extrude",
            ExtraKind::DeleteFace => "Delete Face",
            ExtraKind::Stock => "Stock",
            ExtraKind::Imported => "Imported",
            ExtraKind::Draft => "Draft",
            ExtraKind::SplitLine => "Split Line",
            ExtraKind::ProjectedCurve => "Projected Curve",
            ExtraKind::RefPoint => "Point",
            ExtraKind::ConnectPoint => "Connection Point",
            ExtraKind::PlaneThrough => "Plane",
            ExtraKind::CoordSys => "Coordinate System",
            ExtraKind::Member => "Structural Member",
            ExtraKind::TrimExtend => "Trim/Extend",
            ExtraKind::Gusset => "Gusset",
            ExtraKind::EndCap => "End Cap",
            ExtraKind::Sketch3d => "3D Sketch",
            ExtraKind::MountingBoss => "Mounting Boss",
            ExtraKind::SnapHook => "Snap Hook",
            ExtraKind::Vent => "Vent",
            ExtraKind::LipGroove => "Lip/Groove",
            ExtraKind::MoveFace => "Move Face",
            ExtraKind::Dome => "Dome",
            ExtraKind::TabSlot => "Tab and Slot",
            ExtraKind::SweptFlange => "Swept Flange",
            ExtraKind::ClosedCorner => "Closed Corner",
            ExtraKind::SheetGusset => "Sheet Metal Gusset",
            ExtraKind::Unfold => "Unfold",
            ExtraKind::Fold => "Fold",
            ExtraKind::ConvertSheet => "Convert to Sheet Metal",
            ExtraKind::TablePattern => "Table Driven Pattern",
            ExtraKind::VariablePattern => "Variable Pattern",
            ExtraKind::Cavity => "Cavity",
            ExtraKind::CurveRefs => "Curve Through Reference Points",
            ExtraKind::Composite => "Composite Curve",
            ExtraKind::BoundaryBoss => "Boundary Boss/Base",
            ExtraKind::BoundaryCut => "Boundary Cut",
            ExtraKind::Intersect => "Intersect",
            ExtraKind::Hem => "Hem",
            ExtraKind::InsertPart => "Insert Part",
            ExtraKind::WeldBead => "Weld Bead",
            ExtraKind::MirrorPart => "Mirror Part",
        }
    }

    /// An empty feature, ready to be filled in.
    pub fn draft(self) -> Extra {
        match self {
            ExtraKind::Combine => Extra::Combine { target: None, tools: vec![], op: CombineOp::Add },
            ExtraKind::DeleteBody => Extra::DeleteBody { bodies: vec![], keep: false },
            ExtraKind::Scale => Extra::Scale { bodies: vec![], factor: 1.05, about_center: true, each: None },
            ExtraKind::Rib => Extra::Rib { sketch: NONE, thickness: 5.0, flip: false, how: Default::default() },
            ExtraKind::Thread => Extra::Thread { edge: None, pitch: 1.5, length: 10.0, reverse: false, left_hand: false, how: Default::default() },
            ExtraKind::SketchPattern => Extra::SketchPattern { features: vec![], sketch: NONE, bodies: vec![] },
            ExtraKind::CurvePattern => Extra::CurvePattern { features: vec![], sketch: NONE, count: 4.0, bodies: vec![] },
            ExtraKind::Axis => Extra::Axis { along: None, planes: [None, None] },
            ExtraKind::PlaneAngle => Extra::PlaneAngle { base: None, axis: None, angle_deg: 45.0 },
            ExtraKind::PlaneMid => Extra::PlaneMid { a: None, b: None },
            ExtraKind::PlaneNormal => Extra::PlaneNormal { curve: NONE, at_end: false, line: None },
            ExtraKind::Curve => Extra::Curve { points: vec![DVec3::ZERO, DVec3::new(20.0, 10.0, 0.0), DVec3::new(40.0, 0.0, 10.0)], closed: false },
            ExtraKind::FillPattern => Extra::FillPattern { face: None, sketch: NONE, features: vec![], create: true, shape: SeedShape::Circle, size: 5.0, sides: 6.0, through: true, depth: 5.0, reverse: false, layout: FillLayout::Perforation, spacing: 10.0, loop_spacing: 10.0, stagger_deg: 60.0, angle_deg: 0.0, margin: 0.0 },
            ExtraKind::Wrap => Extra::Wrap { sketch: NONE, face: None, thickness: 1.0, deboss: false, scribe: false },
            ExtraKind::Indent => Extra::Indent { target: None, faces: vec![], keep: true, cut: false, thickness: 2.0, clearance: 0.0 },
            ExtraKind::Thicken => Extra::Thicken { bodies: vec![], thickness: 2.0, reverse: false, both: false },
            ExtraKind::SheetBase => Extra::SheetBase { sketch: NONE, thickness: 2.0, radius: 2.0, k: 0.5, depth: 50.0, mid_plane: false, reverse: false, allow: Default::default() },
            ExtraKind::EdgeFlange => Extra::EdgeFlange { edges: vec![], length: 20.0, angle_deg: 90.0, radius: None, place: FlangePlace::MaterialInside, start: 0.0, end: 0.0, reverse: false, miter: None, relief: true, corner: 0.0, how: Default::default() },
            ExtraKind::MiterFlange => Extra::MiterFlange { sketch: NONE, edges: vec![], radius: None, place: FlangePlace::MaterialInside, gap: 0.25, start: 0.0, end: 0.0, relief: true, how: Default::default() },
            ExtraKind::Jog => Extra::Jog { sketch: NONE, offset: 10.0, angle_deg: 90.0, radius: None, reverse: false, other_side: false },
            ExtraKind::Form => Extra::Form { sketch: NONE, shape: FormShape::Louver, length: 40.0, width: 10.0, height: 5.0, angle_deg: 0.0, reverse: false, part: Default::default(), path: String::new() },
            ExtraKind::LoftedBend => Extra::LoftedBend { from: NONE, to: NONE, thickness: 1.0, radius: 1.0, k: 0.5, gap: 1.0, facets: 4.0, reverse: false },
            ExtraKind::SketchedBend => Extra::SketchedBend { sketch: NONE, angle_deg: 90.0, radius: None, reverse: false, other_side: false },
            ExtraKind::FlatPattern => Extra::FlatPattern {},
            ExtraKind::Surf(op) => Extra::Surf(Surf::new(op)),
            ExtraKind::Deform => Extra::Deform { kind: DeformKind::Point, bodies: vec![], point: None, face: None, dir: None, distance: 10.0, radius: 20.0, reverse: false, stiffness: Stiffness::Medium, from: vec![], to: vec![] },
            ExtraKind::Flex => Extra::Flex { bodies: vec![], kind: FlexKind::Bending, angle_deg: 45.0, factor: 0.2, distance: 10.0, axis: None, turn_deg: 0.0, trim1: 0.0, trim2: 0.0, shift: [0.0; 2], hold: FlexHold::Middle, reverse: false },
            ExtraKind::SurfaceExtrude => Extra::SurfaceExtrude { sketch: NONE, depth: 10.0, mid_plane: false, reverse: false, second: false, depth2: 10.0, cap: false },
            ExtraKind::DeleteFace => Extra::DeleteFace { faces: vec![], patch: true },
            ExtraKind::Imported => Extra::Imported { file: String::new(), data: Default::default() },
            ExtraKind::Stock => Extra::Stock { part: Default::default(), path: None, body: BodyMark { center: DVec3::ZERO, volume: 0.0, surface: false }, from: NONE },
            ExtraKind::TaperHelix => Extra::TaperHelix { sketch: NONE, pitch: 5.0, revolutions: 5.0, taper_deg: 10.0, spiral: false, clockwise: true, reverse: false },
            ExtraKind::Draft => Extra::Draft { neutral: None, faces: vec![], angle_deg: 1.0, reverse: false, how: Default::default() },
            ExtraKind::SplitLine => Extra::SplitLine { sketch: NONE, faces: vec![] },
            ExtraKind::ProjectedCurve => Extra::ProjectedCurve { sketch: NONE, faces: vec![], how: Projection { both: false, ..Default::default() } },
            ExtraKind::RefPoint => Extra::RefPoint { at: None, offset: DVec3::ZERO },
            ExtraKind::ConnectPoint => Extra::ConnectPoint(Default::default()),
            ExtraKind::PlaneThrough => Extra::PlaneThrough { refs: vec![], offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false },
            ExtraKind::CoordSys => Extra::CoordSys { origin: None, x: None, z: None, flip_x: false, flip_z: false },
            ExtraKind::Member => Extra::Member { sketches: vec![], profile: crate::weld::Profile::new(crate::weld::Shape::SquareTube, "40 x 40 x 3"), corner: Corner::Miter, angle_deg: 0.0, mirror: false, how: Default::default() },
            ExtraKind::TrimExtend => Extra::TrimExtend { bodies: vec![], boundary: None, how: Default::default() },
            ExtraKind::Gusset => Extra::Gusset { faces: [None, None], d1: 50.0, d2: 50.0, thickness: 5.0, how: Default::default() },
            ExtraKind::EndCap => Extra::EndCap { face: None, thickness: 5.0, inset: 0.0, inward: false, how: Default::default() },
            ExtraKind::Sketch3d => Extra::Sketch3d { pts: vec![], breaks: vec![], closed: false, radius: 0.0, sketch: Some(Box::default()) },
            ExtraKind::MountingBoss => Extra::MountingBoss { face: None, at: DVec3::ZERO, diameter: 8.0, height: 10.0, hole: 2.5, hole_depth: 8.0, fins: 4.0, fin_length: 4.0, fin_height: 6.0, fin_thickness: 1.2 },
            ExtraKind::SnapHook => Extra::SnapHook { face: None, at: DVec3::ZERO, angle_deg: 0.0, height: 10.0, thickness: 1.5, width: 6.0, overhang: 1.0, lip: 2.0 },
            ExtraKind::Vent => Extra::Vent { face: None, at: DVec3::ZERO, angle_deg: 0.0, width: 30.0, length: 20.0, slot: 2.0, rib: 2.0, depth: 0.0 },
            ExtraKind::LipGroove => Extra::LipGroove { face: None, lip: true, height: 1.5, width: 1.0, clearance: 0.1 },
            ExtraKind::MoveFace => Extra::MoveFace { faces: vec![], how: FaceMove::Offset, distance: 5.0, reverse: false, delta: DVec3::ZERO, axis: None, angle_deg: 10.0 },
            ExtraKind::Dome => Extra::Dome { faces: vec![], height: 10.0, reverse: false, elliptical: false },
            ExtraKind::TabSlot => Extra::TabSlot { edge: None, face: None, count: 2.0, length: 10.0, height: 0.0, clearance: 0.1, through: true },
            ExtraKind::SweptFlange => Extra::SweptFlange { sketch: NONE, edges: vec![], radius: None, place: FlangePlace::MaterialInside, reverse: false },
            ExtraKind::ClosedCorner => Extra::ClosedCorner { faces: vec![], gap: 0.1 },
            ExtraKind::SheetGusset => Extra::SheetGusset { faces: [None, None], how: Default::default() },
            ExtraKind::Unfold => Extra::Unfold { fixed: None, bends: vec![] },
            ExtraKind::Fold => Extra::Fold { fixed: None },
            ExtraKind::TablePattern => Extra::TablePattern { features: vec![], bodies: vec![], coords: None, points: vec![] },
            ExtraKind::VariablePattern => Extra::VariablePattern { features: vec![], dims: vec![], rows: vec![] },
            ExtraKind::Cavity => Extra::Cavity { target: None, tools: vec![], scale_pct: 0.0, about_center: true },
            ExtraKind::CurveRefs => Extra::CurveRefs { points: vec![], closed: false },
            ExtraKind::Composite => Extra::Composite { curves: vec![], edges: vec![] },
            ExtraKind::BoundaryBoss => Extra::Boundary { one: vec![], two: vec![], cut: false },
            ExtraKind::BoundaryCut => Extra::Boundary { one: vec![], two: vec![], cut: true },
            ExtraKind::WeldBead => Extra::WeldBead { faces1: vec![], faces2: vec![], size: 3.0 },
            ExtraKind::InsertPart => Extra::InsertPart { part: Default::default(), path: None, at: DVec3::ZERO, angles_deg: DVec3::ZERO, mirror: None, surfaces: true },
            ExtraKind::MirrorPart => Extra::InsertPart { part: Default::default(), path: None, at: DVec3::ZERO, angles_deg: DVec3::ZERO, mirror: Some([DVec3::ZERO, DVec3::X]), surfaces: true },
            ExtraKind::Hem => Extra::Hem { edges: vec![], open: false, length: 10.0, gap: 1.0, place: FlangePlace::MaterialInside, reverse: false, how: Default::default() },
            ExtraKind::Intersect => Extra::Intersect { picks: vec![], planes: vec![], exclude: vec![], merge: true, consume: true },
            ExtraKind::ConvertSheet => Extra::ConvertSheet { face: None, radius: 1.0, k: 0.5, gap: 0.1 },
        }
    }
}

impl Extra {
    pub fn kind(&self) -> ExtraKind {
        match self {
            Extra::Combine { .. } => ExtraKind::Combine,
            Extra::DeleteBody { .. } => ExtraKind::DeleteBody,
            Extra::Scale { .. } => ExtraKind::Scale,
            Extra::Rib { .. } => ExtraKind::Rib,
            Extra::Thread { .. } => ExtraKind::Thread,
            Extra::SketchPattern { .. } => ExtraKind::SketchPattern,
            Extra::CurvePattern { .. } => ExtraKind::CurvePattern,
            Extra::Axis { .. } => ExtraKind::Axis,
            Extra::PlaneAngle { .. } => ExtraKind::PlaneAngle,
            Extra::PlaneMid { .. } => ExtraKind::PlaneMid,
            Extra::PlaneNormal { .. } => ExtraKind::PlaneNormal,
            Extra::Curve { .. } => ExtraKind::Curve,
            Extra::TaperHelix { .. } => ExtraKind::TaperHelix,
            Extra::FillPattern { .. } => ExtraKind::FillPattern,
            Extra::Wrap { .. } => ExtraKind::Wrap,
            Extra::Indent { .. } => ExtraKind::Indent,
            Extra::Thicken { .. } => ExtraKind::Thicken,
            Extra::SheetBase { .. } => ExtraKind::SheetBase,
            Extra::MiterFlange { .. } => ExtraKind::MiterFlange,
            Extra::EdgeFlange { .. } => ExtraKind::EdgeFlange,
            Extra::Jog { .. } => ExtraKind::Jog,
            Extra::Form { .. } => ExtraKind::Form,
            Extra::LoftedBend { .. } => ExtraKind::LoftedBend,
            Extra::SketchedBend { .. } => ExtraKind::SketchedBend,
            Extra::FlatPattern {} => ExtraKind::FlatPattern,
            Extra::Surf(s) => ExtraKind::Surf(s.op),
            Extra::Flex { .. } => ExtraKind::Flex,
            Extra::Deform { .. } => ExtraKind::Deform,
            Extra::SurfaceExtrude { .. } => ExtraKind::SurfaceExtrude,
            Extra::DeleteFace { .. } => ExtraKind::DeleteFace,
            Extra::Stock { .. } => ExtraKind::Stock,
            Extra::Imported { .. } => ExtraKind::Imported,
            Extra::Draft { .. } => ExtraKind::Draft,
            Extra::SplitLine { .. } => ExtraKind::SplitLine,
            Extra::ProjectedCurve { .. } => ExtraKind::ProjectedCurve,
            Extra::RefPoint { .. } => ExtraKind::RefPoint,
            Extra::ConnectPoint(_) => ExtraKind::ConnectPoint,
            Extra::PlaneThrough { .. } => ExtraKind::PlaneThrough,
            Extra::CoordSys { .. } => ExtraKind::CoordSys,
            Extra::Member { .. } => ExtraKind::Member,
            Extra::TrimExtend { .. } => ExtraKind::TrimExtend,
            Extra::Gusset { .. } => ExtraKind::Gusset,
            Extra::EndCap { .. } => ExtraKind::EndCap,
            Extra::Sketch3d { .. } => ExtraKind::Sketch3d,
            Extra::MountingBoss { .. } => ExtraKind::MountingBoss,
            Extra::SnapHook { .. } => ExtraKind::SnapHook,
            Extra::Vent { .. } => ExtraKind::Vent,
            Extra::LipGroove { lip, .. } => {
                let _ = lip;
                ExtraKind::LipGroove
            }
            Extra::MoveFace { .. } => ExtraKind::MoveFace,
            Extra::Dome { .. } => ExtraKind::Dome,
            Extra::TabSlot { .. } => ExtraKind::TabSlot,
            Extra::SweptFlange { .. } => ExtraKind::SweptFlange,
            Extra::ClosedCorner { .. } => ExtraKind::ClosedCorner,
            Extra::SheetGusset { .. } => ExtraKind::SheetGusset,
            Extra::Unfold { .. } => ExtraKind::Unfold,
            Extra::Fold { .. } => ExtraKind::Fold,
            Extra::TablePattern { .. } => ExtraKind::TablePattern,
            Extra::VariablePattern { .. } => ExtraKind::VariablePattern,
            Extra::Cavity { .. } => ExtraKind::Cavity,
            Extra::CurveRefs { .. } => ExtraKind::CurveRefs,
            Extra::Composite { .. } => ExtraKind::Composite,
            Extra::Boundary { cut: false, .. } => ExtraKind::BoundaryBoss,
            Extra::Boundary { cut: true, .. } => ExtraKind::BoundaryCut,
            Extra::Intersect { .. } => ExtraKind::Intersect,
            Extra::Hem { .. } => ExtraKind::Hem,
            Extra::InsertPart { .. } => ExtraKind::InsertPart,
            Extra::WeldBead { .. } => ExtraKind::WeldBead,
            Extra::ConvertSheet { .. } => ExtraKind::ConvertSheet,
        }
    }

    pub fn base_name(&self) -> &'static str {
        match self {
            Extra::DeleteBody { .. } => "Body-Delete/Keep",
            Extra::SketchPattern { .. } => "Sketch-Pattern",
            Extra::SheetBase { .. } => "Base-Flange",
            Extra::EdgeFlange { angle_deg, .. } if *angle_deg >= 179.0 => "Hem",
            Extra::EdgeFlange { .. } => "Edge-Flange",
            Extra::MiterFlange { .. } => "Miter Flange",
            Extra::Form { shape: FormShape::Dimple, .. } => "Dimple",
            Extra::Form { shape: FormShape::Bead, .. } => "Bead",
            Extra::Form { shape: FormShape::Own, .. } => "Form",
            Extra::Form { shape: FormShape::DomedLouver, .. } => "Domed Louver",
            Extra::Form { .. } => "Louver",
            Extra::CurvePattern { .. } => "CrvPattern",
            Extra::PlaneAngle { .. } | Extra::PlaneMid { .. } | Extra::PlaneNormal { .. } | Extra::PlaneThrough { .. } => "Plane",
            Extra::Curve { .. } => "Curve",
            Extra::SplitLine { .. } => "Split Line",
            Extra::ProjectedCurve { .. } => "Curve",
            Extra::Sketch3d { .. } => "3DSketch",
            Extra::LipGroove { lip: true, .. } => "Lip",
            Extra::LipGroove { lip: false, .. } => "Groove",
            Extra::DeleteFace { .. } => "DeleteFace",
            Extra::MoveFace { .. } => "Moved Face",
            Extra::TaperHelix { .. } => "Helix/Spiral",
            Extra::TabSlot { .. } => "Tab",
            Extra::SweptFlange { .. } => "Swept Flange",
            Extra::ConvertSheet { .. } => "Convert-Solid",
            Extra::TablePattern { .. } => "TPattern",
            Extra::VariablePattern { .. } => "VarPattern",
            Extra::CurveRefs { .. } => "Curve",
            Extra::Composite { .. } => "CompCurve",
            Extra::Boundary { cut: false, .. } => "Boundary-Base",
            Extra::Boundary { cut: true, .. } => "Boundary-Cut",
            Extra::InsertPart { mirror: Some(_), .. } => "Mirror",
            Extra::InsertPart { .. } => "Part",
            other => other.kind().label(),
        }
    }

    /// Sketches shown under the feature in the tree.
    pub fn inputs(&self) -> Vec<FeatureId> {
        match self {
            Extra::SplitLine { sketch, .. } | Extra::Rib { sketch, .. } | Extra::SketchPattern { sketch, .. } | Extra::CurvePattern { sketch, .. } | Extra::TaperHelix { sketch, .. } | Extra::FillPattern { sketch, .. } | Extra::Wrap { sketch, .. } | Extra::SurfaceExtrude { sketch, .. } | Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. } | Extra::SweptFlange { sketch, .. } | Extra::MiterFlange { sketch, .. } if *sketch != NONE => vec![*sketch],
            Extra::ProjectedCurve { sketch, how, .. } => [Some(*sketch), how.onto.filter(|_| how.on_sketch)].into_iter().flatten().filter(|s| *s != NONE).collect(),
            Extra::Surf(s) => s.sketches.iter().chain(&s.sketches2).copied().collect(),
            Extra::Member { sketches, .. } => sketches.clone(),
            Extra::Boundary { one, two, .. } => one.iter().chain(two).copied().collect(),
            Extra::LoftedBend { from, to, .. } => [*from, *to].into_iter().filter(|s| *s != NONE).collect(),
            _ => vec![],
        }
    }

    /// Everything that must exist for this feature to make sense. (Not what
    /// was picked for an option that is no longer the one chosen.)
    pub fn depends(&self) -> Vec<FeatureId> {
        let mut out = self.inputs();
        let plane = |p: &Option<PlaneRef>| p.and_then(|p| p.feature());
        let axis = |a: &Option<AxisRef>| a.and_then(|a| a.feature());
        let point = |p: &Option<PointRef>| p.and_then(|p| p.feature());
        match self {
            Extra::Axis { along, planes } => {
                out.extend(axis(along));
                out.extend(planes.iter().filter_map(plane));
            }
            Extra::Surf(s) => {
                let (at_plane, at_point) = match s.op {
                    SurfOp::Ruled => (s.mode == 2, false),
                    SurfOp::Extend => (s.mode == 3, s.mode == 2),
                    _ => (true, false),
                };
                out.extend(plane(&s.plane).filter(|_| at_plane));
                out.extend(point(&s.point).filter(|_| at_point));
            }
            Extra::PlaneAngle { base, axis: a, .. } => out.extend(plane(base).into_iter().chain(axis(a))),
            Extra::PlaneMid { a, b } => out.extend(plane(a).into_iter().chain(plane(b))),
            Extra::PlaneNormal { curve, .. } => out.push(*curve),
            Extra::TablePattern { coords, .. } => out.extend(*coords),
            Extra::Intersect { planes, .. } => out.extend(planes.iter().filter_map(|p| p.feature())),
            Extra::Composite { curves, .. } => out.extend(curves.iter().copied()),
            Extra::CurveRefs { points, .. } => out.extend(points.iter().filter_map(|p| p.feature())),
            Extra::Draft { neutral, .. } | Extra::TrimExtend { boundary: neutral, .. } => out.extend(plane(neutral)),
            Extra::PlaneThrough { refs, .. } => out.extend(refs.iter().filter_map(|r| match r {
                GeoRef::Plane(p) => p.feature(),
                GeoRef::Point(p) => p.feature(),
                GeoRef::Line(a) => a.feature(),
                GeoRef::Curve(id) => Some(*id),
                _ => None,
            })),
            Extra::RefPoint { at, .. } => out.extend(point(at)),
            Extra::CoordSys { origin, x, z, .. } => out.extend(point(origin).into_iter().chain(axis(x)).chain(axis(z))),
            Extra::Deform { kind: DeformKind::Point, point: p, dir, .. } => out.extend(point(p).into_iter().chain(axis(dir))),
            Extra::Deform { kind: DeformKind::CurveToCurve, from, to, .. } => out.extend(from.iter().chain(to).copied()),
            Extra::ProjectedCurve { how, .. } if !how.on_sketch => out.extend(axis(&how.along)),
            Extra::Flex { axis: a, .. } | Extra::MoveFace { how: FaceMove::Rotate, axis: a, .. } => out.extend(axis(a)),
            _ => {}
        }
        out
    }

    /// The features and the bodies a pattern repeats. (A Fill Pattern that
    /// cuts holes of its own repeats none.)
    pub fn seeds(&self) -> Option<(&[FeatureId], &[BodyMark])> {
        match self {
            Extra::SketchPattern { features, bodies, .. } | Extra::CurvePattern { features, bodies, .. } | Extra::TablePattern { features, bodies, .. } => Some((features, bodies)),
            Extra::FillPattern { features, create: false, .. } | Extra::VariablePattern { features, .. } => Some((features, &[])),
            _ => None,
        }
    }

    pub fn features_mut(&mut self) -> Option<&mut Vec<FeatureId>> {
        match self {
            Extra::SketchPattern { features, .. } | Extra::CurvePattern { features, .. } | Extra::FillPattern { features, .. } | Extra::TablePattern { features, .. } | Extra::VariablePattern { features, .. } => Some(features),
            _ => None,
        }
    }

    pub fn is_plane(&self) -> bool {
        matches!(self, Extra::PlaneAngle { .. } | Extra::PlaneMid { .. } | Extra::PlaneNormal { .. } | Extra::PlaneThrough { .. })
    }

    /// Reference points and coordinate systems: drawn, not built.
    pub fn is_reference(&self) -> bool {
        matches!(self, Extra::RefPoint { .. } | Extra::CoordSys { .. } | Extra::ConnectPoint(_))
    }

    pub fn is_curve(&self) -> bool {
        matches!(self, Extra::Curve { .. } | Extra::TaperHelix { .. } | Extra::Sketch3d { .. } | Extra::ProjectedCurve { .. } | Extra::CurveRefs { .. } | Extra::Composite { .. })
    }

    /// Values equations can drive, with their names.
    pub fn numbers(&mut self) -> Vec<(&'static str, &mut f64)> {
        match self {
            Extra::Scale { each: Some([x, y, z]), .. } => vec![("X", x), ("Y", y), ("Z", z)],
            Extra::Scale { factor, .. } => vec![("Factor", factor)],
            Extra::Surf(s) => s.value_name().map(|n| (n, &mut s.value)).into_iter().collect(),
            Extra::Deform { distance, radius, .. } => vec![("Distance", distance), ("Radius", radius)],
            Extra::Flex { angle_deg, factor, distance, turn_deg, trim1, trim2, .. } => vec![("Angle", angle_deg), ("Factor", factor), ("Distance", distance), ("Rotation", turn_deg), ("Trim 1", trim1), ("Trim 2", trim2)],
            Extra::Rib { thickness, .. } => vec![("Thickness", thickness)],
            Extra::Thread { pitch, length, .. } => vec![("Pitch", pitch), ("Length", length)],
            Extra::CurvePattern { count, .. } => vec![("Instances", count)],
            Extra::Cavity { scale_pct, .. } => vec![("Scale", scale_pct)],
            Extra::Hem { length, gap, .. } => vec![("Length", length), ("Gap Distance", gap)],
            Extra::WeldBead { size, .. } => vec![("Bead Size", size)],
            Extra::InsertPart { at, angles_deg, .. } => vec![("X", &mut at.x), ("Y", &mut at.y), ("Z", &mut at.z), ("Angle X", &mut angles_deg.x), ("Angle Y", &mut angles_deg.y), ("Angle Z", &mut angles_deg.z)],
            Extra::PlaneAngle { angle_deg, .. } => vec![("Angle", angle_deg)],
            Extra::TaperHelix { pitch, revolutions, taper_deg, .. } => vec![("Pitch", pitch), ("Revolutions", revolutions), ("Taper", taper_deg)],
            Extra::FillPattern { size, sides, depth, spacing, loop_spacing, stagger_deg, angle_deg, margin, .. } => vec![("Size", size), ("Sides", sides), ("Depth", depth), ("Spacing", spacing), ("Loop Spacing", loop_spacing), ("Stagger Angle", stagger_deg), ("Angle", angle_deg), ("Margins", margin)],
            Extra::Wrap { thickness, .. } => vec![("Thickness", thickness)],
            Extra::Thicken { thickness, .. } => vec![("Thickness", thickness)],
            Extra::SheetBase { thickness, radius, k, depth, .. } => vec![("Thickness", thickness), ("Bend Radius", radius), ("K-Factor", k), ("Depth", depth)],
            Extra::EdgeFlange { length, angle_deg, start, end, .. } => vec![("Length", length), ("Angle", angle_deg), ("Start Offset", start), ("End Offset", end)],
            Extra::MiterFlange { gap, start, end, .. } => vec![("Gap Distance", gap), ("Start Offset", start), ("End Offset", end)],
            Extra::SketchedBend { angle_deg, .. } => vec![("Angle", angle_deg)],
            Extra::Jog { offset, angle_deg, .. } => vec![("Offset", offset), ("Angle", angle_deg)],
            Extra::Form { length, width, height, .. } => vec![("Length", length), ("Width", width), ("Height", height)],
            Extra::LoftedBend { thickness, radius, gap, .. } => vec![("Thickness", thickness), ("Bend Radius", radius), ("Gap", gap)],
            Extra::Indent { thickness, clearance, .. } => vec![("Thickness", thickness), ("Clearance", clearance)],
            Extra::SurfaceExtrude { depth, depth2, .. } => vec![("Depth", depth), ("Depth 2", depth2)],
            Extra::Draft { angle_deg, .. } => vec![("Draft Angle", angle_deg)],
            Extra::RefPoint { offset, .. } => {
                let DVec3 { x, y, z } = offset;
                vec![("Offset X", x), ("Offset Y", y), ("Offset Z", z)]
            }
            Extra::ConnectPoint(c) => vec![("Depth", &mut c.depth)],
            Extra::PlaneThrough { offset, angle_deg, .. } => vec![("Offset", offset), ("Angle", angle_deg)],
            Extra::Member { angle_deg, .. } => vec![("Rotation", angle_deg)],
            Extra::Gusset { d1, d2, thickness, .. } => vec![("D1", d1), ("D2", d2), ("Thickness", thickness)],
            Extra::EndCap { thickness, inset, .. } => vec![("Thickness", thickness), ("Offset", inset)],
            Extra::Sketch3d { radius, .. } => vec![("Bend Radius", radius)],
            Extra::MountingBoss { diameter, height, hole, hole_depth, fins, fin_length, fin_height, fin_thickness, .. } => vec![("Boss Diameter", diameter), ("Boss Height", height), ("Hole Diameter", hole), ("Hole Depth", hole_depth), ("Fins", fins), ("Fin Length", fin_length), ("Fin Height", fin_height), ("Fin Thickness", fin_thickness)],
            Extra::SnapHook { angle_deg, height, thickness, width, overhang, lip, .. } => vec![("Angle", angle_deg), ("Beam Height", height), ("Beam Thickness", thickness), ("Width", width), ("Overhang", overhang), ("Lip Height", lip)],
            Extra::Vent { angle_deg, width, length, slot, rib, depth, .. } => vec![("Angle", angle_deg), ("Width", width), ("Length", length), ("Slot Width", slot), ("Rib Width", rib), ("Depth", depth)],
            Extra::LipGroove { height, width, clearance, .. } => vec![("Height", height), ("Width", width), ("Clearance", clearance)],
            Extra::MoveFace { how: FaceMove::Offset, distance, .. } => vec![("Distance", distance)],
            Extra::MoveFace { how: FaceMove::Translate, delta, .. } => {
                let DVec3 { x, y, z } = delta;
                vec![("Delta X", x), ("Delta Y", y), ("Delta Z", z)]
            }
            Extra::MoveFace { how: FaceMove::Rotate, angle_deg, .. } => vec![("Angle", angle_deg)],
            Extra::Dome { height, .. } => vec![("Distance", height)],
            Extra::TabSlot { count, length, height, clearance, .. } => vec![("Instances", count), ("Tab Length", length), ("Tab Height", height), ("Clearance", clearance)],
            Extra::ClosedCorner { gap, .. } => vec![("Gap", gap)],
            Extra::SheetGusset { how, .. } => {
                let mut v = vec![("Width", &mut how.width)];
                match &mut how.depth {
                    Some(d) => v.push(("Indent Depth", d)),
                    None => v.extend([("D1", &mut how.d1), ("D2", &mut how.d2)]),
                }
                v
            }
            Extra::ConvertSheet { radius, k, gap, .. } => vec![("Bend Radius", radius), ("K-Factor", k), ("Rip Gap", gap)],
            _ => vec![],
        }
    }

    /// All of them, with numbers that never change: those above, then what is
    /// only there when it is switched on.
    pub fn all_numbers(&mut self) -> Vec<(usize, &'static str, &mut f64)> {
        let more = match self {
            Extra::EdgeFlange { .. } | Extra::MiterFlange { .. } | Extra::SketchedBend { .. } | Extra::Jog { .. } | Extra::Form { .. } | Extra::LoftedBend { .. } | Extra::Flex { .. } | Extra::Gusset { .. } | Extra::SheetGusset { .. } => true,
            Extra::Surf(s) => s.op == SurfOp::Freeform,
            _ => false,
        };
        if !more {
            return self.numbers().into_iter().enumerate().map(|(i, (n, v))| (i + 1, n, v)).collect();
        }
        let mut out: Vec<(usize, &'static str, &mut f64)> = vec![];
        match self {
            Extra::EdgeFlange { length, angle_deg, start, end, radius, miter, corner, .. } => {
                out.extend([(1, "Length", length), (2, "Angle", angle_deg), (3, "Start Offset", start), (4, "End Offset", end), (23, "Corner Hole", corner)]);
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
                out.extend(miter.as_mut().map(|m| (22, "Miter Gap", m)));
            }
            Extra::MiterFlange { gap, start, end, radius, how, .. } => {
                out.extend([(1, "Gap Distance", gap), (2, "Start Offset", start), (3, "End Offset", end), (22, "Relief Ratio", &mut how.ratio)]);
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
            }
            Extra::SketchedBend { angle_deg, radius, .. } => {
                out.push((1, "Angle", angle_deg));
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
            }
            Extra::Jog { offset, angle_deg, radius, .. } => {
                out.extend([(1, "Offset", offset), (2, "Angle", angle_deg)]);
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
            }
            Extra::Gusset { d1, d2, thickness, how, .. } => {
                out.extend([(1, "D1", d1), (2, "D2", d2), (3, "Thickness", thickness), (21, "Offset", &mut how.offset)]);
                if let Some(t) = &mut how.tabs {
                    out.extend([(22, "Tabs", &mut t.count), (23, "Tab Length", &mut t.length), (24, "Tab Height", &mut t.height), (25, "Clearance", &mut t.clearance)]);
                }
            }
            Extra::SheetGusset { how, .. } => {
                out.push((1, "Width", &mut how.width));
                match &mut how.depth {
                    Some(d) => out.push((2, "Indent Depth", d)),
                    None => out.extend([(3, "D1", &mut how.d1), (4, "D2", &mut how.d2)]),
                }
                out.extend([(21, "Offset", &mut how.offset), (22, "Instances", &mut how.count), (23, "Spacing", &mut how.spacing)]);
                out.extend(how.thickness.as_mut().map(|v| (24, "Thickness", v)));
                out.extend(how.draft_deg.as_mut().map(|v| (25, "Draft", v)));
                out.extend(how.flat.as_mut().map(|v| (26, "Edge Fillet", v)));
                out.extend(how.inner_fillet.as_mut().map(|v| (27, "Inner Fillet", v)));
                out.extend(how.outer_fillet.as_mut().map(|v| (28, "Outer Fillet", v)));
            }
            Extra::Form { length, width, height, angle_deg, .. } => out.extend([(1, "Length", length), (2, "Width", width), (3, "Height", height), (21, "Angle", angle_deg)]),
            Extra::LoftedBend { thickness, radius, gap, k, facets, .. } => out.extend([(1, "Thickness", thickness), (2, "Bend Radius", radius), (3, "Gap", gap), (21, "K-Factor", k), (22, "Per quarter", facets)]),
            Extra::Flex { angle_deg, factor, distance, turn_deg, trim1, trim2, shift, .. } => {
                let [x, y] = shift;
                out.extend([(1, "Angle", angle_deg), (2, "Factor", factor), (3, "Distance", distance), (4, "Rotation", turn_deg), (5, "Trim 1", trim1), (6, "Trim 2", trim2), (21, "Offset X", x), (22, "Offset Y", y)]);
            }
            Extra::Surf(s) if s.op == SurfOp::Freeform => {
                for (i, [a, b, c, d]) in s.bumps.iter_mut().enumerate() {
                    let n = 21 + 4 * i;
                    out.extend([(n, "Along", a), (n + 1, "Across", b), (n + 2, "Height at point", c), (n + 3, "Radius at point", d)]);
                }
            }
            _ => {}
        }
        out
    }

    /// What the feature refers to, for highlighting.
    pub fn marks(&self) -> Vec<BodyMark> {
        match self {
            Extra::Combine { target, tools, .. } => target.iter().chain(tools).copied().collect(),
            Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } | Extra::Thicken { bodies, .. } | Extra::Flex { bodies, .. } | Extra::Deform { bodies, .. } => bodies.clone(),
            Extra::TrimExtend { bodies, how, .. } => bodies.iter().chain(&how.tools).copied().collect(),
            Extra::Surf(s) => s.bodies.iter().chain(&s.tools).copied().collect(),
            Extra::Indent { target, .. } => target.iter().copied().collect(),
            Extra::Cavity { target, tools, .. } => target.iter().chain(tools).copied().collect(),
            Extra::Intersect { picks, .. } => picks.clone(),
            Extra::SketchPattern { bodies, .. } | Extra::CurvePattern { bodies, .. } | Extra::TablePattern { bodies, .. } => bodies.clone(),
            _ => vec![],
        }
    }

    pub fn edges(&self) -> Vec<EdgeRef> {
        match self {
            Extra::Thread { edge, .. } => edge.iter().copied().collect(),
            Extra::EdgeFlange { edges, .. } | Extra::SweptFlange { edges, .. } | Extra::MiterFlange { edges, .. } => edges.clone(),
            Extra::TabSlot { edge, .. } => edge.iter().copied().collect(),
            Extra::Surf(s) => s.edges.clone(),
            Extra::Composite { edges, .. } | Extra::Hem { edges, .. } => edges.clone(),
            Extra::RefPoint { at: Some(PointRef::Edge(e, _)), .. } | Extra::CoordSys { origin: Some(PointRef::Edge(e, _)), .. } => vec![*e],
            Extra::ConnectPoint(c) => if let Some(crate::connect::ConnectAt::Edge(e)) = c.at { vec![e] } else { vec![] },
            Extra::Deform { point, dir, .. } => {
                let mut v: Vec<EdgeRef> = vec![];
                if let Some(PointRef::Edge(e, _)) = point {
                    v.push(*e);
                }
                if let Some(AxisRef::Edge(e)) = dir {
                    v.push(*e);
                }
                v
            }
            Extra::PlaneThrough { refs, .. } => refs.iter().filter_map(|r| match r {
                GeoRef::Edge(e) | GeoRef::Point(PointRef::Edge(e, _)) | GeoRef::Line(AxisRef::Edge(e)) => Some(*e),
                _ => None,
            }).collect(),
            Extra::Axis { along: Some(AxisRef::Edge(e)), .. } | Extra::PlaneAngle { axis: Some(AxisRef::Edge(e)), .. } | Extra::Flex { axis: Some(AxisRef::Edge(e)), .. } | Extra::MoveFace { axis: Some(AxisRef::Edge(e)), .. } => vec![*e],
            _ => vec![],
        }
    }

    pub fn faces(&self) -> Vec<crate::document::FaceRef> {
        match self {
            Extra::WeldBead { faces1, faces2, .. } => return faces1.iter().chain(faces2).copied().collect(),
            Extra::DeleteFace { faces, .. } | Extra::Indent { faces, .. } | Extra::SplitLine { faces, .. } | Extra::ProjectedCurve { faces, .. } => return faces.clone(),
            Extra::MoveFace { faces, axis, .. } => return faces.iter().copied().chain(if let Some(AxisRef::Face(f)) = axis { Some(*f) } else { None }).collect(),
            Extra::Draft { faces, neutral, .. } => return faces.iter().copied().chain(if let Some(PlaneRef::Face(f)) = neutral { Some(*f) } else { None }).collect(),
            Extra::RefPoint { at: Some(PointRef::Face(f)), .. } => return vec![*f],
            Extra::ConnectPoint(c) => return if let Some(crate::connect::ConnectAt::Face(f)) = c.at { vec![f] } else { vec![] },
            Extra::Deform { face, dir, point, .. } => {
                let mut v: Vec<FaceRef> = face.iter().copied().collect();
                if let Some(AxisRef::Face(f)) = dir {
                    v.push(*f);
                }
                if let Some(PointRef::Face(f)) = point {
                    v.push(*f);
                }
                return v;
            }
            Extra::Gusset { faces, .. } | Extra::SheetGusset { faces, .. } => return faces.iter().flatten().copied().collect(),
            Extra::Dome { faces, .. } | Extra::ClosedCorner { faces, .. } => return faces.clone(),
            Extra::Unfold { fixed, bends } => return fixed.iter().chain(bends).copied().collect(),
            Extra::Fold { fixed } => return fixed.iter().copied().collect(),
            Extra::TabSlot { face, .. } | Extra::ConvertSheet { face, .. } => return face.iter().copied().collect(),
            Extra::EndCap { face, .. } | Extra::MountingBoss { face, .. } | Extra::SnapHook { face, .. } | Extra::Vent { face, .. } | Extra::LipGroove { face, .. } => return face.iter().copied().collect(),
            Extra::TrimExtend { boundary: Some(PlaneRef::Face(f)), .. } => return vec![*f],
            Extra::PlaneThrough { refs, .. } => return refs.iter().filter_map(|r| match r {
                GeoRef::Plane(PlaneRef::Face(f)) | GeoRef::Point(PointRef::Face(f)) | GeoRef::Round(f) | GeoRef::Line(AxisRef::Face(f)) => Some(*f),
                _ => None,
            }).collect(),
            Extra::Surf(s) => {
                let mut v = s.faces.clone();
                if let Some(PlaneRef::Face(f)) = s.plane {
                    v.push(f);
                }
                return v;
            }
            Extra::Wrap { face, .. } | Extra::FillPattern { face, .. } => return face.iter().copied().collect(),
            _ => {}
        }
        let (planes, axis) = match self {
            Extra::Axis { along, planes } => (planes.to_vec(), *along),
            Extra::PlaneAngle { base, axis, .. } => (vec![*base], *axis),
            Extra::PlaneMid { a, b } => (vec![*a, *b], None),
            Extra::Flex { axis, .. } => (vec![], *axis),
            _ => (vec![], None),
        };
        let mut out: Vec<_> = planes.into_iter().flatten().filter_map(|p| if let PlaneRef::Face(f) = p { Some(f) } else { None }).collect();
        if let Some(AxisRef::Face(f)) = axis {
            out.push(f);
        }
        out
    }

    /// Is anything still to be selected?
    pub fn unfinished(&self) -> bool {
        match self {
            Extra::Combine { target, tools, .. } => target.is_none() || tools.is_empty(),
            Extra::DeleteBody { bodies, .. } => bodies.is_empty(),
            Extra::Scale { .. } | Extra::Curve { .. } | Extra::Flex { .. } => false,
            Extra::Deform { kind: DeformKind::Point, point, .. } => point.is_none(),
            Extra::Deform { kind: DeformKind::CurveToCurve, from, to, .. } => from.is_empty() || from.len() != to.len(),
            Extra::Surf(s) => s.unfinished(),
            Extra::Rib { sketch, .. } | Extra::TaperHelix { sketch, .. } => *sketch == NONE,
            Extra::Thread { edge, .. } => edge.is_none(),
            Extra::SketchPattern { features, sketch, bodies } | Extra::CurvePattern { features, sketch, bodies, .. } => (features.is_empty() && bodies.is_empty()) || *sketch == NONE,
            Extra::Axis { along, planes } => along.is_none() && planes.iter().any(|p| p.is_none()),
            Extra::PlaneAngle { base, axis, .. } => base.is_none() || axis.is_none(),
            Extra::PlaneMid { a, b } => a.is_none() || b.is_none(),
            Extra::PlaneNormal { curve, .. } => *curve == NONE,
            Extra::FillPattern { face, sketch, features, create, .. } => (face.is_none() && *sketch == NONE) || (!*create && features.is_empty()),
            Extra::Wrap { sketch, face, .. } => *sketch == NONE || face.is_none(),
            Extra::Indent { target, faces, .. } => target.is_none() || faces.is_empty(),
            Extra::SurfaceExtrude { sketch, .. } | Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. } => *sketch == NONE,
            Extra::LoftedBend { from, to, .. } => *from == NONE || *to == NONE,
            Extra::Thicken { bodies, .. } => bodies.is_empty(),
            Extra::EdgeFlange { edges, .. } => edges.is_empty(),
            Extra::DeleteFace { faces, .. } => faces.is_empty(),
            Extra::MoveFace { faces, how, axis, .. } => faces.is_empty() || (*how == FaceMove::Rotate && axis.is_none()),
            Extra::Stock { .. } | Extra::Imported { .. } | Extra::FlatPattern {} => false,
            Extra::Draft { neutral, faces, how, .. } => neutral.is_none() || (faces.is_empty() && *how == DraftHow::None),
            Extra::SplitLine { sketch, .. } => *sketch == NONE,
            Extra::ProjectedCurve { sketch, faces, how } => *sketch == NONE || if how.on_sketch { how.onto.is_none() } else { faces.is_empty() },
            Extra::RefPoint { at, .. } => at.is_none(),
            Extra::ConnectPoint(c) => c.at.is_none(),
            Extra::PlaneThrough { refs, .. } => refs.is_empty(),
            Extra::CoordSys { origin, .. } => origin.is_none(),
            Extra::Member { sketches, .. } => sketches.is_empty(),
            Extra::TrimExtend { bodies, boundary, how } => bodies.is_empty() || (boundary.is_none() && how.tools.is_empty()),
            Extra::Gusset { faces, .. } | Extra::SheetGusset { faces, .. } => faces.iter().any(|f| f.is_none()),
            Extra::EndCap { face, .. } => face.is_none(),
            Extra::Sketch3d { pts, sketch, .. } => match sketch {
                Some(s) => !s.has_path(),
                None => pts.len() < 2,
            },
            Extra::MountingBoss { face, .. } | Extra::SnapHook { face, .. } | Extra::Vent { face, .. } | Extra::LipGroove { face, .. } | Extra::ConvertSheet { face, .. } => face.is_none(),
            Extra::Dome { faces, .. } | Extra::ClosedCorner { faces, .. } => faces.is_empty(),
            Extra::Unfold { .. } | Extra::Fold { .. } => false,
            Extra::TabSlot { edge, face, .. } => edge.is_none() || face.is_none(),
            Extra::SweptFlange { sketch, edges, .. } | Extra::MiterFlange { sketch, edges, .. } => *sketch == NONE || edges.is_empty(),
            Extra::TablePattern { features, bodies, points, .. } => (features.is_empty() && bodies.is_empty()) || points.is_empty(),
            Extra::VariablePattern { features, dims, rows } => features.is_empty() || dims.is_empty() || rows.is_empty(),
            Extra::Cavity { target, tools, .. } => target.is_none() || tools.is_empty(),
            Extra::CurveRefs { points, closed } => points.len() < if *closed { 3 } else { 2 },
            Extra::Composite { curves, edges } => curves.len() + edges.len() < 1,
            Extra::Boundary { one, .. } => one.len() < 2,
            Extra::Intersect { picks, planes, .. } => picks.len() + planes.len() < 2,
            Extra::Hem { edges, .. } => edges.is_empty(),
            Extra::InsertPart { part, .. } => part.features.is_empty(),
            Extra::WeldBead { faces1, faces2, .. } => faces1.is_empty() || faces2.is_empty(),
        }
    }
}

/// Materials for mass and appearance: name, density (kg/m³), color.
pub const MATERIALS: [(&str, f64, [f32; 3]); 28] = [
    ("Plain Carbon Steel", 7800.0, [0.62, 0.64, 0.67]),
    ("AISI 1020 Steel", 7870.0, [0.62, 0.64, 0.67]),
    ("Alloy Steel", 7700.0, [0.60, 0.62, 0.66]),
    ("AISI 304 Stainless", 8000.0, [0.75, 0.76, 0.78]),
    ("Cast Iron", 7200.0, [0.40, 0.41, 0.43]),
    ("6061 Aluminum", 2700.0, [0.82, 0.83, 0.85]),
    ("Brass", 8500.0, [0.82, 0.70, 0.36]),
    ("Copper", 8900.0, [0.80, 0.50, 0.36]),
    ("Titanium Ti-6Al-4V", 4430.0, [0.66, 0.66, 0.68]),
    ("ABS", 1020.0, [0.90, 0.89, 0.84]),
    ("PLA", 1240.0, [0.88, 0.90, 0.92]),
    ("PETG", 1270.0, [0.80, 0.87, 0.92]),
    ("Nylon", 1150.0, [0.93, 0.92, 0.88]),
    ("Acrylic", 1200.0, [0.80, 0.90, 0.95]),
    ("Oak", 750.0, [0.72, 0.55, 0.36]),
    // Castings and engine steels.
    ("A356-T6 Cast Aluminum", 2680.0, [0.76, 0.77, 0.78]),
    ("Ductile Iron", 7100.0, [0.38, 0.39, 0.41]),
    ("Gray Cast Iron", 7200.0, [0.36, 0.37, 0.39]),
    ("Cast Alloy Steel", 7300.0, [0.50, 0.52, 0.55]),
    ("Cast Carbon Steel", 7800.0, [0.52, 0.53, 0.56]),
    ("AISI 4140 Steel", 7850.0, [0.58, 0.60, 0.63]),
    ("20MnCr5 Case-Hardening Steel", 7850.0, [0.57, 0.59, 0.62]),
    ("Leaded Bronze", 8900.0, [0.72, 0.56, 0.34]),
    // Models and small machines: shells, tyres, plates, gears.
    ("Polycarbonate", 1200.0, [0.85, 0.88, 0.90]),
    ("POM (Acetal)", 1410.0, [0.92, 0.92, 0.90]),
    ("Natural Rubber", 930.0, [0.12, 0.12, 0.12]),
    ("Silicone Rubber", 1150.0, [0.55, 0.62, 0.80]),
    ("Carbon Fiber Composite", 1600.0, [0.15, 0.15, 0.16]),
];

/// Density without a material, like SolidWorks.
pub const DEFAULT_DENSITY: f64 = 1000.0;

/// Clearance holes of [`HOLE_SIZES`] by fit (ISO 273): close, normal, loose.
pub const HOLE_FITS: [[f64; 3]; 11] = [
    [2.2, 2.4, 2.6],
    [2.7, 2.9, 3.1],
    [3.2, 3.4, 3.6],
    [4.3, 4.5, 4.8],
    [5.3, 5.5, 5.8],
    [6.4, 6.6, 7.0],
    [8.4, 9.0, 10.0],
    [10.5, 11.0, 12.0],
    [13.0, 13.5, 14.5],
    [17.0, 17.5, 18.5],
    [21.0, 22.0, 24.0],
];

/// Holes for brass inserts melted into printed parts: thread, hole diameter,
/// and the longest common insert. (Makers differ a little: their own chart
/// goes first.)
pub const INSERT_SIZES: [(&str, f64, f64); 7] = [("M2", 3.2, 5.0), ("M2.5", 3.7, 6.0), ("M3", 4.0, 6.0), ("M4", 5.3, 8.0), ("M5", 6.4, 10.0), ("M6", 7.6, 12.0), ("M8", 10.2, 16.0)];

/// Metric hole sizes: name, clearance (normal), tap drill, counterbore
/// diameter and depth (socket head cap screw), countersink diameter.
pub const HOLE_SIZES: [(&str, f64, f64, f64, f64, f64); 11] = [
    ("M2", 2.4, 1.6, 4.4, 2.0, 4.4),
    ("M2.5", 2.9, 2.05, 5.5, 2.5, 5.5),
    ("M3", 3.4, 2.5, 6.5, 3.0, 6.3),
    ("M4", 4.5, 3.3, 8.0, 4.0, 9.4),
    ("M5", 5.5, 4.2, 10.0, 5.0, 10.4),
    ("M6", 6.6, 5.0, 11.0, 6.0, 12.6),
    ("M8", 9.0, 6.8, 15.0, 8.0, 17.3),
    ("M10", 11.0, 8.5, 18.0, 10.0, 20.0),
    ("M12", 13.5, 10.2, 20.0, 12.0, 24.0),
    ("M16", 17.5, 14.0, 26.0, 16.0, 32.0),
    ("M20", 22.0, 17.5, 33.0, 20.0, 40.0),
];

/// Inch hole sizes (ANSI Inch), in inches: name, threads an inch (UNC),
/// clearance (close, normal, loose), tap drill, counterbore diameter and depth
/// (socket head cap screw), countersink diameter (flat head screw, 82°).
#[allow(clippy::type_complexity)]
pub const HOLE_SIZES_INCH: [(&str, u32, [f64; 3], f64, f64, f64, f64); 14] = [
    ("#2", 56, [0.0890, 0.0960, 0.1100], 0.0700, 0.1875, 0.086, 0.172),
    ("#4", 40, [0.1160, 0.1285, 0.1440], 0.0890, 0.2188, 0.112, 0.225),
    ("#6", 32, [0.1440, 0.1495, 0.1660], 0.1065, 0.2812, 0.138, 0.279),
    ("#8", 32, [0.1695, 0.1770, 0.1910], 0.1360, 0.3125, 0.164, 0.332),
    ("#10", 24, [0.1960, 0.2010, 0.2210], 0.1495, 0.3750, 0.190, 0.385),
    ("1/4", 20, [0.2570, 0.2660, 0.2810], 0.2010, 0.4375, 0.250, 0.507),
    ("5/16", 18, [0.3230, 0.3320, 0.3440], 0.2570, 0.5312, 0.3125, 0.635),
    ("3/8", 16, [0.3860, 0.3970, 0.4060], 0.3125, 0.6250, 0.375, 0.762),
    ("7/16", 14, [0.4531, 0.4687, 0.5000], 0.3680, 0.7188, 0.4375, 0.812),
    ("1/2", 13, [0.5156, 0.5312, 0.5625], 0.4219, 0.8125, 0.500, 0.875),
    ("5/8", 11, [0.6406, 0.6562, 0.6875], 0.5312, 1.0000, 0.625, 1.125),
    ("3/4", 10, [0.7656, 0.7812, 0.8125], 0.6562, 1.1875, 0.750, 1.375),
    ("7/8", 9, [0.8906, 0.9062, 0.9375], 0.7656, 1.3750, 0.875, 1.625),
    ("1", 8, [1.0156, 1.0312, 1.0625], 0.8750, 1.6250, 1.000, 1.875),
];

/// The names of the hole sizes of a standard (ISO, or ANSI Inch).
pub fn hole_size_names(inch: bool) -> Vec<&'static str> {
    if inch { HOLE_SIZES_INCH.iter().map(|r| r.0).collect() } else { HOLE_SIZES.iter().map(|r| r.0).collect() }
}

fn forty_five() -> f64 {
    45.0
}

/// A plane as documents had it before each reference had its own relation:
/// it is made as it was then, so that sketches on it stay where they are.
pub fn old_plane(refs: &[GeoRef], rels: &[Option<crate::planes::PlaneRel>]) -> bool {
    rels.is_empty() && plane_through_ready(refs).is_ok()
}

/// Whether the picks are enough for a plane, and if not what is still wanted.
pub fn plane_through_ready(refs: &[GeoRef]) -> Result<(), &'static str> {
    let (mut points, mut edges, mut planes) = (0, 0, 0);
    for r in refs {
        match r {
            GeoRef::Point(_) => points += 1,
            GeoRef::Edge(_) => edges += 1,
            GeoRef::Plane(_) => planes += 1,
            _ => return Err("Not one of these."),
        }
    }
    match (points, edges, planes) {
        (3, 0, 0) | (1, 1, 0) | (0, 2, 0) | (1, 0, 1) | (0, 1, 1) => Ok(()),
        (p, e, q) if p + e + q == 0 => Err("Select three points, an edge and a point, two edges, a point and a plane, or an edge and a plane."),
        (_, _, q) if q > 1 => Err("Only one plane can be used."),
        _ if points > 3 || edges > 2 => Err("There are too many references."),
        _ => Err("Select one more reference."),
    }
}
