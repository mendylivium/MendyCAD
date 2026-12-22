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
    let items: Vec<usize> = (1..=bodies.len()).collect();
    three_mf_package(&three_mf_meshes(bodies), &items)
}

/// A 3MF package for a slicer: the bodies as the parts of one object, so
/// that they stay where they are to each other.
pub fn three_mf_whole(name: &str, bodies: &[MeshBody]) -> Vec<u8> {
    if bodies.len() < 2 {
        return three_mf(bodies);
    }
    let whole = bodies.len() + 1;
    let mut objects = three_mf_meshes(bodies);
    objects += &format!("  <object id=\"{whole}\" name=\"{}\" type=\"model\">\n   <components>\n", xml(name));
    for i in 1..whole {
        objects += &format!("    <component objectid=\"{i}\"/>\n");
    }
    objects += "   </components>\n  </object>\n";
    three_mf_package(&objects, &[whole])
}

/// Each body as an object of a 3MF, numbered from 1.
fn three_mf_meshes(bodies: &[MeshBody]) -> String {
    let mut out = String::new();
    for (i, b) in bodies.iter().enumerate() {
        out += &format!("  <object id=\"{}\" name=\"{}\" type=\"model\">\n   <mesh>\n    <vertices>\n", i + 1, xml(&b.name));
        for p in &b.points {
            out += &format!("     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n", num(p.x), num(p.y), num(p.z));
        }
        out += "    </vertices>\n    <triangles>\n";
        for t in &b.triangles {
            out += &format!("     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n", t[0], t[1], t[2]);
        }
        out += "    </triangles>\n   </mesh>\n  </object>\n";
    }
    out
}

/// The package around the objects; `items` are those that are printed.
fn three_mf_package(objects: &str, items: &[usize]) -> Vec<u8> {
    let mut model = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">Mendy CAD</metadata>\n <resources>\n{objects} </resources>\n <build>\n");
    for i in items {
        model += &format!("  <item objectid=\"{i}\"/>\n");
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

/// A body for IFC: its triangles, color (sRGB, 0..1) and material name.
#[derive(Clone, Debug)]
pub struct IfcBody {
    pub mesh: MeshBody,
    pub color: [f32; 3],
    pub transparency: f32,
    pub material: String,
}

/// An IFC GlobalId: 128 bits in 22 characters of IFC's own base 64.
pub fn ifc_guid(seed: &str) -> String {
    const ABC: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    // FNV-1a twice, with different starts: enough to tell elements apart.
    let fnv = |start: u64| seed.bytes().fold(start, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    let n = ((fnv(0xcbf2_9ce4_8422_2325) as u128) << 64) | fnv(0x8422_2325_cbf2_9ce4) as u128;
    let mut out = String::with_capacity(22);
    out.push(ABC[(n >> 126) as usize] as char);
    for k in (0..21).rev() {
        out.push(ABC[((n >> (k * 6)) & 63) as usize] as char);
    }
    out
}

/// Text as IFC (ISO 10303-21) writes it: quotes doubled, and what is not
/// plain ASCII as UTF-16 in \X2\ … \X0\.
fn ifc_text(t: &str) -> String {
    let mut s = String::from("'");
    let mut wide: Vec<u16> = vec![];
    let flush = |s: &mut String, wide: &mut Vec<u16>| {
        if !wide.is_empty() {
            *s += "\\X2\\";
            wide.iter().for_each(|u| *s += &format!("{u:04X}"));
            *s += "\\X0\\";
            wide.clear();
        }
    };
    for c in t.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut s, &mut wide);
            match c {
                '\'' => s += "''",
                '\\' => s += "\\\\",
                c => s.push(c),
            }
        } else if !c.is_control() {
            let mut b = [0u16; 2];
            wide.extend_from_slice(c.encode_utf16(&mut b));
        }
    }
    flush(&mut s, &mut wide);
    s + "'"
}

/// A real as IFC wants it: always with a point.
fn ifc_real(x: f64) -> String {
    let s = num(x);
    if s.contains('.') { s } else { s + "." }
}

