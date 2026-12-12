//! Lays a sheet out: views, annotations, border and tables, as lines and text.

use std::collections::HashMap;
use std::sync::Arc;

use mendy_document::drawing::*;
use mendy_document::equation::DimKey;
use mendy_document::plot::{self, BLACK, Dash, Prim, Rgb, text_width};
use mendy_document::sketch::Sketch;
use mendy_document::*;
use mendy_kernel::BuildOutput;
use mendy_kernel::hlr::{Class, Curve, Projection};

const THIN: f64 = 0.18;
const THICK: f64 = 0.35;
const WHITE: Rgb = [255, 255, 255];
/// Annotations whose edge is gone.
const DANGLING: Rgb = [150, 120, 0];

/// What a line on the sheet belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Sheet,
    View(u32),
    Item(u32),
}

/// The geometry of a view.
#[derive(Default)]
pub struct Shown {
    pub p: Projection,
    /// The model cut open, for a broken-out section.
    pub cut: Option<Projection>,
    pub error: Option<String>,
}

pub type Views = HashMap<u32, Arc<Shown>>;

pub struct Source<'a> {
    pub d: &'a Drawing,
    pub views: &'a Views,
    pub doc: &'a Document,
    pub out: &'a BuildOutput,
    /// The assembly drawn, if it is one: for the Bill of Materials.
    pub asm: Option<&'a mendy_document::assembly::Assembly>,
    /// Grams.
    pub mass: f64,
    /// The sheet format is being edited: nothing else shows.
    pub format: bool,
}

#[derive(Default)]
pub struct Laid {
    pub prims: Vec<(Owner, Prim)>,
    /// Where things can be picked up.
    pub boxes: Vec<(Owner, DVec2, DVec2)>,
}

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

struct Pen<'a> {
    out: &'a mut Laid,
    owner: Owner,
    color: Rgb,
}

impl Pen<'_> {
    fn path(&mut self, pts: Vec<DVec2>, width: f64, dash: Dash) {
        self.out.prims.push((self.owner, Prim::Line { pts, width, dash, color: self.color }));
    }
    fn line(&mut self, a: DVec2, b: DVec2) {
        self.path(vec![a, b], THIN, Dash::Solid);
    }
    fn rect(&mut self, lo: DVec2, hi: DVec2, width: f64) {
        self.path(vec![lo, v(hi.x, lo.y), hi, v(lo.x, hi.y), lo], width, Dash::Solid);
    }
    fn circle(&mut self, c: DVec2, r: f64) {
        self.arc(c, r, 0.0, std::f64::consts::TAU);
    }
    fn arc(&mut self, c: DVec2, r: f64, from: f64, sweep: f64) {
        self.path((0..=48).map(|i| c + DVec2::from_angle(from + sweep * i as f64 / 48.0) * r).collect(), THIN, Dash::Solid);
    }
    fn text(&mut self, at: DVec2, height: f64, text: &str, align: f64) {
        self.out.prims.push((self.owner, Prim::Text { at, height, text: text.into(), angle: 0.0, align, color: self.color }));
    }
    /// Text on white, so that lines do not run through it.
    fn label(&mut self, at: DVec2, height: f64, text: &str, align: f64) {
        let w = text_width(text, height);
        let lo = v(at.x - w * align, at.y);
        self.clear(lo - DVec2::splat(0.7), lo + v(w + 0.7, height + 0.7));
        self.text(at, height, text, align);
    }
    fn clear(&mut self, lo: DVec2, hi: DVec2) {
        self.out.prims.push((self.owner, Prim::Fill { polys: vec![vec![lo, v(hi.x, lo.y), hi, v(lo.x, hi.y)]], color: WHITE }));
    }
    /// An arrowhead with its tip at `tip`, pointing along `dir`.
    fn arrow(&mut self, tip: DVec2, dir: DVec2) {
        let (d, n) = (dir * 3.0, dir.perp() * 0.5);
        self.out.prims.push((self.owner, Prim::Fill { polys: vec![vec![tip, tip - d + n, tip - d - n]], color: self.color }));
    }
    fn solid(&mut self, pts: Vec<DVec2>) {
        self.out.prims.push((self.owner, Prim::Fill { polys: vec![pts], color: self.color }));
    }
    fn grab(&mut self, lo: DVec2, hi: DVec2) {
        self.out.boxes.push((self.owner, lo, hi));
    }
}

pub fn fmt(x: f64, decimals: u32) -> String {
    let s = format!("{:.*}", decimals as usize, x);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// The standard note names the units of the part, whatever they are by now.
fn unit_note(s: &str) -> String {
    s.replace("DIMENSIONS ARE IN MILLIMETERS", &format!("DIMENSIONS ARE IN {}", crate::units::now().length.name().to_uppercase()))
}

/// A length, in the units of the part.
pub fn fmt_len(mm: f64, decimals: u32) -> String {
    fmt(crate::units::now().from_mm(mm), decimals)
}

/// The curve of the model that a reference was made from.
pub fn curve_of<'a>(p: &'a Projection, r: &EdgeRef) -> Option<&'a Curve> {
    let score = |c: &Curve| {
        let e = c.edge_ref();
        let ends = (e.a.distance(r.a) + e.b.distance(r.b)).min(e.a.distance(r.b) + e.b.distance(r.a));
        e.mid.distance(r.mid) + ends * 0.25
    };
    let best = p.curves.iter().min_by(|a, b| score(a).total_cmp(&score(b)))?;
    (score(best) < p.extent * 0.35).then_some(best)
}

/// Seen edge-on, a circle shows as a line; its ends.
fn side_on(view: &View, c: &Curve) -> Option<(DVec2, DVec2)> {
    let k = c.circle?;
    let dir = view.normal().cross(k.normal);
    if !k.full || dir.length() < 0.999 {
        return None;
    }
    let d = dir.normalize() * k.radius;
    Some((view.flat(k.center - d), view.flat(k.center + d)))
}

/// The line an anchor shows as, in view coordinates.
pub fn line_of(view: &View, p: &Projection, a: &Anchor) -> Option<(DVec2, DVec2)> {
    let Anchor::Edge(r) = a else { return None };
    let c = curve_of(p, r)?;
    if let Some(l) = side_on(view, c) {
        return Some(l);
    }
    let (a, b) = (view.flat(c.pts[0]), view.flat(c.pts[c.pts.len() - 1]));
    (c.straight && a.distance(b) > 1e-9).then_some((a, b))
}

/// Center and radius of an anchor that shows as a circle or an arc.
pub fn circle_of(view: &View, p: &Projection, a: &Anchor) -> Option<(DVec2, f64, bool)> {
    let Anchor::Edge(r) = a else { return None };
    let c = curve_of(p, r)?.circle?;
    (c.normal.dot(view.normal()).abs() > 0.999).then(|| (view.flat(c.center), c.radius, c.full))
}

pub fn point_of(view: &View, p: &Projection, a: &Anchor) -> Option<DVec2> {
    match a {
        Anchor::Free(q) => Some(*q),
        Anchor::Edge(r) => {
            let c = curve_of(p, r)?;
            Some(match c.circle {
                Some(k) => view.flat(k.center),
                None => view.flat(c.edge_ref().mid),
            })
        }
        Anchor::Point(r, s) => {
            let c = curve_of(p, r)?;
            let e = c.edge_ref();
            // The curve may run the other way now.
            let same = e.a.distance(r.a) + e.b.distance(r.b) <= e.a.distance(r.b) + e.b.distance(r.a);
            Some(view.flat(match s {
                Spot::Start => if same { e.a } else { e.b },
                Spot::End => if same { e.b } else { e.a },
                Spot::Middle => e.mid,
                Spot::Center => c.circle.map_or(e.mid, |k| k.center),
            }))
        }
    }
}

/// What a leader points at: on a circle, its rim.
fn target(view: &View, p: &Projection, a: &Anchor, from: DVec2) -> Option<DVec2> {
    if let Some((c, r, full)) = circle_of(view, p, a) {
        let rim = c + (from - c).normalize_or(DVec2::X) * r;
        let Anchor::Edge(e) = a else { return Some(rim) };
        let on_arc = || curve_of(p, e).map(|c| c.pts.iter().map(|q| view.flat(*q)).min_by(|a, b| a.distance(rim).total_cmp(&b.distance(rim))).unwrap_or(rim));
        return if full { Some(rim) } else { on_arc() };
    }
    if let Some((a, b)) = line_of(view, p, a) {
        let d = b - a;
        let t = ((from - a).dot(d) / d.length_squared()).clamp(0.1, 0.9);
        return Some(a + d * t);
    }
    point_of(view, p, a)
}

// ---------------------------------------------------------------------
// The sheet
// ---------------------------------------------------------------------

pub fn lay_out(s: &Source) -> Laid {
    let mut out = Laid::default();
    let sheet = s.d.sheet();
    format(s, sheet, &mut out);
    if s.format {
        return out;
    }
    for w in &sheet.views {
        if let Some(shown) = s.views.get(&w.id) {
            view(s, sheet, w, shown, &mut out);
        }
    }
    for i in &sheet.items {
        item(s, sheet, i, &mut out);
    }
    out
}

pub fn page(s: &Source) -> plot::Page {
    plot::Page { size: s.d.sheet().paper.size(), prims: lay_out(s).prims.into_iter().map(|p| p.1).collect() }
}

fn border(sheet: &Sheet, out: &mut Laid) {
    let mut p = Pen { out, owner: Owner::Sheet, color: BLACK };
    let size = sheet.paper.size();
    let t = &sheet.title;
    if !t.border {
        return;
    }
    let m = sheet.margin();
    let (lo, hi) = (DVec2::splat(m), size - DVec2::splat(m));
    p.rect(lo, hi, 0.5);
    if t.zones && m > 5.0 {
        let e = m - 5.0;
        p.rect(DVec2::splat(e), size - DVec2::splat(e), THIN);
        let nx = ((size.x / 100.0).round() as usize * 2).max(2);
        let ny = ((size.y / 100.0).round() as usize * 2).max(2);
        for i in 0..nx {
            let (a, b) = (e + (size.x - 2.0 * e) * i as f64 / nx as f64, e + (size.x - 2.0 * e) * (i + 1) as f64 / nx as f64);
            for (y0, y1) in [(e, m), (size.y - m, size.y - e)] {
                if i > 0 {
                    p.line(v(a, y0), v(a, y1));
                }
                p.text(v((a + b) / 2.0, y0 + 1.4), 2.2, &(nx - i).to_string(), 0.5);
            }
        }
        for i in 0..ny {
            let (a, b) = (e + (size.y - 2.0 * e) * i as f64 / ny as f64, e + (size.y - 2.0 * e) * (i + 1) as f64 / ny as f64);
            for (x0, x1) in [(e, m), (size.x - m, size.x - e)] {
                if i > 0 {
                    p.line(v(x0, a), v(x1, a));
                }
                let letter = char::from(b'A' + (i % 26) as u8).to_string();
                p.text(v((x0 + x1) / 2.0, (a + b) / 2.0 - 1.1), 2.2, &letter, 0.5);
            }
        }
    }
}

