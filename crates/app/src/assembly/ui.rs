//! Assembly mode: menus, CommandManager, tree and PropertyManager.

use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke, pos2, vec2};
use mendy_document::StdAxis;

use super::*;
use crate::camera::StdView;
use crate::commands::KernelRes;
use crate::evaluate::Colors;
use crate::icons::{Badge, Icon, icon_button};
use crate::titlebar::{self, TitleBar};
use crate::ui::{Removed, group_opt, num_field, pm_header, sel_list, tree_row, triangle};

const BAR: Color32 = Color32::from_rgb(232, 234, 238);
const PANEL: Color32 = Color32::from_rgb(240, 241, 243);
const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const RED: Color32 = Color32::from_rgb(190, 0, 0);

fn insert(cad: &mut Cad) {
    cancel(cad);
    platform::open(platform::Pick::Component);
}

fn show_all(cad: &mut Cad) {
    if cad.asm.as_ref().is_some_and(|a| a.a.comps.iter().any(|c| c.hidden)) {
        act(cad, 0, Do::ShowAll);
    }
}

fn toggle_explode(cad: &mut Cad) {
    cancel(cad);
    motion::leave(cad);
    with(cad, |asm, cad| {
        asm.explode_open = !asm.explode_open;
        asm.explode = if asm.explode_open { 0.5 } else { 0.0 };
        show(asm, cad);
    });
    cad.view_requests.push(ViewRequest::Fit);
}

/// Menu bar and CommandManager.
pub fn bars(root: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes, bar: &mut TitleBar, quit: &mut bool) {
    menu_bar(root, cad, kernel, bar, quit);
    command_manager(root, cad);
}

pub fn menu_bar(ui: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes, bar: &mut TitleBar, quit: &mut bool) {
    egui::Panel::top("asm_menubar").frame(egui::Frame::new().fill(BAR).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        if cad.asm.as_ref().is_some_and(|a| a.locked()) {
            ui.disable();
        }
        ui.horizontal(|ui| {
            crate::home::brand(ui, bar);
            ui.separator();
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                let item = |ui: &mut egui::Ui, text: &str| {
                    let hit = crate::icons::menu_item(ui, text).clicked();
                    if hit {
                        ui.close();
                    }
                    hit
                };
                ui.menu_button("File", |ui| {
                    if item(ui, "New Part...           Ctrl+N") {
                        commands::new_doc(cad);
                    }
                    if item(ui, "New Assembly...") {
                        new_assembly(cad);
                    }
                    if item(ui, "Open...               Ctrl+O") {
                        commands::open_doc(cad);
                    }
                    crate::home::recent_menu(ui, &mut cad.open_next);
                    if item(ui, "Close                  Ctrl+W") {
                        commands::close_doc(cad);
                    }
                    if item(ui, "Save                    Ctrl+S") {
                        commands::save_doc(cad, false);
                    }
                    if item(ui, "Save As...") {
                        commands::save_doc(cad, true);
                    }
                    if crate::platform::WEB && item(ui, "Download a Copy") {
                        crate::platform::download_copy(cad);
                    }
                    if item(ui, "Pack and Go...") {
                        super::pack::start_pack(cad);
                    }
                    ui.separator();
                    if item(ui, "Make Drawing from Assembly") {
                        cancel(cad);
                        crate::drawing::make(cad);
                    }
                    ui.separator();
                    crate::ui::export_menu(ui, cad, kernel);
                    if !platform::WEB && crate::icons::menu_item(ui, "Exit").clicked() {
                        *quit = true;
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if item(ui, "Undo   Ctrl+Z") {
                        cad.undo();
                    }
                    if item(ui, "Redo   Ctrl+Y") {
                        cad.redo();
                    }
                    ui.separator();
                    if item(ui, "Rebuild   Ctrl+B") {
                        super::reload_parts(cad);
                        cad.needs_rebuild = true;
                    }
                    if item(ui, "Delete    Del") {
                        delete_selected(cad);
                    }
                });
                ui.menu_button("View", |ui| {
                    crate::ui::display_menu(ui, cad);
                    crate::icons::submenu(ui, Icon::Eye, "Hide/Show", |ui| {
                        crate::icons::menu_check(ui, &mut cad.show_planes, Icon::Plane, "Planes");
                        crate::prefs::show_items(ui, "");
                    });
                    crate::side::menu_row(ui, cad);
                    ui.separator();
                    for v in [StdView::Front, StdView::Back, StdView::Left, StdView::Right, StdView::Top, StdView::Bottom, StdView::Isometric, StdView::Trimetric] {
                        if item(ui, v.label()) {
                            cad.view_requests.push(ViewRequest::Std(v));
                        }
                    }
                    if item(ui, "Zoom to Fit    F") {
                        cad.view_requests.push(ViewRequest::Fit);
                    }
                    ui.separator();
                    if item(ui, "Show Hidden Components") {
                        show_hidden(cad);
                    }
                    if item(ui, "Show All Components") {
                        show_all(cad);
                    }
                    if item(ui, "Exploded View") {
                        toggle_explode(cad);
                    }
                });
                ui.menu_button("Insert", |ui| {
                    if item(ui, "Mate...") {
                        start_mate(cad, None);
                    }
                    if item(ui, "Sketch") {
                        super::layout::sketch(cad);
                    }
                    if item(ui, "Hardware...") {
                        crate::hardware::open(cad, false);
                    }
                    if item(ui, "Smart Fasteners...") {
                        crate::hardware::open(cad, true);
                    }
                    ui.menu_button("       Component", |ui| {
                        if item(ui, "Existing Part/Assembly...") {
                            insert(cad);
                        }
                        if item(ui, "New Part") {
                            new_part(cad);
                        }
                    });
                    ui.menu_button("       Component Pattern", |ui| {
                        for (r, l) in Repeat::ALL.into_iter().zip(["Linear Pattern...", "Circular Pattern...", "Pattern Driven...", "Sketch Driven...", "Curve Driven...", "Chain...", ""]) {
                            if r != Repeat::Mirror && item(ui, l) {
                                start_pattern(cad, r, None);
                            }
                        }
                    });
                    if item(ui, "Mirror Components...") {
                        start_pattern(cad, Repeat::Mirror, None);
                    }
                    ui.menu_button("       Component", |ui| {
                        if item(ui, "Move...") {
                            super::start_move(cad, false);
                        }
                        if item(ui, "Rotate...") {
                            super::start_move(cad, true);
                        }
                    });
                    if item(ui, "New Motion Study") {
                        motion::create(cad);
                    }
                });
                ui.menu_button("Tools", |ui| {
                    if item(ui, "Interference Detection...") {
                        cad.eval.clash = true;
                    }
                    if item(ui, "Mass Properties...") {
                        cad.mass_props = true;
                    }
                    if crate::icons::menu_row(ui, Some(Icon::RandomColors), true, "Random Colors").on_hover_text(RANDOM_TIP).clicked() {
                        super::random_colors(cad, ui.input(|i| i.time));
                    }
                    if crate::plugins::has_items(false) || crate::plugins::has_items(true) {
                        crate::icons::submenu(ui, Icon::Options, "Plugins", |ui| {
                            crate::plugins::menu_items(ui, false);
                            crate::plugins::menu_items(ui, true);
                        });
                    }
                    if !platform::WEB && item(ui, "Post Process: 3D Printing...") {
                        crate::print::request(cad, vec![]);
                    }
                    if !platform::WEB && item(ui, "AI Assistant") {
                        cad.ai_open = true;
                        cad.ai_focus = true;
                    }
                    if !platform::WEB && item(ui, "AI Assistant Settings...") {
                        cad.ai_settings = true;
                    }
                    if !platform::WEB && item(ui, "AI Access (MCP)...") {
                        cad.mcp_open = true;
                    }
                    crate::profiles::menu(ui, cad);
                    crate::lang::menu(ui);
                    if item(ui, "Customize...") {
                        crate::shortcuts::open(cad);
                    }
                    if item(ui, "Options...") {
                        crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
                    }
                });
                ui.menu_button("Help", |ui| {
                    if item(ui, "Keyboard Shortcuts...") {
                        cad.shortcuts = true;
                    }
                    if item(ui, "About Mendy CAD...") {
                        cad.about = true;
                    }
                    if !platform::WEB && item(ui, "AI Skills...") {
                        cad.mcp_open = true;
                    }
                });
            });
            ui.separator();
            let q = |ui: &mut egui::Ui, i: Icon, on: bool, tip: &str| icon_button(ui, i, 18.0, None, false, on, tip).clicked() && on;
            if q(ui, Icon::New, true, "New (Ctrl+N)") {
                commands::new_doc(cad);
            }
            if q(ui, Icon::Open, true, "Open (Ctrl+O)") {
                commands::open_doc(cad);
            }
            if q(ui, Icon::Save, true, "Save (Ctrl+S)") {
                commands::save_doc(cad, false);
            }
            let (back, forth) = cad.asm.as_ref().map_or((false, false), |a| (a.can_undo(), a.can_redo()));
            if q(ui, Icon::Undo, back, "Undo (Ctrl+Z)") {
                cad.undo();
            }
            if q(ui, Icon::Redo, forth, "Redo (Ctrl+Y)") {
                cad.redo();
            }
            if q(ui, Icon::Rebuild, true, "Rebuild (Ctrl+B)") {
                super::reload_parts(cad);
                cad.needs_rebuild = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            crate::ai::toggle(ui, cad);
            let title = format!("{}{}", cad.doc.name, if cad.dirty_file { " *" } else { "" });
            titlebar::controls(ui, bar, cad, &title);
        });
    });
}

