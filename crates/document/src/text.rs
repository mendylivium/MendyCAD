//! Sketch text: letters turned into closed outlines that can be extruded or
//! cut. The text is anchored to a construction point, so it is dragged,
//! dimensioned and deleted like any other sketch point.

use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use crate::profile::{Loop, Seg, signed_area};
use crate::sketch::{Constraint, EntityId, EntityKind, PointId, Sketch};

pub const DEFAULT_FONT: &str = "Default";
pub const DEFAULT_DATA: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SketchText {
    /// The anchor: a construction Point entity.
    pub anchor: EntityId,
    /// What the user typed; may contain `{variables}`.
    pub text: String,
    /// `text` with the variables filled in.
    pub resolved: String,
    pub font: String,
    /// Height of a capital letter (mm).
    pub height: f64,
    pub align: TextAlign,
    pub angle_deg: f64,
    /// Letter width and spacing, percent.
    pub width_pct: f64,
    pub spacing_pct: f64,
    /// Mirrored, for stamps and molds.
    pub mirrored: bool,
}

impl SketchText {
    pub fn new(anchor: EntityId) -> Self {
        SketchText { anchor, text: "Text".into(), resolved: "Text".into(), font: DEFAULT_FONT.into(), height: 10.0, align: TextAlign::Left, angle_deg: 0.0, width_pct: 100.0, spacing_pct: 100.0, mirrored: false }
    }
}

// ---------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------

fn scan(dir: &Path, depth: usize, out: &mut BTreeMap<String, PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 6 {
                scan(&p, depth + 1, out);
            }
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf")) {
            if let Some(n) = p.file_stem().and_then(|s| s.to_str()) {
                out.entry(n.to_string()).or_insert_with(|| p.clone());
            }
        }
    }
}

/// Installed fonts by name.
pub static FONTS: LazyLock<BTreeMap<String, PathBuf>> = LazyLock::new(|| {
    let mut dirs: Vec<PathBuf> = ["/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts", "/System/Library/Fonts", "C:\\Windows\\Fonts"].iter().map(PathBuf::from).collect();
    if let Some(h) = std::env::var_os("HOME") {
        dirs.push(Path::new(&h).join(".local/share/fonts"));
        dirs.push(Path::new(&h).join(".fonts"));
    }
    let mut out = BTreeMap::new();
    for d in dirs {
        scan(&d, 0, &mut out);
    }
    out
});

static LOADED: LazyLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = LazyLock::new(Default::default);

/// Font file contents; an unknown font falls back to the built-in one.
fn font_data(name: &str) -> Arc<Vec<u8>> {
    let mut cache = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = cache.get(name) {
        return d.clone();
    }
    let data = FONTS.get(name).and_then(|p| std::fs::read(p).ok()).filter(|d| ttf_parser::Face::parse(d, 0).is_ok()).unwrap_or_else(|| DEFAULT_DATA.to_vec());
    let data = Arc::new(data);
    cache.insert(name.to_string(), data.clone());
    data
}

pub fn font_exists(name: &str) -> bool {
    name == DEFAULT_FONT || FONTS.contains_key(name)
}

// ---------------------------------------------------------------------
// Outlines
// ---------------------------------------------------------------------

/// Collects glyph contours, flattening curves (font units).
struct Pen {
    done: Vec<Vec<DVec2>>,
    cur: Vec<DVec2>,
    tol: f64,
}

impl Pen {
    fn last(&self) -> DVec2 {
        self.cur.last().copied().unwrap_or(DVec2::ZERO)
    }
    fn finish(&mut self) {
        let c = std::mem::take(&mut self.cur);
        if c.len() >= 3 {
            self.done.push(c);
        }
    }
    /// Segments needed so a curve bending by `bend` stays within tolerance.
    fn steps(&self, bend: f64) -> usize {
        ((bend / (4.0 * self.tol)).sqrt().ceil() as usize).clamp(1, 12)
    }
}

fn pt(x: f32, y: f32) -> DVec2 {
    DVec2::new(x as f64, y as f64)
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push(pt(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push(pt(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last(), pt(x1, y1), pt(x, y));
        let n = self.steps((a - b * 2.0 + c).length());
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push(a * (u * u) + b * (2.0 * u * t) + c * (t * t));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.last(), pt(x1, y1), pt(x2, y2), pt(x, y));
        let bend = (a - b * 2.0 + c).length().max((b - c * 2.0 + d).length());
        let n = self.steps(bend * 3.0);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push(a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t));
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// Width of one line in the built-in font, for capitals `height` high.
pub fn advance(text: &str, height: f64) -> f64 {
    let data = font_data(DEFAULT_FONT);
    let Ok(face) = ttf_parser::Face::parse(&data, 0) else { return 0.0 };
    let em = face.units_per_em() as f64;
    let cap = face.capital_height().map(|c| c as f64).filter(|c| *c > 0.0).unwrap_or(em * 0.7);
    text.chars().map(|c| face.glyph_hor_advance(face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0))).unwrap_or(0) as f64).sum::<f64>() * height / cap
}

/// Closed polygons of a text placed at `at`.
pub fn outlines(t: &SketchText, at: DVec2) -> Vec<Vec<DVec2>> {
    outlines_in(&font_data(&t.font), t, at)
}

/// `text` in a font, capitals 1 high, for showing what the font looks like.
/// The file is read each time and not kept: there may be hundreds.
pub fn sample(font: &str, text: &str) -> Vec<Vec<DVec2>> {
    let data = if font == DEFAULT_FONT {
        DEFAULT_DATA.to_vec()
    } else {
        match FONTS.get(font).and_then(|p| std::fs::read(p).ok()) {
            Some(d) => d,
            None => return vec![],
        }
    };
    let mut t = SketchText::new(0);
    t.font = font.to_string();
    t.text = text.to_string();
    t.resolved = text.to_string();
    t.height = 1.0;
    outlines_in(&data, &t, DVec2::ZERO)
}

