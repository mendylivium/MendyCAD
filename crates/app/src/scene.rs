//! Viewport content: body mesh, preview, highlights, planes, edges and
//! sketch geometry.

use bevy::asset::RenderAssetUsages;
use bevy::gizmos::config::{DefaultGizmoConfigGroup, GizmoConfigGroup, GizmoConfigStore, GizmoLineStyle};
use bevy::gizmos::retained::Gizmo;
use bevy::gizmos::GizmoAsset;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mendy_document::sketch::{Constraint, DefinitionState, DistOrient, EntityKind, OffsetItem, Sketch, angle_of};
use mendy_document::*;
use mendy_kernel::RenderMesh;

use crate::state::{Cad, DisplayStyle, Mode, PmFocus, Sel, SketchTool, TrimMode};
use crate::view::{ViewInfo, visible_planes};

pub const BODY: Color = Color::srgb(0.79, 0.81, 0.85);
/// Sketches that are shown but not being edited.
pub const IDLE: Color = Color::srgb(0.45, 0.45, 0.47);
/// Other sketches, while one is edited.
pub const OTHER: Color = Color::srgb(0.62, 0.62, 0.64);
pub const PREVIEW: Color = Color::srgba(1.0, 0.85, 0.2, 0.45);

/// Lines always drawn on top (sketch, highlights).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Overlay;

/// Dashed lines on top (construction geometry, inference).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Dashed;

/// The other sketches shown while one is edited: over the model too, but
/// under the edited sketch, and thinner, so that what is drawn on top of
/// them is seen.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Behind;
/// Dimension lines and arrows: on top, thinner than the sketch, so that they
/// are not taken for its lines or the model's edges.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Dims;
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct BehindDashed;

pub mod pieces;

#[derive(Component)]
pub struct BodyMesh;
#[derive(Component)]
pub struct PreviewMesh;
/// The same shape seen through the model: what of it is inside a body.
#[derive(Component)]
pub struct PreviewInside;
/// Fainter than [`PREVIEW`], over which it lies where nothing hides it.
const PREVIEW_INSIDE: Color = Color::srgba(1.0, 0.82, 0.1, 0.28);
/// So many steps of depth that it is before everything there is.
pub const BEFORE_ALL: f32 = 2.0e9;
/// How far the light on picked faces is before them, in the smallest steps of
/// depth (6 µm each, half way through [`crate::camera::BACKOFF`]). The edges are
/// before it (see `edge_bias`), or it would hide half of each.
pub const LIFT: f32 = 8.0;
#[derive(Component)]
pub struct HighlightMesh;
#[derive(Component)]
pub struct PlanesMesh;
/// Components made transparent (Change Transparency), drawn see-through.
#[derive(Component)]
pub struct SeeThroughMesh;
/// The springs of a motion study.
#[derive(Component)]
pub struct SpringMesh;

/// The model's edges, kept on the GPU and made again only when they change
/// (drawn a frame at a time, they were all sent again for every frame).
#[derive(Component)]
pub struct EdgeLines;
/// A component dragged in an assembly, drawn by itself: its faces or its
/// edges, the `n`th of [`crate::state::Moving::comps`].
#[derive(Component)]
pub struct MovingPiece(usize);

#[derive(Resource, Default)]
pub struct SceneCache {
    body_version: u64,
    /// The components are drawn each by itself (`pieces`), and the body is empty.
    pieces: bool,
    preview_version: u64,
    highlight_key: u64,
    planes_key: String,
    /// The first and last face lit, when the lit faces were made.
    highlight_faces: Option<(usize, usize)>,
}

pub fn setup_scene(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut store: ResMut<GizmoConfigStore>, mut lines: ResMut<Assets<GizmoAsset>>) {
    let empty = || non_empty(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    commands.spawn((Gizmo { handle: lines.add(GizmoAsset::new()), line_config: default(), depth_bias: -0.00001 }, EdgeLines));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: BODY, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() })),
        Transform::IDENTITY,
        BodyMesh,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: PREVIEW, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: 6.0, ..default() })),
        Transform::IDENTITY,
        Visibility::Hidden,
        PreviewMesh,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: PREVIEW_INSIDE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: BEFORE_ALL, ..default() })),
        Transform::IDENTITY,
        Visibility::Hidden,
        PreviewInside,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: LIFT, ..default() })),
        Transform::IDENTITY,
        HighlightMesh,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        // Over a face it lies on: a sketch's fill must show on its face.
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: 7.0, ..default() })),
        Transform::IDENTITY,
        PlanesMesh,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.45, reflectance: crate::looks::DIELECTRIC, double_sided: true, cull_mode: None, ..default() })),
        Transform::IDENTITY,
        SeeThroughMesh,
    ));
    commands.spawn((
        Mesh3d(meshes.add(empty())),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.3, metallic: 0.6, reflectance: 0.5, double_sided: true, cull_mode: None, ..default() })),
        Transform::IDENTITY,
        Visibility::Hidden,
        SpringMesh,
    ));
    commands.insert_resource(GlobalAmbientLight { color: Color::WHITE, brightness: 380.0, ..default() });

    let (cfg, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    cfg.line.width = 1.4;
    cfg.depth_bias = -0.00001;
    let (cfg, _) = store.config_mut::<Overlay>();
    cfg.line.width = 2.0;
    cfg.depth_bias = -1.0;
    let (cfg, _) = store.config_mut::<Dashed>();
    cfg.line.width = 1.5;
    cfg.depth_bias = -1.0;
    cfg.line.style = GizmoLineStyle::Dashed { gap_scale: 3.0, line_scale: 6.0 };
    let (cfg, _) = store.config_mut::<Behind>();
    cfg.line.width = 1.4;
    cfg.depth_bias = -0.99;
    let (cfg, _) = store.config_mut::<Dims>();
    cfg.line.width = 1.0;
    cfg.depth_bias = -1.0;
    let (cfg, _) = store.config_mut::<BehindDashed>();
    cfg.line.width = 1.1;
    cfg.depth_bias = -0.99;
    cfg.line.style = GizmoLineStyle::Dashed { gap_scale: 3.0, line_scale: 6.0 };
}

/// The springs, made again when they changed.
pub fn sync_springs(cad: Res<Cad>, mut seen: Local<u64>, mut q: Query<(&Mesh3d, &mut Visibility), With<SpringMesh>>, mut meshes: ResMut<Assets<Mesh>>) {
    let Ok((h, mut vis)) = q.single_mut() else { return };
    let want = if cad.springs.is_some() && cad.asm.is_some() && cad.sketch.is_none() { Visibility::Inherited } else { Visibility::Hidden };
    if *vis != want {
        *vis = want;
    }
    if *seen != cad.springs_version {
        *seen = cad.springs_version;
        if let (Some(mut m), Some(s)) = (meshes.get_mut(&h.0), &cad.springs) {
            let mut mesh = to_bevy_mesh(s, None, None);
            // Each spring in its own color; vertex colors are linear.
            let c = crate::assembly::SPRING_STEEL;
            let mut colors = cad.spring_colors.clone();
            colors.resize(s.positions.len(), [c[0], c[1], c[2], 1.0]);
            let colors: Vec<[f32; 4]> = colors.into_iter().map(|c| Color::srgba(c[0], c[1], c[2], c[3]).to_linear().to_f32_array()).collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
            *m = non_empty(mesh);
        }
    }
}

/// The model edges drawn in this style by [`sync_edges`] (the others are drawn
/// a frame at a time: dashes that follow the zoom, and wireframe on top).
fn kept_edges(cad: &Cad) -> bool {
    cad.moving.is_none() && matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::HiddenRemoved | DisplayStyle::HiddenVisible)
}

/// Lines kept on the GPU drawn as the frame-at-a-time model edges are:
/// their width, and how far in front of the faces.
fn like_edges(g: &mut Mut<Gizmo>, store: &GizmoConfigStore) {
    let (cfg, _) = store.config::<DefaultGizmoConfigGroup>();
    if g.depth_bias != cfg.depth_bias || g.line_config.width != cfg.line.width || g.line_config.perspective != cfg.line.perspective {
        g.depth_bias = cfg.depth_bias;
        g.line_config = cfg.line.clone();
    }
}

/// The model edges, made again only when the model, the style, what is
/// hidden or the edge color changed.
pub fn sync_edges(cad: Res<Cad>, store: Res<GizmoConfigStore>, mut lines: ResMut<Assets<GizmoAsset>>, mut q: Query<&mut Gizmo, With<EdgeLines>>, mut key: Local<u64>) {
    let Ok(mut g) = q.single_mut() else { return };
    like_edges(&mut g, &store);
    let kept = kept_edges(&cad) && !cad.ai.hide;
    let col = crate::prefs::edge();
    let (hatch, dark) = (crate::prefs::get().section_hatch, crate::looks::dark_view(&cad));
    // On a dark background dark lines so faint would not be seen.
    let faint = if dark { Color::srgba(0.85, 0.88, 0.94, 0.22) } else { col.with_alpha(0.28) };
    let k = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let ways = cad.cam.lines && crate::cam::active(&cad);
        (if ways { cad.cam.version } else { 0 }, cad.cam.showing(), ways).hash(&mut h);
        (cad.sim.version, cad.sim.showing(), cad.uid, cad.out_version, kept, cad.eval.version, cad.eval.section.is_some(), hatch, dark, &cad.hidden).hash(&mut h);
        col.to_srgba().to_f32_array().map(f32::to_bits).hash(&mut h);
        h.finish()
    };
    if *key == k {
        return;
    }
    *key = k;
    let mut a = GizmoAsset::new();
    for (l, c) in crate::cam::lines(&cad) {
        a.linestrip(l, c);
    }
    if cad.cam.showing() {
        // (The stock has no edges.)
    } else if let Some(found) = crate::sim::lines(&cad) {
        let col = if cad.sim.field == Some(crate::sim::Field::Mesh) { col.with_alpha(0.45) } else { col };
        for [p, q, r] in found {
            a.linestrip([p, q, r], col);
        }
    } else if kept {
        let cut = cad.eval.section.as_ref().map(|s| s.cut.edges.as_slice());
        for e in cut.unwrap_or(&cad.out.edges).iter().filter(|e| cut.is_some() || !cad.body_hidden(e.solid) && e.solid != usize::MAX) {
            a.linestrip(e.points.iter().map(|p| p.as_vec3()), col);
        }
    }
    if let Some(s) = &cad.eval.section {
        if hatch {
            for ([p, q], dark) in &s.hatch {
                a.line(*p, *q, if *dark { Color::srgba(0.75, 0.78, 0.84, 0.4) } else { col.with_alpha(0.55) });
            }
        }
        for e in s.rest.iter().flat_map(|r| &r.0.edges) {
            a.linestrip(e.points.iter().map(|p| p.as_vec3()), faint);
        }
    }
    if let Some(mut x) = lines.get_mut(&g.handle) {
        *x = a;
    }
}

