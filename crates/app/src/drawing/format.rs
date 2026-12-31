//! Edit Sheet Format: the lines and texts of the title block.

use bevy_egui::egui::{self, Color32, Pos2, Sense, Stroke, pos2, vec2};
use mendy_document::drawing::*;
use mendy_document::plot::Prim;

use super::layout::{self, Owner, Source};
use super::ui::{add, delete, pick, picture_button, title_fields};
use super::*;
use crate::icons::{Icon, paint};
use crate::ui::{group_opt, mm_field, num_field};

const BLUE: Color32 = Color32::from_rgb(0, 120, 255);

pub(super) fn allowed(t: Tool) -> bool {
    matches!(t, Tool::Select | Tool::Note | Tool::Line | Tool::Rectangle | Tool::Circle)
}

pub(super) fn menu_item(ui: &mut egui::Ui, dwg: &mut Dwg) {
    if crate::icons::menu_item(ui, if dwg.format { "Edit Sheet" } else { "Edit Sheet Format" }).clicked() {
        let on = !dwg.format;
        dwg.edit_format(on);
        ui.close();
    }
}

pub(super) fn tree_row(ui: &mut egui::Ui, dwg: &mut Dwg) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
    if dwg.format || resp.hovered() {
        ui.painter().rect_filled(r, 0.0, if dwg.format { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(232, 242, 252) });
    }
    let x = r.left() + 22.0;
    paint(ui.painter(), egui::Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(16.0, 16.0)), Icon::Drawing, true);
    ui.painter_at(r).text(pos2(x + 22.0, r.center().y), egui::Align2::LEFT_CENTER, "Sheet Format", egui::FontId::proportional(13.0), Color32::from_rgb(20, 20, 20));
    if resp.double_clicked() {
        let on = !dwg.format;
        dwg.edit_format(on);
    }
    resp.on_hover_text("Double-click to edit the title block").context_menu(|ui| menu_item(ui, dwg));
}

/// What the CommandManager has while the sheet format is edited.
pub(super) fn buttons(ui: &mut egui::Ui, dwg: &mut Dwg) {
    for (name, t, tip) in [("Note", Tool::Note, "Text. It can show a property of the sheet or the part."), ("Line", Tool::Line, "Click points. Click the last one twice, or right-click, to end."), ("Rectangle", Tool::Rectangle, "Click two corners."), ("Circle", Tool::Circle, "Click the center, then the rim.")] {
        if picture_button(ui, name, Some(t), dwg.tool == t, tip) {
            let again = dwg.tool == t;
            dwg.set_tool(if again { Tool::Select } else { t });
        }
    }
    if own_button(ui, Icon::Decal, "Picture", "A logo from a PNG, JPEG or SVG file. It is kept in the drawing and in the saved sheet format.") {
        dwg.set_tool(Tool::Select);
        platform::open(platform::Pick::Logo);
    }
    ui.separator();
    egui::ComboBox::from_id_salt("format_style").selected_text(dwg.style.label()).show_ui(ui, |ui| {
        for s in LineStyle::ALL {
            ui.selectable_value(&mut dwg.style, s, s.label());
        }
    });
    ui.separator();
    let (r, resp) = ui.allocate_exact_size(vec2(68.0, 66.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, Color32::from_rgb(229, 241, 251));
    }
    check(ui.painter(), pos2(r.center().x, r.top() + 17.0));
    for (i, l) in ["Exit", "Sheet Format"].into_iter().enumerate() {
        ui.painter().text(pos2(r.center().x, r.top() + 34.0 + 13.0 * i as f32), egui::Align2::CENTER_TOP, l, egui::FontId::proportional(10.5), Color32::from_rgb(30, 30, 30));
    }
    if resp.on_hover_text("Back to the sheet").clicked() {
        dwg.edit_format(false);
    }
}

