//! A 3D printing project kept as a 3MF. For other slicers: each object where
//! it lies, the beds as OrcaSlicer's plates. For Mendy CAD: the plate (its
//! beds, items, presets and filaments) and the pieces as they were sent from
//! the model, each a mesh file of its own, read back as they were.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::{Item, Mesh, Plate, Source, placed, to_bed};

/// The plate and the list of pieces, in the 3MF.
pub const META: &str = "Metadata/mendy_print.json";

#[derive(Serialize, Deserialize)]
struct Head {
    version: u32,
    plate: Plate,
    pieces: Vec<PieceHead>,
}

#[derive(Serialize, Deserialize)]
struct PieceHead {
    source: Source,
    name: String,
    file: String,
}

/// A project read back.
#[derive(Debug)]
pub struct Project {
    pub plate: Plate,
    /// The pieces the items are made of, with their names.
    pub pieces: Vec<(Source, String, Mesh)>,
}

/// An object as other slicers get it: the item, its mesh, and the bed it is
/// on (none: it is left out).
pub struct Placed<'a> {
    pub item: &'a Item,
    pub mesh: &'a Mesh,
    pub bed: Option<usize>,
}

/// Is it a project of Mendy CAD (and not a 3MF of parts alone)?
pub fn is_project(bytes: &[u8]) -> bool {
    crate::import::zip::files(bytes, "mendy_print.json").is_some_and(|f| !f.is_empty())
}

