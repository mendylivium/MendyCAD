//! Drawings: the document that is open, its views, files and printing.

pub mod ai;
mod format;
pub mod groups;
pub mod layout;
pub mod models;
pub mod palette;
pub mod pictures;
pub mod split;
pub mod ui;
pub mod words;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use mendy_document::drawing::*;
use mendy_document::plot;
use mendy_document::*;
use mendy_kernel::{BuildOutput, Kernel};
use mendy_kernel::hlr;

use crate::commands;
use crate::platform;
use crate::state::Cad;
use layout::{Laid, Owner, Shown, Source, Views};

pub use ui::{document_tabs, drawing_ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Select,
    /// A view of the model with these axes.
    View(DVec3, DVec3),
    Projected,
    Auxiliary,
    Section,
    Jogged,
    Half,
    Detail,
    Crop,
    Cutout,
    Break(bool),
    Dim,
    CenterMark,
    Centerline,
    Note,
    Balloon,
    Callout,
    Datum,
    Gtol,
    Finish,
    Weld,
    Holes,
    Baseline,
    Chain,
    Ordinate,
    Line,
    Rectangle,
    Circle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Drawing,
    Annotation,
    Sketch,
}

/// Dimensions that go on from the last one.
#[derive(Clone, Copy, Debug)]
struct Series {
    view: u32,
    kind: DimKind,
    base: Anchor,
    last: Anchor,
    /// Text of the last one.
    pos: DVec2,
}

/// A drag in progress.
#[derive(Clone, Copy, Debug)]
enum Drag {
    Pan,
    /// Something of the sheet, and where in it the mouse took hold.
    Move(Owner, DVec2),
    /// A point of a line.
    Point(u32, usize),
    /// A frame around what is to be chosen, from here.
    Frame(DVec2),
}

pub struct Dwg {
    pub d: Drawing,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub(crate) undo: Vec<Drawing>,
    redo: Vec<Drawing>,
    /// The drawing before the change that is being made.
    pending: Option<Drawing>,
    tool: Tool,
    tab: Tab,
    /// Places clicked so far, on the sheet, and the view they are in.
    clicks: Vec<DVec2>,
    on: Option<u32>,
    /// The cutting line has all its corners.
    line_done: bool,
    picks: Vec<(u32, Anchor)>,
    sel: Vec<Owner>,
    series: Option<Series>,
    style: LineStyle,
    /// Pixels per millimetre, and the place in the middle of the window.
    zoom: f64,
    middle: DVec2,
    fit: bool,
    drag: Option<Drag>,
    pub(crate) views: Views,
    keys: HashMap<u32, String>,
    /// The view that is being drawn on a thread, if one is.
    drawn: Option<Drawn>,
    laid: Option<(Drawing, u64, Arc<Laid>)>,
    mass: Option<(u64, f64)>,
    /// Value of a dimension of the part that is being typed.
    typing: Option<(u32, String)>,
    /// Edit Sheet Format is on.
    pub(crate) format: bool,
    /// Group Sheets is open: the ones ticked.
    group_sheets: Option<Vec<String>>,
    /// Split Table is open.
    split: Option<split::Ask>,
    /// The text of the chosen note wants the keyboard.
    focus: bool,
    /// The Task Pane's View Palette.
    palette: palette::Palette,
    /// The other models, by their number (see [`Drawing::models`]); and
    /// those chosen in the View Palette but not yet put on a sheet.
    pub(crate) models: HashMap<u32, models::Model>,
    /// Copies of them from the drawing's file, until they are read.
    copies: HashMap<u32, Document>,
    /// `out_version` when they were last compared with where they live.
    synced: u64,
    /// The model of the view the View tool places.
    view_model: u32,
}

thread_local! {
    /// Triangles of a model whose views are drawn on a thread. (The web has
    /// none.)
    static LARGE: std::cell::Cell<usize> = const { std::cell::Cell::new(if cfg!(target_arch = "wasm32") { usize::MAX } else { 50_000 }) };
}

#[cfg(test)]
pub fn large(n: usize) {
    LARGE.set(n);
}

/// A view that is being drawn on a thread: what it is drawn for, as in
/// `Dwg::keys`.
struct Drawn {
    key: String,
    job: std::thread::JoinHandle<hlr::Projection>,
}

impl Drawn {
    fn start(key: &str, out: &BuildOutput, right: DVec3, up: DVec3, hidden: &[bool]) -> Drawn {
        let (out, hidden) = (out.clone(), hidden.to_vec());
        Drawn { key: key.into(), job: std::thread::spawn(move || hlr::project(&out, right, up, &hlr::Cut::default(), &hidden)) }
    }
}

impl Dwg {
    /// Begin or end Edit Sheet Format.
    fn edit_format(&mut self, on: bool) {
        self.set_tool(Tool::Select);
        self.sel.clear();
        self.drag = None;
        if on && self.d.sheet().format.is_none() {
            let list = self.d.sheet().standard_format();
            let list = list.into_iter().map(|(pos, kind)| Item { part: None, id: self.d.new_id(), view: None, pos, kind }).collect();
            self.d.sheet_mut().format = Some(list);
        }
        if on {
            self.d.sheet_mut().title.shown = true;
        }
        self.format = on;
        self.laid = None;
    }

    pub fn new(d: Drawing) -> Dwg {
        Dwg { d, path: None, dirty: false, undo: vec![], redo: vec![], pending: None, tool: Tool::Select, tab: Tab::Drawing, clicks: vec![], on: None, line_done: false, picks: vec![], sel: vec![], series: None, style: LineStyle::Thin, zoom: 3.0, middle: DVec2::ZERO, fit: true, drag: None, views: HashMap::new(), keys: HashMap::new(), drawn: None, laid: None, mass: None, typing: None, format: false, group_sheets: None, split: None, focus: false, palette: Default::default(), models: HashMap::new(), copies: HashMap::new(), synced: u64::MAX, view_model: 0 }
    }

    fn set_tool(&mut self, t: Tool) {
        // A view is of the model chosen in the View Palette.
        if matches!(t, Tool::View(..)) {
            self.view_model = self.palette.model;
        }
        self.tool = t;
        self.clicks.clear();
        self.picks.clear();
        self.on = None;
        self.series = None;
        self.line_done = false;
        if t != Tool::Select {
            self.sel.clear();
        }
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(d) = from.pop() {
            to.push(std::mem::replace(&mut self.d, d));
            self.sel.clear();
            self.dirty = true;
        }
    }

