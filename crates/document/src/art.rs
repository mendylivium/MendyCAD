//! Pictures of a sheet format, such as the logo of a company: pixels, or
//! shapes read from an SVG file, which stay sharp at any size.

use glam::{DAffine2, DMat2, DVec2};
use std::collections::HashMap;

use crate::plot::Rgb;

/// Outlines filled or drawn along, y up, within [`Art::size`].
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub paths: Vec<Vec<DVec2>>,
    /// The color, and whether where two overlap is a hole.
    pub fill: Option<(Rgb, bool)>,
    /// The color, and how wide.
    pub stroke: Option<(Rgb, f64)>,
    pub alpha: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub px: [usize; 2],
    /// Red, green, blue and how solid, from the upper left.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Art {
    Pixels(Pixels),
    Shapes { size: DVec2, shapes: Vec<Shape> },
}

impl Art {
    /// Its size, in pixels or the units of its file.
    pub fn size(&self) -> DVec2 {
        match self {
            Art::Pixels(p) => DVec2::new(p.px[0] as f64, p.px[1] as f64),
            Art::Shapes { size, .. } => *size,
        }
    }

    /// As pixels, this many: each the mean of what it covers.
    pub fn pixels(&self, w: usize, h: usize) -> Pixels {
        let (w, h) = (w.max(1), h.max(1));
        match self {
            Art::Pixels(p) => shrunk(p, w, h),
            Art::Shapes { size, shapes } => painted(*size, shapes, w, h),
        }
    }
}

/// Is this an SVG file?
pub fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    head.contains("<svg")
}

fn shrunk(p: &Pixels, w: usize, h: usize) -> Pixels {
    let [pw, ph] = p.px;
    if pw * ph == 0 || p.rgba.len() < pw * ph * 4 {
        return Pixels { px: [w, h], rgba: vec![0; w * h * 4] };
    }
    let range = |a: usize, n: usize, m: usize| {
        let lo = a * m / n;
        lo..((a + 1) * m).div_ceil(n).clamp(lo + 1, m)
    };
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (mut s, mut n) = ([0.0f64; 4], 0.0);
            for v in range(y, h, ph) {
                for u in range(x, w, pw) {
                    let q = &p.rgba[(v * pw + u) * 4..][..4];
                    let a = f64::from(q[3]);
                    (0..3).for_each(|c| s[c] += f64::from(q[c]) * a);
                    s[3] += a;
                    n += 1.0;
                }
            }
            let a = s[3].max(1e-9);
            rgba.extend([s[0] / a, s[1] / a, s[2] / a, s[3] / n].map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    Pixels { px: [w, h], rgba }
}

/// Rows of a pixel that are looked at.
const ROWS: usize = 4;

/// Shapes over each other on nothing.
fn painted(size: DVec2, shapes: &[Shape], w: usize, h: usize) -> Pixels {
    let k = DVec2::new(w as f64 / size.x.max(1e-9), h as f64 / size.y.max(1e-9));
    let to = |p: &DVec2| DVec2::new(p.x * k.x, h as f64 - p.y * k.y);
    // Red, green and blue times how solid, and that.
    let mut out = vec![[0.0f32; 4]; w * h];
    for s in shapes {
        if let Some((c, odd)) = s.fill {
            let paths: Vec<Vec<DVec2>> = s.paths.iter().map(|p| p.iter().map(to).collect()).collect();
            cover(&mut out, w, h, &paths, odd, c, s.alpha);
        }
        if let Some((c, wide)) = s.stroke {
            let r = (wide * (k.x * k.y).sqrt() / 2.0).max(0.35);
            let mut outline = vec![];
            for p in &s.paths {
                let p: Vec<DVec2> = p.iter().map(to).collect();
                for e in p.windows(2) {
                    let n = (e[1] - e[0]).normalize_or_zero().perp() * r;
                    outline.push(vec![e[0] - n, e[1] - n, e[1] + n, e[0] + n]);
                }
                // Round where two meet, and at the ends.
                let steps = ((r * 4.0) as usize).clamp(6, 40);
                for q in &p {
                    outline.push((0..steps).map(|i| *q + DVec2::from_angle(i as f64 * std::f64::consts::TAU / steps as f64) * r).collect());
                }
            }
            cover(&mut out, w, h, &outline, false, c, s.alpha);
        }
    }
    let rgba = out.iter().flat_map(|p| { let a = p[3].max(1e-6); [p[0] / a, p[1] / a, p[2] / a, p[3]].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8) }).collect();
    Pixels { px: [w, h], rgba }
}

