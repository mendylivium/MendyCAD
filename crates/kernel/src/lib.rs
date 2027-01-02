//! Geometry kernel: rebuilds a [`Document`]'s feature tree into B-rep solids
//! using OpenCascade (through `cadrum`), and tessellates the result for
//! display and picking.

pub mod assembly;
pub mod extra;
pub mod import;
pub mod hlr;
pub mod sheet;
pub mod flex;
mod deform;
mod surface;
mod surfaces;
pub mod weld;
mod plastic;
mod dome;
mod loft;
mod sweep;

use cadrum::{BSplineEnd, Boolean, ProfileOrient, Edge, Solid, SurfaceKind, Tessellation};
pub use mendy_kernel_types::{BodyInfo, BuildOutput, Cut, EdgeInfo, FaceInfo, RenderMesh, face_frame, prof, set_cache_budget, set_image_quality, set_large_quality};
use mendy_kernel_types::{cache_budget, image_quality, large_quality, polyline_mid};
use mendy_document::profile::{self, Region, Seg};
use mendy_document::sketch::{EdgeSpot, EntityKind, Sketch};
use mendy_document::*;
use std::collections::HashMap;
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

// ---------- glam version bridge (bevy uses 0.33, cadrum 0.34) ----------
fn k(v: DVec3) -> cadrum::DVec3 {
    cadrum::DVec3::new(v.x, v.y, v.z)
}
fn d(v: cadrum::DVec3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Cut,
    Intersect,
}

#[derive(Clone)]
struct Tool {
    solids: Vec<Solid>,
    op: Op,
}

#[derive(Clone, Default)]
struct State {
    body: Vec<Solid>,
    /// Surface bodies: open shells, kept away from booleans.
    surf: Vec<Solid>,
    surf_info: Vec<BodyInfo>,
    /// While a feature is built: how many leading bodies it must not change,
    /// and whether its result stays a body of its own.
    apart: usize,
    separate: bool,
    tools: HashMap<FeatureId, Rc<Tool>>,
    /// Tools that go far past the model (Through All), as they are shown:
    /// only as long as the model is.
    shown: HashMap<FeatureId, Rc<Vec<Solid>>>,
    frames: HashMap<FeatureId, Frame>,
    errors: HashMap<FeatureId, String>,
    /// Bodies produced by each Split: center and volume.
    split: HashMap<FeatureId, Vec<(DVec3, f64)>>,
    /// Parallel to `body`: the feature that last changed each one.
    info: Vec<BodyInfo>,
    /// Curves sweeps can follow.
    paths: HashMap<FeatureId, Vec<Edge>>,
    flexed: HashMap<FeatureId, flex::Reach>,
    /// Reference axes: a point and a direction.
    axes: HashMap<FeatureId, (DVec3, DVec3)>,
    /// Reference points.
    points: HashMap<FeatureId, DVec3>,
    /// Coordinate systems.
    triads: HashMap<FeatureId, Frame>,
    connects: HashMap<FeatureId, Vec<mendy_document::connect::Place>>,
    /// Structural members, for the cut list.
    members: Vec<weld::Member>,
    /// How the sheet metal bodies are made up.
    sheets: Vec<sheet::Sheet>,
    /// Where each copy of a pattern goes (see [`BuildOutput::moves`]).
    moves: HashMap<FeatureId, Vec<[DVec3; 4]>>,
}

impl State {
    /// Solid bodies, then surface bodies: what face and edge indices refer to.
    fn all(&self) -> Vec<&Solid> {
        self.body.iter().chain(&self.surf).collect()
    }

    /// The tool body of a feature, as it is shown.
    fn tool_shown(&self, id: FeatureId) -> Option<&[Solid]> {
        match self.shown.get(&id) {
            Some(s) => Some(s),
            None => self.tools.get(&id).map(|t| t.solids.as_slice()),
        }
    }

    /// A copy that shares its geometry with this one.
    fn share(&self) -> State {
        self.with_bodies(self.body.iter().map(Solid::share).collect(), self.surf.iter().map(Solid::share).collect())
    }

    /// A copy with geometry of its own, for operations that may alter theirs.
    fn deep_clone(&self) -> State {
        self.with_bodies(self.body.clone(), self.surf.clone())
    }

    fn with_bodies(&self, body: Vec<Solid>, surf: Vec<Solid>) -> State {
        State { apart: 0, separate: false, body, surf, surf_info: self.surf_info.clone(), tools: self.tools.clone(), shown: self.shown.clone(), frames: self.frames.clone(), errors: self.errors.clone(), split: self.split.clone(), info: self.info.clone(), paths: self.paths.clone(), axes: self.axes.clone(), points: self.points.clone(), triads: self.triads.clone(), connects: self.connects.clone(), members: self.members.clone(), sheets: self.sheets.clone(), flexed: self.flexed.clone(), moves: self.moves.clone() }
    }
}

/// How finely the model is shown. Edges and faces must agree, and so must the
/// edges that references were made from and are looked up in.
const SHOWN: Tessellation = Tessellation { deflection_linear: 0.0008, deflection_angular: 0.12, relative_linear: true };

/// Built steps of a part kept, for a part of `n` features.
fn feature_room(n: usize) -> usize {
    match cache_budget() {
        0 => n + 10,
        2 => 4 * n + 80,
        _ => 2 * n + 40,
    }
}

/// Whole parts kept for assemblies.
fn part_room() -> usize {
    match cache_budget() {
        0 => 200,
        2 => 800,
        _ => 400,
    }
}

/// Faces from which on a model is shown coarser than the Image Quality says:
/// so many small ones look the same, and take a lot of memory. The user can
/// have them as fine as any other, or coarser still.
const LARGE: usize = 30_000;
const COARSE: u8 = 9;
const COARSEST: u8 = 10;

thread_local! {
    /// The model that is being shown is that large.
    static IS_LARGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The quality bodies are meshed with now.
fn quality() -> u8 {
    match large_quality() {
        0 if IS_LARGE.get() => COARSE,
        2 if IS_LARGE.get() => COARSEST,
        _ => image_quality(),
    }
}

/// The display mesh's tolerances: medium takes half the time of high, with
/// about half the triangles.
fn shown_mesh() -> Tessellation {
    match quality() {
        COARSE => Tessellation { deflection_linear: 0.006, deflection_angular: 0.4, relative_linear: true },
        COARSEST => Tessellation { deflection_linear: 0.012, deflection_angular: 0.7, relative_linear: true },
        0 => Tessellation { deflection_linear: 0.003, deflection_angular: 0.25, relative_linear: true },
        2 => SHOWN,
        _ => Tessellation { deflection_linear: 0.0015, deflection_angular: 0.17, relative_linear: true },
    }
}

/// Direction from one end of an edge to the other; zero for a closed edge,
/// whose ends may differ by a rounding error.
fn edge_dir(a: DVec3, b: DVec3) -> DVec3 {
    if a.distance(b) < 1e-6 { DVec3::ZERO } else { (b - a).normalize_or_zero() }
}

fn mesh_of(solids: &[&Solid], faces: &[FaceInfo]) -> Result<RenderMesh, String> {
    mesh_within(solids, faces, None)
}

/// How far, in mm, the triangles of bodies may be off their round faces where
/// a thin body lies on another, as lettering does: else the triangles of one
/// come through the other. `None` where that cannot happen: as a part of each
/// face's size, as everything else.
fn closer(bodies: &[(&Part, f64)]) -> Vec<Option<f64>> {
    let mut out = vec![None; bodies.len()];
    let part = shown_mesh().deflection_linear;
    let size = |p: &Part| p.bbox.0.distance(p.bbox.1);
    let mut take = |i: usize, thick: f64| {
        let p = bodies[i].0;
        // (Not without end: a sheet on the hull of a ship.)
        let off = (thick / 4.0).max(size(p) * 2e-5);
        if off < part * size(p) && p.faces.iter().any(|f| !f.planar) {
            out[i] = Some(out[i].map_or(off, |x: f64| x.min(off)));
        }
    };
    for (i, (b, volume)) in bodies.iter().enumerate() {
        let area: f64 = b.faces.iter().map(|f| f.area).sum();
        let thick = 2.0 * volume / area.max(1e-12);
        if b.open || thick < 1e-4 || thick > 0.05 * size(b) {
            continue;
        }
        let (lo, hi) = (b.bbox.0 - thick, b.bbox.1 + thick);
        let mut on = false;
        for (j, (o, _)) in bodies.iter().enumerate() {
            if j != i && thick / 4.0 < part * size(o) && size(o) > size(b) && lo.cmple(o.bbox.1).all() && hi.cmpge(o.bbox.0).all() {
                take(j, thick);
                on = true;
            }
        }
        if on {
            take(i, thick);
        }
    }
    out
}

/// `off`: the most its triangles may be off, in mm, see [`closer`].
fn mesh_within(solids: &[&Solid], faces: &[FaceInfo], off: Option<f64>) -> Result<RenderMesh, String> {
    if solids.is_empty() {
        return Ok(RenderMesh::default());
    }
    // The faces keep their triangles for the next body, which shares
    // those a feature did not touch; all anew where they were made with
    // another quality.
    let how = off.map_or_else(shown_mesh, |d| Tessellation { deflection_linear: d, relative_linear: false, ..shown_mesh() });
    let mesh = Solid::mesh_shown(solids.iter().copied(), how, off.is_some()).map_err(|e| format!("{e:?}"))?;
    let by_id: HashMap<u64, usize> = faces.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
    Ok(RenderMesh {
        positions: mesh.vertices.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect(),
        normals: mesh.normals.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect(),
        indices: mesh.indices.iter().map(|&i| i as u32).collect(),
        tri_face: mesh.face_ids.iter().map(|id| by_id.get(id).copied().unwrap_or(usize::MAX)).collect(),
    })
}

/// Rebuilds documents, caching intermediate states so editing a late
/// feature only recomputes from that feature onwards.
#[derive(Default)]
pub struct Kernel {
    /// The model after each feature, by the hash of everything up to it. Kept
    /// beyond the present model, so that a rollback or a preview loses nothing.
    cache: HashMap<u64, (u64, State)>,
    clock: u64,
    /// Display data of bodies, for those that did not change.
    parts: Vec<Rc<Part>>,
    /// Sketches whose converted entities were found where they are, by the
    /// hash of everything up to them ([`Kernel::sync_converted`]).
    synced: std::collections::HashSet<u64>,
    /// The entities of sketches that lost the edge or plane they follow, as
    /// last looked for.
    lost: HashMap<FeatureId, Vec<usize>>,
    /// The surfaces of the faces of cached states, by their hash
    /// ([`Kernel::feature_of_face`]).
    sigs: std::cell::RefCell<HashMap<u64, Rc<Vec<Vec<Sig>>>>>,
    last: State,
    /// Parts of the open assembly.
    assembled: HashMap<u32, assembly::Built>,
    /// Whole parts built for assemblies, by the hash of all their features,
    /// so that each is built once however many assemblies, subassemblies and
    /// groups ask for it (the feature cache keeps only the last few parts).
    part_states: HashMap<u64, (u64, State)>,
    /// What parts built on other threads look like, until it is asked for
    /// ([`Kernel::take`]).
    ready: HashMap<u64, BuildOutput>,
    times: HashMap<FeatureId, f64>,
    /// The model is built, but not its faces, edges and mesh: nobody looks at
    /// it, as while a part is made of many commands.
    pub unseen: bool,
    /// Mass properties of `last`, once they were asked for.
    props: std::cell::RefCell<Option<Vec<extra::BodyProps>>>,
}

/// Milliseconds since the first call. The browser has no such clock for us.
fn now() -> f64 {
    if cfg!(target_arch = "wasm32") {
        return 0.0;
    }
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_secs_f64() * 1000.0
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The model being built is wanted no more (a newer value was typed): the
/// build ends as soon as it can, and nothing of the feature it was at is
/// kept. Take it back (`false`) before the next one.
pub fn stop(yes: bool) {
    STOP.store(yes, std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "own")]
    cadrum::many::stop(yes);
}

pub fn stopped() -> bool {
    STOP.load(std::sync::atomic::Ordering::Relaxed)
}

/// `f`, where a fault of our own kernel (a panic) is an error like any other
/// and does not end the program. (In the browser nothing can be caught.)
pub(crate) fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    #[cfg(all(feature = "own", not(target_arch = "wasm32")))]
    return std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(FAULT.into()));
    #[cfg(not(all(feature = "own", not(target_arch = "wasm32"))))]
    f()
}

#[cfg(all(feature = "own", not(target_arch = "wasm32")))]
pub(crate) const FAULT: &str = "The kernel failed at this (internal error). Try other values.";

/// The same for what has no error to give: `T::default()` then.
pub(crate) fn guarded_or<T: Default>(f: impl FnOnce() -> T) -> T {
    guarded(|| Ok(f())).unwrap_or_default()
}

/// How many threads the kernel may work on at once. (OCCT sees to itself.)
pub fn set_workers(_n: usize) {
    #[cfg(feature = "own")]
    cadrum::many::workers(_n);
}

fn feature_hash(prev: u64, f: &Feature) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    prev.hash(&mut h);
    // Not its name, and not where the texts of dimensions lie.
    (f.id, f.suppressed).hash(&mut h);
    let mut kind = std::borrow::Cow::Borrowed(&f.kind);
    if let FeatureKind::Sketch { .. } = &f.kind {
        if let FeatureKind::Sketch { sketch, .. } = kind.to_mut() {
            sketch.constraints.iter_mut().for_each(|c| c.label = DVec2::ZERO);
        }
    }
    serde_json::to_string(&(&*kind, &f.scope)).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// The bodies after the feature `f`: those it did not touch keep their name.
fn name_bodies(f: &Feature, state: &State, next: &mut State) {
    let moved = matches!(f.kind, FeatureKind::CopyBody { copy: false, .. }) && next.body.len() == state.body.len();
    next.info = next
        .body
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if let Some(k) = state.body.iter().position(|b| b.is_same(s)) {
                return state.info[k];
            }
            let (volume, center) = prof::span("volume of a new body", || s.volume_and_center());
            let center = d(center);
            let same = |b: &&BodyInfo| b.center.distance(center) < 1e-6 && (b.volume - volume).abs() <= 1e-9 * volume.abs().max(1.0);
            let feature = state.info.iter().find(same).map_or(f.id, |b| b.feature);
            let home = if moved { state.info[i].home } else { center };
            BodyInfo { center, home, volume, feature, surface: false }
        })
        .collect();
    next.surf_info = next
        .surf
        .iter()
        .map(|s| {
            if let Some(k) = state.surf.iter().position(|b| b.is_same(s)) {
                return state.surf_info[k];
            }
            let volume: f64 = s.iter_face().map(|f| f.area()).sum();
            let center = s.iter_face().map(|f| d(f.center()) * f.area()).sum::<DVec3>() / volume.max(1e-12);
            let same = |b: &&BodyInfo| b.center.distance(center) < 1e-6 && (b.volume - volume).abs() <= 1e-9 * volume.max(1.0);
            let feature = state.surf_info.iter().find(same).map_or(f.id, |b| b.feature);
            BodyInfo { center, home: center, volume, feature, surface: true }
        })
        .collect();
}