    /// Work out the geometry of the views that changed.
    pub(crate) fn refresh(&mut self, cad: &Cad, kernel: &Kernel) {
        self.refresh_for(cad, kernel, None);
    }

    /// The same, but only for as long as a frame may take; the rest in the
    /// next frames. How many views are done of how many.
    pub(super) fn refresh_for(&mut self, cad: &Cad, kernel: &Kernel, began: Option<bevy::platform::time::Instant>) -> (usize, usize) {
        if cad.needs_rebuild {
            return (0, 0);
        }
        if self.build_models(cad) {
            self.laid = None;
        }
        let sheet = self.d.sheet().clone();
        let total = sheet.views.len();
        for (done, w) in sheet.views.iter().enumerate() {
            if began.is_some_and(|b| b.elapsed().as_millis() >= 120) {
                return (done, total);
            }
            if let (ViewKind::Detail { .. }, Some(p)) = (&w.kind, w.parent) {
                if let Some(s) = self.views.get(&p).cloned() {
                    let old = self.views.insert(w.id, s.clone());
                    // It was laid out without its picture, or with an old one.
                    if old.is_none_or(|o| !Arc::ptr_eq(&o, &s)) {
                        self.laid = None;
                    }
                }
                continue;
            }
            let parent = w.parent.and_then(|p| sheet.view(p));
            let cut = match (&w.kind, parent) {
                (ViewKind::Section { .. }, Some(p)) => Some((p.clone(), Sheet::cutting_line(&w.kind))),
                _ => None,
            };
            let depth = w.cutout.map(|c| c.depth);
            // The model it shows: the drawing's own, or another one.
            let none: &[bool] = &[];
            let (out, hidden, version) = match self.models.get(&w.model) {
                _ if w.model == 0 => (&cad.out, &cad.hidden[..], cad.out_version),
                Some(m) if m.version > 0 => (&m.out, none, m.version),
                _ => {
                    let name = self.d.models.iter().find(|m| m.id == w.model).map_or(String::new(), |m| m.name.clone());
                    self.keys.remove(&w.id);
                    self.views.insert(w.id, Arc::new(Shown { error: Some(format!("The model {name} was not found.")), ..Default::default() }));
                    self.laid = None;
                    continue;
                }
            };
            // Only one group of the assembly: the others are as if hidden.
            let mask: Vec<bool>;
            let hidden = match (&w.only, live_asm(cad)) {
                (Some(name), Some(a)) if w.model == 0 && !out.labels.is_empty() => {
                    mask = groups::members(a, out, name).iter().enumerate().map(|(b, on)| !on || hidden.get(b).copied().unwrap_or(false)).collect();
                    &mask[..]
                }
                _ => hidden,
            };
            let key = format!("{:?} {:?} {:?} {:?} {} {} {} {:?}", w.right, w.up, cut.as_ref().map(|c| (c.0.right, c.0.up, &c.1)), depth, w.explode, w.model, version, hidden);
            if self.keys.get(&w.id) == Some(&key) {
                continue;
            }
            // Of a large model on a thread, when the caller comes again:
            // the window goes on meanwhile.
            let plain = cut.is_none() && depth.is_none() && w.explode == 0.0;
            if plain && began.is_some() && out.mesh.tri_face.len() >= LARGE.get() {
                // (Not what the view was before something changed.)
                let run = match self.drawn.take().filter(|r| r.key == key) {
                    Some(r) => r,
                    None => Drawn::start(&key, out, w.right, w.up, hidden),
                };
                if !run.job.is_finished() {
                    self.drawn = Some(run);
                    return (done, total);
                }
                let shown = match run.job.join() {
                    Ok(p) => Shown { p, ..Default::default() },
                    Err(_) => Shown { error: Some("This view could not be drawn.".into()), ..Default::default() },
                };
                self.keys.insert(w.id, key);
                self.views.insert(w.id, Arc::new(shown));
                self.laid = None;
                continue;
            }
            self.keys.insert(w.id, key);
            let n = w.normal();
            let mut shown = Shown::default();
            let (tab, model) = (cad.tab_id, w.model);
            let with = |f: &dyn Fn(&Kernel) -> Result<hlr::Projection, String>| -> Result<hlr::Projection, String> {
                if model == 0 { f(kernel) } else { models::with_kernel(tab, model, f).unwrap_or_else(|| Err("The model is not built yet.".into())) }
            };
            let window = depth.and_then(|z| {
                let at = n * z;
                // Boolean operations need solids to cut.
                match with(&|k: &Kernel| k.cut_away(&Frame::from_normal(at, n), hidden).map(|o| hlr::project(&o, w.right, w.up, &hlr::Cut { planes: vec![(at, n)], steps: vec![] }, &[]))) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        shown.error = Some(e);
                        None
                    }
                }
            });
            shown.p = match cut {
                Some((p, line)) => match with(&|k: &Kernel| sectioned(k, hidden, &p, w, &line, sheet.third_angle)) {
                    Ok(p) => p,
                    Err(e) => {
                        shown.error = Some(e);
                        hlr::Projection::default()
                    }
                },
                None if w.explode != 0.0 => hlr::project(&hlr::explode(out, w.explode), w.right, w.up, &hlr::Cut::default(), hidden),
                None => hlr::project(out, w.right, w.up, &hlr::Cut::default(), hidden),
            };
            shown.cut = window;
            self.views.insert(w.id, Arc::new(shown));
            self.laid = None;
        }
        (total, total)
    }

    fn mass(&mut self, cad: &Cad, kernel: &Kernel) -> f64 {
        if self.mass.is_none_or(|m| m.0 != cad.out_version) && !cad.needs_rebuild {
            // Without a material for every body there is no mass to show:
            // the mass of some of them would pass for the whole.
            let known = !cad.out.bodies.is_empty() && (0..cad.out.bodies.len()).all(|b| cad.out.bodies[b].surface || cad.density(b).is_some());
            let mass: f64 = if known { kernel.body_props().iter().enumerate().map(|(i, b)| b.volume * cad.density(i).unwrap_or(0.0)).sum() } else { 0.0 };
            self.mass = Some((cad.out_version, mass * 1e-6));
        }
        self.mass.map_or(0.0, |m| m.1)
    }

    pub(crate) fn laid(&mut self, cad: &Cad, kernel: &Kernel) -> Arc<Laid> {
        let mass = self.mass(cad, kernel);
        match &self.laid {
            Some((d, v, l)) if *d == self.d && *v == cad.out_version => l.clone(),
            _ => {
                let l = Arc::new(layout::lay_out(&Source { d: &self.d, views: &self.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass, format: self.format, models: &self.models }));
                self.laid = Some((self.d.clone(), cad.out_version, l.clone()));
                l
            }
        }
    }

    /// The picture for the file: the sheet in front as the window shows it,
    /// when all its views are drawn.
    fn shot(&self, cad: &Cad) -> crate::preview::Shot {
        if self.format || !crate::preview::up_to_date(cad) || !self.d.sheet().views.iter().all(|v| self.views.contains_key(&v.id)) {
            return crate::preview::Shot::Later;
        }
        let mass = self.mass.map_or(0.0, |m| m.1);
        crate::preview::sheet(&layout::page(&Source { d: &self.d, views: &self.views, doc: &cad.doc, out: &cad.out, asm: live_asm(cad), mass, format: false, models: &self.models }))
    }

    /// All sheets, laid out.
    fn pages(&mut self, cad: &Cad, kernel: &Kernel) -> Vec<plot::Page> {
        let mass = self.mass(cad, kernel);
        let active = self.d.active;
        let pages = (0..self.d.sheets.len())
            .map(|i| {
                self.d.active = i;
                self.refresh(cad, kernel);
                layout::page(&Source { d: &self.d, views: &self.views, doc: &cad.doc, out: &cad.out, asm: crate::drawing::live_asm(cad), mass, format: false, models: &self.models })
            })
            .collect();
        self.d.active = active;
        pages
    }
}

