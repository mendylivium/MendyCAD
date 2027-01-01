//! Showing appearances, decals and scenes.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::*;
use mendy_document::looks::{Appearance, Backdrop, Decal, Paint, Pattern, SIDE, Scene, Target, Texture, shade, tile};
use mendy_document::{DVec2, DVec3, Document};
use mendy_kernel::BuildOutput;

use crate::state::{Cad, DisplayStyle};

/// What the model looks like now: the appearances there are, and for each
/// face which of them it has (0: the plain color).
#[derive(Clone, Default, Debug)]
pub struct Looks {
    pub list: Vec<Appearance>,
    pub face: Vec<u16>,
    /// Changes whenever they do.
    pub stamp: u64,
    key: Option<(u64, u64, Option<Appearance>, Vec<Paint>, [f32; 3], f32)>,
}

impl Looks {
    pub fn of(&self, face: usize) -> Option<&Appearance> {
        let i = *self.face.get(face)? as usize;
        self.list.get(i.checked_sub(1)?)
    }
}

pub fn face_for(out: &BuildOutput, r: &mendy_document::FaceRef) -> Option<usize> {
    let planar = r.normal.length_squared() > 0.5;
    let size = out.bbox.map_or(1.0, |b| b.0.distance(b.1));
    out.faces
        .iter()
        .enumerate()
        .filter(|(_, f)| if planar { f.planar && f.normal.dot(r.normal) > 0.999 } else { !f.planar })
        .min_by(|a, b| mendy_kernel::face_gap(a.1, r).total_cmp(&mendy_kernel::face_gap(b.1, r)))
        .filter(|(_, f)| f.center.distance(r.point) < 1e-3 + size * 0.5)
        .map(|f| f.0)
}

/// The body an appearance is on. It goes along when the body is moved.
pub fn body_for(out: &BuildOutput, m: &mendy_document::BodyMark) -> Option<usize> {
    let b = &out.bodies;
    let gap = |i: usize| {
        let at = |c: DVec3| mendy_document::document::mark_gap(m, c, b[i].volume);
        // Files of before 0.4.8 remember where it is now.
        Some(at(b[i].home)?.min(at(b[i].center)? + 1e-5))
    };
    (0..b.len()).filter(|i| b[*i].surface == m.surface).filter_map(|i| Some((i, gap(i)?))).min_by(|x, y| x.1.total_cmp(&y.1)).map(|x| x.0)
}

pub fn body_target(out: &BuildOutput, body: usize) -> Option<Target> {
    out.bodies.get(body).map(|b| Target::Body(mendy_document::BodyMark { center: b.home, volume: b.volume, surface: b.surface }))
}

/// Which of the imported colors is the color of the part.
fn main_color(part: [f32; 3], out: &BuildOutput) -> Option<[f32; 3]> {
    let mut count: HashMap<[u32; 3], usize> = HashMap::new();
    for f in &out.faces {
        // With faces of no color, those are the part's.
        let c = f.color;
        if c == Some(part) {
            return c;
        }
        *count.entry(c.map_or([u32::MAX; 3], |c| c.map(f32::to_bits))).or_default() += 1;
    }
    if count.contains_key(&[u32::MAX; 3]) {
        return None;
    }
    count.into_iter().max_by_key(|c| (c.1, c.0)).map(|c| c.0.map(f32::from_bits))
}

/// The appearances of a part, put on the faces of it that begin at `first`.
fn put(doc: &Document, out: &BuildOutput, first: usize, list: &mut Vec<Appearance>, face: &mut [u16]) {
    let mut add = |a: &Appearance| -> u16 {
        let i = list.iter().position(|x| x == a).unwrap_or_else(|| {
            list.push(a.clone());
            list.len() - 1
        });
        (i + 1).min(u16::MAX as usize) as u16
    };
    if let Some(l) = &doc.look {
        // The color of the part is the document's, whoever changes it.
        let n = add(&Appearance { color: doc.color, ..l.clone() });
        face[first..first + out.faces.len()].fill(n);
    }
    // As imported, unless the part was given an appearance since. The color
    // most faces have is the part's own, which can be changed.
    if doc.look.is_none() && out.faces.iter().any(|f| f.color.is_some()) {
        let main = main_color(doc.color, out);
        for (i, f) in out.faces.iter().enumerate() {
            if let Some(c) = f.color.filter(|c| Some(*c) != main) {
                face[first + i] = add(&Appearance { name: "imported color".into(), ..plain(c) });
            }
        }
    }
    // Faces are stronger than features, features than bodies.
    for (rank, p) in [0, 1, 2].into_iter().flat_map(|r| doc.paints.iter().map(move |p| (r, p))) {
        match (&p.on, rank) {
            (Target::Body(m), 0) => {
                if let Some(b) = body_for(out, m) {
                    let n = add(&p.look);
                    out.faces.iter().enumerate().filter(|f| f.1.solid == b).for_each(|f| face[first + f.0] = n);
                }
            }
            (Target::Feature(id), 1) => {
                let made: Vec<usize> = doc.looks_with(*id).iter().filter_map(|x| out.made.get(x)).flatten().copied().collect();
                if !made.is_empty() {
                    let n = add(&p.look);
                    made.iter().filter(|f| **f < out.faces.len()).for_each(|f| face[first + f] = n);
                }
            }
            (Target::Face(r), 2) => {
                if let Some(f) = face_for(out, r) {
                    face[first + f] = add(&p.look);
                }
            }
            _ => {}
        }
    }
}

