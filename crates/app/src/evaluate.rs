//! Evaluate tab: Measure, Mass Properties, Section View, Interference,
//! Check, Draft and Thickness Analysis, Performance.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32};
use mendy_document::extra::{DEFAULT_DENSITY, MATERIALS};
use mendy_document::*;
use mendy_kernel::extra::{Clash, Doing, Progress, STOPPED};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, mpsc};
use mendy_kernel::{Cut, EdgeInfo, FaceInfo, Kernel, RenderMesh};

use crate::scene::fmt_mm;
use crate::state::{Cad, Sel};
use crate::ui::num_field;

pub struct Section {
    pub plane: StdPlane,
    /// A plane or flat face picked in place of Front, Top or Right: its name
    /// and frame.
    pub picked: Option<(String, Frame)>,
    /// The selection last taken as the plane, so it is taken once.
    taken: Option<Sel>,
    pub offset: f64,
    /// Turned about the plane's own X, then Y axis, in degrees (SolidWorks:
    /// X Rotation, Y Rotation).
    pub rot_x: f64,
    pub rot_y: f64,
    pub flip: bool,
    pub dialog: bool,
    /// What is left, and the color of each of its triangles (none: the color
    /// of the part).
    pub cut: Cut,
    pub colors: Vec<[f32; 4]>,
    /// The hatching of the faces of the cut, and whether it lies on something
    /// dark.
    pub hatch: Vec<([Vec3; 2], bool)>,
    /// What is cut away, if it is to be seen, with its colors.
    pub rest: Option<(Cut, Vec<[f32; 4]>)>,
    /// The arrow being dragged: where it was grabbed, along it (mm).
    pub drag: Option<f64>,
    /// The arrow is under the mouse or held.
    pub hot: bool,
    key: String,
    rest_key: String,
    /// The last cut took long: while the arrow is dragged, no second one.
    slow: bool,
    error: Option<String>,
}

/// `v` turned by `deg` about the unit axis `k`.
fn turned(v: DVec3, k: DVec3, deg: f64) -> DVec3 {
    let (s, c) = deg.to_radians().sin_cos();
    v * c + k.cross(v) * s + k * k.dot(v) * (1.0 - c)
}

impl Section {
    fn new() -> Section {
        Section { plane: StdPlane::Front, picked: None, taken: None, offset: 0.0, rot_x: 0.0, rot_y: 0.0, flip: false, dialog: true, cut: Cut::default(), colors: vec![], hatch: vec![], rest: None, drag: None, hot: false, key: String::new(), rest_key: String::new(), slow: false, error: None }
    }

    /// The plane before the offset and the reverse: the one chosen, turned.
    pub fn base(&self) -> Frame {
        let f = self.picked.as_ref().map_or_else(|| self.plane.frame(), |p| p.1);
        let (x, y) = (f.x.normalize(), f.y.normalize());
        let y = turned(y, x, self.rot_x);
        let x = turned(x, y, self.rot_y);
        Frame { origin: f.origin, x, y }
    }

    /// What lies on the normal side of this plane is cut away.
    pub fn frame(&self) -> Frame {
        let b = self.base();
        let origin = b.origin + b.normal() * self.offset;
        if self.flip {
            Frame { origin, x: b.x, y: -b.y }
        } else {
            Frame { origin, ..b }
        }
    }

    /// The plane as shown: its center (the model's middle, on the plane), and
    /// the half size of the square drawn.
    pub fn shown(&self, cad: &Cad) -> (DVec3, f64) {
        let f = self.frame();
        let mid = cad.out.bbox.map_or(f.origin, |(lo, hi)| (lo + hi) * 0.5);
        let n = f.normal();
        (mid - n * n.dot(mid - f.origin), cad.model_extent() as f64 * 0.5)
    }

    pub fn removed(&self, p: DVec3) -> bool {
        let f = self.frame();
        f.normal().dot(p - f.origin) > 1e-6
    }
}

/// The face of the model that a face of a cut model is of, among those of its
/// body; none for a face of the cut itself.
fn face_of(f: &FaceInfo, all: &[FaceInfo], body: &[usize]) -> Option<usize> {
    let alike = |g: &FaceInfo| {
        f.planar == g.planar && if f.planar {
            f.normal.dot(g.normal) > 0.99999 && (f.center - g.center).dot(g.normal).abs() < 1e-4
        } else {
            match (f.axis, g.axis) {
                (Some((o, d)), Some((p, e))) => f.cone == g.cone && d.dot(e).abs() > 0.99999 && (o - p).cross(e).length() < 1e-3 && (f.cone || f.radius.zip(g.radius).is_none_or(|(a, b)| (a - b).abs() < 1e-4)),
                (None, None) => f.ball.zip(g.ball).is_none_or(|(a, b)| a.distance(b) < 1e-3),
                _ => false,
            }
        }
    };
    body.iter().copied().filter(|i| alike(&all[*i])).min_by(|a, b| all[*a].center.distance(f.center).total_cmp(&all[*b].center.distance(f.center)))
}

/// Which faces of the model each face of a cut one is of, and for each piece
/// of it the body's own color: that of its largest face.
fn faces_of(cad: &Cad, cut: &Cut) -> Vec<Option<usize>> {
    let mut of: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for (i, f) in cad.out.faces.iter().enumerate() {
        of.entry(f.solid).or_default().push(i);
    }
    cut.faces.iter().map(|f| face_of(f, &cad.out.faces, of.get(cut.of.get(f.solid)?)?)).collect()
}

/// The colors of the model on a cut of it, those of its appearances among
/// them, one for each triangle. None if it is all of the part's color.
fn cut_colors(cad: &Cad, cut: &Cut, faces: &[Option<usize>]) -> Vec<[f32; 4]> {
    let mesh = &cad.out.mesh;
    let tinted = !cad.tint.is_empty() && cad.tint.len() == mesh.tri_face.len();
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array();
    let mut face: Vec<Option<[f32; 4]>> = (0..cad.out.faces.len()).map(|i| cad.looks.of(i).map(|a| linear(a.color))).collect();
    if !tinted && face.iter().all(|c| c.is_none()) {
        return vec![];
    }
    if tinted {
        for (f, c) in mesh.tri_face.iter().zip(&cad.tint) {
            if let Some(x) = face.get_mut(*f) {
                x.get_or_insert(*c);
            }
        }
    }
    let plain = linear(cad.doc.color);
    face.iter_mut().for_each(|c| { c.get_or_insert(plain); });
    let mut body: std::collections::HashMap<usize, (f64, [f32; 4])> = Default::default();
    for (f, c) in cad.out.faces.iter().zip(&face) {
        if let Some(c) = c {
            let b = body.entry(f.solid).or_insert((-1.0, *c));
            if f.area > b.0 {
                *b = (f.area, *c);
            }
        }
    }
    let color = |i: usize| -> [f32; 4] {
        faces.get(i).copied().flatten().and_then(|g| face[g]).or_else(|| body.get(cut.of.get(cut.faces.get(i)?.solid)?).map(|b| b.1)).unwrap_or([0.6, 0.6, 0.6, 1.0])
    };
    let of: Vec<[f32; 4]> = (0..cut.faces.len()).map(color).collect();
    cut.mesh.tri_face.iter().map(|f| of.get(*f).copied().unwrap_or([0.6, 0.6, 0.6, 1.0])).collect()
}

