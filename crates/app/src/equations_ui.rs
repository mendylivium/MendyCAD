//! Tools > Equations, and the PropertyManager for sketch text.

use bevy_egui::egui::{self, Color32, vec2};
use mendy_document::equation::{DimKey, GlobalVar, VarKind};
use mendy_document::text::{TextAlign, font_exists};
use mendy_document::*;

use crate::state::*;

const BAD: Color32 = Color32::from_rgb(200, 0, 0);

const GRID: Color32 = Color32::from_rgb(205, 209, 216);
const HEAD: Color32 = Color32::from_rgb(226, 231, 239);
const SECTION: Color32 = Color32::from_rgb(240, 243, 248);
const ROW_H: f32 = 24.0;

/// One undo step per dialog session.
fn begin_edit(cad: &mut Cad) {
    if !cad.eq_editing {
        cad.checkpoint();
        cad.eq_editing = true;
    }
}

fn refresh(cad: &mut Cad) {
    cad.eq_errors = cad.doc.apply_equations();
    cad.needs_rebuild = true;
}

fn changed(cad: &mut Cad) {
    if cad.eq_auto {
        refresh(cad);
    }
}

fn close(cad: &mut Cad) {
    cad.equations_open = false;
    cad.eq_editing = false;
    cad.eq_bufs.clear();
    cad.eq_focus = None;
    cad.eq_popup = None;
    cad.eq_before = None;
    cad.eq_menu = None;
}

/// Put everything back as it was when the dialog opened.
fn cancel(cad: &mut Cad) {
    if let (Some(b), true) = (cad.eq_before.take(), cad.eq_editing) {
        // Drive every dimension an equation may have touched to its old value.
        let mut back: Vec<equation::DimLink> = vec![];
        let now = cad.doc.dims();
        for d in &b.dims {
            if cad.doc.link(d.key).is_some() || now.iter().any(|n| n.key == d.key && (n.value - d.value).abs() > 1e-9) {
                back.push(equation::DimLink { key: d.key, expr: format!("{:.9}", d.value), comment: String::new() });
            }
        }
        cad.doc.globals = b.globals;
        cad.doc.suppress = vec![];
        cad.doc.links = back;
        cad.doc.apply_equations();
        for (id, s) in b.states {
            if let Some(f) = cad.doc.get_mut(id) {
                f.suppressed = s;
            }
        }
        cad.doc.links = b.links;
        cad.doc.suppress = b.suppress;
        refresh(cad);
    }
    close(cad);
}

fn cell_id(key: &str) -> egui::Id {
    egui::Id::new(("eq_cell", key.to_string()))
}

/// An editable table cell. Returns the new text once it is committed
/// (Enter, Tab or clicking elsewhere); Esc discards it.
fn cell(ui: &mut egui::Ui, cad: &mut Cad, rect: egui::Rect, key: &str, shown: &str, hint: &str, menu: bool) -> Option<String> {
    let editing = cad.eq_bufs.contains_key(key);
    let mut text = cad.eq_bufs.get(key).cloned().unwrap_or_else(|| shown.to_string());
    let inner = rect.shrink2(vec2(5.0, 2.0));
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("cell", key.to_string())).max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let edit = egui::TextEdit::singleline(&mut text).id(cell_id(key)).frame(egui::Frame::new()).margin(egui::Margin::same(0)).hint_text(hint.to_string()).desired_width(inner.width());
    let r = child.add(edit);
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 0.0, egui::Stroke::new(1.5, Color32::from_rgb(0, 102, 204)), egui::StrokeKind::Inside);
        cad.eq_bufs.insert(key.to_string(), text);
        cad.eq_focus = menu.then(|| (key.to_string(), rect));
        return None;
    }
    if !r.lost_focus() || !editing {
        return None;
    }
    let (enter, esc, pointer) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.pointer.latest_pos()));
    // Clicking in the list below the cell keeps the cell in edit mode.
    if !enter && !esc && cad.eq_popup.is_some_and(|p| pointer.is_some_and(|q| p.contains(q))) {
        cad.eq_bufs.insert(key.to_string(), text);
        r.request_focus();
        return None;
    }
    cad.eq_bufs.remove(key);
    if cad.eq_focus.as_ref().is_some_and(|f| f.0 == key) {
        cad.eq_focus = None;
    }
    (!esc && text != shown).then_some(text)
}

