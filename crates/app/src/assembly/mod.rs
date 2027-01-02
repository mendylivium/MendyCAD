//! Assemblies: the document that is open, its components, mates and files.

pub mod fasten;
pub mod groups;
mod forces;
pub mod pack;
mod input;
pub mod layout;
mod motion;
mod motion_ui;
mod moving;
mod spring;
mod ui;
mod video;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::{Color, Vec2};
use mendy_document::assembly::*;
use mendy_document::sketch::EdgeSpot;
use mendy_document::*;
use mendy_kernel::assembly::{Label, compose};
use mendy_kernel::{BuildOutput, Kernel};

use crate::commands::{self, ViewRequest};
use crate::platform;
use crate::state::{Cad, Sel};

pub use input::assembly_input;
pub use ui::tree;
pub use moving::{movable_under, moves_by_hand, start_move};
#[cfg(test)]
pub use moving::{How as MoveHow, set_for_tests as move_for_tests};
pub use motion::{arrows, set_study, sync, tick};
// For the AI tools and the tests, which the browser does not have.
#[cfg(not(target_arch = "wasm32"))]
pub use motion::{add_key, add_motor, calculate_now, motor_ref, show_time};
#[cfg(not(target_arch = "wasm32"))]
pub use motion::places_at;
pub use forces::{add_force, new_force, set_physics, took};
pub use motion_ui::{motion_panel, tabs};
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
pub use spring::{STEEL as SPRING_STEEL, add as add_spring, fresh as new_spring, state as springs_now};
pub use video::record;

/// Bring the first motion study to the front (automation).
#[cfg(not(target_arch = "wasm32"))]
pub fn open_first_study(cad: &mut Cad) {
    let first = cad.asm.as_ref().and_then(|a| a.a.studies.first()).map(|s| s.id);
    if first.is_some() {
        motion::open(cad, first);
    }
}

/// Save the motion study of the open assembly as a video (test hook and
/// automation): all of it, 30 frames a second, the size on the screen.
#[cfg(not(target_arch = "wasm32"))]
pub fn record_video(cad: &mut Cad, path: std::path::PathBuf) {
    let format = if video::encoder().is_some() && path.extension().is_some_and(|e| e == "mp4") { video::Format::Mp4 } else { video::Format::Gif };
    video::ask(cad, video::Wish { format, fps: 30.0, from: 0.0, to: 3600.0, scale: 1.0, path });
}
use motion::After;
pub use ui::{bars, overlays, panel, plugin_menu, plugin_row};

/// What the Mate command is making.
#[derive(Clone, Debug)]
struct MateDraft {
    editing: Option<u32>,
    kind: MateKind,
    /// The kind was chosen by hand.
    chosen: bool,
    refs: Vec<(MateRef, Sel)>,
    align: bool,
    flip: bool,
    value: f64,
    limits: bool,
    limit: (f64, f64),
    /// Angle: measured one way round this axis; see [`Mate::turn`].
    turn: Option<DVec3>,
    held: Option<Pose>,
    teeth: (f64, f64),
    /// Concentric: it may not turn about the axis.
    lock_rot: bool,
    /// Coincident of two coordinate systems (or origins): their axes too.
    axes: bool,
    /// Concentric: holes out of line with those of another concentric mate.
    misaligned: Option<Misaligned>,
    /// The pop-up toolbar near the mouse, once both are picked in the view.
    pop: Option<bevy_egui::egui::Pos2>,
    pop_ask: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repeat {
    Linear,
    Circular,
    Mirror,
    /// Follows a pattern of a part.
    FeatureDriven,
    SketchDriven,
    CurveDriven,
    Chain,
}

impl Repeat {
    const ALL: [Repeat; 7] = [Repeat::Linear, Repeat::Circular, Repeat::FeatureDriven, Repeat::SketchDriven, Repeat::CurveDriven, Repeat::Chain, Repeat::Mirror];

    fn of(p: &Pattern) -> Repeat {
        match &p.driven {
            Some(Driven::Feature { .. }) => Repeat::FeatureDriven,
            Some(Driven::Sketch { .. }) => Repeat::SketchDriven,
            Some(Driven::Curve { .. }) => Repeat::CurveDriven,
            Some(Driven::Chain { .. }) => Repeat::Chain,
            None if p.mirror.is_some() => Repeat::Mirror,
            None if p.circular => Repeat::Circular,
            None => Repeat::Linear,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Repeat::Linear => "Linear Component Pattern",
            Repeat::Circular => "Circular Component Pattern",
            Repeat::Mirror => "Mirror Components",
            Repeat::FeatureDriven => "Pattern Driven Component Pattern",
            Repeat::SketchDriven => "Sketch Driven Component Pattern",
            Repeat::CurveDriven => "Curve Driven Component Pattern",
            Repeat::Chain => "Chain Component Pattern",
        }
    }

    /// The name of the first one made, less its number.
    fn base(self) -> &'static str {
        match self {
            Repeat::Linear => "LocalLPattern",
            Repeat::Circular => "LocalCirPattern",
            Repeat::Mirror => "MirrorComponent",
            Repeat::FeatureDriven => "DerivedPattern",
            Repeat::SketchDriven => "SketchDrivenPattern",
            Repeat::CurveDriven => "CurveDrivenPattern",
            Repeat::Chain => "ChainPattern",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Repeat::Linear => "Repeats components in one direction.",
            Repeat::Circular => "Repeats components about an axis.",
            Repeat::Mirror => "Repeats components on the other side of a plane.",
            Repeat::FeatureDriven => "Puts a component where each copy of a linear or circular pattern of a part is: a screw in each hole of a pattern.",
            Repeat::SketchDriven => "Puts a component at each point of a sketch of a part.",
            Repeat::CurveDriven => "Repeats components along edges or a sketch, turned with the curve or not.",
            Repeat::Chain => "Links of a chain along a closed or open path, pin to pin; they follow when the path changes.",
        }
    }

