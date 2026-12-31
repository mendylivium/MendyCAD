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
    /// Words to be read (those of a DXF), not a shape to extrude or cut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub words: bool,
}

impl SketchText {
    pub fn new(anchor: EntityId) -> Self {
        SketchText { anchor, text: "Text".into(), resolved: "Text".into(), font: DEFAULT_FONT.into(), height: 10.0, align: TextAlign::Left, angle_deg: 0.0, width_pct: 100.0, spacing_pct: 100.0, mirrored: false, words: false }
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

/// Fonts that are not installed but come with something (a plugin's own).
static EXTRA: LazyLock<Mutex<BTreeMap<String, PathBuf>>> = LazyLock::new(Default::default);

/// Fonts given as their contents: uploaded in the browser, which has no
/// font files to read.
static GIVEN: LazyLock<Mutex<BTreeMap<String, Arc<Vec<u8>>>>> = LazyLock::new(Default::default);

/// Makes a font file known by a name, beside the installed ones.
pub fn add_font(name: &str, path: PathBuf) {
    EXTRA.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), path);
    // Not the built-in font kept in its place from before: read it anew.
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).remove(name);
}

/// Makes a font known by a name from the contents of its file (.ttf or
/// .otf). False if they are not a font.
pub fn add_font_data(name: &str, data: Vec<u8>) -> bool {
    if ttf_parser::Face::parse(&data, 0).is_err() {
        return false;
    }
    let data = Arc::new(data);
    GIVEN.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), data.clone());
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), data);
    true
}

/// The fonts that were added, by file or by contents, by name.
pub fn added_fonts() -> Vec<String> {
    let mut out: Vec<String> = EXTRA.lock().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect();
    out.extend(GIVEN.lock().unwrap_or_else(|e| e.into_inner()).keys().cloned());
    out.sort();
    out.dedup();
    out
}

/// The file of a font: an installed one, or one added.
pub fn font_file(name: &str) -> Option<PathBuf> {
    FONTS.get(name).cloned().or_else(|| EXTRA.lock().unwrap_or_else(|e| e.into_inner()).get(name).cloned())
}

/// The contents of a font that is known, if it is.
fn known_data(name: &str) -> Option<Arc<Vec<u8>>> {
    if let Some(d) = GIVEN.lock().unwrap_or_else(|e| e.into_inner()).get(name) {
        return Some(d.clone());
    }
    font_file(name).and_then(|p| std::fs::read(p).ok()).filter(|d| ttf_parser::Face::parse(d, 0).is_ok()).map(Arc::new)
}

/// Font file contents; an unknown font falls back to the built-in one.
fn font_data(name: &str) -> Arc<Vec<u8>> {
    let mut cache = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = cache.get(name) {
        return d.clone();
    }
    let data = known_data(name).unwrap_or_else(|| Arc::new(DEFAULT_DATA.to_vec()));
    cache.insert(name.to_string(), data.clone());
    data
}

pub fn font_exists(name: &str) -> bool {
    name == DEFAULT_FONT || GIVEN.lock().unwrap_or_else(|e| e.into_inner()).contains_key(name) || font_file(name).is_some()
}

// ---------------------------------------------------------------------
// Outlines
// ---------------------------------------------------------------------

/// Collects glyph contours, flattening curves (font units). With each point,
/// whether the piece that ends there is part of a curve.
struct Pen {
    done: Vec<Vec<(DVec2, bool)>>,
    cur: Vec<(DVec2, bool)>,
    tol: f64,
}

impl Pen {
    fn last(&self) -> DVec2 {
        self.cur.last().map_or(DVec2::ZERO, |p| p.0)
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
        self.cur.push((pt(x, y), false));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push((pt(x, y), false));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last(), pt(x1, y1), pt(x, y));
        let n = self.steps((a - b * 2.0 + c).length());
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push((a * (u * u) + b * (2.0 * u * t) + c * (t * t), true));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.last(), pt(x1, y1), pt(x2, y2), pt(x, y));
        let bend = (a - b * 2.0 + c).length().max((b - c * 2.0 + d).length());
        let n = self.steps(bend * 3.0);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            self.cur.push((a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t), true));
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// Fonts asked for characters that the one in use does not have.
static OTHERS: std::sync::OnceLock<Vec<&'static [u8]>> = std::sync::OnceLock::new();