/// Components dragged in an assembly: each drawn by itself, made once when
/// the drag starts and then only moved; the lit faces move with the
/// component they are on.
#[allow(clippy::too_many_arguments)]
pub fn sync_moving(
    cad: Res<Cad>,
    cache: Res<SceneCache>,
    store: Res<GizmoConfigStore>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lines: ResMut<Assets<GizmoAsset>>,
    body: Query<&MeshMaterial3d<StandardMaterial>, With<BodyMesh>>,
    mut pieces: Query<(Entity, &MovingPiece, &mut Transform, Option<&mut Gizmo>), Without<HighlightMesh>>,
    mut lit: Query<(&mut Transform, &mut Visibility), (With<HighlightMesh>, Without<MovingPiece>)>,
    mut made: Local<u64>,
) {
    let place = |d: &(DQuat, DVec3)| Transform { translation: d.1.as_vec3(), rotation: d.0.as_quat(), ..default() };
    let Some(m) = &cad.moving else {
        if *made != 0 {
            *made = 0;
            for (e, ..) in &pieces {
                commands.entity(e).despawn();
            }
        }
        if let Ok((mut t, mut v)) = lit.single_mut() {
            if *t != Transform::IDENTITY {
                *t = Transform::IDENTITY;
            }
            if *v != Visibility::Inherited {
                *v = Visibility::Inherited;
            }
        }
        return;
    };
    if *made != m.id {
        *made = m.id;
        for (e, ..) in &pieces {
            commands.entity(e).despawn();
        }
        let material = body.single().ok().cloned();
        let col = crate::prefs::edge();
        let out = &cad.out;
        let colored = cad.tint.len() == out.mesh.tri_face.len();
        for (n, mc) in m.comps.iter().enumerate() {
            let at = place(&mc.delta);
            let v0 = mc.verts.start as u32;
            let tris: Vec<usize> = mc.tris.clone().filter(|t| !out.faces.get(out.mesh.tri_face[*t]).is_some_and(|f| cad.body_hidden(f.solid))).filter(|t| out.mesh.indices[t * 3..t * 3 + 3].iter().all(|i| mc.verts.contains(&(*i as usize)))).collect();
            // (Drawn as pieces already, they are moved as they are.)
            if let (false, Some(material)) = (tris.is_empty() || cache.pieces, &material) {
                let sub = RenderMesh {
                    positions: out.mesh.positions[mc.verts.clone()].to_vec(),
                    normals: out.mesh.normals[mc.verts.clone()].to_vec(),
                    indices: tris.iter().flat_map(|t| out.mesh.indices[t * 3..t * 3 + 3].iter().map(|i| i - v0)).collect(),
                    tri_face: tris.iter().map(|t| out.mesh.tri_face[*t]).collect(),
                };
                let mesh = if colored {
                    let colors: Vec<[f32; 4]> = tris.iter().map(|t| cad.tint[*t]).collect();
                    colored_mesh(&sub, &colors)
                } else {
                    to_bevy_mesh(&sub, None, None)
                };
                commands.spawn((Mesh3d(meshes.add(mesh)), material.clone(), at, MovingPiece(n)));
            }
            if cad.display == DisplayStyle::ShadedEdges {
                let mut a = GizmoAsset::new();
                for e in out.edges[mc.edges.clone()].iter().filter(|e| !cad.body_hidden(e.solid) && e.solid != usize::MAX) {
                    // Where they were shown; the piece's place moves them.
                    a.linestrip(e.points.iter().map(|p| p.as_vec3()), col);
                }
                let (cfg, _) = store.config::<DefaultGizmoConfigGroup>();
                commands.spawn((Gizmo { handle: lines.add(a), line_config: cfg.line.clone(), depth_bias: cfg.depth_bias }, at, MovingPiece(n)));
            }
        }
    }
    for (_, p, mut t, g) in &mut pieces {
        if let Some(mc) = m.comps.get(p.0) {
            let want = place(&mc.delta);
            if *t != want {
                *t = want;
            }
        }
        if let Some(mut g) = g {
            like_edges(&mut g, &store);
        }
    }
    // The lit faces: with their component, or not at all while it moves.
    if let Ok((mut t, mut v)) = lit.single_mut() {
        let on = cache.highlight_faces.map(|(a, b)| m.comps.iter().find(|c| c.faces.contains(&a) && c.faces.contains(&b)));
        let (want_t, want_v) = match on {
            None => (Transform::IDENTITY, Visibility::Inherited),
            Some(Some(c)) => (place(&c.delta), Visibility::Inherited),
            Some(None) => (Transform::IDENTITY, Visibility::Hidden),
        };
        if *t != want_t {
            *t = want_t;
        }
        if *v != want_v {
            *v = want_v;
        }
    }
}

/// wgpu dislikes zero-sized buffers: give empty meshes one degenerate triangle.
pub fn non_empty(mut m: Mesh) -> Mesh {
    let n = m.attribute(Mesh::ATTRIBUTE_POSITION).map_or(0, |a| a.len());
    if n == 0 {
        let has_color = m.attribute(Mesh::ATTRIBUTE_COLOR).is_some();
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3]);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 3]);
        if has_color {
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 3]);
        }
        m.insert_indices(Indices::U32(vec![0, 1, 2]));
    }
    m
}

pub(crate) fn to_bevy_mesh(m: &RenderMesh, tris: Option<&[usize]>, color: Option<[f32; 4]>) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    match tris {
        None => {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
            if let Some(c) = color {
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![c; m.positions.len()]);
            }
            mesh.insert_indices(Indices::U32(m.indices.clone()));
        }
        Some(t) => {
            let mut pos = vec![];
            let mut nor = vec![];
            for &ti in t {
                for k in 0..3 {
                    let i = m.indices[ti * 3 + k] as usize;
                    pos.push(m.positions[i]);
                    nor.push(m.normals[i]);
                }
            }
            let n = pos.len();
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![color.unwrap_or([1.0; 4]); n]);
            mesh.insert_indices(Indices::U32((0..n as u32).collect()));
        }
    }
    mesh
}

/// A mesh with a color for each triangle.
fn colored_mesh(m: &RenderMesh, colors: &[[f32; 4]]) -> Mesh {
    indexed_colored(m, None, colors).unwrap_or_else(|| {
        let all: Vec<usize> = (0..colors.len()).collect();
        let mut mesh = to_bevy_mesh(m, Some(&all), None);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.iter().flat_map(|c| [*c; 3]).collect::<Vec<[f32; 4]>>());
        mesh
    })
}

/// The model with a color for each triangle, keeping its vertices shared:
/// a third of the vertices a triangle each would take. None when a vertex
/// is shared by triangles of two colors (then each triangle needs its own).
pub(crate) fn indexed_colored(m: &RenderMesh, tris: Option<&[usize]>, colors: &[[f32; 4]]) -> Option<Mesh> {
    let mut col: Vec<Option<[f32; 4]>> = vec![None; m.positions.len()];
    let mut idx: Vec<u32> = Vec::with_capacity(tris.map_or(m.indices.len(), |t| t.len() * 3));
    let mut take = |t: usize| {
        for &i in &m.indices[t * 3..t * 3 + 3] {
            match &mut col[i as usize] {
                Some(c) if *c != colors[t] => return false,
                c => *c = Some(colors[t]),
            }
            idx.push(i);
        }
        true
    };
    let all = match tris {
        Some(t) => t.iter().all(|t| take(*t)),
        None => (0..colors.len()).all(&mut take),
    };
    // Nothing shown: the empty mesh is made where it always was.
    if !all || idx.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col.into_iter().map(|c| c.unwrap_or([1.0; 4])).collect::<Vec<[f32; 4]>>());
    mesh.insert_indices(Indices::U32(idx));
    Some(mesh)
}

/// A mesh with a color for each triangle, or none of its own.
pub(crate) fn colored(m: &RenderMesh, colors: &[[f32; 4]]) -> Mesh {
    if colors.is_empty() || colors.len() != m.tri_face.len() {
        return to_bevy_mesh(m, None, None);
    }
    indexed_colored(m, None, colors).unwrap_or_else(|| {
        let all: Vec<usize> = (0..colors.len()).collect();
        let mut mesh = to_bevy_mesh(m, Some(&all), None);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.iter().flat_map(|c| [*c; 3]).collect::<Vec<[f32; 4]>>());
        mesh
    })
}

fn rgba(c: Color, a: f32) -> [f32; 4] {
    let s = c.to_srgba();
    // Vertex colors are linear.
    let l = Color::srgba(s.red, s.green, s.blue, a).to_linear();
    [l.red, l.green, l.blue, a]
}

/// Another number whenever the faces of the model are to be drawn anew.
fn body_version(cad: &Cad) -> u64 {
    (cad.sim.version << 32).wrapping_add(cad.cam.version << 40).wrapping_add((cad.cam.showing() as u64) << 1).wrapping_add(cad.sim.showing() as u64).wrapping_add(cad.shape_version.wrapping_mul(1 << 24)).wrapping_add(cad.eval.version).wrapping_add(cad.looks.stamp << 48).wrapping_add(matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded) as u64)
}

/// Whether a face is drawn with the model: not of a hidden or a transparent
/// body, nor one that has an appearance of its own over it.
fn faces_shown(cad: &Cad, face: usize) -> bool {
    !cad.out.faces.get(face).is_some_and(|f| cad.body_hidden(f.solid) || cad.body_see_through(f.solid)) && !crate::looks::covered(cad, face)
}

/// These triangles alone, each in its color.
fn shown_colored(m: &RenderMesh, tris: &[usize], colors: &[[f32; 4]]) -> Mesh {
    indexed_colored(m, Some(tris), colors).unwrap_or_else(|| {
        let mut mesh = to_bevy_mesh(m, Some(tris), None);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, tris.iter().flat_map(|t| [colors[*t]; 3]).collect::<Vec<[f32; 4]>>());
        mesh
    })
}