impl Kernel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Rebuild the first `upto` features (`None` = honour rollback).
    pub fn rebuild(&mut self, doc: &Document, upto: Option<usize>) -> BuildOutput {
        let n = upto.unwrap_or_else(|| doc.active_len()).min(doc.features.len());
        if self.unseen {
            let mut out = self.preview(doc, n);
            out.volume = out.bodies.iter().filter(|b| !b.surface).map(|b| b.volume).sum();
            return out;
        }
        let state = self.build(doc, &hashes(doc, n));
        let mut out = output_with(&state, &mut self.parts, true);
        out.times = self.times.clone();
        out.made = self.made_faces(doc, n, &state, &out);
        self.last = state;
        self.props.take();
        out
    }

    /// What [`Kernel::rebuild`] of the first `upto` features will show,
    /// worked out now (on a thread, while a preview is looked at), without
    /// changing what the kernel holds as the model.
    pub fn make_ready(&mut self, doc: &Document, upto: usize) {
        let n = upto.min(doc.features.len());
        let state = self.build(doc, &hashes(doc, n));
        let _ = output_with(&state, &mut self.parts, true);
    }

    /// Like [`Kernel::rebuild`], for the yellow preview of a feature: the
    /// model is built, but not its faces, edges and mesh, which take long on
    /// a big model and are not shown while a feature is previewed. Use
    /// [`Kernel::tool_mesh`], [`Kernel::changed`] and [`Kernel::edge_lines`]
    /// for what is shown.
    pub fn preview(&mut self, doc: &Document, upto: usize) -> BuildOutput {
        let n = upto.min(doc.features.len());
        let state = self.build(doc, &hashes(doc, n));
        let out = BuildOutput {
            frames: state.frames.clone(),
            flexed: state.flexed.clone(),
            errors: state.errors.clone(),
            solid_count: state.body.len(),
            split: state.split.clone(),
            bodies: state.info.iter().chain(&state.surf_info).copied().collect(),
            curves: state.paths.iter().map(|(id, v)| (*id, v.iter().map(polyline).collect())).collect(),
            axes: state.axes.clone(),
            moves: state.moves.clone(),
            points: state.points.clone(),
            triads: state.triads.clone(),
            connects: state.connects.clone(),
            members: state.members.clone(),
            times: self.times.clone(),
            ..Default::default()
        };
        self.last = state;
        self.props.take();
        out
    }

    /// Every edge of the last rebuilt model, as lines.
    pub fn edge_lines(&self) -> Vec<Vec<DVec3>> {
        guarded_or(|| {
            self.last.all().into_iter().flat_map(|s| s.iter_edge().map(polyline)).filter(|p| p.len() >= 2).collect()
        })
    }

    /// The edges of a feature's tool body from the last rebuild, drawn over
    /// the yellow preview so that its shape can be seen.
    pub fn tool_lines(&self, id: FeatureId) -> Vec<Vec<DVec3>> {
        guarded_or(|| {
            let Some(t) = self.last.tool_shown(id) else { return vec![] };
            t.iter().flat_map(|s| s.iter_edge().map(polyline)).filter(|p| p.len() >= 2).collect()
        })
    }

    /// For a feature that has no tool body (fillet, chamfer, shell...): the
    /// faces of the last rebuilt model that it made or changed, and the faces
    /// of the model before it (`before` features) that it took away, with
    /// their edges. Faces that only grew or shrank, staying on the same
    /// surface, do not count. None when nothing differs.
    pub fn changed(&mut self, doc: &Document, before: usize) -> Option<(RenderMesh, Vec<Vec<DVec3>>)> {
        // (Found built, but for a step that was forgotten meanwhile.)
        let was = match before.min(doc.features.len()) {
            0 => State::default(),
            n => self.build(doc, &hashes(doc, n)),
        };
        guarded_or(|| {
            let old = was.all();
            let new = self.last.all();
            // Each face by its surface only: a plane, cylinder, cone or sphere
            // needs no measuring, so a model of thousands of faces is compared
            // in a few milliseconds. Faces whose surface is the very same in
            // every number (most of them) are matched at once.
            let (old_keys, new_keys) = prof::span("changed: keys", || (keys_of(&old), keys_of(&new)));
            let (made, gone) = prof::span("changed: compare", || (unmatched((&new, &new_keys), (&old, &old_keys)), unmatched((&old, &old_keys), (&new, &new_keys))));
            if !made.iter().flatten().any(|m| *m) && !gone.iter().flatten().any(|g| *g) {
                return None;
            }
            let mut mesh = RenderMesh::default();
            let mut lines = vec![];
            // Faces made are marked usize::MAX, faces gone usize::MAX - 1.
            for (solids, keep, mark) in [(&new, &made, usize::MAX), (&old, &gone, usize::MAX - 1)] {
                let faces: Vec<&cadrum::Face> = solids.iter().zip(keep).flat_map(|(s, k)| s.iter_face().zip(k).filter(|(_, k)| **k).map(|(f, _)| f)).collect();
                if faces.is_empty() {
                    continue;
                }
                let m = prof::span("changed: mesh", || Solid::mesh_faces(faces.iter().copied(), shown_mesh())).ok()?;
                let base = mesh.positions.len() as u32;
                mesh.positions.extend(m.vertices.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]));
                mesh.normals.extend(m.normals.iter().map(|v| [v.x as f32, v.y as f32, v.z as f32]));
                mesh.indices.extend(m.indices.iter().map(|&i| i as u32 + base));
                mesh.tri_face.extend(std::iter::repeat_n(mark, m.indices.len() / 3));
                lines.extend(faces.iter().flat_map(|f| f.iter_edge().map(polyline)).filter(|p| p.len() >= 2));
            }
            Some((mesh, lines))
        })
    }

    /// The faces of `out` (built from `state`, the first `n` features) that
    /// were made by the features with appearances of their own: those on a
    /// surface that no face lay on before the feature. When two such
    /// features made the same surface, the later one has it.
    fn made_faces(&self, doc: &Document, n: usize, state: &State, out: &BuildOutput) -> HashMap<FeatureId, Vec<usize>> {
        let mut made: HashMap<FeatureId, Vec<usize>> = HashMap::new();
        for p in &doc.paints {
            if let looks::Target::Feature(id) = p.on {
                made.extend(doc.looks_with(id).into_iter().map(|id| (id, vec![])));
            }
        }
        self.faces_made(doc, n, state, out, made)
    }

    /// The faces of the last rebuilt model that a feature made, to light them
    /// in the view. Empty when the steps are no longer cached.
    pub fn faces_of_feature(&self, doc: &Document, out: &BuildOutput, id: FeatureId) -> Vec<usize> {
        let n = doc.active_len().min(doc.features.len());
        let Some(h) = hashes(doc, n).last().copied() else { return vec![] };
        let Some((_, state)) = self.cache.get(&h) else { return vec![] };
        self.faces_made(doc, n, state, out, HashMap::from([(id, vec![])])).remove(&id).unwrap_or_default()
    }

    /// The same for the features that are the keys of `made`.
    fn faces_made(&self, doc: &Document, n: usize, state: &State, out: &BuildOutput, mut made: HashMap<FeatureId, Vec<usize>>) -> HashMap<FeatureId, Vec<usize>> {
        guarded_or(move || {
            if made.is_empty() {
                return made;
            }
            let n = n.min(doc.features.len());
            let hs = hashes(doc, n);
            let now = state.all();
            let now_keys = keys_of(&now);
            let ids: Vec<Vec<u64>> = now.iter().map(|s| s.iter_face().map(|f| f.id()).collect()).collect();
            // (solid, face id) -> (place of the feature, the feature).
            let mut owner: HashMap<(usize, u64), (usize, FeatureId)> = HashMap::new();
            for id in made.keys().copied().collect::<Vec<_>>() {
                let Some(i) = doc.features[..n].iter().position(|f| f.id == id) else { continue };
                let keys_at = |k: usize| -> Option<Vec<Vec<Key>>> {
                    if k == 0 {
                        return Some(vec![]);
                    }
                    Some(keys_of(&self.cache.get(&hs[k - 1])?.1.all()))
                };
                let (Some(before), Some(after)) = (keys_at(i), keys_at(i + 1)) else { continue };
                let old: Vec<&Key> = before.iter().flatten().collect();
                let new: Vec<Key> = after.into_iter().flatten().filter(|k| !old.iter().any(|o| o.same(k))).collect();
                if new.is_empty() {
                    continue;
                }
                for (si, ks) in now_keys.iter().enumerate() {
                    for (fi, k) in ks.iter().enumerate() {
                        let Some(&face) = ids.get(si).and_then(|v| v.get(fi)) else { continue };
                        if new.iter().any(|x| x.same(k)) {
                            let e = owner.entry((si, face)).or_insert((i, id));
                            if i >= e.0 {
                                *e = (i, id);
                            }
                        }
                    }
                }
            }
            for (k, f) in out.faces.iter().enumerate() {
                if let Some((_, id)) = owner.get(&(f.solid, f.id)) {
                    made.entry(*id).or_default().push(k);
                }
            }
            made
        })
    }

    /// What [`Self::feature_of_face`] needs of every cached step, found now
    /// (on a model of thousands of faces, a few milliseconds a step).
    pub fn warm_traces(&self, doc: &Document) {
        guarded_or(|| {
            let n = doc.active_len().min(doc.features.len());
            for h in hashes(doc, n) {
                if let Some((_, state)) = self.cache.get(&h) {
                    self.state_sigs(h, &state.all());
                }
            }
        })
    }

    /// The surfaces of a cached step's faces, found once.
    fn state_sigs(&self, h: u64, solids: &[&Solid]) -> Rc<Vec<Vec<Sig>>> {
        let mut known = self.sigs.borrow_mut();
        if known.len() > 400 {
            known.clear();
        }
        known.entry(h).or_insert_with(|| Rc::new(sigs_of(solids))).clone()
    }

    /// The feature that made a face of the last rebuilt model: the last one
    /// before which no face lay on the face's surface (a face only cut
    /// shorter by a later feature stays its maker's). None when the steps are
    /// no longer cached.
    pub fn feature_of_face(&self, doc: &Document, face: &FaceInfo) -> Option<FeatureId> {
        guarded_or(|| {
            let n = doc.active_len().min(doc.features.len());
            let hs = hashes(doc, n);
            // After the first k features: is there a face on that surface?
            let has = |k: usize| -> Option<bool> {
                if k == 0 {
                    return Some(false);
                }
                let state = &self.cache.get(&hs[k - 1])?.1;
                let solids = state.all();
                // Each state's surfaces are found once: a click after the first
                // measures only the faces on the same surface.
                let sigs = self.state_sigs(hs[k - 1], &solids);
                Some(faces_on(&solids, &sigs, face).iter().any(|f| same_surface(f, face)))
            };
            let mut k = n;
            while k > 0 {
                if !has(k - 1)? {
                    return Some(doc.features[k - 1].id);
                }
                k -= 1;
            }
            None
        })
    }

    /// Build the first `upto` features into the cache only, without the
    /// display data: a long rebuild can so be done a few features at a time,
    /// and [`Kernel::rebuild`] then finds them done.
    pub fn warm(&mut self, doc: &Document, upto: usize) {
        let n = upto.min(doc.features.len());
        self.build(doc, &hashes(doc, n));
    }

    /// How long a feature took to build the last time (ms).
    pub fn time_of(&self, id: FeatureId) -> Option<f64> {
        self.times.get(&id).copied()
    }

    /// How many features of the document are in the cache already, from the
    /// first on.
    pub fn warmed(&self, doc: &Document) -> usize {
        let h = hashes(doc, doc.active_len());
        if h.last().is_some_and(|l| self.part_states.contains_key(l)) {
            return h.len();
        }
        h.iter().take_while(|x| self.cache.contains_key(*x)).count()
    }

    /// The model after as many features as there are hashes.
    fn build(&mut self, doc: &Document, hashes: &[u64]) -> State {
        let n = hashes.len();
        self.clock += 1;
        let clock = self.clock;
        for h in hashes {
            if let Some(e) = self.cache.get_mut(h) {
                e.0 = clock;
            }
        }
        // Go on from the last feature whose result is known.
        let reuse = (1..=n).rev().find(|i| self.cache.contains_key(&hashes[i - 1])).unwrap_or(0);
        let mut state = if reuse == 0 { State::default() } else { self.cache[&hashes[reuse - 1]].1.share() };
        for i in reuse..n {
            let f = &doc.features[i];
            if stopped() {
                state.errors.insert(f.id, "Stopped.".into());
                return state;
            }
            if !f.suppressed {
                // Work on a copy: a failing feature must leave the body intact.
                let mut next = if alters(&f.kind) { prof::span("copy before an altering feature", || state.deep_clone()) } else { state.share() };
                let began = now();
                let done = guarded(|| {
                    limit(f, &mut next)?;
                    #[cfg(test)]
                    assert!(f.name != "Panic", "a fault, for the test");
                    prof::span(feature_kind_name(&f.kind), || apply_feature(doc, f, &mut next))?;
                    name_bodies(f, &state, &mut next);
                    Ok(())
                });
                if stopped() {
                    state.errors.insert(f.id, "Stopped.".into());
                    return state;
                }
                match done {
                    Ok(()) => {
                        // A cut that takes nothing away is an error (as in
                        // SolidWorks), not a silent success.
                        let vol = |i: &[BodyInfo]| i.iter().map(|b| b.volume).sum::<f64>();
                        let (was, left) = (vol(&state.info), vol(&next.info));
                        if removes(&f.kind) && !state.body.is_empty() && next.body.len() == state.body.len() && (was - left).abs() <= 1e-9 * was.abs().max(1.0) {
                            state.errors.insert(f.id, "The cut takes nothing away: it does not reach the model. Try Reverse Direction.".into());
                            self.times.insert(f.id, now() - began);
                            self.cache.insert(hashes[i], (clock, state.share()));
                            continue;
                        }
                        state = next;
                        // Only while the feature is built.
                        (state.apart, state.separate) = (0, false);
                    }
                    Err(e) => {
                        state.errors.insert(f.id, e);
                    }
                }
                self.times.insert(f.id, now() - began);
            }
            self.cache.insert(hashes[i], (clock, state.share()));
        }
        // Forget what was not used for longest.
        let room = feature_room(n);
        if self.cache.len() > room {
            let mut age: Vec<(u64, u64)> = self.cache.iter().map(|(h, e)| (e.0, *h)).collect();
            age.sort_unstable();
            for (_, h) in &age[..age.len() - room] {
                self.cache.remove(h);
            }
        }
        state
    }

    /// Re-project converted ("On Edge") sketch entities onto their edges.
    /// Call before rebuilding; returns the sketches whose edges are missing,
    /// or the face they lie on.
    /// `strict_from` (after a delete, the first feature below it): there an
    /// edge is only followed along its own line or circle. One that is gone
    /// is not looked for among the others: the entity stays where it is and
    /// is marked dangling, as long as its edge is not back.
    pub fn sync_converted(&mut self, doc: &mut Document, strict_from: Option<usize>) -> Vec<(FeatureId, String)> {
        self.sync_converted_upto(doc, strict_from, None)
    }

    /// The same for the first `upto` features only (a sketch being edited:
    /// what comes after it is not built meanwhile). A sketch that was found
    /// right before, with everything above it as it is now, is not looked
    /// at again.
    pub fn sync_converted_upto(&mut self, doc: &mut Document, strict_from: Option<usize>, upto: Option<usize>) -> Vec<(FeatureId, String)> {
        let mut problems = vec![];
        self.lost.clear();
        let mut known = hashes(doc, doc.active_len());
        let n = upto.map_or(doc.active_len(), |u| u.min(doc.active_len()));
        if self.synced.len() > 4096 {
            self.synced.clear();
        }
        for i in 0..n {
            let id = doc.features[i].id;
            let FeatureKind::Sketch { sketch, .. } = &doc.features[i].kind else { continue };
            // Built where it was, but it is to be told.
            if sketch.plane_lost && sketch.last_plane.is_some() && !doc.features[i].suppressed {
                problems.push((id, LOST.to_string()));
            }
            if doc.features[i].suppressed || !sketch.live_entities().any(|(_, e)| e.converted.is_some() || e.plane.is_some()) {
                continue;
            }
            let seen = {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (known[i], strict_from.is_some_and(|from| i >= from), image_quality()).hash(&mut h);
                h.finish()
            };
            if self.synced.contains(&seen) {
                continue;
            }
            let had = problems.len();
            let state = self.build(doc, &known[..=i]);
            let out = output_with(&state, &mut self.parts, false);
            let Some(frame) = out.frames.get(&id).copied() else { continue };
            let reach = out.bbox.map_or(0.0, |(lo, hi)| (hi - lo).length());
            // Entities converted from other sketches follow those.
            let others: Vec<EdgeInfo> = mendy_document::sketch_ops::sketch_edges(doc, &out.frames, i, id, true).into_iter().map(|p| EdgeInfo { points: p.clone(), fine: p, long: 0.0, solid: usize::MAX, index: usize::MAX }).collect();
            let reach = if reach > 0.0 { reach } else { others.iter().flat_map(|e| &e.points).fold(0.0f64, |m, p| m.max(p.length() * 2.0)) };
            let sk = doc.sketch_mut(id).unwrap();
            let mut changed = false;
            let mut lost = vec![];
            for e in 0..sk.entities.len() {
                if let (Some(plane), EntityKind::Line { a, b }, false) = (sk.entities[e].plane, sk.entities[e].kind, sk.entities[e].deleted) {
                    let pf = match plane {
                        PlaneRef::Std(s) => Some(s.frame()),
                        PlaneRef::Feature(f) => out.frames.get(&f).copied(),
                        PlaneRef::Face(r) => resolve_face(&out.faces, &r).filter(|f| f.planar).map(|f| f.frame()),
                    };
                    match pf.and_then(|pf| mendy_document::sketch_ops::plane_line(&pf, &frame)) {
                        Some((p, q)) => {
                            changed |= sk.p(a).distance(p) > 1e-9 || sk.p(b).distance(q) > 1e-9;
                            sk.points[a].pos = p;
                            sk.points[b].pos = q;
                        }
                        None => {
                            lost.push(e);
                            problems.push((id, "A plane used by a relation no longer crosses the sketch.".to_string()));
                        }
                    }
                    continue;
                }
                let Some(r) = sk.entities[e].converted.filter(|_| !sk.entities[e].deleted) else { continue };
                let pool: Vec<&EdgeInfo> = if sk.entities[e].from_sketch { others.iter().collect() } else { out.edges.iter().collect() };
                // After a delete (below it), or once its edge was gone: only
                // the same line or circle, if any, never some other edge.
                let careful = strict_from.is_some_and(|from| i >= from) || sk.entities[e].dangling;
                let want = edge_dir(r.a, r.b);
                // Converted from another sketch: it follows that, else the model.
                let hit = pool
                    .into_iter()
                    .map(|x| (x, x.edge_ref()))
                    .filter(|(_, x)| !careful || same_carrier(&r, x))
                    .filter(|(_, x)| {
                        let have = edge_dir(x.a, x.b);
                        let same = if want == DVec3::ZERO || have == DVec3::ZERO { want == have } else { want.dot(have).abs() > 0.999 };
                        same && x.mid.distance(r.mid) <= reach
                    })
                    .min_by(|(_, a), (_, b)| a.mid.distance(r.mid).total_cmp(&b.mid.distance(r.mid)));
                // Whole here, in pieces where it was converted: the piece it
                // was made from is still there.
                #[cfg(feature = "own")]
                if hit.as_ref().is_none_or(|h| h.1.mid.distance(r.mid) > 1e-3) && !sk.entities[e].from_sketch && out.edges.iter().any(|x| along(&x.fine, &r)) {
                    changed |= sk.entities[e].dangling;
                    sk.entities[e].dangling = false;
                    continue;
                }
                let res = match hit {
                    Some((info, now)) if matches!(sk.entities[e].kind, EntityKind::Point { .. }) => {
                        // Keep start and end the way round they were.
                        let straight = r.a.distance(now.a) + r.b.distance(now.b);
                        let swapped = r.a.distance(now.b) + r.b.distance(now.a);
                        let now = if swapped < straight { EdgeRef { mid: now.mid, a: now.b, b: now.a } } else { now };
                        mendy_document::sketch_ops::update_reference(sk, e, &info.fine, now, &frame)
                    }
                    Some((info, now)) => mendy_document::sketch_ops::project_edge(&info.fine, &frame).and_then(|g| mendy_document::sketch_ops::update_converted(sk, e, g, now)),
                    None => Err("A converted edge no longer exists.".to_string()),
                };
                if careful {
                    let gone = hit.is_none();
                    changed |= sk.entities[e].dangling != gone;
                    sk.entities[e].dangling = gone;
                    if gone {
                        lost.push(e);
                        problems.push((id, "A converted edge no longer exists.".to_string()));
                        continue;
                    }
                }
                match res {
                    Ok(c) => changed |= c,
                    Err(m) => {
                        lost.push(e);
                        problems.push((id, m));
                    }
                }
            }
            if !lost.is_empty() {
                self.lost.insert(id, lost);
            }
            if changed {
                sk.solve();
                known = hashes(doc, doc.active_len());
            } else if problems.len() == had {
                self.synced.insert(seen);
            }
        }
        // (A lost face is the first thing to put right: that is what is told.)
        problems.sort_by_key(|p| p.1 == LOST);
        problems
    }

    /// The entities of each sketch that lost what they follow (an edge that
    /// is gone, a plane that no longer crosses it).
    pub fn lost_entities(&self) -> &HashMap<FeatureId, Vec<usize>> {
        &self.lost
    }

    /// The bodies of the last rebuild that OCCT's checker finds broken
    /// (they show torn, and what is built on them can fail).
    pub fn unsound_bodies(&self) -> Vec<usize> {
        guarded_or(|| {
            self.last.body.iter().enumerate().filter(|(_, b)| !b.is_valid()).map(|(i, _)| i).collect()
        })
    }

    /// Tessellated result of the last rebuild.
    pub fn body_mesh(&self) -> Option<RenderMesh> {
        guarded_or(|| {
            mesh_of(&self.last.all(), &faces_of(self.last.all())).ok()
        })
    }

    /// Tessellated tool body of a feature from the last rebuild (yellow preview).
    pub fn tool_mesh(&self, id: FeatureId) -> Option<RenderMesh> {
        guarded_or(|| {
            let t = self.last.tool_shown(id)?;
            let faces = faces_of(t);
            mesh_of(&t.iter().collect::<Vec<_>>(), &faces).ok()
        })
    }

    /// How many solid bodies it has.
    pub fn body_count(&self) -> usize {
        self.last.body.len()
    }

    pub fn body(&self) -> &[Solid] {
        &self.last.body
    }

    pub fn write_step<W: std::io::Write>(&self, w: &mut W) -> Result<(), String> {
        guarded(|| {
            Solid::write_step(self.last.all(), w).map_err(|e| format!("{e:?}"))
        })
    }

    pub fn export_step(&self, path: &std::path::Path) -> Result<(), String> {
        self.write_step(&mut std::fs::File::create(path).map_err(|e| e.to_string())?)
    }

    pub fn write_stl<W: std::io::Write>(&self, w: &mut W) -> Result<(), String> {
        guarded(|| {
            let mesh = Solid::mesh(self.last.all(), Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
            mesh.write_stl(w).map_err(|e| format!("{e:?}"))
        })
    }

    /// Some bodies only, by their numbers (those of surfaces after the solid ones).
    pub fn write_step_of<W: std::io::Write>(&self, bodies: &[usize], w: &mut W) -> Result<(), String> {
        guarded(|| Solid::write_step(self.some(bodies)?, w).map_err(|e| format!("{e:?}")))
    }

    pub fn write_stl_of<W: std::io::Write>(&self, bodies: &[usize], w: &mut W) -> Result<(), String> {
        guarded(|| {
            let mesh = Solid::mesh(self.some(bodies)?, Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
            mesh.write_stl(w).map_err(|e| format!("{e:?}"))
        })
    }

    fn some(&self, bodies: &[usize]) -> Result<Vec<&Solid>, String> {
        let all = self.last.all();
        let v: Vec<&Solid> = bodies.iter().filter_map(|i| all.get(*i).copied()).collect();
        if v.is_empty() { Err("There is no such body.".into()) } else { Ok(v) }
    }

    /// One body only.
    pub fn write_stl_body<W: std::io::Write>(&self, body: usize, w: &mut W) -> Result<(), String> {
        guarded(|| {
            let s = self.last.body.get(body).ok_or("no such body")?;
            let mesh = Solid::mesh([s], Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
            mesh.write_stl(w).map_err(|e| format!("{e:?}"))
        })
    }

    pub fn export_stl(&self, path: &std::path::Path) -> Result<(), String> {
        self.write_stl(&mut std::fs::File::create(path).map_err(|e| e.to_string())?)
    }

    /// The solid bodies as closed meshes, for OBJ and 3MF, named as given.
    pub fn mesh_bodies(&self, name: &dyn Fn(usize) -> String) -> Result<Vec<mendy_document::export::MeshBody>, String> {
        Ok(self.mesh_bodies_faces(name)?.into_iter().map(|b| b.0).collect())
    }

    /// The same, with the face each triangle is of: its number in the
    /// body's faces, in their order.
    pub fn mesh_bodies_faces(&self, name: &dyn Fn(usize) -> String) -> Result<Vec<(mendy_document::export::MeshBody, Vec<u32>)>, String> {
        self.mesh_some(None, name)
    }

    /// The same of some bodies only, in the order of the model.
    pub fn mesh_bodies_of(&self, bodies: &[usize], name: &dyn Fn(usize) -> String) -> Result<Vec<mendy_document::export::MeshBody>, String> {
        Ok(self.mesh_some(Some(bodies), name)?.into_iter().map(|b| b.0).collect())
    }

    /// Triangles of some bodies, within `off` mm of the true shape, each
    /// with the `FaceInfo::id` of its face.
    pub fn mesh_fine(&self, bodies: &[usize], off: f64) -> Result<Vec<([DVec3; 3], u64)>, String> {
        guarded(|| {
            let mut out = vec![];
            for (_, s) in self.last.body.iter().enumerate().filter(|(i, _)| bodies.contains(i)) {
                let mesh = Solid::mesh([s], Tessellation { deflection_linear: off, deflection_angular: 0.2, relative_linear: false }).map_err(|e| format!("{e:?}"))?;
                out.extend(mesh.indices.chunks_exact(3).enumerate().map(|(k, t)| ([t[0], t[1], t[2]].map(|i| d(mesh.vertices[i])), mesh.face_ids.get(k).copied().unwrap_or(0))));
            }
            Ok(out)
        })
    }

    fn mesh_some(&self, only: Option<&[usize]>, name: &dyn Fn(usize) -> String) -> Result<Vec<(mendy_document::export::MeshBody, Vec<u32>)>, String> {
        guarded(|| {
            let mut out = vec![];
            for (i, s) in self.last.body.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o.contains(i))) {
                let mesh = Solid::mesh([s], Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
                let pts: Vec<DVec3> = mesh.vertices.iter().map(|p| d(*p)).collect();
                let tris: Vec<[usize; 3]> = mesh.indices.chunks(3).filter(|c| c.len() == 3).map(|c| [c[0], c[1], c[2]]).collect();
                let number: HashMap<u64, u32> = s.iter_face().enumerate().map(|(k, f)| (f.id(), k as u32)).collect();
                let (body, kept) = mendy_document::export::MeshBody::welded_kept(&name(i), &pts, &tris);
                let faces = kept.iter().map(|&t| mesh.face_ids.get(t).and_then(|id| number.get(id)).copied().unwrap_or(u32::MAX)).collect();
                out.push((body, faces));
            }
            if out.is_empty() {
                return Err("There is no solid body to write.".into());
            }
            Ok(out)
        })
    }
}

/// Do two faces lie on the same surface? Then one is the other, made
/// larger or smaller by a feature.
fn same_surface(a: &FaceInfo, b: &FaceInfo) -> bool {
    const TOL: f64 = 1e-6;
    let parallel = |u: DVec3, v: DVec3| u.normalize_or_zero().cross(v.normalize_or_zero()).length() < 1e-7;
    match (a.planar, b.planar) {
        (true, true) => a.normal.dot(b.normal) > 1.0 - 1e-9 && (b.center - a.center).dot(a.normal).abs() < TOL,
        (false, false) => match (a.axis, b.axis, a.ball, b.ball) {
            (Some((o1, d1)), Some((o2, d2)), _, _) => {
                let r = |x: Option<f64>| x.unwrap_or(0.0);
                parallel(d1, d2) && (o2 - o1).cross(d1.normalize_or_zero()).length() < TOL && (r(a.radius) - r(b.radius)).abs() < TOL
            }
            (None, None, Some(c1), Some(c2)) => c1.distance(c2) < TOL && (a.radius.unwrap_or(0.0) - b.radius.unwrap_or(0.0)).abs() < TOL,
            (None, None, None, None) => a.center.distance(b.center) < TOL && (a.area - b.area).abs() <= 1e-6 * a.area.max(1.0),
            _ => false,
        },
        _ => false,
    }
}

fn faces_of<'a>(solids: impl IntoIterator<Item = &'a Solid>) -> Vec<FaceInfo> {
    faces_where(solids, |_, _, _| true)
}

/// The faces [`resolve_face`] could take for `r`, and no others: on a body
/// of thousands of faces (an imported mesh) measuring them all is slow.
fn faces_like<'a>(solids: impl IntoIterator<Item = &'a Solid>, r: &FaceRef) -> Vec<FaceInfo> {
    let planar = r.normal.length_squared() > 0.5;
    faces_where(solids, |_, _, f| match f.surface() {
        Some(s) if matches!(s.kind, SurfaceKind::Plane) => planar && d(s.axis_z).normalize_or_zero().dot(r.normal).abs() > 0.999,
        _ => !planar,
    })
}

/// What surface a face lies on, as far as finding faces on one surface
/// needs: a plane (its normal and its distance from the origin), or not.
#[derive(Clone, Copy)]
enum Sig {
    Plane(DVec3, f64),
    Other,
}

/// A face's surface as [`same_surface`] compares it: a plane (a normal
/// either way and its distance from the origin), the axis and radius of a
/// cylinder or cone, a sphere, or else where the face's centre is and how
/// big it is.
#[derive(Clone, Copy)]
enum Key {
    Plane(DVec3, f64),
    Axis(DVec3, DVec3, f64),
    Ball(DVec3, f64),
    Free(DVec3, f64),
}

impl Key {
    /// Every number, for faces the very same.
    fn bits(&self) -> [u64; 7] {
        let (t, a, b, c) = match *self {
            Key::Plane(n, o) => (0, n, DVec3::ZERO, o),
            Key::Axis(o, d, r) => (1, o, d, r),
            Key::Ball(c, r) => (2, c, DVec3::ZERO, r),
            Key::Free(c, a) => (3, c, DVec3::ZERO, a),
        };
        [t, a.x.to_bits(), a.y.to_bits(), a.z.to_bits(), b.x.to_bits() ^ b.y.to_bits().rotate_left(21) ^ b.z.to_bits().rotate_left(42), c.to_bits(), 0]
    }

    fn same(&self, other: &Key) -> bool {
        const TOL: f64 = 1e-6;
        let parallel = |u: DVec3, v: DVec3| u.normalize_or_zero().cross(v.normalize_or_zero()).length() < 1e-7;
        match (*self, *other) {
            (Key::Plane(n1, o1), Key::Plane(n2, o2)) => {
                let c = n1.dot(n2);
                (c > 1.0 - 1e-9 && (o1 - o2).abs() < TOL) || (c < -(1.0 - 1e-9) && (o1 + o2).abs() < TOL)
            }
            (Key::Axis(o1, d1, r1), Key::Axis(o2, d2, r2)) => parallel(d1, d2) && (o2 - o1).cross(d1.normalize_or_zero()).length() < TOL && (r1 - r2).abs() < TOL,
            (Key::Ball(c1, r1), Key::Ball(c2, r2)) => c1.distance(c2) < TOL && (r1 - r2).abs() < TOL,
            (Key::Free(c1, a1), Key::Free(c2, a2)) => c1.distance(c2) < TOL && (a1 - a2).abs() <= 1e-6 * a1.max(1.0),
            _ => false,
        }
    }
}

/// The [`Key`] of every face of every body, in their order: only faces on
/// other surfaces are measured.
fn keys_of(solids: &[&Solid]) -> Vec<Vec<Key>> {
    solids
        .iter()
        .map(|s| {
            let surfs: Vec<Option<cadrum::Surface>> = s.iter_face().map(|f| f.surface()).collect();
            let analytic = |x: &Option<cadrum::Surface>| matches!(x.map(|s| s.kind), Some(SurfaceKind::Plane | SurfaceKind::Cylinder { .. } | SurfaceKind::Cone { .. } | SurfaceKind::Sphere { .. }));
            let at = std::cell::Cell::new(0);
            let props = s.face_properties_where(|_| {
                let i = at.get();
                at.set(i + 1);
                !surfs.get(i).is_some_and(analytic)
            });
            surfs
                .iter()
                .zip(props)
                .map(|(x, p)| match x.map(|x| (x.kind, d(x.origin), d(x.axis_z))) {
                    Some((SurfaceKind::Plane, o, z)) => {
                        let n = z.normalize_or_zero();
                        Key::Plane(n, n.dot(o))
                    }
                    Some((SurfaceKind::Cylinder { radius } | SurfaceKind::Cone { radius, .. }, o, z)) => Key::Axis(o, z, radius),
                    Some((SurfaceKind::Sphere { radius }, o, _)) => Key::Ball(o, radius),
                    _ => {
                        let (a, c) = p.unwrap_or_default();
                        Key::Free(d(c), a)
                    }
                })
                .collect()
        })
        .collect()
}

