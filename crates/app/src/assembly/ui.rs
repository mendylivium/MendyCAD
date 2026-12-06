//! Assembly mode: menus, CommandManager, tree and PropertyManager.

use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke, pos2, vec2};
use mendy_document::StdAxis;

use super::*;
use crate::camera::StdView;
use crate::commands::KernelRes;
use crate::evaluate::Colors;
use crate::icons::{Icon, icon_button};
use crate::state::DisplayStyle;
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

fn show_hidden(cad: &mut Cad) {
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

fn menu_bar(ui: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes, bar: &mut TitleBar, quit: &mut bool) {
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
                    let hit = ui.button(text).clicked();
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
                    ui.separator();
                    if item(ui, "Make Drawing from Assembly") {
                        cancel(cad);
                        crate::drawing::make(cad);
                    }
                    ui.separator();
                    if item(ui, "Export STEP...") {
                        commands::export(cad, kernel, true);
                    }
                    if item(ui, "Export STL per Body...") {
                        commands::export_bodies(cad, kernel);
                    }
                    if item(ui, "Export STL...") {
                        commands::export(cad, kernel, false);
                    }
                    if !platform::WEB && ui.button("Exit").clicked() {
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
                        cad.needs_rebuild = true;
                    }
                    if item(ui, "Delete    Del") {
                        delete_selected(cad);
                    }
                });
                ui.menu_button("View", |ui| {
                    for (d, t) in DisplayStyle::ALL {
                        ui.radio_value(&mut cad.display, d, t);
                    }
                    ui.separator();
                    ui.checkbox(&mut cad.perspective, "Perspective");
                    ui.checkbox(&mut cad.show_planes, "Planes");
                    crate::prefs::show_items(ui, "");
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
                    if item(ui, "Exploded View") {
                        toggle_explode(cad);
                    }
                });
                ui.menu_button("Insert", |ui| {
                    if item(ui, "Mate...") {
                        start_mate(cad, None);
                    }
                    ui.menu_button("Component", |ui| {
                        if item(ui, "Existing Part/Assembly...") {
                            insert(cad);
                        }
                        if item(ui, "New Part") {
                            new_part(cad);
                        }
                    });
                    ui.menu_button("Component Pattern", |ui| {
                        if item(ui, "Linear Pattern...") {
                            start_pattern(cad, Repeat::Linear, None);
                        }
                        if item(ui, "Circular Pattern...") {
                            start_pattern(cad, Repeat::Circular, None);
                        }
                    });
                    if item(ui, "Mirror Components...") {
                        start_pattern(cad, Repeat::Mirror, None);
                    }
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
                    if item(ui, "Options...") {
                        crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
                    }
                });
                ui.menu_button("Help", |ui| {
                    if item(ui, "Keyboard Shortcuts / About") {
                        cad.about = true;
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
                cad.needs_rebuild = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            crate::ai::toggle(ui, cad);
            crate::donate::button(ui, cad);
            let title = format!("{}{}", cad.doc.name, if cad.dirty_file { " *" } else { "" });
            titlebar::controls(ui, bar, cad, &title);
        });
    });
}