/// Gives the fonts for characters the built-in one lacks (Chinese, Japanese,
/// Korean), the first that has a character draws it. Once, at the start.
pub fn set_other_fonts(list: Vec<&'static [u8]>) {
    let _ = OTHERS.set(list);
}

/// If a font can draw a character.
pub fn has_letter(font: &[u8], c: char) -> bool {
    ttf_parser::Face::parse(font, 0).is_ok_and(|f| f.glyph_index(c).is_some())
}

/// The faces of a text: its own first, then those of [`set_other_fonts`]
/// if some character needs them. With each, how many units of the first one
/// a unit of it is.
fn faces<'a>(data: &'a [u8], text: &str) -> Vec<(ttf_parser::Face<'a>, f64)> {
    let Ok(own) = ttf_parser::Face::parse(data, 0) else { return vec![] };
    let em = own.units_per_em() as f64;
    let lacks = text.chars().any(|c| !c.is_control() && own.glyph_index(c).is_none());
    let mut out = vec![(own, 1.0)];
    if lacks {
        let others = OTHERS.get().into_iter().flatten().filter_map(|d| ttf_parser::Face::parse(d, 0).ok());
        out.extend(others.map(|f| {
            let k = em / f.units_per_em() as f64;
            (f, k)
        }));
    }
    out
}

/// Who draws a character. One that nobody knows shows as the "missing
/// glyph" box of the first.
fn glyph(faces: &[(ttf_parser::Face, f64)], c: char) -> (usize, ttf_parser::GlyphId) {
    faces.iter().enumerate().find_map(|(i, f)| Some((i, f.0.glyph_index(c)?))).unwrap_or((0, ttf_parser::GlyphId(0)))
}

/// Width of one line in the built-in font, for capitals `height` high.
pub fn advance(text: &str, height: f64) -> f64 {
    let data = font_data(DEFAULT_FONT);
    let faces = faces(&data, text);
    let Some((face, _)) = faces.first() else { return 0.0 };
    let em = face.units_per_em() as f64;
    let cap = face.capital_height().map(|c| c as f64).filter(|c| *c > 0.0).unwrap_or(em * 0.7);
    let wide = |c: char| {
        let (i, id) = glyph(&faces, c);
        faces[i].0.glyph_hor_advance(id).unwrap_or(0) as f64 * faces[i].1
    };
    text.chars().map(wide).sum::<f64>() * height / cap
}

/// Closed polygons of a text placed at `at`.
pub fn outlines(t: &SketchText, at: DVec2) -> Vec<Vec<DVec2>> {
    contours_in(&font_data(&t.font), t, at, false).into_iter().map(|c| c.into_iter().map(|p| p.0).collect()).collect()
}

/// The letters of a text on a drawing sheet: also those of
/// [`set_other_fonts`]. (Text of a sketch is only of the font chosen: it is
/// a shape, which must be the same everywhere.)
pub fn on_sheet(t: &SketchText) -> Vec<Vec<DVec2>> {
    contours_in(&font_data(&t.font), t, DVec2::ZERO, true).into_iter().map(|c| c.into_iter().map(|p| p.0).collect()).collect()
}

/// Closed contours of a text placed at `at`, counterclockwise. With each
/// point, whether the piece from the point before to it is part of a curve.
pub fn contours(t: &SketchText, at: DVec2) -> Vec<Vec<(DVec2, bool)>> {
    contours_in(&font_data(&t.font), t, at, false)
}

/// `text` in a font, capitals 1 high, for showing what the font looks like.
/// The file is read each time and not kept: there may be hundreds.
pub fn sample(font: &str, text: &str) -> Vec<Vec<DVec2>> {
    let data = if font == DEFAULT_FONT {
        DEFAULT_DATA.to_vec()
    } else {
        match known_data(font) {
            Some(d) => d.to_vec(),
            None => return vec![],
        }
    };
    let mut t = SketchText::new(0);
    t.font = font.to_string();
    t.text = text.to_string();
    t.resolved = text.to_string();
    t.height = 1.0;
    contours_in(&data, &t, DVec2::ZERO, false).into_iter().map(|c| c.into_iter().map(|p| p.0).collect()).collect()
}

