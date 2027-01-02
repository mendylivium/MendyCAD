//! Where the pointer goes for a command: to its button, then to what it is
//! done to.

use bevy::math::{DVec2, DVec3, Vec2};
use mendy_document::extra::{ExtraKind, SurfOp};
use mendy_document::{FeatureKind, Frame, PlaneRef, StdPlane};
use serde_json::Value;

use crate::state::Cad;
use crate::view::ViewInfo;

/// A place the pointer can be at, which stays the same when the view turns.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A button of the ribbon, by what is written on it.
    Button(String),
    /// A row of the tree.
    Row(String),
    /// A field of the card ("card:0"), or its tick ("card:ok").
    Card(String),
    /// A point of the model.
    Spot(DVec3),
    /// A point of the sheet, in mm from its lower left corner.
    Sheet(DVec2),
    /// A view of the sheet.
    View(u32),
    /// A point of the window.
    Fixed(Vec2),
}

impl Place {
    /// Where it is on the screen now.
    pub fn on_screen(&self, cad: &Cad, vi: &ViewInfo) -> Option<Vec2> {
        let middle = |r: bevy_egui::egui::Rect| Vec2::new(r.center().x, r.center().y);
        match self {
            Place::Button(l) => crate::search::place(l).map(|r| middle(r) - Vec2::new(0.0, r.height() * 0.15)),
            Place::Row(n) => crate::search::place(&format!("row:{n}")).map(|r| Vec2::new(r.min.x + 30.0, r.center().y)),
            // (Beside the value, not on it.)
            Place::Card(n) => crate::search::place(n).map(|r| if n == "card:ok" { middle(r) } else { Vec2::new(r.max.x - 9.0, r.center().y + 2.0) }),
            Place::Spot(p) => Some(vi.to_screen_d(*p)).filter(|p| p.is_finite()),
            Place::Sheet(p) => {
                let (middle, zoom, center, _) = cad.ai.sheet.filter(|_| cad.in_drawing)?;
                let d = (*p - middle) * zoom;
                Some(center + Vec2::new(d.x as f32, -d.y as f32))
            }
            Place::View(id) => cad.ai.sheet_views.iter().find(|v| v.0 == *id).filter(|_| cad.in_drawing).map(|v| v.1.center()),
            Place::Fixed(p) => Some(*p),
        }
    }

    /// The button, row or field it is.
    pub fn rect(&self) -> Option<bevy_egui::egui::Rect> {
        match self {
            Place::Button(n) | Place::Card(n) => crate::search::place(n),
            Place::Row(n) => crate::search::place(&format!("row:{n}")),
            _ => None,
        }
    }

    /// Where the model or the sheet is drawn, rather than a button.
    pub fn in_view(&self) -> bool {
        matches!(self, Place::Spot(_) | Place::Sheet(_) | Place::View(_))
    }
}

/// What the pointer does before, and between, what is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Click a button of the ribbon, with its tab in front.
    Press(String),
    /// Click something in the tree or the model, turned so that it is seen.
    At(Place),
    /// Type the value of this row of the card.
    Type(usize),
    /// Click the tick of the card.
    Accept,
    /// Look straight at a plane, as when a sketch is begun on it.
    Square(Frame),
}

fn plane_name(p: StdPlane) -> &'static str {
    match p {
        StdPlane::Front => "Front Plane",
        StdPlane::Top => "Top Plane",
        StdPlane::Right => "Right Plane",
    }
}

/// To a plane, as one who begins a sketch on it: the plane in the tree, or the
/// face (at a point of it), then the Sketch button, then straight at it.
pub fn to_sketch(cad: &Cad, plane: &PlaneRef, on: Option<DVec3>, frame: Option<Frame>) -> Vec<Step> {
    let mut out = vec![];
    let frame = match plane {
        PlaneRef::Std(p) => {
            out.push(Step::At(Place::Row(plane_name(*p).into())));
            Some(p.frame())
        }
        PlaneRef::Feature(id) => {
            out.extend(cad.doc.get(*id).map(|f| Step::At(Place::Row(f.name.clone()))));
            frame.or_else(|| cad.out.frames.get(id).copied())
        }
        PlaneRef::Face(r) => {
            let f = frame.or_else(|| crate::scene::find_face(cad, r).map(|f| cad.out.faces[f].frame()));
            out.extend(on.or(f.map(|f| f.origin)).map(|p| Step::At(Place::Spot(p))));
            f
        }
    };
    out.push(Step::Press("Sketch".into()));
    out.extend(frame.map(Step::Square));
    out
}

