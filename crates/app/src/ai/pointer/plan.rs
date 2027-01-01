//! Where the pointer goes for a command: to its button, then to what it is
//! done to.

use bevy::math::{DVec2, DVec3, Vec2};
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

    /// Where the model or the sheet is drawn, rather than a button.
    pub fn in_view(&self) -> bool {
        matches!(self, Place::Spot(_) | Place::Sheet(_) | Place::View(_))
    }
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
            "insert_hardware" => "Hardware",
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
            "add_feature" => return feature_button(a),
            _ => return None,
        }
        .to_string(),
    )
}

/// The button of a feature given by its parameters: the one whose name is
/// that of its kind.
fn feature_button(a: &Value) -> Option<String> {
    let kind = &a["kind"];
    let (k, v) = kind.as_object()?.iter().next()?;
    let k = match (k.as_str(), v.as_object().and_then(|m| m.iter().next())) {
        ("Extra", Some((inner, _))) => inner.as_str(),
        (k, _) => k,
    };
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let cut = v["cut"] == true;
    let want = match k {
        "Sweep" => plain(if cut { "Swept Cut" } else { "Swept Boss/Base" }),
        "Loft" => plain(if cut { "Lofted Cut" } else { "Lofted Boss/Base" }),
        "Extrude" => plain(if cut { "Extruded Cut" } else { "Extruded Boss/Base" }),
        "Revolve" => plain(if cut { "Revolved Cut" } else { "Revolved Boss/Base" }),
        k => plain(k),
    };
    crate::search::everything().into_iter().find(|e| plain(&e.label) == want).map(|e| e.label)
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

/// The middle of what is drawn in a sketch.
pub fn sketch_middle(cad: &Cad, name: &str) -> Option<DVec3> {
    let f = cad.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(name))?;
    let (frame, sk) = (cad.out.frames.get(&f.id)?, cad.doc.sketch(f.id)?);
    let (e, _) = sk.live_entities().find(|(_, e)| !e.construction && e.reference.is_none())?;
    let l = crate::scene::entity_polyline(sk, e);
    l.get(l.len() / 2).map(|p| frame.to_world(*p))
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

/// The places a command picks, in the model or the tree. `a` as
/// `mcp::tools::prepared` gives them.
pub fn picks(cad: &Cad, name: &str, a: &Value) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    let spot = |p: Option<DVec3>| p.map(Place::Spot);
    let list = |k: &str| a[k].as_array().cloned().unwrap_or_default();
    // Changes of what there is begin in the tree.
    if matches!(name, "edit_feature" | "set_dimension" | "delete_feature" | "rename_feature" | "suppress_feature" | "show_feature" | "add_relations" | "repair_sketch") {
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
        "create_sketch" => out.extend(spot(crate::mcp::tools::plane_of(cad, &a["plane"]).map(|f| f.origin))),
        "extrude" | "revolve" => out.extend(spot(a["sketch"].as_str().and_then(|s| sketch_middle(cad, s)))),
        "reference_plane" => out.extend(spot(crate::mcp::tools::plane_of(cad, &a["base"]).map(|f| f.origin))),
        "box" => out.extend(spot(point(&a["center"]).or_else(|| point(&a["corner"])))),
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
            if matches!(name, "delete_component") {
                out.extend(spot(a["name"].as_str().and_then(|n| component(cad, n))));
            }
        }
    }
    out.dedup();
    out.truncate(MOST_PICKS);
    out
}