/// Which faces of `mine` have no face of `theirs` they could be. One on the
/// same surface is the same face, maybe grown or shrunk. But where the other
/// model has more or fewer faces on a surface than this one, as when one of
/// several brackets in line loses its chamfer, only one in the same place is.
fn unmatched(mine: (&[&Solid], &[Vec<Key>]), theirs: (&[&Solid], &[Vec<Key>])) -> Vec<Vec<bool>> {
    use std::collections::HashMap;
    let count = |keys: &[Vec<Key>]| {
        let mut n: HashMap<[u64; 7], usize> = HashMap::new();
        keys.iter().flatten().for_each(|k| *n.entry(k.bits()).or_default() += 1);
        n
    };
    let (here, there) = (count(mine.1), count(theirs.1));
    let others: Vec<(&Key, usize, usize)> = theirs.1.iter().enumerate().flat_map(|(s, v)| v.iter().enumerate().map(move |(f, k)| (k, s, f))).collect();
    // Where a face is, measured only when asked for.
    type Reach = Option<(DVec3, DVec3)>;
    let reach = |s: &Solid, f: usize| -> Reach {
        let mut it = s.iter_face().nth(f)?.iter_edge().flat_map(polyline).peekable();
        it.peek()?;
        Some(it.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p))))
    };
    let mut known: HashMap<(usize, usize), Reach> = HashMap::new();
    mine.1
        .iter()
        .enumerate()
        .map(|(s, v)| {
            v.iter()
                .enumerate()
                .map(|(f, k)| {
                    let bits = k.bits();
                    if there.get(&bits).is_some_and(|n| *n == here[&bits]) {
                        return false;
                    }
                    let on: Vec<(usize, usize)> = others.iter().filter(|o| o.0.bits() == bits || o.0.same(k)).map(|o| (o.1, o.2)).collect();
                    if on.is_empty() {
                        return true;
                    }
                    if on.len() == mine.1.iter().flatten().filter(|o| o.same(k)).count() {
                        return false;
                    }
                    let Some((lo, hi)) = reach(mine.0[s], f) else { return false };
                    !on.into_iter().any(|(os, of)| {
                        let r = *known.entry((os, of)).or_insert_with(|| reach(theirs.0[os], of));
                        r.is_none_or(|(a, b)| (a - 1e-6).cmple(hi).all() && (b + 1e-6).cmpge(lo).all())
                    })
                })
                .collect()
        })
        .collect()
}

/// The surfaces of every face of every body, in their order.
fn sigs_of(solids: &[&Solid]) -> Vec<Vec<Sig>> {
    solids
        .iter()
        .map(|s| {
            s.iter_face()
                .map(|f| match f.surface() {
                    Some(x) if matches!(x.kind, SurfaceKind::Plane) => {
                        let n = d(x.axis_z).normalize_or_zero();
                        Sig::Plane(n, n.dot(d(x.origin)))
                    }
                    _ => Sig::Other,
                })
                .collect()
        })
        .collect()
}

/// The faces [`same_surface`] could find on the surface of `face`, and no
/// others (a plane: those on the same plane). `sigs` from [`sigs_of`].
fn faces_on(solids: &[&Solid], sigs: &[Vec<Sig>], face: &FaceInfo) -> Vec<FaceInfo> {
    faces_where(solids.iter().copied(), |si, fi, _| match sigs.get(si).and_then(|v| v.get(fi)) {
        Some(Sig::Plane(n, off)) => face.planar && n.dot(face.normal).abs() > 0.999 && (off - n.dot(face.center)).abs() < 1e-4,
        Some(Sig::Other) => !face.planar,
        None => true,
    })
}

/// The faces `keep` takes, with their solid's place among `solids`.
fn faces_where<'a>(solids: impl IntoIterator<Item = &'a Solid>, keep: impl Fn(usize, usize, &cadrum::Face) -> bool) -> Vec<FaceInfo> {
    let mut faces = vec![];
    for (si, s) in solids.into_iter().enumerate() {
        let at = std::cell::Cell::new(0);
        let props = s.face_properties_where(|f| {
            let fi = at.get();
            at.set(fi + 1);
            keep(si, fi, f)
        });
        for (f, props) in s.iter_face().zip(props) {
            let Some((area, c)) = props else { continue };
            let c = d(c);
            let (p, n) = f.project(k(c));
            let surf = f.surface();
            let planar = matches!(surf.map(|s| s.kind), Some(SurfaceKind::Plane));
            let axis = surf.and_then(|s| match s.kind {
                SurfaceKind::Cylinder { .. } | SurfaceKind::Cone { .. } => Some((d(s.origin), d(s.axis_z))),
                _ => None,
            });
            let radius = surf.and_then(|s| match s.kind {
                SurfaceKind::Cylinder { radius } | SurfaceKind::Sphere { radius } | SurfaceKind::Cone { radius, .. } => Some(radius),
                _ => None,
            });
            let ball = surf.and_then(|s| if let SurfaceKind::Sphere { .. } = s.kind { Some(d(s.origin)) } else { None });
            // (No way there: a face the program could not make sense of.)
            let center = if planar && d(n) != DVec3::ZERO { d(p) } else { c };
            let cone = matches!(surf.map(|s| s.kind), Some(SurfaceKind::Cone { .. }));
            #[cfg(not(feature = "own"))]
            let (also, ring) = (vec![], None);
            #[cfg(feature = "own")]
            let (also, ring) = if planar && center.distance(c) > 1e-7 { (f.rim_nearest(k(c)).into_iter().map(d).collect(), f.ring_about(k(c)).map(|(o, r)| (d(o), r))) } else { (vec![], None) };
            faces.push(FaceInfo { id: f.id(), center, also, ring, area, radius, edges: vec![], normal: d(n).normalize_or_zero(), planar, axis, cone, ball, color: color_of(s, f), solid: si });
        }
    }
    faces
}

/// The color of a face, or that of its body, as imported.
pub(crate) fn color_of(s: &Solid, f: &cadrum::Face) -> Option<[f32; 3]> {
    let all = s.colormap();
    if all.is_empty() {
        return None;
    }
    let c = all.get(&f.id()).or_else(|| all.get(&s.id()))?;
    Some([c.r, c.g, c.b]).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x)))
}

fn polyline(e: &Edge) -> Vec<DVec3> {
    e.approximation_segments(Tessellation { deflection_linear: 0.001, deflection_angular: 0.1, relative_linear: true }).into_iter().map(d).collect()
}

/// What is shown of one body. Its faces and edges are counted from zero.
struct Part {
    /// Different for every part made.
    serial: u64,
    solid: Solid,
    open: bool,
    /// The Image Quality it was meshed with.
    quality: u8,
    /// See [`closer`].
    off: Option<f64>,
    faces: Vec<FaceInfo>,
    edges: Vec<EdgeInfo>,
    mesh: OnceCell<RenderMesh>,
    bbox: (DVec3, DVec3),
}

impl Part {
    fn new(s: &Solid, open: bool) -> Part {
        let mut faces = prof::span("part: faces", || faces_of([s]));
        // Seam edges (e.g. the line closing a cylinder) touch only one face;
        // SolidWorks does not draw them.
        let mut adjacency: HashMap<u64, usize> = HashMap::new();
        for f in s.iter_face() {
            for e in f.iter_edge() {
                // The rim of a surface also has only one face, but shows.
                *adjacency.entry(e.id()).or_default() += if open && !f.is_seam(e) { 2 } else { 1 };
            }
        }
        let mut index: HashMap<u64, usize> = HashMap::new();
        let mut edges = vec![];
        for (ei, e) in s.iter_edge().enumerate() {
            if adjacency.get(&e.id()).copied().unwrap_or(2) < 2 {
                continue;
            }
            let pts: Vec<DVec3> = prof::span("part: edge points", || e.approximation_segments(SHOWN).into_iter().map(d).collect());
            if pts.len() >= 2 {
                let fine = if IS_LARGE.get() { pts.clone() } else { prof::span("part: fine edge points", || e.approximation_segments(Tessellation { deflection_linear: 0.0005, deflection_angular: 0.03, relative_linear: true }).into_iter().map(d).collect()) };
                index.insert(e.id(), edges.len());
                edges.push(EdgeInfo { points: pts, fine, long: prof::span("part: edge lengths", || e.length()).max(0.0), solid: 0, index: ei });
            }
        }
        for (info, f) in faces.iter_mut().zip(s.iter_face()) {
            info.edges = f.iter_edge().filter_map(|e| index.get(&e.id()).copied()).collect();
        }
        let [lo, hi] = prof::span("part: box", || s.tight_box());
        Part { serial: Part::next(), solid: s.share(), open, quality: quality(), off: None, faces, edges, mesh: OnceCell::new(), bbox: (d(lo), d(hi)) }
    }

    fn mesh(&self) -> &RenderMesh {
        self.mesh.get_or_init(|| prof::span("mesh of a body", || mesh_within(&[&self.solid], &self.faces, self.off).unwrap_or_default()))
    }

    /// The same body, to be meshed anew.
    fn within(&self, off: f64) -> Part {
        Part { serial: Part::next(), solid: self.solid.share(), open: self.open, quality: self.quality, off: Some(off), faces: self.faces.clone(), edges: self.edges.clone(), mesh: OnceCell::new(), bbox: self.bbox }
    }

    fn next() -> u64 {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }
}

fn output(state: &State) -> BuildOutput {
    output_with(state, &mut vec![], true)
}

/// Without the mesh it is quick. `known` holds bodies shown before.
/// A body that cannot be shown: an error at the feature that made it.
fn fault(out: &mut BuildOutput, state: &State, body: usize, e: String) {
    if let Some(b) = state.info.iter().chain(&state.surf_info).nth(body) {
        out.errors.entry(b.feature).or_insert(e);
    }
}

fn output_with(state: &State, known: &mut Vec<Rc<Part>>, mesh: bool) -> BuildOutput {
    let mut out = BuildOutput { frames: state.frames.clone(), flexed: state.flexed.clone(), errors: state.errors.clone(), solid_count: state.body.len(), split: state.split.clone(), bodies: state.info.iter().chain(&state.surf_info).copied().collect(), curves: state.paths.iter().map(|(id, v)| (*id, v.iter().map(polyline).collect())).collect(), axes: state.axes.clone(), moves: state.moves.clone(), points: state.points.clone(), triads: state.triads.clone(), connects: state.connects.clone(), members: state.members.clone(), ..Default::default() };
    let mut key = std::collections::hash_map::DefaultHasher::new();
    (mesh, state.body.len()).hash(&mut key);
    for b in state.info.iter().chain(&state.surf_info) {
        (b.feature, b.surface).hash(&mut key);
    }
    IS_LARGE.set(state.all().iter().map(|s| s.iter_face().count()).sum::<usize>() > LARGE);
    let mut parts: Vec<(usize, Rc<Part>)> = vec![];
    for (si, s) in state.all().into_iter().enumerate() {
        let open = si >= state.body.len();
        let part = match known.iter().position(|p| p.open == open && p.quality == quality() && p.solid.is_same(s)) {
            // The one used last comes last.
            Some(k) => known.remove(k),
            None if parts.iter().any(|(_, p)| p.open == open && p.solid.is_same(s)) => parts.iter().find(|(_, p)| p.open == open && p.solid.is_same(s)).map(|x| x.1.clone()).unwrap_or_else(|| Rc::new(Part::new(s, open))),
            None => match guarded(|| Ok(Rc::new(prof::span("faces and edges of a body", || Part::new(s, open))))) {
                Ok(p) => p,
                Err(e) => {
                    fault(&mut out, state, si, e);
                    continue;
                }
            },
        };
        parts.push((si, part));
    }
    if mesh {
        let of: Vec<(&Part, f64)> = parts.iter().map(|(si, p)| (&**p, state.info.get(*si).map_or(0.0, |b| b.volume))).collect();
        let off = closer(&of);
        for ((_, p), off) in parts.iter_mut().zip(off) {
            // (One that is finer already is good enough.)
            if let Some(d) = off.filter(|d| p.off.is_none_or(|x| x > d * 1.001)) {
                *p = Rc::new(p.within(d));
            }
        }
    }
    let all = state.all();
    for (si, part) in parts {
        let (s, open) = (all[si], si >= state.body.len());
        // (Made here for the first time.)
        if let Err(e) = guarded(|| Ok(mesh.then(|| part.mesh()).is_some())) {
            fault(&mut out, state, si, e);
            continue;
        }
        known.push(part.clone());
        part.serial.hash(&mut key);
        let (f0, e0, v0) = (out.faces.len(), out.edges.len(), out.mesh.positions.len() as u32);
        out.faces.extend(part.faces.iter().map(|f| FaceInfo { solid: si, edges: f.edges.iter().map(|e| e + e0).collect(), ..f.clone() }));
        out.edges.extend(part.edges.iter().map(|e| EdgeInfo { solid: si, ..e.clone() }));
        if mesh {
            let m = part.mesh();
            out.mesh.positions.extend_from_slice(&m.positions);
            out.mesh.normals.extend_from_slice(&m.normals);
            out.mesh.indices.extend(m.indices.iter().map(|i| i + v0));
            out.mesh.tri_face.extend(m.tri_face.iter().map(|f| if *f == usize::MAX { *f } else { f + f0 }));
        }
        let (lo, hi) = part.bbox;
        out.bbox = Some(match out.bbox {
            None => (lo, hi),
            Some((a, b)) => (a.min(lo), b.max(hi)),
        });
        if !open {
            // Worked out already, except for bodies cut just to be looked at.
            out.volume += state.info.get(si).map_or_else(|| s.volume(), |b| b.volume);
        }
    }
    out.shape_key = key.finish() | 1;
    // Twice as many as one picture needs: a preview alternates between two.
    let room = 2 * state.all().len() + 16;
    if known.len() > room {
        known.drain(..known.len() - room);
    }
    out
}

/// May building this alter the geometry it starts from? Booleans do not.
fn alters(kind: &FeatureKind) -> bool {
    match kind {
        FeatureKind::Fillet { .. } | FeatureKind::Chamfer { .. } | FeatureKind::Shell { .. } => true,
        FeatureKind::Extra(e) => !(e.is_plane() || e.is_curve() || e.is_reference() || e.kind() == mendy_document::extra::ExtraKind::Axis),
        _ => false,
    }
}

/// For every feature, a hash of it and all before it.
/// Features that only take material away.
fn removes(k: &FeatureKind) -> bool {
    matches!(k, FeatureKind::Extrude { cut: true, .. } | FeatureKind::Revolve { cut: true, .. } | FeatureKind::Sweep { cut: true, .. } | FeatureKind::Loft { cut: true, .. })
}

fn hashes(doc: &Document, n: usize) -> Vec<u64> {
    let mut h = 0u64;
    doc.features[..n]
        .iter()
        .map(|f| {
            h = feature_hash(h, f);
            h
        })
        .collect()
}

// ---------------------------------------------------------------------
// Reference resolution
// ---------------------------------------------------------------------

/// Is `x` the same edge as `r`, maybe longer or shorter (a fillet or chamfer
/// that went away): on the same line, or on the same circle. Other curves
/// must be where they were.
fn same_carrier(r: &EdgeRef, x: &EdgeRef) -> bool {
    const TOL: f64 = 1e-5;
    let straight = |e: &EdgeRef| e.a.distance(e.b) > TOL && e.mid.distance((e.a + e.b) / 2.0) < TOL;
    if straight(r) {
        let d = (r.b - r.a).normalize();
        let off = |p: DVec3| (p - r.a - d * d.dot(p - r.a)).length();
        let (lo, hi) = (0.0, r.a.distance(r.b));
        let (s, t) = (d.dot(x.a - r.a), d.dot(x.b - r.a));
        return straight(x) && off(x.a) < TOL && off(x.b) < TOL && s.max(t) > lo - TOL && s.min(t) < hi + TOL;
    }
    // A circle through three points (a full one: a and mid are opposite).
    let circle = |e: &EdgeRef| -> Option<(DVec3, f64)> {
        if e.a.distance(e.b) < TOL {
            let c = (e.a + e.mid) / 2.0;
            return Some((c, e.a.distance(c)));
        }
        let (u, v) = (e.mid - e.a, e.b - e.a);
        let n = u.cross(v);
        if n.length_squared() < 1e-18 {
            return None;
        }
        let c = e.a + (n.cross(u) * v.length_squared() + v.cross(n) * u.length_squared()) / (2.0 * n.length_squared());
        Some((c, e.a.distance(c)))
    };
    match (circle(r), circle(x)) {
        (Some((c, rad)), Some((c2, rad2))) if !straight(x) => c.distance(c2) < 1e-4 && (rad - rad2).abs() < 1e-4,
        _ => x.mid.distance(r.mid) < 1e-3 && (x.a.distance(r.a) + x.b.distance(r.b)).min(x.a.distance(r.b) + x.b.distance(r.a)) < 1e-3,
    }
}

/// How far a face is from what a reference remembers.
pub fn face_gap(f: &FaceInfo, r: &FaceRef) -> f64 {
    let radius = if r.radius > 0.0 { (f.radius.unwrap_or(0.0) - r.radius).abs() } else { 0.0 };
    // (The point of the circle about the middle that is nearest to it.)
    let ring = f.ring.map(|(c, size)| { let v = r.point - c; let v = v - f.normal * v.dot(f.normal); (c + v.normalize_or(f.normal.any_orthonormal_vector()) * size).distance(r.point) });
    f.also.iter().map(|p| p.distance(r.point)).chain(ring).fold(f.center.distance(r.point), f64::min) + radius
}

fn resolve_face<'a>(faces: &'a [FaceInfo], r: &FaceRef) -> Option<&'a FaceInfo> {
    let planar = r.normal.length_squared() > 0.5;
    faces
        .iter()
        .filter(|f| if planar { f.planar && f.normal.dot(r.normal) > 0.999 } else { !f.planar })
        .min_by(|a, b| face_gap(a, r).total_cmp(&face_gap(b, r)))
}

fn plane_frame(doc: &Document, state: &State, p: &PlaneRef) -> Result<Frame, String> {
    match p {
        PlaneRef::Std(s) => Ok(s.frame()),
        PlaneRef::Feature(id) => state.frames.get(id).or_else(|| state.triads.get(id)).copied().ok_or_else(|| "reference plane is missing".to_string()),
        PlaneRef::Face(r) => {
            let faces = faces_like(state.all(), r);
            let f = resolve_face(&faces, r).ok_or("sketch face could not be found")?;
            if !f.planar {
                return Err("sketch face is not planar".into());
            }
            let _ = doc;
            Ok(f.frame())
        }
    }
}

/// Body edges matching the refs (and all edges of the referenced faces),
/// grouped by solid index.
fn resolve_edges(state: &State, edges: &[EdgeRef], faces: &[FaceRef]) -> Result<HashMap<usize, Vec<usize>>, String> {
    prof::span("find the picked edges", || resolve_edges_now(state, edges, faces))
}

/// Does the line of `p` run through the ends and the middle of `r`, as near
/// as it is drawn, and on past them?
#[cfg(feature = "own")]
fn along(p: &[DVec3], r: &EdgeRef) -> bool {
    let off = |q: DVec3| {
        p.windows(2)
            .map(|w| {
                let d = w[1] - w[0];
                q.distance(w[0] + d * ((q - w[0]).dot(d) / d.length_squared().max(1e-30)).clamp(0.0, 1.0))
            })
            .fold(f64::INFINITY, f64::min)
    };
    let size = r.a.distance(r.mid).max(r.b.distance(r.mid));
    // A straight edge is never cut open: it grew, and is followed.
    let (a, b) = (p[0], p[p.len() - 1]);
    let round = r.mid.distance((r.a + r.b) / 2.0) > 1e-6 * size;
    let shares = a.distance(b) < 1e-6 || [r.a, r.b].into_iter().any(|q| q.distance(a).min(q.distance(b)) < 1e-4);
    round && shares && [r.a, r.mid, r.b].into_iter().all(|q| off(q) < 2e-3 * size.max(0.1))
}

/// An edge with a place of its own (its solid, its number, its points).
#[cfg(feature = "own")]
type Placed = (usize, usize, Vec<DVec3>);

/// Our own kernel does not cut round faces open, so an edge may be whole here
/// that was in two pieces where the reference was made, and a whole circle
/// may start elsewhere. Unless the very edge is there (`best`): the shortest
/// one that the referenced one runs along.
#[cfg(feature = "own")]
fn carrying<'a>(state: &State, all: &'a [Placed], r: &EdgeRef, best: Option<&'a Placed>, reach: f64) -> Option<&'a Placed> {
    let gap = |x: &Placed| {
        let (s, e) = (x.2[0], x.2[x.2.len() - 1]);
        polyline_mid(&x.2).distance(r.mid) + (s.distance(r.a) + e.distance(r.b)).min(s.distance(r.b) + e.distance(r.a)) * 0.5
    };
    if best.is_some_and(|b| gap(b) < 1e-3) {
        return best;
    }
    let solids = state.all();
    let edges: Vec<Vec<&Edge>> = solids.iter().map(|s| s.iter_edge().collect()).collect();
    let length = |p: &[DVec3]| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let closed = r.a.distance(r.b) < 1e-6;
    // The middle is one of the edge as drawn, so it may lie a little inside
    // a large circle.
    let drawn = (3e-3 * r.a.distance(r.mid).max(r.b.distance(r.mid))).max(0.01);
    // (Where two round faces cross, a curve is only nearly known.)
    let near = (1e-4 * r.a.distance(r.mid).max(r.b.distance(r.mid))).max(1e-4);
    let on = |x: &&Placed| {
        let e = edges[x.0][x.1];
        let off = |p: DVec3| d(e.project(k(p)).0).distance(p);
        // (All the way round, about as long as a circle: it is none where two
        // round faces cross.)
        let round = !closed || (x.2[0].distance(x.2[x.2.len() - 1]) < 1e-6 && (length(&x.2) - std::f64::consts::PI * r.a.distance(r.mid)).abs() < 0.1 * length(&x.2));
        round && off(r.a) < near && off(r.b) < near && off(r.mid) < drawn
    };
    // (Lofts and other free forms differ by some hundredths between kernels:
    // the one that is by far the nearest to all of it, before any that only
    // goes the same way.)
    let loose = || {
        let size = r.a.distance(r.mid).max(r.b.distance(r.mid));
        let mut by: Vec<(f64, &Placed)> = all.iter().map(|x| {
            let e = edges[x.0][x.1];
            ([r.a, r.mid, r.b].into_iter().map(|p| d(e.project(k(p)).0).distance(p)).fold(0.0, f64::max), x)
        }).collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        // (A short piece of a long edge: the difference has nothing to do with
        // how short it is. Then no other may be anywhere near.)
        let clear = |x: &(f64, &Placed), times: f64| by.get(1).is_none_or(|y| y.0 > times * x.0);
        by.first().filter(|x| (x.0 < 0.08 * size && clear(x, 4.0) || x.0 < 1e-3 * reach && clear(x, 10.0)) && best.is_none_or(|b| gap(b) > x.0)).map(|x| x.1)
    };
    all.iter().filter(on).min_by(|a, b| length(&a.2).total_cmp(&length(&b.2))).or_else(loose).or(best)
}

fn resolve_edges_now(state: &State, edges: &[EdgeRef], faces: &[FaceRef]) -> Result<HashMap<usize, Vec<usize>>, String> {
    // How far a referenced edge may move between rebuilds before we call it missing.
    let reach = state.all().into_iter().map(|s| { let [lo, hi] = s.bounding_box(); d(hi - lo).length() }).fold(0.0, f64::max);
    let mut all: Vec<(usize, usize, Vec<DVec3>)> = vec![];
    for (si, s) in state.all().into_iter().enumerate() {
        for (ei, e) in s.iter_edge().enumerate() {
            all.push((si, ei, e.approximation_segments(SHOWN).into_iter().map(d).collect()));
        }
    }
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    for r in edges {
        let want = edge_dir(r.a, r.b);
        let same_kind = |p: &[DVec3]| {
            let have = edge_dir(p[0], p[p.len() - 1]);
            if want == DVec3::ZERO || have == DVec3::ZERO { want == have } else { want.dot(have).abs() > 0.999 }
        };
        let best = all.iter().filter(|(_, _, p)| p.len() >= 2 && same_kind(p) && polyline_mid(p).distance(r.mid) <= reach).min_by(|a, b| {
            let score = |p: &Vec<DVec3>| {
                let (s, e) = (p[0], *p.last().unwrap());
                polyline_mid(p).distance(r.mid) + (s.distance(r.a) + e.distance(r.b)).min(s.distance(r.b) + e.distance(r.a)) * 0.5
            };
            score(&a.2).total_cmp(&score(&b.2))
        });
        #[cfg(feature = "own")]
        let best = carrying(state, &all, r, best, reach);
        if let Some((si, ei, _)) = best {
            let v = out.entry(*si).or_default();
            if !v.contains(ei) {
                v.push(*ei);
            }
        } else {
            return Err("A referenced edge no longer exists. Edit the feature and reselect it.".into());
        }
    }
    if !faces.is_empty() {
        let finfo = faces_of(state.all());
        for r in faces {
            let f = resolve_face(&finfo, r).ok_or("A referenced face no longer exists. Edit the feature and reselect it.")?;
            let solid = state.all()[f.solid];
            let Some(face) = solid.iter_face().find(|x| x.id() == f.id) else { continue };
            let face_edge_ids: Vec<u64> = face.iter_edge().map(|e| e.id()).collect();
            for (ei, e) in solid.iter_edge().enumerate() {
                if face_edge_ids.contains(&e.id()) {
                    let v = out.entry(f.solid).or_default();
                    if !v.contains(&ei) {
                        v.push(ei);
                    }
                }
            }
        }
    }
    Ok(out)
}