/// Lay out one table row and draw its grid.
fn row(ui: &mut egui::Ui, w: &[f32; 5], fill: Color32) -> [egui::Rect; 5] {
    let total: f32 = w.iter().sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, ROW_H), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, fill);
    let line = egui::Stroke::new(1.0, GRID);
    let mut x = rect.left();
    let mut out = [rect; 5];
    for (i, w) in w.iter().enumerate() {
        out[i] = egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(*w, ROW_H));
        x += w;
        ui.painter().line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], line);
    }
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], line);
    ui.painter().line_segment([rect.left_top(), rect.left_bottom()], line);
    out
}

fn put_text(ui: &egui::Ui, rect: egui::Rect, text: &str, color: Color32) {
    ui.painter_at(rect).text(egui::pos2(rect.left() + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(12.5), color);
}

/// A foldable section row. Returns whether it is open.
fn section(ui: &mut egui::Ui, w: &[f32; 5], title: &str) -> bool {
    let cells = row(ui, w, SECTION);
    let full = cells[0].union(cells[4]);
    let id = egui::Id::new(("eq_section", title.to_string()));
    let mut open = ui.ctx().data_mut(|d| d.get_temp::<bool>(id)).unwrap_or(true);
    if ui.interact(full, id, egui::Sense::click()).clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    ui.painter().rect_filled(full.shrink(1.0), 0.0, SECTION);
    let c = egui::pos2(full.left() + 11.0, full.center().y);
    crate::ui::triangle(ui.painter(), c, open);
    crate::ui::bold(ui.painter(), egui::pos2(full.left() + 22.0, full.center().y), title, 12.5, Color32::from_rgb(25, 40, 70));
    open
}

/// Equations are shown with a leading =, plain numbers as they are.
fn show_source(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() || t.starts_with('=') || t.parse::<f64>().is_ok() { t.to_string() } else { format!("= {t}") }
}

fn result_cell(ui: &mut egui::Ui, rect: egui::Rect, value: Result<String, String>) {
    match value {
        Ok(v) => put_text(ui, rect, &v, Color32::from_rgb(20, 20, 20)),
        Err(e) => {
            put_text(ui, rect, "(!) Error", BAD);
            let id = egui::Id::new(("eq_err", rect.top() as i32, rect.left() as i32));
            ui.interact(rect, id, egui::Sense::hover()).on_hover_text(e);
        }
    }
}

pub fn equations_window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.equations_open {
        return;
    }
    if cad.eq_before.is_none() {
        cad.eq_before = Some(EqBefore {
            globals: cad.doc.globals.clone(),
            links: cad.doc.links.clone(),
            suppress: cad.doc.suppress.clone(),
            dims: cad.doc.dims(),
            states: cad.doc.features.iter().map(|f| (f.id, f.suppressed)).collect(),
        });
        cad.eq_editing = false;
    }
    let mut open = true;
    let mut ok = false;
    let mut abort = false;
    let (mut import, mut export) = (false, false);
    egui::Window::new("Equations, Global Variables, and Dimensions").open(&mut open).collapsible(false).resizable(true).default_size(vec2(900.0, 480.0)).min_width(620.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(egui::TextEdit::singleline(&mut cad.eq_filter).desired_width(220.0).hint_text("All fields"));
        });
        ui.add_space(2.0);
        let body_h = (ui.available_height() - 64.0).max(160.0);
        ui.horizontal_top(|ui| {
            let table_w = (ui.available_width() - 92.0).max(480.0);
            ui.vertical(|ui| {
                ui.set_width(table_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                let t = table_w - 14.0;
                let w = [t * 0.24, 78.0, t * 0.32, t * 0.2, (t * 0.24 - 78.0).max(60.0)];
                let head = row(ui, &w, HEAD);
                for (r, title) in head.iter().zip(["Name", "Type", "Value / Equation", "Evaluates to", "Comments"]) {
                    crate::ui::bold(&ui.painter_at(*r), egui::pos2(r.left() + 6.0, r.center().y), title, 12.5, Color32::from_rgb(40, 50, 70));
                }
                egui::ScrollArea::vertical().id_salt("eq_table").max_height(body_h - ROW_H).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    table(ui, cad, &w);
                });
            });
            ui.vertical(|ui| {
                ok = ui.add_sized(vec2(78.0, 24.0), egui::Button::new("OK")).clicked();
                abort = ui.add_sized(vec2(78.0, 24.0), egui::Button::new("Cancel")).clicked();
                ui.add_space(8.0);
                import = ui.add_sized(vec2(78.0, 24.0), egui::Button::new("Import...")).clicked();
                export = ui.add_sized(vec2(78.0, 24.0), egui::Button::new("Export...")).clicked();
                ui.add_space(8.0);
                if !cad.eq_auto && ui.add_sized(vec2(78.0, 24.0), egui::Button::new("Rebuild")).clicked() {
                    refresh(cad);
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut cad.eq_auto, "Automatically rebuild");
            ui.add_space(16.0);
            ui.label("Angular equation units: Degrees");
            ui.add_space(16.0);
            ui.label(egui::RichText::new("Text variables:  Part {width}mm").weak());
        });
    });
    popup(ctx, cad);
    row_menu(ctx, cad);
    if import {
        import_file(cad);
    }
    if export {
        export_file(cad);
    }
    if abort {
        cancel(cad);
    } else if ok || !open {
        refresh(cad);
        close(cad);
    }
}

