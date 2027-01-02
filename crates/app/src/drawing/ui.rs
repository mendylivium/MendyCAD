//! Drawing mode: menus, CommandManager, panels and the sheet itself.

use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke, pos2, vec2};
use mendy_document::drawing::*;
use mendy_document::plot::{Dash, Prim, text_width};
use mendy_document::*;
use mendy_kernel::Kernel;
use mendy_kernel::hlr::Class;

use super::layout::{self, Owner, Source, curve_of, line_of, point_of};
use super::*;
use crate::commands::KernelRes;
use crate::icons::{Icon, icon_button, paint};
use crate::titlebar::{self, TitleBar};
use crate::ui::{group_opt, mm_field, num_field};

const BAR: Color32 = Color32::from_rgb(232, 234, 238);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const LINE: Color32 = Color32::from_rgb(205, 208, 214);
/// Height of capitals, in ems of the UI font.
const CAP: f64 = 0.729;

/// The documents at the bottom, each with its ×: the part and its drawing,
/// and the others that are open.
pub fn document_tabs(ui: &mut egui::Ui, cad: &mut Cad) {
    // A part opened from an assembly: the way back.
    let layout = crate::assembly::layout::active(cad);
    let parent = cad.asm.as_ref().filter(|_| !layout).and_then(|a| a.way_back().map(String::from));
    // The other open documents, before and after the one in front.
    let others: Vec<(String, Icon, u64)> = cad.tabs.iter().map(|t| crate::tabs::title(t)).zip(cad.tabs.iter().map(|t| t.tab_id)).map(|((n, i), id)| (n, i, id)).collect();
    let (front, all) = (cad.tab_id, others.iter().map(|o| o.2).chain([cad.tab_id]).collect::<Vec<u64>>());
    let mut close: Vec<u64> = vec![];
    let at = cad.tab_at.min(others.len());
    let mut names = vec![format!("{}{}", cad.doc.name, if cad.dirty_file { " *" } else { "" })];
    names.extend(cad.drawing.as_ref().map(|dwg| format!("{} - Drawing{}", dwg.d.name, if dwg.dirty { " *" } else { "" })));
    egui::Panel::bottom("doc_tabs").frame(egui::Frame::new().fill(BAR).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            let other = |ui: &mut egui::Ui, k: usize, cad: &mut Cad, close: &mut Vec<u64>| {
                let (name, icon, id) = &others[k];
                let j = if k < at { k } else { k + 1 };
                let (r, shut) = doc_tab(ui, *icon, false, name, true);
                let r = r.on_hover_text("Click to bring it to the front (Ctrl+Tab: the next one)");
                tab_menu(&r, shut, *id, &all, close);
                if r.clicked() && !shut {
                    cad.tab_req = Some(j);
                }
            };
            for k in 0..at {
                other(ui, k, cad, &mut close);
            }
            if let Some(p) = &parent {
                if doc_tab(ui, Icon::Assembly, false, &format!("< {p} - Assembly"), false).0.on_hover_text("Back to the assembly").clicked() {
                    crate::assembly::leave(cad, false);
                    return;
                }
            }
            for (i, name) in names.into_iter().enumerate() {
                let icon = if i == 1 { Icon::Drawing } else if layout || cad.in_assembly() { Icon::Assembly } else { Icon::Part };
                let (r, shut) = doc_tab(ui, icon, cad.in_drawing == (i == 1), &name, true);
                tab_menu(&r, shut, front, &all, &mut close);
                if r.clicked() && !shut {
                    if i == 1 {
                        make(cad);
                    } else {
                        cad.in_drawing = false;
                    }
                }
            }
            for k in at..others.len() {
                other(ui, k, cad, &mut close);
            }
        });
    });
    cad.tab_close.extend(close);
}

/// The × of a tab, a click on it with the middle button, and its right-click menu.
fn tab_menu(r: &egui::Response, shut: bool, id: u64, all: &[u64], close: &mut Vec<u64>) {
    if shut || r.middle_clicked() {
        close.push(id);
    }
    r.context_menu(|ui| {
        if ui.button("Close").clicked() {
            close.push(id);
            ui.close();
        }
        if ui.add_enabled(all.len() > 1, egui::Button::new("Close Others")).clicked() {
            close.extend(all.iter().filter(|o| **o != id));
            ui.close();
        }
        if ui.add_enabled(all.len() > 1, egui::Button::new("Close All")).clicked() {
            close.extend(all);
            ui.close();
        }
    });
}

/// A tab, and whether its × was clicked.
fn doc_tab(ui: &mut egui::Ui, icon: Icon, on: bool, name: &str, closes: bool) -> (egui::Response, bool) {
    let g = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(12.5), Color32::from_rgb(25, 28, 34));
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + if closes { 54.0 } else { 36.0 }, 23.0), Sense::click());
    let cross = egui::Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(16.0, 16.0));
    let over = closes && resp.hover_pos().is_some_and(|p| cross.contains(p));
    if on || resp.hovered() {
        let (fill, line) = if on { (Color32::WHITE, ACCENT) } else { (Color32::from_rgb(222, 232, 244), LINE) };
        ui.painter().rect(r, 3.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    }
    paint(ui.painter(), egui::Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), vec2(18.0, 18.0)), icon, true);
    ui.painter().galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, Color32::BLACK);
    if closes {
        if over {
            ui.painter().rect_filled(cross, 3.0, Color32::from_rgb(214, 86, 78));
        }
        let ink = Stroke::new(1.3, if over { Color32::WHITE } else { Color32::from_rgb(105, 110, 120) });
        let (c, d) = (cross.center(), 3.6);
        ui.painter().line_segment([c + vec2(-d, -d), c + vec2(d, d)], ink);
        ui.painter().line_segment([c + vec2(-d, d), c + vec2(d, -d)], ink);
    }
    let shut = over && resp.clicked();
    (if over { resp.on_hover_text("Close (Ctrl+W: the document in front)") } else { resp }, shut)
}

/// Everything, while a drawing is in front.
pub fn drawing_ui(root: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes, bar: &mut TitleBar, quit: &mut bool) {
    let Some(mut dwg) = cad.drawing.take() else { return };
    // Undone, or another sheet came to the front.
    if dwg.format && dwg.d.sheet().format.is_none() {
        dwg.edit_format(false);
    }
    let before = dwg.d.clone();
    let mut act = Act::None;
    menu_bar(root, &mut dwg, cad, bar, quit, &mut act);
    command_manager(root, &mut dwg, cad);
    status_bar(root, &dwg, cad);
    sheet_tabs(root, &mut dwg);
    cad.drawing = Some(dwg);
    document_tabs(root, cad);
    // Another document came to the front, maybe with a drawing of its own.
    if !cad.in_drawing {
        return;
    }
    // The model is still being built on another thread.
    if cad.lent {
        #[cfg(not(target_arch = "wasm32"))]
        crate::ai::panel(root, cad);
        return;
    }
    let Some(mut dwg) = cad.drawing.take() else { return };
    // Views a few at a time when they take long, with the loading window.
    // (Drawn for an AI that waits for it: there, with Cancel.)
    let waits = cad.loading.as_ref().is_some_and(|l| l.watch.is_some());
    let (done, total) = if waits { (0, 0) } else { dwg.refresh_for(cad, &kernel.0, Some(bevy::platform::time::Instant::now())) };
    if done < total {
        let opening = cad.opening;
        cad.loading = Some(crate::state::Loading { title: format!("Drawing {}", dwg.d.name), done, total, step: format!("View {} of {total}", done + 1), opening, since: cad.loading.as_ref().and_then(|l| l.since).or_else(|| Some(bevy::platform::time::Instant::now())), ..Default::default() });
    } else if cad.loading.as_ref().is_some_and(|l| l.title.starts_with("Drawing ")) {
        cad.loading = None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::ai::panel(root, cad);
    if crate::side::shown(cad, false) {
        side_panel(root, &mut dwg, cad, &kernel.0);
    }
    super::groups::window(root.ctx(), &mut dwg, cad, &kernel.0);
    super::split::window(root.ctx(), &mut dwg, cad, &kernel.0);
    super::palette::panel(root, &mut dwg, cad);
    crate::side::handle(&root.ctx().clone(), root.available_rect_before_wrap(), cad);
    canvas(root, &mut dwg, cad, &kernel.0);
    keyboard(root.ctx(), &mut dwg, &mut act);
    if dwg.format && !super::format::allowed(dwg.tool) {
        dwg.set_tool(Tool::Select);
    }
    match act {
        Act::Pdf => export(&mut dwg, cad, &kernel.0, Output::Pdf),
        Act::Print => export(&mut dwg, cad, &kernel.0, Output::Print),
        Act::Dxf => export(&mut dwg, cad, &kernel.0, Output::Dxf),
        Act::SaveFormat => save_format(&dwg, cad),
        Act::Undo | Act::Redo => {}
        _ => {}
    }
    // What changed becomes one step to undo, once the mouse and the keyboard rest.
    if dwg.d != before {
        dwg.d.sheet_mut().settle();
        dwg.dirty = true;
        if dwg.pending.is_none() {
            dwg.pending = Some(before);
        }
    }
    let busy = root.ctx().input(|i| i.pointer.any_down()) || root.ctx().memory(|m| m.focused().is_some());
    if !busy || matches!(act, Act::Undo | Act::Redo) {
        if let Some(d) = dwg.pending.take() {
            dwg.undo.push(d);
            dwg.redo.clear();
            if dwg.undo.len() > 200 {
                dwg.undo.remove(0);
            }
        }
    }
    match act {
        Act::Undo => dwg.step(true),
        Act::Redo => dwg.step(false),
        _ => {}
    }
    cad.drawing = Some(dwg);
    match act {
        Act::New => commands::new_doc(cad),
        Act::Open => commands::open_doc(cad),
        Act::Close => commands::close_doc(cad),
        Act::Save => save(cad, false),
        Act::SaveAs => save(cad, true),
        Act::Download => platform::download_copy(cad),
        Act::LoadFormat => platform::open(platform::Pick::Format),
        _ => {}
    }
}

/// Commands that need the whole program.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    None,
    New,
    Open,
    Close,
    Save,
    SaveAs,
    /// In the browser: the drawing as a file.
    Download,
    Pdf,
    Print,
    Dxf,
    SaveFormat,
    LoadFormat,
    Undo,
    Redo,
}

const TOOLS: &[(Tab, &str, Tool, &str)] = &[
    (Tab::Drawing, "Projected\nView", Tool::Projected, "Unfolds a view from another: click the view, then beside it."),
    (Tab::Drawing, "Auxiliary\nView", Tool::Auxiliary, "A view square to a slanted edge: click the edge, then a place."),
    (Tab::Drawing, "Section\nView", Tool::Section, "Click the two ends of the cutting line, then the place of the view."),
    (Tab::Drawing, "Jogged\nSection", Tool::Jogged, "Click the corners of the cutting line, the last one twice, then the place of the view."),
    (Tab::Drawing, "Half\nSection", Tool::Half, "Click where the cut begins and where it turns out, then the place of the view."),
    (Tab::Drawing, "Detail\nView", Tool::Detail, "Click the center and the rim of a circle, then the place of the view."),
    (Tab::Drawing, "Broken-out\nSection", Tool::Cutout, "Click the center and the rim of the window to cut open."),
    (Tab::Drawing, "Vertical\nBreak", Tool::Break(true), "Click where the break begins and where it ends."),
    (Tab::Drawing, "Horizontal\nBreak", Tool::Break(false), "Click where the break begins and where it ends."),
    (Tab::Drawing, "Crop\nView", Tool::Crop, "Click the center and the rim of the part to keep."),
    (Tab::Annotation, "Smart\nDimension", Tool::Dim, "Click one or two edges or corners, then the place of the dimension."),
    (Tab::Annotation, "Baseline\nDimension", Tool::Baseline, "Click the base, a second place and where the dimension goes; then more places."),
    (Tab::Annotation, "Chain\nDimension", Tool::Chain, "Click two places and where the dimension goes; then more places."),
    (Tab::Annotation, "Ordinate\nDimension", Tool::Ordinate, "Click the zero, then above or beside it; then more places."),
    (Tab::Annotation, "Note", Tool::Note, "Click an edge to point at, or an empty place, then the place of the text."),
    (Tab::Annotation, "Balloon", Tool::Balloon, "Click an edge, then a place."),
    (Tab::Annotation, "Hole\nCallout", Tool::Callout, "Click the edge of a hole, then a place."),
    (Tab::Annotation, "Center\nMark", Tool::CenterMark, "Click circles and arcs."),
    (Tab::Annotation, "Centerline", Tool::Centerline, "Click two lines."),
    (Tab::Annotation, "Surface\nFinish", Tool::Finish, "Click an edge."),
    (Tab::Annotation, "Weld\nSymbol", Tool::Weld, "Click an edge, then a place."),
    (Tab::Annotation, "Geometric\nTolerance", Tool::Gtol, "Click an edge, then a place."),
    (Tab::Annotation, "Datum\nFeature", Tool::Datum, "Click an edge, then a place."),
    (Tab::Sketch, "Line", Tool::Line, "Click points. Click the last one twice, or right-click, to end."),
    (Tab::Sketch, "Rectangle", Tool::Rectangle, "Click two corners."),
    (Tab::Sketch, "Circle", Tool::Circle, "Click the center, then the rim."),
];

fn hint(dwg: &Dwg) -> &'static str {
    match dwg.tool {
        Tool::Select if dwg.format => "Drag lines, their ends, and texts. Double-click a text to edit it. A drag over an empty place chooses what lies in it.",
        Tool::Note if dwg.format => "Click the place of the text.",
        Tool::Select => "Drag views and annotations. Middle-drag pans, the wheel zooms, F fits.",
        Tool::View(..) => "Click where to place the view.",
        Tool::Holes => "Click the corner or edge to measure from, then the place of the table.",
        t => TOOLS.iter().find(|x| x.2 == t).map_or("", |x| x.3),
    }
}

// ---------------------------------------------------------------------
// Bars
// ---------------------------------------------------------------------

fn menu_bar(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, bar: &mut TitleBar, quit: &mut bool, act: &mut Act) {
    egui::Panel::top("dwg_menubar").frame(egui::Frame::new().fill(BAR).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            crate::home::brand(ui, bar);
            ui.separator();
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                let mut item = |ui: &mut egui::Ui, text: &str, a: Act| {
                    if crate::icons::menu_item(ui, text).clicked() {
                        *act = a;
                        ui.close();
                    }
                };
                ui.menu_button("File", |ui| {
                    item(ui, "New...                Ctrl+N", Act::New);
                    item(ui, "Open...               Ctrl+O", Act::Open);
                    crate::home::recent_menu(ui, &mut cad.open_next);
                    item(ui, "Close                  Ctrl+W", Act::Close);
                    item(ui, "Save                    Ctrl+S", Act::Save);
                    item(ui, "Save As...", Act::SaveAs);
                    if platform::WEB {
                        item(ui, "Download a Copy", Act::Download);
                    }
                    ui.separator();
                    item(ui, "Save as PDF...", Act::Pdf);
                    item(ui, "Save as DXF (this sheet)...", Act::Dxf);
                    item(ui, "Print...              Ctrl+P", Act::Print);
                    ui.separator();
                    item(ui, "Save Sheet Format...", Act::SaveFormat);
                    item(ui, "Load Sheet Format...", Act::LoadFormat);
                    if !platform::WEB && crate::icons::menu_item(ui, "Exit").clicked() {
                        *quit = true;
                    }
                });
                ui.menu_button("Edit", |ui| {
                    item(ui, "Undo   Ctrl+Z", Act::Undo);
                    item(ui, "Redo   Ctrl+Y", Act::Redo);
                    if crate::icons::menu_item(ui, "Rebuild   Ctrl+B").clicked() {
                        cad.needs_rebuild = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Delete    Del").clicked() {
                        delete(dwg);
                        ui.close();
                    }
                    ui.separator();
                    if crate::icons::menu_item(ui, if dwg.format { "Sheet" } else { "Sheet Format" }).clicked() {
                        let on = !dwg.format;
                        dwg.edit_format(on);
                        ui.close();
                    }
                });
                ui.menu_button("View", |ui| {
                    crate::side::menu_row(ui, cad);
                    if crate::icons::menu_item(ui, "Zoom to Fit    F").clicked() {
                        dwg.fit = true;
                        ui.close();
                    }
                    if crate::icons::menu_row(ui, Some(if cad.in_assembly() { Icon::Assembly } else { Icon::Part }), true, if cad.in_assembly() { "Assembly" } else { "Part" }).clicked() {
                        cad.in_drawing = false;
                        ui.close();
                    }
                });
                ui.add_enabled_ui(!dwg.format, |ui| ui.menu_button("Insert", |ui| {
                    if crate::icons::menu_item(ui, "Standard 3 View").clicked() {
                        standard_views(dwg, cad, false);
                        ui.close();
                    }
                    ui.menu_button("       Model View", |ui| model_views(ui, dwg));
                    for (tab, text) in [(Tab::Drawing, "Drawing View"), (Tab::Annotation, "Annotations"), (Tab::Sketch, "Sketch")] {
                        ui.menu_button(format!("       {text}"), |ui| {
                            for t in TOOLS.iter().filter(|t| t.0 == tab) {
                                if crate::icons::menu_row_with(ui, true, &t.1.replace('\n', " "), |p, r| tool_picture(p, r, Some(t.2))).clicked() {
                                    dwg.set_tool(t.2);
                                    ui.close();
                                }
                            }
                        });
                    }
                    if crate::icons::menu_item(ui, "Model Items").clicked() {
                        add_model_items(dwg, cad);
                        ui.close();
                    }
                    ui.menu_button("       Tables", |ui| {
                        if crate::icons::menu_item(ui, "Hole Table").clicked() {
                            dwg.set_tool(Tool::Holes);
                            ui.close();
                        }
                        if !cad.out.members.is_empty() && crate::icons::menu_item(ui, "Weldment Cut List").clicked() {
                            add_cut_list(dwg);
                            ui.close();
                        }
                        if crate::icons::menu_item(ui, "Revision Table").clicked() {
                            add_revisions(dwg);
                            ui.close();
                        }
                        let asm = crate::drawing::live_asm(cad).is_some();
                        if crate::icons::menu_item(ui, if asm { "Bill of Materials" } else { "Bill of Bodies" }).clicked() {
                            balloon_button(dwg, cad, true);
                            ui.close();
                        }
                    });
                    if crate::icons::menu_item(ui, "Sheet").clicked() {
                        add_sheet(dwg);
                        ui.close();
                    }
                }));
                ui.menu_button("Tools", |ui| {
                    crate::lang::menu(ui);
                    if crate::icons::menu_item(ui, "Customize...").clicked() {
                        crate::shortcuts::open(cad);
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    if crate::icons::menu_item(ui, "Keyboard Shortcuts...").clicked() {
                        cad.shortcuts = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "About Mendy CAD...").clicked() {
                        cad.about = true;
                        ui.close();
                    }
                });
            });
            ui.separator();
            for (i, tip, a) in [(Icon::New, "New (Ctrl+N)", Act::New), (Icon::Open, "Open (Ctrl+O)", Act::Open), (Icon::Save, "Save (Ctrl+S)", Act::Save)] {
                if icon_button(ui, i, 18.0, None, false, true, tip).clicked() {
                    *act = a;
                }
            }
            if icon_button(ui, Icon::Undo, 18.0, None, false, !dwg.undo.is_empty(), "Undo (Ctrl+Z)").clicked() {
                *act = Act::Undo;
            }
            if icon_button(ui, Icon::Redo, 18.0, None, false, !dwg.redo.is_empty(), "Redo (Ctrl+Y)").clicked() {
                *act = Act::Redo;
            }
            #[cfg(not(target_arch = "wasm32"))]
            crate::ai::toggle(ui, cad);
            let title = format!("{} - {}{}", dwg.d.name, dwg.d.sheet().name, if dwg.dirty { " *" } else { "" });
            titlebar::controls(ui, bar, cad, &title);
        });
    });
}