/// Features with an appearance whose faces the last rebuild did not find:
/// the appearance was put on after it.
pub fn needs_made(doc: &Document, out: &BuildOutput) -> bool {
    doc.paints.iter().any(|p| matches!(p.on, Target::Feature(id) if doc.looks_with(id).iter().any(|id| !out.made.contains_key(id))))
}

/// Which faces the features with appearances made, in a number.
fn made_key(out: &BuildOutput) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut ids: Vec<_> = out.made.iter().collect();
    ids.sort_unstable_by_key(|x| x.0 .0);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (id, faces) in ids {
        (id.0, faces).hash(&mut h);
    }
    h.finish()
}

/// Find out again, if something changed.
pub fn resolve(cad: &mut Cad) {
    let assembly = cad.in_assembly();
    let now = (cad.shape_version, if assembly { 0 } else { made_key(&cad.out) }, if assembly { None } else { cad.doc.look.clone() }, if assembly { vec![] } else { cad.doc.paints.clone() }, cad.doc.color, crate::prefs::shine());
    if cad.looks.key.as_ref() == Some(&now) {
        return;
    }
    let mut list = vec![];
    let mut face = vec![0; cad.out.faces.len()];
    if assembly {
        for (doc, out, first) in cad.asm.iter().flat_map(|a| a.shown_parts()) {
            if first + out.faces.len() <= face.len() {
                put(&doc, &out, first, &mut list, &mut face);
            }
        }
        // Those of the components themselves, over their parts'.
        for (first, n, look) in cad.asm.iter().flat_map(|a| a.shown_looks()) {
            let i = list.iter().position(|x| *x == look).unwrap_or_else(|| {
                list.push(look);
                list.len() - 1
            });
            if let Some(f) = face.get_mut(first..first + n) {
                f.fill((i + 1).min(u16::MAX as usize) as u16);
            }
        }
    } else {
        if needs_made(&cad.doc, &cad.out) && !cad.out.faces.is_empty() {
            cad.needs_rebuild = true;
        }
        put(&cad.doc, &cad.out, 0, &mut list, &mut face);
    }
    cad.looks = Looks { list, face, stamp: cad.looks.stamp + 1, key: Some(now) };
}

pub fn scene_of(cad: &Cad) -> Scene {
    let s = match &cad.asm {
        Some(a) if cad.in_assembly() => a.a.scene.clone(),
        _ => cad.doc.scene.clone(),
    };
    s.unwrap_or_default()
}

pub fn set_scene(cad: &mut Cad, s: Scene) {
    cad.checkpoint();
    let s = Some(s).filter(|s| *s != Scene::default());
    let assembly = cad.in_assembly();
    match &mut cad.asm {
        Some(a) if assembly => a.a.scene = s,
        _ => cad.doc.scene = s,
    }
    cad.dirty_file = true;
}

/// Is the model shown as it looks, rather than cut open or colored for analysis?
fn natural(cad: &Cad) -> bool {
    cad.eval.section.is_none() && cad.eval.tri_colors.is_empty() && !cad.sim.showing() && !cad.cam.showing()
}

/// Does the plain mesh leave this face to an appearance?
pub fn covered(cad: &Cad, face: usize) -> bool {
    natural(cad) && shaded(cad) && cad.looks.of(face).is_some()
}

fn shaded(cad: &Cad) -> bool {
    matches!(cad.display, DisplayStyle::ShadedEdges | DisplayStyle::Shaded)
}

#[derive(Component)]
pub struct LookMesh;
#[derive(Component)]
pub struct DecalMesh;
#[derive(Component)]
pub struct Floor;

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<Veil>::default());
    app.init_resource::<Store>();
    let _ = app.world_mut().resource_mut::<Assets<Shader>>().insert(VEIL.id(), Shader::from_wgsl(VEIL_CODE, "veil.wgsl"));
    app.add_systems(Startup, warm_up);
    app.add_systems(Update, move_looks.after(crate::scene::sync_moving));
    app.add_systems(Update, (update_looks, show_looks, show_decals, crate::picture_ui::show_pictures, show_scene, show_floor, show_veil).chain().after(crate::commands::rebuild_system).before(crate::scene::sync_meshes));
}

#[derive(Resource, Default)]
struct Store {
    tiles: HashMap<Pattern, Handle<Image>>,
}

/// Something with each kind of material is drawn from the start, too small to
/// be seen. The first time one is needed it is ready, else the model would be
/// gone until the graphics card has it.
fn warm_up(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 3]);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2]));
    let mesh = meshes.add(mesh);
    let white = images.add(image(1, 1, vec![255; 4], 1, true));
    for transparency in [0.0, 0.5] {
        for texture in [None, Some(white.clone())] {
            let a = Appearance { transparency, ..Appearance::plain([1.0; 3]) };
            commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mats.add(material(&a, texture))), Transform::IDENTITY, bevy::camera::visibility::NoFrustumCulling));
        }
    }
}

fn update_looks(mut cad: ResMut<Cad>) {
    resolve(&mut cad);
}

pub fn image(w: usize, h: usize, data: Vec<u8>, levels: u32, repeat: bool) -> Image {
    let mut i = Image::new_uninit(Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    i.texture_descriptor.mip_level_count = levels;
    i.data = Some(data);
    let mode = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    i.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: mode, address_mode_v: mode, mag_filter: ImageFilterMode::Linear, min_filter: ImageFilterMode::Linear, mipmap_filter: ImageFilterMode::Linear, anisotropy_clamp: if repeat { 4 } else { 1 }, ..default() });
    i
}

