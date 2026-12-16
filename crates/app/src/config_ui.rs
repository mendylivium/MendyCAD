//! ConfigurationManager, the Design Table of configurations, and File >
//! Properties, as in SolidWorks.

use std::collections::HashMap;

use bevy_egui::egui::{self, Color32, RichText, vec2};
use mendy_document::config::{Item, PROPS};

use crate::icons::{Icon, paint};
use crate::state::Cad;

const GRID: Color32 = Color32::from_rgb(205, 209, 216);
const HEAD: Color32 = Color32::from_rgb(226, 231, 239);
const ACTIVE: Color32 = Color32::from_rgb(214, 232, 252);

#[derive(Default)]
pub struct CfgUi {
    /// The ConfigurationManager is the tab in front.
    pub tab: bool,
    pub table: bool,
    pub props: bool,
    /// Add Configuration: the name being typed.
    pub new_name: Option<String>,
    /// The configuration whose properties are shown.
    pub edit: Option<usize>,
    /// Cells being typed in the Design Table.
    bufs: HashMap<(usize, usize), String>,
    /// The table or properties already took an undo step.
    editing: bool,
    pub error: Option<String>,
    /// Custom properties being typed.
    prop_bufs: Vec<(String, String)>,
    props_loaded: bool,
}

fn begin(cad: &mut Cad) {
    if !cad.cfg.editing {
        cad.checkpoint();
        cad.cfg.editing = true;
    }
}

fn report(cad: &mut Cad, errors: Vec<String>) {
    cad.cfg.error = errors.first().cloned();
    if let Some(e) = errors.first() {
        cad.set_status(e.clone());
    }
    cad.needs_rebuild = true;
}

/// Show a configuration: the part becomes what it says.
pub fn activate(cad: &mut Cad, index: usize) {
    if index == cad.doc.configs.active || index >= cad.doc.configs.list.len() {
        return;
    }
    cad.checkpoint();
    let errors = cad.doc.activate_config(index);
    report(cad, errors);
    cad.set_status(format!("Configuration \"{}\" is shown.", cad.doc.config_name()));
}

/// Make something differ between configurations, then show the table.
pub fn configure(cad: &mut Cad, item: Item) {
    cad.checkpoint();
    match cad.doc.configure(item) {
        Ok(_) => {
            cad.cfg.table = true;
            cad.cfg.bufs.clear();
            cad.cfg.editing = true;
        }
        Err(e) => cad.set_status(e),
    }
}

fn add_config(cad: &mut Cad, name: &str) {
    cad.checkpoint();
    match cad.doc.add_config(name) {
        Ok(_) => {
            cad.cfg.new_name = None;
            cad.cfg.edit = Some(cad.doc.configs.active);
            cad.cfg.bufs.clear();
            report(cad, vec![]);
            cad.set_status(format!("Configuration \"{}\" added and shown. Change what should differ, then show another one.", cad.doc.config_name()));
        }
        Err(e) => cad.cfg.error = Some(e),
    }
}

fn next_name(cad: &Cad) -> String {
    let names = cad.doc.config_names();
    (1..).map(|n| format!("Configuration{n}")).find(|n| !names.iter().any(|x| x.eq_ignore_ascii_case(n))).unwrap_or_default()
}