fn model_views(ui: &mut egui::Ui, dwg: &mut Dwg) {
    for (name, r, u) in super::palette::views() {
        if crate::icons::menu_row(ui, Some(Icon::ViewCube), true, name).clicked() {
            dwg.set_tool(Tool::View(r, u));
            dwg.view_model = dwg.palette.model;
            ui.close();
        }
    }
}

fn command_manager(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad) {
    egui::Panel::top("dwg_cmdmgr").frame(egui::Frame::new().fill(Color32::from_rgb(240, 241, 243)).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 }).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt("dwg_cm").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(68.0);
                if dwg.format {
                    super::format::buttons(ui, dwg);
                    return;
                }
                match dwg.tab {
                    Tab::Drawing => {
                        if picture_button(ui, "Standard\n3 View", None, false, "Front, top and right views of the part.") {
                            standard_views(dwg, cad, false);
                        }
                        let r = picture_response(ui, "Model\nView", Some(Tool::View(DVec3::X, DVec3::Y)), matches!(dwg.tool, Tool::View(..)), "A view of the part from any side.");
                        egui::Popup::menu(&r).show(|ui| model_views(ui, dwg));
                        if picture_button(ui, "View\nPalette", Some(Tool::View(DVec3::X, DVec3::Y)), dwg.palette.open, "The Task Pane's View Palette: the model's views as pictures, to drag onto the sheet.") {
                            dwg.palette.open = !dwg.palette.open;
                        }
                    }
                    Tab::Annotation => {
                        if picture_button(ui, "Model\nItems", Some(Tool::Holes), false, "The dimensions of the part, where the views can show them. Changing them changes the part.") {
                            add_model_items(dwg, cad);
                        }
                    }
                    Tab::Sketch => {
                        egui::ComboBox::from_id_salt("sketch_style").selected_text(dwg.style.label()).show_ui(ui, |ui| {
                            for s in LineStyle::ALL {
                                ui.selectable_value(&mut dwg.style, s, s.label());
                            }
                        });
                    }
                }
                ui.separator();
                let shown = dwg.tab;
                for t in TOOLS.iter().filter(|t| t.0 == shown) {
                    if picture_button(ui, t.1, Some(t.2), dwg.tool == t.2, t.3) {
                        let again = dwg.tool == t.2;
                        dwg.set_tool(if again { Tool::Select } else { t.2 });
                    }
                }
                if dwg.tab == Tab::Annotation {
                    ui.separator();
                    if picture_button(ui, "Hole\nTable", Some(Tool::Holes), dwg.tool == Tool::Holes, "Lists the holes of a view with their places.") {
                        dwg.set_tool(Tool::Holes);
                    }
                    if picture_button(ui, "Revision\nTable", None, false, "Lists the revisions of the drawing.") {
                        add_revisions(dwg);
                    }
                    let asm = crate::drawing::live_asm(cad).is_some();
                    let (label, tip) = if asm { ("Bill of\nMaterials", "Lists the parts of the assembly: item number, part number, description and quantity; and balloons them in the selected view.") } else { ("Bill of\nBodies", "Lists the bodies of the part, and numbers them in the selected view.") };
                    if picture_button(ui, label, Some(Tool::Holes), false, tip) {
                        balloon_button(dwg, cad, true);
                    }
                    if !cad.out.members.is_empty() && picture_button(ui, "Weldment\nCut List", Some(Tool::Holes), false, "The members of the weldment, grouped by profile and length.") {
                        add_cut_list(dwg);
                    }
                    if asm {
                        let routes = super::groups::names(cad);
                        if !routes.is_empty() && picture_button(ui, "Group\nSheets", Some(Tool::View(isometric().0, isometric().1)), dwg.group_sheets.is_some(), "A sheet for each route or group of the assembly: an isometric view of it alone, the length on each pipe, its fittings numbered, and its own table.") {
                            dwg.group_sheets = Some(super::groups::routes(cad));
                        }
                    }
                    if picture_button(ui, "Auto\nBalloon", Some(Tool::Balloon), false, "Balloons every part in the selected view (or the last one), numbered as in the Bill of Materials.") {
                        balloon_button(dwg, cad, false);
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if dwg.format {
                let _ = tab(ui, "Sheet Format", true);
                return;
            }
            for (t, name) in [(Tab::Drawing, "Drawing"), (Tab::Annotation, "Annotation"), (Tab::Sketch, "Sketch")] {
                if tab(ui, name, dwg.tab == t).clicked() {
                    dwg.tab = t;
                }
            }
        });
    });
}

fn tab(ui: &mut egui::Ui, name: &str, on: bool) -> egui::Response {
    let text = egui::RichText::new(name).size(12.5).color(if on { ACCENT } else { Color32::from_rgb(60, 60, 60) });
    ui.add(egui::Button::new(text).fill(if on { Color32::WHITE } else { Color32::from_rgb(240, 241, 243) }).stroke(if on { Stroke::new(1.0, LINE) } else { Stroke::NONE }).corner_radius(0).min_size(vec2(78.0, 22.0)))
}

pub(super) fn picture_button(ui: &mut egui::Ui, label: &str, t: Option<Tool>, on: bool, tip: &str) -> bool {
    picture_response(ui, label, t, on, tip).clicked()
}

fn picture_response(ui: &mut egui::Ui, label: &str, t: Option<Tool>, on: bool, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(68.0, 66.0), Sense::click());
    if on || resp.hovered() {
        let (fill, line) = if on { (Color32::from_rgb(204, 228, 247), Color32::from_rgb(120, 170, 220)) } else { (Color32::from_rgb(229, 241, 251), Color32::from_rgb(160, 200, 235)) };
        ui.painter().rect(r, 3.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    }
    tool_picture(ui.painter(), egui::Rect::from_center_size(pos2(r.center().x, r.top() + 18.0), vec2(28.0, 28.0)), t);
    let mut job = egui::text::LayoutJob::simple(label.to_string(), FontId::proportional(10.5), Color32::from_rgb(30, 30, 30), 72.0);
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(r.center().x, r.top() + 34.0), galley, Color32::BLACK);
    resp.on_hover_text(tip)
}

fn tool_picture(p: &egui::Painter, r: egui::Rect, t: Option<Tool>) {
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    let ink = Stroke::new(1.3, Color32::from_rgb(40, 44, 52));
    let blue = Stroke::new(1.8, Color32::from_rgb(30, 90, 220));
    let frame = |a: (f32, f32), b: (f32, f32), s: Stroke| {
        p.rect_stroke(egui::Rect::from_min_max(at(a.0, a.1), at(b.0, b.1)), 0.0, s, egui::StrokeKind::Inside);
    };
    let line = |a: (f32, f32), b: (f32, f32), s: Stroke| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    let circle = |c: (f32, f32), k: f32, s: Stroke| {
        p.circle_stroke(at(c.0, c.1), r.width() * k, s);
    };
    let word = |c: (f32, f32), size: f32, text: &str| {
        p.text(at(c.0, c.1), Align2::CENTER_CENTER, text, FontId::proportional(size), Color32::from_rgb(40, 44, 52));
    };
    match t {
        None => {
            frame((0.05, 0.55), (0.45, 0.95), ink);
            frame((0.05, 0.05), (0.45, 0.42), ink);
            frame((0.58, 0.55), (0.95, 0.95), ink);
        }
        Some(Tool::View(..)) => paint(p, r, Icon::ViewCube, true),
        Some(Tool::Projected) => {
            frame((0.05, 0.3), (0.4, 0.75), ink);
            frame((0.6, 0.3), (0.95, 0.75), blue);
        }
        Some(Tool::Auxiliary) => {
            line((0.05, 0.9), (0.55, 0.9), ink);
            line((0.05, 0.9), (0.05, 0.6), ink);
            line((0.05, 0.6), (0.55, 0.9), ink);
            line((0.35, 0.35), (0.8, 0.62), blue);
            line((0.35, 0.35), (0.5, 0.1), blue);
            line((0.8, 0.62), (0.95, 0.37), blue);
            line((0.5, 0.1), (0.95, 0.37), blue);
        }
        Some(Tool::Section) => {
            line((0.5, 0.05), (0.5, 0.95), ink);
            line((0.5, 0.08), (0.75, 0.08), blue);
            line((0.5, 0.92), (0.75, 0.92), blue);
            word((0.28, 0.5), 11.0, "A");
        }
        Some(Tool::Jogged) => {
            line((0.2, 0.05), (0.2, 0.45), blue);
            line((0.2, 0.45), (0.75, 0.45), blue);
            line((0.75, 0.45), (0.75, 0.95), blue);
        }
        Some(Tool::Half) => {
            frame((0.1, 0.15), (0.9, 0.85), ink);
            line((0.1, 0.5), (0.5, 0.5), blue);
            line((0.5, 0.5), (0.5, 0.02), blue);
        }
        Some(Tool::Baseline) => {
            line((0.08, 0.05), (0.08, 0.95), ink);
            line((0.08, 0.35), (0.55, 0.35), blue);
            line((0.08, 0.7), (0.92, 0.7), blue);
        }
        Some(Tool::Chain) => {
            for x in [0.08, 0.5, 0.92] {
                line((x, 0.3), (x, 0.7), ink);
            }
            line((0.08, 0.5), (0.92, 0.5), blue);
        }
        Some(Tool::Ordinate) => {
            for (x, t) in [(0.15, "0"), (0.5, "5"), (0.85, "9")] {
                line((x, 0.4), (x, 0.95), blue);
                word((x, 0.2), 9.0, t);
            }
        }
        Some(Tool::Line) => paint(p, r, Icon::Line, true),
        Some(Tool::Rectangle) => paint(p, r, Icon::Rect, true),
        Some(Tool::Circle) => paint(p, r, Icon::Circle, true),
        Some(Tool::Detail) => {
            circle((0.4, 0.4), 0.3, blue);
            line((0.62, 0.62), (0.95, 0.95), ink);
        }
        Some(Tool::Cutout) => {
            frame((0.05, 0.2), (0.95, 0.8), ink);
            circle((0.6, 0.5), 0.22, blue);
            line((0.5, 0.62), (0.72, 0.4), ink);
        }
        Some(Tool::Break(upright)) => {
            let s = |x: f32, y: f32| if upright { (x, y) } else { (y, x) };
            for x in [0.38, 0.62] {
                line(s(x, 0.1), s(x, 0.4), blue);
                line(s(x, 0.4), s(x + 0.08, 0.5), blue);
                line(s(x + 0.08, 0.5), s(x, 0.6), blue);
                line(s(x, 0.6), s(x, 0.9), blue);
            }
            line(s(0.02, 0.3), s(0.38, 0.3), ink);
            line(s(0.02, 0.7), s(0.38, 0.7), ink);
            line(s(0.62, 0.3), s(0.98, 0.3), ink);
            line(s(0.62, 0.7), s(0.98, 0.7), ink);
        }
        Some(Tool::Crop) => {
            line((0.25, 0.02), (0.25, 0.75), ink);
            line((0.25, 0.75), (0.98, 0.75), ink);
            line((0.02, 0.25), (0.75, 0.25), ink);
            line((0.75, 0.25), (0.75, 0.98), ink);
        }
        Some(Tool::Dim) => paint(p, r, Icon::SmartDim, true),
        Some(Tool::Note) => paint(p, r, Icon::Text, true),
        Some(Tool::Balloon) => {
            circle((0.62, 0.35), 0.3, blue);
            word((0.62, 0.35), 11.0, "1");
            line((0.4, 0.57), (0.05, 0.95), ink);
        }
        Some(Tool::Callout) => {
            circle((0.25, 0.7), 0.2, ink);
            line((0.4, 0.55), (0.6, 0.3), blue);
            word((0.72, 0.2), 10.0, "Ø");
        }
        Some(Tool::CenterMark) => {
            circle((0.5, 0.5), 0.34, ink);
            line((0.05, 0.5), (0.95, 0.5), blue);
            line((0.5, 0.05), (0.5, 0.95), blue);
        }
        Some(Tool::Centerline) => {
            line((0.05, 0.2), (0.95, 0.2), ink);
            line((0.05, 0.8), (0.95, 0.8), ink);
            line((0.02, 0.5), (0.4, 0.5), blue);
            line((0.48, 0.5), (0.56, 0.5), blue);
            line((0.64, 0.5), (0.98, 0.5), blue);
        }
        Some(Tool::Finish) => {
            line((0.15, 0.45), (0.38, 0.9), blue);
            line((0.38, 0.9), (0.85, 0.05), blue);
            line((0.15, 0.45), (0.62, 0.45), blue);
        }
        Some(Tool::Weld) => {
            line((0.05, 0.5), (0.95, 0.5), ink);
            line((0.4, 0.5), (0.4, 0.85), blue);
            line((0.4, 0.85), (0.72, 0.5), blue);
        }
        Some(Tool::Gtol) => {
            frame((0.02, 0.3), (0.98, 0.7), ink);
            line((0.38, 0.3), (0.38, 0.7), ink);
            circle((0.2, 0.5), 0.1, blue);
            word((0.68, 0.5), 9.0, "0.1");
        }
        Some(Tool::Datum) => {
            frame((0.28, 0.1), (0.72, 0.5), ink);
            word((0.5, 0.3), 10.0, "A");
            line((0.5, 0.5), (0.5, 0.75), ink);
            line((0.35, 0.92), (0.65, 0.92), blue);
            line((0.35, 0.92), (0.5, 0.72), blue);
            line((0.65, 0.92), (0.5, 0.72), blue);
        }
        Some(Tool::Holes) => {
            frame((0.05, 0.1), (0.95, 0.9), ink);
            line((0.05, 0.37), (0.95, 0.37), ink);
            line((0.05, 0.63), (0.95, 0.63), ink);
            line((0.4, 0.1), (0.4, 0.9), blue);
        }
        Some(Tool::Select) => {}
    }
}

fn status_bar(ui: &mut egui::Ui, dwg: &Dwg, cad: &Cad) {
    egui::Panel::bottom("dwg_status").frame(egui::Frame::new().fill(BAR).inner_margin(egui::Margin::symmetric(8, 3))).show(ui, |ui| {
        ui.horizontal(|ui| {
            let msg = if cad.status.is_empty() || dwg.tool != Tool::Select { hint(dwg).to_string() } else { cad.status.clone() };
            ui.label(egui::RichText::new(msg).size(12.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = dwg.d.sheet();
                ui.label(egui::RichText::new(format!("{}   {}   Editing {}", scale_text(s.ratio()), s.paper.label(), if dwg.format { "Sheet Format" } else { &s.name })).size(12.0));
            });
        });
    });
}

fn sheet_tabs(ui: &mut egui::Ui, dwg: &mut Dwg) {
    egui::Panel::bottom("dwg_sheets").frame(egui::Frame::new().fill(Color32::from_rgb(240, 241, 243)).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            for i in 0..dwg.d.sheets.len() {
                let r = ui.selectable_label(dwg.d.active == i, dwg.d.sheets[i].name.clone());
                if r.clicked() {
                    dwg.edit_format(false);
                    dwg.d.active = i;
                    dwg.fit = true;
                }
                let mut gone = false;
                r.context_menu(|ui| {
                    if dwg.d.active == i {
                        super::format::menu_item(ui, dwg);
                    }
                    if dwg.d.sheets.len() > 1 && crate::icons::menu_item(ui, "Delete Sheet").clicked() {
                        gone = true;
                        ui.close();
                    }
                });
                if gone {
                    dwg.edit_format(false);
                    dwg.d.sheets.remove(i);
                    dwg.d.active = dwg.d.active.min(dwg.d.sheets.len() - 1);
                    dwg.sel.clear();
                    break;
                }
            }
            if ui.button("+").on_hover_text("Add Sheet").clicked() {
                add_sheet(dwg);
            }
        });
    });
}

