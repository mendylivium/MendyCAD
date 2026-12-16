//! Choosing a font: typed to find it, each shown in itself.

use bevy_egui::egui::{self, Color32, FontId, TextureHandle, TextureOptions, pos2, vec2};
use mendy_document::DVec2;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use mendy_document::text::{DEFAULT_FONT, FONTS, add_font, add_font_data, added_fonts, font_exists};

use crate::platform::{self, Opened, Pick};
use crate::state::Cad;

/// A font was added since text was last built.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// The picker that asked for a font file, and the font that came.
static ASKED: Mutex<Option<egui::Id>> = Mutex::new(None);
static ARRIVED: Mutex<Option<String>> = Mutex::new(None);
/// How fonts are named among the files the browser keeps.
pub const KEPT: &str = "font:";

/// True once after a font was added: text is built anew.
pub fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

/// A font file picked with Add Font File: known from now on, by its file's
/// name as the installed ones are, and kept for the next time.
pub fn font_opened(cad: &mut Cad, f: Opened) {
    let file = f.name.clone();
    let name = std::path::Path::new(&file).file_stem().and_then(|s| s.to_str()).unwrap_or("Font").to_string();
    let bytes = match crate::picture_ui::bytes_of(f) {
        Ok(b) => b,
        Err(e) => {
            cad.set_status(format!("{file} could not be read: {e}"));
            return;
        }
    };
    if !add_font_data(&name, bytes.clone()) {
        cad.set_status(format!("{file} is not a font (TrueType .ttf or OpenType .otf)."));
        return;
    }
    keep(&name, &file, &bytes);
    CHANGED.store(true, Ordering::Relaxed);
    *ARRIVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(name.clone());
    cad.set_status(format!("Font {name} added."));
}

/// Keeps an added font: in the app's folder, or in the browser.
fn keep(name: &str, file: &str, bytes: &[u8]) {
    if platform::WEB {
        let n = name.to_string();
        platform::with_host(|h| (h.files_put)(&format!("{KEPT}{name}"), &base64(bytes), Box::new(move |r| {
            if let Err(e) = r {
                bevy::log::warn!("font {n} not kept in the browser: {e}");
            }
        })));
        return;
    }
    let Some(dir) = crate::recent::dir().map(|d| d.join("fonts")) else { return };
    let path = dir.join(file);
    if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, bytes)).is_ok() {
        add_font(name, path);
    }
}

/// At start: the fonts added before, from the app's folder.
pub fn load_kept() {
    let Some(dir) = crate::recent::dir().map(|d| d.join("fonts")) else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let font = p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"));
        if let (true, Some(n)) = (font, p.file_stem().and_then(|s| s.to_str())) {
            add_font(n, p.clone());
        }
    }
}

/// In the browser: the kept fonts that are not known yet, read back.
pub fn load_from_browser(names: &[String]) {
    for key in names {
        let Some(name) = key.strip_prefix(KEPT).map(str::to_string) else { continue };
        if font_exists(&name) {
            continue;
        }
        platform::with_host(|h| (h.files_get)(key, Box::new(move |r| {
            if let Some(data) = r.ok().and_then(|t| unbase64(&t)) {
                if add_font_data(&name, data) {
                    CHANGED.store(true, Ordering::Relaxed);
                    platform::wake();
                }
            }
        })));
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        acc = acc << 6 | B64.iter().position(|&x| x == b)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_both_ways() {
        for n in 0..10 {
            let data: Vec<u8> = (0..n * 7 + n).map(|i| (i * 37 + n) as u8).collect();
            assert_eq!(super::unbase64(&super::base64(&data)).as_deref(), Some(&data[..]));
        }
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
    }
}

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
        // The added fonts after the first ones, then the installed ones.
        let added = added_fonts();
        for n in &added {
            // A picture made before the font came would stay blank.
            let pid = egui::Id::new(("font_preview", n.as_str()));
            if ui.data(|d| d.get_temp::<Option<TextureHandle>>(pid)).is_some_and(|t| t.is_none()) {
                ui.data_mut(|d| d.remove::<Option<TextureHandle>>(pid));
            }
        }
        let mut seen: Vec<&str> = vec![];
        let names: Vec<&str> = first.iter().map(String::as_str).chain(added.iter().map(String::as_str)).chain(FONTS.keys().map(String::as_str)).filter(|n| {
            let new = !seen.contains(n);
            seen.push(n);
            new
        }).filter(|n| q.is_empty() || n.to_lowercase().contains(&q)).collect();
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
        // The browser cannot see the computer's fonts: a font file can be added.
        let add = ui.button("Add Font File...").on_hover_text("A TrueType (.ttf) or OpenType (.otf) font file, kept for next time.");
        if add.clicked() {
            *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
            platform::open(Pick::Font);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        if let Some(p) = pick {
            changed = *font != p;
            *font = p;
            open = false;
        }
    }
    // The font file this picker asked for came: it is the font now.
    let mine = *ASKED.lock().unwrap_or_else(|e| e.into_inner()) == Some(id);
    if mine && let Some(p) = ARRIVED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        changed = *font != p;
        *font = p;
        open = false;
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