/// Does this command begin with a sketch of its own?
pub fn sketches(name: &str) -> bool {
    matches!(name, "create_sketch" | "box" | "cylinder")
}

/// What is done before a command does its work, in the order of one who does
/// it by hand, with so many rows of its card. `a` as `mcp::tools::prepared`
/// gives them.
pub fn steps(cad: &Cad, name: &str, a: &Value, rows: usize) -> Vec<Step> {
    // On a plane of a component: that is picked, in the tree.
    let p = &a["plane"];
    if let (true, Some(c)) = (name == "create_sketch" && cad.in_assembly(), p["component"].as_str()) {
        let f = crate::mcp::tools::component_plane(cad, p).ok().map(|f| crate::commands::frame_at(f.origin, f.normal()));
        return [Step::At(Place::Row(c.to_string())), Step::Press("Sketch".into())].into_iter().chain(f.map(Step::Square)).collect();
    }
    if sketches(name) && !cad.in_drawing {
        let plane = match name {
            "create_sketch" => crate::mcp::tools::plane(cad, &a["plane"]).ok(),
            "box" => Some(PlaneRef::Std(StdPlane::Front)),
            _ => Some(PlaneRef::Std(match a["axis"].as_str().unwrap_or("z") {
                "x" => StdPlane::Right,
                "y" => StdPlane::Top,
                _ => StdPlane::Front,
            })),
        };
        return plane.map_or(vec![], |p| to_sketch(cad, &p, point(&a["plane"]["face"]), None));
    }
    let press = button(name, a).map(Step::Press);
    // The sketch is picked first, then what is made of it.
    if matches!(name, "extrude" | "revolve") {
        let sketch = a["sketch"].as_str().map(|s| Step::At(Place::Row(s.to_string())));
        return sketch.into_iter().chain(press).chain(typing(rows)).collect();
    }
    press.into_iter().chain(picks(cad, name, a).into_iter().map(Step::At)).chain(typing(rows)).collect()
}

/// The values are typed one after another.
pub fn typing(rows: usize) -> impl Iterator<Item = Step> {
    (0..rows).map(Step::Type)
}

/// A value of the card.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    /// So long it is being typed; None: still empty.
    pub typed: Option<f32>,
}

/// What is set for a feature, as in its PropertyManager.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub rows: Vec<Row>,
    /// What was picked for it, as "Edges: 3".
    pub picked: Option<(String, usize)>,
    /// The icon of a plugin: its folder and name.
    pub icon: Option<(std::path::PathBuf, String)>,
    /// So many of them so far.
    pub clicked: usize,
    pub open: bool,
    /// Its tick was clicked.
    pub done: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Length,
    Angle,
    Plain,
}

