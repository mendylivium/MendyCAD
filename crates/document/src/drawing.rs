//! Drawings: sheets with views of a part, and the annotations on them.
//!
//! Sheet coordinates are millimetres on paper, from the lower left corner.
//! View coordinates are millimetres of the model along the view's two axes,
//! measured from the part origin, so that aligned views share a coordinate.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, EdgeRef};
use crate::equation::DimKey;

pub const EXT: &str = crate::files::DRAWING;
pub const FORMAT_EXT: &str = crate::files::FORMATS[0];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Paper {
    A4,
    A4Portrait,
    A3,
    A2,
    A1,
    A0,
    Letter,
    LetterPortrait,
    Tabloid,
}

impl Paper {
    pub const ALL: [Paper; 9] = [Paper::A4, Paper::A4Portrait, Paper::A3, Paper::A2, Paper::A1, Paper::A0, Paper::Letter, Paper::LetterPortrait, Paper::Tabloid];

    pub fn size(self) -> DVec2 {
        let (w, h) = match self {
            Paper::A4 => (297.0, 210.0),
            Paper::A4Portrait => (210.0, 297.0),
            Paper::A3 => (420.0, 297.0),
            Paper::A2 => (594.0, 420.0),
            Paper::A1 => (841.0, 594.0),
            Paper::A0 => (1189.0, 841.0),
            Paper::Letter => (279.4, 215.9),
            Paper::LetterPortrait => (215.9, 279.4),
            Paper::Tabloid => (431.8, 279.4),
        };
        DVec2::new(w, h)
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::A4 => "A4",
            Paper::A4Portrait => "A4 (portrait)",
            Paper::A3 => "A3",
            Paper::A2 => "A2",
            Paper::A1 => "A1",
            Paper::A0 => "A0",
            Paper::Letter => "A (ANSI)",
            Paper::LetterPortrait => "A (ANSI, portrait)",
            Paper::Tabloid => "B (ANSI)",
        }
    }
}

/// How the lines of a view are drawn.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Display {
    Wireframe,
    HiddenVisible,
    HiddenRemoved,
    ShadedEdges,
    Shaded,
}

impl Display {
    pub const ALL: [Display; 5] = [Display::Wireframe, Display::HiddenVisible, Display::HiddenRemoved, Display::ShadedEdges, Display::Shaded];