/// An IFC4 file (Reference View) for BIM programs such as Revit, ArchiCAD
/// or BlenderBIM: each body a building element proxy (a Generic Model in
/// Revit) of triangles, in millimetres, with its color and material, on
/// one storey, Z up. `secs` is when it is written, since 1970.
pub fn ifc(project: &str, bodies: &[IfcBody], secs: u64, version: &str) -> String {
    let stamp = &ifc_stamp(secs);
    let mut lines: Vec<String> = vec![];
    let mut add = |e: String| {
        lines.push(e);
        format!("#{}", lines.len())
    };
    let guid = |what: &str| ifc_text(&ifc_guid(&format!("{project}/{stamp}/{what}")));
    let person = add("IFCPERSON($,'Unknown',$,$,$,$,$,$)".into());
    let org = add("IFCORGANIZATION($,'Mendy CAD',$,$,$)".into());
    let po = add(format!("IFCPERSONANDORGANIZATION({person},{org},$)"));
    let app = add(format!("IFCAPPLICATION({org},{},'Mendy CAD','MendyCAD')", ifc_text(version)));
    let owner = add(format!("IFCOWNERHISTORY({po},{app},$,.ADDED.,$,$,$,{secs})"));
    let units: Vec<String> = ["IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)", "IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)", "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)", "IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)"].iter().map(|u| add(u.to_string())).collect();
    let units = add(format!("IFCUNITASSIGNMENT(({}))", units.join(",")));
    let origin = add("IFCCARTESIANPOINT((0.,0.,0.))".into());
    let axes = add(format!("IFCAXIS2PLACEMENT3D({origin},$,$)"));
    let north = add("IFCDIRECTION((0.,1.))".into());
    let model = add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,{axes},{north})"));
    let body_ctx = add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,{model},$,.MODEL_VIEW.,$)"));
    let name = ifc_text(project);
    let proj = add(format!("IFCPROJECT({},{owner},{name},$,$,$,$,({model}),{units})", guid("project")));
    let site_at = add(format!("IFCLOCALPLACEMENT($,{axes})"));
    let site = add(format!("IFCSITE({},{owner},'Site',$,$,{site_at},$,$,.ELEMENT.,$,$,$,$,$)", guid("site")));
    let building_at = add(format!("IFCLOCALPLACEMENT({site_at},{axes})"));
    let building = add(format!("IFCBUILDING({},{owner},{name},$,$,{building_at},$,$,.ELEMENT.,$,$,$)", guid("building")));
    let storey_at = add(format!("IFCLOCALPLACEMENT({building_at},{axes})"));
    let storey = add(format!("IFCBUILDINGSTOREY({},{owner},'Level 1',$,$,{storey_at},$,$,.ELEMENT.,0.)", guid("storey")));
    for (i, (a, b)) in [(&proj, &site), (&site, &building), (&building, &storey)].into_iter().enumerate() {
        add(format!("IFCRELAGGREGATES({},{owner},$,$,{a},({b}))", guid(&format!("aggregate{i}"))));
    }
    let mut elements = vec![];
    let mut materials: Vec<(String, String, Vec<String>)> = vec![];
    for (i, b) in bodies.iter().enumerate() {
        if b.mesh.triangles.is_empty() {
            continue;
        }
        // Y is up here, as in SolidWorks; Z is up in IFC and Revit. A turn
        // about X keeps the model upright, its front looking south.
        let pts: Vec<String> = b.mesh.points.iter().map(|p| format!("({},{},{})", ifc_real(p.x), ifc_real(-p.z), ifc_real(p.y))).collect();
        let list = add(format!("IFCCARTESIANPOINTLIST3D(({}))", pts.join(",")));
        let tris: Vec<String> = b.mesh.triangles.iter().map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1)).collect();
        let set = add(format!("IFCTRIANGULATEDFACESET({list},$,.T.,({}),$)", tris.join(",")));
        let [r, g, bl] = b.color.map(|c| ifc_real(c.clamp(0.0, 1.0) as f64));
        let colour = add(format!("IFCCOLOURRGB($,{r},{g},{bl})"));
        let shading = add(format!("IFCSURFACESTYLESHADING({colour},{})", ifc_real(b.transparency.clamp(0.0, 1.0) as f64)));
        let style = add(format!("IFCSURFACESTYLE({},.BOTH.,({shading}))", ifc_text(&b.material)));
        add(format!("IFCSTYLEDITEM({set},({style}),$)"));
        let rep = add(format!("IFCSHAPEREPRESENTATION({body_ctx},'Body','Tessellation',({set}))"));
        let shape = add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({rep}))"));
        let at = add(format!("IFCLOCALPLACEMENT({storey_at},{axes})"));
        let element = add(format!("IFCBUILDINGELEMENTPROXY({},{owner},{},$,$,{at},{shape},$,.NOTDEFINED.)", guid(&format!("body{i}/{}", b.mesh.name)), ifc_text(&b.mesh.name)));
        match materials.iter_mut().find(|m| m.0 == b.material) {
            Some(m) => m.2.push(element.clone()),
            None => materials.push((b.material.clone(), String::new(), vec![element.clone()])),
        }
        elements.push(element);
    }
    if !elements.is_empty() {
        add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE({},{owner},$,$,({}),{storey})", guid("contained"), elements.join(",")));
    }
    for (k, m) in materials.iter_mut().enumerate() {
        m.1 = add(format!("IFCMATERIAL({},$,$)", ifc_text(&m.0)));
        add(format!("IFCRELASSOCIATESMATERIAL({},{owner},$,$,({}),{})", guid(&format!("material{k}")), m.2.join(","), m.1));
    }
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1');\n");
    s += &format!("FILE_NAME({},'{stamp}',(''),(''),'Mendy CAD {version}','Mendy CAD','');\n", ifc_text(&format!("{project}.ifc")));
    s += "FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
    for (i, l) in lines.iter().enumerate() {
        s += &format!("#{}={l};\n", i + 1);
    }
    s + "ENDSEC;\nEND-ISO-10303-21;\n"
}

