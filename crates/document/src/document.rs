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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EndCondition {
    Blind,
    ThroughAll,
    MidPlane,
    UpToSurface,
    UpToVertex,
}

/// Target of an Up To end condition.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum UpTo {
    Surface(PlaneRef),
    Vertex(EdgeRef, crate::sketch::EdgeSpot),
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
            EndCondition::UpToVertex => "Up To Vertex",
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
}

fn yes() -> bool {
    true
}

impl Default for ExtrudeParams {
    fn default() -> Self {
        Self { end: EndCondition::Blind, depth: 10.0, reverse: false, dir2: None, flip_side: false, merge: true, start_offset: 0.0, up_to: None, draft_deg: 0.0, draft_outward: false, thin: None }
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
}

impl Default for HoleParams {
    fn default() -> Self {
        Self { kind: HoleType::Simple, diameter: 6.6, depth: 10.0, through_all: true, cbore_diameter: 11.0, cbore_depth: 6.4, csk_diameter: 13.0, csk_angle_deg: 90.0, drill_tip: false }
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
    Revolve { sketch: FeatureId, cut: bool, angle_deg: f64, axis: Option<EntityId>, reverse: bool, mid_plane: bool },
    Fillet { radius: f64, edges: Vec<EdgeRef>, faces: Vec<FaceRef> },
    Chamfer { distance: f64, edges: Vec<EdgeRef>, faces: Vec<FaceRef> },
    Shell {
        thickness: f64,
        faces: Vec<FaceRef>,
        #[serde(default)]
        outward: bool,
    },
    Extra(crate::extra::Extra),
    /// Helix on the circle of a sketch, for sweeping along.
    Helix { sketch: FeatureId, pitch: f64, revolutions: f64, start_deg: f64, reverse: bool, clockwise: bool },
    /// A profile swept along a sketch or a helix.
    Sweep { profile: FeatureId, path: FeatureId, cut: bool },
    /// Solid through several profiles.
    Loft { sketches: Vec<FeatureId>, cut: bool, ruled: bool },
    /// Move bodies, or make `count` copies, each one step further.
    CopyBody { bodies: Vec<BodyMark>, copy: bool, count: u32, delta: DVec3, origin: DVec3, angles_deg: DVec3 },
    /// Cut bodies apart; `remove` lists the resulting bodies to discard.
    Split { tool: SplitTool, remove: Vec<usize> },
    Hole { sketch: FeatureId, params: HoleParams },
    Mirror { features: Vec<FeatureId>, plane: PlaneRef },
    LinearPattern { features: Vec<FeatureId>, dir: AxisRef, reverse: bool, spacing: f64, count: u32, dir2: Option<(AxisRef, bool, f64, u32)> },
    CircularPattern { features: Vec<FeatureId>, axis: AxisRef, reverse: bool, angle_deg: f64, count: u32, equal_spacing: bool },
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
            FeatureKind::Sweep { profile, path, .. } => vec![*profile, *path],
            FeatureKind::Loft { sketches, .. } => sketches.clone(),
            FeatureKind::Extra(e) => e.inputs(),
            _ => self.sketch_input().into_iter().collect(),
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
            FeatureKind::Extra(e) => matches!(e, Extra::Rib { .. } | Extra::Thread { .. } | Extra::SketchPattern { .. } | Extra::CurvePattern { .. } | Extra::FillPattern { .. }),
            _ => false,
        }
    }

    /// Features that produce or remove body material (patternable).
    pub fn is_tool_feature(&self) -> bool {
        matches!(self, FeatureKind::Extrude { .. } | FeatureKind::Revolve { .. } | FeatureKind::Hole { .. } | FeatureKind::Sweep { .. } | FeatureKind::Loft { .. } | FeatureKind::Extra(crate::extra::Extra::Rib { .. } | crate::extra::Extra::Thread { .. } | crate::extra::Extra::Wrap { .. } | crate::extra::Extra::SurfaceExtrude { .. } | crate::extra::Extra::Flex { .. } | crate::extra::Extra::LoftedBend { .. })) || matches!(self, FeatureKind::Extra(crate::extra::Extra::Surf(s)) if s.op.makes())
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
    pub fn new(name: &str) -> Self {
        Document { name: name.into(), features: vec![], next_id: 1, rollback: None, counters: HashMap::new(), color: default_color(), globals: vec![], links: vec![], suppress: vec![], material: None, hidden: vec![], body_names: vec![], shown: vec![], units: Default::default(), look: None, paints: vec![], decals: vec![], scene: None }
    }

    fn make_name(&mut self, base: &str) -> String {
        let c = self.counters.entry(base.to_string()).or_insert(0);
        *c += 1;
        format!("{base}{c}")
    }

    /// Insert a feature at the rollback position (or the end).
    pub fn add_feature(&mut self, kind: FeatureKind) -> FeatureId {
        let id = FeatureId(self.next_id);
        self.next_id += 1;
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

    /// Delete a feature and everything that depends on it.
    pub fn delete(&mut self, id: FeatureId) -> Vec<String> {
        let mut doomed = vec![id];
        // Consumed sketch goes with its feature, like SolidWorks offers.
        let mut i = 0;
        while i < doomed.len() {
            for s in self.get(doomed[i]).map(|f| f.kind.inputs()).unwrap_or_default() {
                if !doomed.contains(&s) {
                    doomed.push(s);
                }
            }
            i += 1;
        }
        loop {
            let before = doomed.len();
            for f in &self.features {
                if doomed.contains(&f.id) {
                    continue;
                }
                let depends = match &f.kind {
                    FeatureKind::Extrude { sketch, .. } | FeatureKind::Revolve { sketch, .. } | FeatureKind::Hole { sketch, .. } => doomed.contains(sketch),
                    FeatureKind::Split { tool: SplitTool::Sketch(s), .. } => doomed.contains(s),
                    FeatureKind::Extra(e) => e.depends().iter().any(|s| doomed.contains(s)),
                    FeatureKind::Helix { .. } | FeatureKind::Sweep { .. } | FeatureKind::Loft { .. } => f.kind.inputs().iter().any(|s| doomed.contains(s)),
                    FeatureKind::Split { tool: SplitTool::Plane(PlaneRef::Feature(p)), .. } => doomed.contains(p),
                    FeatureKind::Sketch { plane: PlaneRef::Feature(p), .. } | FeatureKind::RefPlane { base: PlaneRef::Feature(p), .. } => doomed.contains(p),
                    FeatureKind::Mirror { features, plane } => features.iter().all(|x| doomed.contains(x)) || matches!(plane, PlaneRef::Feature(p) if doomed.contains(p)),
                    FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. } => features.iter().all(|x| doomed.contains(x)),
                    _ => false,
                };
                if depends {
                    doomed.push(f.id);
                }
            }
            if doomed.len() == before {
                break;
            }
        }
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
        let rb = self.rollback;
        let mut removed_before_rb = 0;
        for (i, f) in self.features.iter().enumerate() {
            if doomed.contains(&f.id) && rb.is_some_and(|r| i < r) {
                removed_before_rb += 1;
            }
        }
        self.features.retain(|f| !doomed.contains(&f.id));
        if let Some(r) = &mut self.rollback {
            *r -= removed_before_rb;
            if *r >= self.features.len() {
                self.rollback = None;
            }
        }
        names
    }

    /// Number of features currently active (not rolled back).
    pub fn active_len(&self) -> usize {
        self.rollback.unwrap_or(self.features.len()).min(self.features.len())
    }

    pub fn to_json(&self) -> String {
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
