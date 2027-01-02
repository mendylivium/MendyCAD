//! Lays a sheet out: views, annotations, border and tables, as lines and text.

use std::collections::HashMap;
use std::sync::Arc;

use mendy_document::drawing::*;
use mendy_document::equation::DimKey;
use crate::drawing::words;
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
/// The plan of a building, under what is drawn on it.
const PLAN: Rgb = [130, 134, 142];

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

#[derive(Clone, Copy)]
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
    /// The other models of the drawing, by their number.
    pub models: &'a HashMap<u32, super::models::Model>,
}

impl<'a> Source<'a> {
    /// A word of the program, in the language of the drawing.
    fn say(&self, word: &str) -> String {
        words::say(&self.d.language, word)
    }

    /// A text of the program with its numbers as that language writes them.
    pub fn num(&self, text: &str) -> String {
        words::number(&self.d.language, text)
    }

    /// What the view `w` shows: the drawing's own model, or another one.
    pub fn of(&self, w: &View) -> Source<'a> {
        match self.models.get(&w.model) {
            Some(m) if w.model != 0 => Source { doc: &m.doc, out: &m.out, asm: None, mass: m.mass, ..*self },
            _ => *self,
        }
    }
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

/// The notes of the title block, in the language of the drawing and with
/// the units of the part, whatever they are by now.
fn notes(s: &Source, text: &str) -> String {
    words::notes(&s.d.language, text, &crate::units::now().length.name().to_uppercase())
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
        // Pictures first: lines and texts are over them.
        Some(f) => [true, false].iter().for_each(|first| f.iter().filter(|i| matches!(i.kind, Kind::Picture { .. }) == *first).for_each(|i| item(s, sheet, i, out))),
        None => sheet.standard_format().into_iter().for_each(|(pos, kind)| item(s, sheet, &Item { part: None, id: u32::MAX, view: None, pos, kind }, out)),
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
    // As SolidWorks does: of the model in the first view of the sheet.
    let s = &sheet.views.first().map_or(*s, |w| s.of(w));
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
        "Notes" => notes(s, &t.notes),
        "Tolerances" => notes(s, &t.tolerances),
        "SW-Mass" => if s.mass > 0.0 { s.num(&crate::units::now().mass(s.mass)) } else { String::new() },
        "SW-Sheet Scale" => s.num(&scale_text(sheet.ratio())),
        "SW-Sheet Format Size" => sheet.paper.label().split(' ').next().unwrap_or("").into(),
        "SW-Sheet Name" => sheet.name.clone(),
        "SW-Current Sheet" => (s.d.active + 1).to_string(),
        "SW-Total Sheets" => s.d.sheets.len().to_string(),
        "SW-File Name" => s.d.name.clone(),
        "SW-Model Name" => s.doc.name.clone(),
        "SW-Projection" => s.say(if sheet.third_angle { "THIRD ANGLE" } else { "FIRST ANGLE" }),
        "SW-Units" => s.say(&crate::units::now().length.name().to_uppercase()),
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

/// The same of a filled triangle.
fn filled(t: &[DVec2], w: &View) -> Vec<Vec<DVec2>> {
    let mut list = vec![match window(w) {
        Some(r) => plot::fill_in_circle(t, r.center, r.radius),
        None => t.to_vec(),
    }];
    for b in &w.breaks {
        list = list.iter().flat_map(|l| [plot::fill_in_half(l, b.upright, b.from, true), plot::fill_in_half(l, b.upright, b.to, false)]).collect();
    }
    list.retain(|l| !l.is_empty());
    list
}

fn view(s: &Source, sheet: &Sheet, w: &View, shown: &Shown, out: &mut Laid) {
    let s = &s.of(w);
    let k = sheet.scale_of(w);
    let to = |q: DVec2| w.to_sheet(q, k);
    let mut p = Pen { out, owner: Owner::View(w.id), color: BLACK };
    let shaded = matches!(w.style, Display::Shaded | Display::ShadedEdges);
    if shaded {
        for (t, bright) in &shown.p.tris {
            let base = s.doc.color.map(|c| (c * (0.35 + 0.65 * bright) * 255.0).clamp(0.0, 255.0) as u8);
            for l in filled(t, w) {
                p.out.prims.push((p.owner, Prim::Fill { polys: vec![l.into_iter().map(to).collect()], color: base }));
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
    // The plan under an assembly, lighter than what stands on it.
    let mut under = f64::INFINITY;
    if let (true, Some(a)) = (w.plan && w.model == 0, s.asm) {
        p.color = PLAN;
        for (_, pose, lines) in mendy_document::plan::of(a) {
            for l in lines.iter() {
                let (flat, dashed): (Vec<DVec2>, bool) = (l.pts.iter().map(|q| w.flat(pose.point(*q))).collect(), l.dashed);
                for l in clipped(&flat, w) {
                    let l: Vec<DVec2> = l.into_iter().map(to).collect();
                    under = l.iter().fold(under, |u, q| u.min(q.y));
                    p.path(l, 0.13, if dashed { Dash::Hidden } else { Dash::Solid });
                }
            }
        }
        p.color = BLACK;
    }
    if w.model == 0 {
        for l in super::groups::labels(s, sheet, w, s.d.text * 0.8) {
            let h = s.d.text * 0.8;
            if let Some((a, b)) = l.leader {
                p.line(a, b);
            }
            if let Some((a, b)) = l.arrow {
                let d = (b - a).normalize_or(DVec2::X);
                p.line(a, b);
                p.solid(vec![b + d * 1.2, b - d * 1.2 + d.perp() * 0.5, b - d * 1.2 - d.perp() * 0.5]);
            }
            if !l.text.is_empty() {
                let d = DVec2::from_angle(l.angle);
                p.out.prims.push((p.owner, Prim::Text { at: l.at - d.perp() * h / 2.0, height: h, text: l.text, angle: l.angle, align: 0.5, color: BLACK }));
            }
        }
    }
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
        ViewKind::Section { label, .. } => Some(format!("{} {label}-{label}", s.say("SECTION"))),
        ViewKind::Detail { label, .. } => Some(format!("{} {label}", s.say("DETAIL"))),
        _ => None,
    };
    // Below the plan too, which is mostly the larger one.
    let mut y = a.y.min(under) - th - 1.5;
    if let Some(t) = title {
        p.text(v((a.x + b.x) / 2.0, y), th, &t, 0.5);
        y -= th * 1.6;
    }
    if (k - sheet.ratio()).abs() > 1e-9 {
        p.text(v((a.x + b.x) / 2.0, y), th * 0.8, &format!("{} {}", s.say("SCALE"), s.num(&scale_text(k))), 0.5);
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
    let s = &w.map_or(*s, |w| s.of(w));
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
                Some(g) => draw_dim(s, &mut p, a, &g, d, d.decimals.unwrap_or(s.d.decimals), th, place),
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
                    d.text = s.num(&g.text);
                    if *times > 1 {
                        d.prefix = format!("{times}X");
                    }
                    draw_dim(s, &mut p, a, &g, &d, s.d.decimals, th, place);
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
            // The program's own words; a note of the sheet stays as typed.
            let own = i.id == u32::MAX || sheet.format.iter().flatten().any(|f| f.id == i.id);
            let text = if own { words::label(&s.d.language, text) } else { text.clone() };
            let (lo, hi) = paragraph(&mut p, place, h, &expand(&text, &get), *look);
            p.grab(lo, hi);
            if let Some(q) = to.as_ref().and_then(aim) {
                leader(&mut p, lo, hi, h, q);
            }
        }
        Kind::Balloon { text, to, of } => {
            // It goes with the part it stands for, and when that is gone.
            let (text, end) = match (of, w) {
                (Some(of), Some(w)) => match marked(s, w, of) {
                    Some((n, q)) => (if *text == of.item.to_string() { n.to_string() } else { text.clone() }, at.as_ref().map(|t| t.to(q))),
                    None => return,
                },
                _ => (text.clone(), aim(to)),
            };
            let text = &text;
            let r = (th * 1.4).max(text_width(text, th) / 2.0 + 1.2);
            p.circle(place, r);
            p.text(place - v(0.0, th / 2.0), th, text, 0.5);
            p.grab(place - DVec2::splat(r), place + DVec2::splat(r));
            if let Some(q) = end {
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
        Kind::CutList | Kind::GroupTable { .. } | Kind::Table { .. } | Kind::BodyTable | Kind::RevisionTable => pieces(s, sheet, i).iter().for_each(|t| table(&mut p, t)),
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
        Kind::Picture { image, size } => {
            let found = s.d.pictures.iter().find(|p| p.id == *image).and_then(|p| super::pictures::read(&p.data));
            match found {
                Some(art) => p.out.prims.push((p.owner, Prim::Picture { at: place, size: *size, art })),
                None => p.rect(place, place + *size, THIN),
            }
            p.grab(place, place + *size);
        }
        Kind::Projection => {
            // A cone from its side and from its end.
            let c = place;
            let (cone, end) = if sheet.third_angle { (c + v(11.0, 0.0), c) } else { (c, c + v(11.0, 0.0)) };
            p.circle(end, 3.0);
            p.circle(end, 1.5);
            // Its small end is at the left in both; only its place changes.
            let (a, b) = (1.5, 3.0);
            p.path(vec![cone + v(-3.5, -a), cone + v(3.5, -b), cone + v(3.5, b), cone + v(-3.5, a), cone + v(-3.5, -a)], THIN, Dash::Solid);
            p.path(vec![c + v(-4.5, 0.0), c + v(16.0, 0.0)], 0.1, Dash::Center);
            p.grab(c - v(4.5, 3.5), c + v(16.0, 3.5));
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
        return (s.num(&number), h.kind.label().to_string(), slot.doc.material.clone().unwrap_or_else(material));
    }
    if let Some(sub) = &slot.sub {
        let own = |n: &str| slot.props.iter().find(|p| p.name.trim().eq_ignore_ascii_case(n)).map(|p| p.value.clone());
        return (own("PartNo").unwrap_or_else(|| sub.name.clone()), own("Description").unwrap_or_default(), String::new());
    }
    let d = &slot.doc;
    // What a plugin made has a name that tells what it is, and a number only
    // if its maker's is known.
    if s.asm.and_then(|a| a.comp(l.comp)).is_some_and(|c| c.tag.is_some() && slot.path.is_none()) {
        let (number, told) = (slot.prop("PartNo").unwrap_or_default(), slot.prop("Description").unwrap_or_default());
        return (number, if told.is_empty() { s.num(&d.name) } else { told }, d.material.clone().unwrap_or_else(material));
    }
    (slot.prop("PartNo").unwrap_or_else(|| d.name.clone()), slot.prop("Description").unwrap_or_default(), d.material.clone().unwrap_or_else(material))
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

/// The item number of a part in the Bill of Materials, by a body of it.
fn number_of(s: &Source, body: usize) -> Option<usize> {
    if let Some(l) = s.out.labels.get(body) {
        let mut seen = std::collections::HashSet::new();
        s.out.labels.iter().take_while(|x| x.part != l.part).for_each(|x| { seen.insert(x.part); });
        return Some(seen.len() + 1);
    }
    let v = s.out.bodies.get(body)?.volume;
    bodies(s).iter().position(|o| (s.out.bodies[o.0].volume - v).abs() < 1e-6 * v.abs().max(1e-9)).map(|n| n + 1)
}

/// What a balloon for this body stands for.
pub fn mark(s: &Source, body: usize, item: usize) -> Marked {
    let b = &s.out.bodies[body];
    let (id, part) = s.out.labels.get(body).map_or((b.feature.0, 0), |l| (l.comp, l.part));
    Marked { id, part, at: b.center, item: item as u32 }
}

/// The number now of what a balloon stands for, and where that is in its
/// view. None: it is gone.
pub fn marked(s: &Source, w: &View, m: &Marked) -> Option<(usize, DVec2)> {
    let all = || s.out.bodies.iter().enumerate().filter(|(_, b)| !b.surface);
    let own = |i: usize| s.out.labels.get(i).map_or(s.out.bodies[i].feature.0 == m.id, |l| l.comp == m.id && l.part == m.part);
    let near = |a: f64, b: f64| a.total_cmp(&b);
    let mut found = all().filter(|(i, _)| own(*i)).min_by(|a, b| near(a.1.center.distance(m.at), b.1.center.distance(m.at))).map(|x| x.0);
    if found.is_none() && !s.out.labels.is_empty() {
        // Another one of the same part, in the group the view shows.
        found = bodies_in(s, w.only.as_deref()).iter().map(|x| x.1).find(|b| s.out.labels[*b].part == m.part);
        // The component is there with another part: that is what it shows.
        found = found.or_else(|| all().map(|x| x.0).find(|i| s.out.labels[*i].comp == m.id));
    }
    let b = found?;
    let middle = s.out.bbox.map_or(DVec3::ZERO, |(a, b)| (a + b) / 2.0);
    let c = s.out.bodies[b].center;
    Some((number_of(s, b)?, w.flat(c + (c - middle) * w.explode)))
}

/// The parts one group of the assembly has: the number of each in the Bill
/// of Materials of the whole, a body of it in the group, and how many.
pub fn bodies_in(s: &Source, only: Option<&str>) -> Vec<(usize, usize, usize)> {
    let all = bodies(s);
    let (Some(name), Some(asm)) = (only, s.asm) else { return all.into_iter().enumerate().map(|(n, (b, c))| (n + 1, b, c)).collect() };
    let inside = super::groups::members(asm, s.out, name);
    let mut out = vec![];
    for (n, (b, _)) in all.into_iter().enumerate() {
        let part = s.out.labels[b].part;
        let mut comps: Vec<u32> = vec![];
        let mut first = None;
        for (i, l) in s.out.labels.iter().enumerate().filter(|(i, l)| inside[*i] && l.part == part) {
            first.get_or_insert(i);
            if !comps.contains(&l.comp) {
                comps.push(l.comp);
            }
        }
        if let Some(i) = first {
            out.push((n + 1, i, comps.len()));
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

#[allow(clippy::too_many_arguments)]
fn draw_dim(s: &Source, p: &mut Pen, a: &At, g: &Measured, d: &Dim, decimals: u32, th: f64, place: DVec2) {
    for l in &g.lines {
        p.path(l.clone(), THIN, Dash::Solid);
    }
    for (tip, dir) in &g.arrows {
        p.arrow(*tip, *dir);
    }
    let _ = a;
    let num = |x: f64, d: u32| s.num(&if g.angle { fmt(x, d) } else { fmt_len(x, d) });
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
            let (spot, text) = feature_dim(s.doc, s.out, f, key.index, g.value, &number(s, key, g.value))?;
            let mut q = a.w.flat(spot);
            // A fillet on an edge seen end on: to its round, not to the
            // corner it took away.
            if let FeatureKind::Fillet { edges, .. } = &f.kind {
                if edges.first().is_some_and(|e| (e.b - e.a).length() > 1e-6 && (e.b - e.a).normalize().dot(n).abs() > 0.9999) {
                    if let Some(on) = fillet_arc(a.p, a.w, q, g.value) {
                        q = on;
                    }
                }
            }
            g.lines.push(vec![a.to(q), a.to(label)]);
            g.arrows.push((a.to(q), (a.to(q) - a.to(label)).normalize_or(DVec2::X)));
            g.text = text;
        }
    }
    Some(g)
}

/// The value of a dimension as the drawing writes it.
fn number(s: &Source, key: DimKey, value: f64) -> String {
    let length = s.doc.dims().iter().any(|d| d.key == key && d.length);
    if length { fmt_len(value, s.d.decimals) } else { fmt(value, s.d.decimals) }
}

/// Where the dimension of a feature without a sketch points, and what it says.
///
/// `t`: its value as a text.
pub fn feature_dim(doc: &Document, out: &BuildOutput, f: &Feature, index: usize, value: f64, t: &str) -> Option<(DVec3, String)> {
    let edge_or_face = |edges: &[EdgeRef], faces: &[FaceRef]| edges.first().map(|e| e.mid).or_else(|| faces.first().map(|x| x.point));
    let middle = |id: FeatureId| {
        let (lo, hi) = doc.sketch(id)?.bounds()?;
        Some(out.frames.get(&id)?.to_world((lo + hi) / 2.0))
    };
    // Patterns point at what they repeat.
    let seed = |list: &[FeatureId]| list.iter().filter_map(|id| doc.get(*id)).find_map(|x| x.kind.sketch_input().and_then(middle));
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
            let sk = doc.sketch(*sketch)?;
            let point = sk.live_entities().find_map(|(_, e)| if let mendy_document::sketch::EntityKind::Point { p } = e.kind { Some(sk.p(p)) } else { None });
            (point.and_then(|p| Some(out.frames.get(sketch)?.to_world(p))).or_else(|| middle(*sketch))?, text)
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
    /// A hole, given as one callout on its edge rather than dimension by
    /// dimension, as the Hole Wizard's holes are; `same` holds its other
    /// dimensions.
    pub hole: Option<Anchor>,
}

/// Does a visible line of the view pass within `tol` of `q`?
fn seen_near(p: &Projection, q: DVec2, tol: f64) -> bool {
    p.pieces.iter().filter(|x| !x.hidden).any(|x| piece_near(&x.pts, q, tol))
}

fn piece_near(pts: &[DVec2], q: DVec2, tol: f64) -> bool {
    pts.windows(2).any(|s| {
        let ab = s[1] - s[0];
        let t = if ab.length_squared() < 1e-18 { 0.0 } else { ((q - s[0]).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
        q.distance(s[0] + ab * t) < tol
    })
}

/// Does a visible line of the view pass within `tol` of `q`, at a depth
/// (along the view's normal) between `depth`'s ends? A line that only
/// happens to lie over `q`, in front of it or behind it (a boss on top over
/// one underneath, a front edge over a back one), is not it.
fn seen_at(p: &Projection, w: &View, q: DVec2, tol: f64, depth: (f64, f64)) -> bool {
    let n = w.normal();
    let slack = (p.extent * 1e-3).max(0.5);
    p.pieces.iter().filter(|x| !x.hidden && piece_near(&x.pts, q, tol)).any(|x| {
        let Some(c) = p.curves.get(x.curve) else { return true };
        // The point of its curve that shows at q, and how deep it lies.
        let Some(at) = c.pts.iter().min_by(|a, b| w.flat(**a).distance(q).total_cmp(&w.flat(**b).distance(q))) else { return true };
        let d = at.dot(n);
        d >= depth.0 - slack && d <= depth.1 + slack
    })
}

/// How deep (along `n`) a sketch's feature reaches: from its plane to the
/// ends of the extrudes made of it. None when something else uses it or an
/// end is not a length (any depth may then show it).
fn sketch_depth(s: &Source, id: FeatureId, frame: &mendy_document::Frame, n: DVec3) -> Option<(f64, f64)> {
    let d0 = frame.origin.dot(n);
    let (mut lo, mut hi) = (d0, d0);
    for g in s.doc.features.iter().take(s.doc.active_len()).filter(|g| !g.suppressed && g.kind.inputs().contains(&id)) {
        let FeatureKind::Extrude { cut, params, .. } = &g.kind else { return None };
        if params.dir2.is_some() {
            return None;
        }
        let fr = frame.offset(params.start_offset);
        let dir = if *cut != params.reverse { -fr.normal() } else { fr.normal() };
        let (a, b) = match params.end {
            EndCondition::Blind => (0.0, params.depth),
            EndCondition::MidPlane => (-params.depth / 2.0, params.depth / 2.0),
            _ => return None,
        };
        for t in [a, b] {
            let d = (fr.origin + dir * t).dot(n);
            (lo, hi) = (lo.min(d), hi.max(d));
        }
    }
    Some((lo, hi))
}

/// A fillet of radius `r` on an edge seen end on at `q` (where its sharp
/// corner was): the point of its round that the view shows, if it shows one.
fn fillet_arc(p: &Projection, w: &View, q: DVec2, r: f64) -> Option<DVec2> {
    let tol = (p.extent * 2e-3).max(0.05);
    p.curves
        .iter()
        .enumerate()
        .filter(|(i, c)| c.circle.is_some_and(|o| (o.radius - r).abs() < 1e-3) && p.pieces.iter().any(|x| x.curve == *i && !x.hidden))
        .filter_map(|(_, c)| {
            let o = c.circle?;
            let center = w.flat(o.center);
            // Its centre is about r·√2 in from a square corner.
            (center.distance(q) < r * 1.5 + tol && center.distance(q) > 1e-9).then(|| center + (q - center).normalize() * r)
        })
        .min_by(|a, b| a.distance(q).total_cmp(&b.distance(q)))
}

/// Does the view show the sketch's outline? A sketch whose geometry lies
/// behind the part, or was cut away in a section, gives its dimensions to
/// another view (a lug's sketch to the side view, not to a section that
/// does not show the lug).
fn sketch_seen(p: &Projection, w: &View, frame: &mendy_document::Frame, sk: &Sketch, depth: Option<(f64, f64)>) -> bool {
    use mendy_document::sketch::EntityKind as E;
    let tol = (p.extent * 2e-3).max(0.05);
    let (mut all, mut seen) = (0, 0);
    for (e, ent) in sk.live_entities().filter(|(_, x)| !x.construction) {
        let pts: Vec<DVec2> = match &ent.kind {
            E::Line { a, b } => vec![(sk.p(*a) + sk.p(*b)) / 2.0],
            E::Circle { .. } | E::Arc { .. } => {
                let (Some(c), Some(r)) = (sk.center(e).map(|c| sk.p(c)), sk.radius(e)) else { continue };
                let (from, to) = match &ent.kind {
                    E::Arc { start, end, .. } => {
                        let a0 = (sk.p(*start) - c).to_angle();
                        let mut a1 = (sk.p(*end) - c).to_angle();
                        if a1 <= a0 {
                            a1 += std::f64::consts::TAU;
                        }
                        (a0, a1)
                    }
                    _ => (0.0, std::f64::consts::TAU),
                };
                (1..4).map(|i| c + DVec2::from_angle(from + (to - from) * i as f64 / 4.0) * r).collect()
            }
            E::Spline { .. } | E::Ellipse { .. } => vec![],
            E::Point { .. } => vec![],
        };
        for q in pts {
            all += 1;
            let q = w.flat(frame.to_world(q));
            let shows = match depth {
                Some(d) => seen_at(p, w, q, tol, d),
                None => seen_near(p, q, tol),
            };
            if shows {
                seen += 1;
            }
        }
    }
    all == 0 || 2 * seen >= all
}

/// Where a callout of the hole at `q` goes: out from the middle of the
/// view, past its outline.
fn beyond(p: &Projection, q: DVec2, k: f64) -> DVec2 {
    let middle = (p.lo + p.hi) / 2.0;
    let mut dir = q - middle;
    if dir.length() < 1e-6 * p.extent.max(1.0) {
        dir = DVec2::new(1.0, 1.0);
    }
    let dir = dir.normalize();
    // From q along dir to the box around the view.
    let reach = |lo: f64, hi: f64, x: f64, d: f64| if d > 1e-9 { (hi - x) / d } else if d < -1e-9 { (lo - x) / d } else { f64::INFINITY };
    let t = reach(p.lo.x, p.hi.x, q.x, dir.x).min(reach(p.lo.y, p.hi.y, q.y, dir.y)).max(0.0);
    q + dir * (t + 8.0 / k)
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
/// With `holes`, only the Hole Wizard holes' callouts (put after all the
/// dimensions, which they keep clear of); without, all else.
pub fn model_items(s: &Source, sheet: &Sheet, w: &View, holes_only: bool, used: &[DimKey]) -> Vec<ModelItem> {
    let all = *s;
    let s = &s.of(w);
    let Some(shown) = s.views.get(&w.id) else { return vec![] };
    let a = At { w, k: sheet.scale_of(w), p: &shown.p };
    let mut out = vec![];
    let mut same: Vec<(DimKey, DimKey)> = vec![];
    // Which way each depth dimension went, for the lanes on each side.
    let mut lanes: Vec<DVec2> = vec![];
    // The stretches along an axis that depths were given for.
    let mut spans: Vec<(DVec3, f64, f64)> = vec![];
    // Holes given as callouts: their first dimension, edge, and the others.
    let mut holes: Vec<(DimKey, Anchor, Vec<DimKey>)> = vec![];
    // The circles called out, and the room their callouts take on the sheet.
    let mut called: Vec<(DVec2, f64)> = vec![];
    let mut boxes: Vec<(DVec2, DVec2)> = vec![];
    // What callouts keep clear of: every view on the sheet (this one too),
    // the title block, and the annotations there already.
    let paper = sheet.paper.size();
    let edge0 = sheet.margin() + 2.0;
    let mut obstacles: Vec<(DVec2, DVec2)> = vec![];
    // The other views alone, which rows of dimensions keep out of.
    let mut others: Vec<(DVec2, DVec2)> = vec![];
    for x in &sheet.views {
        let Some(sh) = s.views.get(&x.id) else { continue };
        let k = sheet.scale_of(x);
        let (p, q) = (x.to_sheet(sh.p.lo, k), x.to_sheet(sh.p.hi, k));
        // With the room under it for its name and scale.
        obstacles.push((p.min(q) - v(2.0, 12.0), p.max(q) + DVec2::splat(2.0)));
        if x.id != w.id {
            others.push((p.min(q) - v(2.0, 12.0), p.max(q) + DVec2::splat(2.0)));
        }
    }
    obstacles.push((v(paper.x - sheet.margin() - 185.0, 0.0), v(paper.x, sheet.margin() + 65.0)));
    others.push((v(paper.x - sheet.margin() - 185.0, 0.0), v(paper.x, sheet.margin() + 65.0)));
    for i in &sheet.items {
        // Notes on the sheet itself, by the room their lines take.
        if let (None, Kind::Note { text, size, .. }) = (i.view, &i.kind) {
            let th = if *size > 0.0 { *size } else { s.d.text };
            let wide = text.lines().map(|l| text_width(l, th)).fold(2.0, f64::max);
            let lines = text.lines().count().max(1) as f64;
            obstacles.push((v(i.pos.x - 1.0, i.pos.y - th * 0.5 - th * 1.6 * (lines - 1.0) - 1.0), v(i.pos.x + wide + 1.0, i.pos.y + th * 0.5 + 1.0)));
            continue;
        }
        let Some(x) = i.view.and_then(|id| sheet.view(id)) else { continue };
        let k = sheet.scale_of(x);
        let p = x.to_sheet(i.pos, k);
        // Of the model that view shows.
        let s = &all.of(x);
        // A callout by the room its text takes.
        let words = match (&i.kind, s.views.get(&x.id)) {
            (Kind::Callout { to, text }, Some(sh)) => Some(if text.is_empty() { hole_text(s, &At { w: x, k, p: &sh.p }, to) } else { text.clone() }),
            _ => None,
        };
        // A dimension by its lines too.
        if let (Kind::ModelDim { key, .. }, Some(sh)) = (&i.kind, s.views.get(&x.id)) {
            if let Some(g) = model_dim(s, &At { w: x, k, p: &sh.p }, *key, i.pos) {
                for l in &g.lines {
                    let (lo, hi) = l.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(*q), b.max(*q)));
                    if lo.x.is_finite() {
                        obstacles.push((lo - DVec2::splat(1.0), hi + DVec2::splat(1.0)));
                    }
                }
                // A short one has its value out past an arrow.
                for (tip, _) in &g.arrows {
                    obstacles.push((*tip - v(12.0, 3.0), *tip + v(12.0, 3.0)));
                }
            }
        }
        match words {
            Some(t) => {
                let th = s.d.text;
                let wide = t.lines().map(|l| text_width(l, th)).fold(2.0, f64::max);
                let lines = t.lines().count().max(1) as f64;
                obstacles.push((v(p.x - 1.0, p.y - th * 0.5 - th * 1.6 * (lines - 1.0) - 1.0), v(p.x + wide + 1.0, p.y + th * 0.5 + 1.0)));
            }
            None => obstacles.push((p - v(7.0, 2.5), p + v(7.0, 2.5))),
        }
    }
    let n = w.normal();
    for f in s.doc.features.iter().take(s.doc.active_len()).filter(|f| !f.suppressed) {
        if holes_only != matches!(f.kind, FeatureKind::Hole { .. }) {
            continue;
        }
        match &f.kind {
            FeatureKind::Sketch { sketch, .. } => {
                let Some(frame) = s.out.frames.get(&f.id).filter(|fr| fr.normal().dot(n).abs() > 0.9999) else { continue };
                if !sketch_seen(&shown.p, w, frame, sketch, sketch_depth(s, f.id, frame, n)) {
                    continue;
                }
                let mut first: Vec<((u8, i64), DimKey)> = vec![];
                for (index, c) in mendy_document::equation::sketch_dims(sketch) {
                    let key = DimKey { feature: f.id, index };
                    if used.contains(&key) {
                        continue;
                    }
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
                // An extrude over the same stretch as one given already (a
                // block and a boss from one face to another) says nothing new.
                let axis = fr.normal();
                let z0 = fr.origin.dot(axis);
                let sign = if *cut != params.reverse { -1.0 } else { 1.0 };
                let (from, to) = match params.end {
                    EndCondition::MidPlane => (z0 - params.depth / 2.0, z0 + params.depth / 2.0),
                    _ => (z0, z0 + sign * params.depth),
                };
                // The same stretch whichever way the axis points.
                let flip = if axis.max_element() >= -axis.min_element() { 1.0 } else { -1.0 };
                let stretch = (axis * flip, (from * flip).min(to * flip), (from * flip).max(to * flip));
                if spans.iter().any(|(ax, a, b): &(DVec3, f64, f64)| ax.distance(stretch.0) < 1e-9 && (a - stretch.1).abs() < 1e-6 && (b - stretch.2).abs() < 1e-6) {
                    continue;
                }
                spans.push(stretch);
                // Given in another view already: its stretch still counts.
                if used.contains(&DimKey { feature: f.id, index: 1 }) {
                    continue;
                }
                let base = w.flat(fr.to_world(lo));
                // Both ends of the dimension, along the axis.
                let ends = [w.flat(fr.to_world(lo) + axis * (from - z0)), w.flat(fr.to_world(lo) + axis * (to - z0))];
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
                // Negative when it runs off the frame or into another view
                // (from the view's outline out to the lane, and the text).
                let margin = |away: DVec2| {
                    let p = w.to_sheet(base + away * (reach_of(away) + (20.0 + 9.0 * earlier(away) as f64) / a.k), a.k);
                    // Where the lane goes, as it is placed below.
                    let lane = reach_of(away) + (12.0 + 9.0 * earlier(away) as f64) / a.k;
                    // From the view's outline out to the lane, along the
                    // whole length it measures.
                    let pts: Vec<DVec2> = ends.iter().flat_map(|e| [w.to_sheet(*e + away * lane, a.k), w.to_sheet(*e + away * reach_of(away), a.k)]).collect();
                    let (lo, hi) = pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), q| (l.min(*q), h.max(*q)));
                    let (lo, hi) = (lo - v(7.0, 3.0), hi + v(7.0, 3.0));
                    if others.iter().any(|(l, h)| lo.x < h.x && l.x < hi.x && lo.y < h.y && l.y < hi.y) {
                        return -1.0;
                    }
                    (p.x - 15.0).min(p.y - 15.0).min(paper.x - 15.0 - p.x).min(paper.y - 15.0 - p.y)
                };
                let near = if reach_of(side) < reach_of(-side) { side } else { -side };
                // Both sides of the view, the emptier first, so that a row
                // of depths does not run on into what lies beyond it.
                let away = match (margin(near) >= 0.0, margin(-near) >= 0.0) {
                    (true, true) => if earlier(-near) < earlier(near) { -near } else { near },
                    (true, false) => near,
                    (false, true) => -near,
                    // No room on either side: another view gives it.
                    (false, false) => continue,
                };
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
                let keys: Vec<DimKey> = s.doc.dims().into_iter().filter(|d| d.key.feature == f.id).map(|d| d.key).collect();
                if let FeatureKind::Hole { sketch, params } = kind {
                    // One callout, on the first of its holes the view shows.
                    let (Some(sk), Some(fr), Some(first)) = (s.doc.sketch(*sketch), s.out.frames.get(sketch), keys.first()) else { continue };
                    if used.contains(first) {
                        continue;
                    }
                    let r = params.diameter / 2.0;
                    let edge = sk.live_entities().filter_map(|(_, e)| if let mendy_document::sketch::EntityKind::Point { p } = e.kind { Some(w.flat(fr.to_world(sk.p(p)))) } else { None }).find_map(|c| {
                        shown.p.curves.iter().enumerate().find(|(i, x)| {
                            x.circle.is_some_and(|o| o.full && (o.radius - r).abs() < 1e-3 && w.flat(o.center).distance(c) < 1e-3) && shown.p.pieces.iter().any(|pc| pc.curve == *i && !pc.hidden)
                        })
                    });
                    let Some((_, curve)) = edge else { continue };
                    let center = w.flat(curve.circle.map(|o| o.center).unwrap_or_default());
                    // A circle another hole's callout gives already (two
                    // holes in line, one behind the other).
                    if called.iter().any(|(c, rr)| c.distance(center) < 1e-3 && (rr - r).abs() < 1e-3) {
                        continue;
                    }
                    called.push((center, r));
                    let anchor = Anchor::Edge(curve.edge_ref());
                    // Called out already, by an earlier Insert Model Items.
                    if sheet.items.iter().any(|i| i.view == Some(w.id) && matches!(&i.kind, Kind::Callout { to: Anchor::Edge(e), .. } if e.mid.distance(curve.edge_ref().mid) < 1e-6)) {
                        continue;
                    }
                    // Out past the view, then on until it is clear of the
                    // callouts and dimensions placed already.
                    let text = hole_text(s, &a, &anchor);
                    let th = s.d.text;
                    let wide = text.lines().map(|l| text_width(l, th)).fold(2.0, f64::max);
                    let lines = text.lines().count().max(1) as f64;
                    // On the sheet: the text's box with its corner at `p`
                    // (the text runs right from it), whether it is clear of
                    // everything there, and the nearest clear place in one
                    // of a few directions out from the hole.
                    let rim = w.to_sheet(center, a.k) + DVec2::splat(r * a.k * std::f64::consts::FRAC_1_SQRT_2);
                    let span = |p: DVec2| (v(p.x - 1.0, p.y - th * 0.5 - th * 1.6 * (lines - 1.0) - 1.0), v(p.x + wide + 1.0, p.y + th * 0.5 + 1.0));
                    let meets = |(l, h): (DVec2, DVec2), (lo, hi): (DVec2, DVec2)| lo.x < h.x && l.x < hi.x && lo.y < h.y && l.y < hi.y;
                    let dims: Vec<(DVec2, DVec2)> = out.iter().map(|(_, d)| w.to_sheet(*d, a.k)).map(|p| (p - v(7.0, 2.5), p + v(7.0, 2.5))).collect();
                    let clear = |b: (DVec2, DVec2)| {
                        let inside = b.0.x > edge0 && b.0.y > edge0 && b.1.x < paper.x - edge0 && b.1.y < paper.y - edge0;
                        inside && !obstacles.iter().chain(&boxes).chain(&dims).any(|o| meets(*o, b))
                    };
                    // Its leader kept off the other views if it can be, else
                    // only its text clear.
                    let mut best: Option<(f64, DVec2)> = None;
                    for over in [false, true] {
                        for d in [v(1.0, 0.6), v(-1.0, 0.6), v(1.0, -0.6), v(-1.0, -0.6), v(0.3, 1.0), v(0.3, -1.0)] {
                            let d = d.normalize();
                            for i in 1..80 {
                                let t = 3.0 * i as f64;
                                let tip = rim + d * t;
                                // Leftwards, the text ends at the tip.
                                let corner = if d.x < 0.0 { tip - v(wide, 0.0) } else { tip };
                                let steps = (t / 2.0).ceil();
                                let crosses = (1..=steps as usize).map(|j| rim + d * (t * j as f64 / steps)).any(|q| others.iter().any(|(l, h)| q.x > l.x && q.x < h.x && q.y > l.y && q.y < h.y));
                                if crosses && !over {
                                    break;
                                }
                                if clear(span(corner)) {
                                    if best.is_none_or(|b| t < b.0) {
                                        best = Some((t, corner));
                                    }
                                    break;
                                }
                            }
                        }
                        if best.is_some() {
                            break;
                        }
                    }
                    let corner = best.map_or_else(|| w.to_sheet(beyond(&shown.p, center, a.k), a.k), |b| b.1);
                    let at = w.from_sheet(corner, a.k);
                    boxes.push(span(corner));
                    out.push((*first, at));
                    holes.push((*first, anchor, keys[1..].to_vec()));
                    continue;
                }
                let tol = (shown.p.extent * 2e-3).max(0.05);
                for (i, key) in keys.iter().enumerate() {
                    if used.contains(key) {
                        continue;
                    }
                    let Some(d) = s.doc.dims().into_iter().find(|d| d.key == *key) else { continue };
                    let Some((spot, _)) = feature_dim(s.doc, s.out, f, d.key.index, d.value, "") else { continue };
                    let mut q = w.flat(spot);
                    // A fillet or chamfer moves the edge in by its size.
                    let size = if matches!(kind, FeatureKind::Fillet { .. } | FeatureKind::Chamfer { .. }) { d.value.abs() } else { 0.0 };
                    let depth = (spot.dot(n) - size, spot.dot(n) + size);
                    if let FeatureKind::Fillet { edges, .. } = kind {
                        // A fillet's radius where it shows round: a straight
                        // edge seen end on, a round one where it is seen.
                        let straight = edges.first().is_some_and(|e| (e.b - e.a).length() > 1e-6 && ((e.mid - e.a).cross(e.b - e.a)).length() < 1e-6 * (e.b - e.a).length_squared().max(1.0));
                        if straight {
                            let e = edges[0];
                            if (e.b - e.a).normalize().dot(n).abs() < 0.9999 {
                                continue;
                            }
                            match fillet_arc(&shown.p, w, q, d.value) {
                                Some(on) => q = on,
                                None => continue,
                            }
                        } else if !seen_at(&shown.p, w, q, tol + size, depth) {
                            continue;
                        }
                    } else if !seen_at(&shown.p, w, q, tol + size, depth) {
                        continue;
                    }
                    let out_dir = (q - (shown.p.lo + shown.p.hi) / 2.0).normalize_or(DVec2::ONE);
                    out.push((d.key, q + (out_dir * 14.0 + v(0.0, 6.0 * i as f64)) / a.k));
                }
            }
        }
    }
    let middle = (shown.p.lo + shown.p.hi) / 2.0;
    spread(&mut out, middle, a.k);
    // A value over another view goes to the other side of its own view, or
    // in towards it, until it is clear.
    let meets = |o: &(DVec2, DVec2), p: DVec2| p.x - 7.0 < o.1.x && o.0.x < p.x + 7.0 && p.y - 2.5 < o.1.y && o.0.y < p.y + 2.5;
    let over = |at: DVec2| {
        let p = w.to_sheet(at, a.k);
        others.iter().any(|o| meets(o, p))
    };
    for (key, at) in out.iter_mut() {
        if holes.iter().any(|h| h.0 == *key) || !over(*at) {
            continue;
        }
        let mirrored = [v(2.0 * middle.x - at.x, at.y), v(at.x, 2.0 * middle.y - at.y)];
        let inward = (1..20).map(|i| *at + (middle - *at).normalize_or(DVec2::ZERO) * (2.0 * i as f64 / a.k));
        if let Some(p) = mirrored.into_iter().chain(inward).find(|p| !over(*p)) {
            *at = p;
        }
    }
    // A long part has its dimensions far off in the sketch: one whose lines
    // would run over the title block or another view comes nearer its own.
    let walls: Vec<(DVec2, DVec2)> = others.iter().take(others.len() - 1).copied().chain(super::ui::block_box(sheet).map(|(l, h)| (l - DVec2::splat(4.0), h + DVec2::splat(4.0)))).collect();
    let free = |key: DimKey, at: DVec2| {
        model_dim(s, &a, key, at).is_none_or(|g| {
            g.lines.iter().all(|l| {
                let (lo, hi) = l.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), q| (l.min(*q), h.max(*q)));
                walls.iter().all(|o| lo.x > o.1.x || o.0.x > hi.x || lo.y > o.1.y || o.0.y > hi.y)
            })
        })
    };
    for i in 0..out.len() {
        let (key, at) = out[i];
        let on = at.clamp(shown.p.lo, shown.p.hi);
        let far = (at - on).length() * a.k;
        if far < 9.0 || holes.iter().any(|h| h.0 == key) || free(key, at) {
            continue;
        }
        let (w, h) = (14.0 / a.k, 4.5 / a.k);
        let nearer = (1..).map(|i| far - i as f64).take_while(|t| *t >= 8.0).map(|t| on + (at - on) * t / far);
        if let Some(p) = nearer.into_iter().find(|p| free(key, *p) && !out.iter().any(|(k, q)| *k != key && (q.x - p.x).abs() < w && (q.y - p.y).abs() < h)) {
            out[i].1 = p;
        }
    }
    // Inside the sheet's frame, clear of its edge by a text's height or so.
    let paper = sheet.paper.size();
    let edge = sheet.margin() + 6.0;
    for (_, at) in out.iter_mut() {
        let on = w.to_sheet(*at, a.k);
        let kept = DVec2::new(on.x.clamp(edge + 8.0, paper.x - edge - 8.0), on.y.clamp(edge, paper.y - edge));
        if kept.distance(on) > 1e-9 {
            *at = w.from_sheet(kept, a.k);
        }
    }
    out.into_iter()
        .map(|(key, at)| match holes.iter().find(|h| h.0 == key) {
            Some((_, edge, rest)) => ModelItem { key, at, same: rest.clone(), hole: Some(*edge) },
            None => ModelItem { key, at, same: same.iter().filter(|x| x.0 == key).map(|x| x.1).collect(), hole: None },
        })
        .collect()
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
    words::hole(&s.d.language, &english_hole(s, a, to))
}

fn english_hole(s: &Source, a: &At, to: &Anchor) -> String {
    let Some((center, r, _)) = circle_of(a.w, a.p, to) else { return "?".into() };
    if let Some(t) = wizard_text(s, a, center, r) {
        return t;
    }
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
        // A tapped hole: its thread under the drill, as SolidWorks' callout.
        if let Some((size, deep)) = tapped_at(s, a, center, r) {
            t += &match deep {
                None => format!("\n{size} THRU"),
                Some(d) => format!("\n{size} DEPTH {}", fmt_len(d, s.d.decimals)),
            };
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

/// A Hole Wizard hole's callout, from what it was made with, as SolidWorks
/// gives it: how many, the drill, its depth, the thread, the counterbore or
/// countersink. None for a circle no Hole Wizard hole starts at.
fn wizard_text(s: &Source, a: &At, center: DVec2, r: f64) -> Option<String> {
    let n = a.w.normal();
    let dec = s.d.decimals;
    for f in s.doc.features.iter().take(s.doc.active_len()).filter(|f| !f.suppressed) {
        let FeatureKind::Hole { sketch, params } = &f.kind else { continue };
        let Some(fr) = s.out.frames.get(sketch).filter(|fr| fr.normal().dot(n).abs() > 0.999) else { continue };
        if (params.bore() / 2.0 - r).abs() > 1e-3 {
            continue;
        }
        let Some(sk) = s.doc.sketch(*sketch) else { continue };
        let at: Vec<DVec2> = sk.live_entities().filter_map(|(_, e)| if let mendy_document::sketch::EntityKind::Point { p } = e.kind { Some(a.w.flat(fr.to_world(sk.p(p)))) } else { None }).collect();
        if !at.iter().any(|q| q.distance(center) < 1e-3) {
            continue;
        }
        let mut t = if at.len() > 1 { format!("{}X ", at.len()) } else { String::new() };
        t += &format!("Ø{}", fmt_len(params.bore(), dec));
        t += &if params.through_all { " THRU".to_string() } else { format!(" DEPTH {}", fmt_len(params.depth, dec)) };
        if let Some((size, deep)) = params.thread() {
            t += &match deep {
                None => format!("\n{size} THRU"),
                Some(d) => format!("\n{size} DEPTH {}", fmt_len(d, dec)),
            };
        }
        match params.kind {
            HoleType::Counterbore => t += &format!("\nC'BORE Ø{} DEPTH {}", fmt_len(params.cbore_diameter + params.clearance, dec), fmt_len(params.cbore_depth, dec)),
            HoleType::Countersink => t += &format!("\nCSK Ø{} X {}°", fmt_len(params.csk_diameter, dec), fmt(params.csk_angle_deg, dec)),
            HoleType::Simple => {}
        }
        return Some(t);
    }
    None
}

/// The thread of the tapped hole that shows as the circle at `center`, of
/// radius `r`: a Hole Wizard hole drilled there, or else one of the same
/// drill seen the same way (copied by a pattern).
fn tapped_at(s: &Source, a: &At, center: DVec2, r: f64) -> Option<(String, Option<f64>)> {
    let n = a.w.normal();
    let mut like = None;
    for f in s.doc.features.iter().take(s.doc.active_len()).filter(|f| !f.suppressed) {
        let FeatureKind::Hole { sketch, params } = &f.kind else { continue };
        let Some(thread) = params.thread() else { continue };
        let Some(fr) = s.out.frames.get(sketch).filter(|fr| fr.normal().dot(n).abs() > 0.999) else { continue };
        if (params.bore() / 2.0 - r).abs() > 1e-3 {
            continue;
        }
        let Some(sk) = s.doc.sketch(*sketch) else { continue };
        let here = sk.live_entities().any(|(_, e)| matches!(e.kind, mendy_document::sketch::EntityKind::Point { p } if a.w.flat(fr.to_world(sk.p(p))).distance(center) < 1e-3));
        if here {
            return Some(thread);
        }
        like.get_or_insert(thread);
    }
    like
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

/// The holes of the view of a Hole Table, by size and place: middle, radius
/// and tag.
fn holes_of(a: &At) -> Vec<(DVec2, f64, String)> {
    let mut list = circles(a);
    // Of concentric circles the smallest is the hole.
    let all = list.clone();
    list.retain(|c| !all.iter().any(|d| d.0.distance(c.0) < 1e-4 && d.1 < c.1 - 1e-4));
    list.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.x.total_cmp(&y.0.x)).then(x.0.y.total_cmp(&y.0.y)));
    let (mut letter, mut n, mut last) = (0u8, 0, f64::NAN);
    list.iter().map(|(c, r)| {
        if (r - last).abs() < 1e-4 {
            n += 1;
        } else {
            letter += if last.is_nan() { 0 } else { 1 };
            n = 1;
            last = *r;
        }
        (*c, *r, format!("{}{n}", char::from(b'A' + letter % 26)))
    }).collect()
}

fn hole_rows(s: &Source, sheet: &Sheet, i: &Item, origin: &Anchor) -> Option<Vec<Vec<String>>> {
    let w = sheet.view(i.view?)?;
    let shown = s.views.get(&w.id)?;
    let a = At { w, k: sheet.scale_of(w), p: &shown.p };
    let o = point_of(w, &shown.p, origin).unwrap_or_default();
    let len = |x: f64| s.num(&fmt_len(x, s.d.decimals));
    let mut rows = vec![vec!["TAG".to_string(), "X LOC".into(), "Y LOC".into(), "HOLE SIZE".into()]];
    rows.extend(holes_of(&a).into_iter().map(|(c, r, tag)| vec![tag, len(c.x - o.x), len(c.y - o.y), format!("Ø{}", len(2.0 * r))]));
    let mut rows = words::head(&s.d.language, rows);
    if rows[0][3] == "HOLE SIZE" {
        rows[0][3] = "SIZE".into();
    }
    Some(rows)
}

fn hole_table(s: &Source, sheet: &Sheet, i: &Item, origin: &Anchor, p: &mut Pen) {
    let Some(w) = i.view.and_then(|id| sheet.view(id)) else { return };
    let Some(shown) = s.views.get(&w.id) else { return };
    let pieces = pieces(s, sheet, i);
    // The tags in the view, once if the table is split.
    if i.part.is_none() || pieces.first().is_some_and(|x| x.first == 0) {
        let a = At { w, k: sheet.scale_of(w), p: &shown.p };
        let th = s.d.text;
        for (c, r, tag) in holes_of(&a) {
            p.text(a.to(c + DVec2::splat(r * 0.75)) + v(0.5, 0.5), th * 0.8, &tag, 0.0);
        }
        let q = a.to(point_of(w, &shown.p, origin).unwrap_or_default());
        for (d, t) in [(DVec2::X, "X"), (DVec2::Y, "Y")] {
            p.line(q, q + d * 10.0);
            p.arrow(q + d * 10.0, d);
            p.text(q + d * 12.0 - v(0.0, th * 0.4), th * 0.8, t, 0.5);
        }
    }
    pieces.iter().for_each(|t| table(p, t));
}

/// All rows of a table, the head first, and the height of its letters.
fn table_rows(s: &Source, sheet: &Sheet, i: &Item) -> Option<(Vec<Vec<String>>, f64)> {
    let h = s.d.text * 0.85;
    Some(match &i.kind {
        Kind::HoleTable { origin } => (hole_rows(s, sheet, i, origin)?, h),
        Kind::CutList => {
            let mut rows = vec![["ITEM NO.", "QTY.", "DESCRIPTION", "LENGTH"].map(String::from).to_vec()];
            for (n, it) in crate::weld_ui::cut_list_of(s.doc, s.out).iter().enumerate() {
                rows.push(vec![(n + 1).to_string(), it.qty().to_string(), it.description.clone(), s.num(&it.length_text())]);
            }
            (words::head(&s.d.language, rows), h)
        }
        Kind::GroupTable { group } => (group_rows(s, group), h),
        Kind::Table { rows, size } => (rows.clone(), *size),
        Kind::BodyTable => (body_rows(s), h),
        Kind::RevisionTable => {
            let mut rows = vec![["REV", "DESCRIPTION", "DATE", "BY"].map(String::from).to_vec()];
            rows.extend(sheet.revisions.iter().map(|r| [&r.rev, &r.text, &r.date, &r.by].map(String::clone).to_vec()));
            (words::head(&s.d.language, rows), h)
        }
        _ => return None,
    })
}

/// Between the pieces of a table.
pub const GAP: f64 = 4.0;

/// A table as it is drawn, or a piece of one that is split.
#[derive(Clone, Debug)]
pub struct Piece {
    /// The upper left corner.
    pub at: DVec2,
    /// The height of its letters; a row is twice as high.
    pub h: f64,
    /// Which row under the head its first one is, in the whole table.
    pub first: usize,
    /// With the head.
    pub rows: Vec<Vec<String>>,
    wide: Vec<f64>,
}

impl Piece {
    pub fn size(&self) -> DVec2 {
        v(self.wide.iter().sum(), self.h * 2.0 * self.rows.len() as f64)
    }

    /// Where the next one goes.
    pub fn next(&self, way: Way) -> DVec2 {
        self.at + match way {
            Way::Right => v(self.size().x + GAP, 0.0),
            Way::Left => v(-self.size().x - GAP, 0.0),
            Way::Below => v(0.0, -self.size().y - GAP),
        }
    }

    /// The row of the whole table that is here.
    pub fn row(&self, q: DVec2) -> Option<usize> {
        let (x, y) = (q.x - self.at.x, self.at.y - q.y);
        let r = (y / (self.h * 2.0)).floor();
        (x >= 0.0 && x <= self.size().x && r >= 1.0 && (r as usize) < self.rows.len()).then(|| self.first + r as usize - 1)
    }
}

/// What is drawn of a table: itself, or its rows if it is split, with as many
/// columns as they take. All have the widths of the whole table.
pub fn pieces(s: &Source, sheet: &Sheet, i: &Item) -> Vec<Piece> {
    let Some((mut rows, h)) = table_rows(s, sheet, i) else { return vec![] };
    let wide = widths(&rows, h);
    let Some(part) = i.part else { return vec![Piece { at: i.pos, h, first: 0, rows, wide }] };
    if rows.is_empty() {
        return vec![];
    }
    let head = rows.remove(0);
    // Up to where the next one begins; the first has what is before it.
    let others = || s.d.sheets.iter().flat_map(|x| &x.items).filter(|x| x.id != i.id).filter_map(|x| x.part.filter(|p| p.of == part.of).map(|p| (p.from, x.id)));
    let me = (part.from, i.id);
    let first = !others().any(|x| x < me);
    let from = if first { 0 } else { (part.from as usize).min(rows.len()) };
    let to = others().filter(|x| *x > me).map(|x| x.0 as usize).min().unwrap_or(rows.len()).clamp(from, rows.len());
    if from == to && !first {
        return vec![];
    }
    let most = part.most.map_or(usize::MAX, |m| m.max(1) as usize);
    let (mut out, mut at, mut k): (Vec<Piece>, _, _) = (vec![], i.pos, from);
    loop {
        let end = to.min(k.saturating_add(most));
        let p = Piece { at, h, first: k, rows: std::iter::once(&head).chain(&rows[k..end]).cloned().collect(), wide: wide.clone() };
        at = p.next(part.way);
        out.push(p);
        k = end;
        if k >= to {
            return out;
        }
    }
}

/// The boxes of the tables of a sheet.
pub fn table_boxes(s: &Source, sheet: &Sheet) -> Vec<(DVec2, DVec2)> {
    sheet.items.iter().flat_map(|i| pieces(s, sheet, i)).map(|p| (v(p.at.x, p.at.y - p.size().y), v(p.at.x + p.size().x, p.at.y))).collect()
}

/// The rows of the Bill of Materials (an assembly) or of the bodies (a
/// part), in the language of the drawing.
pub fn body_rows(s: &Source) -> Vec<Vec<String>> {
    words::head(&s.d.language, english_rows(s))
}

/// The Bill of Materials of one group.
pub fn group_rows(s: &Source, group: &str) -> Vec<Vec<String>> {
    words::head(&s.d.language, parts_rows(s, Some(group)))
}

fn parts_rows(s: &Source, only: Option<&str>) -> Vec<Vec<String>> {
    let mut rows = vec![["ITEM NO.", "PART NUMBER", "DESCRIPTION", "MATERIAL", "QTY."].map(String::from).to_vec()];
    for (n, b, count) in bodies_in(s, only) {
            let Some(l) = s.out.labels.get(b) else { continue };
            let (number, mut description, material) = bom_row(s, l);
            // Hardware has names of the program.
            if s.asm.and_then(|a| a.slot(l.part)).is_some_and(|x| x.hardware.is_some()) {
                description = s.say(&description);
            }
            rows.push(vec![n.to_string(), number, description, material, count.to_string()]);
    }
    rows
}

fn english_rows(s: &Source) -> Vec<Vec<String>> {
    if !s.out.labels.is_empty() {
        return parts_rows(s, None);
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
                let mass = if grams > 0.0 { s.num(&fmt(grams * count as f64, 2)) } else { "-".into() };
                rows.push(vec![(n + 1).to_string(), name, count.to_string(), material, mass]);
                continue;
            }
            let name = s.doc.get(s.out.bodies[b].feature).map_or(String::new(), |f| f.name.clone());
            let mass = if density > 0.0 { s.num(&fmt(s.out.bodies[b].volume * density * count as f64, 2)) } else { "-".into() };
            rows.push(vec![(n + 1).to_string(), name, count.to_string(), material.clone(), mass]);
        }
        rows
    }
}

fn widths(rows: &[Vec<String>], h: f64) -> Vec<f64> {
    let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    (0..n).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|t| text_width(t, h)).fold(h * 3.0, f64::max) + h * 1.4).collect()
}

/// How large a table of these rows is, with text `h` high: width and height.
pub fn table_extent(rows: &[Vec<String>], h: f64) -> DVec2 {
    v(widths(rows, h).iter().sum(), h * 2.0 * rows.len() as f64)
}

fn table(p: &mut Pen, t: &Piece) {
    let (at, h, rows, row) = (t.at, t.h, &t.rows, t.h * 2.0);
    let (lo, hi) = (v(at.x, at.y - t.size().y), v(at.x + t.size().x, at.y));
    p.clear(lo, hi);
    p.rect(lo, hi, THICK);
    let mut x = at.x;
    for (c, w) in t.wide.iter().enumerate() {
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