fn command_manager(ui: &mut egui::Ui, cad: &mut Cad) {
    let evaluate = cad.asm.as_ref().is_some_and(|a| a.evaluate);
    let render = cad.asm.as_ref().is_some_and(|a| a.render_tools);
    let (mate, linear, circular, mirror, exploded) = cad.asm.as_ref().map_or((false, false, false, false, false), |a| {
        let pattern = |c: Repeat| matches!(&a.pm, Some(Pm { draft: Draft::Pattern(d), .. }) if Repeat::of(&d.p) == c);
        (matches!(&a.pm, Some(Pm { draft: Draft::Mate(_), .. })), pattern(Repeat::Linear), pattern(Repeat::Circular), pattern(Repeat::Mirror), a.explode_open)
    });
    egui::Panel::top("asm_cmdmgr").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 }).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        if cad.asm.as_ref().is_some_and(|a| a.locked()) {
            ui.disable();
        }
        egui::ScrollArea::horizontal().id_salt("asm_cm_scroll").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(68.0);
                if render {
                    crate::photo::ribbon(ui, cad, 30.0);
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
                    ui.separator();
                    if b(ui, Icon::Mate, "Mate", mate, "Positions two components relative to each other.") {
                        if mate { cancel(cad) } else { start_mate(cad, None) }
                    }
                    ui.separator();
                    if b(ui, Icon::LinearPattern, "Linear\nPattern", linear, "Repeats components in a direction.") {
                        if linear { cancel(cad) } else { start_pattern(cad, Repeat::Linear, None) }
                    }
                    if b(ui, Icon::CircularPattern, "Circular\nPattern", circular, "Repeats components about an axis.") {
                        if circular { cancel(cad) } else { start_pattern(cad, Repeat::Circular, None) }
                    }
                    if b(ui, Icon::Mirror, "Mirror\nComponents", mirror, "Repeats components on the other side of a plane.") {
                        if mirror { cancel(cad) } else { start_pattern(cad, Repeat::Mirror, None) }
                    }
                    ui.separator();
                    if b(ui, Icon::Eye, "Show\nHidden", false, "Shows all hidden components.") {
                        show_hidden(cad);
                    }
                    if b(ui, Icon::Explode, "Exploded\nView", exploded, "Moves the components apart to look at them.") {
                        toggle_explode(cad);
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
                if b(ui, Icon::Combine, "Interference\nDetection", cad.eval.clash, "Finds components that overlap.") {
                    cad.eval.clash = !cad.eval.clash;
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
                    if b(ui, Icon::Shell, "Thickness\nAnalysis", cad.eval.colors == Some(Colors::Thickness), "Colors the places that are too thin.") {
                        cad.eval.toggle_colors(Colors::Thickness);
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (name, on) in [("Assembly", !evaluate && !render), ("Evaluate", evaluate && !render), ("Render Tools", render)] {
                let text = egui::RichText::new(name).size(12.5).color(if on { ACCENT } else { Color32::from_rgb(60, 60, 60) });
                let r = ui.add(egui::Button::new(text).fill(if on { Color32::WHITE } else { PANEL }).stroke(if on { Stroke::new(1.0, LINE) } else { Stroke::NONE }).corner_radius(0).min_size(vec2(78.0, 22.0)));
                if r.clicked() {
                    if let Some(a) = &mut cad.asm {
                        a.evaluate = name == "Evaluate";
                        a.render_tools = name == "Render Tools";
                    }
                }
            }
        });
    });
}

/// FeatureManager tree, or the PropertyManager of the open command.
pub fn panel(ui: &mut egui::Ui, cad: &mut Cad) {
    egui::Panel::left("asm_panel").resizable(true).default_size(280.0).min_size(210.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        if cad.asm.as_ref().is_some_and(|a| a.locked()) {
            ui.disable();
        }
        let open = cad.asm.as_ref().is_some_and(|a| a.busy());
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
        egui::ScrollArea::vertical().id_salt(if display { "asm_display_scroll" } else { "asm_scroll" }).auto_shrink([false, false]).show(ui, |ui| {
            if display {
                crate::looks_ui::panel(ui, cad);
                return;
            }
            if open {
                property_manager(ui, cad);
                ui.add_space(8.0);
                ui.separator();
            }
            // Planes and origins are picked in the tree, so it stays.
            ui.spacing_mut().item_spacing.y = 1.0;
            tree(ui, cad);
        });
    });
}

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
}

