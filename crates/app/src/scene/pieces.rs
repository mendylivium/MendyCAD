//! The components of an assembly, each drawn by itself: equal ones share one
//! mesh, so that 300 equal posts take the graphics memory of one, and a
//! change of one route sends that route again and not the whole assembly.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use mendy_kernel::BuildOutput;

use super::{BodyMesh, SceneCache, body_version, colored, faces_shown};
use crate::state::{Cad, DisplayStyle};

/// A component's piece of the picture: its place among the components shown.
#[derive(Component)]
pub struct Piece(usize);

/// What a mesh was made of. The shape is held: another one can then not be
/// taken for it.
struct Shared {
    mesh: Handle<Mesh>,
    _shape: Arc<BuildOutput>,
}

#[derive(Default)]
pub struct Pieces {
    version: Option<u64>,
    meshes: HashMap<u64, Shared>,
    /// For each component shown: what its mesh is made of, and its entity.
    shown: Vec<(u64, Entity)>,
}

/// A component as it was put into the picture: its shape in its own axes,
/// its first face and triangle in the picture, and where it is.
pub struct Part<'a> {
    pub shape: &'a Arc<BuildOutput>,
    pub face: usize,
    pub tri: usize,
    pub pose: mendy_document::assembly::Pose,
}

/// The picture can be drawn as pieces: a plain assembly, without a section, the
/// colors of a check or a simulation, or a flexible subassembly.
fn parts(cad: &Cad) -> Option<Vec<Part<'_>>> {
    let plain = cad.in_assembly()
        && matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded)
        && cad.eval.section.is_none()
        && cad.eval.tri_colors.is_empty()
        && !cad.sim.showing()
        && !cad.cam.showing();
    if !plain || cad.tint.len() != cad.out.mesh.tri_face.len() {
        return None;
    }
    let all = cad.asm.as_ref()?.pieces()?;
    let mut at = 0;
    for p in &all {
        if p.tri != at {
            return None;
        }
        at += p.shape.mesh.tri_face.len();
    }
    (at == cad.out.mesh.tri_face.len() && at > 0).then_some(all)
}

/// The same for all that look the same: the shape, what is shown of it, and
/// its colors.
fn key(cad: &Cad, p: &Part) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (Arc::as_ptr(p.shape) as usize).hash(&mut h);
    let faces = p.face..p.face + p.shape.faces.len();
    for f in faces.filter(|f| !faces_shown(cad, *f)) {
        (f - p.face).hash(&mut h);
    }
    // (Runs of one color, as nearly all are.)
    let tint = &cad.tint[p.tri..p.tri + p.shape.mesh.tri_face.len()];
    for run in tint.chunk_by(|a, b| a == b) {
        (run.len(), run[0].map(f32::to_bits)).hash(&mut h);
    }
    h.finish()
}

fn mesh(cad: &Cad, p: &Part) -> Mesh {
    let m = &p.shape.mesh;
    let tint = &cad.tint[p.tri..p.tri + m.tri_face.len()];
    let shown: Vec<usize> = (0..m.tri_face.len()).filter(|t| faces_shown(cad, p.face + m.tri_face[*t])).collect();
    if shown.len() == m.tri_face.len() {
        return colored(m, tint);
    }
    super::shown_colored(m, &shown, tint)
}

/// Runs before `sync_meshes`, which makes one mesh of all when this did not.
pub fn sync_pieces(
    cad: Res<Cad>,
    mut cache: ResMut<SceneCache>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    body: Query<&MeshMaterial3d<StandardMaterial>, With<BodyMesh>>,
    mut places: Query<(&Piece, &mut Transform)>,
    mut made: Local<Pieces>,
) {
    let version = body_version(&cad);
    if made.version != Some(version) {
        made.version = Some(version);
        let all = body.single().ok().and_then(|look| Some((look, parts(&cad)?)));
        cache.pieces = all.is_some();
        let old = std::mem::take(&mut made.shown);
        // Those that are drawn no more go before others come.
        let keys: Vec<u64> = all.iter().flat_map(|a| &a.1).map(|p| key(&cad, p)).collect();
        let used: std::collections::HashSet<u64> = keys.iter().copied().collect();
        made.meshes.retain(|k, _| used.contains(k));
        let mut old = old.into_iter();
        if let Some((look, all)) = all {
            for (n, (p, k)) in all.iter().zip(&keys).enumerate() {
                let shared = made.meshes.entry(*k).or_insert_with(|| Shared { mesh: meshes.add(super::non_empty(mesh(&cad, p))), _shape: p.shape.clone() });
                // (Already on its way when its look came.)
                let at = match cad.moving.as_ref().and_then(|m| m.comps.get(n)) {
                    Some(c) => place(&mendy_document::assembly::Pose { q: c.delta.0 * p.pose.q, t: c.delta.0 * p.pose.t + c.delta.1 }),
                    None => place(&p.pose),
                };
                let e = match old.next() {
                    Some((was, e)) => {
                        let mut e = commands.entity(e);
                        if was != *k {
                            // (Its box is made again with its mesh.)
                            e.insert(Mesh3d(shared.mesh.clone())).remove::<bevy::camera::primitives::Aabb>();
                        }
                        e.insert(at).id()
                    }
                    None => commands.spawn((Mesh3d(shared.mesh.clone()), look.clone(), at, Piece(n))).id(),
                };
                made.shown.push((*k, e));
            }
        }
        old.for_each(|(_, e)| commands.entity(e).despawn());
        return;
    }
    // Dragged: only moved.
    if let (true, Some(m), Some(asm)) = (cache.pieces, &cad.moving, &cad.asm) {
        let Some(all) = asm.pieces() else { return };
        for (n, mut t) in &mut places {
            if let (Some(p), Some(c)) = (all.get(n.0), m.comps.get(n.0)) {
                let (q, d) = &c.delta;
                let want = place(&mendy_document::assembly::Pose { q: *q * p.pose.q, t: *q * p.pose.t + *d });
                if *t != want {
                    *t = want;
                }
            }
        }
    }
}

fn place(p: &mendy_document::assembly::Pose) -> Transform {
    Transform { translation: p.t.as_vec3(), rotation: p.q.as_quat(), ..default() }
}

/// How many components are drawn by themselves, and with how many meshes.
#[cfg(test)]
pub fn counted(cad: &Cad) -> Option<(usize, usize)> {
    let all = parts(cad)?;
    let keys: std::collections::HashSet<u64> = all.iter().map(|p| key(cad, p)).collect();
    // All of a mesh is there: as many triangles as in the picture.
    let drawn: usize = all.iter().map(|p| mesh(cad, p).indices().map_or(0, |i| i.len() / 3)).sum();
    assert_eq!(drawn, cad.out.mesh.tri_face.len());
    Some((all.len(), keys.len()))
}