/// What is set for features, in the order of a PropertyManager.
const KEYS: [(&str, &str, Unit); 58] = {
    use Unit::*;
    [
        ("kind", "Type", Plain),
        ("type", "Type", Plain),
        ("shape", "Type", Plain),
        ("profile", "Profile", Plain),
        ("path", "Path", Plain),
        ("op", "Operation", Plain),
        ("end", "End Condition", Plain),
        ("standard", "Standard", Plain),
        ("size", "Size", Plain),
        ("top_washer", "Top Washer", Plain),
        ("bottom_washer", "Bottom Washer", Plain),
        ("nut", "Nut", Plain),
        ("depth", "Depth", Length),
        ("depth2", "Depth, Direction 2", Length),
        ("radius", "Radius", Length),
        ("end_radius", "End Radius", Length),
        ("diameter", "Diameter", Length),
        ("distance", "Distance", Length),
        ("distance2", "Distance 2", Length),
        ("offset", "Offset", Length),
        ("length", "Length", Length),
        ("width", "Width", Length),
        ("height", "Height", Length),
        ("d1", "Distance 1", Length),
        ("d2", "Distance 2", Length),
        ("angle_deg", "Angle", Angle),
        ("angle2_deg", "Angle, Direction 2", Angle),
        ("taper_deg", "Taper", Angle),
        ("thickness", "Thickness", Length),
        ("spacing", "Spacing", Length),
        ("count", "Instances", Plain),
        ("spacing2", "Spacing 2", Length),
        ("count2", "Instances 2", Plain),
        ("pitch", "Pitch", Length),
        ("revolutions", "Revolutions", Plain),
        ("factor", "Scale Factor", Plain),
        ("scale_pct", "Scale (%)", Plain),
        ("stiffness", "Stiffness", Plain),
        ("damping", "Damping", Plain),
        ("wire", "Wire", Length),
        ("coils", "Coils", Plain),
        ("free_length", "Free Length", Length),
        ("value", "Value", Length),
        ("duration", "Duration (s)", Plain),
        ("hz", "Frequency (Hz)", Plain),
        ("time", "Time (s)", Plain),
        ("gap", "Gap", Length),
        ("draft_deg", "Draft", Angle),
        ("thin", "Thin Feature", Length),
        ("hole", "Hole", Length),
        ("hole_depth", "Hole Depth", Length),
        ("fins", "Fins", Plain),
        ("overhang", "Overhang", Length),
        ("clearance", "Clearance", Length),
        ("slot", "Slot", Length),
        ("rib", "Rib", Length),
        ("head_diameter", "Head Diameter", Length),
        ("corner", "Corner", Plain),
    ]
};
/// A card has room for so many, and nobody wants to watch more.
const MOST_ROWS: usize = 4;

/// A value as it is typed.
fn typed(v: &Value, unit: Unit) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() && s.chars().count() < 24 => Some(in_words(s)),
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()).map(|v| match unit {
            Unit::Length => crate::units::len(v),
            Unit::Angle => format!("{}°", (v * 100.0).round() / 100.0),
            Unit::Plain => format!("{}", (v * 1000.0).round() / 1000.0),
        }),
        _ => None,
    }
}

/// The rows of these parameters, those inside others as well.
fn rows(a: &Value) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for (key, label, unit) in KEYS {
        // What has no length: a ratio, a speed, a force.
        let unit = match (key, a["kind"].as_str()) {
            ("value", Some("angle")) => Unit::Angle,
            ("value", Some("rotary" | "linear" | "force" | "torque" | "oscillating")) => Unit::Plain,
            _ => unit,
        };
        let inside = || ["params", "how", "more", "profile"].into_iter().map(|k| &a[k]).find(|v| v.is_object()).map_or(&Value::Null, |v| &v[key]);
        // (Of a flange, "end" is how far from the end of the edge.)
        let has = |v: &Value| if key == "end" && v.is_number() { None } else { typed(v, unit) };
        let value = has(&a[key]).or_else(|| has(inside())).map(|v| apart(&v));
        if let Some(value) = value.filter(|_| out.len() < MOST_ROWS && !out.iter().any(|r| r.label == label)) {
            out.push(Row { label: label.into(), value, typed: None });
        }
    }
    out
}