fn add_sheet(dwg: &mut Dwg) {
    dwg.edit_format(false);
    let mut s = Sheet::new(&format!("Sheet{}", dwg.d.sheets.len() + 1));
    let old = dwg.d.sheet();
    (s.paper, s.scale, s.third_angle, s.title, s.format) = (old.paper, old.scale, old.third_angle, old.title.clone(), old.format.clone());
    dwg.d.sheets.push(s);
    dwg.d.active = dwg.d.sheets.len() - 1;
    dwg.sel.clear();
    dwg.fit = true;
}

fn add_cut_list(dwg: &mut Dwg) {
    if dwg.d.sheet().items.iter().any(|i| i.kind == Kind::CutList) {
        return;
    }
    let size = dwg.d.sheet().paper.size();
    // At the upper left, as the Bill of Materials, or under it.
    let below = if dwg.d.sheet().items.iter().any(|i| i.kind == Kind::BodyTable) { 60.0 } else { 0.0 };
    add(dwg, None, DVec2::new(14.0, size.y - 14.0 - below), Kind::CutList);
}

fn add_revisions(dwg: &mut Dwg) {
    let id = dwg.d.new_id();
    let size = dwg.d.sheet().paper.size();
    let s = dwg.d.sheet_mut();
    if s.items.iter().any(|i| i.kind == Kind::RevisionTable) {
        return;
    }
    if s.revisions.is_empty() {
        s.revisions.push(Revision { rev: "A".into(), text: "FIRST ISSUE".into(), date: platform::today(), by: String::new() });
    }
    s.items.push(Item { part: None, id, view: None, pos: size - DVec2::new(95.0, 10.0), kind: Kind::RevisionTable });
    dwg.sel = vec![Owner::Item(id)];
}

/// A table of the bodies, and balloons for them in the chosen view (or the
/// last one, which usually is the isometric one). A balloon has a place of
/// its own, off the frame, the tables and the other views, or it is left
/// out: how many were. With `all`, none is put in if not all have a place.
pub(super) fn add_bodies(dwg: &mut Dwg, cad: &mut Cad, with_table: bool, balloons: bool, all: bool) -> usize {
    let sheet = dwg.d.sheet().clone();
    let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
    let list: Vec<(usize, usize)>;
    let chosen = dwg.sel.iter().find_map(|s| if let Owner::View(v) = s { Some(*v) } else { None }).or(sheet.views.last().map(|w| w.id));
    // A view of one group: the parts of that, and not the pipes that have
    // their length written on them.
    let one = chosen.and_then(|id| sheet.view(id)).filter(|w| w.model == 0);
    let labeled = |b: usize| one.is_some_and(|w| w.labels.length) && src.out.labels.get(b).and_then(|l| src.asm?.slot(l.part)).is_some_and(|x| x.doc.run.is_some());
    list = layout::bodies_in(&src, one.and_then(|w| w.only.as_deref())).into_iter().filter(|x| !labeled(x.1)).map(|x| (x.0 - 1, x.1)).collect();
    let table = layout::table_extent(&layout::body_rows(&src), dwg.d.text * 0.85);
    if with_table && !sheet.items.iter().any(|i| i.kind == Kind::BodyTable) {
        let at = table_place(dwg, &sheet, table);
        add(dwg, None, at, Kind::BodyTable);
    }
    if !balloons {
        dwg.sel.clear();
        return 0;
    }
    let mut without = 0;
    // Balloons keep off the table and the title block.
    let mut keep_off = {
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        layout::table_boxes(&src, dwg.d.sheet())
    };
    keep_off.extend(block_box(&sheet));
    keep_off.extend(sheet.format.iter().flatten().filter(|_| sheet.title.shown).filter_map(|i| if let Kind::Picture { size, .. } = &i.kind { Some((i.pos, i.pos + *size)) } else { None }));
    // And off the other views.
    keep_off.extend(sheet.views.iter().filter(|w| Some(w.id) != chosen).filter_map(|w| Some(layout::bounds(&sheet, w, dwg.views.get(&w.id)?))));
    if let Some(w) = chosen.and_then(|id| sheet.view(id)) {
        // And off the view's own name and scale, under it. (A leader may go
        // across that, rather than across another leader.)
        let others = keep_off.len();
        if let Some(shown) = dwg.views.get(&w.id) {
            let (a, b) = layout::bounds(&sheet, w, shown);
            let (mid, th) = ((a.x + b.x) / 2.0, dwg.d.text * 1.2);
            keep_off.push((DVec2::new(mid - 22.0, a.y - th * 3.2 - 2.0), DVec2::new(mid + 22.0, a.y - 1.0)));
        }
        // Auto Balloon: the numbers this view has already keep their balloons.
        // (As they are numbered now; those whose part is gone make room.)
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        let balloon = |i: &Item| match &i.kind {
            Kind::Balloon { text, of, .. } if i.view == Some(w.id) => Some(match of {
                Some(m) => layout::marked(&src, w, m).map(|x| if *text == m.item.to_string() { x.0.to_string() } else { text.clone() }),
                None => Some(text.clone()),
            }),
            _ => None,
        };
        let had: Vec<String> = sheet.items.iter().filter_map(balloon).flatten().collect();
        let gone: Vec<u32> = sheet.items.iter().filter(|i| balloon(i) == Some(None)).map(|i| i.id).collect();
        // What each new one stands for: the drawing's own model only.
        let marks: std::collections::HashMap<(usize, usize), Marked> = list.iter().filter(|_| w.model == 0).map(|(n, b)| ((*n, *b), layout::mark(&src, *b, n + 1))).collect();
        let marks = |n: usize, b: usize| marks.get(&(n, b)).copied();
        dwg.d.sheet_mut().items.retain(|i| !gone.contains(&i.id));
        let k = sheet.scale_of(w);
        let middle = cad.out.bbox.map_or(DVec3::ZERO, |(a, b)| (a + b) / 2.0);
        // Around the view, as Auto Balloon lays them out: each in the
        // direction of what it points at, spread so that none touch.
        // The model's box as the view shows it.
        let (blo, bhi) = cad.out.bbox.unwrap_or((middle - DVec3::splat(50.0), middle + DVec3::splat(50.0)));
        let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        if w.only.is_some() {
            let (size, mid) = super::groups::extent(cad, w.right, w.up, w.only.as_deref());
            (lo, hi) = (mid - size / 2.0, mid + size / 2.0);
        }
        for i in (0..8).filter(|_| w.only.is_none()) {
            let c = DVec3::new(if i & 1 == 0 { blo.x } else { bhi.x }, if i & 2 == 0 { blo.y } else { bhi.y }, if i & 4 == 0 { blo.z } else { bhi.z });
            let q = w.flat(c + (c - middle) * w.explode);
            lo = lo.min(q);
            hi = hi.max(q);
        }
        // Among pipes with labels: near what they point at.
        if one.is_some_and(|w| !w.labels.none()) {
            let paper = sheet.paper.size();
            let free = |s: DVec2| s.x > 16.0 && s.y > 16.0 && s.x < paper.x - 16.0 && s.y < paper.y - 16.0 && keep_off.iter().all(|(a, b)| s.x < a.x - 6.0 || s.x > b.x + 6.0 || s.y < a.y - 6.0 || s.y > b.y + 6.0);
            let list: Vec<(usize, DVec2, Option<Marked>)> = list.iter().filter(|x| !had.contains(&(x.0 + 1).to_string())).map(|(n, b)| (*n, w.flat(cad.out.bodies[*b].center), marks(*n, *b))).collect();
            let targets: Vec<DVec2> = list.iter().map(|x| w.to_sheet(x.1, k)).collect();
            let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
            let spots = super::groups::beside(&src, &sheet, w, dwg.d.text * 0.8, &targets, &free);
            for ((n, q, of), at) in list.into_iter().zip(spots) {
                add(dwg, Some(w.id), w.from_sheet(at, k), Kind::Balloon { text: (n + 1).to_string(), to: Anchor::Free(q), of });
            }
            dwg.sel.clear();
            return 0;
        }
        let centre = (lo + hi) / 2.0;
        // On an oval just outside the view's box, long enough for all.
        let ring = super::oval((hi - lo) * k, list.len()) / k;
        let mut wanted: Vec<(usize, DVec2, f64, Option<Marked>)> = vec![];
        for (n, b) in list {
            if had.contains(&(n + 1).to_string()) {
                continue;
            }
            let c = cad.out.bodies[b].center;
            let q = w.flat(c + (c - middle) * w.explode);
            let d = q - centre;
            let angle = if d.length() > 1e-9 { (d.y / ring.y).atan2(d.x / ring.x) } else { 0.8 + n as f64 };
            wanted.push((n, q, angle, marks(n, b)));
        }
        // In order round the ring, each at least a balloon's width from the last.
        wanted.sort_by(|a, b| a.2.total_cmp(&b.2));
        let step = (11.0 / k / ring.min_element()).min(std::f64::consts::TAU / wanted.len().max(1) as f64);
        let mut angles: Vec<f64> = wanted.iter().map(|x| x.2).collect();
        for _ in 0..2000 {
            let mut moved = false;
            for i in 0..angles.len() {
                let j = (i + 1) % angles.len();
                if angles.len() < 2 {
                    break;
                }
                let gap = (angles[j] - angles[i]).rem_euclid(std::f64::consts::TAU);
                if gap < step {
                    let push = (step - gap) / 2.0;
                    angles[i] -= push;
                    angles[j] += push;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        let paper = sheet.paper.size();
        let inside = |p: DVec2| {
            let s = w.to_sheet(p, k);
            // A balloon is some 8 mm across.
            let clear = keep_off.iter().all(|(a, b)| s.x < a.x - 6.0 || s.x > b.x + 6.0 || s.y < a.y - 6.0 || s.y > b.y + 6.0);
            s.x > 16.0 && s.y > 16.0 && s.x < paper.x - 16.0 && s.y < paper.y - 16.0 && clear
        };
        // Where it lands at an angle: on the ring, or nearer where the sheet ends.
        let land = |angle: f64| {
            let out = DVec2::from_angle(angle) * ring;
            let mut r = 1.0;
            while r > 0.4 && !inside(centre + out * r) {
                r -= 2.0 / k / out.length().max(1e-9);
            }
            centre + out * r
        };
        // Where the view has lines, by squares of 4 mm on the paper: a balloon
        // there would lie on the model.
        let square = |p: DVec2| ((p.x * k / 4.0).floor() as i64, (p.y * k / 4.0).floor() as i64);
        let mut lined: std::collections::HashSet<(i64, i64)> = Default::default();
        for s in dwg.views.get(&w.id).into_iter().flat_map(|v| v.p.pieces.iter()).filter(|x| !x.hidden).flat_map(|x| x.pts.windows(2)) {
            let n = (s[0].distance(s[1]) * k / 2.0).ceil().clamp(1.0, 500.0) as usize;
            lined.extend((0..=n).map(|i| square(s[0].lerp(s[1], i as f64 / n as f64))));
        }
        let off = |p: &DVec2| {
            let (x, y) = square(*p);
            (-1..=1).all(|i| (-1..=1).all(|j| !lined.contains(&(x + i, y + j))))
        };
        // A leader does not go across another view or a table.
        let across = |q: DVec2, p: DVec2, upto: usize| {
            let (a, b) = (w.to_sheet(q, k), w.to_sheet(p, k));
            keep_off[..upto].iter().any(|(lo, hi)| !(a.cmpge(*lo).all() && a.cmple(*hi).all()) && cuts(a, b, *lo, *hi))
        };
        let mut placed: Vec<(usize, DVec2, DVec2, Option<Marked>)> = vec![];
        // (Two circles of 8 mm, and a little.)
        let apart = 9.5 / k;
        for ((n, q, _, of), angle) in wanted.into_iter().zip(angles) {
            // Turned a little either way, further each time, until clear of the others.
            let turn = |i: i32| angle + 0.045 * ((i + 1) / 2) as f64 * if i % 2 == 0 { 1.0 } else { -1.0 };
            let clear = |p: &DVec2| inside(*p) && placed.iter().all(|o| o.2.distance(*p) >= apart) && !across(q, *p, keep_off.len());
            // And further out where the ring is full. Off the model, if at all
            // possible, and not far from what it points at rather than on the ring.
            let out = |f: f64, i: i32| centre + DVec2::from_angle(turn(i)) * ring * f;
            let find = |upto: i32, ok: &dyn Fn(&DVec2) -> bool| (0..upto).map(|i| land(turn(i))).find(|p| ok(p)).or_else(|| [1.25, 1.5, 1.8, 2.2].into_iter().find_map(|f| (0..upto).map(|i| out(f, i)).find(|p| ok(p))));
            let free = |p: &DVec2| clear(p) && off(p);
            let spot = find(20, &free).or_else(|| find(140, &free)).or_else(|| find(140, &clear));
            match spot {
                Some(spot) => placed.push((n, q, spot, of)),
                None => without += 1,
            }
        }
        // Two leaders that cross change their balloons, which makes both
        // shorter: in the end none cross.
        for _ in 0..500 {
            let mut changed = false;
            for i in 0..placed.len() {
                for j in 0..i {
                    let (a, b) = (placed[i], placed[j]);
                    if crossing(a.1, a.2, b.1, b.2) && !across(a.1, b.2, others) && !across(b.1, a.2, others) {
                        (placed[i].2, placed[j].2) = (b.2, a.2);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        if !all || without == 0 {
            for (n, q, spot, of) in placed {
                add(dwg, Some(w.id), spot, Kind::Balloon { text: (n + 1).to_string(), to: Anchor::Free(q), of });
            }
        }
    }
    dwg.sel.clear();
    without
}

/// Do the segments a-b and c-d cross?
fn crossing(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Does the segment a-b go through the box?
fn cuts(a: DVec2, b: DVec2, lo: DVec2, hi: DVec2) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d.abs() < 1e-12 {
            if a[i] < lo[i] || a[i] > hi[i] {
                return false;
            }
        } else {
            let (x, y) = ((lo[i] - a[i]) / d, (hi[i] - a[i]) / d);
            t0 = t0.max(x.min(y));
            t1 = t1.min(x.max(y));
        }
    }
    t0 < t1
}

/// The balloons the user asked for, and a word if the sheet has no room for
/// some of them.
fn balloon_button(dwg: &mut Dwg, cad: &mut Cad, with_table: bool) {
    let without = add_bodies(dwg, cad, with_table, true, false);
    if without > 0 {
        cad.set_status(format!("{without} balloons have no room: use a larger sheet or a larger view."));
    } else if let Some(t) = super::split::too_long(dwg, cad).filter(|_| with_table) {
        cad.set_status(t);
    }
}

/// How large the table of the parts or bodies is, and how many it lists.
pub(super) fn table_size(dwg: &Dwg, cad: &Cad) -> (DVec2, usize) {
    let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
    (layout::table_extent(&layout::body_rows(&src), dwg.d.text * 0.85), layout::bodies(&src).len())
}

/// That table on the sheet in front, its upper left corner here.
pub(super) fn put_table(dwg: &mut Dwg, at: DVec2) {
    add(dwg, None, at, Kind::BodyTable);
}

/// The box of the title block's lines, if it is shown.
pub(super) fn block_box(sheet: &Sheet) -> Option<(DVec2, DVec2)> {
    let lines: Vec<(DVec2, Kind)> = match (&sheet.format, sheet.title.shown) {
        (_, false) => vec![],
        (Some(f), _) => f.iter().map(|i| (i.pos, i.kind.clone())).collect(),
        (None, _) => sheet.standard_format(),
    };
    lines.iter().filter_map(|(pos, k)| if let Kind::Line { pts, .. } = k { Some(pts.iter().map(move |q| *pos + *q)) } else { None }).flatten().fold(None, |b: Option<(DVec2, DVec2)>, q| Some(b.map_or((q, q), |(lo, hi)| (lo.min(q), hi.max(q)))))
}

/// Where a table of this size goes: the upper left corner of the sheet, or
/// another corner, whichever covers no view (the least of them, if all do).
fn table_place(dwg: &Dwg, sheet: &Sheet, size: DVec2) -> DVec2 {
    let paper = sheet.paper.size();
    let m = 14.0;
    // A table on the title block is far worse than on a view.
    let block = block_box(sheet);
    let above = block.map_or(m + 60.0, |b| b.1.y + 4.0);
    // Upper left corners of the table: the corners of the sheet, and over
    // the title block's height at either side.
    let spots = [DVec2::new(m, paper.y - m), DVec2::new(paper.x - m - size.x, paper.y - m), DVec2::new(m, m + size.y), DVec2::new(paper.x - m - size.x, above + size.y), DVec2::new(m, above + size.y)];
    let views: Vec<(DVec2, DVec2)> = sheet
        .views
        .iter()
        .filter_map(|w| {
            let shown = dwg.views.get(&w.id)?;
            let k = sheet.scale_of(w);
            let (a, b) = (w.to_sheet(shown.p.lo, k), w.to_sheet(shown.p.hi, k));
            Some((a.min(b), a.max(b)))
        })
        .collect();
    let overlap = |lo: DVec2, hi: DVec2, a: DVec2, b: DVec2| ((hi.x.min(b.x) - lo.x.max(a.x)).max(0.0)) * ((hi.y.min(b.y) - lo.y.max(a.y)).max(0.0));
    let covered = |at: DVec2| -> f64 {
        let (lo, hi) = (DVec2::new(at.x, at.y - size.y), DVec2::new(at.x + size.x, at.y));
        let on_block = block.map_or(0.0, |(a, b)| overlap(lo, hi, a, b));
        views.iter().map(|(a, b)| overlap(lo, hi, *a, *b)).sum::<f64>() + on_block * 1000.0
    };
    spots.into_iter().min_by(|a, b| covered(*a).total_cmp(&covered(*b)).then(std::cmp::Ordering::Equal)).unwrap_or(spots[0])
}

pub(super) fn add_model_items(dwg: &mut Dwg, cad: &mut Cad) {
    // What is put in one view, the next keeps clear of.
    let mut sheet = dwg.d.sheet().clone();
    let chosen: Vec<u32> = dwg.sel.iter().filter_map(|s| if let Owner::View(v) = s { Some(*v) } else { None }).collect();
    // Given already, by the model (each has dimensions of its own).
    let mut used: std::collections::HashMap<u32, Vec<mendy_document::equation::DimKey>> = std::collections::HashMap::new();
    for i in &sheet.items {
        if let Kind::ModelDim { key, .. } = i.kind {
            let model = i.view.and_then(|v| sheet.view(v)).map_or(0, |w| w.model);
            used.entry(model).or_default().push(key);
        }
    }
    let mut new = vec![];
    let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
    let views: Vec<View> = sheet.views.iter().filter(|w| if chosen.is_empty() { !matches!(w.kind, ViewKind::Detail { .. }) } else { chosen.contains(&w.id) }).cloned().collect();
    // The dimensions of every view first, then the holes' callouts, which
    // keep clear of them.
    for (w, holes) in views.iter().map(|w| (w, false)).chain(views.iter().map(|w| (w, true))) {
        let before = new.len();
        let used = used.entry(w.model).or_default();
        for m in layout::model_items(&src, &sheet, w, holes, used) {
            if !used.contains(&m.key) {
                used.push(m.key);
                // Those it stands for are not given again in another view.
                used.extend(&m.same);
                let kind = match m.hole {
                    Some(to) => Kind::Callout { to, text: String::new() },
                    None => Kind::ModelDim { key: m.key, times: 1 + m.same.len() as u32 },
                };
                new.push((w.id, m.at, kind));
            }
        }
        for (view, pos, kind) in &new[before..] {
            sheet.items.push(Item { part: None, id: 0, view: Some(*view), pos: *pos, kind: kind.clone() });
        }
    }
    cad.set_status(format!("{} dimension(s) added.", new.len()));
    for (view, pos, kind) in new {
        add(dwg, Some(view), pos, kind);
    }
    dwg.sel.clear();
}

pub(super) fn add(dwg: &mut Dwg, view: Option<u32>, pos: DVec2, kind: Kind) {
    let id = dwg.d.new_id();
    let format = dwg.format;
    let s = dwg.d.sheet_mut();
    match &mut s.format {
        Some(f) if format => f.push(Item { part: None, id, view: None, pos, kind }),
        _ => s.items.push(Item { part: None, id, view, pos, kind }),
    }
    dwg.sel = vec![Owner::Item(id)];
}

pub(super) fn delete(dwg: &mut Dwg) {
    for s in std::mem::take(&mut dwg.sel) {
        match s {
            Owner::View(id) => dwg.d.sheet_mut().remove_view(id),
            Owner::Item(id) => {
                let s = dwg.d.sheet_mut();
                s.items.retain(|i| i.id != id);
                if let Some(f) = &mut s.format {
                    f.retain(|i| i.id != id);
                }
            }
            Owner::Sheet => {}
        }
    }
}

fn keyboard(ctx: &egui::Context, dwg: &mut Dwg, act: &mut Act) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    use crate::shortcuts::{Do, hit_ui};
    use egui::Key as K;
    for (d, a) in [(Do::Undo, Act::Undo), (Do::Redo, Act::Redo), (Do::Save, Act::Save), (Do::SaveAs, Act::SaveAs), (Do::Open, Act::Open), (Do::New, Act::New), (Do::Close, Act::Close), (Do::Print, Act::Print)] {
        if hit_ui(ctx, d) {
            *act = a;
        }
    }
    if hit_ui(ctx, Do::ZoomFit) {
        dwg.fit = true;
    }
    ctx.input(|i| {
        if i.modifiers.command {
            return;
        }
        if i.key_pressed(K::Escape) {
            dwg.set_tool(Tool::Select);
            dwg.sel.clear();
        }
        if i.key_pressed(K::Delete) {
            delete(dwg);
        }
    });
}

// ---------------------------------------------------------------------
// Tree and PropertyManager
// ---------------------------------------------------------------------

fn side_panel(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, kernel: &Kernel) {
    let _ = kernel;
    egui::Panel::left("dwg_left").resizable(true).default_size(270.0).min_size(200.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| crate::side::inside(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("dwg_pm").auto_shrink([false, false]).show(ui, |ui| {
            tree(ui, dwg);
            ui.add_space(6.0);
            match dwg.sel.last().copied() {
                Some(Owner::View(id)) => {
                    let names = super::groups::names(cad);
                    let plan = super::live_asm(cad).is_some_and(|a| !mendy_document::plan::of(a).is_empty());
                    view_properties(ui, dwg, id, &names, plan)
                }
                Some(Owner::Item(id)) => item_properties(ui, dwg, cad, id),
                _ if dwg.format => super::format::properties(ui, dwg, cad),
                _ => sheet_properties(ui, dwg),
            }
        });
    }));
}

fn tree(ui: &mut egui::Ui, dwg: &mut Dwg) {
    ui.spacing_mut().item_spacing.y = 1.0;
    let rows: Vec<(Owner, String, usize)> = {
        let s = dwg.d.sheet();
        // Each view under the one it was made from.
        let mut rows = vec![(Owner::Sheet, s.name.clone(), 0)];
        let mut left: Vec<(u32, usize)> = s.views.iter().rev().filter(|v| v.parent.is_none_or(|p| s.view(p).is_none())).map(|v| (v.id, 1)).collect();
        while let Some((id, depth)) = left.pop() {
            if let Some(v) = s.view(id) {
                rows.push((Owner::View(id), v.name.clone(), depth));
            }
            left.extend(s.views.iter().rev().filter(|v| v.parent == Some(id)).map(|v| (v.id, depth + 1)));
        }
        rows
    };
    for (o, name, depth) in rows {
        let on = dwg.sel.contains(&o) || (o == Owner::Sheet && dwg.sel.is_empty());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
        if on || resp.hovered() {
            ui.painter().rect_filled(r, 0.0, if on { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(232, 242, 252) });
        }
        let x = r.left() + 8.0 + 14.0 * depth as f32;
        paint(ui.painter(), egui::Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(16.0, 16.0)), if o == Owner::Sheet { Icon::Drawing } else { Icon::ViewCube }, true);
        ui.painter_at(r).text(pos2(x + 22.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(13.0), Color32::from_rgb(20, 20, 20));
        if resp.clicked() {
            dwg.set_tool(Tool::Select);
            dwg.sel = if o == Owner::Sheet { vec![] } else { vec![o] };
            if dwg.format && o != Owner::Sheet {
                dwg.edit_format(false);
                dwg.sel = vec![o];
            }
        }
        if o == Owner::Sheet {
            resp.context_menu(|ui| super::format::menu_item(ui, dwg));
            super::format::tree_row(ui, dwg);
        }
    }
    ui.spacing_mut().item_spacing.y = 4.0;
}

fn text_row(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(72.0, 20.0), Sense::hover());
        ui.painter_at(r).text(r.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(12.0), Color32::from_rgb(40, 44, 52));
        ui.add(egui::TextEdit::singleline(value).desired_width(ui.available_width() - 8.0));
    });
}

pub(super) fn pick<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, value: &mut T, list: &[(T, String)]) {
    let shown = list.iter().find(|x| x.0 == *value).map_or(String::new(), |x| x.1.clone());
    egui::ComboBox::from_id_salt(id.to_string()).width(ui.available_width() - 8.0).selected_text(shown).show_ui(ui, |ui| {
        for (v, name) in list {
            ui.selectable_value(value, *v, name.as_str());
        }
    });
}

