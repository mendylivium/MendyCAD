//! The units of the document in front. Values are mm, degrees and grams
//! everywhere else; here they become what the user sees and types.

pub use mendy_document::units::*;

use bevy_egui::egui;
use crate::state::Cad;

#[cfg(not(test))]
static NOW: std::sync::Mutex<Option<Units>> = std::sync::Mutex::new(None);
#[cfg(not(test))]
pub fn now() -> Units {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default()
}
#[cfg(not(test))]
fn set_now(u: Units) {
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(u);
}
// Tests run side by side.
#[cfg(test)]
thread_local!(static NOW: std::cell::Cell<Units> = std::cell::Cell::new(Units::default()));
#[cfg(test)]
pub fn now() -> Units {
    NOW.get()
}
#[cfg(test)]
pub fn set_now(u: Units) {
    NOW.set(u);
}

impl Cad {
    pub fn units(&self) -> Units {
        match &self.asm {
            Some(a) if self.in_assembly() => a.a.units,
            _ => self.doc.units,
        }
    }

    pub fn set_units(&mut self, u: Units) {
        if u == self.units() {
            return;
        }
        let assembly = self.in_assembly();
        match &mut self.asm {
            Some(a) if assembly => a.a.units = u,
            _ => self.doc.units = u,
        }
        self.dirty_file = true;
        set_now(u);
    }
}

/// Before anything is shown in a frame.
pub fn sync(cad: bevy::prelude::Res<Cad>) {
    set_now(cad.units());
}

/// The symbol of the length unit.
pub fn sym() -> &'static str {
    now().length.symbol()
}

/// A length with its unit.
pub fn len(mm: f64) -> String {
    let u = now();
    format!("{} {}", u.len(mm), u.length.symbol())
}

/// A typed length, in mm.
pub fn parse(text: &str) -> Option<f64> {
    now().parse(&crate::lang::typed(text), crate::ui::eval_expr)
}

/// In the status bar: the system, and a menu to choose another.
pub fn chooser(ui: &mut egui::Ui, cad: &mut Cad) {
    let u = cad.units();
    let b = egui::Button::new(egui::RichText::new(u.system()).size(12.0).strong()).frame(false);
    let r = ui.add(b).on_hover_text("Unit system of this document");
    egui::Popup::menu(&r).show(|ui| {
        ui.set_min_width(230.0);
        for (name, what, s) in SYSTEMS {
            if ui.selectable_label(u.system() == name, format!("{name} ({what})")).clicked() {
                cad.set_units(s);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Edit Document Units...").clicked() {
            crate::prefs_ui::open(cad, crate::prefs_ui::Page::Units);
            ui.close();
        }
    });
}