/// The card of a command; None if it has nothing to set.
pub fn card(cad: &Cad, name: &str, a: &Value) -> Option<Card> {
    if cad.in_drawing {
        return None;
    }
    let row = |label: &str, value: String| Row { label: label.into(), value, typed: None };
    let of = |k: &str| a[k].as_str().unwrap_or_default().to_string();
    let plugin = crate::plugins::tools::find(name);
    let own;
    let mut title = button(name, a);
    let args = a;
    let a = match name {
        // (What the button makes of its sketch.)
        "box" => {
            own = serde_json::json!({ "end": "blind", "depth": a["size"][2] });
            &own
        }
        "cylinder" => {
            own = serde_json::json!({ "end": "blind", "depth": a["height"] });
            &own
        }
        "extrude" if a["end"].is_null() => {
            let mut o = a.clone();
            o["end"] = "blind".into();
            own = o;
            &own
        }
        "add_feature" => inner(&a["kind"])?,
        // As one double-clicks it in the tree.
        "edit_feature" => {
            title = Some(of("name"));
            inner(&a["changes"]).filter(|v| v.is_object()).unwrap_or(&a["changes"])
        }
        "revolve" | "fillet" | "chamfer" | "shell" | "hole" | "linear_pattern" | "circular_pattern" | "mirror" | "reference_plane" | "add_mate" | "component_pattern" | "add_motor" | "add_spring" | "add_force" | "add_motion_key" | "insert_hardware" | "smart_fasteners" | "extrude" => a,
        _ => &Value::Null,
    };
    let rows = match name {
        "set_dimension" => {
            title = Some("Modify".into());
            let length = cad.doc.dims().iter().any(|d| d.length && d.name == of("name"));
            vec![row(&of("name"), typed(&args["value"], if length { Unit::Length } else { Unit::Plain }).unwrap_or_default())]
        }
        "insert_component" => vec![row("Part", stem(&of("path")))],
        "library_items" => vec![row("Part", shelf(args)?.1.label)],
        // What was given for the inputs of its dialog, by their labels.
        _ if plugin.is_some() => {
            let c = plugin.map(|p| p.1)?;
            let given = c.inputs.iter().filter(|i| !i.picked() && !i.group()).filter_map(|i| {
                let v = typed(&args[i.id.as_str()], Unit::Plain)?;
                Some(row(if i.label.is_empty() { &i.id } else { &i.label }, if args[i.id.as_str()].is_number() && !i.unit.is_empty() { format!("{v} {}", i.unit) } else { v }))
            });
            given.take(MOST_ROWS).collect()
        }
        _ if a.is_null() => return None,
        _ => rows(a),
    };
    let rows: Vec<Row> = rows.into_iter().filter(|r| !r.value.is_empty()).collect();
    let many = [("edges", "Edges"), ("faces", "Faces"), ("positions", "Positions"), ("features", "Features"), ("sketches", "Sketches"), ("components", "Components")];
    let mut picked = many.into_iter().find_map(|(k, l)| Some((l.to_string(), a[k].as_array()?.len())).filter(|x| x.1 > 0));
    if name == "add_mate" {
        picked = Some(("Mate Selections".into(), ["a", "b", "c", "d"].into_iter().filter(|k| args[k].is_object()).count()));
    }
    let plugin = crate::plugins::tools::find(name);
    if let Some((_, c)) = &plugin {
        picked = c.inputs.iter().filter(|i| i.picked()).find_map(|i| Some((if i.label.is_empty() { i.id.clone() } else { i.label.clone() }, args[i.id.as_str()].as_array()?.len())).filter(|x| x.1 > 0));
    }
    let icon = plugin.map(|(p, c)| (p.dir, if c.icon.is_empty() { p.manifest.icon } else { c.icon }));
    Some(Card { title: title?, rows, picked, icon, clicked: 0, open: false, done: false })
}

/// "Block" of "/home/me/Block.mcpart".
fn stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map_or(String::new(), |s| s.to_string_lossy().chars().take(23).collect())
}

/// "SquareTube": "Square Tube".
fn apart(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_uppercase() && out.ends_with(|l: char| l.is_lowercase()) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// "through_all": "Through All".
fn in_words(s: &str) -> String {
    if s.chars().any(|c| c.is_uppercase() || c.is_ascii_digit()) {
        return s.into();
    }
    s.split('_').map(|w| w.chars().next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + &w[f.len_utf8()..])).collect::<Vec<_>>().join(" ")
}

/// Something in the model that was clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Edge(Vec<DVec3>),
    Face(Vec<[DVec3; 3]>),
    Dot(DVec3),
    Row(String),
}

/// What is at a point that was clicked. `dot`: the point itself is meant.
pub fn picked(cad: &Cad, p: DVec3, dot: bool) -> Pick {
    let size = cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b));
    if dot {
        return Pick::Dot(p);
    }
    let off = |a: DVec3, b: DVec3| {
        let d = b - a;
        p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0))
    };
    let edge = cad.out.edges.iter().map(|e| (e.points.windows(2).map(|w| off(w[0], w[1])).fold(f64::MAX, f64::min), e)).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((d, e)) = edge.filter(|e| e.0 < 1e-3 * size) {
        let _ = d;
        return Pick::Edge(e.points.clone());
    }
    // The triangle it is on, and the face that is of.
    let m = &cad.out.mesh;
    let corner = |t: usize| [0, 1, 2].map(|k| bevy::math::Vec3::from(m.positions[m.indices[t * 3 + k] as usize]).as_dvec3());
    let mut best = (2e-3 * size, None);
    for t in 0..m.tri_face.len() {
        let [a, b, c] = corner(t);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let d = (p - a).dot(n).abs();
        let inside = [(a, b), (b, c), (c, a)].iter().all(|(x, y)| (*y - *x).cross(p - *x).dot(n) >= -1e-3 * size * (*y - *x).length());
        if n != DVec3::ZERO && inside && d < best.0 {
            best = (d, Some(m.tri_face[t]));
        }
    }
    match best.1 {
        Some(f) => Pick::Face((0..m.tri_face.len()).filter(|t| m.tri_face[*t] == f).take(40_000).map(corner).collect()),
        None => Pick::Dot(p),
    }
}