/// Plain, in a color, as shiny as the options say: what a part is without
/// an appearance of its own.
pub fn plain(color: [f32; 3]) -> Appearance {
    Appearance { roughness: 1.0 - crate::prefs::shine(), ..Appearance::plain(color) }
}

/// How much what is not metal mirrors: 0.25 is 1 % head on.
pub const DIELECTRIC: f32 = 0.25;

fn material(a: &Appearance, texture: Option<Handle<Image>>) -> StandardMaterial {
    let [r, g, b] = a.color;
    StandardMaterial {
        base_color: Color::srgba(r, g, b, 1.0 - a.transparency * 0.95),
        base_color_texture: texture,
        metallic: a.metallic,
        perceptual_roughness: a.roughness.clamp(0.03, 1.0),
        // Plastics and paints mirror less than the usual 4 %: the bright
        // room around them washed glossy colors out to pink and grey.
        // Metals take theirs from their color and do not see this.
        reflectance: DIELECTRIC,
        emissive: Color::srgb(r, g, b).to_linear() * (a.glow * 1400.0),
        double_sided: true,
        cull_mode: None,
        alpha_mode: if a.transparency > 0.01 { AlphaMode::Blend } else { AlphaMode::Opaque },
        ..default()
    }
}

/// Where on a texture a place of a face is, in mm.
fn uv_of(f: &mendy_kernel::FaceInfo, p: DVec3) -> DVec2 {
    match (f.planar, f.axis) {
        (false, Some((o, d))) => {
            let z = d.normalize_or(DVec3::Z);
            let x = z.any_orthonormal_vector();
            let q = p - o;
            let a = q.dot(z.cross(x)).atan2(q.dot(x));
            DVec2::new(a * f.radius.unwrap_or(1.0), q.dot(z))
        }
        _ => {
            let n = if f.planar { f.normal } else { (p - f.center).normalize_or(DVec3::Z) };
            let a = n.abs();
            if a.y >= a.x && a.y >= a.z { DVec2::new(p.x, -p.z) } else if a.x >= a.z { DVec2::new(p.z, p.y) } else { DVec2::new(p.x, p.y) }
        }
    }
}

/// The triangles of an appearance, with a place on its texture each.
fn mesh_of(cad: &Cad, n: u16, texture: Option<&Texture>, tris: std::ops::Range<usize>) -> Option<Mesh> {
    let m = &cad.out.mesh;
    let (mut pos, mut nor, mut uv) = (vec![], vec![], vec![]);
    for (t, f) in m.indices.chunks_exact(3).zip(&m.tri_face).take(tris.end).skip(tris.start) {
        if cad.looks.face.get(*f) != Some(&n) {
            continue;
        }
        let info = &cad.out.faces[*f];
        // Hidden, or drawn see-through with the transparent components.
        if cad.body_hidden(info.solid) || cad.body_see_through(info.solid) {
            continue;
        }
        let mut q = [DVec2::ZERO; 3];
        if let Some(x) = texture {
            q = [0, 1, 2].map(|i| uv_of(info, Vec3::from(m.positions[t[i] as usize]).as_dvec3()));
            // Around a cylinder it goes on, where the angle begins anew.
            if let (false, true) = (info.planar, info.axis.is_some()) {
                let whole = std::f64::consts::TAU * info.radius.unwrap_or(1.0);
                for i in 1..3 {
                    q[i].x -= ((q[i].x - q[0].x) / whole).round() * whole;
                }
            }
            let rot = DVec2::from_angle(x.angle.to_radians());
            q = q.map(|p| rot.rotate(p) / x.size);
        }
        for i in 0..3 {
            pos.push(m.positions[t[i] as usize]);
            nor.push(m.normals[t[i] as usize]);
            uv.push([q[i].x as f32, q[i].y as f32]);
        }
    }
    (!pos.is_empty()).then(|| {
        let n = pos.len() as u32;
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_indices(Indices::U32((0..n).collect()));
        mesh
    })
}

/// The part of an appearance that is on one component, while the AI moves it.
#[derive(Component)]
struct LookPiece(u32);

fn moved(cad: &Cad, comp: u32) -> Transform {
    let d = cad.moving.as_ref().and_then(|m| m.comps.iter().find(|c| c.comp == comp)).map(|c| c.delta);
    d.map_or(Transform::IDENTITY, |(q, t)| Transform { translation: t.as_vec3(), rotation: q.as_quat(), ..default() })
}