fn table(ui: &mut egui::Ui, cad: &mut Cad, w: &[f32; 5]) {
    let needle = cad.eq_filter.trim().to_lowercase();
    let hit = |parts: &[&str]| needle.is_empty() || parts.iter().any(|p| p.to_lowercase().contains(&needle));
    let ink = Color32::from_rgb(20, 20, 20);

    if section(ui, w, "Global Variables") {
        let mut remove = None;
        for (i, g) in cad.doc.globals.clone().into_iter().enumerate() {
            if !hit(&[g.name.as_str(), g.source.as_str(), g.comment.as_str()]) {
                continue;
            }
            let c = row(ui, w, Color32::WHITE);
            row_clicked(ui, cad, &c, EqRow::Global(i));
            if let Some(t) = cell(ui, cad, c[0], &format!("n{i}"), &format!("\"{}\"", g.name), "", false) {
                let t = t.trim().trim_matches('"').trim().to_string();
                if !t.is_empty() {
                    begin_edit(cad);
                    cad.doc.rename_variable(i, &t);
                    changed(cad);
                }
            }
            let mut kind = g.kind;
            let mut pick = ui.new_child(egui::UiBuilder::new().id_salt(("eq_kind", i)).max_rect(c[1].shrink2(vec2(2.0, 1.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            egui::ComboBox::from_id_salt("kind").width(c[1].width() - 14.0).selected_text(if kind == VarKind::Number { "Number" } else { "Text" }).show_ui(&mut pick, |ui| {
                ui.selectable_value(&mut kind, VarKind::Number, "Number");
                ui.selectable_value(&mut kind, VarKind::Text, "Text");
            });
            if kind != g.kind {
                begin_edit(cad);
                cad.doc.globals[i].kind = kind;
                changed(cad);
            }
            let number = g.kind == VarKind::Number;
            let shown = if number { show_source(&g.source) } else { g.source.clone() };
            if let Some(t) = cell(ui, cad, c[2], &format!("v{i}"), &shown, "", number) {
                begin_edit(cad);
                cad.doc.globals[i].source = if number { t.trim().to_string() } else { t };
                changed(cad);
            }
            let value = cad.doc.eval_var(&g.name).map(|v| v.show(None));
            result_cell(ui, c[3], value);
            let (note, x) = c[4].split_left_right_at_x(c[4].right() - 22.0);
            if let Some(t) = cell(ui, cad, note, &format!("c{i}"), &g.comment, "", false) {
                begin_edit(cad);
                cad.doc.globals[i].comment = t;
            }
            let del = ui.interact(x, egui::Id::new(("eq_del", i)), egui::Sense::click()).on_hover_text("Delete");
            if del.hovered() {
                ui.painter().rect_filled(x.shrink(2.0), 2.0, Color32::from_rgb(250, 215, 215));
            }
            let col = if del.hovered() { BAD } else { Color32::from_rgb(150, 150, 155) };
            ui.painter().text(x.center(), egui::Align2::CENTER_CENTER, "x", egui::FontId::proportional(12.5), col);
            if del.clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            begin_edit(cad);
            cad.doc.globals.remove(i);
            // Cell keys are by position.
            cad.eq_bufs.clear();
            cad.eq_focus = None;
            changed(cad);
        }
        for (key, hint, kind) in [("new_num", "Add global variable (number)", VarKind::Number), ("new_text", "Add global variable (text)", VarKind::Text)] {
            let c = row(ui, w, Color32::WHITE);
            if let Some(t) = cell(ui, cad, c[0].union(c[1]), key, "", hint, false) {
                let name = t.trim().trim_matches('"').trim().to_string();
                if !name.is_empty() {
                    begin_edit(cad);
                    let source = if kind == VarKind::Number { "0" } else { "Text" };
                    cad.doc.globals.push(GlobalVar { name, kind, source: source.into(), comment: String::new() });
                    changed(cad);
                    // Go straight to the new value, like SolidWorks.
                    let v = format!("v{}", cad.doc.globals.len() - 1);
                    ui.ctx().memory_mut(|m| m.request_focus(cell_id(&v)));
                }
            }
        }
    }

    if section(ui, w, "Features") {
        let rows: Vec<(FeatureId, String, bool)> = cad.doc.features.iter().filter(|f| !matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| (f.id, f.name.clone(), f.suppressed)).collect();
        for (id, name, suppressed) in rows {
            let link = cad.doc.suppress.iter().find(|l| l.feature == id).cloned();
            let state = if suppressed { "Suppressed" } else { "Unsuppressed" };
            let shown = link.as_ref().map(|l| show_source(&l.expr)).unwrap_or_else(|| state.to_string());
            if !hit(&[name.as_str(), shown.as_str()]) {
                continue;
            }
            let c = row(ui, w, Color32::WHITE);
            row_clicked(ui, cad, &c, EqRow::Feature(id));
            put_text(ui, c[0], &name, ink);
            put_text(ui, c[1], "Feature", Color32::from_rgb(120, 125, 135));
            if let Some(t) = cell(ui, cad, c[2], &format!("f{}", id.0), &shown, "", true) {
                let t = t.trim().to_string();
                let word = equation::is_suppressed(&equation::Value::Text(t.clone()));
                begin_edit(cad);
                match word {
                    // The plain word sets the state and drops the equation.
                    Ok(on) => {
                        cad.doc.set_suppress_link(id, "");
                        if let Some(f) = cad.doc.get_mut(id) {
                            f.suppressed = on;
                        }
                        refresh(cad);
                    }
                    Err(_) if t.starts_with('=') || t.is_empty() => {
                        cad.doc.set_suppress_link(id, &t);
                        changed(cad);
                    }
                    Err(_) => cad.set_status("Type Suppressed, Unsuppressed, or an equation that starts with =."),
                }
            }
            let value = match &link {
                Some(l) => cad.doc.eval_value(&l.expr).and_then(|v| equation::is_suppressed(&v)).map(|on| if on { "Suppressed".to_string() } else { "Unsuppressed".to_string() }),
                None => Ok(state.to_string()),
            };
            result_cell(ui, c[3], value);
            if let Some(l) = link {
                if let Some(t) = cell(ui, cad, c[4], &format!("f{}c", id.0), &l.comment, "", false) {
                    begin_edit(cad);
                    if let Some(l) = cad.doc.suppress.iter_mut().find(|x| x.feature == id) {
                        l.comment = t;
                    }
                }
            }
        }
    }

    if section(ui, w, "Dimensions") {
        for d in cad.doc.dims() {
            let link = cad.doc.links.iter().find(|l| l.key == d.key).cloned();
            let expr = link.as_ref().map(|l| show_source(&l.expr)).unwrap_or_default();
            if !hit(&[d.name.as_str(), expr.as_str()]) {
                continue;
            }
            let key = format!("d{}_{}", d.key.feature.0, d.key.index);
            let c = row(ui, w, Color32::WHITE);
            row_clicked(ui, cad, &c, EqRow::Dim(d.key));
            put_text(ui, c[0], &d.name, ink);
            let tip = describe(cad, d.key);
            put_text(ui, c[1], "Dim.", Color32::from_rgb(120, 125, 135));
            ui.interact(c[0], egui::Id::new(("eq_dim", key.clone())), egui::Sense::hover()).on_hover_text(tip);
            let shown = if expr.is_empty() { crate::scene::fmt_num(d.value) } else { expr };
            if let Some(t) = cell(ui, cad, c[2], &key, &shown, "", true) {
                let t = t.trim().to_string();
                begin_edit(cad);
                if t.starts_with('=') {
                    cad.doc.set_link(d.key, &t);
                    changed(cad);
                } else if t.is_empty() {
                    cad.doc.set_link(d.key, "");
                    changed(cad);
                } else {
                    match cad.doc.eval_number(&t) {
                        Ok(v) => {
                            cad.doc.set_dim(d.key, v);
                            refresh(cad);
                        }
                        Err(e) => cad.set_status(e),
                    }
                }
            }
            let value = match &link {
                Some(l) => cad.doc.eval_number(&l.expr).map(crate::scene::fmt_num),
                None => Ok(crate::scene::fmt_num(d.value)),
            };
            result_cell(ui, c[3], value);
            if let Some(l) = link {
                if let Some(t) = cell(ui, cad, c[4], &format!("{key}c"), &l.comment, "", false) {
                    begin_edit(cad);
                    if let Some(l) = cad.doc.links.iter_mut().find(|x| x.key == d.key) {
                        l.comment = t;
                    }
                }
            }
        }
    }
}

/// Remember a right-click on a row.
fn row_clicked(ui: &egui::Ui, cad: &mut Cad, cells: &[egui::Rect; 5], which: EqRow) {
    let full = cells[0].union(cells[4]);
    if ui.input(|i| i.pointer.secondary_pressed()) && ui.rect_contains_pointer(full) {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            cad.eq_menu = Some((which, p));
        }
    }
}

/// Right-click menu of a table row.
fn row_menu(ctx: &egui::Context, cad: &mut Cad) {
    let Some((which, at)) = cad.eq_menu else { return };
    let mut close = false;
    let area = egui::Area::new("eq_row_menu".into()).fixed_pos(at).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(150.0);
            let mut item = |ui: &mut egui::Ui, label: &str, enabled: bool| -> bool {
                let hit = crate::icons::menu_item_on(ui, enabled, label).clicked();
                close |= hit;
                hit
            };
            match which {
                EqRow::Global(i) => {
                    let n = cad.doc.globals.len();
                    let Some(g) = cad.doc.globals.get(i).cloned() else { return };
                    if item(ui, "Copy Name", true) {
                        ui.ctx().copy_text(format!("\"{}\"", g.name.trim()));
                    }
                    if item(ui, "Copy Equation", true) {
                        ui.ctx().copy_text(g.source.clone());
                    }
                    ui.separator();
                    let mut edited = false;
                    if item(ui, "Duplicate", true) {
                        begin_edit(cad);
                        let taken = |x: &str| cad.doc.globals.iter().any(|o| o.name.trim().eq_ignore_ascii_case(x));
                        let name = (2..).map(|k| format!("{}_{k}", g.name.trim())).find(|x| !taken(x)).unwrap_or_default();
                        cad.doc.globals.insert(i + 1, GlobalVar { name, ..g });
                        edited = true;
                    }
                    if item(ui, "Move Up", i > 0) {
                        begin_edit(cad);
                        cad.doc.globals.swap(i, i - 1);
                        edited = true;
                    }
                    if item(ui, "Move Down", i + 1 < n) {
                        begin_edit(cad);
                        cad.doc.globals.swap(i, i + 1);
                        edited = true;
                    }
                    ui.separator();
                    if item(ui, "Delete", true) {
                        begin_edit(cad);
                        cad.doc.globals.remove(i);
                        edited = true;
                    }
                    if edited {
                        // Cell keys are by position.
                        cad.eq_bufs.clear();
                        cad.eq_focus = None;
                        changed(cad);
                    }
                }
                EqRow::Feature(id) => {
                    let linked = cad.doc.suppress.iter().find(|l| l.feature == id).map(|l| l.expr.clone());
                    if item(ui, "Copy Equation", linked.is_some()) {
                        ui.ctx().copy_text(linked.clone().unwrap_or_default());
                    }
                    if item(ui, "Delete Equation", linked.is_some()) {
                        begin_edit(cad);
                        cad.doc.set_suppress_link(id, "");
                        changed(cad);
                    }
                    ui.separator();
                    let off = cad.doc.get(id).is_some_and(|f| f.suppressed);
                    if item(ui, if off { "Unsuppress" } else { "Suppress" }, true) {
                        begin_edit(cad);
                        cad.doc.set_suppress_link(id, "");
                        if let Some(f) = cad.doc.get_mut(id) {
                            f.suppressed = !off;
                        }
                        refresh(cad);
                    }
                }
                EqRow::Dim(key) => {
                    let linked = cad.doc.link(key).map(|e| e.to_string());
                    let name = cad.doc.dims().into_iter().find(|d| d.key == key).map(|d| d.name).unwrap_or_default();
                    if item(ui, "Copy Name", true) {
                        ui.ctx().copy_text(format!("\"{name}\""));
                    }
                    if item(ui, "Copy Equation", linked.is_some()) {
                        ui.ctx().copy_text(linked.clone().unwrap_or_default());
                    }
                    ui.separator();
                    if item(ui, "Delete Equation", linked.is_some()) {
                        begin_edit(cad);
                        cad.doc.set_link(key, "");
                        changed(cad);
                    }
                }
            }
        });
    });
    let outside = ctx.input(|i| i.pointer.primary_pressed() && i.pointer.latest_pos().is_some_and(|p| !area.response.rect.contains(p)));
    if close || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.eq_menu = None;
    }
}

