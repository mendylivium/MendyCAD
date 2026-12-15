//! Color theme (System Options > General): Light, or Dark that is easy on the
//! eyes, in slate grays. The panels are drawn in the light colors; for Dark,
//! each color the interface is painted with is turned once it is laid out:
//! grays become their dark counterpart, and colors keep their hue but stay
//! bright enough to read. Pictures keep their colors, and so does what is
//! painted where [`keep`] was asked for (swatches, previews, sheets).
//!
//! A plugin may bring themes of its own (see `plugins::themes`): a
//! [`Palette`], whose panel color white becomes and text color black
//! becomes, with the grays between in step and Mendy's blue its accent.

use std::collections::HashMap;
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_egui::EguiRenderOutput;
use bevy_egui::egui::{self, Color32, TextureId, epaint::Primitive};

/// Clip rectangles of this frame whose colors are true colors.
static KEEP: Mutex<Vec<egui::Rect>> = Mutex::new(Vec::new());

/// A theme's colors: what the white of the panels becomes, what black
/// becomes, and what Mendy's blue becomes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub panel: Color32,
    pub ink: Color32,
    pub accent: Option<Color32>,
    /// Dark panels: the viewport, sheets and dimensions are dark too.
    pub dark: bool,
}

/// The plugin's theme chosen (Options ▸ General), by id.
static CHOSEN: Mutex<Option<String>> = Mutex::new(None);
/// Its colors this frame; none when it is not chosen or its plugin is gone.
static CUSTOM: Mutex<Option<Palette>> = Mutex::new(None);

fn chosen_file() -> Option<std::path::PathBuf> {
    Some(crate::recent::dir()?.join("theme-plugin.txt"))
}

/// The id of the plugin's theme chosen, or "".
pub fn chosen() -> String {
    CHOSEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| if cfg!(test) { String::new() } else { chosen_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().trim().to_string() })
        .clone()
}

/// Keeps the plugin's theme chosen for the next time.
pub fn choose(id: &str) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.to_string());
    if !cfg!(test) {
        if let Some(f) = chosen_file() {
            let _ = std::fs::write(f, id);
        }
    }
}

