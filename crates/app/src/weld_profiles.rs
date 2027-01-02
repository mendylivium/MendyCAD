//! Weldment profiles the user drew: saved from a sketch under a standard, a
//! type and a size, and then listed in Structural Member beside the others.
//! They are in a file beside the preferences; a part keeps the shape of the
//! ones it uses.

use std::sync::{Mutex, MutexGuard};

use bevy_egui::egui::{self, Color32, RichText, Sense, Stroke, vec2};
use mendy_document::profile::{Region, fill_triangles, loop_polygon};
use mendy_document::weld::Profile;
use mendy_document::{FeatureId, FeatureKind};

use crate::state::{Cad, Sel};

const FILE: &str = "weldment-profiles.json";

static ALL: Mutex<Option<Vec<Profile>>> = Mutex::new(None);

fn all() -> MutexGuard<'static, Option<Vec<Profile>>> {
    let mut a = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if a.is_none() {
        let text = crate::recent::dir().and_then(|d| std::fs::read_to_string(d.join(FILE)).ok()).unwrap_or_default();
        *a = Some(read(&text));
    }
    a
}

/// Those that can be read: one that is broken does not take the others away.
fn read(text: &str) -> Vec<Profile> {
    let v: Vec<serde_json::Value> = serde_json::from_str(text).unwrap_or_default();
    v.into_iter().filter_map(|x| serde_json::from_value::<Profile>(x).ok()).filter(|p| p.own.is_some()).collect()
}

fn store(list: &[Profile]) -> Result<(), String> {
    let Some(d) = crate::recent::dir() else { return Ok(()) };
    let text = serde_json::to_string(list).map_err(|e| e.to_string())?;
    // Whole or not at all: a crash must not leave half a list.
    let (f, part) = (d.join(FILE), d.join(FILE).with_extension("part"));
    std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&part, text)).and_then(|_| std::fs::rename(&part, &f)).map_err(|e| format!("The profiles could not be saved: {e}"))
}

/// All of them, by folder, type and name.
pub fn list() -> Vec<Profile> {
    all().clone().unwrap_or_default()
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Where it is listed: folder, type and name.
fn place(p: &Profile) -> (&str, &str, &str) {
    p.own.as_ref().map_or(("", "", ""), |o| (&o.folder, &o.kind, &p.size))
}

fn same_place(a: &Profile, b: &Profile) -> bool {
    let (a, b) = (place(a), place(b));
    same(a.0, b.0) && same(a.1, b.1) && same(a.2, b.2)
}

/// Keeps it, in place of one of the same name there. Whether there was one.
pub fn keep(p: Profile) -> Result<bool, String> {
    let mut a = all();
    let mut v = a.clone().unwrap_or_default();
    let was = v.len();
    v.retain(|x| !same_place(x, &p));
    let there = v.len() < was;
    v.push(p);
    v.sort_by_key(|x| { let p = place(x); (p.0.to_lowercase(), p.1.to_lowercase(), natural(p.2)) });
    store(&v)?;
    *a = Some(v);
    Ok(there)
}

/// "40 x 40" before "100 x 100".
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![];
    for c in s.to_lowercase().chars() {
        match c.to_digit(10) {
            Some(d) => match out.last_mut().filter(|x| x.1.is_empty()) {
                Some(x) => x.0 = x.0.saturating_mul(10).saturating_add(d as u64),
                None => out.push((d as u64, String::new())),
            },
            None => match out.last_mut() {
                Some(x) => x.1.push(c),
                None => out.push((0, c.to_string())),
            },
        }
    }
    out
}

fn forget(p: &Profile) -> Result<(), String> {
    let mut a = all();
    let mut v = a.clone().unwrap_or_default();
    v.retain(|x| !same_place(x, p));
    store(&v)?;
    *a = Some(v);
    Ok(())
}

/// A saved one by its name, "type/name" or "folder/type/name".
pub fn find(name: &str) -> Result<Profile, String> {
    let v = list();
    let hit: Vec<&Profile> = v.iter().filter(|p| { let (f, k, n) = place(p); same(name, n) || same(name, &format!("{k}/{n}")) || same(name, &format!("{f}/{k}/{n}")) }).collect();
    match hit[..] {
        [p] => Ok(p.clone()),
        [] => Err(format!("There is no saved weldment profile {name}. There are: {}.", if v.is_empty() { "none".into() } else { v.iter().map(|p| { let (f, k, n) = place(p); format!("{f}/{k}/{n}") }).collect::<Vec<_>>().join(", ") })),
        _ => Err(format!("There is more than one profile {name}: give folder/type/name.")),
    }
}

/// The window to save a sketch as a profile, and the ones there are.
#[derive(Clone, Debug, Default)]
pub struct Saving {
    sketch: Option<FeatureId>,
    folder: String,
    kind: String,
    name: String,
    centered: bool,
    said: Option<Result<String, String>>,
}

