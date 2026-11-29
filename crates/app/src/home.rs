//! Start page, shown while no document is open.

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke, TextureHandle, TextureOptions, pos2, vec2};

use crate::commands;
use crate::icons::{Icon, icon_button};
use crate::state::Cad;
use crate::titlebar::{self, TitleBar};

const LOGO: &[u8] = include_bytes!("../assets/home_logo.png");
const MENU_BANNER: &[u8] = include_bytes!("../assets/menu_banner.png");
const BANNER: &[u8] = include_bytes!("../assets/home_banner.png");

/// The pixels of a PNG, and its size.
pub fn decode(png: &[u8]) -> Option<(Vec<u8>, [usize; 2])> {
    let img = Image::from_buffer(png, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::MAIN_WORLD).ok()?;
    let size = [img.width() as usize, img.height() as usize];
    Some((img.data.filter(|d| d.len() == size[0] * size[1] * 4)?, size))
}

/// A built-in picture, uploaded the first time it is needed.
fn picture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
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
                    if ui.button("New...                Ctrl+N").clicked() {
                        commands::new_doc(cad);
                        ui.close();
                    }
                    if ui.button("Open...               Ctrl+O").clicked() {
                        commands::open_doc(cad);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        *quit = true;
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard Shortcuts / About").clicked() {
                        cad.about = true;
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
            titlebar::controls(ui, bar, "");
        });
    });
}

/// Logo, banner and version, centered over a light gradient.
pub fn page(ui: &mut egui::Ui, cad: &mut Cad) {
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter_at(area);
    let (top, bottom) = (Color32::from_rgb(234, 234, 235), Color32::from_rgb(246, 246, 246));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(area.left_top(), top);
    mesh.colored_vertex(area.right_top(), top);
    mesh.colored_vertex(area.right_bottom(), bottom);
    mesh.colored_vertex(area.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));

    let (Some(logo), Some(banner)) = (picture(ui.ctx(), "logo", LOGO), picture(ui.ctx(), "banner", BANNER)) else {
        return;
    };
    // Everything is measured against the width of the whole group.
    let w = (area.width() * 0.6).clamp(200.0, 820.0);
    let (ls, bs) = (logo.size_vec2(), banner.size_vec2());
    let logo_size = vec2(0.19, 0.19 * ls.y / ls.x) * w;
    let banner_size = vec2(0.77, 0.77 * bs.y / bs.x) * w;
    let left = area.center().x - w / 2.0;
    let mid = area.center().y - 0.04 * w;
    let logo_rect = egui::Rect::from_min_size(pos2(left, mid - logo_size.y / 2.0), logo_size);
    let banner_rect = egui::Rect::from_min_size(pos2(left + w - banner_size.x, mid - banner_size.y / 2.0), banner_size);
    let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(logo.id(), logo_rect, uv, Color32::WHITE);
    painter.image(banner.id(), banner_rect, uv, Color32::WHITE);
    // Version, under the right end of the banner.
    let gray = Color32::from_rgb(115, 115, 117);
    let format = egui::TextFormat { font_id: FontId::proportional(0.045 * w), color: gray, italics: true, ..Default::default() };
    let version = painter.layout_job(egui::text::LayoutJob::single_section(env!("CARGO_PKG_VERSION").to_string(), format));
    painter.galley(pos2(banner_rect.right() - version.size().x, banner_rect.bottom() + 0.015 * w), version, gray);

    let y = area.center().y + 0.17 * w;
    for (x, text, new) in [(-70.0, "New Part", true), (70.0, "Open...", false)] {
        let r = egui::Rect::from_center_size(pos2(area.center().x + x, y), vec2(124.0, 30.0));
        let resp = ui.interact(r, egui::Id::new(("home_button", text)), egui::Sense::click());
        let fill = if resp.hovered() { Color32::from_rgb(229, 241, 251) } else { Color32::from_rgb(250, 250, 251) };
        let line = if resp.hovered() { Color32::from_rgb(0, 102, 204) } else { Color32::from_rgb(190, 193, 199) };
        painter.rect(r, 3.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
        painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.5), Color32::from_rgb(45, 48, 54));
        if resp.clicked() {
            if new {
                commands::new_doc(cad);
            } else {
                commands::open_doc(cad);
            }
        }
    }
}