/// The model cut along a line drawn on the view `p`, as the view `w` shows it.
fn sectioned(kernel: &Kernel, hidden: &[bool], p: &View, w: &View, line: &[DVec2], third_angle: bool) -> Result<hlr::Projection, String> {
    let ViewKind::Section { dir, .. } = &w.kind else { return Err("This is not a section.".into()) };
    // What lies towards the viewer goes.
    let away = if third_angle { *dir } else { -*dir };
    let out = kernel.cut_along(p.right, p.up, line, away, hidden)?;
    let n = w.normal();
    let mut cut = hlr::Cut::default();
    for s in line.windows(2) {
        let d = (s[1] - s[0]).normalize_or(DVec2::X);
        if d.dot(away).abs() < 0.5 {
            cut.planes.push((p.space(s[0]), n));
        } else {
            cut.steps.push((p.space(s[0]), p.space(d.perp())));
        }
    }
    Ok(hlr::project(&out, w.right, w.up, &cut, &[]))
}

/// Model Items, in all views. Returns how many dimensions were put in.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn put_dimensions(cad: &mut Cad, kernel: &Kernel) -> usize {
    let Some(mut dwg) = cad.drawing.take() else { return 0 };
    let before = dwg.d.clone();
    dwg.refresh(cad, kernel);
    ui::add_model_items(&mut dwg, cad);
    let n = dwg.d.sheet().items.len().saturating_sub(before.sheet().items.len());
    if n > 0 {
        dwg.undo.push(before);
        dwg.redo.clear();
        dwg.dirty = true;
    }
    cad.drawing = Some(dwg);
    n
}

