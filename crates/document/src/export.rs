//! Writing meshes: Wavefront OBJ and 3MF (for 3D printing), one object per
//! body. Corners shared by triangles are written once, so that the mesh is
//! closed, as slicers want it.

use glam::DVec3;
use std::collections::HashMap;

/// A body as triangles: its name, points and corners.
#[derive(Clone, Debug, Default)]
pub struct MeshBody {
    pub name: String,
    pub points: Vec<DVec3>,
    pub triangles: Vec<[usize; 3]>,
}

impl MeshBody {
    /// Points that are the same (to a micrometre) made one, and triangles
    /// that lose an edge by it left out.
    pub fn welded(name: &str, points: &[DVec3], triangles: &[[usize; 3]]) -> MeshBody {
        Self::welded_kept(name, points, triangles).0
    }

    /// The same, with which of `triangles` each one kept is.
    pub fn welded_kept(name: &str, points: &[DVec3], triangles: &[[usize; 3]]) -> (MeshBody, Vec<usize>) {
        let mut kept = Vec::with_capacity(triangles.len());
        let mut index: HashMap<[i64; 3], usize> = HashMap::new();
        let mut out = MeshBody { name: name.to_string(), ..Default::default() };
        let mut map = Vec::with_capacity(points.len());
        for p in points {
            let key = [(p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64];
            let i = *index.entry(key).or_insert_with(|| {
                out.points.push(*p);
                out.points.len() - 1
            });
            map.push(i);
        }
        for (k, t) in triangles.iter().enumerate() {
            let t = t.map(|i| map[i]);
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                out.triangles.push(t);
                kept.push(k);
            }
        }
        (out, kept)
    }
}

fn num(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

/// Wavefront OBJ, in millimetres.
pub fn obj(bodies: &[MeshBody]) -> String {
    let mut s = String::from("# Mendy CAD\n# units: millimetres\n");
    let mut base = 1;
    for b in bodies {
        s += &format!("o {}\n", b.name.replace(char::is_whitespace, "_"));
        for p in &b.points {
            s += &format!("v {} {} {}\n", num(p.x), num(p.y), num(p.z));
        }
        for t in &b.triangles {
            s += &format!("f {} {} {}\n", t[0] + base, t[1] + base, t[2] + base);
        }
        base += b.points.len();
    }
    s
}

fn xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A 3MF package: the bodies as objects of one build, in millimetres.
pub fn three_mf(bodies: &[MeshBody]) -> Vec<u8> {
    three_mf_painted(bodies, &[])
}

/// How a 3MF from OrcaSlicer or Bambu Studio says which filament prints a
/// triangle (`paint_color`): 1 is "4", 2 "8", 3 "0C", 4 "1C" and so on; 0
/// (the object's own filament) is no attribute. A whole triangle is a leaf of
/// their triangle selector: two bits of no split, then the state in two bits,
/// or 0b11 and four bits of the state less 3; in hex digits, last first.
pub fn paint_code(filament: u8) -> String {
    match filament {
        0 => String::new(),
        1 | 2 => (4 * filament).to_string(),
        n => format!("{:X}C", (n - 3).min(15)),
    }
}

/// A 3MF package whose triangles may be painted: `paint[b][t]` is the
/// filament (1 the first, 0 the object's own) of triangle `t` of body `b`.
pub fn three_mf_painted(bodies: &[MeshBody], paint: &[Vec<u8>]) -> Vec<u8> {
    let mut model = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">Mendy CAD</metadata>\n <resources>\n");
    for (i, b) in bodies.iter().enumerate() {
        model += &format!("  <object id=\"{}\" name=\"{}\" type=\"model\">\n   <mesh>\n    <vertices>\n", i + 1, xml(&b.name));
        for p in &b.points {
            model += &format!("     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n", num(p.x), num(p.y), num(p.z));
        }
        model += "    </vertices>\n    <triangles>\n";
        let states = paint.get(i);
        for (k, t) in b.triangles.iter().enumerate() {
            let code = paint_code(states.and_then(|s| s.get(k)).copied().unwrap_or(0));
            let attr = if code.is_empty() { String::new() } else { format!(" paint_color=\"{code}\"") };
            model += &format!("     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"{attr}/>\n", t[0], t[1], t[2]);
        }
        model += "    </triangles>\n   </mesh>\n  </object>\n";
    }
    model += " </resources>\n <build>\n";
    for i in 0..bodies.len() {
        model += &format!("  <item objectid=\"{}\"/>\n", i + 1);
    }
    model += " </build>\n</model>\n";
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    zip(&[("[Content_Types].xml", types.as_bytes()), ("_rels/.rels", rels.as_bytes()), ("3D/3dmodel.model", model.as_bytes())])
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, b| table[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8))
}

/// A zip archive of the files, deflated.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (name, data) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crc32(data);
        let at = out.len() as u32;
        let head = |sig: &[u8], central: bool| {
            let mut h = sig.to_vec();
            if central {
                h.extend([20, 0]);
            }
            // Version, flags, deflate, time and date (1 Jan 2020).
            h.extend([20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0x50]);
            h.extend(crc.to_le_bytes());
            h.extend((packed.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend([0, 0]);
            if central {
                h.extend([0; 10]);
                h.extend(at.to_le_bytes());
            }
            h.extend(name.as_bytes());
            h
        };
        out.extend(head(b"PK\x03\x04", false));
        out.extend(&packed);
        central.extend(head(b"PK\x01\x02", true));
    }
    let at = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> MeshBody {
        // Each face with its own corners, as a CAD mesh has them.
        let mut pts = vec![];
        let mut tris = vec![];
        let c = |i: usize| DVec3::new((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64) * 10.0;
        for f in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
            let b = pts.len();
            pts.extend(f.map(c));
            tris.extend([[b, b + 1, b + 2], [b, b + 2, b + 3]]);
        }
        MeshBody::welded("Cube body", &pts, &tris)
    }

    #[test]
    fn obj_and_3mf_read_back() {
        let m = cube();
        assert_eq!((m.points.len(), m.triangles.len()), (8, 12));
        for (ext, bytes) in [("obj", obj(&[m.clone()]).into_bytes()), ("3mf", three_mf(&[m.clone()]))] {
            let back = crate::import::mesh::read(ext, &bytes).unwrap();
            assert_eq!((back.points.len(), back.triangles.len()), (8, 12), "{ext}");
        }
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        // Every edge is shared by two triangles: closed.
        let mut edges: HashMap<(usize, usize), i32> = HashMap::new();
        for t in &m.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        assert!(edges.values().all(|n| *n == 2));
    }
}
