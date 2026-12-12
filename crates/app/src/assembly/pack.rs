//! Replace Components and Pack and Go, as SolidWorks has them.

use std::path::{Path, PathBuf};

use bevy_egui::egui;

use super::Asm;
use crate::platform::{self, Pick};
use crate::state::{Cad, Sel};

/// Replace Components: the components, whether all instances of their part
/// are replaced, and whether a file has been asked for.
#[derive(Clone, Debug, Default)]
pub struct Replace {
    pub comps: Vec<u32>,
    pub all: bool,
    pub waiting: bool,
}

/// Pack and Go: names, and where it goes.
#[derive(Clone, Debug, Default)]
pub struct Pack {
    pub prefix: String,
    pub suffix: String,
    pub zip: bool,
    pub told: Option<String>,
}

/// Right-click > Replace Components: the component, and the others selected with it.
pub fn start_replace(cad: &mut Cad, comp: u32) {
    let mut comps: Vec<u32> = cad.selection.iter().filter_map(|s| if let Sel::Comp(c) = s { Some(*c) } else { None }).collect();
    if !comps.contains(&comp) {
        comps = vec![comp];
    }
    if let Some(a) = &mut cad.asm {
        a.replace = Some(Replace { comps, all: false, waiting: false });
    }
}

/// File > Pack and Go.
pub fn start_pack(cad: &mut Cad) {
    if let Some(a) = &mut cad.asm {
        a.pack = Some(Pack::default());
    }
}

/// The two windows, when they are open.
pub fn windows(ctx: &egui::Context, cad: &mut Cad) {
    replace_window(ctx, cad);
    pack_window(ctx, cad);
}

fn replace_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(asm) = cad.asm.as_mut() else { return };
    let Some(comps) = asm.replace.as_ref().filter(|r| !r.waiting).map(|r| r.comps.clone()) else { return };
    let names: Vec<String> = comps.iter().map(|c| asm.a.comp_name(*c)).collect();
    let Some(r) = asm.replace.as_mut() else { return };
    let mut open = true;
    let (mut browse, mut cancel) = (false, false);
    egui::Window::new("Replace").default_pos(egui::pos2(330.0, 160.0)).open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
        ui.strong("These components");
        for n in &names {
            ui.label(format!("  {n}"));
        }
        ui.checkbox(&mut r.all, "All instances").on_hover_text("Every component of the same part is replaced.");
        ui.label(egui::RichText::new("They stay where they are. Mates on faces the new part has too go on holding; the others show an error to fix.").weak());
        ui.separator();
        ui.horizontal(|ui| {
            browse = ui.button("With: Browse...").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if browse {
        r.waiting = true;
        platform::open(Pick::Component);
    }
    if cancel || !open {
        asm.replace = None;
    }
}

/// The files that would be written, as they would be called.
pub fn names(a: &Asm, p: &Pack) -> Vec<String> {
    a.a.pack(&a.a.name, &p.prefix, &p.suffix, "").into_iter().map(|f| f.0).collect()
}

fn pack_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(asm) = cad.asm.as_mut() else { return };
    let Some(mut p) = asm.pack.take() else { return };
    let files = names(asm, &p);
    let mut open = true;
    let (mut save, mut cancel) = (false, false);
    egui::Window::new("Pack and Go").default_pos(egui::pos2(330.0, 140.0)).open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
        ui.label("Copies the assembly and every file it uses into one folder, with the paths pointing there.");
        ui.strong(format!("Files ({})", files.len()));
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for f in &files {
                ui.label(format!("  {f}"));
            }
        });
        ui.separator();
        egui::Grid::new("pack_names").show(ui, |ui| {
            ui.label("Add prefix:");
            ui.text_edit_singleline(&mut p.prefix);
            ui.end_row();
            ui.label("Add suffix:");
            ui.text_edit_singleline(&mut p.suffix);
            ui.end_row();
        });
        if platform::WEB {
            p.zip = true;
        }
        ui.add_enabled(!platform::WEB, egui::Checkbox::new(&mut p.zip, "Save to Zip file"));
        if let Some(t) = &p.told {
            ui.label(egui::RichText::new(t).weak());
        }
        ui.separator();
        ui.horizontal(|ui| {
            save = ui.button(if p.zip { "Save Zip..." } else { "Save to Folder..." }).clicked();
            cancel = ui.button(if p.told.is_some() { "Close" } else { "Cancel" }).clicked();
        });
    });
    if save {
        p.told = Some(match write(asm, &p) {
            Ok(t) => t,
            Err(e) => e,
        });
    }
    if !(cancel || !open) {
        asm.pack = Some(p);
    }
}

fn write(asm: &Asm, p: &Pack) -> Result<String, String> {
    let name = format!("{}{}{}", p.prefix, asm.a.name, p.suffix);
    if p.zip {
        let files = asm.a.pack(&asm.a.name, &p.prefix, &p.suffix, "");
        let list: Vec<(&str, &[u8])> = files.iter().map(|(n, t)| (n.as_str(), t.as_bytes())).collect();
        let bytes = mendy_document::export::zip(&list);
        if platform::WEB {
            platform::download(&format!("{name}.zip"), &bytes);
            return Ok(format!("{} files in {name}.zip", files.len()));
        }
        let Some(to) = platform::save_path("Zip file", "zip", &format!("{name}.zip")) else { return Err("Not saved.".into()) };
        std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
        return Ok(format!("{} files in {}", files.len(), to.display()));
    }
    let Some(dir) = platform::pick_folder() else { return Err("Not saved.".into()) };
    let n = to_folder(asm, p, &dir)?;
    Ok(format!("{n} files in {}", dir.display()))
}

/// Write the files into the folder. Files there of the same names are replaced.
pub fn to_folder(asm: &Asm, p: &Pack, dir: &Path) -> Result<usize, String> {
    let files = asm.a.pack(&asm.a.name, &p.prefix, &p.suffix, &dir.to_string_lossy());
    for (n, t) in &files {
        crate::platform::write_atomic(dir.join(n), t).map_err(|e| format!("{n}: {e}"))?;
    }
    Ok(files.len())
}

/// Where Pack and Go put the assembly, for the tests.
#[allow(dead_code)]
pub fn top_file(asm: &Asm, p: &Pack, dir: &Path) -> PathBuf {
    dir.join(format!("{}{}{}.{}", p.prefix, asm.a.name, p.suffix, mendy_document::assembly::EXT))
}