    fn driven(self) -> Option<Driven> {
        let none = || PathRef::Edges(vec![]);
        match self {
            Repeat::FeatureDriven => Some(Driven::Feature { comp: 0, feature: FeatureId(0) }),
            Repeat::SketchDriven => Some(Driven::Sketch { comp: 0, sketch: FeatureId(0), origin: false }),
            Repeat::CurveDriven => Some(Driven::Curve { path: none(), equal: false, turn: true }),
            Repeat::Chain => Some(Driven::Chain { path: none(), fill: true, pins: None }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct PatternDraft {
    editing: Option<u32>,
    p: Pattern,
    /// Clicks choose the direction rather than components.
    axis_focus: bool,
    /// Clicks choose the first or the second pin of the seed of a chain.
    pin_focus: Option<usize>,
}

#[derive(Clone, Debug)]
enum Draft {
    Mate(MateDraft),
    Pattern(PatternDraft),
    Motor(motion_ui::MotorDraft),
    Spring(spring::SpringDraft),
    Force(forces::ForceDraft),
    /// Move Component, Rotate Component.
    Move(moving::MoveDraft),
}

struct Pm {
    draft: Draft,
    /// The assembly without it.
    saved: Assembly,
    /// The mate or pattern it makes.
    made: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// Pressed, not moved yet.
    Press { at: Vec2, hit: Option<Sel>, right: bool },
    /// A component: the place taken hold of, in its space and at first.
    Move { comp: u32, kid: u64, grab: DVec3, from: DVec3, start: Vec2, last: Vec2, right: bool },
}

/// Which faces, edges and bodies of the picture belong to a component.
#[derive(Clone, Copy, Debug)]
struct Span {
    comp: u32,
    part: u32,
    face: usize,
    edge: usize,
    body: usize,
    /// Its first vertex and triangle in the picture.
    vert: usize,
    tri: usize,
    /// Where it was shown (exploded too).
    pose: Pose,
}

/// A part or subassembly as it was built last.
pub struct Shape {
    doc: Arc<Document>,
    sub: Option<Arc<Assembly>>,
    out: Arc<BuildOutput>,
    /// Color and material of each body.
    looks: Vec<([f32; 3], Option<String>)>,
    leaves: Vec<(Arc<Document>, Pose, bool)>,
    broken: bool,
    /// Of a subassembly: its components, and the assembly itself.
    kids: Vec<Kid>,
    inner: Option<Box<Asm>>,
}

/// A component of a subassembly, and where what it shows begins there.
struct Kid {
    /// Inside of another flexible one, shifted, above the id of that.
    id: u64,
    pose: Pose,
    out: Arc<BuildOutput>,
    leaves: Vec<(Arc<Document>, Pose, bool)>,
    face: usize,
    edge: usize,
}

/// The id of what is `inside` of component `id` of a flexible one.
fn kid_id(id: u32, inside: u64) -> u64 {
    id as u64 & 0xffff | inside << 16
}

/// Under which the kernel knows one component of a subassembly.
fn kid_key(part: u32, kid: usize) -> u32 {
    0x8000_0000 | (part << 12) | (kid as u32 & 0xfff)
}

impl Asm {
    /// The parts that are shown, their output by themselves, and where their
    /// faces begin in that of the assembly.
    pub fn shown_parts(&self) -> Vec<(Arc<Document>, Arc<BuildOutput>, usize)> {
        self.spans.iter().filter_map(|s| {
            let x = self.shapes.get(&s.part).filter(|x| x.sub.is_none())?;
            Some((x.doc.clone(), x.out.clone(), s.face))
        }).collect()
    }

    /// The appearances components have of their own: on how many faces,
    /// from which on.
    pub fn shown_looks(&self) -> Vec<(usize, usize, mendy_document::looks::Appearance)> {
        self.spans.iter().filter_map(|s| {
            let look = self.a.look_of(self.visible().iter().find(|c| c.id == s.comp)?)?;
            Some((s.face, self.shapes.get(&s.part)?.out.faces.len(), look.clone()))
        }).collect()
    }

    /// Those with decals, and where they are.
    pub fn shown_decals(&self) -> Vec<(Arc<Document>, Arc<BuildOutput>, Pose)> {
        self.spans.iter().filter_map(|s| {
            let x = self.shapes.get(&s.part).filter(|x| x.sub.is_none() && !x.doc.decals.is_empty())?;
            let c = self.visible().iter().find(|c| c.id == s.comp).filter(|c| !c.hidden && self.visible_explode() == 0.0)?;
            Some((x.doc.clone(), x.out.clone(), c.pose))
        }).collect()
    }
}

impl Shape {
    fn current(&self, s: &Slot) -> bool {
        Arc::ptr_eq(&self.doc, &s.doc) && match (&self.sub, &s.sub) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// Build a part or a subassembly, down to its last part.
/// The shape of a part (not a subassembly), from what the kernel made of it.
fn plain_shape(s: &Slot, flip: bool, out: BuildOutput) -> Shape {
    Shape {
        doc: s.doc.clone(),
        sub: None,
        looks: vec![(s.doc.color, s.doc.material.clone()); out.bodies.len()],
        leaves: vec![(s.doc.clone(), Pose::default(), flip)],
        broken: !out.errors.is_empty(),
        out: Arc::new(out),
        kids: vec![],
        inner: None,
    }
}

/// Forget what was built of the parts, as if the assembly were just opened.
pub fn forget_built(cad: &mut Cad) {
    if let Some(a) = cad.asm.as_mut() {
        a.shapes.clear();
    }
}

/// A part the build thread has made (`loader::assembly`).
pub fn take_piece(cad: &mut Cad, id: u32, out: BuildOutput) {
    let Some(asm) = cad.asm.as_mut() else { return };
    let Some((s, flip)) = asm.a.source(id) else { return };
    if s.sub.is_none() {
        let shape = plain_shape(s, flip, out);
        asm.shapes.insert(id, shape);
    }
}

/// A subassembly the build thread has made.
pub fn take_shape(cad: &mut Cad, id: u32, shape: Shape) {
    let Some(asm) = cad.asm.as_mut() else { return };
    if asm.a.source(id).is_some_and(|(s, _)| shape.current(s)) {
        asm.shapes.insert(id, shape);
    }
}

/// Asked before each part inside of a subassembly is built: builds its
/// features one by one, telling which, and says whether to go on.
pub type Before = Box<dyn FnMut(&mut Kernel, &Document) -> bool>;

thread_local! {
    static BEFORE: std::cell::RefCell<Option<Before>> = const { std::cell::RefCell::new(None) };
}

/// Build a subassembly on the build thread (`loader::assembly`), for the
/// part `id`: not that of `s` when it is of the opposite hand.
pub fn build_piece(kernel: &mut Kernel, id: u32, s: &Slot, flip: bool, before: Before) -> Shape {
    BEFORE.with(|b| *b.borrow_mut() = Some(before));
    let shape = build_shape(kernel, s, flip, 0);
    BEFORE.with(|b| *b.borrow_mut() = None);
    // Now, while the kernel still holds its features (see `stage`).
    kernel.assembly_group(id, &shape.leaves);
    shape
}

fn build_shape(kernel: &mut Kernel, s: &Slot, flip: bool, depth: u32) -> Shape {
    let mut shape = Shape { doc: s.doc.clone(), sub: s.sub.clone(), out: Arc::new(BuildOutput::default()), looks: vec![], leaves: vec![], broken: false, kids: vec![], inner: None };
    let Some(sub) = &s.sub else {
        if BEFORE.with(|b| b.borrow_mut().as_mut().is_some_and(|f| !f(kernel, &s.doc))) {
            // Given up: what is being built is thrown away.
            shape.broken = true;
            return shape;
        }
        return plain_shape(s, flip, kernel.assembly_shape(&s.doc, flip));
    };
    if depth > 16 {
        shape.broken = true;
        return shape;
    }
    // Its own mates place its components; from outside it is rigid.
    let mut asm = Asm::new((**sub).clone());
    // As deep as ids reach.
    if depth >= 3 {
        asm.a.comps.iter_mut().for_each(|c| c.flexible = false);
    }
    asm.build(kernel, depth + 1);
    shape.broken = !asm.solve(None) || asm.shapes.values().any(|s| s.broken);
    let comps: Vec<Component> = asm.a.comps.iter().filter(|c| !c.suppressed && !c.hidden).cloned().collect();
    // What the flexible ones among them show, piece by piece.
    let mut bent: HashMap<u32, Vec<Pose>> = HashMap::new();
    for c in &comps {
        if let Some((_, x, _)) = asm.flexed(c.id) {
            bent.insert(c.id, x.kids.iter().map(|k| asm.pose_in(c.id, k.id)).collect());
        }
    }
    if flip {
        let parts: Vec<u32> = comps.iter().map(|c| c.part).collect();
        for p in asm.a.parts.iter().filter(|p| parts.contains(&p.id)) {
            if let Some((s, f)) = asm.a.source(p.id) {
                asm.shapes.insert(p.id, build_shape(kernel, s, !f, depth + 1));
            }
        }
    }
    let mut items = vec![];
    let (mut face, mut edge) = (0, 0);
    for c in &comps {
        let Some(x) = asm.shapes.get(&c.part) else { continue };
        let pose = if flip { c.pose.flipped() } else { c.pose };
        let label = || Label { part: 0, comp: 0, name: String::new(), material: None };
        if let Some(poses) = bent.get(&c.id).filter(|b| b.len() == x.kids.len()) {
            for (k, pose) in x.kids.iter().zip(poses) {
                let pose = if flip { pose.flipped() } else { *pose };
                items.push((&*k.out, pose, label()));
                shape.kids.push(Kid { id: kid_id(c.id, k.id), pose, out: k.out.clone(), leaves: k.leaves.clone(), face: face + k.face, edge: edge + k.edge });
                shape.leaves.extend(k.leaves.iter().map(|(d, p, f)| (d.clone(), pose.then(p), *f)));
            }
        } else {
            items.push((&*x.out, pose, label()));
            shape.kids.push(Kid { id: kid_id(c.id, 0), pose, out: x.out.clone(), leaves: x.leaves.clone(), face, edge });
            shape.leaves.extend(x.leaves.iter().map(|(d, p, f)| (d.clone(), pose.then(p), *f)));
        }
        face += x.out.faces.len();
        edge += x.out.edges.len();
        let own = asm.a.look_of(c).map(|l| l.color);
        shape.looks.extend(x.looks.iter().map(|l| (own.unwrap_or(l.0), l.1.clone())));
    }
    shape.out = Arc::new(compose(items));
    if !flip {
        shape.inner = Some(Box::new(asm));
    }
    shape
}

pub struct Asm {
    pub a: Assembly,
    /// Each step, and whether it changed the appearances of parts (parts
    /// keep their own history otherwise).
    undo: Vec<(Assembly, bool)>,
    redo: Vec<(Assembly, bool)>,
    /// Parts as they were built last.
    shapes: HashMap<u32, Shape>,
    /// Its own sketches as they were built last: where they lie.
    layout: Option<(Arc<Document>, Arc<BuildOutput>)>,
    /// The Sketch tab is in front.
    pub sketch_tab: bool,
    /// The menu is open on a sketch of its own.
    menu_sketch: Option<FeatureId>,
    /// One of those is being renamed in the tree, and the text so far.
    naming_sketch: Option<(FeatureId, String)>,
    /// Gears count turns from here, if not from where they are.
    turn_from: HashMap<(u32, u64), Pose>,
    spans: Vec<Span>,
    /// What is wrong with a mate or pattern.
    errors: HashMap<u32, String>,
    /// Components that cannot move.
    defined: HashSet<u32>,
    pm: Option<Pm>,
    drag: Option<Drag>,
    pub explode: f64,
    pub explode_open: bool,
    evaluate: bool,
    /// The Render Tools tab is in front.
    pub render_tools: bool,
    /// The Simulation tab is in front.
    pub simulation: bool,
    open_rows: HashSet<u32>,
    mates_closed: bool,
    menu: Option<(Vec2, Option<u32>)>,
    /// View Mates is open for this component.
    view_mates: Option<u32>,
    /// The part that is in front, instead of the assembly. What belongs to
    /// the assembly waits here meanwhile.
    pub editing: Option<u32>,
    path: Option<PathBuf>,
    dirty: bool,
    aside: Option<Box<crate::drawing::Dwg>>,
    /// The assembly this one was opened from.
    parent: Option<Box<Asm>>,
    /// What is around it there.
    ghost: Option<Arc<BuildOutput>>,
    motion: motion::Motion,
    /// The component whose part is being renamed in the tree, and the text so far.
    pub renaming: Option<(u32, String)>,
    /// New Group is open: for these, and the name so far.
    pub new_group: Option<(Vec<u32>, String)>,
    /// Replace Components, while it is open.
    pub replace: Option<pack::Replace>,
    /// Pack and Go, while it is open.
    pub pack: Option<pack::Pack>,
    /// As it was, and whether it was saved, while a plugin's feature is
    /// open to be made or edited.
    pub outside: Option<(Held, bool)>,
    /// Show Hidden Components: only the hidden ones are in the picture, and
    /// a click on one shows it.
    unhiding: bool,
}

/// An assembly and its history, while a plugin changes it.
pub struct Held {
    a: Assembly,
    undo: Vec<(Assembly, bool)>,
    redo: Vec<(Assembly, bool)>,
}

impl Shape {
    /// The color of each triangle; `one`: all of it in this one.
    fn tints(&self, one: Option<&[f32; 3]>) -> Vec<[f32; 4]> {
        let colors: Vec<[f32; 4]> = self
            .looks
            .iter()
            .map(|(own, _)| {
                let c = one.unwrap_or(own);
                let l = Color::srgb(c[0], c[1], c[2]).to_linear();
                [l.red, l.green, l.blue, 1.0]
            })
            .collect();
        self.out.mesh.tri_face.iter().map(|f| self.out.faces.get(*f).and_then(|f| colors.get(f.solid)).copied().unwrap_or([0.6, 0.6, 0.6, 1.0])).collect()
    }
}

impl Asm {
    /// What was built of a part, to see whether it is built again.
    #[cfg(test)]
    pub fn built(&self, part: u32) -> Option<Arc<BuildOutput>> {
        self.shapes.get(&part).map(|s| s.out.clone())
    }

    #[cfg(test)]
    pub fn errors_for_tests(&self) -> &HashMap<u32, String> {
        &self.errors
    }

    /// What the references of each mate are, where the parts were modeled.
    #[cfg(test)]
    pub fn geoms_for_tests(&self) -> Vec<(String, Option<Geom>, Option<Geom>)> {
        self.a.mates.iter().map(|m| (m.name.clone(), self.geom(&m.a), self.geom(&m.b))).collect()
    }

    #[cfg(test)]
    pub fn empty_for_tests() -> Asm {
        Asm::new(Assembly::new("A"))
    }

    fn new(a: Assembly) -> Asm {
        Asm { a, undo: vec![], redo: vec![], shapes: HashMap::new(), layout: None, sketch_tab: false, menu_sketch: None, naming_sketch: None, turn_from: HashMap::new(), spans: vec![], errors: HashMap::new(), defined: HashSet::new(), pm: None, drag: None, explode: 0.0, explode_open: false, evaluate: false, render_tools: false, simulation: false, open_rows: HashSet::new(), mates_closed: false, menu: None, view_mates: None, editing: None, path: None, dirty: false, aside: None, parent: None, ghost: None, motion: Default::default(), renaming: None, new_group: None, replace: None, pack: None, outside: None, unhiding: false }
    }

    /// The mates that hold a component to another, or to the assembly.
    pub fn mates_of(&self, comp: u32) -> Vec<&mendy_document::assembly::Mate> {
        self.a.mates.iter().filter(|m| m.refs().iter().any(|r| r.comp == Some(comp))).collect()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// As it was before a change that failed.
    pub fn restore(&mut self, a: Assembly, undo: usize) {
        self.pm = None;
        self.a = a;
        self.undo.truncate(undo);
    }

    /// Before several changes that are to be one: as it is, with its history.
    pub fn hold(&mut self) -> Held {
        Held { a: self.a.clone(), undo: std::mem::take(&mut self.undo), redo: std::mem::take(&mut self.redo) }
    }

    /// None of them, after all.
    pub fn release(&mut self, held: Held) {
        self.pm = None;
        (self.a, self.undo, self.redo) = (held.a, held.undo, held.redo);
    }

    /// They are one step to undo, or part of the last one. Tells whether
    /// anything changed.
    pub fn commit_held(&mut self, held: Held, with_last: bool) -> bool {
        let changed = self.a != held.a;
        (self.undo, self.redo) = (held.undo, held.redo);
        if changed && !with_last {
            self.remember(held.a);
        }
        changed
    }

    pub fn is_defined(&self, comp: u32) -> bool {
        self.defined.contains(&comp)
    }

    pub fn error(&self, id: u32) -> Option<&String> {
        self.errors.get(&id)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn checkpoint(&mut self) {
        self.remember(self.a.clone());
    }

    fn remember(&mut self, before: Assembly) {
        self.undo.push((before, false));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn step(&mut self, back: bool) -> bool {
        if self.motion.record.is_some() || self.dragging() {
            return false;
        }
        self.cancel();
        motion::stop(self);
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((mut a, looks)) = from.pop() else { return false };
        // Parts have a history of their own, but for appearances given to
        // them out here.
        let mut painted = vec![];
        for s in &mut a.parts {
            if let Some(now) = self.a.slot(s.id) {
                if looks && s.sub.is_none() && !Arc::ptr_eq(&s.doc, &now.doc) && s.doc.only_looks_differ(&now.doc) {
                    s.dirty = true;
                    painted.push(s.clone());
                } else {
                    *s = now.clone();
                }
            }
        }
        a.next_id = a.next_id.max(self.a.next_id);
        to.push((std::mem::replace(&mut self.a, a), looks));
        // The same file elsewhere, in subassemblies too.
        for s in &painted {
            self.a.spread(s);
        }
        true
    }

    pub fn dragging(&self) -> bool {
        matches!(self.drag, Some(Drag::Move { .. }))
    }

    /// While a part is in front: are there changes that closing would lose?
    pub fn unsaved(&self) -> bool {
        let here = self.editing.is_some() && (self.dirty || self.aside.as_ref().is_some_and(|d| d.dirty));
        here || self.parent.as_ref().is_some_and(|p| p.unsaved())
    }

    /// Name of the assembly that what is in front was opened from.
    pub fn way_back(&self) -> Option<&str> {
        if self.editing.is_some() { Some(&self.a.name) } else { self.parent.as_ref().map(|p| p.a.name.as_str()) }
    }

    /// Parts of which only the appearances changed take them over, without
    /// being built again.
    fn adopt_looks(&mut self) {
        for p in &self.a.parts {
            let Some((s, _)) = self.a.source(p.id) else { continue };
            let Some(x) = self.shapes.get_mut(&p.id).filter(|x| x.sub.is_none() && s.sub.is_none()) else { continue };
            if !Arc::ptr_eq(&x.doc, &s.doc) && x.doc.only_looks_differ(&s.doc) {
                x.doc = s.doc.clone();
                x.looks.iter_mut().for_each(|l| l.0 = s.doc.color);
                x.leaves.iter_mut().for_each(|l| l.0 = s.doc.clone());
            }
        }
    }

    /// Build what changed. Returns the parts that were built.
    fn build(&mut self, kernel: &mut Kernel, depth: u32) -> Vec<u32> {
        let mut done = vec![];
        self.adopt_looks();
        self.build_layout(kernel);
        for p in &self.a.parts {
            let Some((s, flip)) = self.a.source(p.id) else { continue };
            if self.shapes.get(&p.id).is_none_or(|x| !x.current(s)) {
                let shape = build_shape(kernel, s, flip, depth);
                // At the top, its solids for the kernel now, while it still
                // holds the features: the cache keeps only so many.
                if depth == 0 {
                    kernel.assembly_group(p.id, &shape.leaves);
                }
                self.shapes.insert(p.id, shape);
                done.push(p.id);
            }
        }
        done
    }

    pub fn busy(&self) -> bool {
        self.pm.is_some() || self.outside.is_some()
    }

    /// The files of the assemblies waiting behind what is in front (a part
    /// or subassembly opened from them).
    pub fn waiting_files(&self) -> Vec<&Path> {
        let mut v: Vec<&Path> = self.path.as_deref().into_iter().collect();
        if let Some(p) = &self.parent {
            v.extend(p.waiting_files());
        }
        v
    }

    /// After Ctrl+Q nothing the kernel knew is left.
    pub fn forget_shapes(&mut self) {
        self.shapes.clear();
        self.layout = None;
    }

    pub(crate) fn shape(&self, part: u32) -> Option<&Arc<BuildOutput>> {
        self.shapes.get(&part).map(|s| &s.out)
    }

    /// The shape of a component, if it is flexible.
    fn flexed(&self, comp: u32) -> Option<(&Component, &Shape, &Asm)> {
        let c = self.a.comp(comp).filter(|c| c.flexible && !c.suppressed)?;
        let s = self.shapes.get(&c.part)?;
        Some((c, s, s.inner.as_deref()?))
    }

    /// Where a component of a flexible one is, in the space of that.
    fn kid_pose(&self, c: &Component, inner: &Asm, kid: u64) -> Pose {
        c.flex.iter().find(|k| k.0 == kid).map(|k| k.1).unwrap_or_else(|| inner.pose_in((kid & 0xffff) as u32, kid >> 16))
    }

    /// Which component of a flexible one a reference holds on to: 0 for
    /// itself. References are as in the rigid one, so that they stay when it
    /// is made flexible or rigid.
    fn kid_of(&self, r: &MateRef) -> u64 {
        let Some((_, s, _)) = r.comp.and_then(|c| self.flexed(c)) else { return 0 };
        let i = match &r.geo {
            Geo::Face(f) => find_face(&s.out, f).and_then(|i| s.kids.iter().rev().find(|k| k.face <= i)),
            Geo::Edge(e) | Geo::Vertex(e, _) => find_edge(&s.out, e).and_then(|e| s.out.edges.iter().position(|x| std::ptr::eq(x, e))).and_then(|i| s.kids.iter().rev().find(|k| k.edge <= i)),
            _ => None,
        };
        i.map_or(0, |k| k.id)
    }

    /// The same for what was picked.
    fn kid_at(&self, s: &Sel) -> u64 {
        let Some(x) = self.span_of(s) else { return 0 };
        let Some((_, shape, _)) = self.flexed(x.comp) else { return 0 };
        let k = match s {
            Sel::Face(f) => shape.kids.iter().rev().find(|k| k.face <= f - x.face),
            Sel::Edge(e) => shape.kids.iter().rev().find(|k| k.edge <= e - x.edge),
            _ => None,
        };
        k.map_or(0, |k| k.id)
    }

    /// Out of the space of a whole subassembly into that of its component.
    fn into_kid(&self, r: &MateRef) -> Option<Pose> {
        let kid = self.kid_of(r);
        let (_, s, _) = r.comp.and_then(|c| self.flexed(c))?;
        s.kids.iter().find(|k| k.id == kid).map(|k| k.pose.inverse())
    }

    /// Where a component, or one inside of a flexible one, is.
    fn pose_in(&self, comp: u32, kid: u64) -> Pose {
        let Some(c) = self.a.comp(comp) else { return Pose::default() };
        match self.flexed(comp) {
            Some((c, _, inner)) if kid != 0 => c.pose.then(&self.kid_pose(c, inner, kid)),
            _ => c.pose,
        }
    }

    /// Make a subassembly flexible, or rigid again.
    pub fn make_flexible(&mut self, comp: u32, on: bool) -> bool {
        let can = self.a.comp(comp).and_then(|c| self.shapes.get(&c.part)).is_some_and(|s| s.inner.is_some());
        if let Some(c) = self.a.comp_mut(comp).filter(|_| can || !on) {
            c.flexible = on;
            c.flex.clear();
        }
        can || !on
    }

    fn span_of(&self, s: &Sel) -> Option<Span> {
        let find = |i: usize, start: fn(&Span) -> usize| self.spans.iter().rev().find(|x| start(x) <= i).copied();
        match s {
            Sel::Face(f) => find(*f, |s| s.face),
            Sel::Edge(e) => find(*e, |s| s.edge),
            Sel::Body(b) => find(*b, |s| s.body),
            _ => None,
        }
    }

    /// What a reference of a mate is in the view: a face, an edge, a plane
    /// or the component.
    fn sel_of(&self, r: &MateRef) -> Option<Sel> {
        let Some(c) = r.comp else {
            return match r.geo {
                Geo::Plane(p) => Some(Sel::Plane(p)),
                Geo::SketchLine(f, e) => Some(Sel::SketchLine(f, e)),
                Geo::SketchPoint(f, p) => Some(Sel::SketchPoint(f, p)),
                _ => Some(Sel::Origin),
            };
        };
        let span = self.spans.iter().find(|s| s.comp == c);
        let out = span.and_then(|s| self.shape(s.part));
        match (&r.geo, span, out) {
            (Geo::Plane(p), ..) => Some(Sel::CompPlane(c, *p)),
            (Geo::Origin, ..) => Some(Sel::Comp(c)),
            (Geo::System(f), ..) => Some(Sel::CompFeature(c, *f)),
            (Geo::Face(f), Some(s), Some(out)) => find_face(out, f).map(|i| Sel::Face(s.face + i)),
            (Geo::Edge(e) | Geo::Vertex(e, _), Some(s), Some(out)) => {
                let hit = find_edge(out, e)?;
                out.edges.iter().position(|x| std::ptr::eq(x, hit)).map(|i| Sel::Edge(s.edge + i))
            }
            _ => Some(Sel::Comp(c)),
        }
    }

    /// The faces, edges, planes and components of the mates selected or
    /// pointed at in the tree, to light them in the view: (what, pointed at).
    pub fn mates_lit(&self, selection: &[Sel], hover: Option<Sel>) -> Vec<(Sel, bool)> {
        let mut out = vec![];
        let ids = selection.iter().map(|s| (s, false)).chain(hover.as_ref().map(|s| (s, true)));
        for (s, hot) in ids {
            let Sel::Mate(id) = s else { continue };
            let Some(m) = self.a.mates.iter().find(|m| m.id == *id) else { continue };
            out.extend(m.refs().iter().filter_map(|r| self.sel_of(r)).map(|x| (x, hot)));
        }
        out
    }

    /// The components 3D Printing prints from the popup of `comp`: those of
    /// what is selected (in the tree, or faces and bodies picked in the
    /// model) when it is one of them, else it alone.
    pub fn print_picks(&self, selection: &[Sel], comp: u32) -> Vec<u32> {
        let mut v: Vec<u32> = vec![];
        for c in selection.iter().filter_map(|s| self.comp_of(s)) {
            if !v.contains(&c) {
                v.push(c);
            }
        }
        if v.contains(&comp) { v } else { vec![comp] }
    }

    /// The component a picked item belongs to.
    pub fn comp_of(&self, s: &Sel) -> Option<u32> {
        match s {
            Sel::Comp(c) | Sel::CompPlane(c, _) | Sel::CompOrigin(c) | Sel::CompFeature(c, _) => Some(*c),
            _ => self.span_of(s).map(|x| x.comp),
        }
    }

    /// Bodies of the picture that belong to a component.
    pub fn bodies_of(&self, comp: u32) -> std::ops::Range<usize> {
        match self.spans.iter().find(|s| s.comp == comp) {
            Some(s) => s.body..s.body + self.shape(s.part).map_or(0, |o| o.bodies.len()),
            None => 0..0,
        }
    }

    /// The box round each body of a component, along the assembly's axes and
    /// where it is now. (By its mesh, which is tight also where it is turned.)
    pub fn boxes_of(&self, comp: u32) -> Vec<(DVec3, DVec3)> {
        let Some(c) = self.a.comp(comp).filter(|c| !c.suppressed) else { return vec![] };
        let Some(out) = self.shape(c.part) else { return vec![] };
        let mut all = vec![(DVec3::INFINITY, DVec3::NEG_INFINITY); out.bodies.len()];
        for (t, f) in out.mesh.indices.chunks_exact(3).zip(&out.mesh.tri_face) {
            let Some(b) = out.faces.get(*f).and_then(|f| all.get_mut(f.solid)) else { continue };
            for i in t {
                let p = c.pose.point(DVec3::from(out.mesh.positions[*i as usize].map(f64::from)));
                *b = (b.0.min(p), b.1.max(p));
            }
        }
        all.retain(|b| b.0.is_finite() && b.1.is_finite());
        all
    }

    fn middle(&self, comp: u32) -> DVec3 {
        let b = self.a.comp(comp).and_then(|c| self.shape(c.part)).and_then(|o| o.bbox);
        b.map_or(DVec3::ZERO, |(a, b)| (a + b) / 2.0)
    }

    /// Frame of a plane of a component.
    pub fn plane_frame(&self, comp: u32, p: StdPlane) -> Option<Frame> {
        let pose = self.visible_pose(comp)?;
        let f = p.frame();
        Some(Frame { origin: pose.point(f.origin), x: pose.dir(f.x), y: pose.dir(f.y) })
    }

    // ---- references ----

    /// What a mate should hold on to for a picked item. `near` is the end of
    /// the edge that was clicked, if it was its end.
    fn reference(&self, s: &Sel, near: Option<EdgeSpot>) -> Option<MateRef> {
        let of = |comp: u32, geo: Geo| Some(MateRef { comp: Some(comp), geo });
        match *s {
            Sel::Plane(p) => Some(MateRef { comp: None, geo: Geo::Plane(p) }),
            Sel::Origin => Some(MateRef { comp: None, geo: Geo::Origin }),
            Sel::SketchLine(f, e) => Some(MateRef { comp: None, geo: Geo::SketchLine(f, e) }),
            Sel::SketchPoint(f, p) => Some(MateRef { comp: None, geo: Geo::SketchPoint(f, p) }),
            Sel::CompPlane(c, p) => of(c, Geo::Plane(p)),
            Sel::CompOrigin(c) | Sel::Comp(c) => of(c, Geo::Origin),
            Sel::CompFeature(c, f) if self.shape(self.a.comp(c)?.part)?.triads.contains_key(&f) => of(c, Geo::System(f)),
            Sel::Face(i) => {
                let x = self.span_of(s)?;
                of(x.comp, Geo::Face(self.shape(x.part)?.faces.get(i - x.face)?.face_ref()))
            }
            Sel::Edge(i) => {
                let x = self.span_of(s)?;
                let r = self.shape(x.part)?.edges.get(i - x.edge)?.edge_ref();
                of(x.comp, near.map_or(Geo::Edge(r), |n| Geo::Vertex(r, n)))
            }
            _ => None,
        }
    }

    /// The geometry of a reference, in the space of what it belongs to.
    fn geom(&self, r: &MateRef) -> Option<Geom> {
        let g = self.geom_there(r)?;
        Some(self.into_kid(r).map_or(g, |p| g.placed(&p)))
    }

    fn geom_there(&self, r: &MateRef) -> Option<Geom> {
        let out = match r.comp {
            Some(c) => Some(self.shape(self.a.comp(c)?.part)?),
            None => None,
        };
        match &r.geo {
            Geo::Plane(p) => Some(Geom::Plane(DVec3::ZERO, p.frame().normal())),
            Geo::Origin => Some(Geom::Frame(Pose::default())),
            Geo::System(id) => out?.triads.get(id).map(|f| Geom::Frame(pose_of_frame(f))),
            Geo::Face(f) => {
                let hit = &out?.faces[find_face(out?, f)?];
                match (hit.planar, hit.axis, hit.ball, hit.radius) {
                    (true, ..) => Some(Geom::Plane(hit.center, hit.normal)),
                    (_, Some((o, d)), _, Some(r)) => Some(Geom::Cylinder(o, d.normalize_or(DVec3::Z), r)),
                    (_, _, Some(c), Some(r)) => Some(Geom::Sphere(c, r)),
                    _ => None,
                }
            }
            Geo::Edge(e) => edge_geom(find_edge(out?, e)?),
            g @ (Geo::SketchLine(..) | Geo::SketchPoint(..)) => self.layout_geom(g),
            Geo::Vertex(e, spot) => {
                let was = if *spot == EdgeSpot::End { e.b } else { e.a };
                let now = find_edge(out?, e)?.edge_ref();
                Some(Geom::Point(if now.a.distance(was) <= now.b.distance(was) { now.a } else { now.b }))
            }
        }
    }

    /// The closed outline of a cam, given one of the faces around it.
    fn outline(&self, r: &MateRef) -> Option<Outline> {
        let Geo::Face(f) = &r.geo else { return None };
        let out = self.shape(self.a.comp(r.comp?)?.part)?;
        let i = find_face(out, f)?;
        let side = &out.faces[i];
        // The flat end that shares an edge with it.
        let mut best: Option<(f64, Outline)> = None;
        for (g, end) in out.faces.iter().enumerate() {
            let square = match side.axis {
                Some((_, d)) => end.normal.cross(d).length() < 1e-3,
                None => end.normal.dot(side.normal).abs() < 1e-2,
            };
            if g == i || !end.planar || !square || end.solid != side.solid {
                continue;
            }
            let Some(pts) = end.edges.iter().find(|e| side.edges.contains(e)).and_then(|e| around(out, &end.edges, *e)) else { continue };
            let len: f64 = (0..pts.len()).map(|k| pts[k].distance(pts[(k + 1) % pts.len()])).sum();
            if best.as_ref().is_none_or(|b| len > b.0) {
                let to = self.into_kid(r).unwrap_or_default();
                let pts: Vec<DVec3> = pts.iter().map(|p| to.point(*p)).collect();
                best = Some((len, Outline::new(&pts, to.dir(end.normal))));
            }
        }
        best.map(|b| b.1)
    }

    fn pose_of(&self, r: &MateRef) -> Pose {
        r.comp.map_or(Pose::default(), |c| self.pose_in(c, self.kid_of(r)))
    }

    fn ref_name(&self, r: &MateRef) -> String {
        let what = match r.geo {
            Geo::Plane(p) => p.name().to_string(),
            Geo::Origin => "Origin".into(),
            Geo::Face(_) => "Face".into(),
            Geo::Edge(_) => "Edge".into(),
            Geo::Vertex(..) => "Vertex".into(),
            g @ (Geo::SketchLine(..) | Geo::SketchPoint(..)) => self.layout_name(&g),
            Geo::System(id) => r.comp.and_then(|c| self.a.slot(self.a.comp(c)?.part)?.doc.get(id).map(|f| f.name.clone())).unwrap_or_else(|| "Coordinate System".into()),
        };
        format!("{what}@{}", r.comp.map_or(self.a.name.clone(), |c| self.a.comp_name(c)))
    }

    /// Direction of a pattern.
    fn axis(&self, along: &Along) -> Option<(DVec3, DVec3)> {
        match along {
            Along::Std(a) => Some((DVec3::ZERO, a.dir())),
            Along::Ref(r) => match self.geom(r)?.placed(&self.pose_of(r)) {
                Geom::Line(p, d) | Geom::Plane(p, d) | Geom::Cylinder(p, d, _) | Geom::Circle(p, d, _) => Some((p, d)),
                _ => None,
            },
        }
    }

    /// A sketch of the part of a component, and its plane in the assembly.
    fn sketch_of(&self, comp: u32, id: FeatureId) -> Option<(&mendy_document::sketch::Sketch, Frame)> {
        let c = self.a.comp(comp)?;
        let doc = &self.a.slot(c.part)?.doc;
        let FeatureKind::Sketch { sketch, .. } = &doc.get(id)?.kind else { return None };
        let f = self.shape(c.part)?.frames.get(&id)?;
        Some((sketch, Frame { origin: c.pose.point(f.origin), x: c.pose.dir(f.x), y: c.pose.dir(f.y) }))
    }

    /// A path of edges or of a sketch, in the assembly.
    fn path_of(&self, path: &PathRef) -> Result<mendy_document::assembly::Path, String> {
        let mut pieces: Vec<Vec<DVec3>> = vec![];
        match path {
            PathRef::Edges(v) => {
                for r in v {
                    let Geo::Edge(e) = &r.geo else { continue };
                    let Some(out) = r.comp.and_then(|c| self.shape(self.a.comp(c)?.part)) else { continue };
                    let Some(hit) = find_edge(out, e) else { continue };
                    let (kid, pose) = (self.into_kid(r).unwrap_or_default(), self.pose_of(r));
                    pieces.push(hit.points.iter().map(|p| pose.point(kid.point(*p))).collect());
                }
            }
            PathRef::Sketch { comp, sketch } => {
                let (sk, f) = self.sketch_of(*comp, *sketch).ok_or("The sketch of the path is gone.")?;
                for (i, e) in sk.entities.iter().enumerate() {
                    if e.deleted || e.construction {
                        continue;
                    }
                    let pts = crate::scene::entity_polyline(sk, i);
                    pieces.push(pts.iter().map(|q| f.origin + f.x * q.x + f.y * q.y).collect());
                }
            }
        }
        if pieces.is_empty() {
            return Err("Select the edges of the path, or a sketch (in the tree, under its component).".into());
        }
        mendy_document::assembly::Path::join(&pieces).ok_or_else(|| "The path is too short.".into())
    }

    /// Where the copies of a pattern that follows something go: the move
    /// of each from where its seed is, in the assembly. Empty for the others.
    fn driven_moves(&self, p: &Pattern) -> Result<Vec<Pose>, String> {
        let Some(d) = &p.driven else { return Ok(vec![]) };
        let seed = p.seeds.first().and_then(|s| self.a.comp(*s)).ok_or("Select the components to pattern.")?;
        let middle = seed.pose.point(self.middle(seed.id));
        match d {
            Driven::Feature { comp, feature } => {
                let c = self.a.comp(*comp).ok_or("Select a linear or circular pattern of a part: in the tree, under its component.")?;
                let out = self.shape(c.part).ok_or("The part of that pattern is not built.")?;
                let moves = out.moves.get(feature).ok_or("That feature is not a linear or circular pattern, or makes no copies.")?;
                Ok(moves.iter().map(|m| c.pose.then(&move_pose(m)).then(&c.pose.inverse())).collect())
            }
            Driven::Sketch { comp, sketch, origin } => {
                let (sk, f) = self.sketch_of(*comp, *sketch).ok_or("Select a sketch of a part: in the tree, under its component.")?;
                let from = if *origin { seed.pose.t } else { middle };
                let mut at: Vec<DVec3> = vec![];
                for e in sk.entities.iter().filter(|e| !e.deleted) {
                    let q = match e.kind {
                        mendy_document::sketch::EntityKind::Point { p } => sk.p(p),
                        mendy_document::sketch::EntityKind::Circle { center, .. } if !e.construction => sk.p(center),
                        _ => continue,
                    };
                    let w = f.origin + f.x * q.x + f.y * q.y;
                    // The point the seed is at has the seed already.
                    if w.distance(from) > 1e-3 && !at.iter().any(|x| x.distance(w) < 1e-6) {
                        at.push(w);
                    }
                }
                if at.is_empty() {
                    return Err("The sketch has no points (other than the one of the seed).".into());
                }
                Ok(at.into_iter().map(|w| Pose { t: w - from, q: DQuat::IDENTITY }).collect())
            }
            Driven::Curve { path, equal, turn } => {
                let path = self.path_of(path)?;
                Ok(curve_moves(&path, path.nearest(middle), p.count, p.step, *equal, *turn, p.reverse))
            }
            Driven::Chain { path, fill, pins } => {
                let path = self.path_of(path)?;
                let on = |x: DVec3| x - path.normal * (x - path.points[0]).dot(path.normal);
                let (pin, pitch, back) = match pins.and_then(|[a, b]| Some((self.pin_at(&a)?, self.pin_at(&b)?))) {
                    Some((a, b)) => {
                        let (a, b) = (on(a), on(b));
                        let s = path.nearest(a);
                        (a, a.distance(b), (b - a).dot(path.at(s).1) < 0.0)
                    }
                    None => (on(seed.pose.t), p.step, false),
                };
                if pitch < 1e-6 {
                    return Err("The pins of the link are at the same place.".into());
                }
                Ok(chain_moves(&path, path.nearest(pin), pitch, p.count, *fill, back != p.reverse))
            }
        }
    }

    /// The middle of a round face or edge (a pin of a chain link).
    fn pin_at(&self, r: &MateRef) -> Option<DVec3> {
        match self.geom(r)?.placed(&self.pose_of(r)) {
            Geom::Cylinder(o, ..) | Geom::Circle(o, ..) | Geom::Point(o) | Geom::Sphere(o, _) => Some(o),
            _ => None,
        }
    }

    // ---- solving ----

    fn tie(&self, m: &Mate, index: &HashMap<(u32, u64), usize>) -> Result<Tie, String> {
        let at = |r: &MateRef| match r.comp {
            None => Ok(None),
            Some(c) => index.get(&(c, self.kid_of(r))).copied().map(Some).ok_or("A component of this mate is suppressed.".to_string()),
        };
        let gone = "The face, edge or point this mate used no longer exists. Edit the mate and select it again.";
        let (a, b) = (at(&m.a)?, at(&m.b)?);
        let cam = m.kind == MateKind::Cam;
        // The face of a cam may be any curved one.
        let ga = if cam { self.geom(&m.a).unwrap_or(Geom::Frame(Pose::default())) } else { self.geom(&m.a).ok_or(gone)? };
        let more = match &m.more {
            Some((c, d)) => Some((self.geom(c).ok_or(gone)?, self.geom(d).ok_or(gone)?)),
            None => None,
        };
        // Misaligned: the axes of the linked mate, of the same two components.
        let (more, misalign) = match self.linked(m) {
            Some(l) => {
                let (c, d) = if (at(&l.a)?, at(&l.b)?) == (a, b) {
                    (l.a, l.b)
                } else if (at(&l.b)?, at(&l.a)?) == (a, b) {
                    (l.b, l.a)
                } else {
                    return Err("The linked mate is not between the same two components.".into());
                };
                (Some((self.geom(&c).ok_or(gone)?, self.geom(&d).ok_or(gone)?)), m.misaligned.map(|x| x.how))
            }
            None => (more, None),
        };
        // An angle one way round: about this axis.
        let more = match m.turn.filter(|_| m.kind == MateKind::Angle) {
            Some(w) => Some((Geom::Line(DVec3::ZERO, w), Geom::Point(DVec3::ZERO))),
            None => more,
        };
        let from = |r: &MateRef| r.comp.and_then(|c| self.turn_from.get(&(c, self.kid_of(r))).copied()).unwrap_or(self.pose_of(r));
        let t = Tie { a, b, ga, gb: self.geom(&m.b).ok_or(gone)?, kind: m.kind, align: m.align, flip: m.flip, value: m.value, limit: m.limit, held: m.held, more, misalign, teeth: m.teeth, from: (from(&m.a), from(&m.b)), outline: if cam { self.outline(&m.a).map(Arc::new) } else { None } };
        if t.suits() { Ok(t) } else { Err(format!("{} does not suit these selections.", m.kind.label())) }
    }

    /// What can move: components, and those inside of flexible ones.
    fn bodies(&self) -> (Vec<(u32, u64)>, Vec<Rigid>) {
        let (mut ids, mut bodies) = (vec![], vec![]);
        for c in self.a.comps.iter().filter(|c| !c.suppressed) {
            ids.push((c.id, 0));
            bodies.push(Rigid { pose: c.pose, pivot: self.middle(c.id), fixed: c.fixed || c.made_by.is_some() });
            let Some((_, _, inner)) = self.flexed(c.id) else { continue };
            for ((k, inside), b) in inner.bodies().0.into_iter().zip(inner.bodies().1) {
                let id = kid_id(k, inside);
                ids.push((c.id, id));
                bodies.push(Rigid { pose: self.pose_in(c.id, id), pivot: b.pivot, fixed: false });
            }
        }
        (ids, bodies)
    }

    /// The mates inside of a flexible subassembly, and what is fixed there.
    fn inner_ties(&self, comp: u32, index: &HashMap<(u32, u64), usize>, bodies: &[Rigid], ties: &mut Vec<Tie>) -> Option<()> {
        let (_, _, inner) = self.flexed(comp)?;
        let own = *index.get(&(comp, 0))?;
        let map: HashMap<(u32, u64), usize> = inner.bodies().0.into_iter().filter_map(|(k, inside)| Some(((k, inside), *index.get(&(comp, kid_id(k, inside)))?))).collect();
        let away = inner.held_through();
        for m in inner.a.mates.iter().filter(|m| !m.suppressed && !away.contains(&m.id)) {
            let Ok(mut t) = inner.tie(m, &map) else { continue };
            t.a = t.a.or(Some(own));
            t.b = t.b.or(Some(own));
            t.from = (bodies[t.a?].pose, bodies[t.b?].pose);
            ties.push(t);
        }
        for k in inner.a.comps.iter().filter(|k| !k.suppressed) {
            let Some(b) = map.get(&(k.id, 0)).copied() else { continue };
            // What was fixed, or made by a pattern, goes with the whole or the original.
            let (to, pose) = match k.made_by {
                Some(i) => match (map.get(&(i.seed, 0)), inner.a.comp(i.seed)) {
                    (Some(s), Some(seed)) => (*s, k.pose.within(&seed.pose)),
                    _ => (own, k.pose),
                },
                None if k.fixed => (own, k.pose),
                None => continue,
            };
            ties.push(Tie { a: Some(to), b: Some(b), held: Some(pose), ..probe(Geom::Frame(Pose::default()), Geom::Frame(Pose::default()), MateKind::Lock) });
        }
        for k in inner.a.comps.iter().filter(|k| k.flexible) {
            let _ = inner.inner_ties(k.id, &map, bodies, ties);
        }
        Some(())
    }

    /// The concentric mate a misaligned one is linked to, if it still is one.
    fn linked(&self, m: &Mate) -> Option<&Mate> {
        let x = m.misaligned.filter(|_| m.kind == MateKind::Concentric)?;
        self.a.mates.iter().find(|l| l.id == x.linked && l.id != m.id && l.kind == MateKind::Concentric)
    }

    /// Concentric mates that hold through the misaligned one linked to them.
    fn held_through(&self) -> HashSet<u32> {
        let mut away = HashSet::new();
        for m in self.a.mates.iter().filter(|m| !m.suppressed) {
            if away.contains(&m.id) {
                continue;
            }
            if let Some(l) = self.linked(m) {
                away.insert(l.id);
            }
        }
        away
    }

    /// Other concentric mates between the same two components, which a new
    /// misaligned one can link to: with how far their holes are out of line.
    /// `made`: the mate being made, as it is shown.
    fn linkable(&self, d: &MateDraft, made: Option<u32>) -> Vec<(u32, String, f64)> {
        let Some((a, b, _)) = chosen(d) else { return vec![] };
        let (Some(ga), Some(gb)) = (self.geom(&a), self.geom(&b)) else { return vec![] };
        let side = |r: &MateRef| (r.comp, self.kid_of(r));
        self.a.mates.iter().filter(|l| l.kind == MateKind::Concentric && Some(l.id) != d.editing && Some(l.id) != made && !l.suppressed).filter_map(|l| {
            let (c, e) = if (side(&l.a), side(&l.b)) == (side(&a), side(&b)) {
                (l.a, l.b)
            } else if (side(&l.b), side(&l.a)) == (side(&a), side(&b)) {
                (l.b, l.a)
            } else {
                return None;
            };
            let off = misalignment(&ga, &gb, &self.geom(&c)?, &self.geom(&e)?)?;
            Some((l.id, l.name.clone(), off))
        }).collect()
    }

    /// All that holds, and the mate or flexible subassembly it is from.
    fn ties(&self, index: &HashMap<(u32, u64), usize>, bodies: &[Rigid], errors: &mut HashMap<u32, String>) -> (Vec<Tie>, Vec<u32>) {
        let (mut ties, mut owners) = (vec![], vec![]);
        let away = self.held_through();
        for m in self.a.mates.iter().filter(|m| !m.suppressed && !away.contains(&m.id)) {
            match self.tie(m, index) {
                Ok(t) => {
                    ties.push(t);
                    owners.push(m.id);
                }
                Err(e) => {
                    errors.insert(m.id, e);
                }
            }
        }
        for c in self.a.comps.iter().filter(|c| c.flexible) {
            let from = ties.len();
            let _ = self.inner_ties(c.id, index, bodies, &mut ties);
            owners.extend(std::iter::repeat_n(c.id, ties.len() - from));
        }
        (ties, owners)
    }

    /// Where the solver put them.
    fn put_back(&mut self, ids: &[(u32, u64)], bodies: &[Rigid]) {
        for ((id, kid), b) in ids.iter().zip(bodies) {
            let Some(c) = self.a.comp_mut(*id) else { continue };
            if *kid == 0 {
                c.pose = b.pose;
                c.flex.clear();
            } else {
                let p = b.pose.within(&c.pose);
                c.flex.push((*kid, p));
            }
        }
    }

    fn place_patterns(&mut self, errors: &mut HashMap<u32, String>) {
        for p in self.a.patterns.clone() {
            if p.driven.is_some() {
                let moves = match self.driven_moves(&p) {
                    Ok(m) => m,
                    Err(e) => {
                        errors.insert(p.id, e);
                        continue;
                    }
                };
                // As many as what it follows has now.
                let want = moves.len() as u32 + 1;
                if want != p.count {
                    if let Some(x) = self.a.patterns.iter_mut().find(|x| x.id == p.id) {
                        x.count = want;
                    }
                    self.a.sync_pattern(p.id);
                }
                let made: Vec<(u32, Instance)> = self.a.comps.iter().filter_map(|c| Some((c.id, c.made_by.filter(|m| m.pattern == p.id)?))).collect();
                for (id, m) in made {
                    let Some(seed) = self.a.comp(m.seed).map(|c| c.pose) else { continue };
                    let Some(to) = moves.get(m.n as usize - 1) else { continue };
                    if let Some(c) = self.a.comp_mut(id) {
                        c.pose = to.then(&seed);
                    }
                }
                continue;
            }
            if let Some(m) = &p.mirror {
                let Some(Geom::Plane(o, n)) = self.geom(&m.plane).map(|g| g.placed(&self.pose_of(&m.plane))) else {
                    errors.insert(p.id, "The mirror plane no longer exists.".into());
                    continue;
                };
                let made: Vec<(u32, u32)> = self.a.comps.iter().filter_map(|c| Some((c.id, c.made_by.filter(|x| x.pattern == p.id)?.seed))).collect();
                for (id, seed) in made {
                    let Some(pose) = self.a.comp(seed).map(|c| mirror_pose(&c.pose, (o, n), &m, self.middle(seed))) else { continue };
                    if let Some(c) = self.a.comp_mut(id) {
                        c.pose = pose;
                    }
                }
                continue;
            }
            let Some(axis) = self.axis(&p.along) else {
                errors.insert(p.id, "The direction of this pattern no longer exists.".into());
                continue;
            };
            let made: Vec<(u32, Instance)> = self.a.comps.iter().filter_map(|c| Some((c.id, c.made_by.filter(|m| m.pattern == p.id)?))).collect();
            for (id, m) in made {
                let Some(seed) = self.a.comp(m.seed).map(|c| c.pose) else { continue };
                if let Some(c) = self.a.comp_mut(id) {
                    c.pose = instance_pose(&seed, axis, &p, m.n);
                }
            }
        }
    }

    fn settle(&mut self, ids: &[(u32, u64)], bodies: &[Rigid], errors: &mut HashMap<u32, String>) {
        self.put_back(ids, bodies);
        self.place_patterns(errors);
    }

    /// Satisfy the mates. False, and nothing moves, if that is impossible.
    fn solve(&mut self, pull: Option<((u32, u64), DVec3, DVec3, DVec3)>) -> bool {
        let (ids, mut bodies) = self.bodies();
        let index: HashMap<(u32, u64), usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut errors = HashMap::new();
        let (ties, owners) = self.ties(&index, &bodies, &mut errors);
        let pulls: Vec<Pull> = pull.into_iter().filter_map(|(c, at, to, view)| Some(Pull { body: *index.get(&c)?, at, to, view, firm: false })).collect();
        // A new mate moves the component of the first pick, as in
        // SolidWorks: the second one stays where it is, if it can.
        let mut held = None;
        if let (None, Some(still)) = (pull, self.new_mate_holds()) {
            let mut tried = bodies.clone();
            for (id, b) in ids.iter().zip(tried.iter_mut()) {
                b.fixed |= id.0 == still;
            }
            let left = solve(&mut tried, &ties, &pulls);
            if left.iter().all(|e| *e < HOLDS) {
                for (b, t) in bodies.iter_mut().zip(tried) {
                    b.pose = t.pose;
                }
                held = Some(left);
            }
        }
        let left = match held {
            Some(left) => left,
            None => solve(&mut bodies, &ties, &pulls),
        };
        let fine = left.iter().all(|e| *e < HOLDS);
        if !fine {
            // Of those that failed, the newest are the likeliest to be wrong.
            for (id, e) in owners.iter().zip(&left) {
                if *e >= HOLDS {
                    errors.insert(*id, "This mate cannot hold together with the others.".into());
                }
            }
        } else {
            self.put_back(&ids, &bodies);
        }
        self.place_patterns(&mut errors);
        if pull.is_none() {
            let fixed = defined(&bodies, &ties);
            let loose: HashSet<u32> = ids.iter().zip(&fixed).filter(|x| !x.1).map(|x| x.0.0).collect();
            self.defined = ids.iter().map(|i| i.0).filter(|i| !loose.contains(i)).collect();
        }
        self.errors = errors;
        fine
    }

    /// The component of the second pick of a mate being made, which the
    /// first pick's component moves to.
    fn new_mate_holds(&self) -> Option<u32> {
        let Some(Pm { draft: Draft::Mate(d), .. }) = &self.pm else { return None };
        if d.editing.is_some() {
            return None;
        }
        let (a, b, _) = chosen(d)?;
        (a.comp != b.comp).then_some(b.comp?)
    }

    // ---- commands with a PropertyManager ----

    /// Put what the open command makes into the assembly.
    fn preview(&mut self) {
        let Some(mut pm) = self.pm.take() else { return };
        self.a = pm.saved.clone();
        pm.made = None;
        match &mut pm.draft {
            Draft::Mate(d) => {
                if let Some((a, b, more)) = chosen(d) {
                    let lock = d.kind == MateKind::Lock || (d.kind == MateKind::Concentric && d.lock_rot);
                    if lock && d.held.is_none() {
                        d.held = Some(self.pose_of(&b).within(&self.pose_of(&a)));
                    }
                    // The other way round: Z against Z, X with X.
                    let axes = d.axes && self.frames(d);
                    if axes {
                        d.held = Some(Pose { q: if d.align { DQuat::IDENTITY } else { DQuat::from_rotation_x(std::f64::consts::PI) }, ..Pose::default() });
                    }
                    let lock = lock || axes;
                    let (a, b) = if d.kind == MateKind::Lock { (MateRef { geo: Geo::Origin, ..a }, MateRef { geo: Geo::Origin, ..b }) } else { (a, b) };
                    let old = d.editing.and_then(|id| self.a.mates.iter().position(|m| m.id == id));
                    let (id, name) = match old {
                        // A name of its kind goes with the kind (issue 95).
                        Some(i) => {
                            let m = &self.a.mates[i];
                            let (id, name) = (m.id, m.name.clone());
                            let plain = name.strip_prefix(m.kind.label()).is_some_and(|n| n.parse::<u32>().is_ok());
                            (id, if plain && m.kind != d.kind { self.a.new_name(d.kind.label()) } else { name })
                        }
                        None => (self.a.new_id(), self.a.new_name(d.kind.label())),
                    };
                    let m = Mate { id, name, kind: d.kind, a, b, align: d.align, flip: d.flip, value: d.value, limit: (d.limits && d.kind.has_value()).then_some(d.limit), turn: d.turn.filter(|_| d.kind == MateKind::Angle), held: d.held.filter(|_| lock), more, teeth: d.teeth, suppressed: false, misaligned: d.misaligned.filter(|_| d.kind == MateKind::Concentric) };
                    match old {
                        Some(i) => self.a.mates[i] = m,
                        None => self.a.mates.push(m),
                    }
                    pm.made = Some(id);
                }
            }
            Draft::Pattern(d) if !d.p.seeds.is_empty() => {
                if d.p.driven.is_some() && let Ok(m) = self.driven_moves(&d.p) {
                    d.p.count = m.len() as u32 + 1;
                }
                match d.editing.and_then(|id| self.a.patterns.iter().position(|p| p.id == id)) {
                    Some(i) => self.a.patterns[i] = d.p.clone(),
                    None => {
                        d.p.id = self.a.new_id();
                        d.p.name = self.a.new_name(Repeat::of(&d.p).base());
                        self.a.patterns.push(d.p.clone());
                    }
                }
                self.a.sync_pattern(d.p.id);
                pm.made = Some(d.p.id);
            }
            Draft::Pattern(_) => {}
            Draft::Motor(d) => pm.made = motion_ui::make_motor(self, d),
            Draft::Spring(d) => pm.made = spring::make(self, d),
            Draft::Force(d) => pm.made = forces::make(self, d),
            // It moves them at once; nothing waits for OK.
            Draft::Move(_) => {}
        }
        self.pm = Some(pm);
    }

    fn cancel(&mut self) {
        if let Some(pm) = self.pm.take() {
            self.a = pm.saved;
        }
        if let Some((held, _)) = self.outside.take() {
            self.release(held);
        }
    }

    fn pm_error(&self) -> Option<&String> {
        self.errors.get(&self.pm.as_ref()?.made?)
    }

    /// Each component as it was put into the picture, to be drawn by itself.
    /// None where one is not in one piece (a flexible subassembly).
    pub fn pieces(&self) -> Option<Vec<crate::scene::pieces::Part<'_>>> {
        self.spans
            .iter()
            .map(|s| Some(crate::scene::pieces::Part { shape: self.shape(s.part).filter(|_| self.flexed(s.comp).is_none())?, face: s.face, tri: s.tri, pose: s.pose }))
            .collect()
    }

    /// With two selections: the kind that suits them best, and the alignment
    /// that moves them least.
    fn guess(&self, d: &mut MateDraft) {
        if d.kind.takes_more() && d.chosen {
            if let (MateKind::Width, Some((a, b, _))) = (d.kind, chosen(d)) {
                let way = |r: &MateRef| match self.geom(r)?.placed(&self.pose_of(r)) {
                    Geom::Plane(_, n) => Some(n),
                    _ => None,
                };
                d.align = way(&a).zip(way(&b)).is_none_or(|(u, v)| u.dot(v) >= 0.0);
            }
            return;
        }
        let [(a, _), (b, _)] = d.refs[..] else { return };
        let (Some(ga), Some(gb)) = (self.geom(&a), self.geom(&b)) else { return };
        let (pa, pb) = (self.pose_of(&a), self.pose_of(&b));
        let mut t = Tie { align: d.align, flip: d.flip, value: d.value, ..probe(ga, gb, d.kind) };
        if !d.chosen {
            let round = |g: &Geom| matches!(g, Geom::Cylinder(..) | Geom::Sphere(..));
            // A cylinder with a circular edge: Concentric comes first, as
            // with two cylinders (as in SolidWorks).
            let circle = |g: &Geom| matches!(g, Geom::Circle(..));
            let order = if (round(&ga) || circle(&ga)) && (round(&gb) || circle(&gb)) && !(circle(&ga) && circle(&gb)) { [MateKind::Concentric, MateKind::Coincident, MateKind::Tangent] } else if round(&ga) != round(&gb) && matches!((ga, gb), (Geom::Plane(..), _) | (_, Geom::Plane(..))) { [MateKind::Tangent, MateKind::Coincident, MateKind::Concentric] } else { [MateKind::Coincident, MateKind::Concentric, MateKind::Tangent] };
            if let Some(k) = order.into_iter().find(|k| Tie { kind: *k, ..t.clone() }.suits()) {
                d.kind = k;
            }
        }
        t.kind = d.kind;
        if d.kind == MateKind::Gear {
            let size = |g: &Geom| if let Geom::Cylinder(.., r) | Geom::Circle(.., r) = *g { 2.0 * r } else { 1.0 };
            d.teeth = (size(&ga), size(&gb));
        }
        // The pinion's diameter; a common pitch.
        if d.kind == MateKind::RackPinion {
            if let Geom::Cylinder(.., r) | Geom::Circle(.., r) = gb {
                d.value = 2.0 * r;
            }
        }
        (d.align, d.flip) = t.closest(&ga.placed(&pa), &gb.placed(&pb));
    }

    /// The axis an angle between two references is measured round, in the
    /// space of the first component and pointing towards `eye`: that of a
    /// mate one of them turns on, or else square to both directions. None if
    /// they point the same way and nothing turns them.
    fn turn_axis(&self, a: &MateRef, b: &MateRef, eye: DVec3) -> Option<DVec3> {
        let way = |r: &MateRef| Some(self.geom(r)?.placed(&self.pose_of(r)));
        let dir = |g: Geom| match g {
            Geom::Line(_, d) | Geom::Plane(_, d) | Geom::Cylinder(_, d, _) | Geom::Circle(_, d, _) => d.try_normalize(),
            _ => None,
        };
        let (u, v) = (dir(way(a)?)?, dir(way(b)?)?);
        // (Angles between a plane and a line are taken along the plane.)
        let mixed = matches!(way(a)?, Geom::Plane(..)) != matches!(way(b)?, Geom::Plane(..));
        let across = |w: &DVec3| mixed || (w.dot(u).abs() < 0.02 && w.dot(v).abs() < 0.02);
        let mut hinges: Vec<(bool, DVec3)> = vec![];
        for m in self.a.mates.iter().filter(|m| !m.suppressed && matches!(m.kind, MateKind::Concentric | MateKind::Hinge | MateKind::Screw)) {
            let of = |r: &MateRef| m.a.comp == r.comp || m.b.comp == r.comp;
            if (b.comp.is_some() && of(b)) || (a.comp.is_some() && of(a)) {
                if let Some(w) = way(&m.a).and_then(dir).filter(across) {
                    hinges.push((of(a) && of(b), w));
                }
            }
        }
        // First the one between the two.
        hinges.sort_by_key(|h| !h.0);
        let w = hinges.first().map(|h| h.1).or_else(|| Some(u.cross(v)).filter(|w| w.length() > 1e-4)?.try_normalize())?;
        let w = if w.dot(eye) < 0.0 { -w } else { w };
        let p = self.pose_of(a);
        Some(p.q.conjugate() * w)
    }

    /// Coincident of two coordinate systems, or origins.
    fn frames(&self, d: &MateDraft) -> bool {
        d.kind == MateKind::Coincident && d.refs.len() == 2 && d.refs.iter().all(|r| matches!(r.0.geo, Geo::Origin | Geo::System(_)))
    }

    /// The coordinate systems of the components' parts, where they are in the
    /// assembly: all while two are picked for a mate, else those lit.
    pub fn systems(&self, lit: impl Fn(Sel) -> bool) -> Vec<(Sel, Frame)> {
        let all = matches!(&self.pm, Some(Pm { draft: Draft::Mate(_), .. }));
        let mut out = vec![];
        for c in self.a.comps.iter().filter(|c| !c.hidden && !c.suppressed) {
            for (id, f) in self.shape(c.part).iter().flat_map(|s| &s.triads) {
                let s = Sel::CompFeature(c.id, *id);
                if all || lit(s) {
                    out.push((s, Frame { origin: c.pose.point(f.origin), x: c.pose.dir(f.x), y: c.pose.dir(f.y) }));
                }
            }
        }
        out
    }

    /// A coordinate system of a component's part by its name.
    pub fn system(&self, comp: u32, name: &str) -> Option<Sel> {
        let c = self.a.comp(comp)?;
        let f = self.a.slot(c.part)?.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(name))?;
        self.shape(c.part)?.triads.contains_key(&f.id).then_some(Sel::CompFeature(comp, f.id))
    }

    fn suits(&self, d: &MateDraft, kind: MateKind) -> bool {
        let [(a, _), (b, _)] = d.refs[..] else { return true };
        if kind == MateKind::Lock {
            return a.comp != b.comp;
        }
        if kind == MateKind::Cam {
            let Some(gb) = self.geom(&b) else { return false };
            return Tie { outline: self.outline(&a).map(Arc::new), ..probe(Geom::Frame(Pose::default()), gb, kind) }.suits();
        }
        let (Some(ga), Some(gb)) = (self.geom(&a), self.geom(&b)) else { return false };
        probe(ga, gb, kind).suits()
    }
}

fn pose_of_frame(f: &Frame) -> Pose {
    Pose { t: f.origin, q: DQuat::from_mat3(&bevy::math::DMat3::from_cols(f.x, f.y, f.normal())).normalize() }
}

/// The references of a mate, once there are enough of them.
type Chosen = (MateRef, MateRef, Option<(MateRef, MateRef)>);

fn chosen(d: &MateDraft) -> Option<Chosen> {
    let refs: Vec<MateRef> = d.refs.iter().map(|r| r.0).collect();
    if !d.kind.takes_more() {
        let [a, b] = refs[..] else { return None };
        return Some((a, b, None));
    }
    if d.kind == MateKind::Slot {
        // Two sides of the slot, then the pin.
        let first = refs.first()?.comp;
        let (x, y): (Vec<MateRef>, Vec<MateRef>) = refs.iter().partition(|r| r.comp == first);
        let ([a, c], [b]) = (&x[..], &y[..]) else { return None };
        return Some((*a, *b, Some((*c, *b))));
    }
    // Two faces of each of two components.
    let first = refs.first()?.comp;
    let (x, y): (Vec<MateRef>, Vec<MateRef>) = refs.iter().partition(|r| r.comp == first);
    let ([a, c], [b, e]) = (&x[..], &y[..]) else { return None };
    (b.comp == e.comp).then_some((*a, *b, Some((*c, *e))))
}

/// Just to see whether a kind suits two geometries.
fn probe(ga: Geom, gb: Geom, kind: MateKind) -> Tie {
    Tie { a: Some(0), b: Some(1), ga, gb, kind, align: true, flip: false, value: 0.0, limit: None, held: None, more: None, misalign: None, teeth: (1.0, 1.0), from: Default::default(), outline: None }
}

fn find_face(out: &BuildOutput, f: &FaceRef) -> Option<usize> {
    let planar = f.normal.length_squared() > 0.5;
    let reach = out.bbox.map_or(0.0, |(a, b)| a.distance(b));
    let fits = |x: &mendy_kernel::FaceInfo| if planar { x.planar && x.normal.dot(f.normal) > 0.999 } else { !x.planar };
    (0..out.faces.len()).filter(|i| fits(&out.faces[*i])).min_by(|a, b| mendy_kernel::face_gap(&out.faces[*a], f).total_cmp(&mendy_kernel::face_gap(&out.faces[*b], f))).filter(|i| out.faces[*i].center.distance(f.point) <= reach)
}

/// The closed loop of these edges that the edge `first` is part of.
fn around(out: &BuildOutput, edges: &[usize], first: usize) -> Option<Vec<DVec3>> {
    let mut pts = out.edges.get(first)?.fine.clone();
    let mut left: Vec<usize> = edges.iter().copied().filter(|e| *e != first).collect();
    while pts.first()?.distance(*pts.last()?) > 1e-5 {
        let tail = *pts.last()?;
        let ends = |e: usize| out.edges.get(e).and_then(|x| Some((*x.fine.first()?, *x.fine.last()?)));
        let k = left.iter().position(|e| ends(*e).is_some_and(|(a, b)| a.distance(tail) < 1e-5 || b.distance(tail) < 1e-5))?;
        let e = left.remove(k);
        let mut more = out.edges[e].fine.clone();
        if ends(e)?.0.distance(tail) > 1e-5 {
            more.reverse();
        }
        pts.extend(more.into_iter().skip(1));
    }
    pts.pop();
    Some(pts)
}

fn find_edge<'a>(out: &'a BuildOutput, r: &EdgeRef) -> Option<&'a mendy_kernel::EdgeInfo> {
    let reach = out.bbox.map_or(0.0, |(a, b)| a.distance(b));
    let closed = r.a.distance(r.b) < 1e-6;
    let gap = |e: &mendy_kernel::EdgeInfo| {
        let x = e.edge_ref();
        x.mid.distance(r.mid) + 0.5 * (x.a.distance(r.a) + x.b.distance(r.b)).min(x.a.distance(r.b) + x.b.distance(r.a))
    };
    out.edges.iter().filter(|e| (e.points[0].distance(e.points[e.points.len() - 1]) < 1e-6) == closed).min_by(|a, b| gap(a).total_cmp(&gap(b))).filter(|e| e.edge_ref().mid.distance(r.mid) <= reach)
}

fn edge_geom(e: &mendy_kernel::EdgeInfo) -> Option<Geom> {
    let r = e.edge_ref();
    let len = e.length();
    if (r.a.distance(r.b) - len).abs() < 1e-6 * len.max(1.0) {
        return Some(Geom::Line(r.a, (r.b - r.a).normalize_or(DVec3::X)));
    }
    let (c, radius) = crate::evaluate::circle(e)?;
    let n = (e.fine[0] - c).cross(e.fine[e.fine.len() / 3] - c).normalize_or_zero();
    (n != DVec3::ZERO && e.fine.iter().all(|p| (*p - c).dot(n).abs() < 1e-3 * radius)).then_some(Geom::Circle(c, n, radius))
}

/// Change the assembly; None while there is none in front.
fn with<R>(cad: &mut Cad, f: impl FnOnce(&mut Asm, &mut Cad) -> R) -> Option<R> {
    if !cad.in_assembly() {
        return None;
    }
    let mut asm = cad.asm.take()?;
    let r = f(&mut asm, cad);
    cad.asm = Some(asm);
    Some(r)
}

/// One step to undo.
fn change(cad: &mut Cad, f: impl FnOnce(&mut Asm)) {
    with(cad, |asm, cad| {
        asm.cancel();
        motion::stop(asm);
        asm.checkpoint();
        f(asm);
        asm.a.clean_studies();
        if !asm.a.comps.iter().any(|c| c.hidden) {
            asm.a.isolated = None;
        }
        cad.dirty_file = true;
        cad.needs_rebuild = true;
        cad.selection.clear();
        cad.hover = None;
    });
}

/// Build the parts the next rebuild needs, one at a time, until `over`. True
/// when all are built; else what is being done is in `cad.loading`.
pub fn stage(cad: &mut Cad, kernel: &mut Kernel, over: &dyn Fn() -> bool, worker: &mut Option<crate::loader::Worker>) -> bool {
    let Some(asm) = cad.asm.as_mut() else { return true };
    let total = asm.a.parts.len();
    asm.adopt_looks();
    loop {
        let next = asm.a.parts.iter().find(|p| asm.a.source(p.id).is_some_and(|(s, _)| asm.shapes.get(&p.id).is_none_or(|x| !x.current(s)))).map(|p| p.id);
        let Some(id) = next else { return true };
        // Just opened: all to the thread at once, where there is one.
        let just_opened = cad.opening && !crate::platform::WEB;
        if over() || just_opened {
            let done = asm.a.parts.iter().filter(|p| asm.a.source(p.id).is_some_and(|(s, _)| asm.shapes.get(&p.id).is_some_and(|x| x.current(s)))).count();
            // On another thread, where there is one.
            let pieces: Vec<crate::loader::Piece> = asm
                .a
                .parts
                .iter()
                .filter_map(|p| {
                    let (s, flip) = asm.a.source(p.id)?;
                    let todo = asm.shapes.get(&p.id).is_none_or(|x| !x.current(s));
                    todo.then(|| crate::loader::Piece { id: p.id, slot: s.clone(), flip })
                })
                .collect();
            if !pieces.is_empty() {
                *worker = crate::loader::assembly(kernel, pieces, done, total);
            }
            let name = asm.a.slot(id).map_or(String::new(), |s| s.doc.name.clone());
            let (title, opening) = (format!("Building {}", asm.a.name), cad.opening);
            let mut l = crate::state::Loading { title, done, total, step: format!("Part {} of {total}: {name}", done + 1), opening, ..Default::default() };
            l.keep_time(cad.loading.as_ref());
            cad.loading = Some(l);
            return false;
        }
        let Some((s, flip)) = asm.a.source(id) else { return true };
        let shape = build_shape(kernel, s, flip, 0);
        // Now, while the kernel still holds its features: the cache keeps
        // only so many, and the next parts would push these out.
        kernel.assembly_group(id, &shape.leaves);
        asm.shapes.insert(id, shape);
    }
}

pub fn rebuild(cad: &mut Cad, kernel: &mut Kernel) {
    with(cad, |asm, cad| {
        let mut built = asm.build(kernel, 0);
        for s in &asm.a.parts {
            if let Some(x) = asm.shapes.get(&s.id).filter(|_| !kernel.has_assembly_part(s.id)) {
                kernel.assembly_group(s.id, &x.leaves);
            }
        }
        let broken: Vec<String> = asm.a.parts.iter().filter(|s| asm.shapes.get(&s.id).is_some_and(|x| x.broken)).map(|s| s.doc.name.clone()).collect();
        if !broken.is_empty() {
            cad.set_status(format!("{} has rebuild errors.", broken.join(", ")));
        }
        asm.preview();
        // Opposite-hand parts that the preview has just made.
        built.extend(asm.build(kernel, 0));
        asm.solve(None);
        motion::refresh(asm);
        asm.motion.sync = false;
        show(asm, cad);
        for c in asm.a.comps.iter().filter(|c| !c.suppressed) {
            if let Some((c, shape, _)) = asm.flexed(c.id) {
                // Once, like the parts above: building them again for each
                // change took most of a minute with an engine inside.
                // Again when the subassembly was built again (a part of it
                // changed, or another assembly had the same keys).
                for (i, k) in shape.kids.iter().enumerate() {
                    if built.contains(&c.part) || !kernel.has_assembly_part(kid_key(c.part, i)) {
                        kernel.assembly_group(kid_key(c.part, i), &k.leaves);
                    }
                }
            }
        }
        let items = solids(asm, asm.visible());
        kernel.set_assembly(&items);
        layout::bring(asm, cad);
        cad.needs_rebuild = false;
    });
}

/// The solids of components, for the kernel.
fn solids(asm: &Asm, comps: &[Component]) -> Vec<(u32, Pose)> {
    let mut items = vec![];
    for c in comps.iter().filter(|c| !c.suppressed && asm.shapes.contains_key(&c.part)) {
        match asm.flexed(c.id) {
            Some((_, shape, inner)) => items.extend(shape.kids.iter().enumerate().map(|(i, k)| (kid_key(c.part, i), c.pose.then(&asm.kid_pose(c, inner, k.id))))),
            None => items.push((c.part, c.pose)),
        }
    }
    items
}

/// Show the components where they are now.
fn show(asm: &mut Asm, cad: &mut Cad) {
    let comps: Vec<Component> = asm.visible().iter().filter(|c| !c.suppressed && asm.shapes.contains_key(&c.part)).cloned().collect();
    let centers: Vec<DVec3> = comps.iter().map(|c| c.pose.point(asm.middle(c.id))).collect();
    let middle = centers.iter().copied().sum::<DVec3>() / centers.len().max(1) as f64;
    let mut spans = vec![];
    let (mut face, mut edge, mut body, mut vert, mut tri) = (0, 0, 0, 0, 0);
    // Shown whole again: no longer moved as pieces.
    cad.moving = None;
    cad.tint.clear();
    cad.hidden.clear();
    cad.see_through.clear();
    cad.hidden_elsewhere.clear();
    let mut items = vec![];
    let mut materials = vec![];
    for (c, at) in comps.iter().zip(&centers) {
        let Some(shape) = asm.shapes.get(&c.part) else { continue };
        let out = &shape.out;
        let pose = Pose { t: c.pose.t + (*at - middle) * asm.visible_explode(), ..c.pose };
        spans.push(Span { comp: c.id, part: c.part, face, edge, body, vert, tri, pose });
        match asm.flexed(c.id) {
            Some((_, shape, _)) => {
                vert += shape.kids.iter().map(|k| k.out.mesh.positions.len()).sum::<usize>();
                tri += shape.kids.iter().map(|k| k.out.mesh.tri_face.len()).sum::<usize>();
            }
            None => {
                vert += out.mesh.positions.len();
                tri += out.mesh.tri_face.len();
            }
        }
        face += out.faces.len();
        edge += out.edges.len();
        body += out.bodies.len();
        cad.tint.extend(shape.tints(asm.motion.looks.get(&c.id)));
        materials.extend(shape.looks.iter().map(|l| l.1.clone()));
        cad.hidden.extend(std::iter::repeat_n(c.hidden != asm.unhiding, out.bodies.len()));
        cad.see_through.extend(std::iter::repeat_n(c.transparent, out.bodies.len()));
        let label = Label { part: c.part, comp: c.id, name: asm.a.comp_name(c.id), material: None };
        match asm.flexed(c.id) {
            Some((_, shape, inner)) => items.extend(shape.kids.iter().map(|k| (&*k.out, pose.then(&asm.kid_pose(c, inner, k.id)), label.clone()))),
            None => items.push((&**out, pose, label)),
        }
    }
    cad.out = compose(items);
    for (l, m) in cad.out.labels.iter_mut().zip(materials) {
        l.material = m;
    }
    layout::add_frames(asm, cad);
    // Moved components: always drawn again.
    cad.out.shape_key = 0;
    cad.out_changed();
    (cad.springs, cad.spring_colors) = spring::mesh(asm).map_or((None, vec![]), |(m, c)| (Some(m), c));
    cad.springs_version += 1;
    asm.spans = spans;
}

/// The components as they are in the picture, to be drawn one by one.
fn as_pieces(asm: &Asm, out: &BuildOutput) -> crate::state::Moving {
    let (v, t, e, f) = (out.mesh.positions.len(), out.mesh.tri_face.len(), out.edges.len(), out.faces.len());
    let ends = |i: usize, f: fn(&Span) -> usize, total: usize| asm.spans.get(i + 1).map_or(total, f);
    crate::state::Moving {
        id: crate::state::next_moving(),
        comps: asm
            .spans
            .iter()
            .enumerate()
            .map(|(i, s)| crate::state::MovingComp {
                comp: s.comp,
                verts: s.vert..ends(i, |x| x.vert, v),
                tris: s.tri..ends(i, |x| x.tri, t),
                edges: s.edge..ends(i, |x| x.edge, e),
                faces: s.face..ends(i, |x| x.face, f),
                delta: (DQuat::IDENTITY, DVec3::ZERO),
            })
            .collect(),
    }
}

/// Draw the components on their way from `from` (the others are where they
/// belong) to where they are; `t`: 0 to 1. False: they cannot be drawn so.
pub fn arrive(cad: &mut Cad, from: &[(u32, Pose)], t: impl Fn(usize) -> f64) -> bool {
    let Some(asm) = cad.asm.take() else { return false };
    let plain = cad.eval.section.is_none() && cad.eval.tri_colors.is_empty() && !cad.see_through.contains(&true) && asm.drag.is_none() && asm.spans.iter().all(|s| asm.flexed(s.comp).is_none());
    if plain && !asm.spans.is_empty() && (cad.moving.is_none() || cad.ai.moving) {
        cad.ai.moving = true;
        if cad.moving.is_none() {
            cad.moving = Some(as_pieces(&asm, &cad.out));
        }
        if let Some(m) = &mut cad.moving {
            for (mc, s) in m.comps.iter_mut().zip(&asm.spans) {
                let Some((i, (_, a))) = from.iter().enumerate().find(|f| f.1.0 == s.comp) else { continue };
                let t = t(i);
                // Not its turn yet.
                if t < 0.0 {
                    mc.delta = (DQuat::IDENTITY, DVec3::Y * 1e7);
                    continue;
                }
                // Turned about its middle, so that it does not swing out.
                let mid = asm.middle(s.comp);
                let (was, is) = (a.point(mid), s.pose.point(mid));
                let q = a.q.slerp(s.pose.q, t);
                let turn = (q * s.pose.q.conjugate()).normalize();
                mc.delta = (turn, was.lerp(is, t) - turn * is);
            }
        }
    }
    let done = cad.ai.moving;
    cad.asm = Some(asm);
    done
}

/// The buttons of the assembly come to the front. Were others there?
pub fn front_tab(cad: &mut Cad, sketch: bool) -> bool {
    let mut other = cad.plugin_tab.take().is_some();
    if let Some(a) = &mut cad.asm {
        other |= a.evaluate || a.render_tools || a.simulation || a.sketch_tab != sketch;
        a.sketch_tab = sketch;
        (a.evaluate, a.render_tools, a.simulation) = (false, false, false);
    }
    other
}

/// The middle of a component, where it is.
pub fn middle_of(asm: &Asm, comp: u32) -> Option<DVec3> {
    Some(asm.a.comp(comp)?.pose.point(asm.middle(comp)))
}

/// While components are dragged: each where it is now, by moving what was
/// shown of it as a whole (see [`crate::state::Moving`]) instead of putting
/// the whole assembly together again at every move of the mouse. The drag's
/// end shows it the long way. What cannot be shown so (a flexible
/// subassembly, a section, appearances, see-through components, edges
/// drawn by other styles) goes the long way at once.
fn show_moved(asm: &mut Asm, cad: &mut Cad) {
    let comps: Vec<&Component> = asm.visible().iter().filter(|c| !c.suppressed && asm.shapes.contains_key(&c.part)).collect();
    let quick = matches!(cad.display, crate::state::DisplayStyle::ShadedEdges | crate::state::DisplayStyle::Shaded)
        && cad.eval.section.is_none()
        && cad.eval.tri_colors.is_empty()
        && !cad.see_through.contains(&true)
        && cad.looks.list.is_empty()
        && comps.len() == asm.spans.len()
        && comps.iter().zip(&asm.spans).all(|(c, s)| c.id == s.comp && c.part == s.part && asm.flexed(c.id).is_none());
    if !quick {
        show(asm, cad);
        return;
    }
    let centers: Vec<DVec3> = comps.iter().map(|c| c.pose.point(asm.middle(c.id))).collect();
    let middle = centers.iter().copied().sum::<DVec3>() / centers.len().max(1) as f64;
    let deltas: Vec<(DQuat, DVec3)> = comps
        .iter()
        .zip(&centers)
        .zip(&asm.spans)
        .map(|((c, at), s)| {
            let now = Pose { t: c.pose.t + (*at - middle) * asm.visible_explode(), ..c.pose };
            let q = (now.q * s.pose.q.conjugate()).normalize();
            (q, now.t - q * s.pose.t)
        })
        .collect();
    let m = cad.moving.get_or_insert_with(|| as_pieces(asm, &cad.out));
    for (mc, d) in m.comps.iter_mut().zip(deltas) {
        mc.delta = d;
    }
    (cad.springs, cad.spring_colors) = spring::mesh(asm).map_or((None, vec![]), |(m, c)| (Some(m), c));
    cad.springs_version += 1;
}

// ---------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------

/// Components that are selected, directly or by a face or an edge.
fn selected(asm: &Asm, cad: &Cad) -> Vec<u32> {
    let mut v: Vec<u32> = vec![];
    for c in cad.selection.iter().filter_map(|s| asm.comp_of(s)) {
        if !v.contains(&c) && asm.a.comp(c).is_some() {
            v.push(c);
        }
    }
    v
}

/// Start (or go on with) the Mate command.
fn start_mate(cad: &mut Cad, editing: Option<u32>) {
    motion::leave(cad);
    with(cad, |asm, cad| {
        asm.cancel();
        asm.explode = 0.0;
        let mut d = MateDraft { editing, kind: MateKind::Coincident, chosen: false, refs: vec![], align: true, flip: false, value: 10.0, limits: false, limit: (0.0, 10.0), turn: None, held: None, teeth: (1.0, 1.0), lock_rot: false, axes: false, misaligned: None, pop: None, pop_ask: false };
        if let Some(m) = editing.and_then(|id| asm.a.mates.iter().find(|m| m.id == id)) {
            let shown = |r: &MateRef| r.comp.map_or(Sel::Origin, Sel::Comp);
            d = MateDraft { editing, kind: m.kind, chosen: true, refs: m.refs().into_iter().map(|r| (r, shown(&r))).collect(), align: m.align, flip: m.flip, value: m.value, limits: m.limit.is_some(), limit: m.limit.unwrap_or((m.value * 0.5, m.value * 1.5)), turn: m.turn, held: m.held, teeth: m.teeth, lock_rot: m.kind == MateKind::Concentric && m.held.is_some(), axes: m.kind == MateKind::Coincident && m.held.is_some(), misaligned: m.misaligned, pop: None, pop_ask: false };
        }
        let picked = std::mem::take(&mut cad.selection);
        asm.pm = Some(Pm { draft: Draft::Mate(d), saved: asm.a.clone(), made: None });
        if editing.is_none() {
            for s in picked.into_iter().filter(|s| matches!(s, Sel::Face(_) | Sel::Edge(_) | Sel::Plane(_) | Sel::CompPlane(..))) {
                pm_pick(asm, cad, s, None);
            }
        }
        cad.set_status("Select two faces, edges, vertices or planes of different components.");
        cad.needs_rebuild = true;
    });
}

fn start_pattern(cad: &mut Cad, what: Repeat, editing: Option<u32>) {
    motion::leave(cad);
    let circular = what == Repeat::Circular;
    with(cad, |asm, cad| {
        asm.cancel();
        asm.explode = 0.0;
        let old = editing.and_then(|id| asm.a.patterns.iter().find(|p| p.id == id).cloned());
        let seeds: Vec<u32> = selected(asm, cad);
        let (step, count) = match what {
            Repeat::Circular => (90.0, 4),
            Repeat::Mirror => (1.0, 2),
            Repeat::CurveDriven => (20.0, 4),
            Repeat::Chain => (12.7, 10),
            _ => (50.0, 3),
        };
        let p = old.unwrap_or_else(|| Pattern { id: 0, name: String::new(), circular, along: Along::Std(if circular { StdAxis::Y } else { StdAxis::X }), reverse: false, step, count, seeds, mirror: (what == Repeat::Mirror).then_some(Mirror { plane: MateRef { comp: None, geo: Geo::Plane(StdPlane::Right) }, hand: false, across: StdAxis::X, files: Default::default() }), driven: what.driven() });
        let axis_focus = !p.seeds.is_empty();
        cad.selection.clear();
        let status = match Repeat::of(&p) {
            Repeat::FeatureDriven => "Select the components to pattern, then a linear or circular pattern of a part (in the tree, under its component).",
            Repeat::SketchDriven => "Select the components to pattern, then a sketch of a part with points (in the tree, under its component).",
            Repeat::CurveDriven => "Select the components to pattern, then the edges of the path or a sketch.",
            Repeat::Chain => "Select the link to repeat, the edges of the path (or a sketch), then the two pins of the link.",
            Repeat::Mirror => "Select the components to mirror, then a plane.",
            _ => "Select the components to pattern, then an edge, axis or face for the direction.",
        };
        asm.pm = Some(Pm { draft: Draft::Pattern(PatternDraft { editing, p, axis_focus, pin_focus: None }), saved: asm.a.clone(), made: None });
        cad.set_status(status);
        cad.needs_rebuild = true;
    });
}

/// Give a picked item to the open command.
/// Select Other chose a face: taken as a click on it would be.
pub fn pick_other(cad: &mut Cad, s: Sel) {
    with(cad, |asm, cad| {
        if asm.pm.is_some() {
            pm_pick(asm, cad, s, None);
        } else {
            cad.toggle_select(s, false);
        }
    });
}

fn pm_pick(asm: &mut Asm, cad: &mut Cad, s: Sel, near: Option<EdgeSpot>) {
    let Some(mut pm) = asm.pm.take() else { return };
    // Commands refer to the assembly as it is without them.
    let preview = std::mem::replace(&mut asm.a, pm.saved.clone());
    match &mut pm.draft {
        Draft::Mate(d) => {
            let hit = asm.reference(&s, near);
            let cam = d.kind == MateKind::Cam && d.refs.is_empty();
            match hit.filter(|r| asm.geom(r).is_some() || (cam && asm.outline(r).is_some())) {
                None => cad.set_status("That item cannot be used for a mate."),
                Some(r) => {
                    let fresh = match d.refs.iter().position(|x| x.0 == r) {
                        Some(i) => {
                            d.refs.remove(i);
                            false
                        }
                        None => {
                            // Another one of the same component replaces it.
                            if d.kind.takes_more() && d.chosen {
                                // The oldest one of the same component makes room.
                                let same: Vec<usize> = (0..d.refs.len()).filter(|i| d.refs[*i].0.comp == r.comp).collect();
                                if same.len() > 1 {
                                    d.refs.remove(same[0]);
                                }
                                d.refs.truncate(3);
                            } else {
                                d.refs.retain(|x| x.0.comp != r.comp);
                                d.refs.truncate(1);
                            }
                            d.refs.push((r, s));
                            true
                        }
                    };
                    d.held = None;
                    d.turn = None;
                    d.pop = None;
                    d.pop_ask = fresh && chosen(d).is_some();
                    if fresh {
                        d.axes = d.refs.iter().any(|r| matches!(r.0.geo, Geo::System(_)));
                        asm.guess(d);
                        if d.kind == MateKind::Distance || d.kind == MateKind::Angle {
                            d.limits = false;
                        }
                    }
                    cad.set_status("");
                }
            }
            cad.selection = d.refs.iter().map(|r| r.1).collect();
        }
        Draft::Pattern(d) if d.pin_focus.is_some() || (d.axis_focus && d.p.driven.is_some()) => {
            pick_driver(asm, cad, d, s);
        }
        Draft::Pattern(d) => {
            if d.axis_focus {
                let r = asm.reference(&s, None);
                if let Some(m) = &mut d.p.mirror {
                    match r.filter(|r| matches!(asm.geom(r), Some(Geom::Plane(..)))) {
                        Some(r) => m.plane = r,
                        None => cad.set_status("Select a plane or a planar face."),
                    }
                }
                let along = r.map(Along::Ref).filter(|a| asm.axis(a).is_some());
                match along {
                    _ if d.p.mirror.is_some() => {}
                    Some(a) => d.p.along = a,
                    None => cad.set_status("That item has no direction."),
                }
            } else if let Some(c) = asm.comp_of(&s).filter(|c| asm.a.comp(*c).is_some_and(|c| c.made_by.is_none_or(|m| Some(m.pattern) != d.editing))) {
                match d.p.seeds.iter().position(|x| *x == c) {
                    Some(i) => {
                        d.p.seeds.remove(i);
                    }
                    None => d.p.seeds.push(c),
                }
            }
            cad.selection = d.p.seeds.iter().map(|c| Sel::Comp(*c)).collect();
        }
        Draft::Move(d) => moving::pick(asm, cad, d, s),
        Draft::Motor(_) | Draft::Spring(_) | Draft::Force(_) => {}
    }
    asm.a = preview;
    if let Draft::Motor(d) = &mut pm.draft {
        motion_ui::pick_motor(asm, cad, d, s);
    }
    if let Draft::Force(d) = &mut pm.draft {
        forces::pick(asm, cad, d, s);
    }
    if let Draft::Spring(d) = &mut pm.draft {
        spring::pick(asm, cad, d, s);
    }
    asm.pm = Some(pm);
    cad.needs_rebuild = true;
}

/// A pick for what drives a pattern: the part pattern, sketch or path it
/// follows, or a pin of the seed of a chain.
fn pick_driver(asm: &Asm, cad: &mut Cad, d: &mut PatternDraft, s: Sel) {
    let feature = |s: &Sel| match *s {
        Sel::CompFeature(c, f) => asm.a.comp(c).and_then(|x| asm.a.slot(x.part)).and_then(|slot| slot.doc.get(f)).map(|x| (c, f, x.kind.clone())),
        _ => None,
    };
    if let Some(k) = d.pin_focus {
        let r = asm.reference(&s, None).filter(|r| r.comp.is_some_and(|c| d.p.seeds.first() == Some(&c)) && asm.pin_at(r).is_some());
        let Some(Driven::Chain { pins, .. }) = &mut d.p.driven else { return };
        match r {
            Some(r) => {
                let mut both = pins.unwrap_or([r, r]);
                both[k.min(1)] = r;
                *pins = Some(both);
                // The other pin next, until both are there.
                d.pin_focus = if k == 0 && both[1] == r { Some(1) } else { None };
                cad.set_status("");
            }
            None => cad.set_status("Select a round face or edge of the link (a pin), of the component to repeat."),
        }
        return;
    }
    let found = feature(&s);
    match &mut d.p.driven {
        Some(Driven::Feature { comp, feature }) => match found {
            Some((c, f, FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. })) => (*comp, *feature) = (c, f),
            _ => cad.set_status("Select a linear or circular pattern of a part: in the tree, under its component."),
        },
        Some(Driven::Sketch { comp, sketch, .. }) => match found {
            Some((c, f, FeatureKind::Sketch { .. })) => (*comp, *sketch) = (c, f),
            _ => cad.set_status("Select a sketch of a part: in the tree, under its component."),
        },
        Some(Driven::Curve { path, .. } | Driven::Chain { path, .. }) => match (found, asm.reference(&s, None)) {
            (Some((c, f, FeatureKind::Sketch { .. })), _) => *path = PathRef::Sketch { comp: c, sketch: f },
            (_, Some(r)) if matches!(r.geo, Geo::Edge(_)) => {
                let mut v = match path {
                    PathRef::Edges(v) => std::mem::take(v),
                    PathRef::Sketch { .. } => vec![],
                };
                // Picked again: taken off.
                match v.iter().position(|x| *x == r) {
                    Some(i) => {
                        v.remove(i);
                    }
                    None => v.push(r),
                }
                *path = PathRef::Edges(v);
            }
            _ => cad.set_status("Select edges of the path, or a sketch (in the tree, under its component)."),
        },
        None => {}
    }
}

pub fn commit(cad: &mut Cad) {
    // The preview must be the one of the present values.
    if cad.needs_rebuild {
        return;
    }
    let mut pattern = None;
    let mate = with(cad, |asm, cad| {
        let Some(pm) = &asm.pm else { return None };
        let made = pm.made.is_some();
        let mate = matches!(&pm.draft, Draft::Mate(d) if d.editing.is_none());
        if matches!(&pm.draft, Draft::Pattern(d) if d.p.mirror.as_ref().is_some_and(|m| m.hand)) {
            pattern = pm.made;
        }
        if made {
            if let Some(e) = asm.pm_error() {
                let e = e.clone();
                cad.set_status(e);
                return None;
            }
            let pm = asm.pm.take()?;
            asm.remember(pm.saved);
            cad.dirty_file = true;
        } else {
            asm.cancel();
        }
        cad.selection.clear();
        cad.set_status("");
        cad.needs_rebuild = true;
        Some(made && mate)
    });
    // Mirror Components: the opposite-hand parts get their files.
    if let (Some(p), Some(true)) = (pattern, mate.map(|m| m.is_some())) {
        hand_files(cad, p);
    }
    // The next mate, like in SolidWorks.
    if mate.flatten() == Some(true) {
        start_mate(cad, None);
    }
}

pub fn cancel(cad: &mut Cad) {
    with(cad, |asm, cad| {
        if let Some((_, dirty)) = &asm.outside {
            cad.dirty_file = *dirty;
        }
        asm.cancel();
        cad.selection.clear();
        cad.set_status("");
        cad.needs_rebuild = true;
    });
}

fn delete(cad: &mut Cad, items: Vec<Sel>) {
    // What a plugin's feature made for one of its points, as a valve in a
    // pipe, takes that point out of it.
    let comps: Vec<u32> = cad.asm.as_ref().map(|a| items.iter().filter_map(|s| a.comp_of(s)).filter(|c| a.a.comp(*c).is_some_and(|c| c.made_by.is_none())).collect()).unwrap_or_default();
    let less = crate::plugins::feature::without(cad, &comps);
    let again: Vec<u32> = less.iter().map(|l| l.0).collect();
    let let_go = |cad: &Cad| -> Vec<(String, String)> {
        let Some(a) = cad.asm.as_ref().map(|a| &a.a) else { return vec![] };
        a.plugin_features.iter().filter_map(|f| Some((f.name.clone(), crate::plugins::feature::let_go(a, f)?))).collect()
    };
    let before = let_go(cad);
    change(cad, |asm| {
        for (id, inputs, numbers) in less {
            crate::plugins::feature::renumber(&mut asm.a, id, &numbers);
            if let Some(f) = asm.a.plugin_features.iter_mut().find(|f| f.id == id) {
                f.inputs = inputs;
            }
        }
        // All that a plugin's feature made: the feature.
        let there = |c: &u32| items.contains(&Sel::Comp(*c));
        let whole: Vec<u32> = asm.a.plugin_features.iter().map(|f| f.id).filter(|id| Some(asm.a.made_by_plugin(*id)).is_some_and(|m| !m.is_empty() && m.iter().all(there))).collect();
        for id in whole {
            asm.a.delete_plugin_feature(id);
        }
        for s in &items {
            match s {
                Sel::Feature(f) => asm.a.delete_sketches(&[*f]),
                Sel::Mate(m) => asm.a.mates.retain(|x| x.id != *m),
                Sel::CompPattern(p) => asm.a.delete_pattern(*p),
                s => {
                    // An instance goes with its pattern only.
                    if let Some(c) = asm.comp_of(s).filter(|c| asm.a.comp(*c).is_some_and(|c| c.made_by.is_none())) {
                        asm.a.delete_comp(c);
                    }
                }
            }
        }
    });
    again.into_iter().for_each(crate::plugins::follows::remake);
    if let Some((name, why)) = let_go(cad).into_iter().find(|l| !before.contains(l)) {
        cad.set_status(format!("{name}: {why}"));
    }
}

pub fn delete_selected(cad: &mut Cad) {
    let items = cad.selection.clone();
    if !items.is_empty() {
        delete(cad, items);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Do {
    Open,
    /// Open, with what is around it.
    Edit,
    Fix,
    Hide,
    /// Only the components selected are shown.
    Isolate,
    ExitIsolate,
    /// The mates it has, in a window.
    ViewMates,
    Suppress,
    Flexible,
    Copy,
    Delete,
    ShowAll,
    /// A part that lives in the assembly only: its name.
    Rename,
    /// Such a part, into a file of its own.
    SaveExternal,
    /// An opposite-hand part: one of its own, no longer following the
    /// part it mirrors.
    Independent,
    /// Another size or length of a piece of hardware.
    EditHardware,
    /// Use the n-th configuration of its part.
    Config(usize),
    /// Change Transparency (on and off).
    Transparent,
    /// Replace Components.
    Replace,
    /// Post Process ▸ 3D Printing.
    Print,
    PrintWhole,
}

/// The configurations a component may use, and the one it uses.
pub fn configs_of(a: &Assembly, part: u32) -> (Vec<String>, String) {
    match a.slot(part) {
        Some(s) if s.sub.is_none() && s.hardware.is_none() && s.doc.configs.list.len() > 1 => (s.doc.config_names(), s.doc.config_name().to_string()),
        _ => (vec![], String::new()),
    }
}

fn act(cad: &mut Cad, comp: u32, what: Do) {
    match what {
        Do::Open => open_comp(cad, comp, false),
        Do::Replace => pack::start_replace(cad, comp),
        Do::Transparent => change(cad, |asm| {
            if let Some(c) = asm.a.comp_mut(comp) {
                c.transparent = !c.transparent;
            }
        }),
        Do::EditHardware => {
            cad.selection = vec![Sel::Comp(comp)];
            crate::hardware::open(cad, false);
        }
        Do::Edit => open_comp(cad, comp, true),
        Do::Delete => delete(cad, vec![Sel::Comp(comp)]),
        Do::Copy => change(cad, |asm| {
            if let Some(c) = asm.a.comp(comp).cloned() {
                let pose = beside(asm, c.part, c.pose);
                asm.a.add_comp(c.part, pose);
            }
        }),
        Do::ShowAll => change(cad, |asm| {
            asm.a.comps.iter_mut().for_each(|c| c.hidden = false);
            asm.a.isolated = None;
        }),
        Do::Isolate => {
            let Some(asm) = cad.asm.as_ref() else { return };
            let picked = asm.print_picks(&cad.selection, comp);
            isolate(cad, &picked);
        }
        Do::ExitIsolate => exit_isolate(cad),
        Do::ViewMates => {
            cad.selection = vec![Sel::Comp(comp)];
            if let Some(asm) = cad.asm.as_mut() {
                asm.view_mates = Some(comp);
            }
        }
        Do::Rename => {
            if let Some(asm) = cad.asm.as_mut()
                && let Some(name) = base_name(asm, comp)
            {
                asm.renaming = Some((comp, name));
            }
        }
        Do::SaveExternal => save_external(cad, comp),
        Do::Independent => make_independent(cad, comp),
        Do::Print => {
            // The components selected, together as they are in the assembly.
            use crate::print::Source;
            let Some(asm) = cad.asm.as_ref() else { return };
            let s: Vec<Source> = asm.print_picks(&cad.selection, comp).into_iter().map(Source::Component).collect();
            crate::print::request(cad, s);
        }
        Do::PrintWhole => crate::print::request(cad, vec![crate::print::Source::Part]),
        Do::Config(n) => {
            let Some(asm) = cad.asm.as_ref() else { return };
            let Some(part) = asm.a.comp(comp).map(|c| c.part) else { return };
            let Some(name) = configs_of(&asm.a, part).0.get(n).cloned() else { return };
            let mut error = None;
            change(cad, |asm| {
                if let Err(e) = asm.a.set_config(comp, &name) {
                    error = Some(e);
                }
            });
            match error {
                Some(e) => cad.set_status(e),
                None => cad.set_status(format!("The component now uses configuration \"{name}\".")),
            }
        }
        Do::Flexible => change(cad, |asm| {
            let on = !asm.a.comp(comp).is_some_and(|c| c.flexible);
            asm.make_flexible(comp, on);
        }),
        _ => change(cad, |asm| {
            if let Some(c) = asm.a.comp_mut(comp) {
                match what {
                    Do::Fix => c.fixed = !c.fixed,
                    Do::Hide => c.hidden = !c.hidden,
                    _ => c.suppressed = !c.suppressed,
                }
            }
        }),
    }
}

/// Isolate: only these components are shown, until Exit Isolate.
pub fn isolate(cad: &mut Cad, comps: &[u32]) {
    change(cad, |asm| {
        let before: Vec<u32> = asm.a.comps.iter().filter(|c| c.hidden).map(|c| c.id).collect();
        asm.a.comps.iter_mut().for_each(|c| c.hidden = !comps.contains(&c.id));
        // Isolated again while isolated: the way back is still the first.
        if asm.a.comps.iter().any(|c| c.hidden) {
            asm.a.isolated.get_or_insert(before);
        }
    });
}

/// Show Hidden Components: the hidden ones are shown instead of the others,
/// to click those that are to be shown again, until [`exit_show_hidden`].
pub fn show_hidden(cad: &mut Cad) {
    if cad.asm.as_ref().is_some_and(|a| a.unhiding) {
        exit_show_hidden(cad);
        return;
    }
    if !cad.asm.as_ref().is_some_and(|a| a.a.comps.iter().any(|c| c.hidden && !c.suppressed)) {
        cad.set_status("There are no hidden components.");
        return;
    }
    cancel(cad);
    with(cad, |asm, cad| {
        motion::stop(asm);
        asm.unhiding = true;
        cad.hover = None;
        cad.eval.measure = false;
        cad.set_status("Click the components to show. Then Exit Show-Hidden, or Esc.");
    });
}

/// Is that going on?
pub fn showing_hidden(cad: &Cad) -> bool {
    cad.in_assembly() && cad.asm.as_ref().is_some_and(|a| a.unhiding)
}

/// Back to the components that are shown, with those clicked meanwhile.
pub fn exit_show_hidden(cad: &mut Cad) {
    if let Some(asm) = cad.asm.as_mut().filter(|a| a.unhiding) {
        asm.unhiding = false;
        cad.hover = None;
        cad.needs_rebuild = true;
        cad.set_status("");
    }
}

/// It ends by itself when something else begins, or none is hidden any more.
fn end_show_hidden(cad: &mut Cad) {
    let Some(asm) = cad.asm.as_ref().filter(|a| a.unhiding) else { return };
    let none = !asm.a.comps.iter().any(|c| c.hidden && !c.suppressed);
    if none || asm.busy() || asm.in_motion() || asm.editing.is_some() || cad.in_drawing || cad.eval.measure || cad.sketch.is_some() || cad.pm.is_some() {
        let said = cad.status.clone();
        exit_show_hidden(cad);
        cad.set_status(if none { "All components are shown.".into() } else { said });
    }
}

/// Exit Isolate: what was shown before is shown again.
pub fn exit_isolate(cad: &mut Cad) {
    if !cad.asm.as_ref().is_some_and(|a| a.a.isolated.is_some()) {
        return;
    }
    change(cad, |asm| {
        let before = asm.a.isolated.take().unwrap_or_default();
        asm.a.comps.iter_mut().for_each(|c| c.hidden = before.contains(&c.id));
    });
}

/// Does the component's part live in the assembly only?
pub fn is_virtual(asm: &Asm, comp: u32) -> bool {
    asm.a.comp(comp).and_then(|c| asm.a.slot(c.part)).is_some_and(|s| s.path.is_none() && s.mirror_of.is_none() && s.sub.is_none())
}

/// The name in the tree before "<1>".
pub fn base_name(asm: &Asm, comp: u32) -> Option<String> {
    let c = asm.a.comp(comp)?;
    c.name.clone().or_else(|| asm.a.slot(c.part).map(|s| s.doc.name.clone()))
}

/// Rename in the tree: a virtual part is named; any other component gets a
/// name of its own, and its file keeps its name.
pub fn rename(cad: &mut Cad, comp: u32, name: &str) {
    let Some(asm) = cad.asm.as_ref() else { return };
    let hw = asm.a.comp(comp).and_then(|c| asm.a.slot(c.part)).is_some_and(|s| s.hardware.is_some());
    if is_virtual(asm, comp) && !hw { rename_part(cad, comp, name) } else { rename_comp(cad, comp, name) }
}

/// Rename Component: empty, or its file's name, is back to its file's name.
pub fn rename_comp(cad: &mut Cad, comp: u32, name: &str) {
    let name = name.trim().to_string();
    let Some(asm) = cad.asm.as_ref() else { return };
    let Some(c) = asm.a.comp(comp) else { return };
    let file = asm.a.slot(c.part).map(|s| s.doc.name.clone()).unwrap_or_default();
    let new = (!name.is_empty() && name != file).then_some(name);
    if c.name == new {
        return;
    }
    if new.as_ref().is_some_and(|n| n.contains(['<', '>', '/', '\\'])) {
        cad.set_status("A component name cannot have < > / \\ in it.");
        return;
    }
    change(cad, |asm| {
        if let Some(c) = asm.a.comps.iter_mut().find(|c| c.id == comp) {
            c.name = new.clone();
        }
    });
}

/// Give the part of a virtual component another name.
pub fn rename_part(cad: &mut Cad, comp: u32, name: &str) {
    let name = name.trim().to_string();
    let Some(asm) = cad.asm.as_ref() else { return };
    let Some(part) = asm.a.comp(comp).map(|c| c.part) else { return };
    if name.is_empty() || asm.a.slot(part).is_some_and(|s| s.doc.name == name) {
        return;
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        cad.set_status("A part name cannot have / \\ : * ? \" < > | in it.");
        return;
    }
    if asm.a.parts.iter().any(|s| s.id != part && s.doc.name == name) {
        cad.set_status(format!("There is a part named {name} in this assembly already."));
        return;
    }
    change(cad, |asm| {
        if let Some(s) = asm.a.slot_mut(part) {
            let mut d = (*s.doc).clone();
            d.name = name.clone();
            s.doc = Arc::new(d);
        }
    });
}

/// Save Part (in External File): a virtual part gets a file of its own,
/// which the assembly uses from then on.
fn save_external(cad: &mut Cad, comp: u32) {
    let Some(asm) = cad.asm.as_ref() else { return };
    let Some(part) = asm.a.comp(comp).map(|c| c.part) else { return };
    let Some(slot) = asm.a.slot(part) else { return };
    let Some(path) = platform::save_path("Mendy CAD Part", mendy_document::files::PART, &slot.doc.name) else { return };
    let mut doc = (*slot.doc).clone();
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        doc.name = stem.to_string();
    }
    if let Err(e) = platform::write_atomic(&path, doc.to_json()) {
        cad.set_status(format!("{} was not saved: {e}", path.display()));
        return;
    }
    let shown = path_text(&path);
    change(cad, |asm| {
        if let Some(s) = asm.a.slot_mut(part) {
            s.doc = Arc::new(doc);
            s.path = Some(shown.clone());
            s.dirty = false;
        }
    });
    cad.set_status(format!("Saved as {shown}; the assembly uses this file now."));
}

/// What the file of an opposite-hand part holds: the features of the part
/// it mirrors, then a Mirror of all of it about the Right Plane that keeps
/// only the mirrored bodies (as the opposite hand is shown).
fn hand_doc(orig: &Slot, name: &str) -> Document {
    let mut doc = (*orig.doc).clone();
    doc.name = name.to_string();
    doc.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Right), alone: true, bodies: vec![], more: Default::default() });
    doc
}

/// A file named `stem` in `dir` that is not there yet, or is `own`.
fn free_file(dir: &Path, stem: &str, own: Option<&str>) -> PathBuf {
    use mendy_document::files::{Kind, in_folder};
    let at = |n: u32| in_folder(dir, &if n < 2 { stem.to_string() } else { format!("{stem} ({n})") }, Kind::Part);
    (1..).map(at).find(|p| !p.exists() || own == Some(path_text(p).as_str())).unwrap_or_else(|| at(1))
}

/// After Mirror Components: the opposite-hand parts it made get files of
/// their own, named as their parts with the prefix or suffix, beside them or
/// in the new folder there; with Break link to original part, each is a part
/// of its own from then on. Parts that live in the assembly only (and all,
/// in the browser) keep the opposite hand there.
fn hand_files(cad: &mut Cad, pattern: u32) {
    let Some(asm) = cad.asm.as_ref() else { return };
    let Some(m) = asm.a.patterns.iter().find(|p| p.id == pattern).and_then(|p| p.mirror.clone()).filter(|m| m.hand) else { return };
    let used: HashSet<u32> = asm.a.comps.iter().filter(|c| c.made_by.is_some_and(|x| x.pattern == pattern)).map(|c| c.part).collect();
    let mut made = vec![];
    let mut failed = vec![];
    for s in asm.a.parts.iter().filter(|s| used.contains(&s.id) && s.sub.is_none()) {
        let Some(orig) = s.mirror_of.and_then(|o| asm.a.slot(o)) else { continue };
        let file = orig.path.as_deref().filter(|_| !platform::WEB).map(Path::new);
        let name = m.files.name(&file.and_then(|f| f.file_stem()).map_or(orig.doc.name.clone(), |n| n.to_string_lossy().into_owned()));
        let path = file.and_then(Path::parent).map(|dir| {
            let dir = m.files.folder.as_deref().map_or(dir.to_path_buf(), |f| dir.join(f));
            free_file(&dir, &name, s.path.as_deref())
        });
        let mut doc = hand_doc(orig, &name);
        if let Some(p) = &path {
            if let Some(stem) = p.file_stem().and_then(|n| n.to_str()) {
                doc.name = stem.to_string();
            }
            let wrote = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| platform::write_atomic(p, doc.to_json()));
            if let Err(e) = wrote {
                failed.push(format!("{}: {e}", p.display()));
                continue;
            }
        }
        made.push((s.id, doc, path.map(|p| path_text(&p))));
    }
    if made.is_empty() && failed.is_empty() {
        return;
    }
    let n = made.len();
    change(cad, |asm| {
        for (id, doc, path) in made {
            if m.files.break_link {
                asm.a.unlink_hand(id, doc, path);
            } else if let Some(s) = asm.a.slot_mut(id) {
                s.doc = Arc::new(doc);
                s.path = path;
            }
        }
    });
    cad.set_status(if failed.is_empty() { format!("{n} opposite-hand part(s) saved.") } else { format!("Not saved: {}", failed.join("; ")) });
}

/// Make Independent: the component gets a part of its own, a copy of the
/// one it used, in a file asked for. An opposite-hand part's copy is made of
/// the features of the part it mirrors, then a Mirror of all of it, and the
/// link to that part is broken. In the browser the copy lives in the
/// assembly, to be saved with it.
fn make_independent(cad: &mut Cad, comp: u32) {
    let Some(asm) = cad.asm.as_ref() else { return };
    let Some(c) = asm.a.comp(comp) else { return };
    let part = c.part;
    let Some(slot) = asm.a.slot(part) else { return };
    if slot.sub.is_some() || slot.hardware.is_some() {
        return;
    }
    let orig = slot.mirror_of.and_then(|o| asm.a.slot(o));
    let mut doc = match orig {
        Some(o) => hand_doc(o, &slot.doc.name),
        None => (*slot.doc).clone(),
    };
    let config = orig.map_or(slot.config.clone(), |o| o.config.clone());
    let path = if platform::WEB {
        None
    } else {
        let Some(path) = platform::save_path("Mendy CAD Part", mendy_document::files::PART, &doc.name) else { return };
        if slot.path.as_deref() == Some(path_text(&path).as_str()) {
            cad.set_status("That is the file it uses now: give the copy another name.");
            return;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            doc.name = stem.to_string();
        }
        if let Err(e) = platform::write_atomic(&path, doc.to_json()) {
            cad.set_status(format!("{} was not saved: {e}", path.display()));
            return;
        }
        Some(path_text(&path))
    };
    let hand = orig.is_some();
    let shown = path.clone();
    change(cad, |asm| {
        if hand {
            // All the instances of the opposite hand: they are one part.
            asm.a.unlink_hand(part, doc, path);
            if let Some(s) = asm.a.slot_mut(part) {
                s.config = config;
            }
            return;
        }
        let id = asm.a.add_part(doc, path.clone());
        if let Some(s) = asm.a.slot_mut(id) {
            s.config = config;
            s.dirty = path.is_none();
        }
        if let Some(c) = asm.a.comp_mut(comp) {
            c.part = id;
            c.number = 1;
        }
    });
    cad.needs_rebuild = true;
    cad.set_status(match shown {
        Some(p) => format!("Saved as {p}: the component uses this part of its own now."),
        None => "The component uses a part of its own now, kept in the assembly.".into(),
    });
}

/// A free place to the right of everything, for a component turned like `like`.
fn beside(asm: &Asm, part: u32, like: Pose) -> Pose {
    let reach = |part: u32, pose: Pose| {
        let mut x = (f64::INFINITY, f64::NEG_INFINITY);
        if let Some((a, b)) = asm.shape(part).and_then(|o| o.bbox) {
            for i in 0..8 {
                let p = pose.point(DVec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }));
                x = (x.0.min(p.x), x.1.max(p.x));
            }
        }
        x
    };
    let right = asm.a.comps.iter().filter(|c| !c.suppressed).map(|c| reach(c.part, c.pose).1).fold(f64::NEG_INFINITY, f64::max);
    let left = reach(part, like).0;
    if right.is_finite() && left.is_finite() { Pose { t: like.t + DVec3::X * (right + 10.0 - left), ..like } } else { like }
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// A file was renamed: the parts and subassemblies of this window's
/// assemblies that use it follow it (and those assemblies have changed).
pub fn follow_rename(cad: &mut Cad, from: &Path, to: &Path) {
    fn walk(a: &mut Assembly, from: &str, to: &str, stem: &str) -> bool {
        let mut changed = false;
        for s in &mut a.parts {
            if let Some(sub) = s.sub.as_mut() {
                let mut inner = (**sub).clone();
                if walk(&mut inner, from, to, stem) {
                    *sub = Arc::new(inner);
                    changed = true;
                }
            }
            if s.path.as_deref() == Some(from) {
                s.path = Some(to.to_string());
                if let Some(sub) = s.sub.as_mut() {
                    Arc::make_mut(sub).name = stem.to_string();
                }
                Arc::make_mut(&mut s.doc).name = stem.to_string();
                changed = true;
            }
        }
        changed
    }
    let (from, to, stem) = (path_text(from), path_text(to), to.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned()));
    let Some(asm) = cad.asm.as_mut() else { return };
    let in_front = asm.editing.is_none();
    if walk(&mut asm.a, &from, &to, &stem) {
        if in_front {
            cad.dirty_file = true;
        } else {
            asm.dirty = true;
        }
    }
    let mut up = asm.parent.as_mut();
    while let Some(a) = up {
        if walk(&mut a.a, &from, &to, &stem) {
            a.dirty = true;
        }
        up = a.parent.as_mut();
    }
}