fn command_manager(ui: &mut egui::Ui, cad: &mut Cad) {
    let evaluate = cad.asm.as_ref().is_some_and(|a| a.evaluate);
    let render = cad.asm.as_ref().is_some_and(|a| a.render_tools);
    let studies = cad.asm.as_ref().is_some_and(|a| a.simulation);
    let sketch = cad.asm.as_ref().is_some_and(|a| a.sketch_tab);
    let (mate, exploded) = cad.asm.as_ref().map_or((false, false), |a| (matches!(&a.pm, Some(Pm { draft: Draft::Mate(_), .. })), a.explode_open));
    let open_pattern = cad.asm.as_ref().and_then(|a| match &a.pm {
        Some(Pm { draft: Draft::Pattern(d), .. }) => Some(Repeat::of(&d.p)),
        _ => None,
    });
    let moving = cad.asm.as_ref().and_then(|a| match &a.pm {
        Some(Pm { draft: Draft::Move(d), .. }) => Some(d.rotate),
        _ => None,
    });
    let mut own = crate::plugins::own_tabs(cad);
    if crate::plugins::has_ribbon() {
        own.insert(0, "Plugins".into());
    }
    let plugin_tab = cad.plugin_tab.clone().filter(|t| own.contains(t));
    egui::Panel::top("asm_cmdmgr").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 }).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        if cad.asm.as_ref().is_some_and(|a| a.locked()) {
            ui.disable();
        }
        egui::ScrollArea::horizontal().id_salt("asm_cm_scroll").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(68.0);
                if plugin_tab.is_some() {
                    // Drawn below.
                } else if studies {
                    crate::sim::ribbon(ui, cad, 30.0);
                    return;
                } else if render {
                    crate::photo::ribbon(ui, cad, 30.0);
                    return;
                } else if sketch {
                    crate::ui::ribbon_tab(ui, cad, crate::state::CmTab::Sketch);
                    return;
                }
                if let Some(t) = &plugin_tab {
                    crate::plugins::ribbon(ui, cad, t, 30.0);
                    return;
                }
                let b = |ui: &mut egui::Ui, i: Icon, label: &str, on: bool, tip: &str| icon_button(ui, i, 30.0, Some(label), on, true, tip).clicked();
                if !evaluate {
                    if b(ui, Icon::InsertPart, "Insert\nComponents", false, "Adds an existing part or subassembly.") {
                        insert(cad);
                    }
                    if b(ui, Icon::Part, "New\nPart", false, "Makes a part that is kept in the assembly, and opens it.") {
                        new_part(cad);
                    }
                    if b(ui, crate::plugins::shelf::ICON, "Design\nLibrary", crate::plugins::library::any_open(), "Standard hardware, folders of your own parts, and the parts of plugins: drag them into the assembly.") {
                        crate::plugins::shelf::toggle();
                    }
                    if b(ui, Icon::Badged(&Icon::Hole, Badge::Auto), "Smart\nFasteners", false, "Puts screws, washers and nuts in the holes of the assembly, sized and mated.") {
                        crate::hardware::open(cad, true);
                    }
                    ui.separator();
                    if b(ui, Icon::Mate, "Mate", mate, "Positions two components relative to each other.") {
                        if mate { cancel(cad) } else { start_mate(cad, None) }
                    }
                    ui.separator();
                    // The component patterns, one button with the others below it.
                    let labels = ["Linear Component\nPattern", "Circular Component\nPattern", "Pattern Driven\nComponent Pattern", "Sketch Driven\nComponent Pattern", "Curve Driven\nComponent Pattern", "Chain Component\nPattern", "Mirror\nComponents"];
                    let items: Vec<(Icon, &str, &str)> = Repeat::ALL.iter().zip(labels).map(|(r, l)| (repeat_kind_icon(*r), l, r.tip())).collect();
                    let on: Vec<bool> = Repeat::ALL.iter().map(|r| open_pattern == Some(*r)).collect();
                    if let Some(i) = crate::ui::flyout_pick(ui, &mut cad.fly, "asm_pattern", true, 30.0, &items, &on) {
                        if on[i] { cancel(cad) } else { start_pattern(cad, Repeat::ALL[i], None) }
                    }
                    let items = [(Icon::Move, "Move\nComponent", "Moves components: dragged, along X, Y, Z or an edge, by distances, or to a place."), (Icon::Rotate, "Rotate\nComponent", "Turns components: dragged, about an edge or axis, or by angles about X, Y and Z.")];
                    let on = [moving == Some(false), moving == Some(true)];
                    if let Some(i) = crate::ui::flyout_pick(ui, &mut cad.fly, "asm_move", true, 30.0, &items, &on) {
                        if on[i] { cancel(cad) } else { super::start_move(cad, i == 1) }
                    }
                    ui.separator();
                    let unhiding = super::showing_hidden(cad);
                    if b(ui, Icon::Eye, "Show\nHidden", unhiding, "Shows only the hidden components: click those to show again.") {
                        show_hidden(cad);
                    }
                    if b(ui, Icon::Explode, "Exploded\nView", exploded, "Moves the components apart to look at them.") {
                        toggle_explode(cad);
                    }
                    if b(ui, Icon::RandomColors, "Random\nColors", false, RANDOM_TIP) {
                        super::random_colors(cad, ui.input(|i| i.time));
                    }
                    if b(ui, Icon::Film, "Motion\nStudy", cad.asm.as_ref().is_some_and(|a| a.study().is_some()), "Animates the assembly with motors and keys over time.") {
                        let first = cad.asm.as_ref().and_then(|a| a.a.studies.first().map(|s| s.id));
                        match (cad.asm.as_ref().and_then(|a| a.motion.study), first) {
                            (Some(_), _) => motion::leave(cad),
                            (None, Some(id)) => motion::open(cad, Some(id)),
                            (None, None) => {
                                motion::create(cad);
                            }
                        }
                    }
                    ui.separator();
                }
                if b(ui, Icon::Badged(&Icon::Combine, Badge::Search), "Interference\nDetection", cad.eval.clash, "Finds components that overlap.") {
                    cad.eval.clash = !cad.eval.clash;
                }
                if b(ui, Icon::Badged(&Icon::Measure, Badge::Search), "Clearance\nVerification", cad.eval.clearance, "Finds components nearer to each other than a clearance.") {
                    cad.eval.clearance = !cad.eval.clearance;
                }
                if evaluate {
                    if b(ui, Icon::Measure, "Measure", cad.eval.measure, "Distances, angles and sizes of what is selected.") {
                        cancel(cad);
                        cad.eval.measure = !cad.eval.measure;
                        cad.eval.points.clear();
                    }
                    if b(ui, Icon::MassProps, "Mass\nProperties", cad.mass_props, "Mass, volume and center of mass, each part with its own material.") {
                        cad.mass_props = !cad.mass_props;
                    }
                    if b(ui, Icon::Section, "Section\nView", cad.eval.section.is_some(), "Cuts the display of the model with a plane.") {
                        cad.eval.toggle_section();
                    }
                    if b(ui, Icon::Badged(&Icon::Shell, Badge::Search), "Thickness\nAnalysis", cad.eval.colors == Some(Colors::Thickness), "Colors the places that are too thin.") {
                        cad.eval.toggle_colors(Colors::Thickness);
                    }
                }
                crate::plugins::ribbon(ui, cad, if evaluate { "Evaluate" } else { "Assembly" }, 30.0);
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let ours = plugin_tab.is_none();
            let tabs = [("Assembly", !evaluate && !render && !studies && !sketch), ("Sketch", sketch), ("Evaluate", evaluate && !render && !studies && !sketch), ("Simulation", studies), ("Render Tools", render)];
            let all = tabs.map(|(n, on)| (n, on && ours, true)).into_iter().chain(own.iter().map(|n| (n.as_str(), plugin_tab.as_ref() == Some(n), false)));
            for (name, on, built_in) in all {
                let text = egui::RichText::new(name).size(12.5).color(if on { ACCENT } else { Color32::from_rgb(60, 60, 60) });
                let r = ui.add(egui::Button::new(text).fill(if on { Color32::WHITE } else { PANEL }).stroke(if on { Stroke::new(1.0, LINE) } else { Stroke::NONE }).corner_radius(0).min_size(vec2(78.0, 22.0)));
                if r.clicked() && !built_in {
                    cad.plugin_tab = Some(name.to_string());
                } else if r.clicked() {
                    cad.plugin_tab = None;
                    if let Some(a) = &mut cad.asm {
                        a.sketch_tab = name == "Sketch";
                        a.evaluate = name == "Evaluate";
                        a.render_tools = name == "Render Tools";
                        a.simulation = name == "Simulation";
                    }
                }
            }
        });
    });
}

/// FeatureManager tree, or the PropertyManager of the open command.
pub fn panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let wanted = cad.look_edit.is_some() || cad.asm.as_ref().is_some_and(|a| a.busy()) || crate::plugins::feature::open() || cad.sim.edit.is_some();
    if !crate::side::shown(cad, wanted) {
        return;
    }
    egui::Panel::left("asm_panel").resizable(true).default_size(280.0).min_size(210.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| crate::side::inside(ui, |ui| {
        if cad.asm.as_ref().is_some_and(|a| a.locked()) {
            ui.disable();
        }
        let open = cad.asm.as_ref().is_some_and(|a| a.busy()) || crate::plugins::feature::open();
        // The tree, or the DisplayManager (appearances to drag onto parts).
        let display = cad.show_display && !open;
        let w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 0.0, Color32::from_rgb(240, 241, 244));
        for (i, (icon, tip, on)) in [(Icon::Assembly, "FeatureManager Design Tree", !display), (Icon::Appearance, "DisplayManager", display)].into_iter().enumerate() {
            let r = egui::Rect::from_min_size(bar.min + egui::vec2(6.0 + i as f32 * 38.0, 2.0), egui::vec2(36.0, 28.0));
            let resp = ui.interact(r, egui::Id::new(("asm_manager_tab", i)), egui::Sense::click()).on_hover_text(tip);
            if on {
                ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(2.5, Color32::from_rgb(0, 102, 204)));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(229, 241, 251));
            }
            crate::icons::paint(ui.painter(), egui::Rect::from_center_size(r.center(), egui::Vec2::splat(18.0)), icon, true);
            if resp.clicked() {
                cad.show_display = i == 1;
            }
        }
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, LINE));
        if !display && !open && cad.sim.edit.is_none() && (cad.sim.open.is_some() || cad.asm.as_ref().is_some_and(|a| a.simulation)) {
            let h = ui.available_height();
            egui::Panel::bottom("asm_sim_tree").resizable(true).default_size(h * 0.55).size_range(60.0..=(h - 60.0).max(61.0)).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("asm_sim_scroll").auto_shrink([false, false]).show(ui, |ui| crate::sim::tree(ui, cad));
            });
        }
        crate::ui::scroll_beside(ui);
        egui::ScrollArea::vertical().id_salt(if display { "asm_display_scroll" } else { "asm_scroll" }).auto_shrink([false, false]).show(ui, |ui| {
            if display {
                crate::looks_ui::panel(ui, cad);
                return;
            }
            if cad.sim.edit.is_some() && !open {
                crate::sim::editor(ui, cad);
                return;
            }
            if open {
                if crate::plugins::feature::open() { crate::plugins::feature::panel(ui, cad) } else { property_manager(ui, cad) }
                ui.add_space(8.0);
                ui.separator();
            }
            // Planes and origins are picked in the tree, so it stays.
            ui.spacing_mut().item_spacing.y = 1.0;
            tree(ui, cad);
        });
    }));
}

const RANDOM_TIP: &str = "Gives each part a color of its own; with components selected, only theirs. Click again for other colors.";

