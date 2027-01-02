//! Questions in the middle of the window. Nothing waits for the answer: what
//! asked is simply done again once it is there.

use bevy_egui::egui::{self, Align2, Color32, FontId, RichText, Stroke, pos2, vec2};

use crate::commands;
use crate::icons::{Icon, paint};
use crate::platform::Answer;
use crate::state::Cad;

/// What wanted to know, to be done again.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Quit,
    NewPart,
    NewAssembly,
    Open,
    Close,
    OpenPath(std::path::PathBuf),
    Drop(std::path::PathBuf),
    /// Save Bodies made this assembly.
    Made(String, Option<std::path::PathBuf>, String),
    Back,
    /// A part or subassembly with changes goes back to its assembly: are
    /// they kept?
    Leave,
    MakeAssembly,
    /// A document kept in the browser.
    OpenStored(String),
}

#[derive(Clone, Debug)]
pub struct Prompt {
    pub name: String,
    /// The document asked about: two open with one name are two questions.
    uid: u64,
    next: Next,
}

/// Save what has this name, of the document in front? Cancel, as long as
/// it is not known.
pub fn ask(cad: &mut Cad, name: &str, next: Next) -> Answer {
    let key = (cad.uid, name.to_string());
    if let Some(a) = cad.answers.iter().find(|a| a.0 == key) {
        return a.1;
    }
    let next = cad.pending.clone().unwrap_or(next);
    cad.prompt = Some(Prompt { name: name.to_string(), uid: cad.uid, next });
    Answer::Cancel
}

/// Does the assembly take over what was changed in this part?
pub fn ask_to_keep(cad: &mut Cad, name: &str) {
    cad.prompt = Some(Prompt { name: name.to_string(), uid: cad.uid, next: Next::Leave });
}

pub fn answer(cad: &mut Cad, a: Answer) {
    let Some(p) = cad.prompt.take() else { return };
    if p.next == Next::Leave {
        match a {
            Answer::Save => drop(crate::assembly::back(cad)),
            Answer::Discard => crate::assembly::discard(cad),
            Answer::Cancel => {}
        }
        return;
    }
    if a == Answer::Cancel {
        cad.answers.clear();
        return;
    }
    cad.answers.push(((p.uid, p.name), a));
    match p.next {
        Next::Quit => cad.quit = commands::confirm_discard(cad, Next::Quit),
        Next::NewPart => commands::new_doc(cad),
        Next::NewAssembly => crate::assembly::new_assembly(cad),
        Next::Open => commands::open_doc(cad),
        Next::Close => commands::close_doc(cad),
        Next::OpenPath(p) => crate::bodies::open_source(cad, p),
        Next::Drop(p) => crate::import_ui::drop_file(cad, p),
        Next::Made(name, path, text) => crate::bodies::open_made(cad, name, path, text),
        Next::Back => {
            crate::assembly::back(cad);
        }
        Next::Leave => {}
        Next::MakeAssembly => crate::assembly::make_from_part(cad),
        Next::OpenStored(name) => crate::stored::open_doc(cad, name),
    }
    if cad.prompt.is_none() {
        cad.answers.clear();
    }
}

/// A modal window in the colors of the program.
pub fn modal<R>(ctx: &egui::Context, id: &str, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(Color32::from_rgb(248, 248, 249)).stroke(Stroke::new(1.0, Color32::from_rgb(150, 156, 168))).corner_radius(4.0).shadow(ctx.global_style().visuals.window_shadow);
    egui::Modal::new(egui::Id::new(id)).frame(frame).backdrop_color(Color32::from_black_alpha(70)).show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(width, 32.0), egui::Sense::hover());
        ui.painter().rect_filled(r, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, Color32::from_rgb(232, 234, 238));
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, Color32::from_rgb(205, 208, 214)));
        ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(13.0), Color32::from_rgb(40, 44, 52));
        egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 16, bottom: 14 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        }).inner
    }).inner
}