/// The plans of the assembly in front, that are shown: the component, where
/// it is, and its lines there.
pub fn plans(cad: &Cad) -> Vec<(u32, Pose, Arc<Vec<mendy_document::plan::Line>>)> {
    cad.asm.as_ref().filter(|_| cad.in_assembly()).map_or(vec![], |a| mendy_document::plan::of(&a.a))
}

/// The box around those.
pub fn plan_box(cad: &Cad) -> Option<(DVec3, DVec3)> {
    // Around a sketch of the assembly: its components.
    if layout::active(cad) {
        return cad.ghost.as_ref().and_then(|g| g.bbox);
    }
    cad.asm.as_ref().filter(|_| cad.in_assembly()).and_then(|a| mendy_document::plan::bounds(&a.a))
}

/// A DXF inserted as a component: a plan, that lies on the floor.
fn plan_inserted(cad: &mut Cad, file: platform::Opened) {
    let name = file.name.clone();
    match crate::picture_ui::bytes_of(file).and_then(|b| mendy_document::import::dxf::read(&b)) {
        Ok(r) => {
            let mut t = format!("{name}: {} lines and curves and {} texts, on the Top Plane. Hide it in the tree", r.count, r.texts);
            if !r.skipped.is_empty() {
                t += &format!(". Left out: {}", r.skipped.iter().map(|(k, n)| format!("{n} {}", k.to_lowercase())).collect::<Vec<_>>().join(", "));
            }
            let stem = name.rsplit_once('.').map_or(name.as_str(), |x| x.0);
            cad.insert_next = Some((mendy_document::plan::part(stem, r), None, None));
            cad.set_status(t + ".");
        }
        Err(e) => cad.set_status(format!("{name}: {e}")),
    }
}