/// Lay a color over what is within closed outlines.
fn cover(out: &mut [[f32; 4]], w: usize, h: usize, paths: &[Vec<DVec2>], odd: bool, c: Rgb, alpha: f64) {
    let mut rows: Vec<Vec<(f64, i32)>> = vec![vec![]; h * ROWS];
    for p in paths.iter().filter(|p| p.len() > 1) {
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            if a.y == b.y || !(a.is_finite() && b.is_finite()) {
                continue;
            }
            let (dir, lo, hi) = if a.y < b.y { (1, a, b) } else { (-1, b, a) };
            // The rows whose middles it crosses.
            let first = (lo.y * ROWS as f64 - 0.5).ceil().max(0.0) as usize;
            let last = (hi.y * ROWS as f64 - 0.5).ceil().clamp(0.0, (h * ROWS) as f64) as usize;
            for (r, row) in rows.iter_mut().enumerate().take(last).skip(first) {
                let y = (r as f64 + 0.5) / ROWS as f64;
                row.push((lo.x + (hi.x - lo.x) * (y - lo.y) / (hi.y - lo.y), dir));
            }
        }
    }
    let rgb = c.map(|v| f32::from(v) / 255.0);
    let mut line = vec![0.0f64; w];
    for y in 0..h {
        let mut any = false;
        for row in &mut rows[y * ROWS..(y + 1) * ROWS] {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut turns = 0;
            for e in row.windows(2) {
                turns += e[0].1;
                let inside = if odd { turns % 2 != 0 } else { turns != 0 };
                let (a, b) = (e[0].0.clamp(0.0, w as f64), e[1].0.clamp(0.0, w as f64));
                if !inside || b <= a {
                    continue;
                }
                any = true;
                for (x, v) in line.iter_mut().enumerate().take(b.ceil() as usize).skip(a.floor() as usize) {
                    *v += (b.min(x as f64 + 1.0) - a.max(x as f64)).max(0.0) / ROWS as f64;
                }
            }
        }
        if !any {
            continue;
        }
        for (x, v) in line.iter_mut().enumerate() {
            let a = (std::mem::take(v).min(1.0) * alpha) as f32;
            if a > 0.0 {
                let p = &mut out[y * w + x];
                (0..3).for_each(|i| p[i] = rgb[i] * a + p[i] * (1.0 - a));
                p[3] = a + p[3] * (1.0 - a);
            }
        }
    }
}

// ---------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Node {
    name: String,
    with: HashMap<String, String>,
    text: String,
    kids: Vec<Node>,
}

fn plain(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The tree of an XML file, without what is not needed here.
fn tree(s: &str) -> Result<Node, String> {
    let bad = || "This SVG file is damaged.".to_string();
    let mut open = vec![Node::default()];
    let mut rest = s;
    while let Some(n) = rest.find('<') {
        if let Some(top) = open.last_mut() {
            top.text += &plain(&rest[..n]);
        }
        rest = &rest[n..];
        let skip = |end: &str| rest.find(end).map(|i| i + end.len()).ok_or_else(bad);
        if rest.starts_with("<!--") {
            rest = &rest[skip("-->")?..];
        } else if rest.starts_with("<![CDATA[") {
            let end = skip("]]>")?;
            if let Some(top) = open.last_mut() {
                top.text += &rest[9..end - 3];
            }
            rest = &rest[end..];
        } else if rest.starts_with("<?") {
            rest = &rest[skip("?>")?..];
        } else if rest.starts_with("<!") {
            // A document type may have entities of its own in brackets.
            let end = skip(">")?;
            let end = if rest[..end].contains('[') { rest.find("]>").map(|i| i + 2).or_else(|| rest.find("]\n>").map(|i| i + 3)).ok_or_else(bad)? } else { end };
            rest = &rest[end..];
        } else if rest.starts_with("</") {
            rest = &rest[skip(">")?..];
            if open.len() < 2 {
                return Err(bad());
            }
            if let (Some(done), Some(top)) = (open.pop(), open.last_mut()) {
                top.kids.push(done);
            }
        } else {
            // Its end: a ">" that is in no quotes.
            let mut quote = None;
            let end = rest.char_indices().find(|(_, c)| match (quote, c) {
                (Some(q), c) if q == *c => { quote = None; false }
                (Some(_), _) => false,
                (None, '"' | '\'') => { quote = Some(*c); false }
                (None, c) => *c == '>',
            }).ok_or_else(bad)?.0;
            let inside = rest[1..end].trim_end();
            let (inside, alone) = inside.strip_suffix('/').map_or((inside, false), |i| (i, true));
            rest = &rest[end + 1..];
            let (name, mut more) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
            let mut node = Node { name: name.rsplit(':').next().unwrap_or(name).to_string(), ..Default::default() };
            while let Some((key, after)) = more.split_once('=') {
                let after = after.trim_start();
                let Some(q) = after.chars().next().filter(|q| matches!(q, '"' | '\'')) else { break };
                let Some(end) = after[1..].find(q) else { break };
                node.with.insert(key.trim().to_string(), plain(&after[1..=end]));
                more = &after[end + 2..];
            }
            if open.len() > 200 {
                return Err(bad());
            }
            match (alone, open.last_mut()) {
                (true, Some(top)) => top.kids.push(node),
                _ => open.push(node),
            }
        }
    }
    if open.len() != 1 {
        return Err(bad());
    }
    open.remove(0).kids.into_iter().find(|k| k.name == "svg").ok_or_else(|| "This is not an SVG file.".into())
}

fn numbers(s: &str) -> Vec<f64> {
    let mut out = vec![];
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match number(b, &mut i) {
            Some(v) => out.push(v),
            None => i += 1,
        }
    }
    out
}

