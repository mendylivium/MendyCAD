//! Triangles: STL, OBJ and 3MF.

use crate::DVec3;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<DVec3>,
    pub triangles: Vec<[u32; 3]>,
}

const MOST: usize = 5_000_000;

impl Mesh {
    /// One point for each place, and no triangles without a surface.
    fn welded(self) -> Result<Mesh, String> {
        let (lo, hi) = self.points.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        if self.triangles.is_empty() || !lo.is_finite() || !hi.is_finite() {
            return Err("There are no triangles in this file.".into());
        }
        let cell = ((hi - lo).length() * 1e-7).max(1e-9);
        let mut known: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        let (mut points, mut new) = (vec![], Vec::with_capacity(self.points.len()));
        for p in &self.points {
            let c = ((*p - lo) / cell).round();
            let k = [c.x as i64, c.y as i64, c.z as i64];
            let mut found = None;
            // Also what a rounding error put into the next cell.
            'search: for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        if let Some(i) = known.get(&[k[0] + x, k[1] + y, k[2] + z]).and_then(|v| v.iter().find(|i| p.distance(points[**i as usize]) <= cell)) {
                            found = Some(*i);
                            break 'search;
                        }
                    }
                }
            }
            new.push(found.unwrap_or_else(|| {
                points.push(*p);
                known.entry(k).or_default().push(points.len() as u32 - 1);
                points.len() as u32 - 1
            }));
        }
        let mut seen = std::collections::HashSet::new();
        let mut triangles: Vec<[u32; 3]> = vec![];
        for t in self.triangles {
            let t = t.map(|i| new[i as usize]);
            let [a, b, c] = t.map(|i| points[i as usize]);
            let mut key = t;
            key.sort_unstable();
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] && (b - a).cross(c - a).length() > 1e-14 * (hi - lo).length_squared() && seen.insert(key) {
                triangles.push(t);
            }
        }
        if triangles.is_empty() { Err("There are no triangles in this file.".into()) } else { Ok(Mesh { points, triangles }) }
    }
}

pub fn read(ext: &str, bytes: &[u8]) -> Result<Mesh, String> {
    match ext {
        "stl" => stl(bytes),
        "obj" => obj(bytes),
        "3mf" => three_mf(bytes),
        _ => Err("This is not a mesh file.".into()),
    }?
    .welded()
}

fn stl(b: &[u8]) -> Result<Mesh, String> {
    let mut m = Mesh::default();
    let mut add = |t: [DVec3; 3]| {
        let n = m.points.len() as u32;
        m.points.extend(t);
        m.triangles.push([n, n + 1, n + 2]);
    };
    let count = b.get(80..84).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize);
    // Binary ones may begin with "solid", too; their size tells.
    if let Some(n) = count.filter(|n| n.checked_mul(50).is_some_and(|x| x + 84 == b.len() || (x + 84 < b.len() && !b.starts_with(b"solid")))) {
        if n > MOST {
            return Err("This mesh has too many triangles.".into());
        }
        for t in b[84..].chunks_exact(50).take(n) {
            let f = |i: usize| f32::from_le_bytes(t[i..i + 4].try_into().unwrap()) as f64;
            add([12, 24, 36].map(|i| DVec3::new(f(i), f(i + 4), f(i + 8))));
        }
        return Ok(m);
    }
    let text = String::from_utf8_lossy(b);
    let mut corner = vec![];
    for l in text.lines() {
        let mut w = l.split_whitespace();
        match w.next().map(str::to_lowercase).as_deref() {
            Some("vertex") => {
                let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                if let [x, y, z] = v[..] {
                    corner.push(DVec3::new(x, y, z));
                }
            }
            Some("endloop") => {
                if let [a, b, c] = corner[..] {
                    add([a, b, c]);
                }
                corner.clear();
            }
            _ => {}
        }
    }
    Ok(m)
}

fn obj(b: &[u8]) -> Result<Mesh, String> {
    let mut m = Mesh::default();
    for l in String::from_utf8_lossy(b).lines() {
        let mut w = l.split_whitespace();
        match w.next() {
            Some("v") => {
                let v: Vec<f64> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                let [x, y, z] = v[..] else { return Err("A point of this file cannot be read.".into()) };
                m.points.push(DVec3::new(x, y, z));
            }
            Some("f") => {
                let n = m.points.len() as i64;
                let index = |x: &str| -> Option<u32> {
                    let i: i64 = x.split('/').next()?.parse().ok()?;
                    let i = if i < 0 { n + i } else { i - 1 };
                    (0..n).contains(&i).then_some(i as u32)
                };
                let f: Option<Vec<u32>> = w.map(index).collect();
                let f = f.ok_or("A face of this file cannot be read.")?;
                for i in 2..f.len() {
                    m.triangles.push([f[0], f[i - 1], f[i]]);
                }
                if m.triangles.len() > MOST {
                    return Err("This mesh has too many triangles.".into());
                }
            }
            _ => {}
        }
    }
    Ok(m)
}

