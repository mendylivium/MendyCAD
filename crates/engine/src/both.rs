//! A kernel of each kind, one of which holds the model.

use glam::{DVec2, DVec3};
use mendy_document::assembly::Pose;
use mendy_document::extra::Extra;
use mendy_document::*;
use mendy_kernel as occt;
use mendy_kernel_brep as ours;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::extra::{BodyProps, Clash, Difference, Gap, Progress};
use crate::sheet::Flat;
use crate::{BuildOutput, Cut, Engine, FaceInfo, RenderMesh, engine};

/// The solids put together under one key of an assembly.
type Leaves = Vec<(Arc<Document>, Pose, bool)>;

#[derive(Default)]
pub struct Kernel {
    occt: occt::Kernel,
    ours: ours::Kernel,
    /// What was chosen when this was begun.
    with: Engine,
    /// Does ours hold the model now?
    own: bool,
    /// Parts, up to some feature, that ours could not build (and OpenCASCADE
    /// could), so that they are not tried again at every rebuild.
    /// With what stopped it.
    refused: HashMap<u64, String>,
    /// What stopped ours in the model there is now.
    why: Option<String>,
    /// What an assembly consists of, all of it built by the same kernel: ours
    /// when `own_groups`.
    groups: HashMap<u32, Leaves>,
    own_groups: bool,
    /// Entities of sketches that lost what they follow, as last looked for.
    lost: HashMap<FeatureId, Vec<usize>>,
    /// The model is built, but not its faces, edges and mesh.
    pub unseen: bool,
}

fn key_of(prev: u64, f: &Feature) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (prev, f.id, f.suppressed).hash(&mut h);
    serde_json::to_string(&(&f.kind, &f.scope)).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// `f`, unless it panics: our kernel is young, and the other one is there.
fn safely<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