/// The number that begins here, as SVG writes them: "1.5.5-3" are three.
fn number(b: &[u8], i: &mut usize) -> Option<f64> {
    let start = *i;
    let mut n = start;
    let (mut dot, mut digits) = (false, false);
    if matches!(b.get(n), Some(b'+' | b'-')) {
        n += 1;
    }
    while let Some(c) = b.get(n) {
        match c {
            b'0'..=b'9' => digits = true,
            b'.' if !dot => dot = true,
            _ => break,
        }
        n += 1;
    }
    if !digits {
        return None;
    }
    if matches!(b.get(n), Some(b'e' | b'E')) {
        let mut m = n + 1;
        if matches!(b.get(m), Some(b'+' | b'-')) {
            m += 1;
        }
        if matches!(b.get(m), Some(b'0'..=b'9')) {
            while matches!(b.get(m), Some(b'0'..=b'9')) {
                m += 1;
            }
            n = m;
        }
    }
    *i = n;
    std::str::from_utf8(&b[start..n]).ok()?.parse().ok().filter(|v: &f64| v.is_finite())
}

/// A length, "%" of `whole`.
fn length(s: &str, whole: f64) -> Option<f64> {
    let v = *numbers(s).first()?;
    let unit = s.trim().trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
    Some(v * match unit {
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "%" => whole / 100.0,
        _ => 1.0,
    })
}

const NAMES: [(&str, Rgb); 40] = [
    ("black", [0, 0, 0]), ("white", [255, 255, 255]), ("red", [255, 0, 0]), ("green", [0, 128, 0]), ("blue", [0, 0, 255]), ("yellow", [255, 255, 0]), ("orange", [255, 165, 0]), ("gray", [128, 128, 128]), ("grey", [128, 128, 128]), ("silver", [192, 192, 192]),
    ("maroon", [128, 0, 0]), ("navy", [0, 0, 128]), ("teal", [0, 128, 128]), ("purple", [128, 0, 128]), ("lime", [0, 255, 0]), ("aqua", [0, 255, 255]), ("cyan", [0, 255, 255]), ("magenta", [255, 0, 255]), ("fuchsia", [255, 0, 255]), ("olive", [128, 128, 0]),
    ("gold", [255, 215, 0]), ("brown", [165, 42, 42]), ("pink", [255, 192, 203]), ("darkblue", [0, 0, 139]), ("darkgreen", [0, 100, 0]), ("darkred", [139, 0, 0]), ("lightgray", [211, 211, 211]), ("lightgrey", [211, 211, 211]), ("darkgray", [169, 169, 169]), ("darkgrey", [169, 169, 169]),
    ("dimgray", [105, 105, 105]), ("steelblue", [70, 130, 180]), ("royalblue", [65, 105, 225]), ("crimson", [220, 20, 60]), ("tomato", [255, 99, 71]), ("darkorange", [255, 140, 0]), ("forestgreen", [34, 139, 34]), ("skyblue", [135, 206, 235]), ("indigo", [75, 0, 130]), ("whitesmoke", [245, 245, 245]),
];

fn color(s: &str) -> Option<Rgb> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#').filter(|h| h.is_ascii()) {
        let one = |i: usize, n: usize| u8::from_str_radix(h.get(i * n..(i + 1) * n)?, 16).ok();
        return match h.len() {
            3 | 4 => Some([one(0, 1)? * 17, one(1, 1)? * 17, one(2, 1)? * 17]),
            6 | 8 => Some([one(0, 2)?, one(1, 2)?, one(2, 2)?]),
            _ => None,
        };
    }
    if s.starts_with("rgb") {
        let v = numbers(&s);
        let k = if s.contains('%') { 2.55 } else { 1.0 };
        return (v.len() >= 3).then(|| [v[0], v[1], v[2]].map(|x| (x * k).round().clamp(0.0, 255.0) as u8));
    }
    NAMES.iter().find(|n| n.0 == s).map(|n| n.1)
}

