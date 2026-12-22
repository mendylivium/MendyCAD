//! What Linear Pattern, Circular Pattern and Mirror have in common in the
//! PropertyManager: Options (Vary sketch, Geometry pattern, Propagate visual
//! properties) and Instances to Vary.

use bevy_egui::egui;
use mendy_document::equation::{DimInfo, DimKey};
use mendy_document::*;

use crate::state::Cad;
use crate::ui::{group_opt, mm_field, num_field};

/// The dimensions of the features to pattern, and of their sketches.
fn seed_dims(cad: &Cad, features: &[FeatureId]) -> Vec<DimInfo> {
    let mut owners: Vec<FeatureId> = features.to_vec();
    owners.extend(features.iter().filter_map(|f| cad.doc.get(*f)).flat_map(|f| f.kind.inputs()));
    cad.doc.dims().into_iter().filter(|d| owners.contains(&d.key.feature)).collect()
}

fn label(d: &DimInfo) -> String {
    format!("{}  ({})", d.name, value(d))
}

fn value(d: &DimInfo) -> String {
    if d.length { crate::scene::fmt_mm(d.value) } else { crate::scene::fmt_num(d.value) }
}

/// `round`: the pattern goes round an axis, its spacing being an angle.
pub fn options(ui: &mut egui::Ui, cad: &Cad, features: &[FeatureId], solve: &mut bool, visual: &mut bool, vary: &mut Option<DimKey>, round: bool) {
    group_opt(ui, "Options", |ui| {
        // The dimensions of the seed's sketches: one of them can be the way
        // the pattern goes.
        let of_sketch: Vec<DimInfo> = seed_dims(cad, features).into_iter().filter(|d| cad.doc.sketch(d.key.feature).is_some() && d.length != round).collect();
        let mut on = vary.is_some();
        let r = ui.add_enabled(!of_sketch.is_empty() || on, egui::Checkbox::new(&mut on, "Vary sketch"));
        let r = r.on_hover_text("Allows the pattern to change as it repeats: a dimension of the seed's sketch grows by the spacing, and the sketch is solved again for each instance, following its relations.");
        let r = r.on_disabled_hover_text(if round { "Needs a feature to pattern whose sketch has an angle dimension" } else { "Needs a feature to pattern whose sketch has a dimension" });
        if r.changed() {
            *vary = on.then(|| of_sketch.first().map(|d| d.key)).flatten();
        }
        if let Some(key) = vary {
            let name = of_sketch.iter().find(|d| d.key == *key).map_or_else(|| "(missing)".to_string(), label);
            ui.indent("vary_sketch", |ui| {
                ui.label("Pattern direction (dimension):");
                egui::ComboBox::from_id_salt("vary_dim").selected_text(name).show_ui(ui, |ui| {
                    for d in &of_sketch {
                        ui.selectable_value(key, d.key, label(d));
                    }
                });
            });
        }
        let mut copies = !*solve;
        let r = ui.add_enabled(vary.is_none(), egui::Checkbox::new(&mut copies, "Geometry pattern"));
        if r.on_hover_text("Copies the faces of the seed as they are, which is faster. When off, a feature that ends at a surface or a vertex is solved again for each instance, to end there.").changed() {
            *solve = !copies;
        }
        ui.checkbox(visual, "Propagate visual properties").on_hover_text("The instances get the appearance of the feature patterned.");
    });
}

/// Instances to Vary: the spacing and dimensions of the seed that grow from
/// one instance to the next. `two`: there is a Direction 2 as well.
pub fn vary(ui: &mut egui::Ui, cad: &Cad, features: &[FeatureId], grow: &mut [f64; 2], dims: &mut Vec<(DimKey, [f64; 2])>, two: bool, round: bool) {
    let id = egui::Id::new("instances_to_vary");
    let used = *grow != [0.0; 2] || !dims.is_empty();
    let mut on = used || ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let r = ui.add_enabled(!features.is_empty() || used, egui::Checkbox::new(&mut on, egui::RichText::new("Instances to Vary").strong()));
    if r.on_disabled_hover_text("Select a feature to pattern first").changed() && !on {
        *grow = [0.0; 2];
        dims.clear();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, on));
    if !on {
        return;
    }
    let ways = if two { 2 } else { 1 };
    ui.indent("vary_instances", |ui| {
        for (i, g) in grow.iter_mut().enumerate().take(ways) {
            let text = format!("Direction {} spacing increment", i + 1);
            if round { num_field(ui, &text, g, 0.5, -360.0..=360.0, "°") } else { mm_field(ui, &text, g, -1e6) };
        }
        let all = seed_dims(cad, features);
        let mut gone = None;
        for (i, (key, by)) in dims.iter_mut().enumerate() {
            let d = all.iter().find(|d| d.key == *key);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(d.map_or("(missing)", |d| d.name.as_str())).strong());
                ui.label(egui::RichText::new(d.map_or_else(String::new, value)).weak());
                if ui.small_button("x").on_hover_text("Keep this dimension as it is").clicked() {
                    gone = Some(i);
                }
            });
            for (n, b) in by.iter_mut().enumerate().take(ways) {
                ui.horizontal(|ui| {
                    ui.label(format!("   Direction {} increment", n + 1));
                    ui.add(egui::DragValue::new(b).update_while_editing(false).speed(0.1).max_decimals(4));
                });
            }
        }
        if let Some(i) = gone {
            dims.remove(i);
        }
        let free: Vec<&DimInfo> = all.iter().filter(|d| !dims.iter().any(|x| x.0 == d.key)).collect();
        if !free.is_empty() {
            egui::ComboBox::from_id_salt("vary_add").selected_text("Add a feature dimension...").show_ui(ui, |ui| {
                for d in free {
                    if ui.selectable_label(false, label(d)).clicked() {
                        dims.push((d.key, [1.0, 0.0]));
                    }
                }
            });
        }
    });
}