/// What a click on a row asks for.
enum Row {
    Pick(Sel),
    Comment(Sel),
    Toggle(u32),
    Comp(u32, Do),
    EditMate(u32),
    EditPattern(u32),
    SuppressMate(u32),
    Delete(Sel),
    /// The new name of a component's part.
    Rename(u32, String),
    /// A plugin's feature: what the click on its row, or its menu, asks for.
    Plugin(u32, &'static str),
    RenamePlugin(u32, String),
    /// A sketch of the assembly itself.
    EditSketch(FeatureId),
    ShowSketch(FeatureId),
    RenameSketch(FeatureId, String),
}

pub fn tree(ui: &mut egui::Ui, cad: &mut Cad) {
    // How far each of its own sketches is defined.
    let sketches: Vec<_> = cad.doc.features.iter().filter(|f| cad.doc.sketch(f.id).is_some()).map(|f| f.id).collect::<Vec<_>>().into_iter().map(|id| (id, crate::ui::definition(cad, id))).collect();
    let drawing = super::layout::active(cad);
    let Some(mut asm) = cad.asm.take() else { return };
    // F2: a virtual component names its part, others get a name of their own.
    if asm.renaming.is_none() && crate::shortcuts::hit_ui(ui.ctx(), crate::shortcuts::Do::Rename) && let [Sel::Comp(c)] = cad.selection[..] {
        asm.renaming = super::base_name(&asm, c).map(|n| (c, n));
    } else if !drawing && asm.naming_sketch.is_none() && crate::shortcuts::hit_ui(ui.ctx(), crate::shortcuts::Do::Rename) && let [Sel::Feature(f)] = cad.selection[..] {
        asm.naming_sketch = cad.doc.get(f).map(|x| (f, x.name.clone()));
    }
    let renaming = asm.renaming.clone();
    let mut renamed: Option<Option<(u32, String)>> = None;
    let mut todo: Option<Row> = None;
    let mut hover: Option<Sel> = None;
    let root = crate::ui::root_row(ui, cad, Icon::Assembly, &asm.a.name, &asm.a.name, !asm.errors.is_empty());
    let row = |ui: &mut egui::Ui, icon: Icon, text: &str, indent: f32, sel: Sel, dim: bool, bad: bool, hover: &mut Option<Sel>| {
        let r = tree_row(ui, icon, text, indent, cad.is_selected(sel), cad.hover == Some(sel), dim, bad);
        if r.hovered() {
            *hover = Some(sel);
        }
        r
    };
    for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
        if row(ui, Icon::Plane, p.name(), 14.0, Sel::Plane(p), false, false, &mut hover).clicked() {
            todo = Some(Row::Pick(Sel::Plane(p)));
        }
    }
    let r = row(ui, Icon::Origin, "Origin", 14.0, Sel::Origin, !crate::prefs::get().origin, false, &mut hover);
    if r.clicked() {
        todo = Some(Row::Pick(Sel::Origin));
    }
    r.context_menu(crate::prefs::origin_menu);
    // Its own sketches, which lay out where the components go.
    for (id, state) in sketches {
        let Some(f) = cad.doc.get(id) else { continue };
        if let Some((_, text)) = asm.naming_sketch.as_ref().filter(|n| n.0 == id) {
            let mut text = text.clone();
            let resp = ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0))
            });
            asm.naming_sketch = match crate::ui::rename_field(ui, &resp.inner, &text, u64::from(id.0) | 5 << 40) {
                Some(true) => {
                    todo = Some(Row::RenameSketch(id, text));
                    None
                }
                Some(false) => None,
                None => Some((id, text)),
            };
            continue;
        }
        let (s, shown) = (Sel::Feature(id), cad.doc.visible(id));
        let label = state.map_or(f.name.clone(), |m| format!("{m} {}", f.name));
        let r = row(ui, Icon::Sketch, &label, 14.0, s, !shown, cad.out.errors.contains_key(&id), &mut hover);
        if r.clicked() {
            todo = Some(Row::Pick(s));
        }
        if r.double_clicked() {
            todo = Some(Row::EditSketch(id));
        }
        if drawing {
            continue;
        }
        r.context_menu(|ui| match sketch_menu(ui, shown) {
            Some("rename") => asm.naming_sketch = Some((id, f.name.clone())),
            Some("edit") => todo = Some(Row::EditSketch(id)),
            Some("show") => todo = Some(Row::ShowSketch(id)),
            Some(_) => todo = Some(Row::Delete(s)),
            None => {}
        });
    }
    // The components, then the plugins' features with what each made.
    let features: Vec<_> = asm.a.plugin_features.iter().map(|f| (f, asm.a.comps.iter().filter(|c| asm.a.feature_of(c) == Some(f.id)).collect::<Vec<_>>())).collect();
    let loose = asm.a.comps.iter().filter(|c| asm.a.feature_of(c).is_none()).map(|c| (None, Some((c, 22.0))));
    let theirs = features.iter().flat_map(|(f, made)| {
        let shown = if asm.open_rows.contains(&f.id) { &made[..] } else { &[] };
        std::iter::once((Some((*f, made)), None)).chain(shown.iter().map(|c| (None, Some((*c, 38.0)))))
    });
    for (head, comp) in loose.chain(theirs) {
        if let Some((f, made)) = head {
            if let Some((_, text)) = renaming.as_ref().filter(|r| r.0 == f.id) {
                let mut text = text.clone();
                let resp = ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0))
                });
                renamed = Some(match crate::ui::rename_field(ui, &resp.inner, &text, u64::from(f.id) | 3 << 40) {
                    Some(true) => {
                        todo = Some(Row::RenamePlugin(f.id, text));
                        None
                    }
                    Some(false) => None,
                    None => Some((f.id, text)),
                });
                continue;
            }
            let all = |on: &dyn Fn(Sel) -> bool| !made.is_empty() && made.iter().all(|c| on(Sel::Comp(c.id)));
            let label = if f.suppressed { format!("{} (suppressed)", f.name) } else { f.name.clone() };
            let r = plugin_row(ui, f, &label, 22.0, all(&|s| cad.is_selected(s)), crate::plugins::feature::let_go(&asm.a, f).as_ref());
            let tip = egui::Rect::from_center_size(pos2(r.rect.left() + 18.0, r.rect.center().y), vec2(16.0, 20.0));
            triangle(ui.painter(), tip.center(), asm.open_rows.contains(&f.id));
            if r.clicked() {
                todo = Some(Row::Plugin(f.id, if r.interact_pointer_pos().is_some_and(|p| tip.contains(p)) { "toggle" } else { "pick" }));
            }
            if r.double_clicked() {
                todo = Some(Row::Plugin(f.id, "edit"));
            }
            r.context_menu(|ui| {
                if let Some(w) = plugin_menu(ui, f) {
                    if w == "rename" {
                        renamed = Some(Some((f.id, f.name.clone())));
                    } else {
                        todo = Some(Row::Plugin(f.id, w));
                    }
                }
            });
            continue;
        }
        let Some((c, indent)) = comp else { continue };
        let mark = if c.suppressed {
            ""
        } else if c.fixed {
            "(f) "
        } else if c.made_by.is_some() || asm.defined.contains(&c.id) {
            ""
        } else {
            "(-) "
        };
        let slot = asm.a.slot(c.part);
        let virt = slot.is_some_and(|s| s.path.is_none() && s.mirror_of.is_none());
        let hw = asm.a.slot(c.part).is_some_and(|s| s.hardware.is_some());
        let sub = asm.a.source(c.part).is_some_and(|(s, _)| s.sub.is_some());
        let config = super::configs_of(&asm.a, c.part).1;
        let name = format!("{mark}{}{}{}", asm.a.comp_name(c.id), if virt { " ^" } else { "" }, if config.is_empty() { String::new() } else { format!(" ({config})") });
        let broken = asm.shapes.get(&c.part).is_some_and(|x| x.broken);
        let sel = Sel::Comp(c.id);
        if let Some((_, text)) = renaming.as_ref().filter(|r| r.0 == c.id) {
            let mut text = text.clone();
            let resp = ui.horizontal(|ui| {
                ui.add_space(30.0);
                ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0))
            });
            renamed = Some(match crate::ui::rename_field(ui, &resp.inner, &text, u64::from(c.id) | 2 << 40) {
                Some(true) => {
                    todo = Some(Row::Rename(c.id, text));
                    None
                }
                Some(false) => None,
                None => Some((c.id, text)),
            });
            continue;
        }
        let held = cad.selection.iter().chain(cad.hover.iter()).any(|s| !matches!(s, Sel::Comp(_)) && asm.comp_of(s) == Some(c.id));
        let r = tree_row(ui, if sub { Icon::Assembly } else { Icon::Part }, &name, indent, cad.is_selected(sel), cad.hover == Some(sel) || held, c.hidden || c.suppressed, broken);
        let open = asm.open_rows.contains(&c.id);
        let tip = egui::Rect::from_center_size(pos2(r.rect.left() + indent - 4.0, r.rect.center().y), vec2(16.0, 20.0));
        triangle(ui.painter(), tip.center(), open);
        if r.hovered() {
            hover = Some(sel);
        }
        if r.clicked() {
            let arrow = r.interact_pointer_pos().is_some_and(|p| tip.contains(p));
            todo = Some(if arrow { Row::Toggle(c.id) } else { Row::Pick(sel) });
        }
        if r.double_clicked() {
            todo = Some(Row::Comp(c.id, Do::Open));
        }
        let mut chosen = None;
        let mut comment = false;
        r.context_menu(|ui| {
            if crate::ui::can_comment() && crate::icons::menu_item(ui, "Add Comment for AI...").clicked() {
                comment = true;
                ui.close();
            }
            let hand = slot.is_some_and(|s| s.mirror_of.is_some());
            chosen = comp_menu(ui, c, sub, virt, hand, hw, &super::configs_of(&asm.a, c.part), asm.print_picks(&cad.selection, c.id).len(), asm.a.isolated.is_some());
        });
        if let Some(d) = chosen {
            todo = Some(Row::Comp(c.id, d));
        }
        if comment {
            todo = Some(Row::Comment(sel));
        }
        if open {
            for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
                let s = Sel::CompPlane(c.id, p);
                if row(ui, Icon::Plane, p.name(), 40.0, s, false, false, &mut hover).clicked() {
                    todo = Some(Row::Pick(s));
                }
            }
            let s = Sel::CompOrigin(c.id);
            if row(ui, Icon::Origin, "Origin", 40.0, s, false, false, &mut hover).clicked() {
                todo = Some(Row::Pick(s));
            }
            // Its part's features: a sketch or a pattern there can drive a
            // component pattern.
            if !sub && let Some(slot) = asm.a.slot(c.part) {
                for f in slot.doc.features.iter().filter(|f| !f.suppressed) {
                    let s = Sel::CompFeature(c.id, f.id);
                    if row(ui, crate::ui::feature_icon(&f.kind), &f.name, 40.0, s, false, false, &mut hover).clicked() {
                        todo = Some(Row::Pick(s));
                    }
                }
            }
        }
    }
    for p in &asm.a.patterns {
        let s = Sel::CompPattern(p.id);
        let r = row(ui, repeat_icon(p), &p.name, 14.0, s, false, asm.errors.contains_key(&p.id), &mut hover);
        if r.clicked() {
            todo = Some(Row::Pick(s));
        }
        if r.double_clicked() {
            todo = Some(Row::EditPattern(p.id));
        }
        r.context_menu(|ui| {
            if crate::icons::menu_item(ui, "Edit Feature").clicked() {
                todo = Some(Row::EditPattern(p.id));
                ui.close();
            }
            if crate::icons::menu_item(ui, "Delete...").clicked() {
                todo = Some(Row::Delete(s));
                ui.close();
            }
        });
    }
    let bad = asm.a.mates.iter().any(|m| asm.errors.contains_key(&m.id));
    let r = tree_row(ui, Icon::Mate, "Mates", 22.0, false, false, false, bad);
    triangle(ui.painter(), pos2(r.rect.left() + 18.0, r.rect.center().y), !asm.mates_closed);
    if r.clicked() {
        todo = Some(Row::Toggle(0));
    }
    for m in asm.a.mates.iter().filter(|_| !asm.mates_closed) {
        mate_row(ui, cad, &asm, m, 34.0, &mut hover, &mut todo);
    }
    ui.allocate_space(vec2(1.0, 40.0));
    if let Some(r) = renamed {
        asm.renaming = r;
    }
    let busy = asm.pm.is_some();
    cad.asm = Some(asm);
    if let Some(n) = root.filter(|_| !drawing) {
        commands::rename_document(cad, &n);
    }
    // The tree points at things in the view; leaving it, it stops.
    if hover.is_some() || matches!(cad.hover, Some(Sel::Feature(_) | Sel::Comp(_) | Sel::CompPlane(..) | Sel::CompOrigin(_) | Sel::CompFeature(..) | Sel::Mate(_) | Sel::CompPattern(_) | Sel::Plane(_))) {
        cad.hover = hover;
    }
    if let Some(r) = todo {
        do_row(ui.ctx(), cad, r, busy);
    }
}