fn circle_from_polyline(p: &[DVec3]) -> Option<(DVec3, DVec3)> {
    if p.len() < 3 {
        return None;
    }
    let (a, b, c) = (p[0], p[p.len() / 3], p[2 * p.len() / 3]);
    let ab = b - a;
    let ac = c - a;
    let n = ab.cross(ac);
    if n.length_squared() < 1e-12 {
        return None;
    }
    let center = a + (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) / (2.0 * n.length_squared());
    // (Three points always have a circle through them: the others tell. The
    // edge between two round faces that cross is none.)
    let (n, r) = (n.normalize(), a.distance(center));
    let off = |q: &DVec3| (q.distance(center) - r).abs().max((*q - center).dot(n).abs());
    p.iter().all(|q| off(q) < 3e-3 * r).then_some((center, n))
}

/// Ends of a sketch line, in space.
fn sketch_line(doc: &Document, state: &State, id: FeatureId, e: usize) -> Result<(DVec3, DVec3), String> {
    let (s, f) = get_sketch(doc, state, id)?;
    let live = s.entities.get(e).is_some_and(|x| !x.deleted);
    let (a, b) = s.line_points(e).filter(|_| live).ok_or("The sketch line no longer exists. Edit the feature and reselect it.")?;
    Ok((f.to_world(s.p(a)), f.to_world(s.p(b))))
}

/// Returns (origin, unit direction).
/// The points along an edge of the model, as it is now.
fn edge_points(state: &State, r: &EdgeRef) -> Result<Vec<DVec3>, String> {
    let map = resolve_edges(state, std::slice::from_ref(r), &[])?;
    let (si, eis) = map.into_iter().next().ok_or("The edge no longer exists. Edit the feature and reselect it.")?;
    let e = state.all()[si].iter_edge().nth(eis[0]).ok_or("The edge no longer exists. Edit the feature and reselect it.")?;
    let pts: Vec<DVec3> = e.approximation_segments(Tessellation::default()).into_iter().map(d).collect();
    if pts.is_empty() {
        return Err("The edge has no points.".into());
    }
    Ok(pts)
}

/// Where a point reference is.
fn resolve_point(doc: &Document, state: &State, p: &mendy_document::extra::PointRef) -> Result<DVec3, String> {
    use mendy_document::extra::PointRef;
    match p {
        PointRef::Origin => Ok(DVec3::ZERO),
        PointRef::At(v) => Ok(*v),
        PointRef::Sketch(id, n) => {
            let (s, f) = get_sketch(doc, state, *id)?;
            let at = s.points.get(*n).filter(|p| !p.deleted).ok_or("The sketch point no longer exists. Edit the feature and reselect it.")?;
            Ok(f.to_world(at.pos))
        }
        PointRef::Feature(id) => state.points.get(id).copied().or_else(|| state.triads.get(id).map(|f| f.origin)).ok_or_else(|| "The reference point is missing.".into()),
        PointRef::Face(r) => {
            let faces = faces_like(state.all(), r);
            Ok(resolve_face(&faces, r).ok_or("The face no longer exists. Edit the feature and reselect it.")?.center)
        }
        PointRef::Edge(r, spot) => {
            let pts = edge_points(state, r)?;
            let (s, t) = (pts[0], *pts.last().unwrap());
            Ok(match spot {
                EdgeSpot::Start => s,
                EdgeSpot::End => t,
                EdgeSpot::Center => circle_from_polyline(&pts).map(|c| c.0).ok_or("The edge is not round: it has no center.")?,
                EdgeSpot::Mid | EdgeSpot::Edge | EdgeSpot::Quadrant(_) | EdgeSpot::Pierce(_) => polyline_mid(&pts),
            })
        }
    }
}

/// Where a connection point is.
fn connect_places(state: &State, c: &mendy_document::connect::Connect) -> Result<Vec<mendy_document::connect::Place>, String> {
    use mendy_document::connect::{ConnectAt, Pick, place, ring};
    let at = c.at.ok_or("Select a round edge, a cylinder or a flat face.")?;
    let pick = match at {
        ConnectAt::Edge(r) => Pick::Ring(ring(&edge_points(state, &r)?).ok_or("This edge is not round.")?),
        ConnectAt::Face(r) => {
            let faces = faces_like(state.all(), &r);
            let f = resolve_face(&faces, &r).ok_or("The face no longer exists. Edit the feature and reselect it.")?;
            match f.axis {
                _ if f.planar => Pick::Flat(f.ring.map_or(f.center, |r| r.0), f.normal),
                Some((o, axis)) if !f.cone => {
                    let axis = axis.normalize();
                    Pick::Round { middle: o + axis * (f.center - o).dot(axis), axis, radius: f.radius.unwrap_or(0.0) }
                }
                _ => return Err("Select a round edge, a cylinder or a flat face.".into()),
            }
        }
    };
    let (mut rings, mut lo, mut hi) = (vec![], DVec3::INFINITY, DVec3::NEG_INFINITY);
    for e in state.all().into_iter().flat_map(|s| s.iter_edge()) {
        let pts: Vec<DVec3> = e.approximation_segments(Tessellation::default()).into_iter().map(d).collect();
        pts.iter().for_each(|p| (lo, hi) = (lo.min(*p), hi.max(*p)));
        rings.extend(ring(&pts));
    }
    place(pick, &rings, (lo, hi), c.flip, c.both)
}

fn resolve_axis(doc: &Document, state: &State, a: &AxisRef) -> Result<(DVec3, DVec3), String> {
    match a {
        AxisRef::Std(s) => Ok((DVec3::ZERO, s.dir())),
        AxisRef::Sketch(id, e) => {
            let (a, b) = sketch_line(doc, state, *id, *e)?;
            Ok((a, (b - a).try_normalize().ok_or("The sketch line has no length.")?))
        }
        AxisRef::Feature(id) => state.axes.get(id).copied().ok_or_else(|| "The reference axis is missing.".into()),
        AxisRef::Face(r) => {
            let faces = faces_like(state.all(), r);
            let f = resolve_face(&faces, r).ok_or("axis face not found")?;
            if let Some(ax) = f.axis {
                Ok((ax.0, ax.1.normalize()))
            } else if f.planar {
                Ok((f.center, f.normal))
            } else {
                Err("face has no axis".into())
            }
        }
        AxisRef::Edge(r) => {
            let map = resolve_edges(state, std::slice::from_ref(r), &[])?;
            let (si, eis) = map.into_iter().next().ok_or("axis edge not found")?;
            let e = state.all()[si].iter_edge().nth(eis[0]).ok_or("axis edge not found")?;
            let pts: Vec<DVec3> = e.approximation_segments(Tessellation::default()).into_iter().map(d).collect();
            let (s, t) = (pts[0], *pts.last().unwrap());
            let straight = pts.iter().all(|p| (p - s).cross(t - s).length() < 1e-6 * (t - s).length().max(1.0));
            if straight && s.distance(t) > 1e-9 {
                // The way it went when it was picked: which end comes first
                // is up to the kernel.
                let way = (t - s).normalize();
                Ok((s, if way.dot(r.b - r.a) < 0.0 { -way } else { way }))
            } else {
                circle_from_polyline(&pts).ok_or_else(|| "edge defines no axis".into())
            }
        }
    }
}

// ---------------------------------------------------------------------
// Feature application
// ---------------------------------------------------------------------

/// A closed spline section of a loft, made to match the one before it: as
/// many points, evenly spread along its length, running the same way round
/// and beginning at the same side. Otherwise the loft joins points that do
/// not belong together, and twists and bulges. Gives the points, the middle
/// and the turn (the normal by the right hand).
fn loft_ring(pts: Vec<DVec3>, before: Option<&(Vec<DVec3>, DVec3, DVec3)>) -> (Vec<DVec3>, DVec3, DVec3) {
    loft_ring_n(pts, before, 64)
}

/// `loft_ring` with `n` points.
fn loft_ring_n(mut pts: Vec<DVec3>, before: Option<&(Vec<DVec3>, DVec3, DVec3)>, n_out: usize) -> (Vec<DVec3>, DVec3, DVec3) {
    #[allow(non_snake_case)]
    let N = n_out;
    let mid = pts.iter().copied().sum::<DVec3>() / pts.len().max(1) as f64;
    let turn = |p: &[DVec3]| (0..p.len()).map(|i| (p[i] - mid).cross(p[(i + 1) % p.len()] - mid)).sum::<DVec3>();
    if let Some((_, _, t)) = before {
        if turn(&pts).dot(*t) < 0.0 {
            pts.reverse();
        }
    }
    // Evenly along the length, from the first point.
    let n = pts.len();
    let lens: Vec<f64> = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).collect();
    let total: f64 = lens.iter().sum();
    let mut even = Vec::with_capacity(N);
    let (mut i, mut walked) = (0, 0.0);
    for j in 0..N {
        let want = total * j as f64 / N as f64;
        while i < n - 1 && walked + lens[i] < want {
            walked += lens[i];
            i += 1;
        }
        let t = if lens[i] > 1e-12 { ((want - walked) / lens[i]).clamp(0.0, 1.0) } else { 0.0 };
        even.push(pts[i].lerp(pts[(i + 1) % n], t));
    }
    // Begin where it lies best against the one before: the turn of it
    // whose points are, all together, nearest to those of the one before,
    // each from its own middle (thin shapes, like blades, need all of them).
    if let Some((prev, prev_mid, _)) = before {
        let cost = |shift: usize| (0..N).map(|i| ((even[(i + shift) % N] - mid) - (prev[i] - *prev_mid)).length_squared()).sum::<f64>();
        let best = (0..N).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(0);
        even.rotate_left(best);
    }
    let t = turn(&even);
    (even, mid, t)
}

fn seg_edges(seg: &Seg, frame: &Frame, offset: DVec3) -> Result<Edge, String> {
    let w = |p: DVec2| k(frame.to_world(p) + offset);
    match seg {
        Seg::Line(a, b) => Edge::line(w(*a), w(*b)).map_err(|e| format!("{e:?}")),
        Seg::Arc { start, mid, end, .. } => Edge::arc_3pts(w(*start), w(*mid), w(*end)).map_err(|e| format!("{e:?}")),
        Seg::Spline { pts, closed } => {
            let p: Vec<cadrum::DVec3> = pts.iter().map(|q| w(*q)).collect();
            Edge::bspline(&p, if *closed { BSplineEnd::Periodic } else { BSplineEnd::NotAKnot }).map_err(|e| format!("{e:?}"))
        }
        Seg::Circle { center, radius } => {
            let e = Edge::circle(*radius, k(frame.normal())).map_err(|e| format!("{e:?}"))?;
            Ok(e.translate(w(*center)))
        }
    }
}

/// A profile that is open, with its open ends on the axis of revolution, is
/// closed along the axis, as SolidWorks does. `None` when nothing is to be
/// added. `skip` is the axis line itself, when it is in the sketch.
fn closed_on_axis(s: &Sketch, a: DVec2, b: DVec2, skip: Option<usize>) -> Option<Sketch> {
    let dir = (b - a).try_normalize()?;
    let mut degree: HashMap<usize, usize> = HashMap::new();
    for (i, e) in s.live_entities() {
        if e.construction || Some(i) == skip {
            continue;
        }
        let ends = match e.kind {
            EntityKind::Line { a, b } => vec![a, b],
            EntityKind::Arc { start, end, .. } => vec![start, end],
            EntityKind::Spline { id } => match s.splines.get(id) {
                Some(sp) if !sp.closed && sp.points.len() >= 2 => vec![sp.points[0], sp.points[sp.points.len() - 1]],
                _ => vec![],
            },
            _ => vec![],
        };
        for p in ends {
            *degree.entry(p).or_default() += 1;
        }
    }
    // Ends that touch one entity only, and lie on the axis.
    let mut open: Vec<(f64, usize)> = degree.into_iter().filter(|(_, n)| *n == 1).map(|(p, _)| (s.p(p), p)).filter(|(q, _)| (*q - a).perp_dot(dir).abs() < 1e-6).map(|(q, p)| ((q - a).dot(dir), p)).collect();
    if open.len() < 2 {
        return None;
    }
    open.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut t = s.clone();
    // The axis line itself is replaced by the lines that close the profile.
    if let Some(e) = skip {
        t.entities[e].construction = true;
    }
    // A line between each pair of them along the axis.
    for pair in open.chunks_exact(2) {
        t.add_line(pair[0].1, pair[1].1, false);
    }
    Some(t)
}

const SIDE_BY_SIDE: &str = "The contours of the sketch share part of a side. Pick the areas to use in Selected Contours.";

/// A sketch with closed areas that do not come apart into plain contours.
fn side_by_side(s: &Sketch) -> bool {
    !profile::Areas::of(s).is_empty()
}

/// Why a sketch gives no closed contour: where its loose ends are.
fn open_ends_message(s: &Sketch) -> String {
    if side_by_side(s) {
        return SIDE_BY_SIDE.into();
    }
    let mut degree: HashMap<usize, usize> = HashMap::new();
    for (_, e) in s.live_entities().filter(|(_, e)| !e.construction) {
        if let EntityKind::Line { a, b } | EntityKind::Arc { start: a, end: b, .. } = e.kind {
            *degree.entry(a).or_default() += 1;
            *degree.entry(b).or_default() += 1;
        }
    }
    let loose: Vec<String> = degree.into_iter().filter(|(_, n)| *n == 1).take(4).map(|(p, _)| format!("({:.2}, {:.2})", s.p(p).x, s.p(p).y)).collect();
    if loose.is_empty() {
        "The sketch has no closed contours.".into()
    } else {
        format!("The sketch has no closed contours: open ends at {}. Close them, or end them on the axis.", loose.join(", "))
    }
}

/// A fillet whose edges have radii of their own, or change size along
/// themselves (SolidWorks' Multiple Radius and Variable Size).
fn fillet_sizes(state: &mut State, radius: f64, edges: &[EdgeRef], faces: &[FaceRef], more: &FilletMore) -> Result<(), String> {
    // Each edge, with the radius at its start and at its end.
    let mut per: HashMap<usize, Vec<(usize, f64, f64)>> = HashMap::new();
    let mut add = |si: usize, ei: usize, a: f64, b: f64| {
        let l = per.entry(si).or_default();
        if !l.iter().any(|x| x.0 == ei) {
            l.push((ei, a, b));
        }
    };
    for (i, r) in edges.iter().enumerate() {
        let (a, b) = more.of(i, radius);
        for (si, eis) in resolve_edges(state, std::slice::from_ref(r), &[])? {
            for ei in eis {
                add(si, ei, a, b);
            }
        }
    }
    if !faces.is_empty() {
        let (a, b) = (radius, more.end_radius.filter(|r| *r > 0.0).unwrap_or(radius));
        for (si, eis) in resolve_edges(state, &[], faces)? {
            for ei in eis {
                add(si, ei, a, b);
            }
        }
    }
    for (si, list) in per {
        let solid = state.body.get(si).ok_or("A selected edge is not on a solid body.")?;
        let all: Vec<&Edge> = solid.iter_edge().collect();
        let chosen = list.iter().filter_map(|(ei, a, b)| all.get(*ei).map(|e| (*e, *a, *b)));
        let made = solid.fillet_edges_radii(chosen).map_err(|e| format!("{e:?}"))?;
        let made = sound(made, "fillet")?;
        state.body[si] = made;
    }
    Ok(())
}

fn region_edges(r: &Region, frame: &Frame, offset: DVec3) -> Result<Vec<Edge>, String> {
    let mut v = vec![];
    for s in &r.outer {
        v.push(seg_edges(s, frame, offset)?);
    }
    for h in &r.holes {
        for s in h {
            v.push(seg_edges(s, frame, offset)?);
        }
    }
    Ok(v)
}

/// A helix from `o` along `axis`, starting towards `x`: one edge a turn.
/// Each is its own exact curve; one long edge is approximated loosely, and
/// a solid swept along it then fails in booleans.
pub(crate) fn helix_edges(radius: f64, pitch: f64, revolutions: f64, axis: DVec3, x: DVec3, o: DVec3) -> Result<Vec<Edge>, String> {
    let whole = revolutions.floor() as usize;
    let rest = revolutions - whole as f64;
    let mut v = vec![];
    let turn = if whole > 0 { Some(Edge::helix(radius, pitch, pitch, k(axis), k(x)).map_err(|e| format!("{e:?}"))?) } else { None };
    for i in 0..whole {
        v.push(turn.as_ref().unwrap().clone().translate(k(o + axis * (pitch * i as f64))));
    }
    if rest > 1e-6 {
        v.push(Edge::helix(radius, pitch, pitch * rest, k(axis), k(x)).map_err(|e| format!("{e:?}"))?.translate(k(o + axis * (pitch * whole as f64))));
    }
    if v.is_empty() {
        return Err("Pitch and revolutions must be greater than zero.".into());
    }
    Ok(v)
}

/// A bar along `dir` from `at`, `by` long: a circle of radius `r` whose top is
/// a roof, the sides of it tangent to the circle.
fn teardrop(r: f64, t: &mendy_document::Teardrop, at: DVec3, dir: DVec3, by: f64) -> Result<Solid, String> {
    let up = t.up_dir();
    let up = up - dir * up.dot(dir);
    if up.length() < 0.02 {
        return Err("These holes stand upright as it is printed, so they need no teardrop. Choose another Up direction, or switch it off.".into());
    }
    let y = up.normalize();
    let f = Frame { origin: at, x: y.cross(dir), y };
    let a = t.angle_deg.clamp(20.0, 70.0).to_radians();
    let (sn, cs) = a.sin_cos();
    let (left, right, apex) = (DVec2::new(-cs, sn) * r, DVec2::new(cs, sn) * r, r / sn);
    let mut outer = vec![Seg::Arc { start: left, mid: DVec2::new(0.0, -r), end: right, center: DVec2::ZERO }];
    if t.flat {
        let w = (apex - r) * a.tan();
        let (p, q) = (DVec2::new(w, r), DVec2::new(-w, r));
        outer.extend([Seg::Line(right, p), Seg::Line(p, q), Seg::Line(q, left)]);
    } else {
        let p = DVec2::new(0.0, apex);
        outer.extend([Seg::Line(right, p), Seg::Line(p, left)]);
    }
    let edges = region_edges(&Region { outer, holes: vec![] }, &f, DVec3::ZERO)?;
    Solid::extrude(&edges, k(dir * by)).map_err(|e| format!("{e:?}"))
}

fn union_all(solids: Vec<Solid>) -> Result<Vec<Solid>, String> {
    if solids.len() <= 1 {
        return Ok(solids);
    }
    // Only what may touch is joined: many circles of one sketch are as many
    // solids, and nothing has to be worked out.
    let boxes: Vec<_> = solids.iter().map(Solid::bounding_box).collect();
    let groups = groups_of(&boxes, |_, _| true);
    if groups.len() == 1 {
        return joined(&solids.iter().collect::<Vec<_>>());
    }
    let mut left: Vec<Option<Solid>> = solids.into_iter().map(Some).collect();
    let mut out = vec![];
    for g in groups {
        let mut of: Vec<Solid> = g.into_iter().filter_map(|i| left[i].take()).collect();
        if of.len() == 1 {
            out.append(&mut of);
        } else {
            out.extend(joined(&of.iter().collect::<Vec<_>>())?);
        }
    }
    Ok(out)
}

/// The solids of the areas of a sketch, or of the two directions, joined
/// into what one feature makes. Areas side by side leave no edge where they
/// meet (issue #73): with Merge result off, and in the yellow preview,
/// nothing after this would take it away.
fn one_tool(solids: Vec<Solid>, regions: &[Region]) -> Result<Vec<Solid>, String> {
    let n = solids.len();
    let v = union_all(solids)?;
    let parted = || regions.iter().any(|r| std::iter::once(&r.outer).chain(&r.holes).any(side_in_parts));
    Ok(if v.len() < n || parted() { cleaned(v) } else { v })
}

/// Does a side of the contour go on in the next segment, on the same line or
/// circle? Areas made one leave such sides where they met.
fn side_in_parts(l: &profile::Loop) -> bool {
    let near = |a: DVec2, b: DVec2| a.distance(b) < 1e-6;
    (0..l.len()).any(|i| match (&l[i], &l[(i + 1) % l.len()]) {
        _ if l.len() < 2 => false,
        (Seg::Line(a, b), Seg::Line(c, d)) => (*b - *a).normalize_or_zero().dot((*d - *c).normalize_or_zero()) > 1.0 - 1e-12,
        (Seg::Arc { start: a, center: c, .. }, Seg::Arc { start: b, center: d, .. }) => near(*c, *d) && (a.distance(*c) - b.distance(*d)).abs() < 1e-6,
        _ => false,
    })
}

fn joined(solids: &[&Solid]) -> Result<Vec<Solid>, String> {
    let b = solids.iter().map(|s| Boolean::from(*s)).reduce(|a, s| a + s).ok_or("there is nothing to join")?;
    b.build_vec().map_err(|e| format!("{e:?}"))
}

type Box3 = [cadrum::DVec3; 2];

/// Might what is in these boxes touch?
fn near(a: &Box3, b: &Box3) -> bool {
    const ROOM: f64 = 1e-4;
    (0..3).all(|i| a[0][i] <= b[1][i] + ROOM && b[0][i] <= a[1][i] + ROOM)
}

