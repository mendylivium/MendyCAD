//! What a sheet is made of once it is laid out, and how it is written to PDF
//! and DXF. Millimetres on paper, from the lower left corner.

use glam::DVec2;
use std::fmt::Write;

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

pub fn pdf_with(pages: &[(Page, Vec<Image>)]) -> Vec<u8> {
    const MM: f64 = 72.0 / 25.4;
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = vec![];
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        at.push(out.len());
        let n = at.len();
        out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    // Each page, what is on it, and its pictures.
    let first: Vec<usize> = pages.iter().scan(3, |n, p| { let at = *n; *n += 2 + p.1.len(); Some(at) }).collect();
    let kids: Vec<String> = first.iter().map(|n| format!("{n} 0 R")).collect();
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(&mut out, &format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).as_bytes());
    for ((p, pictures), n) in pages.iter().zip(first) {
        let named: String = (0..pictures.len()).map(|k| format!("/I{k} {} 0 R ", n + 2 + k)).collect();
        let with = if pictures.is_empty() { String::new() } else { format!(" /XObject << {named}>> ") };
        object(&mut out, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources <<{with} >> /Contents {} 0 R >>", p.size.x * MM, p.size.y * MM, n + 1).as_bytes());
        let mut s = String::new();
        for (k, i) in pictures.iter().enumerate() {
            let _ = writeln!(s, "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /I{k} Do Q", i.size.x * MM, i.size.y * MM, i.at.x * MM, i.at.y * MM);
        }
        s.push_str(&stream(p, MM));
        object(&mut out, format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len()).as_bytes());
        for i in pictures {
            let z = miniz_oxide::deflate::compress_to_vec_zlib(&i.rgb, 6);
            let mut b = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", i.px[0], i.px[1], z.len()).into_bytes();
            b.extend(z);
            b.extend_from_slice(b"\nendstream");
            object(&mut out, &b);
        }
    }
    let start = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
    for a in &at {
        let _ = write!(tail, "{a:010} 00000 n \n");
    }
    let _ = write!(tail, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1);
    out.extend_from_slice(tail.as_bytes());
    out
}

fn stream(page: &Page, mm: f64) -> String {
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
        assert!(text_width("WW", 3.0) > text_width("W", 3.0));
    }
}