#[allow(clippy::too_many_arguments)]
pub fn sync_meshes(
    cad: Res<Cad>,
    mut cache: ResMut<SceneCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut body: Query<(&Mesh3d, &mut Visibility), (With<BodyMesh>, Without<PreviewMesh>, Without<HighlightMesh>, Without<PlanesMesh>)>,
    mut preview: Query<(&Mesh3d, &mut Visibility), (With<PreviewMesh>, Without<BodyMesh>, Without<HighlightMesh>, Without<PlanesMesh>)>,
    mut inside: Query<(&Mesh3d, &mut Visibility), (With<PreviewInside>, Without<PreviewMesh>, Without<BodyMesh>, Without<HighlightMesh>, Without<PlanesMesh>)>,
    highlight: Query<&Mesh3d, (With<HighlightMesh>, Without<BodyMesh>, Without<PreviewMesh>, Without<PlanesMesh>)>,
    planes: Query<&Mesh3d, (With<PlanesMesh>, Without<BodyMesh>, Without<PreviewMesh>, Without<HighlightMesh>)>,
    ghost: Query<&Mesh3d, (With<SeeThroughMesh>, Without<BodyMesh>, Without<PreviewMesh>, Without<HighlightMesh>, Without<PlanesMesh>)>,
) {
    if let Ok((h, mut vis)) = body.single_mut() {
        let version = body_version(&cad);
        if cache.body_version != version {
            cache.body_version = version;
            if let Some(mut m) = meshes.get_mut(&h.0) {
                // Leave out the triangles of hidden bodies.
                let some = cad.looks.face.iter().enumerate().any(|f| *f.1 > 0 && crate::looks::covered(&cad, f.0));
                let see = cad.see_through.contains(&true);
                let shown: Option<Vec<usize>> = (some || cad.hidden.contains(&true) || see).then(|| {
                    let faces = &cad.out.mesh.tri_face;
                    (0..faces.len()).filter(|t| faces_shown(&cad, faces[*t])).collect()
                });
                let colors = if cad.eval.tri_colors.is_empty() { &cad.tint } else { &cad.eval.tri_colors };
                *m = non_empty(if cache.pieces {
                    to_bevy_mesh(&RenderMesh::default(), None, None)
                } else if let Some(found) = crate::cam::model(&cad).or_else(|| crate::sim::model(&cad)) {
                    found
                } else if let Some(s) = &cad.eval.section {
                    colored(&s.cut.mesh, &s.colors)
                } else if !colors.is_empty() && colors.len() == cad.out.mesh.tri_face.len() {
                    match &shown {
                        Some(tris) => shown_colored(&cad.out.mesh, tris, colors),
                        None => colored(&cad.out.mesh, colors),
                    }
                } else {
                    to_bevy_mesh(&cad.out.mesh, shown.as_deref(), None)
                });
            }
        // The transparent ones on their own, faint.
        let see = cad.see_through.contains(&true);
            if let Some(mut g) = ghost.single().ok().and_then(|g| meshes.get_mut(&g.0)) {
                *g = non_empty(if let Some((rest, colors)) = cad.eval.section.as_ref().and_then(|s| s.rest.as_ref()) {
                    // What a section takes off.
                    let c = cad.doc.color;
                    let one = Color::srgb(c[0], c[1], c[2]).to_linear();
                    let faint: Vec<[f32; 4]> = (0..rest.mesh.tri_face.len()).map(|t| colors.get(t).copied().unwrap_or([one.red, one.green, one.blue, 1.0])).map(|c| [c[0], c[1], c[2], 0.07]).collect();
                    colored(&rest.mesh, &faint)
                } else {
                    let faces = &cad.out.mesh.tri_face;
                    let tris: Vec<usize> = if see && cad.eval.section.is_none() { (0..faces.len()).filter(|t| cad.out.faces.get(faces[*t]).is_some_and(|f| cad.body_see_through(f.solid) && !cad.body_hidden(f.solid))).collect() } else { vec![] };
                    let tint = |t: usize| cad.tint.get(t).copied().unwrap_or([0.6, 0.6, 0.6, 1.0]);
                    let mut mesh = to_bevy_mesh(&cad.out.mesh, Some(&tris), None);
                    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, tris.iter().flat_map(|t| {
                        let c = tint(*t);
                        [[c[0], c[1], c[2], 0.15]; 3]
                    }).collect::<Vec<[f32; 4]>>());
                    mesh
                });
            }
        }
        let shown = matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded) || !cad.eval.tri_colors.is_empty() || cad.eval.section.is_some() || cad.sim.showing() || cad.cam.showing();
        // Components being dragged are drawn as pieces (`sync_moving`).
        let want = if shown && cad.moving.is_none() && !cache.pieces && !cad.ai.hide { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
    if let Ok((h, mut vis)) = preview.single_mut() {
        if cache.preview_version != cad.preview_version {
            cache.preview_version = cad.preview_version;
            for h in [Some(&h.0), inside.single().ok().map(|i| &i.0.0)].into_iter().flatten() {
                if let (Some(mut m), Some(t)) = (meshes.get_mut(h), &cad.preview_tool) {
                    *m = non_empty(to_bevy_mesh(t, None, None));
                }
            }
        }
        let shown = |on: bool| if on { Visibility::Inherited } else { Visibility::Hidden };
        let want = shown(cad.preview_tool.is_some() && cad.pm.is_some());
        if *vis != want {
            *vis = want;
        }
        // It is seen where it is inside a body as well: a cut, or the face a
        // chamfer makes.
        if let Ok((_, mut vis)) = inside.single_mut() {
            if *vis != want {
                *vis = want;
            }
        }
    }
    // Face highlights.
    if let Ok(h) = highlight.single() {
        let mut faces: Vec<(usize, [f32; 4])> = vec![];
        // While an appearance is chosen, the color must be seen.
        for s in cad.selection.iter().filter(|_| cad.look_edit.is_none()) {
            if let Sel::Face(f) = s {
                faces.push((*f, rgba(crate::prefs::select(), 0.45)));
            }
        }
        for f in crate::sim::lit(&cad).into_iter().chain(crate::cam::lit(&cad).0) {
            faces.push((f, rgba(crate::prefs::select(), 0.45)));
        }
        if let Some(pm) = &cad.pm {
            for f in pm_faces(&cad, pm) {
                faces.push((f, rgba(crate::prefs::select(), 0.45)));
            }
        }
        // Those of a feature selected or pointed at in the tree. (The model may
        // just have changed: they are found again with the next frame.)
        if cad.look_edit.is_none() && cad.feature_faces_for.1 == cad.out_version && !cad.in_assembly() {
            for (f, hot) in &cad.feature_faces {
                faces.push((*f, if *hot { rgba(crate::prefs::hover(), 0.35) } else { rgba(crate::prefs::select(), 0.45) }));
            }
        }
        // The faces of a mate selected or pointed at in the tree.
        let mates = crate::view::mate_lit(&cad);
        for (m, hot) in &mates {
            if let Sel::Face(f) = m {
                faces.push((*f, if *hot { rgba(crate::prefs::hover(), 0.5) } else { rgba(crate::prefs::select(), 0.45) }));
            }
        }
        if let Some(Sel::Face(f)) = cad.hover {
            if cad.mode() == Mode::Part || cad.sketch.as_ref().is_some_and(|s| matches!(s.tool, SketchTool::Select | SketchTool::Convert | SketchTool::Offset)) {
                faces.push((f, rgba(crate::prefs::hover(), 0.35)));
            }
        }
        // Whole bodies, pointed at or selected in the tree.
        let mut comps: Vec<(u32, [f32; 4])> = cad.selection.iter().filter_map(|s| if let Sel::Comp(c) = s { Some((*c, rgba(crate::prefs::select(), 0.45))) } else { None }).collect();
        if let Some(Sel::Comp(c)) = cad.hover {
            comps.push((c, rgba(crate::prefs::hover(), 0.35)));
        }
        for (m, hot) in &mates {
            if let Sel::Comp(c) = m {
                comps.push((*c, if *hot { rgba(crate::prefs::hover(), 0.35) } else { rgba(crate::prefs::select(), 0.45) }));
            }
        }
        let mut bodies: Vec<(usize, [f32; 4])> = cad.selection.iter().filter(|_| cad.look_edit.is_none()).filter_map(|s| if let Sel::Body(b) = s { Some((*b, rgba(crate::prefs::select(), 0.45))) } else { None }).collect();
        if let Some(crate::state::PmState { draft: FeatureKind::CopyBody { bodies: marks, .. } | FeatureKind::Mirror { bodies: marks, .. } | FeatureKind::LinearPattern { more: PatternMore { bodies: marks, .. }, .. } | FeatureKind::CircularPattern { more: PatternMore { bodies: marks, .. }, .. }, .. }) = &cad.pm {
            bodies.extend(marks.iter().filter_map(|m| cad.find_body(m)).map(|b| (b, rgba(crate::prefs::select(), 0.45))));
        }
        if let Some(crate::state::PmState { draft: FeatureKind::Extra(e), .. }) = &cad.pm {
            bodies.extend(e.marks().iter().filter_map(|m| cad.find_body(m)).map(|b| (b, rgba(crate::prefs::select(), 0.45))));
        }
        if let Some(pm) = cad.pm.as_ref().filter(|p| !p.scope.all && p.draft.has_scope()) {
            bodies.extend(pm.scope.bodies.iter().filter_map(|m| cad.find_body(m)).map(|b| (b, rgba(crate::prefs::select(), 0.45))));
        }
        if let (Some(Sel::Face(f)), true) = (cad.pm_hot, cad.pm.is_some()) {
            faces.push((f, rgba(crate::prefs::hover(), 0.55)));
        }
        if let (Some(Sel::Body(b)), true) = (cad.pm_hot, cad.pm.is_some()) {
            bodies.push((b, rgba(crate::prefs::hover(), 0.55)));
        }
        if let Some(Sel::Body(b)) = cad.hover {
            bodies.push((b, rgba(crate::prefs::hover(), 0.35)));
        }
        if let Some(a) = &cad.asm {
            bodies.extend(comps.into_iter().flat_map(|(id, c)| a.bodies_of(id).map(move |b| (b, c))));
        }
        for (b, c) in bodies {
            if !cad.body_hidden(b) {
                faces.extend(cad.out.faces.iter().enumerate().filter(|(_, f)| f.solid == b).map(|(i, _)| (i, c)));
            }
        }
        // A whole body of an imported mesh is thousands of faces: the key is
        // hashed, not written out, and the triangles are gone through once.
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for (f, c) in &faces {
                f.hash(&mut h);
                c.map(f32::to_bits).hash(&mut h);
            }
            (cad.shape_version, cad.eval.version).hash(&mut h);
            h.finish()
        };
        if key != cache.highlight_key {
            cache.highlight_key = key;
            cache.highlight_faces = faces.iter().map(|f| f.0).fold(None, |r, f| Some(r.map_or((f, f), |(a, b): (usize, usize)| (a.min(f), b.max(f)))));
            let m = &cad.out.mesh;
            let mut all = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            let mut pos: Vec<[f32; 3]> = vec![];
            let mut nor: Vec<[f32; 3]> = vec![];
            let mut col: Vec<[f32; 4]> = vec![];
            let mut colors: std::collections::HashMap<usize, Vec<[f32; 4]>> = std::collections::HashMap::new();
            for (f, c) in &faces {
                colors.entry(*f).or_default().push(*c);
            }
            for (ti, tf) in m.tri_face.iter().enumerate() {
                let Some(cs) = colors.get(tf) else { continue };
                let gone = cad.eval.section.as_ref().is_some_and(|s| s.removed((0..3).map(|k| Vec3::from(m.positions[m.indices[ti * 3 + k] as usize]).as_dvec3()).sum::<DVec3>() / 3.0));
                if gone {
                    continue;
                }
                for c in cs {
                    for k in 0..3 {
                        let i = m.indices[ti * 3 + k] as usize;
                        pos.push(m.positions[i]);
                        nor.push(m.normals[i]);
                        col.push(*c);
                    }
                }
            }
            let n = pos.len() as u32;
            all.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            all.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
            all.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
            all.insert_indices(Indices::U32((0..n).collect()));
            if let Some(mut mm) = meshes.get_mut(&h.0) {
                *mm = non_empty(all);
            }
        }
    }
    // Plane fills.
    if let Ok(h) = planes.single() {
        let waiting = waiting_for_plane(&cad);
        let vp = visible_planes(&cad, waiting);
        let mates = crate::view::mate_lit(&cad);
        // The sketch being edited: its closed contours are filled, as in
        // SolidWorks, so that it shows when a contour is closed.
        let fill_of = cad.sketch.as_ref().and_then(|s| cad.doc.sketch(s.feature).map(|sk| (sk, s.frame)));
        let fill_key = fill_of.map(|(sk, f)| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for p in &sk.points {
                (p.pos.x.to_bits(), p.pos.y.to_bits(), p.deleted).hash(&mut h);
            }
            for e in &sk.entities {
                (e.deleted, e.construction).hash(&mut h);
            }
            (sk.texts.len(), f.origin.x.to_bits(), f.origin.z.to_bits()).hash(&mut h);
            h.finish()
        });
        // Areas of a sketch being picked for Selected Contours.
        let areas_of = crate::contours::picking(&cad)
            .then(|| crate::contours::picks(&cad))
            .flatten()
            .and_then(|(id, picks)| cad.contour_areas.as_ref().filter(|a| a.0 == id).and_then(|a| cad.out.frames.get(&id).map(|f| (a.2.clone(), a.1, *f, picks.to_vec()))));
        let areas_key = areas_of.as_ref().map(|(_, k, _, picks)| (*k, format!("{picks:?}"), cad.contour_hot));
        let key = format!("{:?}{:?}{:?}{}{:?}{:?}", vp.iter().map(|p| (p.0, p.2 as i32)).collect::<Vec<_>>(), cad.hover, cad.selection, cad.out_version, fill_key, areas_key);
        if key != cache.planes_key {
            cache.planes_key = key;
            let mut pos: Vec<[f32; 3]> = vec![];
            let mut col: Vec<[f32; 4]> = vec![];
            for (sel, f, ext) in vp {
                let c = if crate::view::lit(&cad, &mates, sel) == Some(false) {
                    rgba(crate::prefs::select(), 0.25)
                } else if crate::view::lit(&cad, &mates, sel) == Some(true) {
                    rgba(crate::prefs::hover(), 0.22)
                } else {
                    rgba(Color::srgb(0.55, 0.72, 0.95), 0.16)
                };
                let h = ext as f64 * 0.5;
                let q = [DVec2::new(-h, -h), DVec2::new(h, -h), DVec2::new(h, h), DVec2::new(-h, h)].map(|p| f.to_world(p).as_vec3().to_array());
                for i in [0, 1, 2, 0, 2, 3] {
                    pos.push(q[i]);
                    col.push(c);
                }
            }
            if let Some((sk, f)) = fill_of {
                let c = rgba(Color::srgb(0.55, 0.62, 0.78), 0.28);
                // Where contours cross, each area they bound is filled.
                let regions = if mendy_document::profile::contours_cross(sk).is_some() {
                    let a = mendy_document::profile::Areas::of(sk);
                    (0..a.len()).map(|k| a.region(k)).collect()
                } else {
                    mendy_document::profile::regions(sk)
                };
                for r in regions {
                    for t in mendy_document::profile::fill_triangles(&r) {
                        for p in t {
                            pos.push(f.to_world(p).as_vec3().to_array());
                            col.push(c);
                        }
                    }
                }
            }
            if let Some((a, _, f, picks)) = &areas_of {
                let picked = crate::contours::picked(a, picks);
                for k in 0..a.len() {
                    let c = if picked.contains(&k) {
                        rgba(crate::prefs::select(), 0.45)
                    } else if cad.contour_hot == Some(k) {
                        rgba(crate::prefs::hover(), 0.35)
                    } else {
                        rgba(Color::srgb(0.55, 0.62, 0.78), 0.18)
                    };
                    for t in mendy_document::profile::fill_triangles(&a.region(k)) {
                        for p in t {
                            pos.push(f.to_world(p).as_vec3().to_array());
                            col.push(c);
                        }
                    }
                }
            }
            let n = pos.len();
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; n]);
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
            mesh.insert_indices(Indices::U32((0..n as u32).collect()));
            if let Some(mut m) = meshes.get_mut(&h.0) {
                *m = non_empty(mesh);
            }
        }
    }
}

