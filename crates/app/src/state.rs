//! Central application state shared by UI, viewport and tools.

use bevy::prelude::*;
use mendy_document::sketch::{ConstraintId, EntityId, PointId};
use mendy_document::*;
use mendy_kernel::{BuildOutput, RenderMesh};
use std::path::PathBuf;

/// Something the user can pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sel {
    Plane(StdPlane),
    Origin,
    Feature(FeatureId),
    /// A line of a sketch that is not being edited.
    SketchLine(FeatureId, EntityId),
    /// A point of such a sketch: the end of a line, a center.
    SketchPoint(FeatureId, PointId),
    /// Index into the current [`BuildOutput::faces`].
    Face(usize),
    /// Index into the current [`BuildOutput::edges`].
    Edge(usize),
    SkEntity(EntityId),
    SkPoint(PointId),
    SkConstraint(ConstraintId),
    /// Index into the current [`BuildOutput::bodies`].
    Body(usize),
    // ---- assemblies ----
    Comp(u32),
    CompPlane(u32, StdPlane),
    CompOrigin(u32),
    Mate(u32),
    CompPattern(u32),
    /// A feature of the part of a component (a sketch, a pattern), in the
    /// tree below it.
    CompFeature(u32, FeatureId),
}

/// The ways of Trim Entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimMode {
    Power,
    Corner,
    Inside,
    Outside,
    Closest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SketchTool {
    Select,
    Line,
    Centerline,
    Circle,
    Arc,
    CornerRect,
    CenterRect,
    Point,
    SmartDim,
    Trim,
    TangentArc,
    Fillet,
    Offset,
    Convert,
    Text,
    Slot,
    Spline,
    Mirror,
    Shape(mendy_document::shapes::Shape),
    Chamfer,
    Extend,
    SplitEnt,
    Segment,
    Xform(Xform),
}

/// Tools that move or copy sketch entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Xform {
    Move,
    Copy,
    Rotate,
    Scale,
    Linear,
    Circular,
}

#[derive(Clone, Debug)]
pub struct XformParams {
    pub shift: DVec2,
    pub center: DVec2,
    pub angle_deg: f64,
    pub scale: f64,
    pub count: u32,
    /// Linear Sketch Pattern: Direction 1 and Direction 2.
    pub dirs: [PatternDir; 2],
    pub dir2_on: bool,
    /// Circular Sketch Pattern: the point it turns about (else `center`),
    /// whether the angle is shared out, and which way.
    pub center_point: Option<PointId>,
    pub equal: bool,
    pub reverse: bool,
    /// Instances left out: (column, row), the seed being (0, 0).
    pub skip: Vec<(u32, u32)>,
    /// Which box clicks in the graphics area go to.
    pub pick: PatPick,
    /// Move and Copy: From/To, two points clicked, or else X/Y, distances
    /// typed; and the first of the two points.
    pub from_to: bool,
    pub base: Option<DVec2>,
}

impl XformParams {
    /// Are the points of From/To being clicked now?
    pub fn placing(&self, tool: SketchTool) -> bool {
        self.from_to && matches!(tool, SketchTool::Xform(Xform::Move | Xform::Copy)) && matches!(self.pick, PatPick::From | PatPick::To)
    }
}

/// One direction of a Linear Sketch Pattern.
#[derive(Clone, Copy, Debug)]
pub struct PatternDir {
    pub spacing: f64,
    pub count: u32,
    /// Used when no line gives the direction.
    pub angle_deg: f64,
    pub reverse: bool,
    /// A line of the sketch (or a model edge brought in as one).
    pub line: Option<EntityId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatPick {
    #[default]
    Entities,
    Dir1,
    Dir2,
    Center,
    Skip,
    /// The start point of Move and Copy, and where it goes.
    From,
    To,
}

impl ToolState {
    /// Has anything been picked for a tool that waits for OK?
    pub fn pending(&self) -> bool {
        !self.offset_picks.is_empty() || !self.offset_shapes.is_empty() || !self.offset_edges.is_empty() || !self.corners.is_empty() || !self.convert.is_empty() || !self.ghost_convert.is_empty() || !self.mirror_list.is_empty() || self.mirror_axis.is_some()
    }
}

impl SketchTool {
    /// Tools that collect picks, and do nothing until OK.
    pub fn waits(self) -> bool {
        matches!(self, SketchTool::Offset | SketchTool::Fillet | SketchTool::Chamfer | SketchTool::Convert | SketchTool::Mirror | SketchTool::Xform(_))
    }

    pub fn label(self) -> &'static str {
        match self {
            SketchTool::Select => "Select",
            SketchTool::Line => "Line",
            SketchTool::Centerline => "Centerline",
            SketchTool::Circle => "Circle",
            SketchTool::Arc => "Centerpoint Arc",
            SketchTool::CornerRect => "Corner Rectangle",
            SketchTool::CenterRect => "Center Rectangle",
            SketchTool::Point => "Point",
            SketchTool::SmartDim => "Smart Dimension",
            SketchTool::Trim => "Trim Entities",
            SketchTool::TangentArc => "Tangent Arc",
            SketchTool::Fillet => "Sketch Fillet",
            SketchTool::Offset => "Offset Entities",
            SketchTool::Convert => "Convert Entities",
            SketchTool::Text => "Text",
            SketchTool::Slot => "Straight Slot",
            SketchTool::Spline => "Spline",
            SketchTool::Mirror => "Mirror Entities",
            SketchTool::Shape(k) => k.label(),
            SketchTool::Chamfer => "Sketch Chamfer",
            SketchTool::Extend => "Extend Entities",
            SketchTool::SplitEnt => "Split Entities",
            SketchTool::Segment => "Segment",
            SketchTool::Xform(Xform::Move) => "Move Entities",
            SketchTool::Xform(Xform::Copy) => "Copy Entities",
            SketchTool::Xform(Xform::Rotate) => "Rotate Entities",
            SketchTool::Xform(Xform::Scale) => "Scale Entities",
            SketchTool::Xform(Xform::Linear) => "Linear Sketch Pattern",
            SketchTool::Xform(Xform::Circular) => "Circular Sketch Pattern",
        }
    }
}

/// In-progress drawing state for the active sketch tool.
#[derive(Clone, Debug, Default)]
pub struct ToolState {
    /// Clicked points so far (sketch coords) with the point id they resolved to.
    pub clicks: Vec<(DVec2, Option<PointId>)>,
    /// Start of the line chain.
    pub chain_start: Option<PointId>,
    /// Smart dimension: first / second picked item.
    pub dim_picks: Vec<Sel>,
    /// Arc: accumulated sweep while drawing (for direction).
    pub arc_sweep: f64,
    pub arc_last_angle: Option<f64>,
    /// Screen position of the mouse press (for click-drag lines).
    pub press_screen: Option<Vec2>,
    /// Line tool switched to a tangent arc (A key, or hovering back over the start).
    pub arc_mode: bool,
    pub left_start: bool,
    /// Offset Entities: what was picked, the side that was clicked, if any,
    /// and whether it is reversed.
    pub offset_picks: Vec<EntityId>,
    pub offset_side: Option<DVec2>,
    pub offset_flip: bool,
    /// Model faces and sketch texts (by their points) to offset.
    pub offset_shapes: Vec<Sel>,
    /// Model edges to offset (into the build output's edges).
    pub offset_edges: Vec<usize>,
    /// Trim: the boundaries, the first of two for a corner and where it was
    /// clicked, and the way of the mouse (Power trim).
    pub trim_bounds: Vec<EntityId>,
    pub trim_first: Option<(EntityId, DVec2)>,
    pub trim_path: Vec<DVec2>,
    pub trim_done: bool,
    /// Sketch Fillet and Chamfer: pairs of lines.
    pub corners: Vec<(EntityId, EntityId)>,
    /// Convert Entities: model edges and faces.
    pub convert: Vec<Sel>,
    /// And edges of the other components, while the part is edited in its
    /// assembly (indices into its `ghost`).
    pub ghost_convert: Vec<usize>,
    /// Mirror Entities: what to mirror, about which line, and which of the two
    /// selection boxes is active.
    pub mirror_list: Vec<EntityId>,
    pub mirror_axis: Option<EntityId>,
    pub mirror_pick_axis: bool,
    /// On-screen numeric input: what has been typed into each box (None: it
    /// still shows the size as drawn), and the box that takes the keys.
    pub typed: [Option<String>; 2],
    pub typed_field: usize,
    /// Enter was pressed in it: the entity is made as by a click.
    pub typed_enter: bool,
}

