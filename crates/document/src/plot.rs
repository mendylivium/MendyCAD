//! What a sheet is made of once it is laid out, and how it is written to PDF
//! and DXF. Millimetres on paper, from the lower left corner.

use glam::DVec2;
use std::fmt::Write;
use std::sync::Arc;

use crate::art::{Art, Shape};
use crate::text::{SketchText, TextAlign};

pub type Rgb = [u8; 3];
pub const BLACK: Rgb = [0, 0, 0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dash {
    Solid,
    Hidden,
    Center,
    Phantom,
}

impl Dash {
    /// Lengths of the strokes and gaps.
    pub fn pattern(self) -> &'static [f64] {
        match self {
            Dash::Solid => &[],
            Dash::Hidden => &[2.0, 1.0],
            Dash::Center => &[8.0, 1.5, 1.5, 1.5],
            Dash::Phantom => &[8.0, 1.5, 1.5, 1.5, 1.5, 1.5],
        }
    }
}

#[derive(Clone, Debug)]
pub enum Prim {
    Line { pts: Vec<DVec2>, width: f64, dash: Dash, color: Rgb },
    /// Even-odd.
    Fill { polys: Vec<Vec<DVec2>>, color: Rgb },
    /// `at`: the baseline. `align`: 0 left, 0.5 center, 1 right.
    Text { at: DVec2, height: f64, text: String, angle: f64, align: f64, color: Rgb },
    /// From its lower left corner, this large.
    Picture { at: DVec2, size: DVec2, art: Arc<Art> },
}

#[derive(Clone, Debug)]
pub struct Page {
    pub size: DVec2,
    pub prims: Vec<Prim>,
}

/// The outlines of one line of text; its letters start at x = 0.
fn letters(text: &str, height: f64) -> Vec<Vec<DVec2>> {
    let mut t = SketchText::new(0);
    t.resolved = text.to_string();
    t.height = height;
    t.align = TextAlign::Left;
    crate::text::on_sheet(&t)
}

pub fn text_width(text: &str, height: f64) -> f64 {
    crate::text::advance(text, height)
}

/// The letters of a text as polygons on the sheet.
pub fn text_polys(at: DVec2, height: f64, text: &str, angle: f64, align: f64) -> Vec<Vec<DVec2>> {
    let shift = DVec2::new(-text_width(text, height) * align, 0.0);
    let rot = DVec2::from_angle(angle);
    letters(text, height).into_iter().map(|p| p.into_iter().map(|q| at + rot.rotate(q + shift)).collect()).collect()
}

/// Parts of a polyline inside (or outside) a circle.
pub fn clip_circle(pts: &[DVec2], c: DVec2, r: f64, inside: bool) -> Vec<Vec<DVec2>> {
    let mut ranges = vec![];
    for w in pts.windows(2) {
        let (p, d) = (w[0] - c, w[1] - w[0]);
        let (a, b, k) = (d.length_squared(), p.dot(d), p.length_squared() - r * r);
        let disc = b * b - a * k;
        // The stretch of the segment inside the circle.
        let (t0, t1) = if a < 1e-24 {
            if k < 0.0 { (0.0, 1.0) } else { (0.0, 0.0) }
        } else if disc <= 0.0 {
            (0.0, 0.0)
        } else {
            (((-b - disc.sqrt()) / a).clamp(0.0, 1.0), ((-b + disc.sqrt()) / a).clamp(0.0, 1.0))
        };
        ranges.push(if inside { vec![(t0, t1)] } else { vec![(0.0, t0), (t1, 1.0)] });
    }
    joined(pts, &ranges)
}

/// Parts of a polyline where a coordinate is at most (or at least) a value.
pub fn clip_half(pts: &[DVec2], upright: bool, at: f64, below: bool) -> Vec<Vec<DVec2>> {
    let f = |p: DVec2| (if upright { p.x } else { p.y } - at) * if below { 1.0 } else { -1.0 };
    let mut ranges = vec![];
    for w in pts.windows(2) {
        let (a, b) = (f(w[0]), f(w[1]));
        ranges.push(match (a <= 0.0, b <= 0.0) {
            (true, true) => vec![(0.0, 1.0)],
            (true, false) => vec![(0.0, a / (a - b))],
            (false, true) => vec![(a / (a - b), 1.0)],
            (false, false) => vec![],
        });
    }
    joined(pts, &ranges)
}