fn transform(s: &str) -> DAffine2 {
    let mut out = DAffine2::IDENTITY;
    for part in s.split(')') {
        let Some((name, v)) = part.split_once('(') else { continue };
        let v = numbers(v);
        let at = |i: usize| v.get(i).copied();
        let name = name.trim_matches(|c: char| c.is_whitespace() || c == ',');
        let one = match name {
            "translate" => DAffine2::from_translation(DVec2::new(at(0).unwrap_or(0.0), at(1).unwrap_or(0.0))),
            "scale" => DAffine2::from_scale(DVec2::new(at(0).unwrap_or(1.0), at(1).or(at(0)).unwrap_or(1.0))),
            "rotate" => {
                let c = DVec2::new(at(1).unwrap_or(0.0), at(2).unwrap_or(0.0));
                DAffine2::from_translation(c) * DAffine2::from_angle(at(0).unwrap_or(0.0).to_radians()) * DAffine2::from_translation(-c)
            }
            "skewX" => DAffine2::from_mat2(DMat2::from_cols(DVec2::X, DVec2::new(at(0).unwrap_or(0.0).to_radians().tan(), 1.0))),
            "skewY" => DAffine2::from_mat2(DMat2::from_cols(DVec2::new(1.0, at(0).unwrap_or(0.0).to_radians().tan()), DVec2::Y)),
            "matrix" if v.len() >= 6 => DAffine2::from_cols_array(&[v[0], v[1], v[2], v[3], v[4], v[5]]),
            _ => continue,
        };
        out *= one;
    }
    out
}

/// What is handed down from a group to what is in it.
#[derive(Clone)]
struct Style {
    fill: Option<Rgb>,
    stroke: Option<Rgb>,
    width: f64,
    odd: bool,
    fill_alpha: f64,
    stroke_alpha: f64,
    alpha: f64,
    current: Rgb,
    shown: bool,
}

struct Reader<'a> {
    ids: HashMap<&'a str, &'a Node>,
    /// The rules of its style sheets: what they are for, and what they say.
    rules: Vec<(String, Vec<(String, String)>)>,
    out: Vec<Shape>,
    left: Vec<&'static str>,
    whole: f64,
}

fn declarations(s: &str) -> Vec<(String, String)> {
    s.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().trim_end_matches("!important").trim().to_string())).collect()
}

fn collect<'a>(n: &'a Node, ids: &mut HashMap<&'a str, &'a Node>, css: &mut String) {
    if let Some(id) = n.with.get("id") {
        ids.entry(id).or_insert(n);
    }
    if n.name == "style" {
        css.push_str(&n.text);
    }
    n.kids.iter().for_each(|k| collect(k, ids, css));
}