/// Border and title block.
fn format(s: &Source, sheet: &Sheet, out: &mut Laid) {
    if !sheet.title.shown {
        return;
    }
    border(sheet, out);
    let boxes = out.boxes.len();
    match &sheet.format {
        Some(f) => f.iter().for_each(|i| item(s, sheet, i, out)),
        None => sheet.standard_format().into_iter().for_each(|(pos, kind)| item(s, sheet, &Item { id: u32::MAX, view: None, pos, kind }, out)),
    }
    // Lines of the block may run close by its texts.
    out.prims.retain(|p| !matches!(p.1, Prim::Fill { color: WHITE, .. }));
    if !s.format {
        // Part of the sheet: it cannot be picked up.
        out.boxes.truncate(boxes);
        out.prims.iter_mut().for_each(|p| p.0 = Owner::Sheet);
    }
}

/// What a property of the sheet is now.
pub fn property(s: &Source, sheet: &Sheet, name: &str) -> Option<String> {
    let t = &sheet.title;
    let or = |a: &str, b: String| if a.is_empty() { b } else { a.to_string() };
    Some(match name {
        "Company" => t.company.clone(),
        "Title" => or(&t.title, s.doc.prop("Description").unwrap_or_else(|| s.doc.name.to_uppercase())),
        "Description" => or(&t.title, s.doc.prop("Description").unwrap_or_else(|| s.doc.name.to_uppercase())),
        "Number" => or(&t.number, s.doc.prop("PartNo").unwrap_or_else(|| s.d.name.clone())),
        "Revision" => or(&t.revision, sheet.revisions.last().map(|r| r.rev.clone()).unwrap_or_default()),
        "DrawnBy" => t.drawn.clone(),
        "CheckedBy" => t.checked.clone(),
        "ApprovedBy" => t.approved.clone(),
        "Date" => t.date.clone(),
        "Material" | "SW-Material" => or(&t.material, s.doc.material.clone().unwrap_or_default()),
        "Finish" => t.finish.clone(),
        "Notes" => unit_note(&t.notes),
        "Tolerances" => t.tolerances.clone(),
        "SW-Mass" => if s.mass > 0.0 { crate::units::now().mass(s.mass) } else { String::new() },
        "SW-Sheet Scale" => scale_text(sheet.ratio()),
        "SW-Sheet Format Size" => sheet.paper.label().split(' ').next().unwrap_or("").into(),
        "SW-Sheet Name" => sheet.name.clone(),
        "SW-Current Sheet" => (s.d.active + 1).to_string(),
        "SW-Total Sheets" => s.d.sheets.len().to_string(),
        "SW-File Name" => s.d.name.clone(),
        "SW-Model Name" => s.doc.name.clone(),
        "SW-Projection" => if sheet.third_angle { "THIRD ANGLE" } else { "FIRST ANGLE" }.into(),
        "SW-Units" => crate::units::now().length.name().to_uppercase(),
        "SW-Configuration Name" => s.doc.config_name().to_string(),
        // The part's own custom properties ($PRP:"Vendor").
        other => return s.doc.prop(other),
    })
}

// ---------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------

/// The part of a view that shows, if it is not all of it.
fn window(w: &View) -> Option<Round> {
    match &w.kind {
        ViewKind::Detail { region, .. } => Some(*region),
        _ => w.crop,
    }
}

/// Corners of a view on the sheet.
pub fn bounds(sheet: &Sheet, w: &View, shown: &Shown) -> (DVec2, DVec2) {
    let k = sheet.scale_of(w);
    let (mut lo, mut hi) = (shown.p.lo, shown.p.hi);
    if let Some(r) = window(w) {
        lo = r.center - DVec2::splat(r.radius);
        hi = r.center + DVec2::splat(r.radius);
    }
    if lo.x > hi.x {
        (lo, hi) = (DVec2::splat(-10.0), DVec2::splat(10.0));
    }
    let (a, b) = (w.to_sheet(lo, k), w.to_sheet(hi, k));
    (a.min(b) - DVec2::splat(3.0), a.max(b) + DVec2::splat(3.0))
}

fn clipped(pts: &[DVec2], w: &View) -> Vec<Vec<DVec2>> {
    let mut list = vec![pts.to_vec()];
    if let Some(r) = window(w) {
        list = list.iter().flat_map(|l| plot::clip_circle(l, r.center, r.radius, true)).collect();
    }
    for b in &w.breaks {
        list = list.iter().flat_map(|l| plot::clip_half(l, b.upright, b.from, true).into_iter().chain(plot::clip_half(l, b.upright, b.to, false))).collect();
    }
    list
}

fn view(s: &Source, sheet: &Sheet, w: &View, shown: &Shown, out: &mut Laid) {
    let k = sheet.scale_of(w);
    let to = |q: DVec2| w.to_sheet(q, k);
    let mut p = Pen { out, owner: Owner::View(w.id), color: BLACK };
    let shaded = matches!(w.style, Display::Shaded | Display::ShadedEdges);
    if shaded {
        for (t, bright) in &shown.p.tris {
            // Triangles are not cut: those that reach out of the view go.
            let c = (t[0] + t[1] + t[2]) / 3.0;
            let inside = window(w).is_none_or(|r| c.distance(r.center) < r.radius) && w.breaks.iter().all(|b| { let x = if b.upright { c.x } else { c.y }; x < b.from || x > b.to });
            if inside {
                let base = s.doc.color.map(|c| (c * (0.35 + 0.65 * bright) * 255.0).clamp(0.0, 255.0) as u8);
                p.out.prims.push((p.owner, Prim::Fill { polys: vec![t.iter().map(|q| to(*q)).collect()], color: base }));
            }
        }
    }
    let lines = |p: &mut Pen, proj: &Projection, hole: Option<(Round, bool)>| {
        // Hidden lines first: visible ones then cover them.
        for pass in [true, false] {
            for piece in proj.pieces.iter().filter(|x| x.hidden == pass) {
                let class = proj.curves[piece.curve].class;
                if w.style == Display::Shaded || (class == Class::Tangent && w.tangent == Tangent::Removed) {
                    continue;
                }
                let dash = match (piece.hidden, w.style) {
                    (true, Display::Wireframe) => Dash::Solid,
                    (true, Display::HiddenVisible) if class != Class::Tangent => Dash::Hidden,
                    (true, _) => continue,
                    (false, _) if class == Class::Tangent && w.tangent == Tangent::Font => Dash::Phantom,
                    _ => Dash::Solid,
                };
                let width = if dash == Dash::Solid && class != Class::Tangent { THICK } else { THIN };
                let list = match hole {
                    Some((r, inside)) => plot::clip_circle(&piece.pts, r.center, r.radius, inside),
                    None => vec![piece.pts.clone()],
                };
                for l in list.iter().flat_map(|l| clipped(l, w)) {
                    p.path(l.into_iter().map(to).collect(), width, dash);
                }
            }
        }
    };
    match (&w.cutout, &shown.cut) {
        (Some(c), Some(cut)) => {
            lines(&mut p, &shown.p, Some((c.region, false)));
            lines(&mut p, cut, Some((c.region, true)));
            let rim: Vec<DVec2> = (0..=64).map(|i| c.region.center + DVec2::from_angle(i as f64 * std::f64::consts::TAU / 64.0) * c.region.radius).collect();
            p.path(rim.into_iter().map(to).collect(), THIN, Dash::Solid);
            let hatch = w.hatch.unwrap_or_else(|| Hatch::of_material(s.doc.material.as_deref()));
            hatching(&mut p, w, k, &cut.caps, Some(c.region), hatch);
        }
        _ => lines(&mut p, &shown.p, None),
    }
    let hatch = w.hatch.unwrap_or_else(|| Hatch::of_material(s.doc.material.as_deref()));
    hatching(&mut p, w, k, &shown.p.caps, None, hatch);
    // The edge of a detail or a crop, and of breaks.
    if let Some(r) = window(w) {
        p.circle(to(r.center), r.radius * k);
    }
    let (lo, hi) = (shown.p.lo, shown.p.hi);
    for b in &w.breaks {
        for at in [b.from, b.to] {
            let (a, c) = if b.upright { (v(at, lo.y), v(at, hi.y)) } else { (v(lo.x, at), v(hi.x, at)) };
            let (a, c) = (to(a), to(c));
            let d = (c - a).normalize_or(DVec2::Y);
            let m = (a + c) / 2.0;
            let n = d.perp() * 1.5;
            p.path(vec![a - d * 2.0, m - d * 1.5, m - d * 0.5 + n, m + d * 0.5 - n, m + d * 1.5, c + d * 2.0], THIN, Dash::Solid);
        }
    }
    if let Some(e) = &shown.error {
        p.color = [200, 0, 0];
        p.text(to(DVec2::ZERO), 3.0, e, 0.5);
        p.color = BLACK;
    }
    let (a, b) = bounds(sheet, w, shown);
    let th = s.d.text * 1.2;
    let title = match &w.kind {
        ViewKind::Section { label, .. } => Some(format!("SECTION {label}-{label}")),
        ViewKind::Detail { label, .. } => Some(format!("DETAIL {label}")),
        _ => None,
    };
    let mut y = a.y - th - 1.5;
    if let Some(t) = title {
        p.text(v((a.x + b.x) / 2.0, y), th, &t, 0.5);
        y -= th * 1.6;
    }
    if (k - sheet.ratio()).abs() > 1e-9 {
        p.text(v((a.x + b.x) / 2.0, y), th * 0.8, &format!("SCALE {}", scale_text(k)), 0.5);
    }
    // What was made from this view.
    for c in sheet.views.iter().filter(|c| c.parent == Some(w.id)) {
        match &c.kind {
            ViewKind::Section { dir, label, .. } => {
                // The arrows point the way one looks.
                let look = if sheet.third_angle { -*dir } else { *dir };
                let mut line: Vec<DVec2> = Sheet::cutting_line(&c.kind).into_iter().map(to).collect();
                let [a, .., b] = line[..] else { continue };
                let n = line.len();
                let (da, db) = ((line[1] - a).normalize_or(DVec2::X), (line[n - 2] - b).normalize_or(DVec2::X));
                let (a, b) = (a - da * 6.0, b - db * 6.0);
                (line[0], line[n - 1]) = (a, b);
                p.path(line.clone(), THIN, Dash::Phantom);
                // Heavy at the corners.
                for i in 1..n - 1 {
                    let end = |q: DVec2| line[i] + (q - line[i]).normalize_or(DVec2::X) * 3.0;
                    p.path(vec![end(line[i - 1]), line[i], end(line[i + 1])], 0.6, Dash::Solid);
                }
                for (q, inward) in [(a, da), (b, db)] {
                    p.path(vec![q + inward * 5.0, q], 0.6, Dash::Solid);
                    p.path(vec![q, q + look * 7.0], THIN, Dash::Solid);
                    p.arrow(q + look * 8.0, look);
                    p.label(q + look * 11.0 - v(0.0, th * 0.5), th, label, 0.5);
                }
            }
            ViewKind::Detail { region, label } => {
                p.circle(to(region.center), region.radius * k);
                let dir = DVec2::from_angle(0.8);
                p.label(to(region.center) + dir * (region.radius * k + 3.0) - v(0.0, th * 0.5), th, label, 0.5);
            }
            _ => {}
        }
    }
    p.grab(a, b);
}