/// The menu of a sketch of the assembly: what is asked for.
fn sketch_menu(ui: &mut egui::Ui, shown: bool) -> Option<&'static str> {
    let items = [("Edit Sketch", "edit"), (if shown { "Hide" } else { "Show" }, "show"), ("Rename", "rename"), ("Delete...", "delete")];
    let hit = items.into_iter().filter(|i| crate::icons::menu_item(ui, i.0).clicked()).map(|i| i.1).last();
    if hit.is_some() {
        ui.close();
    }
    hit
}

/// A plugin's feature in the tree, with the plugin's picture.
pub fn plugin_row(ui: &mut egui::Ui, f: &mendy_document::plugin::PluginFeature, label: &str, indent: f32, selected: bool, warning: Option<&String>) -> egui::Response {
    let top = ui.cursor().min;
    let r = tree_row(ui, Icon::Folder, label, indent, selected, false, f.suppressed, f.error.is_some() || warning.is_some());
    crate::plugins::row_icon(ui, f, egui::Rect::from_center_size(pos2(top.x + indent + 13.0, r.rect.center().y), egui::Vec2::splat(16.0)));
    let tip = match f.error.as_ref().or(warning) {
        Some(e) => format!("{e}\nMade by the plugin {}.", f.plugin),
        None => format!("Made by the plugin {}. Double-click to edit it.", f.plugin),
    };
    r.on_hover_text(tip)
}

/// Its menu: what was chosen.
pub fn plugin_menu(ui: &mut egui::Ui, f: &mendy_document::plugin::PluginFeature) -> Option<&'static str> {
    for (text, what) in [("Edit Feature", "edit"), (if f.suppressed { "Unsuppress" } else { "Suppress" }, "suppress"), ("Rename", "rename"), ("Delete...", "delete")] {
        if crate::icons::menu_item(ui, text).clicked() {
            ui.close();
            return Some(what);
        }
    }
    None
}

/// A mate in the tree or in the View Mates window: a click selects it (what
/// it holds lights up), a double click edits it.
fn mate_row(ui: &mut egui::Ui, cad: &Cad, asm: &Asm, m: &mendy_document::assembly::Mate, indent: f32, hover: &mut Option<Sel>, todo: &mut Option<Row>) {
    let s = Sel::Mate(m.id);
    let val = |v: f64| if m.kind == MateKind::Angle { format!("{}°", crate::units::now().angle(v)) } else { crate::scene::fmt_mm(v) };
    let way = match m.turn {
        Some(_) if m.kind == MateKind::Angle => if m.flip { " CW" } else { " CCW" },
        _ => "",
    };
    let value = match (m.kind.has_value(), m.limit) {
        (false, _) => String::new(),
        (_, Some((a, b))) => format!(" [{}..{}]{way}", val(a), val(b)),
        _ => format!(" = {}{way}", val(m.value)),
    };
    let text = format!("{}{value} ({}, {})", m.name, short(asm, &m.a), short(asm, &m.b));
    let e = asm.errors.get(&m.id);
    let mut r = tree_row(ui, Icon::Relations, &text, indent, cad.is_selected(s), cad.hover == Some(s), m.suppressed, e.is_some());
    if r.hovered() {
        *hover = Some(s);
    }
    if let Some(e) = e {
        r = r.on_hover_text(e.as_str());
    }
    if r.clicked() {
        *todo = Some(Row::Pick(s));
    }
    if r.double_clicked() {
        *todo = Some(Row::EditMate(m.id));
    }
    r.context_menu(|ui| {
        if crate::ui::can_comment() && crate::icons::menu_item(ui, "Add Comment for AI...").clicked() {
            *todo = Some(Row::Comment(s));
            ui.close();
        }
        if crate::icons::menu_item(ui, "Edit Feature").clicked() {
            *todo = Some(Row::EditMate(m.id));
            ui.close();
        }
        if crate::icons::menu_item(ui, if m.suppressed { "Unsuppress" } else { "Suppress" }).clicked() {
            *todo = Some(Row::SuppressMate(m.id));
            ui.close();
        }
        if crate::icons::menu_item(ui, "Delete...").clicked() {
            *todo = Some(Row::Delete(s));
            ui.close();
        }
    });
}

fn do_row(ctx: &egui::Context, cad: &mut Cad, row: Row, busy: bool) {
    let additive = ctx.input(|i| i.modifiers.command || i.modifiers.shift);
    // While one of its sketches is drawn, the tree is there for its planes.
    if super::layout::active(cad) {
        match row {
            Row::Pick(s @ (Sel::Plane(_) | Sel::Origin)) => crate::ui::tree_click(cad, s, additive),
            Row::Toggle(_) => {}
            _ => return,
        }
    }
    match row {
        Row::Pick(Sel::Plane(_) | Sel::Origin) if super::layout::active(cad) => {}
        Row::Pick(s) if busy => {
            with(cad, |asm, cad| pm_pick(asm, cad, s, None));
        }
        Row::Pick(s) => cad.toggle_select(s, additive),
        Row::Toggle(id) => {
            if let Some(a) = &mut cad.asm {
                if id == 0 {
                    a.mates_closed = !a.mates_closed;
                } else if !a.open_rows.remove(&id) {
                    a.open_rows.insert(id);
                }
            }
        }
        Row::Comp(c, d) => act(cad, c, d),
        Row::Comment(s) => {
            let p = ctx.pointer_latest_pos().unwrap_or_default();
            crate::ui::begin_comment(cad, s, p);
        }
        Row::EditMate(m) => start_mate(cad, Some(m)),
        Row::EditPattern(p) => start_pattern(cad, Repeat::Linear, Some(p)),
        Row::SuppressMate(id) => change(cad, |asm| {
            if let Some(m) = asm.a.mates.iter_mut().find(|m| m.id == id) {
                m.suppressed = !m.suppressed;
            }
        }),
        Row::Delete(s) => delete(cad, vec![s]),
        Row::EditSketch(f) => super::layout::edit(cad, f),
        Row::ShowSketch(f) => super::layout::change_doc(cad, |d| {
            let shown = d.visible(f);
            d.set_visible(f, !shown);
        }),
        Row::RenameSketch(f, text) => {
            let text = text.trim().to_string();
            if !text.is_empty() && cad.doc.features.iter().all(|x| x.name != text) {
                super::layout::change_doc(cad, |d| {
                    d.rename_feature(f, &text);
                });
            }
        }
        Row::Rename(c, text) => super::rename(cad, c, &text),
        Row::Plugin(id, what) => match what {
            "toggle" => {
                if let Some(a) = &mut cad.asm && !a.open_rows.remove(&id) {
                    a.open_rows.insert(id);
                }
            }
            // Its components are what is lit.
            "pick" => {
                let made: Vec<Sel> = cad.asm.as_ref().map(|a| a.a.made_by_plugin(id)).unwrap_or_default().into_iter().map(Sel::Comp).collect();
                if !additive {
                    cad.selection.clear();
                }
                cad.selection.extend(made);
            }
            "edit" => crate::plugins::feature::ask_edit(id),
            "suppress" => crate::plugins::feature::suppress(cad, id),
            "delete" => crate::plugins::feature::delete(cad, id),
            _ => {}
        },
        Row::RenamePlugin(id, text) => {
            if let Err(e) = crate::plugins::feature::rename(cad, id, &text) {
                cad.set_status(e);
            }
        }
    }
}

fn repeat_icon(p: &Pattern) -> Icon {
    repeat_kind_icon(Repeat::of(p))
}

fn repeat_kind_icon(r: Repeat) -> Icon {
    match r {
        Repeat::Linear => Icon::LinearPattern,
        Repeat::Circular => Icon::CircularPattern,
        Repeat::Mirror => Icon::Badged(&Icon::Mirror, Badge::Part),
        Repeat::FeatureDriven => Icon::Badged(&Icon::LinearPattern, Badge::Auto),
        Repeat::SketchDriven => Icon::Badged(&Icon::Point, Badge::Pattern),
        Repeat::CurveDriven => Icon::Badged(&Icon::Curve, Badge::Pattern),
        Repeat::Chain => Icon::Badged(&Icon::Slot, Badge::Pattern),
    }
}

fn short(asm: &Asm, r: &MateRef) -> String {
    if r.geo.sketch().is_some() {
        return asm.layout_name(&r.geo);
    }
    r.comp.map_or("Assembly".into(), |c| asm.a.comp_name(c))
}

/// `picked`: how many components 3D Printing would print, with this one.
fn comp_menu(ui: &mut egui::Ui, c: &Component, sub: bool, virt: bool, hand: bool, hw: bool, configs: &(Vec<String>, String), picked: usize, isolated: bool) -> Option<Do> {
    let own = c.made_by.is_none();
    let mut out = None;
    if !configs.0.is_empty() {
        ui.menu_button("       Configuration", |ui| {
            for (n, name) in configs.0.iter().enumerate() {
                let on = *name == configs.1;
                if ui.add(egui::Button::selectable(on, name.as_str())).clicked() {
                    if !on {
                        out = Some(Do::Config(n));
                    }
                    ui.close();
                }
            }
        });
    }
    let list = [
        (hw, "Edit Hardware", Do::EditHardware),
        (true, "Edit in Place", Do::Edit),
        (true, "Open", Do::Open),
        (own, if c.fixed { "Float" } else { "Fix" }, Do::Fix),
        (true, if c.hidden { "Show" } else { "Hide" }, Do::Hide),
        (true, "Isolate", Do::Isolate),
        (isolated, "Exit Isolate", Do::ExitIsolate),
        (true, "View Mates", Do::ViewMates),
        (true, if c.transparent { "Change Transparency (off)" } else { "Change Transparency" }, Do::Transparent),
        (true, if c.suppressed { "Unsuppress" } else { "Suppress" }, Do::Suppress),
        (sub, if c.flexible { "Make Subassembly Rigid" } else { "Make Subassembly Flexible" }, Do::Flexible),
        (virt && !hw, "Rename Part (F2)", Do::Rename),
        (!virt || hw, "Rename Component (F2)", Do::Rename),
        (virt && !hw && !platform::WEB, "Save Part (in External File)...", Do::SaveExternal),
        ((hand || (own && !virt)) && !sub && !hw, "Make Independent...", Do::Independent),
        (own, "Replace Components...", Do::Replace),
        (true, "Copy", Do::Copy),
        (own, "Delete...", Do::Delete),
    ];
    for (shown, text, d) in list {
        if shown && crate::icons::menu_item(ui, text).clicked() {
            out = Some(d);
            ui.close();
        }
    }
    crate::ui::post_process_submenu(ui, |ui| {
        let icon = Some(crate::icons::Icon::Printer);
        if crate::icons::menu_row(ui, icon, true, "3D Printing: Whole Assembly").on_hover_text("All the components together, placed as they are in the assembly; screws, nuts and other hardware are left out.").clicked() {
            out = Some(Do::PrintWhole);
            ui.close();
        }
        let label = if picked > 1 { format!("3D Printing: Selected Components ({picked})") } else { "3D Printing: Selected Component".into() };
        if crate::icons::menu_row(ui, icon, true, &label).on_hover_text("Only what is selected, together as placed in the assembly.").clicked() {
            out = Some(Do::Print);
            ui.close();
        }
    });
    out
}

