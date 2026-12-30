//! Start page, shown while no document is open.

use std::path::PathBuf;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke, TextureHandle, TextureOptions, pos2, vec2};

use crate::commands;
use crate::icons::{Icon, icon_button, paint};
use crate::recent::{self, Entry, Kind};
use crate::state::Cad;
use crate::titlebar::{self, TitleBar};

const MENU_BANNER: &[u8] = include_bytes!("../assets/menu_banner.png");
pub const BANNER: &[u8] = include_bytes!("../assets/home_banner.png");

/// The pixels of a PNG, and its size.
pub fn decode(png: &[u8]) -> Option<(Vec<u8>, [usize; 2])> {
    let img = Image::from_buffer(png, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::MAIN_WORLD).ok()?;
    let size = [img.width() as usize, img.height() as usize];
    Some((img.data.filter(|d| d.len() == size[0] * size[1] * 4)?, size))
}

/// A built-in picture, uploaded the first time it is needed.
pub fn picture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
    let id = egui::Id::new(("home_picture", name));
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(t);
    }
    let (data, size) = decode(png)?;
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &data);
    let t = ctx.load_texture(name, pixels, TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        d.insert_temp(id, t.clone());
    });
    Some(t)
}

/// The banner at the left end of the menu bar.
pub fn brand(ui: &mut egui::Ui, bar: &mut TitleBar) {
    if crate::mac::MAC && !bar.fullscreen {
        // The window's own buttons.
        let (r, _) = ui.allocate_exact_size(vec2(crate::mac::BUTTONS, 22.0), egui::Sense::hover());
        titlebar::drag_area(ui, bar, r, "buttons_drag");
    }
    let (r, _) = ui.allocate_exact_size(vec2(156.0, 22.0), egui::Sense::hover());
    titlebar::drag_area(ui, bar, r, "brand_drag");
    if let Some(t) = picture(ui.ctx(), "menu_banner", MENU_BANNER) {
        let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(t.id(), egui::Rect::from_center_size(r.center(), vec2(148.0, 14.0)), uv, Color32::WHITE);
    }
}

/// The menu bar without the commands that need a document.
pub fn menu_bar(ui: &mut egui::Ui, cad: &mut Cad, bar: &mut TitleBar, quit: &mut bool) {
    egui::Panel::top("home_menubar").frame(egui::Frame::new().fill(Color32::from_rgb(232, 234, 238)).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            brand(ui, bar);
            ui.separator();
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                ui.menu_button("File", |ui| {
                    if crate::icons::menu_item(ui, "New Part...           Ctrl+N").clicked() {
                        commands::new_doc(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "New Assembly...").clicked() {
                        crate::assembly::new_assembly(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Open...               Ctrl+O").clicked() {
                        commands::open_doc(cad);
                        ui.close();
                    }
                    recent_menu(ui, &mut cad.open_next);
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "Exit").clicked() {
                        *quit = true;
                    }
                });
                if !crate::platform::WEB {
                    ui.menu_button("Tools", |ui| {
                        if crate::icons::menu_item(ui, "AI Assistant").clicked() {
                            cad.ai_open = true;
                            cad.ai_focus = true;
                            ui.close();
                        }
                        if crate::icons::menu_item(ui, "AI Assistant Settings...").clicked() {
                            cad.ai_settings = true;
                            ui.close();
                        }
                        if crate::icons::menu_item(ui, "AI Access (MCP)...").clicked() {
                            cad.mcp_open = true;
                            ui.close();
                        }
                        if crate::plugins::has_home_items() {
                            ui.menu_button("       Plugins", |ui| {
                                crate::plugins::home_menu_items(ui);
                            });
                        }
                        crate::profiles::menu(ui, cad);
                        crate::lang::menu(ui);
                    if crate::icons::menu_item(ui, "Customize...").clicked() {
                        crate::shortcuts::open(cad);
                        ui.close();
                    }
                        if crate::icons::menu_item(ui, "Options...").clicked() {
                            crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
                            ui.close();
                        }
                    });
                }
                ui.menu_button("Help", |ui| {
                    if crate::icons::menu_item(ui, "Keyboard Shortcuts...").clicked() {
                        cad.shortcuts = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "About Mendy CAD...").clicked() {
                        cad.about = true;
                        ui.close();
                    }
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "AI Skills...").clicked() {
                        cad.mcp_open = true;
                        ui.close();
                    }
                });
            });
            ui.separator();
            if icon_button(ui, Icon::New, 18.0, None, false, true, "New (Ctrl+N)").clicked() {
                commands::new_doc(cad);
            }
            if icon_button(ui, Icon::Open, 18.0, None, false, true, "Open (Ctrl+O)").clicked() {
                commands::open_doc(cad);
            }
            #[cfg(not(target_arch = "wasm32"))]
            crate::ai::toggle(ui, cad);
            titlebar::controls(ui, bar, cad, "");
        });
    });
}