    pub fn label(self) -> &'static str {
        match self {
            Display::Wireframe => "Wireframe",
            Display::HiddenVisible => "Hidden Lines Visible",
            Display::HiddenRemoved => "Hidden Lines Removed",
            Display::ShadedEdges => "Shaded With Edges",
            Display::Shaded => "Shaded",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Tangent {
    Visible,
    Font,
    Removed,
}

impl Tangent {
    pub const ALL: [Tangent; 3] = [Tangent::Visible, Tangent::Font, Tangent::Removed];

    pub fn label(self) -> &'static str {
        match self {
            Tangent::Visible => "Tangent Edges Visible",
            Tangent::Font => "Tangent Edges With Font",
            Tangent::Removed => "Tangent Edges Removed",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Round {
    pub center: DVec2,
    pub radius: f64,
}

/// A strip taken out of a long view.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Break {
    /// The strip stands upright: it shortens the view sideways.
    pub upright: bool,
    pub from: f64,
    pub to: f64,
}

/// A round window through which the cut model shows.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Cutout {
    pub region: Round,
    /// Where the cut lies, along the view direction (towards the viewer).
    pub depth: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ViewKind {
    Model,
    /// On the side `dir` of its parent.
    Projected { dir: DVec2 },
    Auxiliary { dir: DVec2 },
    /// Cut along a line of the parent; on its side `dir`.
    Section {
        a: DVec2,
        b: DVec2,
        dir: DVec2,
        label: String,
        /// A line with corners: jogged, or turning out for a half section.
        #[serde(default)]
        path: Vec<DVec2>,
    },
    /// Part of the parent, enlarged.
    Detail { region: Round, label: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct View {
    pub id: u32,
    pub name: String,
    pub kind: ViewKind,
    pub parent: Option<u32>,
    /// The view's axes in the model.
    pub right: DVec3,
    pub up: DVec3,
    /// Where the part origin lies on the sheet.
    pub pos: DVec2,
    /// None: that of the parent, or of the sheet.
    pub scale: Option<f64>,
    pub style: Display,
    pub tangent: Tangent,
    #[serde(default)]
    pub crop: Option<Round>,
    #[serde(default)]
    pub breaks: Vec<Break>,
    #[serde(default)]
    pub cutout: Option<Cutout>,
    /// None: what suits the material.
    #[serde(default)]
    pub hatch: Option<Hatch>,
    /// How far the bodies are moved apart.
    #[serde(default)]
    pub explode: f64,
    /// Break Alignment: a projected, auxiliary or section view placed
    /// anywhere, not in line with its parent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
    /// The model it shows: 0 the drawing's own, else one of
    /// [`Drawing::models`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub model: u32,
    /// Assemblies: only the components of this group, or of this plugin
    /// feature ("Sector 1", "Route1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    /// Assemblies: the plans (a DXF of a building) are drawn, too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
    /// What is written along each pipe.
    #[serde(default, skip_serializing_if = "PipeLabels::none")]
    pub labels: PipeLabels,
}

/// The label of each pipe in a view: written along it, and with it wherever
/// it goes.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PipeLabels {
    /// The property Size of its part.
    pub size: bool,
    /// Its length, as it is cut.
    pub length: bool,
    /// How far it falls, in percent.
    pub slope: bool,
    /// An arrow the way it flows: along the route, or down a slope.
    pub flow: bool,
}

impl PipeLabels {
    pub fn none(&self) -> bool {
        *self == PipeLabels::default()
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// Another model shown in a drawing besides its own: a part of the
/// assembly drawn, or a part file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModelRef {
    /// Its number in [`View::model`] (from 1).
    pub id: u32,
    pub name: String,
    /// Its file, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A part of the assembly drawn: its slot there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<u32>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum HatchKind {
    /// Single lines (iron, and anything).
    Iron,
    /// Pairs of lines.
    Steel,
    /// Full and broken lines in turn.
    Aluminum,
    /// Crossing lines.
    Plastic,
    None,
}

impl HatchKind {
    pub const ALL: [HatchKind; 5] = [HatchKind::Iron, HatchKind::Steel, HatchKind::Aluminum, HatchKind::Plastic, HatchKind::None];

    pub fn label(self) -> &'static str {
        match self {
            HatchKind::Iron => "ANSI31 (Iron)",
            HatchKind::Steel => "ANSI32 (Steel)",
            HatchKind::Aluminum => "ANSI33 (Brass, Aluminum)",
            HatchKind::Plastic => "ANSI37 (Plastic)",
            HatchKind::None => "None",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Hatch {
    pub kind: HatchKind,
    pub angle_deg: f64,
    /// Between the lines, on paper.
    pub gap: f64,
}

impl Hatch {
    pub fn of_material(name: Option<&str>) -> Hatch {
        let kind = match name.unwrap_or("") {
            n if n.contains("Steel") || n.contains("Stainless") || n.contains("Titanium") => HatchKind::Steel,
            n if n.contains("Aluminum") || n.contains("Brass") || n.contains("Copper") => HatchKind::Aluminum,
            "ABS" | "PLA" | "PETG" | "Nylon" | "Acrylic" | "Polycarbonate" | "POM (Acetal)" | "Natural Rubber" | "Silicone Rubber" | "Carbon Fiber Composite" => HatchKind::Plastic,
            _ => HatchKind::Iron,
        };
        Hatch { kind, angle_deg: 45.0, gap: 3.0 }
    }
}

/// How a line sketched on the sheet is drawn.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum LineStyle {
    Thin,
    Thick,
    Hidden,
    Center,
    Phantom,
}

impl LineStyle {
    pub const ALL: [LineStyle; 5] = [LineStyle::Thin, LineStyle::Thick, LineStyle::Hidden, LineStyle::Center, LineStyle::Phantom];

    pub fn label(self) -> &'static str {
        match self {
            LineStyle::Thin => "Thin",
            LineStyle::Thick => "Thick",
            LineStyle::Hidden => "Hidden",
            LineStyle::Center => "Center",
            LineStyle::Phantom => "Phantom",
        }
    }
}

/// Width of the gap a break leaves, on paper.
pub const BREAK_GAP: f64 = 4.0;

impl View {
    /// Towards the viewer.
    pub fn normal(&self) -> DVec3 {
        self.right.cross(self.up)
    }

    pub fn flat(&self, p: DVec3) -> DVec2 {
        DVec2::new(p.dot(self.right), p.dot(self.up))
    }

    /// A point of the model that shows at `q` (at depth zero).
    pub fn space(&self, q: DVec2) -> DVec3 {
        self.right * q.x + self.up * q.y
    }

    /// Close up the breaks.
    pub fn closed_up(&self, q: DVec2, scale: f64) -> DVec2 {
        let gap = BREAK_GAP / scale;
        let mut out = q;
        for b in &self.breaks {
            let v = if b.upright { q.x } else { q.y };
            let cut = (b.to - b.from - gap).max(0.0);
            let shift = cut * ((v - b.from) / (b.to - b.from).max(1e-9)).clamp(0.0, 1.0);
            if b.upright {
                out.x -= shift;
            } else {
                out.y -= shift;
            }
        }
        out
    }

    pub fn to_sheet(&self, q: DVec2, scale: f64) -> DVec2 {
        self.pos + self.closed_up(q, scale) * scale
    }

    /// The reverse of `to_sheet`.
    pub fn from_sheet(&self, p: DVec2, scale: f64) -> DVec2 {
        let want = (p - self.pos) / scale;
        let gap = BREAK_GAP / scale;
        let mut out = want;
        for upright in [true, false] {
            let mut list: Vec<&Break> = self.breaks.iter().filter(|b| b.upright == upright).collect();
            list.sort_by(|a, b| a.from.total_cmp(&b.from));
            let mut v = if upright { want.x } else { want.y };
            for b in list {
                let cut = (b.to - b.from - gap).max(0.0);
                if v > b.to - cut {
                    v += cut;
                } else if v > b.from {
                    v = b.from + (v - b.from) * (b.to - b.from) / (b.to - b.from - cut).max(1e-9);
                }
            }
            if upright {
                out.x = v;
            } else {
                out.y = v;
            }
        }
        out
    }
}

/// Axes of a view placed on the side `e` (a unit vector) of another. `e` keeps
/// its direction on the sheet, and so does what is square to it.
pub fn turned(right: DVec3, up: DVec3, e: DVec2, third_angle: bool) -> (DVec3, DVec3) {
    let n = right.cross(up);
    let t = DVec2::new(-e.y, e.x);
    let along = right * t.x + up * t.y;
    let depth = if third_angle { -n } else { n };
    (along * t.x + depth * e.x, along * t.y + depth * e.y)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Spot {
    Start,
    End,
    Middle,
    Center,
}

/// What an annotation is attached to.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Anchor {
    Edge(EdgeRef),
    Point(EdgeRef, Spot),
    /// A place in the view, attached to nothing.
    Free(DVec2),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DimKind {
    Horizontal,
    Vertical,
    Aligned,
    /// Square to the first anchor, a line.
    ToLine,
    Radius,
    Diameter,
    Angle,
    /// Distance of `b` from the zero `a` sideways, or upwards.
    OrdinateX,
    OrdinateY,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Tol {
    None,
    Basic,
    Bilateral(f64, f64),
    Symmetric(f64),
    Limit(f64, f64),
    Min,
    Max,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Dim {
    pub kind: DimKind,
    pub a: Anchor,
    pub b: Option<Anchor>,
    pub tol: Tol,
    pub prefix: String,
    pub suffix: String,
    /// Shown instead of the measured value.
    pub text: String,
    pub decimals: Option<u32>,
    pub reference: bool,
    pub inspection: bool,
    /// Arrows on the other side.
    #[serde(default)]
    pub flip: bool,
}

impl Dim {
    pub fn new(kind: DimKind, a: Anchor, b: Option<Anchor>) -> Dim {
        Dim { kind, a, b, tol: Tol::None, prefix: String::new(), suffix: String::new(), text: String::new(), decimals: None, reference: false, inspection: false, flip: false }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Gtol {
    Straightness,
    Flatness,
    Circularity,
    Cylindricity,
    LineProfile,
    SurfaceProfile,
    Parallelism,
    Perpendicularity,
    Angularity,
    Position,
    Concentricity,
    Symmetry,
    CircularRunout,
    TotalRunout,
}

impl Gtol {
    pub const ALL: [Gtol; 14] = [Gtol::Straightness, Gtol::Flatness, Gtol::Circularity, Gtol::Cylindricity, Gtol::LineProfile, Gtol::SurfaceProfile, Gtol::Parallelism, Gtol::Perpendicularity, Gtol::Angularity, Gtol::Position, Gtol::Concentricity, Gtol::Symmetry, Gtol::CircularRunout, Gtol::TotalRunout];

    pub fn label(self) -> &'static str {
        match self {
            Gtol::Straightness => "Straightness",
            Gtol::Flatness => "Flatness",
            Gtol::Circularity => "Circularity",
            Gtol::Cylindricity => "Cylindricity",
            Gtol::LineProfile => "Profile of a Line",
            Gtol::SurfaceProfile => "Profile of a Surface",
            Gtol::Parallelism => "Parallelism",
            Gtol::Perpendicularity => "Perpendicularity",
            Gtol::Angularity => "Angularity",
            Gtol::Position => "Position",
            Gtol::Concentricity => "Concentricity",
            Gtol::Symmetry => "Symmetry",
            Gtol::CircularRunout => "Circular Runout",
            Gtol::TotalRunout => "Total Runout",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Weld {
    Fillet,
    Square,
    Vee,
    Bevel,
    U,
    J,
    Plug,
    Spot,
}

impl Weld {
    pub const ALL: [Weld; 8] = [Weld::Fillet, Weld::Square, Weld::Vee, Weld::Bevel, Weld::U, Weld::J, Weld::Plug, Weld::Spot];

    pub fn label(self) -> &'static str {
        match self {
            Weld::Fillet => "Fillet",
            Weld::Square => "Square",
            Weld::Vee => "V Groove",
            Weld::Bevel => "Bevel",
            Weld::U => "U Groove",
            Weld::J => "J Groove",
            Weld::Plug => "Plug",
            Weld::Spot => "Spot",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Finish {
    Basic,
    Machined,
    NotMachined,
}

/// How the lines of a note are set.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Look {
    /// 0 left, 0.5 center, 1 right of its place.
    pub align: f64,
    /// Made smaller where it would become wider than this; 0: never.
    pub width: f64,
    /// From line to line, in heights of the letters; 0: as usual.
    pub spacing: f64,
}

impl Look {
    fn is_plain(&self) -> bool {
        *self == Look::default()
    }
}

fn is_once(n: &u32) -> bool {
    *n <= 1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Kind {
    Dim(Dim),
    /// A dimension of the part itself: changing it changes the part.
    ModelDim {
        key: DimKey,
        /// How many of this size it stands for ("17X R3.5"); 0 or 1: one.
        #[serde(default, skip_serializing_if = "is_once")]
        times: u32,
    },
    Note {
        text: String,
        size: f64,
        to: Option<Anchor>,
        #[serde(default, skip_serializing_if = "Look::is_plain")]
        look: Look,
    },
    Balloon {
        text: String,
        to: Anchor,
        /// The part it stands for: it follows that, with its item number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<Marked>,
    },
    /// Text worked out from the hole; `text` replaces it.
    Callout { to: Anchor, text: String },
    CenterMark { at: Anchor },
    Centerline { a: Anchor, b: Anchor },
    Datum { letter: String, to: Anchor },
    Gtol { symbol: Gtol, diameter: bool, value: String, modifier: String, datums: [String; 3], to: Option<Anchor> },
    Finish { kind: Finish, value: String, to: Anchor },
    Weld { kind: Weld, size: String, length: String, both: bool, around: bool, field: bool, to: Anchor },
    /// Positions of the holes of a view, from an origin.
    HoleTable { origin: Anchor },
    RevisionTable,
    /// The bodies of the part, with how many there are of each.
    BodyTable,
    /// The Bill of Materials of one group or plugin feature of an assembly,
    /// with the item numbers of the whole.
    GroupTable { group: String },
    /// Weldments: the members grouped by profile and length.
    CutList,
    /// A table of any rows, the first its head; `size` is the height of the
    /// letters.
    Table { rows: Vec<Vec<String>>, size: f64 },
    /// A line sketched on the sheet, measured from the item's place.
    Line { pts: Vec<DVec2>, style: LineStyle },
    /// The symbol of first or third angle projection.
    Projection,
    /// One of [`Drawing::pictures`]; its place is its lower left corner.
    Picture { image: u32, size: DVec2 },
}

/// What a balloon stands for.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Marked {
    /// The component of an assembly, or the feature that made the body.
    pub id: u32,
    /// The part of that component: another one of it, when it is gone.
    #[serde(default)]
    pub part: u32,
    /// Where it was then, to tell the bodies of one feature apart.
    pub at: DVec3,
    /// Its item number then. While the balloon says that, it says what the
    /// number is now; other words stay.
    pub item: u32,
}

/// A picture on the sheets, as a company's logo.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Picture {
    pub id: u32,
    pub name: String,
    /// A PNG or SVG file.
    pub data: crate::import::Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: u32,
    /// The view it belongs to; without one it lies on the sheet.
    pub view: Option<u32>,
    /// In view coordinates, or on the sheet. Tables: their upper left corner,
    /// always on the sheet.
    pub pos: DVec2,
    pub kind: Kind,
    /// Split Table: which of its rows this piece has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Part>,
}

/// A piece of a table that is split. It ends where the next one of the same
/// table begins, on whatever sheet that is.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    /// The same number for all pieces of one table.
    pub of: u32,
    /// Its first row, counted without the head.
    pub from: u32,
    /// With more rows than this it goes on in another column beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    #[serde(default)]
    pub way: Way,
}

/// Where the next piece of a table goes.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Way {
    #[default]
    Right,
    Left,
    Below,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Revision {
    pub rev: String,
    pub text: String,
    pub date: String,
    pub by: String,
}

/// The fields of the title block. Empty ones that have a source (name of the
/// part, its material and mass) show that.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Title {
    pub company: String,
    pub title: String,
    pub number: String,
    pub revision: String,
    pub drawn: String,
    pub checked: String,
    pub approved: String,
    pub date: String,
    pub material: String,
    pub finish: String,
    pub tolerances: String,
    pub notes: String,
    /// Border, zones and title block.
    pub shown: bool,
    pub zones: bool,
    /// Without it there is only the title block.
    #[serde(default = "yes")]
    pub border: bool,
    /// From the edge of the paper to the border; None: what suits the paper.
    #[serde(default)]
    pub margin: Option<f64>,
}

fn yes() -> bool {
    true
}

impl Default for Title {
    fn default() -> Self {
        Title {
            company: String::new(),
            title: String::new(),
            number: String::new(),
            revision: String::new(),
            drawn: String::new(),
            checked: String::new(),
            approved: String::new(),
            date: String::new(),
            material: String::new(),
            finish: String::new(),
            tolerances: "LINEAR: ±0.1\nANGULAR: ±1°".into(),
            notes: "UNLESS OTHERWISE SPECIFIED:\nDIMENSIONS ARE IN MILLIMETERS\nDO NOT SCALE DRAWING".into(),
            shown: true,
            zones: true,
            border: true,
            margin: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub paper: Paper,
    /// Paper to model.
    pub scale: (f64, f64),
    pub third_angle: bool,
    pub views: Vec<View>,
    pub items: Vec<Item>,
    pub title: Title,
    #[serde(default)]
    pub revisions: Vec<Revision>,
    /// The lines and texts of the title block, once they were edited; None:
    /// the standard ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Vec<Item>>,
    /// A plugin made it, and makes it anew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
}

/// What a plugin made of a sheet; all else on it is the user's.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Made {
    /// The plugin and its command.
    pub by: String,
    /// What the plugin calls the sheet, where it has another name here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub views: Vec<u32>,
    pub items: Vec<u32>,
}

impl Sheet {
    pub fn new(name: &str) -> Sheet {
        Sheet { name: name.into(), paper: Paper::A4, scale: (1.0, 1.0), third_angle: true, views: vec![], items: vec![], title: Title::default(), revisions: vec![], format: None, made: None }
    }

    pub fn view(&self, id: u32) -> Option<&View> {
        self.views.iter().find(|v| v.id == id)
    }

    pub fn view_mut(&mut self, id: u32) -> Option<&mut View> {
        self.views.iter_mut().find(|v| v.id == id)
    }

    /// An annotation, or a part of the sheet format.
    pub fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().chain(self.format.iter().flatten()).find(|i| i.id == id)
    }

    pub fn item_mut(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().chain(self.format.iter_mut().flatten()).find(|i| i.id == id)
    }

    /// From the edge of the paper to the border.
    pub fn margin(&self) -> f64 {
        self.title.margin.unwrap_or(if self.paper.size().x > 500.0 { 15.0 } else { 10.0 })
    }

    /// Another paper or border: the title block keeps to its corner.
    pub fn refit(&mut self, change: impl FnOnce(&mut Sheet)) {
        let corners = |s: &Sheet| {
            let (m, size) = (s.margin(), s.paper.size());
            [DVec2::new(size.x - m, m), DVec2::new(m, size.y - m), DVec2::new(size.x - m, size.y - m)]
        };
        let (size, old) = (self.paper.size(), corners(self));
        change(self);
        let new = corners(self);
        for i in self.format.iter_mut().flatten() {
            let n = if i.pos.y < size.y / 2.0 { 0 } else if i.pos.x < size.x / 2.0 { 1 } else { 2 };
            i.pos += new[n] - old[n];
        }
    }

    /// What the standard title block is made of.
    pub fn standard_format(&self) -> Vec<(DVec2, Kind)> {
        let (m, size) = (self.margin(), self.paper.size());
        let (w, h) = (180.0f64.min(size.x - 2.0 * m), 48.0);
        let k = w / 180.0;
        let at = |x: f64, y: f64| DVec2::new(size.x - m - w + x * k, m + y);
        let mut out = vec![];
        for (a, b, style) in [
            ((0.0, 0.0), (0.0, h), LineStyle::Thick),
            ((0.0, h), (180.0, h), LineStyle::Thick),
            ((180.0, 0.0), (180.0, h), LineStyle::Thick),
            ((0.0, 0.0), (180.0, 0.0), LineStyle::Thick),
            ((52.0, 0.0), (52.0, h), LineStyle::Thick),
            ((104.0, 0.0), (104.0, h), LineStyle::Thick),
            ((52.0, 40.0), (104.0, 40.0), LineStyle::Thin),
            ((52.0, 32.0), (104.0, 32.0), LineStyle::Thin),
            ((52.0, 24.0), (104.0, 24.0), LineStyle::Thin),
            ((52.0, 16.0), (104.0, 16.0), LineStyle::Thin),
            ((52.0, 8.0), (104.0, 8.0), LineStyle::Thin),
            ((104.0, 8.0), (180.0, 8.0), LineStyle::Thin),
            ((104.0, 18.0), (180.0, 18.0), LineStyle::Thin),
            ((104.0, 34.0), (180.0, 34.0), LineStyle::Thin),
            ((155.0, 8.0), (155.0, 18.0), LineStyle::Thin),
            ((166.0, 8.0), (166.0, 18.0), LineStyle::Thin),
        ] {
            let (a, b) = (at(a.0, a.1), at(b.0, b.1));
            out.push((a, Kind::Line { pts: vec![DVec2::ZERO, b - a], style }));
        }
        // The places are those of the baselines.
        let mut text = |x: f64, y: f64, size: f64, text: String, align: f64, width: f64, spacing: f64| {
            out.push((at(x, y + size / 2.0), Kind::Note { text, size, to: None, look: Look { align, width: width * k, spacing } }));
        };
        for (x, y, t) in [(53.0, 45.2, "DRAWN"), (53.0, 37.2, "CHECKED"), (53.0, 29.2, "APPROVED"), (53.0, 21.2, "DATE"), (53.0, 13.2, "MATERIAL"), (53.0, 5.2, "FINISH"), (105.0, 31.0, "TITLE"), (105.0, 15.2, "DWG NO."), (156.0, 15.2, "SIZE"), (167.0, 15.2, "REV")] {
            // (Narrow cells: a longer word of another language gets smaller.)
            let width = if matches!(t, "SIZE" | "REV") { 9.2 } else { 0.0 };
            text(x, y, 1.5, t.into(), 0.0, width, 0.0);
        }
        for (x, y, size, align, width, name) in [
            (54.0, 41.5, 2.2, 0.0, 49.0, "DrawnBy"),
            (54.0, 33.5, 2.2, 0.0, 49.0, "CheckedBy"),
            (54.0, 25.5, 2.2, 0.0, 49.0, "ApprovedBy"),
            (54.0, 17.5, 2.2, 0.0, 49.0, "Date"),
            (54.0, 9.5, 2.2, 0.0, 49.0, "Material"),
            (54.0, 1.5, 2.2, 0.0, 49.0, "Finish"),
            (142.0, 38.5, 5.0, 0.5, 70.0, "Company"),
            (142.0, 23.0, 4.5, 0.5, 70.0, "Title"),
            (106.0, 10.0, 3.5, 0.0, 46.0, "Number"),
            (160.5, 10.0, 3.5, 0.5, 10.0, "SW-Sheet Format Size"),
            (173.0, 10.0, 3.5, 0.5, 12.0, "Revision"),
        ] {
            text(x, y, size, prop(name), align, width, 0.0);
        }
        text(1.5, 44.0, 1.7, format!("{}\n{}", prop("Notes"), prop("Tolerances")), 0.0, 49.5, 4.2 / 1.7);
        text(105.0, 2.5, 2.0, format!("SCALE {}", prop("SW-Sheet Scale")), 0.0, 22.0, 0.0);
        text(128.0, 2.5, 2.0, format!("MASS {}", prop("SW-Mass")), 0.0, 29.0, 0.0);
        text(158.0, 2.5, 2.0, format!("SHEET {} OF {}", prop("SW-Current Sheet"), prop("SW-Total Sheets")), 0.0, 21.0, 0.0);
        out.push((at(109.0, h + 6.0), Kind::Projection));
        out
    }

    pub fn ratio(&self) -> f64 {
        self.scale.0 / self.scale.1.max(1e-9)
    }

    pub fn scale_of(&self, v: &View) -> f64 {
        v.scale.or_else(|| v.parent.and_then(|p| self.view(p)).map(|p| self.scale_of(p))).unwrap_or_else(|| self.ratio())
    }

    /// The view and all views made from it.
    pub fn family(&self, id: u32) -> Vec<u32> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.views.iter().filter(|v| v.parent == Some(out[i])).map(|v| v.id).collect::<Vec<_>>().into_iter().filter(|v| !out.contains(v)).collect::<Vec<_>>());
            i += 1;
        }
        out
    }

    pub fn remove_view(&mut self, id: u32) {
        let gone = self.family(id);
        self.views.retain(|v| !gone.contains(&v.id));
        self.items.retain(|i| i.view.is_none_or(|v| !gone.contains(&v)));
    }

    /// Bring derived views in line with their parents: their axes, and the
    /// line they are placed along.
    pub fn settle(&mut self) {
        for _ in 0..self.views.len() {
            let before = self.views.clone();
            for v in &mut self.views {
                let Some(p) = v.parent.and_then(|p| before.iter().find(|x| x.id == p)) else { continue };
                match &v.kind {
                    ViewKind::Projected { dir } | ViewKind::Auxiliary { dir } | ViewKind::Section { dir, .. } => {
                        let dir = *dir;
                        (v.right, v.up) = turned(p.right, p.up, dir, self.third_angle);
                        if !v.free {
                            v.pos = p.pos + dir * (v.pos - p.pos).dot(dir);
                        }
                    }
                    ViewKind::Detail { .. } => (v.right, v.up) = (p.right, p.up),
                    ViewKind::Model => {}
                }
            }
            if before == self.views {
                break;
            }
        }
    }

    /// The cutting line of a section view.
    pub fn cutting_line(kind: &ViewKind) -> Vec<DVec2> {
        match kind {
            ViewKind::Section { a, b, path, .. } => if path.len() > 2 { path.clone() } else { vec![*a, *b] },
            _ => vec![],
        }
    }

    /// The next letter for a section, detail or datum.
    pub fn next_letter(&self) -> String {
        let used: Vec<&str> = self
            .views
            .iter()
            .filter_map(|v| match &v.kind {
                ViewKind::Section { label, .. } | ViewKind::Detail { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        ('A'..='Z').filter(|c| !"IOQ".contains(*c)).map(|c| c.to_string()).find(|c| !used.contains(&c.as_str())).unwrap_or_else(|| "Z".into())
    }

    pub fn next_datum(&self) -> String {
        let used: Vec<&str> = self.items.iter().filter_map(|i| if let Kind::Datum { letter, .. } = &i.kind { Some(letter.as_str()) } else { None }).collect();
        ('A'..='Z').filter(|c| !"IOQ".contains(*c)).map(|c| c.to_string()).find(|c| !used.contains(&c.as_str())).unwrap_or_else(|| "Z".into())
    }
}

/// What a note can be linked to: as it is written, and as it is called.
pub const PROPS: [(&str, &str); 22] = [
    ("Company", "Company"),
    ("Title", "Title"),
    ("Number", "Dwg No."),
    ("Revision", "Revision"),
    ("DrawnBy", "Drawn"),
    ("CheckedBy", "Checked"),
    ("ApprovedBy", "Approved"),
    ("Date", "Date"),
    ("Material", "Material"),
    ("Finish", "Finish"),
    ("Notes", "Notes"),
    ("Tolerances", "Tolerances"),
    ("SW-Mass", "Mass"),
    ("SW-Sheet Scale", "Sheet Scale"),
    ("SW-Sheet Format Size", "Sheet Size"),
    ("SW-Sheet Name", "Sheet Name"),
    ("SW-Current Sheet", "Sheet Number"),
    ("SW-Total Sheets", "Number of Sheets"),
    ("SW-File Name", "File Name"),
    ("SW-Model Name", "Part or Assembly Name"),
    ("SW-Projection", "Type of Projection"),
    ("SW-Units", "Units"),
];

/// How a note is linked to a property.
pub fn prop(name: &str) -> String {
    format!("$PRPSHEET:\"{name}\"")
}

/// The text of a note with its properties (`$PRP:"..."`, `$PRPSHEET:"..."`)
/// replaced. A name without quotes runs over letters, digits, `_`, `-` and
/// `.` (`$PRP:PartNo`). Those that are not known stay as they were typed.
pub fn expand(text: &str, get: &dyn Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(n) = rest.find("$PRP") {
        out += &rest[..n];
        rest = &rest[n..];
        let found = ["$PRPSHEET:", "$PRP:"].iter().find_map(|p| rest.strip_prefix(p)).and_then(|t| {
            if let Some(q) = t.strip_prefix('"') {
                let end = q.find('"')?;
                Some((get(&q[..end])?, &q[end + 1..]))
            } else {
                let end = t.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))).unwrap_or(t.len());
                // A sentence may end right after the name.
                let name = t[..end].trim_end_matches('.');
                (!name.is_empty()).then_some(())?;
                Some((get(name)?, &t[name.len()..]))
            }
        });
        match found {
            Some((value, after)) => {
                out += &value;
                rest = after;
            }
            None => {
                out += "$PRP";
                rest = &rest[4..];
            }
        }
    }
    out + rest
}

/// The pictures some items show.
fn shown_in<'a>(items: impl Iterator<Item = &'a Item>) -> Vec<u32> {
    items.filter_map(|i| if let Kind::Picture { image, .. } = &i.kind { Some(*image) } else { None }).collect()
}

/// A title block from a file.
pub struct SheetFormat {
    pub paper: Paper,
    pub title: Title,
    pub items: Option<Vec<Item>>,
    pub pictures: Vec<Picture>,
}

/// The format of the sheet in front as a file. Without changes to the title
/// block it is what older versions wrote, and also without pictures.
pub fn format_to_json(d: &Drawing) -> String {
    let s = d.sheet();
    let used = shown_in(s.format.iter().flatten());
    let pictures: Vec<&Picture> = d.pictures.iter().filter(|p| used.contains(&p.id)).collect();
    match &s.format {
        Some(f) if !pictures.is_empty() => serde_json::to_string_pretty(&(s.paper, &s.title, f, pictures)),
        Some(f) => serde_json::to_string_pretty(&(s.paper, &s.title, f)),
        None => serde_json::to_string_pretty(&(s.paper, &s.title)),
    }
    .unwrap_or_default()
}

pub fn format_from_json(s: &str) -> Result<SheetFormat, String> {
    if let Ok((paper, title, f, pictures)) = serde_json::from_str::<(Paper, Title, Vec<Item>, Vec<Picture>)>(s) {
        return Ok(SheetFormat { paper, title, items: Some(f), pictures });
    }
    if let Ok((paper, title, f)) = serde_json::from_str::<(Paper, Title, Vec<Item>)>(s) {
        return Ok(SheetFormat { paper, title, items: Some(f), pictures: vec![] });
    }
    serde_json::from_str::<(Paper, Title)>(s).map(|(paper, title)| SheetFormat { paper, title, items: None, pictures: vec![] }).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Drawing {
    pub name: String,
    pub sheets: Vec<Sheet>,
    pub active: usize,
    pub next_id: u32,
    pub decimals: u32,
    /// Height of the letters, on paper.
    pub text: f64,
    /// The language of the words the program puts on the sheets ("fr-FR").
    /// Empty: English. What one types is not translated.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// Where the part was when the drawing was saved.
    #[serde(default)]
    pub part_path: Option<String>,
    /// Other models its views show.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelRef>,
    /// Those its sheets show, each once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<Picture>,
}

/// What a file holds: the drawing, and the part as it was last.
#[derive(Serialize, Deserialize)]
struct Saved {
    drawing: Drawing,
    part: Document,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assembly: Option<crate::assembly::Assembly>,
    /// A copy of each of [`Drawing::models`], in the same order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<Document>,
}

impl Drawing {
    pub fn new(name: &str) -> Drawing {
        Drawing { name: name.into(), sheets: vec![Sheet::new("Sheet1")], active: 0, next_id: 1, decimals: 2, text: 3.0, language: String::new(), part_path: None, models: vec![], pictures: vec![] }
    }

    pub fn sheet(&self) -> &Sheet {
        &self.sheets[self.active.min(self.sheets.len() - 1)]
    }

    pub fn sheet_mut(&mut self) -> &mut Sheet {
        let i = self.active.min(self.sheets.len() - 1);
        &mut self.sheets[i]
    }

    pub fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// The Section, Detail and Drawing View names count through all sheets.
    pub fn new_view(&mut self, kind: ViewKind, parent: Option<u32>, right: DVec3, up: DVec3, pos: DVec2) -> View {
        let id = self.new_id();
        let n = 1 + self.sheets.iter().map(|s| s.views.len()).sum::<usize>();
        let name = match &kind {
            ViewKind::Section { label, .. } => format!("Section View {label}-{label}"),
            ViewKind::Detail { label, .. } => format!("Detail View {label}"),
            _ => format!("Drawing View{n}"),
        };
        let style = parent.and_then(|p| self.sheet().view(p)).map_or(Display::HiddenRemoved, |p| p.style);
        // Views made from another show the same model.
        let model = parent.and_then(|p| self.sheet().view(p)).map_or(0, |p| p.model);
        View { id, name, kind, parent, right, up, pos, scale: None, style, tangent: Tangent::Font, crop: None, breaks: vec![], cutout: None, hatch: None, explode: 0.0, free: false, model, only: None, plan: false, labels: Default::default() }
    }

    pub fn to_json(&self, part: &Document) -> String {
        self.pack(part, None)
    }

    /// With a copy of what is drawn: a part, or else an assembly.
    pub fn pack(&self, part: &Document, assembly: Option<&crate::assembly::Assembly>) -> String {
        self.pack_all(part, assembly, vec![])
    }

    /// The same, with a copy of each of the other models (as
    /// [`Drawing::models`] lists them).
    pub fn pack_all(&self, part: &Document, assembly: Option<&crate::assembly::Assembly>, models: Vec<Document>) -> String {
        serde_json::to_string_pretty(&Saved { drawing: self.clone(), part: part.clone(), assembly: assembly.cloned(), models }).unwrap_or_default()
    }

    /// The models some view shows; the others are let go.
    pub fn used_models(&mut self) {
        let used: Vec<u32> = self.sheets.iter().flat_map(|s| s.views.iter().map(|v| v.model)).collect();
        self.models.retain(|m| used.contains(&m.id));
    }

    /// The pictures some sheet shows; the others are let go.
    pub fn used_pictures(&mut self) {
        let used = shown_in(self.sheets.iter().flat_map(|s| s.items.iter().chain(s.format.iter().flatten())));
        self.pictures.retain(|p| used.contains(&p.id));
    }

    /// A picture for the sheets: the one there is, if it is the same.
    pub fn add_picture(&mut self, name: &str, data: crate::import::Blob) -> u32 {
        if let Some(p) = self.pictures.iter().find(|p| p.data == data) {
            return p.id;
        }
        let id = self.new_id();
        self.pictures.push(Picture { id, name: name.into(), data });
        id
    }

    /// The format from a file on the sheet in front, on `paper` (None: the
    /// file's own). What the title block says of this one drawing (its
    /// title, number and so on) stays, unless `all` is wanted as it is in
    /// the file.
    pub fn take_format(&mut self, f: SheetFormat, paper: Option<Paper>, all: bool) {
        let images: Vec<(u32, u32)> = f.pictures.into_iter().map(|p| (p.id, self.add_picture(&p.name, p.data))).collect();
        let items = f.items.map(|list| {
            list.into_iter()
                .map(|mut i| {
                    if let Kind::Picture { image, .. } = &mut i.kind
                        && let Some(n) = images.iter().find(|n| n.0 == *image)
                    {
                        *image = n.1;
                    }
                    Item { id: self.new_id(), view: None, ..i }
                })
                .collect()
        });
        let s = self.sheet_mut();
        let mut t = f.title;
        if !all {
            let own = &s.title;
            (t.title, t.number, t.revision, t.date, t.material, t.finish) = (own.title.clone(), own.number.clone(), own.revision.clone(), own.date.clone(), own.material.clone(), own.finish.clone());
            for (new, old) in [(&mut t.company, &own.company), (&mut t.drawn, &own.drawn), (&mut t.checked, &own.checked), (&mut t.approved, &own.approved)] {
                if !old.is_empty() {
                    new.clone_from(old);
                }
            }
            t.shown = true;
        }
        (s.paper, s.title, s.format) = (f.paper, t, items);
        if let Some(p) = paper {
            s.refit(|s| s.paper = p);
        }
    }

    /// A number for a new model.
    pub fn next_model(&self, taken: impl Iterator<Item = u32>) -> u32 {
        self.models.iter().map(|m| m.id).chain(taken).max().unwrap_or(0) + 1
    }

    pub fn from_json(s: &str) -> Result<(Drawing, Document), String> {
        Drawing::unpack(s).map(|(d, part, _)| (d, part))
    }

    pub fn unpack(s: &str) -> Result<(Drawing, Document, Option<crate::assembly::Assembly>), String> {
        Drawing::unpack_all(s).map(|(d, part, a, _)| (d, part, a))
    }

    /// With the copies of the other models, by their number.
    pub fn unpack_all(s: &str) -> Result<(Drawing, Document, Option<crate::assembly::Assembly>, Vec<(u32, Document)>), String> {
        let mut f: Saved = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let models: Vec<(u32, Document)> = f.drawing.models.iter().zip(std::mem::take(&mut f.models)).filter_map(|(m, d)| Some((m.id, Document::from_json(&d.to_json()).ok()?))).collect();
        if f.drawing.sheets.is_empty() {
            f.drawing.sheets.push(Sheet::new("Sheet1"));
        }
        f.drawing.active = f.drawing.active.min(f.drawing.sheets.len() - 1);
        // Solves the sketches.
        let part = Document::from_json(&f.part.to_json())?;
        Ok((f.drawing, part, f.assembly, models))
    }
}

/// The usual scales, largest first.
/// Scales for a view that should fill its sheet, 1 to these: the usual ones
/// and some between.
pub const FILLING: [f64; 22] = [0.1, 0.2, 0.5, 1.0, 2.0, 2.5, 3.0, 4.0, 5.0, 7.5, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 75.0, 100.0, 150.0, 200.0, 500.0];

pub const SCALES: [(f64, f64); 19] = [(10.0, 1.0), (5.0, 1.0), (4.0, 1.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (1.0, 3.0), (1.0, 4.0), (1.0, 5.0), (1.0, 10.0), (1.0, 20.0), (1.0, 50.0), (1.0, 100.0), (1.0, 200.0), (1.0, 500.0), (1.0, 1000.0), (1.0, 2000.0), (1.0, 5000.0), (1.0, 10000.0)];

pub fn scale_text(s: f64) -> String {
    let tidy = |v: f64| {
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if s >= 1.0 { format!("{}:1", tidy(s)) } else { format!("1:{}", tidy(1.0 / s.max(1e-9))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: DVec3, b: DVec3) {
        assert!(a.distance(b) < 1e-9, "{a} {b}");
    }

    #[test]
    fn projected_axes() {
        // From the front view: the top view above, the right view to the right.
        let (r, u) = turned(DVec3::X, DVec3::Y, DVec2::Y, true);
        close(r, DVec3::X);
        close(u, -DVec3::Z);
        let (r, u) = turned(DVec3::X, DVec3::Y, DVec2::X, true);
        close(r, -DVec3::Z);
        close(u, DVec3::Y);
        close(r.cross(u), DVec3::X);
        // First angle: what lies to the right is seen from the left.
        let (r, u) = turned(DVec3::X, DVec3::Y, DVec2::X, false);
        close(r.cross(u), -DVec3::X);
    }

    #[test]
    fn break_alignment() {
        let mut d = Drawing::new("t");
        let front = d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, DVec2::new(100.0, 100.0));
        let section = |d: &mut Drawing, pos: DVec2| d.new_view(ViewKind::Section { a: DVec2::new(0.0, -50.0), b: DVec2::new(0.0, 50.0), dir: DVec2::X, label: "A".into(), path: vec![] }, Some(front.id), DVec3::X, DVec3::Y, pos);
        let lined = section(&mut d, DVec2::new(250.0, 30.0));
        let mut free = section(&mut d, DVec2::new(250.0, 30.0));
        free.free = true;
        let (l, f) = (lined.id, free.id);
        let s = d.sheet_mut();
        s.views.extend([front, lined, free]);
        s.settle();
        // In line with the front view, or where it was put; turned alike.
        assert_eq!(s.view(l).unwrap().pos, DVec2::new(250.0, 100.0));
        assert_eq!(s.view(f).unwrap().pos, DVec2::new(250.0, 30.0));
        assert_eq!(s.view(l).unwrap().right, s.view(f).unwrap().right);
        // Saved only when broken.
        assert!(!serde_json::to_string(s.view(l).unwrap()).unwrap().contains("free"));
        assert!(serde_json::to_string(s.view(f).unwrap()).unwrap().contains("\"free\":true"));
    }

    #[test]
    fn breaks_there_and_back() {
        let mut d = Drawing::new("t");
        let mut v = d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, DVec2::new(50.0, 40.0));
        v.breaks = vec![Break { upright: true, from: 20.0, to: 80.0 }, Break { upright: true, from: 100.0, to: 140.0 }];
        for x in [0.0, 19.0, 50.0, 90.0, 120.0, 160.0] {
            let q = DVec2::new(x, 7.0);
            let back = v.from_sheet(v.to_sheet(q, 0.5), 0.5);
            assert!(back.distance(q) < 1e-9, "{q} {back}");
        }
    }

    #[test]
    fn properties_in_notes() {
        let get = |n: &str| (n == "Title").then(|| "Lid $PRP".to_string());
        assert_eq!(expand("A $PRPSHEET:\"Title\" B $PRP:\"Title\"!", &get), "A Lid $PRP B Lid $PRP!");
        assert_eq!(expand("$PRP:\"Nothing\" $PRP:\"Title", &get), "$PRP:\"Nothing\" $PRP:\"Title");
        // Without quotes: the name ends at a space or other punctuation.
        assert_eq!(expand("By $PRP:Title. $PRP:Title,x $PRP:Nope $PRP:", &get), "By Lid $PRP. Lid $PRP,x $PRP:Nope $PRP:");
    }

    #[test]
    fn formats() {
        let mut d = Drawing::new("t");
        let old = format_from_json(&format_to_json(&d)).unwrap();
        assert!((old.paper, &old.title, old.items.is_none()) == (d.sheet().paper, &d.sheet().title, true));
        let s = d.sheet_mut();
        s.format = Some(s.standard_format().into_iter().enumerate().map(|(i, (pos, kind))| Item { part: None, id: i as u32 + 9, view: None, pos, kind }).collect());
        assert!(format_from_json(&format_to_json(&d)).unwrap().items == d.sheet().format);
        // With a logo, on another drawing that has pictures of its own.
        d.next_id = 100;
        let logo = d.add_picture("logo.png", crate::import::Blob::pack(b"logo"));
        assert_eq!(d.add_picture("again.png", crate::import::Blob::pack(b"logo")), logo);
        d.add_picture("unused.png", crate::import::Blob::pack(b"unused"));
        let at = d.sheet().paper.size() - DVec2::splat(40.0);
        d.sheet_mut().format.as_mut().unwrap().push(Item { part: None, id: 99, view: None, pos: at, kind: Kind::Picture { image: logo, size: DVec2::splat(20.0) } });
        (d.sheet_mut().title.company, d.sheet_mut().title.title) = ("ACME".into(), "PLATE".into());
        let file = format_from_json(&format_to_json(&d)).unwrap();
        assert_eq!(file.pictures.len(), 1);
        let mut other = Drawing::new("o");
        other.next_id = 300;
        other.add_picture("own.png", crate::import::Blob::pack(b"own"));
        other.sheet_mut().title.number = "7".into();
        other.take_format(file, Some(Paper::A2), false);
        let s = other.sheet();
        assert_eq!((s.paper, s.title.company.as_str(), s.title.title.as_str(), s.title.number.as_str()), (Paper::A2, "ACME", "", "7"));
        let i = s.format.iter().flatten().last().unwrap();
        let Kind::Picture { image, .. } = i.kind else { panic!() };
        assert_eq!(other.pictures.iter().find(|p| p.id == image).unwrap().name, "logo.png");
        // As far from its corner as before, but for the wider border.
        assert!((Paper::A2.size() - i.pos).distance(DVec2::splat(45.0)) < 1e-9, "{}", i.pos);
        assert!(s.format.iter().flatten().all(|i| i.id >= 300));
        other.used_pictures();
        assert_eq!(other.pictures.len(), 1);
        let s = d.sheet_mut();
        s.format.as_mut().unwrap().pop();
        // All of it is on the paper, also on other papers.
        for p in Paper::ALL {
            s.refit(|s| s.paper = p);
            assert!(s.format.iter().flatten().all(|i| i.pos.x > 0.0 && i.pos.y > 0.0 && i.pos.x < p.size().x && i.pos.y < p.size().y), "{p:?}");
        }
        s.refit(|s| s.paper = Paper::A4);
        for (i, (pos, _)) in s.format.clone().unwrap().iter().zip(s.standard_format()) {
            assert!(i.pos.distance(pos) < 1e-9);
        }
        s.refit(|s| s.title.margin = Some(5.0));
        assert!(s.format.as_ref().unwrap()[0].pos.distance(DVec2::new(117.0 - 5.0, 5.0)) < 1e-9, "{:?}", s.format.as_ref().unwrap()[0].pos);
        let (back, _) = Drawing::from_json(&d.to_json(&Document::new("p"))).unwrap();
        assert!(back == d);
    }

    #[test]
    fn other_models_are_kept_with_the_drawing() {
        let mut d = Drawing::new("t");
        let front = d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, DVec2::ZERO);
        let id = d.next_model(std::iter::empty());
        assert_eq!(id, 1);
        d.models.push(ModelRef { id, name: "Bracket".into(), path: None, part: Some(3) });
        let mut w = d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, DVec2::new(100.0, 0.0));
        w.model = id;
        let (wid, fid) = (w.id, front.id);
        d.sheet_mut().views.extend([front, w]);
        // A view made from it shows it too.
        let side = d.new_view(ViewKind::Projected { dir: DVec2::X }, Some(wid), DVec3::Z, DVec3::Y, DVec2::new(200.0, 0.0));
        assert_eq!(side.model, id);
        assert_eq!(d.new_view(ViewKind::Projected { dir: DVec2::X }, Some(fid), DVec3::Z, DVec3::Y, DVec2::ZERO).model, 0);
        let text = d.pack_all(&Document::new("p"), None, vec![Document::new("Bracket")]);
        let (back, _, _, models) = Drawing::unpack_all(&text).unwrap();
        assert_eq!(back, d);
        assert_eq!(models.len(), 1);
        assert_eq!((models[0].0, models[0].1.name.as_str()), (id, "Bracket"));
        // Older files have none; the own model is not written.
        assert!(!serde_json::to_string(d.sheet().view(fid).unwrap()).unwrap().contains("model"));
        // Unused ones go.
        d.sheet_mut().views.retain(|v| v.id == fid);
        d.used_models();
        assert!(d.models.is_empty());
    }

    #[test]
    fn saves_and_loads() {
        let mut d = Drawing::new("t");
        let v = d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, DVec2::ZERO);
        d.sheet_mut().views.push(v);
        let (back, part) = Drawing::from_json(&d.to_json(&Document::new("p"))).unwrap();
        assert_eq!(back, d);
        assert_eq!(part.name, "p");
        assert_eq!(scale_text(0.5), "1:2");
    }
}