/// A part that Insert Components asked for is here.
pub fn inserted(cad: &mut Cad, file: platform::Opened) {
    if mendy_document::import::ext(&file.name) == "dxf" {
        return plan_inserted(cad, file);
    }
    // The same file again is the same part, as it is saved now.
    reload_parts(cad);
    if mendy_document::files::kind(&file.name) == Some(mendy_document::files::Kind::Assembly) {
        let name = mendy_document::files::stem(&file.name);
        let path = file.path.as_deref().map(path_text);
        // An assembly cannot contain itself.
        let mut open: Vec<String> = cad.path.as_deref().map(path_text).into_iter().collect();
        let mut up = cad.asm.as_ref().and_then(|a| a.parent.as_ref());
        while let Some(a) = up {
            open.extend(a.path.as_deref().map(path_text));
            up = a.parent.as_ref();
        }
        match file.text.and_then(|s| Assembly::from_json(&s)) {
            Ok(mut a) => {
                a.name = name.to_string();
                refresh_parts(&mut a, file.path.as_deref().and_then(Path::parent), 0, &OpenDocs::of(cad));
                if path.as_ref().is_some_and(|p| open.contains(p)) || open.iter().any(|p| a.uses_file(p)) {
                    cad.set_status("An assembly cannot contain itself.");
                } else {
                    cad.insert_next = Some((Document::new(name), Some(a), path));
                }
            }
            Err(e) => cad.set_status(format!("Insert failed: {e}")),
        }
        return;
    }
    // As it is in its own tab, when it is changed there and not saved.
    let open = file.path.as_deref().and_then(|p| OpenDocs::of(cad).part(p).cloned());
    let doc = match open.map_or_else(|| file.text.and_then(|s| Document::from_json(&s)), Ok) {
        Ok(mut d) => {
            crate::bodies::refresh(&mut d, file.path.as_deref().and_then(Path::parent), 0);
            d.name = mendy_document::files::stem(&file.name).to_string();
            d
        }
        Err(e) => {
            cad.set_status(format!("Insert failed: {e}"));
            return;
        }
    };
    cad.insert_next = Some((doc, None, file.path.map(|p| path_text(&p))));
}

