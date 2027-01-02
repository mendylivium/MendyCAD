//! Vector icons drawn with the egui painter (our own artwork, in the spirit
//! of a CAD toolbar: grey bodies, yellow highlights, blue sketch lines).

use bevy_egui::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Nothing: the picture is drawn by the caller.
    Blank,
    /// A body divided into triangles.
    Elements,
    /// A body in the colors of a result.
    Plot,
    Extrude,
    Cut,
    Revolve,
    RevolveCut,
    Fillet,
    Chamfer,
    Shell,
    Split,
    CopyBody,
    Hole,
    Mirror,
    LinearPattern,
    CircularPattern,
    Plane,
    Sketch,
    ExitSketch,
    SmartDim,
    Line,
    Centerline,
    Rect,
    CenterRect,
    Circle,
    Arc,
    Point,
    Trim,
    TangentArc,
    SkFillet,
    Offset,
    Convert,
    Text,
    Slot,
    Spline,
    Flip,
    Rect3,
    Rect3Center,
    Parallelogram,
    Polygon,
    Arc3,
    PerimeterCircle,
    MidLine,
    SlotArc,
    Extend,
    Move,
    Rotate,
    Scale,
    Helix,
    Spring,
    Force,
    Gravity,
    Sweep,
    SweepCut,
    Loft,
    LoftCut,
    Equation,
    Construction,
    Relations,
    MassProps,
    Check,
    Cross,
    Fit,
    PrevView,
    ViewCube,
    Display,
    /// The display styles.
    Style(crate::state::DisplayStyle),
    Perspective,
    /// A cube with one side lit: the standard views.
    CubeSide(Side),
    Isometric,
    Trimetric,
    NormalTo,
    /// The floor's grid.
    Grid,
    /// Languages.
    Globe,
    Keyboard,
    Eye,
    Appearance,
    RandomColors,
    Decal,
    Scene,
    Render,
    New,
    Open,
    Save,
    Undo,
    Redo,
    Rebuild,
    Origin,
    Part,
    Folder,
    Material,
    Ellipse,
    PartialEllipse,
    Parabola,
    Conic,
    JogLine,
    Combine,
    DeleteBody,
    Rib,
    Thread,
    Axis,
    User,
    Curve,
    Measure,
    Section,
    Check2,
    Draft,
    Perf,
    FillPattern,
    Wrap,
    Thicken,
    SheetBase,
    EdgeFlange,
    SketchedBend,
    MiterFlange,
    Jog,
    Form,
    LoftedBend,
    Flatten,
    Indent,
    SurfExtrude,
    SurfBoundary,
    SurfFill,
    SurfPlanar,
    SurfOffset,
    SurfRuled,
    SurfUntrim,
    SurfCut,
    Freeform,
    ReplaceFace,
    Knit,
    Flex,
    Deform,
    DeleteFace,
    MoveFace,
    Assembly,
    InsertPart,
    Mate,
    Explode,
    Motor,
    Play,
    PlayStart,
    Stop,
    Calculate,
    Film,
    Wizard,
    AutoKey,
    PlaceKey,
    Options,
    Drawing,
    Body,
    /// One face of a body: what an appearance goes on.
    PickFace,
    /// One edge and one corner of a body: what the Selection Filter lets through.
    PickEdge,
    PickVertex,
    /// The Selection Filter, and taking all of its filters off.
    Filter,
    FilterOff,
    /// A boss on a block: the faces a feature made.
    PickFeature,
    Config,
    Table,
    Props,
    CoordSys,
    SplitLine,
    RefPoint,
    ConnectPoint,
    Member,
    TrimMember,
    Gusset,
    Dome,
    TabSlot,
    SweptFlange,
    ClosedCorner,
    SheetGusset,
    Unfold,
    Segment,
    Fold,
    ConvertSheet,
    EndCap,
    Sketch3d,
    Boss,
    SnapHook,
    Vent,
    Lip,
    Zebra,
    Curvature,
    Printer,
    Filament,
    Bed,
    /// Another icon with a small sign at its lower right, so that two
    /// commands that would look alike can be told apart (Printer with a
    /// cog is Printer Settings, with an arrow it is Send to Printer).
    Badged(&'static Icon, Badge),
}

/// The sides of a cube seen from its upper right corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

/// The small sign of a badged icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// Settings, options.
    Cog,
    /// Sends something away.
    Send,
    /// The surface version of a solid feature.
    Surface,
    /// The sketch version of a feature.
    Sketch,
    /// Looks at the model: analyses and checks.
    Search,
    /// Done for you.
    Auto,
    Plus,
    Minus,
    Eye,
    /// Repairs.
    Wrench,
    /// Repeats.
    Pattern,
    /// Halfway between two.
    Mid,
    /// Carried onto faces.
    Down,
    /// A component of an assembly.
    Part,
    /// A letter or two.
    Text(&'static str),
}

/// Draws `badge` over the lower right of an icon drawn in `rect`.
pub fn paint_badge(painter: &egui::Painter, rect: Rect, badge: Badge, enabled: bool) {
    let d = rect.width() * 0.5;
    let b = Rect::from_min_size(pos2(rect.right() - d, rect.bottom() - d), vec2(d, d));
    let c = b.center();
    let k = d / 2.0;
    let grey = |col: Color32| if enabled { col } else { Color32::GRAY };
    let w = (d / 9.0).max(1.0);
    // A white disc keeps the sign apart from the icon behind it.
    let disc = |fill: Color32| {
        painter.circle(c, k, grey(fill), Stroke::new((d / 14.0).max(0.8), Color32::WHITE));
    };
    let white = Stroke::new(w, Color32::WHITE);
    match badge {
        Badge::Cog => {
            // Eight teeth around a wheel, edged in white.
            let col = grey(Color32::from_rgb(96, 104, 118));
            let tooth = |i: usize| -> Vec<Pos2> {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                let (u, v) = (vec2(a.cos(), a.sin()), vec2(-a.sin(), a.cos()));
                let (h, r0, r1) = (k * 0.2, k * 0.5, k * 0.98);
                vec![c + u * r0 - v * h, c + u * r1 - v * h, c + u * r1 + v * h, c + u * r0 + v * h]
            };
            let edge = Stroke::new((d / 12.0).max(1.0), Color32::WHITE);
            for i in 0..8 {
                painter.add(Shape::convex_polygon(tooth(i), col, edge));
            }
            painter.circle(c, k * 0.7, col, edge);
            for i in 0..8 {
                painter.add(Shape::convex_polygon(tooth(i), col, Stroke::NONE));
            }
            painter.circle_filled(c, k * 0.7 - edge.width, col);
            painter.circle_filled(c, k * 0.28, Color32::WHITE);
        }
        Badge::Send => {
            disc(GREEN);
            painter.line_segment([c + vec2(-k * 0.5, 0.0), c + vec2(k * 0.45, 0.0)], white);
            painter.add(Shape::line(vec![c + vec2(0.05, -k * 0.45), c + vec2(k * 0.5, 0.0), c + vec2(0.05, k * 0.45)], white));
        }
        Badge::Surface => {
            // A thin curved sheet.
            let pts: Vec<Pos2> = (0..=10).map(|i| { let t = i as f32 / 10.0; c + vec2(-k * 0.95 + 1.9 * k * t, k * 0.45 - (t * std::f32::consts::PI).sin() * k * 0.75) }).collect();
            painter.add(Shape::line(pts.clone(), Stroke::new(k * 0.75, Color32::WHITE)));
            painter.add(Shape::line(pts.clone(), Stroke::new(k * 0.5, grey(Color32::from_rgb(20, 110, 170)))));
            painter.add(Shape::line(pts, Stroke::new(k * 0.28, grey(Color32::from_rgb(130, 210, 240)))));
        }
        Badge::Sketch => {
            // A pencil.
            let dir = vec2(1.0, -1.0).normalized();
            let n = vec2(-dir.y, dir.x) * k * 0.3;
            let tip = c + vec2(-k * 0.8, k * 0.8);
            let back = tip + dir * k * 1.9;
            let lead = tip + dir * k * 0.55;
            painter.add(Shape::convex_polygon(vec![lead + n, back + n, back - n, lead - n], grey(YELLOW), Stroke::new(w * 0.7, grey(INK))));
            painter.add(Shape::convex_polygon(vec![tip, lead + n, lead - n], grey(Color32::from_rgb(240, 210, 170)), Stroke::new(w * 0.7, grey(INK))));
            painter.line_segment([tip + vec2(-k * 0.1, 0.0), tip + vec2(k * 0.9, 0.0)], Stroke::new(w, grey(BLUE)));
        }
        Badge::Search => {
            let o = c + vec2(-k * 0.2, -k * 0.2);
            painter.line_segment([o + vec2(k * 0.4, k * 0.4), c + vec2(k * 0.95, k * 0.95)], Stroke::new(w * 2.2, grey(INK)));
            painter.circle(o, k * 0.62, Color32::from_rgb(220, 238, 252), Stroke::new(w * 1.4, grey(INK)));
        }
        Badge::Auto => {
            disc(Color32::from_rgb(240, 170, 20));
            painter.add(Shape::line(vec![c + vec2(k * 0.2, -k * 0.65), c + vec2(-k * 0.3, k * 0.08), c + vec2(k * 0.25, k * 0.0), c + vec2(-k * 0.2, k * 0.65)], white));
        }
        Badge::Plus | Badge::Minus => {
            disc(if badge == Badge::Plus { GREEN } else { RED });
            painter.line_segment([c - vec2(k * 0.55, 0.0), c + vec2(k * 0.55, 0.0)], Stroke::new(w * 1.4, Color32::WHITE));
            if badge == Badge::Plus {
                painter.line_segment([c - vec2(0.0, k * 0.55), c + vec2(0.0, k * 0.55)], Stroke::new(w * 1.4, Color32::WHITE));
            }
        }
        Badge::Eye => {
            disc(Color32::WHITE);
            let lid: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0 * std::f32::consts::TAU;
                    c + vec2(t.cos() * k * 0.85, t.sin() * k * 0.45)
                })
                .collect();
            painter.add(Shape::closed_line(lid, Stroke::new(w, grey(INK))));
            painter.circle_filled(c, k * 0.28, grey(BLUE));
        }
        Badge::Wrench => {
            let col = grey(Color32::from_rgb(96, 104, 118));
            let a = c + vec2(-k * 0.7, k * 0.7);
            let e = c + vec2(k * 0.35, -k * 0.35);
            painter.line_segment([a, e], Stroke::new(w * 3.0, Color32::WHITE));
            painter.line_segment([a, e], Stroke::new(w * 1.8, col));
            painter.circle(e, k * 0.45, col, Stroke::new(w * 0.6, Color32::WHITE));
            painter.circle_filled(e + vec2(k * 0.22, -k * 0.22), k * 0.24, Color32::WHITE);
        }
        Badge::Pattern => {
            disc(Color32::WHITE);
            for (x, y) in [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)] {
                painter.circle_filled(c + vec2(x * k, y * k), k * 0.22, grey(Color32::from_rgb(250, 150, 60)));
            }
        }
        Badge::Mid => {
            disc(Color32::WHITE);
            for y in [-0.5, 0.5] {
                painter.line_segment([c + vec2(-k * 0.7, y * k), c + vec2(k * 0.7, y * k)], Stroke::new(w, grey(INK)));
            }
            painter.line_segment([c + vec2(-k * 0.7, 0.0), c + vec2(k * 0.7, 0.0)], Stroke::new(w * 1.3, grey(BLUE)));
        }
        Badge::Down => {
            disc(BLUE);
            painter.line_segment([c + vec2(0.0, -k * 0.55), c + vec2(0.0, k * 0.4)], white);
            painter.add(Shape::line(vec![c + vec2(-k * 0.42, k * 0.02), c + vec2(0.0, k * 0.5), c + vec2(k * 0.42, k * 0.02)], white));
        }
        Badge::Part => {
            painter.circle_filled(c, k, Color32::WHITE);
            cube(painter, b, (0.5, 0.55), 0.38, AZURE, Stroke::new(w * 0.8, grey(INK)));
        }
        Badge::Text(t) => {
            disc(BLUE);
            painter.text(c, egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(k * 1.5), Color32::WHITE);
        }
    }
}

const INK: Color32 = Color32::from_rgb(40, 44, 52);
const BODY: Color32 = Color32::from_rgb(196, 200, 208);
const BODY_DARK: Color32 = Color32::from_rgb(150, 156, 166);
const YELLOW: Color32 = Color32::from_rgb(250, 200, 40);
const BLUE: Color32 = Color32::from_rgb(30, 90, 220);
const RED: Color32 = Color32::from_rgb(210, 40, 40);
const GREEN: Color32 = Color32::from_rgb(40, 160, 60);

fn p(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + r.width() * x, r.top() + r.height() * y)
}

fn poly(painter: &egui::Painter, r: Rect, pts: &[(f32, f32)], fill: Color32, stroke: Stroke) {
    let v: Vec<Pos2> = pts.iter().map(|(x, y)| p(r, *x, *y)).collect();
    painter.add(Shape::convex_polygon(v, fill, stroke));
}

fn line(painter: &egui::Painter, r: Rect, a: (f32, f32), b: (f32, f32), s: Stroke) {
    painter.line_segment([p(r, a.0, a.1), p(r, b.0, b.1)], s);
}

fn arrow(painter: &egui::Painter, r: Rect, from: (f32, f32), to: (f32, f32), c: Color32, w: f32) {
    let a = p(r, from.0, from.1);
    let b = p(r, to.0, to.1);
    painter.line_segment([a, b], Stroke::new(w, c));
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x);
    let s = r.width() * 0.12;
    painter.add(Shape::convex_polygon(vec![b + d * s * 0.3, b - d * s + n * s * 0.6, b - d * s - n * s * 0.6], c, Stroke::NONE));
}

/// A little isometric block.
/// Top, left and right of a cube.
type Faces = [Color32; 3];
const GOLD: Faces = [Color32::from_rgb(255, 222, 120), Color32::from_rgb(245, 188, 52), Color32::from_rgb(206, 146, 24)];
const AZURE: Faces = [Color32::from_rgb(160, 200, 255), Color32::from_rgb(86, 148, 240), Color32::from_rgb(38, 98, 200)];
const STEEL: Faces = [Color32::from_rgb(226, 230, 237), Color32::from_rgb(188, 195, 207), Color32::from_rgb(142, 151, 167)];