impl Reader<'_> {
    fn miss(&mut self, what: &'static str) {
        if !self.left.contains(&what) {
            self.left.push(what);
        }
    }

    /// Everything said of how a node looks, the strongest last.
    fn said(&self, n: &Node) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = n.with.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let classes: Vec<&str> = n.with.get("class").map(|c| c.split_whitespace().collect()).unwrap_or_default();
        let id = n.with.get("id").map(String::as_str);
        for (sel, says) in &self.rules {
            let hit = if let Some(c) = sel.strip_prefix('.') { classes.contains(&c) } else if let Some(i) = sel.strip_prefix('#') { id == Some(i) } else { *sel == n.name || sel == "*" };
            if hit {
                out.extend(says.iter().cloned());
            }
        }
        out.extend(n.with.get("style").map(|s| declarations(s)).unwrap_or_default());
        out
    }

    /// A color, or that of the middle of a gradient.
    fn paint(&mut self, v: &str, now: Option<Rgb>, current: Rgb) -> Option<Rgb> {
        let v = v.trim();
        if let Some(u) = v.strip_prefix("url(") {
            let id = u.split(')').next().unwrap_or_default().trim_matches(|c| matches!(c, '"' | '\'' | '#' | ' ')).to_string();
            return match self.stops(&id, 0) {
                s if s.is_empty() => {
                    self.miss("patterns");
                    v.split_once(')').and_then(|x| color(x.1))
                }
                s => {
                    self.miss("gradients (one color instead)");
                    let n = s.len() as f64;
                    Some(std::array::from_fn(|i| (s.iter().map(|c| f64::from(c[i])).sum::<f64>() / n).round() as u8))
                }
            };
        }
        match v {
            "none" | "transparent" => None,
            "currentColor" | "currentcolor" => Some(current),
            "inherit" => now,
            _ => color(v).or(now),
        }
    }

    fn stops(&self, id: &str, deep: u8) -> Vec<Rgb> {
        let Some(g) = self.ids.get(id).filter(|g| g.name.ends_with("Gradient") && deep < 5) else { return vec![] };
        let own: Vec<Rgb> = g.kids.iter().filter(|k| k.name == "stop").map(|k| self.said(k).iter().rev().find(|(k, _)| k == "stop-color").and_then(|(_, v)| color(v)).unwrap_or([0; 3])).collect();
        if !own.is_empty() {
            return own;
        }
        g.with.get("xlink:href").or(g.with.get("href")).map(|h| self.stops(h.trim_start_matches('#'), deep + 1)).unwrap_or_default()
    }

    fn style(&mut self, n: &Node, up: &Style) -> Style {
        let mut s = up.clone();
        let says = self.said(n);
        if let Some(c) = says.iter().rev().find(|x| x.0 == "color").and_then(|x| color(&x.1)) {
            s.current = c;
        }
        let part = |v: &str| length(v, 1.0).map(|v| v.clamp(0.0, 1.0));
        for (k, v) in &says {
            match k.as_str() {
                "fill" => s.fill = self.paint(v, up.fill, s.current),
                "stroke" => s.stroke = self.paint(v, up.stroke, s.current),
                "stroke-width" => s.width = length(v, self.whole).unwrap_or(s.width),
                "fill-rule" => s.odd = v == "evenodd",
                "fill-opacity" => s.fill_alpha = part(v).unwrap_or(s.fill_alpha),
                "stroke-opacity" => s.stroke_alpha = part(v).unwrap_or(s.stroke_alpha),
                "display" => s.shown &= v != "none",
                "visibility" => s.shown = v == "visible" || v == "inherit" && up.shown,
                "clip-path" | "mask" | "filter" if v != "none" => self.miss("clipping, masks and effects"),
                _ => {}
            }
        }
        // (Of these only the last counts, on top of what is above it.)
        if let Some(a) = says.iter().rev().find(|x| x.0 == "opacity").and_then(|x| part(&x.1)) {
            s.alpha = up.alpha * a;
        }
        s
    }

    fn node(&mut self, n: &Node, up: &Style, to: DAffine2, deep: usize) {
        if deep > 60 || self.out.len() > 50_000 {
            return;
        }
        let s = self.style(n, up);
        if !s.shown {
            return;
        }
        let to = n.with.get("transform").map_or(to, |t| to * transform(t));
        let get = |k: &str| n.with.get(k).and_then(|v| length(v, self.whole));
        let at = |k: &str| get(k).unwrap_or(0.0);
        // A curve is as smooth at any size it has in the end.
        let round = |c: DVec2, r: DVec2| -> Vec<DVec2> { (0..=96).map(|i| c + DVec2::from_angle(i as f64 * std::f64::consts::TAU / 96.0) * r).collect() };
        let points = || -> Vec<DVec2> { n.with.get("points").map(|p| numbers(p).chunks_exact(2).map(|c| DVec2::new(c[0], c[1])).collect()).unwrap_or_default() };
        let paths = match n.name.as_str() {
            "svg" | "g" | "a" | "switch" => {
                let to = if deep > 0 && n.name == "svg" { to * DAffine2::from_translation(DVec2::new(at("x"), at("y"))) } else { to };
                n.kids.iter().for_each(|k| self.node(k, &s, to, deep + 1));
                return;
            }
            "use" => {
                let to = to * DAffine2::from_translation(DVec2::new(at("x"), at("y")));
                let of = n.with.get("href").or(n.with.get("xlink:href")).and_then(|h| self.ids.get(h.trim_start_matches('#')).copied());
                match of {
                    Some(k) if k.name == "symbol" => {
                        let s = self.style(k, &s);
                        k.kids.iter().for_each(|k| self.node(k, &s, to, deep + 1));
                    }
                    Some(k) => self.node(k, &s, to, deep + 1),
                    None => {}
                }
                return;
            }
            "path" => outline(n.with.get("d").map_or("", String::as_str)),
            "rect" => {
                let (a, d) = (DVec2::new(at("x"), at("y")), DVec2::new(at("width"), at("height")));
                let r = DVec2::new(get("rx").or(get("ry")).unwrap_or(0.0), get("ry").or(get("rx")).unwrap_or(0.0)).clamp(DVec2::ZERO, (d / 2.0).max(DVec2::ZERO));
                if d.min_element() <= 0.0 {
                    return;
                }
                let mut p = vec![];
                for (i, c) in [DVec2::new(d.x - r.x, r.y), d - r, DVec2::new(r.x, d.y - r.y), r].into_iter().enumerate() {
                    let steps = if r == DVec2::ZERO { 0 } else { 16 };
                    p.extend((0..=steps).map(|k| a + c + DVec2::from_angle((i as f64 - 1.0 + k as f64 / steps.max(1) as f64) * std::f64::consts::FRAC_PI_2) * r));
                }
                p.push(p[0]);
                vec![p]
            }
            "circle" => vec![round(DVec2::new(at("cx"), at("cy")), DVec2::splat(at("r")))],
            "ellipse" => vec![round(DVec2::new(at("cx"), at("cy")), DVec2::new(at("rx"), at("ry")))],
            "line" => vec![vec![DVec2::new(at("x1"), at("y1")), DVec2::new(at("x2"), at("y2"))]],
            "polyline" => vec![points()],
            "polygon" => {
                let mut p = points();
                p.extend(p.first().copied());
                vec![p]
            }
            "text" => return self.miss("texts (make them outlines in the program that drew it)"),
            "image" => return self.miss("pictures in it"),
            _ => return,
        };
        let paths: Vec<Vec<DVec2>> = paths.into_iter().filter(|p| p.len() > 1).map(|p| p.into_iter().map(|q| to.transform_point2(q)).collect()).collect();
        if paths.is_empty() || !paths.iter().flatten().all(|p| p.is_finite()) {
            return;
        }
        let scale = to.matrix2.determinant().abs().sqrt();
        let stroke = s.stroke.map(|c| (c, s.width * scale)).filter(|x| x.1 > 0.0);
        let fill = s.fill.filter(|_| n.name != "line").map(|c| (c, s.odd));
        let (fa, sa) = (s.fill_alpha * s.alpha, s.stroke_alpha * s.alpha);
        if fill.is_some() && stroke.is_some() && fa != sa {
            self.add(Shape { paths: paths.clone(), fill, stroke: None, alpha: fa });
            self.add(Shape { paths, fill: None, stroke, alpha: sa });
        } else {
            self.add(Shape { paths, fill, stroke, alpha: if fill.is_some() { fa } else { sa } });
        }
    }

    fn add(&mut self, s: Shape) {
        if s.alpha > 0.0 && (s.fill.is_some() || s.stroke.is_some()) {
            self.out.push(s);
        }
    }
}