impl Kernel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Was the model built by our own kernel?
    pub fn by_own(&self) -> bool {
        self.own
    }

    /// Which kernel built the model, when ours was asked for; and if it was
    /// the other one, why.
    pub(crate) fn built_by(&self) -> Option<String> {
        if self.with != Engine::Mendy {
            return None;
        }
        Some(match &self.why {
            _ if self.own => "Built by mendy-brep".into(),
            Some(w) => format!("Built by OpenCASCADE: {w}"),
            None => "Built by OpenCASCADE".into(),
        })
    }

    /// Begin anew when another kernel was chosen since.
    fn follow(&mut self) {
        if self.with != engine() {
            *self = Kernel { with: engine(), unseen: self.unseen, ..Default::default() };
        }
    }

    /// Should ours build this part?
    fn may(&self, doc: &Document, n: usize) -> bool {
        engine() == Engine::Mendy && self.hindered(doc, n).is_none()
    }

    /// What is known to keep ours from building it.
    fn hindered(&self, doc: &Document, n: usize) -> Option<String> {
        if self.refused.is_empty() {
            return None;
        }
        let mut h = 0;
        doc.features[..n].iter().find_map(|f| {
            h = key_of(h, f);
            self.refused.get(&h).cloned()
        })
    }

    /// Remember that ours cannot build it as far as this feature.
    fn refuse(&mut self, doc: &Document, n: usize, errors: &HashMap<FeatureId, String>) {
        let (mut h, mut why) = (0, "mendy-brep failed".to_string());
        for f in &doc.features[..n] {
            h = key_of(h, f);
            if let Some(e) = errors.get(&f.id) {
                why = format!("{}: {e}", f.name);
                break;
            }
        }
        if self.refused.len() > 500 {
            self.refused.clear();
        }
        self.refused.insert(h, why);
    }

    /// Build with ours if it may, and with OpenCASCADE if it may not or if
    /// that one has fewer errors.
    #[allow(clippy::type_complexity)]
    fn built(&mut self, doc: &Document, n: usize, by_ours: impl FnOnce(&mut ours::Kernel) -> BuildOutput, by_occt: impl FnOnce(&mut occt::Kernel) -> BuildOutput) -> BuildOutput {
        self.follow();
        if self.may(doc, n) {
            match safely(|| by_ours(&mut self.ours)) {
                Some(out) if out.errors.is_empty() => {
                    self.own = true;
                    return out;
                }
                // (Not to be made at all any more.)
                Some(out) if crate::stopped() => {
                    self.own = true;
                    return out;
                }
                Some(out) => {
                    let other = by_occt(&mut self.occt);
                    if other.errors.len() >= out.errors.len() {
                        // The part itself is at fault.
                        self.own = true;
                        return out;
                    }
                    self.refuse(doc, n, &out.errors);
                    self.own = false;
                    self.why = self.hindered(doc, n);
                    return other;
                }
                None => {
                    self.ours = ours::Kernel::new();
                    self.refuse(doc, n, &HashMap::new());
                }
            }
        }
        self.own = false;
        self.why = self.hindered(doc, n);
        by_occt(&mut self.occt)
    }

    pub fn rebuild(&mut self, doc: &Document, upto: Option<usize>) -> BuildOutput {
        let n = upto.unwrap_or_else(|| doc.active_len()).min(doc.features.len());
        (self.occt.unseen, self.ours.unseen) = (self.unseen, self.unseen);
        self.built(doc, n, |k| k.rebuild(doc, upto), |k| k.rebuild(doc, upto))
    }

    pub fn preview(&mut self, doc: &Document, upto: usize) -> BuildOutput {
        let n = upto.min(doc.features.len());
        self.built(doc, n, |k| k.preview(doc, upto), |k| k.preview(doc, upto))
    }

    pub fn make_ready(&mut self, doc: &Document, upto: usize) {
        self.follow();
        if self.may(doc, upto.min(doc.features.len())) && safely(|| self.ours.make_ready(doc, upto)).is_some() {
            return;
        }
        self.occt.make_ready(doc, upto);
    }

    pub fn warm(&mut self, doc: &Document, upto: usize) {
        self.follow();
        if self.may(doc, upto.min(doc.features.len())) && safely(|| self.ours.warm(doc, upto)).is_some() {
            return;
        }
        self.occt.warm(doc, upto);
    }

    pub fn warmed(&self, doc: &Document) -> usize {
        if self.may(doc, doc.active_len()) { self.ours.warmed(doc) } else { self.occt.warmed(doc) }
    }

    pub fn warm_traces(&self, doc: &Document) {
        if self.own { self.ours.warm_traces(doc) } else { self.occt.warm_traces(doc) }
    }

    pub fn changed(&mut self, doc: &Document, before: usize) -> Option<(RenderMesh, Vec<Vec<DVec3>>)> {
        if self.own { self.ours.changed(doc, before) } else { self.occt.changed(doc, before) }
    }

    pub fn feature_of_face(&self, doc: &Document, face: &FaceInfo) -> Option<FeatureId> {
        if self.own { self.ours.feature_of_face(doc, face) } else { self.occt.feature_of_face(doc, face) }
    }

    pub fn faces_of_feature(&self, doc: &Document, out: &BuildOutput, id: FeatureId) -> Vec<usize> {
        if self.own { self.ours.faces_of_feature(doc, out, id) } else { self.occt.faces_of_feature(doc, out, id) }
    }

    pub fn time_of(&self, id: FeatureId) -> Option<f64> {
        if self.own { self.ours.time_of(id) } else { self.occt.time_of(id) }
    }

    pub fn sync_converted(&mut self, doc: &mut Document, strict_from: Option<usize>) -> Vec<(FeatureId, String)> {
        self.sync_converted_upto(doc, strict_from, None)
    }

    pub fn sync_converted_upto(&mut self, doc: &mut Document, strict_from: Option<usize>, upto: Option<usize>) -> Vec<(FeatureId, String)> {
        self.follow();
        self.lost.clear();
        let n = upto.unwrap_or_else(|| doc.active_len()).min(doc.features.len());
        if self.may(doc, n) {
            let mut tried = doc.clone();
            if let Some(v) = safely(|| self.ours.sync_converted_upto(&mut tried, strict_from, upto)) {
                if v.is_empty() {
                    *doc = tried;
                    return v;
                }
            }
        }
        let problems = self.occt.sync_converted_upto(doc, strict_from, upto);
        self.lost = self.occt.lost_entities().clone();
        problems
    }

    pub fn lost_entities(&self) -> &HashMap<FeatureId, Vec<usize>> {
        &self.lost
    }

    // ---------- assemblies ----------

    pub fn has_whole(&self, doc: &Document) -> bool {
        if self.may(doc, doc.active_len()) { self.ours.has_whole(doc) } else { self.occt.has_whole(doc) }
    }

    /// As in `mendy_kernel`.
    fn give(self, doc: &Document, out: BuildOutput) -> Option<Whole> {
        let Kernel { occt, ours, refused, own, .. } = self;
        Some(Whole { part: if own { Part::Ours(ours.give(doc, out)?) } else { Part::Occt(occt.give(doc, out)?) }, refused })
    }

    pub fn take(&mut self, w: Whole) {
        self.follow();
        self.refused.extend(w.refused);
        match w.part {
            Part::Ours(p) => self.ours.take(p),
            Part::Occt(p) => self.occt.take(p),
        }
    }

    pub fn clear_ready(&mut self) {
        self.ours.clear_ready();
        self.occt.clear_ready();
    }

    /// Take an assembly over to OpenCASCADE, with all that is in it already.
    fn give_up(&mut self) {
        self.own_groups = false;
        for (key, leaves) in &self.groups {
            self.occt.assembly_group(*key, leaves);
        }
    }

    pub fn assembly_shape(&mut self, doc: &Document, flip: bool) -> BuildOutput {
        let n = doc.active_len();
        // (What it holds as the model is not touched.)
        let was = self.own;
        let out = self.built(doc, n, |k| k.assembly_shape(doc, flip), |k| k.assembly_shape(doc, flip));
        self.own = was;
        out
    }

    /// The same for a part alone in a kernel of its own, to be given away.
    pub fn build_whole(mut self, doc: &Document) -> Option<Whole> {
        let n = doc.active_len();
        let out = self.built(doc, n, |k| k.assembly_shape(doc, false), |k| k.assembly_shape(doc, false));
        self.give(doc, out)
    }

    pub fn assembly_group(&mut self, key: u32, leaves: &[(Arc<Document>, Pose, bool)]) {
        self.follow();
        let first = self.groups.is_empty();
        self.groups.insert(key, leaves.to_vec());
        if first {
            self.own_groups = engine() == Engine::Mendy;
        }
        if !self.own_groups {
            return self.occt.assembly_group(key, leaves);
        }
        let mut seen: Vec<(*const Document, bool)> = vec![];
        for (doc, _, flip) in leaves {
            if seen.contains(&(Arc::as_ptr(doc), *flip)) {
                continue;
            }
            seen.push((Arc::as_ptr(doc), *flip));
            let n = doc.active_len();
            let ok = self.may(doc, n) && {
                let out = safely(|| self.ours.assembly_shape(doc, *flip));
                if let Some(o) = &out {
                    if !o.errors.is_empty() {
                        self.refuse(doc, n, &o.errors);
                    }
                }
                out.is_some_and(|o| o.errors.is_empty())
            };
            if !ok {
                self.why = self.hindered(doc, n);
                return self.give_up();
            }
        }
        if safely(|| self.ours.assembly_group(key, leaves)).is_none() {
            self.ours = ours::Kernel::new();
            self.give_up();
        }
    }

    pub fn has_assembly_part(&self, key: u32) -> bool {
        if self.own_groups { self.ours.has_assembly_part(key) } else { self.occt.has_assembly_part(key) }
    }

    pub fn set_assembly(&mut self, items: &[(u32, Pose)]) {
        self.own = self.own_groups;
        if self.own { self.ours.set_assembly(items) } else { self.occt.set_assembly(items) }
    }

    // ---------- the model as it is ----------

    pub fn edge_lines(&self) -> Vec<Vec<DVec3>> {
        if self.own { self.ours.edge_lines() } else { self.occt.edge_lines() }
    }

    pub fn tool_lines(&self, id: FeatureId) -> Vec<Vec<DVec3>> {
        if self.own { self.ours.tool_lines(id) } else { self.occt.tool_lines(id) }
    }

    pub fn tool_mesh(&self, id: FeatureId) -> Option<RenderMesh> {
        if self.own { self.ours.tool_mesh(id) } else { self.occt.tool_mesh(id) }
    }

    pub fn body_mesh(&self) -> Option<RenderMesh> {
        if self.own { self.ours.body_mesh() } else { self.occt.body_mesh() }
    }

    pub fn unsound_bodies(&self) -> Vec<usize> {
        if self.own { self.ours.unsound_bodies() } else { self.occt.unsound_bodies() }
    }

    /// How many solid bodies the model has.
    pub fn body_count(&self) -> usize {
        if self.own { self.ours.body_count() } else { self.occt.body_count() }
    }

    pub fn write_step<W: Write>(&self, w: &mut W) -> Result<(), String> {
        if self.own { self.ours.write_step(w) } else { self.occt.write_step(w) }
    }

    pub fn export_step(&self, path: &std::path::Path) -> Result<(), String> {
        if self.own { self.ours.export_step(path) } else { self.occt.export_step(path) }
    }

    pub fn write_stl<W: Write>(&self, w: &mut W) -> Result<(), String> {
        if self.own { self.ours.write_stl(w) } else { self.occt.write_stl(w) }
    }

    pub fn write_step_of<W: Write>(&self, bodies: &[usize], w: &mut W) -> Result<(), String> {
        if self.own { self.ours.write_step_of(bodies, w) } else { self.occt.write_step_of(bodies, w) }
    }

    pub fn write_stl_of<W: Write>(&self, bodies: &[usize], w: &mut W) -> Result<(), String> {
        if self.own { self.ours.write_stl_of(bodies, w) } else { self.occt.write_stl_of(bodies, w) }
    }

    pub fn write_stl_body<W: Write>(&self, body: usize, w: &mut W) -> Result<(), String> {
        if self.own { self.ours.write_stl_body(body, w) } else { self.occt.write_stl_body(body, w) }
    }

    pub fn export_stl(&self, path: &std::path::Path) -> Result<(), String> {
        if self.own { self.ours.export_stl(path) } else { self.occt.export_stl(path) }
    }

    pub fn export_stl_bodies(&self, path: &std::path::Path) -> Result<usize, String> {
        if self.own { self.ours.export_stl_bodies(path) } else { self.occt.export_stl_bodies(path) }
    }

    pub fn mesh_bodies(&self, name: &dyn Fn(usize) -> String) -> Result<Vec<export::MeshBody>, String> {
        if self.own { self.ours.mesh_bodies(name) } else { self.occt.mesh_bodies(name) }
    }

    pub fn mesh_bodies_of(&self, bodies: &[usize], name: &dyn Fn(usize) -> String) -> Result<Vec<export::MeshBody>, String> {
        if self.own { self.ours.mesh_bodies_of(bodies, name) } else { self.occt.mesh_bodies_of(bodies, name) }
    }

    pub fn mesh_bodies_faces(&self, name: &dyn Fn(usize) -> String) -> Result<Vec<(export::MeshBody, Vec<u32>)>, String> {
        if self.own { self.ours.mesh_bodies_faces(name) } else { self.occt.mesh_bodies_faces(name) }
    }

    pub fn mesh_fine(&self, bodies: &[usize], off: f64) -> Result<Vec<([mendy_document::DVec3; 3], u64)>, String> {
        if self.own { self.ours.mesh_fine(bodies, off) } else { self.occt.mesh_fine(bodies, off) }
    }

    pub fn has_sheet(&self) -> bool {
        if self.own { self.ours.has_sheet() } else { self.occt.has_sheet() }
    }

    pub fn flat_pattern(&self) -> Result<Flat, String> {
        if self.own { self.ours.flat_pattern() } else { self.occt.flat_pattern() }
    }

    pub fn cut_along(&self, right: DVec3, up: DVec3, line: &[DVec2], dir: DVec2, hidden: &[bool]) -> Result<BuildOutput, String> {
        if self.own { self.ours.cut_along(right, up, line, dir, hidden) } else { self.occt.cut_along(right, up, line, dir, hidden) }
    }

    pub fn cut_away(&self, f: &Frame, hidden: &[bool]) -> Result<BuildOutput, String> {
        if self.own { self.ours.cut_away(f, hidden) } else { self.occt.cut_away(f, hidden) }
    }

    pub fn plane_curves(&self, f: &Frame) -> Result<Vec<Vec<DVec3>>, String> {
        if self.own { self.ours.plane_curves(f) } else { self.occt.plane_curves(f) }
    }

    pub fn section(&self, f: &Frame, hidden: &[bool]) -> Result<Cut, String> {
        if self.own { self.ours.section(f, hidden) } else { self.occt.section(f, hidden) }
    }

    // ---------- evaluate ----------

    pub fn body_props(&self) -> Vec<BodyProps> {
        if self.own { self.ours.body_props() } else { self.occt.body_props() }
    }

    pub fn interference(&self) -> Result<Vec<Clash>, String> {
        if self.own { self.ours.interference() } else { self.occt.interference() }
    }

    pub fn clearances(&self, min: f64) -> Result<Vec<Gap>, String> {
        if self.own { self.ours.clearances(min) } else { self.occt.clearances(min) }
    }

    pub fn check(&self) -> Vec<String> {
        if self.own { self.ours.check() } else { self.occt.check() }
    }

    pub fn compare(&self, other: &Kernel) -> Result<Difference, String> {
        self.bodies().compare(other, &Progress::default())
    }

    pub fn bodies(&self) -> Bodies {
        Bodies(if self.own { Of::Ours(self.ours.bodies()) } else { Of::Occt(self.occt.bodies()) })
    }
}

