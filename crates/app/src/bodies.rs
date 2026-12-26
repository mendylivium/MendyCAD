//! Save Bodies: every solid body becomes a part of its own, linked to this
//! one, and all of them together an assembly.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy_egui::egui::{self, Color32};
use mendy_document::assembly::{self as asm_doc, Assembly, Pose};
use mendy_document::extra::Extra;
use mendy_document::*;

use crate::commands;
use crate::platform;
use crate::state::{Cad, Sel};

struct Row {
    body: usize,
    on: bool,
    name: String,
}

pub struct SaveBodies {
    rows: Vec<Row>,
    folder: Option<PathBuf>,
    assembly: bool,
    assembly_name: String,
    open: bool,
    replace: bool,
    error: Option<String>,
    /// The picture the rows belong to.
    version: u64,
}

pub fn file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if "/\\:*?\"<>|[]".contains(c) { '-' } else { c }).collect();
    s.trim().trim_end_matches('-').to_string()
}

/// Open the dialog, with these bodies (or all) checked.
pub fn start(cad: &mut Cad, only: Option<Vec<usize>>) {
    if cad.pm.is_some() || cad.sketch.is_some() || cad.needs_rebuild {
        cad.set_status("Finish the current sketch or command first.");
        return;
    }
    let rows: Vec<Row> = (0..cad.out.bodies.len()).filter(|b| !cad.out.bodies[*b].surface).map(|b| Row { body: b, on: only.as_ref().is_none_or(|o| o.contains(&b)), name: file_name(&format!("{}-{}", cad.doc.name, cad.body_name(b))) }).collect();
    if rows.is_empty() {
        cad.set_status("There is no solid body to save.");
        return;
    }
    cad.save_bodies = Some(Box::new(SaveBodies { assembly: only.is_none() && rows.len() > 1, rows, folder: cad.path.as_deref().and_then(Path::parent).map(PathBuf::from), assembly_name: format!("{}-Assembly", file_name(&cad.doc.name)), open: true, replace: false, error: None, version: cad.out_version }));
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut d) = cad.save_bodies.take() else { return };
    // The bodies may be others by now.
    if cad.in_assembly() || cad.pm.is_some() || cad.sketch.is_some() || d.rows.iter().any(|r| r.body >= cad.out.bodies.len()) || (d.version != cad.out_version && cad.needs_rebuild) {
        return;
    }
    let (mut open, mut go, mut cancel) = (true, false, false);
    let mut hover = None;
    egui::Window::new("Save Bodies").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.set_min_width(380.0);
        ui.label("Each checked body becomes a part that is linked to this one.");
        ui.horizontal(|ui| {
            if ui.button("All").clicked() {
                d.rows.iter_mut().for_each(|r| r.on = true);
            }
            if ui.button("None").clicked() {
                d.rows.iter_mut().for_each(|r| r.on = false);
            }
        });
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for r in &mut d.rows {
                let row = ui.horizontal(|ui| {
                    ui.checkbox(&mut r.on, "");
                    ui.add_enabled(r.on, egui::TextEdit::singleline(&mut r.name).desired_width(290.0));
                    ui.label(format!(".{}", mendy_document::files::PART));
                });
                if ui.rect_contains_pointer(row.response.rect) {
                    hover = Some(Sel::Body(r.body));
                }
            }
        });
        ui.separator();
        ui.checkbox(&mut d.assembly, "Create assembly");
        if d.assembly {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut d.assembly_name).desired_width(290.0));
                ui.label(format!(".{}", asm_doc::EXT));
            });
            ui.checkbox(&mut d.open, "Open it afterwards");
        }
        if !platform::WEB {
            ui.horizontal(|ui| {
                if ui.button("Folder...").clicked() {
                    if let Some(p) = platform::pick_folder() {
                        d.folder = Some(p);
                    }
                }
                let path = d.folder.as_ref().map_or("The folder of this part".to_string(), |p| p.display().to_string());
                // Its end says more than its beginning.
                let n = path.chars().count();
                let text = if n > 48 { format!("…{}", path.chars().skip(n - 47).collect::<String>()) } else { path.clone() };
                ui.label(text).on_hover_text(path);
            });
            ui.checkbox(&mut d.replace, "Replace files that exist");
            ui.label(egui::RichText::new("Parts saved from here before are only updated: what was added to them stays.").weak());
        }
        if let Some(e) = &d.error {
            ui.label(egui::RichText::new(e.as_str()).color(Color32::from_rgb(190, 0, 0)));
        }
        ui.horizontal(|ui| {
            go = ui.button("Save").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if hover.is_some() {
        cad.hover = hover;
    } else if matches!(cad.hover, Some(Sel::Body(_))) {
        cad.hover = None;
    }
    if !open || cancel {
        cad.hover = None;
        return;
    }
    if go {
        match save(cad, &d) {
            Ok(()) => {
                cad.hover = None;
                return;
            }
            Err(e) => d.error = Some(e),
        }
    }
    cad.save_bodies = Some(d);
}

pub fn save(cad: &mut Cad, d: &SaveBodies) -> Result<(), String> {
    let rows: Vec<&Row> = d.rows.iter().filter(|r| r.on).collect();
    if rows.is_empty() {
        return Err("No body is checked.".into());
    }
    let mut names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
    names.push(cad.doc.name.clone());
    for (i, n) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        if !last && (n.trim().is_empty() || file_name(n) != *n) {
            return Err(format!("\"{n}\" cannot be used as a file name."));
        }
        if names[..i].iter().any(|m| m.eq_ignore_ascii_case(n)) {
            return Err(format!("The name \"{n}\" is used twice, or is that of this part."));
        }
    }
    if d.assembly && (d.assembly_name.trim().is_empty() || file_name(&d.assembly_name) != d.assembly_name) {
        return Err(format!("\"{}\" cannot be used as a file name.", d.assembly_name));
    }
    let picked: Vec<(FeatureId, BodyMark)> = rows.iter().map(|r| cad.out.bodies.get(r.body).map(|b| b.feature).zip(cad.body_mark(r.body))).collect::<Option<_>>().ok_or("A body no longer exists.")?;
    // The links lead to the file of this part, so it must be up to date.
    if !platform::WEB && (cad.path.is_none() || cad.dirty_file) {
        commands::save_doc(cad, false);
        let inside = cad.asm.is_some();
        if cad.dirty_file || (cad.path.is_none() && !inside) {
            return Err("This part must be saved first.".into());
        }
    }
    let source = cad.path.as_ref().map(|p| p.to_string_lossy().into_owned());
    let whole = Arc::new(Document { counters: Default::default(), ..cad.doc.clone() });
    let make = |name: &str, (from, body): (FeatureId, BodyMark)| {
        let mut doc = Document::new(name);
        doc.color = whole.color;
        doc.material = whole.material.clone();
        doc.add_feature(FeatureKind::Extra(Extra::Stock { part: whole.clone(), path: source.clone(), body, from }));
        doc
    };
    let mut asm = Assembly::new(&d.assembly_name);
    let mut files: Vec<(PathBuf, String)> = vec![];
    let folder = match (&d.folder, cad.path.as_deref().and_then(Path::parent)) {
        _ if platform::WEB => PathBuf::new(),
        (Some(f), _) => f.clone(),
        (None, Some(f)) => f.to_path_buf(),
        (None, None) => return Err("Choose a folder.".into()),
    };
    let mut taken = vec![];
    for (r, pick) in rows.iter().zip(picked) {
        let path = mendy_document::files::in_folder(&folder, &r.name, mendy_document::files::Kind::Part);
        let mut doc = make(&r.name, pick);
        if !platform::WEB && path.exists() {
            let old = std::fs::read_to_string(&path).ok().and_then(|s| Document::from_json(&s).ok());
            match old.and_then(|o| updated(o, &doc)) {
                Some(o) => doc = o,
                None if d.replace => {}
                None => taken.push(r.name.clone()),
            }
        }
        files.push((path.clone(), doc.to_json()));
        let part = asm.add_part(doc, (!platform::WEB).then(|| path.to_string_lossy().into_owned()));
        let c = asm.add_comp(part, Pose::default());
        // They fit together as they are.
        if let Some(c) = asm.comp_mut(c) {
            c.fixed = true;
        }
    }
    let asm_path = mendy_document::files::in_folder(&folder, &d.assembly_name, mendy_document::files::Kind::Assembly);
    if d.assembly {
        if !platform::WEB && asm_path.exists() && !d.replace {
            taken.push(d.assembly_name.clone());
        }
        files.push((asm_path.clone(), asm.to_json()));
    }
    if !taken.is_empty() {
        return Err(format!("These files exist already: {}", taken.join(", ")));
    }
    for (path, text) in &files {
        if platform::WEB {
            platform::download(&path.to_string_lossy(), text.as_bytes());
        } else {
            crate::platform::write_atomic(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    if d.assembly && d.open {
        let path = (!platform::WEB).then_some(asm_path);
        open_made(cad, format!("{}.{}", d.assembly_name, asm_doc::EXT), path, asm.to_json());
    }
    cad.set_status(format!("Saved {} file(s)", files.len()));
    Ok(())
}

/// The assembly that was made.
pub fn open_made(cad: &mut Cad, name: String, path: Option<PathBuf>, text: String) {
    if commands::confirm_discard(cad, crate::prompt::Next::Made(name.clone(), path.clone(), text.clone())) {
        crate::assembly::opened(cad, platform::Opened { pick: platform::Pick::Part, name, path, text: Ok(text), bytes: None });
    }
}

/// A part that was saved from the same place before: only its link changes.
fn updated(mut old: Document, new: &Document) -> Option<Document> {
    let fresh = new.features.first()?.kind.clone();
    let FeatureKind::Extra(Extra::Stock { path: Some(want), .. }) = &fresh else { return None };
    let f = old.features.iter_mut().find(|f| matches!(&f.kind, FeatureKind::Extra(Extra::Stock { path: Some(p), .. }) if p == want))?;
    f.kind = fresh;
    Some(old)
}

/// Take linked parts from their files again, which may have changed.
pub fn refresh(doc: &mut Document, dir: Option<&Path>, depth: u32) {
    if depth > 16 {
        return;
    }
    for f in &mut doc.features {
        let (FeatureKind::Extra(Extra::Stock { part, path: Some(path), .. }) | FeatureKind::Extra(Extra::InsertPart { part, path: Some(path), .. })) = &mut f.kind else { continue };
        let near = dir.zip(Path::new(path.as_str()).file_name()).map(|(d, n)| d.join(n));
        let read = |p: &Path| Document::from_json(&std::fs::read_to_string(p).ok()?).ok();
        let Some((mut now, at)) = [Some(PathBuf::from(path.as_str())), near].into_iter().flatten().find_map(|p| Some((read(&p)?, p))) else { continue };
        refresh(&mut now, at.parent(), depth + 1);
        now.counters.clear();
        *path = at.to_string_lossy().into_owned();
        if **part != now {
            *part = Arc::new(now);
        }
    }
}

/// The file a feature is linked to, if it is.
pub fn source_of(cad: &Cad, id: FeatureId) -> Option<PathBuf> {
    match &cad.doc.get(id)?.kind {
        FeatureKind::Extra(Extra::Stock { path: Some(p), .. } | Extra::InsertPart { path: Some(p), .. }) => Some(PathBuf::from(p)),
        _ => None,
    }
}

pub fn open_source(cad: &mut Cad, path: PathBuf) {
    if !commands::confirm_discard(cad, crate::prompt::Next::OpenPath(path.clone())) {
        return;
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    commands::part_opened(cad, platform::Opened { pick: platform::Pick::Part, name, path: Some(path), text, bytes: None });
}

/// Mirror Part: a new part, this one mirrored about the plane or flat face
/// that is selected, linked to this part's file.
pub fn mirror_part(cad: &mut Cad) -> Result<(), String> {
    if cad.asm.is_some() || cad.drawing.is_some() {
        return Err("Mirror Part works in a part.".into());
    }
    let plane = commands::selected_plane(cad).ok_or("Select a plane or a flat face to mirror about, then Mirror Part.")?;
    let (o, n) = match plane {
        PlaneRef::Std(s) => {
            let f = s.frame();
            (f.origin, f.normal())
        }
        PlaneRef::Feature(id) => cad.out.frames.get(&id).map(|f| (f.origin, f.normal())).ok_or("The plane has errors.")?,
        PlaneRef::Face(r) if r.normal.length_squared() > 0.5 => (r.point, r.normal),
        PlaneRef::Face(_) => return Err("Select a flat face.".into()),
    };
    // The link leads to the file of this part, so it must be up to date.
    if !platform::WEB && (cad.path.is_none() || cad.dirty_file) {
        commands::save_doc(cad, false);
        if cad.dirty_file || cad.path.is_none() {
            return Err("This part must be saved first.".into());
        }
    }
    let source = cad.path.as_ref().map(|p| p.to_string_lossy().into_owned());
    let whole = Arc::new(Document { counters: Default::default(), ..cad.doc.clone() });
    let name = format!("{} Mirror", cad.doc.name);
    let mut doc = Document::new(&name);
    doc.color = whole.color;
    doc.material = whole.material.clone();
    doc.add_feature(FeatureKind::Extra(Extra::InsertPart { part: whole, path: source, at: DVec3::ZERO, angles_deg: DVec3::ZERO, mirror: Some([o, n]), surfaces: true }));
    let text = doc.to_json();
    commands::part_opened(cad, platform::Opened { pick: platform::Pick::Part, name: format!("{name}.{}", mendy_document::files::PART), path: None, text: Ok(text), bytes: None });
    cad.dirty_file = true;
    Ok(())
}
