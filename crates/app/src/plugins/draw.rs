//! Drawings made by plugins: an answer
//!
//! ```json
//! {"ok": true, "message": "2 sheets", "drawing": {"name": "Plans", "steps": [
//!   {"tool": "drawing_sheet", "args": {"name": "General", "paper": "A3", "scale": [1, 250]}},
//!   {"tool": "drawing_view", "args": {"kind": "top", "at": [208, 175]}},
//!   {"tool": "drawing_sheet", "args": {"new": true, "name": "Zone 1"}},
//!   {"tool": "drawing_table", "args": {"at": [20, 280], "rows": [["Mark", "Qty"], ["B1", 4]]}}]}}
//! ```
//!
//! of a command with `"draws": true`. The steps are the tools the AI draws
//! with, for the model in front. They make sheets of their own: those of the
//! user stay. Run again, a sheet of the same name is made anew in its place,
//! and what the user added to it (dimensions, notes, views) is kept; one the
//! command no longer makes goes. All of it is one step to undo.

use serde_json::Value;

use crate::drawing::ai;
use crate::state::Cad;

/// What a plugin may draw with.
pub const TOOLS: &[&str] = &["drawing_sheet", "drawing_view", "drawing_note", "drawing_table", "drawing_line", "drawing_group_sheets"];

pub(super) const NOT_ALLOWED: &str = "It answered with a drawing, which its plugin.json does not allow (\"draws\": true). Nothing was drawn.";

