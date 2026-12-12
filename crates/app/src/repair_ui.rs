//! The Repair Sketch window: the gaps of the sketch, one after the other.

use std::hash::{Hash, Hasher};

use bevy_egui::egui::{self, Color32};
use mendy_document::repair::{self, Problem};
use mendy_document::sketch::Sketch;

use crate::commands::ViewRequest;
use crate::scene::fmt_mm;
use crate::state::Cad;
use crate::ui::num_field;

pub struct Repair {
    pub tolerance: f64,
    pub list: Vec<Problem>,
    pub at: usize,
    key: u64,
    /// The view follows what is shown.
    zoom: bool,
    note: String,
}

fn key(s: &Sketch, tolerance: f64) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tolerance.to_bits().hash(&mut h);
    for p in &s.points {
        (p.deleted, p.pos.x.to_bits(), p.pos.y.to_bits()).hash(&mut h);
    }
    for e in &s.entities {
        // Circles have a radius that is no point.
        format!("{:?}{}{}", e.kind, e.deleted, e.construction).hash(&mut h);
    }
    h.finish()
}

/// Open or close the window.
pub fn toggle(cad: &mut Cad) {
    if cad.repair.take().is_none() && cad.sketch.is_some() {
        cad.repair = Some(Box::new(Repair { tolerance: 0.5, list: vec![], at: 0, key: 0, zoom: true, note: String::new() }));
        refresh(cad);
        show(cad);
    }
}

/// Look again, if the sketch changed.
fn refresh(cad: &mut Cad) -> bool {
    let Some(mut r) = cad.repair.take() else { return false };
    let mut new = false;
    if let Some(s) = cad.active_sketch() {
        let k = key(s, r.tolerance);
        if k != r.key {
            let old = r.list.get(r.at).cloned();
            r.key = k;
            r.list = repair::find(s, r.tolerance);
            // Stay with the one that was shown, or at least near it.
            let near = old.and_then(|o| (0..r.list.len()).min_by(|a, b| r.list[*a].at.distance(o.at).total_cmp(&r.list[*b].at.distance(o.at))));
            r.at = near.unwrap_or(0);
            new = true;
        }
    }
    cad.repair = Some(r);
    new
}

/// Bring the present problem into view.
fn show(cad: &mut Cad) {
    let Some((p, sess)) = cad.repair.as_ref().and_then(|r| r.list.get(r.at)).zip(cad.sketch.as_ref()) else { return };
    let wide = (p.size * 12.0).clamp(2.0, 60.0);
    let wide = cad.active_sketch().and_then(|s| s.bounds()).map_or(wide, |(a, b)| wide.max((b - a).max_element() * 0.04));
    let at = sess.frame.to_world(p.at);
    cad.view_requests.push(ViewRequest::Spot(at, wide));
}

enum Do {
    Go(usize),
    Fix,
    FixAll,
    Zoom,
    Fit,
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if cad.repair.is_none() {
        return;
    }
    if cad.sketch.is_none() {
        cad.repair = None;
        return;
    }
    refresh(cad);
    let Some(mut r) = cad.repair.take() else { return };
    let mut open = true;
    let mut todo: Option<Do> = None;
    let n = r.list.len();
    let fixable = r.list.iter().filter(|p| p.fixable()).count();
    let (green, red) = (Color32::from_rgb(20, 130, 60), Color32::from_rgb(190, 0, 0));
    egui::Window::new("Repair Sketch").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.set_width(330.0);
        ui.label("Showing gaps smaller than:");
        num_field(ui, "Gap size", &mut r.tolerance, 0.01, 0.00001..=100.0, "mm");
        ui.separator();
        if n == 0 {
            ui.label(egui::RichText::new("✔  No problems found.").color(green).strong());
        }
        if let Some(p) = r.list.get(r.at) {
            ui.horizontal(|ui| {
                if ui.add_enabled(n > 1, egui::Button::new("◀")).on_hover_text("Previous").clicked() {
                    todo = Some(Do::Go((r.at + n - 1) % n));
                }
                ui.label(egui::RichText::new(format!("{} of {n}", r.at + 1)).strong());
                if ui.add_enabled(n > 1, egui::Button::new("▶")).on_hover_text("Next").clicked() {
                    todo = Some(Do::Go((r.at + 1) % n));
                }
                if ui.checkbox(&mut r.zoom, "Zoom to it").changed() {
                    todo = Some(if r.zoom { Do::Zoom } else { Do::Fit });
                }
            });
            let size = if p.size > 0.0 { format!("   {} {}", if p.size < 0.01 { mendy_document::units::trim(crate::units::now().from_mm(p.size), 8) } else { fmt_mm(p.size) }, crate::units::sym()) } else { String::new() };
            ui.label(egui::RichText::new(format!("{}{size}", p.title())).color(red).strong());
            ui.label(egui::RichText::new(p.hint()).weak());
            ui.horizontal(|ui| {
                if ui.add_enabled(p.fixable(), egui::Button::new("Fix")).clicked() {
                    todo = Some(Do::Fix);
                }
                if ui.add_enabled(fixable > 0, egui::Button::new(format!("Fix All ({fixable})"))).clicked() {
                    todo = Some(Do::FixAll);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (i, p) in r.list.iter().enumerate() {
                    let text = format!("{}.  {}   ({}, {})", i + 1, p.title(), fmt_mm(p.at.x), fmt_mm(p.at.y));
                    if ui.selectable_label(i == r.at, text).clicked() {
                        todo = Some(Do::Go(i));
                    }
                }
            });
        }
        if !r.note.is_empty() {
            ui.label(r.note.as_str());
        }
    });
    if !open {
        if r.zoom {
            cad.view_requests.push(ViewRequest::Fit);
        }
        return;
    }
    let (zoom, tolerance, problem) = (r.zoom, r.tolerance, r.list.get(r.at).cloned());
    match &todo {
        Some(Do::Go(i)) => {
            r.at = *i;
            r.note.clear();
        }
        Some(Do::Fix | Do::FixAll) => r.note.clear(),
        _ => {}
    }
    cad.repair = Some(r);
    match todo {
        Some(Do::Go(_)) if zoom => show(cad),
        Some(Do::Zoom) => show(cad),
        Some(Do::Fit) => cad.view_requests.push(ViewRequest::Fit),
        Some(Do::Fix) => {
            let Some(p) = problem else { return };
            cad.checkpoint();
            let done = cad.active_sketch_mut().map_or(Err("The sketch is gone.".into()), |s| repair::fix(s, &p));
            match done {
                Ok(()) => after(cad, "Fixed.".into()),
                Err(e) => {
                    cad.undo.pop_back();
                    note(cad, e);
                }
            }
        }
        Some(Do::FixAll) => {
            cad.checkpoint();
            let (n, left) = cad.active_sketch_mut().map_or((0, vec![]), |s| repair::fix_all(s, tolerance));
            if n == 0 {
                cad.undo.pop_back();
            }
            after(cad, format!("{n} fixed, {} left.", left.len()));
        }
        _ => {}
    }
}

fn note(cad: &mut Cad, text: String) {
    if let Some(r) = &mut cad.repair {
        r.note = text;
    }
}

fn after(cad: &mut Cad, text: String) {
    note(cad, text);
    cad.selection.clear();
    cad.needs_rebuild = true;
    refresh(cad);
    if cad.repair.as_ref().is_some_and(|r| r.zoom && !r.list.is_empty()) {
        show(cad);
    } else if cad.repair.as_ref().is_some_and(|r| r.list.is_empty()) {
        cad.view_requests.push(ViewRequest::Fit);
    }
}