/// All sheets as PDF, or the one in front as DXF.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn write(cad: &mut Cad, kernel: &Kernel, path: &std::path::Path, pdf: bool) -> Result<(), String> {
    let mut dwg = cad.drawing.take().ok_or("There is no drawing.")?;
    let pages = dwg.pages(cad, kernel);
    let i = dwg.d.active.min(pages.len() - 1);
    cad.drawing = Some(dwg);
    let bytes = if pdf { plot::pdf(&pages) } else { plot::dxf(&pages[i]).into_bytes() };
    crate::platform::write_atomic(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The sheet in front, laid out.
pub fn front_page(cad: &mut Cad, kernel: &Kernel) -> Option<plot::Page> {
    let mut dwg = cad.drawing.take()?;
    let i = dwg.d.active;
    let mut pages = dwg.pages(cad, kernel);
    cad.drawing = Some(dwg);
    (i < pages.len()).then(|| pages.swap_remove(i))
}

/// Size of the part as a view with these axes shows it, and its middle.
fn extent(cad: &Cad, right: DVec3, up: DVec3) -> (DVec2, DVec2) {
    extent_of(cad.out.bbox, right, up)
}

/// The same for a model with this box.
fn extent_of(bbox: Option<(DVec3, DVec3)>, right: DVec3, up: DVec3) -> (DVec2, DVec2) {
    let Some((lo, hi)) = bbox else { return (DVec2::ONE * 20.0, DVec2::ZERO) };
    let (mut a, mut b) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for i in 0..8 {
        let c = DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let q = DVec2::new(c.dot(right), c.dot(up));
        a = a.min(q);
        b = b.max(q);
    }
    (b - a, (a + b) / 2.0)
}

/// Axes of the isometric view.
pub fn isometric() -> (DVec3, DVec3) {
    let n = DVec3::ONE.normalize();
    let right = DVec3::Y.cross(n).normalize();
    (right, n.cross(right))
}

/// The usual scales, the largest first, and for what is larger than they
/// are for: 1:20000, 1:50000 and so on.
fn all_scales() -> impl Iterator<Item = (f64, f64)> {
    SCALES.into_iter().chain((4..12).flat_map(|n| [2.0, 5.0, 10.0].map(|m| (1.0, m * 10f64.powi(n)))))
}

/// The largest usual scale at which the standard views fit on paper of this size.
fn fit_scale(cad: &Cad, size: DVec2) -> (f64, f64) {
    let (front, _) = extent(cad, DVec3::X, DVec3::Y);
    let (top, _) = extent(cad, DVec3::X, -DVec3::Z);
    let (wide, high) = (front.x + top.y, front.y + top.y);
    let (room_x, room_y) = (size.x - 90.0, size.y - 110.0);
    // Room is left between the views for their dimensions.
    let fits = |s: &(f64, f64)| wide * s.0 / s.1 + 25.0 <= room_x && high * s.0 / s.1 + 15.0 <= room_y;
    all_scales().find(fits).unwrap_or((1.0, 1e12))
}

/// Front, top and right views (and an isometric one), at a scale that fits.
fn standard_views(dwg: &mut Dwg, cad: &Cad, iso: bool) {
    let third = dwg.d.sheet().third_angle;
    let size = dwg.d.sheet().paper.size();
    let (front, fc) = extent(cad, DVec3::X, DVec3::Y);
    let (top, _) = extent(cad, DVec3::X, -DVec3::Z);
    let (wide, high) = (front.x + top.y, front.y + top.y);
    let (room_x, room_y) = (size.x - 90.0, size.y - 110.0);
    let scale = fit_scale(cad, size);
    dwg.d.sheet_mut().scale = scale;
    let k = scale.0 / scale.1;
    // The gaps between the views take what is left.
    let gap = DVec2::new(((room_x - wide * k) / 3.0).clamp(25.0, 60.0), ((room_y - high * k) / 3.0).clamp(15.0, 50.0));
    let left = 20.0 + gap.x * 0.5;
    let low = 62.0 + gap.y * 0.3;
    let (fx, fy) = if third { (left, low) } else { (left + top.y * k + gap.x, low + top.y * k + gap.y) };
    let middle = DVec2::new(fx + front.x * k / 2.0, fy + front.y * k / 2.0);
    let w = dwg.d.new_view(ViewKind::Model, None, DVec3::X, DVec3::Y, middle - fc * k);
    let (parent, at) = (w.id, w.pos);
    dwg.d.sheet_mut().views.push(w);
    let side = if third { 1.0 } else { -1.0 };
    for (dir, step) in [(DVec2::Y * side, (front.y + top.y) * k / 2.0 + gap.y), (DVec2::X * side, (front.x + top.y) * k / 2.0 + gap.x)] {
        let (r, u) = turned(DVec3::X, DVec3::Y, dir.abs() * side, third);
        let (_, c) = extent(cad, r, u);
        let center = middle + dir * step;
        // Only the place along `dir` is free.
        let pos = center - c * k;
        let pos = at + dir * (pos - at).dot(dir);
        let w = dwg.d.new_view(ViewKind::Projected { dir }, Some(parent), r, u, pos);
        dwg.d.sheet_mut().views.push(w);
    }
    if iso {
        let (r, u) = isometric();
        let (s, c) = extent(cad, r, u);
        let at = DVec2::new(size.x - 22.0 - front.x.max(top.y) * k * 0.75, size.y - 22.0 - front.y.max(top.y) * k * 0.75);
        // A long model is far higher in this view than in the others: it
        // stays inside the frame.
        let half = s * k / 2.0 + DVec2::splat(15.0);
        let pos = at.min(size - half).max(half.min(size / 2.0)) - c * k;
        let mut w = dwg.d.new_view(ViewKind::Model, None, r, u, pos);
        w.style = Display::HiddenRemoved;
        dwg.d.sheet_mut().views.push(w);
        dwg.d.sheet_mut().settle();
        // Its isometric view would lie on the others, or on the title block.
        let rects: Vec<Rect2> = dwg.d.sheet().views.iter().map(|w| {
            let (s, c) = extent(cad, w.right, w.up);
            (w.pos + (c - s / 2.0) * k, w.pos + (c + s / 2.0) * k)
        }).collect();
        let block = ui::block_box(dwg.d.sheet());
        if dwg.d.sheet().views.len() == 4 && ((0..3).any(|i| !apart(rects[i], rects[3], 2.0)) || block.is_some_and(|b| !apart(b, rects[3], 2.0))) {
            tidy(dwg, cad, DVec2::ZERO, 0);
        }
        return;
    }
    dwg.d.sheet_mut().settle();
}

type Rect2 = (DVec2, DVec2);

fn apart(a: Rect2, b: Rect2, gap: f64) -> bool {
    a.1.x + gap <= b.0.x || b.1.x + gap <= a.0.x || a.1.y + gap <= b.0.y || b.1.y + gap <= a.0.y
}

/// Where the standard views and the table go on a sheet: middles of the
/// front view, the one above or below it, the one beside it and the
/// isometric one, and the upper left corner of the table.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Arranged {
    front: DVec2,
    top: DVec2,
    side: DVec2,
    iso: DVec2,
    table: DVec2,
}

/// Sizes on paper of what is to be arranged.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    front: DVec2,
    top: DVec2,
    side: DVec2,
    iso: DVec2,
    /// (Zero: no table.)
    table: DVec2,
    /// How many balloons stand around the isometric view.
    balloons: usize,
}

/// The half axes of the oval that so many balloons stand on around a view of
/// this size on paper: clear of the view, and long enough for them all.
fn oval(view: DVec2, balloons: usize) -> DVec2 {
    let round = balloons as f64 * 11.5 / std::f64::consts::TAU;
    (view / 2.0 + DVec2::splat(14.0)).max(DVec2::splat(round))
}