#[derive(Component)]
pub struct GhostMesh;

/// The neighbours of a part that is edited in its assembly.
pub fn sync_ghost(cad: Res<Cad>, mut commands: Commands, body: Query<&MeshMaterial3d<StandardMaterial>, With<BodyMesh>>, mut shown: Local<Option<std::sync::Arc<mendy_kernel::BuildOutput>>>, old: Query<Entity, With<GhostMesh>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let same = match (&*shown, &cad.ghost) {
        (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if same {
        return;
    }
    *shown = cad.ghost.clone();
    for e in &old {
        commands.entity(e).despawn();
    }
    if let Some(g) = cad.ghost.as_ref().filter(|g| !g.mesh.indices.is_empty()) {
        let colored = cad.ghost_tint.len() == g.mesh.tri_face.len();
        let (mesh, look) = if let (true, Some(own)) = (colored, body.single().ok()) {
            (colored_mesh(&g.mesh, &cad.ghost_tint), own.0.clone())
        } else {
            let look = StandardMaterial { base_color: Color::srgba(0.6, 0.7, 0.85, 0.28), alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, ..default() };
            (to_bevy_mesh(&g.mesh, None, None), mats.add(look))
        };
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(look), Transform::IDENTITY, GhostMesh));
    }
}

/// Faces referenced by the open PropertyManager (resolved to current indices).
pub fn pm_faces(cad: &Cad, pm: &crate::state::PmState) -> Vec<usize> {
    let refs: Vec<FaceRef> = match &pm.draft {
        FeatureKind::Fillet { faces, more, .. } => faces.iter().chain(&more.faces2).chain(&more.center).copied().collect(),
        FeatureKind::Chamfer { faces, .. } | FeatureKind::Shell { faces, .. } => faces.clone(),
        FeatureKind::Mirror { plane: PlaneRef::Face(r), .. } => vec![*r],
        FeatureKind::RefPlane { base: PlaneRef::Face(r), .. } => vec![*r],
        FeatureKind::Extra(e) => e.faces(),
        _ => vec![],
    };
    refs.iter().filter_map(|r| find_face(cad, r)).collect()
}

pub fn find_face(cad: &Cad, r: &FaceRef) -> Option<usize> {
    let planar = r.normal.length_squared() > 0.5;
    cad.out
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| if planar { f.planar && f.normal.dot(r.normal) > 0.999 } else { !f.planar })
        .min_by(|a, b| mendy_kernel::face_gap(a.1, r).total_cmp(&mendy_kernel::face_gap(b.1, r)))
        .filter(|(_, f)| f.center.distance(r.point) < 1e-3 + cad.model_extent() as f64 * 0.5)
        .map(|(i, _)| i)
}

pub fn find_edge(cad: &Cad, r: &EdgeRef) -> Option<usize> {
    cad.out
        .edges
        .iter()
        .enumerate()
        .min_by(|a, b| {
            let sc = |e: &mendy_kernel::EdgeInfo| e.edge_ref().mid.distance(r.mid);
            sc(a.1).total_cmp(&sc(b.1))
        })
        .map(|(i, _)| i)
}

pub fn waiting_for_plane(cad: &Cad) -> bool {
    cad.awaiting_sketch_plane || cad.pm.as_ref().is_some_and(|p| matches!(p.focus, PmFocus::Plane | PmFocus::Plane2 | PmFocus::HoleFace | PmFocus::SplitTool) || matches!(p.focus, PmFocus::Extra(slot) if crate::extra_ui::wants_plane(&p.draft, slot)) || (p.focus == PmFocus::UpTo && matches!(&p.draft, FeatureKind::Extrude { params, .. } if params.end == EndCondition::UpToSurface)) || (p.focus == PmFocus::UpTo2 && matches!(&p.draft, FeatureKind::Extrude { params, .. } if matches!(params.dir2, Some((EndCondition::UpToSurface, _))))) || (p.focus == PmFocus::From && matches!(&p.draft, FeatureKind::Extrude { params, .. } if params.from_kind() == FromKind::Surface)) || (p.focus == PmFocus::Sketch && sketch_missing(p)))
}

fn sketch_missing(pm: &crate::state::PmState) -> bool {
    matches!(pm.draft, FeatureKind::Extrude { sketch: FeatureId(0), .. } | FeatureKind::Revolve { sketch: FeatureId(0), .. })
}

// ---------------------------------------------------------------------
// Gizmo drawing
// ---------------------------------------------------------------------

