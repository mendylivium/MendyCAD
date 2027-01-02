//! The Simulation tab: studies of the open part, solved by mendy-fea on
//! another thread. The study is kept with the part, its results are not.

#[cfg(not(target_arch = "wasm32"))]
pub mod ai;
mod more;
mod nearer;
mod show;
mod ui;

pub use show::{lines, model, overlay};
pub use ui::{editor, ribbon, tree};

use crate::state::{Cad, Sel};
use mendy_document::simulation::{FINISHES, Fatigue, cycles, Item, Mechanics, Study, StudyKind, Touching, What, mechanics};
use mendy_document::{DMat3, DVec3, FaceRef};
use mendy_fea::{Answer, Fineness, Frame, Heat, Hold, Load, Material, Mesh, Mode, Model, Shape, Warmth};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};

/// The entry of a study that is made or changed.
#[derive(Clone)]
pub struct Edit {
    pub item: Item,
    /// Which one of the study it is; None: a new one.
    pub which: Option<usize>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Mesh,
    Mises,
    First,
    Third,
    Moved,
    MovedX,
    MovedY,
    MovedZ,
    Safety,
    Life,
    Mode,
    Warm,
    Flow,
    /// The most at any time of a fall.
    Peak,
    Press,
    Wind,
    Shape,
}

impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Field::Mesh => "Mesh",
            Field::Mises => "Stress (von Mises)",
            Field::First => "Stress (1st principal)",
            Field::Third => "Stress (3rd principal)",
            Field::Moved => "Displacement",
            Field::MovedX => "Displacement X",
            Field::MovedY => "Displacement Y",
            Field::MovedZ => "Displacement Z",
            Field::Safety => "Factor of Safety",
            Field::Life => "Life (cycles)",
            Field::Mode => "Mode Shape",
            Field::Warm => "Temperature",
            Field::Flow => "Heat Flux",
            Field::Peak => "Highest Stress Over Time",
            Field::Press => "Pressure on the Surface",
            Field::Wind => "Flow Lines",
            Field::Shape => "Lighter Shape",
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Field::Mises | Field::First | Field::Third | Field::Peak => "MPa",
            Field::Press => "Pa",
            Field::Wind => "m/s",
            Field::Moved | Field::MovedX | Field::MovedY | Field::MovedZ => "mm",
            Field::Warm => "°C",
            Field::Flow => "W/m²",
            _ => "",
        }
    }
}

pub enum Found {
    Mesh,
    Static(Answer),
    Modes(Vec<Mode>),
    Warm(Warmth),
    /// At the worst moment, and the most of all of them.
    Drop(Answer, Vec<Vec<f64>>),
    Air(more::Drawn, mendy_fea::Blown),
    /// The shape that is left, and what it bears.
    Light(more::Drawn, Answer),
}

impl Found {
    /// Stress and how far it moves, where there is such a thing.
    pub fn steady(&self) -> Option<&Answer> {
        match self {
            Found::Static(a) | Found::Drop(a, _) | Found::Light(_, a) => Some(a),
            _ => None,
        }
    }
}

/// What a study found.
pub struct Outcome {
    pub meshes: Arc<Vec<(usize, Mesh)>>,
    /// As they were before they were made finer where it matters: what the
    /// next study of this model begins with.
    base: Arc<Vec<(usize, Mesh)>>,
    /// By body: how its material behaves.
    pub mats: Vec<Mechanics>,
    /// How thick each body is, as a round bar.
    pub thick: Vec<f64>,
    pub found: Found,
    /// In words, the most important first.
    pub says: Vec<String>,
    pub notes: Vec<String>,
    pub seconds: f64,
    /// The study it answers, to tell when it is old.
    pub study: Study,
}

type MeshKey = (u64, u64, u64, Vec<usize>);

