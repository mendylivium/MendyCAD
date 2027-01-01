//! Drawings made by AI programs: sheets, views of any kind, notes.

use mendy_document::drawing::*;
use mendy_document::*;
use serde_json::Value;

use super::{Dwg, extent, isometric, standard_views};
use crate::state::Cad;

fn paper(name: &str) -> Option<Paper> {
    let n = name.trim().to_ascii_uppercase().replace(' ', "");
    Paper::ALL.into_iter().find(|p| p.label().to_ascii_uppercase().replace(' ', "") == n || format!("{p:?}").to_ascii_uppercase() == n)
}

fn with_dwg<T>(cad: &mut Cad, f: impl FnOnce(&mut Dwg, &Cad) -> Result<T, String>) -> Result<T, String> {
    let mut dwg = cad.drawing.take().ok_or("There is no drawing: use make_drawing first.")?;
    let before = dwg.d.clone();
    let out = f(&mut dwg, cad);
    if out.is_ok() && dwg.d != before {
        dwg.undo.push(before);
        dwg.redo.clear();
        dwg.dirty = true;
        dwg.sel.clear();
        dwg.laid = None;
    } else if out.is_err() {
        dwg.d = before;
    }
    cad.drawing = Some(dwg);
    out
}

/// "fr", "fr-FR": the language the program's words on the sheets get.
fn code_of(l: &str) -> Result<String, String> {
    match (crate::lang::by_code(l), l.to_lowercase().starts_with("en")) {
        (0, true) => Ok(String::new()),
        (0, false) => Err(format!("No language {l}: {}.", crate::lang::ALL.map(|a| a.1).join(", "))),
        (n, _) => Ok(crate::lang::ALL[n as usize].1.into()),
    }
}

/// A new sheet, or changes to the one in front: paper, scale, name and title block.
pub fn sheet(cad: &mut Cad, a: &Value) -> Result<Value, String> {
    let paper = match a["paper"].as_str() {
        Some(p) => Some(paper(p).ok_or(format!("No paper {p}: A4, A4 (portrait), A3, A2, A1, A0, A (ANSI), B (ANSI).",))?),
        None => None,
    };
    let scale = match a["scale"].as_array() {
        Some(s) if s.len() == 2 => Some((s[0].as_f64().unwrap_or(1.0), s[1].as_f64().unwrap_or(1.0))),
        Some(_) => return Err("scale is [paper, model], like [1, 5].".into()),
        None => None,
    };
    let language = match a["language"].as_str() {
        Some(l) => Some(code_of(l)?),
        None => None,
    };
    let format = match a["format"].as_str() {
        Some(f) => {
            let ok = std::path::Path::new(f).extension().and_then(|e| e.to_str()).is_some_and(|e| files::FORMATS.iter().any(|x| x.eq_ignore_ascii_case(e)));
            if !ok {
                return Err(format!("format {f}: the path of a saved sheet format (.{}).", FORMAT_EXT));
            }
            let text = std::fs::read_to_string(f).map_err(|e| format!("format {f}: {e}"))?;
            Some(format_from_json(&text).map_err(|e| format!("format {f}: {e}"))?)
        }
        None => None,
    };
    with_dwg(cad, |dwg, _| {
        let was = (dwg.d.active, dwg.d.sheet().paper);
        if let Some(l) = language {
            dwg.d.language = l;
        }
        if a["new"] == true {
            let first = dwg.d.sheets[0].clone();
            let name = a["name"].as_str().map(String::from).unwrap_or_else(|| format!("Sheet{}", dwg.d.sheets.len() + 1));
            let mut s = Sheet::new(&name);
            s.paper = first.paper;
            s.third_angle = first.third_angle;
            s.title = first.title.clone();
            s.format = first.format.clone();
            s.scale = first.scale;
            dwg.d.sheets.push(s);
            dwg.d.active = dwg.d.sheets.len() - 1;
        } else if let Some(n) = a["name"].as_str() {
            match dwg.d.sheets.iter().position(|s| s.name == n) {
                Some(i) => dwg.d.active = i,
                None => dwg.d.sheet_mut().name = n.into(),
            }
        }
        if let Some(f) = format {
            let now = dwg.d.sheet().paper;
            dwg.d.take_format(f, Some(now), false);
        }
        let s = dwg.d.sheet_mut();
        if let Some(p) = paper {
            s.refit(|s| s.paper = p);
        }
        if let Some(k) = scale {
            s.scale = k;
        }
        if a["clear"] == true {
            s.views.clear();
            s.items.retain(|i| i.view.is_none() && !matches!(i.kind, Kind::Balloon { .. }));
        }
        let t = &mut s.title;
        for (key, field) in [("title", &mut t.title), ("number", &mut t.number), ("company", &mut t.company), ("revision", &mut t.revision), ("drawn", &mut t.drawn), ("checked", &mut t.checked), ("material", &mut t.material), ("finish", &mut t.finish), ("notes", &mut t.notes)] {
            if let Some(v) = a["title_block"][key].as_str() {
                *field = v.into();
            }
        }
        // Another sheet or paper: all of it is seen.
        dwg.fit |= was != (dwg.d.active, dwg.d.sheet().paper);
        let s = dwg.d.sheet();
        Ok(serde_json::json!({ "language": if dwg.d.language.is_empty() { "en-US" } else { &dwg.d.language }, "sheet": s.name, "sheets": dwg.d.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), "paper": s.paper.label(), "size_mm": [s.paper.size().x, s.paper.size().y], "scale": [s.scale.0, s.scale.1] }))
    })
}