pub fn draw_scene(cad: Res<Cad>, vi: Res<ViewInfo>, mut rims: Local<crate::looks::Rims>, mut g: Gizmos, mut ov: Gizmos<Overlay>, mut dash: Gizmos<Dashed>, mut behind: Gizmos<Behind>, mut behind_dash: Gizmos<BehindDashed>, mut dims: Gizmos<Dims>) {
    let edge_col = crate::prefs::edge();
    // Model edges
    if cad.display != DisplayStyle::Shaded {
        let cut = cad.eval.section.as_ref().map(|s| s.cut.edges.as_slice());
        for e in cut.unwrap_or(&cad.out.edges).iter().filter(|e| cut.is_some() || !cad.body_hidden(e.solid) && e.solid != usize::MAX) {
            let pts = e.points.iter().map(|p| p.as_vec3());
            // The lines themselves are kept on the GPU (`sync_edges`).
            match cad.display {
                DisplayStyle::Wireframe => ov.linestrip(pts, edge_col),
                DisplayStyle::HiddenVisible => {
                    // What is in front covers its dashes with a line.
                    for (a, b) in dashes(&pts.collect::<Vec<_>>(), vi.scale) {
                        ov.line(a, b, edge_col.with_alpha(0.45));
                    }
                }
                _ => {}
            }
        }
        // The outline of what is round.
        if cut.is_none() && !cad.sim.showing() && !cad.cam.showing() && matches!(cad.display, DisplayStyle::Wireframe | DisplayStyle::HiddenVisible | DisplayStyle::HiddenRemoved) {
            rims.update(&cad);
            let eye = vi.eye.map(|e| vi.target - vi.forward() * e);
            for (a, b) in rims.seen(&cad, vi.forward(), eye, vi.scale) {
                match cad.display {
                    DisplayStyle::Wireframe => ov.line(a, b, edge_col),
                    DisplayStyle::HiddenVisible => {
                        for (a, b) in dashes(&[a, b], vi.scale) {
                            ov.line(a, b, edge_col.with_alpha(0.45));
                        }
                        g.line(a, b, edge_col);
                    }
                    _ => g.line(a, b, edge_col),
                }
            }
        }
    }
    if let Some(ghost) = &cad.ghost {
        // Picked for Convert Entities.
        let picked = cad.sketch.as_ref().map_or(&[][..], |s| &s.ts.ghost_convert[..]);
        // A face of another component picked to sketch on: its outline.
        let face = cad.ghost_face.and_then(|g| ghost.faces.get(g.0)).map_or(&[][..], |f| &f.edges[..]);
        for (i, e) in ghost.edges.iter().enumerate() {
            if picked.contains(&i) || face.contains(&i) {
                ov.linestrip(e.points.iter().map(|p| p.as_vec3()), crate::prefs::select());
            } else if cad.ghost_hot.contains(&i) {
                ov.linestrip(e.points.iter().map(|p| p.as_vec3()), crate::prefs::hover());
            } else {
                let c = if cad.ghost_tint.is_empty() { Color::srgb(0.55, 0.6, 0.7) } else { crate::prefs::edge() };
                g.linestrip(e.points.iter().map(|p| p.as_vec3()), c);
            }
        }
    }
    for l in crate::assembly::arrows(&cad) {
        ov.linestrip(l, Color::srgb(0.85, 0.1, 0.1));
    }
    // Helices not yet used by a sweep.
    for (id, curves) in &cad.out.curves {
        if !cad.doc.visible(*id) && cad.pm.is_none() {
            continue;
        }
        let c = if cad.is_selected(Sel::Feature(*id)) { crate::prefs::select() } else if cad.hover == Some(Sel::Feature(*id)) { crate::prefs::hover() } else { Color::srgb(0.1, 0.3, 0.85) };
        for pts in curves {
            ov.linestrip(pts.iter().map(|p| p.as_vec3()), c);
        }
    }
    // Edges of the yellow preview, so that its shape can be made out.
    if cad.pm.is_some() && cad.preview_tool.is_some() {
        for pts in &cad.preview_lines {
            ov.linestrip(pts.iter().map(|p| p.as_vec3()), Color::srgb(0.55, 0.4, 0.0));
        }
    }
    // The helix being created.
    if let Some(crate::state::PmState { draft: FeatureKind::Helix { .. } | FeatureKind::RefPlane { .. } | FeatureKind::Extra(_), .. }) = &cad.pm {
        for pts in &cad.split_edges {
            ov.linestrip(pts.iter().map(|p| p.as_vec3()), Color::srgb(0.95, 0.55, 0.05));
        }
    }
    for (id, (o, d)) in &cad.out.axes {
        let l = cad.model_extent() as f64 * 0.5;
        let s = Sel::Feature(*id);
        if !cad.doc.visible(*id) && !cad.is_selected(s) && cad.hover != Some(s) {
            continue;
        }
        let c = if cad.is_selected(s) { crate::prefs::select() } else if cad.hover == Some(s) { crate::prefs::hover() } else { Color::srgb(0.35, 0.5, 0.75) };
        dash.line((*o - *d * l).as_vec3(), (*o + *d * l).as_vec3(), c);
    }
    // Reference points: a small cross; coordinate systems: three arrows.
    let shade = |s: Sel, c: Color| if cad.is_selected(s) { crate::prefs::select() } else if cad.hover == Some(s) { crate::prefs::hover() } else { c };
    for (id, p) in &cad.out.points {
        let s = Sel::Feature(*id);
        if !cad.doc.visible(*id) && !cad.is_selected(s) && cad.hover != Some(s) {
            continue;
        }
        let c = shade(s, Color::srgb(0.2, 0.35, 0.85));
        let (p, w) = (p.as_vec3(), vi.scale * 6.0);
        ov.line(p - Vec3::X * w, p + Vec3::X * w, c);
        ov.line(p - Vec3::Y * w, p + Vec3::Y * w, c);
        ov.line(p - Vec3::Z * w, p + Vec3::Z * w, c);
        ov.sphere(p, vi.scale * 2.0, c);
    }
    let mut systems: Vec<(Sel, mendy_document::Frame)> = cad.out.triads.iter().map(|(id, f)| (*id, Sel::Feature(*id), *f)).filter(|(id, s, _)| cad.doc.visible(*id) || cad.is_selected(*s) || cad.hover == Some(*s)).map(|(_, s, f)| (s, f)).collect();
    if let Some(a) = cad.asm.as_ref().filter(|a| a.editing.is_none()) {
        systems.extend(a.systems(|s| cad.is_selected(s) || cad.hover == Some(s)));
    }
    for (s, f) in systems {
        let (o, l) = (f.origin.as_vec3(), vi.scale * 40.0);
        for (d, c) in [(f.x, Color::srgb(0.85, 0.15, 0.15)), (f.y, Color::srgb(0.15, 0.6, 0.2)), (f.normal(), Color::srgb(0.15, 0.3, 0.9))] {
            let c = shade(s, c);
            let tip = o + d.as_vec3() * l;
            ov.line(o, tip, c);
            ov.sphere(tip, vi.scale * 2.5, c);
        }
    }
    crate::connect_ui::draw(&cad, &vi, &mut ov);
    for p in &cad.eval.points {
        ov.sphere(p.as_vec3(), vi.scale * 4.0, crate::prefs::select());
    }
    // Outlines of the bodies a Split will produce.
    if cad.pm.as_ref().is_some_and(|p| matches!(p.draft, FeatureKind::Split { .. })) {
        for e in &cad.split_edges {
            ov.linestrip(e.iter().map(|p| p.as_vec3()), Color::srgb(0.1, 0.35, 0.9));
        }
    }
    // Highlighted edges
    let mut hl_edges: Vec<(usize, Color)> = cad.selection.iter().filter_map(|s| if let Sel::Edge(e) = s { Some((*e, crate::prefs::select())) } else { None }).chain(crate::cam::lit(&cad).1.into_iter().map(|e| (e, crate::prefs::select()))).collect();
    if let Some(pm) = &cad.pm {
        let refs: Vec<EdgeRef> = match &pm.draft {
            FeatureKind::Fillet { edges, .. } | FeatureKind::Chamfer { edges, .. } => edges.clone(),
            FeatureKind::LinearPattern { dir: AxisRef::Edge(r), dir2, .. } => {
                let mut v = vec![*r];
                if let Some((AxisRef::Edge(r2), ..)) = dir2 {
                    v.push(*r2);
                }
                v
            }
            FeatureKind::CircularPattern { axis: AxisRef::Edge(r), .. } => vec![*r],
            FeatureKind::Extra(e) => e.edges(),
            _ => vec![],
        };
        for r in refs {
            if let Some(i) = find_edge(&cad, &r) {
                hl_edges.push((i, crate::prefs::select()));
            }
        }
    }
    if let (Some(Sel::Edge(e)), true) = (cad.pm_hot, cad.pm.is_some()) {
        hl_edges.push((e, crate::prefs::hover()));
    }
    if let Some(Sel::Edge(e)) = cad.hover {
        hl_edges.push((e, crate::prefs::hover()));
    }
    for (m, hot) in crate::view::mate_lit(&cad) {
        if let Sel::Edge(e) = m {
            hl_edges.push((e, if hot { crate::prefs::hover() } else { crate::prefs::select() }));
        }
    }
    if let Some(Sel::Face(f)) = cad.hover {
        let _ = f;
    }
    for (e, c) in hl_edges {
        if let Some(e) = cad.out.edges.get(e) {
            ov.linestrip(e.points.iter().map(|p| p.as_vec3()), c);
        }
    }

    // Sketch lines used as references
    let mut lines: Vec<(FeatureId, usize, Color)> = cad.pm.iter().flat_map(|p| crate::extra_ui::line_refs(&p.draft)).map(|(id, e)| (id, e, crate::prefs::select())).collect();
    if let Some(Sel::SketchLine(id, e)) = cad.hover {
        lines.push((id, e, crate::prefs::hover()));
    }
    // Those of mates, to lines and points of the assembly's own sketches.
    let mut points: Vec<(FeatureId, usize, Color)> = vec![];
    if cad.in_assembly() {
        let lit = cad.selection.iter().map(|s| (*s, false)).chain(crate::view::mate_lit(&cad)).chain(cad.hover.map(|s| (s, true)));
        for (s, hot) in lit {
            let c = if hot { crate::prefs::hover() } else { crate::prefs::select() };
            match s {
                Sel::SketchLine(id, e) => lines.push((id, e, c)),
                Sel::SketchPoint(id, p) => points.push((id, p, c)),
                _ => {}
            }
        }
    }
    for (id, e, c) in lines {
        let Some((sk, f)) = cad.doc.sketch(id).zip(cad.out.frames.get(&id)) else { continue };
        if sk.entities.get(e).is_some_and(|x| !x.deleted) {
            ov.linestrip(entity_polyline(sk, e).into_iter().map(|p| f.to_world(p).as_vec3()), c);
        }
    }
    for (id, p, c) in points {
        let Some((sk, f)) = cad.doc.sketch(id).zip(cad.out.frames.get(&id)).filter(|x| p < x.0.points.len()) else { continue };
        ov.sphere(f.to_world(sk.p(p)).as_vec3(), vi.scale * 4.0, c);
    }
    // And the points.
    for (p, hot) in crate::extra_ui::point_marks(&cad) {
        ov.sphere(p.as_vec3(), vi.scale * 4.0, if hot { crate::prefs::hover() } else { crate::prefs::select() });
    }

    // Planes outlines + names drawn in UI overlay.
    let waiting = waiting_for_plane(&cad);
    let mates = crate::view::mate_lit(&cad);
    for (sel, f, ext) in visible_planes(&cad, waiting) {
        let c = if crate::view::lit(&cad, &mates, sel) == Some(false) {
            crate::prefs::select()
        } else if crate::view::lit(&cad, &mates, sel) == Some(true) {
            crate::prefs::hover()
        } else {
            Color::srgb(0.35, 0.5, 0.75)
        };
        let h = ext as f64 * 0.5;
        let q = [DVec2::new(-h, -h), DVec2::new(h, -h), DVec2::new(h, h), DVec2::new(-h, h), DVec2::new(-h, -h)].map(|p| f.to_world(p).as_vec3());
        g.linestrip(q, c);
    }

    // Part origin (SolidWorks shows a small blue-gray triad).
    let in_sketch = cad.sketch.is_some();
    let shown = crate::prefs::get().origin || cad.hover == Some(Sel::Origin) || cad.is_selected(Sel::Origin);
    if shown && !in_sketch && !cad.asm.as_ref().is_some_and(|a| a.recording()) {
        let l = vi.scale * 28.0;
        let oc = if cad.hover == Some(Sel::Origin) { crate::prefs::hover() } else { Color::srgb(0.3, 0.35, 0.6) };
        for d in [Vec3::X, Vec3::Y, Vec3::Z] {
            solid_arrow(&mut ov, Vec3::ZERO, d * l, l * 0.25, oc, &vi);
        }
    }

    // The plans of an assembly (a DXF of a building): under what is on them.
    for (comp, pose, lines) in crate::assembly::plans(&cad) {
        let c = if cad.is_selected(Sel::Comp(comp)) {
            crate::prefs::select()
        } else if cad.hover == Some(Sel::Comp(comp)) {
            crate::prefs::hover()
        } else {
            IDLE
        };
        for l in lines.iter() {
            let pts = l.pts.iter().map(|p| pose.point(*p).as_vec3());
            if l.dashed {
                dash.linestrip(pts, c);
            } else {
                g.linestrip(pts, c);
            }
        }
    }

    // Sketches: unconsumed ones in part mode, the active one in sketch mode.
    let active = cad.sketch.as_ref().map(|s| s.feature);
    for f in &cad.doc.features[..cad.doc.active_len()] {
        let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
        // (Drawn by `ai::pointer`, as far as it is.)
        if cad.ai.sketch == Some(f.id) {
            continue;
        }
        let is_active = Some(f.id) == active;
        // Pointed at or picked (in the tree, or on the model): shown, even
        // one that a feature has used up and hidden.
        let lit = if cad.is_selected(Sel::Feature(f.id)) {
            Some(crate::prefs::select())
        } else if cad.hover == Some(Sel::Feature(f.id)) {
            Some(crate::prefs::hover())
        } else {
            None
        };
        // Visible sketches stay in sight, in gray, while another is edited.
        if !is_active && lit.is_none() && !crate::extra_ui::sketch_shown(&cad, f.id) {
            continue;
        }
        let Some(frame) = cad.out.frames.get(&f.id).copied().or_else(|| cad.sketch.as_ref().filter(|_| is_active).map(|s| s.frame)) else { continue };
        // A lit one is drawn on top, so that it is found in the model.
        if !is_active && cad.sketch.is_some() && lit.is_none() {
            draw_sketch(&cad, f.id, sketch, &frame, is_active, lit, &vi, &mut behind, &mut behind_dash, &mut dims);
        } else {
            draw_sketch(&cad, f.id, sketch, &frame, is_active, lit, &vi, &mut ov, &mut dash, &mut dims);
        }
    }
    if let Some(s) = &cad.sketch {
        if cad.out.frames.get(&s.feature).is_none() {
            if let Some(sk) = cad.doc.sketch(s.feature) {
                draw_sketch(&cad, s.feature, sk, &s.frame, true, None, &vi, &mut ov, &mut dash, &mut dims);
            }
        }
        if let Some(r) = &cad.repair {
            // The problems found; a larger ring around the one that is shown.
            for (i, p) in r.list.iter().enumerate() {
                let on = i == r.at;
                let rings: &[f64] = if on { &[13.0, 15.0] } else { &[6.0] };
                for k in rings {
                    ov.linestrip(arc_points(p.at, vi.px() * k, 0.0, std::f64::consts::TAU, 40).into_iter().map(|q| s.frame.to_world(q).as_vec3()), crate::prefs::over());
                }
            }
        }
        // Sketch origin: red arrows.
        let l = vi.scale * 30.0;
        let o = s.frame.origin.as_vec3();
        for d in [s.frame.x.as_vec3(), s.frame.y.as_vec3()] {
            solid_arrow(&mut ov, o, o + d * l, l * 0.25, Color::srgb(0.85, 0.1, 0.1), &vi);
        }
        draw_rubber_band(&cad, s, &vi, &mut ov, &mut dash);
    }
}