fn property_manager(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut asm) = cad.asm.take() else { return };
    let Some(mut pm) = asm.pm.take() else {
        cad.asm = Some(asm);
        return;
    };
    let error = pm.made.and_then(|id| asm.errors.get(&id).cloned());
    let (title, icon) = match &pm.draft {
        Draft::Mate(_) => ("Mate", Icon::Mate),
        Draft::Pattern(d) => (Repeat::of(&d.p).title(), repeat_kind_icon(Repeat::of(&d.p))),
        Draft::Move(d) => if d.rotate { ("Rotate Component", Icon::Rotate) } else { ("Move Component", Icon::Move) },
        Draft::Motor(_) => ("Motor", Icon::Motor),
        Draft::Spring(_) => ("Spring", Icon::Spring),
        Draft::Force(_) => ("Force/Torque", Icon::Force),
    };
    let (mut ok, mut no) = pm_header(ui, title, icon);
    if let Some(e) = &error {
        ui.label(egui::RichText::new(e.as_str()).color(RED));
    }
    let changed = match &mut pm.draft {
        Draft::Mate(d) => mate_fields(ui, &asm, d, cad, pm.made),
        Draft::Pattern(d) => pattern_fields(ui, &asm, d, cad),
        Draft::Move(d) => super::moving::fields(ui, &mut asm, d, cad),
        Draft::Motor(d) => super::motion_ui::motor_fields(ui, &asm, d, cad),
        Draft::Spring(d) => super::spring::fields(ui, &asm, d, cad),
        Draft::Force(d) => super::forces::fields(ui, &asm, d, cad),
    };
    // What Move Component moved stays, whatever is shown next.
    if changed && matches!(pm.draft, Draft::Move(_)) {
        pm.saved = asm.a.clone();
    }
    // Typing a number ends with Enter, too.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    ui.input(|i| {
        ok |= !typing && i.key_pressed(egui::Key::Enter);
        no |= !typing && i.key_pressed(egui::Key::Escape);
    });
    asm.pm = Some(pm);
    cad.asm = Some(asm);
    cad.needs_rebuild |= changed;
    if no {
        cancel(cad);
    } else if ok {
        commit(cad);
    }
}

/// Another kind of mate for the same selections.
fn set_kind(asm: &Asm, d: &mut MateDraft, k: MateKind) {
    if d.kind == MateKind::Width {
        // The others take one face of each component.
        let all = std::mem::take(&mut d.refs);
        for r in all {
            if d.refs.len() < 2 && !d.refs.iter().any(|x| x.0.comp == r.0.comp) {
                d.refs.push(r);
            }
        }
    }
    d.kind = k;
    d.chosen = true;
    d.held = None;
    asm.guess(d);
    if d.editing.is_none() && k.has_value() {
        d.value = if k == MateKind::Angle { 45.0 } else { 10.0 };
        d.limit = (0.0, d.value);
        d.limits = false;
        d.turn = None;
    }
}

/// The Mate pop-up toolbar, by the mouse once both items are picked: the
/// kinds that suit, Flip Mate Alignment, Undo and Add.
fn mate_popup(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    let Some(mut asm) = cad.asm.take() else { return };
    let Some(mut pm) = asm.pm.take() else {
        cad.asm = Some(asm);
        return;
    };
    let Draft::Mate(d) = &mut pm.draft else {
        asm.pm = Some(pm);
        cad.asm = Some(asm);
        return;
    };
    if chosen(d).is_none() {
        d.pop = None;
        d.pop_ask = false;
    } else if d.pop_ask {
        d.pop_ask = false;
        let p = ctx.pointer_latest_pos().filter(|p| vp.contains(*p)).unwrap_or(pos2(vp.center().x, vp.top() + 60.0));
        d.pop = Some(p + vec2(26.0, 18.0));
    }
    let Some(at) = d.pop else {
        asm.pm = Some(pm);
        cad.asm = Some(asm);
        return;
    };
    let (mut changed, mut add, mut undo) = (false, false, false);
    egui::Area::new("mate_pop".into()).fixed_pos(at).order(egui::Order::Foreground).constrain_to(vp).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let list: &[MateKind] = if d.kind.has_value() || MateKind::ALL.contains(&d.kind) { &MateKind::ALL } else { &[d.kind] };
                let shown: Vec<MateKind> = list.iter().copied().filter(|k| *k == d.kind || asm.suits(d, *k)).collect();
                for k in shown {
                    if mate_button(ui, Some(k), d.kind == k, k.label()).clicked() && d.kind != k {
                        set_kind(&asm, d, k);
                        changed = true;
                    }
                }
                ui.add_space(4.0);
                if mate_button(ui, None, false, "Flip Mate Alignment").clicked() {
                    d.align = !d.align;
                    changed = true;
                }
                if icon_button(ui, Icon::Undo, 24.0, None, false, true, "Undo: pick both again").clicked() {
                    undo = true;
                }
                if icon_button(ui, Icon::Check, 24.0, None, false, true, "Add/Finish Mate").clicked() {
                    add = true;
                }
            });
            if d.kind.has_value() {
                let angle = d.kind == MateKind::Angle;
                let (unit, range) = if angle { ("°", angle_range(d)) } else { ("mm", -1e6..=1e6) };
                ui.scope(|ui| {
                    ui.set_max_width(230.0);
                    changed |= num_field(ui, if angle { "Angle" } else { "Distance" }, &mut d.value, 0.5, range, unit);
                });
                if matches!(d.kind, MateKind::Distance) && ui.checkbox(&mut d.flip, "Flip dimension").changed() {
                    changed = true;
                }
            }
            if asm.frames(d) && ui.checkbox(&mut d.axes, "Align axes").changed() {
                d.held = None;
                changed = true;
            }
            if d.kind == MateKind::Concentric && ui.checkbox(&mut d.lock_rot, "Lock rotation").changed() {
                d.held = None;
                changed = true;
            }
        });
    });
    if undo {
        d.refs.clear();
        d.held = None;
        d.pop = None;
        d.chosen = false;
        d.kind = MateKind::Coincident;
        cad.selection.clear();
        changed = true;
    }
    asm.pm = Some(pm);
    cad.asm = Some(asm);
    cad.needs_rebuild |= changed;
    if add && !changed {
        commit(cad);
    }
}

/// The back of a row or button: chosen, under the mouse, or plain.
fn row_back(ui: &egui::Ui, r: egui::Rect, selected: bool, hovered: bool, enabled: bool) {
    let p = ui.painter();
    if selected {
        p.rect(r.shrink(1.0), 3.0, Color32::from_rgb(200, 220, 248), Stroke::new(1.0, Color32::from_rgb(70, 120, 200)), egui::StrokeKind::Inside);
    } else if hovered && enabled {
        p.rect(r.shrink(1.0), 3.0, Color32::from_rgb(228, 236, 248), Stroke::new(1.0, Color32::from_rgb(150, 175, 215)), egui::StrokeKind::Inside);
    }
}

/// A kind of mate in the PropertyManager: its picture and its name.
fn kind_row(ui: &mut egui::Ui, k: MateKind, selected: bool, enabled: bool) -> egui::Response {
    let w = ui.available_width().min(220.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    row_back(ui, r, selected, resp.hovered(), enabled);
    let g = egui::Rect::from_min_size(r.min + vec2(5.0, 4.0), vec2(16.0, 16.0));
    mate_glyph(ui.painter(), g, k);
    if !enabled {
        // Greyed out.
        ui.painter().rect_filled(g.expand(1.0), 0.0, Color32::from_rgba_unmultiplied(248, 248, 250, 170));
    }
    let ink = if enabled { Color32::from_rgb(30, 32, 36) } else { Color32::from_rgb(160, 164, 172) };
    ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, k.label(), FontId::proportional(12.5), ink);
    resp
}

/// Two arrows, the same way or opposite ways.
fn arrows(p: &egui::Painter, r: egui::Rect, same: bool) {
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    for (x, up, c) in [(0.3, true, Color32::from_rgb(45, 50, 60)), (0.7, same, Color32::from_rgb(40, 110, 210))] {
        let s = Stroke::new(1.6, c);
        let (tip, tail, back) = if up { (0.05, 0.95, 0.35) } else { (0.95, 0.05, 0.65) };
        p.line_segment([at(x, tail), at(x, tip)], s);
        p.line_segment([at(x, tip), at(x - 0.2, back)], s);
        p.line_segment([at(x, tip), at(x + 0.2, back)], s);
    }
}

/// A button with the picture of a kind of mate.
fn mate_button(ui: &mut egui::Ui, kind: Option<MateKind>, selected: bool, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::click());
    let resp = resp.on_hover_text(tip);
    row_back(ui, r, selected, resp.hovered(), true);
    let p = ui.painter();
    match kind {
        Some(k) => mate_glyph(p, r.shrink(5.0), k),
        // Flip: two arrows, one each way.
        None => arrows(p, r.shrink(5.0), false),
    }
    resp
}