/// Everything apart from everything else, the title block too; None if this
/// does not fit. The three views stay in line, as they must.
fn arrange(paper: DVec2, block: Option<Rect2>, z: &Sizes, third: bool) -> Option<Arranged> {
    // Within the frame, with a little air.
    let (lo, hi) = (DVec2::splat(15.0), paper - DVec2::splat(15.0));
    let rect = |c: DVec2, s: DVec2| (c - s / 2.0, c + s / 2.0);
    let inside = |r: Rect2| r.0.x >= lo.x && r.0.y >= lo.y && r.1.x <= hi.x && r.1.y <= hi.y;
    // The name and scale of a view stand under it.
    let under = |r: Rect2| (r.0 - DVec2::Y * 9.0, r.1);
    // The table in a corner, beside the title block or above it.
    let tables: Vec<Option<Rect2>> = if z.table == DVec2::ZERO {
        vec![None]
    } else {
        let above = block.map_or(lo.y, |b| b.1.y + 4.0);
        let left = block.map_or(hi.x, |b| b.0.x - 4.0);
        let t = z.table;
        [DVec2::new(hi.x - t.x, hi.y - t.y), DVec2::new(lo.x, hi.y - t.y), DVec2::new(hi.x - t.x, above), lo, DVec2::new(left - t.x, lo.y)].into_iter().map(|a| Some((a, a + t))).collect()
    };
    let mut best: Option<(f64, Arranged)> = None;
    // The views stay off the frame.
    let (table_ok, (lo, hi)) = (|t: Rect2| inside(t), (lo + DVec2::splat(8.0), hi - DVec2::splat(5.0)));
    let inside = |r: Rect2| r.0.x >= lo.x - 1e-9 && r.0.y >= lo.y - 1e-9 && r.1.x <= hi.x + 1e-9 && r.1.y <= hi.y + 1e-9;
    for table in tables {
        if table.is_some_and(|t| !table_ok(t) || block.is_some_and(|b| !apart(t, b, 2.0))) {
            continue;
        }
        let taken: Vec<Rect2> = table.into_iter().chain(block).collect();
        let free = |r: Rect2, more: &[Rect2]| inside(r) && taken.iter().chain(more).all(|t| apart(r, *t, 6.0));
        // Wide gaps between the views first: their dimensions stand there.
        for gap in [40.0, 30.0, 22.0, 16.0] {
            let whole = DVec2::new(z.front.x + gap + z.side.x, z.front.y + gap + z.top.y);
            let steps = |a: f64, b: f64| (0..=6).map(move |i| a + (b - a) * i as f64 / 6.0);
            if whole.x > hi.x - lo.x || whole.y > hi.y - lo.y - 9.0 {
                continue;
            }
            for y in steps(lo.y + 9.0, hi.y - whole.y) {
                for x in steps(lo.x, hi.x - whole.x) {
                    let at = DVec2::new(x, y);
                    // Third angle: the top view above, the right one at the
                    // right; first angle: the other way round.
                    let (front, top, side) = if third {
                        let f = at + z.front / 2.0;
                        (f, f + DVec2::Y * (z.front.y / 2.0 + gap + z.top.y / 2.0), f + DVec2::X * (z.front.x / 2.0 + gap + z.side.x / 2.0))
                    } else {
                        let f = at + whole - z.front / 2.0;
                        (f, f - DVec2::Y * (z.front.y / 2.0 + gap + z.top.y / 2.0), f - DVec2::X * (z.front.x / 2.0 + gap + z.side.x / 2.0))
                    };
                    let three = [under(rect(front, z.front)), under(rect(top, z.top)), under(rect(side, z.side))];
                    if !three.iter().all(|r| free(*r, &[])) {
                        continue;
                    }
                    let iso_size = if z.balloons == 0 { z.iso } else { oval(z.iso, z.balloons) * 2.0 + DVec2::splat(10.0) };
                    let room = hi - lo - iso_size - DVec2::Y * 9.0;
                    if z.iso != DVec2::ZERO && (room.x < 0.0 || room.y < 0.0) {
                        continue;
                    }
                    // The isometric view as far up and right as it goes.
                    let iso = if z.iso == DVec2::ZERO {
                        Some(DVec2::ZERO)
                    } else {
                        let place = |i: usize, j: usize| hi - iso_size / 2.0 - DVec2::new(room.x * i as f64 / 14.0, room.y * j as f64 / 14.0);
                        let mut order: Vec<(usize, usize)> = (0..15).flat_map(|i| (0..15).map(move |j| (i, j))).collect();
                        order.sort_by_key(|(i, j)| i + j);
                        order.into_iter().map(|(i, j)| place(i, j)).find(|c| free(under(rect(*c, iso_size)), &three))
                    };
                    let Some(iso) = iso else { continue };
                    let a = Arranged { front, top, side, iso, table: table.map_or(DVec2::ZERO, |t| DVec2::new(t.0.x, t.1.y)) };
                    // The front view low and left, wide gaps.
                    let cost = (at - lo).length() - gap * 2.0;
                    if best.is_none_or(|b| cost < b.0) {
                        best = Some((cost, a));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
    }
    best.map(|b| b.1)
}

/// The standard views of a new drawing beside a table of this size (zero:
/// none), nothing on anything else, at the largest usual scale at which that
/// goes, with room for so many balloons. False: the table would make the
/// views too small, and is left out.
fn tidy(dwg: &mut Dwg, cad: &Cad, table: DVec2, balloons: usize) -> bool {
    let alone = largest(dwg, cad, DVec2::ZERO, balloons);
    let with = if table == DVec2::ZERO { None } else { largest(dwg, cad, table, balloons) };
    let keeps = with.is_some_and(|w| alone.is_none_or(|a| w.0.0 / w.0.1 >= a.0.0 / a.0.1 * 0.39));
    let Some((scale, a)) = (if keeps { with } else { alone }) else { return false };
    let k = scale.0 / scale.1;
    let sheet = dwg.d.sheet_mut();
    sheet.scale = scale;
    for (w, at) in sheet.views.iter_mut().zip([a.front, a.top, a.side, a.iso]) {
        w.pos = at - extent(cad, w.right, w.up).1 * k;
    }
    sheet.settle();
    if keeps {
        ui::put_table(dwg, a.table);
    }
    keeps
}

/// The largest usual scale at which the four standard views go on the sheet
/// beside such a table, and where everything is then.
fn largest(dwg: &Dwg, cad: &Cad, table: DVec2, balloons: usize) -> Option<((f64, f64), Arranged)> {
    let third = dwg.d.sheet().third_angle;
    let paper = dwg.d.sheet().paper.size();
    let block = ui::block_box(dwg.d.sheet());
    let views = dwg.d.sheet().views.clone();
    let [f, t, s, i] = &views[..] else { return None };
    let size = |w: &View| extent(cad, w.right, w.up).0;
    let (f, t, s, i) = (size(f), size(t), size(s), size(i));
    all_scales().find_map(|k| {
        let n = k.0 / k.1;
        arrange(paper, block, &Sizes { front: f * n, top: t * n, side: s * n, iso: i * n, table, balloons }, third).map(|a| (k, a))
    })
}

/// A larger sheet if the views would be tiny beside the table: the first on
/// which the model is some 90 mm long, A2 at most.
fn grow(dwg: &mut Dwg, cad: &Cad, table: DVec2, balloons: usize) {
    let long = dwg.d.sheet().views.iter().map(|w| extent(cad, w.right, w.up).0.max_element()).fold(0.0, f64::max);
    let papers: &[Paper] = match dwg.d.sheet().paper {
        Paper::A4 | Paper::A4Portrait => &[Paper::A3, Paper::A2],
        Paper::A3 => &[Paper::A2],
        Paper::Letter | Paper::LetterPortrait => &[Paper::Tabloid],
        _ => &[],
    };
    for next in papers {
        if largest(dwg, cad, table, balloons).is_some_and(|(k, _)| long * k.0 / k.1 >= 90.0) {
            break;
        }
        dwg.d.sheet_mut().refit(|s| s.paper = *next);
    }
}

/// The language of a new drawing: that of the interface.
fn language_now() -> String {
    match crate::prefs::get().language {
        0 => String::new(),
        l => crate::lang::ALL[l as usize % crate::lang::ALL.len()].1.to_string(),
    }
}

/// The geometry of the sheet's views, for about as long as a frame may take:
/// how many of them are done of how many.
pub fn ahead(cad: &mut Cad, kernel: &Kernel) -> (usize, usize) {
    let Some(mut dwg) = cad.drawing.take() else { return (0, 0) };
    let r = dwg.refresh_for(cad, kernel, Some(bevy::platform::time::Instant::now()));
    cad.drawing = Some(dwg);
    r
}

/// File > Make Drawing from Part, or back to the one there is.
pub fn make(cad: &mut Cad) {
    leave_part(cad);
    if cad.drawing.is_none() {
        if cad.out.bodies.is_empty() {
            cad.set_status("There is no body to draw yet.");
            return;
        }
        let mut dwg = Dwg::new(Drawing::new(&cad.doc.name));
        let p = crate::prefs::get();
        dwg.d.text = p.text;
        dwg.d.decimals = cad.units().decimals as u32;
        dwg.d.language = language_now();
        // As Options say, or as is usual for the language.
        let third = match p.projection {
            1 => false,
            2 => true,
            _ => words::third_angle(&dwg.d.language),
        };
        let sheet = dwg.d.sheet_mut();
        sheet.third_angle = third;
        sheet.paper = *Paper::ALL.get(p.paper as usize).unwrap_or(&Paper::A4);
        // A large model on a small sheet comes out tiny: the next size up.
        let bigger = match sheet.paper {
            Paper::A4 => Some(Paper::A3),
            Paper::Letter => Some(Paper::Tabloid),
            _ => None,
        };
        if let Some(b) = bigger {
            let (front, _) = extent(cad, DVec3::X, DVec3::Y);
            let k = fit_scale(cad, sheet.paper.size());
            if front.max_element() * k.0 / k.1 < 50.0 {
                sheet.paper = b;
            }
        }
        dwg.d.sheet_mut().title.date = platform::today();
        pictures::begin(&mut dwg.d);
        standard_views(&mut dwg, cad, true);
        dwg.dirty = true;
        cad.drawing = Some(Box::new(dwg));
    }
    cad.in_drawing = true;
    cad.set_status("");
}

/// Finish what is being edited in the part.
fn leave_part(cad: &mut Cad) {
    if cad.pm.is_some() {
        cad.pm_from_sketch = None;
        commands::cancel_pm(cad);
    }
    if cad.sketch.is_some() {
        commands::exit_sketch(cad, true);
    }
    cad.selection.clear();
    cad.context_menu = None;
    cad.shortcut_bar = None;
}

/// A drawing file that was asked for is here.
pub fn opened(cad: &mut Cad, file: platform::Opened) {
    match file.text.and_then(|s| Drawing::unpack_all(&s)) {
        Ok((mut d, snapshot, assembly, copies)) => {
            commands::fresh_doc(cad);
            if file.path.is_none() {
                d.name = mendy_document::files::stem(&file.name).to_string();
            }
            if let Some(a) = assembly {
                let dir = file.path.as_deref().and_then(|p| p.parent()).map(PathBuf::from);
                crate::assembly::install_for_drawing(cad, a, d.part_path.clone(), dir.as_deref());
                let mut dwg = Dwg::new(d);
                dwg.copies = copies.into_iter().collect();
                dwg.path = file.path;
                cad.drawing = Some(Box::new(dwg));
                cad.in_drawing = true;
                cad.recent_note = true;
                cad.opening = true;
                return;
            }
            // The part itself, if it is still there: it may have changed since.
            let mut places: Vec<PathBuf> = d.part_path.iter().map(PathBuf::from).collect();
            if let Some(dir) = file.path.as_ref().and_then(|p| p.parent()) {
                places.push(mendy_document::files::in_folder(dir, &snapshot.name, mendy_document::files::Kind::Part));
            }
            let found = places.into_iter().find_map(|p| Some((Document::from_json(&std::fs::read_to_string(&p).ok()?).ok()?, p)));
            match found {
                Some((mut doc, p)) => {
                    crate::bodies::refresh(&mut doc, p.parent(), 0);
                    cad.doc = doc;
                    cad.path = Some(p);
                }
                None => {
                    cad.doc = snapshot;
                    cad.set_status("The part was not found; the copy in the drawing is used.");
                }
            }
            let mut dwg = Dwg::new(d);
            dwg.copies = copies.into_iter().collect();
            dwg.path = file.path;
            cad.drawing = Some(Box::new(dwg));
            cad.in_drawing = true;
            cad.recent_note = true;
            cad.needs_rebuild = true;
            cad.opening = true;
        }
        Err(e) => cad.set_status(format!("Open failed: {e}")),
    }
}

/// A Bill of Materials (or of bodies) and balloons on the sheet in front. How
/// many balloons had no room: then there are none.
pub fn bill_of_materials(cad: &mut Cad, kernel: &Kernel, balloons: bool) -> usize {
    let Some(mut dwg) = cad.drawing.take() else { return 0 };
    // The table goes where no view is: the views must be worked out first.
    dwg.refresh(cad, kernel);
    let without = ui::add_bodies(&mut dwg, cad, true, balloons, true);
    cad.drawing = Some(dwg);
    without
}

/// The same for a drawing just made: the views are placed anew so that the
/// table has its room, or it goes on a sheet of its own. The name of that
/// sheet, if there is one, and how many balloons had no room (then there are
/// none). `any_paper`: nobody asked for this size of sheet.
pub fn bill_of_materials_fitted(cad: &mut Cad, kernel: &Kernel, any_paper: bool, balloons: bool) -> (Option<String>, usize) {
    let Some(mut dwg) = cad.drawing.take() else { return (None, 0) };
    dwg.refresh(cad, kernel);
    let (size, all) = ui::table_size(&dwg, cad);
    let mut balloons = if balloons { all } else { 0 };
    if any_paper {
        grow(&mut dwg, cad, size, balloons);
    }
    // So many that no sheet of this size has room for them.
    let mut without = 0;
    if balloons > 0 && largest(&dwg, cad, DVec2::ZERO, balloons).is_none() {
        without = std::mem::take(&mut balloons);
    }
    let fits = tidy(&mut dwg, cad, size, balloons);
    dwg.refresh(cad, kernel);
    let mut own = None;
    if !fits {
        let first = dwg.d.sheet().clone();
        let mut s = Sheet::new(&format!("Sheet{}", dwg.d.sheets.len() + 1));
        (s.paper, s.third_angle, s.title, s.scale, s.format) = (first.paper, first.third_angle, first.title.clone(), first.scale, first.format.clone());
        let paper = s.paper.size();
        let front = dwg.d.active;
        own = Some(s.name.clone());
        dwg.d.sheets.push(s);
        dwg.d.active = dwg.d.sheets.len() - 1;
        ui::put_table(&mut dwg, DVec2::new(14.0, paper.y - 14.0));
        // A long one is split, and goes on on further sheets.
        if let [layout::Owner::Item(id)] = dwg.sel[..] {
            let more = split::over_sheets(&mut dwg, cad, id);
            own = own.map(|n: String| std::iter::once(n).chain(more).collect::<Vec<_>>().join(", "));
        }
        dwg.d.active = front;
    }
    if balloons > 0 {
        without = ui::add_bodies(&mut dwg, cad, false, true, true);
    }
    cad.drawing = Some(dwg);
    (own, without)
}

/// The rows of the Bill of Materials of the sheet in front: item number,
/// part number, description, material, quantity.
pub fn bom_rows(cad: &Cad) -> Vec<[String; 5]> {
    let Some(dwg) = cad.drawing.as_ref() else { return vec![] };
    let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
    layout::bodies(&src)
        .into_iter()
        .enumerate()
        .filter_map(|(n, (b, count))| {
            let l = cad.out.labels.get(b)?;
            let (number, description, material) = layout::bom_row(&src, l);
            Some([(n + 1).to_string(), number, description, material, count.to_string()])
        })
        .collect()
}

/// The assembly drawn, if it is one.
pub fn live_asm(cad: &Cad) -> Option<&mendy_document::assembly::Assembly> {
    cad.asm.as_ref().filter(|a| a.editing.is_none()).map(|a| &a.a)
}

pub fn save(cad: &mut Cad, save_as: bool) {
    let Some(mut dwg) = cad.drawing.take() else { return };
    dwg.d.part_path = cad.path.as_ref().map(|p| p.to_string_lossy().into_owned());
    // The other models go along, those still shown.
    dwg.d.used_models();
    dwg.d.used_pictures();
    let copies = dwg.model_copies();
    let assembly = cad.asm.as_ref().filter(|a| a.editing.is_none()).map(|a| a.a.clone());
    let json = |d: &Drawing, cad: &Cad| d.pack_all(&cad.doc, assembly.as_ref(), copies.clone());
    // The browser keeps it (see stored); Save As asks the name first.
    if platform::WEB {
        if save_as {
            crate::stored::ask_name(&dwg.d.name);
        } else {
            let name = format!("{}.{EXT}", dwg.d.name);
            crate::stored::put(&name, &json(&dwg.d, cad));
            cad.set_status(format!("Saving {name}…"));
            dwg.dirty = false;
        }
        cad.drawing = Some(dwg);
        return;
    }
    let path = match (&dwg.path, save_as) {
        (Some(p), false) => Some(p.clone()),
        _ => platform::save_path("Mendy CAD Drawing", EXT, &dwg.d.name),
    };
    if let Some(path) = path {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            dwg.d.name = stem.to_string();
        }
        let shot = dwg.shot(cad);
        let text = crate::preview::with(&json(&dwg.d, cad), &shot, &path);
        match crate::platform::write_atomic(&path, &text) {
            Ok(()) => {
                crate::preview::saved(cad, &shot, &path, &text);
                cad.set_status(format!("Saved {}", path.display()));
                dwg.path = Some(path);
                dwg.dirty = false;
                cad.recent_note = true;
            }
            Err(e) => cad.set_status(format!("Save failed: {e}")),
        }
    }
    cad.drawing = Some(dwg);
    // Dimensions changed here belong to the part.
    if cad.dirty_file && cad.path.is_some() && cad.drawing.as_ref().is_some_and(|d| !d.dirty) {
        commands::save_doc(cad, false);
    }
}

/// May the drawing go? Asks about unsaved changes.
pub fn confirm(cad: &mut Cad, next: crate::prompt::Next) -> bool {
    let Some(name) = cad.drawing.as_ref().filter(|d| d.dirty).map(|d| d.d.name.clone()) else { return true };
    match crate::prompt::ask(cad, &format!("the drawing {name}"), next) {
        platform::Answer::Save => {
            save(cad, false);
            cad.drawing.as_ref().is_none_or(|d| !d.dirty)
        }
        platform::Answer::Discard => true,
        platform::Answer::Cancel => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Pdf,
    Print,
    Dxf,
}

fn export(dwg: &mut Dwg, cad: &mut Cad, kernel: &Kernel, what: Output) {
    let pages = dwg.pages(cad, kernel);
    let (bytes, ext, label) = match what {
        Output::Dxf => (plot::dxf(&pages[dwg.d.active.min(pages.len() - 1)]).into_bytes(), "dxf", "DXF"),
        _ => (plot::pdf(&pages), "pdf", "PDF"),
    };
    let file = format!("{}.{ext}", dwg.d.name);
    if what == Output::Print {
        match platform::show_pdf(&file, &bytes) {
            Ok(()) => cad.set_status("Print it from the PDF viewer, at 100 % (actual size)."),
            Err(e) => cad.set_status(format!("Print failed: {e}")),
        }
        return;
    }
    if platform::WEB {
        platform::download(&file, &bytes);
        cad.set_status(format!("Downloaded {file}"));
        return;
    }
    let Some(p) = platform::save_path(label, ext, &dwg.d.name) else { return };
    match crate::platform::write_atomic(&p, bytes) {
        Ok(()) => cad.set_status(format!("Exported {}", p.display())),
        Err(e) => cad.set_status(format!("Export failed: {e}")),
    }
}

/// The title block of the sheet, as a file for other drawings.
fn save_format(dwg: &Dwg, cad: &mut Cad) {
    let json = format_to_json(&dwg.d);
    if platform::WEB {
        platform::download(&format!("{}.{FORMAT_EXT}", dwg.d.name), json.as_bytes());
        return;
    }
    let Some(p) = platform::save_path("Sheet Format", FORMAT_EXT, &dwg.d.name) else { return };
    match crate::platform::write_atomic(&p, json) {
        Ok(()) => cad.set_status(format!("Saved {}", p.display())),
        Err(e) => cad.set_status(format!("Save failed: {e}")),
    }
}

pub fn format_opened(cad: &mut Cad, file: platform::Opened) {
    let read = file.text.and_then(|s| format_from_json(&s));
    match read {
        Ok(f) => {
            if let Some(dwg) = &mut cad.drawing {
                let before = dwg.d.clone();
                dwg.d.take_format(f, None, true);
                dwg.edit_format(false);
                dwg.fit = true;
                dwg.undo.push(before);
                dwg.redo.clear();
                dwg.dirty = true;
            }
        }
        Err(e) => cad.set_status(format!("Open failed: {e}")),
    }
}

#[cfg(test)]
mod arranging {
    use super::*;

    /// All of it on the paper, and nothing on anything else.
    fn check(paper: DVec2, z: &Sizes, third: bool, block: Rect2) -> bool {
        let Some(a) = arrange(paper, Some(block), z, third) else { return false };
        let r = |c: DVec2, s: DVec2| (c - s / 2.0, c + s / 2.0);
        let mut all = vec![block, r(a.front, z.front), r(a.top, z.top), r(a.side, z.side), r(a.iso, if z.balloons == 0 { z.iso } else { oval(z.iso, z.balloons) * 2.0 })];
        if z.table != DVec2::ZERO {
            all.push((a.table - DVec2::Y * z.table.y, a.table + DVec2::X * z.table.x));
        }
        for i in 0..all.len() {
            assert!(all[i].0.min_element() >= 5.0 && all[i].1.x <= paper.x - 5.0 && all[i].1.y <= paper.y - 5.0, "{i} is off the sheet: {:?}", all[i]);
            for j in 0..i {
                assert!(apart(all[i], all[j], 0.0), "{i} on {j}: {:?} {:?}", all[i], all[j]);
            }
        }
        // In line with the front view.
        assert!((a.top.x - a.front.x).abs() < 1e-9 && (a.side.y - a.front.y).abs() < 1e-9);
        true
    }

    #[test]
    fn a_long_pipe_line_and_its_table() {
        // 4 m long, 1.5 m high, 0.5 m deep, 18 rows, on A3.
        let paper = DVec2::new(420.0, 297.0);
        let block = (DVec2::new(230.0, 10.0), DVec2::new(410.0, 60.0));
        let table = DVec2::new(170.0, 114.0);
        for third in [true, false] {
            for (size, with) in [(DVec3::new(4000.0, 1500.0, 500.0), true), (DVec3::new(300.0, 300.0, 300.0), true), (DVec3::new(200.0, 3000.0, 200.0), true), (DVec3::new(4000.0, 60.0, 60.0), false)] {
                let sizes = |k: f64| {
                    let iso = DVec2::new((size.x + size.z) * 0.7072, size.y * 0.8166 + (size.x + size.z) * 0.4083);
                    Sizes { front: DVec2::new(size.x, size.y) * k, top: DVec2::new(size.x, size.z) * k, side: DVec2::new(size.z, size.y) * k, iso: iso * k, table: if with { table } else { DVec2::ZERO }, balloons: if with { 18 } else { 0 } }
                };
                let k = SCALES.iter().find(|k| check(paper, &sizes(k.0 / k.1), third, block)).unwrap_or_else(|| panic!("no scale for {size}"));
                // (Not so small that nothing is seen.)
                assert!(size.max_element() * k.0 / k.1 >= 38.0, "{size} at {k:?}");
            }
        }
    }

    /// Issue #70: the isometric view of a long model left the sheet. Issue
    /// #76: models that need a scale smaller than 1:500 did.
    #[test]
    fn the_standard_views_stay_on_the_sheet() {
        let mut bad = vec![];
        for size in [[900.0, 63.0, 63.0], [3000.0, 63.0, 63.0], [6000.0, 63.0, 63.0], [63.0, 900.0, 63.0], [63.0, 63.0, 900.0], [63.0, 63.0, 6000.0], [63.0, 3000.0, 63.0], [100.0, 60.0, 20.0], [50.0, 50.0, 50.0], [300.0, 300.0, 5.0], [300.0, 5.0, 300.0], [20.0, 200.0, 200.0], [1200.0, 400.0, 100.0], [76800.0, 4000.0, 126000.0], [126000.0, 4000.0, 76800.0], [153600.0, 4000.0, 252000.0], [300000.0, 4000.0, 300000.0], [5e7, 2e7, 1e7]] {
            for paper in Paper::ALL {
                for third in [true, false] {
                    let mut cad = Cad::default();
                    cad.out.bbox = Some((DVec3::ZERO, DVec3::from_array(size)));
                    let mut dwg = Dwg::new(Drawing::new("t"));
                    dwg.d.sheet_mut().paper = paper;
                    dwg.d.sheet_mut().third_angle = third;
                    standard_views(&mut dwg, &cad, true);
                    let sheet = dwg.d.sheet();
                    let (k, room) = (sheet.scale.0 / sheet.scale.1, sheet.paper.size());
                    let mut all: Vec<Rect2> = sheet.views.iter().map(|w| {
                        let (s, c) = extent(&cad, w.right, w.up);
                        (w.pos + (c - s / 2.0) * k, w.pos + (c + s / 2.0) * k)
                    }).collect();
                    assert_eq!(all.len(), 4);
                    let what = format!("{size:?} on {paper:?}, third angle {third}, scale {:?}", sheet.scale);
                    for (i, r) in all.iter().enumerate() {
                        if r.0.min_element() < 10.0 || (room - r.1).min_element() < 10.0 {
                            bad.push(format!("{what}: view {i} leaves the frame: {r:?}"));
                        }
                    }
                    all.extend(ui::block_box(sheet));
                    for i in 0..all.len() {
                        for j in 0..i {
                            if !apart(all[i], all[j], 0.0) {
                                bad.push(format!("{what}: {i} lies on {j}"));
                            }
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} places: {bad:#?}", bad.len());
    }
}
