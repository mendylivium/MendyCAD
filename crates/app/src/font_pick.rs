//! Choosing a font: typed to find it, each shown in itself.

use bevy_egui::egui::{self, Color32, FontId, TextureHandle, TextureOptions, pos2, vec2};
use mendy_document::DVec2;
use mendy_document::text::{DEFAULT_FONT, FONTS};

/// Pixels per capital height in the pictures.
const CAP: f64 = 15.0;
const ROW: f32 = 30.0;

/// The name of a font written in that font, as a picture; cached.
fn preview(ctx: &egui::Context, font: &str) -> Option<TextureHandle> {
    let id = egui::Id::new(("font_preview", font));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return t;
    }
    let shown: String = font.chars().take(28).collect();
    let t = raster(&mendy_document::text::sample(font, &shown)).map(|img| ctx.load_texture(format!("font {font}"), img, TextureOptions::LINEAR));
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Fills the outlines (even-odd, so that letters keep their holes), three
/// samples a pixel each way.
fn raster(polys: &[Vec<DVec2>]) -> Option<egui::ColorImage> {
    const S: usize = 3;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in polys.iter().flatten() {
        lo = lo.min(p.x);
        hi = hi.max(p.x);
    }
    if !lo.is_finite() || hi <= lo {
        return None;
    }
    // From above the capitals to below the descenders.
    let (top, bottom) = (1.3, -0.4);
    let w = (((hi - lo) * CAP) as usize + 4).min(420);
    let h = ((top - bottom) * CAP) as usize + 2;
    let mut cover = vec![0u16; w * h];
    let edges: Vec<(DVec2, DVec2)> = polys.iter().flat_map(|p| (0..p.len()).map(move |i| (p[i], p[(i + 1) % p.len()]))).collect();
    let mut xs: Vec<f64> = vec![];
    for sy in 0..h * S {
        let y = top - (sy as f64 + 0.5) / (S as f64 * CAP);
        xs.clear();
        for (a, b) in &edges {
            if (a.y > y) != (b.y > y) {
                let x = a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x);
                xs.push((x - lo) * CAP * S as f64 + 2.0 * S as f64);
            }
        }
        xs.sort_by(f64::total_cmp);
        let row = (sy / S) * w;
        for span in xs.chunks_exact(2) {
            let (from, to) = (span[0].max(0.0) as usize, (span[1].max(0.0) as usize).min(w * S));
            for sx in from..to {
                cover[row + sx / S] += 1;
            }
        }
    }
    let full = (S * S) as f32;
    // White, tinted with the theme's text color when drawn.
    let pixels: Vec<Color32> = cover.into_iter().map(|c| Color32::from_rgba_unmultiplied(255, 255, 255, ((c as f32 / full).min(1.0) * 255.0) as u8)).collect();
    Some(egui::ColorImage::new([w, h], pixels))
}

/// The font field: shows the font; open, it has a box to type in and the
/// fonts that match. True when the font was changed.
pub fn font_picker(ui: &mut egui::Ui, font: &mut String) -> bool {
    pick(ui, font, &[DEFAULT_FONT.to_string()])
}

/// The same, with these fonts first (a plugin's own), then the installed ones.
pub fn font_picker_with(ui: &mut egui::Ui, font: &mut String, first: &[String]) -> bool {
    pick(ui, font, first)
}

fn pick(ui: &mut egui::Ui, font: &mut String, first: &[String]) -> bool {
    let id = ui.id().with("font_picker");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut query = ui.data(|d| d.get_temp::<String>(id.with("q"))).unwrap_or_default();
    let mut changed = false;
    // The chosen font, as a field.
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
    let v = ui.visuals();
    ui.painter().rect(r, 2.0, v.extreme_bg_color, v.widgets.inactive.bg_stroke, egui::StrokeKind::Inside);
    draw_font(ui, r, font);
    let arrow = if open { "⏶" } else { "⏷" };
    ui.painter().text(pos2(r.right() - 10.0, r.center().y), egui::Align2::CENTER_CENTER, arrow, FontId::proportional(11.0), v.text_color());
    let clicked = resp.on_hover_text(font.as_str()).clicked();
    let starting = clicked && !open;
    if starting {
        open = true;
        query.clear();
    } else if clicked {
        open = false;
    }
    if open {
        let edit = ui.add(egui::TextEdit::singleline(&mut query).hint_text("Type to find a font").desired_width(f32::INFINITY));
        if starting {
            edit.request_focus();
        }
        let q = query.trim().to_lowercase();
        let names: Vec<&str> = first.iter().map(String::as_str).chain(FONTS.keys().map(String::as_str).filter(|n| !first.iter().any(|f| f == n))).filter(|n| q.is_empty() || n.to_lowercase().contains(&q)).collect();
        if names.is_empty() {
            ui.label(egui::RichText::new("No font has this in its name.").weak());
        }
        let mut pick: Option<String> = None;
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            pick = names.first().map(|n| n.to_string());
        }
        egui::ScrollArea::vertical().id_salt(id.with("list")).max_height(ROW * 8.0).auto_shrink([false, true]).show_rows(ui, ROW, names.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for n in &names[range] {
                let (r, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
                let on = *n == font.as_str();
                if on || row.hovered() {
                    let v = ui.visuals();
                    ui.painter().rect_filled(r, 2.0, if on { v.selection.bg_fill.gamma_multiply(0.45) } else { v.widgets.hovered.weak_bg_fill });
                }
                draw_font(ui, r, n);
                if row.on_hover_text(*n).clicked() {
                    pick = Some(n.to_string());
                }
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        if let Some(p) = pick {
            changed = *font != p;
            *font = p;
            open = false;
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(id, open);
        d.insert_temp(id.with("q"), query);
    });
    changed
}

/// A font in a row: its name in itself, or in plain letters if it has none.
fn draw_font(ui: &egui::Ui, r: egui::Rect, name: &str) {
    match preview(ui.ctx(), name) {
        Some(t) => {
            let size = t.size_vec2();
            let room = (r.width() - 30.0).max(10.0);
            let w = size.x.min(room);
            let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(w / size.x, 1.0));
            let at = egui::Rect::from_min_size(pos2(r.left() + 6.0, r.center().y - size.y / 2.0), vec2(w, size.y));
            ui.painter().image(t.id(), at, uv, ui.visuals().text_color());
        }
        None => {
            ui.painter().text(pos2(r.left() + 6.0, r.center().y), egui::Align2::LEFT_CENTER, name, FontId::proportional(13.0), ui.visuals().text_color());
        }
    }
}
