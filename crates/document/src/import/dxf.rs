//! Drawings of AutoCAD and others: DXF, as text, into a sketch.

use crate::sketch::{EntityKind, PointId, Sketch};
use crate::text::{SketchText, TextAlign};
use crate::DVec2;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// Entities, up to which the sketch can still be dragged and dimensioned.
/// Larger ones are fixed, so that the solver has nothing to do.
const FREE: usize = 300;
const MOST: usize = 100_000;

#[derive(Clone, Copy, Debug)]
struct Affine {
    x: DVec2,
    y: DVec2,
    o: DVec2,
}

impl Affine {
    const ONE: Affine = Affine { x: DVec2::X, y: DVec2::Y, o: DVec2::ZERO };
    fn v(&self, p: DVec2) -> DVec2 {
        self.x * p.x + self.y * p.y
    }
    fn p(&self, p: DVec2) -> DVec2 {
        self.o + self.v(p)
    }
    fn after(&self, b: &Affine) -> Affine {
        Affine { x: self.v(b.x), y: self.v(b.y), o: self.p(b.o) }
    }
    /// Do circles stay circles? Then how much larger, and are they mirrored?
    fn round(&self) -> Option<(f64, bool)> {
        let (a, b) = (self.x.length(), self.y.length());
        let same = (a - b).abs() < 1e-6 * a.max(b) && self.x.dot(self.y).abs() < 1e-6 * a * b;
        (same && a > 0.0).then_some((a, self.x.perp_dot(self.y) < 0.0))
    }
}

#[derive(Clone, Debug)]
enum Shape {
    Line(DVec2, DVec2),
    /// Counterclockwise, from an angle.
    Arc(DVec2, f64, f64, f64),
    Circle(DVec2, f64),
    Curve(Vec<DVec2>, bool),
    Point(DVec2),
}

/// A line of text: where its baseline is, how high its capitals, its angle.
#[derive(Clone, Debug)]
struct Words {
    at: DVec2,
    text: String,
    height: f64,
    angle_deg: f64,
    align: TextAlign,
    width_pct: f64,
}

/// More would be a page of a book, and each has many lines to draw.
const MOST_WORDS: usize = 5000;

/// Group codes of an entity.
#[derive(Clone, Debug, Default)]
struct Ent {
    kind: String,
    codes: Vec<(i32, String)>,
}

impl Ent {
    fn num(&self, c: i32) -> Option<f64> {
        self.codes.iter().find(|x| x.0 == c).and_then(|x| x.1.trim().parse().ok()).filter(|v: &f64| v.is_finite())
    }
    fn all(&self, c: i32) -> impl Iterator<Item = f64> {
        self.codes.iter().filter(move |x| x.0 == c).filter_map(|x| x.1.trim().parse().ok())
    }
    fn at(&self, c: i32) -> DVec2 {
        DVec2::new(self.num(c).unwrap_or(0.0), self.num(c + 10).unwrap_or(0.0))
    }
    fn text(&self, c: i32) -> &str {
        self.codes.iter().find(|x| x.0 == c).map_or("", |x| x.1.trim())
    }
    /// Points given by codes that repeat: x by `c`, y by `c` + 10.
    fn points(&self, c: i32) -> Vec<DVec2> {
        let mut out: Vec<DVec2> = vec![];
        for (k, v) in &self.codes {
            let Ok(v) = v.trim().parse::<f64>() else { continue };
            if *k == c {
                out.push(DVec2::new(v, 0.0));
            } else if *k == c + 10 {
                if let Some(p) = out.last_mut() {
                    p.y = v;
                }
            }
        }
        out
    }
}

#[derive(Default)]
struct Reader {
    blocks: HashMap<String, (DVec2, Vec<Ent>)>,
    shapes: Vec<Shape>,
    words: Vec<Words>,
    skipped: HashMap<String, usize>,
}

/// What came of it: the sketch, how many entities it has, and what of the
/// file is not in it.
#[derive(Debug)]
pub struct Read {
    pub sketch: Sketch,
    pub count: usize,
    /// How many lines of text it has.
    pub texts: usize,
    pub skipped: Vec<(String, usize)>,
    pub fixed: bool,
}