fn move_looks(cad: Res<Cad>, mut pieces: Query<(&LookPiece, &mut Transform)>) {
    for (p, mut t) in &mut pieces {
        let want = moved(&cad, p.0);
        if *t != want {
            *t = want;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show_looks(cad: Res<Cad>, mut commands: Commands, mut last: Local<Option<(u64, u64, Vec<bool>, bool, Option<u64>)>>, old: Query<Entity, With<LookMesh>>, mut store: ResMut<Store>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    // (A drag by hand is shown the long way where there are appearances.)
    let moving = cad.moving.as_ref().filter(|_| cad.ai.moving && !cad.looks.list.is_empty());
    let key = (cad.looks.stamp, cad.shape_version, cad.hidden.clone(), natural(&cad) && shaded(&cad), moving.map(|m| m.id));
    if last.as_ref() == Some(&key) {
        return;
    }
    let on = key.3;
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    if !on {
        return;
    }
    for (i, a) in cad.looks.list.iter().enumerate() {
        let n = i as u16 + 1;
        let tex = a.texture.map(|t| {
            store.tiles.entry(t.pattern).or_insert_with(|| {
                let (data, levels) = tile(t.pattern);
                images.add(image(SIDE, SIDE, data, levels, true))
            }).clone()
        });
        let look = MeshMaterial3d(mats.add(material(a, tex)));
        match moving {
            None => {
                if let Some(mesh) = mesh_of(&cad, n, a.texture.as_ref(), 0..cad.out.mesh.tri_face.len()) {
                    commands.spawn((Mesh3d(meshes.add(mesh)), look, Transform::IDENTITY, LookMesh));
                }
            }
            Some(m) => {
                for c in m.comps.iter().filter(|c| c.faces.clone().any(|f| cad.looks.face.get(f) == Some(&n))) {
                    if let Some(mesh) = mesh_of(&cad, n, a.texture.as_ref(), c.tris.clone()) {
                        commands.spawn((Mesh3d(meshes.add(mesh)), look.clone(), moved(&cad, c.comp), LookMesh, LookPiece(c.comp)));
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------
// Decals
// ---------------------------------------------------------------------

/// The axes a decal lies along at a place of a face: right, up, out.
pub fn decal_frame(f: &mendy_kernel::FaceInfo, at: DVec3) -> (DVec3, DVec3, DVec3) {
    let out = match (f.planar, f.axis) {
        (true, _) => f.normal,
        (false, Some((o, d))) => {
            let z = d.normalize_or(DVec3::Z);
            let q = at - o;
            // Into a hole, it faces the axis.
            let r = (q - z * q.dot(z)).normalize_or(DVec3::X);
            if f.normal.dot((f.center - o) - z * (f.center - o).dot(z)) < 0.0 { -r } else { r }
        }
        _ => (at - f.center).normalize_or(DVec3::Z),
    };
    let up = match (f.planar, f.axis) {
        (false, Some((_, d))) => {
            let d = d.normalize_or(DVec3::Y);
            if d.dot(DVec3::new(0.1, 1.0, 0.2)) < 0.0 { -d } else { d }
        }
        _ if out.y.abs() > 0.9 => DVec3::new(0.0, 0.0, -out.y.signum()),
        _ => DVec3::Y,
    };
    let up = (up - out * up.dot(out)).normalize_or(out.any_orthonormal_vector());
    (up.cross(out), up, out)
}

/// The part of a face that a decal covers, with places on its picture.
pub fn decal_mesh(out: &BuildOutput, d: &Decal) -> Option<(Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>)> {
    let fi = face_for(out, &d.face)?;
    let f = &out.faces[fi];
    let (right, up, n) = decal_frame(f, d.at);
    let turn = DVec2::from_angle(-d.angle.to_radians());
    let around = match (f.planar, f.axis, f.radius) {
        (false, Some((o, z)), Some(r)) => Some((o, z.normalize_or(DVec3::Z), r)),
        _ => None,
    };
    // In mm, from the middle of the decal.
    let local = |p: DVec3| -> DVec2 {
        match around {
            Some((o, z, r)) => {
                let flat = |v: DVec3| (v - z * v.dot(z)).normalize_or(DVec3::X);
                let (a, b) = (flat(d.at - o), flat(p - o));
                let t = a.cross(b).dot(z).atan2(a.dot(b));
                let round = z.cross(a);
                DVec2::new(t * r * right.dot(round).signum(), (p - d.at).dot(up))
            }
            None => DVec2::new((p - d.at).dot(right), (p - d.at).dot(up)),
        }
    };
    let (w, h) = (d.width.max(1e-6), d.height.max(1e-6));
    let (mut pos, mut nor, mut uv) = (vec![], vec![], vec![]);
    let m = &out.mesh;
    let lift = (w.min(h) * 0.0005).clamp(0.002, 0.05);
    for (t, face) in m.indices.chunks_exact(3).zip(&m.tri_face) {
        if *face != fi {
            continue;
        }
        let c = [0, 1, 2].map(|i| {
            let p = Vec3::from(m.positions[t[i] as usize]).as_dvec3();
            let q = turn.rotate(local(p));
            (p, Vec3::from(m.normals[t[i] as usize]).as_dvec3(), DVec2::new(q.x / w + 0.5, 0.5 - q.y / h))
        });
        // Across the far side of a cylinder: the decal is not there.
        if around.is_some_and(|(_, _, r)| c.iter().any(|a| c.iter().any(|b| (local(a.0).x - local(b.0).x).abs() > r * 3.0))) {
            continue;
        }
        // What faces the other way is not covered either.
        if around.is_none() && !f.planar && c[0].1.dot(n) < 0.05 {
            continue;
        }
        let mut poly = c.to_vec();
        for (axis, edge, sign) in [(0, 0.0, 1.0), (0, 1.0, -1.0), (1, 0.0, 1.0), (1, 1.0, -1.0)] {
            let side = |q: &(DVec3, DVec3, DVec2)| ((if axis == 0 { q.2.x } else { q.2.y }) - edge) * sign;
            let old = std::mem::take(&mut poly);
            for i in 0..old.len() {
                let (a, b) = (old[i], old[(i + 1) % old.len()]);
                let (x, y) = (side(&a), side(&b));
                if x >= 0.0 {
                    poly.push(a);
                }
                if (x >= 0.0) != (y >= 0.0) {
                    let k = x / (x - y);
                    poly.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k));
                }
            }
        }
        for i in 2..poly.len() {
            for q in [poly[0], poly[i - 1], poly[i]] {
                pos.push((q.0 + q.1 * lift).as_vec3().to_array());
                nor.push(q.1.as_vec3().to_array());
                uv.push([if d.flip { 1.0 - q.2.x } else { q.2.x } as f32, q.2.y as f32]);
            }
        }
    }
    (!pos.is_empty()).then_some((pos, nor, uv))
}

#[allow(clippy::too_many_arguments)]
fn show_decals(cad: Res<Cad>, mut commands: Commands, mut last: Local<Option<(u64, Vec<Decal>, Vec<bool>, bool)>>, old: Query<Entity, With<DecalMesh>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>, mut pictures: Local<Vec<(mendy_document::import::Blob, Handle<Image>)>>) {
    // Blobs are shared, so this copies no pictures.
    let mine: Vec<Decal> = if cad.in_assembly() { vec![] } else { cad.doc.decals.clone() };
    let key = (cad.shape_version, mine, cad.hidden.clone(), natural(&cad) && shaded(&cad));
    if last.as_ref() == Some(&key) {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    let on = key.3;
    *last = Some(key);
    if !on {
        return;
    }
    let mut todo: Vec<(Decal, std::sync::Arc<BuildOutput>, Transform)> = vec![];
    let mut direct = vec![];
    if cad.in_assembly() {
        if let Some(a) = &cad.asm {
            for (doc, out, pose) in a.shown_decals() {
                todo.extend(doc.decals.iter().map(|d| (d.clone(), out.clone(), Transform { translation: pose.t.as_vec3(), rotation: pose.q.as_quat(), ..default() })));
            }
        }
    } else {
        direct = cad.doc.decals.clone();
    }
    let all = todo.iter().map(|t| (&t.0, &*t.1, t.2)).chain(direct.iter().map(|d| (d, &cad.out, Transform::IDENTITY)));
    for (d, out, place) in all {
        if !cad.in_assembly() && face_for(out, &d.face).is_some_and(|f| cad.body_hidden(out.faces[f].solid)) {
            continue;
        }
        let Some((pos, nor, uv)) = decal_mesh(out, d) else { continue };
        let pic = match pictures.iter().find(|p| p.0 == d.image) {
            Some(p) => p.1.clone(),
            None => {
                let Some((px, [w, h])) = d.image.unpack().ok().and_then(|b| crate::home::decode(&b)) else { continue };
                let h = images.add(image(w, h, px, 1, false));
                pictures.push((d.image.clone(), h.clone()));
                h
            }
        };
        let n = pos.len() as u32;
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_indices(Indices::U32((0..n).collect()));
        let m = StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, d.opacity), base_color_texture: Some(pic), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.6, double_sided: true, cull_mode: None, depth_bias: 5.0, ..default() };
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.add(m)), place, DecalMesh));
    }
    // Pictures that nothing shows any more.
    let used: Vec<_> = direct.iter().map(|d| &d.image).chain(todo.iter().map(|t| &t.0.image)).collect();
    pictures.retain(|p| used.contains(&&p.0));
}

// ---------------------------------------------------------------------
// Scenes
// ---------------------------------------------------------------------

/// What is seen of a scene in a direction.
pub fn sky(s: &Scene, d: Vec3) -> Vec3 {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| Vec3::from(a).lerp(Vec3::from(b), k);
    let mut c = if d.y >= 0.0 { mix(s.horizon, s.sky, d.y.sqrt()) } else { mix(s.horizon, s.ground, (-d.y * 5.0).min(1.0)) };
    // Brighter and darker walls around, so that what is round looks round.
    let wall = (d.z.atan2(d.x) * 3.0 + 0.6).sin() * 0.5 + (d.z.atan2(d.x) * 7.0).sin() * 0.14;
    c *= 1.0 + 0.62 * wall * (1.0 - d.y * d.y);
    for (dir, size, bright) in &s.lamps {
        let k = d.dot(Vec3::from(*dir).normalize_or_zero());
        // A panel with soft edges.
        let edge = ((k - size) / (1.0 - size).max(1e-3) * 4.0).clamp(0.0, 1.0);
        c += Vec3::splat(*bright * edge);
    }
    c
}

fn cube_dir(face: usize, u: f32, v: f32) -> Vec3 {
    let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
    match face {
        0 => Vec3::new(1.0, -y, -x),
        1 => Vec3::new(-1.0, -y, x),
        2 => Vec3::new(x, 1.0, y),
        3 => Vec3::new(x, -1.0, -y),
        4 => Vec3::new(x, -y, 1.0),
        _ => Vec3::new(-x, -y, -1.0),
    }
    .normalize()
}

fn half(v: f32) -> u16 {
    // To 16 bits; small and large numbers do not occur.
    let b = v.max(0.0).min(60000.0).to_bits();
    let e = ((b >> 23) & 0xff) as i32 - 112;
    if e <= 0 { 0 } else { ((e as u32) << 10 | (b >> 13) & 0x3ff) as u16 }
}

/// A picture all around, sharp at first, then more and more blurred.
fn cube(s: &Scene, size: usize, levels: u32, scale: f32, rough: impl Fn(u32) -> f32) -> Image {
    let mut data: Vec<u8> = vec![];
    for face in 0..6 {
        for level in 0..levels {
            let n = (size >> level).max(1);
            let r = rough(level);
            let a = r * r;
            let count = if r < 0.02 { 1 } else { 48 };
            for i in 0..n * n {
                let dir = cube_dir(face, ((i % n) as f32 + 0.5) / n as f32, ((i / n) as f32 + 0.5) / n as f32);
                let (x, y) = dir.any_orthonormal_pair();
                let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
                for k in 0..count {
                    // Evenly over the lobe of a rough surface (GGX).
                    let t = (k as f32 + 0.5) / count as f32;
                    let phi = k as f32 * 2.399_963;
                    let cos = ((1.0 - t) / (1.0 + (a * a - 1.0) * t)).sqrt();
                    let sin = (1.0 - cos * cos).max(0.0).sqrt();
                    let h = x * (sin * phi.cos()) + y * (sin * phi.sin()) + dir * cos;
                    let l = h * (2.0 * dir.dot(h)) - dir;
                    let w = dir.dot(l);
                    if w > 0.0 {
                        sum += sky(s, l) * w;
                        weight += w;
                    }
                }
                let c = sum / weight.max(1e-6) * scale;
                for v in [c.x, c.y, c.z, 1.0] {
                    data.extend(half(v).to_le_bytes());
                }
            }
        }
    }
    let mut i = Image::new_uninit(Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 6 }, TextureDimension::D2, TextureFormat::Rgba16Float, RenderAssetUsages::RENDER_WORLD);
    i.texture_descriptor.mip_level_count = levels;
    i.data = Some(data);
    i.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    i.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { mag_filter: ImageFilterMode::Linear, min_filter: ImageFilterMode::Linear, mipmap_filter: ImageFilterMode::Linear, ..default() });
    i
}

/// Light all around, which is what metal shows.
const AROUND: f32 = 880.0;
/// How much of it lights what does not mirror.
const SOFT: f32 = 0.33;

#[allow(clippy::too_many_arguments)]
fn show_scene(cad: Res<Cad>, mut commands: Commands, mut last: Local<Option<(Scene, crate::prefs::Prefs)>>, cams: Query<Entity, With<crate::camera::CadCamera>>, mut light: ResMut<GlobalAmbientLight>, mut suns: Query<&mut DirectionalLight>, back: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>), With<crate::camera::Background>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let (s, p) = (scene_of(&cad), crate::prefs::get());
    if last.as_ref().is_some_and(|l| l.0 == s && l.1 == p) || cams.is_empty() {
        return;
    }
    let same_air = last.as_ref().is_some_and(|l| (l.0.sky, l.0.horizon, l.0.ground, &l.0.lamps) == (s.sky, s.horizon, s.ground, &s.lamps));
    if !same_air {
        let specular = images.add(cube(&s, 64, 7, 1.0, |l| l as f32 / 6.0));
        let diffuse = images.add(cube(&s, 8, 1, SOFT, |_| 1.0));
        for c in &cams {
            commands.entity(c).insert(EnvironmentMapLight { diffuse_map: diffuse.clone(), specular_map: specular.clone(), intensity: AROUND * p.brightness * s.ambient, ..default() });
        }
    } else {
        for c in &cams {
            let k = AROUND * p.brightness * s.ambient;
            commands.entity(c).entry::<EnvironmentMapLight>().and_modify(move |mut e| e.intensity = k);
        }
    }
    light.brightness = 90.0 * p.brightness * s.ambient;
    for mut d in &mut suns {
        // A face square to the light has the color that was chosen, not a
        // brighter one: light colors would go white.
        d.illuminance = 2400.0 * p.brightness * s.sun;
    }
    let lin = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array();
    let (top, bottom) = back_colors(&cad);
    let pic = s.image.as_ref().filter(|_| s.back == Backdrop::Image).and_then(|b| crate::home::decode(&b.unpack().ok()?)).map(|(px, [w, h])| images.add(image(w, h, px, 1, false)));
    for (m, mat) in &back {
        if let Some(mut m) = meshes.get_mut(&m.0) {
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![lin(bottom), lin(bottom), lin(top), lin(top)]);
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        }
        if let Some(mut m) = mats.get_mut(&mat.0) {
            m.base_color_texture = pic.clone();
        }
    }
    *last = Some((s, p));
}

