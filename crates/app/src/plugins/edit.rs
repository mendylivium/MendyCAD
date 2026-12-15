//! A plugin that changes the open part: its answer `"edit": {"steps": [...]}`
//! is made with Mendy's modelling commands, as the AI uses them, as one step
//! to undo; if a step fails, the part is left as it was. And what the user
//! picks for it: faces, edges, bodies, features and planes, sent as what
//! they are and a point on them, which the steps can pick them by again.

use bevy::math::DVec3;
use mendy_document::{FeatureKind, StdPlane};
use serde_json::{Value, json};

use crate::state::{Cad, Sel};

/// What a plugin may do to the open part: modelling, not files or documents.
pub fn allowed(tool: &str) -> bool {
    super::PART_TOOLS.contains(&tool) || tool == "delete_feature"
}

/// The steps made in the part in front, as one step to undo. Gives how many
/// were made; on an error nothing is changed.
pub fn apply(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, steps: &[Value]) -> Result<usize, String> {
    if cad.home || cad.in_drawing || cad.in_assembly() {
        return Err("It changes a part: open one in front, then run it again.".into());
    }
    if cad.sketch.is_some() || cad.pm.is_some() {
        return Err("Finish the current sketch or command first, then run it again.".into());
    }
    if let Some(at) = steps.iter().position(|s| !allowed(s["tool"].as_str().unwrap_or_default())) {
        return Err(format!("Step {} ({}): a plugin may not use this command. Nothing was changed.", at + 1, steps[at]["tool"].as_str().unwrap_or("no tool")));
    }
    if cad.needs_rebuild {
        crate::commands::rebuild(cad, kernel);
    }
    // Room for the steps: the oldest go first, as they would anyway.
    while cad.undo.len() > 150 {
        cad.undo.pop_front();
    }
    let (doc, undo, redo, dirty) = (cad.doc.clone(), cad.undo.len(), cad.redo.clone(), cad.dirty_file);
    for (at, step) in steps.iter().enumerate() {
        let tool = step["tool"].as_str().unwrap_or_default();
        let args = if step["args"].is_null() { json!({}) } else { step["args"].clone() };
        let v = super::mcp::perform(cad, kernel, tool, &args);
        if v.get("isError").is_some() {
            let why = v["content"][0]["text"].as_str().unwrap_or("it failed").to_string();
            cad.doc = doc;
            cad.undo.truncate(undo);
            cad.redo = redo;
            cad.dirty_file = dirty;
            cad.needs_rebuild = true;
            crate::commands::rebuild(cad, kernel);
            return Err(format!("Step {} ({tool}) could not be made: {why}\nNothing was changed.", at + 1));
        }
    }
    // One step to undo: back to the part as it was before the first.
    cad.undo.truncate(undo);
    if cad.doc != doc {
        cad.undo.push_back(doc);
        cad.redo.clear();
        cad.dirty_file = true;
    }
    Ok(steps.len())
}

/// What kind of thing a pick is, as a plugin names it.
pub fn kind(cad: &Cad, s: &Sel) -> Option<&'static str> {
    Some(match s {
        Sel::Face(_) => "face",
        Sel::Edge(_) => "edge",
        Sel::Body(_) => "body",
        Sel::Plane(_) => "plane",
        Sel::Feature(id) if cad.doc.get(*id).is_some_and(|f| matches!(f.kind, FeatureKind::Sketch { .. })) => "sketch",
        Sel::Feature(_) => "feature",
        _ => return None,
    })
}

/// Whether an input with this filter takes it: none means faces and edges;
/// "feature" takes sketches too.
pub fn suits(filter: &[String], kind: &str) -> bool {
    if filter.is_empty() {
        return matches!(kind, "face" | "edge");
    }
    filter.iter().any(|f| f.eq_ignore_ascii_case(kind) || f.eq_ignore_ascii_case("feature") && kind == "sketch")
}

/// A pick as a plugin is sent it: kind, name, a point on it, and more.
pub fn value(cad: &Cad, s: &Sel) -> Value {
    let (name, about) = super::mcp::describe(cad, s);
    let kind = kind(cad, s).unwrap_or("other");
    let mut v = match s {
        Sel::Face(_) => about["face"].clone(),
        Sel::Edge(_) => about["edge"].clone(),
        _ => json!({}),
    };
    if !v.is_object() {
        v = json!({});
    }
    v["kind"] = kind.into();
    v["name"] = name.into();
    match s {
        Sel::Face(i) => {
            if let Some(p) = super::mcp::point_on_face(cad, *i) {
                v["point"] = xyz(p);
            }
        }
        Sel::Edge(_) => v["point"] = v["middle"].clone(),
        Sel::Body(i) => v["index"] = (*i).into(),
        _ => {}
    }
    v
}

fn xyz(p: DVec3) -> Value {
    let r = |x: f64| (x * 1e4).round() / 1e4;
    json!([r(p.x), r(p.y), r(p.z)])
}