/// Hatching: lines `step` apart in the plane `f`, over triangles of it, each
/// with the number of the body it is of. Bodies beside each other lean the
/// other way, and those after them lie closer.
fn hatching(f: &Frame, step: f64, tris: &[(usize, [DVec3; 3])]) -> Vec<(usize, [Vec3; 2])> {
    const LEAN: [f64; 4] = [45.0, 135.0, 30.0, 150.0];
    let (x, y) = (f.x.normalize(), f.y.normalize());
    let mut lines: std::collections::BTreeMap<(usize, i64), Vec<[f64; 2]>> = Default::default();
    let way = |body: usize| {
        let (s, c) = LEAN[body % 4].to_radians().sin_cos();
        (x * c + y * s, y * c - x * s, step * if body % 4 > 1 { 0.7 } else { 1.0 })
    };
    for (body, t) in tris {
        let (along, over, step) = way(*body);
        let p = t.map(|p| ((p - f.origin).dot(along), (p - f.origin).dot(over)));
        let (lo, hi) = p.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p.1), m.1.max(p.1)));
        for k in (lo / step).ceil() as i64..=(hi / step).floor() as i64 {
            let v = k as f64 * step;
            let mut at: Vec<f64> = (0..3).filter_map(|i| { let (a, b) = (p[i], p[(i + 1) % 3]); ((a.1 < v) != (b.1 < v)).then(|| a.0 + (b.0 - a.0) * (v - a.1) / (b.1 - a.1)) }).collect();
            at.sort_by(f64::total_cmp);
            if let [a, .., b] = at[..] {
                lines.entry((*body, k)).or_default().push([a, b]);
            }
        }
    }
    let mut out = vec![];
    for ((body, k), mut v) in lines {
        let (along, over, step) = way(body);
        v.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // Pieces that touch are one line.
        let mut runs: Vec<[f64; 2]> = vec![];
        for [a, b] in v {
            match runs.last_mut() {
                Some(l) if a <= l[1] + step * 1e-3 => l[1] = l[1].max(b),
                _ => runs.push([a, b]),
            }
        }
        out.extend(runs.into_iter().filter(|r| r[1] - r[0] > step * 1e-3).map(|r| (body, r.map(|u| (f.origin + along * u + over * (k as f64 * step)).as_vec3()))));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Colors {
    Draft,
    Thickness,
    Zebra,
    Curvature,
}

/// Equation Driven Curve: parametric, its x as well, and angles in degrees.
#[derive(Clone, Debug, Default)]
pub struct CurveMore {
    pub parametric: bool,
    pub fx: String,
    pub degrees: bool,
}

pub struct Eval {
    pub measure: bool,
    pub points: Vec<DVec3>,
    pub section: Option<Section>,
    pub clash: bool,
    clashes: Option<(u64, Result<Vec<Clash>, String>)>,
    /// Interferences of fasteners in a folder of their own, as SolidWorks'
    /// Create fasteners folder.
    pub fasteners_folder: bool,
    /// Clearance Verification: shown, the least clearance, and what was found.
    pub clearance: bool,
    pub clearance_min: f64,
    gaps: Option<(u64, f64, Result<Vec<mendy_kernel::extra::Gap>, String>)>,
    /// Compare Documents: the other part, before and after it is built.
    pub compare_with: Option<(String, mendy_document::Document)>,
    pub compared: Option<(String, Result<mendy_kernel::extra::Difference, String>)>,
    pub check: bool,
    checked: Option<(u64, Vec<String>)>,
    pub perf: bool,
    pub colors: Option<Colors>,
    /// One color per triangle of the model.
    pub tri_colors: Vec<[f32; 4]>,
    color_key: String,
    color_note: String,
    pull: StdAxis,
    draft_deg: f64,
    thin: f64,
    /// Zebra Stripes: how many across a half turn of the normal.
    stripes: f64,
    /// Bumped when the shown mesh changes without a rebuild.
    pub version: u64,
    /// Checks going on, on other threads.
    clash_job: Option<Job<Result<Vec<Clash>, String>>>,
    gap_job: Option<(f64, Job<Result<Vec<mendy_kernel::extra::Gap>, String>>)>,
    check_job: Option<Job<Result<Vec<String>, String>>>,
    compare_job: Option<(String, Job<Result<mendy_kernel::extra::Difference, String>>)>,
    /// Thickness Analysis: the key of what it works out, and the colors and
    /// the thinnest place it finds.
    thick_job: Option<(String, Job<(Vec<[f32; 4]>, f32)>)>,
    // ---- sketch dialogs ----
    pub curve_open: bool,
    pub curve: (String, f64, f64),
    pub curve_more: CurveMore,
    pub relations: bool,
    pub only_bad: bool,
}

impl Default for Eval {
    fn default() -> Self {
        Eval {
            measure: false,
            points: vec![],
            section: None,
            clash: false,
            clashes: None,
            fasteners_folder: true,
            clearance: false,
            clearance_min: 1.0,
            gaps: None,
            compare_with: None,
            compared: None,
            check: false,
            checked: None,
            perf: false,
            colors: None,
            tri_colors: vec![],
            color_key: String::new(),
            color_note: String::new(),
            pull: StdAxis::Z,
            draft_deg: 1.0,
            thin: 2.0,
            stripes: 12.0,
            version: 0,
            clash_job: None,
            gap_job: None,
            check_job: None,
            compare_job: None,
            thick_job: None,
            curve_more: Default::default(),
            curve_open: false,
            curve: ("10 * sin(x * 9)".to_string(), 0.0, 40.0),
            relations: false,
            only_bad: false,
        }
    }
}

impl Eval {
    pub fn toggle_section(&mut self) {
        self.version += 1;
        self.section = match self.section.take() {
            Some(_) => None,
            None => Some(Section::new()),
        };
    }

    pub fn toggle_colors(&mut self, c: Colors) {
        self.version += 1;
        self.colors = if self.colors == Some(c) { None } else { Some(c) };
        self.tri_colors.clear();
        self.color_key.clear();
    }
}

pub fn windows(ctx: &egui::Context, cad: &mut Cad, kernel: &Kernel) {
    section(ctx, cad, kernel);
    colors(ctx, cad);
    if cad.eval.measure {
        measure(ctx, cad);
    }
    if cad.mass_props {
        mass(ctx, cad, kernel);
    }
    let idle = !cad.asm.as_ref().is_some_and(|a| a.moving()) && cad.pm.is_none() && cad.sketch.is_none() && !cad.needs_rebuild;
    if cad.eval.clash {
        if idle && cad.eval.clashes.as_ref().is_none_or(|c| c.0 != cad.out_version) && cad.eval.clash_job.as_ref().is_none_or(|j| j.version != cad.out_version) {
            let bodies = kernel.bodies();
            cad.eval.clash_job = Some(Job::start(cad.out_version, move |p| bodies.interference(p)));
        }
        if let Some((version, r)) = done(&mut cad.eval.clash_job) {
            let found = r.and_then(|r| r).map(|v| v.into_iter().filter(|c| !cad.one_component(c.a, c.b)).collect());
            cad.eval.clashes = Some((version, found));
        }
        let mut cancel = false;
        let mut open = true;
        let mut folder = cad.eval.fasteners_folder;
        egui::Window::new("Interference Detection").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
            if cad.asm.is_some() {
                ui.checkbox(&mut folder, "Create fasteners folder").on_hover_text("Interferences of screws, nuts, washers and pins from the Toolbox apart: a screw is drawn at its full size, a tapped hole at the tap drill's.");
                ui.separator();
            }
            let show = |ui: &mut egui::Ui, v: &[&Clash], from: usize| {
                for (i, c) in v.iter().enumerate() {
                    ui.label(egui::RichText::new(format!("Interference{}:  {}", from + i + 1, u().volume(c.volume))).color(Color32::from_rgb(190, 0, 0)));
                    ui.label(format!("    {}  with  {}", cad.body_name(c.a), cad.body_name(c.b)));
                }
            };
            if let Some(j) = &cad.eval.clash_job {
                cancel = running(ui, cad, j, "pairs");
                return;
            }
            match &cad.eval.clashes {
                Some((_, Ok(v))) if v.is_empty() => {
                    ui.label(if cad.out.bodies.len() < 2 { "There is only one body." } else { "No interferences." });
                }
                Some((_, Ok(v))) => {
                    let (fasteners, others): (Vec<&Clash>, Vec<&Clash>) = v.iter().partition(|c| folder && (cad.is_fastener(c.a) || cad.is_fastener(c.b)));
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        if others.is_empty() {
                            ui.label("No interferences other than of fasteners.");
                        }
                        show(ui, &others, 0);
                        if !fasteners.is_empty() {
                            egui::CollapsingHeader::new(format!("Fasteners ({})", fasteners.len())).default_open(false).show(ui, |ui| show(ui, &fasteners, others.len()));
                        }
                    });
                }
                Some((_, Err(e))) => {
                    ui.label(e.as_str());
                }
                None => {
                    ui.label("Finish the current sketch or command first.");
                }
            }
        });
        cad.eval.fasteners_folder = folder;
        cad.eval.clash = open;
        if cancel || !open {
            if let Some(j) = cad.eval.clash_job.take() {
                cad.eval.clashes = Some((j.version, Err(STOPPED.into())));
            }
        }
    }
    if cad.eval.clearance {
        clearance(ctx, cad, kernel, idle);
    }
    if let Some((name, doc)) = cad.eval.compare_with.take() {
        let bodies = kernel.bodies();
        let called = name.clone();
        cad.eval.compared = None;
        cad.eval.compare_job = Some((
            name,
            Job::start(cad.out_version, move |p| {
                // The other part is built by a kernel of its own.
                p.set(Doing::Step(format!("Building {called}")));
                let mut other = mendy_kernel::Kernel::new();
                let out = other.rebuild(&doc, None);
                if p.stopped() {
                    return Err(STOPPED.into());
                }
                if out.errors.is_empty() || out.solid_count > 0 { bodies.compare(&other, p) } else { Err(format!("{called} could not be built.")) }
            }),
        ));
    }
    if let Some((name, j)) = &cad.eval.compare_job {
        let mut open = true;
        let mut cancel = false;
        let name = name.clone();
        if let Some(r) = j.take() {
            let res = r.and_then(|r| r);
            cad.set_status(match &res {
                Ok(_) => format!("Compared with {name}"),
                Err(e) => e.clone(),
            });
            cad.eval.compared = Some((name, res));
            cad.eval.compare_job = None;
        } else {
            egui::Window::new("Compare Documents").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
                ui.label(format!("Comparing with {name}"));
                cancel = running(ui, cad, j, "steps");
            });
            if cancel || !open {
                cad.eval.compare_job = None;
            }
        }
    }
    compare_window(ctx, cad);
    if cad.eval.check {
        if idle && cad.eval.checked.as_ref().is_none_or(|c| c.0 != cad.out_version) && cad.eval.check_job.as_ref().is_none_or(|j| j.version != cad.out_version) {
            let bodies = kernel.bodies();
            cad.eval.check_job = Some(Job::start(cad.out_version, move |p| bodies.check(p)));
        }
        if let Some((version, r)) = done(&mut cad.eval.check_job) {
            cad.eval.checked = Some((version, r.and_then(|r| r).unwrap_or_else(|e| vec![e])));
        }
        let mut open = true;
        let mut cancel = false;
        egui::Window::new("Check").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
            if let Some(j) = &cad.eval.check_job {
                cancel = running(ui, cad, j, "bodies");
                return;
            }
            let found = cad.eval.checked.as_ref().map(|c| c.1.as_slice()).unwrap_or(&[]);
            if found.is_empty() && cad.out.errors.is_empty() {
                ui.label("No problems were found.");
            }
            for line in found {
                ui.label(line.as_str());
            }
            for (id, e) in &cad.out.errors {
                ui.label(egui::RichText::new(format!("{}: {e}", cad.feature_name(*id))).color(Color32::from_rgb(190, 0, 0)));
            }
            ui.label(egui::RichText::new("Looks for bad volumes, tiny faces and edges, and edges shared by more than two faces.").weak());
        });
        cad.eval.check = open;
        if cancel || !open {
            if let Some(j) = cad.eval.check_job.take() {
                cad.eval.checked = Some((j.version, vec![STOPPED.into()]));
            }
        }
    }
    if cad.eval.perf {
        let mut open = true;
        let mut rows: Vec<(FeatureId, f64)> = cad.doc.features.iter().filter_map(|f| cad.out.times.get(&f.id).map(|t| (f.id, *t))).collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        let total: f64 = rows.iter().map(|r| r.1).sum();
        egui::Window::new("Performance Evaluation").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
            ui.label(format!("{} features, {} bodies, {} faces, {} triangles", cad.doc.features.len(), cad.out.bodies.len(), cad.out.faces.len(), cad.out.mesh.tri_face.len()));
            ui.label(format!("Total rebuild time: {total:.1} ms"));
            if let Some(by) = mendy_kernel::built_by(kernel) {
                ui.label(by);
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                egui::Grid::new("perf").striped(true).show(ui, |ui| {
                    for (id, t) in rows {
                        ui.label(cad.feature_name(id));
                        ui.label(format!("{t:.1} ms"));
                        ui.label(format!("{:.0} %", t / total.max(1e-9) * 100.0));
                        ui.end_row();
                    }
                });
            });
        });
        cad.eval.perf = open;
    }
}