pub fn open(cad: &mut Cad, sketch: Option<FeatureId>) {
    let is = |id: &FeatureId| matches!(cad.doc.get(*id).map(|f| &f.kind), Some(FeatureKind::Sketch { .. }));
    let picked = cad.selection.iter().find_map(|s| if let Sel::Feature(id) = s { Some(*id) } else { None });
    // Else the last one that a profile can be made of.
    let good = || cad.doc.features.iter().rev().find(|f| if let FeatureKind::Sketch { sketch, .. } = &f.kind { Profile::drawn(sketch, "", "", "", false).is_ok() } else { false }).map(|f| f.id);
    let sketch = sketch.or(picked).filter(is).or_else(good);
    cad.weld_profile = Some(Saving { sketch, folder: "My Profiles".into(), ..Default::default() });
}

/// The shape, as large as fits, with a cross where the member's line goes.
fn picture(ui: &mut egui::Ui, r: &Region, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 3.0, Color32::from_rgb(246, 248, 251));
    let pts = loop_polygon(&r.outer);
    let (lo, hi) = pts.iter().fold((mendy_document::DVec2::ZERO, mendy_document::DVec2::ZERO), |(a, b), q| (a.min(*q), b.max(*q)));
    let s = ((rect.width() as f64 - 20.0) / (hi.x - lo.x).max(1e-9)).min((rect.height() as f64 - 20.0) / (hi.y - lo.y).max(1e-9));
    let mid = (lo + hi) / 2.0;
    let at = |q: mendy_document::DVec2| rect.center() + vec2(((q.x - mid.x) * s) as f32, (-(q.y - mid.y) * s) as f32);
    let fill = Color32::from_rgb(160, 176, 198);
    // (One mesh: the triangles alone would show seams between them.)
    let mut m = egui::Mesh::default();
    for q in fill_triangles(r).iter().flatten() {
        m.indices.push(m.vertices.len() as u32);
        m.colored_vertex(at(*q), fill);
    }
    p.add(m);
    for l in std::iter::once(&r.outer).chain(&r.holes) {
        p.add(egui::Shape::closed_line(loop_polygon(l).into_iter().map(at).collect(), Stroke::new(1.2, Color32::from_rgb(40, 52, 70))));
    }
    let (o, red) = (at(mendy_document::DVec2::ZERO), Stroke::new(1.5, Color32::from_rgb(210, 50, 40)));
    p.line_segment([o - vec2(6.0, 0.0), o + vec2(6.0, 0.0)], red);
    p.line_segment([o - vec2(0.0, 6.0), o + vec2(0.0, 6.0)], red);
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut s) = cad.weld_profile.clone() else { return };
    // A sketch clicked while it is open.
    if let Some(id) = cad.selection.iter().find_map(|x| if let Sel::Feature(id) = x { Some(*id) } else { None }).filter(|id| cad.doc.sketch(*id).is_some()) {
        if s.sketch != Some(id) {
            (s.sketch, s.said) = (Some(id), None);
        }
    }
    let mut stays = true;
    let drawn = match s.sketch.and_then(|id| cad.doc.sketch(id)) {
        Some(k) => Profile::drawn(k, &s.folder, &s.kind, &s.name, s.centered),
        None => Err("Select a sketch with the closed outline of the profile.".to_string()),
    };
    egui::Window::new("Weldment Profiles").id(egui::Id::new("weld_profiles")).default_pos(egui::pos2(420.0, 180.0)).default_width(330.0).resizable(false).open(&mut stays).show(ctx, |ui| {
        ui.label(RichText::new(s.sketch.map_or("No sketch".into(), |id| cad.feature_name(id))).strong());
        match &drawn {
            Ok(p) => {
                picture(ui, &p.own.as_ref().unwrap().region, vec2(ui.available_width().min(320.0), 130.0));
                let h = p.half().unwrap_or_default();
                ui.label(format!("{} x {}", crate::units::len(h.x * 2.0), crate::units::len(h.y * 2.0)));
            }
            Err(e) => _ = ui.label(e),
        }
        ui.label("The line of the member goes through");
        ui.horizontal(|ui| {
            ui.radio_value(&mut s.centered, false, "The sketch origin");
            ui.radio_value(&mut s.centered, true, "The middle of the profile");
        });
        let mut changed = false;
        egui::Grid::new("weld_profile_names").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            for (label, v, hint) in [("Standard", &mut s.folder, "My Profiles"), ("Type", &mut s.kind, "T-slot"), ("Size", &mut s.name, "40 x 40")] {
                ui.label(label);
                changed |= ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(220.0).char_limit(60)).changed();
                ui.end_row();
            }
        });
        if changed {
            s.said = None;
        }
        let named = [&s.folder, &s.kind, &s.name].iter().all(|x| !x.trim().is_empty());
        ui.add_enabled_ui(named && drawn.is_ok(), |ui| {
            if ui.button("Save Profile").clicked() {
                let p = drawn.clone().unwrap();
                s.said = Some(keep(p).map(|was| if was { "Saved over the one of that name. Members made with it keep the old shape." } else { "Saved. Structural Member lists it under its standard." }.to_string()));
            }
        });
        match &s.said {
            Some(Ok(t)) => _ = ui.label(t),
            Some(Err(t)) => _ = ui.colored_label(Color32::from_rgb(200, 50, 40), t),
            None => {}
        }
        let saved = list();
        if !saved.is_empty() {
            ui.separator();
            ui.label(RichText::new("Saved profiles").strong());
            egui::ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, p) in saved.iter().enumerate() {
                    let (f, k, n) = place(p);
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            let name = ui.add(egui::Label::new(format!("{f} / {k} / {n}")).truncate().sense(Sense::hover()));
                            name.on_hover_ui(|ui| picture(ui, &p.own.as_ref().unwrap().region, vec2(160.0, 120.0)));
                            if ui.small_button("Delete").on_hover_text("Members made with it stay as they are.").clicked() {
                                s.said = forget(p).err().map(Err);
                            }
                        });
                    });
                }
            });
        }
    });
    cad.weld_profile = stays.then_some(s);
}