struct Job {
    name: String,
    only_mesh: bool,
    stop: Arc<AtomicBool>,
    doing: Arc<Mutex<String>>,
    part: Arc<AtomicU32>,
    rx: Mutex<mpsc::Receiver<Result<Outcome, String>>>,
    key: MeshKey,
    /// In the browser, which has no threads: what is to be done, once it has
    /// been said on the screen for a few pictures.
    #[cfg(target_arch = "wasm32")]
    later: Mutex<Option<(u8, Box<dyn FnOnce() + Send>)>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

pub struct Sim {
    /// The study that is open.
    pub open: Option<usize>,
    pub edit: Option<Edit>,
    pub naming: Option<String>,
    pub mesh_dialog: bool,
    job: Option<Job>,
    pub outcome: Option<Arc<Outcome>>,
    mesh: Option<(MeshKey, Arc<Vec<(usize, Mesh)>>)>,
    /// `shape_version` of the model that was solved.
    solved: u64,
    pub error: Option<String>,
    pub field: Option<Field>,
    pub mode: usize,
    /// Shown bent, and how many times as much as it is (None: chosen).
    pub bent: bool,
    pub scale: Option<f64>,
    pub play: bool,
    pub phase: f64,
    /// Changes whenever what is shown does.
    pub version: u64,
}

impl Default for Sim {
    fn default() -> Self {
        Self { open: None, edit: None, naming: None, mesh_dialog: false, job: None, outcome: None, mesh: None, solved: 0, error: None, field: None, mode: 0, bent: true, scale: None, play: false, phase: 1.0, version: 0 }
    }
}

impl Sim {
    /// Results are on the screen in place of the model.
    pub fn showing(&self) -> bool {
        self.field.is_some() && self.outcome.is_some()
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// What is being done, and how far it is.
    pub fn progress(&self) -> Option<(String, f32)> {
        self.job.as_ref().map(|j| (j.doing.lock().map_or(String::new(), |d| d.clone()), f32::from_bits(j.part.load(Relaxed))))
    }

    pub fn stop(&mut self) {
        self.job = None;
    }

    pub fn hide(&mut self) {
        self.field = None;
        self.play = false;
        self.version += 1;
    }

    pub fn show(&mut self, f: Field) {
        self.field = Some(f);
        self.version += 1;
    }
}

/// Those of the part or assembly in front.
pub fn studies(cad: &Cad) -> &[Study] {
    match &cad.asm {
        Some(a) if cad.in_assembly() => &a.a.simulations,
        _ => &cad.doc.studies,
    }
}

pub fn studies_mut(cad: &mut Cad) -> &mut Vec<Study> {
    let assembly = cad.in_assembly();
    match &mut cad.asm {
        Some(a) if assembly => &mut a.a.simulations,
        _ => &mut cad.doc.studies,
    }
}

pub fn study(cad: &Cad) -> Option<&Study> {
    studies(cad).get(cad.sim.open?)
}

/// A face as an entry keeps it: in an assembly, in its component's space.
pub fn keep(cad: &Cad, face: usize) -> Option<(FaceRef, Option<u32>)> {
    let r = cad.out.faces.get(face)?.face_ref();
    let Some(asm) = cad.asm.as_ref().filter(|_| cad.in_assembly()) else { return Some((r, None)) };
    let c = asm.comp_of(&Sel::Face(face))?;
    let pose = asm.visible_pose(c)?;
    Some((FaceRef { point: pose.back(r.point), normal: pose.inverse().dir(r.normal), ..r }, Some(c)))
}

/// Which face that is now.
fn find(cad: &Cad, i: &Item, n: usize) -> Option<usize> {
    let r = i.faces.get(n)?;
    let Some(asm) = cad.asm.as_ref().filter(|_| cad.in_assembly()) else { return crate::scene::find_face(cad, r) };
    let c = *i.comps.get(n)?;
    let pose = asm.visible_pose(c)?;
    let r = FaceRef { point: pose.point(r.point), normal: pose.dir(r.normal), ..*r };
    let own = asm.bodies_of(c);
    let flat = r.normal.length_squared() > 0.5;
    let fits = |f: &&(usize, &mendy_kernel::FaceInfo)| own.contains(&f.1.solid) && f.1.planar == flat && (!flat || f.1.normal.dot(r.normal) > 0.999);
    let all: Vec<_> = cad.out.faces.iter().enumerate().collect();
    all.iter().filter(fits).min_by(|a, b| mendy_kernel::face_gap(a.1, &r).total_cmp(&mendy_kernel::face_gap(b.1, &r))).map(|f| f.0)
}

/// Put a face into an entry, or take it out again.
pub fn toggle(cad: &Cad, i: &mut Item, face: usize) {
    match (0..i.faces.len()).find(|n| find(cad, i, *n) == Some(face)) {
        Some(n) => {
            i.faces.remove(n);
            if n < i.comps.len() {
                i.comps.remove(n);
            }
        }
        None => if let Some((r, c)) = keep(cad, face) {
            i.faces.push(r);
            i.comps.extend(c);
        },
    }
}

/// Results of the study as it is now, of the model as it is now?
pub fn fresh(cad: &Cad) -> bool {
    cad.sim.outcome.as_ref().is_some_and(|o| cad.sim.solved == cad.shape_version && study(cad).is_some_and(|s| Study { name: o.study.name.clone(), ..s.clone() } == o.study))
}

pub fn new_study(cad: &mut Cad, kind: StudyKind) {
    cad.checkpoint();
    let name = (1..).map(|n| format!("{} {n}", kind.name())).find(|n| !studies(cad).iter().any(|s| s.name == *n)).unwrap();
    studies_mut(cad).push(Study::new(&name, kind));
    let last = studies(cad).len() - 1;
    open_study(cad, Some(last));
}

pub fn open_study(cad: &mut Cad, i: Option<usize>) {
    if cad.sim.open == i {
        return;
    }
    let version = cad.sim.version + 1;
    let mesh = cad.sim.mesh.take();
    cad.sim = Sim { open: i, version, mesh, ..Default::default() };
}

/// Start an entry of a study; faces that are selected go into it.
pub fn start(cad: &mut Cad, what: What) {
    let Some(s) = study(cad) else { return };
    let name = s.fresh_name(&what);
    cad.sim.hide();
    let picked: Vec<Sel> = std::mem::take(&mut cad.selection);
    cad.sim.edit = Some(Edit { item: Item { name, what, faces: vec![], comps: vec![], suppressed: false }, which: None, error: None });
    cad.selection = picked;
    take_picks(cad);
}

/// Faces that are clicked while an entry is open go into it, or out again.
pub fn take_picks(cad: &mut Cad) {
    let Some(mut e) = cad.sim.edit.take() else { return };
    let picked: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::Face(f) = s { Some(*f) } else { None }).collect();
    if !picked.is_empty() && !e.item.what.everywhere() {
        for f in picked {
            // A bolt as thick as its hole lets through, tightened as usual.
            if let (What::Bolt { .. }, true, Some(r)) = (e.item.what, e.item.faces.is_empty(), cad.out.faces.get(f).and_then(|f| f.radius).filter(|r| *r > 0.0)) {
                let d = [2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 30.0, 36.0].into_iter().rfind(|d| *d <= 2.0 * r + 1e-6).unwrap_or(2.0 * r);
                e.item.what = What::Bolt { diameter: d, newtons: tight(d) };
            }
            toggle(cad, &mut e.item, f);
        }
        e.error = None;
    }
    if !cad.selection.is_empty() {
        cad.selection.clear();
    }
    cad.sim.edit = Some(e);
}

/// OK: keep the entry.
pub fn accept(cad: &mut Cad) {
    let Some(mut e) = cad.sim.edit.take() else { return };
    let wrong = check(cad, &e.item);
    if let Err(w) = wrong {
        e.error = Some(w);
        cad.sim.edit = Some(e);
        return;
    }
    let Some(open) = cad.sim.open else { return };
    cad.checkpoint();
    if let Some(s) = studies_mut(cad).get_mut(open) {
        match e.which.filter(|i| *i < s.items.len()) {
            Some(i) => s.items[i] = e.item,
            None => s.items.push(e.item),
        }
    }
}

pub fn faces_of(cad: &Cad, i: &Item) -> Vec<usize> {
    (0..i.faces.len()).filter_map(|n| find(cad, i, n)).collect()
}

fn check(cad: &Cad, i: &Item) -> Result<(), String> {
    if i.what.everywhere() {
        return Ok(());
    }
    let f = faces_of(cad, i);
    if f.is_empty() {
        return Err("Select at least one face.".into());
    }
    let round = |f: &usize| cad.out.faces[*f].axis.is_some();
    match i.what {
        What::Roller if f.iter().any(|f| !cad.out.faces[*f].planar) => Err("Roller/Slider is for flat faces.".into()),
        What::Hinge | What::Cylinder(_) | What::Torque { .. } | What::Bearing { .. } | What::Centrifugal { .. } if !f.iter().any(round) => Err(format!("{} needs a cylindrical face.", i.what.name())),
        What::Hinge | What::Cylinder(_) | What::Bearing { .. } if !f.iter().all(round) => Err(format!("{} is for cylindrical faces only.", i.what.name())),
        What::Bolt { .. } if f.len() < 2 || !f.iter().all(round) => Err("A bolt needs the round faces of two holes: under its head, and at its nut or thread.".into()),
        What::Moved(m) if m.iter().all(|x| x.is_none()) => Err("Set at least one direction.".into()),
        _ => Ok(()),
    }
}

/// What a bolt is usually tightened to: 70 % of what grade 8.8 bears.
pub fn tight(d: f64) -> f64 {
    (0.7 * 600.0 * thread(d) / 100.0).round() * 100.0
}

/// The section of its thread, mm2.
fn thread(d: f64) -> f64 {
    0.58 * d * d
}

/// Where a bolt presses.
#[derive(Clone)]
struct Spot {
    head: Vec<(usize, u32)>,
    nut: Vec<(usize, u32)>,
    along: DVec3,
    at: DVec3,
    long: f64,
}

/// From its holes: the flat faces about their outer ends, or the hole
/// itself where there is none (a thread).
fn spot(cad: &Cad, holes: &[usize], bodies: &[usize]) -> Option<Spot> {
    let o = &cad.out;
    let (at, d) = o.faces[*holes.first()?].axis?;
    let d = d.normalize_or_zero();
    // How far each hole reaches along the axis.
    let reach = |f: usize| o.faces[f].edges.iter().flat_map(|e| &o.edges[*e].points).map(|p| (*p - at).dot(d)).fold((f64::MAX, f64::MIN), |s, x| (s.0.min(x), s.1.max(x)));
    let high = *holes.iter().max_by(|a, b| reach(**a).1.total_cmp(&reach(**b).1))?;
    let low = *holes.iter().min_by(|a, b| reach(**a).0.total_cmp(&reach(**b).0))?;
    if high == low {
        return None;
    }
    let of = |f: usize| Some((bodies.iter().position(|b| *b == o.faces[f].solid)?, f as u32));
    let end = |f: usize, up: f64| -> Option<(Vec<(usize, u32)>, f64)> {
        let to = if up > 0.0 { reach(f).1 } else { reach(f).0 };
        let flat: Vec<_> = (0..o.faces.len()).filter(|g| {
            let x = &o.faces[*g];
            x.solid == o.faces[f].solid && x.planar && x.normal.dot(d) * up > 0.99 && x.edges.iter().any(|e| o.faces[f].edges.contains(e))
        }).filter_map(of).collect();
        Some(if flat.is_empty() { (vec![of(f)?], (reach(f).0 + reach(f).1) / 2.0) } else { (flat, to) })
    };
    let ((head, a), (nut, b)) = (end(high, 1.0)?, end(low, -1.0)?);
    Some(Spot { head, nut, along: -d, at, long: (a - b).abs().max(1e-3) })
}

/// All that a study needs, taken from the model.
struct Ask {
    study: Study,
    shapes: Vec<(usize, Shape)>,
    mats: Vec<Mechanics>,
    dens: Vec<f64>,
    names: Vec<String>,
    items: Vec<(Item, Vec<(usize, u32)>, Option<(DVec3, DVec3)>)>,
    /// One for each entry that is a bolt.
    bolts: Vec<(String, f64, f64, Spot)>,
    notes: Vec<String>,
    how: Option<f64>,
    mesh: Option<Arc<Vec<(usize, Mesh)>>>,
    only_mesh: bool,
}

fn gather(cad: &Cad, only_mesh: bool) -> Result<(Ask, MeshKey), String> {
    let study = study(cad).ok_or("Open or create a study first.")?.clone();
    let out = &cad.out;
    let bodies: Vec<usize> = (0..out.bodies.len()).filter(|b| !out.bodies[*b].surface && !cad.body_hidden(*b)).collect();
    if bodies.is_empty() {
        return Err("There is no solid body to study.".into());
    }
    let (mut mats, mut dens, mut names, mut notes) = (vec![], vec![], vec![], vec![]);
    for b in &bodies {
        let name = cad.body_name(*b);
        let m = out.labels.get(*b).map_or(&cad.doc.material, |l| &l.material);
        let k = m.as_deref().and_then(mechanics);
        if k.is_none() && cad.in_assembly() {
            notes.push(format!("{name} has no material: taken as steel."));
        } else if k.is_none() && !only_mesh && study.kind != StudyKind::Airflow {
            return Err("Apply a material first: right-click Material in the tree, or Material in the Simulation tab.".into());
        }
        mats.push(k.unwrap_or(mechanics("Plain Carbon Steel").unwrap()));
        dens.push(cad.density(*b).unwrap_or(7800.0));
        names.push(name);
    }
    let shapes: Vec<(usize, Shape)> = bodies.iter().map(|b| (*b, shape(cad, *b))).collect();
    let (mut items, mut bolts) = (vec![], vec![]);
    for i in study.items.iter().filter(|i| !i.suppressed) {
        let f = faces_of(cad, i);
        if !i.what.everywhere() {
            check(cad, i).map_err(|e| format!("{}: {e}", i.name))?;
            if f.len() < i.faces.len() && !only_mesh {
                return Err(format!("{}: a face of it is gone. Edit it.", i.name));
            }
        }
        if let What::Bolt { diameter, newtons } = i.what {
            let s = spot(cad, &f, &bodies).ok_or_else(|| format!("{}: choose the holes of two bodies on one axis.", i.name))?;
            bolts.push((i.name.clone(), diameter, newtons, s));
            continue;
        }
        let on: Vec<(usize, u32)> = f.iter().filter_map(|f| Some((bodies.iter().position(|b| *b == out.faces[*f].solid)?, *f as u32))).collect();
        items.push((i.clone(), on, f.iter().find_map(|f| out.faces[*f].axis)));
    }
    // (One that is made lighter is divided evenly and finer.)
    let fine = if study.kind == StudyKind::Topology { study.fine + 1000.0 } else { study.fine };
    let key = (cad.shape_version, fine.to_bits(), study.size.unwrap_or(0.0).to_bits(), bodies);
    let mesh = cad.sim.mesh.as_ref().filter(|m| m.0 == key).map(|m| m.1.clone());
    Ok((Ask { how: study.size, study, shapes, mats, dens, names, items, bolts, notes, mesh, only_mesh }, key))
}

/// A body as triangles, with its edges.
fn shape(cad: &Cad, body: usize) -> Shape {
    let (o, mut s) = (&cad.out, Shape::default());
    let p = |i: u32| {
        let [x, y, z] = o.mesh.positions[i as usize];
        DVec3::new(x as f64, y as f64, z as f64)
    };
    for (t, f) in o.mesh.indices.chunks_exact(3).zip(&o.mesh.tri_face) {
        if o.faces.get(*f).is_some_and(|x| x.solid == body) {
            s.triangles.push([p(t[0]), p(t[1]), p(t[2])]);
            s.face.push(*f as u32);
            s.up.push([t[0], t[1], t[2]].map(|i| DVec3::from(o.mesh.normals[i as usize].map(f64::from)).normalize_or_zero()));
        }
    }
    let mut beside: Vec<Vec<u32>> = vec![vec![]; o.edges.len()];
    for (f, x) in o.faces.iter().enumerate() {
        x.edges.iter().for_each(|e| if let Some(b) = beside.get_mut(*e) { b.push(f as u32) });
    }
    for (e, b) in o.edges.iter().zip(beside) {
        if e.solid == body && e.points.len() > 1 {
            s.edges.push((e.points.clone(), b));
        }
    }
    s
}

pub fn run(cad: &mut Cad, only_mesh: bool) {
    cad.sim.error = None;
    let (ask, key) = match gather(cad, only_mesh) {
        Ok(a) => a,
        Err(e) => {
            cad.sim.error = Some(e);
            return;
        }
    };
    cad.sim.hide();
    let (tx, rx) = mpsc::channel();
    let (stop, doing, part) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(if cfg!(target_arch = "wasm32") { "Calculating. The page stands still until it is done." } else { "Meshing" }.to_string())), Arc::new(AtomicU32::new(0)));
    let name = ask.study.name.clone();
    let (s, d, p) = (stop.clone(), doing.clone(), part.clone());
    let work = move || {
        let tell = |what: &str, at: f64| {
            if let Ok(mut d) = d.lock() && *d != what {
                *d = what.into();
            }
            p.store((at as f32).to_bits(), Relaxed);
            s.load(Relaxed)
        };
        let _ = tx.send(answer(ask, &tell));
        crate::platform::wake();
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = std::thread::Builder::new().name("simulation".into()).stack_size(16 << 20).spawn(work) {
        cad.sim.error = Some(format!("No thread for the study: {e}"));
        return;
    }
    cad.sim.job = Some(Job { name, only_mesh, stop, doing, part, rx: Mutex::new(rx), key, #[cfg(target_arch = "wasm32")] later: Mutex::new(Some((3, Box::new(work)))) });
}

/// The model has another number now, and is the same.
pub fn renumbered(cad: &mut Cad, from: u64) {
    let to = cad.shape_version;
    let s = &mut cad.sim;
    if s.solved == from {
        s.solved = to;
    }
    if let Some(m) = s.mesh.as_mut().filter(|m| m.0.0 == from) {
        m.0.0 = to;
    }
    if let Some(j) = s.job.as_mut().filter(|j| j.key.0 == from) {
        j.key.0 = to;
    }
}

/// Each frame: results that came, faces that were clicked, the animation.
pub fn frame(ctx: &bevy_egui::egui::Context, cad: &mut Cad) {
    if cad.sim.open.is_none() && cad.sim.job.is_none() {
        return;
    }
    poll(cad);
    if cad.sim.edit.is_some() {
        if cad.pm.is_some() || cad.sketch.is_some() || cad.in_assembly() && cad.asm.as_ref().is_some_and(|a| a.busy()) {
            cad.sim.edit = None;
        } else {
            if !cad.selection.is_empty() {
                take_picks(cad);
            }
            // Enter in a field only ends the typing.
            use bevy_egui::egui::Key;
            let typing = bevy_egui::egui::Id::new("sim_typing");
            let was = ctx.data(|d| d.get_temp::<bool>(typing)).unwrap_or(false);
            let now = ctx.text_edit_focused();
            ctx.data_mut(|d| d.insert_temp(typing, now));
            if !was && !now {
                let (enter, esc) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                if enter {
                    accept(cad);
                } else if esc {
                    cad.sim.edit = None;
                }
            }
        }
    }
    if cad.sim.play && cad.sim.showing() {
        let t = ctx.input(|i| i.time) * std::f64::consts::TAU / 2.0;
        let modes = cad.sim.outcome.as_ref().is_some_and(|o| matches!(o.found, Found::Modes(_)));
        cad.sim.phase = if modes { t.sin() } else { (1.0 - t.cos()) / 2.0 };
        cad.sim.version += 1;
        ctx.request_repaint();
    }
}

/// Take what has been found, once it is there.
fn poll(cad: &mut Cad) {
    if cad.sim.open.is_some_and(|i| i >= studies(cad).len()) {
        open_study(cad, None);
    }
    let Some(j) = &cad.sim.job else { return };
    #[cfg(target_arch = "wasm32")]
    {
        crate::platform::wake();
        let ready = j.later.lock().ok().and_then(|mut l| {
            let left = l.as_mut()?;
            left.0 -= 1;
            if left.0 == 0 { l.take() } else { None }
        });
        if let Some((_, work)) = ready {
            work();
        }
    }
    let got = match j.rx.lock().map(|r| r.try_recv()) {
        Ok(Ok(r)) => r,
        Ok(Err(mpsc::TryRecvError::Empty)) => return,
        _ => Err("The study stopped unexpectedly.".into()),
    };
    let j = cad.sim.job.take().unwrap();
    match got {
        Ok(o) => {
            if !o.base.is_empty() {
                cad.sim.mesh = Some((j.key.clone(), o.base.clone()));
            }
            let field = match (&o.found, j.only_mesh) {
                (Found::Mesh, _) | (_, true) => Field::Mesh,
                (Found::Static(_), _) => Field::Mises,
                (Found::Modes(_), _) => Field::Mode,
                (Found::Warm(_), _) => Field::Warm,
                (Found::Drop(..), _) => Field::Peak,
                (Found::Air(..), _) => Field::Press,
                (Found::Light(..), _) => Field::Shape,
            };
            cad.set_status(&o.says.first().cloned().unwrap_or(format!("{} is done.", j.name)));
            cad.sim.outcome = Some(Arc::new(o));
            cad.sim.solved = j.key.0;
            cad.sim.mode = 0;
            cad.sim.phase = 1.0;
            cad.sim.show(field);
        }
        Err(e) if e == "Stopped." => {}
        Err(e) => cad.sim.error = Some(e),
    }
}

/// The work itself, on its own thread.
fn answer(mut a: Ask, tell: &dyn Fn(&str, f64) -> bool) -> Result<Outcome, String> {
    let begin = bevy::platform::time::Instant::now();
    if more::meshless(a.study.kind) && !a.only_mesh {
        let (found, says, notes) = more::air(&a, tell)?;
        return Ok(Outcome { meshes: Arc::new(vec![]), base: Arc::new(vec![]), mats: a.mats, thick: vec![], found, says, notes, seconds: begin.elapsed().as_secs_f64(), study: a.study });
    }
    let volume_of = |s: &Shape| s.triangles.iter().map(|t| t[0].dot(t[1].cross(t[2])) / 6.0).sum::<f64>();
    let mut coarser = false;
    let meshes = match a.mesh.take() {
        Some(m) => m,
        None => {
            let n = a.shapes.len();
            let whole: f64 = a.shapes.iter().map(|s| volume_of(&s.1)).sum();
            let mut out = vec![];
            for (i, (b, s)) in a.shapes.iter().cloned().enumerate() {
                let name = &a.names[i];
                if tell(&if n > 1 { format!("Meshing {name}") } else { "Meshing".into() }, i as f64 / n as f64) {
                    return Err("Stopped.".into());
                }
                let volume = volume_of(&s);
                let area: f64 = s.triangles.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum();
                let how = match a.how {
                    Some(size) => Fineness { size, least: size / 12.0, off: 0.12 },
                    None => {
                        let mut f = Fineness::usual(volume, area, a.study.fine);
                        if a.study.kind == StudyKind::Topology {
                            // Some 12 000 pieces in all.
                            let size = (whole / if cfg!(target_arch = "wasm32") { 300.0 } else { 1000.0 }).cbrt() / a.study.fine.max(0.05);
                            f = Fineness { size: f.size.min(size), least: size / 4.0, ..f };
                        }
                        f
                    }
                };
                let most = if cfg!(target_arch = "wasm32") { 60_000 } else { 400_000 };
                // Thin or finely detailed ones are tried again, coarser, unless
                // the size was asked for.
                let mut how = how;
                let mut left = if a.how.is_none() { 3 } else { 0 };
                let m = loop {
                    match mendy_fea::divide(s.clone(), how, most, &|| tell("Meshing", i as f64 / n as f64)) {
                        Err(e) if left > 0 && e.contains("too large") => {
                            left -= 1;
                            how = Fineness { size: how.size * 1.6, least: how.least * 1.6, ..how };
                            coarser = true;
                        }
                        r => break r,
                    }
                }.map_err(|e| if n > 1 && e != "Stopped." { format!("{name}: {e}") } else { e })?;
                out.push((b, m));
            }
            Arc::new(out)
        }
    };
    let (nodes, tets) = meshes.iter().fold((0, 0), |s, m| (s.0 + m.1.nodes.len(), s.1 + m.1.tets.len()));
    let mut notes = vec![format!("Mesh: {tets} elements, {nodes} nodes")];
    notes.append(&mut a.notes);
    if coarser {
        notes.push("The part is thin or has much detail: the mesh is coarser than usual, so the stress is less exact.".into());
    }
    let mut meshes = meshes;
    let base = meshes.clone();
    let thick: Vec<f64> = meshes.iter().map(|(_, m)| {
        let area: f64 = m.skin.iter().map(|s| { let p = [s[0], s[1], s[2]].map(|i| m.nodes[i as usize]); (p[1] - p[0]).cross(p[2] - p[0]).length() / 2.0 }).sum();
        4.0 * m.volume() / area.max(1e-12)
    }).collect();
    let finish = |meshes: &Arc<Vec<(usize, Mesh)>>, found, says, notes| Ok(Outcome {
        thick: thick.clone(), meshes: meshes.clone(), base: base.clone(), mats: a.mats.clone(), found, says, notes, seconds: begin.elapsed().as_secs_f64(), study: a.study.clone() });
    let done = |found, says, notes| finish(&base, found, says, notes);
    if a.only_mesh {
        return done(Found::Mesh, vec![format!("{tets} elements, {nodes} nodes")], notes);
    }
    let mats: Vec<Material> = a.mats.iter().zip(&a.dens).map(|(m, d)| Material { e: m.elastic * 1e3, nu: m.poisson, density: d * 1e-12, expansion: m.expansion * 1e-6, conductivity: m.conductivity, heat: m.heat }).collect();
    let mut m = Model { bodies: meshes.iter().zip(&mats).map(|((_, x), k)| (x.clone(), Some(*k))).collect(), names: a.names.clone(), ..Default::default() };
    if a.study.touching == Touching::Bonded && meshes.len() > 1 {
        let size = m.bodies.iter().flat_map(|b| &b.0.nodes).fold((DVec3::MAX, DVec3::MIN), |s, p| (s.0.min(*p), s.1.max(*p)));
        let pairs = m.bond((size.1 - size.0).length() * 1e-4);
        notes.push(match pairs.len() {
            0 => "No bodies touch: none are bonded.".into(),
            n => format!("Bonded: {n} pair(s) of bodies that touch"),
        });
    }
    // Frequencies, buckling and heat have no bodies that come apart.
    if a.study.touching == Touching::Contact && meshes.len() > 1 {
        let size = m.bodies.iter().flat_map(|b| &b.0.nodes).fold((DVec3::MAX, DVec3::MIN), |s, p| (s.0.min(*p), s.1.max(*p)));
        let size = (size.1 - size.0).length();
        let pairs = if a.study.kind == StudyKind::Static { m.touch(size * 2e-3, a.study.friction.max(0.0), &|_, _| true) } else { m.bond(size * 1e-4) };
        notes.push(match (pairs.len(), a.study.kind) {
            (0, _) => "No bodies touch.".into(),
            (n, StudyKind::Static) => format!("Contact: {n} pair(s) of bodies, friction {}", num(a.study.friction)),
            (n, _) => format!("{n} pair(s) of bodies that touch are taken as bonded: only a static study has contact."),
        });
    }
    if a.study.kind == StudyKind::Static {
        m.bolts = a.bolts.iter().map(|(_, d, n, s)| mendy_fea::Bolt { head: s.head.clone(), nut: s.nut.clone(), along: s.along, near: Some((s.at, 0.85 * d.max(0.1))), pull: *n, stiff: 205_000.0 * thread(*d) / s.long }).collect();
    } else if !a.bolts.is_empty() {
        notes.push("Bolts only count in a static study.".into());
    }
    if a.study.kind == StudyKind::Thermal {
        let heats: Vec<Heat> = a.items.iter().filter_map(|(i, f, _)| heat(&i.what, f)).collect();
        if heats.is_empty() {
            return Err("Add a thermal load first.".into());
        }
        // Where bodies are bonded heat goes over freely: as stiff for it as
        // the springs are for bending.
        let least = |g: &dyn Fn(&Material) -> f64| mats.iter().map(g).fold(f64::MAX, f64::min);
        let each = least(&|m| m.conductivity) * 1e-3 / least(&|m| m.e);
        let bridges: Vec<_> = m.springs.iter().map(|(s, k)| (s.clone(), k.x_axis.x * each)).collect();
        m.springs.clear();
        let w = mendy_fea::warmth(&m, &heats, &bridges, None, tell)?.remove(0);
        let all = || w.at.iter().flatten().copied();
        let (lo, hi) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
        let mut says = vec![format!("The hottest place is {} °C, the coolest {} °C.", num(hi), num(lo))];
        let named = a.items.iter().filter(|x| heat(&x.0.what, &x.1).is_some());
        says.extend(named.zip(&w.watts).map(|(i, q)| format!("{}: {} W {}", i.0.name, num(q.abs()), if *q >= 0.0 { "in" } else { "out" })));
        return done(Found::Warm(w), says, notes);
    }
    if a.study.kind == StudyKind::Drop {
        let (found, says, more) = more::drop(&a, &m, &meshes, tell)?;
        notes.extend(more);
        return done(found, says, notes);
    }
    for (i, f, axis) in a.items.iter().filter(|i| !i.0.what.keeps()) {
        put(&mut m, &i.what, f, *axis).map_err(|e| format!("{}: {e}", i.name))?;
    }
    match a.study.kind {
        StudyKind::Topology => {
            let (found, says, more) = more::lighter(&a, &m, tell)?;
            notes.extend(more);
            done(found, says, notes)
        }
        StudyKind::Frequency => {
            m.loads.clear();
            let f = mendy_fea::frequencies(&m, a.study.modes.clamp(1, 30), tell)?;
            let first = f.iter().find(|f| f.value > 0.0);
            let mut says = vec![first.map_or("It has no frequency.".into(), |f| format!("It rings first at {} Hz ({} rpm).", num(f.value), num(f.value * 60.0)))];
            if m.holds.is_empty() {
                says.push("Nothing holds it: the first six modes are how it flies.".into());
            }
            done(Found::Modes(f), says, notes)
        }
        StudyKind::Buckling => {
            if m.loads.is_empty() {
                return Err("Add a load first.".into());
            }
            let f = mendy_fea::buckling(&m, a.study.modes.clamp(1, 30), tell)?;
            let l = f[0].value;
            let says = vec![if l > 1.0 { format!("It does not buckle: it could take {} times these loads before it gives way sideways.", num(l)) } else { format!("It buckles: it gives way sideways at {} times these loads.", num(l)) }, "The stress may be too high long before that: run a static study as well.".into()];
            done(Found::Modes(f), says, notes)
        }
        _ => {
            if m.loads.is_empty() && m.bolts.is_empty() && !m.holds.iter().any(|h| h.to.iter().flatten().any(|x| *x != 0.0)) {
                return Err("Add a load first.".into());
            }
            let mut r = mendy_fea::steady(&m, tell)?;
            // Finer where round faces bear the most, until that changes little.
            let small = if cfg!(target_arch = "wasm32") { 12_000 } else { 60_000 };
            if a.how.is_none() && !coarser && m.touches.is_empty() && m.bolts.is_empty() && tets < small {
                let share = |b: usize, s: &[f64; 6]| { let (most, is) = limit(&a.mats[b], s); is / most.max(1e-9) };
                let (first, mut near) = nearer::hot(&m, &r, &share);
                let (mut was, mut all, mut times) = (first, vec![vec![]; meshes.len()], 0);
                while times < 3 && near.iter().any(|n| !n.is_empty()) {
                    tell("Finer where the stress is high", times as f64 / 3.0);
                    let mut new = (*meshes).clone();
                    let mut went = Ok(());
                    for (i, (b, s)) in a.shapes.iter().enumerate() {
                        if near[i].is_empty() {
                            continue;
                        }
                        all[i].append(&mut near[i]);
                        let area: f64 = s.triangles.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum();
                        let how = Fineness::usual(volume_of(s), area, a.study.fine);
                        match mendy_fea::divide_near(s.clone(), how, &all[i], small * 3, &|| tell("Finer where the stress is high", times as f64 / 3.0)) {
                            Ok(m) => new[i] = (*b, m),
                            Err(e) => went = Err(e),
                        }
                    }
                    let next = went.and_then(|_| {
                        let mut n = Model { bodies: new.iter().zip(&mats).map(|((_, x), k)| (x.clone(), Some(*k))).collect(), ..Default::default() };
                        if a.study.touching == Touching::Bonded && new.len() > 1 {
                            let size = n.bodies.iter().flat_map(|b| &b.0.nodes).fold((DVec3::MAX, DVec3::MIN), |s, p| (s.0.min(*p), s.1.max(*p)));
                            n.bond((size.1 - size.0).length() * 1e-4);
                        }
                        for (i, f, axis) in a.items.iter().filter(|i| !i.0.what.keeps()) {
                            put(&mut n, &i.what, f, *axis)?;
                        }
                        let r = mendy_fea::steady(&n, tell)?;
                        Ok((n, r))
                    });
                    match next {
                        Err(e) if e == "Stopped." => return Err(e),
                        // (What there is already will do.)
                        Err(_) => break,
                        Ok((n, x)) => (m, r) = (n, x),
                    }
                    meshes = Arc::new(new);
                    times += 1;
                    let (now, more) = nearer::hot(&m, &r, &share);
                    let still = (now / was - 1.0).abs() < 0.025;
                    (was, near) = (now, more);
                    if still {
                        break;
                    }
                }
                if times > 0 {
                    let (nodes, tets) = meshes.iter().fold((0, 0), |s, m| (s.0 + m.1.nodes.len(), s.1 + m.1.tets.len()));
                    notes[0] = format!("Mesh: {tets} elements, {nodes} nodes, made finer where round faces bear the most");
                }
            }
            let mut says = verdict(&r, &a, &meshes);
            // The highest place may be one that no mesh has a number for.
            let never = nearer::endless(&m);
            let mut high: Vec<(f64, usize, usize)> = r.stress.iter().enumerate().flat_map(|(b, s)| s.iter().enumerate().map(move |(i, s)| (mendy_fea::mises(s), b, i))).collect();
            high.sort_by(|a, b| b.0.total_cmp(&a.0));
            let sure = |x: &&(f64, usize, usize)| !nearer::beside(&never[x.1], meshes[x.1].1.nodes[x.2]);
            if let (Some(top), Some(next)) = (high.first(), high.iter().find(sure)) && next.0 < 0.97 * top.0 {
                says.push(format!("Away from fixtures and sharp inside corners: {} MPa", num(next.0)));
                notes.push("The highest stress is at a fixture or a sharp inside corner. There it grows the finer the mesh is, and is no true number: go by the places away from it, or give the corner its fillet.".into());
            }
            if let Some(f) = a.study.fatigue {
                let least = r.stress.iter().enumerate().flat_map(|(b, s)| s.iter().map(|s| life(&a.mats[b], s, f, thick[b])).collect::<Vec<_>>()).fold(ENDLESS, f64::min);
                let loads = if f.reversed { "Loads that go to and fro" } else { "Loads that come and go" };
                says.push(if least >= ENDLESS {
                    format!("{loads}: it lasts for ever.")
                } else {
                    format!("{loads}: it lasts about {} times before it cracks.", turns(least))
                });
                notes.push("Life is an estimate after Shigley, for 99 of 100 parts; welds and rust shorten it.".into());
            }
            for (h, i) in r.reactions.iter().zip(a.items.iter().filter(|i| i.0.what.holds())) {
                notes.push(format!("{} pushes back with {} N ({}, {}, {})", i.0.name, num(h.length()), num(h.x), num(h.y), num(h.z)));
            }
            for ((name, d, ..), (pull, across)) in a.bolts.iter().zip(&r.bolts) {
                let part = pull.max(0.0) / (600.0 * thread(*d));
                notes.push(format!("{name} (M{}) pulls with {} N, {} % of what grade 8.8 bears, and is pushed across with {} N", num(*d), num(*pull), (part * 100.0).round(), num(*across)));
                if part > 1.0 {
                    says.insert(1, format!("{name} is overloaded: use a thicker one or more of them."));
                }
            }
            for ((x, y), f) in &r.contacts {
                notes.push(format!("{} presses on {} with {} N", a.names[*y], a.names[*x], num(f.length())));
            }
            if r.error > 0.1 {
                notes.push(format!("The stress differs by about {} % from element to element: make the mesh finer.", (r.error * 100.0).round()));
            }
            finish(&meshes, Found::Static(r), says, notes)
        }
    }
}

/// The most a material bears, and what of the stress is to be held against
/// it: brittle ones break where they are pulled.
pub fn limit(m: &Mechanics, s: &[f64; 6]) -> (f64, f64) {
    if m.yields > 0.0 { (m.yields, mendy_fea::mises(s)) } else { (m.tensile, mendy_fea::principal(s)[0].max(0.0)) }
}

pub fn safety(m: &Mechanics, s: &[f64; 6]) -> f64 {
    let (most, is) = limit(m, s);
    if is <= most / 1000.0 { 1000.0 } else { most / is }
}

/// More turns than anything makes.
pub const ENDLESS: f64 = 1e9;

/// How many times the loads can come and go.
pub fn life(m: &Mechanics, s: &[f64; 6], f: Fatigue, thick: f64) -> f64 {
    let v = mendy_fea::mises(s);
    // A middle that presses together does no harm.
    let middle = if s[0] + s[1] + s[2] > 0.0 { v / 2.0 } else { 0.0 };
    let (swing, middle) = if f.reversed { (v, 0.0) } else { (v / 2.0, middle) };
    cycles(m, swing, middle, FINISHES[f.finish.min(FINISHES.len() - 1)].1, thick).unwrap_or(ENDLESS).clamp(1.0, ENDLESS)
}

/// 12 000, 3.4 million.
pub fn turns(n: f64) -> String {
    match n {
        n if n >= ENDLESS => "endless".into(),
        n if n >= 1e6 => format!("{} million", num((n / 1e5).round() / 10.0)),
        n if n >= 1e4 => format!("{} 000", (n / 1e3).round()),
        n => format!("{}", n.round()),
    }
}

fn verdict(r: &Answer, a: &Ask, meshes: &[(usize, Mesh)]) -> Vec<String> {
    let mut worst = (f64::MAX, 0, 0);
    let (mut most, mut far) = (0.0f64, 0.0f64);
    for (b, s) in r.stress.iter().enumerate() {
        for (i, s) in s.iter().enumerate() {
            let k = safety(&a.mats[b], s);
            if k < worst.0 {
                worst = (k, b, i);
            }
            most = most.max(mendy_fea::mises(s));
        }
        far = far.max(r.moves[b].iter().map(|u| u.length()).fold(0.0, f64::max));
    }
    let brittle = a.mats[worst.1].yields <= 0.0;
    let p = meshes[worst.1].1.nodes[worst.2];
    vec![
        if worst.0 >= 1000.0 {
            "It holds: these loads are hardly felt.".into()
        } else if worst.0 >= 1.0 {
            format!("It holds: it could take {} times these loads before it {}.", num(worst.0), if brittle { "breaks" } else { "yields" })
        } else {
            format!("It does not hold: it {} at {} times these loads.", if brittle { "breaks" } else { "yields" }, num(worst.0))
        },
        format!("Highest stress (von Mises): {} MPa", num(most)),
        format!("It moves {} mm at most", num(far)),
        format!("Lowest factor of safety: {} at ({}, {}, {}){}", num(worst.0), num(p.x), num(p.y), num(p.z), if meshes.len() > 1 { format!(", in {}", a.names[worst.1]) } else { String::new() }),
    ]
}

fn heat(w: &What, f: &[(usize, u32)]) -> Option<Heat> {
    let f = f.to_vec();
    Some(match *w {
        What::Temperature { celsius } => Heat::Held(f, celsius),
        What::HeatPower { watts } => Heat::Power(f, watts),
        What::HeatFlux { w_m2 } => Heat::Flux(f, w_m2),
        What::Convection { w_m2k, air } => Heat::Air(f, w_m2k, air),
        What::Radiation { emissivity, around } => Heat::Shine(f, emissivity, around),
        _ => return None,
    })
}

fn put(m: &mut Model, w: &What, f: &[(usize, u32)], axis: Option<(DVec3, DVec3)>) -> Result<(), String> {
    let faces = f.to_vec();
    let no_axis = "It needs a cylindrical face.";
    let hold = |frame, to| Hold { faces: f.to_vec(), frame, to };
    let some = |b: bool| b.then_some(0.0);
    let sign = |r: bool| if r { -1.0 } else { 1.0 };
    match *w {
        What::Fixed => m.holds.push(hold(Frame::Space(DMat3::IDENTITY), [Some(0.0); 3])),
        What::Roller => m.holds.push(hold(Frame::Normal, [Some(0.0), None, None])),
        What::Hinge => {
            let (o, d) = axis.ok_or(no_axis)?;
            m.holds.push(hold(Frame::Axis(o, d), [Some(0.0), None, Some(0.0)]));
        }
        What::Cylinder(c) => {
            let (o, d) = axis.ok_or(no_axis)?;
            m.holds.push(hold(Frame::Axis(o, d), c.map(some)));
        }
        What::Moved(to) => m.holds.push(hold(Frame::Space(DMat3::IDENTITY), to)),
        What::Force { newtons, toward, reverse, each } => {
            let n = newtons * sign(reverse);
            let per: Vec<Vec<(usize, u32)>> = if each { faces.iter().map(|f| vec![*f]).collect() } else { vec![faces] };
            for f in per {
                match toward.vector() {
                    Some(d) => m.loads.push(Load::Force(f, d * n)),
                    None => {
                        let area = m.area(&f);
                        m.loads.push(Load::Pressure(f, n / area.max(1e-12)));
                    }
                }
            }
        }
        What::Pressure { mpa, reverse } => m.loads.push(Load::Pressure(faces, mpa * sign(reverse))),
        What::Torque { nm, reverse } => {
            let (o, d) = axis.ok_or(no_axis)?;
            m.loads.push(Load::Torque(faces, o, d, nm * 1e3 * sign(reverse)));
        }
        What::Bearing { newtons, toward, reverse } => {
            let d = toward.vector().unwrap_or(DVec3::X);
            m.loads.push(Load::Bearing(faces, d * newtons * sign(reverse)));
        }
        What::Gravity { times, toward, reverse } => m.loads.push(Load::Gravity(toward.vector().unwrap_or(DVec3::Y) * (-9806.65 * times * sign(reverse)))),
        What::Centrifugal { rpm } => {
            let (o, d) = axis.ok_or(no_axis)?;
            m.loads.push(Load::Spin(o, d, rpm * std::f64::consts::TAU / 60.0, 0.0));
        }
        What::Heated { celsius } => {
            for b in 0..m.bodies.len() {
                let n = m.bodies[b].0.nodes.len();
                m.loads.push(Load::Warm(b, vec![celsius - 20.0; n]));
            }
        }
        What::Bolt { .. } | What::Kept => {}
        _ => return Err("This is for thermal studies.".into()),
    }
    Ok(())
}

/// A number as short as it can be read.
pub fn num(x: f64) -> String {
    let a = x.abs();
    if a == 0.0 {
        return "0".into();
    }
    if !(1e-3..1e6).contains(&a) {
        return format!("{x:.3e}");
    }
    let d = (3 - a.log10().floor() as i32).clamp(0, 6) as usize;
    let s = format!("{x:.d$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A force in words: N, or kN when it is large.
pub fn force(x: f64) -> String {
    if x.abs() >= 1e5 { format!("{} kN", num(x / 1000.0)) } else { format!("{} N", num(x)) }
}

/// The faces to light up: those of the open entry.
pub fn lit(cad: &Cad) -> Vec<usize> {
    cad.sim.edit.as_ref().map_or(vec![], |e| faces_of(cad, &e.item))
}