/// Pictures of the kinds of mates, after the usual CAD ones.
fn mate_glyph(p: &egui::Painter, r: egui::Rect, k: MateKind) {
    let ink = Stroke::new(1.5, Color32::from_rgb(45, 50, 60));
    let blue = Stroke::new(1.5, Color32::from_rgb(40, 110, 210));
    let (c, w, h) = (r.center(), r.width(), r.height());
    let at = |x: f32, y: f32| pos2(r.left() + x * w, r.top() + y * h);
    match k {
        MateKind::Coincident => {
            // Two flat plates, one on the other.
            let plate = |y: f32, s: Stroke| p.add(egui::Shape::closed_line(vec![at(0.25, y), at(1.0, y), at(0.75, y + 0.3), at(0.0, y + 0.3)], s));
            plate(0.1, ink);
            plate(0.55, blue);
        }
        MateKind::Parallel => {
            p.line_segment([at(0.15, 0.95), at(0.5, 0.05)], ink);
            p.line_segment([at(0.5, 0.95), at(0.85, 0.05)], blue);
        }
        MateKind::Perpendicular => {
            p.line_segment([at(0.5, 0.05), at(0.5, 0.9)], blue);
            p.line_segment([at(0.05, 0.9), at(0.95, 0.9)], ink);
        }
        MateKind::Tangent => {
            p.circle_stroke(at(0.5, 0.4), 0.33 * w, ink);
            p.line_segment([at(0.0, 0.73 + 0.0), at(1.0, 0.73)], blue);
        }
        MateKind::Concentric => {
            p.circle_stroke(c, 0.48 * w, ink);
            p.circle_stroke(c, 0.26 * w, blue);
            p.circle_filled(c, 1.5, blue.color);
        }
        MateKind::Lock => {
            p.rect(egui::Rect::from_min_max(at(0.15, 0.45), at(0.85, 1.0)), 1.5, blue.color, ink, egui::StrokeKind::Inside);
            let mut arc: Vec<egui::Pos2> = (0..=12).map(|i| {
                let t = std::f32::consts::PI * i as f32 / 12.0;
                pos2(c.x - 0.24 * w * t.cos(), r.top() + 0.42 * h - 0.32 * h * t.sin())
            }).collect();
            arc.insert(0, at(0.26, 0.45));
            arc.push(at(0.74, 0.45));
            p.add(egui::Shape::line(arc, ink));
        }
        MateKind::Distance => {
            p.line_segment([at(0.05, 0.1), at(0.05, 0.9)], ink);
            p.line_segment([at(0.95, 0.1), at(0.95, 0.9)], ink);
            p.line_segment([at(0.1, 0.5), at(0.9, 0.5)], blue);
            for (x, s) in [(0.1, 1.0), (0.9, -1.0)] {
                p.line_segment([at(x, 0.5), at(x + s * 0.2, 0.32)], blue);
                p.line_segment([at(x, 0.5), at(x + s * 0.2, 0.68)], blue);
            }
        }
        MateKind::Angle => {
            p.line_segment([at(0.05, 0.9), at(0.95, 0.9)], ink);
            p.line_segment([at(0.05, 0.9), at(0.8, 0.1)], ink);
            let arc: Vec<egui::Pos2> = (0..=8).map(|i| {
                let t = 0.82 * i as f32 / 8.0;
                pos2(r.left() + 0.05 * w + 0.6 * w * t.cos(), r.top() + 0.9 * h - 0.6 * h * t.sin())
            }).collect();
            p.add(egui::Shape::line(arc, blue));
        }
        MateKind::Width => {
            // A tab centred between two walls.
            p.line_segment([at(0.05, 0.05), at(0.05, 0.95)], ink);
            p.line_segment([at(0.95, 0.05), at(0.95, 0.95)], ink);
            p.rect_stroke(egui::Rect::from_min_max(at(0.32, 0.2), at(0.68, 0.8)), 0.0, blue, egui::StrokeKind::Inside);
            p.line_segment([at(0.08, 0.5), at(0.3, 0.5)], ink);
            p.line_segment([at(0.7, 0.5), at(0.92, 0.5)], ink);
        }
        MateKind::Gear => {
            let teeth: Vec<egui::Pos2> = (0..32).map(|i| {
                let t = std::f32::consts::TAU * i as f32 / 32.0;
                let rr = if (i / 2) % 2 == 0 { 0.5 } else { 0.36 };
                pos2(c.x + rr * w * t.cos(), c.y + rr * h * t.sin())
            }).collect();
            p.add(egui::Shape::closed_line(teeth, ink));
            p.circle_stroke(c, 0.14 * w, blue);
        }
        MateKind::Screw => {
            // A threaded rod.
            p.line_segment([at(0.3, 0.05), at(0.3, 0.95)], ink);
            p.line_segment([at(0.7, 0.05), at(0.7, 0.95)], ink);
            for i in 0..5 {
                let y = 0.12 + i as f32 * 0.18;
                p.line_segment([at(0.3, y + 0.08), at(0.7, y)], blue);
            }
        }
        MateKind::RackPinion => {
            let teeth: Vec<egui::Pos2> = (0..10).map(|i| pos2(r.left() + (0.05 + 0.1 * i as f32) * w, r.top() + if i % 2 == 0 { 0.95 } else { 0.8 } * h)).collect();
            p.add(egui::Shape::line(teeth, ink));
            p.circle_stroke(at(0.5, 0.4), 0.3 * w, blue);
        }
        MateKind::Hinge => {
            p.rect_stroke(egui::Rect::from_min_max(at(0.05, 0.15), at(0.45, 0.85)), 0.0, ink, egui::StrokeKind::Inside);
            p.rect_stroke(egui::Rect::from_min_max(at(0.55, 0.15), at(0.95, 0.85)), 0.0, ink, egui::StrokeKind::Inside);
            p.line_segment([at(0.5, 0.0), at(0.5, 1.0)], blue);
        }
        MateKind::Slot => {
            p.rect_stroke(egui::Rect::from_min_max(at(0.05, 0.3), at(0.95, 0.7)), 0.2 * h, ink, egui::StrokeKind::Inside);
            p.circle_stroke(at(0.38, 0.5), 0.14 * w, blue);
        }
        MateKind::Cam => {
            let lobe: Vec<egui::Pos2> = (0..24).map(|i| {
                let t = std::f32::consts::TAU * i as f32 / 24.0;
                let rr = 0.28 + 0.12 * (1.0 - t.sin()) * 0.5;
                pos2(c.x + rr * w * t.cos(), r.top() + 0.62 * h + rr * h * t.sin())
            }).collect();
            p.add(egui::Shape::closed_line(lobe, ink));
            p.line_segment([at(0.5, 0.0), at(0.5, 0.2)], blue);
            p.circle_stroke(at(0.5, 0.2), 0.08 * w, blue);
        }
    }
}

/// Concentric with holes slightly out of line: another concentric mate
/// between the same two components, and where the difference goes.
fn misaligned_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut MateDraft, made: Option<u32>) -> bool {
    let others = asm.linkable(d, made);
    if others.is_empty() {
        if d.misaligned.take().is_some() {
            return true;
        }
        return false;
    }
    let mut changed = false;
    let mut on = d.misaligned.is_some();
    let tip = "The holes are not quite as far apart on the one component as on the other: this mate and another concentric mate between them share the difference.";
    if ui.checkbox(&mut on, "Misaligned").on_hover_text(tip).changed() {
        // The one that is most out of line is likely the one meant.
        let worst = others.iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|o| o.0).unwrap_or(others[0].0);
        d.misaligned = on.then_some(Misaligned { linked: worst, how: Misalign::Symmetric });
        changed = true;
    }
    let Some(m) = &mut d.misaligned else {
        if let Some((_, name, off)) = others.iter().filter(|o| o.2 > 1e-4).max_by(|a, b| a.2.total_cmp(&b.2)) {
            ui.label(egui::RichText::new(format!("Out of line with {name} by {off:.3} mm. Turn on Misaligned to allow it.")).weak());
        }
        return changed;
    };
    if !others.iter().any(|o| o.0 == m.linked) {
        m.linked = others[0].0;
        changed = true;
    }
    ui.indent("misaligned", |ui| {
        let now = others.iter().find(|o| o.0 == m.linked).map_or(String::new(), |o| o.1.clone());
        ui.label("Linked concentric mate");
        egui::ComboBox::from_id_salt("linked mate").selected_text(now).width(180.0).show_ui(ui, |ui| {
            for (id, name, _) in &others {
                changed |= ui.selectable_value(&mut m.linked, *id, name).changed();
            }
        });
        for how in Misalign::ALL {
            changed |= ui.radio_value(&mut m.how, how, how.label()).changed();
        }
        if let Some((_, _, off)) = others.iter().find(|o| o.0 == m.linked) {
            let (this, other) = match m.how {
                Misalign::Symmetric => (off / 2.0, off / 2.0),
                Misalign::AlignThis => (0.0, *off),
                Misalign::AlignLinked => (*off, 0.0),
            };
            ui.label(format!("Deviation: {off:.3} mm"));
            ui.label(egui::RichText::new(format!("This mate {this:.3} mm, the linked one {other:.3} mm")).weak());
        }
    });
    changed
}

/// Up to half a turn, or, measured one way, all the way round and to both
/// sides of zero.
fn angle_range(d: &MateDraft) -> std::ops::RangeInclusive<f64> {
    if d.turn.is_some() { -360.0..=360.0 } else { 0.0..=180.0 }
}

/// Which way round an Angle mate is measured.
fn turn_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut MateDraft) -> bool {
    let now = d.turn.map(|_| d.flip);
    let mut to = now;
    ui.add_space(4.0);
    ui.label("Direction");
    ui.radio_value(&mut to, None, "Either way").on_hover_text("The angle between the two, up to 180°, to whichever side");
    ui.radio_value(&mut to, Some(false), "Counterclockwise").on_hover_text("From the first selection to the second, as you look at it now");
    ui.radio_value(&mut to, Some(true), "Clockwise").on_hover_text("From the first selection to the second, as you look at it now");
    let stuck = egui::Id::new("no_turn");
    if ui.ctx().data(|m| m.get_temp::<bool>(stuck)).is_some() {
        if d.turn.is_some() || d.refs.len() < 2 {
            ui.ctx().data_mut(|m| m.remove::<bool>(stuck));
        } else {
            ui.label(egui::RichText::new("They point the same way: add the Concentric mate it turns on first.").weak());
        }
    }
    if to == now {
        return false;
    }
    match to {
        None => {
            d.turn = None;
            d.flip = false;
            for v in [&mut d.value, &mut d.limit.0, &mut d.limit.1] {
                *v = v.clamp(0.0, 180.0);
            }
        }
        Some(clockwise) => {
            let eye = ui.ctx().data(|m| m.get_temp::<bevy::math::Vec3>(egui::Id::new("eye"))).unwrap_or(bevy::math::Vec3::ONE).as_dvec3();
            let [(a, _), (b, _)] = d.refs[..] else { return false };
            let Some(w) = asm.turn_axis(&a, &b, eye) else {
                ui.ctx().data_mut(|m| m.insert_temp(stuck, true));
                return false;
            };
            // (Seen from the other side of the axis than when it was chosen.)
            d.turn = Some(w);
            d.flip = clockwise;
        }
    }
    ui.ctx().data_mut(|m| m.remove::<bool>(stuck));
    true
}