/// The standards, types and sizes of these, for the lists of Structural
/// Member: what is chosen there, when it is one of them.
pub fn choose(ui: &mut egui::Ui, profile: &mut Profile, saved: &[Profile]) {
    use crate::ui::{combo, name_cell};
    let Some(own) = profile.own.clone() else { return };
    let here: Vec<&Profile> = saved.iter().filter(|p| same(place(p).0, &own.folder)).collect();
    ui.horizontal(|ui| {
        name_cell(ui, "Type");
        combo(ui, "weld_type", &own.kind, |ui| {
            let mut seen: Vec<String> = vec![];
            for p in &here {
                let k = place(p).1;
                if seen.iter().any(|x| same(x, k)) {
                    continue;
                }
                seen.push(k.into());
                if ui.selectable_label(same(k, &own.kind), k).clicked() && !same(k, &own.kind) {
                    *profile = (*p).clone();
                }
            }
        });
    });
    ui.horizontal(|ui| {
        name_cell(ui, "Size");
        combo(ui, "weld_size", &profile.size.clone(), |ui| {
            for p in here.iter().filter(|p| same(place(p).1, &own.kind)) {
                if ui.selectable_label(same(&p.size, &profile.size), &p.size).clicked() {
                    *profile = (*p).clone();
                }
            }
        });
    });
    let Some(own) = &profile.own else { return };
    picture(ui, &own.region, vec2(ui.available_width().min(220.0), 90.0));
    if !saved.iter().any(|p| same_place(p, profile)) && ui.small_button("Keep in My Profiles").on_hover_text("This profile came with the part. Kept, it can be used in others.").clicked() {
        let _ = keep(profile.clone());
    }
}

/// The folders they are in.
pub fn folders(saved: &[Profile]) -> Vec<&Profile> {
    let mut out: Vec<&Profile> = vec![];
    for p in saved {
        if !out.iter().any(|x| same(place(x).0, place(p).0)) {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::sketch::Sketch;

    #[test]
    fn saved_found_and_forgotten() {
        let mut k = Sketch::new();
        let p: Vec<_> = [(0., 0.), (30., 0.), (30., 20.), (0., 20.)].iter().map(|(x, y)| k.add_point(mendy_document::DVec2::new(*x, *y))).collect();
        (0..4).for_each(|i| _ = k.add_line(p[i], p[(i + 1) % 4], false));
        let make = |n: &str| Profile::drawn(&k, " Shop ", "Box", n, false).unwrap();
        let before = list().len();
        for n in ["100 x 20", "30 x 20", "B"] {
            assert_eq!(keep(make(n)), Ok(false));
        }
        assert_eq!(keep(make("30 X 20")), Ok(true));
        assert_eq!(list().len(), before + 3);
        let names: Vec<String> = list().iter().filter(|p| place(p).0 == "Shop").map(|p| p.size.clone()).collect();
        assert_eq!(names, ["B", "30 X 20", "100 x 20"]);
        assert_eq!(find("box/30 x 20").unwrap().description(), "Box 30 X 20");
        assert!(find("40 x 20").unwrap_err().contains("Shop/Box/100 x 20"));
        // Written and read again, a broken one left out.
        let text = serde_json::to_string(&list()).unwrap();
        assert_eq!(read(&text), list());
        assert_eq!(read(&text.replacen("Circle", "x", 1).replacen("[{", "[5,{", 1)).len(), list().len());
        for n in ["100 x 20", "30 x 20", "B"] {
            forget(&make(n)).unwrap();
        }
        assert_eq!(list().len(), before);
    }
}