/// The `d` of a path as lines, its curves in short pieces.
fn outline(d: &str) -> Vec<Vec<DVec2>> {
    const STEPS: usize = 24;
    let b = d.as_bytes();
    let mut out: Vec<Vec<DVec2>> = vec![];
    let (mut i, mut cmd) = (0, b' ');
    let (mut now, mut start) = (DVec2::ZERO, DVec2::ZERO);
    // The control point of the last curve, for one that goes on from it.
    let mut last: Option<(DVec2, bool)> = None;
    let skip = |i: &mut usize| while b.get(*i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') { *i += 1 };
    loop {
        skip(&mut i);
        let Some(c) = b.get(i) else { break };
        if c.is_ascii_alphabetic() {
            cmd = *c;
            i += 1;
        } else if !matches!(c, b'0'..=b'9' | b'.' | b'-' | b'+') || matches!(cmd, b' ' | b'z' | b'Z') {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let from = if rel { now } else { DVec2::ZERO };
        let mut num = || {
            skip(&mut i);
            number(b, &mut i)
        };
        macro_rules! pt {
            () => {{
                let (Some(x), Some(y)) = (num(), num()) else { break };
                DVec2::new(x, y)
            }};
        }
        macro_rules! val {
            () => {{
                let Some(x) = num() else { break };
                x
            }};
        }
        // A path that goes on after it was closed begins where it began.
        if !matches!(cmd, b'm' | b'M' | b'z' | b'Z') && out.last().is_none_or(|p: &Vec<DVec2>| p.is_empty()) {
            out.pop();
            out.push(vec![now]);
        }
        let mut put = |p: DVec2| if let Some(l) = out.last_mut() { l.push(p) };
        let mut kept = None;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                now = from + pt!();
                start = now;
                out.push(vec![now]);
                // More pairs after it are lines.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'Z' => {
                put(start);
                now = start;
                out.push(vec![]);
            }
            b'L' => {
                now = from + pt!();
                put(now);
            }
            b'H' => {
                now.x = from.x + val!();
                put(now);
            }
            b'V' => {
                now.y = from.y + val!();
                put(now);
            }
            k @ (b'C' | b'S') => {
                let a = if k == b'C' { from + pt!() } else { last.filter(|l| l.1).map_or(now, |l| now * 2.0 - l.0) };
                let (c, e) = (from + pt!(), from + pt!());
                for t in (1..=STEPS).map(|t| t as f64 / STEPS as f64) {
                    let u = 1.0 - t;
                    put(now * (u * u * u) + a * (3.0 * u * u * t) + c * (3.0 * u * t * t) + e * (t * t * t));
                }
                (now, kept) = (e, Some((c, true)));
            }
            k @ (b'Q' | b'T') => {
                let c = if k == b'Q' { from + pt!() } else { last.filter(|l| !l.1).map_or(now, |l| now * 2.0 - l.0) };
                let e = from + pt!();
                for t in (1..=STEPS).map(|t| t as f64 / STEPS as f64) {
                    let u = 1.0 - t;
                    put(now * (u * u) + c * (2.0 * u * t) + e * (t * t));
                }
                (now, kept) = (e, Some((c, false)));
            }
            b'A' => {
                let r = pt!();
                let turn = val!();
                // The two flags may stand without anything between them.
                let mut flag = || {
                    skip(&mut i);
                    let f = b.get(i).filter(|c| matches!(c, b'0' | b'1')).map(|c| *c == b'1');
                    i += 1;
                    f
                };
                let (Some(large), Some(sweep)) = (flag(), flag()) else { break };
                skip(&mut i);
                let Some(x) = number(b, &mut i) else { break };
                skip(&mut i);
                let Some(y) = number(b, &mut i) else { break };
                let e = from + DVec2::new(x, y);
                arc(now, r, turn.to_radians(), large, sweep, e).into_iter().for_each(&mut put);
                now = e;
            }
            _ => break,
        }
        last = kept;
    }
    out.retain(|p| p.len() > 1);
    out
}

