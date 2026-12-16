//! 3D Printing where it is not built in: the browser version, and a desktop
//! build made without the `printing` feature (`--no-default-features`).
//!
//! The rest of the program talks to the same names as with the workspace;
//! here Post Process ▸ 3D Printing saves the model as a 3MF, which Bambu
//! Studio, OrcaSlicer, PrusaSlicer and Cura open, so it is sliced there.

use bevy::gizmos::config::GizmoConfigGroup;
use bevy::prelude::*;
use bevy_egui::egui;
use mendy_document::print::Source;
use mendy_document::print::presets::Library;

use crate::commands::{self, KernelRes};
use crate::state::Cad;

/// The render layer the workspace would draw on.
pub const LAYER: usize = 1;

/// Never open here; it is kept so that the rest of the program reads alike.
pub struct PrintWs {
    pub open: bool,
    pub undo: Vec<()>,
    pub redo: Vec<()>,
    pub lib: Library,
    pub perspective: bool,
}

impl PrintWs {
    pub fn undo(&mut self, _back: bool) {}
}

pub fn printing(_cad: &Cad) -> bool {
    false
}

/// No 3D Printing tab here: a 3MF opens as parts.
pub fn open_project(_cad: &mut Cad, _name: &str, _path: Option<std::path::PathBuf>, _bytes: &[u8]) -> bool {
    false
}

pub fn save_project(_cad: &mut Cad, _save_as: bool) {}

/// Post Process ▸ 3D Printing: the model is saved as a 3MF once it is built.
pub fn request(cad: &mut Cad, sources: Vec<Source>) {
    cad.print_req = Some(sources);
    cad.context_menu = None;
}

/// The sources for bodies of the model: the body itself in a part, its
/// component in an assembly.
pub fn sources_of(cad: &Cad, bodies: &[usize]) -> Vec<Source> {
    let mut v: Vec<Source> = vec![];
    for b in bodies {
        let s = match cad.out.labels.get(*b) {
            Some(l) if cad.in_assembly() => Source::Component(l.comp),
            _ => Source::Body(*b),
        };
        if !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

pub fn pivot(_cad: &Cad) -> Option<Vec3> {
    None
}

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintGizmos;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintEdges;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintHidden;

pub fn setup() {}

/// Saves the 3MF for a slicer of the user's.
pub fn enter_system(mut cad: ResMut<Cad>, kernel: NonSend<KernelRes>) {
    if cad.bypass_change_detection().print_req.is_none() || cad.lent || cad.needs_rebuild {
        return;
    }
    cad.print_req = None;
    commands::export_as(&mut cad, &kernel, commands::Format::ThreeMf);
    if cad.status.starts_with("Downloaded") || cad.status.starts_with("Exported") || cad.status.starts_with("Saved") {
        let s = format!("{} — open it in Bambu Studio, OrcaSlicer or PrusaSlicer to slice it.", cad.status);
        cad.set_status(s);
    }
}

pub fn sync() {}

pub fn draw() {}

pub fn keep_in_document(_cad: &mut Cad) {}

pub fn leave(_cad: &mut Cad) {}

pub fn slice_now(_cad: &mut Cad, _kernel: &mendy_kernel::Kernel, _printer: Option<&str>, _filament: Option<&str>, _process: Option<&str>, _settings: &std::collections::BTreeMap<String, String>, _save: Option<std::path::PathBuf>) -> Result<serde_json::Value, String> {
    Err("This build of Mendy CAD has no 3D printing workspace: export a 3MF and slice it in your slicer.".into())
}

pub mod slicer {
    pub fn own_presets() -> Option<std::path::PathBuf> {
        None
    }
}

pub mod ui {
    use super::*;

    pub const OVERLAYS: [&str; 0] = [];

    pub fn ribbon(_root: &mut egui::Ui, _cad: &mut Cad) {}

    pub fn workspace(root: &mut egui::Ui, _cad: &mut Cad, _vi: &crate::view::ViewInfo) -> (egui::Rect, bool) {
        (root.max_rect(), false)
    }

    pub fn hint(_cad: &Cad) -> Option<String> {
        None
    }

    pub fn status_right(_ui: &mut egui::Ui, _cad: &mut Cad) {}

    pub fn options_page(ui: &mut egui::Ui) {
        ui.label("This version of Mendy CAD has no slicer of its own: Post Process ▸ 3D Printing saves the model as a 3MF, to open in Bambu Studio, OrcaSlicer or PrusaSlicer.");
    }
}