fn tree(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut asm) = cad.asm.take() else { return };
    // F2 on a virtual component names its part.
    if asm.renaming.is_none() && ui.input(|i| i.key_pressed(egui::Key::F2)) && let [Sel::Comp(c)] = cad.selection[..] && super::is_virtual(&asm, c) {
        asm.renaming = asm.a.comp(c).and_then(|x| asm.a.slot(x.part)).map(|s| (c, s.doc.name.clone()));
    }
    let renaming = asm.renaming.clone();
    let mut renamed: Option<Option<(u32, String)>> = None;
    let mut todo: Option<Row> = None;
    let mut hover: Option<Sel> = None;
    let row = |ui: &mut egui::Ui, icon: Icon, text: &str, indent: f32, sel: Sel, dim: bool, bad: bool, hover: &mut Option<Sel>| {
        let r = tree_row(ui, icon, text, indent, cad.is_selected(sel), cad.hover == Some(sel), dim, bad);
        if r.hovered() {
            *hover = Some(sel);
        }
        r
    };
    tree_row(ui, Icon::Assembly, &asm.a.name, 0.0, false, false, false, !asm.errors.is_empty());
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
    for c in &asm.a.comps {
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
        let sub = asm.a.source(c.part).is_some_and(|(s, _)| s.sub.is_some());
        let name = format!("{mark}{}{}", asm.a.comp_name(c.id), if virt { " ^" } else { "" });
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
        let r = tree_row(ui, if sub { Icon::Assembly } else { Icon::Part }, &name, 22.0, cad.is_selected(sel), cad.hover == Some(sel) || held, c.hidden || c.suppressed, broken);
        let open = asm.open_rows.contains(&c.id);
        let tip = egui::Rect::from_center_size(pos2(r.rect.left() + 18.0, r.rect.center().y), vec2(16.0, 20.0));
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
            if crate::ui::can_comment() && ui.button("Add Comment for AI...").clicked() {
                comment = true;
                ui.close();
            }
            chosen = comp_menu(ui, c, sub, virt);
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
            if ui.button("Edit Feature").clicked() {
                todo = Some(Row::EditPattern(p.id));
                ui.close();
            }
            if ui.button("Delete...").clicked() {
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
        let s = Sel::Mate(m.id);
        let val = |v: f64| if m.kind == MateKind::Angle { format!("{}°", crate::units::now().angle(v)) } else { crate::scene::fmt_mm(v) };
        let value = match (m.kind.has_value(), m.limit) {
            (false, _) => String::new(),
            (_, Some((a, b))) => format!(" [{}..{}]", val(a), val(b)),
            _ => format!(" = {}", val(m.value)),
        };
        let text = format!("{}{value} ({}, {})", m.name, short(&asm, &m.a), short(&asm, &m.b));
        let e = asm.errors.get(&m.id);
        let mut r = row(ui, Icon::Relations, &text, 34.0, s, m.suppressed, e.is_some(), &mut hover);
        if let Some(e) = e {
            r = r.on_hover_text(e.as_str());
        }
        if r.clicked() {
            todo = Some(Row::Pick(s));
        }
        if r.double_clicked() {
            todo = Some(Row::EditMate(m.id));
        }
        r.context_menu(|ui| {
            if crate::ui::can_comment() && ui.button("Add Comment for AI...").clicked() {
                todo = Some(Row::Comment(s));
                ui.close();
            }
            if ui.button("Edit Feature").clicked() {
                todo = Some(Row::EditMate(m.id));
                ui.close();
            }
            if ui.button(if m.suppressed { "Unsuppress" } else { "Suppress" }).clicked() {
                todo = Some(Row::SuppressMate(m.id));
                ui.close();
            }
            if ui.button("Delete...").clicked() {
                todo = Some(Row::Delete(s));
                ui.close();
            }
        });
    }
    ui.allocate_space(vec2(1.0, 40.0));
    if let Some(r) = renamed {
        asm.renaming = r;
    }
    let busy = asm.busy();
    cad.asm = Some(asm);
    // The tree points at things in the view; leaving it, it stops.
    if hover.is_some() || matches!(cad.hover, Some(Sel::Comp(_) | Sel::CompPlane(..) | Sel::CompOrigin(_) | Sel::Mate(_) | Sel::CompPattern(_) | Sel::Plane(_))) {
        cad.hover = hover;
    }
    let additive = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
    match todo {
        Some(Row::Pick(s)) if busy => {
            with(cad, |asm, cad| pm_pick(asm, cad, s, None));
        }
        Some(Row::Pick(s)) => cad.toggle_select(s, additive),
        Some(Row::Toggle(id)) => {
            if let Some(a) = &mut cad.asm {
                if id == 0 {
                    a.mates_closed = !a.mates_closed;
                } else if !a.open_rows.remove(&id) {
                    a.open_rows.insert(id);
                }
            }
        }
        Some(Row::Comp(c, d)) => act(cad, c, d),
        Some(Row::Comment(s)) => {
            let p = ui.ctx().pointer_latest_pos().unwrap_or_default();
            crate::ui::begin_comment(cad, s, p);
        }
        Some(Row::EditMate(m)) => start_mate(cad, Some(m)),
        Some(Row::EditPattern(p)) => start_pattern(cad, Repeat::Linear, Some(p)),
        Some(Row::SuppressMate(id)) => change(cad, |asm| {
            if let Some(m) = asm.a.mates.iter_mut().find(|m| m.id == id) {
                m.suppressed = !m.suppressed;
            }
        }),
        Some(Row::Delete(s)) => delete(cad, vec![s]),
        Some(Row::Rename(c, text)) => super::rename_part(cad, c, &text),
        None => {}
    }
}

