//! A picture of the part a command will make, in its dialog: the plugin is
//! asked again (with `"preview": true`) a moment after the values change, and
//! the sketches it would extrude are drawn from above, filled in the colors
//! of their bodies.

use std::collections::HashMap;
use std::path::PathBuf;

use bevy_egui::egui;
use serde_json::Value;

use super::{Plugin, PluginCommand, Running};

type Values = serde_json::Map<String, Value>;

/// How long the values must stay as they are before the plugin is asked.
const WAIT: f64 = 0.6;

#[derive(Default)]
pub(super) struct Preview {
    /// The values last asked for (or being asked for).
    asked: Option<Values>,
    /// Values changed at this time, not asked for yet.
    wanted: Option<(Values, f64)>,
    running: Option<Running>,
    work: Option<PathBuf>,
    picture: Option<Picture>,
    error: Option<String>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.running = None;
        if let Some(w) = self.work.take() {
            let _ = std::fs::remove_dir_all(w);
        }
    }
}

/// A sketch extruded, as edges, and how it is filled.
struct Layer {
    segs: Vec<[[f64; 2]; 2]>,
    color: egui::Color32,
    cut: bool,
}

struct Picture {
    layers: Vec<Layer>,
    min: [f64; 2],
    max: [f64; 2],
    /// Made for a box of this many pixels.
    tex: Option<(egui::TextureHandle, [usize; 2])>,
}