/// Boxes that reach each other, by themselves or over others, together: each
/// group in order, the groups by their first. `count` says which pairs count.
fn groups_of(boxes: &[Box3], count: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut of: Vec<usize> = (0..boxes.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    let mut order = of.clone();
    order.sort_by(|a, b| boxes[*a][0].x.total_cmp(&boxes[*b][0].x));
    for (k, &i) in order.iter().enumerate() {
        for &j in order[k + 1..].iter().take_while(|j| boxes[**j][0].x <= boxes[i][1].x + 1e-3) {
            if near(&boxes[i], &boxes[j]) && count(i, j) {
                let (a, b) = (root(&mut of, i), root(&mut of, j));
                of[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut at: HashMap<usize, usize> = HashMap::new();
    for i in 0..boxes.len() {
        let r = root(&mut of, i);
        let g = *at.entry(r).or_insert_with(|| { groups.push(vec![]); groups.len() - 1 });
        groups[g].push(i);
    }
    groups
}

/// A body hollowed, `open` taken away. OCCT's thick solid sometimes says it
/// is done when it made something else: on lofted bodies it was seen to
/// give the body back unchanged. So the result is checked (closed, sound,
/// less volume than the body inward; outward the walls alone, which together
/// with the body fit in its box grown by the thickness); if it fails, an inward shell with flat open faces is made
/// another way (`carried_shell`), else it is refused.
fn shelled(solid: &Solid, open: &[&cadrum::Face], t: f64, outward: bool) -> Result<Solid, String> {
    let v = solid.volume();
    let room = { let [lo, hi] = solid.bounding_box(); let s = d(hi - lo) + DVec3::splat(2.0 * t); s.x * s.y * s.z };
    // By volume: boxes of free-form faces are loose (their control points).
    let fits = |s: &Solid| {
        let w = s.volume();
        let volume = if outward { w > 0.0 && w + v < room * (1.0 + 1e-6) && (w - v).abs() > 1e-9 * v } else { w > 0.0 && w < v * (1.0 - 1e-6) };
        s.is_closed() && s.is_valid() && volume
    };
    let first = solid.shell(if outward { t } else { -t }, open.iter().copied());
    if let Ok(s) = &first {
        if fits(s) {
            return Ok(s.clone());
        }
    }
    let fail = || match &first {
        Err(e) => format!("The shell cannot be made by this thickness: {e:?}"),
        Ok(_) => "The shell cannot be made soundly on this shape by this thickness. Try a smaller thickness, or other faces to remove.".to_string(),
    };
    // (Our own kernel looks its shells over itself: what it refuses comes out
    // of this way with walls of the wrong thickness here and there.)
    if outward || open.is_empty() || cfg!(feature = "own") {
        return Err(fail());
    }
    carried_shell(solid, open, t).filter(fits).ok_or_else(fail)
}

/// A shell with the wall at one face of the body (as it was) `to` thick
/// instead of `t`: the face on the far side of the wall is found, and moved.
fn wall_of(shell: &Solid, face: &cadrum::Face, t: f64, to: f64, outward: bool) -> Result<Solid, String> {
    if (to - t).abs() < 1e-9 {
        return Ok(shell.clone());
    }
    if to < 1e-6 {
        return Err("The thickness of a face must be greater than zero.".into());
    }
    // From points of the face, through the wall.
    let mut at = vec![face.center()];
    at.extend(face.iter_edge().flat_map(|e| { let p = e.approximation_segments(Tessellation::default()); let m = p[p.len() / 2]; [m, m + (face.center() - m) * 0.1, m + (face.center() - m) * 0.4] }));
    for p in at {
        let (on, n) = face.project(p);
        let n = d(n).normalize_or_zero() * if outward { 1.0 } else { -1.0 };
        let q = d(on) + n * t;
        let far = shell.iter_face().find(|g| {
            let (r, m) = g.project(k(q));
            d(r).distance(q) < 1e-5 && d(m).normalize_or_zero().dot(n) > 0.999
        });
        if let Some(g) = far {
            let v = shell.offset_faces(&[g.id()], to - t).map_err(|e| format!("The wall of a face cannot be made {to} thick: {e:?}"))?;
            return v.into_iter().next().ok_or_else(|| "The wall of a face cannot be made that thick.".to_string());
        }
    }
    Err("The wall of a face with a thickness of its own was not found.".into())
}

/// An inward shell made with booleans: the body carried out through its
/// flat open faces, the inside of that found by a sealed shell (round
/// joins; an offset with sharp ones took most of a minute to fail on a
/// loft), and that taken from the body.
fn carried_shell(solid: &Solid, open: &[&cadrum::Face], t: f64) -> Option<Solid> {
    let mut longer = solid.clone();
    for f in open {
        if !matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Plane)) {
            return None;
        }
        let (_, n) = f.project(f.center());
        let edges: Vec<Edge> = f.iter_edge().cloned().collect();
        let out = Solid::extrude(&edges, k(d(n).normalize_or_zero() * (2.0 * t))).ok()?;
        longer = bodies_of(Boolean::<Solid>::from(&longer) + Boolean::<Solid>::from(&out)).ok().filter(|v| v.len() == 1)?.remove(0);
    }
    let small = |s: &Solid| s.is_closed() && s.volume() > 0.0 && s.volume() < longer.volume();
    let skin = longer.shell(-t, std::iter::empty()).ok()?;
    let inner = bodies_of(Boolean::<Solid>::from(&longer) - Boolean::<Solid>::from(&skin)).ok()?.into_iter().filter(small).max_by(|a, b| a.volume().total_cmp(&b.volume()))?;
    bodies_of(Boolean::<Solid>::from(solid) - Boolean::<Solid>::from(&inner)).ok().filter(|v| v.len() == 1)?.pop()
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    /// The way round gives what the thick solid gives on a box.
    #[test]
    fn carried_shell_of_a_box() {
        let b = Solid::cube(k(DVec3::new(-20.0, -10.0, 0.0)), k(DVec3::new(20.0, 10.0, 10.0)));
        let top: Vec<&cadrum::Face> = b.iter_face().filter(|f| (d(f.center()).z - 10.0).abs() < 1e-6).collect();
        assert_eq!(top.len(), 1);
        let s = carried_shell(&b, &top, 1.0).expect("a shell");
        let want = 8000.0 - 38.0 * 18.0 * 9.0;
        assert!((s.volume() - want).abs() < 1e-3 * want, "volume {} instead of {want}", s.volume());
        assert!(s.is_valid());
    }
}

/// Run a boolean; an empty result is not an error.
fn bodies_of(b: Boolean<Solid>) -> Result<Vec<Solid>, String> {
    match b.build_vec() {
        Ok(v) => Ok(v),
        Err(cadrum::Error::NotOne(0)) => Ok(vec![]),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// The edges rounded or bevelled one chain of touching edges at a time, each
/// found again on the body the one before made (by its ends and middle).
/// None if one of them fails too, or there is only one chain.
fn by_chains<E>(solid: &Solid, edges: &[&Edge], round: &dyn Fn(&Solid, Vec<&Edge>) -> Result<Solid, E>) -> Option<Solid> {
    let tess = cadrum::Tessellation { deflection_linear: 0.01, deflection_angular: 0.3, relative_linear: true };
    let key = |e: &Edge| {
        let pts = e.approximation_segments(tess);
        (d(e.start_point()), d(e.end_point()), pts.get(pts.len() / 2).map_or(DVec3::ZERO, |p| d(*p)))
    };
    let keys: Vec<(DVec3, DVec3, DVec3)> = edges.iter().map(|e| key(e)).collect();
    // Chains: edges that share an end.
    let near = |a: DVec3, b: DVec3| a.distance(b) < 1e-6;
    let mut chain: Vec<usize> = (0..keys.len()).collect();
    fn root(c: &mut [usize], mut i: usize) -> usize {
        while c[i] != i {
            c[i] = c[c[i]];
            i = c[i];
        }
        i
    }
    for i in 0..keys.len() {
        for j in i + 1..keys.len() {
            let (a, b) = (keys[i], keys[j]);
            if near(a.0, b.0) || near(a.0, b.1) || near(a.1, b.0) || near(a.1, b.1) {
                let (ri, rj) = (root(&mut chain, i), root(&mut chain, j));
                chain[ri] = rj;
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..keys.len() {
        let r = root(&mut chain, i);
        groups.entry(r).or_default().push(i);
    }
    if groups.len() < 2 {
        return None;
    }
    let mut now = solid.clone();
    for g in groups.values() {
        let same = |k: (DVec3, DVec3, DVec3), e: &Edge| {
            let m = key(e);
            ((near(k.0, m.0) && near(k.1, m.1)) || (near(k.0, m.1) && near(k.1, m.0))) && k.2.distance(m.2) < 1e-3
        };
        let found: Vec<&Edge> = now.iter_edge().filter(|e| g.iter().any(|i| same(keys[*i], e))).collect();
        if found.len() != g.len() {
            return None;
        }
        now = round(&now, found).ok()?;
    }
    Some(now)
}

/// A body a fillet or chamfer made, if it is sound, or mended. OCCT can make
/// one that looks whole but is not (where the rounded edge ends at a feature
/// that only touches it): every feature after it then breaks, the surface
/// shows torn. That fails here instead, as in SolidWorks.
fn sound(s: Solid, what: &str) -> Result<Solid, String> {
    if prof::span("check that a fillet or chamfer is sound", || s.is_valid()) {
        return Ok(s);
    }
    match s.fixed() {
        Ok(mut v) if v.len() == 1 && v[0].volume() > 0.0 => Ok(v.remove(0)),
        _ => Err(format!("The {what} cannot be made soundly: where it ends, it meets another feature that only touches these edges, or the edge runs on smoothly into one that turns the other way (an inside corner into an outside one). Change its size, or pick other edges.")),
    }
}

/// Faces that lie on one surface made one. Kept only if that leaves the body
/// as it was: OCCT's unifying can, on rare shapes (text on a filleted and
/// chamfered face was one), give a solid with a second shell turned inside
/// out, of no volume, which shows as a broken surface.
fn cleaned(v: Vec<Solid>) -> Vec<Solid> {
    prof::span("unify faces", || cleaned_now(v))
}

fn cleaned_now(v: Vec<Solid>) -> Vec<Solid> {
    v.into_iter()
        .map(|s| match prof::span("unify: OCCT", || s.clean()) {
            Ok(c) if prof::span("unify: same volume check", || same_body(&s, &c)) => c,
            _ => s,
        })
        .collect()
}

/// Do two solids hold the same volume, the right way out?
fn same_body(a: &Solid, b: &Solid) -> bool {
    // Only the faces that changed are integrated (a whole body of lettering
    // took ~90 ms a feature); the size, for the tolerance, from its box.
    let change = a.volume_change(b);
    if !change.is_finite() {
        return false;
    }
    let [lo, hi] = a.bounding_box();
    let size = hi - lo;
    let room = 1e-6 * (size.x.max(0.0) * size.y.max(0.0) * size.z.max(0.0)).max(1.0);
    if change.abs() <= room {
        return true;
    }
    // Much changed: as before, the whole of both.
    let (va, vb) = (a.volume(), b.volume());
    vb > 0.0 && (va - vb).abs() <= 1e-6 * va.abs().max(1.0)
}

/// Put the bodies outside the feature's scope in front, where they are safe.
fn limit(f: &Feature, state: &mut State) -> Result<(), String> {
    if !f.kind.has_scope() {
        return Ok(());
    }
    state.separate = f.scope.separate;
    if f.scope.all || creates_body(f) {
        return Ok(());
    }
    if f.scope.bodies.is_empty() {
        return Err("Feature Scope: select the bodies to affect.".into());
    }
    let chosen = extra::bodies(state, &f.scope.bodies)?;
    let order: Vec<usize> = (0..state.body.len()).filter(|i| !chosen.contains(i)).chain((0..state.body.len()).filter(|i| chosen.contains(i))).collect();
    let mut body: Vec<Option<Solid>> = std::mem::take(&mut state.body).into_iter().map(Some).collect();
    state.body = order.iter().filter_map(|i| body[*i].take()).collect();
    state.info = order.iter().map(|i| state.info[*i]).collect();
    state.apart = state.body.len() - chosen.len();
    Ok(())
}

/// With Merge result off the other bodies do not matter.
fn creates_body(f: &Feature) -> bool {
    match &f.kind {
        FeatureKind::Extrude { cut: false, params, .. } => !params.merge,
        FeatureKind::Revolve { cut: false, .. } | FeatureKind::Sweep { cut: false, .. } | FeatureKind::Loft { cut: false, .. } => f.scope.separate,
        _ => false,
    }
}

/// [`apply_op`] on the bodies in the feature's scope.
fn apply_to(state: &mut State, tool: &[Solid], op: Op) -> Result<(), String> {
    // Surfaces stay by themselves.
    if tool.iter().any(|t| !t.is_closed()) {
        state.surf.extend(tool.iter().filter(|t| !t.is_closed()).cloned());
        let solid: Vec<Solid> = tool.iter().filter(|t| t.is_closed()).cloned().collect();
        return apply_to(state, &solid, op);
    }
    if state.separate && op == Op::Add {
        state.body.extend(tool.iter().cloned());
        return Ok(());
    }
    let mut mine = state.body.split_off(state.apart.min(state.body.len()));
    let res = apply_op(&mut mine, tool, op);
    state.body.append(&mut mine);
    res
}

fn apply_op(body: &mut Vec<Solid>, tool: &[Solid], op: Op) -> Result<(), String> {
    if tool.is_empty() {
        return Ok(());
    }
    match op {
        Op::Add if body.len() <= 1 => {
            let mut all = std::mem::take(body);
            all.extend(tool.iter().cloned());
            *body = cleaned(union_all(all)?);
        }
        Op::Add => {
            // Several bodies: merge only with those the tool touches, so
            // split bodies stay separate.
            // Only those the tool itself touches, as SolidWorks merges: a
            // body that touches one of them, and not the tool, stays apart.
            let n = body.len();
            let mut all: Vec<Solid> = std::mem::take(body);
            all.extend(tool.iter().cloned());
            let boxes: Vec<Box3> = all.iter().map(Solid::bounding_box).collect();
            let mut meets: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
            for g in groups_of(&boxes, |i, j| i >= n || j >= n) {
                let (bodies, tools): (Vec<usize>, Vec<usize>) = g.into_iter().partition(|i| *i < n);
                // One body alone: joined with all of them at once, what does
                // not touch it comes out as a body of its own.
                for &t in &tools {
                    for &b in bodies.iter().filter(|b| near(&boxes[t], &boxes[**b])) {
                        if bodies.len() == 1 || bodies_of(Boolean::<Solid>::from(&all[t]) + Boolean::<Solid>::from(&all[b]))?.len() == 1 {
                            meets.insert((b, t));
                        }
                    }
                }
            }
            let groups = groups_of(&boxes, |i, j| (i >= n && j >= n) || meets.contains(&(i.min(j), i.max(j))));
            let mut left: Vec<Option<Solid>> = all.into_iter().map(Some).collect();
            let (mut rest, mut made) = (vec![], vec![]);
            for g in groups {
                let alone = g.iter().all(|i| *i < n);
                let of: Vec<Solid> = g.into_iter().filter_map(|i| left[i].take()).collect();
                if alone { rest.extend(of) } else { made.extend(union_all(of)?) }
            }
            rest.extend(made);
            *body = cleaned(rest);
        }
        Op::Cut | Op::Intersect => {
            if body.is_empty() {
                return Err("there is no body to cut".into());
            }
            // Body by body: touching bodies must not fuse.
            let boxes: Vec<Box3> = tool.iter().map(Solid::bounding_box).collect();
            let mut out = vec![];
            for b in std::mem::take(body) {
                let mine = b.bounding_box();
                // Only the tools that reach it.
                let rhs = tool.iter().zip(&boxes).filter(|(_, x)| near(x, &mine)).map(|(t, _)| Boolean::<Solid>::from(t)).reduce(|a, s| a + s);
                match rhs {
                    Some(rhs) => {
                        let lhs = Boolean::<Solid>::from(&b);
                        out.extend(cleaned(bodies_of(if op == Op::Cut { lhs - rhs } else { lhs * rhs })?));
                    }
                    None if op == Op::Cut => out.push(b),
                    None => {}
                }
            }
            *body = out;
        }
    }
    Ok(())
}

/// Walls along the contours (and open chains) of a sketch.
/// A contour that crosses itself makes no sound solid: say where.
fn crosses_itself(regions: &[Region]) -> Result<(), String> {
    for r in regions {
        for l in std::iter::once(&r.outer).chain(r.holes.iter()) {
            if let Some(p) = profile::crossing(&profile::loop_polygon(l)) {
                return Err(format!("A contour of the sketch crosses itself at ({:.2}, {:.2}). Draw it so that its lines do not cross.", p.x, p.y));
            }
        }
    }
    Ok(())
}

/// The regions of a sketch for Extrude or Revolve: the areas picked in
/// Selected Contours, or else the whole sketch, which must then not have
/// loops that cross one another.
fn profile_regions(s: &Sketch, contours: &[[f64; 2]]) -> Result<Vec<Region>, String> {
    if !contours.is_empty() {
        return profile::selected_regions(s, contours);
    }
    if let Some(p) = profile::contours_cross_holes(s) {
        return Err(format!("Contours of the sketch cross at ({:.2}, {:.2}). Pick the areas to use in Selected Contours.", p.x, p.y));
    }
    Ok(profile::regions(s))
}

fn thin_regions(s: &Sketch, regions: Vec<Region>, t: &Thin) -> Result<Vec<Region>, String> {
    let (lo, hi) = if t.mid_plane {
        (-t.thickness / 2.0, t.thickness / 2.0)
    } else if t.reverse {
        (-t.thickness, 0.0)
    } else {
        (0.0, t.thickness)
    };
    let at = |l: &profile::Loop, d: f64| if d == 0.0 { Ok(l.clone()) } else { profile::grow(l, d) };
    let mut out = vec![];
    for r in regions {
        for l in std::iter::once(&r.outer).chain(&r.holes) {
            out.push(Region { outer: at(l, hi)?, holes: vec![at(l, lo)?] });
        }
    }
    for c in profile::open_chains(s)? {
        out.push(Region { outer: profile::ribbon(&c, lo, hi)?, holes: vec![] });
    }
    Ok(out)
}

/// Tapered prism from the sketch plane along `along`.
/// Between two polygons with parallel sides: all faces are truly flat, which
/// fillets and shells need.
fn frustum(near: &profile::Loop, far: &profile::Loop, frame: &Frame, along: DVec3) -> Option<Solid> {
    let corners = |l: &profile::Loop| l.iter().map(|s| if let Seg::Line(a, _) = s { Some(*a) } else { None }).collect::<Option<Vec<DVec2>>>();
    let (mut a, mut b) = (corners(near)?, corners(far)?);
    let n = a.len();
    if n < 3 || b.len() != n {
        return None;
    }
    // The same corner first, the same way round.
    let turn = |p: &[DVec2]| (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>();
    if (turn(&a) > 0.0) != (turn(&b) > 0.0) {
        return None;
    }
    if turn(&a) < 0.0 {
        a.reverse();
        b.reverse();
    }
    let parallel = |k: usize| {
        (0..n).all(|i| {
            let (u, v) = ((a[(i + 1) % n] - a[i]).normalize_or_zero(), (b[(i + 1 + k) % n] - b[(i + k) % n]).normalize_or_zero());
            u.dot(v) > 1.0 - 1e-9
        })
    };
    let gap = |k: usize| (0..n).map(|i| a[i].distance(b[(i + k) % n])).sum::<f64>();
    let k0 = (0..n).filter(|k| parallel(*k)).min_by(|x, y| gap(*x).total_cmp(&gap(*y)))?;
    b.rotate_left(k0);
    let caps = ears(&a)?;
    let mut points = vec![];
    for p in a.iter().map(|p| frame.to_world(*p)).chain(b.iter().map(|p| frame.to_world(*p) + along)) {
        points.extend([p.x, p.y, p.z]);
    }
    let mut tris: Vec<u32> = vec![];
    for t in ears(&b)? {
        tris.extend(t.map(|i| (i + n) as u32));
    }
    for t in caps {
        tris.extend([t[0], t[2], t[1]].map(|i| i as u32));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        tris.extend([i, j, j + n, i, j + n, i + n].map(|i| i as u32));
    }
    if along.dot(frame.normal()) < 0.0 {
        tris.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    }
    let s = Solid::from_triangles(&points, &tris).ok()?.into_iter().next()?;
    (s.is_closed() && s.volume() > 0.0).then_some(s)
}

/// Triangles of a polygon that runs counterclockwise.
fn ears(p: &[DVec2]) -> Option<Vec<[usize; 3]>> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = vec![];
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
            let side = |x: usize, y: usize, q: usize| (p[y] - p[x]).perp_dot(p[q] - p[x]);
            side(a, b, c) > 1e-12 && left.iter().all(|&q| q == a || q == b || q == c || side(a, b, q) < -1e-12 || side(b, c, q) < -1e-12 || side(c, a, q) < -1e-12)
        })?;
        out.push([left[(ear + n - 1) % n], left[ear], left[(ear + 1) % n]]);
        left.remove(ear);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}

fn drafted(r: &Region, frame: &Frame, along: DVec3, params: &ExtrudeParams) -> Result<Vec<Solid>, String> {
    let d = along.length() * params.draft_deg.to_radians().tan() * if params.draft_outward { 1.0 } else { -1.0 };
    let side = |l: &profile::Loop, by: f64| -> Result<Solid, String> {
        let far = profile::grow(l, by)?;
        if let Some(s) = frustum(l, &far, frame, along) {
            return Ok(s);
        }
        let a: Vec<Edge> = l.iter().map(|s| seg_edges(s, frame, DVec3::ZERO)).collect::<Result<_, _>>()?;
        let b: Vec<Edge> = far.iter().map(|s| seg_edges(s, frame, along)).collect::<Result<_, _>>()?;
        Solid::loft([a.iter(), b.iter()], true).map_err(|e| format!("{e:?}"))
    };
    let mut solid = Boolean::<Solid>::from(&side(&r.outer, d)?);
    // Holes taper the other way.
    for h in &r.holes {
        solid = solid - Boolean::<Solid>::from(&side(h, -d)?);
    }
    bodies_of(solid)
}

fn resolve_vertex(state: &State, r: &EdgeRef, spot: EdgeSpot) -> Result<DVec3, String> {
    let map = resolve_edges(state, std::slice::from_ref(r), &[])?;
    let (si, ei) = map.into_iter().next().ok_or("The vertex no longer exists.")?;
    let e = state.all()[si].iter_edge().nth(ei[0]).ok_or("The vertex no longer exists.")?;
    let (a, b) = (d(e.start_point()), d(e.end_point()));
    // The edge may come back reversed.
    let swapped = r.a.distance(b) + r.b.distance(a) < r.a.distance(a) + r.b.distance(b);
    Ok(if (spot == EdgeSpot::Start) != swapped { a } else { b })
}

/// The path of a sweep: its edges, and the direction the profile keeps up.
fn sweep_path(doc: &Document, state: &State, id: FeatureId, near: DVec3) -> Result<(Vec<Edge>, DVec3), String> {
    if let Some(FeatureKind::Extra(e)) = doc.get(id).map(|f| &f.kind) {
        let p = state.paths.get(&id).cloned().ok_or("The curve has errors.")?;
        let up = match e {
            mendy_document::extra::Extra::TaperHelix { sketch, .. } => state.frames.get(sketch).ok_or("The curve has errors.")?.normal(),
            // Lines and rounds in space: the profile turns with them.
            mendy_document::extra::Extra::Sketch3d { .. } => DVec3::ZERO,
            // Any direction the curve does not start along.
            _ => {
                let t = d(p[0].start_tangent());
                if t.y.abs() < 0.9 { DVec3::Y } else { DVec3::X }
            }
        };
        return Ok((p, up));
    }
    if let Some(FeatureKind::Helix { sketch, .. }) = doc.get(id).map(|f| &f.kind) {
        let p = state.paths.get(&id).cloned().ok_or("The helix has errors.")?;
        let up = state.frames.get(sketch).ok_or("The helix has errors.")?.normal();
        return Ok((p, up));
    }
    let (s, f) = get_sketch(doc, state, id)?;
    let mut chains = profile::open_chains(s)?;
    if chains.is_empty() {
        chains = profile::regions(s).into_iter().map(|r| r.outer).collect();
    }
    if chains.len() != 1 {
        return Err("The path sketch must hold exactly one chain.".into());
    }
    let mut c = chains.remove(0);
    // Start at the end next to the profile.
    let (a, b) = (f.to_world(c[0].start()), f.to_world(profile::seg_end(&c[c.len() - 1])));
    if b.distance(near) < a.distance(near) {
        c = profile::reversed(&c);
    }
    let edges = c.iter().map(|s| seg_edges(s, &f, DVec3::ZERO)).collect::<Result<_, _>>()?;
    Ok((edges, f.normal()))
}

/// Solids covering one side of each splitting curve or plane.
fn split_tools(doc: &Document, state: &State, tool: &SplitTool) -> Result<Vec<Solid>, String> {
    let (sketch, frame) = match tool {
        SplitTool::Sketch(id) => {
            let (s, f) = get_sketch(doc, state, *id)?;
            (Some(s), f)
        }
        SplitTool::Plane(p) => (None, plane_frame(doc, state, p)?),
    };
    let n = frame.normal();
    let mut lo = DVec2::INFINITY;
    let mut hi = DVec2::NEG_INFINITY;
    let (mut near, mut far) = (f64::INFINITY, f64::NEG_INFINITY);
    for s in &state.body {
        let [a, b] = s.bounding_box();
        let (a, b) = (d(a), d(b));
        for i in 0..8 {
            let p = DVec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z });
            let q = frame.to_local(p);
            lo = lo.min(q);
            hi = hi.max(q);
            let h = n.dot(p - frame.origin);
            near = near.min(h);
            far = far.max(h);
        }
    }
    let Some(s) = sketch else {
        if near > -1e-6 || far < 1e-6 {
            return Err("The plane does not pass through the body.".into());
        }
        let (a, b) = (lo - DVec2::splat(10.0), hi + DVec2::splat(10.0));
        let p = [a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)];
        let outer = (0..4).map(|i| Seg::Line(p[i], p[(i + 1) % 4])).collect();
        let edges = region_edges(&Region { outer, holes: vec![] }, &frame, DVec3::ZERO)?;
        return Ok(vec![Solid::extrude(&edges, k(n * (far + 10.0))).map_err(|e| format!("{e:?}"))?]);
    };
    if let Some((a, b)) = s.bounds() {
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let center = (lo + hi) * 0.5;
    let r = (hi - lo).max_element() * 0.75 + 10.0;
    let mut regions = profile::regions(s);
    for chain in profile::open_chains(s)? {
        regions.push(Region { outer: profile::close_chain(&chain, center, r)?, holes: vec![] });
    }
    if regions.is_empty() {
        return Err("The sketch has no lines to split with.".into());
    }
    let mut out = vec![];
    for g in &regions {
        let edges = region_edges(g, &frame, n * (near - 10.0))?;
        out.push(Solid::extrude(&edges, k(n * (far - near + 20.0))).map_err(|e| format!("{e:?}"))?);
    }
    Ok(out)
}

fn through_len(state: &State, sketch_extent: f64) -> f64 {
    let mut ext = sketch_extent;
    for s in &state.body {
        let [lo, hi] = s.bounding_box();
        ext = ext.max(d(hi).length()).max(d(lo).length()).max(d(hi - lo).length());
    }
    ext * 4.0 + 100.0
}

/// How far the bodies go from a point in a direction; 0 when they are all
/// behind it.
fn model_reach(state: &State, from: DVec3, dir: DVec3) -> f64 {
    let q = glam::DQuat::from_rotation_arc(dir, DVec3::Z);
    let (axis, angle) = q.to_axis_angle();
    let at = (q * from).z;
    let mut far: f64 = 0.0;
    for s in &state.body {
        // Turned so that the box is square to the direction.
        let t = d(s.share().rotate(k(DVec3::ZERO), k(axis), angle).bounding_box()[1]).z - at;
        if t <= far {
            continue;
        }
        // A box is a little loose: the corner it belongs to is exact, so
        // that what is made up to there ends flush with the body.
        far = s.iter_edge().map(|e| (d(e.start_point()) - from).dot(dir)).filter(|v| (v - t).abs() < 1e-4).max_by(f64::total_cmp).unwrap_or(t);
    }
    if far < 1e-4 { 0.0 } else { far }
}

/// How far a cut that goes through everything is shown past the model.
fn past(len: f64) -> f64 {
    (len * 0.02).clamp(0.1, 5.0)
}

fn sketch_extent(s: &Sketch, f: &Frame) -> f64 {
    s.bounds().map_or(10.0, |(lo, hi)| f.to_world(lo).length().max(f.to_world(hi).length()) + (hi - lo).length())
}

fn get_sketch<'a>(doc: &'a Document, state: &State, id: FeatureId) -> Result<(&'a Sketch, Frame), String> {
    let s = doc.sketch(id).ok_or("sketch is missing")?;
    if state.errors.contains_key(&id) {
        return Err("sketch has errors".into());
    }
    let f = state.frames.get(&id).copied().ok_or("sketch plane could not be resolved")?;
    Ok((s, f))
}

/// What a sketch says whose face was deleted.
const LOST: &str = "The face it was sketched on is gone. Right-click it: Edit Sketch Plane.";

fn apply_feature(doc: &Document, f: &Feature, state: &mut State) -> Result<(), String> {
    match &f.kind {
        FeatureKind::Sketch { plane, sketch } => {
            // (Where it was last, if that is known: `sync_converted` tells.)
            let fr = match sketch.last_plane {
                Some(f) if sketch.plane_lost => f,
                _ if sketch.plane_lost => return Err(LOST.into()),
                _ => plane_frame(doc, state, plane)?,
            };
            state.frames.insert(f.id, fr);
            Ok(())
        }
        FeatureKind::RefPlane { base, offset, flip } => {
            let fr = plane_frame(doc, state, base)?;
            let fr = fr.offset(if *flip { -offset } else { *offset });
            state.frames.insert(f.id, fr);
            Ok(())
        }
        FeatureKind::Extrude { sketch, cut, params } => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            let (pend, pdir2) = if params.end == EndCondition::ThroughAllBoth { (EndCondition::ThroughAll, Some((EndCondition::ThroughAll, 0.0))) } else { (params.end, params.dir2) };
            // From: another plane beside the sketch's, or the height of a vertex.
            let raised = match &params.from {
                None => 0.0,
                Some(UpTo::Vertex(edge, spot)) => (resolve_vertex(state, edge, *spot)? - frame.origin).dot(frame.normal()),
                Some(UpTo::Surface(p)) => {
                    let pf = plane_frame(doc, state, p)?;
                    if pf.normal().cross(frame.normal()).length() > 1e-6 {
                        return Err("The plane or face to extrude from must be parallel to the sketch.".into());
                    }
                    (pf.origin - frame.origin).dot(frame.normal())
                }
                Some(UpTo::Body(_)) => return Err("Select a plane, a flat face or a vertex to extrude from.".into()),
            };
            let frame = frame.offset(params.start_offset + raised);
            let mut regions = prof::span("extrude: contours", || profile_regions(s, &params.contours))?;
            if let Some(t) = params.thin {
                regions = thin_regions(s, regions, &t)?;
            }
            if regions.is_empty() {
                if side_by_side(s) {
                    return Err(SIDE_BY_SIDE.into());
                }
                return Err("The sketch has no closed contours. Turn on Thin Feature to extrude an open one.".into());
            }
            prof::span("extrude: contours that cross", || crosses_itself(&regions))?;
            let n = frame.normal();
            let base_dir = if *cut { -n } else { n };
            let dir = if params.reverse { -base_dir } else { base_dir };
            let big = through_len(state, sketch_extent(s, &frame));
            // Extent along `dir`: [start, end], and a plane to stop at.
            // (and one for Direction 2).
            let (mut stop, mut stop2): (Option<Stop>, Option<Stop>) = (None, None);
            // Through All: a boss ends with the model. A cut goes far past it,
            // so that its copies in a pattern or mirror go through wherever
            // they are, and is shown as long as the model is.
            let both = matches!(pdir2, Some((EndCondition::ThroughAll, _)));
            let (mut ahead, mut behind_by) = (0.0, 0.0);
            if pend == EndCondition::ThroughAll {
                ahead = model_reach(state, frame.origin, dir);
            }
            if both {
                behind_by = model_reach(state, frame.origin, -dir);
            }
            if pend == EndCondition::ThroughAll && ahead + behind_by == 0.0 {
                // Nothing there to go through: about as long as the sketch is wide.
                ahead = s.bounds().map_or(10.0, |(lo, hi)| (hi - lo).length().max(1.0));
            }
            let end = match pend {
                EndCondition::Blind => params.depth,
                EndCondition::ThroughAll if *cut => big,
                EndCondition::ThroughAll => ahead,
                EndCondition::MidPlane => params.depth / 2.0,
                // As far as can be, and cut back below.
                EndCondition::UpToNext | EndCondition::UpToBody => big,
                EndCondition::ThroughAllBoth => unreachable!(),
                EndCondition::UpToVertex => {
                    let Some(UpTo::Vertex(edge, spot)) = params.up_to else { return Err("Select the vertex to extrude up to.".into()) };
                    let v = resolve_vertex(state, &edge, spot)?;
                    let t = (v - frame.origin).dot(dir) - params.up_to_offset;
                    if t < 1e-6 {
                        return Err(behind());
                    }
                    t
                }
                EndCondition::UpToSurface | EndCondition::OffsetFromSurface => {
                    let Some(UpTo::Surface(p)) = params.up_to else { return Err("Select the face or plane to extrude up to.".into()) };
                    match stop_at(doc, state, &p, (params.short_of(0), params.translate[0]), &regions, &frame, dir, big)? {
                        Stop::At(t) if t < 1e-6 => return Err(behind()),
                        Stop::At(t) => t,
                        s => {
                            stop = Some(s);
                            big
                        }
                    }
                }
            };
            let start = match (pend, pdir2) {
                (EndCondition::MidPlane, _) => -params.depth / 2.0,
                (_, Some((EndCondition::ThroughAll, _))) if *cut => -big,
                (_, Some((EndCondition::ThroughAll, _))) => -behind_by,
                (_, Some((EndCondition::UpToVertex, _))) => {
                    let Some(UpTo::Vertex(edge, spot)) = &params.up_to2 else { return Err("Select the vertex Direction 2 ends at.".into()) };
                    let t = (resolve_vertex(state, edge, *spot)? - frame.origin).dot(dir);
                    if t > -1e-6 {
                        return Err("The vertex Direction 2 ends at lies on the side of Direction 1.".into());
                    }
                    t
                }
                (_, Some((EndCondition::UpToSurface | EndCondition::OffsetFromSurface, _))) => {
                    let Some(UpTo::Surface(p)) = &params.up_to2 else { return Err("Select the face or plane Direction 2 ends at.".into()) };
                    match stop_at(doc, state, p, (params.short_of(1), params.translate[1]), &regions, &frame, -dir, big)? {
                        Stop::At(t) if t < 1e-6 => return Err("The surface Direction 2 ends at lies on the side of Direction 1.".into()),
                        Stop::At(t) => -t,
                        s => {
                            stop2 = Some(s);
                            -big
                        }
                    }
                }
                (_, Some((_, d2))) => -d2,
                _ => 0.0,
            };
            if end - start < 1e-9 {
                return Err("Depth must be greater than zero".into());
            }
            let make = |start: f64, end: f64| -> Result<Vec<Solid>, String> {
                let mut tool = vec![];
                for r in &regions {
                    if params.draft_deg == 0.0 {
                        let edges = region_edges(r, &frame, dir * start)?;
                        tool.push(Solid::extrude(&edges, k(dir * (end - start))).map_err(|e| format!("{e:?}"))?);
                    } else {
                        // Each side tapers away from the sketch plane.
                        if end > 1e-9 {
                            tool.extend(drafted(r, &frame, dir * end, params)?);
                        }
                        if start < -1e-9 {
                            tool.extend(drafted(r, &frame, dir * start, params)?);
                        }
                    }
                }
                // Cap ends: the wall closed at both ends.
                if let (Some(cap), Some(_), false) = (params.cap, &params.thin, *cut) {
                    if params.draft_deg != 0.0 || cap <= 0.0 || 2.0 * cap >= end - start {
                        return Err("Cap ends needs a thickness less than half the depth, and no draft.".into());
                    }
                    for r in regions.iter().filter(|r| !r.holes.is_empty()) {
                        let edges = region_edges(&Region { outer: r.outer.clone(), holes: vec![] }, &frame, dir * start)?;
                        let lid = Solid::extrude(&edges, k(dir * cap)).map_err(|e| format!("{e:?}"))?;
                        tool.push(lid.clone().translate(k(dir * (end - start - cap))));
                        tool.push(lid);
                    }
                }
                Ok(tool)
            };
            let shown = if *cut && (both || pend == EndCondition::ThroughAll) {
                let more = past(ahead + behind_by);
                let by = |t: f64| if t > 0.0 { t + more } else { 0.0 };
                let a = if both { -by(behind_by) } else { start };
                let b = if pend == EndCondition::ThroughAll { by(ahead) } else { end };
                (b - a > 1e-9 && stop.is_none() && stop2.is_none()).then(|| make(a, b).and_then(|t| if t.len() <= 50 { one_tool(t, &regions) } else { Ok(t) })).transpose()?
            } else {
                None
            };
            // Each direction is cut back at its own surface, and only there.
            let halves = (stop.is_some() || stop2.is_some()) && start < -1e-9;
            let mut tool = if halves {
                if params.cap.is_some() && params.thin.is_some() && !*cut {
                    return Err("Cap ends needs both directions to end parallel to the sketch.".into());
                }
                let mut both = vec![];
                if end > 1e-9 {
                    let t = make(0.0, end)?;
                    both.extend(match &stop { Some(s) => s.trim(t, frame.origin, dir, big)?, None => t });
                }
                let t = make(start, 0.0)?;
                both.extend(match &stop2 { Some(s) => s.trim(t, frame.origin, -dir, big)?, None => t });
                one_tool(both, &regions)?
            } else {
                let t = match (prof::span("extrude: a solid for each contour", || make(start, end)), &shown) {
                    (Ok(t), _) => prof::span("extrude: the solids joined", || one_tool(t, &regions))?,
                    // A taper that closes before the far end.
                    (Err(_), Some(s)) => one_tool(s.clone(), &regions)?,
                    (Err(e), None) => return Err(e),
                };
                match &stop { Some(s) => s.trim(t, frame.origin, dir, big)?, None => t }
            };
            if matches!(pend, EndCondition::UpToNext | EndCondition::UpToBody) {
                let only = match (pend, &params.up_to) {
                    (EndCondition::UpToBody, Some(UpTo::Body(m))) => Some(marked(state, std::slice::from_ref(m))?[0]),
                    (EndCondition::UpToBody, _) => return Err("Select the body to extrude up to.".into()),
                    _ => None,
                };
                tool = up_to_next(state, &tool, frame.origin, dir, big, *cut, only)?;
            }
            let op = if *cut {
                if params.flip_side { Op::Intersect } else { Op::Cut }
            } else {
                Op::Add
            };
            if op == Op::Add && !params.merge {
                state.body.extend(tool.iter().cloned());
            } else {
                prof::span("extrude: joined with or cut from the bodies", || apply_to(state, &tool, op))?;
            }
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
            if let Some(s) = shown {
                state.shown.insert(f.id, Rc::new(s));
            }
            Ok(())
        }
        FeatureKind::Revolve { sketch, cut, angle_deg, axis, reverse, mid_plane, edge_axis, more } => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            // The axis: a model edge or reference axis, else a line of the sketch.
            let (pa, ax, closed) = match edge_axis {
                Some(r) => {
                    let (o, dir) = resolve_axis(doc, state, r)?;
                    // Where the axis crosses the sketch plane, to close the profile on.
                    let (a2, b2) = (frame.to_local(o), frame.to_local(o + dir));
                    (o, dir, closed_on_axis(s, a2, b2, None))
                }
                None => {
                    let axis_e = axis.filter(|e| s.entities.get(*e).is_some_and(|x| !x.deleted)).or_else(|| s.first_centerline()).ok_or("Select an axis of revolution: a centerline, a line or a model edge.")?;
                    let (a, b) = s.line_points(axis_e).ok_or("The axis of revolution must be a line.")?;
                    let (pa, pb) = (frame.to_world(s.p(a)), frame.to_world(s.p(b)));
                    (pa, (pb - pa).try_normalize().ok_or("The axis line has no length.")?, closed_on_axis(s, s.p(a), s.p(b), Some(axis_e)))
                }
            };
            // A thin feature is a wall along the sketch, open or closed.
            let regions = match more.thin {
                Some(t) => thin_regions(s, profile_regions(s, &more.contours)?, &t)?,
                None => profile_regions(closed.as_ref().unwrap_or(s), &more.contours)?,
            };
            if regions.is_empty() {
                return Err(open_ends_message(s));
            }
            crosses_itself(&regions)?;
            // Direction 2 adds an angle the other way, so it starts back by it.
            // Up To Vertex and Up To Surface: the angle to there, the way it turns.
            let side = {
                let c = s.bounds().map_or(frame.origin, |(lo, hi)| frame.to_world((lo + hi) / 2.0)) - pa;
                (c - ax * c.dot(ax)).try_normalize().unwrap_or_else(|| ax.cross(frame.normal()).normalize_or(DVec3::X))
            };
            let up_to = |i: usize, turn: f64| -> Result<Option<f64>, String> {
                let angle = |v: DVec3| {
                    let a = v.dot(ax.cross(side)).atan2(v.dot(side)) * turn;
                    if a < 1e-7 { a + std::f64::consts::TAU } else { a }
                };
                match (more.ends[i], &more.up_to[i]) {
                    (RevolveEnd::Blind, _) => Ok(None),
                    (RevolveEnd::UpToVertex, Some(UpTo::Vertex(e, spot))) => {
                        let v = resolve_vertex(state, e, *spot)? - pa;
                        let v = v - ax * v.dot(ax);
                        if v.length() < 1e-7 {
                            return Err("The vertex lies on the axis of revolution.".into());
                        }
                        Ok(Some(angle(v)))
                    }
                    (RevolveEnd::UpToSurface, Some(UpTo::Surface(p))) => {
                        let f = plane_frame(doc, state, p)?;
                        let n = f.normal();
                        if n.dot(ax).abs() > 1e-6 || (pa - f.origin).dot(n).abs() > 1e-5 {
                            return Err("The surface to revolve up to must go through the axis of revolution.".into());
                        }
                        let v = n.cross(ax);
                        Ok(Some(angle(v).min(angle(-v))))
                    }
                    (RevolveEnd::UpToVertex, _) => Err("Select the vertex to revolve up to.".into()),
                    (RevolveEnd::UpToSurface, _) => Err("Select the plane or flat face to revolve up to.".into()),
                }
            };
            let way = if *reverse { -1.0 } else { 1.0 };
            let first = if *mid_plane { None } else { up_to(0, way)? }.unwrap_or(angle_deg.to_radians());
            let back = if *mid_plane || more.angle2_deg.is_none() { 0.0 } else { up_to(1, -way)?.unwrap_or(more.angle2_deg.unwrap_or(0.0).max(0.0).to_radians()) };
            let mut ang = (first + back).clamp(1e-4, std::f64::consts::TAU);
            if *reverse {
                ang = -ang;
            }
            let start = if *mid_plane && ang.abs() < std::f64::consts::TAU - 1e-9 { -ang / 2.0 } else if *reverse { back } else { -back };
            let mut tool = vec![];
            for r in &regions {
                let mut edges = region_edges(r, &frame, DVec3::ZERO)?;
                if start.abs() > 1e-12 && ang.abs() < std::f64::consts::TAU - 1e-9 {
                    edges = edges.into_iter().map(|e| e.rotate(k(pa), k(ax), start)).collect();
                }
                tool.push(Solid::revolve(&edges, k(pa), k(ax), ang).map_err(|e| format!("{e:?}"))?);
            }
            let tool = one_tool(tool, &regions)?;
            let op = if *cut { Op::Cut } else { Op::Add };
            apply_to(state, &tool, op)?;
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
            Ok(())
        }
        FeatureKind::Hole { sketch, params } => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            let n = frame.normal();
            let pts: Vec<DVec3> = s
                .live_entities()
                .filter_map(|(_, e)| match e.kind {
                    EntityKind::Point { p } if !e.construction => Some(frame.to_world(s.p(p))),
                    _ => None,
                })
                .collect();
            if pts.is_empty() {
                return Err("Place at least one hole position (sketch point)".into());
            }
            let depth = if params.through_all || params.up_to_next { through_len(state, sketch_extent(s, &frame)) } else { params.depth };
            let r = params.bore() / 2.0;
            let head = (params.cbore_diameter + params.clearance) / 2.0;
            if !(r > 1e-4 && head > 1e-4) {
                return Err("The clearance leaves nothing of the hole.".into());
            }
            let eps = 0.01;
            // Round, or round with a roof that prints without support.
            let bar = |r: f64, top: DVec3, by: f64| -> Result<Solid, String> {
                match &params.teardrop {
                    Some(t) => teardrop(r, t, top, -n, by),
                    None => Ok(Solid::cylinder(r, k(-n * by)).translate(k(top))),
                }
            };
            let make = |depth: f64| -> Result<Vec<Solid>, String> {
                let mut tool = vec![];
                for &p in &pts {
                    let top = p + n * eps;
                    let mut parts = vec![bar(r, top, depth + eps)?];
                    if params.drill_tip && params.teardrop.is_none() && !params.through_all && !params.up_to_next {
                        // 118 degree point
                        let h = r / 59f64.to_radians().tan();
                        parts.push(Solid::cone(r, 0.0, k(-n * h)).translate(k(p - n * depth)));
                    }
                    match params.kind {
                        HoleType::Simple => {}
                        HoleType::Counterbore => {
                            parts.push(bar(head, top, params.cbore_depth + params.head_clearance + eps)?);
                        }
                        HoleType::Countersink => {
                            let rc = params.csk_diameter / 2.0;
                            if rc > r {
                                let h = (rc - r) / (params.csk_angle_deg.to_radians() / 2.0).tan();
                                // cone: base radius at origin, apex direction along height vector
                                parts.push(Solid::cone(rc, r, k(-n * h)).translate(k(p)));
                            }
                        }
                    }
                    // Up To Next: no further than the first wall goes.
                    let mut whole = union_all(parts)?;
                    let mut end = None;
                    if params.up_to_next {
                        whole = up_to_next(state, &whole, p, -n, depth, true, None)?;
                    }
                    // Countersinks where it goes in, and where it comes out.
                    if params.far_csk.is_some() {
                        let axis: Vec<Solid> = vec![Solid::cylinder((r * 0.01).max(1e-3), k(-n * depth)).translate(k(p))];
                        let first = up_to_next(state, &axis, p, -n, depth, true, None).map_err(|_| "A far side countersink needs a wall that the hole goes through.")?;
                        end = first.iter().map(|s| { let [a, b] = s.bounding_box(); (d(a) + d(b)) / 2.0 }).map(|c| (c - p).dot(-n) * 2.0).fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.max(t))));
                    }
                    for (csk, at, way) in [(params.near_csk, Some(0.0), -n), (params.far_csk, end, n)] {
                        let (Some([dia, angle]), Some(at)) = (csk, at) else { continue };
                        // On a counterbore, where the head goes in.
                        let r = if way == -n && params.kind == HoleType::Counterbore { head } else { r };
                        let rc = dia / 2.0;
                        if rc > r {
                            let h = (rc - r) / (angle.to_radians() / 2.0).tan();
                            whole.push(Solid::cone(rc, r, k(way * h)).translate(k(p - n * at)));
                        }
                    }
                    tool.extend(union_all(whole)?);
                }
                Ok(tool)
            };
            let tool = union_all(make(depth)?)?;
            if params.through_all && !params.up_to_next {
                let deepest = if params.kind == HoleType::Counterbore { params.cbore_depth } else { 0.0 };
                let t = model_reach(state, frame.origin, -n).max(deepest).max(params.diameter);
                let s = make(t + past(t))?;
                state.shown.insert(f.id, Rc::new(s));
            }
            apply_to(state, &tool, Op::Cut)?;
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op: Op::Cut }));
            Ok(())
        }
        FeatureKind::Fillet { radius, edges, faces, .. } | FeatureKind::Chamfer { distance: radius, edges, faces, .. } => {
            if let FeatureKind::Chamfer { more, .. } = &f.kind {
                if more.kind == ChamferKind::Vertex {
                    return corner_off(state, f.id, more, [*radius, more.second, more.third]);
                }
            }
            if edges.is_empty() && faces.is_empty() {
                return Err("Select edges or faces".into());
            }
            // Radii of their own, or a variable size, on solids.
            if let FeatureKind::Fillet { more, .. } = &f.kind {
                if more.kind != FilletKind::Constant {
                    return face_fillet(state, *radius, faces, more);
                }
                if !more.is_plain() && state.surf.is_empty() {
                    return fillet_sizes(state, *radius, edges, faces, more);
                }
            }
            let groups = resolve_edges(state, edges, faces)?;
            let is_fillet = matches!(f.kind, FeatureKind::Fillet { .. });
            let chamfer = match &f.kind {
                FeatureKind::Chamfer { more, .. } if more.kind != ChamferKind::Distance => Some(*more),
                _ => None,
            };
            for (si, eis) in groups {
                if let Some(i) = si.checked_sub(state.body.len()) {
                    let sheet = &state.surf[i];
                    let chosen: Vec<&Edge> = sheet.iter_edge().enumerate().filter(|(i, _)| eis.contains(i)).map(|(_, e)| e).collect();
                    state.surf[i] = sheet.surface_fillet(*radius, !is_fillet, chosen).map_err(|e| format!("{e:?}"))?;
                    continue;
                }
                if let Some(m) = chamfer.filter(|m| m.kind == ChamferKind::AngleDistance) {
                    let angle = if m.second > 0.0 { m.second } else { 45.0 };
                    if !(0.5..89.5).contains(&angle) {
                        return Err("The chamfer angle must be between 0.5° and 89.5°.".into());
                    }
                }
                let round = |solid: &Solid, chosen: Vec<&Edge>| match chamfer {
                    _ if is_fillet => prof::span("OCCT fillet", || solid.fillet_edges(*radius, chosen)),
                    // The plain chamfer, or else the same with both distances
                    // given against a face: another way through OCCT, which
                    // gets round concave corners of curves (letters) the
                    // first cannot.
                    None => prof::span("OCCT chamfer", || solid.chamfer_edges(*radius, chosen.clone()).or_else(|_| solid.chamfer_edges_two(*radius, *radius, false, false, chosen))),
                    Some(m) if m.kind == ChamferKind::AngleDistance => solid.chamfer_edges_two(*radius, (if m.second > 0.0 { m.second } else { 45.0 }).to_radians(), true, m.flip, chosen),
                    Some(m) => solid.chamfer_edges_two(*radius, if m.second > 0.0 { m.second } else { *radius }, false, m.flip, chosen),
                };
                let solid = &state.body[si];
                let chosen: Vec<&Edge> = solid.iter_edge().enumerate().filter(|(i, _)| eis.contains(i)).map(|(_, e)| e).collect();
                let res = match round(solid, chosen.clone()) {
                    Ok(done) => Ok(done),
                    // OCCT can fail on many edges at once where it manages
                    // them chain by chain (the tops of letters, say).
                    Err(e) => by_chains(solid, &chosen, &round).ok_or(e),
                };
                let made = sound(res.map_err(|e| format!("{e:?}"))?, if is_fillet { "fillet" } else { "chamfer" })?;
                state.body[si] = made;
            }
            Ok(())
        }
        FeatureKind::Shell { thickness, faces, outward, thick } => {
            if state.body.is_empty() && state.surf.is_empty() {
                return Err("there is no body to shell".into());
            }
            let finfo = faces_of(state.all());
            let mut per: HashMap<usize, Vec<u64>> = HashMap::new();
            for r in faces {
                let fi = resolve_face(&finfo, r).ok_or("A referenced face no longer exists. Edit the feature and reselect it.")?;
                per.entry(fi.solid).or_default().push(fi.id);
            }
            // A surface becomes a solid, without the faces that were picked.
            let n = state.body.len();
            let (mut made, mut old) = (vec![], vec![]);
            for (i, ids) in per.iter().filter(|x| *x.0 >= n) {
                for left in state.surf[i - n].without_faces(ids).map_err(|_| "Nothing is left of the surface.")? {
                    made.extend(left.thicken(if *outward { thickness.abs() } else { -thickness.abs() }).map_err(|_| "The surface cannot be shelled by this thickness.")?.into_iter().filter(|s| s.is_closed()));
                }
                old.push(i - n);
            }
            if !old.is_empty() {
                let mut i = 0;
                state.surf.retain(|_| {
                    i += 1;
                    !old.contains(&(i - 1))
                });
                if per.len() == old.len() {
                    state.body.extend(made);
                    return Ok(());
                }
            }
            for si in 0..state.body.len() {
                let ids = per.get(&si).cloned().unwrap_or_default();
                if faces.is_empty() || !ids.is_empty() {
                    let solid = &state.body[si];
                    let open: Vec<_> = solid.iter_face().filter(|x| ids.contains(&x.id())).collect();
                    let mut made = shelled(solid, &open, thickness.abs(), *outward)?;
                    // Multi-thickness Faces: the far side of their walls is
                    // moved on to where it should be.
                    for (r, t) in thick {
                        let Some(fi) = resolve_face(&finfo, r).filter(|f| f.solid == si) else { continue };
                        if ids.contains(&fi.id) {
                            return Err("A face cannot be removed and have a thickness of its own.".into());
                        }
                        let face = solid.iter_face().find(|x| x.id() == fi.id).ok_or("A face with a thickness of its own no longer exists.")?;
                        made = wall_of(&made, face, thickness.abs(), t.abs(), *outward)?;
                    }
                    state.body[si] = made;
                }
            }
            state.body.extend(made);
            Ok(())
        }
        FeatureKind::Extra(e) => extra::apply(doc, f, e, state),
        FeatureKind::Helix { sketch, pitch, revolutions, start_deg, reverse, clockwise } => {
            let (s, frame) = get_sketch(doc, state, *sketch)?;
            let circles: Vec<(DVec2, f64)> = s
                .live_entities()
                .filter_map(|(_, e)| match e.kind {
                    EntityKind::Circle { center, radius } if !e.construction => Some((s.p(center), radius)),
                    _ => None,
                })
                .collect();
            let [(center, radius)] = circles[..] else { return Err("The helix sketch must hold exactly one circle.".into()) };
            if *pitch <= 1e-6 || *revolutions <= 1e-6 {
                return Err("Pitch and revolutions must be greater than zero.".into());
            }
            let axis = if *reverse { -frame.normal() } else { frame.normal() };
            let t = start_deg.to_radians();
            let x = frame.x * t.cos() + frame.y * t.sin();
            let o = frame.to_world(center);
            let mut e = helix_edges(radius, *pitch, *revolutions, axis, x, o)?;
            // OpenCascade's helix is right-handed (counter-clockwise going up).
            if *clockwise {
                e = e.into_iter().map(|e| e.mirror(k(o), k(axis.cross(x)))).collect();
            }
            state.paths.insert(f.id, e);
            Ok(())
        }
        FeatureKind::Sweep { profile: prof, path, cut, more } => {
            let tool = sweep::build(doc, state, *prof, *path, more)?;
            let op = if *cut { Op::Cut } else { Op::Add };
            apply_to(state, &tool, op)?;
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
            Ok(())
        }
        FeatureKind::Loft { sketches, cut, ruled, more } => {
            if sketches.len() < 2 {
                return Err("Select at least two profiles.".into());
            }
            if loft::needed(doc, state, sketches, more)? {
                let tool = vec![loft::build(doc, state, sketches, *ruled, more)?];
                let op = if *cut { Op::Cut } else { Op::Add };
                apply_to(state, &tool, op)?;
                state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
                return Ok(());
            }
            let mut sections: Vec<Vec<Edge>> = vec![];
            // The last closed spline section, as matched: its points, middle and turn.
            let mut last: Option<(Vec<DVec3>, DVec3, DVec3)> = None;
            for id in sketches {
                let (s, frame) = get_sketch(doc, state, *id)?;
                let regions = profile::regions(s);
                let [r] = &regions[..] else { return Err("Each loft profile must be one closed contour.".into()) };
                if !r.holes.is_empty() {
                    return Err("Loft profiles cannot have holes yet.".into());
                }
                if let [Seg::Spline { pts, closed: true }] = &r.outer[..] {
                    let ring = loft_ring(pts.iter().map(|p| frame.to_world(*p)).collect(), last.as_ref());
                    // In four smooth pieces, cut at the same places of every
                    // section: OCCT's smooth loft through sections of one
                    // closed curve each swells between them, through
                    // sections of matching pieces it does not.
                    let ring_pts: Vec<cadrum::DVec3> = ring.0.iter().map(|p| k(*p)).collect();
                    let q = ring_pts.len() / 4;
                    let mut edges = vec![];
                    for piece in 0..4 {
                        let part: Vec<cadrum::DVec3> = (piece * q..=(piece + 1) * q).map(|i| ring_pts[i % ring_pts.len()]).collect();
                        edges.push(Edge::bspline(&part, BSplineEnd::NotAKnot).map_err(|e| format!("{e:?}"))?);
                    }
                    sections.push(edges);
                    last = Some(ring);
                    continue;
                }
                sections.push(r.outer.iter().map(|s| seg_edges(s, &frame, DVec3::ZERO)).collect::<Result<_, _>>()?);
            }
            let solid = Solid::loft(sections.iter().map(|s| s.iter()), *ruled).map_err(|e| format!("{e:?}"))?;
            let tool = vec![solid];
            let op = if *cut { Op::Cut } else { Op::Add };
            apply_to(state, &tool, op)?;
            state.tools.insert(f.id, Rc::new(Tool { solids: tool, op }));
            Ok(())
        }
        FeatureKind::CopyBody { bodies, copy, count, delta, origin, angles_deg } => {
            if bodies.is_empty() {
                return Err("Select the bodies to move or copy.".into());
            }
            if !*copy && *delta == DVec3::ZERO && *angles_deg == DVec3::ZERO {
                return Err("Enter a distance or an angle.".into());
            }
            let chosen = marked(state, bodies)?;
            let place = |s: &Solid, step: f64| {
                let mut t = s.clone();
                for (axis, angle) in [(DVec3::X, angles_deg.x), (DVec3::Y, angles_deg.y), (DVec3::Z, angles_deg.z)] {
                    if angle != 0.0 {
                        t = t.rotate(k(*origin), k(axis), (angle * step).to_radians());
                    }
                }
                t.translate(k(*delta * step))
            };
            let mut made = vec![];
            // Sheet metal goes along, so that it can still be unbent.
            let carried: Vec<sheet::Sheet> = state.sheets.iter().filter(|s| s.body(state).is_some_and(|b| chosen.contains(&b))).cloned().collect();
            let along = |p: DVec3, step: f64, dir: bool| {
                let mut q = if dir { p } else { p - *origin };
                for (axis, angle) in [(DVec3::X, angles_deg.x), (DVec3::Y, angles_deg.y), (DVec3::Z, angles_deg.z)] {
                    q = glam::DQuat::from_axis_angle(axis, (angle * step).to_radians()) * q;
                }
                if dir { q } else { q + *origin + *delta * step }
            };
            if !*copy {
                for s in state.sheets.iter_mut().filter(|s| carried.iter().any(|c| c.same(s))) {
                    s.carry(&|p, dir| along(p, 1.0, dir));
                }
            } else {
                for n in 1..=(*count).max(1) {
                    for c in &carried {
                        let mut s = c.clone();
                        s.carry(&|p, dir| along(p, n as f64, dir));
                        state.sheets.push(s);
                    }
                }
            }
            if *copy {
                for n in 1..=(*count).max(1) {
                    for i in &chosen {
                        made.push(place(&state.body[*i], n as f64));
                    }
                }
                // Copies stay separate bodies, even where they touch.
                state.body.extend(made.iter().cloned());
            } else {
                for i in &chosen {
                    let t = place(&state.body[*i], 1.0);
                    state.body[*i] = t.clone();
                    made.push(t);
                }
            }
            state.tools.insert(f.id, Rc::new(Tool { solids: made, op: Op::Add }));
            Ok(())
        }
        FeatureKind::Split { tool, remove, marks } => {
            if state.body.is_empty() {
                return Err("There is no body to split.".into());
            }
            let before = state.body.len();
            for t in split_tools(doc, state, tool)? {
                let mut out = vec![];
                for b in std::mem::take(&mut state.body) {
                    let inside = bodies_of(Boolean::<Solid>::from(&b) * Boolean::<Solid>::from(&t))?;
                    let outside = bodies_of(Boolean::<Solid>::from(&b) - Boolean::<Solid>::from(&t))?;
                    if inside.is_empty() || outside.is_empty() {
                        out.push(b);
                        continue;
                    }
                    let total: f64 = inside.iter().chain(&outside).map(|s| s.volume()).sum();
                    if (total - b.volume()).abs() > 1e-4 * b.volume().abs().max(1.0) {
                        return Err("The body could not be split cleanly here.".into());
                    }
                    out.extend(cleaned(inside));
                    out.extend(cleaned(outside));
                }
                state.body = out;
            }
            if state.body.len() == before {
                return Err("The split does not pass through the body.".into());
            }
            let pieces: Vec<(DVec3, f64)> = state.body.iter().map(|s| (d(s.center()), s.volume())).collect();
            let gone = mendy_document::document::discarded(remove, marks, &pieces);
            state.split.insert(f.id, pieces);
            let mut i = 0;
            state.body.retain(|_| {
                i += 1;
                !gone.contains(&(i - 1))
            });
            if state.body.is_empty() {
                return Err("Keep at least one body.".into());
            }
            Ok(())
        }
        FeatureKind::Mirror { features, plane, alone, bodies, more } => {
            let fr = plane_frame(doc, state, plane)?;
            let (o, nrm) = (k(fr.origin), k(fr.normal()));
            // What it makes of one solid: its image in the plane; with a
            // second plane, its image in that one, and that of the image.
            let second = more.second.as_ref().map(|p| plane_frame(doc, state, p)).transpose()?.map(|f| (k(f.origin), k(f.normal())));
            let images = |s: &Solid| -> Vec<Solid> {
                let one = s.clone().mirror(o, nrm);
                match second {
                    Some((p, n)) if more.seed_only => vec![one, s.clone().mirror(p, n)],
                    Some((p, n)) => vec![s.clone().mirror(p, n), one.clone().mirror(p, n), one],
                    None => vec![one],
                }
            };
            // Bodies to Mirror: copies of them, joined to what they touch
            // unless Merge solids is off.
            let picked: Vec<Solid> = marked(state, bodies)?.into_iter().flat_map(|i| images(&state.body[i])).collect();
            if features.is_empty() && !bodies.is_empty() {
                apply_to(state, &picked, Op::Add)?;
                state.tools.insert(f.id, Rc::new(Tool { solids: picked, op: Op::Add }));
                return Ok(());
            }
            if features.is_empty() && *alone {
                // The opposite hand: each body, sheet and surface turned over
                // where it was, nothing kept of it as it was.
                for s in state.body.iter_mut().chain(state.surf.iter_mut()) {
                    *s = s.clone().mirror(o, nrm);
                }
                let (c, n) = (fr.origin, fr.normal());
                let turn = |p: DVec3| p - n * 2.0 * (p - c).dot(n);
                state.info.iter_mut().chain(state.surf_info.iter_mut()).for_each(|i| {
                    i.center = turn(i.center);
                    i.home = turn(i.home);
                    i.feature = f.id;
                });
                state.sheets = state.sheets.iter().map(|s| s.mirrored(fr.origin, fr.normal())).collect();
                return Ok(());
            }
            if features.is_empty() {
                let mirrored: Vec<Solid> = state.body[state.apart..].iter().flat_map(images).collect();
                let sheets: Vec<Solid> = state.surf.iter().flat_map(images).collect();
                // All of the copy is shown, also what of it runs on in one
                // plane with the original.
                state.shown.insert(f.id, Rc::new(mirrored.iter().chain(&sheets).map(Solid::share).collect()));
                state.surf.extend(sheets);
                let metal: Vec<sheet::Sheet> = state.sheets.iter().map(|s| s.mirrored(fr.origin, fr.normal())).collect();
                apply_to(state, &mirrored, Op::Add)?;
                sheet::meet(state, metal);
                return Ok(());
            }
            let mut made: Vec<Solid> = vec![];
            let mut ops = vec![];
            let seen = shown_copies(state, features, images);
            for id in features {
                let tool = state.tools.get(id).cloned().ok_or("feature to mirror has no geometry")?;
                let m: Vec<Solid> = tool.solids.iter().flat_map(images).collect();
                made.extend(m.iter().cloned());
                ops.push(tool.op);
                apply_to(state, &m, tool.op)?;
            }
            if !picked.is_empty() {
                made.extend(picked.iter().cloned());
                ops.push(Op::Add);
                apply_to(state, &picked, Op::Add)?;
            }
            // Kept, to be mirrored or repeated in turn.
            if let Some(op) = ops.first().copied().filter(|op| ops.iter().all(|x| x == op)) {
                state.tools.insert(f.id, Rc::new(Tool { solids: made, op }));
                if let Some(s) = seen {
                    state.shown.insert(f.id, Rc::new(s));
                }
            } else {
                // Adding and cutting both: only to be shown.
                state.shown.insert(f.id, Rc::new(made));
            }
            Ok(())
        }
        FeatureKind::LinearPattern { features, dir, reverse, spacing, count, dir2, more } => {
            let (_, mut v) = resolve_axis(doc, state, dir)?;
            if *reverse {
                v = -v;
            }
            let middle = seed_middle(state, features, &marked(state, &more.bodies)?);
            let (mut offsets, mut places) = (vec![], vec![]);
            let s1 = match &more.reach[0] {
                Some(r) => reach_spacing(doc, state, r, v, *count, middle)?,
                None => *spacing,
            };
            let (v2, s2, c2) = match dir2 {
                Some((a, rev, s, c)) => {
                    let (_, mut w) = resolve_axis(doc, state, a)?;
                    if *rev {
                        w = -w;
                    }
                    let s = match &more.reach[1] {
                        Some(r) => reach_spacing(doc, state, r, w, *c, middle)?,
                        None => *s,
                    };
                    (w, s, (*c).max(1))
                }
                None => (DVec3::ZERO, 0.0, 1),
            };
            for i in 0..(*count).max(1) {
                for j in 0..c2 {
                    // Pattern seed only: Direction 2 repeats the seed alone.
                    if i == 0 && j == 0 || more.skip.contains(&(i, j)) || (more.seed_only && i > 0 && j > 0) {
                        continue;
                    }
                    // (Spacing that grows: by as much more at every step.)
                    let steps = |n: u32, s: f64, g: f64| s * n as f64 + g * (n as f64 * (n as f64 - 1.0) / 2.0);
                    let along = steps(i, s1, more.grow[0]);
                    let first = if more.vary.is_some() { DVec3::ZERO } else { v * along };
                    offsets.push(first + v2 * steps(j, s2, more.grow[1]));
                    places.push((along, [i, j]));
                }
            }
            if more.grow != [0.0; 2] && offsets.iter().any(|o| o.length() < 1e-6) && more.vary.is_none() {
                return Err("The spacing increments bring an instance back onto the seed.".into());
            }
            state.moves.insert(f.id, offsets.iter().map(|o| [DVec3::X, DVec3::Y, DVec3::Z, *o]).collect());
            if built_again(doc, features, more) {
                return pattern_built(doc, state, f.id, features, more, &places, |s, i| s.clone().translate(k(offsets[i])));
            }
            pattern(doc, state, f.id, features, &more.bodies, |s| offsets.iter().map(|o| s.clone().translate(k(*o))).collect())
        }
        FeatureKind::CircularPattern { features, axis, reverse, angle_deg, count, equal_spacing, more } => {
            let (o, mut ax) = resolve_axis(doc, state, axis)?;
            if *reverse {
                ax = -ax;
            }
            let c = (*count).max(1);
            let total = angle_deg.to_radians();
            let step = if *equal_spacing {
                if (angle_deg - 360.0).abs() < 1e-6 { total / c as f64 } else { total / (c.saturating_sub(1)).max(1) as f64 }
            } else {
                total
            };
            let more_each = |i: u32| more.grow[0].to_radians() * (i as f64 * (i as f64 - 1.0) / 2.0);
            let mut steps: Vec<(f64, [u32; 2])> = (1..c).filter(|i| !more.skip.contains(&(*i, 0))).map(|i| (step * i as f64 + more_each(i), [i, 0])).collect();
            // Direction 2: the other way round, or as Direction 1 when
            // symmetric.
            if let Some(r) = &more.round2 {
                let (a2, c2, eq2) = if r.symmetric { (*angle_deg, c, *equal_spacing) } else { (r.angle_deg, r.count.max(1), r.equal_spacing) };
                let total2 = a2.to_radians();
                let step2 = if eq2 {
                    if (a2 - 360.0).abs() < 1e-6 { total2 / c2 as f64 } else { total2 / (c2.saturating_sub(1)).max(1) as f64 }
                } else {
                    total2
                };
                steps.extend((1..c2).filter(|i| !more.skip.contains(&(*i, 1))).map(|i| (-step2 * i as f64 - more_each(i), [i, 0])));
            }
            // (Vary sketch: the dimension grows by the angle, nothing turns.)
            let places: Vec<(f64, [u32; 2])> = steps.iter().map(|s| (s.0.to_degrees(), s.1)).collect();
            let angles: Vec<f64> = steps.iter().map(|s| if more.vary.is_some() { 0.0 } else { s.0 }).collect();
            let turns = angles.iter().map(|a| {
                let q = glam::DQuat::from_axis_angle(ax.normalize_or(DVec3::Z), *a);
                [q * DVec3::X, q * DVec3::Y, q * DVec3::Z, o - q * o]
            });
            state.moves.insert(f.id, turns.collect());
            if built_again(doc, features, more) {
                return pattern_built(doc, state, f.id, features, more, &places, |s, i| s.clone().rotate(k(o), k(ax), angles[i]));
            }
            pattern(doc, state, f.id, features, &more.bodies, |s| angles.iter().map(|a| s.clone().rotate(k(o), k(ax), *a)).collect())
        }
    }
}