/// The same for the others: most buttons have the name of what they make.
fn extra_button(k: ExtraKind, v: Option<&Value>) -> String {
    use SurfOp as S;
    let inner = v.and_then(|v| v.as_object()?.values().next());
    match k {
        ExtraKind::PlaneAngle | ExtraKind::PlaneMid | ExtraKind::PlaneNormal => "Plane",
        ExtraKind::TaperHelix => "Tapered Helix/ Spiral",
        ExtraKind::LoftedBend => "Lofted Bend",
        ExtraKind::FlatPattern => "Flatten",
        ExtraKind::SurfaceExtrude => "Extruded Surface",
        ExtraKind::EdgeFlange if inner.is_some_and(|v| v["angle_deg"].as_f64().is_some_and(|a| a >= 179.0)) => "Hem",
        ExtraKind::Surf(op) => match op {
            S::Revolve => "Revolved Surface",
            S::Sweep => "Swept Surface",
            S::Loft => "Lofted Surface",
            S::Boundary => "Boundary Surface",
            S::Fill => "Filled Surface",
            S::Planar => "Planar Surface",
            S::Offset => "Offset Surface",
            S::Knit => "Knit Surface",
            S::Extend => "Extend Surface",
            S::Trim => "Trim Surface",
            S::Untrim => "Untrim Surface",
            S::MidSurface => "Mid Surface",
            S::CutWith => "Cut With Surface",
            S::ThickenCut => "Thickened Cut",
            S::Ruled | S::ReplaceFace | S::Freeform | S::Radiate => op.label(),
        },
        k => k.label(),
    }
    .into()
}

/// What is written on the button that makes a feature like this one.
pub fn label_of(kind: &FeatureKind) -> Option<String> {
    use FeatureKind as K;
    let name = match kind {
        K::Extrude { cut: false, .. } => "Extruded Boss/Base",
        K::Extrude { .. } => "Extruded Cut",
        K::Revolve { cut: false, .. } => "Revolved Boss/Base",
        K::Revolve { .. } => "Revolved Cut",
        K::Sweep { cut: false, .. } => "Swept Boss/Base",
        K::Sweep { .. } => "Swept Cut",
        K::Loft { cut: false, .. } => "Lofted Boss/Base",
        K::Loft { .. } => "Lofted Cut",
        K::Hole { .. } => "Hole Wizard",
        K::LinearPattern { .. } => "Linear Pattern",
        K::CircularPattern { .. } => "Circular Pattern",
        K::CopyBody { .. } => "Move/Copy Body",
        K::Fillet { .. } | K::Chamfer { .. } | K::Shell { .. } | K::Split { .. } | K::Mirror { .. } => kind.base_name(),
        K::Extra(e) => return Some(extra_button(e.kind(), serde_json::to_value(e).ok().as_ref())),
        K::RefPlane { .. } => "Plane",
        K::Helix { .. } => "Helix/ Spiral",
        K::Sketch { .. } => "Sketch",
    };
    Some(name.into())
}