fn hatching(p: &mut Pen, w: &View, k: f64, caps: &[(usize, [DVec2; 3])], hole: Option<Round>, hatch: Hatch) {
    let gap = hatch.gap.max(0.3) / k;
    let turn = hatch.angle_deg.to_radians();
    let (one, two) = ((turn, gap, 0.0), (turn + std::f64::consts::FRAC_PI_2, gap, 0.0));
    // Sets of lines: their direction, distance and shift, and their stroke.
    let sets = match hatch.kind {
        HatchKind::Iron => vec![(one, Dash::Solid)],
        HatchKind::Steel => vec![((turn, gap * 1.4, 0.0), Dash::Solid), ((turn, gap * 1.4, gap * 0.4), Dash::Solid)],
        HatchKind::Aluminum => vec![((turn, gap * 1.6, 0.0), Dash::Solid), ((turn, gap * 1.6, gap * 0.8), Dash::Hidden)],
        HatchKind::Plastic => vec![(one, Dash::Solid), (two, Dash::Solid)],
        HatchKind::None => vec![],
    };
    let mut solids: Vec<usize> = caps.iter().map(|c| c.0).collect();
    solids.sort_unstable();
    solids.dedup();
    for (n, solid) in solids.into_iter().enumerate() {
        let tris: Vec<[DVec2; 3]> = caps.iter().filter(|c| c.0 == solid).map(|c| c.1).collect();
        for ((angle, gap, shift), dash) in &sets {
            // Neighbouring bodies are hatched the other way.
            let angle = if n % 2 == 0 { *angle } else { std::f64::consts::PI - *angle };
            let off = DVec2::from_angle(angle).perp() * *shift;
            let moved: Vec<[DVec2; 3]> = tris.iter().map(|t| t.map(|q| q - off)).collect();
            for l in plot::hatch(&moved, *gap, angle) {
                let l = l.map(|q| q + off);
                let list = match hole {
                    Some(r) => plot::clip_circle(&l, r.center, r.radius, true),
                    None => vec![l.to_vec()],
                };
                for c in list.iter().flat_map(|l| clipped(l, w)) {
                    p.path(c.into_iter().map(|q| w.to_sheet(q, k)).collect(), 0.13, *dash);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------
// Annotations
// ---------------------------------------------------------------------

/// Everything about an annotation's view that drawing it needs.
struct At<'a> {
    w: &'a View,
    k: f64,
    p: &'a Projection,
}

impl At<'_> {
    fn to(&self, q: DVec2) -> DVec2 {
        self.w.to_sheet(q, self.k)
    }
}

/// One annotation, also while it is being placed.
pub fn item(s: &Source, sheet: &Sheet, i: &Item, out: &mut Laid) {
    let mut p = Pen { out, owner: Owner::Item(i.id), color: BLACK };
    let th = s.d.text;
    let w = i.view.and_then(|id| sheet.view(id));
    let at = w.and_then(|w| Some(At { w, k: sheet.scale_of(w), p: &s.views.get(&w.id)?.p }));
    let place = match &at {
        Some(a) => a.to(i.pos),
        None => i.pos,
    };
    // Where a leader ends, on the sheet.
    let aim = |a: &Anchor| match &at {
        Some(t) => target(t.w, t.p, a, t.w.from_sheet(place, t.k)).map(|q| t.to(q)),
        None => if let Anchor::Free(q) = a { Some(*q) } else { None },
    };
    match &i.kind {
        Kind::Dim(d) => {
            let Some(a) = &at else { return };
            match dim(a, d, i.pos) {
                Some(g) => draw_dim(&mut p, a, &g, d, d.decimals.unwrap_or(s.d.decimals), th, place),
                None => {
                    p.color = DANGLING;
                    let t = if d.text.is_empty() { "?" } else { &d.text };
                    p.label(place - v(0.0, th / 2.0), th, t, 0.5);
                    p.grab(place - v(4.0, th), place + v(4.0, th));
                }
            }
        }
        Kind::ModelDim { key, times } => {
            let Some(a) = &at else { return };
            match model_dim(s, a, *key, i.pos) {
                Some(g) => {
                    let mut d = Dim::new(DimKind::Aligned, Anchor::Free(DVec2::ZERO), None);
                    d.text = g.text.clone();
                    if *times > 1 {
                        d.prefix = format!("{times}X");
                    }
                    draw_dim(&mut p, a, &g, &d, s.d.decimals, th, place);
                }
                None => {
                    p.color = DANGLING;
                    p.label(place - v(0.0, th / 2.0), th, "?", 0.5);
                    p.grab(place - v(4.0, th), place + v(4.0, th));
                }
            }
        }
        Kind::Note { text, size, to, look } => {
            let h = if *size > 0.0 { *size } else { th };
            let get = |n: &str| {
                let t = property(s, sheet, n)?;
                // What is empty must still be there to be taken hold of.
                Some(if t.is_empty() && s.format { format!("{{{n}}}") } else { t })
            };
            let (lo, hi) = paragraph(&mut p, place, h, &expand(text, &get), *look);
            p.grab(lo, hi);
            if let Some(q) = to.as_ref().and_then(aim) {
                leader(&mut p, lo, hi, h, q);
            }
        }
        Kind::Balloon { text, to } => {
            let r = (th * 1.4).max(text_width(text, th) / 2.0 + 1.2);
            p.circle(place, r);
            p.text(place - v(0.0, th / 2.0), th, text, 0.5);
            p.grab(place - DVec2::splat(r), place + DVec2::splat(r));
            if let Some(q) = aim(to) {
                let d = (q - place).normalize_or(DVec2::X);
                p.line(place + d * r, q);
                p.arrow(q, d);
            }
        }
        Kind::Callout { to, text } => {
            let Some(a) = &at else { return };
            let words = if text.is_empty() { hole_text(s, a, to) } else { text.clone() };
            let (lo, hi) = paragraph(&mut p, place, th, &words, Look::default());
            p.grab(lo, hi);
            if let Some(q) = aim(to) {
                leader(&mut p, lo, hi, th, q);
            }
        }
        Kind::CenterMark { at: to } => {
            let Some(a) = &at else { return };
            if let Some((c, r, _)) = circle_of(a.w, a.p, to) {
                let (c, r) = (a.to(c), r * a.k);
                let small = (r * 0.3).clamp(0.5, 2.0);
                for d in [DVec2::X, DVec2::Y] {
                    p.line(c - d * small, c + d * small);
                    for m in [-1.0, 1.0] {
                        if r + 2.0 > small + 1.0 {
                            p.line(c + d * m * (small + 1.0), c + d * m * (r + 2.0));
                        }
                    }
                }
                p.grab(c - DVec2::splat(small.max(1.5)), c + DVec2::splat(small.max(1.5)));
            }
        }
        Kind::Centerline { a: one, b: two } => {
            let Some(a) = &at else { return };
            let (Some((p0, p1)), Some((q0, q1))) = (line_of(a.w, a.p, one), line_of(a.w, a.p, two)) else { return };
            // The second line may run the other way.
            let (q0, q1) = if (p1 - p0).dot(q1 - q0) < 0.0 { (q1, q0) } else { (q0, q1) };
            let (m0, m1) = (a.to((p0 + q0) / 2.0), a.to((p1 + q1) / 2.0));
            let d = (m1 - m0).normalize_or(DVec2::X) * 3.0;
            p.path(vec![m0 - d, m1 + d], THIN, Dash::Center);
            let m = (m0 + m1) / 2.0;
            p.grab(m - DVec2::splat(2.0), m + DVec2::splat(2.0));
        }
        Kind::Datum { letter, to } => {
            let r = th * 0.95;
            p.rect(place - DVec2::splat(r), place + DVec2::splat(r), THIN);
            p.text(place - v(0.0, th / 2.0), th, letter, 0.5);
            p.grab(place - DVec2::splat(r), place + DVec2::splat(r));
            if let Some(q) = aim(to) {
                let d = (place - q).normalize_or(DVec2::Y);
                let n = d.perp() * 1.3;
                p.solid(vec![q + n, q - n, q + d * 2.2]);
                // Out of the box, on the side towards the target.
                p.line(q + d * 2.2, place - d * (r / d.x.abs().max(d.y.abs())));
            }
        }
        Kind::Gtol { symbol, diameter, value, modifier, datums, to } => {
            let h = th * 2.0;
            let mut x = place.x;
            let y = place.y - h / 2.0;
            let mut boxed = |p: &mut Pen, width: f64| {
                let lo = v(x, y);
                p.rect(lo, lo + v(width, h), THIN);
                x += width;
                lo
            };
            let lo = boxed(&mut p, h);
            gtol(&mut p, *symbol, lo + DVec2::splat(h / 2.0), h * 0.32);
            let t = format!("{}{value}{}", if *diameter { "Ø" } else { "" }, if modifier.is_empty() { String::new() } else { format!(" ({modifier})") });
            let width = text_width(&t, th) + th;
            let c = boxed(&mut p, width);
            p.text(c + v(width / 2.0, h / 2.0 - th / 2.0), th, &t, 0.5);
            for d in datums.iter().filter(|d| !d.is_empty()) {
                let width = (text_width(d, th) + th).max(h);
                let c = boxed(&mut p, width);
                p.text(c + v(width / 2.0, h / 2.0 - th / 2.0), th, d, 0.5);
            }
            let hi = v(x, y + h);
            p.grab(lo, hi);
            if let Some(q) = to.as_ref().and_then(aim) {
                leader(&mut p, lo, hi, 0.0, q);
            }
        }
        Kind::Finish { kind, value, to } => {
            let q = aim(to).unwrap_or(place);
            let h = th * 1.4;
            let (l, r) = (q + v(-h * 0.577, h), q + v(h * 2.0 * 0.577, h * 2.0));
            p.path(vec![l, q, r], THIN, Dash::Solid);
            match kind {
                Finish::Machined => p.line(l, q + v(h * 0.577, h)),
                Finish::NotMachined => p.circle(q + v(0.0, h * 0.64), h * 0.33),
                Finish::Basic => {}
            }
            if !value.is_empty() {
                let tw = text_width(value, th);
                p.line(r, r + v(tw + 2.0, 0.0));
                p.text(r + v(1.0, -th - 0.8), th, value, 0.0);
            }
            p.grab(q + v(-h, 0.0), r + v(6.0, 0.0));
        }
        Kind::Weld { kind, size, length, both, around, field, to } => {
            let len = th * 8.0;
            let Some(q) = aim(to) else { return };
            let right = place.x >= q.x;
            let (a, b) = (place, place + v(if right { len } else { -len }, 0.0));
            p.path(vec![q, a, b], THIN, Dash::Solid);
            p.arrow(q, (q - a).normalize_or(DVec2::X));
            let m = v((a.x + b.x) / 2.0, a.y);
            weld(&mut p, *kind, m, -1.0, th);
            if *both {
                weld(&mut p, *kind, m, 1.0, th);
            }
            p.text(m + v(-th * 0.9, -th * 1.3), th, size, 1.0);
            p.text(m + v(th * 0.9, -th * 1.3), th, length, 0.0);
            if *around {
                p.circle(a, th * 0.45);
            }
            if *field {
                let top = a + v(0.0, th * 2.4);
                p.line(a, top);
                p.solid(vec![top, top - v(0.0, th), top + v(th * 1.1, -th / 2.0)]);
            }
            p.grab(a.min(b) - v(0.0, th * 2.0), a.max(b) + v(0.0, th * 2.0));
        }
        Kind::HoleTable { origin } => hole_table(s, sheet, i, origin, &mut p),
        Kind::CutList => {
            let mut rows = vec![["ITEM NO.", "QTY.", "DESCRIPTION", "LENGTH"].map(String::from).to_vec()];
            for (n, it) in crate::weld_ui::cut_list_of(s.doc, s.out).iter().enumerate() {
                rows.push(vec![(n + 1).to_string(), it.qty().to_string(), it.description.clone(), it.length_text()]);
            }
            table(&mut p, i.pos, th * 0.85, &rows);
        }
        Kind::BodyTable => table(&mut p, i.pos, th * 0.85, &body_rows(s)),
        Kind::Line { pts, style } => {
            let (width, dash) = match style {
                LineStyle::Thin => (THIN, Dash::Solid),
                LineStyle::Thick => (THICK, Dash::Solid),
                LineStyle::Hidden => (THIN, Dash::Hidden),
                LineStyle::Center => (THIN, Dash::Center),
                LineStyle::Phantom => (THIN, Dash::Phantom),
            };
            let line = pts.iter().map(|q| match &at {
                Some(t) => t.to(i.pos + *q),
                None => i.pos + *q,
            });
            p.path(line.collect(), width, dash);
        }
        Kind::Projection => {
            // A cone from its side and from its end.
            let c = place;
            let (cone, end) = if sheet.third_angle { (c + v(11.0, 0.0), c) } else { (c, c + v(11.0, 0.0)) };
            p.circle(end, 3.0);
            p.circle(end, 1.5);
            let (a, b) = if sheet.third_angle { (1.5, 3.0) } else { (3.0, 1.5) };
            p.path(vec![cone + v(-3.5, -a), cone + v(3.5, -b), cone + v(3.5, b), cone + v(-3.5, a), cone + v(-3.5, -a)], THIN, Dash::Solid);
            p.path(vec![c + v(-4.5, 0.0), c + v(16.0, 0.0)], 0.1, Dash::Center);
            p.grab(c - v(4.5, 3.5), c + v(16.0, 3.5));
        }
        Kind::RevisionTable => {
            let mut rows = vec![["REV".to_string(), "DESCRIPTION".into(), "DATE".into(), "BY".into()]];
            rows.extend(sheet.revisions.iter().map(|r| [r.rev.clone(), r.text.clone(), r.date.clone(), r.by.clone()]));
            table(&mut p, i.pos, th * 0.85, &rows.iter().map(|r| r.to_vec()).collect::<Vec<_>>());
        }
    }
}

/// Part number, description and material of a component's part, as a Bill
/// of Materials shows them.
pub fn bom_row(s: &Source, l: &mendy_kernel::assembly::Label) -> (String, String, String) {
    let name = l.name.rsplit_once('<').map_or(l.name.as_str(), |x| x.0).trim().to_string();
    let material = || {
        let own: Vec<&Option<String>> = s.out.labels.iter().filter(|x| x.comp == l.comp).map(|x| &x.material).collect();
        if own.iter().all(|m| **m == l.material) { l.material.clone().unwrap_or_default() } else { String::new() }
    };
    let Some(slot) = s.asm.and_then(|a| a.slot(l.part)) else { return (name, String::new(), material()) };
    if let Some(h) = &slot.hardware {
        let full = h.name();
        let number = full.strip_prefix(h.kind.label()).unwrap_or(&full).trim().to_string();
        return (number, h.kind.label().to_string(), slot.doc.material.clone().unwrap_or_else(material));
    }
    if let Some(sub) = &slot.sub {
        return (sub.name.clone(), String::new(), String::new());
    }
    let d = &slot.doc;
    (d.part_number(), d.prop("Description").unwrap_or_default(), d.material.clone().unwrap_or_else(material))
}

/// The solid bodies, one of each kind, with how many there are.
pub fn bodies(s: &Source) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    // Of an assembly: the parts, and how many components there are of each.
    if !s.out.labels.is_empty() {
        let mut seen = vec![];
        for (i, l) in s.out.labels.iter().enumerate() {
            if seen.contains(&l.comp) {
                continue;
            }
            seen.push(l.comp);
            match out.iter_mut().find(|o| s.out.labels[o.0].part == l.part) {
                Some(o) => o.1 += 1,
                None => out.push((i, 1)),
            }
        }
        return out;
    }
    for (i, b) in s.out.bodies.iter().enumerate().filter(|(_, b)| !b.surface) {
        // Copies have the same volume.
        match out.iter_mut().find(|o| (s.out.bodies[o.0].volume - b.volume).abs() < 1e-6 * b.volume.abs().max(1e-9)) {
            Some(o) => o.1 += 1,
            None => out.push((i, 1)),
        }
    }
    out
}

/// Lines of text; the first one's middle at `at`.
fn paragraph(p: &mut Pen, at: DVec2, h: f64, text: &str, look: Look) -> (DVec2, DVec2) {
    let (mut wide, mut n) = (0.0f64, 0);
    for l in text.lines() {
        wide = wide.max(text_width(l, h));
        n += 1;
    }
    let base = at.y - h * 0.5;
    let k = if look.width > 0.0 && wide > look.width { look.width / wide } else { 1.0 };
    let step = h * k * if look.spacing > 0.0 { look.spacing } else { 1.6 };
    let (wide, h) = (wide * k, h * k);
    let left = at.x - wide.max(2.0) * look.align;
    let (lo, hi) = (v(left, base - step * (n.max(1) - 1) as f64), v(left + wide.max(2.0), base + h));
    p.clear(lo - DVec2::splat(0.5), hi + DVec2::splat(0.5));
    for (i, l) in text.lines().enumerate() {
        p.text(v(at.x, base - step * i as f64), h, l, look.align);
    }
    (lo, hi)
}

/// From the nearer side of a text to `q`.
fn leader(p: &mut Pen, lo: DVec2, hi: DVec2, h: f64, q: DVec2) {
    let y = if h > 0.0 { hi.y - h * 0.5 } else { (lo.y + hi.y) / 2.0 };
    let left = q.x < (lo.x + hi.x) / 2.0;
    let (a, b) = if left { (v(lo.x - 1.0, y), v(lo.x - 5.0, y)) } else { (v(hi.x + 1.0, y), v(hi.x + 5.0, y)) };
    p.path(vec![a, b, q], THIN, Dash::Solid);
    p.arrow(q, (q - b).normalize_or(DVec2::X));
}

/// A dimension worked out, on the sheet.
pub struct Measured {
    pub value: f64,
    pub angle: bool,
    pub symbol: &'static str,
    pub text: String,
    flip: bool,
    lines: Vec<Vec<DVec2>>,
    arrows: Vec<(DVec2, DVec2)>,
}

fn dim(a: &At, d: &Dim, label: DVec2) -> Option<Measured> {
    let (w, p) = (a.w, a.p);
    let mut g = Measured { value: 0.0, angle: false, symbol: "", text: String::new(), flip: d.flip, lines: vec![], arrows: vec![] };
    match d.kind {
        DimKind::Radius | DimKind::Diameter => {
            let Some((c, r, _)) = circle_of(w, p, &d.a) else {
                // A round thing from its side.
                let (x, y) = line_of(w, p, &d.a)?;
                linear(a, &mut g, x, y, (y - x).normalize_or(DVec2::X), label);
                g.symbol = "Ø";
                return Some(g);
            };
            let dir = (label - c).normalize_or(DVec2::X);
            let (rim, far, end, mid) = (a.to(c + dir * r), a.to(c - dir * r), a.to(label), a.to(c));
            if d.kind == DimKind::Diameter {
                g.value = 2.0 * r;
                g.symbol = "Ø";
                // Text outside the circle: the line runs across it.
                g.lines.push(vec![far, rim, end]);
                let d = if g.flip { -dir } else { dir };
                g.arrows.extend([(rim, d), (far, -d)]);
            } else {
                g.value = r;
                g.symbol = "R";
                g.lines.push(vec![if label.distance(c) > r { mid } else { rim }, end]);
                g.arrows.push((rim, if g.flip { -dir } else { dir }));
            }
        }
        DimKind::Angle => {
            let (a0, a1) = line_of(w, p, &d.a)?;
            let (b0, b1) = line_of(w, p, d.b.as_ref()?)?;
            let (da, db) = (a1 - a0, b1 - b0);
            let den = da.perp_dot(db);
            if den.abs() < 1e-9 * da.length() * db.length() {
                return None;
            }
            let o = a0 + da * ((b0 - a0).perp_dot(db) / den);
            let r = (label - o).length().max(1e-6);
            let dir = (label - o) / r;
            // The sector of the two lines that the text lies in.
            let (u, t) = (da.normalize(), db.normalize());
            let mut best: Option<(f64, f64, f64)> = None;
            for x in [u, -u] {
                for y in [t, -t] {
                    let mid = (x + y).normalize_or(DVec2::X);
                    let half = x.angle_to(y).abs() / 2.0;
                    let over = mid.angle_to(dir).abs() - half;
                    if best.is_none_or(|b| over < b.0) {
                        best = Some((over, mid.to_angle(), half));
                    }
                }
            }
            let (_, mid, half) = best?;
            g.value = (2.0 * half).to_degrees();
            g.angle = true;
            let c = a.to(o);
            let rs = r * a.k;
            let arc: Vec<DVec2> = (0..=32).map(|i| c + DVec2::from_angle(mid - half + 2.0 * half * i as f64 / 32.0) * rs).collect();
            g.arrows.push((arc[0], DVec2::from_angle(mid - half - std::f64::consts::FRAC_PI_2)));
            g.arrows.push((arc[32], DVec2::from_angle(mid + half + std::f64::consts::FRAC_PI_2)));
            g.lines.push(arc);
            for (x, l) in [(mid - half, (a0, a1)), (mid + half, (b0, b1)), (mid - half, (b0, b1)), (mid + half, (a0, a1))] {
                // Extension lines out to the arc, where the edges are shorter.
                let dir = DVec2::from_angle(x);
                let along = l.1 - l.0;
                if dir.perp_dot(along).abs() > 1e-6 * along.length() {
                    continue;
                }
                let far = (l.0 - o).dot(dir).max((l.1 - o).dot(dir));
                let near = (l.0 - o).dot(dir).min((l.1 - o).dot(dir));
                if far < r {
                    g.lines.push(vec![a.to(o + dir * far.max(0.0)) + dir, c + dir * (rs + 1.5)]);
                } else if near > r {
                    g.lines.push(vec![a.to(o + dir * near) - dir, c + dir * (rs - 1.5)]);
                }
            }
        }
        DimKind::OrdinateX | DimKind::OrdinateY => {
            let (zero, q) = (point_of(w, p, &d.a)?, point_of(w, p, d.b.as_ref()?)?);
            let up = d.kind == DimKind::OrdinateX;
            g.value = (if up { q.x - zero.x } else { q.y - zero.y }).abs();
            let (sq, l) = (a.to(q), a.to(label));
            // Straight out from the place, then over to the text.
            let e = if up { v(0.0, (l.y - sq.y).signum()) } else { v((l.x - sq.x).signum(), 0.0) };
            let reach = (l - sq).dot(e);
            let (k1, k2) = (sq + e * (reach - 8.0).max(1.0), l - e * 4.0);
            g.lines.push(vec![sq + e, k1, k2, l - e * 2.0]);
        }
        DimKind::ToLine => {
            let (x, y) = line_of(w, p, &d.a)?;
            let q = match d.b.as_ref()? {
                b @ Anchor::Edge(_) => line_of(w, p, b).map(|l| (l.0 + l.1) / 2.0).or_else(|| point_of(w, p, b))?,
                b => point_of(w, p, b)?,
            };
            let u = (y - x).normalize_or(DVec2::X);
            let foot = x + u * (q - x).dot(u);
            linear(a, &mut g, foot, q, (q - foot).normalize_or(u.perp()), label);
        }
        _ => {
            let (x, y) = match &d.b {
                Some(b) => (point_of(w, p, &d.a)?, point_of(w, p, b)?),
                None => line_of(w, p, &d.a).or_else(|| {
                    let Anchor::Edge(r) = &d.a else { return None };
                    let c = curve_of(p, r)?;
                    Some((w.flat(c.pts[0]), w.flat(c.pts[c.pts.len() - 1])))
                })?,
            };
            let u = match d.kind {
                DimKind::Horizontal => DVec2::X,
                DimKind::Vertical => DVec2::Y,
                _ => (y - x).normalize_or(DVec2::X),
            };
            linear(a, &mut g, x, y, u, label);
        }
    }
    Some(g)
}

/// Between x and y, measured along u, with its line through the label.
fn linear(a: &At, g: &mut Measured, x: DVec2, y: DVec2, u: DVec2, label: DVec2) {
    g.value = (y - x).dot(u).abs();
    let n = u.perp();
    let (sx, sy, l) = (a.to(x), a.to(y), a.to(label));
    let (fx, fy) = (sx + n * (l - sx).dot(n), sy + n * (l - sy).dot(n));
    for (s, f) in [(sx, fx), (sy, fy)] {
        let d = f - s;
        if d.length() > 1.5 {
            let e = d.normalize();
            g.lines.push(vec![s + e, f + e * 2.0]);
        }
    }
    arrows_between(g, fx, fy, l);
}

fn arrows_between(g: &mut Measured, fx: DVec2, fy: DVec2, l: DVec2) {
    let d = (fy - fx).normalize_or(DVec2::X);
    let len = fx.distance(fy);
    let t = (l - fx).dot(d);
    let mut ends = vec![fx, fy];
    if (len > 9.0) != g.flip {
        g.arrows.extend([(fx, -d), (fy, d)]);
    } else {
        // No room: the arrows come from outside.
        g.arrows.extend([(fx, d), (fy, -d)]);
        ends = vec![fx - d * 6.0, fy + d * 6.0];
    }
    if t < 0.0 {
        ends[0] = fx + d * t.min((ends[0] - fx).dot(d));
    } else if t > len {
        ends[1] = fx + d * t.max((ends[1] - fx).dot(d));
    }
    g.lines.push(ends);
}

/// The text of a linear dimension must not lie on its arrows: between them if
/// there is room, else beyond one of them.
fn clear_of_arrows(p: &mut Pen, g: &Measured, place: DVec2, size: DVec2) -> DVec2 {
    let ([(a, da), (b, _)], false, true) = (&g.arrows[..], g.angle, g.symbol.is_empty()) else { return place };
    let d = (*b - *a).normalize_or_zero();
    // Off the line, for example of a radius, it is free.
    if d == DVec2::ZERO || (place - *a).dot(d.perp()).abs() > size.y {
        return place;
    }
    let (len, t) = (a.distance(*b), (place - *a).dot(d));
    let half = (d.x.abs() * size.x + d.y.abs() * size.y) / 2.0 + 1.0;
    let inside = da.dot(d) < 0.0;
    let edge = half + if inside { 3.2 } else { 0.0 };
    if t > 0.0 && t < len && len >= 2.0 * edge {
        return place + d * (t.clamp(edge, len - edge) - t);
    }
    let out = half + if inside { 0.0 } else { 6.0 };
    if t <= -out || t >= len + out {
        return place;
    }
    let (from, to) = if t < len / 2.0 { (*a, -out) } else { (*b, len + out) };
    let new = place + d * (to - t);
    p.path(vec![from, new], THIN, Dash::Solid);
    new
}

fn draw_dim(p: &mut Pen, a: &At, g: &Measured, d: &Dim, decimals: u32, th: f64, place: DVec2) {
    for l in &g.lines {
        p.path(l.clone(), THIN, Dash::Solid);
    }
    for (tip, dir) in &g.arrows {
        p.arrow(*tip, *dir);
    }
    let _ = a;
    let num = |x: f64, d: u32| if g.angle { fmt(x, d) } else { fmt_len(x, d) };
    let unit = if g.angle { "°" } else { "" };
    let mut main = if d.text.is_empty() { format!("{}{}{unit}", g.symbol, num(g.value, decimals)) } else { d.text.clone() };
    let mut stack: Option<(String, String)> = None;
    let signed = |x: f64| if x > 0.0 { format!("+{}", num(x, decimals)) } else { num(x, decimals) };
    match d.tol {
        Tol::None | Tol::Basic => {}
        Tol::Symmetric(t) => main += &format!(" ±{}{unit}", num(t, decimals)),
        Tol::Bilateral(hi, lo) => stack = Some((signed(hi) + unit, signed(lo) + unit)),
        Tol::Limit(hi, lo) => {
            main.clear();
            stack = Some((format!("{}{}{unit}", g.symbol, num(g.value + hi, decimals)), format!("{}{}{unit}", g.symbol, num(g.value + lo, decimals))));
        }
        Tol::Min => main += " MIN",
        Tol::Max => main += " MAX",
    }
    if !d.prefix.is_empty() {
        main = format!("{} {main}", d.prefix);
    }
    if d.reference {
        main = format!("({main})");
    }
    let small = if d.tol == Tol::None || main.is_empty() { th } else { th * 0.75 };
    let w1 = text_width(&main, th);
    let w2 = stack.as_ref().map_or(0.0, |s| text_width(&s.0, small).max(text_width(&s.1, small)));
    let w3 = if d.suffix.is_empty() { 0.0 } else { text_width(&d.suffix, th) + 1.0 };
    let gap = if w1 > 0.0 && w2 > 0.0 { 1.0 } else { 0.0 };
    let w = w1 + gap + w2 + w3;
    let h = if stack.is_some() { small * 2.0 + 1.2 } else { th };
    let place = clear_of_arrows(p, g, place, v(w, h));
    let (lo, hi) = (place - v(w / 2.0, h / 2.0), place + v(w / 2.0, h / 2.0));
    let pad = DVec2::splat(0.8);
    p.clear(lo - pad, hi + pad);
    p.text(v(lo.x, place.y - th / 2.0), th, &main, 0.0);
    if let Some((up, down)) = &stack {
        p.text(v(lo.x + w1 + gap, place.y + 0.6), small, up, 0.0);
        p.text(v(lo.x + w1 + gap, place.y - 0.6 - small), small, down, 0.0);
    }
    if w3 > 0.0 {
        p.text(v(hi.x, place.y - th / 2.0), th, &d.suffix, 1.0);
    }
    if d.tol == Tol::Basic {
        p.rect(lo - pad, hi + pad, THIN);
    }
    if d.inspection {
        let r = h / 2.0 + 1.0;
        let (a, b) = (v(lo.x, place.y), v(hi.x, place.y));
        let half = std::f64::consts::PI;
        let mut pts: Vec<DVec2> = (0..=16).map(|i| b + DVec2::from_angle(-half / 2.0 + half * i as f64 / 16.0) * r).collect();
        pts.extend((0..=16).map(|i| a + DVec2::from_angle(half / 2.0 + half * i as f64 / 16.0) * r));
        pts.push(pts[0]);
        p.path(pts, THIN, Dash::Solid);
    }
    p.grab(lo - pad, hi + pad);
}

/// Value of a drawn dimension, for the PropertyManager.
pub fn measure(sheet: &Sheet, views: &Views, i: &Item) -> Option<(f64, &'static str, bool)> {
    let Kind::Dim(d) = &i.kind else { return None };
    let w = sheet.view(i.view?)?;
    let a = At { w, k: sheet.scale_of(w), p: &views.get(&w.id)?.p };
    dim(&a, d, i.pos).map(|g| (g.value, g.symbol, g.angle))
}

/// Where a dimension of the part is drawn.
fn model_dim(s: &Source, a: &At, key: DimKey, label: DVec2) -> Option<Measured> {
    let f = s.doc.get(key.feature)?;
    let frame = s.out.frames.get(&key.feature).copied();
    let mut g = Measured { value: s.doc.dims().into_iter().find(|d| d.key == key)?.value, angle: false, symbol: "", text: String::new(), flip: false, lines: vec![], arrows: vec![] };
    let n = a.w.normal();
    match &f.kind {
        FeatureKind::Sketch { sketch, .. } => {
            let frame = frame?;
            if frame.normal().dot(n).abs() < 0.9999 {
                return None;
            }
            let c = dim_constraint(sketch, key.index)?;
            let local = frame.to_local(a.w.space(label) + n * frame.origin.dot(n));
            let geo = crate::scene::dim_geometry(sketch, &c, local)?;
            let map = |q: DVec2| a.to(a.w.flat(frame.to_world(q)));
            g.lines = geo.lines.iter().map(|(x, y)| vec![map(*x), map(*y)]).collect();
            g.arrows = geo.arrows.iter().map(|(x, d)| (map(*x), a.w.flat(frame.x * d.x + frame.y * d.y).normalize_or(DVec2::X))).collect();
            let value = if matches!(c, mendy_document::sketch::Constraint::Angle { .. }) { fmt(c.display_value()?, s.d.decimals) } else { fmt_len(c.display_value()?, s.d.decimals) };
            // dim_geometry rounds its own way; only its symbols are wanted.
            g.text = if geo.text.starts_with('Ø') { format!("Ø{value}") } else if geo.text.starts_with('R') { format!("R{value}") } else if geo.text.ends_with('°') { format!("{value}°") } else { value };
        }
        FeatureKind::Extrude { sketch, cut, params } if key.index == 1 => {
            let frame = s.out.frames.get(sketch)?.offset(params.start_offset);
            if frame.normal().dot(n).abs() > 1e-4 {
                return None;
            }
            let dir = if *cut != params.reverse { -frame.normal() } else { frame.normal() };
            let (from, to) = match params.end {
                EndCondition::Blind => (0.0, params.depth),
                EndCondition::MidPlane => (-params.depth / 2.0, params.depth / 2.0),
                _ => return None,
            };
            let (lo, hi) = s.doc.sketch(*sketch)?.bounds()?;
            // The corner of the sketch nearest the text.
            let corner = [lo, hi, v(lo.x, hi.y), v(hi.x, lo.y)].into_iter().map(|c| frame.to_world(c)).min_by(|x, y| a.w.flat(*x).distance(label).total_cmp(&a.w.flat(*y).distance(label)))?;
            let (x, y) = (a.w.flat(corner + dir * from), a.w.flat(corner + dir * to));
            linear(a, &mut g, x, y, (y - x).normalize_or(DVec2::X), label);
            g.text = fmt_len(params.depth, s.d.decimals);
        }
        _ => {
            let (spot, text) = feature_dim(s, f, key.index, g.value)?;
            let q = a.w.flat(spot);
            g.lines.push(vec![a.to(q), a.to(label)]);
            g.arrows.push((a.to(q), (a.to(q) - a.to(label)).normalize_or(DVec2::X)));
            g.text = text;
        }
    }
    Some(g)
}

/// Where the dimension of a feature without a sketch points, and what it says.
fn feature_dim(s: &Source, f: &Feature, index: usize, value: f64) -> Option<(DVec3, String)> {
    let key = mendy_document::equation::DimKey { feature: f.id, index };
    let length = s.doc.dims().iter().any(|d| d.key == key && d.length);
    let t = if length { fmt_len(value, s.d.decimals) } else { fmt(value, s.d.decimals) };
    let edge_or_face = |edges: &[EdgeRef], faces: &[FaceRef]| edges.first().map(|e| e.mid).or_else(|| faces.first().map(|x| x.point));
    let middle = |id: FeatureId| {
        let (lo, hi) = s.doc.sketch(id)?.bounds()?;
        Some(s.out.frames.get(&id)?.to_world((lo + hi) / 2.0))
    };
    // Patterns point at what they repeat.
    let seed = |list: &[FeatureId]| list.iter().filter_map(|id| s.doc.get(*id)).find_map(|x| x.kind.sketch_input().and_then(middle));
    Some(match &f.kind {
        FeatureKind::Fillet { edges, faces, .. } => (edge_or_face(edges, faces)?, format!("R{t}")),
        FeatureKind::Chamfer { edges, faces, .. } => (edge_or_face(edges, faces)?, format!("{t} X 45°")),
        FeatureKind::Shell { faces, .. } => (faces.first()?.point, format!("{t} WALL")),
        FeatureKind::Revolve { sketch, .. } => {
            if (value - 360.0).abs() < 1e-9 {
                return None;
            }
            (middle(*sketch)?, format!("{t}°"))
        }
        FeatureKind::Hole { sketch, params } => {
            let text = match (index, params.kind) {
                (1, _) => format!("Ø{t}"),
                (2, _) if !params.through_all => format!("DEPTH {t}"),
                (3, HoleType::Counterbore) => format!("C'BORE Ø{t}"),
                (4, HoleType::Counterbore) => format!("C'BORE DEPTH {t}"),
                (5, HoleType::Countersink) => format!("CSK Ø{t}"),
                (6, HoleType::Countersink) => format!("CSK {t}°"),
                _ => return None,
            };
            let sk = s.doc.sketch(*sketch)?;
            let point = sk.live_entities().find_map(|(_, e)| if let mendy_document::sketch::EntityKind::Point { p } = e.kind { Some(sk.p(p)) } else { None });
            (point.and_then(|p| Some(s.out.frames.get(sketch)?.to_world(p))).or_else(|| middle(*sketch))?, text)
        }
        FeatureKind::LinearPattern { features, .. } => (seed(features)?, if index % 2 == 1 { format!("SPACING {t}") } else { format!("{t}X") }),
        FeatureKind::CircularPattern { features, .. } => (seed(features)?, if index == 1 { format!("{t}°") } else { format!("{t}X") }),
        _ => return None,
    })
}

fn dim_constraint(s: &Sketch, index: usize) -> Option<mendy_document::sketch::Constraint> {
    let (_, c) = mendy_document::equation::sketch_dims(s).into_iter().find(|x| x.0 == index)?;
    s.constraints.get(c).map(|c| c.kind.clone())
}

/// A dimension of the part to put in a view: where, and the dimensions of
/// the same size it stands for ("17X R3.5").
pub struct ModelItem {
    pub key: DimKey,
    pub at: DVec2,
    pub same: Vec<DimKey>,
}

/// Diameters, radii and aligned lengths (of slots) of one size in a sketch
/// are given once, with how many there are, as SolidWorks gives repeated
/// features; positions (horizontal and vertical lengths) each on their own.
fn repeat_key(c: &mendy_document::sketch::Constraint) -> Option<(u8, i64)> {
    use mendy_document::sketch::{Constraint as C, DistOrient};
    let q = |v: f64| (v * 1e6).round() as i64;
    match c {
        C::Diameter { value, .. } => Some((0, q(*value))),
        C::Radius { value, .. } => Some((1, q(*value))),
        C::Distance { value, orient: DistOrient::Aligned, .. } => Some((2, q(*value))),
        _ => None,
    }
}

/// The dimensions of the part that this view can show, and where.
pub fn model_items(s: &Source, sheet: &Sheet, w: &View) -> Vec<ModelItem> {
    let Some(shown) = s.views.get(&w.id) else { return vec![] };
    let a = At { w, k: sheet.scale_of(w), p: &shown.p };
    let mut out = vec![];
    let mut same: Vec<(DimKey, DimKey)> = vec![];
    // Which way each depth dimension went, for the lanes on each side.
    let mut lanes: Vec<DVec2> = vec![];
    let n = w.normal();
    for f in s.doc.features.iter().take(s.doc.active_len()).filter(|f| !f.suppressed) {
        match &f.kind {
            FeatureKind::Sketch { sketch, .. } => {
                let Some(frame) = s.out.frames.get(&f.id).filter(|fr| fr.normal().dot(n).abs() > 0.9999) else { continue };
                let mut first: Vec<((u8, i64), DimKey)> = vec![];
                for (index, c) in mendy_document::equation::sketch_dims(sketch) {
                    let key = DimKey { feature: f.id, index };
                    let rk = repeat_key(&sketch.constraints[c].kind);
                    if let Some((_, k0)) = rk.and_then(|r| first.iter().find(|x| x.0 == r)) {
                        same.push((*k0, key));
                        continue;
                    }
                    if let Some(r) = rk {
                        first.push((r, key));
                    }
                    let at = w.flat(frame.to_world(sketch.constraints[c].label));
                    out.push((key, at));
                }
            }
            FeatureKind::Extrude { sketch, cut, params } => {
                let Some((lo, _)) = s.doc.sketch(*sketch).and_then(|x| x.bounds()) else { continue };
                // Where the extrude starts, as model_dim measures it.
                let Some(fr) = s.out.frames.get(sketch).map(|f| f.offset(params.start_offset)) else { continue };
                // A cut as deep as the part is, or deeper, goes through: its
                // depth says nothing (a hole says THRU).
                if *cut {
                    let depth = s.doc.dims().into_iter().find(|d| d.key == DimKey { feature: f.id, index: 1 }).map(|d| d.value);
                    let across = s.out.bbox.map(|(lo, hi)| {
                        let z: Vec<f64> = (0..8).map(|i| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }).dot(fr.normal())).collect();
                        z.iter().copied().fold(f64::NEG_INFINITY, f64::max) - z.iter().copied().fold(f64::INFINITY, f64::min)
                    });
                    if let (Some(d), Some(t)) = (depth, across) {
                        if d >= t - 1e-6 {
                            continue;
                        }
                    }
                }
                let base = w.flat(fr.to_world(lo));
                // Beside the view, clear of its whole outline (not only of
                // its own sketch, which may lie inside it), one after another.
                let side = w.flat(fr.normal()).perp().normalize_or(DVec2::X);
                let (blo, bhi) = (shown.p.lo, shown.p.hi);
                let reach_of = |away: DVec2| [blo, bhi, v(blo.x, bhi.y), v(bhi.x, blo.y)].into_iter().map(|c| (c - base).dot(away)).fold(0.0f64, f64::max);
                // On the nearer side of the view (the other may have a view
                // beside it), unless that runs off the sheet's frame.
                let paper = sheet.paper.size();
                // Lanes taken already on that side of the view.
                let earlier = |away: DVec2| lanes.iter().filter(|d| d.dot(away) > 0.99).count();
                // How far inside the sheet's frame this lane of dimensions would stay.
                let margin = |away: DVec2| {
                    let p = w.to_sheet(base + away * (reach_of(away) + (20.0 + 9.0 * earlier(away) as f64) / a.k), a.k);
                    (p.x - 15.0).min(p.y - 15.0).min(paper.x - 15.0 - p.x).min(paper.y - 15.0 - p.y)
                };
                let near = if reach_of(side) < reach_of(-side) { side } else { -side };
                let away = if margin(near) >= 0.0 || margin(near) >= margin(-near) { near } else { -near };
                let reach = reach_of(away);
                let at = base + away * (reach + (12.0 + 9.0 * earlier(away) as f64) / a.k);
                let key = DimKey { feature: f.id, index: 1 };
                if model_dim(s, &a, key, at).is_some() {
                    out.push((key, at));
                    lanes.push(away);
                }
            }
            kind => {
                // Once, in a view along an axis; holes as they are drilled.
                let square = n.abs().max_element() > 0.9999;
                let facing = match kind {
                    FeatureKind::Hole { sketch, .. } => s.out.frames.get(sketch).is_some_and(|fr| fr.normal().dot(n).abs() > 0.9999),
                    _ => true,
                };
                if !square || !facing {
                    continue;
                }
                for (i, d) in s.doc.dims().into_iter().filter(|d| d.key.feature == f.id).enumerate() {
                    let Some((spot, _)) = feature_dim(s, f, d.key.index, d.value) else { continue };
                    let q = w.flat(spot);
                    let out_dir = (q - (shown.p.lo + shown.p.hi) / 2.0).normalize_or(DVec2::ONE);
                    out.push((d.key, q + (out_dir * 14.0 + v(0.0, 6.0 * i as f64)) / a.k));
                }
            }
        }
    }
    spread(&mut out, (shown.p.lo + shown.p.hi) / 2.0, a.k);
    out.into_iter().map(|(key, at)| ModelItem { key, at, same: same.iter().filter(|x| x.0 == key).map(|x| x.1).collect() }).collect()
}