/// Does the feature end at something, so that a copy of it elsewhere may
/// have to end otherwise?
fn ends_at(f: &Feature) -> bool {
    matches!(&f.kind, FeatureKind::Extrude { params, .. } if matches!(params.end, EndCondition::UpToSurface | EndCondition::OffsetFromSurface | EndCondition::UpToVertex | EndCondition::UpToNext | EndCondition::UpToBody) || matches!(params.dir2, Some((EndCondition::UpToSurface | EndCondition::OffsetFromSurface | EndCondition::UpToVertex, _))))
}

/// Are the instances of a pattern to be built one by one, rather than copied?
fn built_again(doc: &Document, features: &[FeatureId], more: &PatternMore) -> bool {
    more.vary.is_some() || !more.dims.is_empty() || more.solve && features.iter().filter_map(|id| doc.get(*id)).any(ends_at)
}

/// A pattern whose instances are not all alike: each is the seed built again
/// with its own dimensions (Vary sketch, Instances to Vary), and where it
/// ends at something, built where it goes (Geometry pattern off). `places`:
/// how far each is along Direction 1, and which one it is in each direction.
fn pattern_built(doc: &Document, state: &mut State, own: FeatureId, features: &[FeatureId], more: &PatternMore, places: &[(f64, [u32; 2])], place: impl Fn(&Solid, usize) -> Solid) -> Result<(), String> {
    if features.is_empty() {
        return Err("Vary sketch and Instances to Vary need a feature to pattern.".into());
    }
    let copies: Vec<Solid> = marked(state, &more.bodies)?.into_iter().flat_map(|b| (0..places.len()).map(|i| place(&state.body[b], i)).collect::<Vec<_>>()).collect();
    let dims = doc.dims();
    let now = |key: &mendy_document::equation::DimKey| dims.iter().find(|d| d.key == *key).map(|d| d.value).ok_or("A dimension that varies no longer exists. Edit the pattern.");
    let moves = state.moves.get(&own).cloned().unwrap_or_default();
    let (mut made, mut ops): (Vec<Solid>, Vec<Op>) = (vec![], vec![]);
    for (i, (along, step)) in places.iter().enumerate() {
        let mut values = vec![];
        if let Some(key) = &more.vary {
            values.push((*key, now(key)? + along));
        }
        for (key, by) in &more.dims {
            values.push((*key, now(key)? + by[0] * step[0] as f64 + by[1] * step[1] as f64));
        }
        let which = if step[1] > 0 { format!("({}, {})", step[0] + 1, step[1] + 1) } else { format!("{}", step[0] + 1) };
        let varied = if values.is_empty() { doc.clone() } else { doc.varied(&values).map_err(|e| format!("Instance {which}: {e}"))? };
        let mut st = state.clone();
        for id in features {
            let seed = varied.get(*id).ok_or("feature to pattern has no geometry")?;
            let sketches = seed.kind.inputs();
            if !values.is_empty() {
                for s in &sketches {
                    if let Some(sk) = varied.get(*s).filter(|x| matches!(x.kind, FeatureKind::Sketch { .. })) {
                        apply_feature(&varied, sk, &mut st)?;
                    }
                }
            }
            // To end at what is there: its sketch goes there first.
            let there = more.solve && ends_at(seed);
            if let (true, Some([x, y, z, o])) = (there, moves.get(i)) {
                let turn = |p: DVec3| *x * p.x + *y * p.y + *z * p.z;
                for s in &sketches {
                    if let Some(f) = st.frames.get_mut(s) {
                        *f = Frame { origin: turn(f.origin) + *o, x: turn(f.x), y: turn(f.y) };
                    }
                }
            }
            if there || !values.is_empty() {
                apply_feature(&varied, seed, &mut st).map_err(|e| format!("Instance {which} cannot be built: {e}"))?;
            }
            let tool = st.tools.get(id).cloned().ok_or("feature to pattern has no geometry")?;
            let solids: Vec<Solid> = if there { tool.solids.clone() } else { tool.solids.iter().map(|s| place(s, i)).collect() };
            if tool.op == Op::Add && creates_body(seed) {
                state.body.extend(solids.iter().cloned());
            } else {
                apply_to(state, &solids, tool.op)?;
            }
            made.extend(solids);
            ops.push(tool.op);
        }
    }
    state.body.extend(copies);
    // Kept, to be mirrored or repeated in turn.
    if let Some(op) = ops.first().copied().filter(|op| ops.iter().all(|x| x == op)) {
        state.tools.insert(own, Rc::new(Tool { solids: made, op }));
    }
    Ok(())
}