/// Makes the drawing a command answered. What was made, in words.
pub fn apply(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, plugin: &str, command: &str, d: &Value) -> Result<String, String> {
    let steps = d["steps"].as_array().filter(|s| !s.is_empty()).ok_or("Its drawing has no steps.")?;
    for (n, s) in steps.iter().enumerate() {
        let tool = s["tool"].as_str().unwrap_or_default();
        if !TOOLS.contains(&tool) {
            return Err(format!("Step {} of the drawing: {tool} is not one of {}.", n + 1, TOOLS.join(", ")));
        }
    }
    if cad.home || cad.out.bodies.is_empty() {
        return Err("There is nothing to draw: open a part or an assembly first.".into());
    }
    let open = ai::begin_sheets(cad, &format!("{plugin}/{command}"))?;
    let run = |cad: &mut Cad, kernel: &mut mendy_kernel::Kernel| {
        for (n, s) in steps.iter().enumerate() {
            let tool = s["tool"].as_str().unwrap_or_default();
            let r = super::mcp::perform(cad, kernel, tool, if s["args"].is_object() { &s["args"] } else { &Value::Null });
            if r["isError"] == true {
                return Err(format!("Step {} of the drawing, {tool}: {}", n + 1, r["content"][0]["text"].as_str().unwrap_or("it failed")));
            }
        }
        Ok(())
    };
    let r = run(cad, kernel);
    let n = ai::end_sheets(cad, open, r.is_ok(), d["name"].as_str());
    r?;
    Ok(if n == 1 { "1 sheet, one step to undo".into() } else { format!("{n} sheets, one step to undo") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::DVec2;
    use mendy_document::drawing::{Item, Kind, Look};
    use serde_json::json;

    fn cad() -> (Cad, mendy_kernel::Kernel) {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "box", &json!({"center": [0, 0, 10], "size": [100, 60, 20]}));
        (cad, k)
    }

    fn plans(sheets: &[&str], x: f64) -> Value {
        let steps = sheets.iter().enumerate().flat_map(|(n, s)| {
            [
                json!({"tool": "drawing_sheet", "args": {"new": n > 0, "name": s, "paper": "A3", "scale": [1, 2], "title_block": {"title": s}}}),
                json!({"tool": "drawing_view", "args": {"kind": "top", "at": [x, 150]}}),
                json!({"tool": "drawing_table", "args": {"at": [20, 280], "rows": [["Mark", "Qty"], ["B1", 4]]}}),
                json!({"tool": "drawing_line", "args": {"points": [[20, 20], [60, 20]], "style": "thick"}}),
            ]
        });
        json!({"name": "Plans", "steps": steps.collect::<Vec<_>>()})
    }

    fn names(cad: &Cad) -> Vec<String> {
        cad.drawing.as_ref().unwrap().d.sheets.iter().map(|s| s.name.clone()).collect()
    }

    /// Its sheets are made, and made again in their place with what the user
    /// put on them; the user's own sheets stay.
    #[test]
    fn sheets_are_made_and_made_again() {
        let (mut cad, mut k) = cad();
        assert_eq!(apply(&mut cad, &mut k, "Steel", "plans", &plans(&["General", "Zone 1"], 200.0)).unwrap(), "2 sheets, one step to undo");
        assert_eq!(names(&cad), ["General", "Zone 1"], "nothing but what it made, in a new drawing");
        assert!(cad.in_drawing);
        let d = &mut cad.drawing.as_mut().unwrap().d;
        assert_eq!((d.name.as_str(), d.active), ("Plans", 0));
        let view = d.sheets[0].views[0].id;
        // The user's: a note on the view, and a sheet.
        let note = d.new_id();
        d.sheets[0].items.push(Item { part: None, id: note, view: Some(view), pos: DVec2::ZERO, kind: Kind::Note { text: "Mine".into(), size: 3.0, to: None, look: Look::default() } });
        d.sheets[0].title.checked = "Me".into();
        d.sheets.push(mendy_document::drawing::Sheet::new("Own"));
        let before = d.clone();
        apply(&mut cad, &mut k, "Steel", "plans", &plans(&["General", "Zone 2"], 220.0)).unwrap();
        assert_eq!(names(&cad), ["General", "Zone 2", "Own"]);
        let d = &cad.drawing.as_ref().unwrap().d;
        let s = &d.sheets[0];
        assert_eq!((s.views.len(), s.views[0].id, s.items.len()), (1, view, 3));
        assert!(s.items.iter().any(|i| i.id == note && i.view == Some(view)));
        assert_eq!((s.title.checked.as_str(), s.title.title.as_str()), ("Me", "General"));
        // One step to undo.
        assert_eq!(cad.drawing.as_ref().unwrap().undo.last(), Some(&before));
        // Another command does not touch them.
        apply(&mut cad, &mut k, "Steel", "list", &plans(&["General"], 200.0)).unwrap();
        assert_eq!(names(&cad), ["General", "Zone 2", "Own", "General (2)"]);
    }

    /// Two sheets of one name are both kept, and made again in their places.
    #[test]
    fn two_sheets_of_one_name() {
        let (mut cad, mut k) = cad();
        assert_eq!(apply(&mut cad, &mut k, "Steel", "plans", &plans(&["A", "A"], 200.0)).unwrap(), "2 sheets, one step to undo");
        assert_eq!(names(&cad), ["A", "A (2)"]);
        let d = &mut cad.drawing.as_mut().unwrap().d;
        let note = d.new_id();
        d.sheets[1].items.push(Item { part: None, id: note, view: None, pos: DVec2::ZERO, kind: Kind::Note { text: "Mine".into(), size: 3.0, to: None, look: Look::default() } });
        apply(&mut cad, &mut k, "Steel", "plans", &plans(&["A", "A"], 220.0)).unwrap();
        assert_eq!(names(&cad), ["A", "A (2)"]);
        // Beside a sheet of the user's with the name, too.
        apply(&mut cad, &mut k, "Steel", "list", &plans(&["A"], 200.0)).unwrap();
        apply(&mut cad, &mut k, "Steel", "list", &plans(&["A"], 210.0)).unwrap();
        assert_eq!(names(&cad), ["A", "A (2)", "A (3)"]);
        assert!(cad.drawing.as_ref().unwrap().d.sheets[1].items.iter().any(|i| i.id == note));
    }

    /// A step that fails leaves everything as it was.
    #[test]
    fn a_step_that_fails_changes_nothing() {
        let (mut cad, mut k) = cad();
        let mut bad = plans(&["General"], 200.0);
        bad["steps"][1]["args"]["kind"] = "sideways".into();
        let e = apply(&mut cad, &mut k, "Steel", "plans", &bad).unwrap_err();
        assert!(e.starts_with("Step 2 of the drawing, drawing_view"), "{e}");
        assert!(cad.drawing.is_none() && !cad.in_drawing);
        apply(&mut cad, &mut k, "Steel", "plans", &plans(&["General"], 200.0)).unwrap();
        let was = cad.drawing.as_ref().unwrap().d.clone();
        apply(&mut cad, &mut k, "Steel", "plans", &bad).unwrap_err();
        assert_eq!(cad.drawing.as_ref().unwrap().d, was);
        bad["steps"][0]["tool"] = "save_document".into();
        assert!(apply(&mut cad, &mut k, "Steel", "plans", &bad).unwrap_err().contains("is not one of"));
    }
}