/// A cube seen from a corner.
fn cube(painter: &egui::Painter, r: Rect, (x, y): (f32, f32), s: f32, faces: Faces, edge: Stroke) {
    let (w, h) = (s * 0.88, s * 0.5);
    let edge = Stroke::new(edge.width * 0.9, edge.color.gamma_multiply(0.85));
    poly(painter, r, &[(x, y - s), (x + w, y - h), (x, y), (x - w, y - h)], faces[0], edge);
    poly(painter, r, &[(x - w, y - h), (x, y), (x, y + s), (x - w, y + h)], faces[1], edge);
    poly(painter, r, &[(x, y), (x + w, y - h), (x + w, y + h), (x, y + s)], faces[2], edge);
}

fn block(painter: &egui::Painter, r: Rect, x0: f32, y0: f32, w: f32, h: f32, d: f32, top: Color32, front: Color32) {
    let s = Stroke::new(1.0, INK);
    // front face
    poly(painter, r, &[(x0, y0 + d), (x0 + w, y0 + d), (x0 + w, y0 + d + h), (x0, y0 + d + h)], front, s);
    // top face
    poly(painter, r, &[(x0, y0 + d), (x0 + d, y0), (x0 + w + d, y0), (x0 + w, y0 + d)], top, s);
    // side face
    poly(painter, r, &[(x0 + w, y0 + d), (x0 + w + d, y0), (x0 + w + d, y0 + h), (x0 + w, y0 + d + h)], BODY_DARK, s);
}

/// The same cube with its edges only; those behind as `behind` says.
fn cube_lines(painter: &egui::Painter, r: Rect, (x, y): (f32, f32), s: f32, edge: Stroke, behind: Option<(Stroke, bool)>) {
    let (w, h) = (s * 0.88, s * 0.5);
    let round = [(x, y - s), (x + w, y - h), (x + w, y + h), (x, y + s), (x - w, y + h), (x - w, y - h)];
    if let Some((st, dashed)) = behind {
        for to in [round[0], round[2], round[4]] {
            if dashed {
                painter.extend(Shape::dashed_line(&[p(r, x, y), p(r, to.0, to.1)], st, r.width() * 0.12, r.width() * 0.09));
            } else {
                line(painter, r, (x, y), to, st);
            }
        }
    }
    for i in 0..6 {
        line(painter, r, round[i], round[(i + 1) % 6], edge);
    }
    for to in [round[1], round[3], round[5]] {
        line(painter, r, (x, y), to, edge);
    }
}

pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, enabled: bool) {
    let r = rect.shrink(rect.width() * 0.08);
    let ink = Stroke::new((r.width() / 18.0).max(1.0), if enabled { INK } else { Color32::GRAY });
    let blue = Stroke::new((r.width() / 14.0).max(1.2), if enabled { BLUE } else { Color32::GRAY });
    match icon {
        Icon::Badged(base, badge) => {
            paint(painter, rect, *base, enabled);
            paint_badge(painter, rect, badge, enabled);
        }
        Icon::Extrude => {
            block(painter, r, 0.1, 0.35, 0.55, 0.4, 0.22, YELLOW, BODY);
            arrow(painter, r, (0.48, 0.42), (0.48, 0.02), INK, r.width() / 16.0);
        }
        Icon::Cut => {
            block(painter, r, 0.08, 0.3, 0.62, 0.45, 0.22, BODY, BODY);
            poly(painter, r, &[(0.3, 0.42), (0.38, 0.36), (0.58, 0.36), (0.5, 0.42)], Color32::from_rgb(120, 60, 40), Stroke::new(1.0, INK));
            arrow(painter, r, (0.44, 0.02), (0.44, 0.38), RED, r.width() / 16.0);
        }
        Icon::Revolve | Icon::RevolveCut => {
            let c = if icon == Icon::Revolve { YELLOW } else { BODY };
            poly(painter, r, &[(0.3, 0.2), (0.7, 0.2), (0.78, 0.8), (0.22, 0.8)], c, Stroke::new(1.0, INK));
            painter.add(Shape::ellipse_stroke(p(r, 0.5, 0.2), vec2(r.width() * 0.2, r.height() * 0.07), Stroke::new(1.0, INK)));
            line(painter, r, (0.5, 0.05), (0.5, 0.95), Stroke::new(1.0, if icon == Icon::Revolve { INK } else { RED }));
            arrow(painter, r, (0.15, 0.55), (0.3, 0.62), if icon == Icon::Revolve { INK } else { RED }, r.width() / 18.0);
        }
        Icon::Fillet => {
            block(painter, r, 0.1, 0.3, 0.55, 0.45, 0.2, BODY, BODY);
            painter.add(Shape::circle_stroke(p(r, 0.62, 0.52), r.width() * 0.13, Stroke::new(2.0, YELLOW)));
            painter.add(Shape::circle_stroke(p(r, 0.62, 0.52), r.width() * 0.13, Stroke::new(1.0, INK)));
        }
        Icon::Chamfer => {
            poly(painter, r, &[(0.1, 0.3), (0.55, 0.3), (0.8, 0.55), (0.8, 0.85), (0.1, 0.85)], BODY, Stroke::new(1.0, INK));
            line(painter, r, (0.55, 0.3), (0.8, 0.55), Stroke::new(3.0, YELLOW));
        }
        Icon::CopyBody => {
            block(painter, r, 0.0, 0.4, 0.36, 0.34, 0.16, BODY, BODY);
            block(painter, r, 0.48, 0.14, 0.34, 0.34, 0.16, YELLOW, BODY);
            arrow(painter, r, (0.3, 0.92), (0.8, 0.72), BLUE, r.width() / 16.0);
        }
        Icon::Rect3 | Icon::Rect3Center | Icon::Parallelogram => {
            let q = if icon == Icon::Parallelogram { [(0.05, 0.8), (0.65, 0.8), (0.95, 0.25), (0.35, 0.25)] } else { [(0.1, 0.6), (0.6, 0.9), (0.9, 0.4), (0.4, 0.1)] };
            let mut pts: Vec<Pos2> = q.iter().map(|(x, y)| p(r, *x, *y)).collect();
            pts.push(pts[0]);
            for c in &pts[..3] {
                painter.circle_filled(*c, r.width() * 0.05, INK);
            }
            if icon == Icon::Rect3Center {
                painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.06, RED);
            }
            painter.add(Shape::line(pts, blue));
        }
        Icon::Polygon => {
            let pts: Vec<Pos2> = (0..=6).map(|i| { let a = i as f32 * std::f32::consts::TAU / 6.0; p(r, 0.5 + 0.42 * a.cos(), 0.5 + 0.42 * a.sin()) }).collect();
            painter.add(Shape::line(pts, blue));
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.05, INK);
        }
        Icon::Arc3 | Icon::PerimeterCircle => {
            let turn = if icon == Icon::Arc3 { std::f32::consts::PI } else { std::f32::consts::TAU };
            let at = |a: f32| p(r, 0.5 + 0.4 * a.cos(), if icon == Icon::Arc3 { 0.7 } else { 0.5 } - 0.4 * a.sin());
            painter.add(Shape::line((0..=24).map(|i| at(i as f32 * turn / 24.0)).collect(), blue));
            for k in [0.0, 0.5, 1.0] {
                painter.circle_filled(at(k * std::f32::consts::PI), r.width() * 0.06, INK);
            }
        }
        Icon::MidLine => {
            line(painter, r, (0.1, 0.85), (0.9, 0.15), blue);
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.09, RED);
        }
        Icon::SlotArc => {
            let ring = |rad: f32, rev: bool| -> Vec<Pos2> {
                (0..=12).map(|i| { let t = if rev { 12 - i } else { i } as f32 / 12.0; let a = std::f32::consts::PI * (0.15 + 0.7 * t); p(r, 0.5 + rad * a.cos(), 0.85 - rad * a.sin()) }).collect()
            };
            let mut pts = ring(0.68, false);
            pts.extend(ring(0.38, true));
            pts.push(pts[0]);
            painter.add(Shape::line(pts, blue));
        }
        Icon::Extend => {
            line(painter, r, (0.05, 0.5), (0.5, 0.5), blue);
            arrow(painter, r, (0.5, 0.5), (0.8, 0.5), RED, r.width() / 16.0);
            line(painter, r, (0.88, 0.1), (0.88, 0.9), ink);
        }
        Icon::Move => {
            for (a, b) in [((0.5, 0.5), (0.5, 0.08)), ((0.5, 0.5), (0.5, 0.92)), ((0.5, 0.5), (0.08, 0.5)), ((0.5, 0.5), (0.92, 0.5))] {
                arrow(painter, r, a, b, BLUE, r.width() / 16.0);
            }
        }
        Icon::Rotate => {
            let pts: Vec<Pos2> = (0..=20).map(|i| { let a = 0.3 + i as f32 * 4.8 / 20.0; p(r, 0.5 + 0.36 * a.cos(), 0.5 + 0.36 * a.sin()) }).collect();
            let n = pts.len();
            painter.add(Shape::convex_polygon(vec![pts[n - 1] + vec2(5.0, 0.0), pts[n - 1] + vec2(-3.0, -4.0), pts[n - 1] + vec2(-3.0, 4.0)], BLUE, Stroke::NONE));
            painter.add(Shape::line(pts, blue));
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.06, RED);
        }
        Icon::Ellipse => {
            painter.add(Shape::ellipse_stroke(p(r, 0.5, 0.5), vec2(r.width() * 0.42, r.height() * 0.25), blue));
        }
        Icon::PartialEllipse => {
            let pts: Vec<Pos2> = (0..=24).map(|i| { let a = -0.4 + i as f32 * 4.2 / 24.0; p(r, 0.5 + 0.42 * a.cos(), 0.5 - 0.27 * a.sin()) }).collect();
            for e in [pts[0], pts[24]] {
                painter.circle_filled(e, r.width() * 0.07, RED);
            }
            painter.add(Shape::line(pts, blue));
        }
        Icon::Parabola => {
            let pts: Vec<Pos2> = (0..=20).map(|i| { let x = -1.0 + i as f32 / 10.0; p(r, 0.5 + 0.38 * x, 0.88 - 0.76 * x * x) }).collect();
            painter.add(Shape::line(pts, blue));
            painter.circle_filled(p(r, 0.5, 0.6), r.width() * 0.07, RED);
        }
        Icon::Conic => {
            painter.add(Shape::line(vec![p(r, 0.1, 0.88), p(r, 0.5, 0.08), p(r, 0.9, 0.88)], Stroke::new(1.0, Color32::from_gray(150))));
            let pts: Vec<Pos2> = (0..=20).map(|i| { let u = i as f32 / 20.0; let (a, b, c) = ((1.0 - u) * (1.0 - u), 3.0 * u * (1.0 - u), u * u); let w = a + b + c; p(r, (0.1 * a + 0.5 * b + 0.9 * c) / w, (0.88 * a + 0.08 * b + 0.88 * c) / w) }).collect();
            painter.add(Shape::line(pts, blue));
        }
        Icon::JogLine => {
            painter.add(Shape::line(vec![p(r, 0.05, 0.72), p(r, 0.32, 0.72), p(r, 0.32, 0.28), p(r, 0.68, 0.28), p(r, 0.68, 0.72), p(r, 0.95, 0.72)], blue));
        }
        Icon::Combine => {
            painter.add(Shape::circle_filled(p(r, 0.36, 0.5), r.width() * 0.28, BODY));
            painter.add(Shape::circle_filled(p(r, 0.64, 0.5), r.width() * 0.28, YELLOW));
            painter.add(Shape::circle_stroke(p(r, 0.36, 0.5), r.width() * 0.28, ink));
            painter.add(Shape::circle_stroke(p(r, 0.64, 0.5), r.width() * 0.28, ink));
        }
        Icon::FillPattern => {
            poly(painter, r, &[(0.05, 0.1), (0.95, 0.1), (0.95, 0.9), (0.05, 0.9)], BODY, ink);
            for j in 0..3 {
                for i in 0..3 {
                    let x = 0.2 + i as f32 * 0.25 + if j == 1 { 0.12 } else { 0.0 };
                    painter.circle(p(r, x, 0.26 + j as f32 * 0.24), r.width() * 0.07, YELLOW, ink);
                }
            }
        }
        Icon::Indent => {
            poly(painter, r, &[(0.04, 0.4), (0.26, 0.4), (0.26, 0.78), (0.74, 0.78), (0.74, 0.4), (0.96, 0.4), (0.96, 0.54), (0.88, 0.54), (0.88, 0.94), (0.12, 0.94), (0.12, 0.54), (0.04, 0.54)], BODY, ink);
            poly(painter, r, &[(0.34, 0.06), (0.66, 0.06), (0.66, 0.7), (0.34, 0.7)], YELLOW, ink);
        }
        Icon::Thicken => {
            poly(painter, r, &[(0.06, 0.66), (0.5, 0.82), (0.94, 0.58), (0.94, 0.4), (0.5, 0.62), (0.06, 0.46)], YELLOW, ink);
            arrow(painter, r, (0.5, 0.5), (0.5, 0.08), GREEN, 2.0);
        }
        Icon::SheetBase => {
            poly(painter, r, &[(0.04, 0.62), (0.5, 0.36), (0.96, 0.62), (0.5, 0.88)], BODY, ink);
            poly(painter, r, &[(0.04, 0.62), (0.5, 0.88), (0.96, 0.62), (0.96, 0.7), (0.5, 0.96), (0.04, 0.7)], YELLOW, ink);
        }
        Icon::EdgeFlange => {
            poly(painter, r, &[(0.04, 0.7), (0.46, 0.5), (0.8, 0.68), (0.4, 0.92)], BODY, ink);
            poly(painter, r, &[(0.4, 0.92), (0.8, 0.68), (0.96, 0.6), (0.96, 0.14), (0.56, 0.38), (0.56, 0.8)], YELLOW, ink);
        }
        Icon::SketchedBend => {
            poly(painter, r, &[(0.04, 0.7), (0.3, 0.5), (0.72, 0.72), (0.44, 0.94)], BODY, ink);
            poly(painter, r, &[(0.3, 0.5), (0.4, 0.08), (0.84, 0.3), (0.72, 0.72)], YELLOW, ink);
            line(painter, r, (0.3, 0.5), (0.72, 0.72), Stroke::new(1.6, RED));
        }
        Icon::MiterFlange => {
            poly(painter, r, &[(0.2, 0.66), (0.5, 0.5), (0.8, 0.66), (0.5, 0.84)], BODY, ink);
            poly(painter, r, &[(0.2, 0.66), (0.5, 0.84), (0.5, 0.5), (0.04, 0.26)], YELLOW, ink);
            poly(painter, r, &[(0.8, 0.66), (0.5, 0.84), (0.5, 0.5), (0.96, 0.26)], YELLOW, ink);
        }
        Icon::Jog => {
            poly(painter, r, &[(0.04, 0.72), (0.48, 0.72), (0.48, 0.28), (0.96, 0.28), (0.96, 0.4), (0.6, 0.4), (0.6, 0.84), (0.04, 0.84)], YELLOW, ink);
            arrow(painter, r, (0.2, 0.62), (0.2, 0.2), GREEN, 2.0);
        }
        Icon::Form => {
            poly(painter, r, &[(0.04, 0.6), (0.5, 0.34), (0.96, 0.6), (0.5, 0.88)], BODY, ink);
            for d in [0.0, 0.18] {
                poly(painter, r, &[(0.24 + d, 0.58 + d * 0.5), (0.5 + d, 0.42 + d * 0.5), (0.52 + d, 0.3 + d * 0.5), (0.26 + d, 0.46 + d * 0.5)], YELLOW, ink);
            }
        }
        Icon::LoftedBend => {
            poly(painter, r, &[(0.34, 0.1), (0.66, 0.1), (0.96, 0.78), (0.6, 0.94), (0.04, 0.78)], YELLOW, ink);
            line(painter, r, (0.52, 0.1), (0.6, 0.94), Stroke::new(1.2, RED));
        }
        Icon::Flatten => {
            poly(painter, r, &[(0.3, 0.06), (0.7, 0.06), (0.7, 0.3), (0.94, 0.3), (0.94, 0.7), (0.7, 0.7), (0.7, 0.94), (0.3, 0.94), (0.3, 0.7), (0.06, 0.7), (0.06, 0.3), (0.3, 0.3)], YELLOW, ink);
            for (a, b) in [((0.3, 0.3), (0.7, 0.3)), ((0.7, 0.3), (0.7, 0.7)), ((0.7, 0.7), (0.3, 0.7)), ((0.3, 0.7), (0.3, 0.3))] {
                line(painter, r, a, b, Stroke::new(1.0, RED));
            }
        }
        Icon::Wrap => {
            painter.rect(Rect::from_min_max(p(r, 0.2, 0.08), p(r, 0.8, 0.92)), r.width() * 0.2, BODY, ink, StrokeKind::Middle);
            poly(painter, r, &[(0.2, 0.36), (0.5, 0.42), (0.8, 0.36), (0.8, 0.62), (0.5, 0.68), (0.2, 0.62)], YELLOW, ink);
        }
        Icon::SurfBoundary => {
            poly(painter, r, &[(0.06, 0.6), (0.3, 0.2), (0.94, 0.34), (0.72, 0.86)], YELLOW, ink);
            line(painter, r, (0.18, 0.4), (0.83, 0.6), Stroke::new(1.4, BLUE));
            line(painter, r, (0.6, 0.27), (0.4, 0.73), Stroke::new(1.4, RED));
        }
        Icon::SurfFill => {
            poly(painter, r, &[(0.04, 0.3), (0.5, 0.06), (0.96, 0.3), (0.96, 0.7), (0.5, 0.94), (0.04, 0.7)], BODY, ink);
            poly(painter, r, &[(0.22, 0.36), (0.5, 0.22), (0.78, 0.36), (0.78, 0.62), (0.5, 0.76), (0.22, 0.62)], YELLOW, Stroke::new(1.6, BLUE));
        }
        Icon::SurfPlanar => {
            poly(painter, r, &[(0.04, 0.56), (0.5, 0.3), (0.96, 0.56), (0.5, 0.82)], YELLOW, Stroke::new(1.6, BLUE));
        }
        Icon::SurfOffset => {
            poly(painter, r, &[(0.04, 0.7), (0.5, 0.5), (0.96, 0.7), (0.5, 0.94)], BODY, ink);
            poly(painter, r, &[(0.04, 0.32), (0.5, 0.1), (0.96, 0.32), (0.5, 0.54)], YELLOW, ink);
        }
        Icon::SurfRuled => {
            poly(painter, r, &[(0.04, 0.66), (0.5, 0.46), (0.96, 0.66), (0.5, 0.94)], BODY, ink);
            poly(painter, r, &[(0.04, 0.66), (0.04, 0.24), (0.5, 0.5), (0.5, 0.94)], YELLOW, ink);
            poly(painter, r, &[(0.96, 0.66), (0.96, 0.24), (0.5, 0.5), (0.5, 0.94)], YELLOW, ink);
        }
        Icon::SurfUntrim => {
            poly(painter, r, &[(0.06, 0.3), (0.6, 0.1), (0.94, 0.66), (0.4, 0.92)], YELLOW, ink);
            painter.circle(p(r, 0.5, 0.5), r.width() * 0.16, BODY, Stroke::new(1.4, BLUE));
        }
        Icon::Freeform => {
            poly(painter, r, &[(0.04, 0.66), (0.3, 0.44), (0.42, 0.2), (0.58, 0.2), (0.7, 0.44), (0.96, 0.66), (0.5, 0.9)], YELLOW, ink);
            arrow(painter, r, (0.5, 0.5), (0.5, 0.04), GREEN, 2.0);
        }
        Icon::SurfCut => {
            block(painter, r, 0.1, 0.3, 0.6, 0.6, 0.2, BODY, BODY);
            poly(painter, r, &[(0.02, 0.62), (0.4, 0.4), (0.98, 0.36), (0.62, 0.62)], YELLOW, ink);
        }
        Icon::ReplaceFace => {
            block(painter, r, 0.1, 0.42, 0.6, 0.5, 0.2, BODY, BODY);
            poly(painter, r, &[(0.1, 0.36), (0.36, 0.1), (0.94, 0.16), (0.7, 0.4)], YELLOW, ink);
        }
        Icon::Knit => {
            poly(painter, r, &[(0.04, 0.4), (0.48, 0.2), (0.48, 0.74), (0.04, 0.9)], YELLOW, ink);
            poly(painter, r, &[(0.52, 0.2), (0.96, 0.4), (0.96, 0.9), (0.52, 0.74)], AZURE[1], ink);
            for y in [0.32, 0.46, 0.6] {
                line(painter, r, (0.4, y), (0.6, y + 0.04), Stroke::new(1.5, RED));
            }
        }
        Icon::Flex => {
            poly(painter, r, &[(0.06, 0.76), (0.22, 0.4), (0.5, 0.24), (0.78, 0.4), (0.94, 0.76), (0.72, 0.86), (0.6, 0.6), (0.5, 0.54), (0.4, 0.6), (0.28, 0.86)], YELLOW, ink);
            line(painter, r, (0.5, 0.04), (0.5, 0.2), Stroke::new(1.5, RED));
        }
        Icon::Deform => {
            // A slab pushed up at a point.
            poly(painter, r, &[(0.04, 0.62), (0.3, 0.6), (0.42, 0.4), (0.5, 0.34), (0.58, 0.4), (0.7, 0.6), (0.96, 0.62), (0.96, 0.84), (0.04, 0.84)], YELLOW, ink);
            arrow(painter, r, (0.5, 0.3), (0.5, 0.02), GREEN, 2.0);
            painter.circle(p(r, 0.5, 0.34), r.width() * 0.06, RED, Stroke::NONE);
        }
        Icon::SurfExtrude => {
            poly(painter, r, &[(0.08, 0.5), (0.5, 0.65), (0.5, 0.95), (0.08, 0.8)], YELLOW, ink);
            poly(painter, r, &[(0.5, 0.65), (0.92, 0.45), (0.92, 0.75), (0.5, 0.95)], YELLOW, ink);
            arrow(painter, r, (0.5, 0.55), (0.5, 0.1), GREEN, 2.0);
        }
        Icon::DeleteFace => {
            block(painter, r, 0.08, 0.15, 0.55, 0.5, 0.2, YELLOW, BODY);
            line(painter, r, (0.6, 0.6), (0.94, 0.94), Stroke::new(2.0, RED));
            line(painter, r, (0.94, 0.6), (0.6, 0.94), Stroke::new(2.0, RED));
        }
        Icon::MoveFace => {
            block(painter, r, 0.08, 0.42, 0.62, 0.42, 0.2, AZURE[0], BODY);
            arrow(painter, r, (0.5, 0.5), (0.5, 0.04), GREEN, 2.0);
        }
        Icon::Assembly => {
            cube(painter, r, (0.68, 0.32), 0.31, AZURE, ink);
            cube(painter, r, (0.32, 0.66), 0.33, GOLD, ink);
        }
        Icon::InsertPart => {
            block(painter, r, 0.04, 0.4, 0.42, 0.42, 0.18, YELLOW, BODY);
            line(painter, r, (0.8, 0.1), (0.8, 0.5), Stroke::new(2.4, GREEN));
            line(painter, r, (0.6, 0.3), (1.0, 0.3), Stroke::new(2.4, GREEN));
        }
        Icon::Mate => {
            // A paper clip
            let path = [(0.3, 0.72), (0.3, 0.3), (0.38, 0.18), (0.54, 0.18), (0.62, 0.3), (0.62, 0.8), (0.68, 0.9), (0.78, 0.9), (0.84, 0.8), (0.84, 0.26)];
            for w in path.windows(2) {
                line(painter, r, w[0], w[1], blue);
            }
            line(painter, r, (0.46, 0.34), (0.46, 0.74), blue);
        }
        Icon::Motor => {
            painter.circle(p(r, 0.46, 0.56), r.width() * 0.3, BODY, ink);
            painter.circle(p(r, 0.46, 0.56), r.width() * 0.1, YELLOW, ink);
            let at = |a: f32| p(r, 0.46 + 0.46 * a.cos(), 0.56 - 0.46 * a.sin());
            painter.add(Shape::line((0..=10).map(|k| at(0.1 + k as f32 * 0.17)).collect(), Stroke::new((r.width() / 12.0).max(1.5), RED)));
            poly(painter, r, &[(0.83, 0.62), (1.0, 0.44), (0.78, 0.42)], RED, Stroke::NONE);
        }
        Icon::Play | Icon::PlayStart => {
            let x = if icon == Icon::Play { 0.0 } else { 0.1 };
            poly(painter, r, &[(0.22 + x, 0.12), (0.86 + x * 0.7, 0.5), (0.22 + x, 0.88)], if enabled { GREEN } else { Color32::GRAY }, Stroke::NONE);
            if icon == Icon::PlayStart {
                poly(painter, r, &[(0.1, 0.12), (0.22, 0.12), (0.22, 0.88), (0.1, 0.88)], if enabled { GREEN } else { Color32::GRAY }, Stroke::NONE);
            }
        }
        Icon::Stop => {
            poly(painter, r, &[(0.2, 0.2), (0.8, 0.2), (0.8, 0.8), (0.2, 0.8)], if enabled { RED } else { Color32::GRAY }, Stroke::NONE);
        }
        Icon::Calculate => {
            poly(painter, r, &[(0.18, 0.04), (0.82, 0.04), (0.82, 0.96), (0.18, 0.96)], BODY, ink);
            poly(painter, r, &[(0.28, 0.14), (0.72, 0.14), (0.72, 0.34), (0.28, 0.34)], Color32::WHITE, ink);
            for k in 0..9 {
                painter.circle_filled(p(r, 0.32 + 0.18 * (k % 3) as f32, 0.5 + 0.16 * (k / 3) as f32), r.width() * 0.05, if k == 8 { RED } else { INK });
            }
        }
        Icon::Film => {
            poly(painter, r, &[(0.06, 0.16), (0.94, 0.16), (0.94, 0.84), (0.06, 0.84)], INK, Stroke::NONE);
            poly(painter, r, &[(0.22, 0.28), (0.78, 0.28), (0.78, 0.72), (0.22, 0.72)], AZURE[0], Stroke::NONE);
            for k in 0..3 {
                for x in [0.11, 0.83] {
                    let y = 0.24 + 0.2 * k as f32;
                    poly(painter, r, &[(x, y), (x + 0.07, y), (x + 0.07, y + 0.1), (x, y + 0.1)], Color32::WHITE, Stroke::NONE);
                }
            }
            poly(painter, r, &[(0.42, 0.36), (0.62, 0.5), (0.42, 0.64)], BLUE, Stroke::NONE);
        }
        Icon::Wizard => {
            line(painter, r, (0.1, 0.9), (0.6, 0.4), Stroke::new((r.width() / 8.0).max(2.0), INK));
            for (x, y, s) in [(0.72, 0.28, 0.2), (0.4, 0.16, 0.12), (0.88, 0.62, 0.12)] {
                poly(painter, r, &[(x, y - s), (x + s * 0.35, y), (x, y + s), (x - s * 0.35, y)], YELLOW, Stroke::new(0.7, INK));
            }
        }
        Icon::AutoKey | Icon::PlaceKey => {
            poly(painter, r, &[(0.42, 0.22), (0.72, 0.56), (0.42, 0.9), (0.12, 0.56)], if enabled { INK } else { Color32::GRAY }, Stroke::NONE);
            if icon == Icon::AutoKey {
                painter.circle_filled(p(r, 0.8, 0.2), r.width() * 0.16, RED);
            } else {
                line(painter, r, (0.78, 0.04), (0.78, 0.4), Stroke::new(2.0, GREEN));
                line(painter, r, (0.6, 0.22), (0.96, 0.22), Stroke::new(2.0, GREEN));
            }
        }
        Icon::Options => {
            for (y, x) in [(0.24, 0.66), (0.5, 0.34), (0.76, 0.58)] {
                line(painter, r, (0.08, y), (0.92, y), ink);
                painter.circle(p(r, x, y), r.width() * 0.1, if enabled { BLUE } else { Color32::GRAY }, ink);
            }
        }
        Icon::Explode => {
            block(painter, r, 0.04, 0.62, 0.34, 0.26, 0.12, YELLOW, BODY);
            block(painter, r, 0.5, 0.14, 0.34, 0.26, 0.12, BLUE, BODY);
            arrow(painter, r, (0.36, 0.58), (0.54, 0.44), INK, r.width() / 18.0);
        }
        Icon::DeleteBody => {
            block(painter, r, 0.1, 0.2, 0.5, 0.5, 0.2, BODY, BODY);
            line(painter, r, (0.55, 0.55), (0.92, 0.92), Stroke::new(2.0, RED));
            line(painter, r, (0.92, 0.55), (0.55, 0.92), Stroke::new(2.0, RED));
        }
        Icon::Rib => {
            poly(painter, r, &[(0.1, 0.1), (0.28, 0.1), (0.28, 0.9), (0.1, 0.9)], BODY, ink);
            poly(painter, r, &[(0.28, 0.72), (0.92, 0.72), (0.92, 0.9), (0.28, 0.9)], BODY, ink);
            poly(painter, r, &[(0.28, 0.25), (0.28, 0.72), (0.78, 0.72)], YELLOW, ink);
        }
        Icon::Thread => {
            painter.rect(Rect::from_min_max(p(r, 0.3, 0.08), p(r, 0.7, 0.92)), 1.0, BODY, ink, StrokeKind::Middle);
            for i in 0..5 {
                let y = 0.2 + i as f32 * 0.15;
                line(painter, r, (0.24, y + 0.06), (0.76, y - 0.04), Stroke::new(1.6, YELLOW));
            }
        }
        Icon::User => {
            painter.add(Shape::circle_filled(p(r, 0.5, 0.3), r.width() * 0.19, YELLOW));
            painter.add(Shape::circle_stroke(p(r, 0.5, 0.3), r.width() * 0.19, ink));
            poly(painter, r, &[(0.12, 0.92), (0.16, 0.72), (0.32, 0.58), (0.68, 0.58), (0.84, 0.72), (0.88, 0.92)], BLUE, ink);
        }
        Icon::Axis => {
            line(painter, r, (0.1, 0.9), (0.9, 0.1), blue);
            painter.add(Shape::circle_stroke(p(r, 0.5, 0.5), r.width() * 0.16, ink));
        }
        Icon::Curve => {
            let pts: Vec<Pos2> = (0..=20).map(|i| { let t = i as f32 / 20.0; p(r, 0.1 + 0.8 * t, 0.5 - 0.3 * (t * std::f32::consts::TAU).sin()) }).collect();
            painter.add(Shape::line(pts, blue));
            for x in [0.1, 0.5, 0.9] {
                painter.add(Shape::circle_filled(p(r, x, 0.5), r.width() * 0.07, RED));
            }
        }
        Icon::Measure => {
            poly(painter, r, &[(0.05, 0.65), (0.75, 0.15), (0.95, 0.38), (0.25, 0.88)], YELLOW, ink);
            for i in 0..4 {
                let t = 0.15 + i as f32 * 0.2;
                line(painter, r, (0.05 + 0.7 * t, 0.65 - 0.5 * t), (0.13 + 0.7 * t, 0.74 - 0.5 * t), ink);
            }
        }
        Icon::Section => {
            block(painter, r, 0.1, 0.25, 0.4, 0.5, 0.2, BODY, BODY_DARK);
            poly(painter, r, &[(0.5, 0.25), (0.7, 0.1), (0.7, 0.6), (0.5, 0.78)], RED, ink);
        }
        Icon::Check2 => {
            block(painter, r, 0.08, 0.2, 0.45, 0.45, 0.18, BODY, BODY);
            line(painter, r, (0.5, 0.7), (0.65, 0.88), Stroke::new(2.4, GREEN));
            line(painter, r, (0.65, 0.88), (0.95, 0.45), Stroke::new(2.4, GREEN));
        }
        Icon::Draft => {
            poly(painter, r, &[(0.3, 0.15), (0.5, 0.15), (0.5, 0.85), (0.12, 0.85)], GREEN, ink);
            poly(painter, r, &[(0.5, 0.15), (0.7, 0.15), (0.88, 0.85), (0.5, 0.85)], RED, ink);
        }
        Icon::Perf => {
            painter.add(Shape::circle_stroke(p(r, 0.5, 0.55), r.width() * 0.36, ink));
            line(painter, r, (0.5, 0.55), (0.72, 0.32), Stroke::new(2.0, RED));
            line(painter, r, (0.5, 0.05), (0.5, 0.16), ink);
        }
        Icon::Scale => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.5), p(r, 0.5, 0.9)), 0.0, ink, StrokeKind::Middle);
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.1), p(r, 0.9, 0.9)), 0.0, blue, StrokeKind::Middle);
            arrow(painter, r, (0.5, 0.5), (0.8, 0.2), RED, r.width() / 18.0);
        }
        Icon::Helix => {
            let pts: Vec<Pos2> = (0..=60).map(|i| { let t = i as f32 / 60.0; let a = t * 4.0 * std::f32::consts::TAU; p(r, 0.5 + 0.34 * a.cos(), 0.9 - 0.8 * t - 0.06 * a.sin()) }).collect();
            painter.add(Shape::line(pts, blue));
        }
        Icon::Spring => {
            // A coil between two plates.
            let plate = Stroke::new((r.width() / 10.0).max(1.5), ink.color);
            painter.line_segment([p(r, 0.12, 0.1), p(r, 0.88, 0.1)], plate);
            painter.line_segment([p(r, 0.12, 0.9), p(r, 0.88, 0.9)], plate);
            let pts: Vec<Pos2> = (0..=48).map(|i| { let t = i as f32 / 48.0; let a = t * 5.0 * std::f32::consts::TAU; p(r, 0.5 + 0.3 * a.cos(), 0.16 + 0.68 * t) }).collect();
            painter.add(Shape::line(pts, Stroke::new((r.width() / 12.0).max(1.4), Color32::from_rgb(70, 110, 170))));
        }
        Icon::Force => {
            block(painter, r, 0.06, 0.5, 0.5, 0.4, 0.16, BODY, BODY_DARK);
            arrow(painter, r, (0.94, 0.08), (0.5, 0.46), RED, r.width() / 9.0);
        }
        Icon::Gravity => {
            painter.add(Shape::circle_filled(p(r, 0.5, 0.26), r.width() * 0.19, Color32::from_rgb(70, 110, 170)));
            arrow(painter, r, (0.5, 0.45), (0.5, 0.84), GREEN, r.width() / 9.0);
            line(painter, r, (0.12, 0.93), (0.88, 0.93), Stroke::new((r.width() / 11.0).max(1.4), ink.color));
        }
        Icon::Sweep | Icon::SweepCut => {
            let c = if icon == Icon::Sweep { YELLOW } else { BODY };
            let pts: Vec<Pos2> = (0..=16).map(|i| { let t = i as f32 / 16.0; p(r, 0.15 + 0.7 * t, 0.8 - 0.55 * (t * t * (3.0 - 2.0 * t))) }).collect();
            painter.add(Shape::line(pts.clone(), Stroke::new(r.width() * 0.26, INK)));
            painter.add(Shape::line(pts.clone(), Stroke::new(r.width() * 0.22, c)));
            painter.add(Shape::line(pts, Stroke::new(1.2, if icon == Icon::Sweep { BLUE } else { RED })));
        }
        Icon::Loft | Icon::LoftCut => {
            let c = if icon == Icon::Loft { YELLOW } else { BODY };
            poly(painter, r, &[(0.1, 0.85), (0.9, 0.85), (0.68, 0.2), (0.32, 0.2)], c, Stroke::new(1.0, INK));
            let ring = Stroke::new(1.5, if icon == Icon::Loft { BLUE } else { RED });
            painter.add(Shape::ellipse_stroke(p(r, 0.5, 0.85), vec2(r.width() * 0.4, r.height() * 0.09), ring));
            painter.add(Shape::ellipse_stroke(p(r, 0.5, 0.2), vec2(r.width() * 0.18, r.height() * 0.05), ring));
        }
        Icon::Flip => crate::choice::paint_flip(painter, r, enabled),
        Icon::Slot => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.06, 0.3), p(r, 0.94, 0.7)), r.height() * 0.2, blue, StrokeKind::Middle);
            painter.circle_filled(p(r, 0.26, 0.5), r.width() * 0.04, INK);
            painter.circle_filled(p(r, 0.74, 0.5), r.width() * 0.04, INK);
        }
        Icon::Spline => {
            let pts: Vec<Pos2> = (0..=24).map(|i| { let t = i as f32 / 24.0; p(r, 0.08 + 0.84 * t, 0.5 - 0.32 * (t * std::f32::consts::TAU).sin()) }).collect();
            painter.add(Shape::line(pts, blue));
            for x in [0.08, 0.5, 0.92] {
                painter.circle_filled(p(r, x, 0.5), r.width() * 0.06, INK);
            }
        }
        Icon::Split => {
            block(painter, r, 0.02, 0.32, 0.28, 0.42, 0.16, YELLOW, BODY);
            block(painter, r, 0.52, 0.32, 0.28, 0.42, 0.16, BODY, BODY);
            painter.add(Shape::line(vec![p(r, 0.55, 0.05), p(r, 0.44, 0.35), p(r, 0.54, 0.6), p(r, 0.42, 0.95)], Stroke::new(1.5, RED)));
        }
        Icon::Shell => {
            block(painter, r, 0.1, 0.3, 0.55, 0.45, 0.22, BODY, BODY);
            poly(painter, r, &[(0.2, 0.47), (0.32, 0.37), (0.67, 0.37), (0.55, 0.47)], Color32::from_rgb(90, 96, 110), Stroke::new(1.0, INK));
        }
        Icon::Hole => {
            block(painter, r, 0.08, 0.35, 0.62, 0.35, 0.22, BODY, BODY);
            painter.add(Shape::ellipse_filled(p(r, 0.45, 0.46), vec2(r.width() * 0.16, r.height() * 0.06), Color32::from_rgb(70, 70, 80)));
            painter.add(Shape::ellipse_stroke(p(r, 0.45, 0.46), vec2(r.width() * 0.24, r.height() * 0.09), Stroke::new(1.0, INK)));
            arrow(painter, r, (0.45, 0.0), (0.45, 0.32), BLUE, r.width() / 16.0);
        }
        Icon::Mirror => {
            poly(painter, r, &[(0.05, 0.8), (0.42, 0.8), (0.42, 0.25)], YELLOW, Stroke::new(1.0, INK));
            poly(painter, r, &[(0.58, 0.8), (0.95, 0.8), (0.58, 0.25)], BODY, Stroke::new(1.0, INK));
            for i in 0..5 {
                let y = 0.1 + i as f32 * 0.18;
                line(painter, r, (0.5, y), (0.5, y + 0.1), Stroke::new(1.0, BLUE));
            }
        }
        Icon::LinearPattern => {
            for i in 0..3 {
                let x = 0.05 + i as f32 * 0.3;
                poly(painter, r, &[(x, 0.35), (x + 0.24, 0.35), (x + 0.24, 0.6), (x, 0.6)], if i == 0 { YELLOW } else { BODY }, Stroke::new(1.0, INK));
            }
            arrow(painter, r, (0.1, 0.8), (0.9, 0.8), INK, r.width() / 20.0);
        }
        Icon::CircularPattern => {
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::TAU / 6.0;
                let c = p(r, 0.5 + 0.33 * a.cos(), 0.5 + 0.33 * a.sin());
                painter.circle(c, r.width() * 0.1, if i == 0 { YELLOW } else { BODY }, Stroke::new(1.0, INK));
            }
            painter.circle_stroke(p(r, 0.5, 0.5), r.width() * 0.06, Stroke::new(1.0, INK));
        }
        Icon::Plane => {
            poly(painter, r, &[(0.05, 0.75), (0.3, 0.25), (0.95, 0.25), (0.7, 0.75)], Color32::from_rgba_unmultiplied(140, 180, 240, 200), Stroke::new(1.0, Color32::from_rgb(50, 80, 140)));
        }
        Icon::Sketch | Icon::ExitSketch => {
            poly(painter, r, &[(0.05, 0.85), (0.25, 0.45), (0.95, 0.45), (0.75, 0.85)], Color32::from_rgba_unmultiplied(220, 230, 245, 255), Stroke::new(1.0, Color32::from_rgb(90, 110, 150)));
            line(painter, r, (0.25, 0.75), (0.6, 0.55), blue);
            // pencil
            poly(painter, r, &[(0.55, 0.45), (0.85, 0.08), (0.95, 0.16), (0.65, 0.53)], YELLOW, Stroke::new(1.0, INK));
            poly(painter, r, &[(0.55, 0.45), (0.65, 0.53), (0.5, 0.58)], INK, Stroke::NONE);
            if icon == Icon::ExitSketch {
                arrow(painter, r, (0.05, 0.2), (0.4, 0.2), GREEN, r.width() / 12.0);
            }
        }
        Icon::SmartDim => {
            line(painter, r, (0.1, 0.25), (0.1, 0.75), ink);
            line(painter, r, (0.9, 0.25), (0.9, 0.75), ink);
            arrow(painter, r, (0.5, 0.6), (0.12, 0.6), INK, r.width() / 22.0);
            arrow(painter, r, (0.5, 0.6), (0.88, 0.6), INK, r.width() / 22.0);
            poly(painter, r, &[(0.5, 0.12), (0.62, 0.28), (0.5, 0.44), (0.38, 0.28)], BLUE, Stroke::NONE);
        }
        Icon::Line => {
            line(painter, r, (0.12, 0.85), (0.88, 0.15), blue);
            painter.circle_filled(p(r, 0.12, 0.85), r.width() * 0.06, INK);
            painter.circle_filled(p(r, 0.88, 0.15), r.width() * 0.06, INK);
        }
        Icon::Centerline => {
            for i in 0..4 {
                let t0 = i as f32 * 0.25;
                let t1 = t0 + 0.15;
                line(painter, r, (0.1 + 0.8 * t0, 0.85 - 0.7 * t0), (0.1 + 0.8 * t1, 0.85 - 0.7 * t1), blue);
            }
        }
        Icon::Rect => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.25), p(r, 0.9, 0.78)), 0.0, blue, StrokeKind::Middle);
            painter.circle_filled(p(r, 0.1, 0.78), r.width() * 0.06, INK);
            painter.circle_filled(p(r, 0.9, 0.25), r.width() * 0.06, INK);
        }
        Icon::CenterRect => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.25), p(r, 0.9, 0.78)), 0.0, blue, StrokeKind::Middle);
            painter.add(Shape::dashed_line(&[p(r, 0.1, 0.78), p(r, 0.9, 0.25)], Stroke::new(1.0, BLUE), 3.0, 2.0));
            painter.circle_filled(p(r, 0.5, 0.515), r.width() * 0.06, INK);
        }
        Icon::Circle => {
            painter.circle_stroke(p(r, 0.5, 0.5), r.width() * 0.38, blue);
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.05, INK);
        }
        Icon::Arc => {
            let pts: Vec<Pos2> = (0..=20).map(|i| {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 20.0);
                p(r, 0.5 + 0.4 * a.cos(), 0.7 + 0.4 * a.sin())
            }).collect();
            painter.add(Shape::line(pts, blue));
            painter.circle_filled(p(r, 0.5, 0.7), r.width() * 0.05, INK);
        }
        Icon::Point => {
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.12, BLUE);
        }
        Icon::Trim => {
            line(painter, r, (0.1, 0.5), (0.9, 0.5), blue);
            line(painter, r, (0.5, 0.1), (0.5, 0.9), Stroke::new(1.0, INK));
            painter.circle_stroke(p(r, 0.25, 0.25), r.width() * 0.1, Stroke::new(1.5, RED));
            painter.circle_stroke(p(r, 0.25, 0.75), r.width() * 0.1, Stroke::new(1.5, RED));
            line(painter, r, (0.32, 0.3), (0.75, 0.62), Stroke::new(1.5, RED));
            line(painter, r, (0.32, 0.7), (0.75, 0.38), Stroke::new(1.5, RED));
        }
        Icon::TangentArc | Icon::SkFillet => {
            // a line running smoothly into an arc (and, for the fillet, out again)
            let mut pts = vec![p(r, 0.1, 0.85), p(r, 0.45, 0.85)];
            if icon == Icon::SkFillet {
                pts = vec![p(r, 0.15, 0.9), p(r, 0.15, 0.55)];
                pts.extend((0..=8).map(|i| { let a = i as f32 / 8.0 * std::f32::consts::FRAC_PI_2; p(r, 0.55 - 0.4 * a.cos(), 0.55 - 0.4 * a.sin()) }));
                pts.push(p(r, 0.95, 0.15));
                painter.circle_filled(p(r, 0.15, 0.15), r.width() * 0.05, RED);
            } else {
                pts.extend((0..=8).map(|i| { let a = i as f32 / 8.0 * std::f32::consts::PI; p(r, 0.45 + 0.35 * a.sin(), 0.5 + 0.35 * a.cos()) }));
                painter.circle_filled(p(r, 0.45, 0.85), r.width() * 0.06, INK);
            }
            painter.add(Shape::line(pts, blue));
        }
        Icon::Text => {
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(r.height() * 0.95), if enabled { BLUE } else { Color32::GRAY });
        }
        Icon::Equation => {
            // a sigma
            painter.add(Shape::line(vec![p(r, 0.85, 0.25), p(r, 0.85, 0.12), p(r, 0.18, 0.12), p(r, 0.55, 0.5), p(r, 0.18, 0.88), p(r, 0.85, 0.88), p(r, 0.85, 0.75)], Stroke::new((r.width() / 10.0).max(1.5), RED)));
        }
        Icon::Offset => {
            painter.rect_stroke(Rect::from_min_max(p(r, 0.1, 0.15), p(r, 0.9, 0.85)), r.width() * 0.2, blue, StrokeKind::Middle);
            painter.rect_stroke(Rect::from_min_max(p(r, 0.28, 0.33), p(r, 0.72, 0.67)), r.width() * 0.08, Stroke::new(1.5, YELLOW), StrokeKind::Middle);
        }
        Icon::Convert => {
            block(painter, r, 0.1, 0.1, 0.55, 0.3, 0.2, BODY, BODY);
            poly(painter, r, &[(0.1, 0.95), (0.3, 0.75), (0.85, 0.75), (0.65, 0.95)], Color32::TRANSPARENT, blue);
        }
        Icon::Construction => {
            painter.add(Shape::dashed_line(&[p(r, 0.1, 0.8), p(r, 0.9, 0.2)], Stroke::new(1.5, BLUE), 4.0, 3.0));
            painter.circle_stroke(p(r, 0.5, 0.5), r.width() * 0.25, Stroke::new(1.0, Color32::GRAY));
        }
        Icon::Relations => {
            painter.rect_filled(Rect::from_min_max(p(r, 0.15, 0.15), p(r, 0.55, 0.55)), 2.0, Color32::from_rgb(70, 170, 70));
            line(painter, r, (0.22, 0.35), (0.48, 0.35), Stroke::new(2.0, Color32::WHITE));
            painter.rect_filled(Rect::from_min_max(p(r, 0.45, 0.45), p(r, 0.85, 0.85)), 2.0, Color32::from_rgb(70, 170, 70));
            line(painter, r, (0.65, 0.5), (0.65, 0.8), Stroke::new(2.0, Color32::WHITE));
        }
        Icon::MassProps => {
            line(painter, r, (0.5, 0.15), (0.5, 0.85), ink);
            line(painter, r, (0.15, 0.3), (0.85, 0.3), ink);
            poly(painter, r, &[(0.05, 0.6), (0.25, 0.3), (0.45, 0.6)], YELLOW, Stroke::new(1.0, INK));
            poly(painter, r, &[(0.55, 0.6), (0.75, 0.3), (0.95, 0.6)], YELLOW, Stroke::new(1.0, INK));
            line(painter, r, (0.3, 0.85), (0.7, 0.85), ink);
        }
        Icon::Check => {
            let s = Stroke::new(r.width() / 6.0, if enabled { GREEN } else { Color32::GRAY });
            painter.add(Shape::line(vec![p(r, 0.12, 0.55), p(r, 0.4, 0.82), p(r, 0.9, 0.2)], s));
        }
        Icon::Cross => {
            let s = Stroke::new(r.width() / 6.0, if enabled { RED } else { Color32::GRAY });
            line(painter, r, (0.18, 0.18), (0.82, 0.82), s);
            line(painter, r, (0.82, 0.18), (0.18, 0.82), s);
        }
        Icon::Fit => {
            painter.circle_stroke(p(r, 0.42, 0.42), r.width() * 0.28, ink);
            line(painter, r, (0.62, 0.62), (0.9, 0.9), Stroke::new(r.width() / 9.0, INK));
            painter.rect_stroke(Rect::from_min_max(p(r, 0.3, 0.3), p(r, 0.54, 0.54)), 0.0, Stroke::new(1.0, BLUE), StrokeKind::Middle);
        }
        Icon::PrevView => {
            painter.circle_stroke(p(r, 0.42, 0.42), r.width() * 0.28, ink);
            line(painter, r, (0.62, 0.62), (0.9, 0.9), Stroke::new(r.width() / 9.0, INK));
            arrow(painter, r, (0.55, 0.42), (0.28, 0.42), BLUE, r.width() / 14.0);
        }
        Icon::ViewCube => {
            block(painter, r, 0.12, 0.2, 0.5, 0.5, 0.25, Color32::from_rgb(150, 190, 240), Color32::from_rgb(200, 220, 250));
        }
        Icon::Display => {
            block(painter, r, 0.12, 0.2, 0.5, 0.5, 0.25, BODY, Color32::from_rgb(220, 222, 228));
            line(painter, r, (0.12, 0.45), (0.62, 0.45), Stroke::new(2.0, INK));
        }
        Icon::Style(style) => {
            use crate::state::DisplayStyle::*;
            let (at, s) = ((0.5, 0.5), 0.47);
            let thin = Stroke::new(ink.width, ink.color);
            match style {
                ShadedEdges => cube(painter, r, at, s, STEEL, thin),
                Shaded => cube(painter, r, at, s, STEEL, Stroke::NONE),
                HiddenRemoved => {
                    cube(painter, r, at, s, [Color32::WHITE; 3], Stroke::NONE);
                    cube_lines(painter, r, at, s, thin, None);
                }
                HiddenVisible => {
                    cube(painter, r, at, s, [Color32::WHITE; 3], Stroke::NONE);
                    cube_lines(painter, r, at, s, thin, Some((Stroke::new(thin.width, Color32::from_rgb(130, 138, 152)), true)));
                }
                Wireframe => cube_lines(painter, r, at, s, thin, Some((thin, false))),
            }
        }
        Icon::Perspective => {
            // A box that gets smaller farther away.
            let s = Stroke::new(1.0, INK);
            poly(painter, r, &[(0.06, 0.4), (0.62, 0.4), (0.92, 0.14), (0.58, 0.14)], AZURE[0], s);
            poly(painter, r, &[(0.62, 0.4), (0.92, 0.14), (0.92, 0.48), (0.62, 0.94)], AZURE[2], s);
            poly(painter, r, &[(0.06, 0.4), (0.62, 0.4), (0.62, 0.94), (0.06, 0.94)], AZURE[1], s);
        }
        Icon::CubeSide(side) => {
            let ((x, y), s) = ((0.5, 0.5), 0.47);
            let (w, h) = (s * 0.88, s * 0.5);
            cube(painter, r, (x, y), s, [Color32::WHITE; 3], Stroke::NONE);
            let face = match side {
                Side::Top => [(x, y - s), (x + w, y - h), (x, y), (x - w, y - h)],
                Side::Front => [(x - w, y - h), (x, y), (x, y + s), (x - w, y + h)],
                Side::Right => [(x, y), (x + w, y - h), (x + w, y + h), (x, y + s)],
                Side::Left => [(x, y), (x, y - s), (x - w, y - h), (x - w, y + h)],
                Side::Back => [(x, y), (x, y - s), (x + w, y - h), (x + w, y + h)],
                Side::Bottom => [(x, y), (x + w, y + h), (x, y + s), (x - w, y + h)],
            };
            let front = matches!(side, Side::Top | Side::Front | Side::Right);
            poly(painter, r, &face, if front { AZURE[1] } else { AZURE[0] }, Stroke::NONE);
            // Seen through the cube when it is on the far side.
            let faint = Stroke::new(ink.width, Color32::from_rgb(90, 130, 200));
            cube_lines(painter, r, (x, y), s, ink, (!front).then_some((faint, true)));
        }
        Icon::Isometric => cube(painter, r, (0.5, 0.5), 0.47, AZURE, ink),
        Icon::Trimetric => {
            // Turned a little more to the front.
            poly(painter, r, &[(0.05, 0.3), (0.4, 0.08), (0.95, 0.2), (0.62, 0.44)], AZURE[0], ink);
            poly(painter, r, &[(0.05, 0.3), (0.62, 0.44), (0.62, 0.94), (0.05, 0.76)], AZURE[1], ink);
            poly(painter, r, &[(0.62, 0.44), (0.95, 0.2), (0.95, 0.66), (0.62, 0.94)], AZURE[2], ink);
        }
        Icon::NormalTo => {
            paint(painter, rect, Icon::Plane, enabled);
            arrow(painter, r, (0.5, 0.02), (0.5, 0.5), RED, r.width() / 14.0);
        }
        Icon::Grid => {
            let s = Stroke::new(1.0, Color32::from_rgb(90, 110, 150));
            poly(painter, r, &[(0.02, 0.8), (0.28, 0.25), (0.98, 0.25), (0.72, 0.8)], Color32::from_rgb(226, 234, 246), s);
            for t in [1.0 / 3.0, 2.0 / 3.0] {
                let (a, b) = (0.26 * t, 0.55 * t);
                line(painter, r, (0.02 + a, 0.8 - b), (0.72 + a, 0.8 - b), s);
                line(painter, r, (0.02 + 0.7 * t, 0.8), (0.28 + 0.7 * t, 0.25), s);
            }
        }
        Icon::Globe => {
            let (c, k) = (r.center(), r.width() * 0.44);
            let s = Stroke::new(1.0, Color32::from_rgb(28, 92, 160));
            painter.circle(c, k, Color32::from_rgb(196, 224, 248), s);
            painter.add(Shape::ellipse_stroke(c, vec2(k * 0.45, k), s));
            painter.line_segment([c - vec2(k, 0.0), c + vec2(k, 0.0)], s);
            for y in [-0.5, 0.5] {
                painter.line_segment([c + vec2(-k * 0.86, k * y), c + vec2(k * 0.86, k * y)], s);
            }
        }
        Icon::Keyboard => {
            let s = Stroke::new(1.0, Color32::from_rgb(90, 96, 108));
            painter.rect(Rect::from_min_max(p(r, 0.02, 0.24), p(r, 0.98, 0.8)), 2.0, Color32::from_rgb(236, 239, 244), s, egui::StrokeKind::Inside);
            for (y, xs) in [(0.38, &[0.17, 0.34, 0.5, 0.66, 0.83][..]), (0.52, &[0.17, 0.34, 0.5, 0.66, 0.83][..])] {
                for x in xs {
                    painter.circle_filled(p(r, *x, y), r.width() * 0.05, s.color);
                }
            }
            line(painter, r, (0.3, 0.67), (0.7, 0.67), Stroke::new(1.4, s.color));
        }
        Icon::Eye => {
            painter.add(Shape::ellipse_stroke(p(r, 0.5, 0.5), vec2(r.width() * 0.42, r.height() * 0.22), ink));
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.13, BLUE);
        }
        Icon::Appearance => {
            let (c, k) = (p(r, 0.5, 0.5), r.width() * 0.42);
            for (i, a) in [Color32::from_rgb(60, 90, 190), Color32::from_rgb(90, 130, 225), Color32::from_rgb(130, 170, 245), Color32::from_rgb(190, 215, 255)].into_iter().enumerate() {
                let t = i as f32 / 4.0;
                painter.circle_filled(c - vec2(k, k) * 0.32 * t, k * (1.0 - 0.8 * t), a);
            }
            painter.circle_stroke(c, k, Stroke::new(1.0, INK));
        }
        Icon::RandomColors => {
            // A die, each face of another color.
            let (x, y, s) = (0.5, 0.5, 0.48);
            let (w, h) = (s * 0.88, s * 0.5);
            let color = |red, green, blue| if enabled { Color32::from_rgb(red, green, blue) } else { Color32::from_gray(190) };
            let faces = [
                ((x, y - s), (w, h), (-w, h), color(250, 190, 40), &[(0.5, 0.5)][..]),
                ((x - w, y - h), (w, h), (0.0, s), color(225, 70, 70), &[(0.27, 0.27), (0.73, 0.73)][..]),
                ((x, y), (w, -h), (0.0, s), color(60, 130, 225), &[(0.24, 0.76), (0.5, 0.5), (0.76, 0.24)][..]),
            ];
            for ((ox, oy), a, b, fill, pips) in faces {
                let at = |u: f32, v: f32| (ox + a.0 * u + b.0 * v, oy + a.1 * u + b.1 * v);
                poly(painter, r, &[at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)], fill, ink);
                for (u, v) in pips {
                    let ring: Vec<Pos2> = (0..12).map(|i| (i as f32 * std::f32::consts::TAU / 12.0).sin_cos()).map(|(sn, cs)| at(u + 0.13 * cs, v + 0.13 * sn)).map(|(x, y)| p(r, x, y)).collect();
                    painter.add(Shape::convex_polygon(ring, Color32::WHITE, Stroke::NONE));
                }
            }
        }
        Icon::Decal => {
            painter.rect(Rect::from_min_max(p(r, 0.12, 0.18), p(r, 0.88, 0.82)), 1.0, Color32::from_rgb(225, 238, 252), ink, StrokeKind::Inside);
            painter.add(Shape::convex_polygon(vec![p(r, 0.18, 0.76), p(r, 0.42, 0.42), p(r, 0.66, 0.76)], Color32::from_rgb(70, 150, 90), Stroke::NONE));
            painter.add(Shape::convex_polygon(vec![p(r, 0.5, 0.76), p(r, 0.68, 0.54), p(r, 0.84, 0.76)], Color32::from_rgb(50, 120, 75), Stroke::NONE));
            painter.circle_filled(p(r, 0.7, 0.34), r.width() * 0.08, Color32::from_rgb(250, 180, 40));
        }
        Icon::Render => {
            // A teapot-like shine on a ball, in a frame like a photograph.
            painter.rect_filled(Rect::from_min_max(p(r, 0.06, 0.1), p(r, 0.94, 0.9)), 2.0, Color32::from_rgb(52, 58, 72));
            painter.add(Shape::ellipse_filled(p(r, 0.52, 0.8), vec2(r.width() * 0.26, r.height() * 0.05), Color32::from_black_alpha(120)));
            let (c, k) = (p(r, 0.5, 0.5), r.width() * 0.27);
            for (i, a) in [Color32::from_rgb(170, 60, 20), Color32::from_rgb(215, 95, 35), Color32::from_rgb(245, 150, 70), Color32::from_rgb(255, 215, 160)].into_iter().enumerate() {
                let t = i as f32 / 4.0;
                painter.circle_filled(c - vec2(k, k) * 0.35 * t, k * (1.0 - 0.82 * t), a);
            }
            painter.circle_filled(c - vec2(k, k) * 0.42, k * 0.1, Color32::WHITE);
            painter.rect_stroke(Rect::from_min_max(p(r, 0.06, 0.1), p(r, 0.94, 0.9)), 2.0, Stroke::new(1.0, INK), StrokeKind::Inside);
        }
        Icon::Scene => {
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.14), p(r, 0.92, 0.6)), 1.0, Color32::from_rgb(150, 195, 245));
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.6), p(r, 0.92, 0.86)), 1.0, Color32::from_rgb(196, 200, 206));
            painter.add(Shape::ellipse_filled(p(r, 0.5, 0.74), vec2(r.width() * 0.24, r.height() * 0.05), Color32::from_black_alpha(70)));
            painter.circle_filled(p(r, 0.5, 0.52), r.width() * 0.2, Color32::from_rgb(90, 130, 225));
            painter.circle_filled(p(r, 0.44, 0.45), r.width() * 0.07, Color32::from_rgb(200, 220, 255));
            painter.rect_stroke(Rect::from_min_max(p(r, 0.08, 0.14), p(r, 0.92, 0.86)), 1.0, Stroke::new(1.0, INK), StrokeKind::Inside);
        }
        Icon::New => {
            poly(painter, r, &[(0.2, 0.08), (0.62, 0.08), (0.82, 0.28), (0.82, 0.92), (0.2, 0.92)], Color32::WHITE, Stroke::new(1.0, INK));
            line(painter, r, (0.62, 0.08), (0.62, 0.28), Stroke::new(1.0, INK));
            line(painter, r, (0.62, 0.28), (0.82, 0.28), Stroke::new(1.0, INK));
        }
        Icon::Open => {
            poly(painter, r, &[(0.05, 0.25), (0.35, 0.25), (0.42, 0.35), (0.9, 0.35), (0.9, 0.85), (0.05, 0.85)], YELLOW, Stroke::new(1.0, INK));
        }
        Icon::Save => {
            painter.rect(Rect::from_min_max(p(r, 0.12, 0.12), p(r, 0.88, 0.88)), 1.0, Color32::from_rgb(60, 100, 180), Stroke::new(1.0, INK), StrokeKind::Middle);
            painter.rect_filled(Rect::from_min_max(p(r, 0.28, 0.12), p(r, 0.72, 0.4)), 0.0, Color32::WHITE);
            painter.rect_filled(Rect::from_min_max(p(r, 0.25, 0.6), p(r, 0.75, 0.88)), 0.0, Color32::from_rgb(220, 220, 220));
        }
        Icon::Undo | Icon::Redo => {
            let flip = icon == Icon::Redo;
            let x = |v: f32| if flip { 1.0 - v } else { v };
            let pts: Vec<Pos2> = (0..=12).map(|i| {
                let a = std::f32::consts::PI * (i as f32 / 12.0);
                p(r, x(0.5 + 0.3 * a.cos()), 0.55 - 0.3 * a.sin())
            }).collect();
            let c = if enabled { BLUE } else { Color32::from_rgb(175, 180, 188) };
            painter.add(Shape::line(pts, Stroke::new(r.width() / 10.0, c)));
            painter.add(Shape::convex_polygon(vec![p(r, x(0.02), 0.52), p(r, x(0.38), 0.52), p(r, x(0.2), 0.8)], c, Stroke::NONE));
        }
        Icon::Rebuild => {
            painter.add(Shape::convex_polygon(vec![p(r, 0.15, 0.5), p(r, 0.85, 0.15), p(r, 0.85, 0.85)], Color32::TRANSPARENT, Stroke::NONE));
            poly(painter, r, &[(0.55, 0.05), (0.25, 0.55), (0.48, 0.55), (0.4, 0.95), (0.75, 0.4), (0.52, 0.4)], YELLOW, Stroke::new(1.0, INK));
            painter.rect_filled(Rect::from_min_max(p(r, 0.6, 0.6), p(r, 0.95, 0.95)), 2.0, GREEN);
        }
        Icon::Origin => {
            arrow(painter, r, (0.3, 0.7), (0.9, 0.7), RED, r.width() / 14.0);
            arrow(painter, r, (0.3, 0.7), (0.3, 0.1), Color32::from_rgb(40, 140, 40), r.width() / 14.0);
            arrow(painter, r, (0.3, 0.7), (0.05, 0.95), BLUE, r.width() / 14.0);
        }
        Icon::Part => cube(painter, r, (0.5, 0.5), 0.47, GOLD, ink),
        Icon::Body => cube(painter, r, (0.5, 0.5), 0.42, STEEL, ink),
        Icon::PickFace => {
            let (x, y, s) = (0.5, 0.52, 0.42);
            let (w, h) = (s * 0.88, s * 0.5);
            cube(painter, r, (x, y), s, STEEL, ink);
            // The top face, picked.
            poly(painter, r, &[(x, y - s), (x + w, y - h), (x, y), (x - w, y - h)], AZURE[1], Stroke::new(ink.width * 1.3, AZURE[2]));
        }
        Icon::PickEdge => {
            // Only its lines, and one of them picked.
            let (x, y, s) = (0.5, 0.52, 0.42);
            cube_lines(painter, r, (x, y), s, Stroke::new(ink.width * 0.8, STEEL[2]), None);
            line(painter, r, (x, y), (x, y + s), Stroke::new((r.width() / 6.0).max(3.0), AZURE[2]));
        }
        Icon::PickVertex => {
            let (x, y, s) = (0.5, 0.52, 0.42);
            cube_lines(painter, r, (x, y), s, Stroke::new(ink.width * 0.8, STEEL[2]), None);
            painter.circle_filled(p(r, x, y), (r.width() * 0.17).max(3.0), AZURE[2]);
        }
        Icon::Filter | Icon::FilterOff => {
            // A funnel: its bowl, its rim and its spout.
            let c = if enabled { AZURE } else { STEEL };
            let edge = Stroke::new(ink.width, if enabled { AZURE[2] } else { Color32::GRAY });
            poly(painter, r, &[(0.42, 0.5), (0.58, 0.5), (0.58, 0.8), (0.42, 0.92)], c[2], Stroke::NONE);
            poly(painter, r, &[(0.08, 0.16), (0.92, 0.16), (0.58, 0.55), (0.42, 0.55)], c[1], edge);
            poly(painter, r, &[(0.08, 0.08), (0.92, 0.08), (0.92, 0.2), (0.08, 0.2)], c[0], edge);
            if icon == Icon::FilterOff {
                let s = Stroke::new((r.width() / 8.0).max(1.8), if enabled { RED } else { Color32::GRAY });
                line(painter, r, (0.62, 0.62), (0.94, 0.94), s);
                line(painter, r, (0.94, 0.62), (0.62, 0.94), s);
            }
        }
        Icon::PickFeature => {
            // A plate, and the boss standing on it that the feature made.
            block(painter, r, 0.04, 0.5, 0.66, 0.2, 0.26, STEEL[0], STEEL[1]);
            block(painter, r, 0.24, 0.16, 0.3, 0.38, 0.16, AZURE[0], AZURE[1]);
        }
        Icon::Drawing => {
            poly(painter, r, &[(0.06, 0.12), (0.76, 0.12), (0.95, 0.31), (0.95, 0.88), (0.06, 0.88)], Color32::WHITE, ink);
            poly(painter, r, &[(0.76, 0.12), (0.95, 0.31), (0.76, 0.31)], Color32::from_rgb(190, 226, 208), ink);
            let pen = Stroke::new((r.width() / 13.0).max(1.2), Color32::from_rgb(30, 140, 100));
            for (a, b) in [((0.18, 0.28), (0.5, 0.28)), ((0.5, 0.28), (0.5, 0.56)), ((0.5, 0.56), (0.18, 0.56)), ((0.18, 0.56), (0.18, 0.28)), ((0.6, 0.45), (0.82, 0.45))] {
                line(painter, r, a, b, pen);
            }
            poly(painter, r, &[(0.5, 0.68), (0.95, 0.68), (0.95, 0.88), (0.5, 0.88)], Color32::from_rgb(214, 236, 226), ink);
        }
        Icon::Folder => {
            poly(painter, r, &[(0.05, 0.25), (0.35, 0.25), (0.42, 0.35), (0.92, 0.35), (0.92, 0.82), (0.05, 0.82)], Color32::from_rgb(240, 210, 120), Stroke::new(1.0, Color32::from_rgb(150, 120, 40)));
        }
        Icon::Blank => {}
        Icon::Elements | Icon::Plot => {
            // A beam held at the left and bent down.
            let top: Vec<(f32, f32)> = (0..=4).map(|i| { let x = i as f32 / 4.0; (0.06 + 0.88 * x, 0.24 + 0.24 * x * x) }).collect();
            let deep = 0.32;
            for i in 0..4 {
                let (a, b) = (top[i], top[i + 1]);
                let c = if icon == Icon::Plot && enabled { [Color32::from_rgb(225, 40, 30), Color32::from_rgb(250, 200, 40), Color32::from_rgb(70, 200, 80), Color32::from_rgb(50, 110, 235)][i] } else if enabled { Color32::from_rgb(196, 212, 230) } else { Color32::from_rgb(222, 225, 229) };
                let line = if icon == Icon::Plot { Stroke::new(0.6, c) } else { Stroke::new(1.0, if enabled { Color32::from_rgb(50, 80, 120) } else { Color32::GRAY }) };
                poly(painter, r, &[a, b, (b.0, b.1 + deep), (a.0, a.1 + deep)], c, line);
                if icon == Icon::Elements {
                    let (p1, p2) = if i % 2 == 0 { ((a.0, a.1 + deep), b) } else { (a, (b.0, b.1 + deep)) };
                    painter.line_segment([p(r, p1.0, p1.1), p(r, p2.0, p2.1)], line);
                }
            }
            if icon == Icon::Plot {
                let round: Vec<Pos2> = top.iter().copied().chain(top.iter().rev().map(|q| (q.0, q.1 + deep))).map(|q| p(r, q.0, q.1)).collect();
                painter.add(Shape::closed_line(round, Stroke::new(1.0, if enabled { INK } else { Color32::GRAY })));
            }
        }
        Icon::Zebra => {
            painter.circle_filled(p(r, 0.5, 0.5), r.width() * 0.42, Color32::WHITE);
            for i in 0..4 {
                let y = 0.18 + i as f32 * 0.18;
                painter.rect_filled(Rect::from_min_max(p(r, 0.12, y), p(r, 0.88, y + 0.08)), 0.0, Color32::from_rgb(30, 30, 36));
            }
            painter.circle_stroke(p(r, 0.5, 0.5), r.width() * 0.42, ink);
        }
        Icon::Printer => {
            // A printer's frame, the gantry and its nozzle over a part.
            let f = if enabled { Color32::from_rgb(70, 76, 88) } else { Color32::GRAY };
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.06), p(r, 0.17, 0.94)), 1.0, f);
            painter.rect_filled(Rect::from_min_max(p(r, 0.83, 0.06), p(r, 0.92, 0.94)), 1.0, f);
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.06), p(r, 0.92, 0.14)), 1.0, f);
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.26), p(r, 0.92, 0.32)), 0.0, f);
            poly(painter, r, &[(0.4, 0.24), (0.6, 0.24), (0.6, 0.42), (0.4, 0.42)], Color32::from_rgb(0, 150, 136), ink);
            poly(painter, r, &[(0.45, 0.42), (0.55, 0.42), (0.5, 0.5)], YELLOW, ink);
            painter.rect_filled(Rect::from_min_max(p(r, 0.12, 0.84), p(r, 0.88, 0.92)), 0.0, BODY_DARK);
            for i in 0..4 {
                let y = 0.8 - i as f32 * 0.07;
                painter.rect_filled(Rect::from_min_max(p(r, 0.36, y - 0.06), p(r, 0.64, y)), 0.0, if i % 2 == 0 { Color32::from_rgb(250, 140, 50) } else { Color32::from_rgb(230, 110, 30) });
            }
        }
        Icon::Filament => {
            let c = p(r, 0.5, 0.5);
            painter.circle(c, r.width() * 0.44, Color32::from_rgb(250, 150, 60), ink);
            for k in [0.36, 0.28] {
                painter.circle_stroke(c, r.width() * k, Stroke::new(0.8, Color32::from_rgb(200, 100, 20)));
            }
            painter.circle(c, r.width() * 0.16, Color32::from_rgb(232, 235, 240), ink);
            painter.circle_filled(c, r.width() * 0.06, INK);
        }
        Icon::Bed => {
            // A build plate seen at a slant: its textured top and thick edge.
            poly(painter, r, &[(0.22, 0.34), (0.94, 0.34), (0.78, 0.66), (0.06, 0.66)], Color32::from_rgb(52, 56, 64), ink);
            poly(painter, r, &[(0.06, 0.66), (0.78, 0.66), (0.78, 0.78), (0.06, 0.78)], Color32::from_rgb(120, 126, 138), ink);
            poly(painter, r, &[(0.78, 0.66), (0.94, 0.34), (0.94, 0.46), (0.78, 0.78)], Color32::from_rgb(96, 102, 114), ink);
            for k in 0..3 {
                let t = 0.3 + k as f32 * 0.2;
                line(painter, r, (0.22 + (0.06 - 0.22) * 0.5 + t * 0.6, 0.42), (0.18 + t * 0.6, 0.58), Stroke::new(0.8, Color32::from_rgb(150, 156, 170)));
            }
        }
        Icon::Curvature => {
            let cols = [Color32::from_rgb(60, 90, 220), Color32::from_rgb(60, 180, 75), Color32::from_rgb(240, 200, 40), Color32::from_rgb(220, 60, 50)];
            for (i, c) in cols.iter().enumerate() {
                let x = 0.1 + i as f32 * 0.2;
                painter.rect_filled(Rect::from_min_max(p(r, x, 0.55 - i as f32 * 0.1), p(r, x + 0.2, 0.9)), 0.0, *c);
            }
            painter.add(Shape::line((0..=10).map(|i| { let t = i as f32 / 10.0; p(r, 0.1 + 0.8 * t, 0.5 - 0.35 * t * t) }).collect(), ink));
        }
        Icon::Boss => {
            poly(painter, r, &[(0.05, 0.75), (0.95, 0.75), (0.95, 0.92), (0.05, 0.92)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.32, 0.2), (0.68, 0.2), (0.68, 0.75), (0.32, 0.75)], YELLOW, ink);
            poly(painter, r, &[(0.44, 0.2), (0.56, 0.2), (0.56, 0.55), (0.44, 0.55)], Color32::WHITE, ink);
            poly(painter, r, &[(0.68, 0.45), (0.88, 0.75), (0.68, 0.75)], YELLOW, ink);
            poly(painter, r, &[(0.32, 0.45), (0.12, 0.75), (0.32, 0.75)], YELLOW, ink);
        }
        Icon::SnapHook => {
            poly(painter, r, &[(0.05, 0.8), (0.95, 0.8), (0.95, 0.94), (0.05, 0.94)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.4, 0.8), (0.55, 0.8), (0.55, 0.32), (0.75, 0.32), (0.55, 0.1), (0.4, 0.1)], YELLOW, ink);
        }
        Icon::Vent => {
            painter.rect(Rect::from_min_max(p(r, 0.08, 0.12), p(r, 0.92, 0.88)), 2.0, Color32::from_rgb(190, 196, 206), ink, StrokeKind::Middle);
            for i in 0..4 {
                let y = 0.24 + i as f32 * 0.16;
                painter.rect(Rect::from_min_max(p(r, 0.2, y), p(r, 0.8, y + 0.07)), 1.0, Color32::from_rgb(60, 66, 78), Stroke::NONE, StrokeKind::Middle);
            }
        }
        Icon::Lip => {
            poly(painter, r, &[(0.1, 0.9), (0.1, 0.35), (0.3, 0.35), (0.3, 0.9)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.22, 0.35), (0.3, 0.35), (0.3, 0.15), (0.22, 0.15)], YELLOW, ink);
            poly(painter, r, &[(0.7, 0.9), (0.7, 0.42), (0.9, 0.42), (0.9, 0.9)], Color32::from_rgb(150, 158, 172), ink);
            poly(painter, r, &[(0.7, 0.42), (0.79, 0.42), (0.79, 0.6), (0.7, 0.6)], Color32::WHITE, ink);
        }
        Icon::Sketch3d => {
            // A sketch pencil over a line going into space.
            painter.add(Shape::line(vec![p(r, 0.1, 0.85), p(r, 0.45, 0.65), p(r, 0.45, 0.3), p(r, 0.85, 0.12)], blue));
            arrow(painter, r, (0.62, 0.9), (0.9, 0.9), RED, r.width() / 18.0);
            arrow(painter, r, (0.62, 0.9), (0.62, 0.6), GREEN, r.width() / 18.0);
            arrow(painter, r, (0.62, 0.9), (0.78, 0.74), BLUE, r.width() / 18.0);
        }
        Icon::Member => {
            // Two square tubes meeting in a miter.
            poly(painter, r, &[(0.08, 0.62), (0.62, 0.62), (0.78, 0.78), (0.08, 0.78)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.62, 0.62), (0.62, 0.08), (0.78, 0.08), (0.78, 0.78)], Color32::from_rgb(150, 158, 172), ink);
            line(painter, r, (0.62, 0.62), (0.78, 0.78), Stroke::new(1.5, RED));
        }
        Icon::TrimMember => {
            poly(painter, r, &[(0.08, 0.4), (0.7, 0.4), (0.7, 0.6), (0.08, 0.6)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.7, 0.4), (0.9, 0.4), (0.9, 0.6), (0.7, 0.6)], Color32::from_rgba_unmultiplied(190, 196, 206, 80), Stroke::new(1.0, Color32::GRAY));
            line(painter, r, (0.7, 0.12), (0.7, 0.88), Stroke::new(2.0, BLUE));
        }
        Icon::Gusset => {
            poly(painter, r, &[(0.1, 0.85), (0.9, 0.85), (0.9, 0.72), (0.1, 0.72)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.1, 0.72), (0.23, 0.72), (0.23, 0.08), (0.1, 0.08)], Color32::from_rgb(150, 158, 172), ink);
            poly(painter, r, &[(0.23, 0.72), (0.72, 0.72), (0.23, 0.25)], YELLOW, ink);
        }
        Icon::Dome => {
            poly(painter, r, &[(0.06, 0.7), (0.5, 0.5), (0.94, 0.7), (0.5, 0.9)], Color32::from_rgb(190, 196, 206), ink);
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let a = std::f32::consts::PI * i as f32 / 16.0;
                p(r, 0.5 - 0.3 * a.cos(), 0.7 - 0.42 * a.sin())
            }).collect();
            painter.add(Shape::convex_polygon(pts, YELLOW, ink));
        }
        Icon::TabSlot => {
            poly(painter, r, &[(0.06, 0.62), (0.94, 0.62), (0.94, 0.86), (0.06, 0.86)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.2, 0.62), (0.2, 0.1), (0.8, 0.1), (0.8, 0.62)], Color32::from_rgb(150, 158, 172), ink);
            for x in [0.3, 0.58] {
                poly(painter, r, &[(x, 0.62), (x + 0.12, 0.62), (x + 0.12, 0.8), (x, 0.8)], YELLOW, ink);
            }
        }
        Icon::SweptFlange => {
            poly(painter, r, &[(0.04, 0.84), (0.6, 0.84), (0.6, 0.72), (0.04, 0.72)], BODY, ink);
            poly(painter, r, &[(0.6, 0.84), (0.72, 0.84), (0.72, 0.3), (0.96, 0.18), (0.96, 0.06), (0.6, 0.24)], YELLOW, ink);
            painter.add(Shape::line(vec![p(r, 0.2, 0.6), p(r, 0.44, 0.6), p(r, 0.44, 0.3)], Stroke::new(1.5, Color32::from_rgb(40, 90, 220))));
        }
        Icon::SheetGusset => {
            // A bent sheet seen from its inside, with a rib across the bend.
            let (light, dark) = (Color32::from_rgb(190, 196, 206), Color32::from_rgb(150, 158, 172));
            poly(painter, r, &[(0.06, 0.5), (0.06, 0.06), (0.6, 0.3), (0.6, 0.76)], dark, ink);
            poly(painter, r, &[(0.06, 0.5), (0.6, 0.76), (0.94, 0.68), (0.42, 0.42)], light, ink);
            poly(painter, r, &[(0.25, 0.3), (0.38, 0.36), (0.72, 0.6), (0.6, 0.63), (0.25, 0.59)], YELLOW, ink);
            line(painter, r, (0.31, 0.33), (0.66, 0.615), ink);
        }
        Icon::ClosedCorner => {
            poly(painter, r, &[(0.2, 0.66), (0.5, 0.5), (0.8, 0.66), (0.5, 0.84)], BODY, ink);
            poly(painter, r, &[(0.2, 0.66), (0.5, 0.84), (0.5, 0.48), (0.2, 0.3)], Color32::from_rgb(150, 158, 172), ink);
            poly(painter, r, &[(0.8, 0.66), (0.5, 0.84), (0.5, 0.48), (0.8, 0.3)], YELLOW, ink);
            line(painter, r, (0.5, 0.84), (0.5, 0.48), Stroke::new(2.0, RED));
        }
        Icon::Segment => {
            line(painter, r, (0.04, 0.72), (0.96, 0.28), blue);
            for i in 0..4 {
                let t = i as f32 / 3.0;
                painter.circle(p(r, 0.04 + 0.92 * t, 0.72 - 0.44 * t), r.width() * 0.09, if enabled { YELLOW } else { Color32::LIGHT_GRAY }, ink);
            }
        }
        Icon::Unfold | Icon::Fold => {
            // A bent sheet and a flat one, and which becomes which.
            let sheet = Stroke::new(r.width() * 0.13, if enabled { Color32::from_rgb(120, 130, 148) } else { Color32::GRAY });
            let gold = Stroke::new(r.width() * 0.13, if enabled { YELLOW } else { Color32::GRAY });
            painter.add(Shape::line([(0.06, 0.42), (0.3, 0.42), (0.38, 0.38), (0.42, 0.3), (0.42, 0.06)].iter().map(|q| p(r, q.0, q.1)).collect(), if icon == Icon::Fold { gold } else { sheet }));
            line(painter, r, (0.1, 0.88), (0.94, 0.88), if icon == Icon::Fold { sheet } else { gold });
            let (a, b) = ((0.7, 0.2), (0.7, 0.7));
            let (a, b) = if icon == Icon::Unfold { (a, b) } else { (b, a) };
            arrow(painter, r, a, b, if enabled { BLUE } else { Color32::GRAY }, r.width() / 11.0);
        }
        Icon::ConvertSheet => {
            block(painter, r, 0.08, 0.4, 0.5, 0.42, 0.2, BODY, BODY);
            arrow(painter, r, (0.52, 0.5), (0.7, 0.5), GREEN, 2.0);
            poly(painter, r, &[(0.66, 0.2), (0.74, 0.2), (0.74, 0.8), (0.94, 0.8), (0.94, 0.88), (0.66, 0.88)], YELLOW, ink);
        }
        Icon::EndCap => {
            poly(painter, r, &[(0.08, 0.35), (0.6, 0.35), (0.6, 0.65), (0.08, 0.65)], Color32::from_rgb(190, 196, 206), ink);
            poly(painter, r, &[(0.6, 0.25), (0.75, 0.25), (0.75, 0.75), (0.6, 0.75)], YELLOW, ink);
        }
        Icon::CoordSys => {
            arrow(painter, r, (0.25, 0.75), (0.9, 0.75), RED, r.width() / 16.0);
            arrow(painter, r, (0.25, 0.75), (0.25, 0.1), GREEN, r.width() / 16.0);
            arrow(painter, r, (0.25, 0.75), (0.62, 0.42), BLUE, r.width() / 16.0);
        }
        Icon::SplitLine => {
            block(painter, r, 0.1, 0.3, 0.55, 0.45, 0.22, BODY, BODY);
            painter.add(Shape::line(vec![p(r, 0.2, 0.38), p(r, 0.42, 0.52), p(r, 0.62, 0.42)], Stroke::new(2.0, RED)));
            line(painter, r, (0.42, 0.52), (0.42, 0.95), Stroke::new(1.5, RED));
        }
        Icon::RefPoint => {
            let c = p(r, 0.5, 0.5);
            let w = r.width() * 0.32;
            painter.line_segment([c - vec2(w, 0.0), c + vec2(w, 0.0)], blue);
            painter.line_segment([c - vec2(0.0, w), c + vec2(0.0, w)], blue);
            painter.add(Shape::circle_filled(c, r.width() * 0.1, BLUE));
        }
        Icon::ConnectPoint => {
            // The open end of a pipe, and the way out of it.
            let green = Stroke::new((r.width() * 0.09).max(1.3), Color32::from_rgb(0, 150, 85));
            let (a, b) = (r.width() * 0.13, r.width() * 0.3);
            let mouth = p(r, 0.42, 0.5);
            let back = p(r, 0.08, 0.5);
            painter.add(Shape::convex_polygon(vec![back - vec2(0.0, b), mouth - vec2(0.0, b), mouth + vec2(0.0, b), back + vec2(0.0, b)], BODY, Stroke::new(1.0, INK)));
            painter.add(Shape::Ellipse(egui::epaint::EllipseShape { center: mouth, radius: vec2(a, b), fill: Color32::WHITE, stroke: Stroke::new(1.0, INK), angle: 0.0 }));
            let tip = p(r, 0.95, 0.5);
            painter.line_segment([mouth, tip], green);
            painter.line_segment([tip, tip + vec2(-b * 0.6, -b * 0.55)], green);
            painter.line_segment([tip, tip + vec2(-b * 0.6, b * 0.55)], green);
        }
        Icon::Config => {
            // Two versions of one part.
            cube(painter, r, (0.36, 0.4), 0.3, STEEL, ink);
            cube(painter, r, (0.64, 0.64), 0.3, GOLD, ink);
        }
        Icon::Table => {
            let t = Rect::from_min_max(p(r, 0.08, 0.15), p(r, 0.92, 0.85));
            painter.rect(t, 1.0, Color32::WHITE, Stroke::new(1.0, INK), StrokeKind::Middle);
            painter.rect_filled(Rect::from_min_max(p(r, 0.08, 0.15), p(r, 0.92, 0.33)), 0.0, Color32::from_rgb(120, 170, 225));
            for y in [0.33, 0.51, 0.69] {
                line(painter, r, (0.08, y), (0.92, y), Stroke::new(1.0, INK));
            }
            for x in [0.3, 0.62] {
                line(painter, r, (x, 0.15), (x, 0.85), Stroke::new(1.0, INK));
            }
        }
        Icon::Props => {
            poly(painter, r, &[(0.18, 0.08), (0.65, 0.08), (0.82, 0.25), (0.82, 0.92), (0.18, 0.92)], Color32::WHITE, Stroke::new(1.0, INK));
            for (i, y) in [0.35, 0.5, 0.65, 0.8].iter().enumerate() {
                line(painter, r, (0.28, *y), (if i % 2 == 0 { 0.72 } else { 0.6 }, *y), Stroke::new(1.0, if i == 0 { BLUE } else { INK }));
            }
        }
        Icon::Material => {
            painter.rect(Rect::from_min_max(p(r, 0.15, 0.25), p(r, 0.85, 0.75)), 1.0, Color32::from_rgb(170, 175, 185), Stroke::new(1.0, INK), StrokeKind::Middle);
            for i in 0..4 {
                let x = 0.2 + i as f32 * 0.17;
                line(painter, r, (x, 0.7), (x + 0.12, 0.3), Stroke::new(1.0, INK));
            }
        }
    }
}