/// File > Open Recent
pub fn recent_menu(ui: &mut egui::Ui, open: &mut Option<PathBuf>) {
    if crate::platform::WEB {
        crate::stored::recent_menu(ui);
        return;
    }
    let list = recent::entries();
    if list.is_empty() {
        return;
    }
    crate::icons::submenu(ui, Icon::Open, "Open Recent", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for e in list.iter().filter(|e| !e.missing).take(10) {
            let (r, resp) = ui.allocate_exact_size(vec2(270.0, 28.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 2.0, Color32::from_rgb(214, 230, 248));
            }
            paint(ui.painter(), egui::Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(20.0, 20.0)), e.kind.icon(), true);
            let name = fit(ui, &e.name(), 12.5, INK, 224.0);
            ui.painter().galley(pos2(r.left() + 34.0, r.center().y - name.size().y / 2.0), name, INK);
            if resp.on_hover_text(e.path.display().to_string()).clicked() {
                *open = Some(e.path.clone());
                ui.close();
            }
        }
        ui.separator();
        if crate::icons::menu_item(ui, "Clear List").clicked() {
            recent::clear();
            ui.close();
        }
    });
}

const INK: Color32 = Color32::from_rgb(38, 42, 50);
const FAINT: Color32 = Color32::from_rgb(120, 126, 137);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);