fn scales() -> Vec<((f64, f64), String)> {
    SCALES.iter().map(|s| (*s, format!("{} : {}", s.0, s.1))).collect()
}

fn sheet_properties(ui: &mut egui::Ui, dwg: &mut Dwg) {
    let d = &mut dwg.d;
    group_opt(ui, "Sheet Properties", |ui| {
        let s = d.sheet_mut();
        text_row(ui, "Name", &mut s.name);
        ui.label("Sheet Size");
        let mut paper = s.paper;
        pick(ui, "paper", &mut paper, &Paper::ALL.map(|p| (p, p.label().to_string())));
        if paper != s.paper {
            s.refit(|s| s.paper = paper);
        }
        ui.label("Scale");
        pick(ui, "sheet_scale", &mut s.scale, &scales());
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut s.scale.0).update_while_editing(false).range(0.01..=1000.0).speed(0.1));
            ui.label(":");
            ui.add(egui::DragValue::new(&mut s.scale.1).update_while_editing(false).range(0.01..=1000.0).speed(0.1));
        });
        ui.label("Type of projection");
        ui.radio_value(&mut s.third_angle, false, "First angle");
        ui.radio_value(&mut s.third_angle, true, "Third angle");
        ui.label("Language");
        let was = crate::lang::by_code(&d.language);
        let mut l = was;
        pick(ui, "sheet_language", &mut l, &crate::lang::ALL.iter().enumerate().map(|(i, a)| (i as u8, a.0.to_string())).collect::<Vec<_>>());
        if l != was {
            d.language = if l == 0 { String::new() } else { crate::lang::ALL[l as usize].1.into() };
        }
    });
    group_opt(ui, "Annotations", |ui| {
        mm_field(ui, "Text height", &mut d.text, 0.5);
        let mut n = d.decimals as f64;
        if num_field(ui, "Decimals", &mut n, 0.1, 0.0..=6.0, "") {
            d.decimals = n.round() as u32;
        }
    });
    let mut edit = false;
    group_opt(ui, "Sheet Format", |ui| {
        ui.checkbox(&mut d.sheet_mut().title.shown, "Display sheet format");
        edit = ui.button("Edit Sheet Format").clicked();
    });
    if edit {
        dwg.edit_format(true);
        return;
    }
    let s = dwg.d.sheet_mut();
    title_fields(ui, s);
    revisions(ui, s);
}

/// What the title block says.
pub(super) fn title_fields(ui: &mut egui::Ui, s: &mut Sheet) {
    group_opt(ui, "Title Block", |ui| {
        let t = &mut s.title;
        for (name, value) in [("Company", &mut t.company), ("Title", &mut t.title), ("Dwg No.", &mut t.number), ("Revision", &mut t.revision), ("Drawn", &mut t.drawn), ("Checked", &mut t.checked), ("Approved", &mut t.approved), ("Date", &mut t.date), ("Material", &mut t.material), ("Finish", &mut t.finish)] {
            text_row(ui, name, value);
        }
        ui.label("Notes");
        ui.add(egui::TextEdit::multiline(&mut t.notes).desired_rows(2).desired_width(f32::INFINITY));
        ui.label("Tolerances");
        ui.add(egui::TextEdit::multiline(&mut t.tolerances).desired_rows(2).desired_width(f32::INFINITY));
        ui.label(egui::RichText::new("Empty fields show what the part says.").weak());
    });
}

fn revisions(ui: &mut egui::Ui, s: &mut Sheet) {
    group_opt(ui, "Revisions", |ui| {
        let mut gone = None;
        for (i, r) in s.revisions.iter_mut().enumerate() {
            text_row(ui, "Rev", &mut r.rev);
            text_row(ui, "Description", &mut r.text);
            text_row(ui, "Date", &mut r.date);
            text_row(ui, "By", &mut r.by);
            if ui.small_button("Remove").clicked() {
                gone = Some(i);
            }
            ui.separator();
        }
        if let Some(i) = gone {
            s.revisions.remove(i);
        }
        if ui.button("Add Revision").clicked() {
            let rev = char::from(b'A' + (s.revisions.len() % 26) as u8).to_string();
            s.revisions.push(Revision { rev, text: String::new(), date: platform::today(), by: String::new() });
        }
    });
}

fn view_properties(ui: &mut egui::Ui, dwg: &mut Dwg, id: u32, names: &[String], plan: bool) {
    let ratio = dwg.d.sheet().ratio();
    let Some(w) = dwg.d.sheet_mut().view_mut(id) else { return };
    let mut gone = false;
    group_opt(ui, "View", |ui| {
        text_row(ui, "Name", &mut w.name);
        match &mut w.kind {
            ViewKind::Section { label, dir, .. } => {
                text_row(ui, "Label", label);
                if ui.button("Flip Direction").clicked() {
                    let d = *dir;
                    *dir = -d;
                }
            }
            ViewKind::Detail { label, region } => {
                text_row(ui, "Label", label);
                mm_field(ui, "Radius", &mut region.radius, 0.01);
            }
            _ => {}
        }
    });
    if !names.is_empty() || w.only.is_some() {
        group_opt(ui, "Components", |ui| {
            let mut i = w.only.as_ref().map_or(0, |n| names.iter().position(|x| x == n).map_or(usize::MAX, |i| i + 1));
            let was = i;
            let mut list = vec![(0, "All components".to_string())];
            list.extend(names.iter().enumerate().map(|(i, n)| (i + 1, n.clone())));
            pick(ui, "view_only", &mut i, &list);
            if i != was {
                w.only = i.checked_sub(1).and_then(|i| names.get(i).cloned());
            }
        });
        group_opt(ui, "Pipe Labels", |ui| {
            let l = &mut w.labels;
            for (on, name) in [(&mut l.size, "Size"), (&mut l.length, "Length"), (&mut l.slope, "Slope"), (&mut l.flow, "Flow arrow")] {
                ui.checkbox(on, name);
            }
        });
    }
    if plan || w.plan {
        group_opt(ui, "Plan", |ui| {
            ui.checkbox(&mut w.plan, "Show the plan (DXF)");
        });
    }
    group_opt(ui, "Display Style", |ui| {
        for d in Display::ALL {
            ui.radio_value(&mut w.style, d, d.label());
        }
        ui.separator();
        for t in Tangent::ALL {
            ui.radio_value(&mut w.tangent, t, t.label());
        }
    });
    group_opt(ui, "Scale", |ui| {
        let mut own = w.scale.is_some();
        ui.checkbox(&mut own, "Use custom scale");
        if own {
            let k = w.scale.get_or_insert(ratio);
            let mut s = SCALES.iter().copied().find(|s| (s.0 / s.1 - *k).abs() < 1e-9).unwrap_or((0.0, 0.0));
            let was = s;
            pick(ui, "view_scale", &mut s, &scales());
            if s != was {
                *k = s.0 / s.1;
            }
            ui.add(egui::DragValue::new(k).update_while_editing(false).range(1e-9..=100.0).speed(0.01).max_decimals(6));
        } else {
            w.scale = None;
        }
    });
    group_opt(ui, "Options", |ui| {
        if let Some(c) = &mut w.cutout {
            num_field(ui, "Cut depth", &mut c.depth, 0.5, -1e6..=1e6, "mm");
            mm_field(ui, "Radius", &mut c.region.radius, 0.01);
            if ui.button("Remove Broken-out Section").clicked() {
                w.cutout = None;
            }
        }
        num_field(ui, "Explode", &mut w.explode, 0.1, 0.0..=10.0, "");
        if w.crop.is_some() && ui.button("Remove Crop").clicked() {
            w.crop = None;
        }
        if !w.breaks.is_empty() && ui.button("Un-Break View").clicked() {
            w.breaks.clear();
        }
        if ui.button("Delete View").clicked() {
            gone = true;
        }
    });
    if matches!(w.kind, ViewKind::Section { .. } | ViewKind::Detail { .. }) || w.cutout.is_some() {
        group_opt(ui, "Hatch", |ui| {
            let mut own = w.hatch.is_some();
            ui.checkbox(&mut own, "Not that of the material");
            if own {
                let h = w.hatch.get_or_insert(Hatch::of_material(None));
                pick(ui, "hatch", &mut h.kind, &HatchKind::ALL.map(|x| (x, x.label().to_string())));
                num_field(ui, "Angle", &mut h.angle_deg, 5.0, -180.0..=180.0, "°");
                mm_field(ui, "Spacing", &mut h.gap, 0.3);
            } else {
                w.hatch = None;
            }
        });
    }
    if gone {
        dwg.d.sheet_mut().remove_view(id);
        dwg.sel.clear();
    }
}