/// A filled arrowhead. Gizmos draw only lines, so a fan of lines from the
/// tip, closer together than a pixel at the base, fills the triangle.
/// `back` runs from the tip to the middle of the base, `side` is half the base.
pub fn solid_head<G: GizmoConfigGroup>(g: &mut Gizmos<G>, tip: Vec3, back: Vec3, side: Vec3, px: f32, color: Color) {
    let n = ((side.length() * 2.0 / px.max(1e-9)).ceil() as usize * 2 + 2).clamp(4, 64);
    for i in 0..=n {
        let k = i as f32 / n as f32 * 2.0 - 1.0;
        g.line(tip, tip + back + side * k, color);
    }
}

/// An arrow with a filled head, its head facing the eye.
pub fn solid_arrow<G: GizmoConfigGroup>(g: &mut Gizmos<G>, from: Vec3, to: Vec3, tip: f32, color: Color, vi: &ViewInfo) {
    let d = (to - from).normalize_or_zero();
    g.line(from, to - d * tip * 0.5, color);
    let side = d.cross(vi.forward());
    let side = if side.length() < 1e-3 { d.any_orthonormal_vector() } else { side.normalize() };
    solid_head(g, to, -d * tip, side * tip * 0.32, vi.scale, color);
}

/// Trim to closest or Power Trim waiting for a click: the piece under the
/// cursor is shown, not the whole entity.
fn trimming(cad: &Cad) -> bool {
    cad.sketch.as_ref().is_some_and(|s| s.tool == SketchTool::Trim && matches!(cad.trim_mode, TrimMode::Closest | TrimMode::Power) && s.ts.trim_path.is_empty())
}

/// What a click does here with Extend, or with Trim to a corner, inside or
/// outside: shown piece by piece, as `trimming` shows its own.
fn effect(cad: &Cad, sk: &Sketch) -> Option<(Vec<usize>, mendy_document::sketch_ops::Effect)> {
    use mendy_document::sketch_ops as ops;
    let s = cad.sketch.as_ref()?;
    let (Some(Sel::SkEntity(e)), Some(q)) = (cad.hover, cad.cursor_sk) else { return None };
    if sk.entities.get(e)?.deleted {
        return None;
    }
    let (list, out) = match (s.tool, cad.trim_mode) {
        (SketchTool::Extend, _) => (vec![e], ops::effect(sk, &[e], |k| ops::extend(k, e, q).is_ok())),
        (SketchTool::Trim, TrimMode::Corner) => {
            let first = s.ts.trim_first?;
            (vec![first.0, e], ops::effect(sk, &[first.0, e], |k| ops::trim_corner(k, first, (e, q)).is_ok()))
        }
        (SketchTool::Trim, m @ (TrimMode::Inside | TrimMode::Outside)) if s.ts.trim_bounds.len() == 2 => {
            let pair = [s.ts.trim_bounds[0], s.ts.trim_bounds[1]];
            (vec![e], ops::effect(sk, &[e], |k| ops::trim_between(k, e, pair, m == TrimMode::Inside).is_ok()))
        }
        _ => return None,
    };
    Some((list, out.unwrap_or_default()))
}

/// The tools for which only pieces light up (`effect`).
fn by_pieces(cad: &Cad) -> bool {
    cad.sketch.as_ref().is_some_and(|s| match (s.tool, cad.trim_mode) {
        (SketchTool::Extend, _) => true,
        (SketchTool::Trim, TrimMode::Inside | TrimMode::Outside) => s.ts.trim_bounds.len() == 2,
        _ => false,
    })
}

/// Does a dimension or relation hang on an entity that lost its edge?
pub fn on_lost(sk: &Sketch, lost: &[usize], c: &Constraint) -> bool {
    lost.iter().filter(|e| sk.entities.get(**e).is_some_and(|x| !x.deleted)).any(|e| c.entities().contains(e) || sk.entity_points(*e).iter().any(|p| c.points().contains(p)))
}

pub fn entity_color(cad: &Cad, sk: &Sketch, e: usize, active: bool) -> Color {
    if active {
        if cad.is_selected(Sel::SkEntity(e)) {
            return crate::prefs::select();
        }
        // Trimming: only the piece that goes is lit (draw_rubber_band).
        if (cad.hover == Some(Sel::SkEntity(e)) && !trimming(cad) && !by_pieces(cad)) || cad.repair.as_ref().and_then(|r| r.list.get(r.at)).is_some_and(|p| p.entities.contains(&e)) {
            return crate::prefs::hover();
        }
    } else {
        return IDLE;
    }
    if sk.report.state == DefinitionState::OverDefined && sk.report.bad_constraints.iter().any(|c| sk.constraints[*c].kind.entities().contains(&e) || sk.entity_points(e).iter().any(|p| sk.constraints[*c].kind.points().contains(p))) {
        return crate::prefs::over();
    }
    if sk.entity_defined(e) { crate::prefs::fully() } else { crate::prefs::under() }
}

#[allow(clippy::too_many_arguments)]
fn draw_sketch<A: GizmoConfigGroup, B: GizmoConfigGroup>(cad: &Cad, id: FeatureId, sk: &Sketch, frame: &Frame, active: bool, lit: Option<Color>, vi: &ViewInfo, ov: &mut Gizmos<A>, dash: &mut Gizmos<B>, dims: &mut Gizmos<Dims>) {
    let w = |p: DVec2| frame.to_world(p).as_vec3();
    for (_, t) in sk.live_texts() {
        let p = sk.text_point(t);
        let picked = |list: &[Sel]| list.contains(&Sel::SkPoint(p)) || list.contains(&Sel::SkEntity(t.anchor));
        let c = if let Some(l) = lit {
            l
        } else if active && picked(&cad.selection) {
            crate::prefs::select()
        } else if active && cad.hover == Some(Sel::SkPoint(p)) {
            crate::prefs::hover()
        } else if !active {
            if cad.sketch.is_some() { OTHER } else { IDLE }
        } else if sk.entity_defined(t.anchor) {
            crate::prefs::fully()
        } else {
            crate::prefs::under()
        };
        for poly in sk.text_outlines(t) {
            let mut pts: Vec<Vec3> = poly.into_iter().map(w).collect();
            pts.push(pts[0]);
            ov.linestrip(pts, c);
        }
    }
    let shown = if active && lit.is_none() { effect(cad, sk) } else { None };
    let lost = cad.lost.get(&id).map_or(&[][..], |l| l.as_slice());
    for (i, e) in sk.live_entities() {
        let mut c = entity_color(cad, sk, i, active);
        if let Some(l) = lit {
            c = l;
        } else if !active && cad.sketch.is_some() {
            c = OTHER;
        }
        // What lost its edge is red, unless it is picked or pointed at.
        let gone = lost.contains(&i);
        let chosen = active && (cad.is_selected(Sel::SkEntity(i)) || cad.hover == Some(Sel::SkEntity(i)));
        if gone && !chosen {
            c = crate::prefs::over();
        }
        // (These are drawn below, piece by piece.)
        if shown.as_ref().is_some_and(|s| s.0.contains(&i) && !s.1.gone.is_empty()) {
            continue;
        }
        // Trimming: what stays is drawn, and the piece that goes is drawn
        // apart in red (draw_rubber_band), else it would be covered.
        if active && lit.is_none() && cad.hover == Some(Sel::SkEntity(i)) && !matches!(e.kind, EntityKind::Spline { .. } | EntityKind::Ellipse { .. } | EntityKind::Point { .. }) {
            if let (true, Some(q)) = (trimming(cad), cad.cursor_sk) {
                for part in mendy_document::sketch_ops::trim_split(sk, i, q).1 {
                    let part: Vec<Vec3> = part.into_iter().map(w).collect();
                    if e.construction {
                        dash.linestrip(part, c);
                    } else {
                        ov.linestrip(part, c);
                    }
                }
                continue;
            }
        }
        let pts: Vec<Vec3> = match e.kind {
            // Model references stay invisible unless pointed at, or lost.
            _ if e.reference.is_some() && !gone && !(active && (cad.hover == Some(Sel::SkEntity(i)) || cad.is_selected(Sel::SkEntity(i)))) => continue,
            EntityKind::Point { .. } => continue,
            EntityKind::Line { a, b } => vec![w(sk.p(a)), w(sk.p(b))],
            EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => sk.spline_samples(i).into_iter().map(w).collect(),
            EntityKind::Circle { center, radius } => arc_points(sk.p(center), radius, 0.0, std::f64::consts::TAU, 96).into_iter().map(w).collect(),
            EntityKind::Arc { center, start, end } => {
                let c0 = sk.p(center);
                let a0 = angle_of(sk.p(start) - c0);
                let mut sw = (angle_of(sk.p(end) - c0) - a0).rem_euclid(std::f64::consts::TAU);
                if sw < 1e-9 {
                    sw = std::f64::consts::TAU;
                }
                arc_points(c0, sk.p(start).distance(c0), a0, sw, 64).into_iter().map(w).collect()
            }
        };
        if e.construction {
            dash.linestrip(pts, c);
        } else {
            ov.linestrip(pts, c);
        }
    }
    if let Some((list, eff)) = &shown {
        let c = list.first().map_or(IDLE, |e| entity_color(cad, sk, *e, true));
        for part in &eff.gone {
            ov.linestrip(part.iter().map(|q| w(*q)), Color::srgb(0.9, 0.0, 0.1));
        }
        if !eff.gone.is_empty() {
            for part in &eff.kept {
                ov.linestrip(part.iter().map(|q| w(*q)), c);
            }
        }
        for part in &eff.added {
            ov.linestrip(part.iter().map(|q| w(*q)), crate::prefs::hover());
        }
    }
    // (Those of another one that is selected are drawn with their numbers, to
    // be changed there: dim_tags.)
    if active {
        for (ci, c) in sk.live_constraints() {
            if !c.kind.is_dimension() {
                continue;
            }
            let col = if cad.is_selected(Sel::SkConstraint(ci)) || cad.hover == Some(Sel::SkConstraint(ci)) {
                if cad.is_selected(Sel::SkConstraint(ci)) { crate::prefs::select() } else { crate::prefs::hover() }
            } else if sk.report.bad_constraints.contains(&ci) || on_lost(sk, lost, &c.kind) {
                crate::prefs::over()
            } else if c.driven {
                Color::srgb(0.5, 0.5, 0.5)
            } else {
                crate::prefs::dims()
            };
            if let Some(mut g) = dim_geometry(sk, &c.kind, c.label) {
                for (a, b) in &g.lines {
                    dims.line(w(*a), w(*b), col);
                }
                let s = vi.px() * 9.0;
                // No room between them: the arrows come from outside.
                let tight = match g.arrows[..] {
                    [(a, u), (b, w)] => u.dot(w) < -0.99 && a.distance(b) < vi.px() * 52.0 && !matches!(c.kind, Constraint::Diameter { .. }),
                    _ => false,
                };
                if tight {
                    for (tip, dir) in &mut g.arrows {
                        g.lines.push((*tip, *tip + *dir * s * 2.0));
                        *dir = -*dir;
                    }
                    for (a, b) in &g.lines[g.lines.len() - 2..] {
                        dims.line(w(*a), w(*b), col);
                    }
                }
                for (tip, dir) in &g.arrows {
                    let n = DVec2::new(-dir.y, dir.x);
                    let (t3, b3) = (w(*tip), w(*tip - *dir * s));
                    solid_head(dims, t3, b3 - t3, w(*tip + n * s * 0.32) - t3, vi.scale, col);
                }
            }
        }
    }
}