/// What to do when the sketch is closed.
#[derive(Clone, Debug, PartialEq)]
pub enum AfterSketch {
    None,
    Command(CadCmd),
    Hole(HoleParams),
}

/// A comment for the assistant that is being written: on what, where in the
/// model, or where on the sheet (with its name, and the sheet as it looks).
#[derive(Clone, Debug)]
pub struct AiComment {
    pub on: Vec<Sel>,
    pub point: Option<DVec3>,
    pub sheet: Option<(DVec2, String, mendy_document::plot::Page)>,
    pub text: String,
    /// On what is under the mouse, which is still to be found.
    pub pick: bool,
    /// Where the mouse was.
    pub at: Vec2,
    pub fresh: bool,
}

#[derive(Clone, Debug)]
pub struct SketchSession {
    pub feature: FeatureId,
    pub frame: Frame,
    pub tool: SketchTool,
    pub ts: ToolState,
    pub is_new: bool,
    /// Document before the edit, for "discard changes".
    pub before: Document,
    pub after: AfterSketch,
    /// Dimension being edited in the Modify box.
    pub modify: Option<(ConstraintId, String)>,
    /// Drag in progress (select tool).
    pub drag: Option<DragState>,
    /// Model points the cursor has rested on, newest last: inference lines
    /// are drawn from them, as from the points of the sketch.
    pub woken: Vec<DVec2>,
}

/// What a dragged point or line will be related to when dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragSnap {
    Point(PointId),
    Entity(EntityId),
    /// The middle of a sketch line.
    Midpoint(EntityId),
    /// A quadrant point of a sketch circle or arc (0 right, 1 top, 2 left, 3 bottom).
    Quadrant(EntityId, u8),
    Model(usize, mendy_document::sketch::EdgeSpot),
    Collinear(EntityId),
    ModelCollinear(usize),
    /// A circle made to pass through a point, or to touch a line.
    Through(PointId),
    Tangent(EntityId),
    ModelThrough(usize, mendy_document::sketch::EdgeSpot),
    ModelTangent(usize),
}

#[derive(Clone, Debug)]
pub enum DragState {
    Points { pts: Vec<(PointId, DVec2)>, grab: DVec2, line: Option<EntityId> },
    CircleRadius { e: EntityId },
    Label { c: ConstraintId, offset: DVec2 },
    Box { start: Vec2 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CadCmd {
    ExtrudeBoss,
    ExtrudeCut,
    RevolveBoss,
    RevolveCut,
    Fillet,
    Chamfer,
    Shell,
    Split,
    CopyBody,
    Helix,
    SweepBoss,
    SweepCut,
    LoftBoss,
    LoftCut,
    HoleWizard,
    Mirror,
    LinearPattern,
    CircularPattern,
    RefPlane,
    Extra(mendy_document::extra::ExtraKind),
}

impl CadCmd {
    pub fn title(self) -> &'static str {
        match self {
            CadCmd::ExtrudeBoss => "Boss-Extrude",
            CadCmd::ExtrudeCut => "Cut-Extrude",
            CadCmd::RevolveBoss => "Revolve",
            CadCmd::RevolveCut => "Cut-Revolve",
            CadCmd::Fillet => "Fillet",
            CadCmd::Chamfer => "Chamfer",
            CadCmd::Shell => "Shell",
            CadCmd::Split => "Split",
            CadCmd::CopyBody => "Move/Copy Body",
            CadCmd::Helix => "Helix/Spiral",
            CadCmd::SweepBoss => "Sweep",
            CadCmd::SweepCut => "Cut-Sweep",
            CadCmd::LoftBoss => "Loft",
            CadCmd::LoftCut => "Cut-Loft",
            CadCmd::HoleWizard => "Hole Specification",
            CadCmd::Mirror => "Mirror",
            CadCmd::LinearPattern => "Linear Pattern",
            CadCmd::CircularPattern => "Circular Pattern",
            CadCmd::RefPlane => "Plane",
            CadCmd::Extra(k) => k.label(),
        }
    }
    pub fn needs_sketch(self) -> bool {
        matches!(self, CadCmd::ExtrudeBoss | CadCmd::ExtrudeCut | CadCmd::RevolveBoss | CadCmd::RevolveCut | CadCmd::Split | CadCmd::Helix | CadCmd::SweepBoss | CadCmd::SweepCut | CadCmd::LoftBoss | CadCmd::LoftCut | CadCmd::Extra(mendy_document::extra::ExtraKind::Rib | mendy_document::extra::ExtraKind::TaperHelix | mendy_document::extra::ExtraKind::Wrap | mendy_document::extra::ExtraKind::Surf(mendy_document::extra::SurfOp::Revolve) | mendy_document::extra::ExtraKind::SurfaceExtrude | mendy_document::extra::ExtraKind::SheetBase | mendy_document::extra::ExtraKind::SketchedBend | mendy_document::extra::ExtraKind::Jog | mendy_document::extra::ExtraKind::Form | mendy_document::extra::ExtraKind::LoftedBend))
    }
}

/// Which selection box in the PropertyManager receives viewport picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PmFocus {
    Sketch,
    Edges,
    Faces,
    Plane,
    /// Secondary Mirror Face/Plane.
    Plane2,
    Axis,
    Axis2,
    Features,
    HoleFace,
    SplitTool,
    Bodies,
    UpTo,
    /// Where Direction 2 of an extrusion ends, and where it is extruded from.
    UpTo2,
    From,
    /// Multi-thickness Faces of a shell.
    Thick,
    Profile,
    Path,
    Sections,
    /// Guide curves of a loft.
    Guides,
    /// Centerline of a loft.
    Centerline,
    /// Direction vector of a loft's start (0) or end (1).
    LoftDir(u8),
    /// Feature Scope
    Scope,
    /// Selection box of an extra feature.
    Extra(u8),
    /// Nothing is being picked (the Hole Wizard's Type tab).
    Idle,
    /// Areas of the sketch, for Selected Contours.
    Contours,
    /// Up to reference of a linear pattern, by direction.
    Reach(u8),
    /// Face sets of a Face or Full Round Fillet: 0 the first (or Side Face
    /// Set 1), 1 the second (or Side Face Set 2), 2 the Center Face Set.
    FaceSet(u8),
}