/// The colors of the plugin's theme in use.
pub fn custom() -> Option<Palette> {
    *CUSTOM.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn dark() -> bool {
    match crate::prefs::get().theme {
        1 => true,
        2 => custom().is_some_and(|p| p.dark),
        _ => false,
    }
}

/// A painter whose colors are shown as they are in either theme.
pub fn keep(p: &egui::Painter, r: egui::Rect) -> egui::Painter {
    // A clip no other painter has: a hair shorter than asked, so that it
    // stays inside the painter's own clip.
    let q = p.with_clip_rect(egui::Rect::from_min_max(r.min, r.max - egui::vec2(0.0, 1.0 / 64.0)));
    if q.clip_rect() != p.clip_rect() && q.clip_rect().is_positive() {
        KEEP.lock().unwrap_or_else(|e| e.into_inner()).push(q.clip_rect());
    }
    q
}

/// A color button's swatch painted again in its true color.
pub fn swatch(ui: &egui::Ui, r: &egui::Response, c: Color32) {
    if dark() {
        let inner = r.rect.shrink(2.0);
        keep(ui.painter(), inner).rect_filled(inner, 1.0, c.to_opaque());
    }
}

/// Each color of this frame's interface turned to the dark theme.
pub fn darken(mut out: Query<&mut EguiRenderOutput>, mut seen: Local<HashMap<Color32, Color32>>) {
    let keep = std::mem::take(&mut *KEEP.lock().unwrap_or_else(|e| e.into_inner()));
    // A plugin's theme, while its plugin is there: else Light.
    let theme = crate::prefs::get().theme;
    let palette = if theme == 2 { crate::plugins::themes::get(&chosen()).map(|t| t.palette) } else { None };
    let was = std::mem::replace(&mut *CUSTOM.lock().unwrap_or_else(|e| e.into_inner()), palette);
    if was != palette {
        seen.clear();
    }
    if theme != 1 && palette.is_none() {
        return;
    }
    if seen.len() > 20_000 {
        seen.clear();
    }
    for mut o in &mut out {
        for job in o.bypass_change_detection().paint_jobs.iter_mut() {
            if keep.contains(&job.clip_rect) {
                continue;
            }
            // Text and shapes; pictures have textures of their own.
            let Primitive::Mesh(m) = &mut job.primitive else { continue };
            if m.texture_id != TextureId::default() {
                continue;
            }
            for v in &mut m.vertices {
                if v.color.a() > 0 {
                    v.color = *seen.entry(v.color).or_insert_with(|| match &palette {
                        Some(p) => turn_with(v.color, p),
                        None => turn(v.color),
                    });
                }
            }
        }
    }
}

/// One color in the dark theme.
pub fn turn(c: Color32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let (l, ca, cb) = oklab(r, g, b);
    let chroma = ca.hypot(cb);
    let t = smooth(0.04, 0.13, chroma);
    // Grays turn over, white to the slate of the panels.
    let gray = 0.28 + 0.67 * (1.0 - l).max(0.0).powf(0.8);
    // Colors keep their lightness, but not so dark they are lost.
    let colored = l.clamp(0.62, 0.88);
    let l2 = gray * (1.0 - t) + colored * t;
    let tint = (1.0 - l2).clamp(0.0, 0.7) / 0.7;
    let (sa, sb) = SLATE;
    let a2 = ca * t + (ca * 0.8 + sa * tint) * (1.0 - t);
    let b2 = cb * t + (cb * 0.8 + sb * tint) * (1.0 - t);
    let [r, g, b] = srgb(l2, a2, b2);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// One color in a plugin's theme: grays between its panel color (white)
/// and its text color (black); colors keep their hue, Mendy's blue turned
/// to its accent, and on dark panels stay light enough to read.
pub fn turn_with(c: Color32, p: &Palette) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let (l, ca, cb) = oklab(r, g, b);
    let t = smooth(0.04, 0.13, ca.hypot(cb));
    let lab = |c: Color32| oklab(c.r(), c.g(), c.b());
    let (lp, ap, bp) = lab(p.panel);
    let (li, ai, bi) = lab(p.ink);
    let w = (1.0 - l).clamp(0.0, 1.0);
    let w = if lp < li { w.powf(0.8) } else { w };
    let (gl, ga, gb) = (lp + (li - lp) * w, ap + (ai - ap) * w, bp + (bi - bp) * w);
    let (mut ca2, mut cb2) = (ca, cb);
    if let Some(acc) = p.accent {
        // How near its hue is to Mendy's blue: the nearer, the more it turns.
        let (_, ba, bb) = lab(crate::ui::ACCENT);
        let (_, aa, ab) = lab(acc);
        let off = (ca * bb - cb * ba).atan2(ca * ba + cb * bb).abs();
        let k = 1.0 - smooth(0.35, 0.7, off);
        let (chroma, want) = (ca.hypot(cb), aa.hypot(ab).max(1e-6));
        ca2 = ca * (1.0 - k) + aa / want * chroma * k;
        cb2 = cb * (1.0 - k) + ab / want * chroma * k;
    }
    let cl = if p.dark { l.clamp(0.62, 0.88) } else { l };
    let [r, g, b] = srgb(gl * (1.0 - t) + cl * t, ga * (1.0 - t) + ca2 * t, gb * (1.0 - t) + cb2 * t);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// The hue of (36, 41, 49), the panels.
const SLATE: (f32, f32) = (-0.0029, -0.0162);

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lin(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn unlin(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

fn oklab(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s)
}

fn srgb(l: f32, a: f32, b: f32) -> [u8; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        unlin(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        unlin(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_),
        unlin(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_colors() {
        let c = |r, g, b| turn(Color32::from_rgb(r, g, b)).to_array();
        let near = |x: [u8; 4], y: [u8; 4]| x.iter().zip(y).all(|(p, q)| p.abs_diff(q) <= 3);
        // White becomes the slate of the panels, black a soft white.
        assert!(near(c(255, 255, 255), [36, 41, 49, 255]), "{:?}", c(255, 255, 255));
        assert!(c(0, 0, 0)[0] > 225);
        // Yellow stays yellow; dark blue gets lighter but stays blue.
        assert_eq!(c(250, 200, 40), [250, 200, 40, 255]);
        let blue = c(30, 90, 220);
        assert!(blue[2] > 240 && blue[0] < 90, "{blue:?}");
        // See-through keeps its alpha.
        assert_eq!(turn(Color32::from_rgba_unmultiplied(255, 255, 255, 128)).a(), 128);
    }

    #[test]
    fn a_plugins_palette() {
        let p = Palette { panel: Color32::from_rgb(22, 34, 46), ink: Color32::from_rgb(227, 237, 245), accent: Some(Color32::from_rgb(43, 176, 166)), dark: true };
        let near = |x: Color32, y: Color32| x.to_array().iter().zip(y.to_array()).all(|(a, b)| a.abs_diff(b) <= 3);
        let c = |r, g, b| turn_with(Color32::from_rgb(r, g, b), &p);
        // White is its panel, black its text.
        assert!(near(c(255, 255, 255), p.panel), "{:?}", c(255, 255, 255));
        assert!(near(c(0, 0, 0), p.ink), "{:?}", c(0, 0, 0));
        // Mendy's blue turns teal; red stays red.
        let blue = c(0, 102, 204);
        assert!(blue.g() > blue.r() + 60 && blue.g() + 30 > blue.b(), "{blue:?}");
        let red = c(220, 40, 40);
        assert!(red.r() > red.g() + 80 && red.r() > red.b() + 80, "{red:?}");
        assert_eq!(c(255, 255, 255).a(), 255);
        // A light one keeps light colors as they are, and its paper.
        let paper = Palette { panel: Color32::from_rgb(250, 246, 236), ink: Color32::from_rgb(40, 30, 20), accent: None, dark: false };
        assert!(near(turn_with(Color32::WHITE, &paper), paper.panel));
        assert!(near(turn_with(Color32::from_rgb(250, 200, 40), &paper), Color32::from_rgb(250, 200, 40)));
    }
}