fn mate_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut MateDraft, cad: &mut Cad, made: Option<u32>) -> bool {
    let mut changed = false;
    group_opt(ui, "Mate Selections", |ui| {
        let names: Vec<String> = d.refs.iter().map(|r| asm.ref_name(&r.0)).collect();
        let l = sel_list(ui, &names, true, "Select two entities to mate");
        match l.removed {
            Some(Removed::One(i)) if i < d.refs.len() => {
                d.refs.remove(i);
            }
            Some(_) => d.refs.clear(),
            None => return,
        }
        d.held = None;
        cad.selection = d.refs.iter().map(|r| r.1).collect();
        changed = true;
    });
    let mut changed_teeth = false;
    let mut changed_kind = false;
    let mut kinds = |ui: &mut egui::Ui, d: &mut MateDraft, list: &[MateKind]| {
        for k in list.iter().copied() {
            let on = asm.suits(d, k);
            if kind_row(ui, k, d.kind == k, on).clicked() && d.kind != k {
                set_kind(asm, d, k);
                changed_kind = true;
            }
        }
    };
    group_opt(ui, "Standard Mates", |ui| {
        kinds(ui, d, &MateKind::ALL);
        if asm.frames(d) && ui.checkbox(&mut d.axes, "Align axes").on_hover_text("Not only the two origins: X on X, Y on Y and Z on Z. The component is then fully defined.").changed() {
            d.held = None;
            changed = true;
        }
        if d.kind == MateKind::Concentric && ui.checkbox(&mut d.lock_rot, "Lock rotation").on_hover_text("It may not turn about the axis.").changed() {
            d.held = None;
            changed = true;
        }
    });
    if d.kind == MateKind::Concentric {
        changed |= misaligned_fields(ui, asm, d, made);
    }
    group_opt(ui, "Advanced and Mechanical Mates", |ui| {
        kinds(ui, d, &MateKind::ADVANCED);
        let hint = match d.kind {
            MateKind::Width => "Select two opposite faces of one component, then two of the other.",
            MateKind::Gear => "Select a round face or edge of each gear. Both need an axis to turn about.",
            MateKind::Cam => "Select a face around the cam first, then the follower: a flat or round face, or a vertex.",
            MateKind::Hinge => "Select the round face of one component and a flat face of it, then those of the other.",
            MateKind::Slot => "Select the two sides of the slot, then the pin.",
            MateKind::Screw => "Select the round face of the screw and of the nut (or the hole).",
            MateKind::RackPinion => "Select a straight edge of the rack (the way it runs), then the round face of the pinion.",
            _ => "",
        };
        if !hint.is_empty() {
            ui.label(egui::RichText::new(hint).weak());
        }
        if d.kind == MateKind::Screw {
            changed_teeth |= num_field(ui, "Distance/revolution", &mut d.value, 0.25, 0.001..=1e6, "mm");
            changed_teeth |= ui.checkbox(&mut d.flip, "Reverse (left-hand)").changed();
        }
        if d.kind == MateKind::RackPinion {
            changed_teeth |= num_field(ui, "Pinion pitch diameter", &mut d.value, 0.5, 0.001..=1e6, "mm");
            changed_teeth |= ui.checkbox(&mut d.flip, "Reverse").changed();
        }
        if d.kind == MateKind::Gear {
            changed_teeth |= num_field(ui, "Ratio, first", &mut d.teeth.0, 0.5, 0.001..=1e6, "");
            changed_teeth |= num_field(ui, "Ratio, second", &mut d.teeth.1, 0.5, 0.001..=1e6, "");
            changed_teeth |= ui.checkbox(&mut d.flip, "Reverse").changed();
        }
    });
    changed |= changed_teeth | changed_kind;
    group_opt(ui, "Value", |ui| {
        if d.kind.has_value() {
            let angle = d.kind == MateKind::Angle;
            let (unit, range) = if angle { ("°", angle_range(d)) } else { ("mm", -1e6..=1e6) };
            if d.limits {
                changed |= num_field(ui, "Minimum", &mut d.limit.0, 0.5, range.clone(), unit);
                changed |= num_field(ui, "Maximum", &mut d.limit.1, 0.5, range, unit);
            } else {
                changed |= num_field(ui, if angle { "Angle" } else { "Distance" }, &mut d.value, 0.5, range, unit);
            }
            changed |= ui.checkbox(&mut d.limits, "Limits").changed();
            if angle {
                changed |= turn_fields(ui, asm, d);
            }
        }
    });
    group_opt(ui, "Mate Alignment", |ui| {
        ui.horizontal(|ui| {
            for (way, text) in [(true, "Aligned"), (false, "Anti-Aligned")] {
                let (r, resp) = ui.allocate_exact_size(vec2(118.0, 26.0), egui::Sense::click());
                row_back(ui, r, d.align == way, resp.hovered(), true);
                arrows(ui.painter(), egui::Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(16.0, 16.0)), way);
                ui.painter().text(pos2(r.left() + 27.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
                if resp.clicked() && d.align != way {
                    d.align = way;
                    changed = true;
                }
            }
        });
        if matches!(d.kind, MateKind::Distance | MateKind::Tangent) {
            changed |= ui.checkbox(&mut d.flip, "Flip dimension").changed();
        }
    });
    changed
}

fn pattern_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut PatternDraft, cad: &mut Cad) -> bool {
    let mut changed = false;
    if let Some(m) = &mut d.p.mirror {
        group_opt(ui, "Mirror Plane", |ui| {
            if sel_list(ui, &[asm.ref_name(&m.plane)], d.axis_focus, "Plane or planar face").clicked {
                d.axis_focus = true;
            }
            ui.horizontal(|ui| {
                for (p, l) in [(StdPlane::Front, "Front"), (StdPlane::Top, "Top"), (StdPlane::Right, "Right")] {
                    let r = MateRef { comp: None, geo: Geo::Plane(p) };
                    if ui.selectable_label(m.plane == r, l).clicked() {
                        m.plane = r;
                        changed = true;
                    }
                }
            });
            changed |= ui.checkbox(&mut m.hand, "Create opposite hand version").changed();
            if !m.hand {
                ui.label("The part is symmetric across its own:");
                ui.horizontal(|ui| {
                    for a in [StdAxis::X, StdAxis::Y, StdAxis::Z] {
                        changed |= ui.selectable_value(&mut m.across, a, format!("{a:?}")).changed();
                    }
                });
            }
        });
        if m.hand {
            // (Only where the new files go: nothing to build again.)
            group_opt(ui, "Opposite Hand Version", |ui| {
                ui.checkbox(&mut m.files.break_link, "Break link to original part").on_hover_text("The new parts no longer change with the parts they mirror.");
            });
            group_opt(ui, "Filenames", |ui| {
                ui.radio_value(&mut m.files.suffix, false, "Add prefix");
                ui.radio_value(&mut m.files.suffix, true, "Add suffix");
                ui.text_edit_singleline(&mut m.files.text);
                let mut apart = m.files.folder.is_some();
                if ui.checkbox(&mut apart, "Place files in new folder").changed() {
                    m.files.folder = apart.then(|| "Mirrored Components".to_string());
                }
                if let Some(f) = &mut m.files.folder {
                    ui.text_edit_singleline(f);
                }
                ui.label(egui::RichText::new(format!("For example: {}.{}", m.files.name("Part1"), mendy_document::files::PART)).weak());
            });
        }
    }
    if d.p.driven.is_some() {
        changed |= driven_fields(ui, asm, d);
    }
    let directed = d.p.mirror.is_none();
    if directed && d.p.driven.is_none() {
    group_opt(ui, "Direction", |ui| {
        let name = match &d.p.along {
            Along::Std(a) => format!("{a:?} axis"),
            Along::Ref(r) => asm.ref_name(r),
        };
        if sel_list(ui, &[name], d.axis_focus, "Edge, axis or face").clicked {
            d.axis_focus = true;
        }
        ui.horizontal(|ui| {
            for a in [StdAxis::X, StdAxis::Y, StdAxis::Z] {
                if ui.selectable_label(d.p.along == Along::Std(a), format!("{a:?}")).clicked() {
                    d.p.along = Along::Std(a);
                    changed = true;
                }
            }
            changed |= ui.checkbox(&mut d.p.reverse, "Reverse").changed();
        });
        if d.p.circular {
            changed |= num_field(ui, "Angle", &mut d.p.step, 1.0, 0.01..=360.0, "°");
        } else {
            changed |= num_field(ui, "Spacing", &mut d.p.step, 0.5, 0.001..=1e6, "mm");
        }
        let mut n = d.p.count as f64;
        if num_field(ui, "Count", &mut n, 0.1, 2.0..=200.0, "") {
            d.p.count = n.round() as u32;
            changed = true;
        }
        if d.p.circular && ui.button("Equal spacing (360°)").clicked() {
            d.p.step = 360.0 / d.p.count.max(2) as f64;
            changed = true;
        }
    });
    }
    group_opt(ui, if directed { "Components to Pattern" } else { "Components to Mirror" }, |ui| {
        let names: Vec<String> = d.p.seeds.iter().map(|c| asm.a.comp_name(*c)).collect();
        let l = sel_list(ui, &names, !d.axis_focus && d.pin_focus.is_none(), "Select components");
        if l.clicked {
            d.axis_focus = false;
            d.pin_focus = None;
        }
        match l.removed {
            Some(Removed::One(i)) if i < d.p.seeds.len() => {
                d.p.seeds.remove(i);
            }
            Some(_) => d.p.seeds.clear(),
            None => return,
        }
        cad.selection = d.p.seeds.iter().map(|c| Sel::Comp(*c)).collect();
        changed = true;
    });
    changed
}