fn import_file(cad: &mut Cad) {
    let _ = cad;
    crate::platform::open(crate::platform::Pick::Equations);
}

/// The equations that were asked for are here.
pub fn file_opened(cad: &mut Cad, file: crate::platform::Opened) {
    match file.text {
        Ok(text) => {
            begin_edit(cad);
            cad.eq_bufs.clear();
            cad.eq_focus = None;
            let (n, bad) = cad.doc.import_equations(&text);
            refresh(cad);
            cad.set_status(match bad.first() {
                None => format!("Imported {n} equation(s)."),
                Some(line) => format!("Imported {n} equation(s); {} line(s) not used, e.g. {line}", bad.len()),
            });
        }
        Err(e) => cad.set_status(format!("Import failed: {e}")),
    }
}

fn export_file(cad: &mut Cad) {
    let name = format!("{}-equations", cad.doc.name);
    if crate::platform::WEB {
        crate::platform::download(&format!("{name}.txt"), cad.doc.export_equations().as_bytes());
        cad.set_status(format!("Downloaded {name}.txt"));
        return;
    }
    let Some(path) = crate::platform::save_path("Equations", "txt", &name) else { return };
    match crate::platform::write_atomic(&path, cad.doc.export_equations()) {
        Ok(()) => cad.set_status(format!("Exported {}", path.display())),
        Err(e) => cad.set_status(format!("Export failed: {e}")),
    }
}