/// A button like those of the tools, with a picture of its own.
fn own_button(ui: &mut egui::Ui, icon: Icon, name: &str, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(68.0, 66.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect(r, 3.0, Color32::from_rgb(229, 241, 251), Stroke::new(1.0, Color32::from_rgb(160, 200, 235)), egui::StrokeKind::Inside);
    }
    paint(ui.painter(), egui::Rect::from_center_size(pos2(r.center().x, r.top() + 18.0), vec2(24.0, 24.0)), icon, true);
    ui.painter().text(pos2(r.center().x, r.top() + 34.0), egui::Align2::CENTER_TOP, name, egui::FontId::proportional(10.5), Color32::from_rgb(30, 30, 30));
    resp.on_hover_text(tip).clicked()
}

fn check(p: &egui::Painter, c: Pos2) {
    p.add(egui::Shape::line(vec![c + vec2(-10.0, 0.0), c + vec2(-3.0, 8.0), c + vec2(11.0, -9.0)], Stroke::new(4.0, Color32::from_rgb(30, 150, 60))));
}

/// The confirmation corner.
pub(super) fn corner(ui: &mut egui::Ui, dwg: &mut Dwg, area: egui::Rect) {
    let r = egui::Rect::from_min_size(pos2(area.right() - 56.0, area.top() + 12.0), vec2(44.0, 40.0));
    let resp = ui.interact(r, egui::Id::new("format_corner"), Sense::click());
    ui.painter().rect(r, 4.0, if resp.hovered() { Color32::from_rgb(222, 240, 226) } else { Color32::from_rgb(244, 246, 248) }, Stroke::new(1.0, Color32::from_rgb(150, 190, 160)), egui::StrokeKind::Inside);
    check(ui.painter(), r.center());
    if resp.on_hover_text("Exit Sheet Format").clicked() {
        dwg.edit_format(false);
    }
}

/// PropertyManager with nothing chosen.
pub(super) fn properties(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad) {
    let mut reset = false;
    let s = dwg.d.sheet_mut();
    group_opt(ui, "Sheet Format", |ui| {
        ui.checkbox(&mut s.title.border, "Border");
        ui.add_enabled_ui(s.title.border, |ui| ui.checkbox(&mut s.title.zones, "Zones"));
        let mut m = s.margin();
        let was = m;
        mm_field(ui, "Margin", &mut m, 0.0);
        if m != was {
            let small = s.paper.size().min_element() / 4.0;
            s.refit(|s| s.title.margin = Some(m.clamp(0.0, small)));
        }
        reset = ui.button("Back to the standard one").clicked();
    });
    title_fields(ui, s);
    let mut all = false;
    group_opt(ui, "Use This Title Block", |ui| {
        all = ui.add_enabled(dwg.d.sheets.len() > 1, egui::Button::new("On all sheets")).on_hover_text("The other sheets of this drawing get the same lines, texts and pictures").clicked();
        if let Some(there) = pictures::has_default() {
            if ui.button("For new drawings").on_hover_text("New drawings begin with it, on any size of paper: with its pictures, company and notes, but not the title and number of this one").clicked() {
                cad.set_status(match pictures::keep_default(&dwg.d) {
                    Ok(()) => "New drawings begin with this title block.".into(),
                    Err(e) => format!("Save failed: {e}"),
                });
            }
            if there && ui.button("New drawings: the standard one").clicked() {
                pictures::forget_default();
                cad.set_status("New drawings begin with the standard title block.");
            }
        }
    });
    if all {
        let front = dwg.d.sheet().clone();
        for s in &mut dwg.d.sheets {
            let paper = s.paper;
            (s.paper, s.format) = (front.paper, front.format.clone());
            let (size, own) = (&front.title, &mut s.title);
            (own.border, own.zones, own.margin, own.shown) = (size.border, size.zones, size.margin, true);
            s.refit(|s| s.paper = paper);
        }
        cad.set_status(format!("The title block is on all {} sheets.", dwg.d.sheets.len()));
    }
    let s = dwg.d.sheet_mut();
    if reset {
        s.title.margin = None;
        s.title.border = true;
        s.format = None;
        dwg.edit_format(true);
    }
}

