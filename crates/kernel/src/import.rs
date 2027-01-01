//! Bodies from files of other programs.

use crate::guarded;
use cadrum::Solid;
use mendy_document::import::{Blob, mesh};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A long reading or Convert Mesh, watched from another thread: told to
/// stop, and telling how far it has got.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub stop: Arc<AtomicBool>,
    pub told: Arc<Mutex<String>>,
}

/// What is returned when the watch said to stop.
pub const CANCELLED: &str = "Cancelled.";

impl Watch {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn tell(&self, s: String) {
        *self.told.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }
    /// How far it has got.
    pub fn now(&self) -> String {
        self.told.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Faces a file may have, so that it can still be worked with: a browser has
/// much less memory to give.
pub const MOST: usize = if cfg!(target_arch = "wasm32") { 30_000 } else { MOST_DESKTOP };
const MOST_DESKTOP: usize = 200_000;

/// Why a model with so many faces is not opened.
fn too_many(faces: usize, most: usize) -> String {
    if most < MOST_DESKTOP && faces <= MOST_DESKTOP {
        return format!("This model has {faces} faces; the browser version opens up to {most}, as a browser has less memory. The desktop version opens it (up to {MOST_DESKTOP} faces).");
    }
    format!("This model has {faces} faces; up to {most} can be opened. Reduce it in the program it is from.")
}

/// Triangles a mesh may have: each becomes a face with edges of its own.
const MOST_TRIANGLES: usize = 120_000;

pub struct Imported {
    pub data: Blob,
    pub color: Option<[f32; 3]>,
    pub bodies: usize,
    pub surfaces: usize,
    pub faces: usize,
}

/// The solids kept in a document (for Convert Mesh).
pub fn solids(data: &Blob) -> Result<Vec<Solid>, String> {
    bodies(data)
}

/// What is kept in a document.
pub(crate) fn bodies(data: &Blob) -> Result<Vec<Solid>, String> {
    let bytes = data.unpack()?;
    from_brep(&bytes).map_err(|e| format!("The imported body cannot be read: {e}"))
}

/// Bodies as they are kept, or of a BREP file.
fn from_brep(bytes: &[u8]) -> Result<Vec<Solid>, String> {
    #[cfg(not(feature = "own"))]
    if bytes.starts_with(b"MBREP1") {
        return carried_over(bytes);
    }
    Solid::read_brep(&mut &bytes[..]).map_err(|e| format!("{e:?}"))
}

/// The bodies our own kernel wrote. They come by way of STEP, which takes a
/// while, so the last ones are remembered.
#[cfg(not(feature = "own"))]
fn carried_over(bytes: &[u8]) -> Result<Vec<Solid>, String> {
    static LAST: Mutex<Vec<(Vec<u8>, Vec<u8>)>> = Mutex::new(vec![]);
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
    let known = last().iter().find(|x| x.0 == bytes).map(|x| x.1.clone());
    if let Some(b) = known {
        return Solid::read_brep(&mut &b[..]).map_err(|e| format!("{e:?}"));
    }
    let mut step = vec![];
    let ours = mendy_brep::Solid::read_brep(&mut &bytes[..]).map_err(|e| format!("{e:?}"))?;
    mendy_brep::Solid::write_step(&ours, &mut step).map_err(|e| format!("{e:?}"))?;
    let solids = Solid::read_step(&mut &step[..]).map_err(|e| format!("{e:?}"))?;
    let mut brep = vec![];
    if Solid::write_brep(&solids, &mut brep).is_ok() {
        let mut l = last();
        if l.len() >= 8 {
            l.remove(0);
        }
        l.push((bytes.to_vec(), brep));
    }
    Ok(solids)
}

/// Read a STEP, BREP, STL, OBJ or 3MF file.
pub fn read(ext: &str, bytes: &[u8]) -> Result<Imported, String> {
    read_with(ext, bytes, None)
}

/// The same; a mesh with `fit` (a tolerance, mm) has its planes, cylinders,
/// cones, spheres and tori found again, and is made of those faces.
pub fn read_with(ext: &str, bytes: &[u8], fit: Option<f64>) -> Result<Imported, String> {
    read_watched(ext, bytes, fit, &Watch::default())
}

/// The same, watched.
pub fn read_watched(ext: &str, bytes: &[u8], fit: Option<f64>, w: &Watch) -> Result<Imported, String> {
    guarded(|| {
        let solids = match ext {
            "step" | "stp" => {
                if !bytes.iter().take(4096).copied().collect::<Vec<u8>>().windows(9).any(|w| w == b"ISO-10303") {
                    return Err("This is not a STEP file.".into());
                }
                Solid::read_step(&mut &bytes[..]).map_err(|e| format!("This STEP file cannot be read ({e:?})."))?
            }
            "brep" | "brp" => from_brep(bytes).map_err(|_| "This BREP file cannot be read. Only the binary kind can.".to_string())?,
            _ => from_mesh(&mesh::read(ext, bytes)?, fit, w)?,
        };
        pack(solids)
    })
}

/// The solids of an import, kept as it keeps them.
fn pack(solids: Vec<Solid>) -> Result<Imported, String> {
    if solids.is_empty() {
        return Err("There are no bodies in this file.".into());
    }
    let faces: usize = solids.iter().map(|s| s.iter_face().count()).sum();
    if faces > MOST {
        return Err(too_many(faces, MOST));
    }
    // The color most of it has: the part's. (Each face keeps its own.) With
    // some that have none, the part stays as new parts are.
    let mut votes: HashMap<Option<[u32; 3]>, usize> = HashMap::new();
    for s in &solids {
        for f in s.iter_face() {
            *votes.entry(crate::color_of(s, f).map(|c| c.map(f32::to_bits))).or_default() += 1;
        }
    }
    let color = if votes.contains_key(&None) { None } else { votes.into_iter().max_by_key(|v| (v.1, v.0)).and_then(|v| v.0).map(|c| c.map(f32::from_bits)) };
    let mut brep = vec![];
    Solid::write_brep(&solids, &mut brep).map_err(|e| format!("{e:?}"))?;
    let surfaces = solids.iter().filter(|s| !s.is_closed()).count();
    Ok(Imported { data: Blob::pack(&brep), color, bodies: solids.len(), surfaces, faces })
}

fn from_mesh(m: &mesh::Mesh, fit: Option<f64>, w: &Watch) -> Result<Vec<Solid>, String> {
    if m.triangles.len() > MOST_TRIANGLES {
        return Err(format!("This mesh has {} triangles; up to {} can be opened. Reduce it first, for example in Blender or MeshLab.", m.triangles.len(), MOST_TRIANGLES));
    }
    // Pieces that share edges, each a body of its own.
    let edge = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut owners: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in m.triangles.iter().enumerate() {
        for k in 0..3 {
            owners.entry(edge(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let mut tris = m.triangles.clone();
    let mut piece = vec![usize::MAX; tris.len()];
    let mut pieces: Vec<Vec<usize>> = vec![];
    for i in 0..tris.len() {
        if piece[i] != usize::MAX {
            continue;
        }
        let n = pieces.len();
        piece[i] = n;
        let (mut todo, mut list) = (vec![i], vec![]);
        while let Some(t) = todo.pop() {
            list.push(t);
            for k in 0..3 {
                let (a, b) = (tris[t][k], tris[t][(k + 1) % 3]);
                let o = &owners[&edge(a, b)];
                // Where more than two meet, it is not clear how it goes on.
                if o.len() != 2 {
                    continue;
                }
                for &x in o.iter().filter(|x| **x != t) {
                    if piece[x] == usize::MAX {
                        piece[x] = n;
                        // Neighbours go round the same way.
                        if (0..3).any(|j| (tris[x][j], tris[x][(j + 1) % 3]) == (a, b)) {
                            tris[x].swap(1, 2);
                        }
                        todo.push(x);
                    }
                }
            }
        }
        pieces.push(list);
    }
    if pieces.len() > 500 {
        return Err(format!("This mesh falls into {} pieces that are not joined. Repair it first, for example in Blender or MeshLab.", pieces.len()));
    }
    let mut out = vec![];
    let n = pieces.len();
    for (k, p) in pieces.into_iter().enumerate() {
        if w.stopped() {
            return Err(CANCELLED.into());
        }
        if fit.is_some() && n > 1 {
            w.tell(format!("Body {} of {n}", k + 1));
        }
        let mut new: HashMap<u32, u32> = HashMap::new();
        let (mut points, mut list) = (vec![], vec![]);
        for t in p {
            for i in tris[t] {
                let n = new.len() as u32;
                list.push(*new.entry(i).or_insert_with(|| {
                    points.extend(m.points[i as usize].to_array());
                    n
                }));
            }
        }
        // Its own surfaces found again, if asked and they can be; else facets.
        let pts: Vec<[f64; 3]> = points.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
        let tri: Vec<[u32; 3]> = list.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
        match fit.map(|tol| fitted_watched(&pts, &tri, tol, w)) {
            Some(Ok(s)) => {
                out.extend(s);
                continue;
            }
            Some(Err(e)) if e == CANCELLED => return Err(e),
            _ => {}
        }
        out.extend(Solid::from_triangles(&points, &list).map_err(|e| format!("This mesh cannot be made into a body ({e:?})."))?);
    }
    Ok(out)
}

/// Convert Mesh: the bodies of an import (or any solids) made again of
/// planes, cylinders, cones, spheres and tori found in their triangles,
/// within `tolerance` (mm). A body where that fails stays as it was; how
/// many were fitted, and why each other one was not, are returned beside them.
pub fn convert(solids: &[Solid], tolerance: f64) -> Result<(Imported, usize, Vec<String>), String> {
    convert_watched(solids, tolerance, &Watch::default())
}

/// The same, watched: Err(CANCELLED) when it was told to stop.
pub fn convert_watched(solids: &[Solid], tolerance: f64, w: &Watch) -> Result<(Imported, usize, Vec<String>), String> {
    guarded(|| {
        use cadrum::Tessellation;
        let mut out = vec![];
        let mut fit = 0;
        let mut why = vec![];
        for (k, s) in solids.iter().enumerate() {
            if w.stopped() {
                return Err(CANCELLED.into());
            }
            if solids.len() > 1 {
                w.tell(format!("Body {} of {}", k + 1, solids.len()));
            }
            // Facets as they are: a flat face of the import is its triangles' face.
            let mesh = Solid::mesh([s], Tessellation { deflection_linear: 0.001, deflection_angular: 0.2, relative_linear: true }).map_err(|e| format!("{e:?}"))?;
            let pts: Vec<glam::DVec3> = mesh.vertices.iter().map(|p| glam::DVec3::new(p.x, p.y, p.z)).collect();
            let tris: Vec<[usize; 3]> = mesh.indices.chunks(3).filter(|c| c.len() == 3).map(|c| [c[0], c[1], c[2]]).collect();
            let welded = mendy_document::export::MeshBody::welded("", &pts, &tris);
            let pos: Vec<[f64; 3]> = welded.points.iter().map(|p| p.to_array()).collect();
            let tri: Vec<[u32; 3]> = welded.triangles.iter().map(|t| t.map(|i| i as u32)).collect();
            match fitted_watched(&pos, &tri, tolerance, w) {
                Err(e) if e == CANCELLED => return Err(e),
                Ok(made) => {
                    fit += 1;
                    out.extend(made);
                }
                Err(e) => {
                    why.push(e);
                    out.push(s.clone())
                }
            }
        }
        Ok((pack(out)?, fit, why))
    })
}

/// A closed mesh made into one solid of the surfaces fitted to it
/// (mendy-meshfit), checked: closed, sound, as large as the mesh.
pub fn fitted(points: &[[f64; 3]], triangles: &[[u32; 3]], tolerance: f64) -> Result<Vec<Solid>, String> {
    fitted_watched(points, triangles, tolerance, &Watch::default())
}

/// The same, watched: Err(CANCELLED) when it was told to stop.
pub fn fitted_watched(points: &[[f64; 3]], triangles: &[[u32; 3]], tolerance: f64, w: &Watch) -> Result<Vec<Solid>, String> {
    let p = |i: u32| glam::DVec3::from_array(points[i as usize]);
    let volume: f64 = triangles.iter().map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2])))).sum::<f64>() / 6.0;
    // Facing out.
    let tris: Vec<[u32; 3]> = if volume < 0.0 { triangles.iter().map(|t| [t[0], t[2], t[1]]).collect() } else { triangles.to_vec() };
    use mendy_meshfit::watch::{Error, Stage, Watch as Fw};
    // Before: which body, if there are several.
    let body = w.now().split(" · ").next().filter(|b| b.starts_with("Body")).map(|b| format!("{b} · ")).unwrap_or_default();
    let cancel = || w.stopped();
    let progress = |s: Stage, done: usize, total: usize| {
        let what = match s {
            Stage::Painting => "Finding the faces",
            Stage::Fitting => "Fitting surfaces",
            Stage::Joining => "Joining faces",
            Stage::Building => "Building the solid",
        };
        w.tell(format!("{body}{what}: {done} of {total}"));
    };
    let r = mendy_meshfit::reconstruct_watched(points, &tris, tolerance, &Fw::new(&cancel, &progress)).map_err(|e| match e {
        Error::Cancelled => CANCELLED.to_string(),
        Error::Refused(why) => why,
    })?;
    if w.stopped() {
        return Err(CANCELLED.into());
    }
    let b = &r.brep;
    let vertices: Vec<f64> = b.vertices.iter().flatten().copied().collect();
    let (mut edge_data, mut edge_at) = (vec![], vec![]);
    for e in &b.edges {
        edge_at.push(edge_data.len() as u32);
        use mendy_meshfit::brep::EdgeCurve;
        match &e.curve {
            EdgeCurve::Line { origin, dir, length } => {
                edge_data.extend([0.0, e.start as f64, e.end as f64]);
                edge_data.extend(origin.iter().chain(dir.iter()).copied());
                edge_data.push(*length);
            }
            EdgeCurve::Circle { frame, radius } => {
                edge_data.extend([1.0, e.start as f64, e.end as f64]);
                edge_data.extend(frame.origin.iter().chain(frame.axis.iter()).chain(frame.ref_dir.iter()).copied());
                edge_data.push(*radius);
            }
            EdgeCurve::BSpline { degree, control, knots } => {
                edge_data.extend([2.0, e.start as f64, e.end as f64, *degree as f64, control.len() as f64, knots.len() as f64]);
                edge_data.extend(control.iter().flatten().copied());
                edge_data.extend(knots.iter().copied());
            }
        }
    }
    let (mut face_data, mut face_at) = (vec![], vec![]);
    for f in &b.faces {
        face_at.push(face_data.len() as u32);
        use mendy_meshfit::brep::FaceSurface;
        let (kind, frame, a, c) = match &f.surface {
            FaceSurface::Plane { frame } => (0.0, frame, 0.0, 0.0),
            FaceSurface::Cylinder { frame, radius } => (1.0, frame, *radius, 0.0),
            FaceSurface::Cone { frame, radius, half_angle } => (2.0, frame, *radius, *half_angle),
            FaceSurface::Sphere { frame, radius } => (3.0, frame, *radius, 0.0),
            FaceSurface::Torus { frame, major, minor } => (4.0, frame, *major, *minor),
        };
        face_data.extend([kind, if f.same_sense { 1.0 } else { 0.0 }]);
        face_data.extend(frame.origin.iter().chain(frame.axis.iter()).chain(frame.ref_dir.iter()).copied());
        face_data.extend([a, c, f.loops.len() as f64]);
        for l in &f.loops {
            face_data.push(l.len() as f64);
            for (e, forward) in l {
                face_data.extend([*e as f64, if *forward { 1.0 } else { 0.0 }]);
            }
        }
    }
    let solids = Solid::from_boundary(&vertices, &edge_data, &edge_at, &face_data, &face_at, b.tolerance).map_err(|e| format!("The fitted faces do not make a solid ({e:?})."))?;
    let made: f64 = solids.iter().map(|s| s.volume()).sum();
    let closed = solids.iter().all(|s| s.is_closed());
    if solids.is_empty() || !closed || (made - volume.abs()).abs() > 0.02 * volume.abs() {
        return Err(format!("The fitted faces make {} solid(s) of {made:.1} mm³, not one closed solid of {:.1} mm³.", solids.len(), volume.abs()));
    }
    Ok(solids)
}

#[cfg(all(test, not(feature = "own")))]
mod kept_by_ours {
    use super::*;

    /// What versions 0.16.0 and 0.16.1 kept of an imported body opens still.
    #[test]
    fn opens() {
        let rod = mendy_brep::Solid::cylinder(3.0, mendy_brep::DVec3::Z * 10.0);
        let mut b = vec![];
        mendy_brep::Solid::write_brep([&rod], &mut b).unwrap();
        assert!(b.starts_with(b"MBREP1"));
        for _ in 0..2 {
            let s = from_brep(&b).unwrap();
            assert_eq!((s.len(), s[0].iter_face().count()), (1, 3));
            assert!((s[0].volume() - 90.0 * std::f64::consts::PI).abs() < 1e-6, "{}", s[0].volume());
        }
        assert_eq!(read("brep", &b).unwrap().faces, 3);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_model_too_large_for_the_browser_is_sent_to_the_desktop() {
        assert!(super::too_many(100_161, 30_000).contains("desktop version opens it"));
        assert!(!super::too_many(300_000, 30_000).contains("desktop"));
        assert!(!super::too_many(300_000, 200_000).contains("browser"));
    }
}