pub fn button(ui: &mut egui::Ui, text: &str, main: bool) -> bool {
    let b = if main {
        egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(Color32::from_rgb(0, 102, 204))
    } else {
        egui::Button::new(text)
    };
    // (Its text in the middle, whichever way the rest is laid out.)
    let wide = ui.painter().layout_no_wrap(text.into(), egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE).size().x;
    ui.add_sized(vec2((wide + 24.0).max(92.0), 28.0), b).clicked()
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(p) = cad.prompt.clone() else { return };
    let mut out = None;
    let (icon, title, told, keep, lose) = if p.next == Next::Leave {
        (Icon::Assembly, format!("Keep the changes to {} in the assembly?", p.name), "Discard brings back the part as it was when it was opened.", "Keep", "Discard")
    } else {
        (Icon::Save, format!("Save changes to {}?", p.name), "What is not saved will be lost.", "Save", "Don't Save")
    };
    modal(ctx, "prompt", "Mendy CAD", 400.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 21.0, Color32::from_rgb(226, 238, 251));
            paint(ui.painter(), egui::Rect::from_center_size(r.center(), vec2(24.0, 24.0)), icon, true);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(title).size(14.5).strong()).wrap());
                ui.label(RichText::new(told).weak());
            });
        });
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "Cancel", false) {
                out = Some(Answer::Cancel);
            }
            if button(ui, lose, false) {
                out = Some(Answer::Discard);
            }
            if button(ui, keep, true) {
                out = Some(Answer::Save);
            }
        });
    });
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            out = Some(Answer::Cancel);
        } else if i.key_pressed(egui::Key::Enter) && out.is_none() {
            out = Some(Answer::Save);
        }
    });
    if let Some(a) = out {
        answer(cad, a);
    }
}

/// SolidWorks' Confirm Delete: what goes, and whether the sketches the
/// features absorbed and the features built on them go too.
pub fn confirm_delete(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut c) = cad.confirm_delete.clone() else { return };
    let (taken, kids) = cad.doc.going_with(&c.ids, c.absorbed, c.children);
    // What the boxes would add, to show only those that do something.
    let (could_take, could_kids) = cad.doc.going_with(&c.ids, true, true);
    let name = |id: &mendy_document::FeatureId| cad.feature_name(*id);
    let mut rows: Vec<(String, &str)> = c.ids.iter().map(|i| (name(i), "")).collect();
    rows.extend(taken.iter().map(|i| (name(i), "Absorbed")));
    rows.extend(kids.iter().map(|i| (name(i), "Child")));
    let mut out = None;
    modal(ctx, "confirm_delete", "Confirm Delete", 420.0, |ui| {
        ui.label(RichText::new("Delete these items?").size(13.5).strong());
        ui.add_space(4.0);
        egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_rgb(170, 176, 186))).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (n, kind) in &rows {
                    ui.horizontal(|ui| {
                        ui.label(n.as_str());
                        if !kind.is_empty() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(*kind).weak());
                            });
                        }
                    });
                }
            });
        });
        ui.add_space(6.0);
        ui.add_enabled_ui(!could_take.is_empty(), |ui| {
            ui.checkbox(&mut c.absorbed, "Delete absorbed features");
        });
        ui.add_enabled_ui(!could_kids.is_empty(), |ui| {
            ui.checkbox(&mut c.children, "Delete child features");
        });
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "Cancel", false) {
                out = Some(false);
            }
            if button(ui, "Yes", true) {
                out = Some(true);
            }
        });
    });
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            out = Some(false);
        } else if i.key_pressed(egui::Key::Enter) && out.is_none() {
            out = Some(true);
        }
    });
    match out {
        Some(true) => {
            cad.confirm_delete = None;
            let names = crate::commands::delete_features_with(cad, &c.ids, c.absorbed, c.children);
            if !names.is_empty() {
                cad.set_status(format!("Deleted: {}", names.join(", ")));
            }
        }
        Some(false) => cad.confirm_delete = None,
        None => cad.confirm_delete = Some(c),
    }
}