/// An arc of an ellipse from one point to another, as SVG gives it.
fn arc(a: DVec2, r: DVec2, turn: f64, large: bool, sweep: bool, e: DVec2) -> Vec<DVec2> {
    let r = r.abs();
    if r.min_element() < 1e-12 || a.distance(e) < 1e-12 {
        return vec![e];
    }
    let rot = DVec2::from_angle(turn);
    // In the ellipse's own axes, where it is a circle of radius 1.
    let q = DVec2::from_angle(-turn).rotate((a - e) / 2.0);
    let grown = (q / r).length().max(1.0);
    let r = r * grown;
    let u: DVec2 = q / r;
    let off: f64 = ((1.0 - u.length_squared()).max(0.0) / u.length_squared().max(1e-18)).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let c = DVec2::new(u.y, -u.x) * off;
    let from = (u - c).to_angle();
    let mut span = (-u - c).to_angle() - from;
    if sweep && span < 0.0 {
        span += std::f64::consts::TAU;
    } else if !sweep && span > 0.0 {
        span -= std::f64::consts::TAU;
    }
    let mid = (a + e) / 2.0;
    let n = ((span.abs() / 0.065).ceil() as usize).max(2);
    let mut out: Vec<DVec2> = (1..n).map(|i| mid + rot.rotate((c + DVec2::from_angle(from + span * i as f64 / n as f64)) * r)).collect();
    out.push(e);
    out
}