/// The bodies of a STEP text, in OpenCASCADE.
fn occt_of(step: &[u8]) -> Result<occt::Kernel, String> {
    let i = occt::import::read("step", step)?;
    let mut d = Document::new("model");
    d.add_feature(FeatureKind::Extra(Extra::Imported { file: String::new(), data: i.data }));
    let mut k = occt::Kernel::new();
    match k.rebuild(&d, None).errors.into_values().next() {
        Some(e) => Err(e),
        None => Ok(k),
    }
}

/// A part built by one kernel, for another one to take over.
pub struct Whole {
    part: Part,
    refused: HashMap<u64, String>,
}

enum Part {
    Occt(occt::assembly::Whole),
    Ours(ours::assembly::Whole),
}

/// Copies of a model's bodies, for a check on other threads.
pub struct Bodies(Of);

enum Of {
    Occt(occt::extra::Bodies),
    Ours(ours::extra::Bodies),
}

impl Bodies {
    pub fn len(&self) -> usize {
        match &self.0 {
            Of::Occt(b) => b.len(),
            Of::Ours(b) => b.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn interference(&self, p: &Progress) -> Result<Vec<Clash>, String> {
        match &self.0 {
            Of::Occt(b) => b.interference(p),
            Of::Ours(b) => b.interference(p),
        }
    }

    pub fn clearances(&self, min: f64, p: &Progress) -> Result<Vec<Gap>, String> {
        match &self.0 {
            Of::Occt(b) => b.clearances(min, p),
            Of::Ours(b) => b.clearances(min, p),
        }
    }

    pub fn check(&self, p: &Progress) -> Result<Vec<String>, String> {
        match &self.0 {
            Of::Occt(b) => b.check(p),
            Of::Ours(b) => b.check(p),
        }
    }

    /// What this model and the one `other` holds differ in.
    pub fn compare(&self, other: &Kernel, p: &Progress) -> Result<Difference, String> {
        match &self.0 {
            Of::Ours(b) if other.own => b.compare(&other.ours, p),
            Of::Occt(b) if !other.own => b.compare(&other.occt, p),
            Of::Occt(b) => {
                let mut step = vec![];
                other.write_step(&mut step)?;
                b.compare(&occt_of(&step)?, p)
            }
            Of::Ours(b) => {
                let mut step = vec![];
                b.write_step(&mut step)?;
                let k = Kernel { occt: occt_of(&step)?, ..Default::default() };
                k.bodies().compare(other, p)
            }
        }
    }
}

/// The kernel, lent whole to another thread (see `mendy_kernel::Lent`).
pub struct Lent(pub Kernel);

// SAFETY: as for the `Lent` of the two kernels: the `Rc`s in each stay within
// it and go along with it. The rest of `Kernel` is plain data.
unsafe impl Send for Lent {}

impl Lent {
    pub fn into_inner(self) -> Kernel {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::sketch::Sketch;
    use std::sync::Mutex;

    /// The choice is one for the whole program: one test at a time.
    static ONE: Mutex<()> = Mutex::new(());

    fn choose(e: Engine) -> std::sync::MutexGuard<'static, ()> {
        let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        crate::set_engine(e);
        g
    }

    /// A block of 20 x 10 x `depth` with a round hole of 4 through it.
    fn block(depth: f64) -> Document {
        let mut d = Document::new("Block");
        let mut s = Sketch::new();
        let p: Vec<_> = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        let c = s.add_point(DVec2::new(10.0, 5.0));
        s.add_entity(mendy_document::sketch::EntityKind::Circle { center: c, radius: 2.0 }, false);
        let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth, ..Default::default() } });
        d
    }

    const AREA: f64 = 200.0 - std::f64::consts::PI * 4.0;

    fn volume(k: &Kernel) -> f64 {
        k.body_props().iter().map(|b| b.volume).sum()
    }

    #[test]
    fn the_chosen_kernel_builds() {
        let _g = choose(Engine::OpenCascade);
        let mut k = Kernel::new();
        let a = k.rebuild(&block(5.0), None);
        assert!(!k.by_own() && a.errors.is_empty());
        assert!((volume(&k) - 5.0 * AREA).abs() < 1e-6);
        // Chosen while a part is open: the next build is ours.
        crate::set_engine(Engine::Mendy);
        let b = k.rebuild(&block(5.0), None);
        assert!(k.by_own() && b.errors.is_empty());
        assert!((volume(&k) - 5.0 * AREA).abs() < 1e-6);
        assert_eq!((a.faces.len(), a.solid_count), (b.faces.len(), b.solid_count));
        assert!((k.bodies().len(), k.body_count()) == (1, 1) && k.check().is_empty(), "{:?}", k.check());
        crate::set_engine(Engine::OpenCascade);
        k.rebuild(&block(5.0), None);
        assert!(!k.by_own());
    }

    #[test]
    fn the_other_one_takes_over() {
        let _g = choose(Engine::Mendy);
        let d = block(5.0);
        let n = d.features.len();
        let mut k = Kernel::new();
        // Ours fails at the last feature: the whole part is OpenCASCADE's.
        let failed = || BuildOutput { errors: HashMap::from([(d.features[1].id, "cannot".to_string())]), ..Default::default() };
        let out = k.built(&d, n, |_| failed(), |k| k.rebuild(&d, None));
        assert!(!k.by_own() && out.errors.is_empty() && (volume(&k) - 5.0 * AREA).abs() < 1e-6);
        assert_eq!(k.built_by().unwrap(), format!("Built by OpenCASCADE: {}: cannot", d.features[1].name));
        // It is not tried again, until the part changes.
        assert!(!k.may(&d, n) && k.may(&d, n - 1) && k.may(&block(6.0), n));
        k.built(&d, n, |_| unreachable!(), |k| k.rebuild(&d, None));
        // A panic of ours goes no further.
        let d = block(7.0);
        let out = k.built(&d, n, |_| panic!("a test of a panic"), |k| k.rebuild(&d, None));
        assert!(!k.by_own() && out.errors.is_empty() && (volume(&k) - 7.0 * AREA).abs() < 1e-6);
        // A part that neither can build keeps ours, with its errors.
        let out = k.built(&block(8.0), n, |_| failed(), |_| failed());
        assert!(k.by_own() && out.errors.len() == 1);
    }

    #[test]
    fn an_assembly_is_of_one_kernel() {
        let _g = choose(Engine::Mendy);
        let (a, b) = (Arc::new(block(5.0)), Arc::new(block(6.0)));
        let far = Pose { t: DVec3::new(50.0, 0.0, 0.0), ..Default::default() };
        let mut k = Kernel::new();
        k.assembly_group(1, &[(a, Pose::default(), false)]);
        k.set_assembly(&[(1, Pose::default()), (1, far)]);
        assert!(k.by_own() && k.body_count() == 2 && (volume(&k) - 10.0 * AREA).abs() < 1e-6);
        // Ours cannot build the second part: both go to OpenCASCADE.
        let id = b.features[1].id;
        k.refuse(&b, 2, &HashMap::from([(id, String::new())]));
        k.assembly_group(2, &[(b, Pose::default(), false)]);
        assert!(k.has_assembly_part(1) && k.has_assembly_part(2));
        k.set_assembly(&[(1, Pose::default()), (2, far)]);
        assert!(!k.by_own() && k.body_count() == 2 && (volume(&k) - 11.0 * AREA).abs() < 1e-6);
    }

    #[test]
    fn bodies_of_files_and_parts_of_both_compared() {
        let _g = choose(Engine::OpenCascade);
        let mut theirs = Kernel::new();
        theirs.rebuild(&block(5.0), None);
        crate::set_engine(Engine::Mendy);
        let mut ours = Kernel::new();
        ours.rebuild(&block(6.0), None);
        assert!(ours.by_own() && !theirs.by_own());
        for (a, b, only_a, only_b) in [(&ours, &theirs, AREA, 0.0), (&theirs, &ours, 0.0, AREA)] {
            let d = a.compare(b).unwrap();
            let sum = |v: &[(f64, DVec3)]| v.iter().map(|x| x.0).sum::<f64>();
            assert!((sum(&d.added) - only_a).abs() < 1e-4 && (sum(&d.removed) - only_b).abs() < 1e-4, "{:?} {:?}", d.added, d.removed);
        }
        // What ours writes, read as a file. Such bodies are kept as
        // OpenCASCADE gives them, and ours reads that too.
        let mut step = vec![];
        ours.write_step(&mut step).unwrap();
        let i = crate::import::read("step", &step).unwrap();
        let mut d = Document::new("x");
        d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data: i.data }));
        let mut k = Kernel::new();
        assert!(k.rebuild(&d, None).errors.is_empty() && k.by_own());
        assert!((volume(&k) - 6.0 * AREA).abs() < 1e-6);
    }

    /// A file imported when the program had our kernel alone: OpenCASCADE
    /// builds it all the same, again and again.
    #[test]
    fn bodies_kept_by_ours_open_in_the_other() {
        let _g = choose(Engine::Mendy);
        let mut ours = Kernel::new();
        ours.rebuild(&block(6.0), None);
        let mut step = vec![];
        ours.write_step(&mut step).unwrap();
        let i = mendy_kernel_brep::import::read("step", &step).unwrap();
        assert!(i.data.unpack().unwrap().starts_with(b"MBREP1"));
        let mut d = Document::new("x");
        d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data: i.data.clone() }));
        crate::set_engine(Engine::OpenCascade);
        for _ in 0..2 {
            let mut k = Kernel::new();
            let out = k.rebuild(&d, None);
            assert!(out.errors.is_empty() && !k.by_own() && out.faces.len() == 7, "{:?} {}", out.errors, out.faces.len());
            assert!((volume(&k) - 6.0 * AREA).abs() < 1e-6);
        }
        // As a BREP file too.
        let again = crate::import::read("brep", &i.data.unpack().unwrap()).unwrap();
        assert_eq!((again.bodies, again.faces), (1, 7));
    }
}