fn section(ctx: &egui::Context, cad: &mut Cad, kernel: &Kernel) {
    let Some(mut s) = cad.eval.section.take() else { return };
    let mut keep = true;
    if s.dialog {
        // A plane or flat face selected while the dialog is open becomes the
        // section plane, as in SolidWorks.
        let sel = cad.selection.iter().rev().find(|x| plane_of(cad, x).is_some()).copied();
        if sel.is_some() && sel != s.taken {
            s.picked = sel.and_then(|x| plane_of(cad, &x));
            s.offset = 0.0;
        }
        s.taken = sel;
        let mut open = true;
        egui::Window::new("Section View").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.strong("Section 1");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
                    let on = s.picked.is_none() && s.plane == p;
                    let r = ui.add(egui::Button::new(format!("      {}", p.name().trim_end_matches(" Plane"))).selected(on).min_size(egui::vec2(94.0, 26.0)));
                    let at = egui::Rect::from_center_size(egui::pos2(r.rect.left() + 14.0, r.rect.center().y), egui::vec2(16.0, 16.0));
                    crate::icons::paint(ui.painter(), at, crate::icons::Icon::Plane, true);
                    if r.clicked() {
                        s.plane = p;
                        s.picked = None;
                        s.offset = 0.0;
                    }
                }
            });
            ui.horizontal(|ui| {
                crate::picture_ui::icon(ui, crate::icons::Icon::Plane);
                let (text, weak) = match &s.picked {
                    Some((name, _)) => (name.clone(), false),
                    None => ("Or click a plane or flat face".to_string(), true),
                };
                let t = egui::RichText::new(text);
                ui.label(if weak { t.weak() } else { t });
            });
            ui.add_space(4.0);
            egui::Grid::new("section_props").num_columns(2).spacing([10.0, 6.0]).min_col_width(110.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::picture_ui::icon(ui, crate::icons::Icon::Flip);
                    ui.label("Direction");
                });
                ui.checkbox(&mut s.flip, "Reverse");
                ui.end_row();
                ui.horizontal(|ui| {
                    crate::picture_ui::icon(ui, crate::icons::Icon::Offset);
                    ui.label("Offset");
                });
                ui.add_sized([170.0, 20.0], egui::DragValue::new(&mut s.offset).speed(0.5).range(-1e6..=1e6).max_decimals(3).suffix(" mm"));
                ui.end_row();
                for (label, v) in [("X Rotation", &mut s.rot_x), ("Y Rotation", &mut s.rot_y)] {
                    ui.horizontal(|ui| {
                        crate::picture_ui::icon(ui, crate::icons::Icon::Rotate);
                        ui.label(label);
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = 100.0;
                        ui.add(egui::Slider::new(v, -180.0..=180.0).show_value(false).trailing_fill(true).step_by(1.0));
                        ui.add_sized([62.0, 20.0], egui::DragValue::new(v).speed(0.5).range(-180.0..=180.0).max_decimals(2).suffix("°"));
                    });
                    ui.end_row();
                }
            });
            ui.add_space(2.0);
            let mut p = crate::prefs::get();
            let a = ui.checkbox(&mut p.section_rest, "Show the part cut away").changed();
            let b = ui.checkbox(&mut p.section_hatch, "Hatch the cut faces").changed();
            if a || b {
                let _ = crate::prefs::set(p);
            }
            ui.label(egui::RichText::new("Drag the arrow to move the plane.").weak().small());
            if let Some(e) = &s.error {
                ui.label(egui::RichText::new(e.as_str()).color(Color32::from_rgb(190, 0, 0)));
            }
            ui.separator();
            ui.horizontal(|ui| {
                if crate::picture_ui::labeled(ui, crate::icons::Icon::Cross, "Cancel").clicked() {
                    keep = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::picture_ui::labeled(ui, crate::icons::Icon::Check, "OK").clicked() {
                        s.dialog = false;
                    }
                });
            });
        });
        keep &= open;
    }
    if !s.dialog {
        s.drag = None;
        s.hot = false;
    }
    if !keep {
        cad.eval.version += 1;
        return;
    }
    let key = format!("{:?} {:?} {} {} {} {} {} {:?}", s.plane, s.picked.as_ref().map(|p| p.1), s.offset, s.rot_x, s.rot_y, s.flip, cad.out_version, cad.hidden);
    let key = format!("{key} {}", cad.looks.stamp);
    let moving = cad.asm.as_ref().is_some_and(|a| a.moving());
    if key != s.key && !moving {
        #[cfg(not(target_arch = "wasm32"))]
        let began = std::time::Instant::now();
        match kernel.section(&s.frame(), &cad.hidden) {
            Ok(cut) => {
                let f = s.frame();
                let faces = faces_of(cad, &cut);
                s.colors = cut_colors(cad, &cut, &faces);
                // The faces of the cut itself: on the plane, and of no face
                // that was there.
                let at = |t: usize| [0, 1, 2].map(|k| Vec3::from(cut.mesh.positions[cut.mesh.indices[t * 3 + k] as usize]).as_dvec3());
                let new = |i: usize| cut.faces.get(i).is_some_and(|x| x.planar && x.normal.dot(f.normal()) > 0.99999 && (x.center - f.origin).dot(f.normal()).abs() < 1e-4) && faces[i].is_none();
                let tris: Vec<(usize, [DVec3; 3])> = (0..cut.mesh.tri_face.len()).filter(|t| new(cut.mesh.tri_face[*t])).map(|t| (cut.of.get(cut.faces[cut.mesh.tri_face[t]].solid).copied().unwrap_or(0), at(t))).collect();
                let dark = |c: [f32; 4]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722 < 0.08;
                let plain = { let c = cad.doc.color; dark(Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array()) };
                let mut on: std::collections::HashMap<usize, bool> = Default::default();
                for (t, c) in cut.mesh.tri_face.iter().zip(&s.colors) {
                    if let Some(b) = cut.faces.get(*t).filter(|_| new(*t)).and_then(|f| cut.of.get(f.solid)) {
                        on.entry(*b).or_insert_with(|| dark(*c));
                    }
                }
                s.hatch = hatching(&f, (cad.model_extent() as f64 / 70.0).max(1e-3), &tris).into_iter().map(|(b, l)| (l, on.get(&b).copied().unwrap_or(plain))).collect();
                s.cut = cut;
                s.error = None;
            }
            Err(e) => s.error = Some(e),
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            s.slow = began.elapsed().as_millis() > 120;
        }
        s.key = key.clone();
        cad.eval.version += 1;
    }
    // What is cut away: the same plane from its other side.
    let want = if crate::prefs::get().section_rest { key } else { String::new() };
    if want != s.rest_key && !moving && !(s.slow && s.drag.is_some()) {
        let f = s.frame();
        s.rest = (!want.is_empty()).then(|| kernel.section(&Frame { origin: f.origin, x: f.x, y: -f.y }, &cad.hidden).ok()).flatten().map(|cut| {
            let colors = cut_colors(cad, &cut, &faces_of(cad, &cut));
            (cut, colors)
        });
        s.rest_key = want;
        cad.eval.version += 1;
    }
    cad.eval.section = Some(s);
}