fn outlines_in(data: &[u8], t: &SketchText, at: DVec2) -> Vec<Vec<DVec2>> {
    let Ok(face) = ttf_parser::Face::parse(data, 0) else { return vec![] };
    let em = face.units_per_em() as f64;
    let cap = face.capital_height().map(|c| c as f64).filter(|c| *c > 0.0).unwrap_or(em * 0.7);
    let k = t.height / cap;
    let rot = DVec2::from_angle(t.angle_deg.to_radians());
    let mut out = vec![];
    for (row, line) in t.resolved.lines().enumerate() {
        let mut x = 0.0;
        let mut glyphs: Vec<Vec<DVec2>> = vec![];
        for ch in line.chars() {
            // Unknown characters show the font's "missing glyph" box.
            let id = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
            let mut pen = Pen { done: vec![], cur: vec![], tol: em * 0.002 };
            face.outline_glyph(id, &mut pen);
            pen.finish();
            for c in pen.done {
                glyphs.push(c.into_iter().map(|p| DVec2::new(x + p.x, p.y)).collect());
            }
            x += face.glyph_hor_advance(id).unwrap_or(0) as f64 * t.spacing_pct / 100.0;
        }
        let shift = match t.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -x / 2.0,
            TextAlign::Right => -x,
        };
        let drop = row as f64 * em * 1.2;
        for g in glyphs {
            let mut poly: Vec<DVec2> = vec![];
            for p in g {
                let mut q = DVec2::new((p.x + shift) * k * t.width_pct / 100.0, (p.y - drop) * k);
                if t.mirrored {
                    q.x = -q.x;
                }
                let q = at + rot.rotate(q);
                if poly.last().is_none_or(|l| l.distance(q) > 1e-4) {
                    poly.push(q);
                }
            }
            while poly.len() > 1 && poly[0].distance(poly[poly.len() - 1]) <= 1e-4 {
                poly.pop();
            }
            if poly.len() >= 3 && signed_area(&poly).abs() > 1e-8 {
                if signed_area(&poly) < 0.0 {
                    poly.reverse();
                }
                out.push(poly);
            }
        }
    }
    out
}

impl Sketch {
    pub fn live_texts(&self) -> impl Iterator<Item = (usize, &SketchText)> {
        self.texts.iter().enumerate().filter(|(_, t)| self.entities.get(t.anchor).is_some_and(|e| !e.deleted))
    }

    pub fn text_point(&self, t: &SketchText) -> PointId {
        match self.entities[t.anchor].kind {
            EntityKind::Point { p } => p,
            _ => crate::sketch::ORIGIN,
        }
    }

    pub fn text_outlines(&self, t: &SketchText) -> Vec<Vec<DVec2>> {
        let mut turned = t.clone();
        turned.angle_deg = self.text_angle(t);
        outlines(&turned, self.p(self.text_point(t)))
    }

    /// The angle a text is written at: its own, from the line or arc its
    /// point is on, if it is on one.
    pub fn text_angle(&self, t: &SketchText) -> f64 {
        t.angle_deg + self.text_direction(t).map_or(0.0, |d| d.y.atan2(d.x).to_degrees())
    }

    /// The way the line or arc that a text's point is on runs there, so
    /// that it reads left to right, or upwards when the line stands.
    pub fn text_direction(&self, t: &SketchText) -> Option<DVec2> {
        let p = self.text_point(t);
        let line_with_end = |q: PointId| self.live_entities().find(|(_, e)| matches!(e.kind, EntityKind::Line { a, b } if a == q || b == q)).map(|(i, _)| i);
        let on = self.live_constraints().find_map(|(_, c)| match c.kind {
            Constraint::PointOnLine(q, e) | Constraint::Midpoint(q, e) | Constraint::PointOnCircle(q, e) if q == p => Some(e),
            Constraint::Coincident(a, b) if a == p => line_with_end(b),
            Constraint::Coincident(a, b) if b == p => line_with_end(a),
            _ => None,
        })?;
        let d = match self.entities.get(on)?.kind {
            EntityKind::Line { a, b } => self.p(b) - self.p(a),
            // Along the arc where the text is.
            EntityKind::Arc { center, .. } | EntityKind::Circle { center, .. } => (self.p(p) - self.p(center)).perp(),
            _ => return None,
        };
        let d = d.try_normalize()?;
        Some(if d.x < -1e-9 || (d.x.abs() <= 1e-9 && d.y < 0.0) { -d } else { d })
    }

    /// Anchor point of the text under `q`.
    pub fn text_at(&self, q: DVec2) -> Option<PointId> {
        for (_, t) in self.live_texts() {
            let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
            for p in self.text_outlines(t).into_iter().flatten() {
                lo = lo.min(p);
                hi = hi.max(p);
            }
            if q.cmpge(lo).all() && q.cmple(hi).all() {
                return Some(self.text_point(t));
            }
        }
        None
    }

    /// Text outlines as profile loops.
    pub fn text_loops(&self) -> Vec<Loop> {
        let mut out = vec![];
        for (_, t) in self.live_texts() {
            for poly in self.text_outlines(t) {
                let n = poly.len();
                out.push((0..n).map(|i| Seg::Line(poly[i], poly[(i + 1) % n])).collect());
            }
        }
        out
    }
}
