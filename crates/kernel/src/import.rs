//! Bodies from files of other programs.

use cadrum::Solid;
use mendy_document::import::{Blob, mesh};
use std::collections::HashMap;

/// Faces and edges a body may have, so that it can still be worked with.
pub const MOST: usize = 30_000;

pub struct Imported {
    pub data: Blob,
    pub color: Option<[f32; 3]>,
    pub bodies: usize,
    pub surfaces: usize,
    pub faces: usize,
}

/// What is kept in a document.
pub(crate) fn bodies(data: &Blob) -> Result<Vec<Solid>, String> {
    let bytes = data.unpack()?;
    Solid::read_brep(&mut &bytes[..]).map_err(|e| format!("The imported body cannot be read: {e:?}"))
}

/// Read a STEP, BREP, STL, OBJ or 3MF file.
pub fn read(ext: &str, bytes: &[u8]) -> Result<Imported, String> {
    let solids = match ext {
        "step" | "stp" => {
            if !bytes.iter().take(4096).copied().collect::<Vec<u8>>().windows(9).any(|w| w == b"ISO-10303") {
                return Err("This is not a STEP file.".into());
            }
            Solid::read_step(&mut &bytes[..]).map_err(|e| format!("This STEP file cannot be read ({e:?})."))?
        }
        "brep" | "brp" => Solid::read_brep(&mut &bytes[..]).map_err(|_| "This BREP file cannot be read. Only the binary kind can.".to_string())?,
        _ => from_mesh(&mesh::read(ext, bytes)?)?,
    };
    if solids.is_empty() {
        return Err("There are no bodies in this file.".into());
    }
    let faces: usize = solids.iter().map(|s| s.iter_face().count()).sum();
    if faces > MOST {
        return Err(format!("This model has {faces} faces; up to {MOST} can be opened. Reduce it in the program it is from."));
    }
    // The color most of it has.
    let mut votes: HashMap<[u32; 3], usize> = HashMap::new();
    for s in &solids {
        for c in s.colormap().values() {
            *votes.entry([c.r, c.g, c.b].map(f32::to_bits)).or_default() += 1;
        }
    }
    let color = votes.into_iter().max_by_key(|v| v.1).map(|v| v.0.map(f32::from_bits)).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x)));
    let mut brep = vec![];
    Solid::write_brep(&solids, &mut brep).map_err(|e| format!("{e:?}"))?;
    let surfaces = solids.iter().filter(|s| !s.is_closed()).count();
    Ok(Imported { data: Blob::pack(&brep), color, bodies: solids.len(), surfaces, faces })
}

fn from_mesh(m: &mesh::Mesh) -> Result<Vec<Solid>, String> {
    if m.triangles.len() > 4 * MOST {
        return Err(format!("This mesh has {} triangles; up to {} can be opened. Reduce it first, for example in Blender or MeshLab.", m.triangles.len(), 4 * MOST));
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
    for p in pieces {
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
        out.extend(Solid::from_triangles(&points, &list).map_err(|e| format!("This mesh cannot be made into a body ({e:?})."))?);
    }
    Ok(out)
}