/// PropertyManager of a line or text.
pub(super) fn item_properties(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad, i: Item) {
    let chosen = dwg.sel.len();
    if chosen > 1 {
        many(ui, dwg);
        return;
    }
    let shown = match &i.kind {
        Kind::Note { text, .. } => {
            let mass = dwg.mass.map_or(0.0, |m| m.1);
            let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass, format: true, models: &dwg.models };
            text.contains("$PRP").then(|| expand(text, &|n| layout::property(&src, dwg.d.sheet(), n)))
        }
        _ => None,
    };
    let named = if let Kind::Picture { image, .. } = &i.kind { dwg.d.pictures.iter().find(|p| p.id == *image).map(|p| p.name.clone()) } else { None };
    let (standard, focus) = (dwg.d.text, std::mem::take(&mut dwg.focus));
    let Some(it) = dwg.d.sheet_mut().item_mut(i.id) else { return };
    match &mut it.kind {
        Kind::Note { text, size, look, .. } => {
            group_opt(ui, "Note", |ui| {
                let id = egui::Id::new(("format_note", i.id));
                let out = egui::TextEdit::multiline(text).id(id).desired_rows(3).desired_width(f32::INFINITY).show(ui);
                if focus {
                    out.response.request_focus();
                    let mut st = out.state;
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                    st.cursor.set_char_range(Some(all));
                    st.store(ui.ctx(), id);
                }
                ui.menu_button("Link to Property...", |ui| {
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        for (name, label) in PROPS {
                            if crate::icons::menu_item(ui, label).clicked() {
                                if text == "NOTE" {
                                    text.clear();
                                }
                                text.push_str(&prop(name));
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(t) = &shown {
                    let t = if t.trim().is_empty() { "(empty)" } else { t };
                    ui.label(egui::RichText::new(format!("Shows: {t}")).weak());
                }
            });
            group_opt(ui, "Text Format", |ui| {
                let mut h = if *size > 0.0 { *size } else { standard };
                let was = h;
                mm_field(ui, "Height", &mut h, 0.3);
                if h != was {
                    *size = h;
                }
                ui.horizontal(|ui| {
                    for (v, name) in [(0.0, "Left"), (0.5, "Center"), (1.0, "Right")] {
                        ui.selectable_value(&mut look.align, v, name);
                    }
                });
                mm_field(ui, "Max. width", &mut look.width, 0.0);
                ui.label(egui::RichText::new("Wider text is made smaller. 0: never.").weak());
            });
        }
        Kind::Picture { size, .. } => group_opt(ui, "Picture", |ui| {
            if let Some(n) = &named {
                ui.label(egui::RichText::new(n).weak());
            }
            let (was, mut now) = (*size, *size);
            mm_field(ui, "Width", &mut now.x, 0.5);
            mm_field(ui, "Height", &mut now.y, 0.5);
            // Its proportions stay.
            let k = if now.x != was.x { now.x / was.x } else { now.y / was.y };
            if k != 1.0 && k.is_finite() && k > 0.0 {
                *size = was * k;
            }
        }),
        Kind::Line { style, .. } => group_opt(ui, "Line", |ui| pick(ui, "format_line", style, &LineStyle::ALL.map(|s| (s, s.label().to_string())))),
        _ => {}
    }
    group_opt(ui, "Position", |ui| {
        let line = match &mut it.kind {
            Kind::Line { pts, .. } if pts.len() == 2 => Some(pts),
            _ => None,
        };
        num_field(ui, "X", &mut it.pos.x, 0.5, -500.0..=2000.0, "mm");
        num_field(ui, "Y", &mut it.pos.y, 0.5, -500.0..=2000.0, "mm");
        if let Some(pts) = line {
            let mut end = it.pos + pts[1];
            num_field(ui, "End X", &mut end.x, 0.5, -500.0..=2000.0, "mm");
            num_field(ui, "End Y", &mut end.y, 0.5, -500.0..=2000.0, "mm");
            pts[1] = end - it.pos;
        }
    });
    if ui.button("Delete").clicked() {
        delete(dwg);
    }
}

/// PropertyManager of several lines and texts.
fn many(ui: &mut egui::Ui, dwg: &mut Dwg) {
    let ids: Vec<u32> = dwg.sel.iter().filter_map(|o| if let Owner::Item(id) = o { Some(*id) } else { None }).collect();
    group_opt(ui, "Selection", |ui| {
        ui.label(format!("{} lines and texts", ids.len()));
        let s = dwg.d.sheet_mut();
        let height = ids.iter().find_map(|id| if let Some(Kind::Note { size, .. }) = s.item(*id).map(|i| &i.kind) { Some(*size) } else { None });
        if let Some(was) = height {
            let mut h = was;
            mm_field(ui, "Height", &mut h, 0.3);
            if h != was {
                for id in &ids {
                    if let Some(Kind::Note { size, .. }) = s.item_mut(*id).map(|i| &mut i.kind) {
                        *size = h;
                    }
                }
            }
        }
        let style = ids.iter().find_map(|id| if let Some(Kind::Line { style, .. }) = s.item(*id).map(|i| &i.kind) { Some(*style) } else { None });
        if let Some(was) = style {
            let mut st = was;
            pick(ui, "format_lines", &mut st, &LineStyle::ALL.map(|x| (x, x.label().to_string())));
            if st != was {
                for id in &ids {
                    if let Some(Kind::Line { style, .. }) = s.item_mut(*id).map(|i| &mut i.kind) {
                        *style = st;
                    }
                }
            }
        }
    });
    if ui.button("Delete").clicked() {
        delete(dwg);
    }
}

/// A line has handles at its points, if it is not a circle.
fn points(i: &Item) -> Vec<DVec2> {
    match &i.kind {
        Kind::Line { pts, .. } if pts.len() < 20 => pts.iter().map(|p| i.pos + *p).collect(),
        Kind::Picture { size, .. } => vec![i.pos, i.pos + DVec2::X * size.x, i.pos + *size, i.pos + DVec2::Y * size.y],
        _ => vec![],
    }
}

/// The handle of the chosen line under the mouse.
pub(super) fn point_at(dwg: &Dwg, q: DVec2) -> Option<(u32, usize)> {
    let [Owner::Item(id)] = dwg.sel[..] else { return None };
    let pts = points(dwg.d.sheet().item(id)?);
    let n = (0..pts.len()).min_by(|a, b| pts[*a].distance(q).total_cmp(&pts[*b].distance(q)))?;
    (pts[n].distance(q) < 7.0 / dwg.zoom).then_some((id, n))
}

pub(super) fn move_point(dwg: &mut Dwg, id: u32, n: usize, q: DVec2) {
    let mut q = snap(dwg, q, Some(id));
    let Some(i) = dwg.d.sheet_mut().item_mut(id) else { return };
    if let Kind::Picture { size, .. } = &mut i.kind {
        // The corner across from it stays, and so do its proportions.
        let corner = |k: usize| i.pos + DVec2::new(if k == 1 || k == 2 { size.x } else { 0.0 }, if k >= 2 { size.y } else { 0.0 });
        let still = corner((n + 2) % 4);
        let k = ((q - still).abs() / *size).max_element().max(1.0 / size.min_element().max(1e-6));
        let new = *size * k;
        i.pos = DVec2::new(if n == 0 || n == 3 { still.x - new.x } else { still.x }, if n < 2 { still.y - new.y } else { still.y });
        *size = new;
        return;
    }
    let Kind::Line { pts, .. } = &mut i.kind else { return };
    if pts.len() == 2 {
        let other = i.pos + pts[1 - n];
        // Nearly level or upright lines become so.
        q = super::ui::straight(other, q);
    }
    let closed = pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-9;
    let last = pts.len() - 1;
    pts[n] = q - i.pos;
    if closed && (n == 0 || n == last) {
        pts[0] = q - i.pos;
        pts[last] = q - i.pos;
    }
    // The place is that of the first point.
    let d = pts[0];
    i.pos += d;
    pts.iter_mut().for_each(|p| *p -= d);
}

/// An end of another line near the mouse, or else a place on one; the border
/// counts too.
pub(super) fn snap(dwg: &Dwg, q: DVec2, but: Option<u32>) -> DVec2 {
    let reach = 7.0 / dwg.zoom;
    let s = dwg.d.sheet();
    let mut lines: Vec<Vec<DVec2>> = s.format.iter().flatten().filter(|i| Some(i.id) != but).map(points).collect();
    if s.title.border {
        let (lo, hi) = (DVec2::splat(s.margin()), s.paper.size() - DVec2::splat(s.margin()));
        lines.push(vec![lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y), lo]);
    }
    let near = |it: &mut dyn Iterator<Item = DVec2>| it.min_by(|a, b| a.distance(q).total_cmp(&b.distance(q))).filter(|p| p.distance(q) < reach);
    if let Some(p) = near(&mut lines.iter().flatten().copied()) {
        return p;
    }
    let foot = |a: DVec2, b: DVec2| a + (b - a) * ((q - a).dot(b - a) / (b - a).length_squared().max(1e-18)).clamp(0.0, 1.0);
    near(&mut lines.iter().flat_map(|l| l.windows(2)).map(|w| foot(w[0], w[1]))).unwrap_or(q)
}

/// Lines of their own from point to point.
pub(super) fn add_lines(dwg: &mut Dwg, pts: Vec<DVec2>) {
    for w in pts.windows(2).filter(|w| w[0].distance(w[1]) > 1e-9) {
        let style = dwg.style;
        add(dwg, None, w[0], Kind::Line { pts: vec![DVec2::ZERO, w[1] - w[0]], style });
    }
    dwg.sel.clear();
}

/// What lies inside a frame.
pub(super) fn inside(laid: &layout::Laid, a: DVec2, b: DVec2) -> Vec<Owner> {
    let (lo, hi) = (a.min(b), a.max(b));
    let fits = |q: &DVec2| q.cmpge(lo).all() && q.cmple(hi).all();
    let mut all: Vec<(Owner, bool)> = vec![];
    let mut note = |o: Owner, ok: bool| match all.iter_mut().find(|x| x.0 == o) {
        Some(x) => x.1 &= ok,
        None => all.push((o, ok)),
    };
    for (o, prim) in &laid.prims {
        if let Prim::Line { pts, .. } = prim {
            note(*o, pts.iter().all(fits));
        }
    }
    for (o, x, y) in &laid.boxes {
        note(*o, fits(x) && fits(y));
    }
    all.into_iter().filter(|x| x.1 && matches!(x.0, Owner::Item(_))).map(|x| x.0).collect()
}

/// Handles, and the frame that is being drawn.
pub(super) fn marks(p: &egui::Painter, dwg: &Dwg, at: Option<DVec2>, px: &dyn Fn(DVec2) -> Pos2) {
    if let [Owner::Item(id)] = dwg.sel[..] {
        for q in dwg.d.sheet().item(id).map(points).unwrap_or_default() {
            p.rect(egui::Rect::from_center_size(px(q), vec2(7.0, 7.0)), 0.0, Color32::WHITE, Stroke::new(1.5, BLUE), egui::StrokeKind::Middle);
        }
    }
    if let (Some(Drag::Frame(a)), Some(b)) = (dwg.drag, at) {
        p.rect(egui::Rect::from_two_pos(px(a), px(b)), 0.0, Color32::from_rgba_unmultiplied(0, 120, 255, 24), Stroke::new(1.0, BLUE), egui::StrokeKind::Middle);
    }
    let tool = matches!(dwg.tool, Tool::Line | Tool::Rectangle | Tool::Circle);
    if let (true, Some(q)) = (tool || matches!(dwg.drag, Some(Drag::Point(..))), at) {
        let but = if let Some(Drag::Point(id, _)) = dwg.drag { Some(id) } else { None };
        let s = snap(dwg, q, but);
        if s != q {
            p.circle_stroke(px(s), 4.0, Stroke::new(1.5, Color32::from_rgb(255, 128, 0)));
        }
    }
}