/// A selection that can be the section plane: a plane, or a flat face.
fn plane_of(cad: &Cad, s: &Sel) -> Option<(String, Frame)> {
    match s {
        Sel::Plane(p) => Some((p.name().to_string(), p.frame())),
        Sel::Feature(id) if cad.doc.get(*id).is_some_and(|f| f.kind.is_plane()) => cad.out.frames.get(id).map(|f| (cad.feature_name(*id), *f)),
        Sel::Face(f) => cad.out.faces.get(*f).filter(|f| f.planar).map(|f| ("Face".to_string(), f.frame())),
        _ => None,
    }
}

/// Drag the arrow of the section plane while its dialog is open. Returns true
/// while it has the mouse.
pub fn drag_section(cad: &mut Cad, vi: &crate::view::ViewInfo, cur: Vec2, buttons: &ButtonInput<MouseButton>) -> bool {
    let Some(s) = cad.eval.section.as_ref().filter(|s| s.dialog) else { return false };
    let (c, half) = s.shown(cad);
    let d = s.frame().normal();
    // Along the arrow from the plane at no offset.
    let sign = d.dot(s.base().normal()).signum();
    let c0 = c - d * (s.offset * sign);
    let o = vi.to_screen_d(c0);
    let per = vi.to_screen_d(c0 + d) - o;
    if per.length_squared() < 1e-9 {
        return false;
    }
    let at = ((cur - o).dot(per) / per.length_squared()) as f64;
    let (a, b) = (vi.to_screen_d(c), vi.to_screen_d(c + d * (half * 0.5)));
    let near = vi.over_viewport && (b.distance(cur) < 14.0 || dist_to_segment(cur, a, b) < 6.0);
    let s = cad.eval.section.as_mut().unwrap();
    if buttons.just_pressed(MouseButton::Left) && near && s.drag.is_none() {
        s.drag = Some(at - s.offset * sign);
    }
    if !buttons.pressed(MouseButton::Left) {
        s.drag = None;
    }
    s.hot = near || s.drag.is_some();
    let Some(grab) = s.drag else { return near };
    s.offset = ((at - grab) * sign * 10.0).round() / 10.0;
    true
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

// ---------------------------------------------------------------------
// Draft and thickness
// ---------------------------------------------------------------------

fn tri(m: &RenderMesh, t: usize) -> [Vec3; 3] {
    [0, 1, 2].map(|k| Vec3::from(m.positions[m.indices[t * 3 + k] as usize]))
}

fn normal(m: &RenderMesh, t: usize) -> Vec3 {
    let mut n = Vec3::ZERO;
    for k in 0..3 {
        n += Vec3::from(m.normals[m.indices[t * 3 + k] as usize]);
    }
    n.normalize_or_zero()
}

/// May the ray meet the box before `limit`?
fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3, limit: f32) -> bool {
    let (mut near, mut far) = (0.0f32, limit);
    for k in 0..3 {
        let pad = 1e-3;
        if d[k].abs() < 1e-9 {
            if o[k] < lo[k] - pad || o[k] > hi[k] + pad {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[k] - pad - o[k]) / d[k], (hi[k] + pad - o[k]) / d[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far
}

fn colors(ctx: &egui::Context, cad: &mut Cad) {
    let Some(kind) = cad.eval.colors else { return };
    let mut open = true;
    let mut cancel = false;
    let title = match kind {
        Colors::Draft => "Draft Analysis",
        Colors::Thickness => "Thickness Analysis",
        Colors::Zebra => "Zebra Stripes",
        Colors::Curvature => "Curvature",
    };
    egui::Window::new(title).default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        if let Some((_, j)) = &cad.eval.thick_job {
            cancel = running(ui, cad, j, "triangles");
            ui.separator();
        }
        let e = &mut cad.eval;
        let legend = |ui: &mut egui::Ui, c: [u8; 3], t: &str| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 1.0, Color32::from_rgb(c[0], c[1], c[2]));
                ui.label(t);
            });
        };
        if kind == Colors::Zebra {
            num_field(ui, "Number of stripes", &mut e.stripes, 1.0, 2.0..=60.0, "");
            ui.label(egui::RichText::new("Smooth faces show stripes running on without a break or a kink across their edges.").weak());
        } else if kind == Colors::Curvature {
            legend(ui, [60, 90, 220], "Flat");
            legend(ui, [60, 180, 75], "Curved");
            legend(ui, [220, 60, 50], "Most curved");
        } else if kind == Colors::Draft {
            ui.horizontal(|ui| {
                ui.label("Direction of pull");
                for (a, l) in [(StdAxis::X, "X"), (StdAxis::Y, "Y"), (StdAxis::Z, "Z")] {
                    ui.selectable_value(&mut e.pull, a, l);
                }
            });
            num_field(ui, "Draft angle", &mut e.draft_deg, 0.1, 0.0..=89.0, "°");
            legend(ui, [60, 180, 75], "Positive draft");
            legend(ui, [240, 200, 40], "Requires draft");
            legend(ui, [220, 60, 50], "Negative draft");
        } else {
            num_field(ui, "Thinner than", &mut e.thin, 0.1, 0.001..=1e5, "mm");
            legend(ui, [220, 60, 50], "Thinner");
            legend(ui, [60, 120, 220], "Thick enough");
        }
        if !e.color_note.is_empty() {
            ui.label(e.color_note.as_str());
        }
    });
    if !open {
        cad.eval.thick_job = None;
        cad.eval.toggle_colors(kind);
        return;
    }
    if cancel {
        cad.eval.thick_job = None;
        cad.eval.color_note = STOPPED.into();
    }
    if let Some((k, j)) = &cad.eval.thick_job {
        if let Some(r) = j.take() {
            if *k == cad.eval.color_key {
                match r {
                    Ok((colors, least)) => {
                        cad.eval.tri_colors = colors;
                        cad.eval.color_note = if least.is_finite() { format!("Thinnest place: about {} {}", fmt_mm(least as f64), sym()) } else { String::new() };
                    }
                    Err(e) => cad.eval.color_note = e,
                }
                cad.eval.version += 1;
            }
            cad.eval.thick_job = None;
        }
    }
    let key = format!("{} {:?} {} {} {} {kind:?}", cad.out_version, cad.eval.pull, cad.eval.draft_deg, cad.eval.thin, cad.eval.stripes);
    if key == cad.eval.color_key {
        return;
    }
    cad.eval.color_key = key;
    cad.eval.thick_job = None;
    cad.eval.version += 1;
    let lin = |c: [u8; 3]| {
        let l = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
        [l.red, l.green, l.blue, 1.0]
    };
    let (green, yellow, red, blue) = (lin([60, 180, 75]), lin([240, 200, 40]), lin([220, 60, 50]), lin([60, 120, 220]));
    let m = &cad.out.mesh;
    let n = m.indices.len() / 3;
    if kind == Colors::Zebra {
        // Bands of the normal's angle from straight up: on smooth faces they
        // run on smoothly; a kink or a jump shows where faces only touch.
        let (black, white) = (lin([25, 25, 30]), lin([245, 245, 245]));
        let k = cad.eval.stripes as f32 / std::f32::consts::PI;
        cad.eval.tri_colors = (0..n)
            .map(|t| {
                let a = normal(m, t).y.clamp(-1.0, 1.0).acos();
                if ((a * k).floor() as i64).rem_euclid(2) == 0 { black } else { white }
            })
            .collect();
        cad.eval.color_note.clear();
        return;
    }
    if kind == Colors::Curvature {
        // Round faces: one over their radius; others from how much the
        // normals of a triangle's corners part over its size.
        let curv: Vec<f32> = (0..n)
            .map(|t| {
                let f = cad.out.faces.get(m.tri_face.get(t).copied().unwrap_or(usize::MAX));
                match f {
                    Some(f) if f.planar => 0.0,
                    Some(f) if f.radius.is_some_and(|r| r > 1e-9) => (1.0 / f.radius.unwrap()) as f32,
                    _ => {
                        let v = tri(m, t);
                        let size = ((v[1] - v[0]).length() + (v[2] - v[1]).length() + (v[0] - v[2]).length()) / 3.0;
                        let nt = normal(m, t);
                        let bend = (0..3).map(|i| Vec3::from(m.normals[m.indices[t * 3 + i] as usize]).angle_between(nt)).fold(0.0f32, f32::max);
                        if size > 1e-6 { 2.0 * bend / size } else { 0.0 }
                    }
                }
            })
            .collect();
        let most = curv.iter().copied().fold(0.0f32, f32::max);
        let ramp = |x: f32| {
            let (b, g, r) = (lin([60, 90, 220]), lin([60, 180, 75]), lin([220, 60, 50]));
            let mix = |p: [f32; 4], q: [f32; 4], t: f32| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t, 1.0];
            if x < 0.5 { mix(b, g, x * 2.0) } else { mix(g, r, (x - 0.5) * 2.0) }
        };
        cad.eval.tri_colors = curv.iter().map(|c| ramp(if most > 0.0 { (c / most).sqrt() } else { 0.0 })).collect();
        cad.eval.color_note = if most > 0.0 { format!("Most curved: radius {} {}", fmt_mm(1.0 / most as f64), sym()) } else { "Every face is flat.".into() };
        return;
    }
    if kind == Colors::Draft {
        let pull = cad.eval.pull.dir().as_vec3();
        let limit = (cad.eval.draft_deg as f32).to_radians().sin() - 1e-5;
        let out = (0..n)
            .map(|t| {
                let s = normal(m, t).dot(pull);
                if s.abs() < limit.max(1e-5) { yellow } else if s > 0.0 { green } else { red }
            })
            .collect();
        cad.eval.tri_colors = out;
        cad.eval.color_note.clear();
        return;
    }
    // Worked out on other threads; till then the model shows in its colors.
    cad.eval.tri_colors = vec![];
    cad.eval.color_note.clear();
    if n > 60000 {
        cad.eval.thick_job = None;
        cad.eval.color_note = format!("The model is too detailed for this ({n} triangles).");
        return;
    }
    let mesh = m.clone();
    let thin = cad.eval.thin as f32;
    cad.eval.thick_job = Some((cad.eval.color_key.clone(), Job::start(cad.out_version, move |p| thickness(&mesh, thin, red, blue, p))));
}