/// The shapes of an SVG file, and what in it could not be taken.
pub fn svg(bytes: &[u8]) -> Result<(Art, Vec<&'static str>), String> {
    let text = String::from_utf8_lossy(bytes);
    let root = tree(&text)?;
    let (mut ids, mut css) = (HashMap::new(), String::new());
    collect(&root, &mut ids, &mut css);
    while let (Some(a), Some(b)) = (css.find("/*"), css.find("*/")) {
        if b < a {
            break;
        }
        css.replace_range(a..b + 2, "");
    }
    let rules = css.split('}').filter_map(|r| r.split_once('{')).flat_map(|(sel, says)| sel.split(',').map(|s| (s.trim().to_string(), declarations(says))).collect::<Vec<_>>()).collect();
    let view = root.with.get("viewBox").map(|v| numbers(v)).filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let side = |k: &str| root.with.get(k).filter(|v| !v.contains('%')).and_then(|v| length(v, 1.0)).filter(|v| *v > 0.0);
    let (at, size) = match view {
        Some(v) => (DVec2::new(v[0], v[1]), DVec2::new(v[2], v[3])),
        None => (DVec2::ZERO, DVec2::new(side("width").unwrap_or(300.0), side("height").unwrap_or(150.0))),
    };
    let first = Style { fill: Some([0; 3]), stroke: None, width: 1.0, odd: false, fill_alpha: 1.0, stroke_alpha: 1.0, alpha: 1.0, current: [0; 3], shown: true };
    let mut r = Reader { ids, rules, out: vec![], left: vec![], whole: size.max_element() };
    // Upright: in SVG y goes down.
    let to = DAffine2::from_cols(DVec2::X, -DVec2::Y, DVec2::new(-at.x, at.y + size.y));
    r.node(&root, &first, to, 0);
    if r.out.is_empty() {
        let why = if r.left.is_empty() { String::new() } else { format!(" It has {}.", r.left.join(", ")) };
        return Err(format!("There is nothing to draw in this SVG file.{why}"));
    }
    Ok((Art::Shapes { size, shapes: r.out }, r.left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(s: &str) -> (DVec2, Vec<Shape>, Vec<&'static str>) {
        match svg(s.as_bytes()).unwrap() {
            (Art::Shapes { size, shapes }, left) => (size, shapes, left),
            _ => unreachable!(),
        }
    }

    fn area(p: &[DVec2]) -> f64 {
        (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>().abs() / 2.0
    }

    #[test]
    fn a_logo_is_read() {
        let (size, s, left) = of(r##"<?xml version="1.0"?><!DOCTYPE svg><!-- a > b --><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">
            <style>.a{fill:#0a5;stroke:none} /* c */ .b,.c{fill:rgb(10,20,30)}</style>
            <defs><rect id="r" width="10" height="10"/></defs>
            <g transform="translate(20 10) scale(2)" class="a"><circle cx="10" cy="10" r="10"/></g>
            <path class="b" fill-rule="evenodd" d="M100,10h40v40h-40zM110 20v20h20V20z"/>
            <use href="#r" x="150" y="5" fill="red" opacity=".5"/>
            <path d="M0 0a10 10 0 0110 10" fill="none" stroke="navy" stroke-width="2"/>
            <text x="1" y="2">Hi</text></svg>"##);
        assert_eq!((size, s.len()), (DVec2::new(200.0, 100.0), 4));
        assert_eq!(left.len(), 1);
        assert_eq!(s[0].fill, Some(([0, 170, 85], false)));
        assert!((area(&s[0].paths[0]) - std::f64::consts::PI * 400.0).abs() < 2.0);
        // Upright: 30 down from the top is 70 up from the bottom.
        let mid = s[0].paths[0][..96].iter().sum::<DVec2>() / 96.0;
        assert!(mid.distance(DVec2::new(40.0, 70.0)) < 1e-6, "{mid}");
        assert_eq!((s[1].paths.len(), s[1].fill), (2, Some(([10, 20, 30], true))));
        assert_eq!((s[2].alpha, s[2].fill), (0.5, Some(([255, 0, 0], false))));
        // A quarter of a circle, its flags without a space between them.
        let p = &s[3].paths[0];
        assert!(p.iter().all(|q| (q.distance(DVec2::new(0.0, 90.0)) - 10.0).abs() < 1e-6 || (q.distance(DVec2::new(10.0, 100.0)) - 10.0).abs() < 1e-6), "{p:?}");
        assert_eq!(s[3].stroke, Some(([0, 0, 128], 2.0)));
    }

    #[test]
    fn it_is_painted() {
        let (a, _) = svg(br#"<svg width="20" height="10"><rect width="10" height="10" fill="red"/><path d="M12 2h6v6h-6zM14 4v2h2v-2z"/></svg>"#).unwrap();
        let p = a.pixels(40, 20);
        let at = |x: usize, y: usize| -> [u8; 4] { p.rgba[(y * 40 + x) * 4..][..4].try_into().unwrap() };
        assert_eq!(at(3, 3), [255, 0, 0, 255]);
        assert_eq!(at(22, 10)[3], 0);
        assert_eq!(at(26, 6), [0, 0, 0, 255]);
        // Drawn the other way round: a hole.
        assert_eq!(at(30, 10)[3], 0);
        let small = Art::Pixels(p).pixels(2, 1);
        assert_eq!(small.rgba[..4], [255, 0, 0, 255]);
        assert!(small.rgba[7] > 60 && small.rgba[7] < 110, "{:?}", small.rgba);
    }

    #[test]
    fn what_is_no_picture_is_told() {
        assert!(svg(b"<html></html>").is_err());
        assert!(svg(b"<svg><g></svg>").is_err());
        assert!(svg(b"<svg><text>a</text></svg>").unwrap_err().contains("texts"));
        assert!(!is_svg(b"\x89PNG"));
        // Begun anywhere and cut off: never more than an error.
        let whole = r#"<svg viewBox="0 0 9 9"><path d="M1 1C2 2 3 3 4 4S5 5 6 6Q1 2 3 4T5 6A1 2 3 0 1 4 5Z"/></svg>"#;
        for n in 0..whole.len() {
            let _ = svg(whole[..n].as_bytes());
        }
        assert!(svg(whole.as_bytes()).is_ok());
    }
}