fn item_properties(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, id: u32) {
    let decimals = dwg.d.decimals;
    let Some(i) = dwg.d.sheet().item(id).cloned() else { return };
    if dwg.format {
        super::format::item_properties(ui, dwg, cad, i);
        return;
    }
    let measured = layout::measure(dwg.d.sheet(), &dwg.views, &i);
    // The item number of the part a balloon stands for, as it is now.
    let number = if let (Kind::Balloon { of: Some(m), .. }, Some(w)) = (&i.kind, i.view.and_then(|v| dwg.d.sheet().view(v))) {
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        layout::marked(&src, w, m).map(|x| x.0)
    } else {
        None
    };
    if let Kind::ModelDim { key, .. } = i.kind {
        model_dim_properties(ui, dwg, cad, id, key);
        return;
    }
    if i.kind == Kind::RevisionTable {
        revisions(ui, dwg.d.sheet_mut());
    }
    if is_table(&i.kind) {
        super::split::properties(ui, dwg, cad, id);
        if dwg.d.sheet().item(id).is_some() && ui.button("Delete").clicked() {
            delete(dwg);
        }
        return;
    }
    let Some(i) = dwg.d.sheet_mut().item_mut(id) else { return };
    match &mut i.kind {
        Kind::Dim(d) => {
            group_opt(ui, "Dimension", |ui| {
                if let Some((value, symbol, angle)) = measured {
                    ui.label(egui::RichText::new(if angle { format!("{symbol}{}°", layout::fmt(value, 4)) } else { format!("{symbol}{} {}", layout::fmt_len(value, 4), crate::units::sym()) }).strong());
                }
                let kinds = match (&d.kind, &d.b) {
                    (DimKind::Radius | DimKind::Diameter, _) => vec![(DimKind::Radius, "Radius"), (DimKind::Diameter, "Diameter")],
                    (DimKind::Horizontal | DimKind::Vertical | DimKind::Aligned, _) => vec![(DimKind::Horizontal, "Horizontal"), (DimKind::Vertical, "Vertical"), (DimKind::Aligned, "Aligned")],
                    _ => vec![],
                };
                for (k, name) in kinds {
                    ui.radio_value(&mut d.kind, k, name);
                }
                text_row(ui, "Prefix", &mut d.prefix);
                text_row(ui, "Suffix", &mut d.suffix);
                text_row(ui, "Override", &mut d.text);
                let mut own = d.decimals.is_some();
                ui.checkbox(&mut own, "Own precision");
                if own {
                    let mut n = d.decimals.unwrap_or(decimals) as f64;
                    num_field(ui, "Decimals", &mut n, 0.1, 0.0..=6.0, "");
                    d.decimals = Some(n.round() as u32);
                } else {
                    d.decimals = None;
                }
                ui.checkbox(&mut d.reference, "Parentheses (reference)");
                ui.checkbox(&mut d.inspection, "Inspection");
                ui.checkbox(&mut d.flip, "Flip arrows");
            });
            group_opt(ui, "Tolerance", |ui| {
                let (hi, lo) = match d.tol {
                    Tol::Bilateral(a, b) | Tol::Limit(a, b) => (a, b),
                    Tol::Symmetric(a) => (a, -a),
                    _ => (0.1, -0.1),
                };
                let mut k = match d.tol {
                    Tol::None => 0,
                    Tol::Basic => 1,
                    Tol::Bilateral(..) => 2,
                    Tol::Limit(..) => 3,
                    Tol::Symmetric(_) => 4,
                    Tol::Min => 5,
                    Tol::Max => 6,
                };
                let was = k;
                pick(ui, "tol", &mut k, &["None", "Basic", "Bilateral", "Limit", "Symmetric", "MIN", "MAX"].into_iter().enumerate().map(|(n, t)| (n, t.to_string())).collect::<Vec<_>>());
                if k != was {
                    d.tol = [Tol::None, Tol::Basic, Tol::Bilateral(hi, lo), Tol::Limit(hi, lo), Tol::Symmetric(hi), Tol::Min, Tol::Max][k];
                }
                match &mut d.tol {
                    Tol::Bilateral(a, b) | Tol::Limit(a, b) => {
                        num_field(ui, "Upper", a, 0.01, -1e4..=1e4, "");
                        num_field(ui, "Lower", b, 0.01, -1e4..=1e4, "");
                    }
                    Tol::Symmetric(a) => {
                        num_field(ui, "±", a, 0.01, 0.0..=1e4, "");
                    }
                    _ => {}
                }
            });
        }
        Kind::Note { text, size, .. } => group_opt(ui, "Note", |ui| {
            let r = ui.add(egui::TextEdit::multiline(text).desired_rows(4).desired_width(f32::INFINITY));
            if std::mem::take(&mut dwg.focus) {
                r.request_focus();
            }
            num_field(ui, "Height", size, 0.5, 0.0..=100.0, "mm");
            ui.label(egui::RichText::new("0: the height of the document.").weak());
        }),
        Kind::Balloon { text, of, .. } => group_opt(ui, "Balloon", |ui| {
            // The item number as it is now, until something else is typed.
            let own = of.as_ref().filter(|m| *text == m.item.to_string()).and(number);
            let mut t = own.map_or(text.clone(), |n| n.to_string());
            text_row(ui, "Text", &mut t);
            if own.is_none_or(|n| t != n.to_string()) {
                *text = t;
            }
        }),
        Kind::Callout { text, .. } => group_opt(ui, "Hole Callout", |ui| {
            ui.label("Text (empty: worked out from the hole)");
            ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY));
        }),
        Kind::Datum { letter, .. } => group_opt(ui, "Datum Feature", |ui| text_row(ui, "Label", letter)),
        Kind::Gtol { symbol, diameter, value, modifier, datums, .. } => group_opt(ui, "Geometric Tolerance", |ui| {
            pick(ui, "gtol", symbol, &Gtol::ALL.map(|g| (g, g.label().to_string())));
            ui.checkbox(diameter, "Ø");
            text_row(ui, "Tolerance", value);
            pick_text(ui, "gtol_mod", modifier, &["", "M", "L", "P", "F", "T"]);
            for (n, d) in datums.iter_mut().enumerate() {
                text_row(ui, ["Primary", "Secondary", "Tertiary"][n], d);
            }
        }),
        Kind::Finish { kind, value, .. } => group_opt(ui, "Surface Finish", |ui| {
            ui.radio_value(kind, Finish::Basic, "Basic");
            ui.radio_value(kind, Finish::Machined, "Machining Required");
            ui.radio_value(kind, Finish::NotMachined, "Machining Prohibited");
            text_row(ui, "Roughness", value);
        }),
        Kind::Weld { kind, size, length, both, around, field, .. } => group_opt(ui, "Weld Symbol", |ui| {
            pick(ui, "weld", kind, &Weld::ALL.map(|w| (w, w.label().to_string())));
            text_row(ui, "Size", size);
            text_row(ui, "Length", length);
            ui.checkbox(both, "Both sides");
            ui.checkbox(around, "All around");
            ui.checkbox(field, "Field weld");
        }),
        Kind::Line { style, .. } => group_opt(ui, "Line", |ui| {
            for s in LineStyle::ALL {
                ui.radio_value(style, s, s.label());
            }
        }),
        Kind::Projection | Kind::CenterMark { .. } | Kind::Centerline { .. } | Kind::ModelDim { .. } | Kind::HoleTable { .. } | Kind::RevisionTable | Kind::BodyTable | Kind::GroupTable { .. } | Kind::CutList | Kind::Table { .. } | Kind::Picture { .. } => {}
    }
    ui.add_space(4.0);
    if ui.button("Delete").clicked() {
        delete(dwg);
    }
}

fn pick_text(ui: &mut egui::Ui, id: &str, value: &mut String, list: &[&str]) {
    egui::ComboBox::from_id_salt(id.to_string()).selected_text(if value.is_empty() { "No modifier".to_string() } else { format!("({value})") }).show_ui(ui, |ui| {
        for t in list {
            let name = if t.is_empty() { "No modifier".to_string() } else { format!("({t})") };
            if ui.selectable_label(value.as_str() == *t, name).clicked() {
                *value = t.to_string();
            }
        }
    });
}

fn model_dim_properties(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, id: u32, key: mendy_document::equation::DimKey) {
    // Of another model: it is changed where that model lives.
    let sheet = dwg.d.sheet();
    let model = sheet.items.iter().find(|i| i.id == id).and_then(|i| i.view).and_then(|v| sheet.view(v)).map_or(0, |w| w.model);
    if let Some(m) = dwg.models.get(&model).filter(|_| model != 0) {
        match m.doc.dims().into_iter().find(|d| d.key == key) {
            Some(d) => {
                group_opt(ui, "Dimension of the part", |ui| {
                    ui.label(egui::RichText::new(d.name.as_str()).strong());
                    ui.label(if d.length { layout::fmt_len(d.value, 6) } else { layout::fmt(d.value, 4) });
                    ui.label(egui::RichText::new(format!("Of {}: open that part to change it.", m.name)).weak());
                });
            }
            None => {
                ui.label("The part no longer has this dimension.");
            }
        }
        return;
    }
    let Some(d) = cad.doc.dims().into_iter().find(|d| d.key == key) else {
        ui.label("The part no longer has this dimension.");
        return;
    };
    let link = cad.doc.link(key).map(|e| format!("={}", e.trim_start_matches('=')));
    let now = link.unwrap_or_else(|| if d.length { layout::fmt_len(d.value, 6) } else { layout::fmt(d.value, 4) });
    let mut text = match &dwg.typing {
        Some((i, t)) if *i == id => t.clone(),
        _ => now.clone(),
    };
    group_opt(ui, "Dimension of the part", |ui| {
        ui.label(egui::RichText::new(d.name.as_str()).strong());
        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0));
        if r.changed() {
            dwg.typing = Some((id, text.clone()));
        }
        if r.lost_focus() {
            dwg.typing = None;
            if text != now && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                set_dimension(cad, &d, text.trim());
            }
        }
        ui.label(egui::RichText::new("A value, or an equation after =. The part changes with it.").weak());
        if ui.button("Delete").clicked() {
            delete(dwg);
        }
    });
}

/// Gives a dimension of the part a value, or an equation after =. Whether it
/// could; the status bar says why not.
pub fn set_dimension(cad: &mut Cad, d: &mendy_document::equation::DimInfo, text: &str) -> bool {
    let before = cad.doc.clone();
    let known = cad.doc.apply_equations();
    let errors = if text.starts_with('=') {
        cad.doc.set_link(d.key, text);
        cad.doc.apply_equations()
    } else {
        match if d.length { crate::units::parse(text) } else { crate::ui::eval_expr(text) } {
            Some(v) => cad.doc.set_dim(d.key, v),
            None => {
                cad.set_status("Enter a number, or an equation that starts with =.");
                return false;
            }
        }
    };
    if let Some(e) = errors.iter().find(|e| !known.contains(*e)) {
        cad.doc = before;
        cad.set_status(e.clone());
        return false;
    }
    let after = std::mem::replace(&mut cad.doc, before);
    cad.checkpoint();
    cad.doc = after;
    cad.eq_errors = errors;
    cad.needs_rebuild = true;
    cad.set_status("");
    true
}

// ---------------------------------------------------------------------
// The sheet
// ---------------------------------------------------------------------

fn canvas(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, kernel: &Kernel) {
    let area = ui.available_rect_before_wrap();
    let resp = ui.interact(area, egui::Id::new("dwg_canvas"), Sense::click_and_drag());
    let size = dwg.d.sheet().paper.size();
    if dwg.fit && area.is_positive() {
        dwg.fit = false;
        dwg.middle = size / 2.0;
        dwg.zoom = ((area.width() as f64 - 40.0) / size.x).min((area.height() as f64 - 40.0) / size.y).max(0.05);
    }
    let c = area.center();
    let center = DVec2::new(c.x as f64, c.y as f64);
    let mouse = ui.ctx().pointer_latest_pos().filter(|p| area.contains(*p));
    let to_sheet = |p: Pos2, middle: DVec2, zoom: f64| {
        let q = (DVec2::new(p.x as f64, p.y as f64) - center) / zoom;
        middle + DVec2::new(q.x, -q.y)
    };
    if resp.hovered() || resp.dragged() {
        let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta().y as f64, i.zoom_delta() as f64));
        // Like in the part: the wheel away from you zooms out.
        let dir = if cad.reverse_wheel { 1.0 } else { -1.0 };
        let f = if pinch != 1.0 { pinch } else { 1.12f64.powf(wheel * dir / 40.0) };
        if let (Some(p), true) = (mouse, f != 1.0) {
            let at = to_sheet(p, dwg.middle, dwg.zoom);
            dwg.zoom = (dwg.zoom * f).clamp(0.05, 400.0);
            dwg.middle += at - to_sheet(p, dwg.middle, dwg.zoom);
        }
    }
    let at = mouse.map(|p| to_sheet(p, dwg.middle, dwg.zoom));
    // A view dragged from the View Palette: placed where it is let go on
    // the sheet, dropped elsewhere.
    if let Some((r, u)) = dwg.palette.dropping {
        if ui.input(|i| i.pointer.any_released() || !i.pointer.any_down()) {
            dwg.palette.dropping = None;
            match at {
                Some(q) => {
                    dwg.tool = Tool::View(r, u);
                    tool_click(dwg, cad, q);
                }
                None => dwg.set_tool(Tool::Select),
            }
        }
    }
    interact(ui, dwg, cad, kernel, &resp, at);

    let laid = dwg.laid(cad, kernel);
    // The sheet is white paper in either theme, as it prints.
    let p = crate::theme::keep(&ui.painter_at(area), area);
    p.rect_filled(area, 0.0, if crate::theme::dark() { Color32::from_rgb(52, 58, 68) } else { Color32::from_rgb(214, 218, 224) });
    let (zoom, middle) = (dwg.zoom, dwg.middle);
    let px = |q: DVec2| {
        let d = (q - middle) * zoom;
        pos2((center.x + d.x) as f32, (center.y - d.y) as f32)
    };
    let rect = |r: egui::Rect| bevy::math::Rect::new(r.min.x, r.min.y, r.max.x, r.max.y);
    cad.ai.sheet = Some((middle, zoom, bevy::math::Vec2::new(c.x, c.y), rect(area)));
    cad.ai.sheet_views = laid.boxes.iter().filter_map(|(o, a, b)| if let Owner::View(v) = o { Some((*v, rect(egui::Rect::from_two_pos(px(*a), px(*b))))) } else { None }).collect();
    let paper = egui::Rect::from_two_pos(px(DVec2::ZERO), px(size));
    p.rect_filled(paper.translate(vec2(4.0, 4.0)), 0.0, Color32::from_black_alpha(40));
    p.rect_filled(paper, 0.0, Color32::WHITE);
    let reach = 6.0 / dwg.zoom;
    let hover = match (at, dwg.drag) {
        (Some(q), None) if dwg.tool == Tool::Select => hit(&laid, q, reach),
        // Annotations can be moved while more of them are being made.
        (Some(q), None) if idle(dwg) => hit_text(&laid, q, reach),
        _ => None,
    };
    if matches!(hover, Some(Owner::Item(_))) || matches!(dwg.drag, Some(Drag::Move(..))) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
    } else if dwg.tool != Tool::Select && resp.hovered() && !crate::tablet::on() {
        // What the next click makes, beside the pointer.
        if let Some(m) = mouse {
            let (p, r) = crate::cursor::plate(ui.ctx(), m, area);
            tool_picture(&p, r, Some(dwg.tool));
        }
    }
    // Shading goes into meshes: polygons get soft rims, which turn into long
    // spikes on thin triangles.
    let mut mesh = egui::Mesh::default();
    for (owner, prim) in &laid.prims {
        if let Prim::Fill { polys, color } = prim {
            if *color != [0, 0, 0] && *color != [255, 255, 255] {
                for t in polys.iter().filter(|t| t.len() == 3) {
                    let n = mesh.vertices.len() as u32;
                    for q in t {
                        mesh.colored_vertex(px(*q), Color32::from_rgb(color[0], color[1], color[2]));
                    }
                    mesh.add_triangle(n, n + 1, n + 2);
                }
                continue;
            }
        }
        if !mesh.is_empty() {
            p.add(egui::Shape::mesh(std::mem::take(&mut mesh)));
        }
        let light = match owner {
            Owner::Item(_) if dwg.sel.contains(owner) => Some(Color32::from_rgb(0, 120, 255)),
            Owner::Item(_) if hover == Some(*owner) => Some(Color32::from_rgb(255, 128, 0)),
            _ => None,
        };
        draw(&p, prim, &px, zoom, light);
    }
    for (o, a, b) in &laid.boxes {
        if let Owner::View(_) = o {
            let on = dwg.sel.contains(o);
            if on || hover == Some(*o) {
                let r = egui::Rect::from_two_pos(px(*a), px(*b));
                let s = Stroke::new(1.0, if on { Color32::from_rgb(0, 120, 255) } else { Color32::from_rgb(255, 160, 60) });
                for l in egui::Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], s, 5.0, 3.0) {
                    p.add(l);
                }
            }
        }
    }
    if !mesh.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }
    // Not while the mouse is over something that a click would take hold of.
    if hover.is_none() || dwg.tool == Tool::Select {
        preview(&p, dwg, cad, at, &px);
    }
    if dwg.format {
        super::format::marks(&p, dwg, at, &px);
        super::format::corner(ui, dwg, area);
    }
}

/// Has the tool not begun anything yet?
fn idle(dwg: &Dwg) -> bool {
    dwg.picks.is_empty() && dwg.clicks.is_empty() && dwg.on.is_none() && dwg.series.is_none() && !matches!(dwg.tool, Tool::View(..))
}

/// The annotation whose text is under the mouse. Its lines do not count: they
/// may lie over the edges that a tool wants.
fn hit_text(laid: &layout::Laid, q: DVec2, reach: f64) -> Option<Owner> {
    let items: Vec<(Owner, DVec2, DVec2)> = laid.boxes.iter().filter(|b| matches!(b.0, Owner::Item(_))).map(|b| (b.0, b.1 - DVec2::splat(reach * 0.5), b.2 + DVec2::splat(reach * 0.5))).collect();
    hit_box(&items, q)
}

/// The annotation under the mouse: its text, or else its lines.
fn hit_item(laid: &layout::Laid, q: DVec2, reach: f64) -> Option<Owner> {
    if let Some(o) = hit_text(laid, q, reach) {
        return Some(o);
    }
    let near = |pts: &[DVec2]| pts.windows(2).any(|s| { let e = s[1] - s[0]; q.distance(s[0] + e * ((q - s[0]).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0)) < reach * 0.6 });
    laid.prims.iter().find(|(o, prim)| matches!(o, Owner::Item(_)) && matches!(prim, Prim::Line { pts, .. } if near(pts))).map(|x| x.0)
}

