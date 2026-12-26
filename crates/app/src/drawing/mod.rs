//! Drawings: the document that is open, its views, files and printing.

pub mod ai;
mod format;
pub mod layout;
pub mod models;
mod palette;
pub mod ui;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use mendy_document::drawing::*;
use mendy_document::plot;
use mendy_document::*;
use mendy_kernel::Kernel;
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
    undo: Vec<Drawing>,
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
    views: Views,
    keys: HashMap<u32, String>,
    laid: Option<(Drawing, u64, Arc<Laid>)>,
    mass: Option<(u64, f64)>,
    /// Value of a dimension of the part that is being typed.
    typing: Option<(u32, String)>,
    /// Edit Sheet Format is on.
    format: bool,
    /// The text of the chosen note wants the keyboard.
    focus: bool,
    /// The Task Pane's View Palette.
    palette: palette::Palette,
    /// The other models, by their number (see [`Drawing::models`]); and
    /// those chosen in the View Palette but not yet put on a sheet.
    models: HashMap<u32, models::Model>,
    /// Copies of them from the drawing's file, until they are read.
    copies: HashMap<u32, Document>,
    /// `out_version` when they were last compared with where they live.
    synced: u64,
    /// The model of the view the View tool places.
    view_model: u32,
}

impl Dwg {
    /// Begin or end Edit Sheet Format.
    fn edit_format(&mut self, on: bool) {
        self.set_tool(Tool::Select);
        self.sel.clear();
        self.drag = None;
        if on && self.d.sheet().format.is_none() {
            let list = self.d.sheet().standard_format();
            let list = list.into_iter().map(|(pos, kind)| Item { id: self.d.new_id(), view: None, pos, kind }).collect();
            self.d.sheet_mut().format = Some(list);
        }
        if on {
            self.d.sheet_mut().title.shown = true;
        }
        self.format = on;
        self.laid = None;
    }

    pub fn new(d: Drawing) -> Dwg {
        Dwg { d, path: None, dirty: false, undo: vec![], redo: vec![], pending: None, tool: Tool::Select, tab: Tab::Drawing, clicks: vec![], on: None, line_done: false, picks: vec![], sel: vec![], series: None, style: LineStyle::Thin, zoom: 3.0, middle: DVec2::ZERO, fit: true, drag: None, views: HashMap::new(), keys: HashMap::new(), laid: None, mass: None, typing: None, format: false, focus: false, palette: Default::default(), models: HashMap::new(), copies: HashMap::new(), synced: u64::MAX, view_model: 0 }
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
    fn refresh(&mut self, cad: &Cad, kernel: &Kernel) {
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
            let key = format!("{:?} {:?} {:?} {:?} {} {} {} {:?}", w.right, w.up, cut.as_ref().map(|c| (c.0.right, c.0.up, &c.1)), depth, w.explode, w.model, version, hidden);
            if self.keys.get(&w.id) == Some(&key) {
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

    fn laid(&mut self, cad: &Cad, kernel: &Kernel) -> Arc<Laid> {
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

/// The largest usual scale at which the standard views fit on paper of this size.
fn fit_scale(cad: &Cad, size: DVec2) -> f64 {
    let (front, _) = extent(cad, DVec3::X, DVec3::Y);
    let (top, _) = extent(cad, DVec3::X, -DVec3::Z);
    let (wide, high) = (front.x + top.y, front.y + top.y);
    let (room_x, room_y) = (size.x - 90.0, size.y - 110.0);
    // Room is left between the views for their dimensions.
    SCALES.iter().map(|s| s.0 / s.1).find(|k| wide * k + 25.0 <= room_x && high * k + 15.0 <= room_y).unwrap_or(1.0 / 500.0)
}

/// Front, top and right views (and an isometric one), at a scale that fits.
fn standard_views(dwg: &mut Dwg, cad: &Cad, iso: bool) {
    let third = dwg.d.sheet().third_angle;
    let size = dwg.d.sheet().paper.size();
    let (front, fc) = extent(cad, DVec3::X, DVec3::Y);
    let (top, _) = extent(cad, DVec3::X, -DVec3::Z);
    let (wide, high) = (front.x + top.y, front.y + top.y);
    let (room_x, room_y) = (size.x - 90.0, size.y - 110.0);
    let k = fit_scale(cad, size);
    if let Some(s) = SCALES.iter().find(|s| (s.0 / s.1 - k).abs() < 1e-12) {
        dwg.d.sheet_mut().scale = *s;
    } else {
        dwg.d.sheet_mut().scale = (1.0, 500.0);
    }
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
        let (_, c) = extent(cad, r, u);
        let pos = DVec2::new(size.x - 22.0 - front.x.max(top.y) * k * 0.75, size.y - 22.0 - front.y.max(top.y) * k * 0.75) - c * k;
        let mut w = dwg.d.new_view(ViewKind::Model, None, r, u, pos);
        w.style = Display::HiddenRemoved;
        dwg.d.sheet_mut().views.push(w);
    }
    dwg.d.sheet_mut().settle();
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
        let sheet = dwg.d.sheet_mut();
        sheet.third_angle = p.third_angle;
        sheet.paper = *Paper::ALL.get(p.paper as usize).unwrap_or(&Paper::A4);
        // A large model on a small sheet comes out tiny: the next size up.
        let bigger = match sheet.paper {
            Paper::A4 => Some(Paper::A3),
            Paper::Letter => Some(Paper::Tabloid),
            _ => None,
        };
        if let Some(b) = bigger {
            let (front, _) = extent(cad, DVec3::X, DVec3::Y);
            if front.max_element() * fit_scale(cad, sheet.paper.size()) < 50.0 {
                sheet.paper = b;
            }
        }
        dwg.d.sheet_mut().title.date = platform::today();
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

/// A Bill of Materials (or of bodies) and balloons on the sheet in front.
pub fn bill_of_materials(cad: &mut Cad, kernel: &Kernel) -> bool {
    let Some(mut dwg) = cad.drawing.take() else { return false };
    // The table goes where no view is: the views must be worked out first.
    dwg.refresh(cad, kernel);
    ui::add_bodies(&mut dwg, cad, true);
    cad.drawing = Some(dwg);
    true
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
    let sheet = dwg.d.sheet();
    let json = format_to_json(sheet);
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
        Ok((paper, title, format)) => {
            if let Some(dwg) = &mut cad.drawing {
                let before = dwg.d.clone();
                let format = format.map(|f| f.into_iter().map(|i| Item { id: dwg.d.new_id(), view: None, ..i }).collect());
                let sheet = dwg.d.sheet_mut();
                sheet.paper = paper;
                sheet.title = title;
                sheet.format = format;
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
