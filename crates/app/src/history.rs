//! The History folder of the tree: the features made or changed last, the
//! latest first, to come back to one without looking for it.

use bevy_egui::egui::{self, pos2};
use mendy_document::*;

use crate::icons::{Icon, menu_item};
use crate::state::{Cad, Sel};

/// How many are listed.
const MANY: usize = 10;

impl Cad {
    /// Puts the features that the last edit made or changed at the top.
    pub fn note_history(&mut self) {
        let (Some(was), false) = (self.undo.back(), self.in_assembly()) else { return };
        // (While sketching it can only be the sketch: comparing all of them at
        // every line would be felt.)
        match self.sketch.as_ref().map(|s| s.feature) {
            Some(id) if self.doc.recent.first() == Some(&id) => {}
            Some(id) => self.doc.touch_recent(&[id]),
            None => self.doc.note_recent(was),
        }
    }

    /// Those listed. (A part from before they were kept, or one just read,
    /// begins with those at the end of its tree.)
    pub fn recent_features(&self) -> Vec<FeatureId> {
        let kept: Vec<FeatureId> = self.doc.recent.iter().copied().filter(|id| self.doc.get(*id).is_some()).take(MANY).collect();
        if kept.is_empty() { self.doc.features.iter().rev().take(MANY).map(|f| f.id).collect() } else { kept }
    }
}

pub fn folder(ui: &mut egui::Ui, cad: &mut Cad, additive: bool, hover: &mut Option<Sel>, action: &mut Option<(FeatureId, &'static str)>) {
    // Looked at when something was edited or built, not at every frame.
    let now = (cad.edits, cad.shape_version);
    if cad.history_seen != now {
        cad.history_seen = now;
        cad.note_history();
    }
    let list = cad.recent_features();
    let r = crate::ui::tree_row(ui, Icon::Folder, "History", 14.0, false, false, list.is_empty(), false);
    if list.is_empty() {
        r.on_hover_text("The features made or changed last are listed here.");
        return;
    }
    crate::ui::triangle(ui.painter(), pos2(r.rect.left() + 11.0, r.rect.center().y), cad.history_open);
    if r.on_hover_text("The features made or changed last, the latest first.").clicked() {
        cad.history_open = !cad.history_open;
    }
    if !cad.history_open {
        return;
    }
    for id in list {
        let Some(f) = cad.doc.get(id) else { continue };
        let (name, icon, off) = (f.name.clone(), crate::ui::feature_icon(&f.kind), f.suppressed);
        let sketch = matches!(f.kind, FeatureKind::Sketch { .. });
        let s = Sel::Feature(id);
        let bad = cad.out.errors.contains_key(&id);
        let r = crate::ui::tree_row(ui, icon, &name, 30.0, cad.is_selected(s), cad.hover == Some(s), off, bad);
        if r.hovered() {
            *hover = Some(s);
        }
        if r.clicked() {
            crate::ui::tree_click(cad, s, additive);
        }
        if r.double_clicked() {
            *action = Some((id, "edit"));
        }
        r.context_menu(|ui| {
            if menu_item(ui, if sketch { "Edit Sketch" } else { "Edit Feature" }).clicked() {
                *action = Some((id, "edit"));
                ui.close();
            }
            if menu_item(ui, "Show in Tree").clicked() {
                show(cad, id);
                ui.close();
            }
        });
    }
}

/// Scrolls the tree to the feature, its folder opened, and selects it.
fn show(cad: &mut Cad, id: FeatureId) {
    let top = cad.doc.consumer_of(id).unwrap_or(id);
    if let Some(k) = cad.doc.folder_of(top) {
        cad.doc.folders[k].closed = false;
    }
    cad.selection = vec![Sel::Feature(id)];
    cad.tree_goto = Some(id);
}