/// Points along any sketch entity.
pub fn entity_polyline(sk: &Sketch, e: usize) -> Vec<DVec2> {
    match sk.entities[e].kind {
        EntityKind::Point { .. } => vec![],
        EntityKind::Line { a, b } => vec![sk.p(a), sk.p(b)],
        EntityKind::Circle { center, radius } => arc_points(sk.p(center), radius, 0.0, std::f64::consts::TAU, 96),
        EntityKind::Arc { center, start, end } => {
            let c = sk.p(center);
            let a0 = angle_of(sk.p(start) - c);
            arc_points(c, sk.p(start).distance(c), a0, (angle_of(sk.p(end) - c) - a0).rem_euclid(std::f64::consts::TAU), 64)
        }
        EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => sk.spline_samples(e),
    }
}

pub fn arc_points(c: DVec2, r: f64, a0: f64, sweep: f64, n: usize) -> Vec<DVec2> {
    let n = ((n as f64 * sweep.abs() / std::f64::consts::TAU).ceil() as usize).max(8);
    (0..=n).map(|i| {
        let a = a0 + sweep * i as f64 / n as f64;
        c + DVec2::new(a.cos(), a.sin()) * r
    }).collect()
}

/// Geometry of a dimension annotation in sketch coordinates.
pub struct DimGeom {
    pub lines: Vec<(DVec2, DVec2)>,
    pub arrows: Vec<(DVec2, DVec2)>,
    pub text_pos: DVec2,
    pub text: String,
}

/// A line in pieces, 7 points long with gaps of 4.
fn dashes(line: &[Vec3], px: f32) -> Vec<(Vec3, Vec3)> {
    let (on, off) = (7.0 * px, 4.0 * px);
    let mut out = vec![];
    let mut at = 0.0f32;
    for w in line.windows(2) {
        let len = w[0].distance(w[1]);
        if len <= 0.0 || out.len() > 20_000 {
            continue;
        }
        let mut t = 0.0;
        while t < len {
            let phase = at.rem_euclid(on + off);
            let left = if phase < on { on - phase } else { on + off - phase };
            let step = left.min(len - t).max(len * 1e-4);
            if phase < on {
                out.push((w[0].lerp(w[1], t / len), w[0].lerp(w[1], ((t + step) / len).min(1.0))));
            }
            t += step;
            at += step;
        }
    }
    out
}

/// A length, in the units of the document, as a number.
pub fn fmt_mm(v: f64) -> String {
    crate::units::now().len(v)
}

/// Any other number.
pub fn fmt_num(v: f64) -> String {
    mendy_document::units::trim(v, 2)
}

/// The value of a dimension.
pub fn fmt_dim(c: &Constraint, v: f64) -> String {
    if matches!(c, Constraint::Angle { .. }) { format!("{}°", crate::units::now().angle(v)) } else { fmt_mm(v) }
}

pub fn dim_geometry(sk: &Sketch, c: &Constraint, label: DVec2) -> Option<DimGeom> {
    let text = match c {
        Constraint::Diameter { value, .. } => format!("Ø{}", fmt_mm(*value)),
        Constraint::Radius { value, .. } => format!("R{}", fmt_mm(*value)),
        Constraint::Angle { .. } => format!("{}°", crate::units::now().angle(c.display_value()?)),
        _ => fmt_mm(c.display_value()?),
    };
    let mut g = DimGeom { lines: vec![], arrows: vec![], text_pos: label, text };
    let gap = 0.0;
    let _ = gap;
    match c {
        Constraint::Distance { a, b, orient, .. } => {
            let (pa, pb) = (sk.p(*a), sk.p(*b));
            let (u, n) = match orient {
                DistOrient::Horizontal => (DVec2::X, DVec2::Y),
                DistOrient::Vertical => (DVec2::Y, DVec2::X),
                DistOrient::Aligned => {
                    let u = (pb - pa).normalize_or(DVec2::X);
                    (u, DVec2::new(-u.y, u.x))
                }
            };
            dim_linear(&mut g, pa, pb, u, n, label);
        }
        Constraint::PointLineDistance { p, line, .. } => {
            let (a, b) = sk.line_points(*line)?;
            let (la, lb) = (sk.p(a), sk.p(b));
            let u = (lb - la).normalize_or(DVec2::X);
            let pp = sk.p(*p);
            let foot = la + u * (pp - la).dot(u);
            let n = (pp - foot).normalize_or(DVec2::new(-u.y, u.x));
            // Measure along n: extension lines run along u.
            dim_linear(&mut g, foot, pp, n, u, label);
        }
        Constraint::Diameter { e, .. } | Constraint::Radius { e, .. } => {
            let c0 = sk.p(sk.center(*e)?);
            let r = sk.radius(*e)?;
            let d = (label - c0).normalize_or(DVec2::X);
            let rim = c0 + d * r;
            if matches!(c, Constraint::Diameter { .. }) {
                let far = c0 - d * r;
                g.lines.push((far, label));
                g.arrows.push((rim, d));
                g.arrows.push((far, -d));
            } else {
                g.lines.push((c0, label));
                g.arrows.push((rim, d));
            }
        }
        Constraint::Angle { l1, l2, value, flip } => {
            let (a, b) = sk.line_points(*l1)?;
            let (c2, d2) = sk.line_points(*l2)?;
            let (p, q) = (sk.p(a), sk.p(b));
            let (r, s) = (sk.p(c2), sk.p(d2));
            let d1 = if *flip { p - q } else { q - p };
            let dd = s - r;
            let den = d1.perp_dot(dd);
            if den.abs() < 1e-12 {
                return Some(g);
            }
            let t = (r - p).perp_dot(dd) / den;
            let o = p + d1 * t;
            let rad = (label - o).length().max(1e-6);
            // Choose the ray directions on the label's side.
            let la = angle_of(label - o);
            let mut best: Option<(f64, f64)> = None;
            // The sector that really measures `value`, or the vertically
            // opposite one, whichever is nearer the label.
            let (from, sw) = if *value >= 0.0 { (angle_of(d1), *value) } else { (angle_of(d1) + value, -value) };
            for a1 in [from, from + std::f64::consts::PI] {
                let off = DVec2::from_angle(a1 + sw / 2.0).dot(DVec2::from_angle(la));
                if best.is_none() || off > 0.0 {
                    best = Some((a1, sw));
                }
            }
            if let Some((a1, sw)) = best {
                let pts = arc_points(o, rad, a1, sw, 48);
                for w in pts.windows(2) {
                    g.lines.push((w[0], w[1]));
                }
                let e1 = o + DVec2::new(a1.cos(), a1.sin()) * rad;
                let e2 = o + DVec2::new((a1 + sw).cos(), (a1 + sw).sin()) * rad;
                g.arrows.push((e1, DVec2::new(a1.sin(), -a1.cos())));
                g.arrows.push((e2, DVec2::new(-(a1 + sw).sin(), (a1 + sw).cos())));
                // Extension lines out to the arc, where a line stops short.
                for (end, (x, y)) in [(e1, (p, q)), (e2, (r, s)), (e1, (r, s)), (e2, (p, q))] {
                    let dir = (end - o) / rad;
                    if dir.perp_dot(y - x).abs() > 1e-6 * y.distance(x) {
                        continue;
                    }
                    let (near, far) = ((x - o).dot(dir).min((y - o).dot(dir)), (x - o).dot(dir).max((y - o).dot(dir)));
                    if far < rad {
                        g.lines.push((o + dir * far.max(0.0), end));
                    } else if near > rad {
                        g.lines.push((o + dir * near, end));
                    }
                }
            }
        }
        Constraint::Offset { items, value } => {
            // Annotate the first offset pair.
            for i in items {
                match *i {
                    OffsetItem::Line { src, p, sign } => {
                        let (a, b) = sk.line_points(src)?;
                        let u = (sk.p(b) - sk.p(a)).normalize_or(DVec2::X);
                        let foot = sk.p(p) - u.perp() * sign * *value;
                        dim_linear(&mut g, foot, sk.p(p), u.perp() * sign, u, label);
                        return Some(g);
                    }
                    OffsetItem::Round { src, dst, sign } | OffsetItem::Gap { src, dst, sign } => {
                        let c0 = sk.p(sk.center(src)?);
                        let d = (label - c0).normalize_or(DVec2::X);
                        let (r, k) = (c0 + d * sk.radius(src)?, c0 + d * sk.radius(dst)?);
                        g.lines.push((r, k));
                        g.lines.push((k, label));
                        g.arrows.push((r, -d * sign));
                        g.arrows.push((k, d * sign));
                        return Some(g);
                    }
                    _ => {}
                }
            }
        }
        _ => return None,
    }
    Some(g)
}