/// The time as IFC writes it, from seconds since 1970 (UTC).
pub fn ifc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Howard Hinnant's days to civil date.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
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
        // Two as the parts of one object: only that is printed, and both are in it.
        let mut far = m.clone();
        far.points.iter_mut().for_each(|p| p.x += 50.0);
        let two = three_mf_whole("Pair", &[m.clone(), far]);
        let model = &crate::import::zip::files(&two, ".model").unwrap()[0].1;
        assert_eq!(String::from_utf8_lossy(model).matches("<item ").count(), 1);
        let back = crate::import::mesh::read("3mf", &two).unwrap();
        assert_eq!((back.points.len(), back.triangles.len()), (16, 24));
        assert!(back.points.iter().any(|p| p.x > 50.0));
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

    #[test]
    fn ifc_is_whole() {
        let body = IfcBody { mesh: cube(), color: [0.8, 0.2, 0.1], transparency: 0.0, material: "Steel".into() };
        let text = ifc("Bracket – A's", &[body.clone(), IfcBody { material: "Steel".into(), ..body }], 1_797_033_600, "0.9.6");
        assert!(text.starts_with("ISO-10303-21;") && text.trim_end().ends_with("END-ISO-10303-21;"));
        assert!(text.contains("FILE_SCHEMA(('IFC4'))"));
        assert!(text.contains("'2026-12-12T00:00:00'"));
        assert!(text.contains("'Bracket \\X2\\2013\\X0\\ A''s'"));
        assert_eq!(text.matches("IFCBUILDINGELEMENTPROXY(").count(), 2);
        assert_eq!(text.matches("IFCTRIANGULATEDFACESET(").count(), 2);
        assert_eq!(text.matches("IFCMATERIAL(").count(), 1);
        // Every reference is to a line there is.
        let n = text.lines().filter(|l| l.starts_with('#')).count();
        for l in text.lines().filter(|l| l.starts_with('#')) {
            let body = l.split_once('=').unwrap().1;
            for r in body.split('#').skip(1) {
                let k: usize = r.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap();
                assert!(k >= 1 && k <= n, "{l}");
            }
        }
        // GlobalIds are 22 characters and differ.
        let ids: Vec<&str> = text.lines().filter(|l| l.contains("IFCBUILDINGELEMENTPROXY")).map(|l| &l[l.find("('").unwrap_or(0)..]).collect();
        assert_ne!(ids[0], ids[1]);
        assert_eq!(ifc_guid("x").len(), 22);
        assert!(ifc_guid("x").chars().next().unwrap() <= '3');
    }
}