/// An icon-only or icon+label button. Returns the response.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, size: f32, label: Option<&str>, selected: bool, enabled: bool, tip: &str) -> egui::Response {
    // Reserve the frame's place behind the icon.
    let frame = ui.painter().add(Shape::Noop);
    let resp = bare_button(ui, icon, size, label, enabled, tip);
    if let Some(s) = button_frame(resp.rect, selected, resp.hovered() && enabled) {
        ui.painter().set(frame, s);
    }
    resp
}

/// Background of a toolbar button, or of one together with its dropdown arrow.
pub fn button_frame(rect: Rect, selected: bool, hovered: bool) -> Option<Shape> {
    let (fill, line) = if selected {
        (Color32::from_rgb(204, 228, 247), Color32::from_rgb(120, 170, 220))
    } else if hovered {
        (Color32::from_rgb(229, 241, 251), Color32::from_rgb(160, 200, 235))
    } else {
        return None;
    };
    Some(egui::epaint::RectShape::new(rect, 3.0, fill, Stroke::new(1.0, line), StrokeKind::Inside).into())
}

/// A toolbar button without its background.
pub fn bare_button(ui: &mut egui::Ui, icon: Icon, size: f32, label: Option<&str>, enabled: bool, tip: &str) -> egui::Response {
    bare_button_with(ui, icon, size, label, enabled, tip, |p, r| paint(p, r, icon, enabled))
}