/// One line of text, shortened to fit.
fn fit(ui: &egui::Ui, text: &str, size: f32, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

/// The start page: the banner, what to begin with, and what there was lately.
pub fn page(ui: &mut egui::Ui, cad: &mut Cad) {
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter_at(area);
    let (top, bottom) = (Color32::from_rgb(232, 234, 239), Color32::from_rgb(249, 249, 251));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(area.left_top(), top);
    mesh.colored_vertex(area.right_top(), top);
    mesh.colored_vertex(area.right_bottom(), bottom);
    mesh.colored_vertex(area.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
    let list = recent::entries();
    // In the browser, the documents kept there.
    let kept = if crate::platform::WEB { crate::stored::list() } else { vec![] };
    if list.is_empty() && kept.is_empty() {
        let w = (area.width() * 0.6).clamp(200.0, 820.0);
        hero(ui, pos2(area.center().x, area.center().y - 0.04 * w), w);
        begin(ui, cad, pos2(area.center().x, area.center().y + 0.19 * w));
        return;
    }
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
    egui::ScrollArea::vertical().id_salt("home_scroll").auto_shrink([false, false]).show(&mut body, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let full = ui.available_width();
        let w = (full * 0.42).clamp(200.0, 520.0);
        let (head, _) = ui.allocate_exact_size(vec2(full, 0.42 * w + 92.0), egui::Sense::hover());
        hero(ui, pos2(head.center().x, head.top() + 0.21 * w), w);
        begin(ui, cad, pos2(head.center().x, head.bottom() - 48.0));
        let wide = (full - 48.0).min(1240.0);
        let left = ui.max_rect().left() + (full - wide) / 2.0;
        if !kept.is_empty() {
            crate::stored::home_list(ui, &kept, left, wide);
        } else {
            let shown = filters(ui, &list, left, wide);
            cards(ui, cad, &shown, left, wide);
        }
        ui.add_space(28.0);
    });
}

/// The banner and version around a place, `w` wide.
pub fn hero(ui: &egui::Ui, mid: egui::Pos2, w: f32) {
    let painter = ui.painter();
    let Some(banner) = picture(ui.ctx(), "banner", BANNER) else { return };
    let bs = banner.size_vec2();
    let banner_size = vec2(0.86, 0.86 * bs.y / bs.x) * w;
    let banner_rect = egui::Rect::from_center_size(mid, banner_size);
    let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(banner.id(), banner_rect, uv, Color32::WHITE);
    // Version, under the right end of the banner.
    let gray = Color32::from_rgb(115, 115, 117);
    let format = egui::TextFormat { font_id: FontId::proportional(0.045 * w), color: gray, italics: true, ..Default::default() };
    let version = painter.layout_job(egui::text::LayoutJob::single_section(env!("CARGO_PKG_VERSION").to_string(), format));
    painter.galley(pos2(banner_rect.right() - version.size().x, banner_rect.bottom() + 0.015 * w), version, gray);
}

/// New Part, New Assembly and Open, centered at a place.
fn begin(ui: &egui::Ui, cad: &mut Cad, mid: egui::Pos2) {
    let size = vec2(158.0, 44.0);
    for (i, (text, icon)) in [("New Part", Icon::Part), ("New Assembly", Icon::Assembly), ("Open...", Icon::Open)].into_iter().enumerate() {
        let r = egui::Rect::from_center_size(pos2(mid.x + (i as f32 - 1.0) * (size.x + 14.0), mid.y), size);
        let resp = ui.interact(r, egui::Id::new(("home_button", text)), egui::Sense::click());
        let hot = resp.hovered();
        let (fill, line) = if hot { (Color32::from_rgb(236, 245, 254), ACCENT) } else { (Color32::WHITE, Color32::from_rgb(205, 209, 217)) };
        shadow(ui, r, if hot { 2 } else { 1 });
        ui.painter().rect(r, 7.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
        let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(14.0), INK);
        let x = r.center().x - (g.size().x + 34.0) / 2.0;
        paint(ui.painter(), egui::Rect::from_center_size(pos2(x + 12.0, r.center().y), vec2(26.0, 26.0)), icon, true);
        ui.painter().galley(pos2(x + 34.0, r.center().y - g.size().y / 2.0), g, INK);
        if resp.clicked() {
            match i {
                0 => commands::new_doc(cad),
                1 => crate::assembly::new_assembly(cad),
                _ => commands::open_doc(cad),
            }
        }
    }
}

fn shadow(ui: &egui::Ui, r: egui::Rect, strength: u8) {
    let s = egui::Shadow { offset: [0, 1 + strength as i8], blur: 5 + 5 * strength, spread: 0, color: Color32::from_black_alpha(10 + 9 * strength) };
    ui.painter().add(s.as_shape(r, 8.0));
}

/// The heading of the list, and which kinds to show.
fn filters(ui: &mut egui::Ui, list: &[Entry], left: f32, wide: f32) -> Vec<Entry> {
    let id = egui::Id::new("recent_filter");
    let mut now = ui.ctx().data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::hover());
    let y = bar.top() + 18.0;
    crate::ui::bold(ui.painter(), pos2(left, y), "Recent", 18.0, INK);
    let kinds = [None, Some(Kind::Part), Some(Kind::Assembly), Some(Kind::Drawing)];
    let mut x = left + wide;
    for (i, k) in kinds.iter().enumerate().rev() {
        let n = list.iter().filter(|e| k.is_none_or(|k| e.kind == k)).count();
        let text = match k {
            None => format!("All  {n}"),
            Some(Kind::Part) => format!("Parts  {n}"),
            Some(Kind::Assembly) => format!("Assemblies  {n}"),
            Some(Kind::Drawing) => format!("Drawings  {n}"),
        };
        let on = now == i;
        let color = if on { Color32::WHITE } else { INK };
        let g = ui.painter().layout_no_wrap(text, FontId::proportional(12.5), color);
        let icon = if k.is_some() { 22.0 } else { 0.0 };
        let r = egui::Rect::from_min_max(pos2(x - g.size().x - icon - 22.0, y - 14.0), pos2(x, y + 14.0));
        let resp = ui.interact(r, id.with(i), egui::Sense::click());
        let fill = if on { ACCENT } else if resp.hovered() { Color32::from_rgb(222, 234, 248) } else { Color32::from_rgb(240, 242, 246) };
        ui.painter().rect(r, 14.0, fill, Stroke::new(1.0, if on { ACCENT } else { Color32::from_rgb(208, 212, 220) }), egui::StrokeKind::Inside);
        if let Some(k) = k {
            paint(ui.painter(), egui::Rect::from_center_size(pos2(r.left() + 20.0, y), vec2(17.0, 17.0)), k.icon(), true);
        }
        ui.painter().galley(pos2(r.left() + 11.0 + icon, y - g.size().y / 2.0), g, color);
        if resp.clicked() {
            now = i;
            ui.ctx().data_mut(|d| {
                d.insert_temp(id, i);
            });
        }
        x = r.left() - 8.0;
    }
    list.iter().filter(|e| kinds[now].is_none_or(|k| e.kind == k)).cloned().collect()
}

fn cards(ui: &mut egui::Ui, cad: &mut Cad, list: &[Entry], left: f32, wide: f32) {
    const GAP: f32 = 18.0;
    if list.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 90.0), egui::Sense::hover());
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Nothing of this kind was opened lately.", FontId::proportional(13.5), FAINT);
        return;
    }
    let columns = ((wide + GAP) / (214.0 + GAP)).floor().max(1.0);
    let w = ((wide + GAP) / columns - GAP).min(300.0);
    let high = w * recent::H as f32 / recent::W as f32;
    for row in list.chunks(columns as usize) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), high + 60.0 + GAP), egui::Sense::hover());
        for (i, e) in row.iter().enumerate() {
            let min = pos2(left + i as f32 * (w + GAP), r.top());
            if ui.is_rect_visible(r) {
                card(ui, cad, e, egui::Rect::from_min_size(min, vec2(w, high + 60.0)), high);
            }
        }
    }
}