/// Its size is needed to find a place for it, so the kernel must see it first.
pub fn place_inserted(cad: &mut Cad, kernel: &mut Kernel) {
    place_inserted_at(cad, kernel, &[(None, None)], None);
}

/// The same, a component at each of `places`: where, and how it is turned.
/// What is not given is as usual, beside the others.
pub fn place_inserted_at(cad: &mut Cad, kernel: &mut Kernel, places: &[(Option<DVec3>, Option<DQuat>)], fixed: Option<bool>) -> Vec<u32> {
    let mut made = vec![];
    let Some((doc, sub, path)) = cad.insert_next.take() else { return made };
    // Replace Components asked for this file.
    let replace = cad.asm.as_mut().and_then(|a| a.replace.take()).filter(|r| r.waiting);
    let mut changed = 0;
    change(cad, |asm| {
        // The same file again is the same part.
        let part = match sub {
            Some(a) => asm.a.add_sub(a, path),
            None => asm.a.add_part(doc, path),
        };
        if !asm.shapes.contains_key(&part) {
            if let Some(s) = asm.a.slot(part) {
                let x = build_shape(kernel, s, false, 0);
                kernel.assembly_group(part, &x.leaves);
                asm.shapes.insert(part, x);
            }
        }
        match &replace {
            Some(r) => changed = asm.a.replace_comps(&r.comps, part, r.all).len(),
            None => {
                for (at, turn) in places {
                    // A plan stays where its own origin is.
                    let plan = asm.a.slot(part).is_some_and(|s| s.sub.is_none() && mendy_document::plan::is_plan(&s.doc));
                    let mut pose = if at.is_some() || plan { Pose::default() } else { beside(asm, part, Pose::default()) };
                    pose = Pose { t: at.unwrap_or(pose.t), q: turn.unwrap_or(pose.q) };
                    let id = asm.a.add_comp(part, pose);
                    if let (Some(on), Some(c)) = (fixed.or(plan.then_some(true)), asm.a.comp_mut(id)) {
                        c.fixed = on;
                    }
                    made.push(id);
                }
            }
        }
    });
    if replace.is_some() {
        cad.set_status(if changed == 1 { "1 component replaced".to_string() } else { format!("{changed} components replaced") });
        return made;
    }
    cad.view_requests.push(ViewRequest::Fit);
    made
}