/// A toolbar button with a picture of its own (a plugin's), framed as the others.
pub fn picture_button(ui: &mut egui::Ui, search_icon: Icon, size: f32, label: Option<&str>, selected: bool, enabled: bool, tip: &str, picture: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    let frame = ui.painter().add(Shape::Noop);
    let resp = bare_button_with(ui, search_icon, size, label, enabled, tip, picture);
    if let Some(s) = button_frame(resp.rect, selected, resp.hovered() && enabled) {
        ui.painter().set(frame, s);
    }
    resp
}

/// A toolbar button without its background; `picture` draws its icon.
fn bare_button_with(ui: &mut egui::Ui, icon: Icon, size: f32, label: Option<&str>, enabled: bool, tip: &str, picture: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    // As wide as its text, which is centered under the icon.
    let color = if enabled { Color32::from_rgb(30, 30, 30) } else { Color32::GRAY };
    let galley = label.map(|l| {
        let mut job = egui::text::LayoutJob::simple(l.to_string(), egui::FontId::proportional(10.5), color, f32::INFINITY);
        job.halign = egui::Align::Center;
        ui.painter().layout_job(job)
    });
    let label_h = if label.is_some() { 32.0 } else { 0.0 };
    let w = galley.as_ref().map_or(size + 6.0, |g| (g.size().x + 10.0).max(size + 16.0).max(60.0));
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, size + 6.0 + label_h), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    // Search Commands knows it, and may have chosen it.
    let chosen = crate::search::note(label, tip, Some(icon), enabled);
    crate::search::click_if(&mut resp, chosen);
    if let Some(l) = label {
        crate::search::seen(ui, "", l, rect);
    }
    let painter = ui.painter_at(rect);
    let icon_rect = Rect::from_center_size(pos2(rect.center().x, rect.top() + 3.0 + size / 2.0), Vec2::splat(size));
    picture(&painter, icon_rect);
    if let Some(g) = galley {
        painter.galley(pos2(rect.center().x, rect.top() + size + 5.0), g, color);
    }
    resp.on_hover_text(tip)
}