/// Variables, functions and dimensions under the cell being edited.
fn popup(ctx: &egui::Context, cad: &mut Cad) {
    cad.eq_popup = None;
    let Some((key, rect)) = cad.eq_focus.clone() else { return };
    let Some(expr) = cad.eq_bufs.get(&key).and_then(|t| t.trim_start().strip_prefix('=')).map(|e| e.trim_start().to_string()) else { return };
    let own = cad.doc.dims().into_iter().find(|d| format!("d{}_{}", d.key.feature.0, d.key.index) == key).map(|d| d.name).unwrap_or_default();
    let mut pick = EquationPick::default();
    let area = egui::Area::new("eq_popup".into()).fixed_pos(rect.left_bottom() + vec2(0.0, 2.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            pick = equation_menu(ui, cad, &expr, &own, "");
        });
    });
    cad.eq_popup = Some(area.response.rect);
    let mut text = pick.expr.map(|e| format!("={e}"));
    if let Some(name) = pick.create {
        begin_edit(cad);
        text = Some(format!("=\"{name}\""));
        cad.doc.globals.push(GlobalVar { name, kind: VarKind::Number, source: "0".into(), comment: String::new() });
    }
    if let Some(t) = text {
        let id = cell_id(&key);
        let n = t.chars().count();
        cad.eq_bufs.insert(key, t);
        let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        let end = egui::text::CCursor::new(n);
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(end, end)));
        egui::TextEdit::store_state(ctx, id, st);
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