/// A component pattern, made in one step.
pub fn add_pattern(cad: &mut Cad, mut p: Pattern) -> u32 {
    let mut made = 0;
    change(cad, |asm| {
        // (What it follows says how many; the placing makes them.)
        if p.driven.is_some() && let Ok(m) = asm.driven_moves(&p) {
            p.count = m.len() as u32 + 1;
        }
        p.id = asm.a.new_id();
        p.name = asm.a.new_name(Repeat::of(&p).base());
        made = p.id;
        asm.a.patterns.push(p);
        asm.a.sync_pattern(made);
    });
    made
}

pub fn remove_pattern(cad: &mut Cad, id: u32) {
    change(cad, |asm| asm.a.delete_pattern(id));
}

/// An appearance for these components alone, or none.
pub fn set_look(cad: &mut Cad, comps: &[u32], look: Option<mendy_document::looks::Appearance>) {
    change(cad, |asm| {
        for c in comps {
            if let Some(c) = asm.a.comp_mut(*c) {
                c.look = look.clone().map(Box::new);
            }
        }
    });
}

/// A part that exists in this assembly only.
pub(crate) fn new_part(cad: &mut Cad) {
    let mut made = None;
    change(cad, |asm| {
        let name = asm.a.new_name("Part");
        let part = asm.a.add_part(Document { units: asm.a.units, color: crate::prefs::get().part, ..Document::new(&name) }, None);
        made = Some(asm.a.add_comp(part, Pose::default()));
    });
    if let Some(c) = made {
        open_comp(cad, c, true);
    }
}