fn contours_in(data: &[u8], t: &SketchText, at: DVec2, others: bool) -> Vec<Vec<(DVec2, bool)>> {
    let faces = faces(data, if others { &t.resolved } else { "" });
    let Some((face, _)) = faces.first() else { return vec![] };
    let em = face.units_per_em() as f64;
    let cap = face.capital_height().map(|c| c as f64).filter(|c| *c > 0.0).unwrap_or(em * 0.7);
    let k = t.height / cap;
    let rot = DVec2::from_angle(t.angle_deg.to_radians());
    let mut out = vec![];
    for (row, line) in t.resolved.lines().enumerate() {
        let mut x = 0.0;
        let mut glyphs: Vec<Vec<(DVec2, bool)>> = vec![];
        for ch in line.chars() {
            let (i, id) = glyph(&faces, ch);
            let (face, unit) = &faces[i];
            let mut pen = Pen { done: vec![], cur: vec![], tol: em * 0.002 / unit };
            face.outline_glyph(id, &mut pen);
            pen.finish();
            for c in pen.done {
                glyphs.push(c.into_iter().map(|(p, curved)| (DVec2::new(x + p.x * unit, p.y * unit), curved)).collect());
            }
            x += face.glyph_hor_advance(id).unwrap_or(0) as f64 * unit * t.spacing_pct / 100.0;
        }
        let shift = match t.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -x / 2.0,
            TextAlign::Right => -x,
        };
        let drop = row as f64 * em * 1.2;
        for g in glyphs {
            let mut poly: Vec<(DVec2, bool)> = vec![];
            for (p, curved) in g {
                let mut q = DVec2::new((p.x + shift) * k * t.width_pct / 100.0, (p.y - drop) * k);
                if t.mirrored {
                    q.x = -q.x;
                }
                let q = at + rot.rotate(q);
                match poly.last_mut() {
                    // Too close: the piece ending there now ends here.
                    Some(l) if l.0.distance(q) <= 1e-4 => l.1 |= curved,
                    _ => poly.push((q, curved)),
                }
            }
            // The last point back on the first: the closing piece ends at the first.
            while poly.len() > 1 && poly[0].0.distance(poly[poly.len() - 1].0) <= 1e-4 {
                let (_, curved) = poly.pop().unwrap();
                poly[0].1 = curved;
            }
            let pts: Vec<DVec2> = poly.iter().map(|p| p.0).collect();
            if poly.len() >= 3 && signed_area(&pts).abs() > 1e-8 {
                if signed_area(&pts) < 0.0 {
                    // Each point keeps the piece that now ends at it.
                    let n = poly.len();
                    let flags: Vec<bool> = poly.iter().map(|p| p.1).collect();
                    poly.reverse();
                    for (j, p) in poly.iter_mut().enumerate() {
                        p.1 = flags[(n - j) % n];
                    }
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

    /// The line, arc or circle a text follows: the one its point is on.
    pub fn text_curve(&self, t: &SketchText) -> Option<EntityId> {
        let p = self.text_point(t);
        let line_with_end = |q: PointId| self.live_entities().find(|(_, e)| matches!(e.kind, EntityKind::Line { a, b } if a == q || b == q)).map(|(i, _)| i);
        self.live_constraints().find_map(|(_, c)| match c.kind {
            Constraint::PointOnLine(q, e) | Constraint::Midpoint(q, e) | Constraint::PointOnCircle(q, e) if q == p => Some(e),
            Constraint::Coincident(a, b) if a == p => line_with_end(b),
            Constraint::Coincident(a, b) if b == p => line_with_end(a),
            _ => None,
        })
    }

    /// Make text `i` follow a line, an arc or a circle, from its start (the
    /// top of a circle), as SolidWorks' Curves box does. False if it cannot.
    pub fn attach_text(&mut self, i: usize, e: EntityId) -> bool {
        let Some(t) = self.texts.get(i) else { return false };
        let p = self.text_point(t);
        if p == crate::sketch::ORIGIN {
            return false;
        }
        let (start, c) = match self.entities.get(e).filter(|x| !x.deleted).map(|x| x.kind) {
            Some(EntityKind::Line { a, .. }) => (self.p(a), Constraint::PointOnLine(p, e)),
            Some(EntityKind::Arc { start, .. }) => (self.p(start), Constraint::PointOnCircle(p, e)),
            Some(EntityKind::Circle { center, radius }) => (self.p(center) + DVec2::new(0.0, radius), Constraint::PointOnCircle(p, e)),
            _ => return false,
        };
        self.detach_text(i);
        self.points[p].pos = start;
        self.add_constraint(c, DVec2::ZERO);
        self.solve();
        true
    }

    /// Let text `i` go of what it follows, and of what its point is tied to.
    pub fn detach_text(&mut self, i: usize) {
        let Some(t) = self.texts.get(i) else { return };
        let p = self.text_point(t);
        for c in self.constraints.iter_mut().filter(|c| !c.deleted) {
            let off = match c.kind {
                Constraint::PointOnLine(q, _) | Constraint::Midpoint(q, _) | Constraint::PointOnCircle(q, _) => q == p,
                Constraint::Coincident(a, b) => a == p || b == p,
                _ => false,
            };
            c.deleted |= off;
        }
        self.solve();
    }

    /// The way the line or arc that a text's point is on runs there, so
    /// that it reads left to right, or upwards when the line stands.
    pub fn text_direction(&self, t: &SketchText) -> Option<DVec2> {
        let p = self.text_point(t);
        let on = self.text_curve(t)?;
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

    /// Text outlines as profile loops. The curves of the letters are curves
    /// here too, not the many short lines they are drawn with: a solid with a
    /// face for each of those is slow to build and to show.
    pub fn text_loops(&self) -> Vec<Loop> {
        let mut out = vec![];
        for (_, t) in self.live_texts().filter(|(_, t)| !t.words) {
            let mut turned = t.clone();
            turned.angle_deg = self.text_angle(t);
            for c in contours(&turned, self.p(self.text_point(t))) {
                out.push(contour_loop(&c));
            }
        }
        out
    }
}

/// A closed contour as lines and curves. `c[i].1` tells whether the piece
/// from point i-1 to point i is part of a curve. A run of curved pieces is
/// one curve, up to a sharp corner.
fn contour_loop(c: &[(DVec2, bool)]) -> Loop {
    let n = c.len();
    let line_loop = || (0..n).map(|i| Seg::Line(c[i].0, c[(i + 1) % n].0)).collect();
    if n < 3 {
        return line_loop();
    }
    let p = |i: usize| c[i % n].0;
    let curved = |i: usize| c[i % n].1;
    // Is there a corner at point i: a change from line to curve, or a turn?
    let corner = |i: usize| {
        let (a, b) = ((p(i) - p(i + n - 1)).normalize_or_zero(), (p(i + 1) - p(i)).normalize_or_zero());
        curved(i) != curved(i + 1) || !curved(i) || a.dot(b) < 0.94
    };
    let Some(start) = (0..n).find(|&i| corner(i)) else {
        // One smooth curve all round.
        return vec![Seg::Spline { pts: c.iter().map(|x| x.0).collect(), closed: true }];
    };
    let mut out = vec![];
    let mut i = start;
    while i < start + n {
        if !curved(i + 1) {
            out.push(Seg::Line(p(i), p(i + 1)));
            i += 1;
            continue;
        }
        let mut pts = vec![p(i)];
        loop {
            i += 1;
            pts.push(p(i));
            if i >= start + n || corner(i) {
                break;
            }
        }
        if pts.len() == 2 {
            out.push(Seg::Line(pts[0], pts[1]));
        } else {
            out.push(Seg::Spline { pts, closed: false });
        }
    }
    out
}