/// Thickness Analysis: from each triangle, a ray into the body till it
/// comes out; red where that is shorter than `thin`. Shared out between a
/// few threads. The colors, and the least thickness found.
fn thickness(m: &RenderMesh, thin: f32, red: [f32; 4], blue: [f32; 4], p: &Progress) -> (Vec<[f32; 4]>, f32) {
    let n = m.indices.len() / 3;
    p.set(Doing::Step("Casting rays through the model".into()));
    p.total.store(n, Relaxed);
    // Triangles face by face, so that a ray can skip a whole face.
    let mut groups: Vec<(std::ops::Range<usize>, Vec3, Vec3)> = vec![];
    for t in 0..n {
        let v = tri(m, t);
        let (lo, hi) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
        match groups.last_mut().filter(|g| g.0.len() < 64 && m.tri_face[g.0.start] == m.tri_face[t]) {
            Some(g) => *g = (g.0.start..t + 1, g.1.min(lo), g.2.max(hi)),
            None => groups.push((t..t + 1, lo, hi)),
        }
    }
    let hit_of = |t: usize| {
        let [a, b, c] = tri(m, t);
        let d = -normal(m, t);
        let o = (a + b + c) / 3.0 + d * 1e-3;
        let mut hit = f32::INFINITY;
        for (range, lo, hi) in &groups {
            if !ray_box(o, d, *lo, *hi, hit) {
                continue;
            }
            for u in range.clone().filter(|u| *u != t) {
                let [a, b, c] = tri(m, u);
                if let Some(x) = crate::view::ray_tri(o, d, a, b, c) {
                    if x > 0.0 && x < hit {
                        hit = x;
                    }
                }
            }
        }
        hit
    };
    let mut hits = vec![f32::INFINITY; n];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
    let each = n.div_ceil(threads).max(1);
    let work = |from: usize, part: &mut [f32]| {
        for (k, h) in part.iter_mut().enumerate() {
            if p.stopped() {
                return;
            }
            *h = hit_of(from + k);
            p.done.fetch_add(1, Relaxed);
        }
    };
    if threads <= 1 {
        work(0, &mut hits);
    } else {
        std::thread::scope(|s| {
            for (i, part) in hits.chunks_mut(each).enumerate() {
                let work = &work;
                s.spawn(move || work(i * each, part));
            }
        });
    }
    let least = hits.iter().copied().fold(f32::INFINITY, f32::min);
    (hits.iter().map(|h| if *h < thin { red } else { blue }).collect(), least)
}

// ---------------------------------------------------------------------
// Mass properties
// ---------------------------------------------------------------------

/// Eigenvalues of a symmetric matrix (Jacobi), smallest first.
pub fn u() -> crate::units::Units {
    crate::units::now()
}

fn sym() -> &'static str {
    crate::units::sym()
}

fn principal(mut m: [[f64; 3]; 3]) -> [f64; 3] {
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if m[p][q].abs() < 1e-12 * (m[0][0].abs() + m[1][1].abs() + m[2][2].abs()) {
                continue;
            }
            let (s, c) = (0.5 * (2.0 * m[p][q]).atan2(m[q][q] - m[p][p])).sin_cos();
            let mut r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0f64]];
            r[p][p] = c;
            r[q][q] = c;
            r[p][q] = s;
            r[q][p] = -s;
            let mul = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| {
                let mut o = [[0.0f64; 3]; 3];
                for i in 0..3 {
                    for j in 0..3 {
                        o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
                    }
                }
                o
            };
            let t = [[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]];
            m = mul(mul(t, m), r);
        }
    }
    let mut e = [m[0][0], m[1][1], m[2][2]];
    e.sort_by(f64::total_cmp);
    e
}

/// Choose a material: its density counts for the mass, its color is shown.
pub fn set_material(cad: &mut Cad, m: Option<usize>) {
    cad.checkpoint();
    cad.doc.material = m.map(|i| MATERIALS[i].0.to_string());
    // An appearance chosen for the part stays over the material's color.
    if let (Some(i), None) = (m, &cad.doc.look) {
        cad.doc.color = MATERIALS[i].2;
    }
}

pub fn material_menu(ui: &mut egui::Ui, cad: &mut Cad) {
    if ui.selectable_label(cad.doc.material.is_none(), "<not specified>").clicked() {
        set_material(cad, None);
        ui.close();
    }
    for (i, m) in MATERIALS.iter().enumerate() {
        if ui.selectable_label(cad.doc.material.as_deref() == Some(m.0), m.0).clicked() {
            set_material(cad, Some(i));
            ui.close();
        }
    }
}

fn mass(ctx: &egui::Context, cad: &mut Cad, kernel: &Kernel) {
    let mut open = true;
    egui::Window::new("Mass Properties").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        if !cad.in_assembly() {
            egui::ComboBox::from_label("Material").selected_text(cad.doc.material.clone().unwrap_or_else(|| "<not specified>".to_string())).show_ui(ui, |ui| material_menu(ui, cad));
        }
        let density = cad.density(0).unwrap_or(DEFAULT_DENSITY);
        // g/mm³
        let rho = |body: usize| cad.density(body).unwrap_or(DEFAULT_DENSITY) * 1e-6;
        let all = kernel.body_props();
        let picked: Vec<usize> = cad.selection.iter().filter_map(|s| cad.body_of(s)).collect();
        let used: Vec<usize> = (0..all.len()).filter(|i| if picked.is_empty() { !cad.body_hidden(*i) } else { picked.contains(i) }).collect();
        ui.label(egui::RichText::new(if picked.is_empty() { "All visible bodies (select bodies to see only those)".to_string() } else { format!("{} selected body(s)", used.len()) }).weak());
        let vol: f64 = used.iter().map(|i| all[*i].volume).sum();
        if vol <= 0.0 {
            ui.label("There is no solid body.");
            return;
        }
        let area: f64 = used.iter().map(|i| all[*i].area).sum();
        let mass: f64 = used.iter().map(|i| all[*i].volume * rho(*i)).sum();
        let c = used.iter().map(|i| all[*i].center * (all[*i].volume * rho(*i))).sum::<DVec3>() / mass;
        if cad.in_assembly() {
            ui.label("Density: that of each part's material");
        } else {
            ui.label(format!("Density = {density} kilograms per cubic meter"));
        }
        ui.label(format!("Mass = {}", u().mass(mass)));
        ui.label(format!("Volume = {}", u().volume(vol)));
        ui.label(format!("Surface area = {}", u().area(area)));
        ui.label(format!("Center of mass: ( {}, {}, {} ) {}", fmt_mm(c.x), fmt_mm(c.y), fmt_mm(c.z), sym()));
        let mut at_origin = [[0.0; 3]; 3];
        for i in &used {
            for r in 0..3 {
                for k in 0..3 {
                    at_origin[r][k] += all[*i].inertia[r][k] * rho(*i);
                }
            }
        }
        let v = c.to_array();
        let mut at_center = at_origin;
        for r in 0..3 {
            for k in 0..3 {
                let e = if r == k { c.length_squared() } else { 0.0 };
                at_center[r][k] -= mass * (e - v[r] * v[k]);
            }
        }
        let p = principal(at_center);
        ui.separator();
        ui.label("Principal moments of inertia, at the center of mass (g·mm²):");
        ui.label(format!("Px = {:.2}   Py = {:.2}   Pz = {:.2}", p[0], p[1], p[2]));
        for (title, m) in [("Inertia tensor at the center of mass (g·mm²):", at_center), ("Inertia tensor at the origin (g·mm²):", at_origin)] {
            ui.label(title);
            egui::Grid::new(title).show(ui, |ui| {
                for row in m {
                    for x in row {
                        ui.label(egui::RichText::new(format!("{x:.2}")).monospace());
                    }
                    ui.end_row();
                }
            });
        }
        ui.separator();
        if let Some((lo, hi)) = cad.out.bbox {
            let d = hi - lo;
            ui.label(format!("Bounding box = {} × {} × {} {}", fmt_mm(d.x), fmt_mm(d.y), fmt_mm(d.z), sym()));
        }
        if all.len() > 1 {
            ui.label(format!("Bodies = {}", all.len()));
            for i in used {
                ui.label(format!("    {}:  {},  {}", cad.body_name(i), u().volume(all[i].volume), u().mass(all[i].volume * rho(i))));
            }
        }
    });
    cad.mass_props = open;
}