/// How dark the floor is below the model: what is seen of it from above,
/// blurred.
pub fn shadow(out: &BuildOutput, shown: impl Fn(usize) -> bool, n: usize) -> Option<(Vec<u8>, [Vec3; 4])> {
    let (lo, hi) = out.bbox?;
    let size = ((hi.x - lo.x).max(hi.z - lo.z) * 1.7).max(1e-3);
    let (cx, cz) = ((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0);
    let put = |p: [f32; 3]| Vec2::new(((p[0] as f64 - cx) / size + 0.5) as f32 * n as f32, ((p[2] as f64 - cz) / size + 0.5) as f32 * n as f32);
    let mut a = vec![0f32; n * n];
    for (t, f) in out.mesh.indices.chunks_exact(3).zip(&out.mesh.tri_face) {
        if !out.faces.get(*f).is_some_and(|f| shown(f.solid)) {
            continue;
        }
        let p = [0, 1, 2].map(|i| put(out.mesh.positions[t[i] as usize]));
        let (u, v) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
        if area.abs() < 1e-9 {
            continue;
        }
        for y in u.y.floor().max(0.0) as usize..=(v.y.ceil().max(0.0) as usize).min(n - 1) {
            for x in u.x.floor().max(0.0) as usize..=(v.x.ceil().max(0.0) as usize).min(n - 1) {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| (p[j] - p[i]).perp_dot(q - p[i]) / area);
                if w.iter().all(|w| *w > -0.02) {
                    a[y * n + x] = 1.0;
                }
            }
        }
    }
    // Three passes of a box are almost a bell.
    let r = (n / 26) as i32;
    for pass in 0..6 {
        let b = a.clone();
        for y in 0..n as i32 {
            for x in 0..n as i32 {
                let mut s = 0.0;
                for k in -r..=r {
                    let (i, j) = if pass % 2 == 0 { (x + k, y) } else { (x, y + k) };
                    if (0..n as i32).contains(&i) && (0..n as i32).contains(&j) {
                        s += b[(j * n as i32 + i) as usize];
                    }
                }
                a[(y * n as i32 + x) as usize] = s / (2 * r + 1) as f32;
            }
        }
    }
    let px = a.iter().flat_map(|v| [0, 0, 0, (v * 110.0).round().clamp(0.0, 255.0) as u8]).collect();
    let y = (lo.y - (hi.y - lo.y).max(size * 0.01) * 0.002) as f32;
    let (h, cx, cz) = (size as f32 / 2.0, cx as f32, cz as f32);
    Some((px, [Vec3::new(cx - h, y, cz - h), Vec3::new(cx + h, y, cz - h), Vec3::new(cx + h, y, cz + h), Vec3::new(cx - h, y, cz + h)]))
}