/// Texts of dimensions put where another already is are moved on, away
/// from the middle of the view, until they stand clear (a value is up to
/// about 14 × 4.5 mm on the sheet).
fn spread(out: &mut [(DimKey, DVec2)], middle: DVec2, k: f64) {
    let (w, h) = (14.0 / k, 4.5 / k);
    for i in 1..out.len() {
        let mut p = out[i].1;
        let dir = (p - middle).normalize_or(DVec2::Y);
        for _ in 0..30 {
            if !out[..i].iter().any(|(_, q)| (q.x - p.x).abs() < w && (q.y - p.y).abs() < h) {
                break;
            }
            p += dir * (3.0 / k);
        }
        out[i].1 = p;
    }
}

// ---------------------------------------------------------------------
// Holes
// ---------------------------------------------------------------------

/// What a hole is, going by its faces: diameter, depth, through or not, and
/// how many like it there are in this view.
fn hole_text(s: &Source, a: &At, to: &Anchor) -> String {
    let Some((center, r, _)) = circle_of(a.w, a.p, to) else { return "?".into() };
    let n = a.w.normal();
    let same: Vec<DVec2> = circles(a).into_iter().filter(|c| (c.1 - r).abs() < 1e-4).map(|c| c.0).collect();
    let count = same.len().max(1);
    let mut t = if count > 1 { format!("{count}X ") } else { String::new() };
    t += &format!("Ø{}", fmt_len(2.0 * r, s.d.decimals));
    // Faces around the same axis, seen along it.
    let round: Vec<_> = s.out.faces.iter().filter(|f| f.axis.is_some_and(|(o, d)| d.normalize().dot(n).abs() > 0.999 && a.w.flat(o).distance(center) < 1e-3) && !f.planar).collect();
    let ends = |f: &mendy_kernel::FaceInfo| {
        let z: Vec<f64> = f.edges.iter().filter_map(|e| s.out.edges.get(*e)).flat_map(|e| e.points.iter().map(|q| q.dot(n))).collect();
        (z.iter().copied().fold(f64::INFINITY, f64::min), z.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    };
    let own = round.iter().find(|f| f.radius.is_some_and(|x| (x - r).abs() < 1e-4));
    if let (Some(f), Some((lo, hi))) = (own, s.out.bbox) {
        let (z0, z1) = ends(f);
        let span: Vec<f64> = (0..8).map(|i| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }).dot(n)).collect();
        let (b0, b1) = (span.iter().copied().fold(f64::INFINITY, f64::min), span.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        let all = round.iter().map(|f| ends(f)).fold((f64::INFINITY, f64::NEG_INFINITY), |x, y| (x.0.min(y.0), x.1.max(y.1)));
        if z0.is_finite() {
            // Through, if nothing of the part lies beyond the hole's end.
            let bottom = s.out.faces.iter().any(|f| f.planar && f.normal.dot(n) > 0.999 && a.w.flat(f.center).distance(center) < r && (f.center.dot(n) - all.0).abs() < 1e-3 && f.area <= std::f64::consts::PI * r * r * 1.01);
            if (all.0 - b0).abs() < 1e-3 && (all.1 - b1).abs() < 1e-3 || !bottom {
                t += " THRU";
            } else {
                t += &format!(" DEPTH {}", fmt_len(z1 - z0, s.d.decimals));
            }
        }
        // A wider hole around it: counterbore or countersink.
        for f in round.iter().filter(|f| f.radius.is_some_and(|x| x > r + 1e-4)) {
            let (c0, c1) = ends(f);
            if c0 >= z1 - 1e-3 && c0.is_finite() {
                t += &format!("\nC'BORE Ø{} DEPTH {}", fmt_len(f.radius.unwrap_or(0.0) * 2.0, s.d.decimals), fmt_len(c1 - c0, s.d.decimals));
            }
        }
    }
    t
}

