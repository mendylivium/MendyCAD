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
}

impl SurfOp {
    pub const ALL: [SurfOp; 17] = [SurfOp::Revolve, SurfOp::Sweep, SurfOp::Loft, SurfOp::Boundary, SurfOp::Fill, SurfOp::Planar, SurfOp::Offset, SurfOp::Ruled, SurfOp::Knit, SurfOp::Extend, SurfOp::Trim, SurfOp::Untrim, SurfOp::MidSurface, SurfOp::ReplaceFace, SurfOp::CutWith, SurfOp::ThickenCut, SurfOp::Freeform];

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
        }
    }

    /// Does it make a surface of its own, that can be repeated?
    pub fn makes(self) -> bool {
        matches!(self, SurfOp::Revolve | SurfOp::Sweep | SurfOp::Loft | SurfOp::Boundary | SurfOp::Fill | SurfOp::Planar | SurfOp::Offset | SurfOp::Ruled | SurfOp::MidSurface)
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
            SurfOp::Knit => &[(Pick::Surfaces, "Surfaces", "Click the surfaces to join")],
            SurfOp::Extend => &[(Pick::Edges, "Edges", "Click open edges of a surface")],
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
    /// Ruled: 0 normal, 1 tangent, 2 square to the plane.
    #[serde(default)]
    pub mode: u32,
    /// Fill: join it to the surfaces around.
    #[serde(default)]
    pub merge: bool,
    /// Freeform: where it is pushed, in percent of the face both ways, how
    /// far, and how widely (0: as far as the edges allow).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bumps: Vec<[f64; 4]>,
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
        Surf { op, sketches: vec![], sketches2: vec![], edges: vec![], faces: vec![], bodies: vec![], tools: vec![], plane: None, value, flip: false, option: matches!(op, SurfOp::Knit | SurfOp::Untrim), mode: 1, merge: false, bumps: if op == SurfOp::Freeform { vec![[50.0, 50.0, 5.0, 0.0]] } else { vec![] } }
    }

    /// The name of `value`, if it matters.
    pub fn value_name(&self) -> Option<&'static str> {
        match self.op {
            SurfOp::Revolve => Some("Angle"),
            SurfOp::Offset | SurfOp::Ruled | SurfOp::Extend => Some("Distance"),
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
            SurfOp::Extend => self.edges.is_empty(),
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
    SurfaceExtrude,
    DeleteFace,
    Stock,
    Imported,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Extra {
    Combine { target: Option<BodyMark>, tools: Vec<BodyMark>, op: CombineOp },
    /// Delete the bodies, or (keep) all the others.
    DeleteBody { bodies: Vec<BodyMark>, keep: bool },
    /// No bodies listed: all of them.
    Scale { bodies: Vec<BodyMark>, factor: f64, about_center: bool },
    Rib { sketch: FeatureId, thickness: f64, flip: bool },
    /// Cut thread starting at a circular edge.
    Thread { edge: Option<EdgeRef>, pitch: f64, length: f64, reverse: bool, left_hand: bool },
    /// Copies of features at the points of a sketch.
    SketchPattern { features: Vec<FeatureId>, sketch: FeatureId },
    /// Copies of features spaced along a sketch chain.
    CurvePattern { features: Vec<FeatureId>, sketch: FeatureId, count: f64 },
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
    Wrap { sketch: FeatureId, face: Option<FaceRef>, thickness: f64, deboss: bool },
    /// A pocket in the target, shaped by the bodies that `faces` belong to. The
    /// material goes round the part of them that is picked (keep), or the rest.
    Indent { target: Option<BodyMark>, faces: Vec<FaceRef>, keep: bool, cut: bool, thickness: f64, clearance: f64 },
    /// Solids from surface bodies. `both`: the thickness to either side.
    Thicken { bodies: Vec<BodyMark>, thickness: f64, reverse: bool, both: bool },
    /// Sheet metal: a plate from closed contours, or a bent strip along an open
    /// chain. `k` is the K-factor all its bends have.
    SheetBase { sketch: FeatureId, thickness: f64, radius: f64, k: f64, depth: f64, mid_plane: bool, reverse: bool },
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
    SurfaceExtrude { sketch: FeatureId, depth: f64, mid_plane: bool, reverse: bool, second: bool, depth2: f64 },
    Surf(Surf),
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
            ExtraKind::SurfaceExtrude => "Surface-Extrude",
            ExtraKind::DeleteFace => "Delete Face",
            ExtraKind::Stock => "Stock",
            ExtraKind::Imported => "Imported",
        }
    }

    /// An empty feature, ready to be filled in.
    pub fn draft(self) -> Extra {
        match self {
            ExtraKind::Combine => Extra::Combine { target: None, tools: vec![], op: CombineOp::Add },
            ExtraKind::DeleteBody => Extra::DeleteBody { bodies: vec![], keep: false },
            ExtraKind::Scale => Extra::Scale { bodies: vec![], factor: 1.05, about_center: true },
            ExtraKind::Rib => Extra::Rib { sketch: NONE, thickness: 5.0, flip: false },
            ExtraKind::Thread => Extra::Thread { edge: None, pitch: 1.5, length: 10.0, reverse: false, left_hand: false },
            ExtraKind::SketchPattern => Extra::SketchPattern { features: vec![], sketch: NONE },
            ExtraKind::CurvePattern => Extra::CurvePattern { features: vec![], sketch: NONE, count: 4.0 },
            ExtraKind::Axis => Extra::Axis { along: None, planes: [None, None] },
            ExtraKind::PlaneAngle => Extra::PlaneAngle { base: None, axis: None, angle_deg: 45.0 },
            ExtraKind::PlaneMid => Extra::PlaneMid { a: None, b: None },
            ExtraKind::PlaneNormal => Extra::PlaneNormal { curve: NONE, at_end: false, line: None },
            ExtraKind::Curve => Extra::Curve { points: vec![DVec3::ZERO, DVec3::new(20.0, 10.0, 0.0), DVec3::new(40.0, 0.0, 10.0)], closed: false },
            ExtraKind::FillPattern => Extra::FillPattern { face: None, sketch: NONE, features: vec![], create: true, shape: SeedShape::Circle, size: 5.0, sides: 6.0, through: true, depth: 5.0, reverse: false, layout: FillLayout::Perforation, spacing: 10.0, loop_spacing: 10.0, stagger_deg: 60.0, angle_deg: 0.0, margin: 0.0 },
            ExtraKind::Wrap => Extra::Wrap { sketch: NONE, face: None, thickness: 1.0, deboss: false },
            ExtraKind::Indent => Extra::Indent { target: None, faces: vec![], keep: true, cut: false, thickness: 2.0, clearance: 0.0 },
            ExtraKind::Thicken => Extra::Thicken { bodies: vec![], thickness: 2.0, reverse: false, both: false },
            ExtraKind::SheetBase => Extra::SheetBase { sketch: NONE, thickness: 2.0, radius: 2.0, k: 0.5, depth: 50.0, mid_plane: false, reverse: false },
            ExtraKind::EdgeFlange => Extra::EdgeFlange { edges: vec![], length: 20.0, angle_deg: 90.0, radius: None, place: FlangePlace::MaterialInside, start: 0.0, end: 0.0, reverse: false, miter: None, relief: true, corner: 0.0 },
            ExtraKind::MiterFlange => Extra::EdgeFlange { edges: vec![], length: 20.0, angle_deg: 90.0, radius: None, place: FlangePlace::MaterialInside, start: 0.0, end: 0.0, reverse: false, miter: Some(0.25), relief: true, corner: 0.0 },
            ExtraKind::Jog => Extra::Jog { sketch: NONE, offset: 10.0, angle_deg: 90.0, radius: None, reverse: false, other_side: false },
            ExtraKind::Form => Extra::Form { sketch: NONE, shape: FormShape::Louver, length: 40.0, width: 10.0, height: 5.0, angle_deg: 0.0, reverse: false, part: Default::default(), path: String::new() },
            ExtraKind::LoftedBend => Extra::LoftedBend { from: NONE, to: NONE, thickness: 1.0, radius: 1.0, k: 0.5, gap: 1.0, facets: 4.0, reverse: false },
            ExtraKind::SketchedBend => Extra::SketchedBend { sketch: NONE, angle_deg: 90.0, radius: None, reverse: false, other_side: false },
            ExtraKind::FlatPattern => Extra::FlatPattern {},
            ExtraKind::Surf(op) => Extra::Surf(Surf::new(op)),
            ExtraKind::Flex => Extra::Flex { bodies: vec![], kind: FlexKind::Bending, angle_deg: 45.0, factor: 0.2, distance: 10.0, axis: None, turn_deg: 0.0, trim1: 0.0, trim2: 0.0, shift: [0.0; 2], hold: FlexHold::Middle, reverse: false },
            ExtraKind::SurfaceExtrude => Extra::SurfaceExtrude { sketch: NONE, depth: 10.0, mid_plane: false, reverse: false, second: false, depth2: 10.0 },
            ExtraKind::DeleteFace => Extra::DeleteFace { faces: vec![], patch: true },
            ExtraKind::Imported => Extra::Imported { file: String::new(), data: Default::default() },
            ExtraKind::Stock => Extra::Stock { part: Default::default(), path: None, body: BodyMark { center: DVec3::ZERO, volume: 0.0, surface: false }, from: NONE },
            ExtraKind::TaperHelix => Extra::TaperHelix { sketch: NONE, pitch: 5.0, revolutions: 5.0, taper_deg: 10.0, spiral: false, clockwise: true, reverse: false },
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
            Extra::EdgeFlange { miter: Some(_), .. } => ExtraKind::MiterFlange,
            Extra::EdgeFlange { .. } => ExtraKind::EdgeFlange,
            Extra::Jog { .. } => ExtraKind::Jog,
            Extra::Form { .. } => ExtraKind::Form,
            Extra::LoftedBend { .. } => ExtraKind::LoftedBend,
            Extra::SketchedBend { .. } => ExtraKind::SketchedBend,
            Extra::FlatPattern {} => ExtraKind::FlatPattern,
            Extra::Surf(s) => ExtraKind::Surf(s.op),
            Extra::Flex { .. } => ExtraKind::Flex,
            Extra::SurfaceExtrude { .. } => ExtraKind::SurfaceExtrude,
            Extra::DeleteFace { .. } => ExtraKind::DeleteFace,
            Extra::Stock { .. } => ExtraKind::Stock,
            Extra::Imported { .. } => ExtraKind::Imported,
        }
    }

    pub fn base_name(&self) -> &'static str {
        match self {
            Extra::DeleteBody { .. } => "Body-Delete/Keep",
            Extra::SketchPattern { .. } => "Sketch-Pattern",
            Extra::SheetBase { .. } => "Base-Flange",
            Extra::EdgeFlange { angle_deg, .. } if *angle_deg >= 179.0 => "Hem",
            Extra::EdgeFlange { miter: Some(_), .. } => "Miter-Flange",
            Extra::EdgeFlange { .. } => "Edge-Flange",
            Extra::Form { shape: FormShape::Dimple, .. } => "Dimple",
            Extra::Form { shape: FormShape::Bead, .. } => "Bead",
            Extra::Form { shape: FormShape::Own, .. } => "Form",
            Extra::Form { .. } => "Louver",
            Extra::CurvePattern { .. } => "CrvPattern",
            Extra::PlaneAngle { .. } | Extra::PlaneMid { .. } | Extra::PlaneNormal { .. } => "Plane",
            Extra::Curve { .. } => "Curve",
            Extra::DeleteFace { .. } => "DeleteFace",
            Extra::TaperHelix { .. } => "Helix/Spiral",
            other => other.kind().label(),
        }
    }

    /// Sketches shown under the feature in the tree.
    pub fn inputs(&self) -> Vec<FeatureId> {
        match self {
            Extra::Rib { sketch, .. } | Extra::SketchPattern { sketch, .. } | Extra::CurvePattern { sketch, .. } | Extra::TaperHelix { sketch, .. } | Extra::FillPattern { sketch, .. } | Extra::Wrap { sketch, .. } | Extra::SurfaceExtrude { sketch, .. } | Extra::SheetBase { sketch, .. } | Extra::SketchedBend { sketch, .. } | Extra::Jog { sketch, .. } | Extra::Form { sketch, .. } if *sketch != NONE => vec![*sketch],
            Extra::Surf(s) => s.sketches.iter().chain(&s.sketches2).copied().collect(),
            Extra::LoftedBend { from, to, .. } => [*from, *to].into_iter().filter(|s| *s != NONE).collect(),
            _ => vec![],
        }
    }

    /// Everything that must exist for this feature to make sense.
    pub fn depends(&self) -> Vec<FeatureId> {
        let mut out = self.inputs();
        let mut plane = |p: &Option<PlaneRef>| {
            if let Some(PlaneRef::Feature(id)) = p {
                out.push(*id);
            }
        };
        match self {
            Extra::Axis { planes, .. } => planes.iter().for_each(&mut plane),
            Extra::Surf(s) => plane(&s.plane),
            Extra::PlaneAngle { base, .. } => plane(base),
            Extra::PlaneMid { a, b } => {
                plane(a);
                plane(b);
            }
            Extra::PlaneNormal { curve, .. } => out.push(*curve),
            _ => {}
        }
        if let Extra::Axis { along: Some(AxisRef::Feature(id) | AxisRef::Sketch(id, _)), .. } | Extra::PlaneAngle { axis: Some(AxisRef::Feature(id) | AxisRef::Sketch(id, _)), .. } | Extra::Flex { axis: Some(AxisRef::Feature(id) | AxisRef::Sketch(id, _)), .. } = self {
            out.push(*id);
        }
        out
    }

    pub fn features_mut(&mut self) -> Option<&mut Vec<FeatureId>> {
        match self {
            Extra::SketchPattern { features, .. } | Extra::CurvePattern { features, .. } | Extra::FillPattern { features, .. } => Some(features),
            _ => None,
        }
    }

    pub fn is_plane(&self) -> bool {
        matches!(self, Extra::PlaneAngle { .. } | Extra::PlaneMid { .. } | Extra::PlaneNormal { .. })
    }

    pub fn is_curve(&self) -> bool {
        matches!(self, Extra::Curve { .. } | Extra::TaperHelix { .. })
    }

    /// Values equations can drive, with their names.
    pub fn numbers(&mut self) -> Vec<(&'static str, &mut f64)> {
        match self {
            Extra::Scale { factor, .. } => vec![("Factor", factor)],
            Extra::Surf(s) => s.value_name().map(|n| (n, &mut s.value)).into_iter().collect(),
            Extra::Flex { angle_deg, factor, distance, turn_deg, trim1, trim2, .. } => vec![("Angle", angle_deg), ("Factor", factor), ("Distance", distance), ("Rotation", turn_deg), ("Trim 1", trim1), ("Trim 2", trim2)],
            Extra::Rib { thickness, .. } => vec![("Thickness", thickness)],
            Extra::Thread { pitch, length, .. } => vec![("Pitch", pitch), ("Length", length)],
            Extra::CurvePattern { count, .. } => vec![("Instances", count)],
            Extra::PlaneAngle { angle_deg, .. } => vec![("Angle", angle_deg)],
            Extra::TaperHelix { pitch, revolutions, taper_deg, .. } => vec![("Pitch", pitch), ("Revolutions", revolutions), ("Taper", taper_deg)],
            Extra::FillPattern { size, sides, depth, spacing, loop_spacing, stagger_deg, angle_deg, margin, .. } => vec![("Size", size), ("Sides", sides), ("Depth", depth), ("Spacing", spacing), ("Loop Spacing", loop_spacing), ("Stagger Angle", stagger_deg), ("Angle", angle_deg), ("Margins", margin)],
            Extra::Wrap { thickness, .. } => vec![("Thickness", thickness)],
            Extra::Thicken { thickness, .. } => vec![("Thickness", thickness)],
            Extra::SheetBase { thickness, radius, k, depth, .. } => vec![("Thickness", thickness), ("Bend Radius", radius), ("K-Factor", k), ("Depth", depth)],
            Extra::EdgeFlange { length, angle_deg, start, end, .. } => vec![("Length", length), ("Angle", angle_deg), ("Start Offset", start), ("End Offset", end)],
            Extra::SketchedBend { angle_deg, .. } => vec![("Angle", angle_deg)],
            Extra::Jog { offset, angle_deg, .. } => vec![("Offset", offset), ("Angle", angle_deg)],
            Extra::Form { length, width, height, .. } => vec![("Length", length), ("Width", width), ("Height", height)],
            Extra::LoftedBend { thickness, radius, gap, .. } => vec![("Thickness", thickness), ("Bend Radius", radius), ("Gap", gap)],
            Extra::Indent { thickness, clearance, .. } => vec![("Thickness", thickness), ("Clearance", clearance)],
            Extra::SurfaceExtrude { depth, depth2, .. } => vec![("Depth", depth), ("Depth 2", depth2)],
            _ => vec![],
        }
    }

    /// All of them, with numbers that never change: those above, then what is
    /// only there when it is switched on.
    pub fn all_numbers(&mut self) -> Vec<(usize, &'static str, &mut f64)> {
        let more = match self {
            Extra::EdgeFlange { .. } | Extra::SketchedBend { .. } | Extra::Jog { .. } | Extra::Form { .. } | Extra::LoftedBend { .. } | Extra::Flex { .. } => true,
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
            Extra::SketchedBend { angle_deg, radius, .. } => {
                out.push((1, "Angle", angle_deg));
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
            }
            Extra::Jog { offset, angle_deg, radius, .. } => {
                out.extend([(1, "Offset", offset), (2, "Angle", angle_deg)]);
                out.extend(radius.as_mut().map(|r| (21, "Bend Radius", r)));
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
            Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } | Extra::Thicken { bodies, .. } | Extra::Flex { bodies, .. } => bodies.clone(),
            Extra::Surf(s) => s.bodies.iter().chain(&s.tools).copied().collect(),
            Extra::Indent { target, .. } => target.iter().copied().collect(),
            _ => vec![],
        }
    }

    pub fn edges(&self) -> Vec<EdgeRef> {
        match self {
            Extra::Thread { edge, .. } => edge.iter().copied().collect(),
            Extra::EdgeFlange { edges, .. } => edges.clone(),
            Extra::Surf(s) => s.edges.clone(),
            Extra::Axis { along: Some(AxisRef::Edge(e)), .. } | Extra::PlaneAngle { axis: Some(AxisRef::Edge(e)), .. } | Extra::Flex { axis: Some(AxisRef::Edge(e)), .. } => vec![*e],
            _ => vec![],
        }
    }

    pub fn faces(&self) -> Vec<crate::document::FaceRef> {
        match self {
            Extra::DeleteFace { faces, .. } | Extra::Indent { faces, .. } => return faces.clone(),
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
            Extra::Surf(s) => s.unfinished(),
            Extra::Rib { sketch, .. } | Extra::TaperHelix { sketch, .. } => *sketch == NONE,
            Extra::Thread { edge, .. } => edge.is_none(),
            Extra::SketchPattern { features, sketch } | Extra::CurvePattern { features, sketch, .. } => features.is_empty() || *sketch == NONE,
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
            Extra::Stock { .. } | Extra::Imported { .. } | Extra::FlatPattern {} => false,
        }
    }
}

/// Materials for mass and appearance: name, density (kg/m³), color.
pub const MATERIALS: [(&str, f64, [f32; 3]); 14] = [
    ("Plain Carbon Steel", 7800.0, [0.62, 0.64, 0.67]),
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