fn hit(laid: &layout::Laid, q: DVec2, reach: f64) -> Option<Owner> {
    hit_item(laid, q, reach).or_else(|| hit_box(&laid.boxes, q))
}

/// What is selected already is what one takes hold of, also where something
/// else lies on it: a logo under the name of the company.
fn held(laid: &layout::Laid, sel: &[Owner], q: DVec2) -> Option<Owner> {
    let mine: Vec<(Owner, DVec2, DVec2)> = laid.boxes.iter().filter(|b| matches!(b.0, Owner::Item(_)) && sel.contains(&b.0)).copied().collect();
    hit_box(&mine, q)
}

fn hit_box(boxes: &[(Owner, DVec2, DVec2)], q: DVec2) -> Option<Owner> {
    let inside = |b: &&(Owner, DVec2, DVec2)| q.x >= b.1.x && q.y >= b.1.y && q.x <= b.2.x && q.y <= b.2.y;
    // Annotations lie over views; of views the smallest.
    let small = |b: &&(Owner, DVec2, DVec2)| (b.2 - b.1).x * (b.2 - b.1).y;
    let best = |items: bool| boxes.iter().filter(|b| matches!(b.0, Owner::Item(_)) == items).filter(inside).min_by(|a, b| small(a).total_cmp(&small(b)));
    best(true).or_else(|| best(false)).map(|b| b.0)
}

fn draw(p: &egui::Painter, prim: &Prim, px: &dyn Fn(DVec2) -> Pos2, zoom: f64, light: Option<Color32>) {
    let color = |c: &[u8; 3]| light.unwrap_or(Color32::from_rgb(c[0], c[1], c[2]));
    match prim {
        Prim::Line { pts, width, dash, color: c } => {
            let line: Vec<Pos2> = pts.iter().map(|q| px(*q)).collect();
            let s = Stroke::new((width * zoom).max(if *width > 0.3 { 1.3 } else { 0.8 }) as f32, color(c));
            let pattern: Vec<f32> = dash.pattern().iter().map(|v| (v * zoom) as f32).collect();
            // Too fine to see, and slow to draw.
            if *dash == Dash::Solid || pattern.iter().sum::<f32>() < 3.0 {
                p.extend(runs(line).into_iter().map(|l| egui::Shape::line(l, s)));
            } else {
                let on: Vec<f32> = pattern.iter().step_by(2).copied().collect();
                let off: Vec<f32> = pattern.iter().skip(1).step_by(2).copied().collect();
                p.extend(egui::Shape::dashed_line_with_offset(&line, s, &on, &off, 0.0));
            }
        }
        Prim::Fill { polys, color: c } => {
            for poly in polys {
                let fill = if *c == [255, 255, 255] { Color32::WHITE } else { color(c) };
                // The line closes the hairline gaps between triangles.
                let edge = if *c == [255, 255, 255] || *c == [0, 0, 0] { Stroke::NONE } else { Stroke::new(0.6, fill) };
                let pts: Vec<Pos2> = poly.iter().map(|q| px(*q)).collect();
                p.add(egui::Shape::convex_polygon(pts, fill, edge));
            }
        }
        Prim::Picture { at, size, art } => {
            let r = egui::Rect::from_two_pos(px(*at), px(*at + *size));
            super::pictures::draw(p, r, art);
            if let Some(c) = light {
                p.rect_stroke(r, 0.0, Stroke::new(1.5, c), egui::StrokeKind::Outside);
            }
        }
        Prim::Text { at, height, text, align, color: c, angle } => {
            let size = ((height * zoom / CAP) * 2.0).round() / 2.0;
            if size < 2.0 {
                return;
            }
            let w = text_width(text, *height);
            let galley = p.layout_no_wrap(text.clone(), FontId::new(size.min(200.0) as f32, egui::FontFamily::Name("sheet".into())), color(c));
            let mid = px(*at + DVec2::from_angle(*angle).rotate(DVec2::new(w * (0.5 - align), height / 2.0)));
            if *angle == 0.0 {
                p.galley(mid - galley.size() / 2.0, galley, Color32::BLACK);
            } else {
                // (On the screen y goes down.)
                let turn = -*angle as f32;
                let at = mid - egui::emath::Rot2::from_angle(turn) * (galley.size() / 2.0);
                p.add(egui::epaint::TextShape::new(at, galley, Color32::BLACK).with_angle(turn));
            }
        }
    }
}

/// The edge or corner under the mouse.
fn anchor_at(dwg: &Dwg, q: DVec2, corners: bool) -> Option<(u32, Anchor)> {
    let reach = 7.0 / dwg.zoom;
    let sheet = dwg.d.sheet();
    if dwg.format {
        return None;
    }
    let mut best: Option<(f64, u32, Anchor)> = None;
    for w in &sheet.views {
        let Some(shown) = dwg.views.get(&w.id) else { continue };
        let k = sheet.scale_of(w);
        let (lo, hi) = layout::bounds(sheet, w, shown);
        if q.x < lo.x - reach || q.y < lo.y - reach || q.x > hi.x + reach || q.y > hi.y + reach {
            continue;
        }
        let m = w.from_sheet(q, k);
        let reach = reach / k;
        let hidden = matches!(w.style, Display::HiddenVisible | Display::Wireframe);
        for piece in shown.p.pieces.iter().filter(|x| !x.hidden || hidden) {
            let c = &shown.p.curves[piece.curve];
            if c.class == Class::Tangent && w.tangent == Tangent::Removed {
                continue;
            }
            let d = piece.pts.windows(2).map(|s| { let e = s[1] - s[0]; m.distance(s[0] + e * ((m - s[0]).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0)) }).fold(f64::INFINITY, f64::min);
            if d > reach {
                continue;
            }
            let r = c.edge_ref();
            let mut found = (d + reach * 0.3 + if piece.hidden { reach * 0.1 } else { 0.0 }, Anchor::Edge(r));
            // Ends of closed curves are no corners.
            if corners && r.a.distance(r.b) > 1e-6 {
                for (p, s) in [(r.a, Spot::Start), (r.b, Spot::End)] {
                    let e = w.flat(p).distance(m);
                    if e < reach {
                        found = (e * 0.3, Anchor::Point(r, s));
                    }
                }
            }
            if best.is_none_or(|b| found.0 < b.0) {
                best = Some((found.0, w.id, found.1));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// The view under the mouse.
fn view_at(dwg: &Dwg, q: DVec2) -> Option<u32> {
    if dwg.format {
        return None;
    }
    let s = dwg.d.sheet();
    let boxes: Vec<(Owner, DVec2, DVec2)> = s.views.iter().filter_map(|w| { let (a, b) = layout::bounds(s, w, dwg.views.get(&w.id)?); Some((Owner::View(w.id), a, b)) }).collect();
    match hit_box(&boxes, q) {
        Some(Owner::View(v)) => Some(v),
        _ => None,
    }
}

/// The view at a place, or close by: cutting lines begin outside of it.
fn view_near(dwg: &Dwg, q: DVec2) -> Option<u32> {
    let s = dwg.d.sheet();
    let gap = |w: &View| dwg.views.get(&w.id).map(|v| layout::bounds(s, w, v)).map_or(f64::INFINITY, |(a, b)| q.distance(q.clamp(a, b)));
    view_at(dwg, q).or_else(|| s.views.iter().filter(|w| gap(w) < 15.0).min_by(|a, b| gap(a).total_cmp(&gap(b))).map(|w| w.id))
}

/// The main direction from a view to a place: one of four.
fn side_of(dwg: &Dwg, w: &View, q: DVec2) -> DVec2 {
    let s = dwg.d.sheet();
    let c = dwg.views.get(&w.id).map_or(w.pos, |v| { let (a, b) = layout::bounds(s, w, v); (a + b) / 2.0 });
    let d = q - c;
    if d.x.abs() > d.y.abs() { DVec2::X * d.x.signum() } else { DVec2::Y * d.y.signum() }
}

/// Where to put the origin of a view made on the side `dir` of `w`, so that
/// its middle comes to `q` along that direction.
fn beside(dwg: &Dwg, cad: &Cad, w: &View, k: f64, r: DVec3, u: DVec3, dir: DVec2, q: DVec2) -> DVec2 {
    let (_, c) = extent_of(dwg.bbox(cad, w.model), r, u);
    w.pos + dir * (q - c * k - w.pos).dot(dir)
}

fn interact(ui: &egui::Ui, dwg: &mut Dwg, cad: &mut Cad, kernel: &Kernel, resp: &egui::Response, at: Option<DVec2>) {
    let middle_down = ui.input(|i| i.pointer.middle_down());
    if resp.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin());
        let laid = dwg.laid(cad, kernel);
        // Where the mouse went down, rather than where it is by now.
        let start = match (from, at, ui.ctx().pointer_latest_pos()) {
            (Some(f), Some(a), Some(now)) => Some(a - DVec2::new((now.x - f.x) as f64, -(now.y - f.y) as f64) / dwg.zoom),
            _ => at,
        };
        let reach = 6.0 / dwg.zoom;
        let found = start.filter(|_| !middle_down).and_then(|q| {
            let o = if dwg.tool == Tool::Select { held(&laid, &dwg.sel, q).or_else(|| hit(&laid, q, reach)) } else if idle(dwg) { hit_text(&laid, q, reach) } else { None };
            Some((o?, q))
        });
        // Before another line that ends there is taken.
        let grip = start.filter(|_| dwg.format && dwg.tool == Tool::Select && !middle_down).and_then(|q| super::format::point_at(dwg, q));
        let found = found.filter(|_| grip.is_none());
        dwg.drag = match found {
            Some((o, q)) => {
                if !dwg.sel.contains(&o) {
                    dwg.sel = vec![o];
                }
                let place = match o {
                    Owner::View(id) => dwg.d.sheet().view(id).map(|w| w.pos),
                    Owner::Item(id) => item_place(dwg, id),
                    Owner::Sheet => None,
                };
                place.map(|p| Drag::Move(o, q - p))
            }
            None if dwg.format && dwg.tool == Tool::Select && !middle_down => start.map(Drag::Frame),
            None => Some(Drag::Pan),
        };
        if let Some((id, n)) = grip {
            dwg.drag = Some(Drag::Point(id, n));
        }
    }
    if resp.dragged() {
        match (dwg.drag, at) {
            (Some(Drag::Pan), _) => {
                let d = resp.drag_delta();
                let zoom = dwg.zoom;
                dwg.middle -= DVec2::new(d.x as f64, -d.y as f64) / zoom;
            }
            (Some(Drag::Move(o, hold)), Some(q)) => move_chosen(dwg, o, q - hold),
            (Some(Drag::Point(id, n)), Some(q)) => super::format::move_point(dwg, id, n, q),
            _ => {}
        }
    }
    if resp.drag_stopped() {
        if let (Some(Drag::Frame(a)), Some(b)) = (dwg.drag, at) {
            let laid = dwg.laid(cad, kernel);
            dwg.sel = super::format::inside(&laid, a, b);
        }
        dwg.drag = None;
    }
    if !crate::platform::WEB && dwg.tool == Tool::Select {
        let id = egui::Id::new("dwg_comment_at");
        if let (true, Some(q), Some(p)) = (resp.secondary_clicked(), at, ui.ctx().pointer_latest_pos()) {
            ui.ctx().data_mut(|d| d.insert_temp(id, (q, p)));
            // A table is chosen by it, for its own commands.
            let laid = dwg.laid(cad, kernel);
            if let Some(o @ Owner::Item(t)) = hit(&laid, q, 6.0 / dwg.zoom).filter(|o| !dwg.sel.contains(o)) {
                if dwg.d.sheet().item(t).is_some_and(|i| is_table(&i.kind)) {
                    dwg.sel = vec![o];
                }
            }
        }
        resp.context_menu(|ui| {
            let q = ui.ctx().data(|d| d.get_temp::<(DVec2, Pos2)>(id)).map(|x| x.0);
            super::split::menu(ui, dwg, cad, q);
            super::format::menu_item(ui, dwg);
            if crate::ui::can_comment() && crate::icons::menu_item(ui, "Add Comment for AI...").clicked() {
                if let Some((q, p)) = ui.ctx().data(|d| d.get_temp::<(DVec2, Pos2)>(id)) {
                    comment(dwg, cad, kernel, q, p);
                }
                ui.close();
            }
            if !dwg.sel.is_empty() && crate::icons::menu_item(ui, "Delete").clicked() {
                delete(dwg);
                ui.close();
            }
            // Alignment, as SolidWorks has it for derived views.
            if let [Owner::View(id)] = dwg.sel[..] {
                let s = dwg.d.sheet_mut();
                if let Some(v) = s.view_mut(id).filter(|v| v.parent.is_some() && matches!(v.kind, ViewKind::Projected { .. } | ViewKind::Auxiliary { .. } | ViewKind::Section { .. })) {
                    let (label, free) = if v.free { ("Default Alignment", false) } else { ("Break Alignment", true) };
                    if crate::icons::menu_item(ui, label).clicked() {
                        v.free = free;
                        s.settle();
                        ui.close();
                    }
                }
            }
            ui.separator();
            if !dwg.format {
                if crate::icons::menu_item(ui, "Standard 3 View").clicked() {
                    standard_views(dwg, cad, false);
                    ui.close();
                }
                if crate::icons::menu_item(ui, "Model Items").clicked() {
                    add_model_items(dwg, cad);
                    ui.close();
                }
                for t in TOOLS.iter().filter(|t| matches!(t.2, Tool::Dim | Tool::Note | Tool::Balloon | Tool::CenterMark)) {
                    if crate::icons::menu_row_with(ui, true, &t.1.replace('\n', " "), |p, r| tool_picture(p, r, Some(t.2))).clicked() {
                        dwg.set_tool(t.2);
                        ui.close();
                    }
                }
                ui.separator();
            }
            if crate::icons::menu_item(ui, "Zoom to Fit").clicked() {
                dwg.fit = true;
                ui.close();
            }
        });
    }
    if resp.secondary_clicked() {
        if dwg.tool == Tool::Line && dwg.clicks.len() > 1 {
            finish_line(dwg);
        } else {
            dwg.set_tool(Tool::Select);
        }
    }
    let Some(q) = at.filter(|_| resp.clicked()) else { return };
    cad.set_status("");
    let reach = 6.0 / dwg.zoom;
    if dwg.tool != Tool::Select && idle(dwg) {
        let laid = dwg.laid(cad, kernel);
        if let Some(o) = hit_text(&laid, q, reach) {
            dwg.sel = vec![o];
            return;
        }
    }
    if dwg.tool == Tool::Select {
        let laid = dwg.laid(cad, kernel);
        let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        match hit(&laid, q, reach) {
            Some(o) if additive => {
                if let Some(n) = dwg.sel.iter().position(|x| *x == o) {
                    dwg.sel.remove(n);
                } else {
                    dwg.sel.push(o);
                }
            }
            Some(o) => dwg.sel = vec![o],
            None => dwg.sel.clear(),
        }
        if resp.double_clicked() && matches!(dwg.sel[..], [Owner::Item(id)] if matches!(dwg.d.sheet().item(id), Some(Item { kind: Kind::Note { .. }, .. }))) {
            dwg.focus = true;
        }
        return;
    }
    tool_click(dwg, cad, q);
}

/// A comment for the assistant, on what is at this place of the sheet.
#[cfg_attr(target_arch = "wasm32", allow(unused))]
fn comment(dwg: &mut Dwg, cad: &mut Cad, kernel: &Kernel, q: DVec2, p: Pos2) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let laid = dwg.laid(cad, kernel);
        let what = match hit(&laid, q, 6.0 / dwg.zoom) {
            Some(Owner::View(id)) => dwg.d.sheet().view(id).map(|v| v.name.clone()),
            Some(Owner::Item(id)) => dwg.d.sheet().item(id).map(|i| {
                let k = format!("{:?}", i.kind);
                let k = k.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_string();
                match i.view.and_then(|v| dwg.d.sheet().view(v)) {
                    Some(v) => format!("{k} of {}", v.name),
                    None => k,
                }
            }),
            _ => None,
        };
        let title = format!("{}{}", what.map(|w| format!("{w}, ")).unwrap_or_default(), dwg.d.sheet().name);
        let i = dwg.d.active;
        let mut pages = dwg.pages(cad, kernel);
        if i < pages.len() {
            crate::ai::attach::start_sheet(cad, q, title, pages.swap_remove(i), bevy::prelude::Vec2::new(p.x, p.y));
        }
    }
}

/// Where an annotation lies on the sheet.
fn item_place(dwg: &Dwg, id: u32) -> Option<DVec2> {
    let s = dwg.d.sheet();
    let i = s.item(id)?;
    Some(match i.view.and_then(|v| s.view(v)).filter(|_| !is_table(&i.kind)) {
        Some(w) => w.to_sheet(i.pos, s.scale_of(w)),
        None => i.pos,
    })
}

pub(super) fn is_table(k: &Kind) -> bool {
    matches!(k, Kind::HoleTable { .. } | Kind::RevisionTable | Kind::BodyTable | Kind::GroupTable { .. } | Kind::CutList | Kind::Table { .. })
}

/// Moves something, and the annotations that were chosen with it.
fn move_chosen(dwg: &mut Dwg, o: Owner, p: DVec2) {
    if let Owner::Item(id) = o {
        let Some(was) = item_place(dwg, id) else { return };
        for s in dwg.sel.clone() {
            if let (Owner::Item(x), true) = (s, s != o) {
                if let Some(q) = item_place(dwg, x) {
                    move_to(dwg, s, q + p - was);
                }
            }
        }
    }
    move_to(dwg, o, p);
}