#[derive(Clone, Debug)]
pub struct PmState {
    pub cmd: CadCmd,
    /// Feature being edited (Edit Feature) or None for a new one.
    pub editing: Option<FeatureId>,
    pub draft: FeatureKind,
    pub scope: Scope,
    pub focus: PmFocus,
    /// Labels for selection boxes (display only).
    pub error: Option<String>,
    pub preview_dirty: bool,
    /// The equations of its values, by their numbers.
    pub links: Vec<(usize, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Part,
    Sketch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayStyle {
    ShadedEdges,
    Shaded,
    Wireframe,
    HiddenVisible,
    HiddenRemoved,
}

impl DisplayStyle {
    /// As they are listed in the menus.
    pub const ALL: [(DisplayStyle, &'static str); 5] = [
        (DisplayStyle::ShadedEdges, "Shaded With Edges"),
        (DisplayStyle::Shaded, "Shaded"),
        (DisplayStyle::HiddenRemoved, "Hidden Lines Removed"),
        (DisplayStyle::HiddenVisible, "Hidden Lines Visible"),
        (DisplayStyle::Wireframe, "Wireframe"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmTab {
    Features,
    Sketch,
    Surfaces,
    Sheet,
    Weldments,
    Evaluate,
    Simulation,
    /// Toolpaths for mills and lathes; experimental.
    Cam,
    Render,
    /// The plugins' buttons; shown when there are some.
    Plugins,
}

impl CmTab {
    pub const ALL: [CmTab; 10] = [CmTab::Features, CmTab::Sketch, CmTab::Surfaces, CmTab::Sheet, CmTab::Weldments, CmTab::Evaluate, CmTab::Simulation, CmTab::Cam, CmTab::Render, CmTab::Plugins];

    /// Its name on the tab.
    pub fn name(self) -> &'static str {
        match self {
            CmTab::Features => "Features",
            CmTab::Sketch => "Sketch",
            CmTab::Surfaces => "Surfaces",
            CmTab::Sheet => "Sheet Metal",
            CmTab::Weldments => "Weldments",
            CmTab::Evaluate => "Evaluate",
            CmTab::Simulation => "Simulation",
            CmTab::Cam => "CAM",
            CmTab::Render => "Render Tools",
            CmTab::Plugins => "Plugins",
        }
    }
}

/// A long build, done a little at a time so that the window stays alive.
#[derive(Clone, Debug, Default)]
pub struct Loading {
    /// "Building Flange"
    pub title: String,
    pub done: usize,
    pub total: usize,
    /// What is being built now.
    pub step: String,
    /// Below it: in an assembly, the feature of the part being built.
    pub detail: String,
    /// When `step` began, to show how long it takes.
    pub since: Option<bevy::platform::time::Instant>,
    /// All is built; what is left is putting it on the screen.
    pub last: bool,
    /// The feature of the part being built, which can be skipped or rolled
    /// back before when it takes long.
    pub feature: Option<mendy_document::FeatureId>,
    /// The document was just opened: Cancel gives up opening it.
    pub opening: bool,
    /// Work on another thread that Cancel stops (Convert Mesh, a mesh read
    /// with its surfaces recognized): it tells how far it has got.
    pub watch: Option<mendy_kernel::import::Watch>,
}

impl Loading {
    /// The same step as before keeps its time.
    pub fn keep_time(&mut self, before: Option<&Loading>) {
        self.since = match before {
            Some(b) if b.step == self.step && b.detail == self.detail => b.since,
            _ => Some(bevy::platform::time::Instant::now()),
        };
    }

    /// How long the step has taken, once it is long enough to say.
    pub fn taking(&self) -> Option<u64> {
        let s = self.since?.elapsed().as_secs();
        (s >= 2).then_some(s)
    }
}

/// What the Equations dialog can change, as it was on opening.
#[derive(Clone)]
pub struct EqBefore {
    pub globals: Vec<equation::GlobalVar>,
    pub links: Vec<equation::DimLink>,
    pub suppress: Vec<equation::SuppressLink>,
    pub dims: Vec<equation::DimInfo>,
    pub states: Vec<(FeatureId, bool)>,
}

/// A row of the Equations table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EqRow {
    Global(usize),
    Feature(FeatureId),
    Dim(equation::DimKey),
}

/// The Confirm Delete dialog.
#[derive(Clone, Debug)]
pub struct ConfirmDelete {
    pub ids: Vec<FeatureId>,
    /// Sketches used by a feature that goes: they go too.
    pub absorbed: bool,
    pub children: bool,
}

/// Components dragged in an assembly, each drawn by itself and moved as a
/// whole: the picture is not put together again for each move of the mouse.
pub struct Moving {
    /// A new one for each drag: its pieces are made again.
    pub id: u64,
    pub comps: Vec<MovingComp>,
}

/// One component in [`Moving`]: its part of `Cad::out`, and how it has
/// moved since `out` was made (turn, then shift).
pub struct MovingComp {
    pub comp: u32,
    pub verts: std::ops::Range<usize>,
    pub tris: std::ops::Range<usize>,
    pub edges: std::ops::Range<usize>,
    pub faces: std::ops::Range<usize>,
    pub delta: (DQuat, DVec3),
}

/// What is shown while the AI's pointer acts out a command (`ai::pointer`).
#[derive(Default)]
pub struct AiShown {
    /// The model stays unseen: what is growing is drawn in its place.
    pub hide: bool,
    /// This sketch is being drawn, line by line.
    pub sketch: Option<FeatureId>,
    /// Made already, but not shown yet: not in the tree either.
    pub unseen: Vec<FeatureId>,
    /// The bodies as they were, meanwhile: their names, and which are surfaces.
    pub bodies: Option<Vec<(String, bool)>>,
    /// `Cad::moving` is not a drag: components go where the AI put them.
    pub moving: bool,
    /// Where the view goes next to follow the work.
    pub view: Option<(Vec3, Quat, f32)>,
    /// So many of `view_requests`, the first ones, were asked for by the AI.
    pub views: usize,
    /// The drawing: where its views are on the screen, and how the sheet is
    /// laid on it (its middle, pixels per mm, the middle and the corners of
    /// the area).
    pub sheet: Option<(DVec2, f64, Vec2, Rect)>,
    pub sheet_views: Vec<(u32, Rect)>,
}

pub fn next_moving() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Resource)]
pub struct Cad {
    pub doc: Document,
    pub out: BuildOutput,
    /// Bumped whenever `out` changes.
    pub out_version: u64,
    /// Boxes over `out` for picking, made again when `out` changes.
    pub pick_index: crate::view::PickCache,
    /// Components dragged in an assembly, drawn moved as pieces until the
    /// drag ends (`out` stays where they were before it).
    pub moving: Option<Moving>,
    pub ai: AiShown,
    /// Bumped when the bodies shown change (not when only a sketch did), so
    /// the viewport re-uploads meshes, shadows and the like.
    pub shape_version: u64,
    /// `out.shape_key` when `shape_version` was last bumped.
    pub shape_key: u64,
    pub needs_rebuild: bool,
    pub preview_tool: Option<RenderMesh>,
    /// Edges of the yellow preview, so its shape can be seen.
    pub preview_lines: Vec<Vec<DVec3>>,
    /// Where the connection point of the open command is.
    pub preview_connect: Vec<mendy_document::connect::Place>,
    pub preview_version: u64,
    /// The springs of the motion study, as they are drawn now.
    pub springs: Option<RenderMesh>,
    /// The color of each point of `springs`.
    pub spring_colors: Vec<[f32; 4]>,
    pub springs_version: u64,
    /// The sketch a feature command was started from: cancelling the
    /// command goes back into it, as in SolidWorks.
    pub pm_from_sketch: Option<FeatureId>,
    pub sketch: Option<SketchSession>,
    pub pm: Option<PmState>,
    pub selection: Vec<Sel>,
    pub hover: Option<Sel>,
    pub undo: std::collections::VecDeque<Document>,
    pub redo: Vec<Document>,
    pub path: Option<PathBuf>,
    pub dirty_file: bool,
    /// The part as it was last saved (or opened): Undo and Redo back to it
    /// leave nothing to save, away from it something.
    pub saved_doc: Option<Document>,
    pub status: String,
    pub display: DisplayStyle,
    pub perspective: bool,
    /// No document is open: show the start page.
    pub home: bool,
    /// Small screens: show the tree.
    pub compact_tree: bool,
    /// The panel at the left, folded away or not.
    pub side: crate::side::Side,
    /// Item pointed at in a PropertyManager list.
    pub pm_hot: Option<Sel>,
    pub show_planes: bool,
    /// Planes that are features of the part.
    pub show_ref_planes: bool,
    pub show_relations: bool,
    pub cm_tab: CmTab,
    /// A tab a plugin brings, shown instead.
    pub plugin_tab: Option<String>,
    /// The part as it was before a plugin's feature was opened.
    pub plugin_hold: Option<Box<crate::plugins::feature::Held>>,
    pub last_command: Option<CadCmd>,
    pub reverse_wheel: bool,
    pub shortcut_bar: Option<Vec2>,
    pub orientation_popup: bool,
    /// The View Selector without the Orientation window (Ctrl+Space).
    pub view_selector: bool,
    pub context_menu: Option<(Vec2, Option<Sel>)>,
    /// The faces under the cursor where the right-click menu was opened,
    /// nearest first: Select Other lists them.
    pub menu_faces: Vec<usize>,
    /// Select Other is open: where, and the faces it lists.
    pub select_other: Option<(Vec2, Vec<usize>)>,
    /// The feature that made the face or edge last selected or right-clicked
    /// (lit in the tree), and what it was found for.
    pub traced: Option<FeatureId>,
    /// The features that made faces, for appearances on features, and the
    /// `out_version` they were found for.
    pub face_owner: (u64, std::collections::HashMap<usize, Option<FeatureId>>),
    pub traced_for: Option<(Sel, u64)>,
    /// The faces of the features selected in the tree, and (true) of the one
    /// pointed at there; with what they were found for.
    pub feature_faces: Vec<(usize, bool)>,
    pub feature_faces_for: (Vec<(FeatureId, bool)>, u64),
    /// The trace the tree was last scrolled to.
    pub trace_seen: Option<(Sel, u64)>,
    pub mass_props: bool,
    pub about: bool,
    /// Help > Keyboard Shortcuts.
    pub shortcuts: bool,
    /// Tools > Customize, while it is open.
    pub keys: Option<crate::shortcuts::Editor>,
    /// Flat Pattern DXF was clicked.
    pub export_flat: bool,
    pub donate: bool,
    pub options: Option<Box<crate::prefs_ui::Draft>>,
    /// A question that is open, what was answered so far, and what asked.
    pub prompt: Option<crate::prompt::Prompt>,
    /// Keyed by the document that was asked (its uid) and what of it.
    pub answers: Vec<((u64, String), crate::platform::Answer)>,
    /// This open document, apart from any other with the same name.
    pub uid: u64,
    pub pending: Option<crate::prompt::Next>,
    pub quit: bool,
    /// How the model looks, and the DisplayManager.
    pub looks: crate::looks::Looks,
    pub look_edit: Option<Box<crate::looks_ui::Edit>>,
    /// An appearance dragged from the library onto the model.
    pub look_drag: Option<mendy_document::looks::Appearance>,
    /// Render Tools: the Final Render window and the render going on.
    pub photo: crate::photo::Photo,
    /// Features were just deleted: what had errors before. The next rebuild
    /// leaves converted edges that are gone where they are, and rolls back
    /// to the first feature that broke.
    pub after_delete: Option<crate::commands::Deleted>,
    /// The entities of sketches that lost the edge or plane they follow:
    /// drawn red.
    pub lost: std::collections::HashMap<FeatureId, Vec<usize>>,
    /// Edit Sketch Plane: the sketch that gets the plane picked next.
    pub replane: Option<FeatureId>,
    /// Where it was dropped: which of face, body or part is asked.
    pub look_drop: Option<crate::looks_ui::Dropped>,
    pub show_display: bool,
    /// ConfigurationManager, Design Table, File > Properties.
    pub cfg: crate::config_ui::CfgUi,
    /// The Cut List window of a weldment.
    pub cut_list_open: bool,
    /// Save Weldment Profile, while its window is open.
    pub weld_profile: Option<crate::weld_profiles::Saving>,
    /// The picture of the open sketch whose Sketch Picture is open.
    pub picture_edit: Option<usize>,
    pub picture_lock: bool,
    /// Intersection Curve was asked for: done where the kernel is at hand.
    pub intersect_now: bool,
    /// The name of the view being saved (View Orientation > New View).
    pub new_view: Option<String>,
    /// The other documents that are open, and where the one in front goes
    /// among them (see `tabs`).
    pub tabs: Vec<Box<Cad>>,
    pub tab_at: usize,
    pub tab_id: u64,
    pub tab_next: u64,
    /// A tab was clicked: it comes to the front where the kernel is at hand.
    pub tab_req: Option<usize>,
    /// Documents to close, by their tab_id, asking about their changes.
    pub tab_close: Vec<u64>,
    /// Another document came to the front: its own kernel comes back (all
    /// its features built), or a fresh one.
    pub fresh_kernel: bool,
    /// The tab whose kernel is to be kept aside when the kernel changes.
    pub park_kernel: Option<u64>,
    /// The Selection Filter (F5).
    pub filter: crate::select::Filter,
    /// The DisplayManager's tab: Appearances, Decals, or Scene.
    pub display_tab: crate::looks_ui::Tab,
    pub scene_drag: Option<()>,
    pub notice: Option<crate::import_ui::Notice>,
    /// A file being read, and bodies being converted, on other threads.
    pub reading: std::sync::Mutex<Option<crate::import_ui::Reading>>,
    pub converting: std::sync::Mutex<Option<std::sync::mpsc::Receiver<crate::import_ui::Converted>>>,
    /// Why the last relation was not added, and for what selection.
    pub relation_note: Option<(String, Vec<Sel>)>,
    /// The open 3D sketch's tools and selection.
    pub s3: crate::sketch3d::Ui3,
    /// Tools > Convert Mesh is open, with this tolerance (mm).
    pub convert_mesh: Option<f64>,
    /// Sketch-space cursor position (status bar).
    pub cursor_sk: Option<DVec2>,
    pub rename: Option<(FeatureId, String)>,
    /// A folder of the tree being renamed: its place, and the text.
    pub folder_rename: Option<(usize, String)>,
    /// Features copied (Ctrl+C), to paste (Ctrl+V).
    pub clip_features: Vec<mendy_document::Feature>,
    /// The document they were copied from (its tab id); None once that one
    /// was replaced.
    pub clip_from: Option<u64>,
    /// The sketch the entities were copied in, if it was not all of one.
    pub clip_within: Option<mendy_document::FeatureId>,
    pub view_requests: Vec<crate::commands::ViewRequest>,
    /// Sketch command pressed with nothing selected: waiting for a plane.
    pub awaiting_sketch_plane: bool,
    pub zoom_step: f32,
    pub fillet_radius: f64,
    pub offset_dist: f64,
    pub offset_both: bool,
    /// Bi-directional: close the ends of an open chain, with arcs or lines.
    /// A long build in progress, shown in a window.
    pub loading: Option<Loading>,
    /// The kernel is lent to another thread for a long build: what is in
    /// `KernelRes` meanwhile is empty, so nothing may use it.
    pub lent: bool,
    /// A preview being worked out on another thread, since when.
    pub previewing: Option<bevy::platform::time::Instant>,
    /// OK was pressed while the preview still showed older values (a
    /// number typed and not yet taken): the command ends once it shows
    /// these, so that it is judged on what was typed.
    pub pm_ok_pending: Option<bevy::platform::time::Instant>,
    /// The document was opened and is not built yet.
    pub opening: bool,
    pub offset_cap: bool,
    pub offset_cap_arcs: bool,
    /// Only the outline around everything picked.
    pub offset_silhouette: bool,
    /// Offset whole chains, rather than only what is picked.
    pub offset_chain: bool,
    /// Convert Entities, Select chain: an edge brings the edges joined to it
    /// end to end (its loop on the face clicked).
    pub convert_chain: bool,
    pub trim_mode: TrimMode,
    pub equations_open: bool,
    pub eq_editing: bool,
    pub eq_errors: Vec<String>,
    /// Sketch text (anchor) whose edits are already in the undo history.
    pub text_editing: Option<EntityId>,
    /// The text (its anchor) waiting for a line, arc or circle to follow.
    pub text_curve: Option<EntityId>,
    /// Put the keyboard focus into the text box next frame.
    pub text_focus: bool,
    /// Modify box just opened: select its whole value, so typing replaces it.
    pub modify_select_all: bool,
    /// Text was inserted into the Modify box: move the caret to its end.
    pub modify_caret_end: bool,
    pub drag_snap: Option<DragSnap>,
    pub polygon_sides: u32,
    /// Polygon: corners on the circle (else the sides touch it).
    pub polygon_inscribed: bool,
    /// Segment: into how many parts, and made into entities of their own.
    pub segments: u32,
    pub segment_divide: bool,
    pub chamfer_dist: f64,
    /// Sketch chamfer: 0 equal distance, 1 angle-distance, 2 distance-distance.
    pub chamfer_kind: u8,
    pub chamfer_dist2: f64,
    pub chamfer_angle: f64,
    pub xform: XformParams,
    /// Last tool used from each toolbar dropdown.
    pub fly: std::collections::HashMap<&'static str, usize>,
    /// Extrude arrow being dragged: distance from the mouse to its tip.
    pub handle_drag: Option<f64>,
    pub handle_hot: bool,
    /// The flex of the open command, and which of its trim planes is dragged.
    pub flex_reach: Option<mendy_kernel::flex::Reach>,
    pub flex_drag: Option<(usize, f64)>,
    pub flex_hot: Option<usize>,
    /// End of the edge nearest the last click.
    pub pick_spot: mendy_document::sketch::EdgeSpot,
    /// The vertex of the edge clicked last, when the click was on one: an end,
    /// or the center of a round edge. Points and planes take it.
    pub pick_vertex: Option<mendy_document::sketch::EdgeSpot>,
    /// Where on a face the last click was.
    pub pick_point: Option<DVec3>,
    /// Points being picked for a plugin.
    pub points: Option<Box<crate::plugins::points::Picking>>,
    pub drag_mark: Option<DVec3>,
    /// Split preview: resulting bodies (center, volume) and their edges.
    pub split_pieces: Vec<(DVec3, f64)>,
    pub split_edges: Vec<Vec<DVec3>>,
    /// Per body of `out`: is it hidden?
    pub hidden: Vec<bool>,
    /// Bodies of transparent components (assemblies), seen through.
    pub see_through: Vec<bool>,
    /// Shift is held: the faces and edges of transparent components are
    /// picked, not clicked through.
    pub shift_pick: bool,
    /// Hidden bodies that do not exist in the present view (rolled back).
    pub hidden_elsewhere: Vec<BodyMark>,
    /// Per body of `out`: which of `doc.body_names` it has.
    pub body_named: Vec<Option<usize>>,
    /// The body whose name is being typed in the tree, and the text so far.
    pub body_rename: Option<(usize, String)>,
    /// The name of the document, being typed at the root of its tree.
    pub root_rename: Option<String>,
    pub bodies_open: bool,
    /// The History folder: open, and up to which edit it has looked.
    pub history_open: bool,
    pub history_seen: (u64, u64),
    /// How many edits were made (see `checkpoint`).
    pub edits: u64,
    /// A feature the tree is to scroll to.
    pub tree_goto: Option<FeatureId>,
    /// The dimensions shown on the model (Annotations).
    pub tags: crate::dim_tags::Tags,
    /// Show the tree instead of the PropertyManager.
    pub left_tree: bool,
    /// Flyout FeatureManager tree over the graphics area.
    pub flyout_open: bool,
    /// Entity whose Parameters edit is already in the undo history.
    pub param_edit: Option<EntityId>,
    // ---- Equations dialog ----
    pub eq_filter: String,
    pub eq_auto: bool,
    /// Text of the cells being edited.
    pub eq_bufs: std::collections::HashMap<String, String>,
    pub eq_focus: Option<(String, bevy_egui::egui::Rect)>,
    pub eq_popup: Option<bevy_egui::egui::Rect>,
    /// State to return to on Cancel.
    pub eq_before: Option<EqBefore>,
    /// Right-click menu of a table row.
    pub eq_menu: Option<(EqRow, bevy_egui::egui::Pos2)>,
    pub eval: crate::evaluate::Eval,
    /// The study that is open, and what it found.
    pub sim: crate::sim::Sim,
    pub cam: crate::cam::Cut,
    /// The drawing of this part, and whether it is in front.
    pub drawing: Option<Box<crate::drawing::Dwg>>,
    pub in_drawing: bool,
    /// The assembly that is open; a part of it may be in front.
    pub asm: Option<Box<crate::assembly::Asm>>,
    /// Post Process ▸ 3D Printing asked for: what is printed.
    pub print_req: Option<Vec<crate::print::Source>>,
    /// Export asked for in the menu of a body: the format, and which bodies.
    pub export_req: Option<(crate::commands::Format, Vec<usize>)>,
    /// The window that asks which slicer it is opened in.
    pub slicer: Option<Box<crate::print::Ask>>,
    /// The areas of the sketch picked in Selected Contours, kept while it
    /// does not change: (sketch, its key, the areas).
    pub contour_areas: Option<(FeatureId, u64, std::sync::Arc<mendy_document::profile::Areas>)>,
    /// The area under the pointer while areas are picked.
    pub contour_hot: Option<usize>,
    /// Delete asked for and waiting for Yes: what goes, with or without the
    /// absorbed sketches.
    pub confirm_delete: Option<ConfirmDelete>,
    /// One color per triangle (assemblies).
    pub tint: Vec<[f32; 4]>,
    /// A part on its way into the assembly, and its file.
    pub insert_next: Option<(Document, Option<assembly::Assembly>, Option<String>)>,
    pub save_bodies: Option<Box<crate::bodies::SaveBodies>>,
    /// Repair Sketch, while its window is open.
    pub repair: Option<Box<crate::repair_ui::Repair>>,
    /// AI access: its window, and to turn it on or off.
    pub mcp_open: bool,
    /// The assistant's chat, what is being written in it, and its settings.
    pub ai_open: bool,
    /// The hardware of the Design Library and what it is doing.
    pub hw: crate::hardware::State,
    pub ai_focus: bool,
    pub ai_text: String,
    pub ai_settings: bool,
    pub ai_comment: Option<AiComment>,
    pub mcp_switch: Option<bool>,
    /// A recent document to open next.
    pub open_next: Option<PathBuf>,
    /// What is in front was just opened or saved: remember it.
    pub recent_note: bool,
    /// The file just saved gets its picture when the model is rebuilt.
    pub preview_waits: Option<crate::preview::Waiting>,
    /// What is around the part that is edited in its assembly.
    pub ghost: Option<std::sync::Arc<BuildOutput>>,
    /// The color of each of its triangles, if it is shown as it looks
    /// (around a sketch of the assembly itself); else it is seen through.
    pub ghost_tint: std::sync::Arc<Vec<[f32; 4]>>,
    pub ghost_index: crate::view::PickCache,
    /// Edges of `ghost` that a click would take now: lit.
    pub ghost_hot: Vec<usize>,
    /// A flat face of another component picked (into `ghost`'s faces, its
    /// center and normal): Sketch starts a sketch on it.
    pub ghost_face: Option<(usize, DVec3, DVec3)>,
    /// The same, right-clicked: its menu.
    pub context_ghost: Option<(usize, DVec3, DVec3)>,
}

/// Each open document's uid.
static NEXT_UID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Default for Cad {
    fn default() -> Self {
        Cad {
            uid: NEXT_UID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            doc: Document { units: crate::prefs::get().units, color: crate::prefs::get().part, ..Document::new("Part1") },
            out: BuildOutput::default(),
            out_version: 0,
            pick_index: Default::default(),
            moving: None,
            shape_version: 0,
            ai: AiShown::default(),
            shape_key: 0,
            needs_rebuild: true,
            preview_tool: None,
            preview_lines: vec![],
            preview_connect: vec![],
            preview_version: 0,
            springs: None,
            spring_colors: vec![],
            springs_version: 0,
            pm_from_sketch: None,
            sketch: None,
            pm: None,
            selection: vec![],
            hover: None,
            undo: Default::default(),
            redo: vec![],
            path: None,
            dirty_file: false,
            saved_doc: None,
            status: String::new(),
            display: crate::prefs::get().display(),
            perspective: crate::prefs::get().perspective,
            home: true,
            compact_tree: false,
            side: Default::default(),
            pm_hot: None,
            show_ref_planes: true,
            show_planes: crate::prefs::get().planes,
            show_relations: crate::prefs::get().relations,
            cm_tab: CmTab::Features,
            plugin_tab: None,
            plugin_hold: None,
            last_command: None,
            reverse_wheel: crate::prefs::get().reverse_wheel,
            shortcut_bar: None,
            orientation_popup: false,
            view_selector: false,
            context_menu: None,
            menu_faces: vec![],
            select_other: None,
            traced: None,
            face_owner: Default::default(),
            traced_for: None,
            feature_faces: vec![],
            feature_faces_for: Default::default(),
            trace_seen: None,
            mass_props: false,
            about: false,
            shortcuts: false,
            keys: None,
            export_flat: false,
            donate: false,
            options: None,
            notice: None,
            reading: Default::default(),
            converting: Default::default(),
            relation_note: None,
            s3: Default::default(),
            convert_mesh: None,
            prompt: None,
            answers: vec![],
            pending: None,
            quit: false,
            looks: Default::default(),
            look_edit: None,
            look_drag: None,
            photo: Default::default(),
            after_delete: None,
            lost: Default::default(),
            replane: None,
            look_drop: None,
            show_display: false,
            cfg: Default::default(),
            cut_list_open: false,
            weld_profile: None,
            filter: Default::default(),
            tabs: vec![],
            tab_at: 0,
            tab_id: 0,
            tab_next: 0,
            tab_req: None,
            tab_close: vec![],
            fresh_kernel: false,
            park_kernel: None,
            new_view: None,
            picture_edit: None,
            picture_lock: true,
            intersect_now: false,
            display_tab: crate::looks_ui::Tab::Appearances,
            scene_drag: None,
            cursor_sk: None,
            rename: None,
            folder_rename: None,
            clip_features: vec![],
            clip_from: None,
            clip_within: None,
            view_requests: vec![],
            awaiting_sketch_plane: false,
            zoom_step: 1.0,
            fillet_radius: 2.0,
            offset_dist: 2.0,
            offset_both: false,
            loading: None,
            lent: false,
            previewing: None,
            pm_ok_pending: None,
            opening: false,
            offset_cap: false,
            offset_cap_arcs: true,
            offset_silhouette: false,
            offset_chain: true,
            convert_chain: false,
            trim_mode: TrimMode::Closest,
            equations_open: false,
            eq_editing: false,
            eq_errors: vec![],
            text_editing: None,
            text_curve: None,
            text_focus: false,
            modify_select_all: false,
            modify_caret_end: false,
            drag_snap: None,
            polygon_sides: 6,
            polygon_inscribed: true,
            segments: 3,
            segment_divide: false,
            chamfer_dist: 2.0,
            chamfer_kind: 0,
            chamfer_dist2: 3.0,
            chamfer_angle: 45.0,
            xform: XformParams {
                shift: DVec2::ZERO,
                center: DVec2::ZERO,
                angle_deg: 360.0,
                scale: 2.0,
                count: 4,
                dirs: [PatternDir { spacing: 20.0, count: 3, angle_deg: 0.0, reverse: false, line: None }, PatternDir { spacing: 20.0, count: 2, angle_deg: 90.0, reverse: false, line: None }],
                dir2_on: false,
                center_point: None,
                equal: true,
                reverse: false,
                skip: vec![],
                pick: PatPick::Entities,
                from_to: true,
                base: None,
            },
            fly: Default::default(),
            handle_drag: None,
            handle_hot: false,
            flex_reach: None,
            flex_drag: None,
            flex_hot: None,
            pick_spot: mendy_document::sketch::EdgeSpot::Start,
            pick_vertex: None,
            pick_point: None,
            points: None,
            drag_mark: None,
            split_pieces: vec![],
            split_edges: vec![],
            hidden: vec![],
            see_through: vec![],
            shift_pick: false,
            hidden_elsewhere: vec![],
            body_named: vec![],
            body_rename: None,
            root_rename: None,
            bodies_open: true,
            history_open: false,
            history_seen: (0, 0),
            edits: 0,
            tree_goto: None,
            tags: Default::default(),
            left_tree: false,
            flyout_open: false,
            param_edit: None,
            eq_filter: String::new(),
            eq_auto: true,
            eq_bufs: Default::default(),
            eq_focus: None,
            eq_popup: None,
            eq_before: None,
            eq_menu: None,
            eval: Default::default(),
            sim: Default::default(),
            cam: Default::default(),
            drawing: None,
            in_drawing: false,
            asm: None,
            print_req: None,
            export_req: None,
            slicer: None,
            contour_areas: None,
            contour_hot: None,
            confirm_delete: None,
            tint: vec![],
            insert_next: None,
            repair: None,
            mcp_open: false,
            ai_open: false,
            hw: Default::default(),
            ai_focus: false,
            ai_text: String::new(),
            ai_settings: false,
            ai_comment: None,
            mcp_switch: None,
            open_next: None,
            recent_note: false,
            preview_waits: None,
            ghost: None,
            ghost_index: Default::default(),
            ghost_hot: vec![],
            ghost_tint: Default::default(),
            ghost_face: None,
            context_ghost: None,
            save_bodies: None,
        }
    }
}

impl Cad {
    /// Snapshot for undo before mutating the document.
    pub fn checkpoint(&mut self) {
        if self.in_assembly() {
            if let Some(a) = &mut self.asm {
                a.checkpoint();
            }
            self.dirty_file = true;
            return;
        }
        // What the edit before this one made or changed, for the History.
        self.note_history();
        self.edits += 1;
        // Nothing changed since it was saved or opened: this is that state.
        if !self.dirty_file {
            self.saved_doc = Some(self.doc.clone());
        }
        self.undo.push_back(self.doc.clone());
        if self.undo.len() > 200 {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.dirty_file = true;
    }

    /// The part was written: nothing is left to save.
    pub fn mark_saved(&mut self) {
        self.dirty_file = false;
        self.saved_doc = Some(self.doc.clone());
    }

    /// The views saved by name, of the part or the assembly in front.
    pub fn views(&self) -> &[mendy_document::NamedView] {
        match &self.asm {
            Some(a) if self.in_assembly() => &a.a.views,
            _ => &self.doc.views,
        }
    }

    pub fn views_mut(&mut self) -> &mut Vec<mendy_document::NamedView> {
        let asm = self.in_assembly();
        match &mut self.asm {
            Some(a) if asm => &mut a.a.views,
            _ => &mut self.doc.views,
        }
    }

    /// Is an assembly in front, rather than a part?
    pub fn in_assembly(&self) -> bool {
        self.asm.as_ref().is_some_and(|a| a.editing.is_none())
    }

    fn step_assembly(&mut self, back: bool) {
        if self.asm.as_mut().is_some_and(|a| a.step(back)) {
            self.dirty_file = true;
        }
        self.selection.clear();
        self.needs_rebuild = true;
    }

    pub fn undo(&mut self) {
        if self.in_assembly() {
            self.step_assembly(true);
            return;
        }
        crate::plugins::feature::leave(self);
        if let Some(d) = self.undo.pop_back() {
            self.redo.push(std::mem::replace(&mut self.doc, d));
            self.after_history_jump();
        }
    }

    pub fn redo(&mut self) {
        if self.in_assembly() {
            self.step_assembly(false);
            return;
        }
        crate::plugins::feature::leave(self);
        if let Some(d) = self.redo.pop() {
            self.undo.push_back(std::mem::replace(&mut self.doc, d));
            self.after_history_jump();
        }
    }

    fn after_history_jump(&mut self) {
        // A snapshot keeps its sketches solved (their reports are cloned
        // with them); only one never solved, or that failed, is tried again.
        for f in self.doc.features.iter_mut() {
            if let FeatureKind::Sketch { sketch, .. } = &mut f.kind {
                if !sketch.report.converged {
                    sketch.solve();
                }
            }
        }
        // Changed or not, as against what was saved.
        self.dirty_file = self.saved_doc.as_ref() != Some(&self.doc);
        if let Some(s) = &self.sketch {
            if self.doc.get(s.feature).is_none() {
                self.sketch = None;
            }
        }
        if let Some(s) = &mut self.sketch {
            s.ts = ToolState::default();
            s.drag = None;
            s.modify = None;
        }
        self.selection.clear();
        self.refresh_names();
        self.needs_rebuild = true;
    }

    pub fn body_hidden(&self, body: usize) -> bool {
        self.hidden.get(body).copied().unwrap_or(false)
    }

    /// Is the body of a transparent component (seen and clicked through)?
    pub fn body_see_through(&self, body: usize) -> bool {
        self.see_through.get(body).copied().unwrap_or(false)
    }

    /// Is the body clicked through? Transparent components are, unless
    /// Shift is held.
    pub fn clicked_through(&self, body: usize) -> bool {
        !self.shift_pick && self.body_see_through(body)
    }

    /// The body a mark stands for in the present view.
    pub fn find_body(&self, m: &BodyMark) -> Option<usize> {
        let b = &self.out.bodies;
        (0..b.len())
            .filter(|i| b[*i].surface == m.surface)
            .filter_map(|i| Some((i, mendy_document::document::mark_gap(m, b[i].center, b[i].volume)?)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(i, _)| i)
    }

    /// Density of a body (kg/m³), if its material is known.
    pub fn density(&self, body: usize) -> Option<f64> {
        let material = self.out.labels.get(body).map_or(&self.doc.material, |l| &l.material).as_ref()?;
        mendy_document::extra::MATERIALS.iter().find(|m| m.0 == material).map(|m| m.1)
    }

    pub fn body_mark(&self, body: usize) -> Option<BodyMark> {
        self.out.bodies.get(body).map(|b| BodyMark { center: b.center, volume: b.volume, surface: b.surface })
    }

    /// Body a picked item belongs to.
    pub fn body_of(&self, s: &Sel) -> Option<usize> {
        match s {
            Sel::Body(b) => Some(*b),
            Sel::Face(f) => self.out.faces.get(*f).map(|f| f.solid),
            Sel::Edge(e) => self.out.edges.get(*e).map(|e| e.solid).filter(|s| *s != usize::MAX),
            _ => None,
        }
    }

    /// Name shown for a body: the one it was given, or its last feature,
    /// numbered when shared.
    /// In an assembly: are the two bodies of one component? (Their overlaps
    /// and gaps are the part's own business, not the assembly's.)
    pub fn one_component(&self, a: usize, b: usize) -> bool {
        match (self.out.labels.get(a), self.out.labels.get(b)) {
            (Some(x), Some(y)) => x.comp == y.comp,
            _ => false,
        }
    }

    /// A body of a fastener from the Toolbox: a screw, nut, washer or pin
    /// (a bearing is not one).
    pub fn is_fastener(&self, body: usize) -> bool {
        let (Some(l), Some(asm)) = (self.out.labels.get(body), self.asm.as_ref()) else { return false };
        asm.a.slot(l.part).and_then(|s| s.hardware.as_ref()).is_some_and(|h| h.kind.category() != mendy_document::hardware::Category::Bearings)
    }

    pub fn body_name(&self, body: usize) -> String {
        let Some(b) = self.out.bodies.get(body) else { return String::new() };
        if let Some(l) = self.out.labels.get(body) {
            return l.name.clone();
        }
        if let Some((_, name)) = self.body_named.get(body).copied().flatten().and_then(|n| self.doc.body_names.get(n)) {
            return name.clone();
        }
        let name = self.feature_name(b.feature);
        let same = |i: &usize| self.out.bodies[*i].feature == b.feature;
        if (0..self.out.bodies.len()).filter(same).count() > 1 {
            format!("{name}[{}]", (0..=body).filter(same).count())
        } else {
            name
        }
    }

    fn marks(&self) -> Vec<BodyMark> {
        let now = self.out.bodies.iter().enumerate().filter(|(i, _)| self.body_hidden(*i)).map(|(_, b)| BodyMark { center: b.center, volume: b.volume, surface: b.surface });
        self.hidden_elsewhere.iter().copied().chain(now).collect()
    }

    /// Find the hidden bodies again after a rebuild.
    pub fn refresh_hidden(&mut self) {
        let reach = self.out.bbox.map_or(0.0, |(lo, hi)| (hi - lo).length()) * 0.25;
        let mut hidden = vec![false; self.out.bodies.len()];
        let mut elsewhere = vec![];
        for m in &self.doc.hidden {
            let fits = |b: &mendy_kernel::BodyInfo| {
                let ratio = b.volume / m.volume;
                b.surface == m.surface && (0.55..1.8).contains(&ratio) && b.center.distance(m.center) <= reach
            };
            let hit = (0..hidden.len()).filter(|i| !hidden[*i] && fits(&self.out.bodies[*i])).min_by(|a, b| self.out.bodies[*a].center.distance(m.center).total_cmp(&self.out.bodies[*b].center.distance(m.center)));
            match hit {
                Some(i) => hidden[i] = true,
                None => elsewhere.push(*m),
            }
        }
        self.hidden = hidden;
        self.hidden_elsewhere = elsewhere;
        // Follow the bodies, but only when the whole model is built.
        if self.sketch.is_none() && self.pm.is_none() && self.doc.rollback.is_none() {
            self.doc.hidden = self.marks();
        }
        self.refresh_names();
    }

    /// Find the named bodies again after a rebuild: each name goes to the
    /// body nearest to where it was, the nearest pairs first.
    pub fn refresh_names(&mut self) {
        let bodies = &self.out.bodies;
        let mut pairs: Vec<(f64, usize, usize)> = vec![];
        for (n, (m, _)) in self.doc.body_names.iter().enumerate() {
            for (i, b) in bodies.iter().enumerate() {
                if b.surface == m.surface && let Some(gap) = mendy_document::mark_gap(m, b.center, b.volume) {
                    pairs.push((gap, n, i));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut named = vec![None; bodies.len()];
        let mut used = vec![false; self.doc.body_names.len()];
        for (_, n, i) in pairs {
            if named[i].is_none() && !used[n] {
                named[i] = Some(n);
                used[n] = true;
            }
        }
        // Follow the bodies as they change, but only when the whole model is
        // built; names of bodies that are not there now are kept.
        if self.sketch.is_none() && self.pm.is_none() && self.doc.rollback.is_none() {
            for (i, n) in named.iter().enumerate() {
                if let Some(n) = n {
                    let b = &bodies[i];
                    self.doc.body_names[*n].0 = BodyMark { center: b.center, volume: b.volume, surface: b.surface };
                }
            }
        }
        self.body_named = named;
    }

    /// Give a body a name of its own (one undo step); an empty name, or that
    /// of its feature, gives it back the name of its feature.
    pub fn rename_body(&mut self, body: usize, name: &str) {
        let Some(b) = self.out.bodies.get(body) else { return };
        let mark = BodyMark { center: b.center, volume: b.volume, surface: b.surface };
        let name = name.trim();
        if name == self.body_name(body) {
            return;
        }
        self.checkpoint();
        if let Some(n) = self.body_named.get(body).copied().flatten() {
            self.doc.body_names.remove(n);
        }
        self.body_named = vec![];
        let own = name.is_empty() || name == self.body_name(body);
        if !own {
            self.doc.body_names.push((mark, name.to_string()));
        }
        self.refresh_names();
        self.dirty_file = true;
    }

    /// Hide exactly the bodies `hide` says (one undo step).
    pub fn set_hidden(&mut self, hide: impl Fn(usize) -> bool) {
        self.checkpoint();
        self.hidden = (0..self.out.bodies.len()).map(hide).collect();
        if !self.hidden.contains(&true) {
            self.hidden_elsewhere.clear();
            self.doc.isolated = None;
        }
        self.doc.hidden = self.marks();
        self.selection.clear();
        self.hover = None;
        self.out_version += 1;
        self.shape_version += 1;
    }

    /// Isolate: only these bodies are shown, until Exit Isolate.
    pub fn isolate(&mut self, bodies: &[usize]) {
        let before = self.marks();
        self.set_hidden(|i| !bodies.contains(&i));
        // Isolated again while isolated: the way back is still the first.
        if self.hidden.contains(&true) {
            self.doc.isolated.get_or_insert(before);
        }
    }

    /// Are some bodies (or components) isolated?
    pub fn is_isolated(&self) -> bool {
        match &self.asm {
            Some(a) if self.in_assembly() => a.a.isolated.is_some(),
            _ => self.doc.isolated.is_some(),
        }
    }

    /// Exit Isolate: what was shown before is shown again.
    pub fn exit_isolate(&mut self) {
        if self.in_assembly() {
            crate::assembly::exit_isolate(self);
            return;
        }
        if self.doc.isolated.is_none() {
            return;
        }
        self.checkpoint();
        self.doc.hidden = self.doc.isolated.take().unwrap_or_default();
        self.refresh_hidden();
        self.selection.clear();
        self.hover = None;
        self.out_version += 1;
        self.shape_version += 1;
    }

    /// `out` was replaced: `out_version` goes up, and `shape_version` too
    /// unless its bodies are the very ones shown before (a sketch edited,
    /// the model under a command's preview).
    pub fn out_changed(&mut self) {
        self.out_version += 1;
        let key = self.out.shape_key;
        if key == 0 || key != self.shape_key {
            self.shape_version += 1;
        }
        self.shape_key = key;
    }

    pub fn mode(&self) -> Mode {
        if self.sketch.is_some() { Mode::Sketch } else { Mode::Part }
    }

    pub fn active_sketch(&self) -> Option<&mendy_document::sketch::Sketch> {
        self.doc.sketch(self.sketch.as_ref()?.feature)
    }

    pub fn active_sketch_mut(&mut self) -> Option<&mut mendy_document::sketch::Sketch> {
        let id = self.sketch.as_ref()?.feature;
        self.doc.sketch_mut(id)
    }

    pub fn is_selected(&self, s: Sel) -> bool {
        self.selection.contains(&s)
    }

    pub fn toggle_select(&mut self, s: Sel, additive: bool) {
        if additive {
            if let Some(i) = self.selection.iter().position(|x| *x == s) {
                self.selection.remove(i);
            } else {
                self.selection.push(s);
            }
        } else {
            self.selection.clear();
            self.selection.push(s);
        }
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }

    pub fn feature_name(&self, id: FeatureId) -> String {
        self.doc.get(id).map(|f| f.name.clone()).unwrap_or_else(|| "?".into())
    }

    /// Frame of a plane reference in the current build.
    pub fn plane_ref_frame(&self, p: &PlaneRef) -> Option<Frame> {
        match p {
            PlaneRef::Std(s) => Some(s.frame()),
            PlaneRef::Feature(id) => self.out.frames.get(id).copied(),
            PlaneRef::Face(r) => {
                let f = self.out.faces.iter().filter(|f| f.planar && f.normal.dot(r.normal) > 0.999).min_by(|a, b| a.center.distance(r.point).total_cmp(&b.center.distance(r.point)))?;
                Some(f.frame())
            }
        }
    }

    /// The depth arrow of the Extrude command: where it starts, and its
    /// direction (one unit per mm of depth).
    pub fn extrude_handle(&self) -> Option<(DVec3, DVec3, f64)> {
        let FeatureKind::Extrude { sketch, cut, params } = &self.pm.as_ref()?.draft else { return None };
        let span = match params.end {
            EndCondition::Blind => 1.0,
            EndCondition::MidPlane => 0.5,
            _ => return None,
        };
        let f = self.out.frames.get(sketch)?.offset(params.start_offset);
        let (lo, hi) = self.doc.sketch(*sketch)?.bounds()?;
        let n = if *cut != params.reverse { -f.normal() } else { f.normal() };
        Some((f.to_world((lo + hi) * 0.5), n * span, params.depth))
    }

    pub fn flexing(&self) -> Option<&mendy_kernel::flex::Reach> {
        let pm = self.pm.as_ref()?;
        self.flex_reach.as_ref().filter(|_| matches!(pm.draft, FeatureKind::Extra(mendy_document::extra::Extra::Flex { .. })))
    }

    /// Arrows that drag the trim planes of a flex: base, direction, distance.
    pub fn flex_handles(&self) -> Vec<(DVec3, DVec3, f64)> {
        let Some(r) = self.flexing() else { return vec![] };
        let Some(FeatureKind::Extra(mendy_document::extra::Extra::Flex { trim1, trim2, .. })) = self.pm.as_ref().map(|p| &p.draft) else { return vec![] };
        vec![(r.o + r.z * r.from, r.z, *trim1), (r.o + r.z * r.to, -r.z, *trim2)]
    }

    /// Overall size of the model for plane display / zoom.
    pub fn model_extent(&self) -> f32 {
        match crate::camera::usable_box(self.out.bbox.or_else(|| crate::assembly::plan_box(self))) {
            Some((lo, hi)) => ((hi - lo).length() * 0.6).max(50.0),
            None => 50.0,
        }
    }
}
