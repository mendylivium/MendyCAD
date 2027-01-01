//! File kinds a plugin opens or exports, named in `"formats"` of plugin.json:
//!
//! ```json
//! "formats": [{ "id": "ply", "name": "Stanford PLY", "extensions": ["ply"],
//!               "import": true, "export": true, "via": "stl" }]
//! ```
//!
//! File > Open lists the extensions; such a file is handed to the program
//! (`"action": "import"`, `"input"`: the file), which answers with a part
//! (`"part"`) or a file Mendy opens itself (`"files"`, the first opened).
//! That may be a kind Mendy knows but cannot read, as those of other
//! programs (`import::CLOSED`): it is the plugin's then.
//! File > Export lists the formats; Mendy asks where, writes the model as
//! `via` (step, the default, stl, 3mf, obj) and hands both to the program
//! (`"action": "export"`, `"input"`: the model, `"output"`: where it goes).

use std::path::{Path, PathBuf};

use bevy_egui::egui;
use serde::Deserialize;

use super::{Job, JobKind, Manifest, Plugin};
use crate::commands::{Format, KernelRes};
use crate::state::Cad;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct FileFormat {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    #[serde(default)]
    pub import: bool,
    #[serde(default)]
    pub export: bool,
    /// What Mendy writes the model as for an export.
    #[serde(default)]
    pub via: String,
}

impl FileFormat {
    pub fn via(&self) -> &str {
        if self.via.is_empty() { "step" } else { &self.via }
    }

    fn via_format(&self) -> Result<Format, String> {
        Ok(match self.via().to_lowercase().as_str() {
            "step" | "stp" => Format::Step,
            "stl" => Format::Stl,
            "3mf" => Format::ThreeMf,
            "obj" => Format::Obj,
            v => return Err(format!("the format {} is exported via \"{v}\": step, stl, 3mf or obj", self.name)),
        })
    }

    fn exts(&self) -> Vec<String> {
        self.extensions.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect()
    }
}

/// Does Mendy read files with this end itself?
pub fn ours(ext: &str) -> bool {
    crate::platform::OPENS.contains(&ext) && !mendy_document::import::CLOSED.iter().any(|c| c.0 == ext)
}

/// Why a plugin's formats cannot be used, if they cannot.
pub fn check(m: &Manifest) -> Option<String> {
    for f in &m.formats {
        if f.id.is_empty() || f.name.is_empty() || f.extensions.is_empty() {
            return Some("a format needs an id, a name and extensions".into());
        }
        if !f.import && !f.export {
            return Some(format!("the format {} neither opens (\"import\") nor exports (\"export\")", f.name));
        }
        if let Err(e) = f.via_format() {
            return Some(e);
        }
        if let Some(e) = f.exts().into_iter().find(|e| e.is_empty() || !e.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
            return Some(format!("the format {} has the extension \"{e}\": letters, digits and _ only", f.name));
        }
        if f.import {
            if let Some(e) = f.exts().into_iter().find(|e| ours(e)) {
                return Some(format!("the format {} would open .{e} files, which Mendy opens itself", f.name));
            }
        }
    }
    None
}

/// The plugin formats File > Open lists: name and extensions.
pub fn open_extensions() -> Vec<(String, Vec<String>)> {
    super::plugins().iter().flat_map(|p| p.manifest.formats.iter().filter(|f| f.import).map(|f| (f.name.clone(), f.exts())).collect::<Vec<_>>()).collect()
}

/// The plugin and format that opens a file of this name.
pub(super) fn importer(name: &str) -> Option<(Plugin, FileFormat)> {
    let ext = Path::new(name).extension()?.to_string_lossy().to_lowercase();
    super::plugins().into_iter().find_map(|p| p.manifest.formats.iter().find(|f| f.import && f.exts().contains(&ext)).cloned().map(|f| (p.clone(), f)))
}

#[derive(Clone, Debug)]
enum Queued {
    Import { plugin: String, format: String, path: PathBuf },
    Export { plugin: String, format: String },
}

/// Files are opened on whatever thread the window hands them to: so not a
/// thread's own.
static QUEUE: std::sync::Mutex<Vec<Queued>> = std::sync::Mutex::new(Vec::new());