pub fn read(bytes: &[u8]) -> Result<Read, String> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err("This is a binary DXF file. Save it as a DXF text file (ASCII) and open that.".into());
    }
    // Older ones are not Unicode: Western letters, for the most part.
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    };
    let mut lines = text.lines();
    let mut tags: Vec<(i32, &str)> = vec![];
    while let (Some(c), Some(v)) = (lines.next(), lines.next()) {
        let Ok(c) = c.trim().parse() else { return Err("This is not a DXF file, or it is damaged.".into()) };
        tags.push((c, v));
    }
    let mut r = Reader::default();
    let mut scale = 1.0;
    let mut section = "";
    let mut ents: Vec<Ent> = vec![];
    let mut i = 0;
    while i < tags.len() {
        let (c, v) = tags[i];
        i += 1;
        match (c, v.trim()) {
            (0, "SECTION") => {
                section = tags.get(i).filter(|t| t.0 == 2).map_or("", |t| t.1.trim());
                continue;
            }
            (0, "ENDSEC") => section = "",
            (9, "$INSUNITS") if section == "HEADER" => {
                scale = match tags.get(i).and_then(|t| t.1.trim().parse::<i32>().ok()) {
                    Some(1) => 25.4,
                    Some(2) => 304.8,
                    Some(5) => 10.0,
                    Some(6) => 1000.0,
                    Some(8) => 2.54e-5,
                    Some(9) => 0.0254,
                    Some(10) => 914.4,
                    Some(13) => 0.001,
                    Some(14) => 100.0,
                    _ => 1.0,
                };
            }
            (0, kind) if section == "ENTITIES" || section == "BLOCKS" => {
                let mut e = Ent { kind: kind.to_string(), codes: vec![] };
                while i < tags.len() && tags[i].0 != 0 {
                    e.codes.push((tags[i].0, tags[i].1.to_string()));
                    i += 1;
                }
                ents.push(e);
                if ents.len() > 20 * MOST {
                    return Err("This file is too large for a sketch.".into());
                }
            }
            _ => {}
        }
        if c == 0 && v.trim() == "ENDSEC" && !ents.is_empty() {
            let list = grouped(std::mem::take(&mut ents));
            // Blocks come first in a file, entities use them.
            let mut top = vec![];
            let mut block: Option<(String, DVec2, Vec<Ent>)> = None;
            for e in list {
                match e.kind.as_str() {
                    "BLOCK" => block = Some((e.text(2).to_string(), e.at(10), vec![])),
                    "ENDBLK" => {
                        if let Some((n, o, l)) = block.take() {
                            r.blocks.insert(n, (o, l));
                        }
                    }
                    _ => match &mut block {
                        Some(b) => b.2.push(e),
                        None => top.push(e),
                    },
                }
            }
            let all = Affine { x: DVec2::X * scale, y: DVec2::Y * scale, o: DVec2::ZERO };
            for e in &top {
                r.add(e, &all, 0);
            }
        }
    }
    if r.shapes.len() > MOST {
        return Err(format!("This file has {} lines and curves, too many for a sketch.", r.shapes.len()));
    }
    if r.shapes.is_empty() && r.words.is_empty() {
        return Err("There are no lines or curves in this file.".into());
    }
    let mut skipped: Vec<(String, usize)> = r.skipped.into_iter().collect();
    skipped.sort();
    let (mut sketch, count, fixed) = draw(&r.shapes);
    for w in &r.words {
        let p = sketch.add_point(w.at);
        sketch.points[p].fixed = fixed;
        let anchor = sketch.add_entity(EntityKind::Point { p }, true);
        sketch.texts.push(SketchText { text: w.text.clone(), resolved: w.text.clone(), height: w.height, angle_deg: w.angle_deg, align: w.align, width_pct: w.width_pct, words: true, ..SketchText::new(anchor) });
    }
    Ok(Read { sketch, count, texts: r.words.len(), skipped, fixed })
}

/// The points of old polylines are entities of their own that follow.
fn grouped(list: Vec<Ent>) -> Vec<Ent> {
    let mut out: Vec<Ent> = vec![];
    let mut open = false;
    for e in list {
        match (e.kind.as_str(), open) {
            ("POLYLINE", _) => {
                open = true;
                // Its own point is not one of the line.
                let codes = e.codes.iter().filter(|c| matches!(c.0, 70 | 67 | 230 | 60)).cloned().collect();
                out.push(Ent { kind: "POLYLINE".into(), codes });
            }
            ("VERTEX", true) => {
                // Control points of splines, and faces of meshes, are not on it.
                let flags = e.num(70).unwrap_or(0.0) as i32;
                if flags & (16 | 64 | 128) == 0 {
                    let p = out.last_mut().unwrap();
                    for c in [10, 20, 42] {
                        p.codes.push((c, e.num(c).unwrap_or(0.0).to_string()));
                    }
                }
            }
            ("SEQEND", true) => open = false,
            _ => {
                open = false;
                out.push(e);
            }
        }
    }
    out
}

fn arc_by_bulge(a: DVec2, b: DVec2, bulge: f64) -> Shape {
    let sweep = 4.0 * bulge.atan();
    let d = b - a;
    let r = d.length() / (2.0 * (sweep / 2.0).sin().abs());
    let mid = (a + b) / 2.0;
    let h = d.length() / 2.0 / (sweep / 2.0).tan();
    let c = mid + d.normalize_or_zero().perp() * h;
    let (from, to) = if bulge > 0.0 { (a, b) } else { (b, a) };
    Shape::Arc(c, r, (from - c).to_angle(), ((to - c).to_angle() - (from - c).to_angle()).rem_euclid(TAU))
}

/// A point of a B-spline with weights (de Boor).
fn nurbs(t: f64, degree: usize, knots: &[f64], ctrl: &[DVec2], w: &[f64]) -> DVec2 {
    let n = ctrl.len();
    let k = (degree..n).rfind(|i| t >= knots[*i]).unwrap_or(degree);
    let mut d: Vec<(DVec2, f64)> = (0..=degree).map(|j| (ctrl[k - degree + j] * w[k - degree + j], w[k - degree + j])).collect();
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = k - degree + j;
            let den = knots[i + degree + 1 - r] - knots[i];
            let a = if den.abs() < 1e-300 { 0.0 } else { (t - knots[i]) / den };
            d[j] = (d[j - 1].0 * (1.0 - a) + d[j].0 * a, d[j - 1].1 * (1.0 - a) + d[j].1 * a);
        }
    }
    d[degree].0 / if d[degree].1.abs() < 1e-300 { 1.0 } else { d[degree].1 }
}

