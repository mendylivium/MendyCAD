//! Assemblies: components (placed parts), the mates between them, and
//! component patterns.

use std::sync::Arc;

use glam::{DMat3, DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, EdgeRef, FaceRef, FeatureId, StdAxis, StdPlane};
use crate::sketch::EdgeSpot;

pub const EXT: &str = crate::files::ASSEMBLY;

/// Where a component is: turned, then moved.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pose {
    pub t: DVec3,
    pub q: DQuat,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { t: DVec3::ZERO, q: DQuat::IDENTITY }
    }
}

impl Pose {
    pub fn point(&self, p: DVec3) -> DVec3 {
        self.q * p + self.t
    }
    pub fn dir(&self, v: DVec3) -> DVec3 {
        self.q * v
    }
    /// From the space of the assembly into that of the component.
    pub fn back(&self, p: DVec3) -> DVec3 {
        self.q.conjugate() * (p - self.t)
    }
    /// This pose as seen from another one.
    pub fn within(&self, o: &Pose) -> Pose {
        Pose { t: o.back(self.t), q: (o.q.conjugate() * self.q).normalize() }
    }
    /// What `o`, given in the space of this pose, is in the space around it.
    pub fn then(&self, o: &Pose) -> Pose {
        Pose { t: self.point(o.t), q: (self.q * o.q).normalize() }
    }
    /// The pose that a part mirrored about its own plane x = 0 has, where
    /// this one is the pose of the part, in a space that is mirrored as well.
    pub fn flipped(&self) -> Pose {
        Pose { t: DVec3::new(-self.t.x, self.t.y, self.t.z), q: DQuat::from_xyzw(self.q.x, -self.q.y, -self.q.z, self.q.w) }
    }
    /// From the space around into that of this pose.
    pub fn inverse(&self) -> Pose {
        Pose::default().within(self)
    }
    /// Turned by `turn` about a place, then moved.
    pub fn moved(&self, about: DVec3, turn: DQuat, shift: DVec3) -> Pose {
        Pose { t: about + turn * (self.t - about) + shift, q: (turn * self.q).normalize() }
    }
}

/// What a mate holds on to, in the space of its component.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Geo {
    Plane(StdPlane),
    Origin,
    Face(FaceRef),
    Edge(EdgeRef),
    Vertex(EdgeRef, EdgeSpot),
    /// A coordinate system of the part, by its feature.
    System(crate::FeatureId),
    /// A line, circle or arc of a sketch of the assembly itself.
    SketchLine(crate::FeatureId, crate::sketch::EntityId),
    /// A point of one: an end, a center, or a point drawn by itself.
    SketchPoint(crate::FeatureId, crate::sketch::PointId),
}