/// The ways the flat faces look that this point is on; none if it is on none.
pub fn facing(cad: &Cad, p: DVec3) -> Vec<DVec3> {
    let size = cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b));
    let near = 1e-4 * size;
    let flat: Vec<bool> = cad.out.faces.iter().map(|f| f.planar && (p - f.center).dot(f.normal).abs() < near).collect();
    let m = &cad.out.mesh;
    let mut on: Vec<usize> = vec![];
    for (t, f) in m.tri_face.iter().enumerate() {
        if !flat.get(*f).copied().unwrap_or(false) || on.contains(f) {
            continue;
        }
        let [a, b, c] = [0, 1, 2].map(|k| bevy::math::Vec3::from(m.positions[m.indices[t * 3 + k] as usize]).as_dvec3());
        let n = cad.out.faces[*f].normal;
        // Inside, or within a hair of it.
        let side = |a: DVec3, b: DVec3| (b - a).cross(p - a).dot(n) / (b - a).length().max(1e-12);
        let s = [side(a, b), side(b, c), side(c, a)];
        if s.iter().all(|x| *x > -near) || s.iter().all(|x| *x < near) {
            on.push(*f);
        }
    }
    on.into_iter().map(|f| cad.out.faces[f].normal).collect()
}

/// Picks shown for one command: one is enough to see what it is about, and
/// more than a few only take time.
pub const MOST_PICKS: usize = 4;

/// What is written on the button of a command.
pub fn button(name: &str, a: &Value) -> Option<String> {
    let cut = a["cut"] == true;
    Some(
        match name {
            "create_sketch" => "Sketch",
            "extrude" | "box" | "cylinder" => if cut { "Extruded Cut" } else { "Extruded Boss/Base" },
            "revolve" => if cut { "Revolved Cut" } else { "Revolved Boss/Base" },
            "fillet" => "Fillet",
            "chamfer" => "Chamfer",
            "shell" => "Shell",
            "hole" => "Hole Wizard",
            "linear_pattern" => "Linear Pattern",
            "circular_pattern" => "Circular Pattern",
            "mirror" => "Mirror",
            "reference_plane" => "Plane",
            "insert_component" => "Insert Components",
            "insert_hardware" => "Design Library",
            "smart_fasteners" => "Smart Fasteners",
            "add_mate" => "Mate",
            "move_component" => "Move Component",
            "component_pattern" => match a["kind"].as_str() {
                Some("circular") => "Circular Component Pattern",
                Some("follow") => "Pattern Driven Component Pattern",
                _ => "Linear Component Pattern",
            },
            "add_motor" | "add_spring" | "add_force" | "add_motion_key" | "run_motion" | "motion_analysis" => "Motion Study",
            "drawing_view" => match a["kind"].as_str() {
                Some("section") => "Section View",
                Some("detail") => "Detail View",
                _ => "Model View",
            },
            "drawing_note" => "Note",
            "drawing_line" => "Line",
            "add_feature" => return feature_button(a),
            // The shelf with the parts of a plugin.
            "library_items" => return shelf(a).and_then(|(p, _)| crate::plugins::library::title(&p)),
            n => return crate::plugins::tools::find(n).map(|(_, c)| c.title),
        }
        .to_string(),
    )
}

fn shelf(a: &Value) -> Option<(crate::plugins::Plugin, crate::plugins::library::Item)> {
    crate::plugins::library::find(a["plugin"].as_str(), a["item"].as_str()?).ok()
}

/// The button of a feature given by its parameters.
fn feature_button(a: &Value) -> Option<String> {
    let kind = &a["kind"];
    let (k, v) = kind.as_object()?.iter().next()?;
    let cut = v["cut"] == true;
    Some(
        match k.as_str() {
            "Extra" => {
                let (name, inner) = v.as_object()?.iter().next()?;
                // The kind whose empty feature is written so.
                let like = |k: &ExtraKind| serde_json::to_value(k.draft()).is_ok_and(|d| d.get(name.as_str()).is_some_and(|d| *name != "Surf" || d["op"] == inner["op"]));
                return crate::mcp::tools::extra_kinds().into_iter().find(like).map(|k| extra_button(k, Some(v)));
            }
            "Sweep" => if cut { "Swept Cut" } else { "Swept Boss/Base" },
            "Loft" => if cut { "Lofted Cut" } else { "Lofted Boss/Base" },
            "Extrude" => if cut { "Extruded Cut" } else { "Extruded Boss/Base" },
            "Revolve" => if cut { "Revolved Cut" } else { "Revolved Boss/Base" },
            "Hole" => "Hole Wizard",
            "LinearPattern" => "Linear Pattern",
            "CircularPattern" => "Circular Pattern",
            "CopyBody" => "Move/Copy Body",
            "RefPlane" => "Plane",
            "Helix" => "Helix/ Spiral",
            k => k,
        }
        .to_string(),
    )
}

