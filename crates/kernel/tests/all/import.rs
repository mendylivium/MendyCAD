use mendy_document::extra::Extra;
use mendy_document::import::Blob;
use mendy_document::*;
use mendy_kernel::{BuildOutput, Kernel, import};

fn part(data: Blob) -> Document {
    let mut d = Document::new("Imported");
    d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data }));
    d
}

fn stl(tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut b = vec![0; 80];
    b.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        b.extend([0; 12]);
        t.iter().flatten().for_each(|v| b.extend(v.to_le_bytes()));
        b.extend([0, 0]);
    }
    b
}

/// A box: eight corners, twelve triangles.
fn block(o: [f32; 3], s: f32) -> Vec<[[f32; 3]; 3]> {
    let p = |i: usize| [o[0] + if matches!(i % 4, 1 | 2) { s } else { 0.0 }, o[1] + if i % 4 > 1 { s } else { 0.0 }, o[2] + if i > 3 { s } else { 0.0 }];
    [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]].map(|t| t.map(p)).to_vec()
}

fn sphere(n: usize, r: f64) -> Vec<[[f32; 3]; 3]> {
    let p = |i: usize, k: usize| {
        let (a, b) = (i as f64 / n as f64 * std::f64::consts::PI, k as f64 / (2 * n) as f64 * std::f64::consts::TAU);
        let (s, c) = if i == 0 || i == n { (0.0, if i == 0 { 1.0 } else { -1.0 }) } else { a.sin_cos() };
        [(r * s * b.cos()) as f32, (r * s * b.sin()) as f32, (r * c) as f32]
    };
    let mut out = vec![];
    for i in 0..n {
        for k in 0..2 * n {
            let j = (k + 1) % (2 * n);
            out.push([p(i, k), p(i + 1, k), p(i + 1, j)]);
            out.push([p(i, k), p(i + 1, j), p(i, j)]);
        }
    }
    out
}

#[test]
fn meshes_become_solids() {
    // Two boxes, one of them with triangles that go round the wrong way.
    let mut t = block([0.0; 3], 10.0);
    t.extend(block([20.0, 0.0, 0.0], 5.0));
    t[3].swap(1, 2);
    let i = import::read("stl", &stl(&t)).unwrap();
    assert_eq!((i.bodies, i.surfaces, i.faces), (2, 0, 12), "flat sides are one face");
    let out = Kernel::new().rebuild(&part(i.data), None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!((out.volume - 1125.0).abs() < 1e-3, "{}", out.volume);
    assert_eq!(out.solid_count, 2);
    // Without a lid it is a surface.
    let i = import::read("stl", &stl(&block([0.0; 3], 10.0)[..10])).unwrap();
    assert_eq!((i.bodies, i.surfaces), (1, 1));
}

#[test]
fn an_imported_body_can_be_worked_on() {
    let i = import::read("stl", &stl(&block([0.0; 3], 10.0))).unwrap();
    let mut d = part(i.data);
    // A hole through it.
    let mut s = sketch::Sketch::new();
    let c = s.add_point(DVec2::new(5.0, 5.0));
    s.add_entity(sketch::EntityKind::Circle { center: c, radius: 2.0 }, false);
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, reverse: true, ..Default::default() } });
    let mut k = Kernel::new();
    let out = k.rebuild(&d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!((out.volume - (1000.0 - 40.0 * std::f64::consts::PI)).abs() < 1e-3, "{}", out.volume);
    // It survives being saved, and goes out as STEP and in again.
    let d2 = Document::from_json(&d.to_json()).unwrap();
    assert!((Kernel::new().rebuild(&d2, None).volume - out.volume).abs() < 1e-9);
    let mut step = vec![];
    k.write_step(&mut step).unwrap();
    let i = import::read("stp", &step).unwrap();
    assert_eq!((i.bodies, i.surfaces, i.faces), (1, 0, 7));
    let again = Kernel::new().rebuild(&part(i.data), None);
    assert!((again.volume - out.volume).abs() < 1e-3);
}

#[test]
fn round_meshes_and_their_speed() {
    let (n, r) = (60, 10.0);
    let t = std::time::Instant::now();
    let i = import::read("stl", &stl(&sphere(n, r))).unwrap();
    let made = t.elapsed();
    let faces = i.faces;
    let out = Kernel::new().rebuild(&part(i.data), None);
    println!("{faces} faces: read in {made:?}, built in {:?}", t.elapsed() - made);
    let want = 4.0 / 3.0 * std::f64::consts::PI * r * r * r;
    assert!(out.errors.is_empty() && (out.volume - want).abs() < 0.01 * want, "{} {want}", out.volume);
    assert!(t.elapsed().as_secs() < 60);
}