/// The picture for a menu item, found from its words, like the icons
/// SolidWorks puts beside its menu items. None leaves the place empty.
pub fn menu_icon(text: &str) -> Option<Icon> {
    let t = text.split("   ").next().unwrap_or(text).trim().trim_end_matches("...").trim().to_lowercase();
    let t = t.as_str();
    let has = |w: &str| t.contains(w);
    Some(match t {
        _ if has("3d printing") || has("post process") => Icon::Printer,
        _ if t.starts_with("customize") || t.starts_with("keyboard") => Icon::Keyboard,
        _ if t.starts_with("new part") => Icon::Part,
        _ if t.starts_with("new assembly") => Icon::Assembly,
        _ if t.starts_with("new drawing") || has("make drawing") || t == "standard 3 view" => Icon::Drawing,
        _ if t.starts_with("new") => Icon::New,
        _ if has("make assembly") => Icon::Assembly,
        _ if t.starts_with("open") || has("open source part") => Icon::Open,
        _ if t.starts_with("save") || has("download") => Icon::Save,
        _ if t.starts_with("export") || t.starts_with("import") => Icon::Save,
        _ if t.starts_with("undo") || has("roll back") => Icon::Undo,
        _ if t.starts_with("redo") || has("roll to end") => Icon::Redo,
        _ if t.starts_with("rebuild") => Icon::Rebuild,
        _ if t.starts_with("delete") || t.starts_with("remove") || t == "clear" || has("clear list") || has("clear selections") => Icon::Cross,
        _ if has("comment for ai") || t.starts_with("ai ") || t == "ai assistant" => Icon::Wizard,
        _ if t.starts_with("hide") || t.starts_with("show") || has("isolate") => Icon::Eye,
        _ if has("suppress") => Icon::Body,
        _ if has("zoom to fit") => Icon::Fit,
        "front" => Icon::CubeSide(Side::Front),
        "back" => Icon::CubeSide(Side::Back),
        "left" => Icon::CubeSide(Side::Left),
        "right" => Icon::CubeSide(Side::Right),
        "top" => Icon::CubeSide(Side::Top),
        "bottom" => Icon::CubeSide(Side::Bottom),
        "isometric" => Icon::Isometric,
        "trimetric" | "dimetric" => Icon::Trimetric,
        _ if has("normal to") => Icon::NormalTo,
        _ if has("view orientation") => Icon::ViewCube,
        _ if has("edit sketch plane") || t.starts_with("plane") || has("mid plane") => Icon::Plane,
        _ if has("exit sketch") => Icon::ExitSketch,
        _ if has("sketch") && !has("pattern") && !has("repair") => Icon::Sketch,
        _ if has("repair") => Icon::Check2,
        _ if has("edit feature") || t.starts_with("options") || has("settings") || has("preferences") => Icon::Options,
        _ if has("random colors") => Icon::RandomColors,
        _ if has("appearance") => Icon::Appearance,
        _ if has("decal") => Icon::Decal,
        _ if has("scene") => Icon::Scene,
        _ if has("render") || has("photo") => Icon::Render,
        _ if has("configur") => Icon::Config,
        _ if has("3d sketch") => Icon::Sketch3d,
        _ if has("mounting boss") => Icon::Boss,
        _ if has("snap hook") => Icon::SnapHook,
        _ if t.starts_with("vent") => Icon::Vent,
        _ if has("lip/groove") || has("fastening") => Icon::Lip,
        _ if has("cut list") || has("auto split") => Icon::Table,
        _ if has("structural member") => Icon::Member,
        _ if has("sheet metal gusset") => Icon::SheetGusset,
        _ if has("gusset") => Icon::Gusset,
        _ if has("end cap") => Icon::EndCap,
        _ if has("trim/extend") => Icon::TrimMember,
        _ if has("design table") || has("bill of") || has("table") => Icon::Table,
        _ if t.starts_with("properties") || t.starts_with("custom properties") => Icon::Props,
        _ if has("material") => Icon::Material,
        _ if has("equation") => Icon::Equation,
        _ if has("mass properties") => Icon::MassProps,
        _ if has("measure") => Icon::Measure,
        _ if has("section") => Icon::Section,
        _ if has("hardware") || has("fastener") => Icon::Thread,
        _ if has("hole") => Icon::Hole,
        _ if t.starts_with("mate") || t == "view mates" => Icon::Mate,
        _ if has("insert component") => Icon::InsertPart,
        _ if has("explode") => Icon::Explode,
        _ if has("motion") || has("motor") => Icon::Motor,
        _ if has("move/copy") || t.starts_with("move") => Icon::CopyBody,
        _ if has("body") || has("bodies") => Icon::Body,
        _ if has("cut") && has("extrude") => Icon::Cut,
        _ if has("cut") && has("revolve") => Icon::RevolveCut,
        _ if has("cut") && has("sweep") => Icon::SweepCut,
        _ if has("cut") && has("loft") => Icon::LoftCut,
        _ if has("extrude") => Icon::Extrude,
        _ if has("revolve") => Icon::Revolve,
        _ if has("sweep") => Icon::Sweep,
        _ if has("loft") => Icon::Loft,
        _ if has("fillet") => Icon::Fillet,
        _ if has("chamfer") => Icon::Chamfer,
        _ if has("shell") => Icon::Shell,
        _ if has("split") => Icon::Split,
        _ if has("rib") => Icon::Rib,
        _ if has("thread") => Icon::Thread,
        _ if has("wrap") => Icon::Wrap,
        _ if has("indent") => Icon::Indent,
        _ if has("deform") => Icon::Deform,
        _ if has("freeform") => Icon::Freeform,
        _ if has("flex") => Icon::Flex,
        _ if has("scale") => Icon::Scale,
        _ if has("combine") => Icon::Combine,
        _ if has("thicken") => Icon::Thicken,
        _ if has("flatten") => Icon::Flatten,
        _ if has("mirror") => Icon::Mirror,
        _ if has("circular") => Icon::CircularPattern,
        _ if has("fill pattern") => Icon::FillPattern,
        _ if has("pattern") => Icon::LinearPattern,
        _ if has("helix") || has("spiral") => Icon::Helix,
        _ if has("curve") => Icon::Curve,
        _ if has("axis") => Icon::Axis,
        _ if has("smart dimension") || has("model items") => Icon::SmartDim,
        _ if has("trim") => Icon::Trim,
        _ if t.starts_with("line") => Icon::Line,
        _ if has("centerline") => Icon::Centerline,
        _ if has("rectangle") => Icon::Rect,
        _ if has("circle") => Icon::Circle,
        _ if has("arc") => Icon::Arc,
        _ if t.starts_with("point") => Icon::Point,
        _ if t.starts_with("slot") => Icon::Slot,
        _ if has("spline") => Icon::Spline,
        _ if t.starts_with("text") || has("note") => Icon::Text,
        _ if has("offset") => Icon::Offset,
        _ if has("convert") => Icon::Convert,
        _ if has("relation") => Icon::Relations,
        _ if has("table") || has("bill of") || t == "sheet" || has("sheet format") => Icon::Drawing,
        _ if t.starts_with("rename") || t.starts_with("edit") || has("copy path") => Icon::Text,
        _ if t.starts_with("close") || t.starts_with("exit") || t == "cancel" => Icon::Cross,
        _ if t == "ok" => Icon::Check,
        _ if has("selection filter") => Icon::Filter,
        _ if has("select") => Icon::Construction,
        _ if has("keyboard") || has("about") || has("help") => Icon::Relations,
        _ => return None,
    })
}