fn card(ui: &mut egui::Ui, cad: &mut Cad, e: &Entry, r: egui::Rect, high: f32) {
    let id = egui::Id::new(("recent_card", &e.path));
    let resp = ui.interact(r, id, egui::Sense::click());
    let cross = egui::Rect::from_center_size(pos2(r.right() - 16.0, r.top() + 16.0), vec2(22.0, 22.0));
    let over = ui.rect_contains_pointer(r);
    let x = ui.interact(cross, id.with("x"), egui::Sense::click());
    shadow(ui, r, if over { 3 } else { 1 });
    let p = ui.painter_at(r.expand(1.0));
    p.rect_filled(r, 8.0, Color32::WHITE);
    let image = egui::Rect::from_min_size(r.min, vec2(r.width(), high));
    let round = egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
    match thumbnail(ui.ctx(), e) {
        Some(t) => {
            let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let tint = if e.missing { Color32::from_white_alpha(90) } else { Color32::WHITE };
            p.add(egui::epaint::RectShape::filled(image, round, tint).with_texture(t.id(), uv));
        }
        None => {
            p.rect_filled(image, round, Color32::from_rgb(236, 239, 244));
            paint(&p, egui::Rect::from_center_size(image.center(), vec2(64.0, 64.0)), e.kind.icon(), true);
        }
    }
    // The color of its kind, under the picture.
    p.rect_filled(egui::Rect::from_min_size(image.left_bottom(), vec2(r.width(), 3.0)), 0.0, if e.missing { Color32::LIGHT_GRAY } else { e.kind.color() });
    paint(&p, egui::Rect::from_center_size(pos2(r.left() + 26.0, r.bottom() - 28.0), vec2(30.0, 30.0)), e.kind.icon(), !e.missing);
    let room = r.width() - 62.0;
    let name = fit(ui, &e.name(), 14.0, if e.missing { FAINT } else { INK }, room);
    p.galley(pos2(r.left() + 50.0, r.bottom() - 49.0), name, INK);
    let detail = if e.missing { "Moved or deleted".to_string() } else { format!("{} · {}", e.kind.label(), recent::ago(e.time)) };
    let detail = fit(ui, &detail, 11.5, if e.missing { Color32::from_rgb(190, 60, 50) } else { FAINT }, room);
    p.galley(pos2(r.left() + 50.0, r.bottom() - 27.0), detail, FAINT);
    p.rect_stroke(r, 8.0, Stroke::new(if over { 1.5 } else { 1.0 }, if over { ACCENT } else { Color32::from_rgb(214, 218, 226) }), egui::StrokeKind::Inside);
    if over {
        p.circle_filled(cross.center(), 10.0, if x.hovered() { Color32::from_rgb(214, 60, 50) } else { Color32::from_white_alpha(225) });
        let pen = Stroke::new(1.6, if x.hovered() { Color32::WHITE } else { INK });
        for s in [1.0, -1.0] {
            p.line_segment([cross.center() + vec2(-3.5, -3.5 * s), cross.center() + vec2(3.5, 3.5 * s)], pen);
        }
    }
    let mut gone = x.on_hover_text("Remove from this list (the file stays)").clicked();
    if resp.clicked() && !gone {
        cad.open_next = Some(e.path.clone());
    }
    resp.context_menu(|ui| {
        if crate::icons::menu_item(ui, "Open").clicked() {
            cad.open_next = Some(e.path.clone());
            ui.close();
        }
        if crate::icons::menu_item(ui, "Copy Path").clicked() {
            ui.ctx().copy_text(e.path.display().to_string());
            ui.close();
        }
        if crate::icons::menu_item(ui, "Remove from List").clicked() {
            gone = true;
            ui.close();
        }
        ui.separator();
        if crate::icons::menu_item(ui, "Clear List").clicked() {
            recent::clear();
            ui.close();
        }
    });
    resp.on_hover_text(format!("{}\n{}", e.path.display(), e.folder()));
    if gone {
        recent::remove(&e.path);
    }
}

/// The picture of a document, uploaded when it is new.
fn thumbnail(ctx: &egui::Context, e: &Entry) -> Option<TextureHandle> {
    // It was drawn anew if the document was opened or saved since.
    let id = egui::Id::new(("recent_picture", &e.path, e.time.to_bits()));
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return t;
    }
    let t = recent::picture(&e.path).map(|b| ctx.load_texture(e.name(), egui::ColorImage::from_rgb([recent::W, recent::H], &b), TextureOptions::LINEAR));
    ctx.data_mut(|d| {
        d.insert_temp(id, t.clone());
    });
    t
}
