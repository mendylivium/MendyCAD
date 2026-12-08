use mendy_document::extra::Extra;
use mendy_document::import::Blob;
use mendy_document::*;
use mendy_kernel::{Kernel, import};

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