/// What an AI gives for a pick, found: a point [x, y, z] on a face or an
/// edge (as the input takes), a name of a feature, body or plane, or
/// {"face": point}, {"edge": point}, {"feature": name}, {"body": name}.
pub fn resolve(cad: &Cad, filter: &[String], v: &Value) -> Result<Sel, String> {
    let point = |v: &Value| v.as_array().filter(|a| a.len() == 3 && a.iter().all(Value::is_number)).is_some();
    let named = |n: &str| -> Result<Sel, String> {
        let n = n.trim();
        let plane = match n.to_lowercase().trim_end_matches(" plane") {
            "front" => Some(StdPlane::Front),
            "top" => Some(StdPlane::Top),
            "right" => Some(StdPlane::Right),
            _ => None,
        };
        if let Some(p) = plane {
            return Ok(Sel::Plane(p));
        }
        if let Some(f) = cad.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(n)) {
            return Ok(Sel::Feature(f.id));
        }
        if let Some(b) = (0..cad.out.bodies.len()).find(|b| cad.body_name(*b).eq_ignore_ascii_case(n)) {
            return Ok(Sel::Body(b));
        }
        Err(format!("There is no feature, body or plane named {n}."))
    };
    let sel = if point(v) {
        let edge_first = filter.iter().find(|f| matches!(f.to_lowercase().as_str(), "face" | "edge")).is_some_and(|f| f.eq_ignore_ascii_case("edge"));
        if edge_first {
            Sel::Edge(super::mcp::pick_edge(cad, v)?)
        } else {
            Sel::Face(super::mcp::pick_face(cad, v)?)
        }
    } else if let Some(n) = v.as_str() {
        named(n)?
    } else if !v["face"].is_null() {
        Sel::Face(super::mcp::pick_face(cad, &v["face"])?)
    } else if !v["edge"].is_null() {
        Sel::Edge(super::mcp::pick_edge(cad, &v["edge"])?)
    } else if let Some(n) = v["feature"].as_str().or(v["body"].as_str()).or(v["plane"].as_str()).or(v["name"].as_str()) {
        named(n)?
    } else {
        return Err(format!("{v} is not a pick: give a point [x, y, z] on a face or an edge, or a name."));
    };
    let k = kind(cad, &sel).unwrap_or("other");
    if !suits(filter, k) {
        let want = if filter.is_empty() { "faces or edges".to_string() } else { filter.join(" or ") };
        return Err(format!("{v} is a {k}; this takes {want}."));
    }
    Ok(sel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_suit_their_inputs() {
        assert!(suits(&[], "face") && suits(&[], "edge") && !suits(&[], "body"));
        let f = vec!["feature".to_string()];
        assert!(suits(&f, "sketch") && suits(&f, "feature") && !suits(&f, "face"));
        assert!(suits(&["Edge".to_string()], "edge"));
    }

    /// A plugin's edit is one step to undo, and one that fails changes nothing.
    #[test]
    fn an_edit_is_one_step_and_all_or_nothing() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let r = crate::mcp::perform(&mut cad, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        assert!(r.get("isError").is_none(), "{r}");
        let before = (cad.doc.clone(), cad.undo.len());
        let steps = vec![
            json!({"tool": "cylinder", "args": {"base": [20, 15, 10], "diameter": 10, "height": 8}}),
            json!({"tool": "fillet", "args": {"edges": [[20, 0, 10]], "radius": 2}}),
        ];
        assert_eq!(apply(&mut cad, &mut k, &steps), Ok(2));
        assert_eq!(cad.undo.len(), before.1 + 1);
        assert_eq!(cad.undo.back(), Some(&before.0));
        assert!(cad.doc.features.len() > before.0.features.len());
        // A step that fails: the steps before it are taken back too.
        let now = cad.doc.clone();
        let bad = vec![json!({"tool": "cylinder", "args": {"base": [5, 5, 10], "diameter": 6, "height": 4}}), json!({"tool": "fillet", "args": {"edges": [[500, 500, 500]], "radius": 1}})];
        let e = apply(&mut cad, &mut k, &bad).unwrap_err();
        assert!(e.contains("Step 2") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(cad.doc, now);
        assert_eq!(cad.undo.len(), before.1 + 1);
        // Files and documents are not a plugin's.
        let e = apply(&mut cad, &mut k, &[json!({"tool": "save_document", "args": {"path": "/tmp/x.mendy"}})]).unwrap_err();
        assert!(e.contains("may not"), "{e}");
    }

    #[test]
    fn picks_are_found_by_points_and_names() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "box", &json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        crate::commands::rebuild(&mut cad, &mut k);
        let top = resolve(&cad, &[], &json!([20, 15, 10])).unwrap();
        let v = value(&cad, &top);
        assert_eq!(v["kind"], "face");
        assert_eq!(v["normal"], json!([0.0, 0.0, 1.0]));
        assert!((v["point"][2].as_f64().unwrap() - 10.0).abs() < 1e-6, "{v}");
        let edge = resolve(&cad, &["edge".into()], &json!([20, 0, 10])).unwrap();
        assert_eq!(value(&cad, &edge)["kind"], "edge");
        let f = resolve(&cad, &["feature".into()], &json!("block")).unwrap();
        assert_eq!(value(&cad, &f)["name"], "Block");
        assert!(resolve(&cad, &["body".into()], &json!([20, 15, 10])).unwrap_err().contains("takes body"));
        assert_eq!(resolve(&cad, &["plane".into()], &json!("Top Plane")).unwrap(), Sel::Plane(StdPlane::Top));
    }
}