impl Reader {
    fn skip(&mut self, kind: &str) {
        *self.skipped.entry(kind.to_string()).or_default() += 1;
    }

    fn add(&mut self, e: &Ent, by: &Affine, depth: usize) {
        // Paper space, and what is switched off.
        if e.num(67) == Some(1.0) || e.num(60) == Some(1.0) || self.shapes.len() > MOST {
            return;
        }
        // Seen from below: mirrored.
        let flip = Affine { x: -DVec2::X, ..Affine::ONE };
        let below = e.num(230).is_some_and(|z| z < -0.5);
        let m = if below && !matches!(e.kind.as_str(), "LINE" | "POINT" | "SPLINE" | "ELLIPSE") { by.after(&flip) } else { *by };
        match e.kind.as_str() {
            "LINE" => self.shapes.push(Shape::Line(m.p(e.at(10)), m.p(e.at(11)))),
            "POINT" => self.shapes.push(Shape::Point(m.p(e.at(10)))),
            "CIRCLE" => self.round(e.at(10), e.num(40).unwrap_or(0.0), 0.0, TAU, &m),
            "ARC" => {
                let (a, b) = (e.num(50).unwrap_or(0.0).to_radians(), e.num(51).unwrap_or(360.0).to_radians());
                let sweep = (b - a).rem_euclid(TAU);
                self.round(e.at(10), e.num(40).unwrap_or(0.0), a, if sweep < 1e-9 { TAU } else { sweep }, &m);
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if e.kind == "POLYLINE" && e.num(70).unwrap_or(0.0) as i32 & (16 | 64) != 0 {
                    return self.skip("MESH");
                }
                let mut v: Vec<(DVec2, f64)> = vec![];
                for (c, t) in &e.codes {
                    let Ok(x) = t.trim().parse::<f64>() else { continue };
                    match (c, v.last_mut()) {
                        (10, _) => v.push((DVec2::new(x, 0.0), 0.0)),
                        (20, Some(p)) => p.0.y = x,
                        (42, Some(p)) => p.1 = x,
                        _ => {}
                    }
                }
                let closed = e.num(70).unwrap_or(0.0) as i32 & 1 != 0;
                let n = v.len();
                for i in 0..if closed { n } else { n.saturating_sub(1) } {
                    let ((a, bulge), (b, _)) = (v[i], v[(i + 1) % n]);
                    if a.distance(b) < 1e-12 {
                        continue;
                    }
                    if bulge.abs() < 1e-9 {
                        self.shapes.push(Shape::Line(m.p(a), m.p(b)));
                    } else if let Shape::Arc(c, r, f, s) = arc_by_bulge(a, b, bulge) {
                        self.round(c, r, f, s, &m);
                    }
                }
            }
            "ELLIPSE" => {
                let (c, major) = (e.at(10), e.at(11));
                let ratio = e.num(40).unwrap_or(1.0);
                let minor = major.perp() * ratio * if below { -1.0 } else { 1.0 };
                let (a, b) = (e.num(41).unwrap_or(0.0), e.num(42).unwrap_or(TAU));
                let sweep = if (b - a).abs() >= TAU - 1e-6 { TAU } else { (b - a).rem_euclid(TAU) };
                let closed = sweep > TAU - 1e-6;
                if closed && (ratio - 1.0).abs() < 1e-9 {
                    return self.round(c, major.length(), 0.0, TAU, &m);
                }
                let n = ((sweep / TAU * 24.0).ceil() as usize).max(4);
                let pts = (0..if closed { n } else { n + 1 }).map(|i| a + sweep * i as f64 / n as f64).map(|t| m.p(c + major * t.cos() + minor * t.sin())).collect();
                self.shapes.push(Shape::Curve(pts, closed));
            }
            "SPLINE" => {
                let degree = e.num(71).unwrap_or(3.0).clamp(1.0, 10.0) as usize;
                let (ctrl, fit) = (e.points(10), e.points(11));
                let knots: Vec<f64> = e.all(40).collect();
                let mut w: Vec<f64> = e.all(41).collect();
                let closed = e.num(70).unwrap_or(0.0) as i32 & 1 != 0;
                w.resize(ctrl.len(), 1.0);
                let mut pts: Vec<DVec2> = vec![];
                if ctrl.len() > degree && knots.len() == ctrl.len() + degree + 1 {
                    let (from, to) = (knots[degree], knots[ctrl.len()]);
                    let spans = (ctrl.len() - degree).min(2000);
                    let n = if degree == 1 { spans } else { (spans * 3).max(6) };
                    pts = (0..=n).map(|i| nurbs(from + (to - from) * i as f64 / n as f64, degree, &knots, &ctrl, &w)).collect();
                } else if fit.len() > 1 {
                    pts = fit;
                }
                if pts.len() < 2 || pts.iter().any(|p| !p.is_finite()) {
                    return self.skip("SPLINE");
                }
                let ring = pts.len() > 3 && (closed || pts[0].distance(pts[pts.len() - 1]) < 1e-9) ;
                if ring && pts[0].distance(pts[pts.len() - 1]) < 1e-6 * pts.iter().map(|p| p.distance(pts[0])).fold(0.0, f64::max) {
                    pts.pop();
                }
                if degree == 1 {
                    let n = pts.len();
                    for i in 0..if ring { n } else { n - 1 } {
                        self.shapes.push(Shape::Line(m.p(pts[i]), m.p(pts[(i + 1) % n])));
                    }
                } else {
                    self.shapes.push(Shape::Curve(pts.into_iter().map(|p| m.p(p)).collect(), ring));
                }
            }
            "INSERT" => {
                let Some((base, list)) = self.blocks.get(e.text(2)).cloned().filter(|_| depth < 12) else { return self.skip("INSERT") };
                let (sx, sy) = (e.num(41).unwrap_or(1.0), e.num(42).unwrap_or(1.0));
                let turn = DVec2::from_angle(e.num(50).unwrap_or(0.0).to_radians());
                let (cols, rows) = (e.num(70).unwrap_or(1.0).clamp(1.0, 500.0) as usize, e.num(71).unwrap_or(1.0).clamp(1.0, 500.0) as usize);
                let step = DVec2::new(e.num(44).unwrap_or(0.0), e.num(45).unwrap_or(0.0));
                for i in 0..cols {
                    for k in 0..rows {
                        let t = Affine { x: turn * sx, y: turn.perp() * sy, o: e.at(10) + turn.rotate(DVec2::new(step.x * i as f64, step.y * k as f64)) };
                        let t = t.after(&Affine { o: -base, ..Affine::ONE });
                        let t = m.after(&t);
                        for x in &list {
                            self.add(x, &t, depth + 1);
                        }
                    }
                }
            }
            "TEXT" | "ATTRIB" => {
                // (An attribute that is not to be seen.)
                if e.kind == "ATTRIB" && e.num(70).unwrap_or(0.0) as i32 & 1 != 0 {
                    return;
                }
                let h = e.num(40).unwrap_or(0.0);
                let (across, up) = (e.num(72).unwrap_or(0.0) as i32, e.num(if e.kind == "ATTRIB" { 74 } else { 73 }).unwrap_or(0.0) as i32);
                let align = match across {
                    1 | 4 => TextAlign::Center,
                    2 => TextAlign::Right,
                    _ => TextAlign::Left,
                };
                // With another alignment the second point is the one.
                let at = if (matches!(across, 1 | 2 | 4) || up > 0) && e.num(11).is_some() { e.at(11) } else { e.at(10) };
                let down = if across == 4 || up == 2 { h / 2.0 } else if up == 3 { h } else { 0.0 };
                self.say(&[plain(e.text(1))], at, h, e.num(50).unwrap_or(0.0).to_radians(), down, align, e.num(41).unwrap_or(1.0), &m);
            }
            "MTEXT" => {
                let h = e.num(40).unwrap_or(0.0);
                let all: String = e.codes.iter().filter(|c| c.0 == 3).chain(e.codes.iter().filter(|c| c.0 == 1)).map(|c| c.1.as_str()).collect();
                let lines: Vec<String> = unformatted(&all).lines().map(|l| l.trim_end().to_string()).collect();
                let angle = match (e.num(11), e.num(21)) {
                    (Some(x), y) => DVec2::new(x, y.unwrap_or(0.0)).to_angle(),
                    _ => e.num(50).unwrap_or(0.0).to_radians(),
                };
                let place = (e.num(71).unwrap_or(1.0) as i32 - 1).clamp(0, 8);
                let align = [TextAlign::Left, TextAlign::Center, TextAlign::Right][place as usize % 3];
                let rest = (lines.len().max(1) - 1) as f64 * h * LEADING;
                let down = match place / 3 {
                    0 => h,
                    1 => (h - rest) / 2.0,
                    _ => -rest,
                };
                self.say(&lines, e.at(10), h, angle, down, align, 1.0, &m);
            }
            // Without a shape of their own.
            "VIEWPORT" | "ATTDEF" | "SEQEND" | "BLOCK" | "ENDBLK" => {}
            k => self.skip(k),
        }
    }