/// The part of a convex polygon where `side` is not above zero (it is linear).
fn cut_convex(pts: &[DVec2], side: impl Fn(DVec2) -> f64) -> Vec<DVec2> {
    let mut out = Vec::with_capacity(pts.len() + 1);
    for (i, b) in pts.iter().enumerate() {
        let a = pts[(i + pts.len() - 1) % pts.len()];
        let (x, y) = (side(a), side(*b));
        if (x <= 0.0) != (y <= 0.0) {
            out.push(a + (*b - a) * (x / (x - y)));
        }
        if y <= 0.0 {
            out.push(*b);
        }
    }
    if out.len() < 3 { vec![] } else { out }
}

/// The part of a filled convex polygon inside a circle.
pub fn fill_in_circle(pts: &[DVec2], c: DVec2, r: f64) -> Vec<DVec2> {
    if pts.iter().all(|q| q.distance(c) <= r) {
        return pts.to_vec();
    }
    let (lo, hi) = pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |b, q| (b.0.min(*q), b.1.max(*q)));
    if c.clamp(lo, hi).distance(c) >= r {
        return vec![];
    }
    // The circle as a polygon, which lies within a thousandth of it.
    const N: usize = 96;
    let mut out = pts.to_vec();
    let flat = r * (std::f64::consts::PI / N as f64).cos();
    for i in 0..N {
        let d = DVec2::from_angle(i as f64 * std::f64::consts::TAU / N as f64);
        out = cut_convex(&out, |q| (q - c).dot(d) - flat);
        if out.is_empty() {
            break;
        }
    }
    out
}

/// The part of a filled convex polygon where a coordinate is at most (or at
/// least) a value.
pub fn fill_in_half(pts: &[DVec2], upright: bool, at: f64, below: bool) -> Vec<DVec2> {
    cut_convex(pts, |q| (if upright { q.x } else { q.y } - at) * if below { 1.0 } else { -1.0 })
}

/// The polylines made of the given stretches of each segment.
fn joined(pts: &[DVec2], ranges: &[Vec<(f64, f64)>]) -> Vec<Vec<DVec2>> {
    let mut out: Vec<Vec<DVec2>> = vec![];
    let mut open = false;
    for (w, list) in pts.windows(2).zip(ranges) {
        let mut reaches_end = false;
        for &(t0, t1) in list {
            if t1 - t0 < 1e-12 {
                continue;
            }
            if !(open && t0 < 1e-12) {
                out.push(vec![w[0].lerp(w[1], t0)]);
            }
            if let Some(l) = out.last_mut() {
                l.push(w[0].lerp(w[1], t1));
            }
            open = false;
            reaches_end = t1 > 1.0 - 1e-12;
        }
        open = reaches_end;
    }
    out
}