fn repeat_icon(p: &Pattern) -> Icon {
    match Repeat::of(p) {
        Repeat::Linear => Icon::LinearPattern,
        Repeat::Circular => Icon::CircularPattern,
        Repeat::Mirror => Icon::Mirror,
    }
}

fn short(asm: &Asm, r: &MateRef) -> String {
    r.comp.map_or("Assembly".into(), |c| asm.a.comp_name(c))
}

fn comp_menu(ui: &mut egui::Ui, c: &Component, sub: bool, virt: bool) -> Option<Do> {
    let own = c.made_by.is_none();
    let list = [
        (true, "Edit in Place", Do::Edit),
        (true, "Open", Do::Open),
        (own, if c.fixed { "Float" } else { "Fix" }, Do::Fix),
        (true, if c.hidden { "Show" } else { "Hide" }, Do::Hide),
        (true, if c.suppressed { "Unsuppress" } else { "Suppress" }, Do::Suppress),
        (sub, if c.flexible { "Make Subassembly Rigid" } else { "Make Subassembly Flexible" }, Do::Flexible),
        (virt, "Rename Part (F2)", Do::Rename),
        (virt && !platform::WEB, "Save Part (in External File)...", Do::SaveExternal),
        (true, "Copy", Do::Copy),
        (own, "Delete...", Do::Delete),
    ];
    let mut out = None;
    for (shown, text, d) in list {
        if shown && ui.button(text).clicked() {
            out = Some(d);
            ui.close();
        }
    }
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
        Draft::Pattern(d) => match Repeat::of(&d.p) {
            Repeat::Linear => ("Linear Pattern", Icon::LinearPattern),
            Repeat::Circular => ("Circular Pattern", Icon::CircularPattern),
            Repeat::Mirror => ("Mirror Components", Icon::Mirror),
        },
        Draft::Motor(_) => ("Motor", Icon::Motor),
    };
    let (mut ok, mut no) = pm_header(ui, title, icon);
    if let Some(e) = &error {
        ui.label(egui::RichText::new(e.as_str()).color(RED));
    }
    let changed = match &mut pm.draft {
        Draft::Mate(d) => mate_fields(ui, &asm, d, cad),
        Draft::Pattern(d) => pattern_fields(ui, &asm, d, cad),
        Draft::Motor(d) => super::motion_ui::motor_fields(ui, &asm, d, cad),
    };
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