fn move_to(dwg: &mut Dwg, o: Owner, p: DVec2) {
    let s = dwg.d.sheet_mut();
    match o {
        Owner::View(id) => {
            let Some(w) = s.view(id).cloned() else { return };
            let shift = match (&w.kind, w.parent.and_then(|x| s.view(x))) {
                // Derived views stay in line with their parent, unless
                // their alignment is broken.
                (ViewKind::Projected { dir } | ViewKind::Auxiliary { dir } | ViewKind::Section { dir, .. }, Some(_)) if !w.free => *dir * (p - w.pos).dot(*dir),
                _ => p - w.pos,
            };
            let mut family = s.family(id);
            // A detail, or a view out of alignment, goes where it is put,
            // whatever its parent does.
            family.retain(|f| *f == id || s.view(*f).is_some_and(|v| !v.free && !matches!(v.kind, ViewKind::Detail { .. })));
            for f in family {
                if let Some(v) = s.view_mut(f) {
                    v.pos += shift;
                }
            }
        }
        Owner::Item(id) => {
            let Some(i) = s.item(id).cloned() else { return };
            let pos = match i.view.and_then(|v| s.view(v)).filter(|_| !is_table(&i.kind)) {
                Some(w) => w.from_sheet(p, s.scale_of(w)),
                None => p,
            };
            if let Some(i) = s.item_mut(id) {
                i.pos = pos;
            }
        }
        Owner::Sheet => {}
    }
}

pub(super) fn tool_click(dwg: &mut Dwg, cad: &mut Cad, q: DVec2) {
    let sheet = dwg.d.sheet().clone();
    let view = |dwg: &Dwg| dwg.on.and_then(|id| sheet.view(id).cloned());
    match dwg.tool {
        Tool::Select => {}
        Tool::View(r, u) => {
            // Of the model chosen in the View Palette, or the drawing's own.
            let model = dwg.view_model;
            let (_, c) = extent_of(dwg.bbox(cad, model), r, u);
            let mut w = dwg.d.new_view(ViewKind::Model, None, r, u, q - c * sheet.ratio());
            w.model = model;
            dwg.keep_model(model);
            let id = w.id;
            dwg.d.sheet_mut().views.push(w);
            dwg.set_tool(Tool::Select);
            dwg.sel = vec![Owner::View(id)];
        }
        Tool::Projected => match view(dwg) {
            None => {
                dwg.on = view_at(dwg, q);
                if dwg.on.is_none() {
                    cad.set_status("Click a view first.");
                }
            }
            Some(w) => {
                let dir = side_of(dwg, &w, q);
                let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
                let pos = beside(dwg, cad, &w, sheet.scale_of(&w), r, u, dir, q);
                finish_view(dwg, ViewKind::Projected { dir }, w.id, r, u, pos, None);
            }
        },
        Tool::Auxiliary => match view(dwg) {
            None => {
                let found = anchor_at(dwg, q, false).and_then(|(id, a)| {
                    let w = sheet.view(id)?;
                    let l = line_of(w, &dwg.views.get(&id)?.p, &a)?;
                    Some((id, l, sheet.scale_of(w)))
                });
                match found {
                    Some((id, (a, b), k)) => {
                        let Some(w) = sheet.view(id) else { return };
                        dwg.on = Some(id);
                        dwg.clicks = vec![w.to_sheet(a, k), w.to_sheet(b, k)];
                    }
                    None => cad.set_status("Click a straight edge."),
                }
            }
            Some(w) => {
                let n = (dwg.clicks[1] - dwg.clicks[0]).normalize_or(DVec2::X).perp();
                let dir = if (q - dwg.clicks[0]).dot(n) >= 0.0 { n } else { -n };
                let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
                let pos = beside(dwg, cad, &w, sheet.scale_of(&w), r, u, dir, q);
                finish_view(dwg, ViewKind::Auxiliary { dir }, w.id, r, u, pos, None);
            }
        },
        Tool::Section => match (view(dwg), dwg.clicks.len()) {
            (None, _) => {
                dwg.on = view_near(dwg, q);
                match dwg.on {
                    Some(_) => dwg.clicks = vec![snap(dwg, q)],
                    None => cad.set_status("Begin the cutting line on a view."),
                }
            }
            (Some(_), 1) => {
                let end = straight(dwg.clicks[0], snap(dwg, q));
                if end.distance(dwg.clicks[0]) > 1.0 {
                    dwg.clicks.push(end);
                }
            }
            (Some(w), _) => {
                let k = sheet.scale_of(&w);
                let (a, b) = (dwg.clicks[0], dwg.clicks[1]);
                let n = (b - a).normalize_or(DVec2::X).perp();
                let dir = if (q - a).dot(n) >= 0.0 { n } else { -n };
                let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
                let pos = beside(dwg, cad, &w, k, r, u, dir, q);
                let kind = ViewKind::Section { a: w.from_sheet(a, k), b: w.from_sheet(b, k), dir, label: sheet.next_letter(), path: vec![] };
                finish_view(dwg, kind, w.id, r, u, pos, None);
            }
        },
        Tool::Jogged | Tool::Half => {
            let Some(w) = view(dwg) else {
                dwg.on = view_near(dwg, q);
                match dwg.on {
                    Some(_) => dwg.clicks = vec![snap(dwg, q)],
                    None => cad.set_status("Begin the cutting line on a view."),
                }
                return;
            };
            let n = dwg.clicks.len();
            if !dwg.line_done {
                let p = square(dwg.clicks[n - 1], snap(dwg, q));
                if p.distance(dwg.clicks[n - 1]) > 0.5 {
                    // Turns go across and back along, by turns.
                    let turn = n < 2 || (dwg.clicks[n - 1] - dwg.clicks[n - 2]).normalize().dot((p - dwg.clicks[n - 1]).normalize()).abs() < 0.5;
                    if turn {
                        dwg.clicks.push(p);
                    } else {
                        dwg.clicks[n - 1] = p;
                    }
                    dwg.line_done = dwg.tool == Tool::Half;
                } else if n % 2 == 0 {
                    dwg.line_done = true;
                } else {
                    cad.set_status("The line must end along the direction it began in.");
                }
                return;
            }
            let k = sheet.scale_of(&w);
            let (a, b) = (dwg.clicks[0], dwg.clicks[1]);
            let n = (b - a).normalize_or(DVec2::X).perp();
            let dir = if (q - a).dot(n) >= 0.0 { n } else { -n };
            let mut path: Vec<DVec2> = dwg.clicks.iter().map(|c| w.from_sheet(*c, k)).collect();
            if dwg.tool == Tool::Half {
                // Out towards the viewer, to the edge of the model.
                let away = if sheet.third_angle { dir } else { -dir };
                let far = dwg.views.get(&w.id).map_or(100.0, |s| [s.p.lo, s.p.hi].into_iter().map(|c| (c - path[1]).dot(away)).fold(1.0, f64::max));
                let end = path[1] + away * far;
                path.push(end);
            }
            let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
            let pos = beside(dwg, cad, &w, k, r, u, dir, q);
            let kind = ViewKind::Section { a: path[0], b: path[path.len() - 1], dir, label: sheet.next_letter(), path };
            finish_view(dwg, kind, w.id, r, u, pos, None);
        }
        Tool::Baseline | Tool::Chain | Tool::Ordinate => series_click(dwg, cad, q),
        Tool::Line | Tool::Rectangle | Tool::Circle => sketch_click(dwg, q),
        Tool::Detail | Tool::Crop | Tool::Cutout => match (view(dwg), dwg.clicks.len()) {
            (None, _) => {
                dwg.on = view_near(dwg, q);
                match dwg.on {
                    Some(_) => dwg.clicks = vec![q],
                    None => cad.set_status("Click inside a view."),
                }
            }
            (Some(w), n) => {
                let k = sheet.scale_of(&w);
                if n == 1 && q.distance(dwg.clicks[0]) < 0.5 {
                    return;
                }
                let rim = if n == 1 { q } else { dwg.clicks[1] };
                let region = Round { center: w.from_sheet(dwg.clicks[0], k), radius: rim.distance(dwg.clicks[0]) / k };
                match dwg.tool {
                    Tool::Detail if n == 1 => dwg.clicks.push(q),
                    Tool::Detail => {
                        let s = k * 2.0;
                        let pos = q - region.center * s;
                        finish_view(dwg, ViewKind::Detail { region, label: sheet.next_letter() }, w.id, w.right, w.up, pos, Some(s));
                    }
                    t => {
                        // Cut through the middle of the part to begin with.
                        let depth = dwg.bbox(cad, w.model).map_or(0.0, |(a, b)| ((a + b) / 2.0).dot(w.normal()));
                        if let Some(v) = dwg.d.sheet_mut().view_mut(w.id) {
                            if t == Tool::Crop {
                                v.crop = Some(region);
                            } else {
                                v.cutout = Some(Cutout { region, depth });
                            }
                        }
                        dwg.set_tool(Tool::Select);
                        dwg.sel = vec![Owner::View(w.id)];
                    }
                }
            }
        },
        Tool::Break(upright) => match view(dwg) {
            None => {
                dwg.on = view_near(dwg, q);
                match dwg.on {
                    Some(_) => dwg.clicks = vec![q],
                    None => cad.set_status("Click inside a view."),
                }
            }
            Some(w) => {
                let k = sheet.scale_of(&w);
                let (a, b) = (w.from_sheet(dwg.clicks[0], k), w.from_sheet(q, k));
                let (a, b) = if upright { (a.x, b.x) } else { (a.y, b.y) };
                let (from, to) = (a.min(b), a.max(b));
                let clear = w.breaks.iter().all(|x| x.upright != upright || to < x.from || from > x.to);
                if (to - from) * k > BREAK_GAP && clear {
                    if let Some(v) = dwg.d.sheet_mut().view_mut(w.id) {
                        v.breaks.push(Break { upright, from, to });
                    }
                } else {
                    cad.set_status("The break is too short, or reaches another one.");
                }
                dwg.set_tool(Tool::Select);
                dwg.sel = vec![Owner::View(w.id)];
            }
        },
        Tool::Dim => dim_click(dwg, cad, q),
        Tool::CenterMark => match anchor_at(dwg, q, false).filter(|(id, a)| sheet.view(*id).zip(dwg.views.get(id)).is_some_and(|(w, s)| layout::circle_of(w, &s.p, a).is_some())) {
            Some((id, a)) => {
                let pos = sheet.view(id).zip(dwg.views.get(&id)).and_then(|(w, s)| point_of(w, &s.p, &a)).unwrap_or_default();
                add(dwg, Some(id), pos, Kind::CenterMark { at: a });
                dwg.sel.clear();
            }
            None => cad.set_status("Click a circle or an arc."),
        },
        Tool::Centerline => match anchor_at(dwg, q, false).filter(|(id, a)| sheet.view(*id).zip(dwg.views.get(id)).is_some_and(|(w, s)| line_of(w, &s.p, a).is_some())) {
            Some((id, a)) => {
                dwg.picks.retain(|p| p.0 == id && p.1 != a);
                dwg.picks.push((id, a));
                if let [(_, one), (_, two)] = dwg.picks[..] {
                    add(dwg, Some(id), DVec2::ZERO, Kind::Centerline { a: one, b: two });
                    dwg.sel.clear();
                    dwg.picks.clear();
                }
            }
            None => cad.set_status("Click a straight edge."),
        },
        _ => attached_click(dwg, cad, q),
    }
}

/// Annotations: first what they point at, then their place.
fn attached_click(dwg: &mut Dwg, cad: &mut Cad, q: DVec2) {
    let sheet = dwg.d.sheet().clone();
    if dwg.picks.is_empty() {
        match anchor_at(dwg, q, dwg.tool == Tool::Holes) {
            Some(p) => {
                dwg.picks.push(p);
                if dwg.tool != Tool::Finish {
                    return;
                }
            }
            None if dwg.tool == Tool::Note => {
                // A note that points at nothing; on a view it moves with it.
                let view = view_at(dwg, q).and_then(|id| sheet.view(id));
                let pos = view.map_or(q, |w| w.from_sheet(q, sheet.scale_of(w)));
                let id = view.map(|w| w.id);
                dwg.set_tool(Tool::Select);
                add(dwg, id, pos, Kind::Note { text: "NOTE".into(), size: 0.0, to: None, look: Look::default() });
                dwg.focus = true;
                return;
            }
            None => {
                cad.set_status("Click an edge.");
                return;
            }
        }
    }
    let Some((kind, pos)) = attached(dwg, q) else { return };
    let id = dwg.picks[0].0;
    dwg.set_tool(Tool::Select);
    add(dwg, Some(id), pos, kind);
}

/// The annotation of the present tool, with its text at `q`.
fn attached(dwg: &Dwg, q: DVec2) -> Option<(Kind, DVec2)> {
    let sheet = dwg.d.sheet();
    let &(id, to) = dwg.picks.first()?;
    let w = sheet.view(id)?;
    let pos = w.from_sheet(q, sheet.scale_of(w));
    let count = sheet.items.iter().filter(|i| matches!(i.kind, Kind::Balloon { .. })).count();
    Some(match dwg.tool {
        Tool::Note => (Kind::Note { text: "NOTE".into(), size: 0.0, to: Some(to), look: Look::default() }, pos),
        Tool::Balloon => (Kind::Balloon { text: (count + 1).to_string(), to, of: None }, pos),
        Tool::Callout => (Kind::Callout { to, text: String::new() }, pos),
        Tool::Datum => (Kind::Datum { letter: sheet.next_datum(), to }, pos),
        Tool::Gtol => (Kind::Gtol { symbol: Gtol::Position, diameter: false, value: "0.1".into(), modifier: String::new(), datums: ["A".into(), String::new(), String::new()], to: Some(to) }, pos),
        Tool::Finish => (Kind::Finish { kind: Finish::Machined, value: "Ra 3.2".into(), to }, pos),
        Tool::Weld => (Kind::Weld { kind: Weld::Fillet, size: "5".into(), length: String::new(), both: false, around: false, field: false, to }, pos),
        // Tables lie on the sheet itself.
        Tool::Holes => (Kind::HoleTable { origin: to }, q),
        _ => return None,
    })
}

fn finish_view(dwg: &mut Dwg, kind: ViewKind, parent: u32, r: DVec3, u: DVec3, pos: DVec2, scale: Option<f64>) {
    let mut w = dwg.d.new_view(kind, Some(parent), r, u, pos);
    w.scale = scale;
    let id = w.id;
    dwg.d.sheet_mut().views.push(w);
    dwg.set_tool(Tool::Select);
    dwg.sel = vec![Owner::View(id)];
}

/// A corner, center or middle of an edge near the mouse, or the place itself.
fn snap(dwg: &Dwg, q: DVec2) -> DVec2 {
    let sheet = dwg.d.sheet();
    if dwg.format {
        return super::format::snap(dwg, q, None);
    }
    let Some((id, a)) = anchor_at(dwg, q, true) else { return q };
    let (Some(w), Some(s)) = (sheet.view(id), dwg.views.get(&id)) else { return q };
    let p = point_of(w, &s.p, &a).unwrap_or_default();
    w.to_sheet(p, sheet.scale_of(w))
}

/// Nearly level or upright lines become so.
pub(super) fn straight(a: DVec2, b: DVec2) -> DVec2 {
    let d = b - a;
    if d.x.abs() < d.y.abs() * 0.12 {
        DVec2::new(a.x, b.y)
    } else if d.y.abs() < d.x.abs() * 0.12 {
        DVec2::new(b.x, a.y)
    } else {
        b
    }
}

fn dim_click(dwg: &mut Dwg, cad: &mut Cad, q: DVec2) {
    if dwg.picks.len() < 2 {
        if let Some(p) = anchor_at(dwg, q, true).filter(|p| dwg.picks.iter().all(|x| x.0 == p.0 && x.1 != p.1)) {
            dwg.picks.push(p);
            return;
        }
    }
    let Some(&(id, _)) = dwg.picks.first() else {
        cad.set_status("Click an edge or a corner.");
        return;
    };
    match decide(dwg, q) {
        Some((d, pos)) => {
            let tool = dwg.tool;
            add(dwg, Some(id), pos, Kind::Dim(d));
            // Ready for the next one.
            dwg.tool = tool;
            dwg.picks.clear();
        }
        None => {
            cad.set_status("These cannot be dimensioned together.");
            dwg.picks.clear();
        }
    }
}

/// Between two places: beside them, above them, or slanted.
fn way(x: DVec2, y: DVec2, pos: DVec2) -> DimKind {
    let (lo, hi) = (x.min(y), x.max(y));
    if (hi.x - lo.x) < 1e-6 {
        DimKind::Vertical
    } else if (hi.y - lo.y) < 1e-6 {
        DimKind::Horizontal
    } else if pos.x > lo.x && pos.x < hi.x && (pos.y < lo.y || pos.y > hi.y) {
        DimKind::Horizontal
    } else if pos.y > lo.y && pos.y < hi.y && (pos.x < lo.x || pos.x > hi.x) {
        DimKind::Vertical
    } else {
        DimKind::Aligned
    }
}