/// Full circles that show as such; each place and size once.
fn circles(a: &At) -> Vec<(DVec2, f64)> {
    let mut out: Vec<(DVec2, f64)> = vec![];
    for c in a.p.curves.iter().filter_map(|c| c.circle).filter(|c| c.full && c.normal.dot(a.w.normal()).abs() > 0.999) {
        let q = a.w.flat(c.center);
        if !out.iter().any(|o| o.0.distance(q) < 1e-4 && (o.1 - c.radius).abs() < 1e-4) {
            out.push((q, c.radius));
        }
    }
    out
}

fn hole_table(s: &Source, sheet: &Sheet, i: &Item, origin: &Anchor, p: &mut Pen) {
    let Some(w) = i.view.and_then(|id| sheet.view(id)) else { return };
    let Some(shown) = s.views.get(&w.id) else { return };
    let a = At { w, k: sheet.scale_of(w), p: &shown.p };
    let o = point_of(w, &shown.p, origin).unwrap_or_default();
    let mut list = circles(&a);
    // Of concentric circles the smallest is the hole.
    let all = list.clone();
    list.retain(|c| !all.iter().any(|d| d.0.distance(c.0) < 1e-4 && d.1 < c.1 - 1e-4));
    list.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.x.total_cmp(&y.0.x)).then(x.0.y.total_cmp(&y.0.y)));
    let mut rows = vec![vec!["TAG".to_string(), "X LOC".into(), "Y LOC".into(), "SIZE".into()]];
    let (mut letter, mut n, mut last) = (0u8, 0, f64::NAN);
    let th = s.d.text;
    for (c, r) in &list {
        if (r - last).abs() < 1e-4 {
            n += 1;
        } else {
            letter += if last.is_nan() { 0 } else { 1 };
            n = 1;
            last = *r;
        }
        let tag = format!("{}{n}", char::from(b'A' + letter % 26));
        p.text(a.to(*c + DVec2::splat(r * 0.75)) + v(0.5, 0.5), th * 0.8, &tag, 0.0);
        rows.push(vec![tag, fmt_len(c.x - o.x, s.d.decimals), fmt_len(c.y - o.y, s.d.decimals), format!("Ø{}", fmt_len(2.0 * r, s.d.decimals))]);
    }
    let q = a.to(o);
    for (d, t) in [(DVec2::X, "X"), (DVec2::Y, "Y")] {
        p.line(q, q + d * 10.0);
        p.arrow(q + d * 10.0, d);
        p.text(q + d * 12.0 - v(0.0, th * 0.4), th * 0.8, t, 0.5);
    }
    table(p, i.pos, th * 0.85, &rows);
}