fn point3(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?))
}

fn point2(v: &Value) -> Option<DVec2> {
    let a = v.as_array()?;
    Some(DVec2::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}

fn style(s: &str) -> Option<Display> {
    Some(match s {
        "wireframe" => Display::Wireframe,
        "hidden_visible" | "hidden lines visible" => Display::HiddenVisible,
        "hidden_removed" | "hidden lines removed" => Display::HiddenRemoved,
        "shaded_edges" | "shaded with edges" => Display::ShadedEdges,
        "shaded" => Display::Shaded,
        _ => return None,
    })
}

/// The axes of a model view by its name.
fn axes(kind: &str) -> Option<(DVec3, DVec3)> {
    Some(match kind {
        "front" => (DVec3::X, DVec3::Y),
        "back" => (-DVec3::X, DVec3::Y),
        "top" => (DVec3::X, -DVec3::Z),
        "bottom" => (DVec3::X, DVec3::Z),
        "right" => (-DVec3::Z, DVec3::Y),
        "left" => (DVec3::Z, DVec3::Y),
        "isometric" | "exploded" => isometric(),
        _ => return None,
    })
}

/// What of an assembly a view shows, and what it writes on the pipes.
fn options(w: &mut View, a: &Value, names: &[String]) -> Result<(), String> {
    match a["only"].as_str() {
        Some("") => w.only = None,
        Some(n) if names.iter().any(|x| x == n) => w.only = Some(n.into()),
        Some(n) => return Err(format!("only {n}: there is no such group or route. There are: {}.", names.join(", "))),
        None => {}
    }
    w.plan = a["plan"].as_bool().unwrap_or(w.plan);
    if let Some(l) = a["labels"].as_array() {
        let mut on = PipeLabels::default();
        for x in l {
            match x.as_str() {
                Some("size") => on.size = true,
                Some("length") => on.length = true,
                Some("slope") => on.slope = true,
                Some("flow") => on.flow = true,
                _ => return Err("labels is a list of size, length, slope and flow.".into()),
            }
        }
        w.labels = on;
    }
    Ok(())
}

/// A view on the sheet in front: a model view (front, top, right, left,
/// back, bottom, isometric, exploded), a section through a point of the
/// model across a parent view, or a detail of a parent view.
pub fn view(cad: &mut Cad, a: &Value) -> Result<Value, String> {
    if let Some(n) = a["change"].as_str() {
        let names = super::groups::names(cad);
        return with_dwg(cad, |dwg, _| {
            let sheet = dwg.d.sheet().name.clone();
            let w = dwg.d.sheet_mut().views.iter_mut().find(|v| v.name == n).ok_or(format!("There is no view {n} on the sheet {sheet}."))?;
            options(w, a, &names)?;
            if let Some(s) = a["style"].as_str() {
                w.style = style(s).ok_or(format!("style {s}: wireframe, hidden_visible, hidden_removed, shaded_edges or shaded."))?;
            }
            Ok(serde_json::json!({ "view": n, "sheet": sheet }))
        });
    }
    let names = super::groups::names(cad);
    let kind = a["kind"].as_str().ok_or("Give kind: front, top, right, left, back, bottom, isometric, exploded, section or detail.")?.to_ascii_lowercase();
    let at = point2(&a["at"]).ok_or("Give at: [x, y], where the middle of the view goes on the sheet, in mm from its lower left corner.")?;
    let scale = a["scale"].as_array().filter(|s| s.len() == 2).map(|s| s[0].as_f64().unwrap_or(1.0) / s[1].as_f64().unwrap_or(1.0).max(1e-9));
    with_dwg(cad, |dwg, cad| {
        let sheet = dwg.d.sheet().clone();
        let size = sheet.paper.size();
        if at.x < 0.0 || at.y < 0.0 || at.x > size.x || at.y > size.y {
            return Err(format!("at {at} is off the sheet, which is {} x {} mm.", size.x, size.y));
        }
        let parent = || -> Result<View, String> {
            let n = a["parent"].as_str().ok_or("Give parent: the name of the view it is made from.")?;
            sheet.views.iter().find(|v| v.name == n).cloned().ok_or(format!("There is no view {n} on this sheet. Views: {}.", sheet.views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")))
        };
        let label = |dwg: &Dwg| a["label"].as_str().map(String::from).unwrap_or_else(|| dwg.d.sheet().next_letter());
        let mut w = match kind.as_str() {
            "section" => {
                let p = parent()?;
                let through = point3(&a["through"]).ok_or("Give through: [x, y, z], a point of the model the cutting line goes through.")?;
                let k = sheet.scale_of(&p);
                let (span, mid) = extent(cad, p.right, p.up);
                let q = p.flat(through);
                let reach = span.max_element() * 0.5 + 8.0 / k;
                let (from, to) = match a["cut"].as_str().unwrap_or("vertical") {
                    "horizontal" => (DVec2::new(mid.x - reach, q.y), DVec2::new(mid.x + reach, q.y)),
                    "vertical" => (DVec2::new(q.x, mid.y - reach), DVec2::new(q.x, mid.y + reach)),
                    c => return Err(format!("cut {c}: vertical or horizontal (in the parent view).")),
                };
                let n = (to - from).normalize().perp();
                let toward = at - p.to_sheet(q, k);
                let dir = if toward.dot(n) >= 0.0 { n } else { -n };
                let (r, u) = turned(p.right, p.up, dir, sheet.third_angle);
                let (_, c) = extent(cad, r, u);
                let s = scale.unwrap_or(k);
                let kind = ViewKind::Section { a: from, b: to, dir, label: label(dwg), path: vec![] };
                let mut w = dwg.d.new_view(kind, Some(p.id), r, u, at - c * s);
                w.scale = scale;
                w.free = a["aligned"].as_bool() == Some(false);
                w
            }
            "detail" => {
                let p = parent()?;
                let center = point3(&a["center"]).ok_or("Give center: [x, y, z], the point of the model in the middle of the detail.")?;
                let radius = a["radius"].as_f64().filter(|r| *r > 0.0).ok_or("Give radius: of the circle around the detail, in model mm.")?;
                let k = sheet.scale_of(&p);
                let region = Round { center: p.flat(center), radius };
                let s = scale.unwrap_or(k * 2.0);
                let kind = ViewKind::Detail { region, label: label(dwg) };
                let mut w = dwg.d.new_view(kind, Some(p.id), p.right, p.up, at - region.center * s);
                w.scale = Some(s);
                w
            }
            k => {
                let (r, u) = axes(k).ok_or(format!("kind {k}: front, top, right, left, back, bottom, isometric, exploded, section or detail."))?;
                // Or any axes: the model's direction to the right of the view and up it.
                let (r, u) = match (point3(&a["right"]), point3(&a["up"])) {
                    (Some(r), Some(u)) if r.cross(u).length() > 1e-6 => (r.normalize(), r.cross(u).cross(r).normalize()),
                    _ => (r, u),
                };
                let (_, c) = super::groups::extent(cad, r, u, a["only"].as_str());
                let s = scale.unwrap_or(sheet.ratio());
                let mut w = dwg.d.new_view(ViewKind::Model, None, r, u, at - c * s);
                w.scale = scale;
                if k == "exploded" {
                    w.explode = a["explode"].as_f64().unwrap_or(1.0).max(0.1);
                }
                w
            }
        };
        if let Some(s) = a["style"].as_str() {
            w.style = style(s).ok_or(format!("style {s}: wireframe, hidden_visible, hidden_removed, shaded_edges or shaded."))?;
        }
        options(&mut w, a, &names)?;
        let name = w.name.clone();
        let id = w.id;
        dwg.d.sheet_mut().views.push(w);
        dwg.d.sheet_mut().settle();
        let w = dwg.d.sheet().view(id).cloned().ok_or("The view went missing.")?;
        // Its middle as it ended up (a section keeps in line with its parent).
        let c = match &w.kind { ViewKind::Detail { region, .. } => region.center, _ => super::groups::extent(cad, w.right, w.up, w.only.as_deref()).1 };
        let m = w.to_sheet(c, dwg.d.sheet().scale_of(&w));
        Ok(serde_json::json!({ "view": name, "sheet": dwg.d.sheet().name, "scale": dwg.d.sheet().scale_of(&w), "at": [(m.x * 100.0).round() / 100.0, (m.y * 100.0).round() / 100.0] }))
    })
}

/// Only these views (by name) get the part's dimensions next.
pub fn choose_views(cad: &mut Cad, names: &[String]) -> Result<(), String> {
    let dwg = cad.drawing.as_mut().ok_or("There is no drawing.")?;
    let sheet = dwg.d.sheet();
    let mut sel = vec![];
    for n in names {
        let v = sheet.views.iter().find(|v| &v.name == n).ok_or(format!("There is no view {n} on this sheet."))?;
        sel.push(super::layout::Owner::View(v.id));
    }
    dwg.sel = sel;
    Ok(())
}

/// A note on the sheet in front.
pub fn note(cad: &mut Cad, a: &Value) -> Result<Value, String> {
    let text = a["text"].as_str().filter(|t| !t.trim().is_empty()).ok_or("Give text.")?.to_string();
    let at = point2(&a["at"]).ok_or("Give at: [x, y] on the sheet, in mm from its lower left corner.")?;
    with_dwg(cad, |dwg, _| {
        let size = a["size"].as_f64().unwrap_or(dwg.d.text);
        let id = dwg.d.new_id();
        dwg.d.sheet_mut().items.push(Item { id, view: None, pos: at, kind: Kind::Note { text, size, to: None, look: Look::default() } });
        Ok(serde_json::json!({ "ok": true, "sheet": dwg.d.sheet().name }))
    })
}

/// The views of the sheet in front, and the sheets.
pub fn summary(cad: &Cad) -> Value {
    let Some(dwg) = cad.drawing.as_ref() else { return Value::Null };
    let s = dwg.d.sheet();
    serde_json::json!({
        "sheet": s.name,
        "sheets": dwg.d.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
        "paper": s.paper.label(),
        "scale": [s.scale.0, s.scale.1],
        // Where the middle of each view is, as `at` gives it when it is made.
        "views": s.views.iter().map(|v| {
            let c = match &v.kind { ViewKind::Detail { region, .. } => region.center, _ => extent(cad, v.right, v.up).1 };
            let m = v.to_sheet(c, s.scale_of(v));
            serde_json::json!({ "name": v.name, "scale": s.scale_of(v), "at": [(m.x * 100.0).round() / 100.0, (m.y * 100.0).round() / 100.0] })
        }).collect::<Vec<_>>(),
    })
}

/// Paper of another size than that of the sheet in front: a new sheet on it,
/// with the standard views. Those there are stay as they are. Its name, or
/// None if the sheet in front is on this paper already.
pub fn another(cad: &mut Cad, p: &str) -> Result<Option<String>, String> {
    let p = paper(p).ok_or(format!("No paper {p}: A4, A3, A2, A1, A0, A (ANSI), B (ANSI)."))?;
    with_dwg(cad, |dwg, cad| {
        if dwg.d.sheet().paper == p {
            return Ok(None);
        }
        let first = dwg.d.sheets[0].clone();
        let name = (dwg.d.sheets.len() + 1..).map(|n| format!("Sheet{n}")).find(|n| !dwg.d.sheets.iter().any(|s| s.name == *n)).unwrap_or_default();
        let mut s = Sheet::new(&name);
        (s.paper, s.third_angle, s.title, s.format) = (first.paper, first.third_angle, first.title, first.format);
        s.refit(|s| s.paper = p);
        dwg.d.sheets.push(s);
        dwg.d.active = dwg.d.sheets.len() - 1;
        standard_views(dwg, cad, true);
        dwg.fit = true;
        Ok(Some(name))
    })
}

/// The standard views again, on paper of another size.
pub fn restandard(cad: &mut Cad, p: &str) -> Result<(), String> {
    let p = paper(p).ok_or(format!("No paper {p}: A4, A3, A2, A1, A0, A (ANSI), B (ANSI)."))?;
    with_dwg(cad, |dwg, cad| {
        if dwg.d.sheet().paper == p {
            return Ok(());
        }
        let s = dwg.d.sheet_mut();
        s.refit(|s| s.paper = p);
        s.views.clear();
        s.items.retain(|i| i.view.is_none() && !matches!(i.kind, Kind::Balloon { .. }));
        standard_views(dwg, cad, true);
        Ok(())
    })
}