fn mate_fields(ui: &mut egui::Ui, asm: &Asm, d: &mut MateDraft, cad: &mut Cad) -> bool {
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
            if ui.add_enabled(on, egui::Button::selectable(d.kind == k, k.label())).clicked() && d.kind != k {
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
                }
                changed_kind = true;
            }
        }
    };
    group_opt(ui, "Standard Mates", |ui| {
        kinds(ui, d, &MateKind::ALL);
    });
    group_opt(ui, "Advanced and Mechanical Mates", |ui| {
        kinds(ui, d, &MateKind::ADVANCED);
        let hint = match d.kind {
            MateKind::Width => "Select two opposite faces of one component, then two of the other.",
            MateKind::Gear => "Select a round face or edge of each gear. Both need an axis to turn about.",
            MateKind::Cam => "Select a face around the cam first, then the follower: a flat or round face, or a vertex.",
            _ => "",
        };
        if !hint.is_empty() {
            ui.label(egui::RichText::new(hint).weak());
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
            let (unit, range) = if angle { ("°", 0.0..=180.0) } else { ("mm", -1e6..=1e6) };
            if d.limits {
                changed |= num_field(ui, "Minimum", &mut d.limit.0, 0.5, range.clone(), unit);
                changed |= num_field(ui, "Maximum", &mut d.limit.1, 0.5, range, unit);
            } else {
                changed |= num_field(ui, if angle { "Angle" } else { "Distance" }, &mut d.value, 0.5, range, unit);
            }
            changed |= ui.checkbox(&mut d.limits, "Limits").changed();
        }
    });
    group_opt(ui, "Mate Alignment", |ui| {
        ui.horizontal(|ui| {
            changed |= ui.selectable_value(&mut d.align, true, "Aligned").changed();
            changed |= ui.selectable_value(&mut d.align, false, "Anti-Aligned").changed();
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
    }
    let directed = d.p.mirror.is_none();
    if directed {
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
        let l = sel_list(ui, &names, !d.axis_focus, "Select components");
        if l.clicked {
            d.axis_focus = false;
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

/// Over the view: confirmation corner, right-click menu, exploded view.
pub fn overlays(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad) {
    let Some(asm) = &cad.asm else { return };
    let (busy, menu, explode_open) = (asm.busy(), asm.menu, asm.explode_open);
    let empty = asm.a.comps.is_empty();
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
    let Some((at, comp)) = menu else { return };
    let mut todo: Option<Do> = None;
    let mut close = false;
    let c = comp.and_then(|id| cad.asm.as_ref()?.a.comp(id).cloned());
    let r = egui::Area::new("asm_menu".into()).fixed_pos(pos2(at.x, at.y)).order(egui::Order::Foreground).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(140.0);
            let w = &mut ui.visuals_mut().widgets;
            (w.inactive.weak_bg_fill, w.inactive.bg_stroke) = (Color32::TRANSPARENT, Stroke::NONE);
            if crate::ui::can_comment() && ui.button("Add Comment for AI...").clicked() {
                close = true;
                let on = comp.map(Sel::Comp).into_iter().collect();
                cad.ai_comment = Some(crate::state::AiComment { on, point: None, sheet: None, text: String::new(), pick: true, at, fresh: true });
            }
            if let Some(c) = &c {
                ui.label(egui::RichText::new(cad.asm.as_ref().map_or(String::new(), |a| a.a.comp_name(c.id))).weak());
                let sub = cad.asm.as_ref().is_some_and(|a| a.a.slot(c.part).is_some_and(|s| s.sub.is_some()));
                let virt = cad.asm.as_ref().is_some_and(|a| super::is_virtual(a, c.id));
                todo = comp_menu(ui, c, sub, virt);
                ui.separator();
            }
            if ui.button("Mate").clicked() {
                close = true;
                start_mate(cad, None);
            }
            if ui.button("Insert Components...").clicked() {
                close = true;
                insert(cad);
            }
            if ui.button("Show Hidden Components").clicked() {
                close = true;
                show_hidden(cad);
            }
            if ui.button("Zoom to Fit").clicked() {
                close = true;
                cad.view_requests.push(ViewRequest::Fit);
            }
        })
    });
    let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|p| !r.response.rect.contains(p));
    if close || outside || todo.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if let Some(a) = &mut cad.asm {
            a.menu = None;
        }
    }
    if let (Some(d), Some(c)) = (todo, c) {
        act(cad, c.id, d);
    }
}