// ---------------------------------------------------------------------
// Measure
// ---------------------------------------------------------------------

/// Closest point of a triangle (which may be a segment or a point).
pub fn closest_on_tri(p: DVec3, [a, b, c]: [DVec3; 3]) -> DVec3 {
    let seg = |u: DVec3, v: DVec3| {
        let d = v - u;
        u + d * ((p - u).dot(d) / d.length_squared().max(1e-18)).clamp(0.0, 1.0)
    };
    let n = (b - a).cross(c - a);
    if n.length_squared() > 1e-18 {
        let q = p - n * ((p - a).dot(n) / n.length_squared());
        if [(a, b), (b, c), (c, a)].iter().all(|(u, v)| (*v - *u).cross(q - *u).dot(n) >= 0.0) {
            return q;
        }
    }
    [seg(a, b), seg(b, c), seg(c, a)].into_iter().min_by(|x, y| x.distance(p).total_cmp(&y.distance(p))).unwrap_or(a)
}

/// A selected item as points and triangles.
pub(crate) fn shape_of(cad: &Cad, s: &Sel) -> Option<(Vec<DVec3>, Vec<[DVec3; 3]>)> {
    match s {
        Sel::Edge(e) => {
            let e = cad.out.edges.get(*e)?;
            let pts = e.fine.windows(2).flat_map(|w| (0..16).map(move |i| w[0].lerp(w[1], i as f64 / 16.0))).chain(e.fine.last().copied()).collect();
            Some((pts, e.fine.windows(2).map(|w| [w[0], w[1], w[1]]).collect()))
        }
        Sel::Face(f) => {
            let m = &cad.out.mesh;
            let mut pts = vec![];
            let mut tris = vec![];
            // Many triangles are small ones, which need fewer points each.
            let steps = if m.tri_face.iter().filter(|t| **t == *f).count() > 60 { 2 } else { 8 };
            for t in (0..m.tri_face.len()).filter(|t| m.tri_face[*t] == *f) {
                let c = tri(m, t).map(|v| v.as_dvec3());
                for k in 0..3 {
                    pts.extend((0..steps).map(|i| c[k].lerp(c[(k + 1) % 3], i as f64 / steps as f64)));
                }
                tris.push(c);
            }
            Some((pts, tris))
        }
        _ => None,
    }
}

pub(crate) fn nearest(a: &(Vec<DVec3>, Vec<[DVec3; 3]>), b: &(Vec<DVec3>, Vec<[DVec3; 3]>)) -> Option<f64> {
    if a.0.len() * b.1.len() + b.0.len() * a.1.len() > 4_000_000 {
        return None;
    }
    let one = |p: &[DVec3], t: &[[DVec3; 3]]| p.iter().flat_map(|p| t.iter().map(move |t| closest_on_tri(*p, *t).distance(*p))).fold(f64::INFINITY, f64::min);
    Some(one(&a.0, &b.1).min(one(&b.0, &a.1)))
}

/// Center and radius of a circular edge.
/// A short measurement of what is selected, for the status bar: the length
/// of an edge, the radius of a round one, the area of a face, or the
/// distance or angle between two.
pub fn quick(cad: &Cad) -> Option<String> {
    use crate::units::len;
    let sel: Vec<Sel> = cad.selection.iter().copied().filter(|s| matches!(s, Sel::Edge(_) | Sel::Face(_))).collect();
    let length = |e: &EdgeInfo| e.fine.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let straight = |e: &EdgeInfo| {
        let r = e.edge_ref();
        let l = length(e);
        (l > 1e-9 && (r.a.distance(r.b) - l).abs() < 1e-6 * l.max(1.0)).then(|| (r.a, (r.b - r.a).normalize_or_zero()))
    };
    match sel[..] {
        [] => None,
        [Sel::Edge(e)] => {
            let e = cad.out.edges.get(e)?;
            let r = e.edge_ref();
            Some(match circle(e) {
                Some((_, rad)) if r.a.distance(r.b) < 1e-6 => format!("Diameter: {}   Radius: {}", len(rad * 2.0), len(rad)),
                Some((_, rad)) => format!("Length: {}   Radius: {}", len(length(e)), len(rad)),
                None => format!("Length: {}", len(length(e))),
            })
        }
        [Sel::Face(f)] => {
            let f = cad.out.faces.get(f)?;
            let around: f64 = f.edges.iter().filter_map(|e| cad.out.edges.get(*e)).map(length).sum();
            let area = format!("Area: {}   Perimeter: {}", u().area(f.area), len(around));
            Some(match (f.planar || f.cone, f.radius, f.axis) {
                (false, Some(r), Some(_)) => format!("Diameter: {}   Radius: {}   {area}", len(r * 2.0), len(r)),
                _ => area,
            })
        }
        [a, b] => {
            let flat = |s: Sel| if let Sel::Face(f) = s { cad.out.faces.get(f).filter(|f| f.planar).map(|f| (f.center, f.normal)) } else { None };
            let line = |s: Sel| if let Sel::Edge(e) = s { cad.out.edges.get(e).and_then(straight) } else { None };
            let round = |s: Sel| if let Sel::Edge(e) = s { cad.out.edges.get(e).and_then(circle).map(|c| c.0) } else { None };
            if let (Some((p, n)), Some((q, m))) = (flat(a), flat(b)) {
                return Some(if n.cross(m).length() < 1e-6 { format!("Normal Distance: {}", len((q - p).dot(n).abs())) } else { format!("Angle: {}°", u().angle(n.dot(m).clamp(-1.0, 1.0).acos().to_degrees())) });
            }
            if let (Some((p, n)), Some((q, m))) = (line(a), line(b)) {
                let w = q - p;
                return Some(if n.cross(m).length() < 1e-6 { format!("Distance: {}", len((w - n * w.dot(n)).length())) } else { format!("Angle: {}°", u().angle(n.dot(m).abs().min(1.0).acos().to_degrees())) });
            }
            if let (Some(p), Some(q)) = (round(a), round(b)) {
                return Some(format!("Center Distance: {}", len(p.distance(q))));
            }
            None
        }
        _ => {
            let total: f64 = sel.iter().filter_map(|s| if let Sel::Edge(e) = s { cad.out.edges.get(*e) } else { None }).map(length).sum();
            let area: f64 = sel.iter().filter_map(|s| if let Sel::Face(f) = s { cad.out.faces.get(*f) } else { None }).map(|f| f.area).sum();
            Some(match (total > 0.0, area > 0.0) {
                (true, true) => format!("Total Length: {}   Total Area: {}", len(total), u().area(area)),
                (true, false) => format!("Total Length: {}", len(total)),
                _ => format!("Total Area: {}", u().area(area)),
            })
        }
    }
}

pub(crate) fn circle(e: &EdgeInfo) -> Option<(DVec3, f64)> {
    let p = &e.fine;
    if p.len() < 4 {
        return None;
    }
    let (a, b, c) = (p[0], p[p.len() / 3], p[2 * p.len() / 3]);
    let (u, v) = (b - a, c - a);
    let n = u.cross(v);
    if n.length() < 1e-6 * u.length() * v.length() {
        return None;
    }
    let o = a + (n.cross(u) * v.length_squared() + v.cross(n) * u.length_squared()) / (2.0 * n.length_squared());
    let r = o.distance(a);
    p.iter().all(|q| (o.distance(*q) - r).abs() < r * 1e-3).then_some((o, r))
}

fn xyz(p: DVec3) -> String {
    format!("X {}   Y {}   Z {}", fmt_mm(p.x), fmt_mm(p.y), fmt_mm(p.z))
}