/// A menu item with its icon in a column at the left and any shortcut at
/// the right, found from its words.
pub fn menu_item(ui: &mut egui::Ui, text: &str) -> egui::Response {
    menu_row(ui, menu_icon(text), true, text)
}

pub fn menu_item_on(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    menu_row(ui, menu_icon(text), enabled, text)
}

/// A menu item with a given icon.
pub fn menu_row(ui: &mut egui::Ui, icon: Option<Icon>, enabled: bool, text: &str) -> egui::Response {
    menu_row_with(ui, enabled, text, |p, r| {
        if let Some(icon) = icon {
            paint(p, r, icon, enabled);
        }
    })
}

/// A menu item whose picture is drawn by `picture` in a 16 × 16 square.
pub fn menu_row_with(ui: &mut egui::Ui, enabled: bool, text: &str, picture: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    row(ui, enabled, text, 0.0, picture)
}

/// A menu item that is on or off: its icon is framed and it has a check at
/// the right while it is on.
pub fn menu_toggle(ui: &mut egui::Ui, on: bool, icon: Icon, text: &str) -> egui::Response {
    menu_toggle_with(ui, on, text, |p, r| paint(p, r, icon, true))
}

pub fn menu_toggle_with(ui: &mut egui::Ui, on: bool, text: &str, picture: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    let resp = row(ui, true, text, 22.0, |p, r| {
        if on {
            p.rect(r.expand(2.5), 3.0, Color32::from_rgb(204, 228, 247), Stroke::new(1.0, Color32::from_rgb(120, 175, 225)), StrokeKind::Inside);
        }
        picture(p, r);
    });
    if on {
        let c = pos2(resp.rect.right() - 13.0, resp.rect.center().y);
        ui.painter().add(Shape::line(vec![c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5), c + vec2(4.5, -4.0)], Stroke::new(1.8, Color32::from_rgb(0, 102, 204))));
    }
    resp
}