/// `at`: the upper left corner.
/// The rows of the Bill of Materials (an assembly) or of the bodies (a part).
pub fn body_rows(s: &Source) -> Vec<Vec<String>> {
    if !s.out.labels.is_empty() {
        let mut rows = vec![["ITEM NO.", "PART NUMBER", "DESCRIPTION", "MATERIAL", "QTY."].map(String::from).to_vec()];
        for (n, (b, count)) in bodies(s).into_iter().enumerate() {
            let Some(l) = s.out.labels.get(b) else { continue };
            let (number, description, material) = bom_row(s, l);
            rows.push(vec![(n + 1).to_string(), number, description, material, count.to_string()]);
        }
        return rows;
    }
    {
        let mut rows = vec![["ITEM", "NAME", "QTY", "MATERIAL", "MASS (g)"].map(String::from).to_vec()];
        let material = s.doc.material.clone().unwrap_or_default();
        let density = mendy_document::extra::MATERIALS.iter().find(|m| m.0 == material).map_or(0.0, |m| m.1) * 1e-6;
        for (n, (b, count)) in bodies(s).into_iter().enumerate() {
            if let Some(l) = s.out.labels.get(b) {
                let name = l.name.rsplit_once('<').map_or(l.name.as_str(), |x| x.0).to_string();
                // A subassembly has bodies of several materials.
                let own: Vec<(&Option<String>, f64)> = s.out.labels.iter().zip(&s.out.bodies).filter(|(x, _)| x.comp == l.comp).map(|(x, b)| (&x.material, b.volume)).collect();
                let density = |m: &Option<String>| mendy_document::extra::MATERIALS.iter().find(|x| m.as_deref() == Some(x.0)).map_or(0.0, |x| x.1) * 1e-6;
                let material = if own.iter().all(|o| *o.0 == l.material) { l.material.clone().unwrap_or_default() } else { String::new() };
                let grams: f64 = own.iter().map(|(m, v)| density(m) * v).sum();
                let mass = if grams > 0.0 { fmt(grams * count as f64, 2) } else { "-".into() };
                rows.push(vec![(n + 1).to_string(), name, count.to_string(), material, mass]);
                continue;
            }
            let name = s.doc.get(s.out.bodies[b].feature).map_or(String::new(), |f| f.name.clone());
            let mass = if density > 0.0 { fmt(s.out.bodies[b].volume * density * count as f64, 2) } else { "-".into() };
            rows.push(vec![(n + 1).to_string(), name, count.to_string(), material.clone(), mass]);
        }
        rows
    }
}