#[allow(clippy::too_many_arguments)]
fn show_floor(cad: Res<Cad>, mut commands: Commands, mut last: Local<Option<(bool, u64, Vec<bool>)>>, old: Query<Entity, With<Floor>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let on = scene_of(&cad).floor_shadow && shaded(&cad) && natural(&cad) && cad.sketch.is_none() && !cad.home;
    let key = (on, cad.shape_version, cad.hidden.clone());
    if last.as_ref() == Some(&key) {
        return;
    }
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let n = 128;
    let Some((px, c)) = Some(()).filter(|_| on).and_then(|_| shadow(&cad.out, |b| !cad.body_hidden(b), n)) else { return };
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, c.map(|v| v.to_array()).to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    mesh.insert_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]));
    let m = StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(images.add(image(n, n, px, 1, false))), alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, depth_bias: -50.0, ..default() };
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.add(m)), Transform::IDENTITY, Floor));
}

// ---------------------------------------------------------------------
// Hidden lines
// ---------------------------------------------------------------------

/// Looks like the background, and so covers what is behind it.
#[derive(Asset, TypePath, AsBindGroup, Clone, Default)]
pub struct Veil {
    #[uniform(0)]
    top: LinearRgba,
    #[uniform(0)]
    bottom: LinearRgba,
    /// Where the view begins, and how high it is.
    #[uniform(0)]
    area: Vec4,
}

