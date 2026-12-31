//! Writing GLB (binary glTF 2.0): the model with its colors and appearances
//! as one file, for web pages, viewers and rendering programs. In metres,
//! with Y up, as the format wants it.
//!
//! What is there many times (the bolts of an assembly) is written once and
//! placed many times.

use glam::{DMat3, DQuat, DVec3};
use serde_json::{Value, json};
use std::collections::HashMap;

/// How a surface looks. Colors are linear, not sRGB.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub name: String,
    pub color: [f32; 3],
    pub alpha: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub glow: f32,
}

/// A body as triangles, in mm and where it is in the model.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub name: String,
    /// The component it is of, by number and name. The bodies of one follow
    /// each other.
    pub of: Option<(u32, String)>,
    pub points: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// The corners of its triangles, by look (into the list of looks).
    pub parts: Vec<(usize, Vec<u32>)>,
}

fn v(p: [f32; 3]) -> DVec3 {
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// Three points far from each other, not in one line.
fn three(points: &[[f32; 3]]) -> Option<[usize; 3]> {
    let far = |f: &dyn Fn(DVec3) -> f64| (0..points.len()).map(|i| (i, f(v(points[i])))).max_by(|a, b| a.1.total_cmp(&b.1));
    let first = v(*points.first()?);
    let a = far(&|p| p.distance_squared(first))?.0;
    let pa = v(points[a]);
    let (b, ab) = far(&|p| p.distance_squared(pa))?;
    let u = (v(points[b]) - pa).normalize_or_zero();
    let (c, off) = far(&|p| (p - pa).cross(u).length_squared())?;
    (off > ab * 1e-8 && ab > 0.0).then_some([a, b, c])
}

fn frame(points: &[[f32; 3]], [a, b, c]: [usize; 3]) -> DMat3 {
    let (pa, pb, pc) = (v(points[a]), v(points[b]), v(points[c]));
    let x = (pb - pa).normalize_or(DVec3::X);
    let z = x.cross(pc - pa).normalize_or(DVec3::Z);
    DMat3::from_cols(x, z.cross(x), z)
}

/// How `b` lies to `a`, if it is the very same body somewhere else.
fn moved(a: &Body, b: &Body, at: [usize; 3]) -> Option<(DQuat, DVec3)> {
    if a.points.len() != b.points.len() || a.parts != b.parts {
        return None;
    }
    let turn = frame(&b.points, at) * frame(&a.points, at).transpose();
    let shift = v(b.points[at[0]]) - turn * v(a.points[at[0]]);
    // As exact as the numbers of the mesh are where the two lie.
    let reach = a.points.iter().chain(&b.points).flatten().fold(0.0f32, |m, x| m.max(x.abs())) as f64;
    let near = 1e-3 + reach * 2e-6;
    let same = a.points.iter().zip(&b.points).all(|(p, q)| (turn * v(*p) + shift).distance_squared(v(*q)) < near * near)
        && a.normals.iter().zip(&b.normals).all(|(p, q)| (turn * v(*p)).distance_squared(v(*q)) < 1e-4);
    same.then(|| (DQuat::from_mat3(&turn).normalize(), shift))
}

struct Bin {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Bin {
    /// A list of its own; the number of its accessor.
    fn add(&mut self, bytes: &[u8], target: u32, mut accessor: Value) -> usize {
        self.views.push(json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len(), "target": target }));
        self.data.extend_from_slice(bytes);
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        accessor["bufferView"] = json!(self.views.len() - 1);
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn vectors(&mut self, list: &[[f32; 3]], bounds: bool) -> usize {
        let bytes: Vec<u8> = list.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        let mut a = json!({ "componentType": 5126, "count": list.len(), "type": "VEC3" });
        if bounds {
            let (lo, hi) = list.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(l, h), p| ([0, 1, 2].map(|i| l[i].min(p[i])), [0, 1, 2].map(|i| h[i].max(p[i]))));
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.add(&bytes, 34962, a)
    }

    fn corners(&mut self, list: &[u32], points: usize) -> usize {
        let small = points < 65535;
        let bytes: Vec<u8> = if small { list.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect() } else { list.iter().flat_map(|i| i.to_le_bytes()).collect() };
        self.add(&bytes, 34963, json!({ "componentType": if small { 5123 } else { 5125 }, "count": list.len(), "type": "SCALAR" }))
    }
}

fn material(l: &Look) -> Value {
    let round = |x: f32| (x.clamp(0.0, 1.0) as f64 * 1e4).round() / 1e4;
    let [r, g, b] = l.color.map(round);
    let mut m = json!({
        "name": l.name,
        "doubleSided": true,
        "pbrMetallicRoughness": { "baseColorFactor": [r, g, b, round(l.alpha)], "metallicFactor": round(l.metallic), "roughnessFactor": round(l.roughness) },
    });
    if l.alpha < 0.999 {
        m["alphaMode"] = json!("BLEND");
    }
    if l.glow > 0.0 {
        m["emissiveFactor"] = json!(l.color.map(|c| round(c * l.glow)));
    }
    m
}

/// The bodies as a GLB file.
pub fn glb(name: &str, bodies: &[Body], looks: &[Look], version: &str) -> Result<Vec<u8>, String> {
    let mut bin = Bin { data: vec![], views: vec![], accessors: vec![] };
    let (mut meshes, mut nodes): (Vec<Value>, Vec<Value>) = (vec![], vec![json!({ "name": name })]);
    // What is written already: the body, its three points, its middle, its mesh.
    let mut known: HashMap<(usize, usize), Vec<(usize, Option<[usize; 3]>, DVec3, usize)>> = HashMap::new();
    let (mut top, mut inner): (Vec<usize>, Option<(u32, usize)>) = (vec![], None);
    for (i, b) in bodies.iter().enumerate() {
        let corners: usize = b.parts.iter().map(|p| p.1.len()).sum();
        if corners == 0 || b.points.is_empty() || b.normals.len() != b.points.len() {
            continue;
        }
        let same = known.entry((b.points.len(), corners)).or_default();
        let place = same.iter().find_map(|(k, at, mid, mesh)| moved(&bodies[*k], b, (*at)?).map(|(q, t)| (*mesh, q, q * *mid + t)));
        let (mesh, turn, shift) = match place {
            Some(p) => p,
            None => {
                let (lo, hi) = b.points.iter().fold((DVec3::MAX, DVec3::MIN), |(l, h), p| (l.min(v(*p)), h.max(v(*p))));
                let mid = (lo + hi) / 2.0;
                let points: Vec<[f32; 3]> = b.points.iter().map(|p| ((v(*p) - mid) / 1000.0).as_vec3().to_array()).collect();
                let normals: Vec<[f32; 3]> = b.normals.iter().map(|n| v(*n).normalize_or(DVec3::Y).as_vec3().to_array()).collect();
                let (p, n) = (bin.vectors(&points, true), bin.vectors(&normals, false));
                let parts: Vec<Value> = b
                    .parts
                    .iter()
                    .filter(|x| !x.1.is_empty())
                    .map(|(look, t)| json!({ "attributes": { "POSITION": p, "NORMAL": n }, "indices": bin.corners(t, points.len()), "material": look }))
                    .collect();
                meshes.push(json!({ "name": b.name, "primitives": parts }));
                // Many different bodies of the same size need not all be tried.
                if same.len() < 32 {
                    same.push((i, three(&b.points), mid, meshes.len() - 1));
                }
                (meshes.len() - 1, DQuat::IDENTITY, mid)
            }
        };
        let mut node = json!({ "name": b.name, "mesh": mesh, "translation": (shift / 1000.0).to_array() });
        if turn.w.abs() < 1.0 - 1e-12 {
            node["rotation"] = json!(turn.to_array());
        }
        nodes.push(node);
        let me = nodes.len() - 1;
        match &b.of {
            None => top.push(me),
            Some((n, name)) => {
                let home = match inner {
                    Some((k, at)) if k == *n => at,
                    _ => {
                        nodes.push(json!({ "name": name, "children": [] }));
                        top.push(nodes.len() - 1);
                        inner = Some((*n, nodes.len() - 1));
                        nodes.len() - 1
                    }
                };
                if let Some(c) = nodes[home]["children"].as_array_mut() {
                    c.push(json!(me));
                }
            }
        }
    }
    if meshes.is_empty() {
        return Err("There is nothing to write that can be seen.".into());
    }
    nodes[0]["children"] = json!(top);
    let doc = json!({
        "asset": { "version": "2.0", "generator": format!("Mendy CAD {version}") },
        "scene": 0,
        "scenes": [{ "name": name, "nodes": [0] }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": looks.iter().map(material).collect::<Vec<_>>(),
        "buffers": [{ "byteLength": bin.data.len() }],
        "bufferViews": bin.views,
        "accessors": bin.accessors,
    });
    let mut text = doc.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let whole = 12 + 8 + text.len() + 8 + bin.data.len();
    let size = |n: usize| u32::try_from(n).map_err(|_| "The model is too large for a GLB file (4 GB). Choose a lower image quality.".to_string());
    let mut out = Vec::with_capacity(whole);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size(whole)?.to_le_bytes());
    out.extend(size(text.len())?.to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(size(bin.data.len())?.to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin.data);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wedge, turned and moved.
    fn wedge(q: DQuat, t: DVec3, look: usize) -> Body {
        let p = [[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.0, 20.0, 0.0], [0.0, 0.0, 10.0]].map(|x| DVec3::from_array(x));
        let mut b = Body { name: "Wedge".into(), parts: vec![(look, vec![]), (1, vec![])], ..Default::default() };
        for (k, f) in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]].into_iter().enumerate() {
            let n = (p[f[1]] - p[f[0]]).cross(p[f[2]] - p[f[0]]).normalize();
            for i in f {
                b.parts[(k == 3) as usize].1.push(b.points.len() as u32);
                b.points.push((q * p[i] + t).as_vec3().to_array());
                b.normals.push((q * n).as_vec3().to_array());
            }
        }
        b
    }

    fn look(name: &str, alpha: f32) -> Look {
        Look { name: name.into(), color: [1.0, 0.25, 0.0], alpha, metallic: 0.0, roughness: 0.4, glow: 0.0 }
    }

    /// Read back by a reader that is not ours, which also checks the file.
    #[test]
    fn read_by_another_reader() {
        let q = DQuat::from_euler(glam::EulerRot::XYZ, 0.3, -1.1, 2.0);
        let t = DVec3::new(4000.0, -250.0, 90.0);
        let mut bodies = vec![wedge(DQuat::IDENTITY, DVec3::ZERO, 0), wedge(q, t, 0), wedge(DQuat::IDENTITY, t, 2)];
        // The mirror image is another body.
        let mut left = wedge(DQuat::IDENTITY, DVec3::ZERO, 0);
        for p in left.points.iter_mut().chain(&mut left.normals) {
            p[0] = -p[0];
        }
        bodies.push(left);
        for (i, b) in bodies.iter_mut().enumerate() {
            b.of = Some((i as u32 / 2, format!("Part<{}>", i / 2 + 1)));
        }
        let file = glb("Two \"wedges\"", &bodies, &[look("Red", 1.0), look("Glass", 0.3), look("Lamp", 1.0)], "test").unwrap();
        let g = ::gltf::Gltf::from_slice(&file).unwrap();
        let blob = g.blob.as_deref().unwrap();
        // The turned one is the first again; another color and the mirror image are not.
        assert_eq!((g.meshes().count(), g.materials().count()), (3, 3));
        let root = g.default_scene().unwrap().nodes().next().unwrap();
        assert_eq!((root.name(), root.children().count()), (Some("Two \"wedges\""), 2));
        let placed: Vec<_> = root.children().flat_map(|c| c.children().collect::<Vec<_>>()).collect();
        assert_eq!(placed.iter().map(|n| n.mesh().unwrap().index()).collect::<Vec<_>>(), [0, 0, 1, 2]);
        for (n, b) in placed.iter().zip(&bodies) {
            let m = glam::Mat4::from_cols_array_2d(&n.transform().matrix());
            for (p, (_, corners)) in n.mesh().unwrap().primitives().zip(&b.parts) {
                let r = p.reader(|_| Some(blob));
                let (at, normal): (Vec<_>, Vec<_>) = (r.read_positions().unwrap().collect(), r.read_normals().unwrap().collect());
                assert_eq!(r.read_indices().unwrap().into_u32().collect::<Vec<_>>(), *corners);
                for i in corners.iter().map(|i| *i as usize) {
                    assert!(m.transform_point3(at[i].into()).distance(glam::Vec3::from(b.points[i]) / 1000.0) < 2e-6);
                    assert!(m.transform_vector3(normal[i].into()).distance(b.normals[i].into()) < 1e-4);
                }
            }
        }
        assert_eq!(g.materials().map(|m| m.alpha_mode() == ::gltf::material::AlphaMode::Blend).collect::<Vec<_>>(), [false, true, false]);
        assert!(glb("x", &[Body::default()], &[], "test").is_err());
    }
}