#[test]
fn bad_files_are_refused() {
    for (e, b) in [("step", &b"hello"[..]), ("step", b"ISO-10303-21; nonsense"), ("stp", b""), ("brep", b"xx"), ("stl", b"solid"), ("3mf", b"PK\x03\x04")] {
        assert!(import::read(e, b).is_err(), "{e}");
    }
    let many: Vec<_> = (0..600).flat_map(|i| block([i as f32 * 20.0, 0.0, 0.0], 1.0)).collect();
    assert!(import::read("stl", &stl(&many)).err().unwrap().contains("pieces"));
    let out = Kernel::new().rebuild(&part(Blob::from("AAAA".to_string())), None);
    assert_eq!(out.errors.len(), 1);
}

/// The colors of a STEP file: of a body, of a face of it, and none.
#[test]
fn step_colors_are_kept() {
    let mut t = block([0.0; 3], 10.0);
    t.extend(block([20.0, 0.0, 0.0], 5.0));
    let mut k = Kernel::new();
    k.rebuild(&part(import::read("stl", &stl(&t)).unwrap().data), None);
    let mut step = vec![];
    k.write_step(&mut step).unwrap();
    let step = String::from_utf8(step).unwrap();
    // As other programs write them, beside what is there.
    let ids = |what: &str| -> Vec<String> { step.split(';').filter(|l| l.contains(&format!("={what}(")) || l.contains(&format!("= {what}("))).map(|l| l.trim().split(['=', ' ']).next().unwrap().to_string()).collect() };
    let (bodies, faces) = (ids("MANIFOLD_SOLID_BREP"), ids("ADVANCED_FACE"));
    assert_eq!((bodies.len(), faces.len()), (2, 12));
    let painted = |on: &[(&String, [f32; 3])]| {
        let (mut s, mut n, mut items) = (String::new(), 900_000, vec![]);
        for (item, c) in on {
            s += &format!(
                "#{}=COLOUR_RGB('',{:?},{:?},{:?});#{}=FILL_AREA_STYLE_COLOUR('',#{});#{}=FILL_AREA_STYLE('',(#{}));#{}=SURFACE_STYLE_FILL_AREA(#{});#{}=SURFACE_SIDE_STYLE('',(#{}));#{}=SURFACE_STYLE_USAGE(.BOTH.,#{});#{}=PRESENTATION_STYLE_ASSIGNMENT((#{}));#{}=STYLED_ITEM('',(#{}),{item});\n",
                n, c[0], c[1], c[2], n + 1, n, n + 2, n + 1, n + 3, n + 2, n + 4, n + 3, n + 5, n + 4, n + 6, n + 5, n + 7, n + 6
            );
            items.push(format!("#{}", n + 7));
            n += 10;
        }
        s += &format!("#{n}=MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),$);\n", items.join(","));
        let at = step.rfind("ENDSEC;").unwrap();
        format!("{}{s}{}", &step[..at], &step[at..]).into_bytes()
    };
    const RED: [f32; 3] = [1.0, 0.0, 0.0];
    const BLUE: [f32; 3] = [0.0, 0.25, 1.0];
    let count = |o: &BuildOutput, c| o.faces.iter().filter(|f| f.color == c).count();
    // One body red with a blue face, the other of no color.
    let i = import::read("step", &painted(&[(&bodies[0], RED), (&faces[2], BLUE)])).unwrap();
    assert_eq!(i.color, None);
    let mut d = part(i.data);
    let out = Kernel::new().rebuild(&d, None);
    assert_eq!((count(&out, Some(RED)), count(&out, Some(BLUE)), count(&out, None)), (5, 1, 6));
    // Still so after more was done to it, and saved.
    let mut s = sketch::Sketch::new();
    let c = s.add_point(DVec2::new(5.0, 5.0));
    s.add_entity(sketch::EntityKind::Circle { center: c, radius: 2.0 }, false);
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, reverse: true, ..Default::default() } });
    let d: Document = Document::from_json(&d.to_json()).unwrap();
    let out = Kernel::new().rebuild(&d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!((count(&out, Some(RED)), count(&out, Some(BLUE)), count(&out, None)), (6, 1, 6), "the hole is as its body");
    // All of it colored: the part has the color of most faces.
    let i = import::read("step", &painted(&[(&bodies[0], RED), (&bodies[1], BLUE), (&faces[2], BLUE)])).unwrap();
    assert_eq!(i.color, Some(BLUE));
}