fn measure(ctx: &egui::Context, cad: &mut Cad) {
    let mut open = true;
    let mut lines: Vec<String> = vec![];
    let sel: Vec<Sel> = cad.selection.iter().copied().filter(|s| matches!(s, Sel::Edge(_) | Sel::Face(_))).collect();
    // Direction of straight edges, normal of flat faces.
    let mut flat: Vec<(DVec3, DVec3)> = vec![];
    let mut dirs: Vec<(DVec3, DVec3)> = vec![];
    let mut centers: Vec<DVec3> = vec![];
    for (i, s) in sel.iter().enumerate() {
        match s {
            Sel::Edge(e) => {
                let Some(e) = cad.out.edges.get(*e) else { continue };
                let len: f64 = e.fine.windows(2).map(|w| w[0].distance(w[1])).sum();
                lines.push(format!("Edge<{}>   Length: {} {}", i + 1, fmt_mm(len), sym()));
                let r = e.edge_ref();
                if let Some((c, r)) = circle(e) {
                    lines.push(format!("    Diameter: {}   Radius: {} {}", fmt_mm(r * 2.0), fmt_mm(r), sym()));
                    lines.push(format!("    Center: {}", xyz(c)));
                    centers.push(c);
                } else if (r.a.distance(r.b) - len).abs() < 1e-6 * len.max(1.0) {
                    let d = r.b - r.a;
                    lines.push(format!("    dX {}   dY {}   dZ {}", fmt_mm(d.x.abs()), fmt_mm(d.y.abs()), fmt_mm(d.z.abs())));
                    dirs.push((r.a, d.normalize_or_zero()));
                }
            }
            Sel::Face(f) => {
                let Some(f) = cad.out.faces.get(*f) else { continue };
                let around: f64 = f.edges.iter().filter_map(|e| cad.out.edges.get(*e)).flat_map(|e| e.fine.windows(2)).map(|w| w[0].distance(w[1])).sum();
                lines.push(format!("Face<{}>   Area: {}   Perimeter: {}", i + 1, u().area(f.area), crate::units::len(around)));
                if f.planar {
                    flat.push((f.center, f.normal));
                } else if let (Some(r), Some(_)) = (f.radius, f.axis) {
                    lines.push(format!("    Diameter: {}   Radius: {} {}", fmt_mm(r * 2.0), fmt_mm(r), sym()));
                }
            }
            _ => {}
        }
    }
    for (i, p) in cad.eval.points.iter().enumerate() {
        lines.push(format!("Vertex<{}>   {}", i + 1, xyz(*p)));
    }
    if let [p, q] = cad.eval.points[..] {
        let d = q - p;
        lines.push(format!("Distance: {} {}", fmt_mm(d.length()), sym()));
        lines.push(format!("    dX {}   dY {}   dZ {}", fmt_mm(d.x.abs()), fmt_mm(d.y.abs()), fmt_mm(d.z.abs())));
    }
    if let ([p], [s]) = (&cad.eval.points[..], &sel[..]) {
        if let Some((_, tris)) = shape_of(cad, s) {
            let d = tris.iter().map(|t| closest_on_tri(*p, *t).distance(*p)).fold(f64::INFINITY, f64::min);
            if d.is_finite() {
                lines.push(format!("Distance: {} {}", fmt_mm(d), sym()));
            }
        }
    }
    if let [x, y] = &sel[..] {
        let (mut parallel, mut angle) = (None, None);
        if let [(p, n), (q, m)] = flat[..] {
            if n.cross(m).length() < 1e-6 {
                parallel = Some((q - p).dot(n).abs());
            } else {
                angle = Some(n.dot(m).clamp(-1.0, 1.0).acos().to_degrees());
            }
        }
        if let [(p, n), (q, m)] = dirs[..] {
            if n.cross(m).length() < 1e-6 {
                let w = q - p;
                parallel = Some((w - n * w.dot(n)).length());
            } else {
                angle = Some(n.dot(m).abs().min(1.0).acos().to_degrees());
            }
        }
        if let Some(d) = parallel {
            lines.push(format!("Normal distance: {} {}   (parallel)", fmt_mm(d), sym()));
        }
        if let Some(a) = angle {
            lines.push(format!("Angle: {}°", u().angle(a)));
        }
        if let [p, q] = centers[..] {
            lines.push(format!("Center distance: {} {}", fmt_mm(p.distance(q)), sym()));
        }
        if let (Some(a), Some(b)) = (shape_of(cad, x), shape_of(cad, y)) {
            if let Some(d) = nearest(&a, &b).filter(|d| d.is_finite()) {
                lines.push(format!("Minimum distance: about {} {}", fmt_mm(d), sym()));
            }
        }
    }
    if sel.len() > 2 {
        let len: f64 = sel.iter().filter_map(|s| if let Sel::Edge(e) = s { cad.out.edges.get(*e) } else { None }).flat_map(|e| e.fine.windows(2)).map(|w| w[0].distance(w[1])).sum();
        let area: f64 = sel.iter().filter_map(|s| if let Sel::Face(f) = s { cad.out.faces.get(*f) } else { None }).map(|f| f.area).sum();
        lines.push(format!("Total length: {}   Total area: {}", crate::units::len(len), u().area(area)));
    }
    egui::Window::new("Measure").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.set_min_width(280.0);
        if lines.is_empty() {
            ui.label("Click edges, faces, or the ends of edges.");
        }
        for l in &lines {
            ui.label(l.as_str());
        }
        ui.horizontal(|ui| {
            if ui.button("Clear").clicked() {
                cad.selection.clear();
                cad.eval.points.clear();
            }
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(lines.join("\n"));
            }
        });
    });
    if !open {
        cad.eval.measure = false;
        cad.eval.points.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of the hatching: as far as the triangles go, one over two that
    /// touch, and bodies beside each other leaning the other way.
    #[test]
    fn hatched() {
        let f = StdPlane::Front.frame();
        let q = |x: f64, y: f64| f.origin + f.x * x + f.y * y;
        let square = |b: usize, x: f64| [(b, [q(x, 0.0), q(x + 10.0, 0.0), q(x + 10.0, 10.0)]), (b, [q(x, 0.0), q(x + 10.0, 10.0), q(x, 10.0)])];
        let one = hatching(&f, 1.0, &square(0, 0.0));
        // Across a square of 10 there is room for 14 lines at 45 degrees.
        assert!((14..=15).contains(&one.len()), "{}", one.len());
        for (_, [a, b]) in &one {
            assert!(((b.x - a.x) - (b.y - a.y)).abs() < 1e-4 && a.z.abs() < 1e-6);
            assert!([a, b].iter().all(|p| p.x > -1e-4 && p.x < 10.0001 && p.y > -1e-4 && p.y < 10.0001));
        }
        let both = hatching(&f, 1.0, &[square(0, 0.0), square(1, 10.0)].concat());
        assert!(both.iter().any(|(_, [a, b])| ((b.x - a.x) + (b.y - a.y)).abs() < 1e-4) && both.len() > one.len());
    }

    /// A cut model keeps the colors of its bodies, on the cut as well, and only
    /// the faces of the cut are of none that was there.
    #[test]
    fn a_section_in_colors() {
        let mut doc = Document::new("x");
        let block = |doc: &mut Document, x: f64| {
            let mut s = mendy_document::sketch::Sketch::new();
            let p: Vec<_> = [(x, 0.0), (x + 10.0, 0.0), (x + 10.0, 10.0), (x, 10.0)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
            for i in 0..4 {
                s.add_line(p[i], p[(i + 1) % 4], false);
            }
            let sketch = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
            doc.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10.0, ..Default::default() } });
        };
        block(&mut doc, 0.0);
        block(&mut doc, 20.0);
        let mut k = Kernel::new();
        let mut cad = Cad { out: k.rebuild(&doc, None), ..Default::default() };
        let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        cad.tint = cad.out.mesh.tri_face.iter().map(|f| if cad.out.faces[*f].solid == 0 { red } else { blue }).collect();
        let f = Frame { origin: DVec3::Y * 4.0, ..StdPlane::Top.frame() };
        for f in [f, Frame { y: -f.y, ..f }] {
            let cut = k.section(&f, &[]).unwrap();
            assert_eq!(cut.of, [0, 1]);
            let faces = faces_of(&cad, &cut);
            let new: Vec<usize> = (0..faces.len()).filter(|i| faces[*i].is_none()).collect();
            assert_eq!(new.len(), 2, "one face of the cut on each");
            assert!(new.iter().all(|i| cut.faces[*i].normal.dot(f.normal()) > 0.999 && (cut.faces[*i].area - 100.0).abs() < 1e-6));
            let colors = cut_colors(&cad, &cut, &faces);
            assert!(cut.mesh.tri_face.iter().zip(&colors).all(|(t, c)| *c == if cut.faces[*t].center.x < 15.0 { red } else { blue }));
        }
    }

    #[test]
    fn eigenvalues() {
        let e = principal([[2.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 0.0, 5.0]]);
        for (a, b) in e.into_iter().zip([1.0, 3.0, 5.0]) {
            assert!((a - b).abs() < 1e-9, "{e:?}");
        }
    }

    #[test]
    fn closest() {
        let t = [DVec3::ZERO, DVec3::X * 10.0, DVec3::Y * 10.0];
        assert!(closest_on_tri(DVec3::new(2.0, 2.0, 5.0), t).distance(DVec3::new(2.0, 2.0, 0.0)) < 1e-9);
        assert!(closest_on_tri(DVec3::new(-3.0, 4.0, 0.0), t).distance(DVec3::new(0.0, 4.0, 0.0)) < 1e-9);
        let s = [DVec3::ZERO, DVec3::X * 10.0, DVec3::X * 10.0];
        assert!(closest_on_tri(DVec3::new(4.0, 3.0, 0.0), s).distance(DVec3::X * 4.0) < 1e-9);
    }
}

