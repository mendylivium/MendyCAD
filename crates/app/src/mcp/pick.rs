//! Faces and edges named by a point in the world, [x, y, z], as well as by
//! index: the point snaps to the nearest face or edge. Indices change with
//! every change of the model; a point the AI works out from its own numbers
//! does not.

use bevy::math::{DVec3, Vec3};
use serde_json::Value;

use crate::state::Cad;

type Result<T> = std::result::Result<T, String>;

/// A point given as [x, y, z].
pub fn point(v: &Value) -> Option<DVec3> {
    let l = v.as_array().filter(|l| l.len() == 3)?;
    let n = |i: usize| l[i].as_f64().filter(|x| x.is_finite() && x.abs() < 1e7);
    Some(DVec3::new(n(0)?, n(1)?, n(2)?))
}

/// How far a point may be from what it picks: 5 % of the model's size, at
/// least 0.5 mm.
fn reach(cad: &Cad) -> f64 {
    cad.out.bbox.map_or(1.0, |(a, b)| a.distance(b) * 0.05).max(0.5)
}

fn tri_distance(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f32 {
    // Closest point on a triangle (Ericson, Real-Time Collision Detection).
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return p.distance(a);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return p.distance(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return p.distance(a + ab * (d1 / (d1 - d3)));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return p.distance(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return p.distance(a + ac * (d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return p.distance(b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    p.distance(a + ab * (vb * denom) + ac * (vc * denom))
}

/// The face nearest a point, with its distance; and the next nearest face.
fn nearest_faces(cad: &Cad, p: DVec3) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = face_distances(cad, p).into_iter().enumerate().filter(|x| x.1 < f64::MAX).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.truncate(2);
    out
}

/// How far each face is from p (as drawn); f64::MAX for hidden ones.
pub fn face_distances(cad: &Cad, p: DVec3) -> Vec<f64> {
    let m = &cad.out.mesh;
    let q = p.as_vec3();
    let mut best: Vec<f64> = vec![f64::MAX; cad.out.faces.len()];
    for (ti, tri) in m.indices.chunks_exact(3).enumerate() {
        let f = m.tri_face[ti];
        if f >= best.len() || cad.body_hidden(cad.out.faces[f].solid) {
            continue;
        }
        let v = |i: u32| Vec3::from(m.positions[i as usize]);
        let d = tri_distance(q, v(tri[0]), v(tri[1]), v(tri[2])) as f64;
        if d < best[f] {
            best[f] = d;
        }
    }
    best
}

/// A face: its index, or a point on it.
pub fn face(cad: &Cad, v: &Value) -> Result<usize> {
    if let Some(i) = v.as_u64() {
        return if (i as usize) < cad.out.faces.len() { Ok(i as usize) } else { Err(format!("There is no face {i}. See list_faces.")) };
    }
    let p = point(v).ok_or_else(|| format!("A face is a point on it, [x, y, z], or its index; not {v}."))?;
    let near = nearest_faces(cad, p);
    let Some(&(f, d)) = near.first() else { return Err("There are no faces.".into()) };
    let size = reach(cad);
    if d > size {
        return Err(format!("No face is near {v}: the nearest is {:.3} mm away. Give a point on the face.", d));
    }
    // On an edge between two faces: either could be meant.
    if let Some(&(g, e)) = near.get(1) {
        if e - d < 1e-4 * size.max(1.0) && d < 1e-3 * size.max(1.0) + 1e-3 {
            return Err(format!("{v} is on the boundary of two faces ({f} and {g}). Give a point inside the face."));
        }
    }
    Ok(f)
}

fn seg_distance(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-18 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    p.distance(a + ab * t)
}

/// An edge: its index, or a point on it.
pub fn edge(cad: &Cad, v: &Value) -> Result<usize> {
    if let Some(i) = v.as_u64() {
        return if (i as usize) < cad.out.edges.len() { Ok(i as usize) } else { Err(format!("There is no edge {i}. See list_edges.")) };
    }
    let p = point(v).ok_or_else(|| format!("An edge is a point on it, [x, y, z], or its index; not {v}."))?;
    let mut list: Vec<(usize, f64)> = cad
        .out
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !cad.body_hidden(e.solid))
        .map(|(i, e)| {
            let pts = if e.fine.len() >= 2 { &e.fine } else { &e.points };
            let d = pts.windows(2).map(|w| seg_distance(p, w[0], w[1])).fold(f64::MAX, f64::min);
            (i, if pts.len() == 1 { p.distance(pts[0]) } else { d })
        })
        .collect();
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    let Some(&(i, d)) = list.first() else { return Err("There are no edges.".into()) };
    if d > reach(cad) {
        return Err(format!("No edge is near {v}: the nearest is {d:.3} mm away. Give a point on the edge, such as its middle."));
    }
    // At a corner, where edges meet: either could be meant.
    if let Some(&(j, e)) = list.get(1) {
        if e - d < 1e-6 && d < 1e-3 {
            return Err(format!("{v} is where edges {i} and {j} meet. Give a point along the edge, such as its middle."));
        }
    }
    Ok(i)
}

/// A point on a face, inside it: the middle of its biggest triangle as
/// drawn (its centre may be in a hole of it).
pub fn point_on_face(cad: &Cad, face: usize) -> Option<DVec3> {
    let m = &cad.out.mesh;
    let v = |i: u32| Vec3::from(m.positions[i as usize]);
    m.indices
        .chunks_exact(3)
        .enumerate()
        .filter(|(t, _)| m.tri_face.get(*t) == Some(&face))
        .map(|(_, t)| (v(t[0]), v(t[1]), v(t[2])))
        .max_by(|a, b| (a.1 - a.0).cross(a.2 - a.0).length().total_cmp(&(b.1 - b.0).cross(b.2 - b.0).length()))
        .map(|(a, b, c)| ((a + b + c) / 3.0).as_dvec3())
}