/// From where to where a body goes along a direction.
fn span_along(s: &Solid, from: DVec3, dir: DVec3) -> (f64, f64) {
    s.iter_edge().flat_map(|e| e.approximation_segments(Tessellation { deflection_linear: 0.1, deflection_angular: 0.3, relative_linear: false })).map(|p| (d(p) - from).dot(dir)).fold((f64::MAX, f64::MIN), |(l, h), t| (l.min(t), h.max(t)))
}

fn behind() -> String {
    "The target lies behind the sketch. Reverse the direction.".into()
}

/// What an extrusion ends at.
enum Stop {
    /// This far along, square to it.
    At(f64),
    Plane(Frame),
    /// A cylinder or sphere, as the body it closes: ending where the
    /// extrusion comes out of it (`leaves`), or where it first meets it.
    Round { body: Solid, leaves: bool },
}

impl Stop {
    /// What is left of an extrusion (`tool`, `big` long, from the plane
    /// through `from`) that ends here.
    fn trim(&self, tool: Vec<Solid>, from: DVec3, dir: DVec3, big: f64) -> Result<Vec<Solid>, String> {
        let mut kept = vec![];
        match self {
            Stop::At(_) => return Ok(tool),
            Stop::Plane(pf) => {
                // Cut off everything beyond the target plane.
                let away = if pf.normal().dot(dir) > 0.0 { pf.normal() } else { -pf.normal() };
                let size = big * 2.0;
                let q = [DVec2::new(-size, -size), DVec2::new(size, -size), DVec2::new(size, size), DVec2::new(-size, size)];
                let edges = region_edges(&Region { outer: (0..4).map(|i| Seg::Line(q[i], q[(i + 1) % 4])).collect(), holes: vec![] }, pf, DVec3::ZERO)?;
                let beyond = Solid::extrude(&edges, k(away * size)).map_err(|e| format!("{e:?}"))?;
                for t in &tool {
                    kept.extend(bodies_of(Boolean::<Solid>::from(t) - Boolean::<Solid>::from(&beyond))?);
                }
            }
            Stop::Round { body, leaves } => {
                for t in &tool {
                    // The pieces outside: those that begin at the sketch, and
                    // those that come after the round body.
                    let out = bodies_of(Boolean::<Solid>::from(t) - Boolean::<Solid>::from(body))?;
                    let (first, after): (Vec<Solid>, Vec<Solid>) = out.into_iter().partition(|p| span_along(p, from, dir).0 < 1e-4);
                    if *leaves {
                        let rest = after.iter().fold(Boolean::<Solid>::from(t), |a, p| a - Boolean::<Solid>::from(p));
                        kept.extend(bodies_of(rest)?);
                    } else {
                        kept.extend(first);
                    }
                }
                if kept.iter().any(|p| span_along(p, from, dir).1 > big - 1.0) {
                    return Err("The surface does not stop all of the profile. Reverse the direction, or use another end condition.".into());
                }
            }
        }
        if kept.is_empty() { Err(behind()) } else { Ok(kept) }
    }
}