impl Preview {
    /// Keeps the picture going with the values now in the dialog, and draws it.
    pub(super) fn show(&mut self, ui: &mut egui::Ui, plugin: &Plugin, cmd: &PluginCommand, values: Values) {
        let now = ui.input(|i| i.time);
        if self.asked.as_ref() != Some(&values) && self.wanted.as_ref().is_none_or(|w| w.0 != values) {
            // Asked at once the first time, then once the typing stops.
            let at = if self.asked.is_none() { now - WAIT } else { now };
            self.wanted = Some((values, at));
        }
        if self.wanted.as_ref().is_some_and(|w| now - w.1 >= WAIT) {
            let (v, _) = self.wanted.take().unwrap();
            self.ask(plugin, cmd, &v);
            self.asked = Some(v);
        }
        if let Some(said) = self.running.as_ref().map(|r| r.said()) {
            match said.done {
                Some(Ok(done)) => {
                    self.running = None;
                    match done.part.as_ref().and_then(|p| p["steps"].as_array()).map(|s| picture(s)) {
                        Some(Some(p)) => {
                            self.picture = Some(p);
                            self.error = None;
                        }
                        _ => self.error = Some("Nothing to show.".into()),
                    }
                }
                Some(Err(e)) => {
                    self.running = None;
                    self.error = Some(e);
                }
                None => {}
            }
        }
        if self.running.is_some() || self.wanted.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
        }
        self.draw(ui);
    }

    fn ask(&mut self, plugin: &Plugin, cmd: &PluginCommand, values: &Values) {
        // The one before, if still going, is stopped.
        self.running = None;
        if self.work.is_none() {
            match super::work_dir() {
                Ok(w) => self.work = Some(w),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        let work = self.work.clone().unwrap_or_default();
        let request = serde_json::json!({
            "command": cmd.id,
            "preview": true,
            "units": "mm",
            "work_dir": work,
            "plugin_dir": plugin.dir,
            "keep_dir": super::kept(plugin),
            "mendy_version": env!("CARGO_PKG_VERSION"),
            "language": crate::lang::ALL[crate::prefs::get().language as usize % crate::lang::ALL.len()].1,
            "inputs": values,
        });
        match super::start(plugin, &request, &work) {
            Ok(r) => self.running = Some(r),
            Err(e) => self.error = Some(e),
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 170.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
        let ppp = ui.ctx().pixels_per_point();
        if let Some(p) = self.picture.as_mut() {
            let size = [(rect.width() * ppp).round().max(1.0) as usize, (rect.height() * ppp).round().max(1.0) as usize];
            let (to_px, _) = mapping(p.min, p.max, [size[0] as f64, size[1] as f64]);
            if p.tex.as_ref().is_none_or(|t| t.1 != size) {
                let image = raster(&p.layers, size, &to_px);
                p.tex = Some((ui.ctx().load_texture("plugin_preview", image, egui::TextureOptions::LINEAR), size));
            }
            if let Some((t, _)) = &p.tex {
                painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            // Edges over the fill, a little darker than it.
            for l in &p.layers {
                let c = if l.cut { ui.visuals().weak_text_color() } else { darker(l.color) };
                let stroke = egui::Stroke::new(1.0, c);
                for s in &l.segs {
                    let [a, b] = s.map(|q| {
                        let v = to_px(q);
                        rect.min + egui::vec2(v[0] as f32 / ppp, v[1] as f32 / ppp)
                    });
                    painter.line_segment([a, b], stroke);
                }
            }
            let w = p.max[0] - p.min[0];
            let h = p.max[1] - p.min[1];
            painter.text(rect.right_bottom() + egui::vec2(-8.0, -6.0), egui::Align2::RIGHT_BOTTOM, format!("{w:.1} × {h:.1} mm"), egui::FontId::proportional(11.0), ui.visuals().weak_text_color());
        }
        let busy = self.running.is_some() || self.wanted.is_some();
        if busy {
            let r = egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(16.0, 16.0));
            // Painted, not added: a widget added only while busy would shift the
            // ids of the fields below, and the one being typed in would lose focus.
            egui::Spinner::new().size(14.0).paint_at(ui, r);
        }
        if let Some(e) = &self.error {
            if !busy {
                let text = if self.picture.is_some() { format!("Not updated: {e}") } else { e.clone() };
                painter.text(rect.left_bottom() + egui::vec2(8.0, -6.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(11.0), ui.visuals().error_fg_color);
            }
        } else if self.picture.is_none() && !busy {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Preview", egui::FontId::proportional(13.0), ui.visuals().weak_text_color());
        }
    }
}

fn darker(c: egui::Color32) -> egui::Color32 {
    let f = |v: u8| (v as f32 * 0.55) as u8;
    egui::Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// From the model's millimetres to pixels of a box (y down), and the scale.
fn mapping(min: [f64; 2], max: [f64; 2], size: [f64; 2]) -> (impl Fn([f64; 2]) -> [f64; 2], f64) {
    let margin = 12.0_f64.min(size[0] / 6.0).min(size[1] / 6.0) * 1.5;
    let (w, h) = ((max[0] - min[0]).max(1e-6), (max[1] - min[1]).max(1e-6));
    let s = ((size[0] - 2.0 * margin) / w).min((size[1] - 2.0 * margin) / h).max(1e-6);
    let o = [(size[0] - w * s) / 2.0, (size[1] - h * s) / 2.0];
    (move |p: [f64; 2]| [o[0] + (p[0] - min[0]) * s, o[1] + (max[1] - p[1]) * s], s)
}

/// The layers filled (even-odd, as a profile with holes), each over the
/// ones before; a cut clears. Two by two samples a pixel for smooth edges.
fn raster(layers: &[Layer], size: [usize; 2], to_px: &impl Fn([f64; 2]) -> [f64; 2]) -> egui::ColorImage {
    const SS: usize = 2;
    let (w, h) = (size[0] * SS, size[1] * SS);
    // Which layer covers each sample (0: none).
    let mut cover = vec![0u16; w * h];
    let mut xs: Vec<f64> = vec![];
    for (n, l) in layers.iter().enumerate() {
        let segs: Vec<[[f64; 2]; 2]> = l.segs.iter().map(|s| s.map(|p| to_px(p).map(|v| v * SS as f64))).collect();
        let (lo, hi) = segs.iter().flat_map(|s| [s[0][1], s[1][1]]).fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        let rows = (lo.floor().max(0.0) as usize)..(hi.ceil().max(0.0) as usize).min(h);
        for row in rows {
            let y = row as f64 + 0.5;
            xs.clear();
            for [a, b] in &segs {
                if (a[1] <= y) != (b[1] <= y) {
                    xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks_exact(2) {
                let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
                let to = ((pair[1] - 0.5).floor() + 1.0).clamp(0.0, w as f64) as usize;
                for px in from..to {
                    cover[row * w + px] = if l.cut { 0 } else { n as u16 + 1 };
                }
            }
        }
    }
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let (mut rgb, mut a) = ([0u32; 3], 0u32);
            for dy in 0..SS {
                for dx in 0..SS {
                    let c = cover[(y * SS + dy) * w + x * SS + dx];
                    if c > 0 {
                        let col = layers[c as usize - 1].color;
                        rgb[0] += col.r() as u32;
                        rgb[1] += col.g() as u32;
                        rgb[2] += col.b() as u32;
                        a += 1;
                    }
                }
            }
            pixels.push(if a == 0 {
                egui::Color32::TRANSPARENT
            } else {
                let n = (SS * SS) as u32;
                // Premultiplied: the sums over all samples.
                egui::Color32::from_rgba_premultiplied((rgb[0] / n) as u8, (rgb[1] / n) as u8, (rgb[2] / n) as u8, (a * 255 / n) as u8)
            });
        }
    }
    egui::ColorImage { size, pixels, source_size: egui::vec2(size[0] as f32, size[1] as f32) }
}

/// The steps of a part, as the sketches its extrusions use: None when
/// there is nothing to draw.
fn picture(steps: &[Value]) -> Option<Picture> {
    let mut sketches: Vec<(String, Vec<[[f64; 2]; 2]>)> = vec![];
    // (sketch, body, cut, feature name)
    let mut solids: Vec<(usize, usize, bool, String)> = vec![];
    let mut feature_colors: HashMap<String, egui::Color32> = HashMap::new();
    let mut bodies = 0usize;
    let mut part_color: Option<egui::Color32> = None;
    let mut body_colors: HashMap<usize, egui::Color32> = HashMap::new();
    for s in steps {
        let a = &s["args"];
        match s["tool"].as_str().unwrap_or_default() {
            "create_sketch" => {
                let name = a["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("Sketch{}", sketches.len() + 1));
                let segs = a["entities"].as_array().map(|e| e.iter().flat_map(edges).collect()).unwrap_or_default();
                sketches.push((name, segs));
            }
            "extrude" => {
                let Some(k) = a["sketch"].as_str().and_then(|n| sketches.iter().position(|s| s.0 == n)).or(sketches.len().checked_sub(1)) else { continue };
                let cut = a["cut"].as_bool().unwrap_or(false);
                let body = if cut || (a["merge"].as_bool() != Some(false) && bodies > 0) {
                    bodies.saturating_sub(1)
                } else {
                    bodies += 1;
                    bodies - 1
                };
                solids.push((k, body, cut, a["name"].as_str().unwrap_or_default().to_string()));
            }
            "set_appearance" => {
                let Some(c) = color(&a["color"]) else { continue };
                match (a["body"].as_u64(), a["feature"].as_str()) {
                    (Some(b), _) => {
                        body_colors.insert(b as usize, c);
                    }
                    (None, Some(f)) => {
                        feature_colors.insert(f.to_lowercase(), c);
                    }
                    (None, None) if a["faces"].is_null() => part_color = Some(c),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let base = part_color.unwrap_or(egui::Color32::from_gray(200));
    let layers: Vec<Layer> = if solids.is_empty() {
        sketches.into_iter().map(|(_, segs)| Layer { segs, color: base, cut: false }).collect()
    } else {
        solids.iter().map(|(k, b, cut, name)| Layer { segs: sketches[*k].1.clone(), color: feature_colors.get(&name.to_lowercase()).or(body_colors.get(b)).copied().unwrap_or(base), cut: *cut }).collect()
    };
    let layers: Vec<Layer> = layers.into_iter().filter(|l| !l.segs.is_empty()).collect();
    let pts = || layers.iter().flat_map(|l| l.segs.iter().flatten());
    let min = pts().fold([f64::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    let max = pts().fold([f64::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
    if layers.is_empty() || !min[0].is_finite() || !max[0].is_finite() {
        return None;
    }
    Some(Picture { layers, min, max, tex: None })
}

fn color(v: &Value) -> Option<egui::Color32> {
    if let Some(s) = v.as_str() {
        let h = s.trim_start_matches('#');
        let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
        return Some(egui::Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
    }
    let c: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
    if c.len() < 3 {
        return None;
    }
    let big = c.iter().take(3).any(|v| *v > 1.0);
    let f = |v: f64| (if big { v } else { v * 255.0 }).clamp(0.0, 255.0) as u8;
    Some(egui::Color32::from_rgb(f(c[0]), f(c[1]), f(c[2])))
}

fn p2(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}

/// A circle or part of one, counter-clockwise from a0 to a1, as short edges.
fn round(c: [f64; 2], r: f64, a0: f64, a1: f64, out: &mut Vec<[[f64; 2]; 2]>) {
    let n = (((a1 - a0).abs() / std::f64::consts::TAU) * 72.0).ceil().max(2.0) as usize;
    let at = |i: usize| {
        let t = a0 + (a1 - a0) * i as f64 / n as f64;
        [c[0] + r * t.cos(), c[1] + r * t.sin()]
    };
    for i in 0..n {
        out.push([at(i), at(i + 1)]);
    }
}

/// The edges of a sketch entity, as create_sketch takes it; construction
/// and what cannot be read are left out.
fn edges(e: &Value) -> Vec<[[f64; 2]; 2]> {
    let mut out = vec![];
    if e["construction"].as_bool() == Some(true) {
        return out;
    }
    let poly = |pts: &[[f64; 2]], closed: bool, out: &mut Vec<[[f64; 2]; 2]>| {
        for w in pts.windows(2) {
            out.push([w[0], w[1]]);
        }
        if closed && pts.len() > 2 {
            out.push([pts[pts.len() - 1], pts[0]]);
        }
    };
    match e["type"].as_str().unwrap_or_default() {
        "line" => {
            if let (Some(a), Some(b)) = (p2(&e["from"]), p2(&e["to"])) {
                out.push([a, b]);
            }
        }
        "polyline" => {
            let pts: Vec<[f64; 2]> = e["points"].as_array().map(|p| p.iter().filter_map(p2).collect()).unwrap_or_default();
            poly(&pts, e["closed"].as_bool() == Some(true), &mut out);
        }
        "spline" => {
            let pts: Vec<[f64; 2]> = e["points"].as_array().map(|p| p.iter().filter_map(p2).collect()).unwrap_or_default();
            let closed = e["closed"].as_bool() == Some(true);
            poly(&smooth(&pts, closed), closed, &mut out);
        }
        "rectangle" => {
            let (Some(w), Some(h)) = (e["width"].as_f64(), e["height"].as_f64()) else { return out };
            let o = match p2(&e["corner"]) {
                Some(c) => c,
                None => match p2(&e["center"]) {
                    Some(c) => [c[0] - w / 2.0, c[1] - h / 2.0],
                    None => return out,
                },
            };
            poly(&[o, [o[0] + w, o[1]], [o[0] + w, o[1] + h], [o[0], o[1] + h]], true, &mut out);
        }
        "circle" => {
            if let (Some(c), Some(d)) = (p2(&e["center"]), e["diameter"].as_f64()) {
                round(c, d / 2.0, 0.0, std::f64::consts::TAU, &mut out);
            }
        }
        "arc" => {
            if let (Some(c), Some(a), Some(b)) = (p2(&e["center"]), p2(&e["start"]), p2(&e["end"])) {
                let r = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt();
                let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
                let mut a1 = (b[1] - c[1]).atan2(b[0] - c[0]);
                if a1 <= a0 {
                    a1 += std::f64::consts::TAU;
                }
                round(c, r, a0, a1, &mut out);
            }
        }
        "polygon" => {
            if let (Some(c), Some(d), Some(n)) = (p2(&e["center"]), e["diameter"].as_f64(), e["sides"].as_u64().filter(|n| (3..=100).contains(n))) {
                let pts: Vec<[f64; 2]> = (0..n).map(|i| {
                    let t = std::f64::consts::TAU * i as f64 / n as f64;
                    [c[0] + d / 2.0 * t.cos(), c[1] + d / 2.0 * t.sin()]
                }).collect();
                poly(&pts, true, &mut out);
            }
        }
        "slot" => {
            if let (Some(a), Some(b), Some(w)) = (p2(&e["from"]), p2(&e["to"]), e["width"].as_f64()) {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-9 {
                    let n = [-dy / l * w / 2.0, dx / l * w / 2.0];
                    let t = dy.atan2(dx);
                    out.push([[a[0] - n[0], a[1] - n[1]], [b[0] - n[0], b[1] - n[1]]]);
                    out.push([[b[0] + n[0], b[1] + n[1]], [a[0] + n[0], a[1] + n[1]]]);
                    round(b, w / 2.0, t - std::f64::consts::FRAC_PI_2, t + std::f64::consts::FRAC_PI_2, &mut out);
                    round(a, w / 2.0, t + std::f64::consts::FRAC_PI_2, t + 3.0 * std::f64::consts::FRAC_PI_2, &mut out);
                }
            }
        }
        _ => {}
    }
    out
}

/// A spline through its points, near enough to draw: Catmull-Rom, a few
/// points between each two.
fn smooth(pts: &[[f64; 2]], closed: bool) -> Vec<[f64; 2]> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let get = |i: isize| -> [f64; 2] {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(spans * 4 + 1);
    for i in 0..spans as isize {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for k in 0..4 {
            let t = k as f64 / 4.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (3.0 * b - a - 3.0 * c + d) * t3);
            out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])]);
        }
    }
    if !closed {
        out.push(pts[n - 1]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_take_body_colors() {
        let steps: Vec<Value> = serde_json::from_value(serde_json::json!([
            {"tool": "create_sketch", "args": {"name": "A", "entities": [{"type": "rectangle", "center": [0, 0], "width": 20, "height": 10}, {"type": "circle", "center": [5, 0], "diameter": 3}]}},
            {"tool": "extrude", "args": {"sketch": "A", "depth": 2}},
            {"tool": "create_sketch", "args": {"name": "B", "entities": [{"type": "slot", "from": [-5, 0], "to": [0, 0], "width": 2}]}},
            {"tool": "extrude", "args": {"sketch": "B", "depth": 1, "merge": false}},
            {"tool": "set_appearance", "args": {"color": [1.0, 1.0, 1.0]}},
            {"tool": "set_appearance", "args": {"body": 0, "color": [1.0, 0.0, 0.0]}},
        ]))
        .unwrap();
        let p = picture(&steps).unwrap();
        assert_eq!(p.layers.len(), 2);
        assert_eq!(p.layers[0].color, egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(p.layers[1].color, egui::Color32::WHITE);
        assert_eq!(p.min, [-10.0, -5.0]);
        assert_eq!(p.max, [10.0, 5.0]);
        let (to_px, _) = mapping(p.min, p.max, [100.0, 60.0]);
        let img = raster(&p.layers, [100, 60], &to_px);
        // The hole of the circle is empty, the rest of the rectangle red.
        let at = |q: [f64; 2]| {
            let v = to_px(q);
            img.pixels[v[1] as usize * 100 + v[0] as usize]
        };
        assert_eq!(at([5.0, 0.0]), egui::Color32::TRANSPARENT);
        assert_eq!(at([8.0, 3.0]), egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(at([-3.0, 0.0]), egui::Color32::WHITE);
    }
}