/// The ConfigurationManager, in the left panel.
pub fn manager(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.add_space(4.0);
    let count = cad.doc.configs.list.len().max(1);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
        paint(ui.painter(), r, Icon::Config, true);
        ui.label(RichText::new(format!("{} Configuration{}  ({})", cad.doc.name, if count > 1 { "s" } else { "" }, cad.doc.config_name())).strong());
    });
    ui.add_space(2.0);
    let names = cad.doc.config_names();
    let active = if cad.doc.configs.is_empty() { 0 } else { cad.doc.configs.active };
    let mut show = None;
    let mut delete = None;
    for (i, name) in names.iter().enumerate() {
        let on = i == active;
        let text = if on { format!("{name} [ {} ]", cad.doc.name) } else { name.clone() };
        let resp = ui
            .horizontal(|ui| {
                ui.add_space(14.0);
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                paint(ui.painter(), r, Icon::Config, on);
                let label = egui::Button::selectable(cad.cfg.edit == Some(i), if on { RichText::new(text).strong() } else { RichText::new(text) }).frame(false);
                ui.add(label)
            })
            .inner;
        let resp = resp.on_hover_text("Double-click to show this configuration. Right-click for more.");
        if resp.double_clicked() {
            show = Some(i);
        } else if resp.clicked() {
            cad.cfg.edit = Some(i);
        }
        resp.context_menu(|ui| {
            if crate::icons::menu_item_on(ui, !on, "Show Configuration").clicked() {
                show = Some(i);
                ui.close();
            }
            if crate::icons::menu_item(ui, "Properties...").clicked() {
                cad.cfg.edit = Some(i);
                ui.close();
            }
            if crate::icons::menu_item(ui, "Design Table...").clicked() {
                cad.cfg.table = true;
                ui.close();
            }
            if crate::icons::menu_item_on(ui, !on && names.len() > 1, "Delete").clicked() {
                delete = Some(i);
                ui.close();
            }
        });
    }
    if let Some(i) = show {
        if cad.doc.configs.is_empty() {
            cad.set_status("This is the only configuration.");
        } else {
            activate(cad, i);
        }
    }
    if let Some(i) = delete {
        cad.checkpoint();
        if let Err(e) = cad.doc.delete_config(i) {
            cad.set_status(e);
        }
        cad.cfg.edit = None;
        cad.cfg.bufs.clear();
    }
    ui.add_space(6.0);
    match cad.cfg.new_name.clone() {
        Some(mut name) => {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label("Name");
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(130.0));
                if !r.has_focus() && !ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                cad.cfg.new_name = Some(name.clone());
                if ui.button("OK").clicked() || enter {
                    add_config(cad, &name);
                }
                if ui.button("Cancel").clicked() {
                    cad.cfg.new_name = None;
                }
            });
        }
        None => {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                if ui.button("Add Configuration...").on_hover_text("A copy of the configuration shown, made the one shown.").clicked() {
                    cad.cfg.new_name = Some(next_name(cad));
                    cad.cfg.error = None;
                }
                if ui.button("Design Table...").on_hover_text("The table of configurations: what differs, and its value in each.").clicked() {
                    cad.cfg.table = true;
                }
            });
        }
    }
    if let Some(e) = &cad.cfg.error {
        ui.label(RichText::new(e).color(Color32::from_rgb(190, 30, 30)));
    }
    // Configuration Properties.
    if let Some(i) = cad.cfg.edit.filter(|i| *i < cad.doc.configs.list.len()) {
        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("Configuration Properties").strong());
        let mut c = cad.doc.configs.list[i].clone();
        let mut name = c.name.clone();
        let mut changed = false;
        egui::Grid::new("cfg_props").num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            ui.label("Configuration name");
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(150.0));
            if r.lost_focus() && name != c.name {
                begin(cad);
                if let Err(e) = cad.doc.rename_config(i, &name) {
                    cad.set_status(e);
                }
                c.name = cad.doc.configs.list[i].name.clone();
            }
            ui.end_row();
            ui.label("Description");
            changed |= ui.add(egui::TextEdit::singleline(&mut c.description).desired_width(150.0)).changed();
            ui.end_row();
            ui.label("Part number");
            changed |= ui.add(egui::TextEdit::singleline(&mut c.part_number).desired_width(150.0).hint_text(cad.doc.name.clone())).on_hover_text("In the Bill of Materials. Empty: the name of the part.").changed();
            ui.end_row();
            ui.label("");
            if ui.small_button("Use configuration name").clicked() {
                c.part_number = c.name.clone();
                changed = true;
            }
            ui.end_row();
        });
        if changed {
            begin(cad);
            let row = &mut cad.doc.configs.list[i];
            (row.description, row.part_number) = (c.description, c.part_number);
            cad.dirty_file = true;
        }
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Right-click a feature in the FeatureManager and pick Configure Feature, or add columns in the Design Table, to make it differ between configurations.").weak().size(11.5));
}