/// Elements of an XML file: names, attributes, and whether they end one.
fn tags(text: &str) -> impl Iterator<Item = (&str, &str, bool)> {
    text.split('<').skip(1).filter_map(|t| {
        let t = t.split('>').next()?;
        let close = t.starts_with('/');
        let t = t.trim_start_matches('/');
        let (name, rest) = t.split_once(|c: char| c.is_whitespace() || c == '/').unwrap_or((t, ""));
        Some((name.rsplit(':').next()?, rest, close))
    })
}

fn attr<'a>(rest: &'a str, name: &str) -> Option<&'a str> {
    let mut at = 0;
    while let Some(i) = rest[at..].find(name) {
        let from = at + i;
        at = from + name.len();
        let clean = from == 0 || rest[..from].ends_with(|c: char| c.is_whitespace());
        let after = rest[at..].trim_start();
        if let (true, Some(v)) = (clean, after.strip_prefix('=')) {
            let v = v.trim_start();
            let q = v.chars().next().filter(|q| ['"', '\''].contains(q))?;
            return v[1..].split(q).next();
        }
    }
    None
}

type Matrix = [f64; 12];

fn matrix(s: Option<&str>) -> Matrix {
    let v: Vec<f64> = s.unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
    v.try_into().unwrap_or([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.])
}

fn moved(m: &Matrix, p: DVec3) -> DVec3 {
    DVec3::new(p.x * m[0] + p.y * m[3] + p.z * m[6] + m[9], p.x * m[1] + p.y * m[4] + p.z * m[7] + m[10], p.x * m[2] + p.y * m[5] + p.z * m[8] + m[11])
}

#[derive(Default)]
struct Object {
    mesh: Mesh,
    parts: Vec<(String, Matrix)>,
}