/// Clearance Verification: bodies (or components) nearer than the clearance asked for.
fn clearance(ctx: &egui::Context, cad: &mut Cad, kernel: &mendy_kernel::Kernel, idle: bool) {
    let min = cad.eval.clearance_min;
    let stale = |v: u64, m: f64| v != cad.out_version || (m - min).abs() > 1e-12;
    if idle && cad.eval.gaps.as_ref().is_none_or(|g| stale(g.0, g.1)) && cad.eval.gap_job.as_ref().is_none_or(|j| stale(j.1.version, j.0)) {
        let bodies = kernel.bodies();
        cad.eval.gap_job = Some((min, Job::start(cad.out_version, move |p| bodies.clearances(min, p))));
    }
    if let Some((m, j)) = &cad.eval.gap_job {
        if let Some(r) = j.take() {
            let found = r.and_then(|r| r).map(|v| v.into_iter().filter(|g| !cad.one_component(g.a, g.b)).collect());
            cad.eval.gaps = Some((j.version, *m, found));
            cad.eval.gap_job = None;
        }
    }
    let mut cancel = false;
    let mut open = true;
    let mut spot = None;
    egui::Window::new("Clearance Verification").default_pos(egui::pos2(300.0, 230.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Minimum acceptable clearance:");
            ui.add(egui::DragValue::new(&mut cad.eval.clearance_min).range(0.001..=1e5).speed(0.1).suffix(" mm"));
        });
        ui.separator();
        if let Some((_, j)) = &cad.eval.gap_job {
            cancel = running(ui, cad, j, "pairs");
            return;
        }
        match &cad.eval.gaps {
            Some((_, _, Ok(v))) if v.is_empty() => {
                ui.label(if cad.out.bodies.len() < 2 { "There is only one body." } else { "Every clearance is acceptable." });
            }
            Some((_, _, Ok(v))) => {
                for (i, g) in v.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let text = if g.distance < 1e-6 { "touching or overlapping".to_string() } else { u().len(g.distance) };
                        ui.label(egui::RichText::new(format!("Clearance{}:  {text}", i + 1)).color(Color32::from_rgb(190, 0, 0)));
                        if ui.small_button("Zoom").clicked() {
                            spot = Some(((g.from + g.to) / 2.0, (g.distance * 8.0).max(20.0)));
                        }
                    });
                    ui.label(format!("    {}  with  {}", cad.body_name(g.a), cad.body_name(g.b)));
                }
            }
            Some((_, _, Err(e))) => {
                ui.label(e.as_str());
            }
            None => {
                ui.label("Finish the current sketch or command first.");
            }
        }
    });
    if let Some((p, wide)) = spot {
        cad.view_requests.push(crate::commands::ViewRequest::Spot(p, wide));
    }
    cad.eval.clearance = open;
    if cancel || !open {
        if let Some((m, j)) = cad.eval.gap_job.take() {
            cad.eval.gaps = Some((j.version, m, Err(STOPPED.into())));
        }
    }
}

/// A check going on on other threads (in the browser, done at once). Given
/// up when dropped.
pub struct Job<T> {
    /// `out_version` of the model it looks at.
    version: u64,
    progress: Arc<Progress>,
    /// In a lock: the window's state must be shareable between threads.
    rx: std::sync::Mutex<mpsc::Receiver<T>>,
    since: bevy::platform::time::Instant,
}

impl<T: Send + 'static> Job<T> {
    fn start(version: u64, work: impl FnOnce(&Progress) -> T + Send + 'static) -> Job<T> {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        let run = move || {
            let _ = tx.send(work(&p));
            crate::platform::wake();
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = std::thread::Builder::new().name("evaluate".into()).spawn(run) {
            bevy::log::error!("No thread for the check: {e}");
        }
        #[cfg(target_arch = "wasm32")]
        run();
        Job { version, progress, rx: std::sync::Mutex::new(rx), since: bevy::platform::time::Instant::now() }
    }
}

impl<T> Job<T> {
    /// What it found, once it is done; an error if its thread failed.
    fn take(&self) -> Option<Result<T, String>> {
        match self.rx.lock().ok()?.try_recv() {
            Ok(t) => Some(Ok(t)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The check stopped unexpectedly.".into())),
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.progress.stop.store(true, Relaxed);
    }
}

/// What a job found, with the version it looked at, once it is done (the
/// job is then gone).
fn done<T>(job: &mut Option<Job<T>>) -> Option<(u64, Result<T, String>)> {
    let r = job.as_ref()?.take()?;
    job.take().map(|j| (j.version, r))
}

/// How far a job has come and what it looks at, with Cancel (true when
/// pressed).
fn running<T>(ui: &mut egui::Ui, cad: &Cad, job: &Job<T>, unit: &str) -> bool {
    let p = &job.progress;
    let (done, total) = (p.done.load(Relaxed), p.total.load(Relaxed));
    ui.label(match p.doing() {
        Doing::Starting => "Starting…".to_string(),
        Doing::Pair(a, b) => format!("{}  with  {}", cad.body_name(a), cad.body_name(b)),
        Doing::Body(a) => cad.body_name(a),
        Doing::Step(s) => format!("{s}…"),
    });
    if total == 0 {
        crate::ui::busy_bar(ui, 300.0, 10.0);
    } else {
        ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_width(300.0).desired_height(10.0).fill(crate::ui::ACCENT));
        ui.label(egui::RichText::new(format!("{done} of {total} {unit}")).weak());
    }
    let mut cancel = false;
    ui.horizontal(|ui| {
        cancel = ui.button("Cancel").clicked();
        ui.label(egui::RichText::new(crate::ui::duration(job.since.elapsed().as_secs())).weak());
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    cancel
}

/// Evaluate > Compare Documents: pick the other version of the part.
pub fn start_compare(cad: &mut Cad) {
    if cad.in_assembly() {
        return cad.set_status("Compare works on parts.");
    }
    crate::platform::open(crate::platform::Pick::Compare);
}

pub fn compare_opened(cad: &mut Cad, f: crate::platform::Opened) {
    match f.text.and_then(|t| mendy_document::Document::from_json(&t)) {
        Ok(doc) => {
            cad.eval.compare_with = Some((f.name, doc));
            cad.set_status("Comparing...");
        }
        Err(e) => cad.set_status(format!("{}: {e}", f.name)),
    }
}

fn compare_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some((name, res)) = &cad.eval.compared else { return };
    let mut open = true;
    let mut spot = None;
    egui::Window::new("Compare Documents").default_pos(egui::pos2(300.0, 230.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.label(format!("This part ({}) with {name}", cad.doc.name));
        ui.separator();
        match res {
            Ok(d) => {
                egui::Grid::new("compare_volumes").show(ui, |ui| {
                    ui.label("Volume, this part:");
                    ui.label(u().volume(d.volumes.0));
                    ui.end_row();
                    ui.label(format!("Volume, {name}:"));
                    ui.label(u().volume(d.volumes.1));
                    ui.end_row();
                });
                if d.added.is_empty() && d.removed.is_empty() {
                    ui.label(egui::RichText::new("The geometry is the same.").strong());
                }
                let mut list = |ui: &mut egui::Ui, title: &str, v: &[(f64, mendy_document::DVec3)], color: Color32| {
                    if v.is_empty() {
                        return;
                    }
                    ui.label(egui::RichText::new(format!("{title} ({}, {} in all)", v.len(), u().volume(v.iter().map(|x| x.0).sum()))).color(color).strong());
                    for (i, (vol, c)) in v.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("    {}: {}", i + 1, u().volume(*vol)));
                            if ui.small_button("Zoom").clicked() {
                                spot = Some((*c, vol.cbrt() * 6.0));
                            }
                        });
                    }
                };
                list(ui, "Only in this part", &d.added, Color32::from_rgb(0, 130, 0));
                list(ui, &format!("Only in {name}"), &d.removed, Color32::from_rgb(190, 0, 0));
            }
            Err(e) => {
                ui.label(e.as_str());
            }
        }
    });
    if let Some((p, wide)) = spot {
        cad.view_requests.push(crate::commands::ViewRequest::Spot(p, wide));
    }
    if !open {
        cad.eval.compared = None;
    }
}
