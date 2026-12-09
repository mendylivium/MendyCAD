//! Files of other programs.

pub mod dxf;
pub mod mesh;
pub(crate) mod zip;

use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Bytes kept in a document, packed, as text. Copies share it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Blob(Arc<str>);

impl PartialEq for Blob {
    fn eq(&self, o: &Blob) -> bool {
        Arc::ptr_eq(&self.0, &o.0) || self.0 == o.0
    }
}

impl From<String> for Blob {
    fn from(s: String) -> Blob {
        Blob(s.into())
    }
}

impl From<Blob> for String {
    fn from(b: Blob) -> String {
        b.0.to_string()
    }
}

const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

impl Blob {
    pub fn pack(bytes: &[u8]) -> Blob {
        let z = miniz_oxide::deflate::compress_to_vec_zlib(bytes, 6);
        let mut s = String::with_capacity(z.len() / 3 * 4 + 4);
        for c in z.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..=c.len() {
                s.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        Blob(s.into())
    }

    pub fn unpack(&self) -> Result<Vec<u8>, String> {
        let mut z = Vec::with_capacity(self.0.len() / 4 * 3);
        let (mut n, mut bits) = (0u32, 0);
        for c in self.0.bytes() {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err("The imported data is damaged.".into()),
            };
            n = n << 6 | v as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                z.push((n >> bits) as u8);
            }
        }
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&z, 2 << 30).map_err(|_| "The imported data is damaged.".into())
    }
}

/// A PNG file with four bytes per pixel.
pub fn png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for row in rgba.chunks_exact(w * 4) {
        raw.push(1);
        raw.extend((0..row.len()).map(|i| row[i].wrapping_sub(if i < 4 { 0 } else { row[i - 4] })));
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let mut head = vec![];
    head.extend((w as u32).to_be_bytes());
    head.extend((h as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    let crc = |d: &[u8]| !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
    for (kind, data) in [(b"IHDR", head), (b"IDAT", miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)), (b"IEND", vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let c = crc(&out[from..]);
        out.extend(c.to_be_bytes());
    }
    out
}

/// Files that can be opened, by the end of their name.
pub const SOLIDS: [&str; 4] = ["step", "stp", "brep", "brp"];
pub const MESHES: [&str; 3] = ["stl", "obj", "3mf"];
pub const DRAWINGS: [&str; 2] = ["dxf", "dwg"];

/// Formats that only their own programs can read, and what those can save.
pub const CLOSED: &[(&str, &str, &str)] = &[
    ("sldprt", "SolidWorks", "File > Save As > STEP AP214 (*.step)"),
    ("sldasm", "SolidWorks", "File > Save As > STEP AP214 (*.step)"),
    ("slddrw", "SolidWorks", "File > Save As > DXF (*.dxf)"),
    ("ipt", "Autodesk Inventor", "File > Export > CAD Format > STEP"),
    ("iam", "Autodesk Inventor", "File > Export > CAD Format > STEP"),
    ("f3d", "Autodesk Fusion", "File > Export > STEP"),
    ("f3z", "Autodesk Fusion", "File > Export > STEP"),
    ("catpart", "CATIA", "File > Save As > STEP"),
    ("catproduct", "CATIA", "File > Save As > STEP"),
    ("par", "Solid Edge", "File > Save As > STEP"),
    ("prt", "NX or Creo", "File > Export > STEP"),
    ("x_t", "a program with Parasolid", "File > Save As > STEP"),
    ("x_b", "a program with Parasolid", "File > Save As > STEP"),
    ("sat", "a program with ACIS", "File > Export > STEP"),
    ("iges", "the program it is from", "File > Save As > STEP"),
    ("igs", "the program it is from", "File > Save As > STEP"),
    ("skp", "SketchUp", "File > Export > 3D Model > STL"),
    ("3dm", "Rhino", "File > Export Selected > STEP"),
    ("fcstd", "FreeCAD", "File > Export > STEP"),
];

/// The end of a file's name, in small letters.
pub fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|e| e.1.to_lowercase()).unwrap_or_default()
}

/// Is it a file of another program, that we know of?
pub fn foreign(name: &str) -> bool {
    let e = ext(name);
    let e = e.as_str();
    SOLIDS.contains(&e) || MESHES.contains(&e) || DRAWINGS.contains(&e) || CLOSED.iter().any(|c| c.0 == e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blobs() {
        for n in [0usize, 1, 2, 3, 4, 1000] {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 % 251) as u8).collect();
            assert_eq!(Blob::pack(&b).unpack().unwrap(), b);
        }
        let b = Blob::pack(b"hello");
        let again: Blob = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert!(again == b);
        assert!(Blob::from("!!".to_string()).unpack().is_err() && Blob::from("AAAA".to_string()).unpack().is_err());
        assert!(foreign("A.STEP") && foreign("b.SldPrt") && !foreign("c.mendy") && !foreign("step"));
    }
}