const VEIL: Handle<Shader> = bevy::asset::uuid_handle!("6f1d3c52-8f0b-4e55-9a64-3c0f6b1d7a21");
const VEIL_CODE: &str = "
struct Back { top: vec4<f32>, bottom: vec4<f32>, area: vec4<f32> }
@group(3) @binding(0) var<uniform> back: Back;
@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let y = (at.y - back.area.x) / back.area.y;
    // The background is a little larger than the view.
    return mix(back.top, back.bottom, clamp(0.5 + (y - 0.5) / 1.05, 0.0, 1.0));
}
";

impl Material for Veil {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        VEIL.into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, d: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        d.primitive.cull_mode = None;
        Ok(())
    }
}

/// Is it dark behind the model? Faint lines are light there.
pub fn dark_view(cad: &Cad) -> bool {
    let (a, b) = back_colors(cad);
    ((Vec3::from(a) + Vec3::from(b)) * 0.5).dot(Vec3::new(0.2126, 0.7152, 0.0722)) <= 0.45
}

/// The colors behind the model.
pub fn back_colors(cad: &Cad) -> ([f32; 3], [f32; 3]) {
    let (s, p) = (scene_of(cad), crate::prefs::get());
    match s.back {
        Backdrop::User if p.back == crate::prefs::Back::Plain => (p.top, p.top),
        Backdrop::User => (p.top, p.bottom),
        Backdrop::Plain => (s.top, s.top),
        Backdrop::Gradient => (s.top, s.bottom),
        Backdrop::Image => ([1.0; 3], [1.0; 3]),
    }
}

#[derive(Component)]
pub struct VeilMesh;

#[allow(clippy::type_complexity)]
fn show_veil(cad: Res<Cad>, cams: Query<&Camera, With<crate::camera::CadCamera>>, mut commands: Commands, mut last: Local<Option<(bool, u64, Vec<bool>, ([f32; 3], [f32; 3]), Vec4)>>, old: Query<Entity, With<VeilMesh>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<Veil>>) {
    let area = cams.iter().find_map(|c| c.viewport.as_ref()).map_or(Vec4::ONE, |v| Vec4::new(v.physical_position.y as f32, v.physical_size.y as f32, 0.0, 0.0));
    let key = (matches!(cad.display, DisplayStyle::HiddenVisible | DisplayStyle::HiddenRemoved) && natural(&cad), cad.shape_version, cad.hidden.clone(), back_colors(&cad), area);
    if last.as_ref() == Some(&key) {
        return;
    }
    let (on, (top, bottom)) = (key.0, key.3);
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let m = &cad.out.mesh;
    let idx: Vec<u32> = m.indices.chunks_exact(3).zip(&m.tri_face).filter(|(_, f)| !cad.out.faces.get(**f).is_some_and(|f| cad.body_hidden(f.solid))).flat_map(|(t, _)| [t[0], t[1], t[2]]).collect();
    if !on || idx.is_empty() {
        return;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
    mesh.insert_indices(Indices::U32(idx));
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.add(Veil { top: Color::srgb(top[0], top[1], top[2]).into(), bottom: Color::srgb(bottom[0], bottom[1], bottom[2]).into(), area })), Transform::IDENTITY, VeilMesh));
}