// ---------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------

fn install(cad: &mut Cad, a: Assembly, path: Option<PathBuf>) {
    cad.doc = Document::new(&a.name);
    cad.asm = Some(Box::new(Asm::new(a)));
    cad.path = path;
    cad.needs_rebuild = true;
    cad.selection.clear();
    cad.hover = None;
}

pub fn new_assembly(cad: &mut Cad) {
    if commands::may_open(cad, crate::prompt::Next::NewAssembly) {
        start_new(cad);
    }
}

/// Without asking about what is open.
pub fn start_new(cad: &mut Cad) {
    commands::fresh_doc(cad);
    install(cad, Assembly { units: crate::prefs::get().units, ..Assembly::new("Assem1") }, None);
    cad.set_status("Insert Components brings in parts.");
}

/// Put a component somewhere, as one step to undo.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
/// Show a component see-through, or not (Change Transparency).
pub fn set_transparent(cad: &mut Cad, comp: u32, on: bool) {
    change(cad, |asm| {
        if let Some(c) = asm.a.comp_mut(comp) {
            c.transparent = on;
        }
    });
}

pub fn place(cad: &mut Cad, comp: u32, at: Option<DVec3>, turn: Option<DQuat>, fixed: Option<bool>, hidden: Option<bool>, flexible: Option<bool>) {
    change(cad, |asm| {
        if let Some(on) = flexible {
            asm.make_flexible(comp, on);
        }
        if let Some(c) = asm.a.comp_mut(comp) {
            c.pose = Pose { t: at.unwrap_or(c.pose.t), q: turn.unwrap_or(c.pose.q) };
            c.fixed = fixed.unwrap_or(c.fixed);
            c.hidden = hidden.unwrap_or(c.hidden);
        }
    });
}

/// The same for one of many steps that are one edit: whoever holds the edit
/// keeps what Undo goes back to, and builds once at the end.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn place_held(cad: &mut Cad, comp: u32, at: Option<DVec3>, turn: Option<DQuat>, fixed: Option<bool>, hidden: Option<bool>) {
    with(cad, |asm, cad| {
        asm.cancel();
        motion::stop(asm);
        if let Some(c) = asm.a.comp_mut(comp) {
            c.pose = Pose { t: at.unwrap_or(c.pose.t), q: turn.unwrap_or(c.pose.q) };
            c.fixed = fixed.unwrap_or(c.fixed);
            c.hidden = hidden.unwrap_or(c.hidden);
        }
        if !asm.a.comps.iter().any(|c| c.hidden) {
            asm.a.isolated = None;
        }
        cad.needs_rebuild = true;
        cad.selection.clear();
        cad.hover = None;
    });
}

/// A mate between two things. Nothing changes if it cannot hold.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
pub fn add_mate(cad: &mut Cad, kernel: &mut Kernel, kind: MateKind, a: Sel, b: Sel, more: &[Sel], value: Option<f64>, align: Option<bool>, flip: Option<bool>, lock_rot: bool, ratio: Option<(f64, f64)>, misaligned: Option<(Option<&str>, Misalign)>) -> Result<String, String> {
    let mut wrong = None;
    cad.selection.clear();
    start_mate(cad, None);
    with(cad, |asm, cad| {
        // The kind first, where it decides what may be picked (a cam's face
        // is no geometry of its own).
        if kind.takes_more() || kind == MateKind::Cam {
            if let Some(Draft::Mate(d)) = asm.pm.as_mut().map(|p| &mut p.draft) {
                d.kind = kind;
                d.chosen = true;
            }
        }
        // In the order they belong: Slot takes both sides first.
        let order: Vec<Sel> = match (kind, more) {
            (MateKind::Slot, [c, ..]) => vec![a, *c, b],
            (_, [c, d, ..]) => vec![a, *c, b, *d],
            _ => [a, b].into_iter().chain(more.iter().copied()).collect(),
        };
        for s in order {
            pm_pick(asm, cad, s, None);
        }
        let Some(mut pm) = asm.pm.take() else { return };
        if let Draft::Mate(d) = &mut pm.draft {
            d.kind = kind;
            d.chosen = true;
            let shown = std::mem::replace(&mut asm.a, pm.saved.clone());
            asm.guess(d);
            asm.a = shown;
            d.align = align.unwrap_or(d.align);
            d.flip = flip.unwrap_or(d.flip);
            d.lock_rot = lock_rot && kind == MateKind::Concentric;
            d.axes |= lock_rot;
            d.value = value.unwrap_or(if kind == MateKind::Angle { 45.0 } else { 10.0 });
            // Gear: the Ratio fields, instead of the sizes of the faces.
            if let Some(r) = ratio.filter(|r| kind == MateKind::Gear && r.0 > 0.0 && r.1 > 0.0) {
                d.teeth = r;
            }
            // Holes out of line: linked to the concentric mate named, or the one most out of line.
            if let Some((name, how)) = misaligned.filter(|_| kind == MateKind::Concentric) {
                let others = asm.linkable(d, pm.made);
                let found = match name {
                    Some(n) => others.iter().find(|o| o.1 == n),
                    None => others.iter().max_by(|a, b| a.2.total_cmp(&b.2)),
                };
                match found {
                    Some(o) => d.misaligned = Some(Misaligned { linked: o.0, how }),
                    None => wrong = Some(format!("There is no other concentric mate between these two components{}.", name.map_or(String::new(), |n| format!(" named {n}")))),
                }
            }
        }
        asm.pm = Some(pm);
        cad.needs_rebuild = true;
    });
    rebuild(cad, kernel);
    let made = cad.asm.as_ref().and_then(|x| {
        let id = x.pm.as_ref()?.made?;
        Some((x.a.mates.iter().find(|m| m.id == id)?.name.clone(), x.pm_error().cloned()))
    });
    if let Some(e) = wrong {
        cancel(cad);
        rebuild(cad, kernel);
        return Err(e);
    }
    match made {
        Some((name, None)) => {
            commit(cad);
            // It goes on with the next mate.
            cancel(cad);
            rebuild(cad, kernel);
            Ok(name)
        }
        other => {
            cancel(cad);
            rebuild(cad, kernel);
            Err(other.and_then(|o| o.1).unwrap_or("These two cannot be mated: they must be faces, edges or planes of different components.".into()))
        }
    }
}

/// File > Make Assembly from Part.
pub fn make_from_part(cad: &mut Cad) {
    if cad.asm.is_some() {
        return;
    }
    if cad.sketch.is_some() {
        commands::exit_sketch(cad, true);
    }
    if cad.pm.is_some() {
        cad.pm_from_sketch = None;
        commands::cancel_pm(cad);
    }
    if !crate::drawing::confirm(cad, crate::prompt::Next::MakeAssembly) {
        return;
    }
    let (doc, path, dirty) = (cad.doc.clone(), cad.path.clone(), cad.dirty_file);
    commands::fresh_doc(cad);
    let mut a = Assembly::new("Assem1");
    let part = a.add_part(doc, path.map(|p| path_text(&p)));
    if let Some(s) = a.slot_mut(part) {
        s.dirty = dirty;
    }
    a.add_comp(part, Pose::default());
    install(cad, a, None);
    cad.dirty_file = true;
    cad.view_requests.push(ViewRequest::Fit);
}

/// Parts and subassemblies open in other tabs with changes that are not
/// saved yet: an assembly shows them as they are there, not as their files
/// still are.
#[derive(Default)]
struct OpenDocs {
    parts: Vec<(PathBuf, Document)>,
    subs: Vec<(PathBuf, Assembly)>,
}

fn real_path(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

impl OpenDocs {
    fn of(cad: &Cad) -> OpenDocs {
        let mut all = OpenDocs::default();
        if platform::WEB {
            return all;
        }
        for t in &cad.tabs {
            if let Some(p) = t.path.as_deref().filter(|_| t.dirty_file) {
                match t.asm.as_ref().filter(|a| a.editing.is_none()) {
                    Some(a) => all.subs.push((real_path(p), a.a.clone())),
                    None => all.parts.push((real_path(p), t.doc.clone())),
                }
            }
        }
        // What was changed from within an assembly, after the parts that
        // have a tab of their own.
        for t in &cad.tabs {
            let mut up = t.asm.as_deref();
            while let Some(a) = up {
                all.slots(&a.a);
                up = a.parent.as_deref();
            }
        }
        for a in &mut all.subs {
            clean(&mut a.1);
        }
        all
    }

    fn slots(&mut self, a: &Assembly) {
        for s in &a.parts {
            if let Some(sub) = &s.sub {
                self.slots(sub);
            } else if let Some(p) = s.path.as_deref().filter(|_| s.dirty && s.config.is_none() && s.mirror_of.is_none()) {
                self.parts.push((real_path(p.as_ref()), (*s.doc).clone()));
            }
        }
    }

    fn part(&self, p: &Path) -> Option<&Document> {
        if self.parts.is_empty() {
            return None;
        }
        let p = real_path(p);
        self.parts.iter().find(|x| x.0 == p).map(|x| &x.1)
    }

    fn sub(&self, p: &Path) -> Option<&Assembly> {
        if self.subs.is_empty() {
            return None;
        }
        let p = real_path(p);
        self.subs.iter().find(|x| x.0 == p).map(|x| &x.1)
    }
}

/// Changed elsewhere, where it is also saved: not from here.
fn clean(a: &mut Assembly) {
    for s in &mut a.parts {
        s.dirty = false;
        if let Some(sub) = s.sub.as_mut().filter(|a| any_dirty(a)) {
            clean(Arc::make_mut(sub));
        }
    }
}

/// Read the parts again: their files may have changed, or they are open in
/// another tab with changes (`open`). Returns those missing.
fn refresh_parts(a: &mut Assembly, dir: Option<&Path>, depth: u32, open: &OpenDocs) -> Vec<String> {
    let mut missing = vec![];
    if depth > 16 {
        return missing;
    }
    for s in a.parts.iter_mut().filter(|s| s.mirror_of.is_none()) {
        // Changed here and not saved yet: that is the one to keep.
        if s.dirty || s.sub.as_deref().is_some_and(any_dirty) {
            continue;
        }
        let p = s.path.clone().map(PathBuf::from);
        // Moved along with the assembly, maybe.
        let near = dir.zip(p.as_ref().and_then(|p| p.file_name())).map(|(d, n)| d.join(n));
        let places = || [p.clone(), near.clone()].into_iter().flatten();
        let stem = |p: &Path| p.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        if let Some(old) = &s.sub {
            let read = |p: &Path| open.sub(p).cloned().or_else(|| Assembly::from_json(&std::fs::read_to_string(p).ok()?).ok());
            let found = places().find_map(|p| Some((read(&p)?, p)));
            let (mut sub, at) = match found {
                Some((mut sub, p)) => {
                    sub.name = stem(&p);
                    s.path = Some(path_text(&p));
                    (sub, Some(p))
                }
                None => {
                    if p.is_some() {
                        missing.push(s.doc.name.clone());
                    }
                    ((**old).clone(), None)
                }
            };
            missing.extend(refresh_parts(&mut sub, at.as_deref().and_then(Path::parent).or(dir), depth + 1, open));
            // The same as before: kept, so that it is not built again.
            if s.sub.as_ref().is_none_or(|old| old.to_json() != sub.to_json()) {
                s.doc = Arc::new(Document::new(&sub.name));
                s.sub = Some(Arc::new(sub));
            }
            continue;
        }
        if p.is_none() {
            continue;
        }
        let read = |p: &Path| open.part(p).cloned().or_else(|| Document::from_json(&std::fs::read_to_string(p).ok()?).ok());
        match places().find_map(|p| Some((read(&p)?, p))) {
            Some((mut doc, p)) => {
                crate::bodies::refresh(&mut doc, p.parent(), 0);
                // The configuration this component uses.
                if let Some(c) = &s.config {
                    match doc.in_config(c) {
                        Ok(d) => doc = d,
                        Err(e) => missing.push(format!("{} ({e})", s.doc.name)),
                    }
                }
                let doc = Document { name: stem(&p), ..doc };
                // As saved: what is not kept in files (solver reports) does not count.
                if *s.doc != doc && s.doc.to_json() != doc.to_json() {
                    s.doc = Arc::new(doc);
                }
                s.path = Some(path_text(&p));
            }
            None => missing.push(s.doc.name.clone()),
        }
    }
    missing
}

/// Parts and subassemblies that were changed in another tab, saved or not,
/// or whose files were written by another program since they were read, come
/// in again, unless they were changed here. True when one did.
pub fn reload_parts(cad: &mut Cad) -> bool {
    if platform::WEB {
        return false;
    }
    let dir = cad.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    if cad.asm.as_ref().is_none_or(|a| a.editing.is_some() || a.busy()) {
        return false;
    }
    let open = OpenDocs::of(cad);
    let Some(asm) = cad.asm.as_mut() else { return false };
    let mut a = asm.a.clone();
    refresh_parts(&mut a, dir.as_deref(), 0, &open);
    let moved = |s: &Slot| asm.a.slot(s.id).is_some_and(|o| !Arc::ptr_eq(&o.doc, &s.doc) || o.sub.as_ref().zip(s.sub.as_ref()).is_some_and(|(x, y)| !Arc::ptr_eq(x, y)));
    let names: Vec<String> = a.parts.iter().filter(|s| moved(s)).map(|s| s.doc.name.clone()).collect();
    if names.is_empty() {
        return false;
    }
    asm.a = a;
    cad.needs_rebuild = true;
    cad.set_status(format!("Read again: {}.", names.join(", ")));
    true
}

/// An assembly file that was asked for is here.
pub fn opened(cad: &mut Cad, file: platform::Opened) {
    match file.text.and_then(|s| Assembly::from_json(&s)) {
        Ok(mut a) => {
            commands::fresh_doc(cad);
            if mendy_document::files::kind(&file.name).is_some() {
                a.name = mendy_document::files::stem(&file.name).to_string();
            }
            let missing = refresh_parts(&mut a, file.path.as_deref().and_then(Path::parent), 0, &OpenDocs::of(cad));
            install(cad, a, file.path);
            cad.opening = true;
            cad.recent_note = true;
            if !missing.is_empty() {
                cad.set_status(format!("Not found, so the copies in the assembly are used: {}", missing.join(", ")));
            }
            cad.view_requests.push(ViewRequest::Fit);
        }
        Err(e) => cad.set_status(format!("Open failed: {e}")),
    }
}

/// The assembly of a drawing that was opened.
pub fn install_for_drawing(cad: &mut Cad, snapshot: Assembly, path: Option<String>, dir: Option<&Path>) {
    let mut places: Vec<PathBuf> = path.into_iter().map(PathBuf::from).collect();
    if let Some(d) = dir {
        places.push(mendy_document::files::in_folder(d, &snapshot.name, mendy_document::files::Kind::Assembly));
    }
    let found = places.into_iter().find_map(|p| Some((Assembly::from_json(&std::fs::read_to_string(&p).ok()?).ok()?, p)));
    let (mut a, path) = match found {
        Some((a, p)) => (a, Some(p)),
        None => (snapshot, None),
    };
    let missing = refresh_parts(&mut a, path.as_deref().and_then(Path::parent).or(dir), 0, &OpenDocs::of(cad));
    let lost = path.is_none();
    install(cad, a, path);
    if lost {
        cad.set_status("The assembly was not found; the copy in the drawing is used.");
    } else if !missing.is_empty() {
        cad.set_status(format!("Not found, so the copies in the assembly are used: {}", missing.join(", ")));
    }
}

fn any_dirty(a: &Assembly) -> bool {
    a.parts.iter().any(|s| s.dirty || s.sub.as_ref().is_some_and(|a| any_dirty(a)))
}

/// Write the files of parts and subassemblies that were changed here.
fn write_parts(a: &mut Assembly) -> Result<(), String> {
    // Opposite-hand parts still linked follow the parts they mirror: their
    // files are written again from those.
    let hands: Vec<(String, Document)> = a.parts.iter().filter(|s| s.sub.is_none()).filter_map(|s| {
        let o = a.slot(s.mirror_of?)?;
        Some((s.path.clone()?, hand_doc(o, &s.doc.name)))
    }).collect();
    for (p, doc) in hands {
        let text = doc.to_json();
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text.as_str()) {
            platform::write_atomic(&p, text).map_err(|e| format!("{p}: {e}"))?;
        }
    }
    for s in &mut a.parts {
        if let Some(sub) = s.sub.as_mut().filter(|a| any_dirty(a)) {
            write_parts(Arc::make_mut(sub))?;
        }
        if let (true, Some(p)) = (s.dirty, &s.path) {
            let text = s.sub.as_ref().map_or_else(|| s.doc.to_json(), |a| a.to_json());
            // With the picture it had, until it is saved from its own window.
            platform::write_atomic(p, crate::preview::keep(&text, p.as_ref())).map_err(|e| format!("{p}: {e}"))?;
        }
        s.dirty = false;
    }
    Ok(())
}