/// What a pattern follows: a pattern or sketch of a part, a path; for a
/// chain, also the pins of its link.
fn driven_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut PatternDraft) -> bool {
    let mut changed = false;
    let feature_name = |c: u32, f: FeatureId| -> Option<String> {
        let x = asm.a.comp(c).and_then(|x| asm.a.slot(x.part)).and_then(|s| s.doc.get(f).map(|x| x.name.clone()))?;
        Some(format!("{x}@{}", asm.a.comp_name(c)))
    };
    let path_names = |p: &PathRef| -> Vec<String> {
        match p {
            PathRef::Edges(v) => v.iter().map(|r| asm.ref_name(r)).collect(),
            PathRef::Sketch { comp, sketch } => feature_name(*comp, *sketch).into_iter().collect(),
        }
    };
    let focus = d.axis_focus && d.pin_focus.is_none();
    let copies = |n: u32| format!("{} {}", n.saturating_sub(1), if n == 2 { "copy" } else { "copies" });
    let count = d.p.count;
    match &mut d.p.driven {
        Some(Driven::Feature { comp, feature }) => {
            group_opt(ui, "Driving Feature", |ui| {
                let names: Vec<String> = feature_name(*comp, *feature).into_iter().collect();
                if sel_list(ui, &names, focus, "A pattern of a part (in the tree)").clicked {
                    d.axis_focus = true;
                    d.pin_focus = None;
                }
                ui.label(egui::RichText::new(copies(count)).weak());
            });
        }
        Some(Driven::Sketch { comp, sketch, origin }) => {
            group_opt(ui, "Driving Sketch", |ui| {
                let names: Vec<String> = feature_name(*comp, *sketch).into_iter().collect();
                if sel_list(ui, &names, focus, "A sketch of a part (in the tree)").clicked {
                    d.axis_focus = true;
                    d.pin_focus = None;
                }
                ui.label("Reference point:");
                changed |= ui.radio_value(origin, false, "Bounding box center").changed();
                changed |= ui.radio_value(origin, true, "Component origin").changed();
                ui.label(egui::RichText::new(copies(count)).weak());
            });
        }
        Some(Driven::Curve { path, equal, turn }) => {
            group_opt(ui, "Direction 1", |ui| {
                let l = sel_list(ui, &path_names(path), focus, "Edges or a sketch of the path");
                if l.clicked {
                    d.axis_focus = true;
                }
                match (l.removed, &mut *path) {
                    (Some(Removed::One(i)), PathRef::Edges(v)) if i < v.len() => {
                        v.remove(i);
                        changed = true;
                    }
                    (Some(_), _) => {
                        *path = PathRef::Edges(vec![]);
                        changed = true;
                    }
                    _ => {}
                }
                changed |= ui.checkbox(&mut d.p.reverse, "Reverse direction").changed();
                let mut n = d.p.count as f64;
                if num_field(ui, "Instances", &mut n, 0.1, 2.0..=500.0, "") {
                    d.p.count = n.round() as u32;
                    changed = true;
                }
                changed |= ui.checkbox(equal, "Equal spacing").changed();
                if !*equal {
                    changed |= num_field(ui, "Spacing", &mut d.p.step, 0.5, 0.001..=1e6, "mm");
                }
                ui.label("Orientation:");
                changed |= ui.radio_value(turn, true, "Turn with the curve").changed();
                changed |= ui.radio_value(turn, false, "Keep as the seed (move only)").changed();
            });
        }
        Some(Driven::Chain { path, fill, pins }) => {
            group_opt(ui, "Chain Path", |ui| {
                let l = sel_list(ui, &path_names(path), focus, "Edges or a sketch of the chain");
                if l.clicked {
                    d.axis_focus = true;
                    d.pin_focus = None;
                }
                match (l.removed, &mut *path) {
                    (Some(Removed::One(i)), PathRef::Edges(v)) if i < v.len() => {
                        v.remove(i);
                        changed = true;
                    }
                    (Some(_), _) => {
                        *path = PathRef::Edges(vec![]);
                        changed = true;
                    }
                    _ => {}
                }
                changed |= ui.checkbox(&mut d.p.reverse, "Reverse direction").changed();
                changed |= ui.checkbox(fill, "Fill path").changed();
                if !*fill {
                    let mut n = d.p.count as f64;
                    if num_field(ui, "Links", &mut n, 0.1, 2.0..=2000.0, "") {
                        d.p.count = n.round() as u32;
                        changed = true;
                    }
                } else {
                    ui.label(egui::RichText::new(format!("{} links", count)).weak());
                }
            });
            group_opt(ui, "Link Pins", |ui| {
                ui.label("Round faces or edges of the two pins of the link:");
                for (k, hint) in ["Pin 1", "Pin 2"].into_iter().enumerate() {
                    let names: Vec<String> = pins.map(|p| asm.ref_name(&p[k])).into_iter().collect();
                    let l = sel_list(ui, &names, d.pin_focus == Some(k), hint);
                    if l.clicked {
                        d.pin_focus = Some(k);
                    }
                    if l.removed.is_some() {
                        *pins = None;
                        changed = true;
                    }
                }
                match pins.and_then(|[a, b]| Some(asm.pin_at(&a)?.distance(asm.pin_at(&b)?))) {
                    Some(p) => {
                        ui.label(format!("Pitch: {}", crate::scene::fmt_mm(p)));
                    }
                    None => changed |= num_field(ui, "Pitch", &mut d.p.step, 0.1, 0.01..=1e5, "mm"),
                }
            });
        }
        None => {}
    }
    changed
}

/// View Mates: the mates of one component, whichever it is mated to. Its
/// place stays on the screen while the mates are selected and edited.
fn mates_window(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    let Some((asm, comp)) = cad.asm.as_ref().and_then(|a| Some((a, a.view_mates?))) else { return };
    let Some(c) = asm.a.comp(comp) else {
        if let Some(a) = &mut cad.asm {
            a.view_mates = None;
        }
        return;
    };
    let mates = asm.mates_of(comp);
    let (mut open, mut hover, mut todo) = (true, None, None);
    let shown = egui::Window::new(format!("Mates - {}", asm.a.comp_name(comp))).id("view_mates".into()).default_pos(pos2(vp.left() + 20.0, vp.top() + 50.0)).default_width(340.0).open(&mut open).collapsible(false).show(ctx, |ui| {
        if c.fixed {
            ui.label(egui::RichText::new("This component is fixed.").weak());
        }
        if mates.is_empty() {
            ui.label("No mates on this component.");
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for m in &mates {
                mate_row(ui, cad, asm, m, 4.0, &mut hover, &mut todo);
            }
        });
    });
    let busy = asm.busy();
    if let Some(r) = shown {
        let inside = r.response.contains_pointer() || r.response.rect.contains(ctx.pointer_latest_pos().unwrap_or_default());
        if hover.is_some() || inside && matches!(cad.hover, Some(Sel::Mate(_))) {
            cad.hover = hover;
        }
        if let Some(t) = todo {
            do_row(ctx, cad, t, busy);
        }
    }
    if !open && let Some(a) = &mut cad.asm {
        a.view_mates = None;
    }
}

/// Over the view: confirmation corner, right-click menu, exploded view.
pub fn overlays(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    mate_popup(ctx, vp, cad);
    mates_window(ctx, vp, cad);
    let Some(asm) = &cad.asm else { return };
    let (busy, menu, explode_open) = (asm.busy() || crate::plugins::feature::open(), asm.menu, asm.explode_open);
    let empty = asm.a.comps.is_empty() && asm.a.sketches.is_none();
    if busy {
        let mut choice = None;
        egui::Area::new("asm_confirm".into()).fixed_pos(pos2(vp.right() - 80.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Check, 30.0, None, false, true, "OK").clicked() {
                    choice = Some(true);
                }
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Cancel").clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(ok) if crate::plugins::feature::open() => crate::plugins::feature::answer(ok),
            Some(true) => commit(cad),
            Some(false) => cancel(cad),
            None => {}
        }
    }
    if empty {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("asm_empty")));
        p.text(vp.center(), Align2::CENTER_CENTER, "Insert Components brings in a part. The first one is fixed in place.", FontId::proportional(15.0), Color32::from_rgb(90, 95, 105));
    }
    if explode_open {
        let mut open = true;
        let mut k = cad.asm.as_ref().map_or(0.0, |a| a.explode);
        let mut moved = false;
        egui::Window::new("Exploded View").default_pos(pos2(vp.left() + 20.0, vp.top() + 50.0)).open(&mut open).resizable(false).show(ctx, |ui| {
            moved = ui.add(egui::Slider::new(&mut k, 0.0..=3.0).text("Distance")).changed();
        });
        if !open {
            toggle_explode(cad);
        } else if moved {
            with(cad, |asm, cad| {
                asm.explode = k;
                show(asm, cad);
            });
        }
    }
    super::groups::window(ctx, cad);
    let Some((at, comp)) = menu else { return };
    let mut todo: Option<Do> = None;
    let mut close = false;
    let own = cad.asm.as_ref().and_then(|a| a.menu_sketch).filter(|f| !busy && cad.doc.sketch(*f).is_some());
    let mut ask = None;
    let c = comp.and_then(|id| cad.asm.as_ref()?.a.comp(id).cloned());
    let r = egui::Area::new("asm_menu".into()).fixed_pos(pos2(at.x, at.y)).order(egui::Order::Foreground).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(140.0);
            let w = &mut ui.visuals_mut().widgets;
            (w.inactive.weak_bg_fill, w.inactive.bg_stroke) = (Color32::TRANSPARENT, Stroke::NONE);
            if crate::ui::can_comment() && crate::icons::menu_item(ui, "Add Comment for AI...").clicked() {
                close = true;
                let on = comp.map(Sel::Comp).into_iter().collect();
                cad.ai_comment = Some(crate::state::AiComment { on, point: None, sheet: None, text: String::new(), pick: true, at, fresh: true });
            }
            if let Some(f) = own {
                ui.label(egui::RichText::new(cad.feature_name(f)).weak());
                ask = sketch_menu(ui, cad.doc.visible(f)).map(|w| (f, w));
                close |= ask.is_some();
                ui.separator();
            }
            if let Some(c) = &c {
                ui.label(egui::RichText::new(cad.asm.as_ref().map_or(String::new(), |a| a.a.comp_name(c.id))).weak());
                let sub = cad.asm.as_ref().is_some_and(|a| a.a.slot(c.part).is_some_and(|s| s.sub.is_some()));
                let virt = cad.asm.as_ref().is_some_and(|a| super::is_virtual(a, c.id));
                let hw = super::fasten::spec_of(cad, c.id).is_some();
                let configs = cad.asm.as_ref().map_or_else(Default::default, |a| super::configs_of(&a.a, c.part));
                let picked = cad.asm.as_ref().map_or(1, |a| a.print_picks(&cad.selection, c.id).len());
                let hand = cad.asm.as_ref().is_some_and(|a| a.a.slot(c.part).is_some_and(|s| s.mirror_of.is_some()));
                todo = comp_menu(ui, c, sub, virt, hand, hw, &configs, picked, cad.is_isolated());
                close |= super::groups::menu(ui, cad, c.id);
                ui.separator();
            }
            if !cad.menu_faces.is_empty() && crate::icons::menu_item(ui, "Select Other").clicked() {
                close = true;
                cad.select_other = Some((at, cad.menu_faces.clone()));
            }
            if crate::icons::menu_item(ui, "Mate").clicked() {
                close = true;
                start_mate(cad, None);
            }
            if crate::icons::menu_item(ui, "Insert Components...").clicked() {
                close = true;
                insert(cad);
            }
            if comp.is_none() && cad.is_isolated() && crate::icons::menu_item(ui, "Exit Isolate").clicked() {
                close = true;
                super::exit_isolate(cad);
            }
            if crate::icons::menu_item(ui, "Show Hidden Components").clicked() {
                close = true;
                show_hidden(cad);
            }
            if crate::icons::menu_item(ui, "Show All Components").clicked() {
                close = true;
                show_all(cad);
            }
            if crate::icons::menu_item(ui, "Zoom to Fit").clicked() {
                close = true;
                cad.view_requests.push(ViewRequest::Fit);
            }
        })
    });
    // A press in its Post Process submenu (a popup of its own) is not outside.
    let in_submenu = |p: egui::Pos2| ctx.layer_id_at(p).is_some_and(|l| l != r.response.layer_id && l.order == egui::Order::Foreground);
    let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|p| !r.response.rect.contains(p) && !in_submenu(p));
    if close || outside || todo.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if let Some(a) = &mut cad.asm {
            a.menu = None;
        }
    }
    if let (Some(d), Some(c)) = (todo, c) {
        act(cad, c.id, d);
    }
    match ask {
        Some((f, "rename")) => {
            let name = cad.feature_name(f);
            if let Some(a) = &mut cad.asm {
                a.naming_sketch = Some((f, name));
            }
        }
        Some((f, w)) => {
            let row = match w {
                "edit" => Row::EditSketch(f),
                "show" => Row::ShowSketch(f),
                _ => Row::Delete(Sel::Feature(f)),
            };
            do_row(ctx, cad, row, false);
        }
        None => {}
    }
}