fn xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn num(x: f64) -> String {
    let s = format!("{x:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

/// Where OrcaSlicer puts plate `k` of `n`, plates `size` large: in rows of
/// about the square root of their number, a fifth of a plate apart.
pub fn orca_plate_origin(k: usize, n: usize, size: (f64, f64)) -> (f64, f64) {
    let v = (n.max(1) as f64).sqrt();
    let cols = if v > v.round() { v.round() as usize + 1 } else { v.round() as usize }.max(1);
    let (col, row) = (k % cols, k / cols);
    (col as f64 * size.0 * (1.0 + super::BED_GAP), -(row as f64) * size.1 * (1.0 + super::BED_GAP))
}

/// The project as a 3MF. `pieces` are what the items are made of (kept
/// for Mendy CAD); `placed` the objects for other slicers. `bed` is the
/// printable area's size, `origin` its corner and `pitch` the distance from
/// one bed to the next as they lie here.
pub fn write(plate: &Plate, pieces: &[(Source, String, &Mesh)], placed_items: &[Placed], bed: (f64, f64), origin: [f64; 2], pitch: f64) -> Vec<u8> {
    let n = plate.bed_count();
    let mut model = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">Mendy CAD</metadata>\n <resources>\n");
    let mut config = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let mut on_bed: Vec<Vec<usize>> = vec![vec![]; n];
    let mut id = 0;
    for p in placed_items {
        let Some(k) = p.bed.filter(|k| *k < n) else { continue };
        id += 1;
        let (ox, oy) = orca_plate_origin(k, n, bed);
        // On its bed, from the bed's corner; then where the plate is.
        let shift = DVec3::new(ox + origin[0] - k as f64 * pitch, oy + origin[1], 0.0);
        model += &format!("  <object id=\"{id}\" name=\"{}\" type=\"model\">\n   <mesh>\n    <vertices>\n", xml(&p.item.name));
        for v in &p.mesh.points {
            let q = to_bed(placed(p.item, *v)) + shift;
            model += &format!("     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n", num(q.x), num(q.y), num(q.z));
        }
        model += "    </vertices>\n    <triangles>\n";
        for t in &p.mesh.triangles {
            model += &format!("     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n", t[0], t[1], t[2]);
        }
        model += "    </triangles>\n   </mesh>\n  </object>\n";
        config += &format!("  <object id=\"{id}\">\n    <metadata key=\"name\" value=\"{}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n    <part id=\"1\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"{}\"/>\n    </part>\n  </object>\n", xml(&p.item.name), p.item.filament + 1, xml(&p.item.name));
        on_bed[k].push(id);
    }
    model += " </resources>\n <build>\n";
    for k in 1..=id {
        model += &format!("  <item objectid=\"{k}\"/>\n");
    }
    model += " </build>\n</model>\n";
    for (k, ids) in on_bed.iter().enumerate() {
        config += &format!("  <plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n", k + 1);
        for i in ids {
            config += &format!("    <model_instance>\n      <metadata key=\"object_id\" value=\"{i}\"/>\n      <metadata key=\"instance_id\" value=\"0\"/>\n    </model_instance>\n");
        }
        config += "  </plate>\n";
    }
    config += "</config>\n";
    let mut heads = vec![];
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for (k, (source, name, mesh)) in pieces.iter().enumerate() {
        let file = format!("Metadata/mendy/piece_{}.bin", k + 1);
        files.push((file.clone(), encode(mesh)));
        heads.push(PieceHead { source: source.clone(), name: name.clone(), file });
    }
    let head = serde_json::to_vec_pretty(&Head { version: 1, plate: plate.clone(), pieces: heads }).unwrap_or_default();
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    let mut all: Vec<(&str, &[u8])> = vec![("[Content_Types].xml", types.as_bytes()), ("_rels/.rels", rels.as_bytes()), ("3D/3dmodel.model", model.as_bytes()), ("Metadata/model_settings.config", config.as_bytes()), (META, &head)];
    all.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    crate::export::zip(&all)
}

/// A project read back from its 3MF.
pub fn read(bytes: &[u8]) -> Result<Project, String> {
    let head = crate::import::zip::files(bytes, "mendy_print.json").and_then(|f| f.into_iter().next()).ok_or("It is not a 3D printing project of Mendy CAD.")?;
    let head: Head = serde_json::from_slice(&head.1).map_err(|e| format!("The project cannot be read: {e}"))?;
    let files = crate::import::zip::files(bytes, ".bin").ok_or("The project's parts cannot be read.")?;
    let mut pieces = vec![];
    for p in head.pieces {
        let data = files.iter().find(|f| f.0 == p.file).ok_or_else(|| format!("{} is missing from the project.", p.name))?;
        let mesh = decode(&data.1).ok_or_else(|| format!("{} cannot be read.", p.name))?;
        pieces.push((p.source, p.name, mesh));
    }
    Ok(Project { plate: head.plate, pieces })
}

const MAGIC: &[u8; 4] = b"MMS1";

/// A mesh as bytes: its points, triangles, colors of appearances, edges and
/// folds, little-endian.
pub fn encode(m: &Mesh) -> Vec<u8> {
    let mut b = Vec::with_capacity(16 + m.points.len() * 24 + m.triangles.len() * 16);
    b.extend(MAGIC);
    let count = |b: &mut Vec<u8>, n: usize| b.extend((n as u32).to_le_bytes());
    count(&mut b, m.points.len());
    for p in &m.points {
        for c in p.to_array() {
            b.extend(c.to_le_bytes());
        }
    }
    count(&mut b, m.triangles.len());
    for t in &m.triangles {
        for i in t {
            b.extend((*i as u32).to_le_bytes());
        }
    }
    count(&mut b, m.looks.len());
    for l in &m.looks {
        match l {
            Some(c) => b.extend([1, c[0], c[1], c[2]]),
            None => b.extend([0; 4]),
        }
    }
    count(&mut b, m.edges.len());
    for e in &m.edges {
        for i in e {
            b.extend((*i as u32).to_le_bytes());
        }
    }
    count(&mut b, m.folds.len());
    for f in &m.folds {
        for i in f {
            b.extend((*i as u32).to_le_bytes());
        }
    }
    b
}

/// A mesh from `encode`; None when the bytes are not one (or point past it).
pub fn decode(b: &[u8]) -> Option<Mesh> {
    if b.get(..4)? != MAGIC {
        return None;
    }
    let mut at = 4;
    let idx = |at: &mut usize| -> Option<usize> {
        let v = u32::from_le_bytes(b.get(*at..*at + 4)?.try_into().ok()?) as usize;
        *at += 4;
        Some(v)
    };
    let mut m = Mesh::default();
    let n = idx(&mut at)?;
    // Each point takes 24 bytes: a count past the end is not believed.
    if n > b.len() / 24 {
        return None;
    }
    let f64_at = |i: usize| -> Option<f64> { Some(f64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?)) };
    for k in 0..n {
        let i = at + k * 24;
        m.points.push(DVec3::new(f64_at(i)?, f64_at(i + 8)?, f64_at(i + 16)?));
    }
    at += n * 24;
    let points = m.points.len();
    let n = idx(&mut at)?;
    if n > b.len() / 12 {
        return None;
    }
    for _ in 0..n {
        let t = [idx(&mut at)?, idx(&mut at)?, idx(&mut at)?];
        if t.iter().any(|i| *i >= points) {
            return None;
        }
        m.triangles.push(t);
    }
    let n = idx(&mut at)?;
    if n > b.len() / 4 {
        return None;
    }
    for _ in 0..n {
        let l = b.get(at..at + 4)?;
        m.looks.push((l[0] == 1).then_some([l[1], l[2], l[3]]));
        at += 4;
    }
    let n = idx(&mut at)?;
    if n > b.len() / 8 {
        return None;
    }
    for _ in 0..n {
        let e = [idx(&mut at)?, idx(&mut at)?];
        if e.iter().any(|i| *i >= points) {
            return None;
        }
        m.edges.push(e);
    }
    let n = idx(&mut at)?;
    if n > b.len() / 16 {
        return None;
    }
    let tris = m.triangles.len();
    for _ in 0..n {
        let f = [idx(&mut at)?, idx(&mut at)?, idx(&mut at)?, idx(&mut at)?];
        if f[0] >= points || f[1] >= points || f[2] >= tris || f[3] >= tris {
            return None;
        }
        m.folds.push(f);
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::Pose;

    fn cube(size: f64) -> Mesh {
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z) * size;
        let points = vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)];
        let triangles = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [2, 3, 7], [2, 7, 6], [1, 2, 6], [1, 6, 5], [0, 4, 7], [0, 7, 3]];
        let mut looks = vec![None; 12];
        looks[2] = Some([255, 0, 0]);
        Mesh { points, triangles, looks, edges: vec![[0, 1], [1, 2]], folds: vec![[0, 2, 0, 1]] }
    }

    #[test]
    fn a_mesh_is_kept_as_it_was() {
        let m = cube(10.0);
        let back = decode(&encode(&m)).unwrap();
        assert_eq!((back.points, back.triangles, back.looks, back.edges, back.folds), (m.points.clone(), m.triangles.clone(), m.looks.clone(), m.edges.clone(), m.folds.clone()));
        // Cut short or pointing past its points: not read.
        let b = encode(&m);
        assert!(decode(&b[..b.len() - 3]).is_none());
        assert!(decode(b"MMS1\xff\xff\xff\xff").is_none());
        assert!(decode(b"nope").is_none());
    }

    #[test]
    fn a_project_of_two_beds_is_saved_and_read_back() {
        let (a, b) = (cube(10.0), cube(20.0));
        let item = |id: u32, name: &str, source: Source, x: f64| Item { id, name: name.into(), source, pose: Pose { t: DVec3::new(x, 0.0, -50.0), ..Default::default() }, scale: 1.0, filament: 0, looks: Default::default() };
        let pitch = super::super::bed_pitch(220.0);
        let plate = Plate { printer: "P".into(), filament: "F".into(), process: "Q".into(), items: vec![item(1, "Small", Source::Body(1), 50.0), item(2, "Big", Source::Body(2), pitch + 60.0)], beds: 2, active: 1, pitch, ..Default::default() };
        let placed_items = [Placed { item: &plate.items[0], mesh: &a, bed: Some(0) }, Placed { item: &plate.items[1], mesh: &b, bed: Some(1) }];
        let bytes = write(&plate, &[(Source::Body(1), "Small".into(), &a), (Source::Body(2), "Big".into(), &b)], &placed_items, (220.0, 220.0), [0.0, 0.0], pitch);
        assert!(is_project(&bytes));
        assert!(!is_project(&crate::export::three_mf(&[])));
        let back = read(&bytes).unwrap();
        assert_eq!(back.plate, plate);
        assert_eq!(back.pieces.len(), 2);
        assert_eq!((back.pieces[1].0.clone(), back.pieces[1].1.as_str()), (Source::Body(2), "Big"));
        assert_eq!(back.pieces[1].2.points, b.points);
        // Other slicers: two objects, one on each plate; the second where
        // OrcaSlicer's second plate is (beside the first), on its bed.
        let model = crate::import::zip::files(&bytes, "3dmodel.model").unwrap().remove(0).1;
        let model = String::from_utf8(model).unwrap();
        assert_eq!(model.matches("<object ").count(), 2);
        assert_eq!(orca_plate_origin(1, 2, (220.0, 220.0)), (264.0, 0.0));
        assert_eq!(orca_plate_origin(2, 3, (220.0, 220.0)), (0.0, -264.0));
        // Its first corner: 60 mm into the second bed, at 264 + 60.
        assert!(model.contains("<vertex x=\"324\" y=\"50\" z=\"0\"/>"), "{}", &model[..800]);
        let config = String::from_utf8(crate::import::zip::files(&bytes, "model_settings.config").unwrap().remove(0).1).unwrap();
        assert_eq!(config.matches("<plate>").count(), 2);
        assert!(config.contains("<metadata key=\"object_id\" value=\"2\"/>"));
    }
}