/// What a dimension measures.
fn describe(cad: &Cad, key: DimKey) -> String {
    cad.doc.get(key.feature).and_then(|f| f.kind.number_name(key.index)).unwrap_or("Sketch dimension").to_string()
}

#[derive(Default)]
pub struct EquationPick {
    /// The equation after inserting the picked item.
    pub expr: Option<String>,
    /// Name of a global variable to create.
    pub create: Option<String>,
}

/// Split an equation into what is finished and the name being typed.
pub fn split_partial(expr: &str) -> (&str, &str) {
    if expr.matches('"').count() % 2 == 1 {
        // inside an open quote
        let i = expr.rfind('"').unwrap_or(0);
        return (&expr[..i], &expr[i + 1..]);
    }
    let n = expr.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '@').map(|c| c.len_utf8()).sum::<usize>();
    let (head, word) = expr.split_at(expr.len() - n);
    // A plain number is not a name.
    if word.chars().next().is_some_and(|c| c.is_ascii_digit()) { (expr, "") } else { (head, word) }
}

/// The list under the Modify box while an equation is typed: result, global
/// variables, functions and dimensions, narrowed by what is being typed.
pub fn equation_menu(ui: &mut egui::Ui, cad: &Cad, expr: &str, own: &str, unit: &str) -> EquationPick {
    const FUNCTIONS: [&str; 16] = ["sin", "cos", "tan", "arcsin", "arccos", "atn", "abs", "sqr", "exp", "log", "int", "round", "min", "max", "mod", "IIF"];
    let mut out = EquationPick::default();
    if !expr.is_empty() {
        match cad.doc.eval_value(expr) {
            Ok(v) => ui.label(egui::RichText::new(format!("= {} {unit}", v.show(None))).color(Color32::from_rgb(30, 120, 30))),
            Err(e) => ui.label(egui::RichText::new(e).color(BAD)),
        };
    }
    let (head, word) = split_partial(expr);
    let needle = word.to_lowercase();
    let hit = |s: &str| s.to_lowercase().contains(&needle);
    egui::ScrollArea::vertical().id_salt("eq_menu").max_height(220.0).show(ui, |ui| {
        ui.set_min_width(230.0);
        ui.label(egui::RichText::new("Global Variables").strong());
        for g in cad.doc.globals.iter().filter(|g| hit(&g.name)) {
            let shown = cad.doc.eval_var(&g.name).map(|v| v.show(None)).unwrap_or_else(|_| "error".into());
            if ui.selectable_label(false, format!("{} = {}", g.name.trim(), shown)).clicked() {
                out.expr = Some(format!("{head}\"{}\"", g.name.trim()));
            }
        }
        let fresh = word.trim();
        let valid = fresh.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && !fresh.contains('@');
        let taken = cad.doc.globals.iter().any(|g| g.name.trim().eq_ignore_ascii_case(fresh)) || FUNCTIONS.iter().any(|f| f.eq_ignore_ascii_case(fresh)) || fresh.eq_ignore_ascii_case("pi");
        if head.trim().is_empty() && valid && !taken && ui.button(format!("+ Create global variable \"{fresh}\"")).clicked() {
            out.create = Some(fresh.to_string());
        }
        let funcs: Vec<&str> = FUNCTIONS.iter().copied().filter(|f| hit(f)).collect();
        if !funcs.is_empty() {
            ui.label(egui::RichText::new("Functions").strong());
            ui.horizontal_wrapped(|ui| {
                for f in funcs {
                    if ui.small_button(f).clicked() {
                        out.expr = Some(format!("{head}{f}("));
                    }
                }
            });
        }
        ui.label(egui::RichText::new(if cad.sketch.is_some() { "Dimensions (or click one in the sketch)" } else { "Dimensions" }).strong());
        for d in cad.doc.dims().into_iter().filter(|d| d.name != own && hit(&d.name)) {
            if ui.selectable_label(false, format!("{} = {}", d.name, crate::scene::fmt_num(d.value))).clicked() {
                out.expr = Some(format!("{head}\"{}\"", d.name));
            }
        }
    });
    out
}