/// The dimension of a series that a click at `q` would make.
fn next_of_series(dwg: &Dwg, q: DVec2, picked: Option<(u32, Anchor)>) -> Option<(u32, DVec2, Dim, Series)> {
    let sheet = dwg.d.sheet();
    let place = |id: u32, a: &Anchor| point_of(sheet.view(id)?, &dwg.views.get(&id)?.p, a);
    if let Some(s) = dwg.series {
        // Another place.
        let (id, b) = picked.filter(|p| p.0 == s.view && p.1 != s.last && p.1 != s.base)?;
        let k = sheet.scale_of(sheet.view(id)?);
        let (base, last, to) = (place(id, &s.base)?, place(id, &s.last)?, place(id, &b)?);
        let from = if dwg.tool == Tool::Chain { last } else { base };
        let (kind, pos) = match s.kind {
            DimKind::OrdinateX => (s.kind, DVec2::new(to.x, s.pos.y)),
            DimKind::OrdinateY => (s.kind, DVec2::new(s.pos.x, to.y)),
            kind => {
                let u = match kind {
                    DimKind::Horizontal => DVec2::X,
                    DimKind::Vertical => DVec2::Y,
                    _ => (last - base).normalize_or(DVec2::X),
                };
                let n = u.perp();
                let level = (s.pos - from).dot(n);
                // Baseline dimensions lie further and further out.
                let step = if dwg.tool == Tool::Baseline { dwg.d.text * 2.7 / k * level.signum() } else { 0.0 };
                (kind, from + u * ((to - from).dot(u) / 2.0) + n * (level + step))
            }
        };
        let a = if dwg.tool == Tool::Chain { s.last } else { s.base };
        return Some((id, pos, Dim::new(kind, a, Some(b)), Series { last: b, pos, ..s }));
    }
    let &(id, a) = dwg.picks.first()?;
    let w = sheet.view(id)?;
    let pos = w.from_sheet(q, sheet.scale_of(w));
    if dwg.tool == Tool::Ordinate {
        let zero = place(id, &a)?;
        let d = pos - zero;
        let kind = if d.y.abs() > d.x.abs() { DimKind::OrdinateX } else { DimKind::OrdinateY };
        let pos = if kind == DimKind::OrdinateX { DVec2::new(zero.x, pos.y) } else { DVec2::new(pos.x, zero.y) };
        return Some((id, pos, Dim::new(kind, a, Some(a)), Series { view: id, kind, base: a, last: a, pos }));
    }
    let &(_, b) = dwg.picks.get(1)?;
    let kind = way(place(id, &a)?, place(id, &b)?, pos);
    Some((id, pos, Dim::new(kind, a, Some(b)), Series { view: id, kind, base: a, last: b, pos }))
}

fn series_click(dwg: &mut Dwg, cad: &mut Cad, q: DVec2) {
    let picked = anchor_at(dwg, q, true);
    let want = if dwg.tool == Tool::Ordinate { 1 } else { 2 };
    if dwg.series.is_none() && dwg.picks.len() < want {
        match picked.filter(|p| dwg.picks.iter().all(|x| x.0 == p.0 && x.1 != p.1)) {
            Some(p) => dwg.picks.push(p),
            None => cad.set_status("Click an edge or a corner."),
        }
        return;
    }
    match next_of_series(dwg, q, picked) {
        Some((id, pos, d, s)) => {
            add(dwg, Some(id), pos, Kind::Dim(d));
            dwg.series = Some(s);
            dwg.picks.clear();
        }
        None => cad.set_status("Click another edge or corner of the same view."),
    }
}

/// Where lines of a sketch go, kept level, upright, or as they are.
fn square(a: DVec2, b: DVec2) -> DVec2 {
    let d = b - a;
    if d.x.abs() > d.y.abs() { DVec2::new(b.x, a.y) } else { DVec2::new(a.x, b.y) }
}

fn sketch_click(dwg: &mut Dwg, q: DVec2) {
    let q = snap(dwg, q);
    if dwg.clicks.is_empty() {
        // On a view it moves with it.
        dwg.on = view_at(dwg, q);
        dwg.clicks.push(q);
        return;
    }
    let a = dwg.clicks[dwg.clicks.len() - 1];
    let pts = match dwg.tool {
        Tool::Line => {
            if q.distance(a) < 0.5 {
                finish_line(dwg);
            } else {
                dwg.clicks.push(straight(a, q));
            }
            return;
        }
        _ if q.distance(a) < 0.5 => return,
        Tool::Rectangle => vec![a, DVec2::new(q.x, a.y), q, DVec2::new(a.x, q.y), a],
        _ => {
            let r = q.distance(a);
            (0..=64).map(|i| a + DVec2::from_angle(std::f64::consts::TAU * i as f64 / 64.0) * r).collect()
        }
    };
    if dwg.format && dwg.tool == Tool::Rectangle {
        super::format::add_lines(dwg, pts);
        dwg.clicks.clear();
    } else {
        add_line(dwg, pts);
    }
}

fn finish_line(dwg: &mut Dwg) {
    let pts = std::mem::take(&mut dwg.clicks);
    if pts.len() > 1 && dwg.format {
        super::format::add_lines(dwg, pts);
    } else if pts.len() > 1 {
        add_line(dwg, pts);
    }
    dwg.clicks.clear();
    dwg.on = None;
}

/// A line through places on the sheet.
fn add_line(dwg: &mut Dwg, pts: Vec<DVec2>) {
    let sheet = dwg.d.sheet();
    let w = dwg.on.and_then(|id| sheet.view(id));
    let pts: Vec<DVec2> = pts.into_iter().map(|p| w.map_or(p, |w| w.from_sheet(p, sheet.scale_of(w)))).collect();
    let (view, start) = (w.map(|w| w.id), pts[0]);
    let kind = Kind::Line { pts: pts.into_iter().map(|p| p - start).collect(), style: dwg.style };
    add(dwg, view, start, kind);
    dwg.sel.clear();
    dwg.clicks.clear();
    dwg.on = None;
}

/// The dimension meant by what was picked, with its text at `q`.
fn decide(dwg: &Dwg, q: DVec2) -> Option<(Dim, DVec2)> {
    let sheet = dwg.d.sheet();
    let &(id, a) = dwg.picks.first()?;
    let w = sheet.view(id)?;
    let p = &dwg.views.get(&id)?.p;
    let pos = w.from_sheet(q, sheet.scale_of(w));
    let Some(&(_, b)) = dwg.picks.get(1) else {
        if let Some((_, _, full)) = layout::circle_of(w, p, &a) {
            return Some((Dim::new(if full { DimKind::Diameter } else { DimKind::Radius }, a, None), pos));
        }
        let (x, y) = line_of(w, p, &a)?;
        let Anchor::Edge(r) = &a else { return None };
        // A circle seen from its side.
        let kind = if curve_of(p, r)?.circle.is_some() { DimKind::Diameter } else { way(x, y, pos) };
        return Some((Dim::new(kind, a, None), pos));
    };
    let d = match (line_of(w, p, &a), line_of(w, p, &b)) {
        (Some(x), Some(y)) => {
            let (dx, dy) = ((x.1 - x.0).normalize_or(DVec2::X), (y.1 - y.0).normalize_or(DVec2::X));
            if dx.perp_dot(dy).abs() > 1e-4 {
                Dim::new(DimKind::Angle, a, Some(b))
            } else {
                let mut d = Dim::new(DimKind::ToLine, a, Some(b));
                // The two sides of one round thing.
                let round = |a: &Anchor| if let Anchor::Edge(r) = a { curve_of(p, r).and_then(|c| c.round) } else { None };
                if let (Some(m), Some(n)) = (round(&a), round(&b)) {
                    let gap = dx.perp_dot(y.0 - x.0).abs();
                    if (m - n).abs() < 1e-6 && (gap - 2.0 * m).abs() < 1e-2 * m {
                        d.prefix = "Ø".into();
                    }
                }
                d
            }
        }
        (Some(_), None) => Dim::new(DimKind::ToLine, a, Some(b)),
        (None, Some(_)) => Dim::new(DimKind::ToLine, b, Some(a)),
        (None, None) => Dim::new(way(point_of(w, p, &a)?, point_of(w, p, &b)?, pos), a, Some(b)),
    };
    Some((d, pos))
}

/// What the next click would do.
fn preview(p: &egui::Painter, dwg: &Dwg, cad: &Cad, at: Option<DVec2>, px: &dyn Fn(DVec2) -> Pos2) {
    let Some(q) = at else { return };
    let blue = Stroke::new(1.5, Color32::from_rgb(0, 120, 255));
    let orange = Stroke::new(2.5, Color32::from_rgb(255, 128, 0));
    let sheet = dwg.d.sheet();
    let frame = |model: u32, r: DVec3, u: DVec3, k: f64, middle: DVec2| {
        let (size, _) = extent_of(dwg.bbox(cad, model), r, u);
        let h = size * k / 2.0;
        p.rect_stroke(egui::Rect::from_two_pos(px(middle - h), px(middle + h)), 0.0, blue, egui::StrokeKind::Middle);
    };
    let trace = |id: u32, a: &Anchor, s: Stroke| {
        let (Some(w), Some(v)) = (sheet.view(id), dwg.views.get(&id)) else { return };
        let k = sheet.scale_of(w);
        match a {
            Anchor::Edge(r) => {
                if let Some(c) = curve_of(&v.p, r) {
                    p.extend(runs(c.pts.iter().map(|x| px(w.to_sheet(w.flat(*x), k))).collect()).into_iter().map(|l| egui::Shape::line(l, s)));
                }
            }
            a => {
                if let Some(x) = point_of(w, &v.p, a) {
                    p.circle_stroke(px(w.to_sheet(x, k)), 4.0, s);
                }
            }
        }
    };
    for (id, a) in &dwg.picks {
        trace(*id, a, Stroke::new(2.5, blue.color));
    }
    let on = dwg.on.and_then(|id| sheet.view(id));
    // The annotation follows the mouse until it is placed.
    let coming = match dwg.tool {
        Tool::Dim => decide(dwg, q).zip(dwg.picks.first()).map(|((d, pos), p)| (p.0, pos, Kind::Dim(d))),
        Tool::Baseline | Tool::Chain | Tool::Ordinate => next_of_series(dwg, q, anchor_at(dwg, q, true)).map(|(id, pos, d, _)| (id, pos, Kind::Dim(d))),
        _ => attached(dwg, q).map(|(kind, pos)| (dwg.picks[0].0, pos, kind)),
    };
    if let Some((view, pos, kind)) = coming {
        let mut laid = layout::Laid::default();
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        layout::item(&src, sheet, &Item { part: None, id: u32::MAX, view: Some(view), pos, kind }, &mut laid);
        for (_, prim) in &laid.prims {
            draw(p, prim, px, dwg.zoom, Some(blue.color));
        }
    }
    match dwg.tool {
        Tool::Select => {}
        Tool::View(r, u) => frame(dwg.view_model, r, u, sheet.ratio(), q),
        Tool::Projected | Tool::Auxiliary => {
            if let Some(w) = on {
                let dir = if dwg.tool == Tool::Projected {
                    side_of(dwg, w, q)
                } else {
                    let n = (dwg.clicks[1] - dwg.clicks[0]).normalize_or(DVec2::X).perp();
                    if (q - dwg.clicks[0]).dot(n) >= 0.0 { n } else { -n }
                };
                let k = sheet.scale_of(w);
                let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
                let pos = beside(dwg, cad, w, k, r, u, dir, q);
                let (_, c) = extent_of(dwg.bbox(cad, w.model), r, u);
                frame(w.model, r, u, k, pos + c * k);
            }
        }
        Tool::Section if dwg.clicks.len() == 2 => {
            p.line_segment([px(dwg.clicks[0]), px(dwg.clicks[1])], blue);
            // Where the view will go, following the mouse, as for a
            // projected view.
            match on {
                Some(w) => {
                    let (a, b) = (dwg.clicks[0], dwg.clicks[1]);
                    let n = (b - a).normalize_or(DVec2::X).perp();
                    let dir = if (q - a).dot(n) >= 0.0 { n } else { -n };
                    let k = sheet.scale_of(w);
                    let (r, u) = turned(w.right, w.up, dir, sheet.third_angle);
                    let pos = beside(dwg, cad, w, k, r, u, dir, q);
                    let (_, c) = extent_of(dwg.bbox(cad, w.model), r, u);
                    frame(w.model, r, u, k, pos + c * k);
                }
                None => {
                    p.circle_stroke(px(q), 4.0, blue);
                }
            }
        }
        Tool::Section if dwg.clicks.len() == 1 => {
            p.line_segment([px(dwg.clicks[0]), px(straight(dwg.clicks[0], snap(dwg, q)))], blue);
        }
        Tool::Jogged | Tool::Half if !dwg.clicks.is_empty() => {
            let mut line: Vec<Pos2> = dwg.clicks.iter().map(|c| px(*c)).collect();
            if dwg.line_done {
                p.circle_stroke(px(q), 4.0, blue);
            } else {
                line.push(px(square(dwg.clicks[dwg.clicks.len() - 1], snap(dwg, q))));
            }
            p.add(egui::Shape::line(line, blue));
        }
        Tool::Line if !dwg.clicks.is_empty() => {
            let mut line: Vec<Pos2> = dwg.clicks.iter().map(|c| px(*c)).collect();
            line.push(px(straight(dwg.clicks[dwg.clicks.len() - 1], snap(dwg, q))));
            p.add(egui::Shape::line(line, blue));
        }
        Tool::Rectangle if !dwg.clicks.is_empty() => {
            p.rect_stroke(egui::Rect::from_two_pos(px(dwg.clicks[0]), px(q)), 0.0, blue, egui::StrokeKind::Middle);
        }
        Tool::Circle if !dwg.clicks.is_empty() => {
            let c = px(dwg.clicks[0]);
            p.circle_stroke(c, c.distance(px(q)), blue);
        }
        Tool::Detail | Tool::Crop | Tool::Cutout if !dwg.clicks.is_empty() => {
            let rim = dwg.clicks.get(1).copied().unwrap_or(q);
            let c = px(dwg.clicks[0]);
            p.circle_stroke(c, c.distance(px(rim)), blue);
        }
        Tool::Break(upright) => {
            for x in dwg.clicks.iter().chain([&q]) {
                let d = if upright { DVec2::Y } else { DVec2::X } * 40.0;
                p.line_segment([px(*x - d), px(*x + d)], blue);
            }
        }
        _ => {
            let corners = matches!(dwg.tool, Tool::Dim | Tool::Holes | Tool::Section | Tool::Jogged | Tool::Half | Tool::Baseline | Tool::Chain | Tool::Ordinate | Tool::Line | Tool::Rectangle | Tool::Circle);
            let free = match dwg.tool {
                Tool::Dim => dwg.picks.len() < 2,
                Tool::Centerline | Tool::CenterMark | Tool::Section | Tool::Jogged | Tool::Half | Tool::Line | Tool::Rectangle | Tool::Circle => true,
                Tool::Baseline | Tool::Chain => dwg.series.is_some() || dwg.picks.len() < 2,
                Tool::Ordinate => dwg.series.is_some() || dwg.picks.is_empty(),
                _ => dwg.picks.is_empty(),
            };
            match anchor_at(dwg, q, corners).filter(|_| free) {
                Some((id, a)) => trace(id, &a, orange),
                None => {}
            }
        }
    }
}

/// A line in pieces that can be drawn. Where it turns back on itself, or has
/// points on top of each other, its corner would reach across the window.
fn runs(line: Vec<Pos2>) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = vec![vec![]];
    let last = line.len().saturating_sub(1);
    for (i, q) in line.into_iter().enumerate() {
        let run = out.last_mut().unwrap();
        let n = run.len();
        if n > 0 && run[n - 1].distance(q) < 0.2 {
            // The end counts more than what is just before it.
            if i == last && n > 1 {
                run[n - 1] = q;
            }
            continue;
        }
        if n > 1 {
            let (a, b) = ((run[n - 1] - run[n - 2]).normalized(), (q - run[n - 1]).normalized());
            if a.dot(b) < -0.8 {
                let p = run[n - 1];
                out.push(vec![p, q]);
                continue;
            }
        }
        run.push(q);
    }
    out.retain(|r| r.len() > 1);
    out
}


#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn lines_have_no_spikes() {
        let p = |x: f32, y: f32| pos2(x, y);
        // Straight on and round a corner it stays in one piece.
        assert_eq!(runs(vec![p(0., 0.), p(10., 0.), p(10., 10.)]).len(), 1);
        // It comes back along itself.
        let r = runs(vec![p(0., 0.), p(10., 0.), p(0.5, 0.01), p(0.5, 8.)]);
        assert_eq!(r.len(), 2);
        // Points on top of each other.
        let r = runs(vec![p(0., 0.), p(5., 0.), p(5.0001, 0.00001), p(5., 0.0001), p(5., 9.)]);
        assert_eq!(r, vec![vec![p(0., 0.), p(5., 0.), p(5., 9.)]]);
        assert!(runs(vec![p(1., 1.), p(1.01, 1.)]).is_empty() && runs(vec![]).is_empty());
        for l in r {
            for w in l.windows(3) {
                assert!((w[1] - w[0]).normalized().dot((w[2] - w[1]).normalized()) > -0.81);
            }
        }
    }
}

#[cfg(test)]
mod held_tests {
    use super::*;

    /// A logo under a text: what is selected is moved, not what lies on it.
    #[test]
    fn what_is_selected_is_taken_hold_of() {
        let b = |o, x: f64, y: f64| (o, DVec2::ZERO, DVec2::new(x, y));
        let (logo, text, view) = (Owner::Item(1), Owner::Item(2), Owner::View(1));
        let laid = layout::Laid { prims: vec![], boxes: vec![b(view, 90.0, 90.0), b(logo, 30.0, 20.0), b(text, 20.0, 5.0)] };
        let q = DVec2::new(5.0, 2.0);
        assert_eq!(held(&laid, &[], q), None);
        assert_eq!(held(&laid, &[logo], q), Some(logo));
        assert_eq!(held(&laid, &[text], q), Some(text));
        assert_eq!(held(&laid, &[logo], DVec2::new(50.0, 50.0)), None);
        // A view selected gives way to an annotation on it.
        assert_eq!(held(&laid, &[view], q), None);
    }
}