/// What the tag says while it is done: the command, in words.
pub fn words(name: &str, a: &Value) -> String {
    let of = |k: &str| a[k].as_str().unwrap_or_default().to_string();
    if let Some(b) = button(name, a) {
        return b;
    }
    match name {
        "edit_feature" | "set_dimension" => format!("Editing {}", of("name")),
        "delete_feature" | "delete_component" | "delete_mate" => format!("Deleting {}", of("name")),
        "rename_feature" => format!("Renaming {}", of("name")),
        "make_drawing" => "Drawing".into(),
        "get_state" | "render_view" | "list_faces" | "list_edges" | "get_feature" | "list_dimensions" => "Looking at the model".into(),
        "measure" | "mass_properties" | "check_interference" => "Measuring".into(),
        "skill" | "guide" | "list_commands" | "describe_command" => "Reading the guide".into(),
        _ => {
            let w = name.replace('_', " ");
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
        }
    }
}

/// A point of a face or an edge as the tools take them: [x, y, z] or an index.
fn face(cad: &Cad, v: &Value) -> Option<DVec3> {
    point(v).or_else(|| crate::mcp::point_on_face(cad, v.as_u64()? as usize))
}

fn edge(cad: &Cad, v: &Value) -> Option<DVec3> {
    point(v).or_else(|| {
        let e = cad.out.edges.get(v.as_u64()? as usize)?;
        e.points.get(e.points.len() / 2).map(|p| if e.points.len() == 2 { (e.points[0] + e.points[1]) / 2.0 } else { *p })
    })
}

fn point(v: &Value) -> Option<DVec3> {
    let l = v.as_array().filter(|l| l.len() == 3)?;
    let p = DVec3::new(l[0].as_f64()?, l[1].as_f64()?, l[2].as_f64()?);
    (p.is_finite() && p.abs().max_element() < 1e7).then_some(p)
}

fn component(cad: &Cad, name: &str) -> Option<DVec3> {
    let asm = cad.asm.as_ref()?;
    let c = asm.a.comps.iter().find(|c| asm.a.comp_name(c.id).eq_ignore_ascii_case(name))?;
    crate::assembly::middle_of(asm, c.id)
}

/// An object like {"face": ..}, {"edge": ..}, {"component": .., "plane": ..},
/// or the name of a plane.
fn thing(cad: &Cad, v: &Value) -> Option<DVec3> {
    face(cad, &v["face"]).or_else(|| edge(cad, &v["edge"])).or_else(|| component(cad, v["component"].as_str()?)).or_else(|| crate::mcp::tools::plane_of(cad, v).map(|f| f.origin))
}

/// The parameters in {"Extra": {"Dome": {..}}} or {"Sweep": {..}}.
fn inner(kind: &Value) -> Option<&Value> {
    let v = kind.as_object()?.values().next()?;
    let m = v.as_object()?;
    Some(m.values().next().filter(|x| m.len() == 1 && x.is_object()).unwrap_or(v))
}

/// The places one parameter of a feature names: sketches and features in the
/// tree, faces, edges and points of the model.
fn named(cad: &Cad, key: &str, v: &Value, out: &mut Vec<Place>) {
    let is = |list: &[&str]| list.contains(&key);
    let all = v.as_array().filter(|l| point(v).is_none() && !l.is_empty()).cloned().unwrap_or_else(|| vec![v.clone()]);
    for v in &all {
        if is(&["edge", "edges"]) {
            out.extend(edge(cad, v).map(Place::Spot));
        } else if is(&["face", "faces", "faces1", "faces2", "bends", "fixed"]) {
            out.extend(face(cad, v).map(Place::Spot));
        } else if is(&["at", "point", "origin"]) {
            out.extend(point(v).or_else(|| point(&v["At"])).map(Place::Spot));
        } else if let Ok(PlaneRef::Std(p)) = serde_json::from_value::<PlaneRef>(v.clone()) {
            // (A plane that divides a body.)
            out.push(Place::Row(plane_name(p).into()));
        } else if is(&["plane", "base", "neutral", "boundary"]) {
            let std = match v.as_str().unwrap_or_default().to_lowercase().trim_end_matches(" plane") {
                "front" => Some(StdPlane::Front),
                "top" => Some(StdPlane::Top),
                "right" => Some(StdPlane::Right),
                _ => None,
            };
            out.extend(std.map(|p| Place::Row(plane_name(p).into())).or_else(|| thing(cad, v).map(Place::Spot)));
        } else if is(&["sketch", "sketches", "sketches2", "profile", "profiles", "path", "guides", "centerline", "tool", "from", "to", "one", "two", "curve", "curves", "features", "coords", "onto"]) {
            // By name or id; or inside, as {"Sketch": ..}.
            let v = v.as_object().and_then(|m| m.values().next()).unwrap_or(v);
            let id = |f: &mendy_document::Feature| v.is_u64() && serde_json::to_value(f.id).is_ok_and(|i| i == *v);
            out.extend(cad.doc.features.iter().find(|f| v.as_str() == Some(&f.name) || id(f)).map(|f| Place::Row(f.name.clone())));
        }
    }
}

