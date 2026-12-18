//! Assemblies: parts built once each, and shown wherever their components are.

use std::sync::Arc;

use super::*;
use mendy_document::assembly::Pose;

/// Who a body of an assembly belongs to.
#[derive(Clone, Debug)]
pub struct Label {
    pub part: u32,
    pub comp: u32,
    pub name: String,
    pub material: Option<String>,
}

/// The solids of a part, in the order of the output given for it.
pub(crate) struct Built {
    body: Vec<Solid>,
    info: Vec<BodyInfo>,
}

fn at(s: &Solid, p: &Pose) -> Solid {
    let (axis, angle) = p.q.to_axis_angle();
    let s = s.share();
    let s = if angle.abs() > 1e-12 { s.rotate(cadrum::DVec3::ZERO, k(axis), angle) } else { s };
    s.translate(k(p.t))
}

impl Kernel {
    /// The solids of a part, or of its opposite hand (mirrored about x = 0).
    fn part_state(&mut self, doc: &Document, flip: bool) -> State {
        let mut state = self.whole_part(doc);
        state.surf.clear();
        state.surf_info.clear();
        // Bodies hidden in the part do not show in the assembly either.
        let hidden: Vec<usize> = doc.hidden.iter().filter_map(|m| (0..state.info.len()).filter_map(|i| Some((i, mendy_document::document::mark_gap(m, state.info[i].center, state.info[i].volume)?))).filter(|x| x.1 < 1e-3).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)).collect();
        for i in (0..state.body.len()).rev().filter(|i| hidden.contains(i)) {
            state.body.remove(i);
            state.info.remove(i);
        }
        if flip {
            state.body = state.body.iter().map(|s| s.clone().mirror(cadrum::DVec3::ZERO, cadrum::DVec3::X)).collect();
            state.info.iter_mut().for_each(|i| i.center.x = -i.center.x);
        }
        state
    }

    /// A part with all its features, built once while it stays the same.
    fn whole_part(&mut self, doc: &Document) -> State {
        let h = hashes(doc, doc.active_len());
        let Some(&key) = h.last() else { return self.build(doc, &h) };
        self.clock += 1;
        let clock = self.clock;
        if let Some(e) = self.part_states.get_mut(&key) {
            e.0 = clock;
            return e.1.share();
        }
        let state = self.build(doc, &h);
        self.part_states.insert(key, (clock, state.share()));
        // Forget the parts not asked for longest.
        let room = crate::part_room();
        if self.part_states.len() > room {
            let mut age: Vec<(u64, u64)> = self.part_states.iter().map(|(h, e)| (e.0, *h)).collect();
            age.sort_unstable();
            for (_, h) in &age[..age.len() - room] {
                self.part_states.remove(h);
            }
        }
        state
    }

    /// Build a part for use in an assembly. Only its solid bodies count.
    pub fn assembly_shape(&mut self, doc: &Document, flip: bool) -> BuildOutput {
        let state = self.part_state(doc, flip);
        let mut out = output_with(&state, &mut self.parts, true);
        if !flip {
            out.made = self.made_faces(doc, doc.active_len(), &state, &out);
        }
        out
    }

    /// Remember the solids of a component, which may be a whole subassembly,
    /// under `key`.
    pub fn assembly_group(&mut self, key: u32, leaves: &[(Arc<Document>, Pose, bool)]) {
        let mut known: Vec<(*const Document, bool, State)> = vec![];
        let mut built = Built { body: vec![], info: vec![] };
        for (doc, pose, flip) in leaves {
            let id = Arc::as_ptr(doc);
            if !known.iter().any(|k| k.0 == id && k.1 == *flip) {
                let state = self.part_state(doc, *flip);
                known.push((id, *flip, state));
            }
            let Some((_, _, s)) = known.iter().find(|k| k.0 == id && k.1 == *flip) else { continue };
            built.body.extend(s.body.iter().map(|b| at(b, pose)));
            built.info.extend(s.info.iter().map(|i| BodyInfo { center: pose.point(i.center), home: pose.point(i.home), ..*i }));
        }
        self.assembled.insert(key, built);
    }

    pub fn has_assembly_part(&self, key: u32) -> bool {
        self.assembled.contains_key(&key)
    }

    /// Make the assembly the model that is measured, cut and exported.
    pub fn set_assembly(&mut self, items: &[(u32, Pose)]) {
        let mut state = State::default();
        for (key, pose) in items {
            let Some(b) = self.assembled.get(key) else { continue };
            state.body.extend(b.body.iter().map(|s| at(s, pose)));
            state.info.extend(b.info.iter().map(|i| BodyInfo { center: pose.point(i.center), home: pose.point(i.home), ..*i }));
        }
        self.last = state;
        self.props.take();
    }
}

/// Parts shown where their components are, one after the other.
pub fn compose<'a>(items: impl IntoIterator<Item = (&'a BuildOutput, Pose, Label)>) -> BuildOutput {
    let mut out = BuildOutput::default();
    for (part, pose, label) in items {
        let (f0, e0, b0, v0) = (out.faces.len(), out.edges.len(), out.bodies.len(), out.mesh.positions.len() as u32);
        let put = |p: &DVec3| pose.point(*p);
        out.faces.extend(part.faces.iter().map(|f| FaceInfo { center: put(&f.center), normal: pose.dir(f.normal), axis: f.axis.map(|(o, d)| (pose.point(o), pose.dir(d))), ball: f.ball.map(|c| pose.point(c)), solid: f.solid + b0, edges: f.edges.iter().map(|e| e + e0).collect(), ..f.clone() }));
        out.edges.extend(part.edges.iter().map(|e| EdgeInfo { points: e.points.iter().map(put).collect(), fine: e.fine.iter().map(put).collect(), solid: e.solid + b0, index: e.index }));
        out.mesh.positions.extend(part.mesh.positions.iter().map(|p| pose.point(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)).as_vec3().to_array()));
        out.mesh.normals.extend(part.mesh.normals.iter().map(|n| pose.dir(DVec3::new(n[0] as f64, n[1] as f64, n[2] as f64)).as_vec3().to_array()));
        out.mesh.indices.extend(part.mesh.indices.iter().map(|i| i + v0));
        out.mesh.tri_face.extend(part.mesh.tri_face.iter().map(|f| if *f == usize::MAX { *f } else { f + f0 }));
        out.bodies.extend(part.bodies.iter().map(|b| BodyInfo { center: put(&b.center), home: put(&b.home), ..*b }));
        out.labels.extend(part.bodies.iter().map(|_| label.clone()));
        out.volume += part.volume;
        out.solid_count += part.solid_count;
        // The mesh fits tighter than a turned box.
        for p in &out.mesh.positions[v0 as usize..] {
            let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            out.bbox = Some(out.bbox.map_or((p, p), |(a, b)| (a.min(p), b.max(p))));
        }
    }
    out
}