impl Geo {
    /// The sketch of the assembly it is in.
    pub fn sketch(&self) -> Option<crate::FeatureId> {
        match self {
            Geo::SketchLine(f, _) | Geo::SketchPoint(f, _) => Some(*f),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct MateRef {
    /// None: the assembly itself.
    pub comp: Option<u32>,
    pub geo: Geo,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum MateKind {
    Coincident,
    Parallel,
    Perpendicular,
    Tangent,
    Concentric,
    Lock,
    Distance,
    Angle,
    Width,
    Gear,
    Cam,
    /// Turning the one moves the other along the axis: a lead screw.
    Screw,
    /// Turning the pinion moves the rack along its edge.
    RackPinion,
    /// Concentric and coincident at once: a door hinge.
    Hinge,
    /// A pin in a slot: between its two sides, free along it.
    Slot,
}

impl MateKind {
    pub const ALL: [MateKind; 8] = [MateKind::Coincident, MateKind::Parallel, MateKind::Perpendicular, MateKind::Tangent, MateKind::Concentric, MateKind::Lock, MateKind::Distance, MateKind::Angle];

    pub const ADVANCED: [MateKind; 7] = [MateKind::Width, MateKind::Hinge, MateKind::Slot, MateKind::Gear, MateKind::RackPinion, MateKind::Screw, MateKind::Cam];

    /// Chosen by picking two references of each component (Slot: two sides
    /// of the slot, then the pin), rather than one.
    pub fn takes_more(self) -> bool {
        matches!(self, MateKind::Width | MateKind::Hinge | MateKind::Slot)
    }

    pub fn label(self) -> &'static str {
        match self {
            MateKind::Coincident => "Coincident",
            MateKind::Parallel => "Parallel",
            MateKind::Perpendicular => "Perpendicular",
            MateKind::Tangent => "Tangent",
            MateKind::Concentric => "Concentric",
            MateKind::Lock => "Lock",
            MateKind::Distance => "Distance",
            MateKind::Angle => "Angle",
            MateKind::Width => "Width",
            MateKind::Gear => "Gear",
            MateKind::Cam => "Cam",
            MateKind::Screw => "Screw",
            MateKind::RackPinion => "Rack Pinion",
            MateKind::Hinge => "Hinge",
            MateKind::Slot => "Slot",
        }
    }

    pub fn has_value(self) -> bool {
        matches!(self, MateKind::Distance | MateKind::Angle)
    }
}

/// Two concentric mates between the same two components whose holes are not
/// quite as far apart on the one as on the other: where the difference goes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Misalign {
    /// Half to each.
    Symmetric,
    /// This mate is exact; the linked one takes it all.
    AlignThis,
    /// The linked mate is exact; this one takes it all.
    AlignLinked,
}

impl Misalign {
    pub const ALL: [Misalign; 3] = [Misalign::Symmetric, Misalign::AlignThis, Misalign::AlignLinked];

    pub fn label(self) -> &'static str {
        match self {
            Misalign::Symmetric => "Symmetric",
            Misalign::AlignThis => "Align this mate",
            Misalign::AlignLinked => "Align linked mate",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Misaligned {
    /// The other concentric mate, which then holds through this one.
    pub linked: u32,
    pub how: Misalign,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Mate {
    pub id: u32,
    pub name: String,
    pub kind: MateKind,
    pub a: MateRef,
    pub b: MateRef,
    /// The normals or axes point the same way.
    pub align: bool,
    /// Distance and Tangent: the other side.
    pub flip: bool,
    /// Millimetres or degrees.
    pub value: f64,
    /// Any value from the first to the second.
    #[serde(default)]
    pub limit: Option<(f64, f64)>,
    /// Angle: measured one way round this axis (in the space of the first
    /// component), all the way to 360 degrees: counterclockwise seen with the
    /// axis pointing at the eye, or with `flip` clockwise. None: whichever
    /// way is shorter, up to 180 degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<DVec3>,
    /// Lock: the second component as seen from the first. Concentric with
    /// Lock rotation: the same, of which only the turn about the axis holds.
    /// Coincident of two coordinate systems with Align axes: likewise.
    #[serde(default)]
    pub held: Option<Pose>,
    /// Width: the second face of either component.
    #[serde(default)]
    pub more: Option<(MateRef, MateRef)>,
    /// Gear: teeth (or diameters) of the first and the second one.
    #[serde(default = "one_to_one")]
    pub teeth: (f64, f64),
    #[serde(default)]
    pub suppressed: bool,
    /// Concentric: holes slightly out of line with those of another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub misaligned: Option<Misaligned>,
}

fn one_to_one() -> (f64, f64) {
    (1.0, 1.0)
}

impl Mate {
    pub fn refs(&self) -> Vec<MateRef> {
        let mut v = vec![self.a, self.b];
        v.extend(self.more.iter().flat_map(|m| [m.0, m.1]));
        v
    }
}

/// A part used by the assembly, once for all its components.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: u32,
    /// None: the part lives in the assembly only (a virtual component).
    pub path: Option<String>,
    #[serde(with = "shared")]
    pub doc: Arc<Document>,
    /// A subassembly. `doc` is then empty but for its name.
    #[serde(default, with = "nested", skip_serializing_if = "Option::is_none")]
    pub sub: Option<Arc<Assembly>>,
    /// The opposite-hand version of another part.
    #[serde(default)]
    pub mirror_of: Option<u32>,
    /// The opposite-hand version of another part, with the link to it
    /// broken: built from its own features, it stays as it is when that
    /// part changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_from: Option<u32>,
    /// A standard piece of hardware (a screw, nut, bearing...), made from
    /// this description; it lives in the assembly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware: Option<crate::hardware::Spec>,
    /// The configuration of the part that is used; None: its active one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    /// Custom properties it has here, in front of those of its file: the
    /// part number of a valve of the library in this plant. Components of
    /// the same file with other properties are parts of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<crate::config::Prop>,
    /// Changed since it was read from or written to its file.
    #[serde(skip)]
    pub dirty: bool,
}

impl Slot {
    /// A custom property of the part, as it is here.
    pub fn prop(&self, name: &str) -> Option<String> {
        let n = name.trim();
        let here = self.props.iter().find(|p| p.name.trim().eq_ignore_ascii_case(n)).map(|p| p.value.trim().to_string());
        here.filter(|v| !v.is_empty()).or_else(|| self.doc.prop(n))
    }
}

mod nested {
    use super::*;
    pub fn serialize<S: serde::Serializer>(a: &Option<Arc<Assembly>>, s: S) -> Result<S::Ok, S::Error> {
        a.as_deref().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Arc<Assembly>>, D::Error> {
        Ok(Option::<Assembly>::deserialize(d)?.map(Arc::new))
    }
}

/// A copy of the part is kept in the file of the assembly.
mod maybe {
    use super::*;
    pub fn serialize<S: serde::Serializer>(d: &Option<Arc<Document>>, s: S) -> Result<S::Ok, S::Error> {
        d.as_deref().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Arc<Document>>, D::Error> {
        Ok(Option::<Document>::deserialize(d)?.map(Arc::new))
    }
}

pub(crate) mod shared {
    use super::*;
    pub fn serialize<S: serde::Serializer>(d: &Arc<Document>, s: S) -> Result<S::Ok, S::Error> {
        (**d).serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<Document>, D::Error> {
        let mut doc = Document::deserialize(d)?;
        doc.solve_sketches();
        Ok(Arc::new(doc))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Component {
    pub id: u32,
    pub part: u32,
    /// The number in "Bracket<2>".
    pub number: u32,
    pub pose: Pose,
    pub fixed: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub suppressed: bool,
    /// Made by a pattern from the component `seed`, as its n-th instance.
    #[serde(default)]
    pub made_by: Option<Instance>,
    /// A subassembly whose own components can move here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flexible: bool,
    /// Where those are, in its space. One inside of another flexible one has
    /// the id of that in the lower 16 bits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flex: Vec<(u64, Pose)>,
    /// Change Transparency: seen through, to see what is inside it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transparent: bool,
    /// An appearance of this component alone, over those of its part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Box<crate::looks::Appearance>>,
    /// A name given in the tree, shown instead of its file's ("Name<1>").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The named group it is in ("Sector 1"): shown, hidden, listed and
    /// drawn together, wherever its components come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Made by a plugin, which knows it by a tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<PluginTag>,
    /// The ports of this one, where they are not those of its part: what is
    /// connected already is not open any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ports: Option<Vec<crate::plugin::Port>>,
}

/// "Sector 2" comes before "Sector 10".
pub fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![];
    let mut rest = name;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let word = rest[digits..].find(|c: char| c.is_ascii_digit()).map_or(rest.len(), |i| i + digits);
        out.push((rest[..digits].parse().unwrap_or(0), rest[digits..word].to_lowercase()));
        rest = &rest[word..];
    }
    out
}

/// How a plugin finds a component it made again, to replace or remove it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PluginTag {
    pub plugin: String,
    pub tag: String,
    /// A fingerprint of the steps its part was made with: the same steps
    /// need not be made again.
    pub recipe: u64,
    /// The plugin feature (`Assembly::plugin_features`) it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<u32>,
    /// The color the plugin gave it. The user's own stays when this is the
    /// same as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Instance {
    pub pattern: u32,
    pub seed: u32,
    pub n: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Along {
    Std(StdAxis),
    Ref(MateRef),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pattern {
    pub id: u32,
    pub name: String,
    pub circular: bool,
    pub along: Along,
    pub reverse: bool,
    /// Distance, or the angle between neighbours.
    pub step: f64,
    /// Including the original.
    pub count: u32,
    pub seeds: Vec<u32>,
    /// Mirror Components, instead of a pattern.
    #[serde(default)]
    pub mirror: Option<Mirror>,
    /// The copies follow something else than `along`: a pattern or sketch
    /// of a part, a curve, a chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driven: Option<Driven>,
}

/// What places the copies of the component patterns that follow something
/// else than a direction and a step.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Driven {
    /// Pattern Driven: a copy where each copy of a linear or circular
    /// pattern of the part of component `comp` is.
    Feature { comp: u32, feature: FeatureId },
    /// Sketch Driven: a copy at each point of a sketch of the part of
    /// `comp`; what goes there is the seed's origin, or else the middle of
    /// its box.
    Sketch { comp: u32, sketch: FeatureId, origin: bool },
    /// Curve Driven: `count` along the path, `step` apart (spread over the
    /// whole of it when `equal`), turned as the curve turns when `turn`.
    Curve { path: PathRef, equal: bool, turn: bool },
    /// Chain: links along the path, each the pitch (`step`) from the one
    /// before, their pins on it; as many as go round when `fill`. `pins`:
    /// the two pins of the seed link (round faces or edges), which give
    /// the pitch and where the link sits; else its origin and `step`.
    Chain {
        path: PathRef,
        fill: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pins: Option<[MateRef; 2]>,
    },
}

/// The path of a Curve Driven or Chain pattern.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PathRef {
    /// Edges of components, end to end.
    Edges(Vec<MateRef>),
    /// The curves of a sketch of the part of a component.
    Sketch { comp: u32, sketch: FeatureId },
}

impl PathRef {
    pub fn comps(&self) -> Vec<u32> {
        match self {
            PathRef::Edges(v) => v.iter().filter_map(|r| r.comp).collect(),
            PathRef::Sketch { comp, .. } => vec![*comp],
        }
    }
}

impl Driven {
    /// The components it follows.
    pub fn comps(&self) -> Vec<u32> {
        match self {
            Driven::Feature { comp, .. } | Driven::Sketch { comp, .. } => vec![*comp],
            Driven::Curve { path, .. } | Driven::Chain { path, .. } => path.comps(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Mirror {
    pub plane: MateRef,
    /// Make opposite-hand parts. Otherwise the parts are symmetric, about a
    /// plane across their own axis `across`.
    pub hand: bool,
    pub across: StdAxis,
    /// The files the opposite-hand parts are saved in.
    #[serde(default, skip_serializing_if = "HandFiles::is_default")]
    pub files: HandFiles,
}

/// Where the opposite-hand versions of parts go: files named as their parts
/// with a prefix or a suffix, beside them or in a folder there.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HandFiles {
    /// Add the text after the name, not before it.
    pub suffix: bool,
    pub text: String,
    /// Place files in new folder: its name, beside the parts.
    pub folder: Option<String>,
    /// Break link to original part: the new part is one of its own, which
    /// no longer changes with the part it was made from.
    pub break_link: bool,
}

impl Default for HandFiles {
    fn default() -> Self {
        HandFiles { suffix: false, text: "Mirror".into(), folder: None, break_link: false }
    }
}

impl HandFiles {
    pub fn is_default(&self) -> bool {
        *self == HandFiles::default()
    }
    /// The name of the opposite hand of a part named `name`.
    pub fn name(&self, name: &str) -> String {
        if self.suffix { format!("{name}{}", self.text) } else { format!("{}{name}", self.text) }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Assembly {
    pub name: String,
    pub parts: Vec<Slot>,
    pub comps: Vec<Component>,
    pub mates: Vec<Mate>,
    pub patterns: Vec<Pattern>,
    pub next_id: u32,
    /// How many mates of each kind were made, for their names.
    pub counters: std::collections::BTreeMap<String, u32>,
    #[serde(default)]
    pub units: crate::units::Units,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<crate::looks::Scene>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub studies: Vec<crate::motion::Study>,
    /// Studies of what it bears.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub simulations: Vec<crate::simulation::Study>,
    /// Views saved by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<crate::document::NamedView>,
    /// While some components are isolated: those hidden before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolated: Option<Vec<u32>>,
    /// What plugins keep in it, by plugin. Nothing to the model.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub plugin_data: std::collections::BTreeMap<String, serde_json::Value>,
    /// Features plugins made: the components tagged with each belong to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_features: Vec<crate::plugin::PluginFeature>,
    /// Its own sketches, which lay out where components go, and the planes
    /// they lie on: a document without bodies.
    #[serde(default, with = "maybe", skip_serializing_if = "Option::is_none")]
    pub sketches: Option<Arc<Document>>,
}

impl Assembly {
    pub fn new(name: &str) -> Assembly {
        Assembly { name: name.into(), parts: vec![], comps: vec![], mates: vec![], patterns: vec![], next_id: 1, counters: Default::default(), units: Default::default(), scene: None, studies: vec![], simulations: vec![], views: vec![], isolated: None, plugin_data: Default::default(), plugin_features: vec![], sketches: None }
    }

    pub fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn new_name(&mut self, base: &str) -> String {
        let n = self.counters.entry(base.to_string()).or_insert(0);
        *n += 1;
        format!("{base}{n}")
    }

    /// Puts `doc` in the place of its sketches. Planes that no sketch lies on
    /// any more go, and mates to sketches that are gone.
    pub fn set_sketches(&mut self, mut doc: Document) {
        let held: Vec<FeatureId> = doc.features.iter().flat_map(|f| f.kind.depends()).collect();
        doc.features.retain(|f| !f.kind.is_plane() || held.contains(&f.id));
        let there = |r: &MateRef| r.geo.sketch().is_none_or(|f| doc.sketch(f).is_some());
        self.mates.retain(|m| m.refs().iter().all(|r| there(r)));
        self.sketches = (!doc.features.is_empty()).then(|| Arc::new(doc));
    }

    /// Deletes some of its sketches.
    pub fn delete_sketches(&mut self, ids: &[FeatureId]) {
        let Some(mut doc) = self.sketches.as_deref().cloned() else { return };
        doc.features.retain(|f| !ids.contains(&f.id));
        self.set_sketches(doc);
    }

    pub fn comp(&self, id: u32) -> Option<&Component> {
        self.comps.iter().find(|c| c.id == id)
    }

    pub fn comp_mut(&mut self, id: u32) -> Option<&mut Component> {
        self.comps.iter_mut().find(|c| c.id == id)
    }

    pub fn slot(&self, id: u32) -> Option<&Slot> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn slot_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    /// "Bracket<2>"
    pub fn comp_name(&self, id: u32) -> String {
        let Some(c) = self.comp(id) else { return "?".into() };
        let base = c.name.as_deref().or_else(|| self.slot(c.part).map(|s| s.doc.name.as_str())).unwrap_or("?");
        format!("{base}<{}>", c.number)
    }

    pub fn add_part(&mut self, doc: Document, path: Option<String>) -> u32 {
        let config = (!doc.configs.is_empty()).then(|| doc.config_name().to_string());
        if let Some(s) = self.parts.iter().find(|s| path.is_some() && s.path == path && s.config == config && s.props.is_empty()) {
            return s.id;
        }
        let id = self.new_id();
        self.parts.push(Slot { id, path, doc: Arc::new(doc), sub: None, mirror_of: None, made_from: None, hardware: None, config, props: vec![], dirty: false });
        id
    }

    /// Use another configuration of its part for a component: a part of the
    /// assembly of its own, shared with others in that configuration.
    pub fn set_config(&mut self, comp: u32, name: &str) -> Result<(), String> {
        let old = self.comp(comp).ok_or("There is no such component.")?.part;
        let slot = self.slot(old).ok_or("The component has no part.")?;
        if slot.sub.is_some() || slot.hardware.is_some() {
            return Err("Only parts have configurations here.".into());
        }
        if slot.doc.config_name().eq_ignore_ascii_case(name.trim()) && (slot.config.is_some() || slot.doc.configs.is_empty()) {
            return Ok(());
        }
        let doc = slot.doc.in_config(name)?;
        let config = Some(doc.config_name().to_string());
        let (path, mirror, props) = (slot.path.clone(), slot.mirror_of, slot.props.clone());
        let id = match self.parts.iter().find(|s| s.path.is_some() && s.path == path && s.config == config && s.mirror_of == mirror && s.props == props) {
            Some(s) => s.id,
            None => {
                let id = self.new_id();
                self.parts.push(Slot { id, path, doc: Arc::new(doc), sub: None, mirror_of: mirror, made_from: None, hardware: None, config, props, dirty: false });
                id
            }
        };
        if let Some(c) = self.comps.iter_mut().find(|c| c.id == comp) {
            c.part = id;
        }
        // A part no component uses any more goes.
        if !self.comps.iter().any(|c| c.part == old) && !self.parts.iter().any(|s| s.mirror_of == Some(old)) {
            self.parts.retain(|s| s.id != old);
        }
        Ok(())
    }

    /// Custom properties for the part of a component from a file, in front of
    /// those in the file, which stays as it is. Others of the same file keep
    /// theirs; those with the same ones share a part.
    pub fn set_props(&mut self, comp: u32, props: Vec<crate::config::Prop>) {
        let Some(old) = self.comp(comp).and_then(|c| self.slot(c.part)) else { return };
        if old.props == props {
            return;
        }
        let same = self.parts.iter().find(|s| old.path.is_some() && s.path == old.path && s.config == old.config && s.mirror_of == old.mirror_of && s.props == props).map(|s| s.id);
        let part = old.id;
        let shared = self.comps.iter().any(|c| c.part == part && c.id != comp) || self.parts.iter().any(|s| s.mirror_of == Some(part) || s.made_from == Some(part));
        let to = match same {
            Some(id) => id,
            None if !shared => {
                if let Some(s) = self.slot_mut(part) {
                    s.props = props;
                }
                return;
            }
            None => {
                let new = Slot { props, ..old.clone() };
                let id = self.new_id();
                self.parts.push(Slot { id, ..new });
                id
            }
        };
        if let Some(c) = self.comps.iter_mut().find(|c| c.id == comp) {
            c.part = to;
        }
        self.drop_unused();
    }

    /// The part for a piece of hardware: the one there is, or a new one.
    pub fn hardware_part(&mut self, spec: &crate::hardware::Spec) -> Result<u32, String> {
        if let Some(s) = self.parts.iter().find(|s| s.hardware.as_ref() == Some(spec)) {
            return Ok(s.id);
        }
        let mut doc = spec.document()?;
        doc.units = self.units;
        let id = self.add_part(doc, None);
        if let Some(s) = self.slot_mut(id) {
            s.hardware = Some(spec.clone());
        }
        Ok(id)
    }

    pub fn add_sub(&mut self, sub: Assembly, path: Option<String>) -> u32 {
        let id = self.add_part(Document::new(&sub.name), path);
        if let Some(s) = self.slot_mut(id) {
            s.sub.get_or_insert_with(|| Arc::new(sub));
        }
        id
    }

    /// The part that is drawn in this slot, and whether mirrored.
    pub fn source(&self, part: u32) -> Option<(&Slot, bool)> {
        let s = self.slot(part)?;
        match s.mirror_of {
            Some(o) => Some((self.slot(o)?, true)),
            None => Some((s, false)),
        }
    }

    /// Break link to original part, for an opposite-hand part: it is built
    /// from `doc` from now on (in the file `path`, if any).
    pub fn unlink_hand(&mut self, part: u32, doc: Document, path: Option<String>) -> bool {
        let Some(s) = self.slot_mut(part) else { return false };
        let Some(o) = s.mirror_of.take() else { return false };
        s.made_from = Some(o);
        s.dirty = path.is_none();
        s.doc = Arc::new(doc);
        s.path = path;
        true
    }

    fn opposite(&mut self, part: u32, files: &HandFiles) -> u32 {
        // Opposite of the opposite: the part itself.
        if let Some(o) = self.slot(part).and_then(|s| s.mirror_of.or(s.made_from)).filter(|o| self.slot(*o).is_some()) {
            return o;
        }
        if let Some(s) = self.parts.iter().find(|s| s.mirror_of == Some(part) || s.made_from == Some(part)) {
            return s.id;
        }
        let name = files.name(self.slot(part).map_or("", |s| s.doc.name.as_str()));
        let id = self.add_part(Document::new(&name), None);
        if let Some(s) = self.slot_mut(id) {
            s.mirror_of = Some(part);
        }
        id
    }

    /// Is an assembly with this file in here, at any depth?
    pub fn uses_file(&self, path: &str) -> bool {
        self.parts.iter().any(|s| s.sub.as_ref().is_some_and(|a| s.path.as_deref() == Some(path) || a.uses_file(path)))
    }

    /// The same file, wherever it is used in here, is the same part.
    pub fn spread(&mut self, from: &Slot) {
        for s in &mut self.parts {
            if s.path.is_some() && s.path == from.path && s.sub.is_some() == from.sub.is_some() {
                if s.doc != from.doc || s.sub != from.sub {
                    s.doc = from.doc.clone();
                    s.sub = from.sub.clone();
                    s.dirty = from.dirty;
                }
            } else if let Some(a) = s.sub.as_mut().filter(|a| from.path.as_deref().is_some_and(|p| a.holds(p))) {
                Arc::make_mut(a).spread(from);
            }
        }
    }

    fn holds(&self, path: &str) -> bool {
        self.parts.iter().any(|s| s.path.as_deref() == Some(path) || s.sub.as_ref().is_some_and(|a| a.holds(path)))
    }

    /// The first component is fixed, like in SolidWorks.
    pub fn add_comp(&mut self, part: u32, pose: Pose) -> u32 {
        let id = self.new_id();
        // Parts of one file with other properties have one name: numbered together.
        let path = self.slot(part).and_then(|s| s.path.as_ref());
        let kin: Vec<u32> = self.parts.iter().filter(|s| s.id == part || path.is_some() && s.path.as_ref() == path).map(|s| s.id).collect();
        let number = 1 + self.comps.iter().filter(|c| kin.contains(&c.part)).map(|c| c.number).max().unwrap_or(0);
        let fixed = self.comps.is_empty();
        self.comps.push(Component { id, part, number, pose, fixed, hidden: false, suppressed: false, made_by: None, flexible: false, flex: vec![], transparent: false, look: None, name: None, group: None, tag: None, ports: None });
        id
    }

    /// Delete a component, its mates, and what patterns made of it.
    pub fn delete_comp(&mut self, id: u32) {
        let gone: Vec<u32> = self.comps.iter().filter(|c| c.id == id || c.made_by.is_some_and(|m| m.seed == id)).map(|c| c.id).collect();
        let gone_ref = |r: &MateRef| r.comp.is_some_and(|c| gone.contains(&c));
        self.mates.retain(|m| !m.refs().iter().any(&gone_ref));
        self.comps.retain(|c| !gone.contains(&c.id));
        for p in &mut self.patterns {
            p.seeds.retain(|s| !gone.contains(s));
            if matches!(&p.along, Along::Ref(r) if gone_ref(r)) {
                p.along = Along::Std(StdAxis::X);
            }
            if p.mirror.as_ref().is_some_and(|m| gone_ref(&m.plane)) || p.driven.as_ref().is_some_and(|d| d.comps().iter().any(|c| gone.contains(c))) {
                p.seeds.clear();
            }
        }
        self.patterns.retain(|p| !p.seeds.is_empty());
        let left: Vec<u32> = self.patterns.iter().map(|p| p.id).collect();
        self.comps.retain(|c| c.made_by.is_none_or(|m| left.contains(&m.pattern)));
        self.drop_unused();
    }

    pub fn delete_pattern(&mut self, id: u32) {
        let made: Vec<u32> = self.comps.iter().filter(|c| c.made_by.is_some_and(|m| m.pattern == id)).map(|c| c.id).collect();
        for c in made {
            self.delete_comp(c);
        }
        self.patterns.retain(|p| p.id != id);
    }

    /// Pack and Go: the assembly and the files of its parts and
    /// subassemblies, all in one folder: (file name, contents), the assembly
    /// first. Each name gets `prefix` and `suffix`; the paths in the
    /// assemblies are in `folder` (bare names when it is empty, as in a zip).
    pub fn pack(&self, name: &str, prefix: &str, suffix: &str, folder: &str) -> Vec<(String, String)> {
        let top = format!("{prefix}{name}{suffix}.{EXT}");
        let mut out = vec![(top, String::new())];
        let mut names = std::collections::HashMap::new();
        let packed = self.pack_into(&mut out, &mut names, prefix, suffix, folder, 0);
        out[0].1 = packed.to_json();
        out
    }

    fn pack_into(&self, out: &mut Vec<(String, String)>, names: &mut std::collections::HashMap<String, String>, prefix: &str, suffix: &str, folder: &str, depth: u32) -> Assembly {
        let mut a = self.clone();
        if depth > 16 {
            return a;
        }
        for s in a.parts.iter_mut() {
            let Some(old) = s.path.clone() else { continue };
            let sub = s.sub.as_ref().map(|x| Arc::new(x.pack_into(out, names, prefix, suffix, folder, depth + 1)));
            let new = match names.get(&old) {
                Some(n) => n.clone(),
                None => {
                    let stem = std::path::Path::new(&old).file_stem().map_or("Part".to_string(), |x| x.to_string_lossy().into_owned());
                    let ext = if sub.is_some() { EXT } else { crate::files::PART };
                    let taken = |n: &str, out: &Vec<(String, String)>| out.iter().any(|(f, _)| f.eq_ignore_ascii_case(n));
                    let mut n = format!("{prefix}{stem}{suffix}.{ext}");
                    let mut k = 2;
                    while taken(&n, out) {
                        n = format!("{prefix}{stem}{suffix} ({k}).{ext}");
                        k += 1;
                    }
                    let text = match &sub {
                        Some(x) => x.to_json(),
                        None => s.doc.to_json(),
                    };
                    out.push((n.clone(), text));
                    names.insert(old.clone(), n.clone());
                    n
                }
            };
            s.path = Some(if folder.is_empty() { new } else { std::path::Path::new(folder).join(new).to_string_lossy().into_owned() });
            if sub.is_some() {
                s.sub = sub;
            }
        }
        a
    }

    /// Replace Components: the components use `part` instead of the part
    /// they use; with `all`, every component of that part does. They stay
    /// where they are, and their mates stay: those on faces the new part has
    /// too go on holding. Returns the components changed.
    pub fn replace_comps(&mut self, comps: &[u32], part: u32, all: bool) -> Vec<u32> {
        let old: Vec<u32> = self.comps.iter().filter(|c| comps.contains(&c.id)).map(|c| c.part).filter(|p| *p != part).collect();
        let mut changed = vec![];
        let mut number = self.comps.iter().filter(|c| c.part == part).map(|c| c.number).max().unwrap_or(0);
        for c in self.comps.iter_mut() {
            let hit = if all { old.contains(&c.part) } else { comps.contains(&c.id) && c.part != part };
            // What a pattern made follows its seed.
            let seed = c.made_by.is_some_and(|m| comps.contains(&m.seed));
            if hit || (seed && c.part != part) {
                number += 1;
                c.part = part;
                c.number = number;
                changed.push(c.id);
            }
        }
        self.drop_unused();
        changed
    }

    /// The component a plugin (in one of its features) gave this tag.
    pub fn tagged(&self, plugin: &str, feature: Option<u32>, tag: &str) -> Option<&Component> {
        self.comps.iter().find(|c| c.tag.as_ref().is_some_and(|t| t.plugin == plugin && t.feature == feature && t.tag == tag))
    }

    pub fn plugin_feature(&self, id: u32) -> Option<&crate::plugin::PluginFeature> {
        self.plugin_features.iter().find(|f| f.id == id)
    }

    /// The plugin feature a component belongs to.
    pub fn feature_of(&self, c: &Component) -> Option<u32> {
        c.tag.as_ref().and_then(|t| t.feature).filter(|id| self.plugin_feature(*id).is_some())
    }

    /// The components of a plugin feature.
    pub fn made_by_plugin(&self, id: u32) -> Vec<u32> {
        self.comps.iter().filter(|c| c.tag.as_ref().is_some_and(|t| t.feature == Some(id))).map(|c| c.id).collect()
    }

    /// A plugin feature, its components and its mates.
    pub fn delete_plugin_feature(&mut self, id: u32) {
        for c in self.made_by_plugin(id) {
            self.delete_comp(c);
        }
        if let Some(at) = self.plugin_features.iter().position(|f| f.id == id) {
            let f = self.plugin_features.remove(at);
            self.mates.retain(|m| !f.mates.contains(&m.id));
        }
    }

    pub fn suppress_plugin_feature(&mut self, id: u32, on: bool) {
        for c in &mut self.comps {
            if c.tag.as_ref().is_some_and(|t| t.feature == Some(id)) {
                c.suppressed = on;
            }
        }
        if let Some(f) = self.plugin_features.iter_mut().find(|f| f.id == id) {
            f.suppressed = on;
        }
    }

    /// The names of the groups there are, in order.
    pub fn groups(&self) -> Vec<String> {
        let mut out: Vec<String> = self.comps.iter().filter_map(|c| c.group.clone()).collect();
        out.sort_by_key(|n| natural(n));
        out.dedup();
        out
    }

    /// If a component is in the group of this name, or was made by the
    /// plugin feature of it ("Route1").
    pub fn belongs(&self, c: &Component, name: &str) -> bool {
        c.group.as_deref() == Some(name) || self.feature_of(c).and_then(|f| self.plugin_feature(f)).is_some_and(|f| f.name == name)
    }

    /// The components of such a group or feature.
    pub fn members(&self, name: &str) -> Vec<u32> {
        self.comps.iter().filter(|c| self.belongs(c, name)).map(|c| c.id).collect()
    }

    /// The part a plugin already made with these steps, if it is in use.
    pub fn made_with(&self, plugin: &str, recipe: u64) -> Option<u32> {
        self.comps.iter().find(|c| c.tag.as_ref().is_some_and(|t| t.plugin == plugin && t.recipe == recipe)).map(|c| c.part)
    }

    /// Another part for a component, which keeps its place and its mates.
    pub fn set_part(&mut self, comp: u32, part: u32) {
        if let Some(at) = self.comps.iter().position(|c| c.id == comp).filter(|at| self.comps[*at].part != part) {
            self.comps[at].number = 1 + self.comps.iter().filter(|c| c.part == part).map(|c| c.number).max().unwrap_or(0);
            self.comps[at].part = part;
            self.comps[at].ports = None;
            self.drop_unused();
        }
    }

    fn drop_unused(&mut self) {
        let comps = &self.comps;
        let mut used: Vec<u32> = comps.iter().map(|c| c.part).collect();
        used.extend(self.parts.iter().filter(|s| used.contains(&s.id)).filter_map(|s| s.mirror_of).collect::<Vec<_>>());
        self.parts.retain(|p| used.contains(&p.id));
    }

    /// Make the instances of a pattern as many as it asks for.
    pub fn sync_pattern(&mut self, id: u32) {
        let Some(p) = self.patterns.iter().find(|p| p.id == id).cloned() else { return };
        let extra: Vec<u32> = self.comps.iter().filter(|c| c.made_by.is_some_and(|m| m.pattern == id && (m.n >= p.count || !p.seeds.contains(&m.seed)))).map(|c| c.id).collect();
        for c in extra {
            self.delete_comp(c);
        }
        for seed in &p.seeds {
            let Some(mut c) = self.comp(*seed).cloned() else { continue };
            if let Some(m) = p.mirror.as_ref().filter(|m| m.hand) {
                c.part = self.opposite(c.part, &m.files);
            }
            for n in 1..p.count {
                let want = Instance { pattern: id, seed: *seed, n };
                let old = self.comps.iter().find(|c| c.made_by == Some(want)).map(|c| (c.id, c.part));
                if let Some((id, part)) = old {
                    // Opposite hand was turned on or off.
                    if part != c.part {
                        let number = 1 + self.comps.iter().filter(|x| x.part == c.part).map(|x| x.number).max().unwrap_or(0);
                        if let Some(x) = self.comp_mut(id) {
                            (x.part, x.number) = (c.part, number);
                        }
                    }
                } else {
                    let new = self.add_comp(c.part, c.pose);
                    if let Some(x) = self.comp_mut(new) {
                        x.made_by = Some(want);
                    }
                }
            }
        }
        self.drop_unused();
    }

    /// The appearance a component has here, over those of its part: its
    /// own, or for a copy of a pattern that of the original.
    pub fn look_of<'a>(&'a self, c: &'a Component) -> Option<&'a crate::looks::Appearance> {
        let mut at = c;
        for _ in 0..8 {
            if let Some(l) = &at.look {
                return Some(l);
            }
            at = self.comp(at.made_by?.seed)?;
        }
        None
    }

    /// Is the component held by any mate?
    pub fn is_mated(&self, id: u32) -> bool {
        self.mates.iter().any(|m| !m.suppressed && m.refs().iter().any(|r| r.comp == Some(id)))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(s: &str) -> Result<Assembly, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------------
// Mate geometry
// ---------------------------------------------------------------------

/// What a reference turned out to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Geom {
    Point(DVec3),
    Line(DVec3, DVec3),
    /// Point, outward normal.
    Plane(DVec3, DVec3),
    /// Point of the axis, its direction, radius.
    Cylinder(DVec3, DVec3, f64),
    /// Center, direction of its axis, radius.
    Circle(DVec3, DVec3, f64),
    Sphere(DVec3, f64),
    /// A whole coordinate system.
    Frame(Pose),
}

impl Geom {
    pub fn placed(&self, p: &Pose) -> Geom {
        match *self {
            Geom::Point(a) => Geom::Point(p.point(a)),
            Geom::Line(a, d) => Geom::Line(p.point(a), p.dir(d)),
            Geom::Plane(a, n) => Geom::Plane(p.point(a), p.dir(n)),
            Geom::Cylinder(a, d, r) => Geom::Cylinder(p.point(a), p.dir(d), r),
            Geom::Circle(a, d, r) => Geom::Circle(p.point(a), p.dir(d), r),
            Geom::Sphere(a, r) => Geom::Sphere(p.point(a), r),
            Geom::Frame(f) => Geom::Frame(Pose { t: p.point(f.t), q: (p.q * f.q).normalize() }),
        }
    }

    /// Point or center.
    fn dot(&self) -> Option<DVec3> {
        match *self {
            Geom::Point(p) | Geom::Sphere(p, _) => Some(p),
            Geom::Frame(f) => Some(f.t),
            _ => None,
        }
    }

    /// Straight edge or axis.
    fn line(&self) -> Option<(DVec3, DVec3)> {
        match *self {
            Geom::Line(p, d) | Geom::Cylinder(p, d, _) | Geom::Circle(p, d, _) => Some((p, d)),
            _ => None,
        }
    }

    fn plane(&self) -> Option<(DVec3, DVec3)> {
        if let Geom::Plane(p, n) = *self { Some((p, n)) } else { None }
    }

    /// A line or axis, or the normal of a plane.
    fn way(&self) -> Option<DVec3> {
        self.line().or(self.plane()).map(|x| x.1)
    }

    /// Something round, seen across: its radius.
    fn radius(&self) -> Option<f64> {
        if let Geom::Cylinder(.., r) = *self { Some(r) } else { None }
    }
}

/// A mate with its geometry found: what to solve.
#[derive(Clone, Debug)]
pub struct Tie {
    /// Index of the body, or None for the assembly itself.
    pub a: Option<usize>,
    pub b: Option<usize>,
    pub ga: Geom,
    pub gb: Geom,
    pub kind: MateKind,
    pub align: bool,
    pub flip: bool,
    pub value: f64,
    pub limit: Option<(f64, f64)>,
    pub held: Option<Pose>,
    /// Width: the other face of either body. Concentric, misaligned: the
    /// axes of the linked mate, of the first body and of the second. Angle,
    /// measured one way round: the axis, of the first body (the second is
    /// not used).
    pub more: Option<(Geom, Geom)>,
    /// Concentric: where the difference between the two pairs goes.
    pub misalign: Option<Misalign>,
    /// Gear: turns count from these poses.
    pub teeth: (f64, f64),
    pub from: (Pose, Pose),
    /// Cam: its closed outline, in the space of the first body.
    pub outline: Option<Arc<Outline>>,
}

/// A closed curve in a plane.
#[derive(Clone, Debug)]
pub struct Outline {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub pts: Vec<DVec2>,
}

impl Outline {
    /// From points around it, the last one not repeating the first.
    pub fn new(pts: &[DVec3], normal: DVec3) -> Outline {
        let x = normal.any_orthonormal_vector();
        let y = normal.cross(x);
        let origin = pts.iter().copied().sum::<DVec3>() / pts.len().max(1) as f64;
        Outline { origin, x, y, pts: pts.iter().map(|p| DVec2::new((*p - origin).dot(x), (*p - origin).dot(y))).collect() }
    }

    fn flat(&self, p: DVec3) -> DVec2 {
        DVec2::new((p - self.origin).dot(self.x), (p - self.origin).dot(self.y))
    }

    /// How far a point is outside (or, negative, inside).
    fn outside(&self, p: DVec3) -> f64 {
        let q = self.flat(p);
        let (mut near, mut within) = (f64::INFINITY, false);
        for i in 0..self.pts.len() {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % self.pts.len()]);
            let d = b - a;
            let k = ((q - a).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0);
            near = near.min(q.distance(a + d * k));
            if (a.y > q.y) != (b.y > q.y) && q.x < a.x + (q.y - a.y) / (b.y - a.y) * d.x {
                within = !within;
            }
        }
        if within { -near } else { near }
    }

    /// How far it stays from a plane whose normal points at it.
    fn above(&self, p: DVec3, n: DVec3) -> f64 {
        let m = DVec2::new(n.dot(self.x), n.dot(self.y));
        (self.origin - p).dot(n) + self.pts.iter().map(|q| q.dot(m)).fold(f64::INFINITY, f64::min)
    }
}

/// By how much a body turned about an axis.
fn turned(now: &Pose, from: &Pose, axis: DVec3) -> f64 {
    let q = now.q * from.q.conjugate();
    let a = 2.0 * DVec3::new(q.x, q.y, q.z).dot(axis).atan2(q.w);
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// How far the line between a gear mate's two parallel axes turned about
/// `u` since its start poses; 0 for axes across each other or on one line.
fn gear_line_turn(t: &Tie, a: &Geom, b: &Geom, u: DVec3) -> f64 {
    let (Some((p, _)), Some((q, v))) = (a.line(), b.line()) else { return 0.0 };
    let (a0, b0) = (t.ga.placed(&t.from.0), t.gb.placed(&t.from.1));
    let (Some((p0, _)), Some((q0, _))) = (a0.line(), b0.line()) else { return 0.0 };
    // Only axes well across each other (bevel and worm gears) have no such
    // line. Axes a little off parallel while the solver works are still
    // parallel ones: were the line dropped there, the mate would jump and
    // the solver stall.
    if u.normalize_or_zero().cross(v.normalize_or_zero()).length() > 0.5 {
        return 0.0;
    }
    let flat = |w: DVec3| w - u * w.dot(u);
    let (c0, c) = (flat(q0 - p0), flat(q - p));
    if c0.length() < 1e-6 || c.length() < 1e-6 {
        return 0.0;
    }
    c0.cross(c).dot(u).atan2(c0.dot(c))
}

/// Residuals, all in millimetres.
struct Sum<'a> {
    v: &'a mut Vec<f64>,
    /// How many millimetres a radian counts.
    l: f64,
}

impl Sum<'_> {
    fn add(&mut self, x: f64) {
        self.v.push(x);
    }
    fn vec(&mut self, x: DVec3) {
        self.v.extend(x.to_array());
    }
    /// Directions that agree, or are opposite.
    fn same(&mut self, u: DVec3, v: DVec3, align: bool) {
        self.vec((if align { u - v } else { u + v }) * self.l);
    }
    fn across(&mut self, u: DVec3, v: DVec3) {
        self.add(u.dot(v) * self.l);
    }
}

/// Two pairs of holes, the first of each on one component (`a`, `c`) and the
/// second on the other (`b`, `d`): how much farther apart they are on the
/// one than on the other. None unless all four are round.
pub fn misalignment(a: &Geom, b: &Geom, c: &Geom, d: &Geom) -> Option<f64> {
    let (x, y, u, v) = (a.line()?, b.line()?, c.line()?, d.line()?);
    let apart = |p: DVec3, w: DVec3| {
        let w = w.normalize();
        (p - w * p.dot(w)).length()
    };
    Some((apart(u.0 - x.0, x.1) - apart(v.0 - y.0, y.1)).abs())
}

fn off_line(p: DVec3, (o, d): (DVec3, DVec3)) -> DVec3 {
    (p - o) - d * (p - o).dot(d)
}

impl Tie {
    /// How far `x` is from the value, or from the range of values, asked for.
    fn gap(&self, x: f64, scale: f64) -> f64 {
        match self.limit {
            Some((lo, hi)) => x - x.clamp(lo.min(hi) * scale, hi.max(lo) * scale),
            None => x - self.value * scale,
        }
    }

    /// The same for an angle one way round: the shorter way back to the
    /// range, over 360 degrees if need be.
    fn gap_round(&self, x: f64) -> f64 {
        use std::f64::consts::TAU;
        let (lo, hi) = self.limit.unwrap_or((self.value, self.value));
        let (lo, hi) = (lo.min(hi).to_radians(), lo.max(hi).to_radians());
        if (x - lo).rem_euclid(TAU) <= hi - lo {
            return 0.0;
        }
        let (over, under) = ((x - hi).rem_euclid(TAU), (lo - x).rem_euclid(TAU));
        if over <= under { over } else { -under }
    }

    /// From the first direction to the second round the axis, if it is
    /// measured one way.
    fn angle_round(&self, a: &Geom, b: &Geom, v: DVec3) -> Option<f64> {
        let w = self.more?.0.way()?.normalize_or_zero();
        // Of a plane, beside a line: the way it runs across the axis.
        let mixed = a.plane().is_some() != b.plane().is_some();
        let flat = |g: &Geom, d: DVec3| {
            let d = if mixed && g.plane().is_some() { w.cross(d) } else { d };
            Some(d - w * d.dot(w)).filter(|d| d.length() > 1e-6)
        };
        let (u, v) = (flat(a, a.way()?)?, flat(b, v)?);
        let x = u.cross(v).dot(w).atan2(u.dot(v));
        Some(if self.flip { -x } else { x })
    }

    fn mirrored(&self) -> Tie {
        Tie { a: self.b, b: self.a, ga: self.gb, gb: self.ga, ..self.clone() }
    }

    /// What is wrong, given where both are. False if the kind does not suit
    /// this geometry.
    fn residual(&self, a: &Geom, b: &Geom, s: &mut Sum) -> bool {
        let side = if self.flip { -1.0 } else { 1.0 };
        match self.kind {
            // Origins are one point; with Align axes nothing can turn either.
            MateKind::Coincident if self.held.is_some() && matches!((a, b), (Geom::Frame(_), Geom::Frame(_))) => return Tie { kind: MateKind::Lock, ..self.clone() }.residual(a, b, s),
            MateKind::Lock => {
                let (Geom::Frame(a), Geom::Frame(b), Some(h)) = (a, b, &self.held) else { return false };
                s.vec(b.t - a.point(h.t));
                let off = b.q * (a.q * h.q).conjugate();
                let off = if off.w < 0.0 { -off } else { off };
                s.vec(DVec3::new(off.x, off.y, off.z) * 2.0 * s.l);
            }
            MateKind::Width => {
                let (Some((p, n)), Some((q, m))) = (a.plane(), b.plane()) else { return false };
                // Not all faces chosen yet.
                let Some((c, d)) = self.more else { return true };
                let (Some((c, u)), Some((d, _))) = (c.plane(), d.plane()) else { return false };
                if n.cross(u).length() > 1e-6 {
                    return false;
                }
                s.same(n, m, self.align);
                s.add(((q + d) - (p + c)).dot(n) / 2.0);
            }
            // Those need the poses; see `System::tie`.
            MateKind::Gear | MateKind::RackPinion => return a.line().is_some() && b.line().is_some() && self.a != self.b,
            MateKind::Screw => {
                let (Some(x), Some(y)) = (a.line(), b.line()) else { return false };
                s.same(x.1, y.1, self.align);
                s.vec(off_line(y.0, x));
            }
            MateKind::Hinge => {
                let (Some(x), Some(y)) = (a.line(), b.line()) else { return false };
                s.same(x.1, y.1, self.align);
                s.vec(off_line(y.0, x));
                // Not all faces chosen yet.
                let Some((c, d)) = self.more else { return true };
                let (Some((p, n)), Some((q, m))) = (c.plane(), d.plane()) else { return false };
                // The faces touch: their normals face each other.
                s.same(n, m, false);
                s.add((q - p).dot(n));
            }
            MateKind::Slot => {
                let (Some((p, n)), Some((o, w))) = (a.plane(), b.line()) else { return false };
                let Some((c, _)) = self.more else { return true };
                let Some((q, u)) = c.plane() else { return false };
                if n.cross(u).length() > 1e-6 {
                    return false;
                }
                // The pin across the slot, halfway between its sides.
                s.add(w.dot(n) * s.l);
                s.add(((o - p).dot(n) + (o - q).dot(n)) / 2.0);
            }
            MateKind::Cam => return matches!(b, Geom::Plane(..) | Geom::Cylinder(..) | Geom::Sphere(..) | Geom::Point(_)),
            MateKind::Concentric => match (a.line(), b.line(), a.dot(), b.dot()) {
                (Some(x), Some(y), ..) if self.misalign.is_some() => {
                    let Some((u, v)) = self.more.and_then(|(c, d)| Some((c.line()?, d.line()?))) else { return false };
                    s.same(x.1, y.1, self.align);
                    let (near, far) = (off_line(y.0, x), off_line(v.0, u));
                    s.vec(match self.misalign {
                        Some(Misalign::AlignThis) => near,
                        Some(Misalign::AlignLinked) => far,
                        _ => near + far,
                    });
                    // The line from hole to hole on the one along that on the other.
                    let w = x.1.normalize();
                    let flat = |p: DVec3| p - w * p.dot(w);
                    let (p, q) = (flat(u.0 - x.0), flat(v.0 - y.0));
                    if p.length() < 1e-6 || q.length() < 1e-6 {
                        return false;
                    }
                    s.add(p.normalize().cross(q.normalize()).dot(w) * s.l);
                }
                (Some(x), Some(y), ..) => {
                    s.same(x.1, y.1, self.align);
                    s.vec(off_line(y.0, x));
                }
                (Some(x), _, _, Some(p)) | (_, Some(x), Some(p), _) => s.vec(off_line(p, x)),
                (_, _, Some(p), Some(q)) => s.vec(q - p),
                _ => return false,
            },
            MateKind::Coincident => match (*a, *b) {
                // A hole onto a peg: both the axes and the planes of the rims.
                (Geom::Circle(p, u, _), Geom::Circle(q, v, _)) => {
                    s.same(u, v, self.align);
                    s.vec(q - p);
                }
                (Geom::Circle(p, u, _), Geom::Plane(q, n)) | (Geom::Plane(q, n), Geom::Circle(p, u, _)) => {
                    s.same(u, n, self.align);
                    s.add((p - q).dot(n));
                }
                (Geom::Plane(p, n), Geom::Plane(q, m)) => {
                    s.same(n, m, self.align);
                    s.add((q - p).dot(n));
                }
                _ => match (a.dot(), b.dot(), a.line(), b.line(), a.plane(), b.plane()) {
                    (Some(p), Some(q), ..) => s.vec(q - p),
                    (Some(p), _, _, Some(l), ..) => self.on_round(p, l, b, s),
                    (_, Some(p), Some(l), ..) => self.on_round(p, l, a, s),
                    (Some(p), _, _, _, _, Some((q, n))) | (_, Some(p), _, _, Some((q, n)), _) => s.add((p - q).dot(n)),
                    (_, _, Some(x), Some(y), ..) => {
                        s.same(x.1, y.1, self.align);
                        s.vec(off_line(y.0, x));
                    }
                    (_, _, Some((p, d)), _, _, Some((q, n))) | (_, _, _, Some((p, d)), Some((q, n)), _) => {
                        s.across(d, n);
                        s.add((p - q).dot(n));
                    }
                    _ => return false,
                },
            },
            MateKind::Parallel | MateKind::Perpendicular => {
                let (Some(u), Some(v)) = (a.way(), b.way()) else { return false };
                // The direction of a plane is its normal.
                let alike = a.plane().is_some() == b.plane().is_some();
                if alike == (self.kind == MateKind::Parallel) { s.same(u, v, self.align) } else { s.across(u, v) }
            }
            MateKind::Angle => {
                let (Some(u), Some(v)) = (a.way(), b.way()) else { return false };
                let v = if self.align { v } else { -v };
                if let Some(x) = self.angle_round(a, b, v) {
                    s.add(self.gap_round(x) * s.l);
                    return true;
                }
                let mut x = u.cross(v).length().atan2(u.dot(v));
                if a.plane().is_some() != b.plane().is_some() {
                    x = (std::f64::consts::FRAC_PI_2 - x).abs();
                }
                s.add(self.gap(x, std::f64::consts::PI / 180.0) * s.l);
            }
            MateKind::Distance => match (a.dot(), b.dot(), a.line(), b.line(), a.plane(), b.plane()) {
                (Some(p), Some(q), ..) => s.add(self.gap(q.distance(p), 1.0)),
                (Some(p), _, _, Some(l), ..) | (_, Some(p), Some(l), ..) => s.add(self.gap(off_line(p, l).length(), 1.0)),
                (_, _, _, _, Some((p, n)), Some((q, m))) => {
                    s.same(n, m, self.align);
                    s.add(self.gap((q - p).dot(n) * side, 1.0));
                }
                (Some(p), _, _, _, _, Some((q, n))) | (_, Some(p), _, _, Some((q, n)), _) => s.add(self.gap((p - q).dot(n) * side, 1.0)),
                (_, _, Some(x), Some(y), ..) => {
                    s.same(x.1, y.1, self.align);
                    s.add(self.gap(off_line(y.0, x).length(), 1.0));
                }
                (_, _, Some((p, d)), _, _, Some((q, n))) | (_, _, _, Some((p, d)), Some((q, n)), _) => {
                    // The rim of a hole lies in a plane of its own.
                    if matches!(a, Geom::Circle(..)) || matches!(b, Geom::Circle(..)) { s.same(d, n, self.align) } else { s.across(d, n) }
                    s.add(self.gap((p - q).dot(n) * side, 1.0));
                }
                _ => return false,
            },
            MateKind::Tangent => {
                // Balls first: they need no direction.
                let ball = |g: &Geom| if let Geom::Sphere(c, r) = *g { Some((c, r)) } else { None };
                match (ball(a), ball(b)) {
                    (Some((p, r)), Some((q, t))) => s.add(p.distance(q) - if self.flip { (r - t).abs() } else { r + t }),
                    (Some((p, r)), None) | (None, Some((p, r))) => {
                        let o = if ball(a).is_some() { b } else { a };
                        match (o.plane(), o.radius(), o.line()) {
                            (Some((q, n)), ..) => s.add((p - q).dot(n) * side - r),
                            (_, Some(t), Some(l)) => s.add(off_line(p, l).length() - if self.flip { (r - t).abs() } else { r + t }),
                            (_, None, Some(l)) => s.add(off_line(p, l).length() - r),
                            _ => return false,
                        }
                    }
                    _ => match (a.radius(), b.radius(), a.line(), b.line(), a.plane(), b.plane()) {
                        (Some(r), _, Some((p, d)), _, _, Some((q, n))) | (_, Some(r), _, Some((p, d)), Some((q, n)), _) => {
                            s.across(d, n);
                            s.add((p - q).dot(n) * side - r);
                        }
                        (r, t, Some(x), Some(y), ..) if r.is_some() || t.is_some() => {
                            let (r, t) = (r.unwrap_or(0.0), t.unwrap_or(0.0));
                            s.same(x.1, y.1, self.align);
                            s.add(off_line(y.0, x).length() - if self.flip { (r - t).abs() } else { r + t });
                        }
                        _ => return false,
                    },
                }
            }
        }
        true
    }

    fn on_round(&self, p: DVec3, l: (DVec3, DVec3), round: &Geom, s: &mut Sum) {
        match round.radius() {
            Some(r) => s.add(off_line(p, l).length() - r),
            None => s.vec(off_line(p, l)),
        }
    }

    pub fn suits(&self) -> bool {
        if self.kind == MateKind::Cam && self.outline.as_ref().is_none_or(|o| o.pts.len() < 3) {
            return false;
        }
        let t = Tie { held: self.held.or(Some(Pose::default())), ..self.clone() };
        t.residual(&self.ga, &self.gb, &mut Sum { v: &mut vec![], l: 1.0 })
    }

    /// The alignment and side that change least, for these placed geometries.
    pub fn closest(&self, a: &Geom, b: &Geom) -> (bool, bool) {
        let score = |align: bool, flip: bool| {
            let mut v = vec![];
            Tie { align, flip, ..self.clone() }.residual(a, b, &mut Sum { v: &mut v, l: 50.0 });
            v.iter().map(|x| x * x).sum::<f64>()
        };
        let mut best = (score(true, false), true, false);
        for (x, y) in [(false, false), (true, true), (false, true)] {
            let s = score(x, y);
            if s < best.0 - 1e-9 {
                best = (s, x, y);
            }
        }
        (best.1, best.2)
    }
}

// ---------------------------------------------------------------------
// Solving
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Rigid {
    pub pose: Pose,
    /// What it turns about, in its own space.
    pub pivot: DVec3,
    pub fixed: bool,
}

/// The mouse pulling at a place of a body.
#[derive(Clone, Copy, Debug)]
pub struct Pull {
    pub body: usize,
    pub at: DVec3,
    pub to: DVec3,
    /// Where the user looks: how deep the place lies does not matter. Zero
    /// if it does.
    pub view: DVec3,
    /// It should get there, by turning if need be.
    pub firm: bool,
}

/// A motor: how far a body is turned about, or moved along, an axis.
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub body: usize,
    /// The body it moves relative to, if not the assembly. The axis and where
    /// the body was at first are in the space of that.
    pub relative: Option<usize>,
    pub rotary: bool,
    pub axis: (DVec3, DVec3),
    pub from: Pose,
    /// Radians or millimetres, from there.
    pub at: f64,
    /// What the motor stood at when it began.
    pub base: f64,
}

/// Larger errors mean that a mate does not hold.
pub const HOLDS: f64 = 1e-4;

/// Small motion of a body: three shifts, then three turns times `l`.
fn nudged(r: &Rigid, x: &[f64], l: f64) -> Pose {
    let w = DVec3::new(x[3], x[4], x[5]) / l;
    r.pose.moved(r.pose.point(r.pivot), DQuat::from_scaled_axis(w), DVec3::new(x[0], x[1], x[2]))
}

pub(crate) struct System<'a> {
    pub(crate) ties: &'a [Tie],
    pub(crate) pulls: &'a [Pull],
    pub(crate) drives: &'a [Drive],
    pub(crate) start: Vec<Rigid>,
    pub(crate) l: f64,
    /// Where the unknowns of each body begin.
    pub(crate) slot: Vec<Option<usize>>,
    pub(crate) n: usize,
}

const PULL: f64 = 0.03;
const KEEP: f64 = 0.003;

impl System<'_> {
    pub(crate) fn tie(&self, t: &Tie, pa: Option<&Pose>, pb: Option<&Pose>, out: &mut Vec<f64>) {
        let still = Pose::default();
        let (a, b) = (t.ga.placed(pa.unwrap_or(&still)), t.gb.placed(pb.unwrap_or(&still)));
        match t.kind {
            MateKind::Gear => {
                let (Some((_, u)), Some((_, v))) = (a.line(), b.line()) else { return };
                // Both counted about the same direction, if there is one.
                // Axes across each other (bevel and worm gears) have none:
                // the sign of a dot product near zero would flip from one
                // step to the next and the mate would jump.
                let v = if u.dot(v) < -0.5 { -v } else { v };
                let (x, y) = (turned(pa.unwrap_or(&still), &t.from.0, u), turned(pb.unwrap_or(&still), &t.from.1, v));
                // Teeth roll on each other as seen from the line between
                // the axes: when that line turns (a planet on its carrier)
                // both turns are counted from it. Axes that stay put, or
                // one on the other, leave it still.
                let phi = gear_line_turn(t, &a, &b, u);
                let side = if t.flip { -1.0 } else { 1.0 };
                out.push(((x - phi) * t.teeth.0 + side * (y - phi) * t.teeth.1) / t.teeth.0.max(t.teeth.1).max(1e-9) * self.l);
            }
            MateKind::Cam => {
                let Some(o) = &t.outline else { return };
                let pose = pa.unwrap_or(&still);
                let back = |p: DVec3| pose.back(p);
                out.push(match b {
                    Geom::Plane(p, n) => o.above(back(p), pose.q.conjugate() * n),
                    Geom::Cylinder(p, d, r) => {
                        // Where the roller's axis crosses the plane of the outline.
                        let (p, d, n) = (back(p), pose.q.conjugate() * d, o.x.cross(o.y));
                        let k = d.dot(n);
                        o.outside(if k.abs() > 1e-6 { p + d * ((o.origin - p).dot(n) / k) } else { p }) - r
                    }
                    Geom::Sphere(p, r) => o.outside(back(p)) - r,
                    Geom::Point(p) => o.outside(back(p)),
                    _ => return,
                });
            }
            MateKind::Width | MateKind::Hinge => {
                let more = t.more.map(|(c, d)| (c.placed(pa.unwrap_or(&still)), d.placed(pb.unwrap_or(&still))));
                Tie { more, ..t.clone() }.residual(&a, &b, &mut Sum { v: out, l: self.l });
            }
            MateKind::Slot => {
                // Both sides belong to the first component.
                let more = t.more.map(|(c, d)| (c.placed(pa.unwrap_or(&still)), d.placed(pb.unwrap_or(&still))));
                Tie { more, ..t.clone() }.residual(&a, &b, &mut Sum { v: out, l: self.l });
            }
            MateKind::Screw => {
                t.residual(&a, &b, &mut Sum { v: out, l: self.l });
                let Some((_, u)) = a.line() else { return };
                let (pa, pb) = (pa.unwrap_or(&still), pb.unwrap_or(&still));
                // How far it turned and moved along the axis, against the other.
                let (now, then) = (pb.within(pa), t.from.1.within(&t.from.0));
                let ul = pa.q.conjugate() * u;
                let turn = turned(&now, &then, ul);
                let along = (now.t - then.t).dot(ul);
                let side = if t.flip { -1.0 } else { 1.0 };
                out.push(along - side * t.value * turn / std::f64::consts::TAU);
            }
            MateKind::RackPinion => {
                let (Some((_, w)), Some((_, v))) = (a.line(), b.line()) else { return };
                let (pa, pb) = (pa.unwrap_or(&still), pb.unwrap_or(&still));
                let travel = (pa.t - t.from.0.t).dot(w);
                let turn = turned(pb, &t.from.1, v);
                let side = if t.flip { -1.0 } else { 1.0 };
                out.push(travel - side * t.value / 2.0 * turn);
            }
            _ if t.misalign.is_some() => {
                let more = t.more.map(|(c, d)| (c.placed(pa.unwrap_or(&still)), d.placed(pb.unwrap_or(&still))));
                Tie { more, ..t.clone() }.residual(&a, &b, &mut Sum { v: out, l: self.l });
            }
            _ => {
                t.residual(&a, &b, &mut Sum { v: out, l: self.l });
                // Lock rotation: it may not turn about the axis.
                if t.kind == MateKind::Concentric
                    && let (Some(h), Some((_, u))) = (&t.held, a.line().or(b.line()))
                {
                    let (pa, pb) = (pa.unwrap_or(&still), pb.unwrap_or(&still));
                    out.push(turned(&pb.within(pa), h, pa.q.conjugate() * u) * self.l);
                }
            }
        }
    }

    fn pull(&self, p: &Pull, pose: &Pose, out: &mut Vec<f64>) {
        let off = pose.point(p.at) - p.to;
        out.extend(((off - p.view * off.dot(p.view)) * PULL).to_array());
        if p.firm {
            return;
        }
        // Rather move than turn.
        let off = pose.q * self.start[p.body].pose.q.conjugate();
        let off = if off.w < 0.0 { -off } else { off };
        out.extend((DVec3::new(off.x, off.y, off.z) * 2.0 * self.l * KEEP).to_array());
    }

    pub(crate) fn drive(&self, d: &Drive, body: &Pose, rel: Option<&Pose>, out: &mut Vec<f64>) {
        let now = rel.map_or(*body, |r| body.within(r));
        let (o, a) = d.axis;
        out.push(if d.rotary {
            let goal = Pose { t: d.from.t, q: DQuat::from_axis_angle(a, d.at) * d.from.q };
            turned(&now, &goal, a) * self.l
        } else {
            (now.point(d.from.back(o)) - o).dot(a) - d.at
        });
    }

    fn cost(&self, b: &[Rigid]) -> f64 {
        let mut v = vec![];
        for t in self.ties {
            self.tie(t, t.a.map(|i| &b[i].pose), t.b.map(|i| &b[i].pose), &mut v);
        }
        for p in self.pulls {
            self.pull(p, &b[p.body].pose, &mut v);
        }
        for d in self.drives {
            self.drive(d, &b[d.body].pose, d.relative.map(|r| &b[r].pose), &mut v);
        }
        v.iter().map(|x| x * x).sum()
    }

    /// For each tie and pull: its residuals, and for every unknown it depends
    /// on their derivatives.
    #[allow(clippy::type_complexity)]
    pub(crate) fn rows(&self, b: &[Rigid]) -> Vec<(Vec<f64>, Vec<(usize, Vec<f64>)>)> {
        const H: f64 = 1e-5;
        let eval = |k: usize, body: usize, pose: &Pose, out: &mut Vec<f64>| {
            out.clear();
            if let Some(t) = self.ties.get(k) {
                let at = |i: Option<usize>| i.map(|i| if i == body { *pose } else { b[i].pose });
                let (pa, pb) = (at(t.a), at(t.b));
                self.tie(t, pa.as_ref(), pb.as_ref(), out);
            } else if let Some(p) = self.pulls.get(k - self.ties.len()) {
                self.pull(p, pose, out);
            } else {
                let d = &self.drives[k - self.ties.len() - self.pulls.len()];
                let at = |i: usize| if i == body { *pose } else { b[i].pose };
                let rel = d.relative.map(at);
                self.drive(d, &at(d.body), rel.as_ref(), out);
            }
        };
        (0..self.ties.len() + self.pulls.len() + self.drives.len())
            .map(|k| {
                let bodies = match self.ties.get(k) {
                    Some(t) => [t.a, t.b],
                    None => match self.pulls.get(k - self.ties.len()) {
                        Some(p) => [Some(p.body), None],
                        None => {
                            let d = &self.drives[k - self.ties.len() - self.pulls.len()];
                            [Some(d.body), d.relative]
                        }
                    },
                };
                let mut r = vec![];
                match self.ties.get(k) {
                    Some(t) => self.tie(t, t.a.map(|i| &b[i].pose), t.b.map(|i| &b[i].pose), &mut r),
                    None => match self.pulls.get(k - self.ties.len()) {
                        Some(p) => self.pull(p, &b[p.body].pose, &mut r),
                        None => {
                            let d = &self.drives[k - self.ties.len() - self.pulls.len()];
                            self.drive(d, &b[d.body].pose, d.relative.map(|r| &b[r].pose), &mut r);
                        }
                    },
                }
                let mut cols = vec![];
                let (mut up, mut down) = (vec![], vec![]);
                for (which, body) in bodies.into_iter().enumerate() {
                    let Some(i) = body else { continue };
                    let Some(at) = self.slot[i] else { continue };
                    if which == 1 && bodies[0] == body {
                        continue;
                    }
                    for c in 0..6 {
                        let mut x = [0.0; 6];
                        x[c] = H;
                        eval(k, i, &nudged(&b[i], &x, self.l), &mut up);
                        x[c] = -H;
                        eval(k, i, &nudged(&b[i], &x, self.l), &mut down);
                        cols.push((at + c, up.iter().zip(&down).map(|(u, d)| (u - d) / (2.0 * H)).collect()));
                    }
                }
                (r, cols)
            })
            .collect()
    }

    /// Levenberg-Marquardt: of all solutions, one near the start. Without
    /// `turn`, the bodies only move.
    fn run(&self, b: &mut [Rigid], turn: bool) {
        let n = self.n;
        if n == 0 {
            return;
        }
        let mut damp = 1e-4;
        let mut cost = self.cost(b);
        // Steps in a row that hardly helped: mates that fight each other are
        // not brought together by more of them.
        let mut poor = 0;
        for _ in 0..200 {
            if cost < 1e-22 || poor >= 10 {
                return;
            }
            let rows = self.rows(b);
            let mut m = vec![0.0; n * n];
            let mut g = vec![0.0; n];
            let used = |i: &usize| turn || *i % 6 < 3;
            for (r, cols) in &rows {
                for (i, x) in cols.iter().filter(|c| used(&c.0)) {
                    g[*i] -= x.iter().zip(r).map(|(a, b)| a * b).sum::<f64>();
                    for (j, y) in cols.iter().filter(|c| used(&c.0)) {
                        m[i * n + j] += x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
                    }
                }
            }
            let mut better = false;
            while damp < 1e8 {
                if let Some(x) = cholesky(&m, &g, n, damp) {
                    // No more than half a radian at a time.
                    let most = (0..n).filter(|i| i % 6 >= 3).map(|i| x[i].abs() / self.l).fold(0.0, f64::max);
                    let k = if most > 0.5 { 0.5 / most } else { 1.0 };
                    let x: Vec<f64> = x.iter().map(|v| v * k).collect();
                    let mut next = b.to_vec();
                    for (i, s) in self.slot.iter().enumerate() {
                        if let Some(s) = s {
                            next[i].pose = nudged(&b[i], &x[*s..*s + 6], self.l);
                        }
                    }
                    let c = self.cost(&next);
                    if c < cost {
                        let slow = cost - c < 1e-13 * cost;
                        poor = if self.pulls.is_empty() && cost > 1e-12 && cost - c < 1e-3 * cost { poor + 1 } else { 0 };
                        b.copy_from_slice(&next);
                        cost = c;
                        damp = (damp * 0.1).max(1e-9);
                        better = !slow;
                        break;
                    }
                }
                damp *= 10.0;
            }
            if !better {
                return;
            }
        }
    }
}

/// Solve (m + damp) x = g.
fn cholesky(m: &[f64], g: &[f64], n: usize, damp: f64) -> Option<Vec<f64>> {
    let mut a = m.to_vec();
    // Components mated to few others leave each row empty up to some column,
    // and it stays so: the work of many components is in what is left.
    let first: Vec<usize> = (0..n).map(|i| (0..i).find(|j| m[i * n + j] != 0.0).unwrap_or(i)).collect();
    for i in 0..n {
        a[i * n + i] += damp;
        for j in first[i]..=i {
            let from = first[i].max(first[j]).min(j);
            let (x, y) = (&a[i * n + from..i * n + j], &a[j * n + from..j * n + j]);
            let s = a[i * n + j] - x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
            if i == j {
                if s <= 0.0 {
                    return None;
                }
                a[i * n + i] = s.sqrt();
            } else {
                a[i * n + j] = s / a[j * n + j];
            }
        }
    }
    let mut x = g.to_vec();
    for i in 0..n {
        for k in first[i]..i {
            x[i] -= a[i * n + k] * x[k];
        }
        x[i] /= a[i * n + i];
    }
    for i in (0..n).rev() {
        for k in (i + 1..n).filter(|k| first[*k] <= i) {
            x[i] -= a[k * n + i] * x[k];
        }
        x[i] /= a[i * n + i];
    }
    Some(x)
}

/// A length for turns to count as: the reach of the geometry.
pub(crate) fn reach(bodies: &[Rigid], ties: &[Tie]) -> f64 {
    let arm = |i: Option<usize>, g: &Geom| {
        let p = match *g {
            Geom::Point(p) | Geom::Line(p, _) | Geom::Plane(p, _) | Geom::Cylinder(p, ..) | Geom::Circle(p, ..) | Geom::Sphere(p, _) => p,
            Geom::Frame(f) => f.t,
        };
        i.map_or(0.0, |i| p.distance(bodies[i].pivot))
    };
    ties.iter().map(|t| arm(t.a, &t.ga).max(arm(t.b, &t.gb))).fold(0.0, f64::max).clamp(5.0, 1000.0)
}

fn system<'a>(bodies: &[Rigid], ties: &'a [Tie], pulls: &'a [Pull]) -> System<'a> {
    driven(bodies, ties, pulls, &[])
}

fn driven<'a>(bodies: &[Rigid], ties: &'a [Tie], pulls: &'a [Pull], drives: &'a [Drive]) -> System<'a> {
    driven_with(bodies, ties, pulls, drives, reach(bodies, ties))
}

/// The same, with the length turns count as given (that of the whole assembly).
fn driven_with<'a>(bodies: &[Rigid], ties: &'a [Tie], pulls: &'a [Pull], drives: &'a [Drive], l: f64) -> System<'a> {
    let mut n = 0;
    let slot = (0..bodies.len())
        .map(|i| {
            let used = ties.iter().any(|t| t.a == Some(i) || t.b == Some(i)) || pulls.iter().any(|p| p.body == i) || drives.iter().any(|d| d.body == i || d.relative == Some(i));
            (used && !bodies[i].fixed).then(|| {
                n += 6;
                n - 6
            })
        })
        .collect();
    System { ties, pulls, drives, start: bodies.to_vec(), l, slot, n }
}

/// What moves together: the bodies that mates, pulls and motors join,
/// fixed ones apart. For each group, its ties, pulls and drives.
type Group = (Vec<Tie>, Vec<Pull>, Vec<Drive>);

fn groups(bodies: &[Rigid], ties: &[Tie], pulls: &[Pull], drives: &[Drive]) -> Vec<Group> {
    let mut up: Vec<usize> = (0..bodies.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let free = |i: &usize| !bodies[*i].fixed;
    let join = |up: &mut Vec<usize>, list: &[Option<usize>]| {
        let mut ends = list.iter().flatten().copied().filter(free);
        if let Some(first) = ends.next() {
            for e in ends {
                let (a, b) = (root(up, first), root(up, e));
                up[a] = b;
            }
        }
    };
    for t in ties {
        join(&mut up, &[t.a, t.b]);
    }
    for d in drives {
        join(&mut up, &[Some(d.body), d.relative]);
    }
    let mut by: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut out: Vec<Group> = vec![];
    let mut slot = |up: &mut Vec<usize>, list: &[Option<usize>]| -> Option<usize> {
        let i = list.iter().flatten().copied().find(free)?;
        let r = root(up, i);
        let next = out.len();
        let k = *by.entry(r).or_insert(next);
        if k == out.len() {
            out.push((vec![], vec![], vec![]));
        }
        Some(k)
    };
    let mut place = vec![];
    for t in ties {
        place.push(slot(&mut up, &[t.a, t.b]));
    }
    let pulled: Vec<Option<usize>> = pulls.iter().map(|p| slot(&mut up, &[Some(p.body)])).collect();
    let drove: Vec<Option<usize>> = drives.iter().map(|d| slot(&mut up, &[Some(d.body), d.relative])).collect();
    for (t, k) in ties.iter().zip(place) {
        if let Some(k) = k {
            out[k].0.push(t.clone());
        }
    }
    for (p, k) in pulls.iter().zip(pulled) {
        if let Some(k) = k {
            out[k].1.push(*p);
        }
    }
    for (d, k) in drives.iter().zip(drove) {
        if let Some(k) = k {
            out[k].2.push(*d);
        }
    }
    out
}

/// Under this (mm, or mm of turn at the reach), a group with nothing
/// pulling or driving it already holds and is left as it is: a part far
/// away is not solved again for each mate added.
const SETTLED: f64 = 1e-7;

/// Solve each group of what moves together on its own: a small system
/// solves faster and more surely than all of them in one, and a group
/// that already holds costs nothing. With `upright`, what can hold by a
/// move alone is not turned: a post mated to a line stays upright.
fn run_groups(bodies: &mut [Rigid], ties: &[Tie], pulls: &[Pull], drives: &[Drive], upright: bool) {
    let l = reach(bodies, ties);
    for (t, p, d) in groups(bodies, ties, pulls, drives) {
        let s = driven_with(bodies, &t, &p, &d, l);
        if p.is_empty() && d.is_empty() && errors(bodies, &t).iter().all(|e| *e < SETTLED) {
            continue;
        }
        if upright {
            let mut moved = bodies.to_vec();
            s.run(&mut moved, false);
            let left = errors(&moved, &t).into_iter().fold(0.0, f64::max);
            if left < HOLDS {
                bodies.copy_from_slice(&moved);
                if left < SETTLED {
                    continue;
                }
            }
        }
        s.run(bodies, true);
    }
}

/// Move the bodies so that the mates hold; returns the error left in each.
pub fn solve(bodies: &mut [Rigid], ties: &[Tie], pulls: &[Pull]) -> Vec<f64> {
    if pulls.is_empty() {
        // What points the opposite way gets a push: it has no way to choose.
        for t in ties.iter().filter(|t| !matches!(t.kind, MateKind::Gear | MateKind::Cam | MateKind::RackPinion | MateKind::Slot) && !(t.kind == MateKind::Angle && t.more.is_some())).flat_map(|t| [t.clone(), t.mirrored()]) {
            let Some(i) = t.b.filter(|i| !bodies[*i].fixed) else { continue };
            let ga = t.ga.placed(&t.a.map_or(Pose::default(), |a| bodies[a].pose));
            let gb = t.gb.placed(&bodies[i].pose);
            let (Some(u), Some(v)) = (ga.way(), gb.way()) else { continue };
            let mut r = vec![];
            t.residual(&ga, &gb, &mut Sum { v: &mut r, l: 1.0 });
            // Parallel directions say nothing about which way to turn.
            let along = u.dot(v).abs() > 0.9995;
            let ways = r.iter().take(3).map(|x| x * x).sum::<f64>();
            let stuck = match t.kind {
                MateKind::Angle => r.iter().any(|x| x.abs() > 1e-6),
                _ => ways > 3.9 || r.first().is_some_and(|x| (x.abs() - 1.0).abs() < 1e-2),
            };
            if along && stuck {
                // About the axis it turns on, if a mate gives it one: any
                // other way would pull it off that.
                let hinge = ties.iter().filter(|h| matches!(h.kind, MateKind::Concentric | MateKind::Hinge | MateKind::Screw)).find_map(|h| {
                    let g = if h.b == Some(i) { h.gb } else if h.a == Some(i) { h.ga } else { return None };
                    g.placed(&bodies[i].pose).line()?.1.try_normalize().filter(|w| w.dot(u).abs() < 0.02)
                });
                let turn = DQuat::from_axis_angle(hinge.unwrap_or_else(|| u.any_orthonormal_vector()), 0.2);
                let p = bodies[i].pose.point(bodies[i].pivot);
                bodies[i].pose = bodies[i].pose.moved(p, turn, DVec3::ZERO);
            }
        }
        run_groups(bodies, ties, &[], &[], true);
    } else {
        // Follow the mouse as far as the mates let it, then hold them exactly.
        run_groups(bodies, ties, pulls, &[], false);
        run_groups(bodies, ties, &[], &[], false);
    }
    errors(bodies, ties)
}

/// Go on from where the bodies are, as motors and pulls ask. Returns the
/// first of the ties, or of the drives after them, that does not hold.
pub fn follow(bodies: &mut [Rigid], ties: &[Tie], drives: &[Drive], pulls: &[Pull]) -> Option<usize> {
    if !pulls.is_empty() {
        run_groups(bodies, ties, pulls, drives, false);
    }
    run_groups(bodies, ties, &[], drives, false);
    let s = driven(bodies, ties, &[], drives);
    let mut left = errors(bodies, ties);
    for d in drives {
        let mut r = vec![];
        s.drive(d, &bodies[d.body].pose, d.relative.map(|r| &bodies[r].pose), &mut r);
        left.push(r.iter().fold(0.0, |m: f64, x| m.max(x.abs())));
    }
    // The worst of them.
    (0..left.len()).filter(|i| left[*i] >= HOLDS).max_by(|a, b| left[*a].total_cmp(&left[*b]))
}

pub fn errors(bodies: &[Rigid], ties: &[Tie]) -> Vec<f64> {
    let s = system(bodies, ties, &[]);
    ties.iter()
        .map(|t| {
            let mut r = vec![];
            s.tie(t, t.a.map(|i| &bodies[i].pose), t.b.map(|i| &bodies[i].pose), &mut r);
            r.iter().fold(0.0, |m: f64, x| m.max(x.abs()))
        })
        .collect()
}

/// Which bodies cannot move at all.
pub fn defined(bodies: &[Rigid], ties: &[Tie]) -> Vec<bool> {
    // Group by group: the work grows with the cube of the unknowns. A group
    // as it was the last time (the same mates, the bodies where they were)
    // has the answer it had.
    thread_local! {
        static KNOWN: std::cell::RefCell<Vec<(u64, Vec<(usize, bool)>)>> = const { std::cell::RefCell::new(vec![]) };
    }
    let l = reach(bodies, ties);
    let mut out: Vec<bool> = bodies.iter().map(|b| b.fixed).collect();
    for (t, _, _) in groups(bodies, ties, &[], &[]) {
        let s = driven_with(bodies, &t, &[], &[], l);
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{t:?}").hash(&mut h);
            for (i, b) in bodies.iter().enumerate().filter(|(i, _)| s.slot[*i].is_some()) {
                i.hash(&mut h);
                for x in b.pose.t.to_array().into_iter().chain(b.pose.q.to_array()) {
                    ((x * 1e6).round() as i64).hash(&mut h);
                }
            }
            h.finish()
        };
        let known = KNOWN.with_borrow(|k| k.iter().find(|x| x.0 == key).map(|x| x.1.clone()));
        let found = known.unwrap_or_else(|| {
            let set: Vec<(usize, bool)> = defined_in(&s, bodies).into_iter().enumerate().filter(|(i, _)| s.slot[*i].is_some()).collect();
            KNOWN.with_borrow_mut(|k| {
                k.push((key, set.clone()));
                if k.len() > 64 {
                    k.remove(0);
                }
            });
            set
        });
        for (i, set) in found {
            out[i] = set;
        }
    }
    out
}

fn defined_in(s: &System, bodies: &[Rigid]) -> Vec<bool> {
    let n = s.n;
    let mut rows: Vec<Vec<f64>> = vec![];
    for (r, cols) in s.rows(bodies) {
        for k in 0..r.len() {
            let mut row = vec![0.0; n];
            for (i, x) in &cols {
                row[*i] = x[k];
            }
            rows.push(row);
        }
    }
    // Reduced row echelon form; an unknown whose row has nothing else is fixed.
    let mut pivots: Vec<(usize, usize)> = vec![];
    let mut at = 0;
    for c in 0..n {
        let Some(p) = (at..rows.len()).max_by(|a, b| rows[*a][c].abs().total_cmp(&rows[*b][c].abs())).filter(|p| rows[*p][c].abs() > 1e-5) else { continue };
        rows.swap(at, p);
        let k = rows[at][c];
        rows[at].iter_mut().for_each(|x| *x /= k);
        let lead = rows[at].clone();
        for (i, row) in rows.iter_mut().enumerate() {
            let f = row[c];
            if i != at && f != 0.0 {
                for j in c..n {
                    row[j] -= f * lead[j];
                }
            }
        }
        pivots.push((c, at));
        at += 1;
    }
    let free: Vec<usize> = (0..n).filter(|c| !pivots.iter().any(|p| p.0 == *c)).collect();
    let set = |c: usize| pivots.iter().find(|p| p.0 == c).is_some_and(|p| free.iter().all(|f| rows[p.1][*f].abs() < 1e-4));
    (0..bodies.len()).map(|i| bodies[i].fixed || s.slot[i].is_some_and(|k| (k..k + 6).all(set))).collect()
}

/// Where the mirror image of a component stands. `middle` is the middle of
/// the part, in its own space.
pub fn mirror_pose(seed: &Pose, plane: (DVec3, DVec3), m: &Mirror, middle: DVec3) -> Pose {
    let (p, n) = plane;
    let image = |v: DVec3| v - n * (2.0 * v.dot(n));
    let place = |x: DVec3| p + image(x - p);
    // Columns of the turn: those of the seed, mirrored, with one of them
    // turned round so that it stays a turn.
    let across = if m.hand { DVec3::X } else { m.across.dir() };
    let col = |e: DVec3| image(seed.dir(e)) * if e == across { -1.0 } else { 1.0 };
    let q = DQuat::from_mat3(&DMat3::from_cols(col(DVec3::X), col(DVec3::Y), col(DVec3::Z))).normalize();
    let t = if m.hand { place(seed.t) } else { place(seed.point(middle)) - q * middle };
    Pose { t, q }
}

/// Where the n-th instance of a pattern stands, given its seed and the axis.
pub fn instance_pose(seed: &Pose, axis: (DVec3, DVec3), p: &Pattern, n: u32) -> Pose {
    let k = p.step * n as f64 * if p.reverse { -1.0 } else { 1.0 };
    if p.circular { seed.moved(axis.0, DQuat::from_axis_angle(axis.1, k.to_radians()), DVec3::ZERO) } else { seed.moved(DVec3::ZERO, DQuat::IDENTITY, axis.1 * k) }
}

/// A rigid move given as the images of X, Y, Z and the origin, as a pose.
pub fn move_pose(m: &[DVec3; 4]) -> Pose {
    Pose { t: m[3], q: DQuat::from_mat3(&DMat3::from_cols(m[0], m[1], m[2])).normalize() }
}

/// A path of curves joined end to end, measured along its length.
#[derive(Clone, Debug)]
pub struct Path {
    pub points: Vec<DVec3>,
    pub closed: bool,
    /// Length up to each point.
    at: Vec<f64>,
    /// Square to the plane it lies in (any one square to it when straight).
    pub normal: DVec3,
}

impl Path {
    /// The pieces (polylines) joined where their ends meet, nearest first.
    pub fn join(pieces: &[Vec<DVec3>]) -> Option<Path> {
        let mut left: Vec<Vec<DVec3>> = pieces.iter().filter(|p| p.len() > 1).cloned().collect();
        if left.is_empty() {
            return None;
        }
        let mut pts = left.remove(0);
        let tol = 1e-3 * (1.0 + pts.iter().map(|p| p.length()).fold(0.0, f64::max));
        while !left.is_empty() {
            let (head, tail) = (pts[0], *pts.last().unwrap());
            // The piece whose end is nearest to one end of the path so far.
            let mut best: Option<(f64, usize, bool, bool)> = None;
            for (i, q) in left.iter().enumerate() {
                let (a, b) = (q[0], *q.last().unwrap());
                for (d, rev, front) in [(tail.distance(a), false, false), (tail.distance(b), true, false), (head.distance(b), false, true), (head.distance(a), true, true)] {
                    if best.is_none_or(|x| d < x.0) {
                        best = Some((d, i, rev, front));
                    }
                }
            }
            let (_, i, rev, front) = best?;
            let mut q = left.remove(i);
            if rev {
                q.reverse();
            }
            if front {
                q.pop();
                q.extend(pts);
                pts = q;
            } else {
                pts.extend(q.into_iter().skip(1));
            }
        }
        pts.dedup_by(|a, b| a.distance(*b) < 1e-9);
        let closed = pts.len() > 2 && pts[0].distance(*pts.last().unwrap()) < tol;
        if closed {
            pts.pop();
        }
        Path::new(pts, closed)
    }

    pub fn new(points: Vec<DVec3>, closed: bool) -> Option<Path> {
        if points.len() < 2 {
            return None;
        }
        let n = points.len();
        let segs = if closed { n } else { n - 1 };
        let mut at = vec![0.0];
        for i in 0..segs {
            at.push(at[i] + points[i].distance(points[(i + 1) % n]));
        }
        if *at.last()? < 1e-9 {
            return None;
        }
        // Newell's normal of the polygon; straight: square to the line.
        let c = points.iter().copied().sum::<DVec3>() / n as f64;
        let mut normal = DVec3::ZERO;
        for i in 0..n {
            normal += (points[i] - c).cross(points[(i + 1) % n] - c);
        }
        if normal.length() < 1e-9 * at.last()?.powi(2) {
            let d = (points[n - 1] - points[0]).normalize_or(DVec3::X);
            normal = d.any_orthonormal_vector();
        }
        Some(Path { points, closed, at, normal: normal.normalize() })
    }

    pub fn length(&self) -> f64 {
        *self.at.last().unwrap_or(&0.0)
    }

    /// The place at length `s` (wrapping round when closed), and the
    /// direction along it there.
    pub fn at(&self, s: f64) -> (DVec3, DVec3) {
        let len = self.length();
        let s = if self.closed { s.rem_euclid(len) } else { s.clamp(0.0, len) };
        let n = self.points.len();
        let i = match self.at.binary_search_by(|x| x.total_cmp(&s)) {
            Ok(i) => i.min(self.at.len() - 2),
            Err(i) => i.saturating_sub(1).min(self.at.len() - 2),
        };
        let (a, b) = (self.points[i], self.points[(i + 1) % n]);
        let span = self.at[i + 1] - self.at[i];
        let t = if span > 0.0 { (s - self.at[i]) / span } else { 0.0 };
        (a.lerp(b, t), (b - a).normalize_or(DVec3::X))
    }

    /// The length at the place nearest to `p`.
    pub fn nearest(&self, p: DVec3) -> f64 {
        let n = self.points.len();
        let mut best = (f64::MAX, 0.0);
        for i in 0..self.at.len() - 1 {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let d = p.distance(a + ab * t);
            if d < best.0 {
                best = (d, self.at[i] + t * (self.at[i + 1] - self.at[i]));
            }
        }
        best.1
    }

    /// The first length after `s` (going forward, or back) whose place is
    /// `chord` away in a straight line from that at `s`: the next pin of a
    /// chain. None past the end of an open path, or after once round.
    pub fn chord_step(&self, s: f64, chord: f64, back: bool) -> Option<f64> {
        let len = self.length();
        let (p, _) = self.at(s);
        let dir = if back { -1.0 } else { 1.0 };
        // Small steps to the first place far enough, then halves of it.
        let fine = (len / 2000.0).min(chord / 20.0).max(1e-6);
        let mut prev = 0.0;
        let mut d = fine;
        while d <= len + fine {
            if !self.closed && !(0.0..=len).contains(&(s + dir * d)) {
                return None;
            }
            if self.at(s + dir * d).0.distance(p) >= chord {
                let (mut lo, mut hi) = (prev, d);
                for _ in 0..40 {
                    let mid = (lo + hi) / 2.0;
                    if self.at(s + dir * mid).0.distance(p) >= chord { hi = mid } else { lo = mid }
                }
                return Some(s + dir * hi);
            }
            prev = d;
            d += fine;
        }
        None
    }

    /// A frame at a place: X along `x`, Z as near the normal as it can be.
    pub fn frame(&self, p: DVec3, x: DVec3) -> Pose {
        let z0 = self.normal - x * self.normal.dot(x);
        let z = z0.try_normalize().unwrap_or_else(|| x.any_orthonormal_vector());
        let y = z.cross(x);
        Pose { t: p, q: DQuat::from_mat3(&DMat3::from_cols(x, y, z)).normalize() }
    }
}

/// The moves of a Curve Driven pattern from the place `s0` on the path:
/// `count - 1` copies `step` apart (spread over the path when `equal`),
/// turned as the curve turns when `turn`, else only moved.
pub fn curve_moves(path: &Path, s0: f64, count: u32, step: f64, equal: bool, turn: bool, back: bool) -> Vec<Pose> {
    let n = count.max(1);
    let len = path.length();
    let step = if equal {
        if path.closed { len / n as f64 } else { (if back { s0 } else { len - s0 }) / (n.saturating_sub(1)).max(1) as f64 }
    } else {
        step
    };
    let dir = if back { -1.0 } else { 1.0 };
    let (p0, d0) = path.at(s0);
    let f0 = path.frame(p0, d0);
    (1..n)
        .map(|k| {
            let (p, d) = path.at(s0 + dir * step * k as f64);
            if turn { path.frame(p, d).then(&f0.inverse()) } else { Pose { t: p - p0, q: DQuat::IDENTITY } }
        })
        .collect()
}

/// The moves of a Chain pattern from the pin at `s0`: each link's pins
/// `pitch` apart on the path, turned along the line between them. `count`
/// links, or as many as go round once when `fill`.
pub fn chain_moves(path: &Path, s0: f64, pitch: f64, count: u32, fill: bool, back: bool) -> Vec<Pose> {
    if pitch <= 1e-9 {
        return vec![];
    }
    let pins = |from: f64| -> Option<(DVec3, DVec3)> {
        let to = path.chord_step(from, pitch, back)?;
        let (a, b) = (path.at(from).0, path.at(to).0);
        Some((a, (b - a).normalize_or(DVec3::X)))
    };
    let Some((p0, d0)) = pins(s0) else { return vec![] };
    let f0 = path.frame(p0, d0);
    let most = if fill { 2000 } else { count.max(1) as usize };
    let len = path.length();
    let mut out = vec![];
    let mut s = s0;
    while out.len() + 1 < most {
        let Some(next) = path.chord_step(s, pitch, back) else { break };
        // Once round: the last link would run over the first.
        let gone = (next - s0).abs();
        if fill && gone + pitch * 0.5 > len {
            break;
        }
        s = next;
        let Some((p, d)) = pins(s) else { break };
        out.push(path.frame(p, d).then(&f0.inverse()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sketches_of_an_assembly() {
        use crate::sketch::Sketch;
        use crate::{FeatureKind, PlaneRef};
        // A file of before has none, and one without them does not say so.
        let mut a = Assembly::new("A");
        assert!(!a.to_json().contains("sketches"));
        assert_eq!(Assembly::from_json(&a.to_json()).unwrap(), a);
        let mut doc = Document::new("A");
        let plane = |doc: &mut Document| doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 5.0, flip: false });
        let (used, _) = (plane(&mut doc), plane(&mut doc));
        let mut s = Sketch::new();
        let (p, q) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::X));
        let e = s.add_line(p, q, false);
        let sketch = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(used), sketch: s });
        // The plane nothing lies on is not kept.
        a.set_sketches(doc);
        assert_eq!(a.sketches.as_ref().unwrap().features.len(), 2);
        let on = |geo| MateRef { comp: None, geo };
        a.mates = vec![Mate { id: 1, name: "Coincident1".into(), kind: MateKind::Coincident, a: on(Geo::SketchLine(sketch, e)), b: on(Geo::Origin), align: true, flip: false, value: 0.0, limit: None, turn: None, held: None, more: None, teeth: (1.0, 1.0), suppressed: false, misaligned: None }];
        let back = Assembly::from_json(&a.to_json()).unwrap();
        assert_eq!((&back.mates[0].a, back.sketches.as_ref().unwrap().features.len()), (&a.mates[0].a, 2));
        // With the sketch go its plane and the mates to it.
        a.delete_sketches(&[sketch]);
        assert!(a.sketches.is_none() && a.mates.is_empty());
    }

    #[test]
    fn paths_join_and_measure() {
        let sq = |a: [f64; 2], b: [f64; 2]| vec![DVec3::new(a[0], a[1], 0.0), DVec3::new(b[0], b[1], 0.0)];
        // A square from its sides, out of order and turned about.
        let p = Path::join(&[sq([0.0, 0.0], [10.0, 0.0]), sq([10.0, 10.0], [0.0, 10.0]), sq([10.0, 10.0], [10.0, 0.0]), sq([0.0, 10.0], [0.0, 0.0])]).unwrap();
        assert!(p.closed);
        assert!((p.length() - 40.0).abs() < 1e-9);
        assert!(p.normal.z.abs() > 0.999);
        assert!(p.nearest(DVec3::new(10.0, 4.0, 0.0)) > 0.0);
        // Four copies spread over it, turned with it: the fourth turns 270°.
        let m = curve_moves(&p, 5.0, 4, 0.0, true, true, false);
        assert_eq!(m.len(), 3);
        for (k, x) in m.iter().enumerate() {
            let turned = x.dir(DVec3::X);
            let want = DQuat::from_rotation_z(p.normal.z.signum() * std::f64::consts::FRAC_PI_2 * (k + 1) as f64) * DVec3::X;
            assert!(turned.distance(want) < 1e-6, "{k} {turned} {want}");
        }
        // Moved only: no turn.
        let m = curve_moves(&p, 0.0, 3, 5.0, false, false, false);
        assert!(m[1].q.angle_between(DQuat::IDENTITY) < 1e-9 && m[1].t.distance(DVec3::new(10.0, 0.0, 0.0)) < 1e-9);
    }

    #[test]
    fn chain_links_round_a_circle() {
        let r = 50.0;
        let pts: Vec<DVec3> = (0..720).map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 720.0;
            DVec3::new(r * a.cos(), r * a.sin(), 0.0)
        }).collect();
        let p = Path::new(pts, true).unwrap();
        // 12 links of a chord of 2 r sin(15°) go round once.
        let pitch = 2.0 * r * (15f64).to_radians().sin();
        let m = chain_moves(&p, 0.0, pitch, 0, true, false);
        assert_eq!(m.len() + 1, 12, "{}", m.len());
        // Each pin stays on the circle.
        let pin = DVec3::new(r, 0.0, 0.0);
        for x in &m {
            assert!((x.point(pin).length() - r).abs() < 0.05, "{}", x.point(pin).length());
        }
        let m = chain_moves(&p, 0.0, pitch, 5, false, false);
        assert_eq!(m.len(), 4);
    }

    fn tie(kind: MateKind, ga: Geom, gb: Geom) -> Tie {
        Tie { a: Some(0), b: Some(1), ga, gb, kind, align: true, flip: false, value: 0.0, limit: None, held: None, more: None, misalign: None, teeth: (1.0, 1.0), from: Default::default(), outline: None }
    }

    fn pair() -> Vec<Rigid> {
        let q = DQuat::from_scaled_axis(DVec3::new(0.3, -0.5, 0.2));
        vec![Rigid { pose: Pose::default(), pivot: DVec3::ZERO, fixed: true }, Rigid { pose: Pose { t: DVec3::new(30.0, 12.0, -7.0), q }, pivot: DVec3::splat(5.0), fixed: false }]
    }

    fn held(bodies: &mut [Rigid], ties: &[Tie]) {
        let e = solve(bodies, ties, &[]);
        assert!(e.iter().all(|x| *x < HOLDS), "{e:?}");
    }

    /// A plane mated to a line that it is along already: the component moves
    /// to it and does not turn (issue 99).
    #[test]
    fn a_plane_goes_to_a_line_upright() {
        let t = [tie(MateKind::Coincident, Geom::Line(DVec3::ZERO, DVec3::X), Geom::Plane(DVec3::ZERO, DVec3::Z))];
        let mut b = pair();
        b[1] = Rigid { pose: Pose { t: DVec3::new(1500.0, 0.0, 500.0), q: DQuat::IDENTITY }, pivot: DVec3::Y * 1500.0, fixed: false };
        held(&mut b, &t);
        assert!(b[1].pose.t.distance(DVec3::X * 1500.0) < 1e-4, "{:?}", b[1].pose);
        assert!(b[1].pose.q.angle_between(DQuat::IDENTITY) < 1e-7);
        // One that is not along it still turns.
        let mut b = pair();
        held(&mut b, &t);
    }

    /// Holes 30 mm apart on the one, 30.4 on the other: as two concentric
    /// mates they cannot both hold; misaligned, the difference goes where
    /// it is asked to, and the axes stay parallel.
    #[test]
    fn misaligned_holes() {
        let hole = |x: f64| Geom::Cylinder(DVec3::X * x, DVec3::Z, 3.0);
        assert!((misalignment(&hole(0.0), &hole(0.0), &hole(30.0), &hole(30.4)).unwrap() - 0.4).abs() < 1e-9);
        let both = [tie(MateKind::Concentric, hole(0.0), hole(0.0)), tie(MateKind::Concentric, hole(30.0), hole(30.4))];
        let mut b = pair();
        let e = solve(&mut b, &both, &[]);
        assert!(e.iter().any(|x| *x >= HOLDS), "{e:?}");
        for (how, first) in [(Misalign::Symmetric, -0.2), (Misalign::AlignThis, 0.0), (Misalign::AlignLinked, -0.4)] {
            let one = Tie { misalign: Some(how), more: Some((hole(30.0), hole(30.4))), ..tie(MateKind::Concentric, hole(0.0), hole(0.0)) };
            assert!(one.suits());
            let mut b = pair();
            held(&mut b, &[one.clone()]);
            let p = b[1].pose;
            // The axes parallel; the first hole where asked, the line between them along X.
            assert!(p.q.mul_vec3(DVec3::Z).distance(DVec3::Z) < 1e-6, "{how:?} {p:?}");
            let (h1, h2) = (p.point(DVec3::ZERO), p.point(DVec3::X * 30.4));
            assert!((h1.x - first).abs() < 1e-6 && h1.y.abs() < 1e-6, "{how:?} {h1}");
            assert!((h2.x - first - 30.4).abs() < 1e-6 && h2.y.abs() < 1e-6, "{how:?} {h2}");
            // Free only along the axes.
            assert_eq!(defined(&b, &[one]), [true, false]);
        }
    }

    /// Three faces of a box against three others: it cannot move.
    #[test]
    fn three_planes() {
        let mut b = pair();
        let ties: Vec<Tie> = [DVec3::X, DVec3::Y, DVec3::Z].into_iter().map(|n| tie(MateKind::Coincident, Geom::Plane(n * 10.0, n), Geom::Plane(DVec3::ZERO, n))).collect();
        held(&mut b, &ties);
        assert!(b[1].pose.t.distance(DVec3::splat(10.0)) < 1e-6, "{:?}", b[1].pose);
        assert_eq!(defined(&b, &ties), [true, true]);
        assert_eq!(defined(&b, &ties[..2]), [true, false]);
    }

    /// A face that looks the wrong way turns around.
    #[test]
    fn opposite() {
        let mut b = pair();
        b[1].pose.q = DQuat::IDENTITY;
        let mut t = tie(MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z));
        t.align = false;
        held(&mut b, &[t]);
        assert!(b[1].pose.dir(DVec3::Z).distance(-DVec3::Z) < 1e-6);
    }

    /// A pin in a hole, on a face: it can only turn. Pulled, it does.
    #[test]
    fn hinge() {
        let mut b = pair();
        let ties = [
            tie(MateKind::Concentric, Geom::Cylinder(DVec3::new(5.0, 5.0, 0.0), DVec3::Z, 3.0), Geom::Cylinder(DVec3::ZERO, DVec3::Z, 2.9)),
            tie(MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z)),
        ];
        held(&mut b, &ties);
        assert_eq!(defined(&b, &ties), [true, false]);
        let tip = DVec3::X * 20.0;
        b[1].pose = Pose { t: DVec3::new(5.0, 5.0, 0.0), q: DQuat::IDENTITY };
        for k in 1..=10 {
            let a = std::f64::consts::FRAC_PI_2 * k as f64 / 10.0;
            let to = DVec3::new(5.0 + 20.0 * a.cos(), 5.0 + 20.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 1, at: tip, to, view: DVec3::ZERO, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{e:?}");
        }
        assert!(b[1].pose.point(tip).distance(DVec3::new(5.0, 25.0, 0.0)) < 1.0, "{:?}", b[1].pose.point(tip));
    }

    /// Seen at an angle, what slides keeps up with the mouse on the screen.
    #[test]
    fn slides_under_the_mouse() {
        let mut b = pair();
        b[1].pose = Pose::default();
        let z = Geom::Line(DVec3::ZERO, DVec3::Z);
        let view = DVec3::new(-1.0, 0.0, -1.0).normalize();
        let right = DVec3::new(1.0, 0.0, -1.0).normalize();
        solve(&mut b, &[tie(MateKind::Concentric, z, z)], &[Pull { body: 1, at: DVec3::ZERO, to: right * 10.0, view, firm: false }]);
        assert!((b[1].pose.t.dot(right) - 10.0).abs() < 0.2, "{:?}", b[1].pose);
    }

    #[test]
    fn values() {
        let mut b = pair();
        let (p, q) = (Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z));
        held(&mut b, &[Tie { value: 25.0, ..tie(MateKind::Distance, p, q) }]);
        assert!((b[1].pose.t.z - 25.0).abs() < 1e-6);
        held(&mut b, &[Tie { value: 25.0, flip: true, ..tie(MateKind::Distance, p, q) }]);
        assert!((b[1].pose.t.z + 25.0).abs() < 1e-6);
        held(&mut b, &[Tie { value: 40.0, ..tie(MateKind::Angle, p, q) }]);
        assert!((b[1].pose.dir(DVec3::Z).z.acos().to_degrees() - 40.0).abs() < 1e-5);
        // Within its limits a mate does not move anything.
        let before = b[1].pose;
        held(&mut b, &[Tie { limit: Some((10.0, 60.0)), ..tie(MateKind::Angle, p, q) }]);
        assert_eq!(before, b[1].pose);
        held(&mut b, &[tie(MateKind::Tangent, p, Geom::Cylinder(DVec3::ZERO, DVec3::X, 4.0))]);
        assert!((b[1].pose.t.z - 4.0).abs() < 1e-6);
    }

    #[test]
    fn angles_one_way_round() {
        let axis = Geom::Cylinder(DVec3::ZERO, DVec3::Z, 5.0);
        let x = Geom::Plane(DVec3::ZERO, DVec3::X);
        let pin = [tie(MateKind::Concentric, axis, axis), tie(MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z))];
        // Where a part turned to `at` ends up, in degrees.
        let end = |at: f64, angle: Tie| {
            let mut b = pair();
            held(&mut b, &pin);
            b[1].pose.q = DQuat::from_rotation_z(at.to_radians());
            held(&mut b, &[pin[0].clone(), pin[1].clone(), angle]);
            assert!(b[1].pose.t.length() < 1e-6 && b[1].pose.dir(DVec3::Z).z > 1.0 - 1e-9, "{:?}", b[1].pose);
            let d = b[1].pose.dir(DVec3::X);
            d.y.atan2(d.x).to_degrees()
        };
        let round = |limit: Option<(f64, f64)>, value: f64, flip: bool, g: Geom| Tie { limit, value, flip, more: Some((Geom::Line(DVec3::ZERO, DVec3::Z), axis)), ..tie(MateKind::Angle, x, g) };
        let near = |a: f64, b: f64| assert!((a - b + 180.0).rem_euclid(360.0) - 180.0 < 1e-3 && (b - a + 180.0).rem_euclid(360.0) - 180.0 < 1e-3, "{a} is not {b}");
        // Counterclockwise from 0 to 90, and clockwise.
        for (flip, side) in [(false, 1.0), (true, -1.0)] {
            let t = || round(Some((0.0, 90.0)), 0.0, flip, x);
            near(end(side * 40.0, t()), side * 40.0);
            near(end(side * 120.0, t()), side * 90.0);
            near(end(side * -30.0, t()), 0.0);
            // More than half way round, and to both sides of zero.
            near(end(side * 200.0, round(Some((30.0, 270.0)), 0.0, flip, x)), side * 200.0);
            near(end(side * 300.0, round(Some((30.0, 270.0)), 0.0, flip, x)), side * 270.0);
            near(end(side * -30.0, round(Some((-45.0, 10.0)), 0.0, flip, x)), side * -30.0);
            near(end(side * -80.0, round(Some((-45.0, 10.0)), 0.0, flip, x)), side * -45.0);
            // One angle.
            near(end(0.0, round(None, 250.0, flip, x)), side * 250.0);
            // Starting from where the directions point the same or opposite way.
            near(end(180.0, round(None, 45.0, flip, x)), side * 45.0);
        }
        // A line against a plane.
        near(end(20.0, round(Some((60.0, 100.0)), 0.0, false, Geom::Line(DVec3::ZERO, DVec3::X))), 150.0);
        // In line to begin with, or opposite, without a way round.
        for (at, value) in [(0.0, 30.0), (180.0, 90.0)] {
            let a = end(at, Tie { limit: Some((30.0, 90.0)), ..tie(MateKind::Angle, x, x) });
            near(a.abs(), value);
        }
        // Without a way round, as ever: either side will do.
        near(end(-40.0, Tie { limit: Some((0.0, 90.0)), ..tie(MateKind::Angle, x, x) }), -40.0);
        // Free within the limits.
        let mut b = pair();
        held(&mut b, &pin);
        b[1].pose.q = DQuat::from_rotation_z(0.5);
        assert_eq!(defined(&b, &[pin[0].clone(), pin[1].clone(), round(Some((0.0, 90.0)), 0.0, false, x)]), [true, false]);
    }

    #[test]
    fn concentric_lock_rotation() {
        let mut b = pair();
        let line = Geom::Cylinder(DVec3::ZERO, DVec3::Z, 5.0);
        let ties = vec![tie(MateKind::Concentric, line, line), tie(MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z))];
        held(&mut b, &ties);
        // Free to turn about its axis, then not.
        assert_eq!(defined(&b, &ties), [true, false]);
        let h = b[1].pose.within(&b[0].pose);
        let mut locked = ties.clone();
        locked[0].held = Some(h);
        assert_eq!(defined(&b, &locked), [true, true]);
        let before = b[1].pose;
        b[1].pose.q = DQuat::from_rotation_z(0.4) * b[1].pose.q;
        held(&mut b, &locked);
        assert!(b[1].pose.q.angle_between(before.q) < 1e-4, "{:?}", b[1].pose);
    }

    #[test]
    fn lock_and_conflict() {
        let mut b = pair();
        let h = Pose { t: DVec3::new(1.0, 2.0, 3.0), q: DQuat::from_rotation_z(0.7) };
        let f = Geom::Frame(Pose::default());
        let lock = Tie { held: Some(h), ..tie(MateKind::Lock, f, f) };
        held(&mut b, &[lock.clone()]);
        assert!(b[1].pose.t.distance(h.t) < 1e-6);
        assert_eq!(defined(&b, &[lock.clone()]), [true, true]);
        let far = tie(MateKind::Coincident, Geom::Point(DVec3::ZERO), Geom::Point(DVec3::ZERO));
        assert!(solve(&mut b, &[lock, far], &[]).iter().any(|e| *e > HOLDS));
    }

    /// A tab in the middle of a slot.
    #[test]
    fn width() {
        let mut b = pair();
        let f = |x: f64, s: f64| Geom::Plane(DVec3::X * x, DVec3::X * s);
        // The walls of the slot face each other; those of the tab do not.
        let t = Tie { align: false, more: Some((f(30.0, -1.0), f(4.0, 1.0))), ..tie(MateKind::Width, f(10.0, 1.0), f(0.0, -1.0)) };
        held(&mut b, &[t]);
        assert!((b[1].pose.point(DVec3::X * 2.0).x - 20.0).abs() < 1e-6);
    }

    /// Two hinged wheels; pulling one turns the other the opposite way.
    #[test]
    fn gears() {
        let wheel = |x: f64| Rigid { pose: Pose { t: DVec3::X * x, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false };
        let mut b = vec![wheel(0.0), wheel(30.0)];
        let z = Geom::Line(DVec3::ZERO, DVec3::Z);
        let floor = Geom::Plane(DVec3::ZERO, DVec3::Z);
        let on = |i: usize, kind: MateKind, gb: Geom, ga: Geom| Tie { a: None, b: Some(i), ..tie(kind, ga, gb) };
        let mut ties = vec![];
        for i in 0..2 {
            ties.push(on(i, MateKind::Concentric, z, Geom::Line(DVec3::X * 30.0 * i as f64, DVec3::Z)));
            ties.push(on(i, MateKind::Coincident, floor, floor));
        }
        ties.push(Tie { teeth: (20.0, 10.0), ..tie(MateKind::Gear, z, z) });
        for k in 1..=30 {
            let gear = ties.len() - 1;
            ties[gear].from = (b[0].pose, b[1].pose);
            let a = k as f64 * 0.1;
            let to = DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 0, at: DVec3::X * 10.0, to, view: DVec3::ZERO, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{k}: {e:?}");
        }
        let at = |i: usize| b[i].pose.dir(DVec3::X);
        let (x, y) = (at(0).y.atan2(at(0).x), at(1).y.atan2(at(1).x));
        assert!((x - 3.0).abs() < 0.05, "{x}");
        assert!((DVec2::from_angle(-2.0 * x) - DVec2::from_angle(y)).length() < 1e-3, "{x} {y}");
    }

    /// A planetary set: ring 60 held, sun 12 turned, a planet 24 on the
    /// carrier. The carrier goes a sixth as fast as the sun, the planet a
    /// quarter as fast the other way; neither mate slips as the line
    /// between the planet and the middle goes round.
    #[test]
    fn planetary_gears() {
        let body = |x: f64| Rigid { pose: Pose { t: DVec3::X * x, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false };
        // Sun, carrier, planet.
        let mut b = vec![body(0.0), body(0.0), body(18.0)];
        let z = Geom::Line(DVec3::ZERO, DVec3::Z);
        let floor = Geom::Plane(DVec3::ZERO, DVec3::Z);
        let on = |i: usize, kind: MateKind, gb: Geom, ga: Geom| Tie { a: None, b: Some(i), ..tie(kind, ga, gb) };
        let mut ties = vec![];
        for i in 0..3 {
            ties.push(on(i, MateKind::Coincident, floor, floor));
        }
        ties.push(on(0, MateKind::Concentric, z, z));
        ties.push(on(1, MateKind::Concentric, z, z));
        ties.push(Tie { a: Some(1), b: Some(2), ..tie(MateKind::Concentric, Geom::Line(DVec3::X * 18.0, DVec3::Z), z) });
        let sun = ties.len();
        ties.push(Tie { a: Some(0), b: Some(2), teeth: (12.0, 24.0), ..tie(MateKind::Gear, z, z) });
        // The ring is the assembly itself: internal teeth turn the same way.
        let ring = ties.len();
        ties.push(Tie { a: Some(2), b: None, teeth: (24.0, 60.0), flip: true, ..tie(MateKind::Gear, z, z) });
        let angle = |r: &Rigid| {
            let d = r.pose.dir(DVec3::X);
            d.y.atan2(d.x)
        };
        let mut turns = [0.0; 3];
        for k in 1..=30 {
            ties[sun].from = (b[0].pose, b[2].pose);
            ties[ring].from = (b[2].pose, Pose::default());
            let before: Vec<f64> = b.iter().map(angle).collect();
            let a = k as f64 * 0.1;
            let to = DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 0, at: DVec3::X * 10.0, to, view: DVec3::ZERO, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{k}: {e:?}");
            for i in 0..3 {
                let d = angle(&b[i]) - before[i];
                turns[i] += (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            }
            assert!((turns[1] - turns[0] / 6.0).abs() < 1e-3, "{k}: carrier {turns:?}");
            assert!((turns[2] + turns[0] / 4.0).abs() < 1e-3, "{k}: planet {turns:?}");
            // The planet stays on its pin.
            let c = b[1].pose.point(DVec3::X * 18.0);
            assert!(c.distance(b[2].pose.t) < 1e-4, "{k}");
        }
        assert!((turns[0] - 3.0).abs() < 0.05, "{turns:?}");
    }

    /// The whole planetary set dragged by the mouse, as the assembly does it
    /// (soft pulls in the plane of the view, the gears counted on from the
    /// last step): the carrier, the sun or a planet. Every step holds and
    /// the teeth stay in mesh: carrier a sixth of the sun, planets −1/4.
    #[test]
    fn dragging_a_planetary_set() {
        let body = |t: DVec3, fixed: bool| Rigid { pose: Pose { t, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed };
        let planets: Vec<DVec3> = [90.0f64, 210.0, 330.0].iter().map(|d| DVec3::new(18.0 * d.to_radians().cos(), 18.0 * d.to_radians().sin(), 0.0)).collect();
        let fresh = || {
            let mut b = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(DVec3::ZERO, false)];
            b.extend(planets.iter().map(|p| body(*p, false)));
            for (i, r) in b.iter_mut().enumerate() {
                // As components: turned about their middles.
                r.pivot = if i == 2 { DVec3::Z * 40.0 } else { DVec3::Z * 5.0 };
            }
            b
        };
        let z = Geom::Line(DVec3::ZERO, DVec3::Z);
        let floor = Geom::Plane(DVec3::ZERO, DVec3::Z);
        let pair = |a: usize, b: usize, kind: MateKind, ga: Geom, gb: Geom| Tie { a: Some(a), b: Some(b), ..tie(kind, ga, gb) };
        let mut ties = vec![];
        for i in 1..3 + planets.len() {
            ties.push(pair(0, i, MateKind::Coincident, floor, floor));
        }
        ties.push(pair(0, 1, MateKind::Concentric, z, z));
        ties.push(pair(0, 2, MateKind::Concentric, z, z));
        for (k, p) in planets.iter().enumerate() {
            ties.push(pair(2, 3 + k, MateKind::Concentric, Geom::Line(*p, DVec3::Z), z));
            ties.push(Tie { teeth: (12.0, 24.0), ..pair(1, 3 + k, MateKind::Gear, z, z) });
            ties.push(Tie { teeth: (24.0, 60.0), flip: true, ..pair(3 + k, 0, MateKind::Gear, z, z) });
        }
        let angle = |r: &Rigid| {
            let d = r.pose.dir(DVec3::X);
            d.y.atan2(d.x)
        };
        let view = DVec3::new(-1.0, -1.0, -1.0).normalize();
        // Which body is pulled, by a point of it how far out, and how far round a step.
        for (who, reach, step) in [(2usize, 25.0, 0.05), (2, 25.0, 0.15), (2, 25.0, 0.4), (1, 6.0, 0.3), (1, 6.0, 1.0), (3, 12.0, 0.2), (3, 12.0, 0.6)] {
            let mut b = fresh();
            let mut turns = [0.0; 6];
            let start = b[who].pose.point(DVec3::X * reach);
            let centre = if who == 3 { b[3].pose.t } else { DVec3::ZERO };
            for k in 1..=20 {
                for t in ties.iter_mut() {
                    let at = |i: Option<usize>| i.map_or(Pose::default(), |i| b[i].pose);
                    t.from = (at(t.a), at(t.b));
                }
                let before: Vec<f64> = b.iter().map(angle).collect();
                let a = k as f64 * step;
                let n = b.len();
                let to = centre + DQuat::from_rotation_z(a) * (start - centre);
                let pull = Pull { body: who, at: DVec3::X * reach, to, view, firm: false };
                let e = solve(&mut b, &ties, &[pull]);
                assert!(e.iter().all(|x| *x < HOLDS), "body {who}, step {step}, {k}: {e:?}");
                for i in 0..n {
                    let d = angle(&b[i]) - before[i];
                    turns[i] += (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                }
                assert!((turns[2] - turns[1] / 6.0).abs() < 1e-3, "body {who}, step {step}, {k}: carrier {turns:?}");
                for p in 3..n {
                    assert!((turns[p] + turns[1] / 4.0).abs() < 1e-3, "body {who}, step {step}, {k}: planet {turns:?}");
                }
            }
            assert!(turns[1].abs() > 0.5, "body {who}: nothing turned {turns:?}");
        }
    }

    /// A bevel pair: axes across each other. The ratio holds all the way
    /// round, without jumps.
    #[test]
    fn crossed_gears() {
        let wheel = |t: DVec3| Rigid { pose: Pose { t, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false };
        let at = DVec3::new(30.0, 0.0, 20.0);
        let mut b = vec![wheel(DVec3::ZERO), wheel(at)];
        let on = |i: usize, kind: MateKind, gb: Geom, ga: Geom| Tie { a: None, b: Some(i), ..tie(kind, ga, gb) };
        let ties0 = vec![
            on(0, MateKind::Concentric, Geom::Line(DVec3::ZERO, DVec3::Z), Geom::Line(DVec3::ZERO, DVec3::Z)),
            on(0, MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, DVec3::Z)),
            on(1, MateKind::Concentric, Geom::Line(DVec3::ZERO, DVec3::X), Geom::Line(at, DVec3::X)),
            on(1, MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::X), Geom::Plane(at, DVec3::X)),
        ];
        let mut ties = ties0.clone();
        ties.push(Tie { teeth: (20.0, 10.0), ..tie(MateKind::Gear, Geom::Line(DVec3::ZERO, DVec3::Z), Geom::Line(DVec3::ZERO, DVec3::X)) });
        let gear = ties.len() - 1;
        let mut total = 0.0;
        for k in 1..=30 {
            // As a motion study does: counted from where the last step left them.
            ties[gear].from = (b[0].pose, b[1].pose);
            let a = k as f64 * 0.1;
            let to = DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 0, at: DVec3::X * 10.0, to, view: DVec3::ZERO, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{k}: {e:?}");
            total += turned(&b[1].pose, &ties[gear].from.1, DVec3::X);
            // Twice as far round, about its own axis.
            assert!((total.abs() - 2.0 * a).abs() < 1e-3, "{k}: {total}");
        }
    }

    /// Replace Components: one of two, then all of them.
    #[test]
    fn replace_components() {
        let mut a = Assembly::new("a");
        let bolt = a.add_part(Document::new("Bolt"), Some("/x/Bolt.mendy".into()));
        let pin = a.add_part(Document::new("Pin"), Some("/x/Pin.mendy".into()));
        let one = a.add_comp(bolt, Pose::default());
        let two = a.add_comp(bolt, Pose { t: DVec3::new(50.0, 0.0, 0.0), q: DQuat::IDENTITY });
        a.add_comp(pin, Pose::default());
        assert_eq!(a.replace_comps(&[two], pin, false), vec![two]);
        assert_eq!(a.comp(two).unwrap().part, pin);
        assert_eq!(a.comp(two).unwrap().pose.t.x, 50.0, "it stays where it is");
        assert_eq!(a.comp(two).unwrap().number, 2, "Pin<2>");
        assert_eq!(a.comp(one).unwrap().part, bolt);
        // All of them: no component uses the bolt, and it goes.
        let nut = a.add_part(Document::new("Nut"), Some("/x/Nut.mendy".into()));
        a.add_comp(nut, Pose::default());
        let changed = a.replace_comps(&[one], nut, true);
        assert_eq!(changed, vec![one]);
        assert!(a.slot(bolt).is_none());
        let changed = a.replace_comps(&[two], nut, true);
        assert_eq!(changed.len(), 2, "both pins");
        assert!(a.slot(pin).is_none());
        assert_eq!(a.comps.iter().filter(|c| c.part == nut).count(), 4);
    }

    /// Pack and Go: every file once, renamed, and the paths pointing to them.
    #[test]
    fn pack_and_go() {
        let mut sub = Assembly::new("Wheel");
        let rim = sub.add_part(Document::new("Rim"), Some("/a/b/Rim.mendy".into()));
        sub.add_comp(rim, Pose::default());
        let mut a = Assembly::new("Cart");
        let frame = a.add_part(Document::new("Frame"), Some("/a/Frame.mendy".into()));
        let other = a.add_part(Document::new("Frame"), Some("/c/Frame.mendy".into()));
        let wheel = a.add_sub(sub, Some("/a/Wheel.mendyasm".into()));
        let virt = a.add_part(Document::new("Plate"), None);
        for p in [frame, other, wheel, wheel, virt] {
            a.add_comp(p, Pose::default());
        }
        let files = a.pack("Cart", "", "-v2", "/out");
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["Cart-v2.mcasm", "Frame-v2.mcpart", "Frame-v2 (2).mcpart", "Rim-v2.mcpart", "Wheel-v2.mcasm"]);
        let top = Assembly::from_json(&files[0].1).unwrap();
        let path = |id: u32| top.slot(id).and_then(|s| s.path.clone());
        assert_eq!(path(frame).as_deref(), Some(std::path::Path::new("/out").join("Frame-v2.mcpart").to_string_lossy().as_ref()));
        assert!(path(other).unwrap().ends_with("Frame-v2 (2).mcpart"));
        assert_eq!(path(virt), None, "a virtual part stays in the assembly");
        let w = top.slot(wheel).and_then(|s| s.sub.clone()).unwrap();
        assert!(w.parts[0].path.as_deref().unwrap().ends_with("Rim-v2.mcpart"));
        // In a zip: bare names.
        let zipped = a.pack("Cart", "x_", "", "");
        let top = Assembly::from_json(&zipped[0].1).unwrap();
        assert_eq!(top.slot(frame).and_then(|s| s.path.clone()).as_deref(), Some("x_Frame.mcpart"));
    }

    /// A lead screw: turning it in a fixed nut moves it a pitch per turn.
    #[test]
    fn screw_rack_hinge_and_slot() {
        let z = Geom::Line(DVec3::ZERO, DVec3::Z);
        let fixed = Rigid { pose: Pose::default(), pivot: DVec3::ZERO, fixed: true };
        let free = |t: DVec3| Rigid { pose: Pose { t, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false };
        // Screw, pitch 2: three radians move it 2·3/2π along the axis.
        let mut b = vec![fixed, free(DVec3::ZERO)];
        let mut ties = vec![Tie { value: 2.0, ..tie(MateKind::Screw, z, z) }];
        for k in 1..=30 {
            ties[0].from = (b[0].pose, b[1].pose);
            let a = k as f64 * 0.1;
            let to = DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 1, at: DVec3::X * 10.0, to, view: DVec3::Z, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{k}: {e:?}");
        }
        let turn = { let x = b[1].pose.dir(DVec3::X); x.y.atan2(x.x) };
        assert!((turn - 3.0).abs() < 0.05, "{turn}");
        assert!((b[1].pose.t.z.abs() - 2.0 * turn / std::f64::consts::TAU).abs() < 1e-3, "{:?}", b[1].pose.t);
        assert!(b[1].pose.t.truncate().length() < 1e-6);
        // Rack and pinion, diameter 20: the rack runs 10 a radian.
        let mut b = vec![free(DVec3::new(0.0, -10.0, 0.0)), free(DVec3::ZERO)];
        let floor = Geom::Plane(DVec3::ZERO, DVec3::Z);
        let on = |i: usize, kind: MateKind, ga: Geom, gb: Geom| Tie { a: None, b: Some(i), ..tie(kind, ga, gb) };
        let mut ties = vec![
            on(0, MateKind::Coincident, Geom::Plane(DVec3::new(0.0, -10.0, 0.0), DVec3::Y), Geom::Plane(DVec3::ZERO, DVec3::Y)),
            on(0, MateKind::Coincident, floor, floor),
            on(0, MateKind::Parallel, Geom::Line(DVec3::ZERO, DVec3::X), Geom::Line(DVec3::ZERO, DVec3::X)),
            on(1, MateKind::Concentric, z, z),
            on(1, MateKind::Coincident, floor, floor),
            Tie { value: 20.0, ..tie(MateKind::RackPinion, Geom::Line(DVec3::ZERO, DVec3::X), z) },
        ];
        for k in 1..=10 {
            ties[5].from = (b[0].pose, b[1].pose);
            let a = k as f64 * 0.1;
            let to = DVec3::new(10.0 * a.cos(), 10.0 * a.sin(), 0.0);
            let e = solve(&mut b, &ties, &[Pull { body: 1, at: DVec3::X * 10.0, to, view: DVec3::ZERO, firm: false }]);
            assert!(e.iter().all(|x| *x < HOLDS), "{k}: {e:?}");
        }
        let turn = { let x = b[1].pose.dir(DVec3::X); x.y.atan2(x.x) };
        assert!((turn - 1.0).abs() < 0.05, "{turn}");
        assert!((b[0].pose.t.x.abs() - 10.0 * turn).abs() < 1e-3, "{:?}", b[0].pose.t);
        // A hinge: on the axis and against the face, yet free to swing.
        let mut b = pair();
        let ties = [Tie { more: Some((Geom::Plane(DVec3::ZERO, DVec3::Z), Geom::Plane(DVec3::ZERO, -DVec3::Z))), ..tie(MateKind::Hinge, z, z) }];
        held(&mut b, &ties);
        let p = b[1].pose;
        assert!(p.point(DVec3::ZERO).truncate().length() < 1e-6 && p.point(DVec3::ZERO).z.abs() < 1e-6, "{p:?}");
        assert!(p.dir(DVec3::Z).dot(DVec3::Z).abs() > 1.0 - 1e-9);
        assert_eq!(defined(&b, &ties), [true, false]);
        // A pin in a slot 10 wide along X: across it, in the middle.
        let mut b = pair();
        let ties = [Tie { more: Some((Geom::Plane(DVec3::new(0.0, 5.0, 0.0), -DVec3::Y), z)), ..tie(MateKind::Slot, Geom::Plane(DVec3::new(0.0, -5.0, 0.0), DVec3::Y), z) }];
        held(&mut b, &ties);
        let p = b[1].pose;
        assert!(p.point(DVec3::ZERO).y.abs() < 1e-6, "{p:?}");
        assert!(p.dir(DVec3::Z).dot(DVec3::Y).abs() < 1e-6);
    }

    /// An eccentric disc lifts a flat follower, and a roller.
    #[test]
    fn cam() {
        let pts: Vec<DVec3> = (0..360).map(|i| DVec3::new(5.0 + 10.0 * (i as f64).to_radians().cos(), 10.0 * (i as f64).to_radians().sin(), 0.0)).collect();
        let outline = Some(Arc::new(Outline::new(&pts, DVec3::Z)));
        for (gb, rest) in [(Geom::Plane(DVec3::ZERO, -DVec3::Y), 0.0), (Geom::Cylinder(DVec3::ZERO, DVec3::Z, 2.0), 2.0)] {
            let mut b = vec![Rigid { pose: Pose::default(), pivot: DVec3::ZERO, fixed: true }, Rigid { pose: Pose { t: DVec3::Y * 30.0, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false }];
            let mut ties = vec![Tie { outline: outline.clone(), ..tie(MateKind::Cam, Geom::Line(DVec3::ZERO, DVec3::Z), gb) }];
            for n in [DVec3::X, DVec3::Z] {
                ties.push(Tie { a: None, ..tie(MateKind::Coincident, Geom::Plane(DVec3::ZERO, n), Geom::Plane(DVec3::ZERO, n)) });
            }
            for deg in [0.0f64, 45.0, 90.0, 200.0] {
                b[0].pose.q = DQuat::from_rotation_z(deg.to_radians());
                held(&mut b, &ties);
                let c = DVec2::from_angle(deg.to_radians()) * 5.0;
                let want = if rest == 0.0 { c.y + 10.0 } else { c.y + (144.0 - c.x * c.x).sqrt() };
                assert!((b[1].pose.t.y - want).abs() < 2e-2, "{deg} {rest}: {} {want}", b[1].pose.t.y);
            }
        }
    }

    #[test]
    fn mirrored_components() {
        let seed = Pose { t: DVec3::new(20.0, 3.0, 1.0), q: DQuat::from_scaled_axis(DVec3::new(0.2, 0.5, -0.4)) };
        let plane = (DVec3::X * 2.0, DVec3::X);
        let plane_ref = MateRef { comp: None, geo: Geo::Plane(StdPlane::Right) };
        let m = Mirror { plane: plane_ref, hand: true, across: StdAxis::X, files: Default::default() };
        let p = mirror_pose(&seed, plane, &m, DVec3::ZERO);
        let v = DVec3::new(4.0, -7.0, 9.0);
        // Opposite hand: every point is where the mirror shows it.
        let image = |x: DVec3| DVec3::new(4.0 - x.x, x.y, x.z);
        assert!(p.point(DVec3::new(-v.x, v.y, v.z)).distance(image(seed.point(v))) < 1e-9);
        // A part symmetric about z = 5: likewise.
        let p = mirror_pose(&seed, plane, &Mirror { hand: false, across: StdAxis::Z, ..m.clone() }, DVec3::new(1.0, 1.0, 5.0));
        assert!(p.point(DVec3::new(v.x, v.y, 10.0 - v.z)).distance(image(seed.point(v))) < 1e-9);
        // Mirroring a pose: the same as mirroring what it places.
        let f = seed.flipped();
        let x = |p: DVec3| DVec3::new(-p.x, p.y, p.z);
        assert!(f.point(x(v)).distance(x(seed.point(v))) < 1e-9);
    }

    #[test]
    fn properties_of_a_part_from_a_file() {
        let prop = |v: &str| vec![crate::config::Prop { name: "PartNo".into(), value: v.into() }];
        let mut doc = Document::new("Valve");
        doc.set_prop("PartNo", "V-0");
        doc.set_prop("Vendor", "ACME");
        let path = || Some("/lib/Valve.mcpart".to_string());
        let mut a = Assembly::new("Plant");
        let part = a.add_part(doc.clone(), path());
        let c: Vec<u32> = (0..4).map(|_| a.add_comp(part, Pose::default())).collect();
        a.set_props(c[1], prop("V-7"));
        a.set_props(c[2], prop("V-7"));
        let of = |a: &Assembly, c: u32| a.slot(a.comp(c).unwrap().part).unwrap().clone();
        assert_eq!(a.parts.len(), 2);
        assert_eq!(of(&a, c[1]).id, of(&a, c[2]).id);
        assert_eq!((of(&a, c[0]).prop("partno").unwrap(), of(&a, c[1]).prop("partno").unwrap()), ("V-0".into(), "V-7".into()));
        assert_eq!(of(&a, c[1]).prop("Vendor").unwrap(), "ACME");
        // The file's own are not touched, and names stay one of a kind.
        assert_eq!(*of(&a, c[1]).doc, doc);
        a.add_comp(of(&a, c[1]).id, Pose::default());
        assert_eq!(a.add_part(doc.clone(), path()), part);
        a.add_comp(part, Pose::default());
        let mut names: Vec<String> = a.comps.iter().map(|c| a.comp_name(c.id)).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 6);
        assert_eq!(Assembly::from_json(&a.to_json()).unwrap(), a);
        // Taken back: the parts are one again.
        for id in a.comps.iter().map(|c| c.id).collect::<Vec<_>>() {
            a.set_props(id, vec![]);
        }
        assert_eq!(a.parts.len(), 1);
    }

    #[test]
    fn subassemblies() {
        let mut inner = Assembly::new("Inner");
        let part = inner.add_part(Document::new("P"), Some("/p.mendy".into()));
        inner.add_comp(part, Pose::default());
        let mut a = Assembly::new("Outer");
        let sub = a.add_sub(inner, Some("/inner.mendyasm".into()));
        let c = a.add_comp(sub, Pose::default());
        assert_eq!(a.comp_name(c), "Inner<1>");
        assert!(a.uses_file("/inner.mendyasm") && !a.uses_file("/p.mendy"));
        assert_eq!(Assembly::from_json(&a.to_json()).unwrap(), a);
        let new = Slot { id: 9, path: Some("/p.mendy".into()), doc: Arc::new(Document::new("Q")), sub: None, mirror_of: None, made_from: None, hardware: None, config: None, props: vec![], dirty: true };
        a.spread(&new);
        assert_eq!(a.slot(sub).unwrap().sub.as_ref().unwrap().parts[0].doc.name, "Q");
        // Mirrored, the part stays while its opposite is used.
        let id = a.new_id();
        let m = Mirror { plane: MateRef { comp: None, geo: Geo::Plane(StdPlane::Right) }, hand: true, across: StdAxis::X, files: Default::default() };
        a.patterns.push(Pattern { id, name: "MirrorComponent1".into(), circular: false, along: Along::Std(StdAxis::X), reverse: false, step: 1.0, count: 2, seeds: vec![c], mirror: Some(m), driven: None });
        a.sync_pattern(id);
        assert_eq!((a.comps.len(), a.parts.len()), (2, 2));
        assert_eq!(a.source(a.comps[1].part).map(|s| (s.0.id, s.1)), Some((sub, true)));
    }

    /// An opposite hand whose link is broken is kept as it is when the
    /// mirror is worked out again, and is built from its own features.
    #[test]
    fn opposite_hand_unlinked() {
        let mut a = Assembly::new("A");
        let part = a.add_part(Document::new("Bracket"), Some("/b.mendy".into()));
        let c = a.add_comp(part, Pose::default());
        let id = a.new_id();
        let files = HandFiles { suffix: true, text: "-L".into(), ..Default::default() };
        let m = Mirror { plane: MateRef { comp: None, geo: Geo::Plane(StdPlane::Right) }, hand: true, across: StdAxis::X, files };
        a.patterns.push(Pattern { id, name: "MirrorComponent1".into(), circular: false, along: Along::Std(StdAxis::X), reverse: false, step: 1.0, count: 2, seeds: vec![c], mirror: Some(m), driven: None });
        a.sync_pattern(id);
        let hand = a.comps[1].part;
        assert_eq!(a.slot(hand).unwrap().doc.name, "Bracket-L");
        assert!(a.unlink_hand(hand, Document::new("Bracket-L"), Some("/b-L.mendy".into())));
        assert_eq!(a.source(hand).map(|s| (s.0.id, s.1)), Some((hand, false)));
        a.sync_pattern(id);
        assert_eq!((a.comps[1].part, a.parts.len()), (hand, 2));
        assert_eq!(Assembly::from_json(&a.to_json()).unwrap(), a);
    }

    #[test]
    fn saved_and_deleted() {
        let mut a = Assembly::new("A");
        let part = a.add_part(Document::new("P"), None);
        let x = a.add_comp(part, Pose::default());
        let y = a.add_comp(part, Pose::default());
        assert_eq!((a.comp_name(x), a.comp_name(y)), ("P<1>".to_string(), "P<2>".to_string()));
        assert!(a.comps[0].fixed && !a.comps[1].fixed);
        let id = a.new_id();
        a.patterns.push(Pattern { id, name: "LocalLPattern1".into(), circular: false, along: Along::Std(StdAxis::X), reverse: false, step: 10.0, count: 4, seeds: vec![y], mirror: None, driven: None });
        a.sync_pattern(id);
        assert_eq!(a.comps.len(), 5);
        assert_eq!(Assembly::from_json(&a.to_json()).unwrap(), a);
        a.delete_comp(y);
        assert_eq!((a.comps.len(), a.patterns.len()), (1, 0));
    }
}