/// Linear dimension measuring along `u`; extension lines run along `n`.
fn dim_linear(g: &mut DimGeom, pa: DVec2, pb: DVec2, u: DVec2, n: DVec2, label: DVec2) {
    let h = (label - pa).dot(n);
    let hb = (label - pb).dot(n);
    let ea = pa + n * h;
    let eb = pb + n * hb;
    // Dimension line endpoints at the label's offset.
    let da = ea;
    let db = ea + u * (pb - pa).dot(u);
    let _ = eb;
    let ext = |p: DVec2, to: DVec2| {
        let dir = (to - p).normalize_or(n);
        (p + dir * 0.0, to + dir * 0.0)
    };
    g.lines.push(ext(pa, da));
    g.lines.push(ext(pb, db));
    g.lines.push((da, db));
    // Extend to the text when it is outside.
    let t = (label - da).dot(u);
    let len = (db - da).dot(u);
    if t < 0.0 {
        g.lines.push((da, da + u * t));
    } else if t > len {
        g.lines.push((db, da + u * t));
    }
    let dir = (db - da).normalize_or(u);
    g.arrows.push((da, -dir));
    g.arrows.push((db, dir));
}

fn draw_rubber_band(cad: &Cad, s: &crate::state::SketchSession, vi: &ViewInfo, ov: &mut Gizmos<Overlay>, dash: &mut Gizmos<Dashed>) {
    let w = |p: DVec2| s.frame.to_world(p).as_vec3();
    let col = Color::srgb(0.95, 0.55, 0.05);
    // Offset preview, shown wherever the cursor is.
    if let (SketchTool::Offset, Some(sk)) = (s.tool, cad.doc.sketch(s.feature)) {
        for line in crate::sketch_mode::offset_preview(cad, sk, s).iter() {
            ov.linestrip(line.iter().copied().map(w), col);
        }
    }
    // What Trim will remove, and the way of the mouse.
    if let (SketchTool::Trim, Some(sk)) = (s.tool, cad.doc.sketch(s.feature)) {
        if let (Some(Sel::SkEntity(e)), Some(q), true) = (cad.hover, cad.cursor_sk, matches!(cad.trim_mode, TrimMode::Closest | TrimMode::Power) && s.ts.trim_path.is_empty()) {
            if !sk.entities[e].deleted {
                let p = match sk.entities[e].kind {
                    EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => entity_polyline(sk, e),
                    _ => mendy_document::sketch_ops::trim_piece(sk, e, q),
                };
                ov.linestrip(p.into_iter().map(w), Color::srgb(0.9, 0.0, 0.1));
            }
        }
        ov.linestrip(s.ts.trim_path.iter().copied().map(w), Color::srgb(0.5, 0.5, 0.55));
    }
    // Corners that will be rounded or beveled.
    if let (SketchTool::Fillet | SketchTool::Chamfer, Some(sk)) = (s.tool, cad.doc.sketch(s.feature)) {
        let mut copy = sk.clone();
        let n = copy.entities.len();
        let mut first = None;
        for c in &s.ts.corners {
            let before = copy.clone();
            if crate::sketch_mode::corner(cad, &mut copy, s.tool, *c, &mut first).is_err() {
                copy = before;
            }
        }
        for i in (n..copy.entities.len()).filter(|i| !copy.entities[*i].deleted) {
            let pts = entity_polyline(&copy, i);
            if pts.len() >= 2 {
                ov.linestrip(pts.into_iter().map(w), col);
            }
        }
    }
    // Mirror preview, shown wherever the cursor is.
    if let (SketchTool::Mirror, Some(axis), Some(sk)) = (s.tool, s.ts.mirror_axis, cad.doc.sketch(s.feature)) {
        if let Some((a, b)) = sk.line_points(axis) {
            let (o, d) = (sk.p(a), (sk.p(b) - sk.p(a)).normalize_or(DVec2::X));
            for e in &s.ts.mirror_list {
                let pts = entity_polyline(sk, *e).into_iter().map(|p| {
                    let off = d.perp().dot(p - o);
                    w(p - d.perp() * (2.0 * off))
                });
                ov.linestrip(pts, col);
            }
        }
    }
    // Move / copy / pattern preview.
    if let (SketchTool::Xform(kind), Some(sk)) = (s.tool, cad.doc.sketch(s.feature)) {
        for t in crate::sketch_mode::xform_placements(kind, &cad.xform, sk) {
            for e in &s.ts.mirror_list {
                ov.linestrip(entity_polyline(sk, *e).into_iter().map(|p| w(t.apply(p))), col);
            }
        }
        // From/To: the way the start point goes.
        if let Some(base) = cad.xform.base.filter(|_| cad.xform.placing(s.tool)) {
            let r = vi.px() * 4.0;
            ov.linestrip(arc_points(base, r, 0.0, std::f64::consts::TAU, 16).into_iter().map(w), crate::prefs::select());
            ov.line(w(base), w(base + cad.xform.shift), crate::prefs::select());
        }
        if matches!(kind, crate::state::Xform::Linear | crate::state::Xform::Circular) {
            use crate::state::PatPick;
            let x = &cad.xform;
            // A dot on each instance; skipped ones are crossed out.
            if let Some(seed) = crate::sketch_mode::seed_point(sk, &s.ts.mirror_list) {
                let r = vi.px() * 5.0;
                for (cell, t) in crate::sketch_mode::pattern_cells(kind, x, sk) {
                    let c = t.apply(seed);
                    if x.skip.contains(&cell) {
                        let gray = Color::srgb(0.55, 0.55, 0.58);
                        ov.line(w(c + DVec2::new(-r, -r)), w(c + DVec2::new(r, r)), gray);
                        ov.line(w(c + DVec2::new(-r, r)), w(c + DVec2::new(r, -r)), gray);
                    } else if x.pick == PatPick::Skip {
                        ov.linestrip(arc_points(c, r, 0.0, std::f64::consts::TAU, 16).into_iter().map(w), crate::prefs::select());
                    }
                }
            }
            // The directions and the center, as arrows.
            let l = vi.px() * 60.0;
            if kind == crate::state::Xform::Linear {
                let o = crate::sketch_mode::seed_point(sk, &s.ts.mirror_list).unwrap_or(DVec2::ZERO);
                let dirs = if x.dir2_on { &x.dirs[..] } else { &x.dirs[..1] };
                for d in dirs {
                    let u = crate::sketch_mode::pattern_dir(sk, d);
                    solid_arrow(ov, w(o), w(o + u * l), (l * 0.2) as f32, Color::srgb(0.85, 0.1, 0.1), vi);
                }
            } else {
                let c = crate::sketch_mode::pattern_center(sk, x);
                let r = vi.px() * 6.0;
                ov.linestrip(arc_points(c, r, 0.0, std::f64::consts::TAU, 16).into_iter().map(w), Color::srgb(0.85, 0.1, 0.1));
            }
        }
    }
    let Some(cur) = cad.cursor_sk else { return };
    if let (SketchTool::Shape(k), Some(sk)) = (s.tool, cad.doc.sketch(s.feature)) {
        let mut clicks = s.ts.clicks.clone();
        clicks.push((cur, None));
        for c in clicks.windows(2) {
            dash.line(w(c[0].0), w(c[1].0), col);
        }
        if clicks.len() >= k.clicks() {
            let mut copy = sk.clone();
            let n = copy.entities.len();
            if mendy_document::shapes::build_with(&mut copy, k, &clicks, cad.polygon_sides, cad.polygon_inscribed, crate::prefs::center_lines()).is_ok() {
                for e in n..copy.entities.len() {
                    let pts: Vec<Vec3> = entity_polyline(&copy, e).into_iter().map(w).collect();
                    if pts.len() >= 2 {
                        ov.linestrip(pts, col);
                    }
                }
            }
        }
        return;
    }
    let first = s.ts.clicks.first().map(|c| c.0);
    match s.tool {
        SketchTool::Line | SketchTool::TangentArc if s.ts.arc_mode || s.tool == SketchTool::TangentArc => {
            let Some((a, Some(pid))) = s.ts.clicks.first().copied() else { return };
            let Some(sk) = cad.doc.sketch(s.feature) else { return };
            let Some((dir, _)) = mendy_document::sketch_ops::exit_dir(sk, pid) else { return };
            if let Some((c, ccw)) = mendy_document::sketch_ops::tangent_arc_center(a, dir, cur) {
                let (a0, a1) = (angle_of(a - c), angle_of(cur - c));
                let sw = if ccw { (a1 - a0).rem_euclid(std::f64::consts::TAU) } else { -(a0 - a1).rem_euclid(std::f64::consts::TAU) };
                ov.linestrip(arc_points(c, a.distance(c), a0, sw, 96).into_iter().map(w), col);
            }
        }
        SketchTool::Line | SketchTool::Centerline => {
            if let Some(a) = first {
                if s.tool == SketchTool::Centerline {
                    dash.line(w(a), w(cur), col);
                } else {
                    ov.line(w(a), w(cur), col);
                }
            }
        }
        SketchTool::Circle => {
            if let Some(c) = first {
                let r = c.distance(cur);
                ov.linestrip(arc_points(c, r, 0.0, std::f64::consts::TAU, 96).into_iter().map(w), col);
                dash.line(w(c), w(cur), col);
            }
        }
        SketchTool::Arc => {
            if let Some(c) = first {
                if let Some((p1, _)) = s.ts.clicks.get(1) {
                    let r = c.distance(*p1);
                    let a0 = angle_of(*p1 - c);
                    let sw = s.ts.arc_sweep;
                    ov.linestrip(arc_points(c, r, a0, sw, 64).into_iter().map(w), col);
                } else {
                    dash.line(w(c), w(cur), col);
                }
            }
        }
        SketchTool::Spline => {
            let mut pts: Vec<DVec2> = s.ts.clicks.iter().map(|c| c.0).collect();
            pts.push(cur);
            if pts.len() >= 2 {
                ov.linestrip(mendy_document::spline::sample(&pts, false).into_iter().map(w), col);
            }
        }
        SketchTool::Slot => match s.ts.clicks[..] {
            [(a, _)] => dash.line(w(a), w(cur), col),
            [(a, _), (b, _)] => {
                let u = (b - a).normalize_or(DVec2::X);
                let r = mendy_document::sketch::point_line_distance(cur, a, b).abs();
                let t = angle_of(u);
                let half = std::f64::consts::FRAC_PI_2;
                let mut pts = arc_points(b, r, t - half, std::f64::consts::PI, 64);
                pts.extend(arc_points(a, r, t + half, std::f64::consts::PI, 64));
                pts.push(pts[0]);
                ov.linestrip(pts.into_iter().map(w), col);
                dash.line(w(a), w(b), col);
            }
            _ => {}
        },
        SketchTool::CornerRect => {
            if let Some(a) = first {
                let q = [a, DVec2::new(cur.x, a.y), cur, DVec2::new(a.x, cur.y), a];
                ov.linestrip(q.map(w), col);
            }
        }
        SketchTool::CenterRect => {
            if let Some(c) = first {
                let d = cur - c;
                let q = [c - d, DVec2::new(c.x + d.x, c.y - d.y), c + d, DVec2::new(c.x - d.x, c.y + d.y), c - d];
                ov.linestrip(q.map(w), col);
                use mendy_document::shapes::CenterLines;
                match crate::prefs::center_lines() {
                    CenterLines::Corners => dash.line(w(c - d), w(c + d), col),
                    CenterLines::Midpoints => {
                        dash.line(w(DVec2::new(c.x, c.y - d.y)), w(DVec2::new(c.x, c.y + d.y)), col);
                        dash.line(w(DVec2::new(c.x - d.x, c.y)), w(DVec2::new(c.x + d.x, c.y)), col);
                    }
                    CenterLines::None => {}
                }
            }
        }
        _ => {}
    }
    let _ = vi;
}