/// A machine of many bodies: MENDY_FACES=46000 for another size.
/// `cargo test -p mendy-kernel --test all -- --ignored --nocapture large_step`
#[cfg(not(feature = "own"))]
#[test]
#[ignore]
fn a_large_step_file() {
    let faces: usize = std::env::var("MENDY_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(46_000);
    let used = || std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM"))?.split_whitespace().nth(1)?.parse::<f64>().ok()).unwrap_or(0.0) / 1e6;
    let cube = cadrum::Solid::cube(cadrum::DVec3::ZERO, cadrum::DVec3::new(20., 12., 8.));
    let block = cube.fillet_edges(1.5, cube.iter_edge()).unwrap();
    let (each, n) = (block.iter_face().count(), faces / block.iter_face().count());
    let mut step = vec![];
    {
        let all: Vec<cadrum::Solid> = (0..n).map(|i| {
            let at = cadrum::DVec3::new((i % 50) as f64 * 25., (i / 50 % 50) as f64 * 15., (i / 2500) as f64 * 10.);
            let c = ["#8899aa", "#aa8866", "#66aa88"][i % 3];
            block.clone().translate(at).color(c)
        }).collect();
        cadrum::Solid::write_step(&all, &mut step).unwrap();
    }
    println!("{n} bodies of {each} faces, {:.1} MB of STEP, {:.2} GB used", step.len() as f64 / 1e6, used());
    let t = std::time::Instant::now();
    let read = import::read("step", &step).unwrap();
    println!("read: {:.1} s, {:.2} GB at most", t.elapsed().as_secs_f64(), used());
    assert_eq!((read.bodies, read.faces), (n, n * each));
    let d = part(read.data);
    let mut k = Kernel::new();
    let t = std::time::Instant::now();
    let out = k.rebuild(&d, None);
    println!("shown: {:.1} s, {} triangles, {:.2} GB at most", t.elapsed().as_secs_f64(), out.mesh.indices.len() / 3, used());
    assert!(out.errors.is_empty() && out.solid_count == n, "{:?}", out.errors);
    // The user may have it as fine as any other model, or coarser still.
    let shown = out.mesh.indices.len();
    let mut with = |q: u8, name: &str| {
        mendy_kernel::set_large_quality(q);
        let t = std::time::Instant::now();
        let n = k.rebuild(&d, None).mesh.indices.len();
        println!("{name}: {:.1} s, {} triangles, {:.2} GB at most", t.elapsed().as_secs_f64(), n / 3, used());
        n
    };
    let coarse = with(2, "coarse");
    let fine = with(1, "fine");
    assert_eq!(with(0, "automatic again"), shown);
    assert!(coarse < shown && shown < fine, "{coarse} {shown} {fine}");
}

/// A STEP file with `n` whole rings, one face each (issue 82).
fn rings(n: usize, big: f64, small: f64) -> Vec<u8> {
    let head = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('torus'),'2;1');\nFILE_NAME('torus.step','',(''),(''),'','','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }'));\nENDSEC;\nDATA;\n#1=APPLICATION_CONTEXT('managed model based 3d engineering');\n#3=PRODUCT_CONTEXT('',#1,'mechanical');\n#4=PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');\n#5=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n#6=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n#7=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());\n#8=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.0E-5),#5,'distance_accuracy_value','');\n#9=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#8))GLOBAL_UNIT_ASSIGNED_CONTEXT((#5,#6,#7))REPRESENTATION_CONTEXT('',''));\n#10=CARTESIAN_POINT('',(0.,0.,0.));\n#11=DIRECTION('',(1.,0.,0.));\n#12=DIRECTION('',(0.,0.,1.));\n#13=AXIS2_PLACEMENT_3D('',#10,#12,#11);\n#14=PRODUCT('torus','torus','',(#3));\n#15=PRODUCT_DEFINITION_FORMATION('','',#14);\n#16=PRODUCT_DEFINITION('design','',#15,#4);\n#17=PRODUCT_DEFINITION_SHAPE('','',#16);\n#19=DIRECTION('',(0.,-1.,0.));\n";
    let mut s = head.to_string();
    let mut all = vec![];
    for k in 0..n {
        let (b, z) = (100 + 20 * k, k as f64 * small * 3.0);
        let p = |i: usize| b + i;
        let out = big + small;
        s += &format!("#{}=CARTESIAN_POINT('',(0.,0.,{z:?}));\n#{}=AXIS2_PLACEMENT_3D('',#{},#12,#11);\n#{}=TOROIDAL_SURFACE('',#{},{big:?},{small:?});\n", p(0), p(1), p(0), p(2), p(1));
        s += &format!("#{}=CARTESIAN_POINT('',({out:?},0.,{z:?}));\n#{}=VERTEX_POINT('',#{});\n#{}=CARTESIAN_POINT('',({big:?},0.,{z:?}));\n#{}=AXIS2_PLACEMENT_3D('',#{},#19,#11);\n", p(3), p(4), p(3), p(5), p(6), p(5));
        s += &format!("#{}=CIRCLE('',#{},{small:?});\n#{}=EDGE_CURVE('',#{},#{},#{},.T.);\n#{}=ORIENTED_EDGE('',*,*,#{},.F.);\n", p(7), p(6), p(8), p(4), p(4), p(7), p(9), p(8));
        s += &format!("#{}=CIRCLE('',#{},{out:?});\n#{}=EDGE_CURVE('',#{},#{},#{},.T.);\n#{}=ORIENTED_EDGE('',*,*,#{},.T.);\n", p(10), p(1), p(11), p(4), p(4), p(10), p(12), p(11));
        s += &format!("#{}=ORIENTED_EDGE('',*,*,#{},.T.);\n#{}=ORIENTED_EDGE('',*,*,#{},.F.);\n#{}=EDGE_LOOP('',(#{},#{},#{},#{}));\n", p(13), p(8), p(14), p(11), p(15), p(9), p(12), p(13), p(14));
        s += &format!("#{}=FACE_OUTER_BOUND('',#{},.T.);\n#{}=ADVANCED_FACE('',(#{}),#{},.T.);\n#{}=CLOSED_SHELL('',(#{}));\n#{}=MANIFOLD_SOLID_BREP('Ring',#{});\n", p(16), p(15), p(17), p(16), p(2), p(18), p(17), p(19), p(18));
        all.push(format!("#{}", p(19)));
    }
    s += &format!("#90=ADVANCED_BREP_SHAPE_REPRESENTATION('torus',({},#13),#9);\n#91=SHAPE_DEFINITION_REPRESENTATION(#17,#90);\nENDSEC;\nEND-ISO-10303-21;\n", all.join(","));
    s.into_bytes()
}