/// Hatching of an area given as triangles: lines at `angle`, `gap` apart.
pub fn hatch(tris: &[[DVec2; 3]], gap: f64, angle: f64) -> Vec<[DVec2; 2]> {
    let (u, v) = (DVec2::from_angle(angle), DVec2::from_angle(angle).perp());
    let mut rows: std::collections::BTreeMap<i64, Vec<(f64, f64)>> = Default::default();
    for t in tris {
        let s = t.map(|p| DVec2::new(p.dot(u), p.dot(v)));
        let lo = s[0].y.min(s[1].y).min(s[2].y);
        let hi = s[0].y.max(s[1].y).max(s[2].y);
        let (from, to) = ((lo / gap).ceil() as i64, (hi / gap).floor() as i64);
        if to - from > 100_000 {
            continue;
        }
        for k in from..=to {
            let y = k as f64 * gap;
            let mut x: Vec<f64> = vec![];
            for i in 0..3 {
                let (a, b) = (s[i], s[(i + 1) % 3]);
                if (a.y <= y) != (b.y <= y) {
                    x.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
            if x.len() == 2 {
                rows.entry(k).or_default().push((x[0].min(x[1]), x[0].max(x[1])));
            }
        }
    }
    let mut out = vec![];
    for (k, mut list) in rows {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |x: f64| u * x + v * (k as f64 * gap);
        let mut cur = list[0];
        for r in &list[1..] {
            if r.0 <= cur.1 + gap * 1e-3 {
                cur.1 = cur.1.max(r.1);
            } else {
                out.push([at(cur.0), at(cur.1)]);
                cur = *r;
            }
        }
        out.push([at(cur.0), at(cur.1)]);
    }
    out
}

// ---------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------

/// A PDF of vectors only: letters become outlines, so no font is needed.
pub fn pdf(pages: &[Page]) -> Vec<u8> {
    pdf_with(&pages.iter().map(|p| (p.clone(), vec![])).collect::<Vec<_>>())
}

/// A picture on a page, beneath all that is drawn; mm from the lower left.
#[derive(Clone, Debug)]
pub struct Image {
    pub at: DVec2,
    pub size: DVec2,
    pub px: [usize; 2],
    /// Red, green and blue of each, from the upper left.
    pub rgb: Vec<u8>,
}

/// A PDF object of pixels; `mask`: how solid each is, in another object.
fn image_object(px: [usize; 2], space: &str, data: &[u8], mask: Option<usize>) -> Vec<u8> {
    let z = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
    let mask = mask.map_or(String::new(), |n| format!(" /SMask {n} 0 R"));
    let mut b = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{space} /BitsPerComponent 8{mask} /Filter /FlateDecode /Length {} >>\nstream\n", px[0], px[1], z.len()).into_bytes();
    b.extend(z);
    b.extend_from_slice(b"\nendstream");
    b
}

pub fn pdf_with(pages: &[(Page, Vec<Image>)]) -> Vec<u8> {
    const MM: f64 = 72.0 / 25.4;
    // The first is the catalog, the second the list of pages.
    let mut objects: Vec<Vec<u8>> = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), vec![]];
    let add = |objects: &mut Vec<Vec<u8>>, body: Vec<u8>| {
        objects.push(body);
        objects.len()
    };
    let mut kids = vec![];
    // A logo is in the file once, however many sheets show it.
    let mut known: Vec<(*const Art, usize)> = vec![];
    for (p, beneath) in pages {
        let page = add(&mut objects, vec![]);
        let content = add(&mut objects, vec![]);
        kids.push(format!("{page} 0 R"));
        let mut named = String::new();
        let mut s = String::new();
        for (k, i) in beneath.iter().enumerate() {
            let n = add(&mut objects, image_object(i.px, "DeviceRGB", &i.rgb, None));
            let _ = write!(named, "/I{k} {n} 0 R ");
            let _ = writeln!(s, "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /I{k} Do Q", i.size.x * MM, i.size.y * MM, i.at.x * MM, i.at.y * MM);
        }
        let mut solid: Vec<u32> = vec![];
        for prim in &p.prims {
            let Prim::Picture { art, .. } = prim else { continue };
            match &**art {
                Art::Shapes { shapes, .. } => solid.extend(shapes.iter().map(|s| percent(s.alpha))),
                Art::Pixels(x) => {
                    let at = Arc::as_ptr(art);
                    let n = known.iter().find(|k| k.0 == at).map(|k| k.1).unwrap_or_else(|| {
                        let alpha: Vec<u8> = x.rgba.chunks_exact(4).map(|q| q[3]).collect();
                        let mask = alpha.iter().any(|a| *a < 255).then(|| add(&mut objects, image_object(x.px, "DeviceGray", &alpha, None)));
                        let rgb: Vec<u8> = x.rgba.chunks_exact(4).flat_map(|q| [q[0], q[1], q[2]]).collect();
                        let n = add(&mut objects, image_object(x.px, "DeviceRGB", &rgb, mask));
                        known.push((at, n));
                        n
                    });
                    if !named.contains(&format!("/P{n} ")) {
                        let _ = write!(named, "/P{n} {n} 0 R ");
                    }
                }
            }
        }
        solid.sort_unstable();
        solid.dedup();
        solid.retain(|a| *a < 100);
        let states: String = solid.iter().map(|a| format!("/A{a} << /ca {} /CA {} >> ", f64::from(*a) / 100.0, f64::from(*a) / 100.0)).collect();
        let mut with = String::new();
        for (what, list) in [("XObject", &named), ("ExtGState", &states)] {
            if !list.is_empty() {
                let _ = write!(with, " /{what} << {list}>>");
            }
        }
        s.push_str(&stream(p, MM, &|art| known.iter().find(|k| k.0 == Arc::as_ptr(art)).map_or(0, |k| k.1)));
        objects[page - 1] = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources <<{with} >> /Contents {content} 0 R >>", p.size.x * MM, p.size.y * MM).into_bytes();
        objects[content - 1] = format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len()).into_bytes();
    }
    objects[1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).into_bytes();
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut tail = format!("0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (n, body) in objects.iter().enumerate() {
        let _ = write!(tail, "{:010} 00000 n \n", out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let start = out.len();
    out.extend_from_slice(format!("xref\n{tail}trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn percent(alpha: f64) -> u32 {
    (alpha.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Shapes in the units of the picture's file.
fn shape(s: &mut String, x: &Shape, rgb: &dyn Fn(Rgb) -> String) {
    let a = percent(x.alpha);
    if a == 0 {
        return;
    }
    s.push_str("q ");
    if a < 100 {
        let _ = write!(s, "/A{a} gs ");
    }
    if let Some((c, _)) = x.fill {
        let _ = write!(s, "{} rg ", rgb(c));
    }
    if let Some((c, w)) = x.stroke {
        let _ = write!(s, "{} RG {w:.4} w [] 0 d ", rgb(c));
    }
    for p in &x.paths {
        for (i, q) in p.iter().enumerate() {
            let _ = write!(s, "{:.4} {:.4} {} ", q.x, q.y, if i == 0 { "m" } else { "l" });
        }
        if p.len() > 2 && p[0].distance(p[p.len() - 1]) < 1e-9 {
            s.push_str("h ");
        }
    }
    s.push_str(match (x.fill, x.stroke) {
        (Some((_, true)), Some(_)) => "B* Q\n",
        (Some(_), Some(_)) => "B Q\n",
        (Some((_, true)), None) => "f* Q\n",
        (Some(_), None) => "f Q\n",
        _ => "S Q\n",
    });
}

fn stream(page: &Page, mm: f64, object: &dyn Fn(&Arc<Art>) -> usize) -> String {
    let mut s = format!("{mm:.6} 0 0 {mm:.6} 0 0 cm\n1 J 1 j\n");
    let rgb = |c: Rgb| format!("{:.3} {:.3} {:.3}", c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0);
    let path = |s: &mut String, pts: &[DVec2]| {
        for (i, p) in pts.iter().enumerate() {
            let _ = write!(s, "{:.3} {:.3} {} ", p.x, p.y, if i == 0 { "m" } else { "l" });
        }
    };
    for p in &page.prims {
        match p {
            Prim::Line { pts, width, dash, color } if pts.len() >= 2 => {
                let d: Vec<String> = dash.pattern().iter().map(|v| v.to_string()).collect();
                let _ = write!(s, "{} RG {width:.3} w [{}] 0 d ", rgb(*color), d.join(" "));
                path(&mut s, pts);
                s.push_str("S\n");
            }
            Prim::Line { .. } => {}
            Prim::Fill { polys, color } => fill(&mut s, polys, &rgb(*color), &path),
            Prim::Picture { at, size, art } => match &**art {
                Art::Pixels(_) => {
                    let _ = writeln!(s, "q {:.4} 0 0 {:.4} {:.4} {:.4} cm /P{} Do Q", size.x, size.y, at.x, at.y, object(art));
                }
                Art::Shapes { size: own, shapes } => {
                    let _ = writeln!(s, "q {:.6} 0 0 {:.6} {:.4} {:.4} cm", size.x / own.x.max(1e-9), size.y / own.y.max(1e-9), at.x, at.y);
                    shapes.iter().for_each(|x| shape(&mut s, x, &rgb));
                    s.push_str("Q\n");
                }
            },
            Prim::Text { at, height, text, angle, align, color } => fill(&mut s, &text_polys(*at, *height, text, *angle, *align), &rgb(*color), &path),
        }
    }
    s
}

fn fill(s: &mut String, polys: &[Vec<DVec2>], color: &str, path: &dyn Fn(&mut String, &[DVec2])) {
    if polys.is_empty() {
        return;
    }
    let _ = write!(s, "{color} rg ");
    for p in polys {
        path(s, p);
        s.push_str("h ");
    }
    s.push_str("f*\n");
}

// ---------------------------------------------------------------------
// DXF
// ---------------------------------------------------------------------

/// DXF R12, which everything reads. One sheet per file.
pub fn dxf(page: &Page) -> String {
    let mut s = String::new();
    let mut put = |code: i32, v: &str| {
        let _ = write!(s, "{code}\r\n{v}\r\n");
    };
    let layer = |d: Dash| match d {
        Dash::Solid => ("VISIBLE", "CONTINUOUS", 7),
        Dash::Hidden => ("HIDDEN", "HIDDEN", 8),
        Dash::Center => ("CENTER", "CENTER", 4),
        Dash::Phantom => ("PHANTOM", "PHANTOM", 8),
    };
    let all = [Dash::Solid, Dash::Hidden, Dash::Center, Dash::Phantom];
    for (c, v) in [(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1009"), (9, "$INSUNITS"), (70, "4"), (0, "ENDSEC"), (0, "SECTION"), (2, "TABLES"), (0, "TABLE"), (2, "LTYPE"), (70, "4")] {
        put(c, v);
    }
    for d in all {
        let p = d.pattern();
        for (c, v) in [(0, "LTYPE"), (2, layer(d).1), (70, "0"), (3, ""), (72, "65")] {
            put(c, v);
        }
        put(73, &p.len().to_string());
        put(40, &p.iter().sum::<f64>().to_string());
        for (i, v) in p.iter().enumerate() {
            put(49, &(if i % 2 == 0 { *v } else { -*v }).to_string());
        }
    }
    for (c, v) in [(0, "ENDTAB"), (0, "TABLE"), (2, "LAYER"), (70, "5")] {
        put(c, v);
    }
    let text_layer = ("TEXT", "CONTINUOUS", 7);
    for (name, line, color) in all.map(layer).into_iter().chain([text_layer]) {
        let color = color.to_string();
        for (c, v) in [(0, "LAYER"), (2, name), (70, "0"), (62, color.as_str()), (6, line)] {
            put(c, v);
        }
    }
    for (c, v) in [(0, "ENDTAB"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES")] {
        put(c, v);
    }
    let num = |v: f64| format!("{v:.4}");
    for p in &page.prims {
        match p {
            Prim::Line { pts, dash, .. } => {
                for w in pts.windows(2) {
                    put(0, "LINE");
                    put(8, layer(*dash).0);
                    for (c, v) in [(10, w[0].x), (20, w[0].y), (30, 0.0), (11, w[1].x), (21, w[1].y), (31, 0.0)] {
                        put(c, &num(v));
                    }
                }
            }
            // (R12 has no pictures: of a drawn one its outlines.)
            Prim::Picture { at, size, art } => {
                let Art::Shapes { size: own, shapes } = &**art else { continue };
                let k = *size / own.max(DVec2::splat(1e-9));
                for w in shapes.iter().flat_map(|x| &x.paths).flat_map(|p| p.windows(2)) {
                    put(0, "LINE");
                    put(8, "VISIBLE");
                    let (a, b) = (*at + w[0] * k, *at + w[1] * k);
                    for (c, v) in [(10, a.x), (20, a.y), (30, 0.0), (11, b.x), (21, b.y), (31, 0.0)] {
                        put(c, &num(v));
                    }
                }
            }
            // Arrowheads; the white behind texts and the shading are left out.
            Prim::Fill { polys, color } => {
                for t in polys.iter().filter(|t| t.len() == 3 && *color == BLACK) {
                    put(0, "SOLID");
                    put(8, "VISIBLE");
                    for (c, q) in [(10, t[0]), (11, t[1]), (12, t[2]), (13, t[2])] {
                        put(c, &num(q.x));
                        put(c + 10, &num(q.y));
                        put(c + 20, "0");
                    }
                }
            }
            Prim::Text { at, height, text, angle, align, .. } => {
                if text.trim().is_empty() {
                    continue;
                }
                put(0, "TEXT");
                put(8, "TEXT");
                let a = if *align > 0.75 { 2 } else if *align > 0.25 { 1 } else { 0 };
                for (c, v) in [(10, at.x), (20, at.y), (30, 0.0), (40, *height), (50, angle.to_degrees())] {
                    put(c, &num(v));
                }
                put(1, &plain(text));
                put(72, &a.to_string());
                if a != 0 {
                    put(11, &num(at.x));
                    put(21, &num(at.y));
                    put(31, "0");
                }
            }
        }
    }
    put(0, "ENDSEC");
    put(0, "EOF");
    s
}

/// DXF spells out what is not ASCII.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            'Ø' | '⌀' => out.push_str("%%c"),
            '°' => out.push_str("%%d"),
            '±' => out.push_str("%%p"),
            c if c.is_ascii() && !c.is_control() => out.push(c),
            c if c.is_control() => out.push(' '),
            c => {
                let _ = write!(out, "\\U+{:04X}", c as u32);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    #[test]
    fn circle_clipping() {
        let line = [v(-10.0, 0.0), v(0.0, 0.0), v(10.0, 0.0)];
        let i = clip_circle(&line, v(0.0, 0.0), 4.0, true);
        assert_eq!(i, vec![vec![v(-4.0, 0.0), v(0.0, 0.0), v(4.0, 0.0)]]);
        let o = clip_circle(&line, v(0.0, 0.0), 4.0, false);
        assert_eq!(o, vec![vec![v(-10.0, 0.0), v(-4.0, 0.0)], vec![v(4.0, 0.0), v(10.0, 0.0)]]);
        assert!(clip_circle(&line, v(0.0, 9.0), 4.0, true).is_empty());
    }

    #[test]
    fn half_clipping() {
        let line = [v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0)];
        assert_eq!(clip_half(&line, true, 15.0, true), vec![vec![v(0.0, 0.0), v(10.0, 0.0), v(15.0, 0.0)]]);
        assert_eq!(clip_half(&line, true, 15.0, false), vec![vec![v(15.0, 0.0), v(20.0, 0.0)]]);
    }

    #[test]
    fn hatch_covers_a_square() {
        let t = [[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)], [v(0.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)]];
        let h = hatch(&t, 1.0, 0.3);
        let area: f64 = h.iter().map(|l| l[0].distance(l[1])).sum();
        assert!((area - 100.0).abs() < 3.0, "{area}");
    }

    #[test]
    fn pdf_offsets() {
        let prims = vec![Prim::Line { pts: vec![v(0.0, 0.0), v(10.0, 5.0)], width: 0.35, dash: Dash::Hidden, color: BLACK }, Prim::Text { at: v(5.0, 5.0), height: 3.0, text: "Ø12.5".into(), angle: 0.0, align: 0.5, color: BLACK }];
        let bytes = pdf(&[Page { size: v(297.0, 210.0), prims: prims.clone() }, Page { size: v(210.0, 297.0), prims: prims.clone() }]);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 2") && text.trim_end().ends_with("%%EOF"));
        // Every offset of the table points at its object.
        let find = |n: &[u8]| bytes.windows(n.len()).rposition(|w| w == n).unwrap();
        let table = String::from_utf8(bytes[find(b"xref\n0 ")..].to_vec()).unwrap();
        for (i, l) in table.lines().skip(3).take(6).enumerate() {
            let at: usize = l[..10].parse().unwrap();
            assert!(bytes[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "{i}");
        }
        assert!(dxf(&Page { size: v(1.0, 1.0), prims }).contains("%%c12.5"));
        // A logo on both of two sheets is in the file once, with its mask.
        let art = Arc::new(Art::Pixels(crate::art::Pixels { px: [2, 1], rgba: vec![255, 0, 0, 255, 0, 0, 0, 0] }));
        let (drawn, _) = crate::art::svg(br#"<svg width="10" height="10"><circle cx="5" cy="5" r="4" fill="red" opacity="0.4"/></svg>"#).unwrap();
        let logo = |art: Arc<Art>| Prim::Picture { at: v(10.0, 10.0), size: v(20.0, 10.0), art };
        let page = Page { size: v(100.0, 100.0), prims: vec![logo(art), logo(Arc::new(drawn))] };
        let bytes = pdf(&[page.clone(), page.clone()]);
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!((text.matches("/Subtype /Image").count(), text.matches("/SMask").count(), text.matches(" Do Q").count()), (2, 1, 2));
        assert_eq!((text.matches("/A40 gs").count(), text.matches("/A40 << /ca 0.4").count()), (2, 2));
        assert!(dxf(&page).matches("LINE\r\n8\r\nVISIBLE").count() > 50);
        assert!(text_width("WW", 3.0) > text_width("W", 3.0));
    }
}