/// Lines along which round faces turn away: their outline from any side.
#[derive(Default)]
pub struct Rims {
    version: Option<u64>,
    /// Two points, the normals on both sides, and the body.
    list: Vec<(Vec3, Vec3, Vec3, Vec3, usize)>,
}

impl Rims {
    pub fn update(&mut self, cad: &Cad) {
        if self.version == Some(cad.shape_version) {
            return;
        }
        self.version = Some(cad.shape_version);
        self.list.clear();
        let m = &cad.out.mesh;
        let key = |p: [f32; 3]| p.map(|v| (v * 4096.0).round() as i64);
        let mut open: HashMap<(usize, [i64; 3], [i64; 3]), (Vec3, Vec3, Vec3)> = HashMap::new();
        for (t, f) in m.indices.chunks_exact(3).zip(&m.tri_face) {
            let Some(info) = cad.out.faces.get(*f).filter(|f| !f.planar) else { continue };
            let p = [0, 1, 2].map(|i| m.positions[t[i] as usize]);
            let q = p.map(Vec3::from);
            let n = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero();
            if n == Vec3::ZERO {
                continue;
            }
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (a, b) = (key(p[i]), key(p[j]));
                match open.remove(&(*f, b, a)) {
                    Some((_, _, other)) => self.list.push((q[i], q[j], n, other, info.solid)),
                    None => {
                        open.insert((*f, a, b), (q[i], q[j], n));
                    }
                }
            }
        }
    }

    /// Those seen from a camera that looks this way, or stands there.
    pub fn seen<'a>(&'a self, cad: &'a Cad, forward: Vec3, eye: Option<Vec3>, px: f32) -> impl Iterator<Item = (Vec3, Vec3)> + 'a {
        self.list.iter().filter(move |(a, b, n, m, body)| {
            let d = eye.map_or(forward, |e| (*a + *b) / 2.0 - e);
            // (Seen right along a wall, rounding must not make a rim of it.)
            let d = d.normalize_or_zero();
            (n.dot(d) > 1e-5) != (m.dot(d) > 1e-5) && !cad.body_hidden(*body)
        }).map(move |r| {
            // Just outside, so that the face does not hide half of it.
            let o = (r.2 + r.3).normalize_or_zero() * px * 0.7;
            (r.0 + o, r.1 + o)
        })
    }
}

/// A small picture of an appearance: a ball in its color.
pub fn ball(a: &Appearance, n: usize) -> Vec<u8> {
    let s = Scene::default();
    let mut px = Vec::with_capacity(n * n * 4);
    for i in 0..n * n {
        let (x, y) = (((i % n) as f32 + 0.5) / n as f32 * 2.0 - 1.0, 1.0 - ((i / n) as f32 + 0.5) / n as f32 * 2.0);
        let (x, y) = (x * 1.06, y * 1.06);
        let d = x * x + y * y;
        let edge = ((1.0 - d.sqrt()) * n as f32 * 0.47).clamp(0.0, 1.0);
        if edge <= 0.0 {
            px.extend([0, 0, 0, 0]);
            continue;
        }
        let nrm = Vec3::new(x, y, (1.0 - d).max(0.0).sqrt());
        let col = Vec3::from(Color::srgb(a.color[0], a.color[1], a.color[2]).to_linear().to_vec3());
        let tex = a.texture.map_or(1.0, |t| {
            let v = shade(t.pattern, (0.5 + x * 0.45).rem_euclid(1.0), (0.5 - y * 0.45).rem_euclid(1.0));
            v.powf(2.2)
        });
        let col = col * tex;
        let key = nrm.dot(Vec3::new(0.35, 0.55, 0.75).normalize()).max(0.0);
        let dif = col * (0.42 + 0.75 * key) * (1.0 - a.metallic);
        let r = nrm * (2.0 * nrm.z) - Vec3::Z;
        let rough = a.roughness;
        // The scene in it, the more blurred the rougher it is.
        let mut env = Vec3::ZERO;
        for k in 0..6 {
            let t = k as f32 / 6.0 * TAU;
            env += sky(&s, (r + Vec3::new(t.cos(), t.sin(), 0.3) * rough * 0.8).normalize());
        }
        env /= 6.0;
        // Around it is a studio with a dark floor, so that metal looks like it.
        env *= 0.25 + 0.75 * ((r.y + 0.35) * 1.6).clamp(0.0, 1.0);
        let fres = 0.04 + 0.96 * (1.0 - nrm.z).powi(5) * (1.0 - rough);
        let spec = env * (col * a.metallic + Vec3::splat(fres * (1.0 - a.metallic)));
        let shine = key.powf(8.0 + 220.0 * (1.0 - rough).powi(3)) * (1.0 - rough) * 0.8;
        let mut c = dif + spec + Vec3::splat(shine) * (1.0 - a.metallic * 0.5) + col * a.glow;
        if a.transparency > 0.0 {
            c = c.lerp(Vec3::splat(0.85 - 0.25 * ((x * 5.0).floor() + (y * 5.0).floor()).rem_euclid(2.0)), a.transparency * 0.75);
        }
        let o = Color::linear_rgb(c.x.min(1.0), c.y.min(1.0), c.z.min(1.0)).to_srgba();
        px.extend([o.red, o.green, o.blue].map(|v| (v * 255.0) as u8));
        px.push((edge * 255.0) as u8);
    }
    px
}