/// Its triangles are a grid: closed, out of it, and as near as they were.
#[test]
fn the_triangles_of_a_ring() {
    for (big, small) in [(50.0, 20.0), (5000.0, 20.0)] {
        let d = part(import::read("step", &rings(1, big, small)).unwrap().data);
        let mut k = Kernel::new();
        let m = k.rebuild(&d, None).mesh;
        assert!(!m.indices.is_empty(), "there is nothing to see");
        let at = |i: u32| m.positions[i as usize].map(f64::from);
        let mut sides = std::collections::HashMap::new();
        let mut six = 0.0;
        for t in m.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| DVec3::from_array(at(t[i])));
            six += a.dot(b.cross(c));
            let n = DVec3::from_array(m.normals[t[0] as usize].map(f64::from));
            assert!((b - a).cross(c - a).dot(n) > 0.0, "a triangle faces inwards");
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let key = |i: usize| m.positions[t[i] as usize].map(f32::to_bits);
                *sides.entry((key(i), key(j))).or_insert(0) += 1;
                *sides.entry((key(j), key(i))).or_insert(0) -= 1;
            }
        }
        assert!(sides.values().all(|n| *n == 0), "it is not closed");
        let whole = 2.0 * (std::f64::consts::PI * small).powi(2) * big;
        // (Our own kernel has it as fine as any other round face.)
        let fine = if cfg!(feature = "own") { 12e-3 } else { 4e-3 };
        assert!((six / 6.0 / whole - 1.0).abs() < fine, "{} of {whole}", six / 6.0);
        // What comes after in the part is made of it still.
        let solids = k.rebuild(&d, None);
        assert_eq!(solids.errors.len(), 0);
    }
}

/// Where the time goes: a measurement, not a check.
#[test]
#[ignore]
fn a_ring_takes() {
    for (n, big) in [(1, 50.0), (1, 5000.0), (10, 50.0), (10, 5000.0)] {
        let b = rings(n, big, 20.0);
        let t = std::time::Instant::now();
        let r = import::read("step", &b).unwrap();
        let read = t.elapsed();
        let t = std::time::Instant::now();
        let out = Kernel::new().rebuild(&part(r.data), None);
        println!("{n} x R{big}: read {read:?}, build {:?}, {} triangles, {} bodies", t.elapsed(), out.mesh.indices.len() / 3, out.bodies.len());
        print!("{}", mendy_kernel::profile_report());
    }
}

/// A ring, and a fillet round a cylinder: as large as they are (issue 81).
#[test]
fn the_box_of_a_ring() {
    for (big, small) in [(5.0, 2.0), (5000.0, 20.0)] {
        let out = Kernel::new().rebuild(&part(import::read("step", &rings(1, big, small)).unwrap().data), None);
        assert!(out.errors.is_empty() && out.solid_count == 1, "{} bodies, {:?}", out.solid_count, out.errors);
        let (lo, hi) = out.bbox.unwrap();
        let (w, h) = (big + small, small);
        assert!((hi - DVec3::new(w, w, h)).length() < 1e-4 * w && (lo + DVec3::new(w, w, h)).length() < 1e-4 * w, "{lo} {hi}");
    }
}