/// Such an item for a setting.
pub fn menu_check(ui: &mut egui::Ui, on: &mut bool, icon: Icon, text: &str) -> egui::Response {
    let mut r = menu_toggle(ui, *on, icon, text);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r
}

/// The display styles, one of them on, in every menu that has them.
pub fn display_styles(ui: &mut egui::Ui, now: &mut crate::state::DisplayStyle) {
    for (d, t) in crate::state::DisplayStyle::ALL {
        if menu_toggle(ui, *now == d, Icon::Style(d), t).clicked() {
            *now = d;
        }
    }
}

/// A row of an egui menu that opens another, with an icon.
pub fn submenu(ui: &mut egui::Ui, icon: Icon, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    use egui::containers::menu::SubMenuButton;
    // As the other rows: no frame, as wide as the rows above it.
    let wide = ui.min_rect().width().max(150.0);
    egui::containers::menu::menu_style(ui.style_mut());
    let button = egui::Button::new(format!("       {label}")).right_text(SubMenuButton::RIGHT_ARROW).min_size(vec2(wide, 22.0));
    let (r, _) = SubMenuButton::from_button(button).ui(ui, add);
    paint(ui.painter(), Rect::from_center_size(pos2(r.rect.left() + 13.0, r.rect.center().y), vec2(16.0, 16.0)), icon, true);
}

/// `room`: kept free at the right.
fn row(ui: &mut egui::Ui, enabled: bool, text: &str, room: f32, picture: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    // "Save        Ctrl+S": the shortcut goes to the right.
    let (label, keys) = match text.find("   ") {
        Some(i) => (text[..i].trim(), text[i..].trim().trim_start_matches('(').trim_end_matches(')')),
        None => (text, ""),
    };
    let keys = crate::shortcuts::shown(keys);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let vis = ui.visuals().clone();
    let ink = if enabled { vis.widgets.inactive.fg_stroke.color } else { vis.weak_text_color() };
    let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), ink);
    let k = ui.painter().layout_no_wrap(keys.to_string(), font, vis.weak_text_color());
    let gutter = 26.0;
    let w = room + gutter + g.size().x + if keys.is_empty() { 10.0 } else { 28.0 + k.size().x + 8.0 };
    let h = (g.size().y + 6.0).max(22.0);
    let resp = ui.allocate_response(vec2(w, h), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let r = resp.rect;
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 3.0, vis.widgets.hovered.weak_bg_fill);
    }
    picture(ui.painter(), Rect::from_center_size(pos2(r.left() + gutter / 2.0, r.center().y), vec2(16.0, 16.0)));
    ui.painter().galley(pos2(r.left() + gutter, r.center().y - g.size().y / 2.0), g, ink);
    if !keys.is_empty() {
        ui.painter().galley(pos2(r.right() - 8.0 - room - k.size().x, r.center().y - k.size().y / 2.0), k, ink);
    }
    resp
}