    /// Lines of text under each other; the baseline of the first is `down`
    /// below `at`.
    #[allow(clippy::too_many_arguments)]
    fn say(&mut self, lines: &[String], at: DVec2, h: f64, angle: f64, down: f64, align: TextAlign, wide: f64, m: &Affine) {
        let along = DVec2::from_angle(angle);
        let (to, up) = (m.v(along), m.v(along.perp()));
        let height = h * up.length();
        if !(height.is_finite() && height > 0.0) {
            return;
        }
        for (i, l) in lines.iter().enumerate().filter(|l| !l.1.trim().is_empty()) {
            if self.words.len() >= MOST_WORDS {
                return self.skip("TEXT");
            }
            let at = m.p(at - along.perp() * (down + i as f64 * h * LEADING));
            // (In a mirrored block text is still read from left to right.)
            let mirrored = to.perp_dot(up) < 0.0;
            let turn = if mirrored { up.to_angle() - PI / 2.0 } else { to.to_angle() };
            let width = if wide.is_finite() { (wide * 100.0 * to.length() / up.length()).clamp(5.0, 1000.0) } else { 100.0 };
            self.words.push(Words { at, text: l.trim().to_string(), height, angle_deg: turn.to_degrees(), align, width_pct: width });
        }
    }

    fn round(&mut self, c: DVec2, r: f64, from: f64, sweep: f64, m: &Affine) {
        if r <= 0.0 || !r.is_finite() {
            return;
        }
        let full = sweep > TAU - 1e-9;
        match m.round() {
            Some((k, _)) if full => self.shapes.push(Shape::Circle(m.p(c), r * k)),
            Some((k, mirrored)) => {
                let start = if mirrored { from + sweep } else { from };
                self.shapes.push(Shape::Arc(m.p(c), r * k, m.v(DVec2::from_angle(start)).to_angle(), sweep));
            }
            None => {
                let n = ((sweep / TAU * 24.0).ceil() as usize).max(4);
                let pts = (0..if full { n } else { n + 1 }).map(|i| m.p(c + DVec2::from_angle(from + sweep * i as f64 / n as f64) * r)).collect();
                self.shapes.push(Shape::Curve(pts, full));
            }
        }
    }
}