/// Things that can be made a column of the table.
fn candidates(cad: &Cad) -> Vec<(Item, String)> {
    let doc = &cad.doc;
    let mut out = vec![];
    for d in doc.dims() {
        let item = Item::Dim(d.key);
        if doc.configured(&item).is_none() && doc.link(d.key).is_none() {
            out.push((item, format!("{}  = {}", d.name, (d.value * 1e4).round() / 1e4)));
        }
    }
    for f in &doc.features {
        let item = Item::Suppress(f.id);
        if doc.configured(&item).is_none() {
            out.push((item, format!("$STATE@{}  (suppressed or not)", f.name)));
        }
    }
    for g in &doc.globals {
        let item = Item::Var(g.name.clone());
        if doc.configured(&item).is_none() {
            out.push((item, format!("\"{}\"  (global variable)", g.name)));
        }
    }
    if doc.configured(&Item::Material).is_none() {
        out.push((Item::Material, "$MATERIAL".into()));
    }
    out
}

/// The Design Table, and File > Properties.
pub fn windows(ctx: &egui::Context, cad: &mut Cad) {
    table_window(ctx, cad);
    props_window(ctx, cad);
}

fn table_window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.cfg.table {
        cad.cfg.bufs.clear();
        return;
    }
    let mut open = true;
    let mut close = false;
    egui::Window::new("Design Table").default_pos(egui::pos2(420.0, 220.0)).open(&mut open).collapsible(false).resizable(true).default_size(vec2(760.0, 300.0)).show(ctx, |ui| {
        ui.label(RichText::new("A row for each configuration; a column for each thing that differs. Numbers may be expressions (\"2*W\", \"1 in\"); suppression is S or U.").weak());
        ui.add_space(4.0);
        let items = cad.doc.configs.items.clone();
        let rows = cad.doc.configs.list.clone();
        if rows.is_empty() {
            ui.label("There is one configuration, Default. Add a column to start the table.");
        }
        egui::ScrollArea::both().max_height(ui.available_height() - 70.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("design_table").striped(true).spacing(vec2(2.0, 2.0)).min_col_width(70.0).show(ui, |ui| {
                ui.label(RichText::new("Configuration").strong());
                let mut drop = None;
                for (c, item) in items.iter().enumerate() {
                    let resp = ui.label(RichText::new(cad.doc.item_label(item)).strong().background_color(HEAD)).on_hover_text("Right-click to make it the same in every configuration.");
                    resp.context_menu(|ui| {
                        if ui.button("Same in all configurations (remove column)").clicked() {
                            drop = Some(c);
                            ui.close();
                        }
                    });
                }
                ui.end_row();
                for (r, row) in rows.iter().enumerate() {
                    let on = r == cad.doc.configs.active;
                    let name = ui.add(egui::Button::selectable(on, if on { RichText::new(&row.name).strong() } else { RichText::new(&row.name) })).on_hover_text("Double-click to show this configuration.");
                    if name.double_clicked() {
                        activate(cad, r);
                        cad.cfg.bufs.clear();
                    }
                    for c in 0..items.len() {
                        let shown = row.cells.get(c).cloned().unwrap_or_default();
                        let buf = cad.cfg.bufs.entry((r, c)).or_insert(shown.clone());
                        let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(90.0).background_color(if on { ACTIVE } else { Color32::WHITE }));
                        if resp.lost_focus() && *buf != shown {
                            let v = buf.clone();
                            begin(cad);
                            let errors = cad.doc.set_config_cell(r, c, &v);
                            report(cad, errors);
                            cad.cfg.bufs.clear();
                        }
                    }
                    ui.end_row();
                }
                if let Some(c) = drop {
                    begin(cad);
                    cad.doc.unconfigure(c);
                    cad.cfg.bufs.clear();
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            let list = candidates(cad);
            egui::ComboBox::from_id_salt("cfg_add_column").selected_text("Add column...").width(280.0).height(360.0).show_ui(ui, |ui| {
                for (item, label) in list {
                    if ui.selectable_label(false, label).clicked() {
                        begin(cad);
                        if let Err(e) = cad.doc.configure(item) {
                            cad.set_status(e);
                        }
                        cad.cfg.bufs.clear();
                    }
                }
            });
            if ui.button("Add Configuration").clicked() {
                let name = next_name(cad);
                add_config(cad, &name);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        if let Some(e) = &cad.cfg.error {
            ui.label(RichText::new(e).color(Color32::from_rgb(190, 30, 30)));
        }
    });
    if close || !open {
        cad.cfg.table = false;
        cad.cfg.editing = false;
        cad.cfg.bufs.clear();
    }
    let _ = GRID;
}

/// File > Properties: the custom properties of the part.
fn props_window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.cfg.props {
        cad.cfg.props_loaded = false;
        return;
    }
    if !cad.cfg.props_loaded {
        cad.cfg.prop_bufs = cad.doc.props.iter().map(|p| (p.name.clone(), p.value.clone())).collect();
        cad.cfg.props_loaded = true;
    }
    let mut open = true;
    let (mut ok, mut cancel) = (false, false);
    egui::Window::new("Summary Information").default_pos(egui::pos2(420.0, 220.0)).open(&mut open).collapsible(false).resizable(true).default_size(vec2(560.0, 320.0)).show(ctx, |ui| {
        ui.label(RichText::new("Custom").strong());
        ui.label(RichText::new("They fill the Bill of Materials, and notes and sketch text that say $PRP:\"Name\" (or $PRP:Name). Description and part number can differ per configuration (ConfigurationManager > Properties).").weak());
        ui.add_space(4.0);
        let mut remove = None;
        egui::Grid::new("custom_props").striped(true).num_columns(3).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
            ui.label(RichText::new("Property Name").strong());
            ui.label(RichText::new("Value / Text Expression").strong());
            ui.label("");
            ui.end_row();
            let n = cad.cfg.prop_bufs.len();
            for i in 0..n {
                let (name, value) = &mut cad.cfg.prop_bufs[i];
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(name).desired_width(130.0));
                    egui::ComboBox::from_id_salt(("prop_name", i)).selected_text("").width(18.0).show_ui(ui, |ui| {
                        for p in PROPS {
                            if ui.selectable_label(false, p).clicked() {
                                *name = p.to_string();
                            }
                        }
                    });
                });
                ui.add(egui::TextEdit::singleline(value).desired_width(260.0));
                if ui.small_button("x").on_hover_text("Delete").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            cad.cfg.prop_bufs.remove(i);
        }
        let used: Vec<String> = cad.cfg.prop_bufs.iter().map(|p| p.0.to_lowercase()).collect();
        if ui.button("Add Property").clicked() {
            let name = PROPS.iter().find(|p| !used.contains(&p.to_lowercase())).map_or(String::new(), |p| p.to_string());
            cad.cfg.prop_bufs.push((name, String::new()));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ok = ui.button("OK").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if ok {
        let bufs = std::mem::take(&mut cad.cfg.prop_bufs);
        let now: Vec<(String, String)> = cad.doc.props.iter().map(|p| (p.name.clone(), p.value.clone())).collect();
        if bufs != now {
            cad.checkpoint();
            cad.doc.props.clear();
            for (n, v) in bufs {
                cad.doc.set_prop(&n, &v);
            }
            // Sketch text that says $PRP:"Name" changes with them.
            cad.needs_rebuild = true;
        }
    }
    if ok || cancel || !open {
        cad.cfg.props = false;
    }
}