/// How large a table of these rows is, with text `h` high: width and height.
pub fn table_extent(rows: &[Vec<String>], h: f64) -> DVec2 {
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let wide: f64 = (0..n).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|t| text_width(t, h)).fold(h * 3.0, f64::max) + h * 1.4).sum();
    v(wide, h * 2.0 * rows.len() as f64)
}

fn table(p: &mut Pen, at: DVec2, h: f64, rows: &[Vec<String>]) {
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let wide: Vec<f64> = (0..n).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|t| text_width(t, h)).fold(h * 3.0, f64::max) + h * 1.4).collect();
    let (total, row) = (wide.iter().sum::<f64>(), h * 2.0);
    let hi = v(at.x + total, at.y);
    let lo = v(at.x, at.y - row * rows.len() as f64);
    p.clear(lo, hi);
    p.rect(lo, hi, THICK);
    let mut x = at.x;
    for (c, w) in wide.iter().enumerate() {
        for (r, cells) in rows.iter().enumerate() {
            let y = at.y - row * (r + 1) as f64;
            if let Some(t) = cells.get(c) {
                p.text(v(x + w / 2.0, y + h * 0.5), h, t, 0.5);
            }
        }
        x += w;
        p.line(v(x, lo.y), v(x, hi.y));
    }
    for r in 1..rows.len() {
        let y = at.y - row * r as f64;
        p.line(v(lo.x, y), v(hi.x, y));
    }
    p.grab(lo, hi);
}