/// PropertyManager section for the selected sketch text.
pub fn text_pm(ui: &mut egui::Ui, cad: &mut Cad) {
    let found = cad.active_sketch().and_then(|sk| {
        sk.live_texts()
            .find(|(_, t)| match cad.selection[..] {
                [Sel::SkPoint(p)] => sk.text_point(t) == p,
                [Sel::SkEntity(e)] => t.anchor == e,
                _ => false,
            })
            .map(|(i, t)| (i, t.clone()))
    });
    let Some((i, old)) = found else {
        cad.text_editing = None;
        cad.text_curve = None;
        return;
    };
    let mut t = old.clone();
    let mut detach = false;
    crate::ui::group_opt(ui, "Sketch Text", |ui| {
        let r = ui.add(egui::TextEdit::multiline(&mut t.text).desired_rows(3).desired_width(f32::INFINITY));
        // Fresh text: start typing right away, like SolidWorks.
        if cad.text_focus {
            r.request_focus();
            cad.text_focus = false;
        }
        egui::ComboBox::from_id_salt("text_var").selected_text("Link to variable...").show_ui(ui, |ui| {
            if cad.doc.globals.is_empty() {
                ui.label("No global variables yet (Tools > Equations).");
            }
            for g in &cad.doc.globals {
                let shown = cad.doc.eval_var(&g.name).map(|v| v.show(None)).unwrap_or_else(|_| "error".into());
                if ui.selectable_label(false, format!("{} = {}", g.name, shown)).clicked() {
                    t.text.push_str(&format!("{{\"{}\"}}", g.name.trim()));
                }
            }
        });
        egui::ComboBox::from_id_salt("text_prop").selected_text("Link to property...").show_ui(ui, |ui| {
            if cad.doc.props.is_empty() {
                ui.label("No custom properties yet (File > Properties).");
            }
            for p in &cad.doc.props {
                if ui.selectable_label(false, format!("{} = {}", p.name, p.value)).clicked() {
                    t.text.push_str(&format!("$PRP:\"{}\"", p.name.trim()));
                }
            }
        });
        match cad.doc.eval_text(&t.text) {
            Ok(s) if s != t.text => {
                ui.label(egui::RichText::new(format!("= {s}")).color(Color32::from_rgb(30, 120, 30)));
            }
            Ok(_) => {}
            Err(e) => {
                ui.label(egui::RichText::new(e).color(BAD));
            }
        }
        ui.label("Font");
        crate::font_pick::font_picker(ui, &mut t.font);
        if !font_exists(&t.font) {
            ui.label(egui::RichText::new("This font is not installed; the default is used.").color(BAD));
        }
        // What the text runs along, as SolidWorks' Curves box.
        ui.label("Curves");
        let curve = cad.active_sketch().and_then(|sk| sk.text_curve(&t).map(|e| match sk.entities[e].kind {
            mendy_document::sketch::EntityKind::Line { .. } if sk.entities[e].construction => format!("Centerline{}", e + 1),
            mendy_document::sketch::EntityKind::Line { .. } => format!("Line{}", e + 1),
            mendy_document::sketch::EntityKind::Arc { .. } => format!("Arc{}", e + 1),
            mendy_document::sketch::EntityKind::Circle { .. } => format!("Circle{}", e + 1),
            _ => format!("Entity{}", e + 1),
        }));
        let waiting = cad.text_curve == Some(t.anchor);
        let l = crate::ui::sel_list(ui, &curve.into_iter().collect::<Vec<_>>(), waiting, "Click here, then a line, centerline, arc or circle");
        if l.clicked {
            cad.text_curve = Some(t.anchor);
            cad.set_status("Click a line, a centerline, an arc or a circle for the text to follow.");
        }
        detach = l.removed.is_some();
        crate::ui::num_field(ui, "Height", &mut t.height, 0.1, 0.1..=10000.0, "mm");
        // On a line or an arc, the text follows it; the angle is added.
        let follows = cad.active_sketch().is_some_and(|sk| sk.text_direction(&t).is_some());
        crate::ui::num_field(ui, if follows { "Angle from the line" } else { "Angle" }, &mut t.angle_deg, 1.0, -360.0..=360.0, "°");
        if follows {
            ui.label(egui::RichText::new("The text follows the line or arc in Curves; drag its point along it.").weak());
        }
        crate::ui::num_field(ui, "Width", &mut t.width_pct, 1.0, 10.0..=1000.0, "%");
        crate::ui::num_field(ui, "Spacing", &mut t.spacing_pct, 1.0, 10.0..=1000.0, "%");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut t.align, TextAlign::Left, "Left");
            ui.selectable_value(&mut t.align, TextAlign::Center, "Center");
            ui.selectable_value(&mut t.align, TextAlign::Right, "Right");
        });
        ui.checkbox(&mut t.mirrored, "Mirrored (for stamps and molds)");
    });
    if detach {
        cad.checkpoint();
        if let Some(sk) = cad.active_sketch_mut() {
            sk.detach_text(i);
        }
    }
    if t == old {
        return;
    }
    if cad.text_editing != Some(old.anchor) {
        cad.checkpoint();
        cad.text_editing = Some(old.anchor);
    }
    if let Some(sk) = cad.active_sketch_mut() {
        sk.texts[i] = t;
    }
    cad.eq_errors = cad.doc.apply_equations();
}