fn three_mf(b: &[u8]) -> Result<Mesh, String> {
    let files = super::zip::files(b, ".model").filter(|f| !f.is_empty()).ok_or("This is not a 3MF file.")?;
    let mut objects: HashMap<String, Object> = HashMap::new();
    let mut build = vec![];
    let mut k = 1.0;
    for (_, f) in &files {
        let text = String::from_utf8_lossy(f);
        let mut cur: Option<String> = None;
        for (name, rest, close) in tags(&text) {
            match (name, close) {
                ("model", false) => {
                    k = match attr(rest, "unit") {
                        Some("micron") => 0.001,
                        Some("centimeter") => 10.0,
                        Some("inch") => 25.4,
                        Some("foot") => 304.8,
                        Some("meter") => 1000.0,
                        _ => 1.0,
                    }
                }
                ("object", false) => {
                    cur = attr(rest, "id").map(String::from);
                    if let Some(c) = &cur {
                        objects.entry(c.clone()).or_default();
                    }
                }
                ("object", true) => cur = None,
                ("item", false) => build.push((attr(rest, "objectid").unwrap_or_default().to_string(), matrix(attr(rest, "transform")))),
                ("vertex" | "triangle" | "component", false) => {
                    let Some(o) = cur.as_ref().and_then(|c| objects.get_mut(c)) else { continue };
                    let num = |n: &str| attr(rest, n).and_then(|v| v.parse::<f64>().ok());
                    if name == "vertex" {
                        let (Some(x), Some(y), Some(z)) = (num("x"), num("y"), num("z")) else { return Err("A point of this file cannot be read.".into()) };
                        o.mesh.points.push(DVec3::new(x, y, z));
                    } else if name == "triangle" {
                        if let (Some(x), Some(y), Some(z)) = (num("v1"), num("v2"), num("v3")) {
                            o.mesh.triangles.push([x as u32, y as u32, z as u32]);
                        }
                    } else {
                        o.parts.push((attr(rest, "objectid").unwrap_or_default().to_string(), matrix(attr(rest, "transform"))));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Mesh::default();
    if build.is_empty() {
        build = objects.keys().map(|k| (k.clone(), matrix(None))).collect();
    }
    fn place(all: &HashMap<String, Object>, id: &str, by: &[Matrix], out: &mut Mesh) -> Result<(), String> {
        let Some(o) = all.get(id).filter(|_| by.len() < 12) else { return Ok(()) };
        if out.triangles.len() + o.mesh.triangles.len() > MOST {
            return Err("This mesh has too many triangles.".into());
        }
        let n = out.points.len() as u32;
        if o.mesh.triangles.iter().flatten().any(|i| *i as usize >= o.mesh.points.len()) {
            return Err("A triangle of this file has no points.".into());
        }
        out.points.extend(o.mesh.points.iter().map(|p| by.iter().rev().fold(*p, |p, m| moved(m, p))));
        out.triangles.extend(o.mesh.triangles.iter().map(|t| t.map(|i| i + n)));
        for (id, m) in &o.parts {
            let mut by = by.to_vec();
            by.push(*m);
            place(all, id, &by, out)?;
        }
        Ok(())
    }
    for (id, m) in &build {
        place(&objects, id, &[*m], &mut out)?;
    }
    out.points.iter_mut().for_each(|p| *p *= k);
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const CUBE: [[usize; 3]; 12] = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];

    fn corner(i: usize) -> [f32; 3] {
        [if matches!(i % 4, 1 | 2) { 10.0 } else { 0.0 }, if i % 4 > 1 { 10.0 } else { 0.0 }, if i > 3 { 10.0 } else { 0.0 }]
    }

    pub fn binary_stl() -> Vec<u8> {
        let mut b = b"solid not really".to_vec();
        b.resize(80, 0);
        b.extend(12u32.to_le_bytes());
        for t in CUBE {
            b.extend([0; 12]);
            for i in t {
                for v in corner(i) {
                    b.extend(v.to_le_bytes());
                }
            }
            b.extend([0, 0]);
        }
        b
    }

    fn volume(m: &Mesh) -> f64 {
        m.triangles.iter().map(|t| t.map(|i| m.points[i as usize])).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    #[track_caller]
    fn cube(ext: &str, b: &[u8], size: f64) {
        let m = read(ext, b).unwrap();
        assert_eq!((m.points.len(), m.triangles.len()), (8, 12), "{ext}");
        assert!((volume(&m) - size * size * size).abs() < 1e-6 * size * size * size, "{}", volume(&m));
    }

    pub fn zipped(name: &str, data: &[u8], packed: bool) -> Vec<u8> {
        let body = if packed { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
        let head = |sig: &[u8], central: bool| {
            let mut h = sig.to_vec();
            if central {
                h.extend([20, 0]);
            }
            h.extend([20, 0, 0, 0, if packed { 8 } else { 0 }, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            h.extend((body.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend([0, 0]);
            if central {
                h.extend([0; 10]);
                h.extend(0u32.to_le_bytes());
            }
            h.extend(name.as_bytes());
            h
        };
        let mut z = head(b"PK\x03\x04", false);
        z.extend(&body);
        let at = z.len() as u32;
        let c = head(b"PK\x01\x02", true);
        z.extend(&c);
        z.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        z.extend((c.len() as u32).to_le_bytes());
        z.extend(at.to_le_bytes());
        z.extend([0, 0]);
        z
    }

    #[test]
    fn formats() {
        cube("stl", &binary_stl(), 10.0);
        let mut text = "solid x\n".to_string();
        for t in CUBE {
            text += "facet normal 0 0 0\n outer loop\n";
            for i in t {
                text += &format!("  vertex {}\n", corner(i).map(|v| format!("{v:e}")).join(" "));
            }
            text += " endloop\nendfacet\n";
        }
        cube("stl", text.as_bytes(), 10.0);
        let mut o = String::from("# cube\n");
        (0..8).for_each(|i| o += &format!("v {}\n", corner(i).map(|v| v.to_string()).join(" ")));
        o += "vn 0 0 1\nf 1//1 4//1 3//1 2//1\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf -6 -5 -1 -2\nf 4 1 5 8\n";
        cube("obj", o.as_bytes(), 10.0);
        let mut x = String::from("<?xml version=\"1.0\"?><model unit=\"inch\" xmlns=\"x\"><resources><object id=\"1\" type=\"model\"><mesh><vertices>");
        (0..8).for_each(|i| {
            let [a, b, c] = corner(i);
            x += &format!("<vertex x=\"{a}\" y=\"{b}\" z=\"{c}\" />")
        });
        x += "</vertices><triangles>";
        CUBE.iter().for_each(|t| x += &format!("<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2]));
        x += "</triangles></mesh></object><object id=\"2\"><components><component objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 5 0 0\"/></components></object></resources><build><item objectid=\"2\" transform=\"0 1 0 -1 0 0 0 0 1 0 0 0\"/></build></model>";
        for packed in [true, false] {
            let z = zipped("3D/3dmodel.model", x.as_bytes(), packed);
            cube("3mf", &z, 254.0);
            // Moved first, then turned.
            let m = read("3mf", &z).unwrap();
            let hi = m.points.iter().fold(DVec3::NEG_INFINITY, |a, p| a.max(*p));
            assert!(hi.distance(DVec3::new(0.0, 15.0, 10.0) * 25.4) < 1e-6, "{hi}");
            for cut in (0..z.len()).step_by(7) {
                let _ = read("3mf", &z[..cut]);
            }
        }
    }

    #[test]
    fn damaged() {
        for (e, b) in [("stl", &b""[..]), ("stl", b"solid x\nendsolid"), ("obj", b"v 1 2\nf 1 2 3"), ("obj", b"v 1 2 3\nf 1 2 9"), ("3mf", b"PK"), ("3mf", b"nothing")] {
            assert!(read(e, b).is_err(), "{e}");
        }
        let mut b = binary_stl();
        b.truncate(300);
        assert!(read("stl", &b).is_err());
    }
}