pub fn save(cad: &mut Cad, save_as: bool) {
    if cad.asm.as_ref().is_some_and(|a| a.dragging()) {
        return;
    }
    let was_open = cad.asm.as_ref().is_some_and(|a| a.busy());
    if was_open {
        cancel(cad);
    }
    let shot = if platform::WEB { crate::preview::Shot::Later } else { crate::preview::model(cad) };
    with(cad, |asm, cad| {
        // The browser keeps it (see stored); Save As asks the name first.
        if platform::WEB {
            if save_as {
                crate::stored::ask_name(&asm.a.name);
                return;
            }
            let name = format!("{}.{EXT}", asm.a.name);
            crate::stored::put(&name, &asm.a.to_json());
            cad.set_status(format!("Saving {name}…"));
            cad.dirty_file = false;
            return;
        }
        if cad.path.is_none() && !save_as && asm.parent.is_some() {
            cad.dirty_file = false;
            cad.set_status("Kept in the assembly above; saving that one writes it. Save As gives it a file of its own.");
            return;
        }
        let path = match (&cad.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = platform::save_path("Mendy CAD Assembly", EXT, &asm.a.name) else { return };
                p
            }
        };
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            asm.a.name = stem.to_string();
            cad.doc.name = stem.to_string();
        }
        // Parts that were changed here are saved along with it.
        if let Err(e) = write_parts(&mut asm.a) {
            cad.set_status(format!("Save failed: {e}"));
            return;
        }
        let text = crate::preview::with(&asm.a.to_json(), &shot, &path);
        match platform::write_atomic(&path, &text) {
            Ok(()) => {
                crate::preview::saved(cad, &shot, &path, &text);
                cad.set_status(format!("Saved {}", path.display()));
                cad.path = Some(path);
                cad.dirty_file = false;
                cad.recent_note = true;
            }
            Err(e) => cad.set_status(format!("Save failed: {e}")),
        }
    });
}

/// Start afresh in the same window with another document in front.
fn clear_view(cad: &mut Cad) {
    reset_view(cad);
    cad.view_requests.push(ViewRequest::Fit);
}

/// The same, looked at from where it is.
fn reset_view(cad: &mut Cad) {
    cad.selection.clear();
    cad.hover = None;
    cad.undo.clear();
    cad.redo.clear();
    cad.pm = None;
    cad.sketch = None;
    cad.preview_tool = None;
    cad.hidden.clear();
    cad.see_through.clear();
    cad.hidden_elsewhere.clear();
    cad.tint.clear();
    cad.ghost = None;
    cad.ghost_tint = Default::default();
    cad.ghost_hot.clear();
    cad.context_menu = None;
    cad.shortcut_bar = None;
    cad.equations_open = false;
    let version = cad.eval.version + 1;
    cad.eval = Default::default();
    cad.eval.version = version;
    cad.in_drawing = false;
    cad.needs_rebuild = true;
    cad.set_status("");
}

/// What is around a component, in its space.
fn surroundings(asm: &Asm, comp: &Component) -> Arc<BuildOutput> {
    let near = asm.a.comps.iter().filter(|c| c.id != comp.id && !c.hidden && !c.suppressed);
    let mut out = compose(near.filter_map(|c| Some((&**asm.shape(c.part)?, c.pose.within(&comp.pose), Label { part: c.part, comp: c.id, name: String::new(), material: None }))));
    out.edges.extend(asm.layout_edges(&comp.pose));
    Arc::new(out)
}

/// Open Part or Open Subassembly: it comes to the front, the assembly waits.
pub fn open_comp(cad: &mut Cad, comp: u32, around: bool) {
    cancel(cad);
    motion::leave(cad);
    let Some(mut asm) = cad.asm.take() else { return };
    let found = asm.a.comp(comp).cloned().and_then(|c| asm.a.source(c.part).map(|(s, flip)| (c, s.clone(), flip)));
    let Some((c, s, flip)) = found else {
        cad.asm = Some(asm);
        return;
    };
    // Around an opposite-hand part everything would be mirrored.
    let ghost = (around && !flip).then(|| surroundings(&asm, &c));
    asm.editing = Some(s.id);
    asm.path = cad.path.take();
    asm.dirty = cad.dirty_file;
    asm.aside = cad.drawing.take();
    cad.path = s.path.map(PathBuf::from);
    cad.dirty_file = s.dirty;
    cad.doc = (*s.doc).clone();
    clear_view(cad);
    cad.ghost = ghost.clone();
    cad.asm = Some(match s.sub {
        Some(sub) => {
            let mut inner = Box::new(Asm::new((*sub).clone()));
            inner.ghost = ghost;
            inner.parent = Some(asm);
            inner
        }
        None => asm,
    });
}

/// Hand the part that is in front to the assembly.
fn keep_part(asm: &mut Asm, cad: &mut Cad) {
    let Some(s) = asm.editing.and_then(|id| asm.a.slot_mut(id)) else { return };
    let path = cad.path.as_deref().map(path_text);
    if *s.doc != cad.doc || s.path != path {
        s.doc = Arc::new(cad.doc.clone());
        s.path = path;
        // The assembly file holds a copy of it.
        asm.dirty = true;
    }
    s.dirty = cad.dirty_file;
    if s.dirty {
        asm.dirty = true;
    }
}

/// The open command of a part ends before it is left.
fn finish(cad: &mut Cad) {
    if cad.sketch.is_some() {
        commands::exit_sketch(cad, true);
    }
    if cad.pm.is_some() {
        cad.pm_from_sketch = None;
        commands::cancel_pm(cad);
    }
}

/// Is the part or subassembly in front another than the one the assembly
/// has, and not saved in its file?
pub fn changed(cad: &Cad) -> bool {
    let Some(asm) = cad.asm.as_deref().filter(|_| cad.dirty_file) else { return false };
    match &asm.parent {
        _ if asm.editing.is_some() => asm.editing.and_then(|id| asm.a.slot(id)).is_some_and(|s| *s.doc != cad.doc),
        Some(outer) => outer.editing.and_then(|id| outer.a.slot(id)).is_some_and(|s| s.sub.as_deref() != Some(&asm.a)),
        None => false,
    }
}

/// The user goes back to the assembly. What was changed in a part that was
/// opened by itself may still be thrown away; one edited in its place is
/// kept, as `ask` is only for the cross there.
pub fn leave(cad: &mut Cad, ask: bool) {
    finish(cad);
    if (ask || cad.ghost.is_none()) && changed(cad) {
        let name = cad.asm.as_ref().filter(|a| a.editing.is_none()).map_or(&cad.doc.name, |a| &a.a.name).clone();
        crate::prompt::ask_to_keep(cad, &name);
    } else {
        back(cad);
    }
}

/// Back to the assembly with the part as it was when it was opened. (What
/// was saved in its file since then is read from there.)
pub fn discard(cad: &mut Cad) {
    finish(cad);
    let Some(asm) = cad.asm.as_deref_mut() else { return };
    let s = if asm.editing.is_some() {
        asm.editing.and_then(|id| asm.a.slot(id)).cloned()
    } else {
        asm.parent.as_ref().and_then(|o| o.a.slot(o.editing?)).cloned()
    };
    let Some(s) = s else { return };
    match &s.sub {
        Some(sub) if asm.editing.is_none() => asm.a = (**sub).clone(),
        _ => cad.doc = (*s.doc).clone(),
    }
    cad.path = s.path.map(PathBuf::from);
    cad.dirty_file = s.dirty;
    if back(cad) {
        reload_parts(cad);
    }
}

/// Back from a part to the assembly. False if the user had second thoughts.
pub fn back(cad: &mut Cad) -> bool {
    finish(cad);
    if !crate::drawing::confirm(cad, crate::prompt::Next::Back) {
        return false;
    }
    if cad.asm.as_ref().is_some_and(|a| a.busy()) {
        cancel(cad);
    }
    let Some(mut asm) = cad.asm.take() else { return true };
    let layout = asm.editing == Some(layout::LAYOUT);
    if layout {
        // Nothing to undo: nothing was changed.
        if !cad.undo.is_empty() {
            layout::keep(&mut asm, &cad.doc);
        }
    } else if asm.editing.is_some() {
        keep_part(&mut asm, cad);
        // It may be used in subassemblies, too.
        if let Some(s) = asm.editing.and_then(|id| asm.a.slot(id)).cloned() {
            asm.a.spread(&s);
        }
    } else if let Some(mut outer) = asm.parent.take() {
        keep_sub(&mut outer, &asm, cad);
        asm = outer;
        // The kernel remembers parts by numbers, which mean others here.
        asm.shapes.clear();
    } else {
        cad.asm = Some(asm);
        return true;
    }
    asm.editing = None;
    cad.path = asm.path.take();
    cad.dirty_file = asm.dirty;
    cad.drawing = asm.aside.take();
    layout::bring(&asm, cad);
    if layout { reset_view(cad) } else { clear_view(cad) }
    cad.ghost = asm.ghost.clone();
    cad.asm = Some(asm);
    true
}

/// Hand the subassembly that is in front to the one it was opened from.
fn keep_sub(outer: &mut Asm, inner: &Asm, cad: &Cad) {
    let path = cad.path.as_deref().map(path_text);
    let Some(s) = outer.editing.and_then(|id| outer.a.slot_mut(id)) else { return };
    if s.sub.as_deref() != Some(&inner.a) || s.path != path {
        s.sub = Some(Arc::new(inner.a.clone()));
        s.doc = Arc::new(Document::new(&inner.a.name));
        s.path = path;
        outer.dirty = true;
    }
    s.dirty = cad.dirty_file;
    outer.dirty |= s.dirty;
    // Parts edited in there may be used out here as well.
    for p in &inner.a.parts {
        outer.a.spread(p);
    }
}

/// The component a face of the assembly belongs to, by name.
pub fn comp_name_at(cad: &Cad, face: usize) -> Option<String> {
    let asm = cad.asm.as_ref()?;
    asm.comp_of(&Sel::Face(face)).map(|c| asm.a.comp_name(c))
}

/// An appearance dropped on a face of the assembly goes into the part, on
/// that face, its body or the whole part; saving the assembly writes the
/// part's file. Gives the name of the part.
pub fn paint_part(cad: &mut Cad, face: usize, level: crate::looks_ui::Level, look: mendy_document::looks::Appearance) -> Result<String, String> {
    use crate::looks_ui::Level;
    use mendy_document::looks::Target;
    let asm = cad.asm.as_ref().ok_or("There is no assembly.")?;
    let span = asm.span_of(&Sel::Face(face)).ok_or("Drop it on a face of a part.")?;
    let (s, flip) = asm.a.source(span.part).ok_or("Drop it on a face of a part.")?;
    if s.sub.is_some() {
        return Err("That is a subassembly: open it to change the appearances of its parts.".into());
    }
    if flip {
        return Err("That is an opposite-hand part: change the part it mirrors.".into());
    }
    let out = asm.shape(span.part).ok_or("The part is not built yet.")?.clone();
    let f = out.faces.get(face - span.face).ok_or("Drop it on a face of a part.")?;
    let (id, mut doc) = (s.id, (*s.doc).clone());
    match level {
        Level::Part => {
            doc.color = look.color;
            doc.look = Some(look);
        }
        Level::Face => crate::looks_ui::paint_doc(&mut doc, &out, Target::Face(f.face_ref()), look),
        Level::Body => {
            let t = crate::looks::body_target(&out, f.solid).ok_or("That body is not found.")?;
            crate::looks_ui::paint_doc(&mut doc, &out, t, look);
        }
        Level::Feature => return Err("Open the part to put an appearance on a feature.".into()),
    }
    let name = doc.name.clone();
    cad.checkpoint();
    let Some(asm) = cad.asm.as_mut() else { return Ok(name) };
    if let Some(step) = asm.undo.last_mut() {
        step.1 = true;
    }
    let Some(slot) = asm.a.slot_mut(id) else { return Ok(name) };
    slot.doc = Arc::new(doc);
    slot.dirty = true;
    let slot = slot.clone();
    asm.a.spread(&slot);
    asm.dirty = true;
    cad.needs_rebuild = true;
    Ok(name)
}

/// Random Colors: a color of its own for each part of the assembly (or of
/// the components picked), all in one Undo. As an appearance dropped on a
/// part, it goes into the part: components of the same part look the same.
/// Nothing but the color changes.
/// `seed`: any number; another one gives other colors.
pub fn random_colors(cad: &mut Cad, seed: f64) {
    let Some(asm) = cad.asm.as_ref() else { return };
    let picked = selected(asm, cad);
    let mut slots: Vec<u32> = vec![];
    let (mut subs, mut own) = (false, false);
    for c in asm.a.comps.iter().filter(|c| picked.is_empty() || picked.contains(&c.id)) {
        // An opposite-hand part has the color of the part it mirrors.
        let Some((s, _)) = asm.a.source(c.part) else { continue };
        if s.sub.is_some() {
            subs = true;
            continue;
        }
        own |= !s.doc.paints.is_empty();
        // The same file twice (two configurations): one part.
        let known = slots.iter().any(|x| *x == s.id || asm.a.slot(*x).is_some_and(|o| o.path.is_some() && o.path == s.path));
        if !known {
            slots.push(s.id);
        }
    }
    if slots.is_empty() {
        cad.set_status(if subs { "Subassemblies keep the colors of their parts: open one to color them." } else { "There are no parts to color." });
        return;
    }
    cad.checkpoint();
    let Some(asm) = cad.asm.as_mut() else { return };
    if let Some(step) = asm.undo.last_mut() {
        step.1 = true;
    }
    for (i, id) in slots.iter().enumerate() {
        let Some(slot) = asm.a.slot_mut(*id) else { continue };
        let mut doc = (*slot.doc).clone();
        doc.color = spread_color(seed, i);
        // Only the color: shininess, texture and the rest stay as chosen.
        if let Some(l) = &mut doc.look {
            l.color = doc.color;
        }
        slot.doc = Arc::new(doc);
        slot.dirty = true;
        let slot = slot.clone();
        asm.a.spread(&slot);
    }
    asm.dirty = true;
    cad.needs_rebuild = true;
    let n = slots.len();
    let mut msg = format!("{n} part{} colored. Save the assembly to keep the colors in the parts.", if n == 1 { "" } else { "s" });
    if own {
        msg += " Faces and bodies with an appearance of their own keep it.";
    }
    if subs {
        msg += " Subassemblies are left as they are.";
    }
    cad.set_status(msg);
}

/// The color of part `i`: a golden angle of hue from the one before, so
/// that any number of parts are as far apart as can be, in three shades.
fn spread_color(seed: f64, i: usize) -> [f32; 3] {
    let hue = (seed * 7.318 + i as f64 * 0.618_033_988_75).rem_euclid(1.0) * 6.0;
    let (sat, val) = [(0.70, 0.86), (0.80, 0.62), (0.58, 0.76)][i % 3];
    [5.0, 3.0, 1.0].map(|n: f64| {
        let k = (n + hue) % 6.0;
        (val - val * sat * k.min(4.0 - k).clamp(0.0, 1.0)) as f32
    })
}

/// Saving a part that has no file of its own keeps it in the assembly.
pub fn save_virtual(cad: &mut Cad) -> bool {
    if cad.path.is_some() || !cad.asm.as_ref().is_some_and(|a| a.editing.is_some()) {
        return false;
    }
    if let Some(mut asm) = cad.asm.take() {
        cad.mark_saved();
        keep_part(&mut asm, cad);
        cad.asm = Some(asm);
        cad.set_status("Kept in the assembly; saving the assembly writes it. Save As gives it a file of its own.");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mate made another kind is called after it, unless it was renamed.
    #[test]
    fn the_name_of_a_mate_goes_with_its_kind() {
        let mut a = Asm::empty_for_tests();
        let at = |comp: u32| (MateRef { comp: Some(comp), geo: Geo::Plane(StdPlane::Front) }, Sel::Comp(comp));
        let set = |a: &mut Asm, editing: Option<u32>, kind: MateKind| {
            let d = MateDraft { editing, kind, chosen: true, refs: vec![at(1), at(2)], align: true, flip: false, value: 10.0, limits: false, limit: (0.0, 10.0), turn: None, held: None, teeth: (1.0, 1.0), lock_rot: false, axes: false, misaligned: None, pop: None, pop_ask: false };
            a.pm = Some(Pm { draft: Draft::Mate(d), saved: a.a.clone(), made: None });
            a.preview();
            a.pm = None;
            a.a.mates.last().map(|m| (m.id, m.name.clone())).unwrap()
        };
        let (id, name) = set(&mut a, None, MateKind::Coincident);
        assert_eq!(name, "Coincident1");
        assert_eq!(set(&mut a, Some(id), MateKind::Coincident), (id, "Coincident1".into()));
        assert_eq!(set(&mut a, Some(id), MateKind::Distance), (id, "Distance1".into()));
        a.a.mates[0].name = "Lid height".into();
        assert_eq!(set(&mut a, Some(id), MateKind::Angle), (id, "Lid height".into()));
    }
}