/// Up To Surface and Offset From Surface: where an extrusion of `regions`
/// along `dir` ends. `short`: this far short of the surface (beyond it when
/// less than 0), the surface grown or shrunk by that, or moved as it is.
#[allow(clippy::too_many_arguments)]
fn stop_at(doc: &Document, state: &State, p: &PlaneRef, (short, moved): (f64, bool), regions: &[Region], frame: &Frame, dir: DVec3, big: f64) -> Result<Stop, String> {
    let faces = match p {
        PlaneRef::Face(r) if r.normal.length_squared() < 0.5 => faces_like(state.all(), r),
        _ => vec![],
    };
    let round = match p {
        PlaneRef::Face(r) if !faces.is_empty() => resolve_face(&faces, r),
        _ => None,
    };
    let Some(f) = round else {
        let pf = plane_frame(doc, state, p)?;
        let across = pf.normal().dot(dir);
        if across.abs() < 1e-6 {
            return Err("The surface is parallel to the extrusion.".into());
        }
        // The stop moved back toward the sketch.
        let pf = if short == 0.0 {
            pf
        } else if moved {
            Frame { origin: pf.origin - dir * short, ..pf }
        } else {
            pf.offset(-short * across.signum())
        };
        return Ok(if pf.normal().cross(dir).length() < 1e-9 { Stop::At((pf.origin - frame.origin).dot(dir)) } else { Stop::Plane(pf) });
    };
    let (Some(radius), false) = (f.radius, f.cone) else { return Err("Select a plane, or a flat, cylindrical or spherical face.".into()) };
    // From the axis or the center to a point.
    let (o, axis) = match (f.ball, f.axis) {
        (Some(c), _) => (c, None),
        (_, Some((o, a))) => (o, Some(a.normalize())),
        _ => return Err("Select a plane, or a flat, cylindrical or spherical face.".into()),
    };
    if axis.is_some_and(|a| a.cross(dir).length() < 1e-6) {
        return Err("The surface is parallel to the extrusion.".into());
    }
    let out = |q: DVec3| { let v = q - o; axis.map_or(v, |a| v - a * a.dot(v)) };
    let mut from_mid: Vec<f64> = vec![];
    for r in regions {
        from_mid.extend(region_edges(r, frame, DVec3::ZERO)?.iter().flat_map(polyline).map(|q| out(q).length()));
    }
    let inside = from_mid.iter().all(|l| *l < radius + 1e-6);
    let outside = from_mid.iter().all(|l| *l > radius - 1e-6);
    // Only the far side of it is there (a groove, seen from its open side).
    let rim: Vec<f64> = state.all().get(f.solid).and_then(|s| s.iter_face().find(|x| x.id() == f.id)).map(|x| x.iter_edge().flat_map(polyline).map(|q| out(q).dot(dir) / radius).collect()).unwrap_or_default();
    let far = rim.iter().all(|x| *x > -1e-3) && rim.iter().any(|x| *x > 1e-3);
    let leaves = inside || far;
    if !leaves && !outside {
        return Err("The sketch crosses the surface to end at.".into());
    }
    let size = match (moved, leaves) {
        (true, _) => radius,
        (false, true) => radius - short,
        (false, false) => radius + short,
    };
    if size < 1e-6 {
        return Err("The offset distance is larger than the radius of the surface.".into());
    }
    let o = if moved { o - dir * short } else { o };
    // Moved past the sketch, there is nothing left to extrude.
    let shift = |l: f64| if leaves { l < size + 1e-6 } else { l > size - 1e-6 };
    if short > 0.0 && !moved && !(far && !inside) && !from_mid.iter().all(|l| shift(*l)) {
        return Err(behind());
    }
    let body = match axis {
        None => Solid::sphere(size).translate(k(o)),
        Some(a) => {
            let mid = o + a * a.dot(frame.origin - o);
            Solid::cylinder(size, k(a * big * 4.0)).translate(k(mid - a * big * 2.0))
        }
    };
    Ok(Stop::Round { body, leaves })
}

/// Up To Next, or Up To Body with `only` that one: of an extrusion that goes
/// far past everything, what lies before the first faces ahead (for a cut,
/// what it goes through first).
fn up_to_next(state: &State, tool: &[Solid], from: DVec3, dir: DVec3, big: f64, cut: bool, only: Option<usize>) -> Result<Vec<Solid>, String> {
    let bodies: Vec<&Solid> = state.body.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)).map(|x| x.1).collect();
    let none = || "There is nothing ahead for the extrusion to end at. Reverse the direction, or use another end condition.".to_string();
    if bodies.is_empty() {
        return Err(none());
    }
    let span = |s: &Solid| span_along(s, from, dir);
    let mut out = vec![];
    for t in tool {
        let start = span(t).0;
        let mut pieces = vec![];
        if cut {
            for b in &bodies {
                pieces.extend(bodies_of(Boolean::<Solid>::from(t) * Boolean::<Solid>::from(*b))?);
            }
        } else {
            let mut rest = Boolean::<Solid>::from(t);
            for b in &bodies {
                rest = rest - Boolean::<Solid>::from(*b);
            }
            pieces = bodies_of(rest)?;
        }
        let spans: Vec<(f64, f64)> = pieces.iter().map(span).collect();
        // A cut may begin some way before the body.
        let first = if cut { spans.iter().map(|s| s.0).fold(f64::MAX, f64::min) } else { start };
        for (p, s) in pieces.into_iter().zip(spans) {
            if s.0 > first + 1e-4 {
                continue;
            }
            // Part of the profile goes past everything.
            if s.1 > big - 1.0 {
                return Err("The faces ahead do not stop all of the profile. Use another end condition.".into());
            }
            out.push(p);
        }
    }
    if out.is_empty() { Err(none()) } else { Ok(out) }
}

/// Chamfer, Vertex: the corner where three straight edges meet cut off by the
/// plane through a point on each.
fn corner_off(state: &mut State, own: FeatureId, more: &ChamferMore, by: [f64; 3]) -> Result<(), String> {
    let (e, spot) = more.vertex.as_ref().ok_or("Select a vertex: click an edge near its end.")?;
    let v = resolve_vertex(state, e, *spot)?;
    let si = *resolve_edges(state, std::slice::from_ref(e), &[])?.keys().next().ok_or("The vertex no longer exists.")?;
    let body = state.body.get(si).ok_or("Select a vertex of a solid body.")?;
    let mut ways: Vec<(DVec3, f64)> = vec![];
    for e in body.iter_edge() {
        let (a, b) = (d(e.start_point()), d(e.end_point()));
        let other = if a.distance(v) < 1e-6 { b } else if b.distance(v) < 1e-6 { a } else { continue };
        let pts = polyline(e);
        let long = other.distance(v);
        if long < 1e-6 || pts.iter().any(|p| (*p - v).cross((other - v) / long).length() > 1e-5) {
            return Err("The edges at the vertex must be straight.".into());
        }
        let u = (other - v) / long;
        if ways.iter().all(|w| w.0.dot(u) < 1.0 - 1e-9) {
            ways.push((u, long));
        }
    }
    let [a, b, c] = ways[..] else { return Err("Three edges must meet at the vertex.".into()) };
    // (Always in the same order, wherever the edges are in the body.)
    let mut ways = [a, b, c];
    let key = |u: DVec3| [u.x, u.y, u.z].map(|x| (x.abs() * 1e6).round() as i64);
    ways.sort_by_key(|w| { let [x, y, z] = key(w.0); (-x, -y, -z) });
    let by = [by[0], if by[1] > 0.0 { by[1] } else { by[0] }, if by[2] > 0.0 { by[2] } else { by[0] }];
    if by.iter().zip(&ways).any(|(t, w)| *t <= 1e-6 || *t >= w.1 - 1e-6) {
        return Err("A distance is longer than its edge.".into());
    }
    let q: Vec<DVec3> = ways.iter().zip(by).map(|(w, t)| v + w.0 * t).collect();
    let n = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero();
    let n = if n.dot(v - q[0]) < 0.0 { -n } else { n };
    let high = (v - q[0]).dot(n);
    if high < 1e-9 {
        return Err("The edges at the vertex lie in one plane.".into());
    }
    // What lies beyond the plane there, as wide as need be, but only the
    // piece that has the vertex.
    let f = Frame::from_normal((q[0] + q[1] + q[2]) / 3.0, n);
    let size = by.iter().fold(0.0, |a: f64, b| a.max(*b)) * 2.0 + high;
    let p = [DVec2::new(-size, -size), DVec2::new(size, -size), DVec2::new(size, size), DVec2::new(-size, size)];
    let edges = region_edges(&Region { outer: (0..4).map(|i| Seg::Line(p[i], p[(i + 1) % 4])).collect(), holes: vec![] }, &f, DVec3::ZERO)?;
    let block = Solid::extrude(&edges, k(n * (high * 2.0 + 1.0))).map_err(|e| format!("{e:?}"))?;
    let near = |s: &Solid| s.iter_edge().any(|e| d(e.start_point()).distance(v) < 1e-5 || d(e.end_point()).distance(v) < 1e-5);
    let tool: Vec<Solid> = bodies_of(Boolean::<Solid>::from(&block) * Boolean::<Solid>::from(&state.body[si]))?.into_iter().filter(near).collect();
    if tool.is_empty() {
        return Err("The corner points inward: there is nothing to cut off.".into());
    }
    apply_to(state, &tool, Op::Cut)?;
    state.tools.insert(own, Rc::new(Tool { solids: tool, op: Op::Cut }));
    Ok(())
}

/// The solid bodies that marks pick out, by their centres and volumes.
fn marked(state: &State, marks: &[BodyMark]) -> Result<Vec<usize>, String> {
    let mut chosen: Vec<usize> = vec![];
    for m in marks {
        if m.surface {
            return Err("Select solid bodies.".into());
        }
        let hit = (0..state.info.len())
            .filter(|i| !chosen.contains(i) && (0.5..2.0).contains(&(state.info[*i].volume / m.volume)))
            .min_by(|a, b| state.info[*a].center.distance(m.center).total_cmp(&state.info[*b].center.distance(m.center)))
            .ok_or("A selected body no longer exists. Edit the feature and reselect it.")?;
        chosen.push(hit);
    }
    Ok(chosen)
}

/// The middle of what a pattern repeats: its features and bodies.
fn seed_middle(state: &State, features: &[FeatureId], bodies: &[usize]) -> Option<DVec3> {
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for s in features.iter().filter_map(|id| state.tools.get(id)).flat_map(|t| t.solids.iter()).chain(bodies.iter().map(|i| &state.body[*i])) {
        let [a, b] = s.bounding_box();
        (lo, hi) = (lo.min(d(a)), hi.max(d(b)));
    }
    lo.is_finite().then(|| (lo + hi) * 0.5)
}

/// Up to reference: the spacing that puts the last of `count` instances
/// where the reference says, along `v` from the middle of the seed.
fn reach_spacing(doc: &Document, state: &State, r: &Reach, v: DVec3, count: u32, middle: Option<DVec3>) -> Result<f64, String> {
    let to = r.to.as_ref().ok_or("Select a plane or flat face for Up to reference.")?;
    let fr = plane_frame(doc, state, to)?;
    let c = middle.ok_or("There is nothing to pattern.")?;
    let (v, n) = (v.normalize_or_zero(), fr.normal());
    if v.dot(n).abs() < 1e-9 {
        return Err("The direction runs along the reference: pick another.".into());
    }
    let far = (fr.origin - c).dot(n) / v.dot(n) + if r.flip { r.offset } else { -r.offset };
    if far <= 1e-9 {
        return Err("The reference lies the other way: reverse the direction.".into());
    }
    if count < 2 {
        return Err("Up to reference needs at least 2 instances.".into());
    }
    Ok(far / (count - 1) as f64)
}

fn pattern(doc: &Document, state: &mut State, own: FeatureId, features: &[FeatureId], bodies: &[BodyMark], instances: impl Fn(&Solid) -> Vec<Solid>) -> Result<(), String> {
    if features.is_empty() && bodies.is_empty() {
        return Err("Select features or bodies to pattern".into());
    }
    // Bodies to Pattern: copies of those there were, each a body of its own.
    let copies: Vec<Solid> = marked(state, bodies)?.into_iter().flat_map(|i| instances(&state.body[i])).collect();
    // What the pattern made, so that it can be mirrored or repeated in turn.
    let mut made: Option<Tool> = None;
    let mut every: Vec<Solid> = copies.iter().map(Solid::share).collect();
    let seen = shown_copies(state, features, &instances);
    for id in features {
        let tool = state.tools.get(id).cloned().ok_or("feature to pattern has no geometry")?;
        let mut all = vec![];
        for s in &tool.solids {
            all.extend(instances(s));
        }
        every.extend(all.iter().map(Solid::share));
        let mut kept = Some(Tool { solids: all.clone(), op: tool.op });
        match (&mut made, kept.take()) {
            (Some(m), Some(t)) if m.op == t.op => m.solids.extend(t.solids),
            (None, Some(t)) => made = Some(t),
            // Adding and cutting both: it cannot be repeated as one.
            _ => made = Some(Tool { solids: vec![], op: tool.op }),
        }
        // A feature that made a body of its own: so does each copy.
        if tool.op == Op::Add && doc.get(*id).is_some_and(creates_body) {
            state.body.extend(all);
            continue;
        }
        apply_to(state, &all, tool.op)?;
    }
    if !copies.is_empty() {
        state.body.extend(copies.iter().cloned());
        match &mut made {
            Some(m) if m.op == Op::Add => m.solids.extend(copies),
            Some(_) => {}
            None => made = Some(Tool { solids: copies, op: Op::Add }),
        }
    }
    if let Some(m) = made.filter(|m| !m.solids.is_empty()) {
        state.tools.insert(own, Rc::new(m));
        if let Some(s) = seen {
            state.shown.insert(own, Rc::new(s));
        }
    } else if !every.is_empty() {
        // It cannot be repeated, but all of it is shown.
        state.shown.insert(own, Rc::new(every));
    }
    Ok(())
}

/// Face Fillet: round where the faces of one set meet those of the other.
/// Full Round: round over the center faces, tangent to both sides, its
/// radius half the distance between the sides.
fn face_fillet(state: &mut State, radius: f64, set1: &[FaceRef], more: &FilletMore) -> Result<(), String> {
    let full = more.kind == FilletKind::FullRound;
    let info = faces_of(state.body.iter());
    let pick = |rs: &[FaceRef]| -> Result<Vec<(usize, u64)>, String> { rs.iter().map(|r| resolve_face(&info, r).map(|x| (x.solid, x.id)).ok_or_else(|| "A selected face no longer exists. Edit the feature and reselect it.".to_string())).collect() };
    let (a, b) = (pick(set1)?, pick(&more.faces2)?);
    let (pairs, r) = if full {
        let c = pick(&more.center)?;
        if a.is_empty() || b.is_empty() || c.is_empty() {
            return Err("Select Side Face Set 1, the Center Face Set and Side Face Set 2.".into());
        }
        let (s1, s2) = (set1[0], more.faces2[0]);
        if s1.normal.dot(s2.normal) > -0.999 {
            return Err("The side faces must be flat and parallel, facing away from each other.".into());
        }
        let gap = (s2.point - s1.point).dot(s1.normal).abs();
        (vec![(c.clone(), a), (c, b)], gap / 2.0)
    } else {
        if a.is_empty() || b.is_empty() {
            return Err("Select Face Set 1 and Face Set 2.".into());
        }
        (vec![(a, b)], radius)
    };
    if r <= 1e-9 {
        return Err("The radius must be greater than zero.".into());
    }
    // The edges where a face of one set meets a face of the other, by solid.
    let mut per: HashMap<usize, Vec<u64>> = HashMap::new();
    for (x, y) in &pairs {
        for (si, fx) in x {
            let solid = &state.body[*si];
            let edges_of = |id: u64| -> Vec<u64> { solid.iter_face().find(|f| f.id() == id).map(|f| f.iter_edge().map(|e| e.id()).collect()).unwrap_or_default() };
            let ex = edges_of(*fx);
            for (sj, fy) in y.iter().filter(|(sj, _)| sj == si) {
                let _ = sj;
                for e in edges_of(*fy).into_iter().filter(|e| ex.contains(e)) {
                    per.entry(*si).or_default().push(e);
                }
            }
        }
    }
    if per.is_empty() {
        return Err("The face sets do not meet: pick faces that share edges.".into());
    }
    for (si, ids) in per {
        let solid = &state.body[si];
        let chosen: Vec<&Edge> = solid.iter_edge().filter(|e| ids.contains(&e.id())).collect();
        // A round of exactly half the width can leave nothing between its two
        // halves for OCCT: a hair less is the same to the eye.
        let sizes: &[f64] = if full { &[1.0, 1.0 - 1e-4, 1.0 - 1e-3, 0.99] } else { &[1.0] };
        let mut done = Err("The fillet cannot be made.".to_string());
        for f in sizes {
            if let Ok(s) = prof::span("OCCT fillet", || solid.fillet_edges(r * f, chosen.clone())) {
                done = sound(s, "fillet");
                if done.is_ok() {
                    break;
                }
            }
        }
        state.body[si] = done?;
    }
    Ok(())
}

/// The copies of features as they are shown; None when that is how they are.
fn shown_copies(state: &State, features: &[FeatureId], copies: impl Fn(&Solid) -> Vec<Solid>) -> Option<Vec<Solid>> {
    features.iter().any(|id| state.shown.contains_key(id)).then(|| features.iter().filter_map(|id| state.tool_shown(*id)).flatten().flat_map(copies).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::sketch::*;

    fn rect_sketch(w: f64, h: f64) -> Sketch {
        let mut s = Sketch::new();
        let p: Vec<_> = [(-w / 2., -h / 2.), (w / 2., -h / 2.), (w / 2., h / 2.), (-w / 2., h / 2.)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        s
    }

    /// Only large models take the quality set for them.
    #[test]
    fn large_models_have_a_quality_of_their_own() {
        let at = |large: bool, q: u8| {
            IS_LARGE.set(large);
            set_large_quality(q);
            let d = shown_mesh().deflection_linear;
            IS_LARGE.set(false);
            set_large_quality(0);
            d
        };
        let usual = at(false, 0);
        assert!([1, 2].iter().all(|q| at(false, *q) == usual));
        assert_eq!(at(true, 1), usual);
        assert!(usual < at(true, 0) && at(true, 0) < at(true, 2));
    }

    /// A fault of our own kernel is an error at the feature; the model stays
    /// as it was before it and the features after it are built.
    #[cfg(feature = "own")]
    #[test]
    fn a_fault_is_an_error_of_the_feature() {
        let mut doc = Document::new("t");
        let boss = |doc: &mut Document, w: f64, depth: f64| {
            let sketch = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect_sketch(w, 20.0) });
            doc.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth, ..Default::default() } })
        };
        boss(&mut doc, 40.0, 10.0);
        let bad = boss(&mut doc, 60.0, 5.0);
        boss(&mut doc, 10.0, 20.0);
        doc.features.iter_mut().find(|f| f.id == bad).unwrap().name = "Panic".into();
        let out = Kernel::new().rebuild(&doc, None);
        assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
        assert_eq!(out.errors[&bad], FAULT);
        assert!((out.volume - 10000.0).abs() < 1e-3, "{}", out.volume);
    }

    #[test]
    fn boss_then_cut() {
        let mut doc = Document::new("t");
        let s1 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect_sketch(40.0, 20.0) });
        doc.add_feature(FeatureKind::Extrude { sketch: s1, cut: false, params: ExtrudeParams { depth: 10.0, ..Default::default() } });
        let mut kern = Kernel::new();
        let out = kern.rebuild(&doc, None);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!((out.volume - 8000.0).abs() < 1e-3, "{}", out.volume);
        // sketch on the top (z=10) face, cut a through-all circle
        let top = out.faces.iter().find(|f| f.planar && f.normal.z > 0.99).unwrap().face_ref();
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::new(0.0, 0.0));
        s.add_entity(EntityKind::Circle { center: c, radius: 5.0 }, false);
        let s2 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
        doc.add_feature(FeatureKind::Extrude { sketch: s2, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, ..Default::default() } });
        let out = kern.rebuild(&doc, None);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let expect = 8000.0 - std::f64::consts::PI * 25.0 * 10.0;
        assert!((out.volume - expect).abs() < 0.5, "{} vs {expect}", out.volume);
        // fillet the 4 vertical edges? just fillet one top edge
        let e = out.edges.iter().find(|e| e.points.iter().all(|p| (p.z - 10.0).abs() < 1e-6 && (p.y - 10.0).abs() < 1e-6)).unwrap().edge_ref();
        doc.add_feature(FeatureKind::Fillet { radius: 2.0, edges: vec![e], faces: vec![], more: Default::default() });
        let out = kern.rebuild(&doc, None);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(out.volume < expect);
        assert!(!out.mesh.indices.is_empty());
    }

    #[test]
    fn revolve_and_pattern() {
        let mut doc = Document::new("t");
        let mut s = Sketch::new();
        let p: Vec<_> = [(5., 0.), (10., 0.), (10., 20.), (5., 20.)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        let a = s.add_point(DVec2::new(0.0, 0.0));
        let b = s.add_point(DVec2::new(0.0, 10.0));
        s.add_line(a, b, true);
        let s1 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        doc.add_feature(FeatureKind::Revolve { sketch: s1, cut: false, angle_deg: 360.0, axis: None, reverse: false, mid_plane: false, edge_axis: None, more: Default::default() });
        let mut kern = Kernel::new();
        let out = kern.rebuild(&doc, None);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let expect = std::f64::consts::PI * (100.0 - 25.0) * 20.0;
        assert!((out.volume - expect).abs() < 1.0, "{}", out.volume);
    }

    /// Three sides drawn, the fourth is the centerline (or a plain line
    /// picked as the axis): SolidWorks closes the profile along the axis.
    #[test]
    fn revolve_closes_the_profile_on_its_axis() {
        for plain in [false, true] {
            let mut doc = Document::new("t");
            let mut s = Sketch::new();
            let p: Vec<_> = [(0., 0.), (10., 0.), (10., 20.), (0., 20.)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
            for i in 0..3 {
                s.add_line(p[i], p[i + 1], false);
            }
            // A longer axis, its ends beyond the profile.
            let a = s.add_point(DVec2::new(0.0, -5.0));
            let b = s.add_point(DVec2::new(0.0, 30.0));
            let axis = s.add_line(a, b, !plain);
            let s1 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
            doc.add_feature(FeatureKind::Revolve { sketch: s1, cut: false, angle_deg: 360.0, axis: plain.then_some(axis), reverse: false, mid_plane: false, edge_axis: None, more: Default::default() });
            let out = Kernel::new().rebuild(&doc, None);
            assert!(out.errors.is_empty(), "{:?}", out.errors);
            let expect = std::f64::consts::PI * 100.0 * 20.0;
            assert!((out.volume - expect).abs() < 1.0, "{}", out.volume);
        }
    }
}

/// The kernel, lent whole to another thread for a long build and given back
/// after it.
///
/// `Kernel` is not `Send` only for the `Rc`s it holds between its own caches
/// (`State::tools`, `Kernel::parts`): none of them is ever handed out, so all
/// the clones of each go along with the kernel and no count is shared with
/// the thread it leaves. The OCCT shapes in it are `Send` (cadrum).
pub struct Lent(pub Kernel);

// SAFETY: see above: everything the kernel's `Rc`s point to moves with it.
unsafe impl Send for Lent {}

impl Lent {
    /// The kernel, on the thread it came to. (A method, so that a closure
    /// takes the whole `Lent` along, not the field.)
    pub fn into_inner(self) -> Kernel {
        self.0
    }
}

#[allow(dead_code)]
fn output_is_send() {
    fn send<T: Send>() {}
    send::<BuildOutput>();
    send::<Lent>();
}

pub use prof::report as profile_report;

/// A feature's kind, for the profile.
fn feature_kind_name(k: &FeatureKind) -> &'static str {
    match k {
        FeatureKind::Sketch { .. } => "feature: sketch",
        FeatureKind::RefPlane { .. } => "feature: plane",
        FeatureKind::Extrude { cut: false, .. } => "feature: extrude",
        FeatureKind::Extrude { cut: true, .. } => "feature: extruded cut",
        FeatureKind::Revolve { .. } => "feature: revolve",
        FeatureKind::Fillet { .. } => "feature: fillet",
        FeatureKind::Chamfer { .. } => "feature: chamfer",
        FeatureKind::Shell { .. } => "feature: shell",
        FeatureKind::Extra(_) => "feature: other (extra)",
        FeatureKind::Helix { .. } => "feature: helix",
        FeatureKind::Sweep { .. } => "feature: sweep",
        FeatureKind::Loft { .. } => "feature: loft",
        FeatureKind::CopyBody { .. } => "feature: move or copy body",
        FeatureKind::Split { .. } => "feature: split",
        FeatureKind::Hole { .. } => "feature: hole",
        FeatureKind::Mirror { .. } => "feature: mirror",
        FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } => "feature: pattern",
    }
}