fn queue<R>(f: impl FnOnce(&mut Vec<Queued>) -> R) -> R {
    f(&mut QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A file being opened: true if a plugin opens it (then it is handed over).
pub fn opened(cad: &mut Cad, file: &crate::platform::Opened) -> bool {
    let Some((plugin, format)) = importer(&file.name) else { return false };
    match &file.path {
        Some(path) => import(cad, &plugin.manifest.name, &format.id, path),
        None => cad.set_status(format!("{} files are opened by the plugin {}, in the desktop program.", format.name, plugin.manifest.name)),
    }
    true
}

/// Opens a file with a plugin's format, once the window may.
pub fn import(cad: &mut Cad, plugin: &str, format: &str, path: &Path) {
    let _ = cad;
    queue(|q| q.push(Queued::Import { plugin: plugin.into(), format: format.into(), path: path.into() }));
}

/// Exports the model with a plugin's format, once the window may.
pub fn export(cad: &mut Cad, plugin: &str, format: &str) {
    let _ = cad;
    queue(|q| q.push(Queued::Export { plugin: plugin.into(), format: format.into() }));
}

/// File > Export: a row for each plugin format that exports.
pub fn export_items(ui: &mut egui::Ui, cad: &mut Cad) {
    for p in super::plugins() {
        for f in p.manifest.formats.iter().filter(|f| f.export) {
            let exts = f.exts().iter().map(|e| e.to_uppercase()).collect::<Vec<_>>().join(", ");
            let row = crate::icons::menu_row(ui, Some(crate::icons::Icon::Save), !super::busy(), &format!("{} ({exts})...", f.name));
            if row.on_hover_text(format!("Plugin: {}", p.manifest.name)).clicked() {
                export(cad, &p.manifest.name, &f.id);
                ui.close();
            }
        }
    }
}

/// Starts what was queued: asks first if the plugin was never allowed.
pub fn system(cad: &mut Cad, kernel: &KernelRes) {
    let Some(next) = queue(|q| (!q.is_empty()).then(|| q.remove(0))) else { return };
    let (name, id) = match &next {
        Queued::Import { plugin, format, .. } | Queued::Export { plugin, format } => (plugin.clone(), format.clone()),
    };
    let Some(plugin) = super::plugins().into_iter().find(|p| p.manifest.name == name) else { return };
    let Some(format) = plugin.manifest.formats.iter().find(|f| f.id == id).cloned() else { return };
    let then = match &next {
        Queued::Import { path, .. } => super::grants::Then::Import { plugin: name.clone(), format: id.clone(), path: path.clone() },
        Queued::Export { .. } => super::grants::Then::Export { plugin: name.clone(), format: id.clone() },
    };
    if !super::grants::ensure(&plugin, then) {
        return;
    }
    if let Err(e) = start(cad, kernel, &plugin, &format, &next) {
        cad.notice = Some(crate::import_ui::Notice { title: format.name.clone(), text: e, convert: None });
    }
}

/// What the program is asked to read a file.
pub(super) fn import_request(cad: &Cad, kernel: &mendy_kernel::Kernel, plugin: &Plugin, format: &FileFormat, path: &Path, work: &Path) -> Result<serde_json::Value, String> {
    let mut r = super::request(cad, kernel, plugin, &format.id, None, work, super::Edits::default())?;
    r["action"] = "import".into();
    r["input"] = path.to_string_lossy().to_string().into();
    r["format"] = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().into();
    Ok(r)
}

fn start(cad: &mut Cad, kernel: &KernelRes, plugin: &Plugin, format: &FileFormat, what: &Queued) -> Result<(), String> {
    if super::busy() {
        return Err("Another plugin is running. Try again when it is done.".into());
    }
    let work = super::work_dir()?;
    let (request, title, kind) = match what {
        Queued::Import { path, .. } => {
            let r = import_request(cad, &kernel.0, plugin, format, path, &work)?;
            let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            (r, format!("Opening {file}"), JobKind::Import)
        }
        Queued::Export { .. } => {
            if cad.home || cad.in_drawing {
                return Err("Open a part or an assembly first.".into());
            }
            if crate::commands::wait_for_build(cad) {
                // Asked again once it is built.
                queue(|q| q.insert(0, what.clone()));
                return Ok(());
            }
            if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild {
                return Err("Finish the current sketch or command before exporting.".into());
            }
            let ext = format.exts().first().cloned().unwrap_or_default();
            let Some(out) = crate::platform::save_path(&format.name, &ext, &cad.doc.name) else { return Ok(()) };
            let mut r = super::request(cad, &kernel.0, plugin, &format.id, Some(format.via_format()?), &work, super::Edits::default())?;
            r["action"] = "export".into();
            r["output"] = out.to_string_lossy().to_string().into();
            (r, format!("Export {}", format.name), JobKind::Export(out))
        }
    };
    let run = super::start(plugin, &request, &work)?;
    super::JOB.with(|j| *j.borrow_mut() = Some(Job { title, run, work, making: None, plugin: (plugin.manifest.name.clone(), plugin.dir.clone()), edits: super::Edits::default(), edited: None, draws: None, drawn: None, kind }));
    cad.set_status(format!("{}: running {}...", format.name, plugin.manifest.name));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(formats: serde_json::Value) -> Manifest {
        serde_json::from_value(serde_json::json!({"name": "P", "run": ["p"], "formats": formats})).unwrap()
    }

    #[test]
    fn formats_are_checked() {
        assert_eq!(check(&manifest(serde_json::json!([{"id": "ply", "name": "PLY", "extensions": [".PLY"], "import": true, "export": true, "via": "stl"}]))), None);
        let bad = |f: serde_json::Value| check(&manifest(serde_json::json!([f]))).unwrap();
        assert!(bad(serde_json::json!({"id": "x", "name": "X", "extensions": ["x"]})).contains("neither"));
        assert!(bad(serde_json::json!({"id": "x", "name": "X", "extensions": ["x"], "export": true, "via": "dwg"})).contains("step, stl"));
        assert!(bad(serde_json::json!({"id": "x", "name": "X", "extensions": ["stl"], "import": true})).contains("Mendy opens itself"));
        assert!(bad(serde_json::json!({"id": "x", "name": "X", "extensions": ["a/b"], "import": true})).contains("letters"));
        // A kind that Mendy only knows by name may be a plugin's.
        assert_eq!(check(&manifest(serde_json::json!([{"id": "a", "name": "A", "extensions": ["sldprt", "X_T"], "import": true}]))), None);
        // Exporting a kind Mendy opens is fine: a plugin may write STL its way.
        assert_eq!(check(&manifest(serde_json::json!([{"id": "s", "name": "S", "extensions": ["stl"], "export": true}]))), None);
    }
}