// ---------------------------------------------------------------------
// Symbols
// ---------------------------------------------------------------------

fn gtol(p: &mut Pen, g: Gtol, c: DVec2, r: f64) {
    use std::f64::consts::PI;
    let slant = v(0.35, 1.0).normalize();
    match g {
        Gtol::Straightness => p.line(c - v(r, 0.0), c + v(r, 0.0)),
        Gtol::Flatness => p.path([v(-1.1, -0.6), v(0.6, -0.6), v(1.1, 0.6), v(-0.6, 0.6), v(-1.1, -0.6)].map(|q| c + q * r).to_vec(), THIN, Dash::Solid),
        Gtol::Circularity => p.circle(c, r * 0.8),
        Gtol::Cylindricity => {
            p.circle(c, r * 0.6);
            for m in [-1.0, 1.0] {
                let o = c + v(slant.y, -slant.x) * (m * r * 0.6);
                p.line(o - slant * r, o + slant * r);
            }
        }
        Gtol::LineProfile => p.arc(c - v(0.0, r * 0.4), r, 0.0, PI),
        Gtol::SurfaceProfile => {
            p.arc(c - v(0.0, r * 0.4), r, 0.0, PI);
            p.line(c - v(r, r * 0.4), c + v(r, -r * 0.4));
        }
        Gtol::Parallelism => {
            for m in [-1.0, 1.0] {
                let o = c + v(m * r * 0.4, 0.0);
                p.line(o - slant * r, o + slant * r);
            }
        }
        Gtol::Perpendicularity => {
            p.line(c + v(-r, -r * 0.8), c + v(r, -r * 0.8));
            p.line(c + v(0.0, -r * 0.8), c + v(0.0, r));
        }
        Gtol::Angularity => p.path(vec![c + v(r, r * 0.7), c + v(-r, -r * 0.7), c + v(r, -r * 0.7)], THIN, Dash::Solid),
        Gtol::Position => {
            p.circle(c, r * 0.7);
            p.line(c - v(r * 1.1, 0.0), c + v(r * 1.1, 0.0));
            p.line(c - v(0.0, r * 1.1), c + v(0.0, r * 1.1));
        }
        Gtol::Concentricity => {
            p.circle(c, r);
            p.circle(c, r * 0.5);
        }
        Gtol::Symmetry => {
            for (y, l) in [(0.5, 0.6), (0.0, 1.0), (-0.5, 0.6)] {
                p.line(c + v(-r * l, r * y), c + v(r * l, r * y));
            }
        }
        Gtol::CircularRunout | Gtol::TotalRunout => {
            let d = v(0.707, 0.707);
            let list: &[f64] = if g == Gtol::TotalRunout { &[-0.45, 0.45] } else { &[0.0] };
            for m in list {
                let o = c + v(m * r, 0.0);
                p.line(o - d * r, o + d * r * 0.5);
                p.solid(vec![o + d * r, o + d * r * 0.3 + d.perp() * r * 0.2, o + d * r * 0.3 - d.perp() * r * 0.2]);
            }
            if g == Gtol::TotalRunout {
                p.line(c + v(-0.45 * r, 0.0) - d * r, c + v(0.45 * r, 0.0) - d * r);
            }
        }
    }
}

/// Below (side -1) or above the reference line.
fn weld(p: &mut Pen, k: Weld, m: DVec2, side: f64, th: f64) {
    let h = th * 1.2;
    let q = |x: f64, y: f64| m + v(x * h, y * h * side);
    match k {
        Weld::Fillet => p.path(vec![q(-0.5, 0.0), q(-0.5, 1.0), q(0.5, 0.0)], THIN, Dash::Solid),
        Weld::Square => {
            p.line(q(-0.2, 0.0), q(-0.2, 1.0));
            p.line(q(0.2, 0.0), q(0.2, 1.0));
        }
        Weld::Vee => p.path(vec![q(-0.6, 1.0), q(0.0, 0.0), q(0.6, 1.0)], THIN, Dash::Solid),
        Weld::Bevel => {
            p.line(q(0.0, 0.0), q(0.0, 1.0));
            p.line(q(0.0, 0.0), q(0.7, 1.0));
        }
        Weld::U => p.path((0..=16).map(|i| { let a = std::f64::consts::PI * i as f64 / 16.0; q(-0.5 * a.cos(), 1.0 - 0.6 * a.sin()) }).chain([q(0.5, 1.0)]).collect(), THIN, Dash::Solid),
        Weld::J => {
            p.line(q(0.0, 0.0), q(0.0, 1.0));
            p.path((0..=10).map(|i| { let a = std::f64::consts::FRAC_PI_2 * i as f64 / 10.0; q(0.6 * a.sin(), 1.0 - 0.6 * a.cos()) }).collect(), THIN, Dash::Solid);
        }
        Weld::Plug => p.path(vec![q(-0.6, 0.0), q(-0.6, 0.6), q(0.6, 0.6), q(0.6, 0.0)], THIN, Dash::Solid),
        Weld::Spot => p.circle(q(0.0, 0.5), h * 0.45),
    }
}

#[cfg(test)]
mod spread_tests {
    use super::*;

    #[test]
    fn dimension_texts_do_not_lie_on_one_another() {
        let key = |index| DimKey { feature: mendy_document::FeatureId(1), index };
        let mut out = vec![(key(0), v(10.0, 10.0)), (key(1), v(11.0, 10.5)), (key(2), v(10.5, 9.8)), (key(3), v(-30.0, 0.0))];
        spread(&mut out, v(0.0, 0.0), 1.0);
        for i in 0..out.len() {
            for j in 0..i {
                let (p, q) = (out[i].1, out[j].1);
                assert!((p.x - q.x).abs() >= 14.0 || (p.y - q.y).abs() >= 4.5, "{p} {q}");
            }
        }
        // One that was clear stays where it was.
        assert_eq!(out[3].1, v(-30.0, 0.0));
    }
}