/// The places a command picks, in the model or the tree. `a` as
/// `mcp::tools::prepared` gives them.
pub fn picks(cad: &Cad, name: &str, a: &Value) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    let spot = |p: Option<DVec3>| p.map(Place::Spot);
    let list = |k: &str| a[k].as_array().cloned().unwrap_or_default();
    // Changes of what there is begin in the tree.
    if matches!(name, "edit_feature" | "set_dimension" | "delete_feature" | "rename_feature" | "suppress_feature" | "show_feature" | "add_relations" | "repair_sketch" | "plugin_feature" | "delete_mate") {
        let n = a["name"].as_str().or(a["sketch"].as_str()).unwrap_or_default();
        let n = n.rsplit('@').next().unwrap_or(n);
        return if n.is_empty() { out } else { vec![Place::Row(n.to_string())] };
    }
    if cad.in_drawing {
        let at = a["at"].as_array().filter(|l| l.len() == 2).and_then(|l| Some(DVec2::new(l[0].as_f64()?, l[1].as_f64()?)));
        return at.map(Place::Sheet).into_iter().collect();
    }
    for n in list("features") {
        out.extend(n.as_str().map(|n| Place::Row(n.to_string())));
    }
    match name {
        "reference_plane" => out.extend(spot(crate::mcp::tools::plane_of(cad, &a["base"]).map(|f| f.origin))),
        // What a feature is made of, wherever it says so.
        "add_feature" => {
            for (k, v) in inner(&a["kind"]).and_then(|v| v.as_object()).into_iter().flatten() {
                named(cad, k, v, &mut out);
                if let (true, Some(m)) = (matches!(k.as_str(), "how" | "more"), v.as_object()) {
                    m.iter().for_each(|(k, v)| named(cad, k, v, &mut out));
                }
            }
        }
        // (Of a part on the shelf: where it is put.)
        "library_items" => {
            out.extend(spot(point(&a["at"])));
            out.extend(spot(a["at"]["component"].as_str().and_then(|n| component(cad, n))));
        }
        "insert_component" => {}
        _ => {
            for k in ["hole", "position", "base", "center"] {
                out.extend(spot(point(&a[k])));
            }
            for v in list("positions") {
                out.extend(spot(point(&v)));
            }
            for v in list("edges") {
                out.extend(spot(edge(cad, &v)));
            }
            for v in list("faces") {
                out.extend(spot(face(cad, &v)));
            }
            for k in ["a", "b", "direction", "axis", "plane"] {
                if a[k].is_object() {
                    out.extend(spot(thing(cad, &a[k])));
                }
            }
            for v in list("components").iter().chain([&a["component"]]) {
                out.extend(spot(v.as_str().and_then(|n| component(cad, n))));
            }
            out.extend(spot(thing(cad, &a["on"])));
            // What a plugin asks to be picked.
            if let Some((_, c)) = crate::plugins::tools::find(name) {
                for v in c.inputs.iter().filter(|i| i.picked()).filter_map(|i| a[i.id.as_str()].as_array()).flatten() {
                    out.extend(point(v).map(Place::Spot).or_else(|| Some(Place::Row(v.as_str()?.to_string()))));
                }
            }
            if matches!(name, "delete_component") {
                out.extend(spot(a["name"].as_str().and_then(|n| component(cad, n))));
            }
        }
    }
    out.dedup();
    out.truncate(MOST_PICKS);
    out
}