/// From one line of a paragraph to the next, for capitals 1 high.
const LEADING: f64 = 5.0 / 3.0;

/// The signs that TEXT writes as "%%c", and "\\U+00E9".
fn plain(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("%%") {
            let sign = match r.chars().next().map(|c| c.to_ascii_lowercase()) {
                Some('d') => Some("°"),
                Some('c') => Some("Ø"),
                Some('p') => Some("±"),
                Some('%') => Some("%"),
                Some('u' | 'o' | 'k') => Some(""),
                _ => None,
            };
            if let Some(s) = sign {
                out += s;
                rest = &r[1..];
                continue;
            }
        }
        if let Some(x) = rest.strip_prefix("\\U+").and_then(|r| r.get(..4)).and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
            out.push(x);
            rest = &rest[7..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// MTEXT without what it says of fonts, colors and heights.
fn unformatted(t: &str) -> String {
    let t = plain(t);
    let mut out = String::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' | '}' => {}
            '\\' => match it.next() {
                Some('P' | 'X' | 'N') => out.push('\n'),
                Some('~') => out.push(' '),
                Some(x @ ('\\' | '{' | '}')) => out.push(x),
                // Up to a semicolon: font, color, height, width, tracking...
                Some('f' | 'F' | 'C' | 'c' | 'H' | 'W' | 'Q' | 'T' | 'A' | 'p') => while it.next().is_some_and(|c| c != ';') {},
                // Stacked: "1^2;" or "1/2;" or "1#2;".
                Some('S') => out.extend(it.by_ref().take_while(|c| *c != ';').map(|c| if matches!(c, '^' | '#') { '/' } else { c })),
                // Underlined and the like, on and off.
                _ => {}
            },
            '^' => match it.next() {
                Some('J') => out.push('\n'),
                Some('I') => out.push(' '),
                Some(' ') => out.push('^'),
                _ => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Ends that meet become one point.
fn draw(shapes: &[Shape]) -> (Sketch, usize, bool) {
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for p in shapes.iter().flat_map(|s| match s {
        Shape::Line(a, b) => vec![*a, *b],
        Shape::Arc(c, ..) | Shape::Circle(c, _) | Shape::Point(c) => vec![*c],
        Shape::Curve(p, _) => p.clone(),
    }) {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let tol = ((hi - lo).length() * 1e-7).max(1e-6);
    let mut grid: HashMap<(i64, i64), Vec<PointId>> = HashMap::new();
    let mut s = Sketch::new();
    let fixed = shapes.len() > FREE;
    let mut count = 0;
    for shape in shapes {
        let n = s.entities.len();
        let mut end = |s: &mut Sketch, p: DVec2| -> PointId {
            let k = ((p.x / tol).floor() as i64, (p.y / tol).floor() as i64);
            for i in -1..=1 {
                for j in -1..=1 {
                    if let Some(q) = grid.get(&(k.0 + i, k.1 + j)).and_then(|v| v.iter().find(|q| s.p(**q).distance(p) <= tol)) {
                        return *q;
                    }
                }
            }
            let q = s.add_point(p);
            grid.entry(k).or_default().push(q);
            q
        };
        match shape {
            Shape::Line(a, b) => {
                let (a, b) = (end(&mut s, *a), end(&mut s, *b));
                if a != b {
                    s.add_line(a, b, false);
                }
            }
            // Two halves: those have no radius that could change.
            Shape::Circle(c, r) if fixed => {
                let (a, b, c) = (s.add_point(*c + DVec2::X * *r), s.add_point(*c - DVec2::X * *r), s.add_point(*c));
                s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
                s.add_entity(EntityKind::Arc { center: c, start: b, end: a }, false);
            }
            Shape::Circle(c, r) => {
                let c = s.add_point(*c);
                s.add_entity(EntityKind::Circle { center: c, radius: *r }, false);
            }
            Shape::Arc(c, r, from, sweep) => {
                let (a, b) = (end(&mut s, *c + DVec2::from_angle(*from) * *r), end(&mut s, *c + DVec2::from_angle(from + sweep) * *r));
                if a != b {
                    // The joined ends decide; the center is put between them.
                    let (pa, pb) = (s.p(a), s.p(b));
                    let (m, u) = ((pa + pb) / 2.0, (pb - pa).normalize_or_zero().perp());
                    let center = if pa.distance(pb) < r * 1e-3 { *c } else { m + u * u.dot(*c - m) };
                    let c = s.add_point(center);
                    s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
                } else if *sweep > PI {
                    let c = s.add_point(*c);
                    s.add_entity(EntityKind::Circle { center: c, radius: *r }, false);
                }
            }
            Shape::Curve(p, closed) => {
                let mut ids: Vec<PointId> = vec![];
                let last = p.len() - 1;
                for (i, q) in p.iter().enumerate() {
                    let id = if !closed && (i == 0 || i == last) { end(&mut s, *q) } else { s.add_point(*q) };
                    if ids.last() != Some(&id) {
                        ids.push(id);
                    }
                }
                if ids.len() > 1 {
                    s.add_spline(ids, *closed, false);
                }
            }
            Shape::Point(p) => {
                let p = s.add_point(*p);
                s.add_entity(EntityKind::Point { p }, false);
            }
        }
        count += (s.entities.len() > n) as usize;
    }
    if fixed {
        s.points.iter_mut().for_each(|p| p.fixed = true);
    }
    (s, count, fixed)
}

/// Save Sketch as DXF: the lines, circles and arcs of a sketch as they are,
/// splines and ellipses as polylines, in millimetres. Construction geometry
/// goes on a layer of its own; points and model references are left out.
pub fn write(s: &Sketch) -> String {
    let mut out = String::new();
    let mut put = |code: i32, v: String| {
        out += &format!("{code}\r\n{v}\r\n");
    };
    for (c, v) in [(0, "SECTION"), (2, "HEADER"), (9, "$INSUNITS"), (70, "4"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES")] {
        put(c, v.to_string());
    }
    let n = |v: f64| format!("{v:.6}");
    let deg = |v: DVec2| v.y.atan2(v.x).to_degrees().rem_euclid(360.0);
    for (e, x) in s.live_entities() {
        if x.reference.is_some() || x.plane.is_some() {
            continue;
        }
        let layer = if x.construction { "CONSTRUCTION" } else { "0" };
        match x.kind {
            EntityKind::Point { .. } => {}
            EntityKind::Line { a, b } => {
                let (a, b) = (s.p(a), s.p(b));
                put(0, "LINE".into());
                put(8, layer.into());
                for (c, v) in [(10, a.x), (20, a.y), (30, 0.0), (11, b.x), (21, b.y), (31, 0.0)] {
                    put(c, n(v));
                }
            }
            EntityKind::Circle { center, radius } => {
                let c = s.p(center);
                put(0, "CIRCLE".into());
                put(8, layer.into());
                for (k, v) in [(10, c.x), (20, c.y), (30, 0.0), (40, radius)] {
                    put(k, n(v));
                }
            }
            EntityKind::Arc { center, start, end } => {
                let c = s.p(center);
                put(0, "ARC".into());
                put(8, layer.into());
                for (k, v) in [(10, c.x), (20, c.y), (30, 0.0), (40, s.p(start).distance(c)), (50, deg(s.p(start) - c)), (51, deg(s.p(end) - c))] {
                    put(k, n(v));
                }
            }
            EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => {
                let pts = crate::sketch_ops::entity_samples(s, e);
                for w in pts.windows(2) {
                    put(0, "LINE".into());
                    put(8, layer.into());
                    for (c, v) in [(10, w[0].x), (20, w[0].y), (30, 0.0), (11, w[1].x), (21, w[1].y), (31, 0.0)] {
                        put(c, n(v));
                    }
                }
            }
        }
    }
    put(0, "ENDSEC".into());
    put(0, "EOF".into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_where_they_are_read() {
        let f = |ents: &str| read(format!("0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n0\nTEXT\n10\n1\n20\n0\n40\n2\n1\nIn\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{ents}0\nENDSEC\n0\nEOF\n").as_bytes()).unwrap().sketch;
        let one = |s: &Sketch, i: usize| {
            let t = &s.texts[i];
            (t.resolved.clone(), s.p(s.text_point(t)), t.height, t.angle_deg.round())
        };
        // In the middle of its second point.
        let s = f("0\nTEXT\n10\n0\n20\n0\n40\n3\n1\n%%c20 \\U+00E9\n72\n1\n73\n2\n11\n10\n21\n20\n");
        assert_eq!(one(&s, 0), ("Ø20 é".into(), DVec2::new(10.0, 18.5), 3.0, 0.0));
        assert_eq!(s.texts[0].align, TextAlign::Center);
        // A paragraph, from its upper left, with its formatting left out.
        let s = f("0\nMTEXT\n10\n0\n20\n100\n40\n3\n71\n1\n50\n90\n3\n{\\fArial|b0;Hall \n1\n\\H2x;1}\\P\\S1/2; {\\C1;m}\n");
        assert_eq!((s.texts.len(), one(&s, 0).0, one(&s, 1).0), (2, "Hall 1".into(), "1/2 m".into()));
        assert!(one(&s, 0).1.distance(DVec2::new(3.0, 100.0)) < 1e-9 && one(&s, 1).1.distance(DVec2::new(8.0, 100.0)) < 1e-9 && one(&s, 0).3 == 90.0);
        // In a block that is larger and turned; and in a mirrored one.
        let s = f("0\nINSERT\n2\nB\n10\n5\n20\n5\n41\n10\n42\n10\n50\n90\n0\nINSERT\n2\nB\n10\n0\n20\n0\n41\n-1\n42\n1\n");
        assert!(one(&s, 0).1.distance(DVec2::new(5.0, 15.0)) < 1e-9 && one(&s, 0).2 == 20.0 && one(&s, 0).3 == 90.0);
        assert_eq!(one(&s, 1).3, 0.0);
    }

    fn file(units: i32, blocks: &str, ents: &str) -> Vec<u8> {
        // Written as "code value" pairs, one a line.
        let pairs = |s: &str| s.split_whitespace().map(|w| format!("{w}\n")).collect::<String>();
        format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{units}\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n", pairs(blocks), pairs(ents)).into_bytes()
    }

    fn area(s: &Sketch) -> f64 {
        let a = |l: &crate::profile::Loop| crate::profile::signed_area(&crate::profile::loop_polygon(l)).abs();
        crate::profile::regions(s).iter().map(|r| a(&r.outer) - r.holes.iter().map(a).sum::<f64>()).sum()
    }

    #[test]
    fn lines_and_arcs_make_a_profile() {
        // A slot of two lines and two arcs, in inches, with gaps of rounding.
        let f = file(1, "", "0 LINE 10 0 20 0 11 2 21 0 0 LINE 10 2.00000001 20 1 11 0 21 1 0 ARC 10 2 20 0.5 40 0.5 50 270 51 90 0 ARC 10 0 20 0.5 40 0.5 50 90 51 270");
        let r = read(&f).unwrap();
        assert_eq!((r.count, r.fixed, r.skipped.len()), (4, false, 0));
        let want = (2.0 + PI * 0.25) * 25.4 * 25.4;
        assert!((area(&r.sketch) - want).abs() < 0.005 * want, "{} {want}", area(&r.sketch));
        let mut s = r.sketch.clone();
        assert!(s.solve());
        assert!((area(&s) - want).abs() < 0.005 * want);
    }

    #[test]
    fn inserted_into_a_sketch() {
        // The slot, in mm, put into a sketch that has a circle, moved by (100, 50).
        let r = read(&file(4, "", "0 LINE 10 0 20 0 11 20 21 0 0 LINE 10 20 20 10 11 0 21 10 0 ARC 10 20 20 5 40 5 50 270 51 90 0 ARC 10 0 20 5 40 5 50 90 51 270")).unwrap();
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::new(-30.0, 0.0));
        s.add_entity(EntityKind::Circle { center: c, radius: 4.0 }, false);
        let t = crate::sketch_ops::Placement { center: DVec2::ZERO, angle: 0.0, scale: 1.0, shift: DVec2::new(100.0, 50.0) };
        let made = crate::sketch_ops::insert_sketch(&mut s, &r.sketch, &t);
        assert_eq!(made.len(), 4);
        assert_eq!(s.live_entities().count(), 5);
        // Two regions: the circle and the slot, which is closed still.
        let regions = crate::profile::regions(&s);
        assert_eq!(regions.len(), 2);
        let want = PI * 16.0 + 200.0 + PI * 25.0;
        assert!((area(&s) - want).abs() < 0.01 * want, "{} {want}", area(&s));
        let lo = made.iter().flat_map(|e| s.entity_points(*e)).map(|p| s.p(p)).fold(DVec2::splat(f64::MAX), DVec2::min);
        assert!((lo - DVec2::new(100.0, 50.0)).length() < 1e-6, "{lo}");
        // Free to move: the sketch is under defined.
        s.solve();
        assert_eq!(s.state(), crate::sketch::DefinitionState::UnderDefined);
    }

    #[test]
    fn written_and_read_back() {
        // The slot and a circle, written out and read again: the same.
        let r = read(&file(4, "", "0 LINE 10 0 20 0 11 20 21 0 0 LINE 10 20 20 10 11 0 21 10 0 ARC 10 20 20 5 40 5 50 270 51 90 0 ARC 10 0 20 5 40 5 50 90 51 270 0 CIRCLE 10 50 20 5 40 3")).unwrap();
        let text = write(&r.sketch);
        let back = read(text.as_bytes()).unwrap();
        assert_eq!(back.count, 5);
        assert!((area(&back.sketch) - area(&r.sketch)).abs() < 1e-6, "{} {}", area(&back.sketch), area(&r.sketch));
        assert_eq!(crate::profile::regions(&back.sketch).len(), 2);
    }

    #[test]
    fn polylines_with_bulges() {
        // The same slot, closed, by bulges; and as an old polyline, seen from below.
        let f = file(4, "", "0 LWPOLYLINE 90 4 70 1 10 0 20 0 10 2 20 0 42 1 10 2 20 1 10 0 20 1 42 1");
        assert!((area(&read(&f).unwrap().sketch) - (2.0 + PI * 0.25)).abs() < 0.01);
        let f = file(4, "", "0 POLYLINE 66 1 70 1 10 0 20 0 230 -1 0 VERTEX 10 1 20 0 0 VERTEX 10 3 20 0 42 1 0 VERTEX 10 3 20 1 0 VERTEX 10 1 20 1 42 1 0 SEQEND");
        let s = read(&f).unwrap().sketch;
        assert!((area(&s) - (2.0 + PI * 0.25)).abs() < 0.005 * area(&s), "{}", area(&s));
        let (lo, hi) = s.bounds().unwrap();
        assert!(hi.x < 0.0 && lo.x < -2.9, "{lo} {hi}");
    }

    #[test]
    fn blocks_ellipses_and_splines() {
        let block = "0 BLOCK 2 HOLE 10 1 20 1 0 CIRCLE 10 1 20 1 40 1 0 ENDBLK";
        // Twice the size, turned, at 10, 20; and a grid of them.
        let s = read(&file(4, block, "0 INSERT 2 HOLE 10 10 20 20 41 2 42 2 50 30 0 INSERT 2 HOLE 10 0 20 0 70 3 71 2 44 5 45 5")).unwrap();
        assert_eq!(s.count, 7);
        let whole: f64 = s.sketch.live_entities().filter_map(|(i, _)| s.sketch.radius(i)).map(|r| r * r).sum();
        assert!((whole - 10.0).abs() < 1e-6, "{whole}");
        // Squeezed, a circle becomes an ellipse.
        let s = read(&file(4, block, "0 INSERT 2 HOLE 10 0 20 0 41 3 42 1")).unwrap().sketch;
        assert!((area(&s) - 3.0 * PI).abs() < 0.1, "{}", area(&s));
        let s = read(&file(4, "", "0 ELLIPSE 10 0 20 0 11 4 21 0 40 0.5 41 0 42 6.283185307179586")).unwrap().sketch;
        assert!((area(&s) - 8.0 * PI).abs() < 0.2, "{}", area(&s));
        // A circle as a rational spline.
        let h = "0.7071067811865476";
        let f = format!("0 SPLINE 70 1 71 2 40 0 40 0 40 0 40 1 40 1 40 2 40 2 40 3 40 3 40 4 40 4 40 4 41 1 41 {h} 41 1 41 {h} 41 1 41 {h} 41 1 41 {h} 41 1 10 2 20 0 10 2 20 2 10 0 20 2 10 -2 20 2 10 -2 20 0 10 -2 20 -2 10 0 20 -2 10 2 20 -2 10 2 20 0");
        let s = read(&file(4, "", &f)).unwrap().sketch;
        assert!((area(&s) - 4.0 * PI).abs() < 0.1, "{}", area(&s));
    }

    #[test]
    fn what_cannot_be_read_is_told() {
        let r = read(&file(0, "", "0 LINE 10 0 20 0 11 1 21 0 0 TEXT 1 hello 40 5 0 HATCH 2 x 0 LINE 67 1 10 5 20 5 11 6 21 6")).unwrap();
        assert_eq!((r.count, r.texts, r.skipped), (1, 1, vec![("HATCH".to_string(), 1)]));
        assert!(read(b"AutoCAD Binary DXF\r\n\x1a\0").unwrap_err().contains("binary"));
        assert!(read(b"hello\nworld\n").is_err() && read(b"").is_err());
        // A block within itself does not go on forever.
        let r = read(&file(4, "0 BLOCK 2 A 10 0 20 0 0 LINE 10 0 20 0 11 1 21 1 0 INSERT 2 A 10 1 20 1 0 ENDBLK", "0 INSERT 2 A 10 0 20 0"));
        assert!(r.is_ok());
        // Cut off anywhere.
        let f = file(1, "", "0 LWPOLYLINE 90 4 70 1 10 0 20 0 10 2 20 0 42 1 10 2 20 1 10 0 20 1 42 1");
        for n in 0..f.len() {
            let _ = read(&f[..n]);
        }
    }

    #[test]
    fn large_files_are_fixed_and_quick() {
        let mut e = String::new();
        for i in 0..4000 {
            e += &format!("0 LINE 10 {i} 20 0 11 {} 21 {} 0 CIRCLE 10 {i} 20 50 40 0.4 ", i + 1, i % 2);
        }
        let t = std::time::Instant::now();
        let r = read(&file(4, "", &e)).unwrap();
        assert!(r.fixed && r.count == 8000);
        let read_in = t.elapsed();
        let mut s = r.sketch;
        assert!(s.solve());
        println!("8000 entities: read in {read_in:?}, solved in {:?}", t.elapsed() - read_in);
        assert!(t.elapsed().as_secs() < 20);
    }
}
