//! Convert Mesh: a mesh made of its planes, cylinders and spheres again.

use mendy_document::extra::Extra;
use mendy_document::import::Blob;
use mendy_document::*;
use mendy_kernel::{Kernel, import};

fn part(data: Blob) -> Document {
    let mut d = Document::new("Imported");
    d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data }));
    d
}

fn stl(tris: &[[[f64; 3]; 3]]) -> Vec<u8> {
    let mut b = vec![0; 80];
    b.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        b.extend([0; 12]);
        t.iter().flatten().for_each(|v| b.extend((*v as f32).to_le_bytes()));
        b.extend([0, 0]);
    }
    b
}

/// A round bar as a mesh: `n` flat sides, its ends fans.
fn bar(n: usize, r: f64, h: f64) -> Vec<[[f64; 3]; 3]> {
    let p = |k: usize, z: f64| {
        let a = k as f64 / n as f64 * std::f64::consts::TAU;
        [r * a.cos(), r * a.sin(), z]
    };
    let mut out = vec![];
    for k in 0..n {
        let j = (k + 1) % n;
        out.push([p(k, 0.0), p(j, 0.0), p(j, h)]);
        out.push([p(k, 0.0), p(j, h), p(k, h)]);
        out.push([[0.0, 0.0, 0.0], p(j, 0.0), p(k, 0.0)]);
        out.push([[0.0, 0.0, h], p(k, h), p(j, h)]);
    }
    out
}

fn sphere(n: usize, r: f64) -> Vec<[[f64; 3]; 3]> {
    // Ring i runs from the north pole (0) to the south pole (n).
    let p = |i: usize, k: usize| {
        if i == 0 {
            return [0.0, 0.0, r];
        }
        if i == n {
            return [0.0, 0.0, -r];
        }
        let a = i as f64 / n as f64 * std::f64::consts::PI;
        let b = k as f64 / (2 * n) as f64 * std::f64::consts::TAU;
        [r * a.sin() * b.cos(), r * a.sin() * b.sin(), r * a.cos()]
    };
    let mut out = vec![];
    for i in 0..n {
        for k in 0..2 * n {
            let j = (k + 1) % (2 * n);
            if i + 1 < n {
                out.push([p(i, k), p(i + 1, k), p(i + 1, j)]);
            }
            if i > 0 {
                out.push([p(i, k), p(i + 1, j), p(i, j)]);
            }
        }
    }
    out
}

#[test]
fn a_meshed_bar_is_a_cylinder_again() {
    let mesh = stl(&bar(96, 10.0, 20.0));
    // As it was: each side a flat face.
    let plain = import::read("stl", &mesh).unwrap();
    assert!(plain.faces > 90, "{}", plain.faces);
    // Fitted: one round side and two ends.
    let fit = import::read_with("stl", &mesh, Some(0.05)).unwrap();
    assert_eq!(fit.faces, 3, "{} faces", fit.faces);
    let out = Kernel::new().rebuild(&part(fit.data), None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let round: Vec<f64> = out.faces.iter().filter_map(|f| f.radius).collect();
    assert_eq!(round.len(), 1, "{round:?}");
    assert!((round[0] - 10.0).abs() < 0.05, "{round:?}");
    // A true cylinder holds more than the 96-gon did: π r² h.
    let full = std::f64::consts::PI * 100.0 * 20.0;
    assert!((out.volume - full).abs() < 0.01 * full, "{} vs {full}", out.volume);
}

#[test]
fn a_meshed_ball_is_a_sphere_again() {
    let mesh = stl(&sphere(24, 15.0));
    let fit = import::read_with("stl", &mesh, Some(0.05)).unwrap();
    let out = Kernel::new().rebuild(&part(fit.data), None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!(out.faces.iter().any(|f| f.ball.is_some()), "no spherical face among {}", out.faces.len());
    let full = 4.0 / 3.0 * std::f64::consts::PI * 15.0f64.powi(3);
    assert!((out.volume - full).abs() < 0.02 * full, "{} vs {full}", out.volume);
}

#[test]
fn convert_mesh_turns_an_import_into_surfaces() {
    // Imported plain, converted after.
    let plain = import::read("stl", &stl(&bar(96, 10.0, 20.0))).unwrap();
    let mut k = Kernel::new();
    let solids = import::solids(&plain.data).unwrap();
    let (fit, n, _) = import::convert(&solids, 0.05).unwrap();
    assert_eq!(n, 1);
    assert_eq!(fit.faces, 3);
    let out = k.rebuild(&part(fit.data), None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn a_plate_with_a_hole_keeps_its_planes_and_hole() {
    use cadrum::DVec3;
    let plate = cadrum::Solid::cube(DVec3::ZERO, DVec3::new(40.0, 30.0, 10.0));
    let hole = cadrum::Solid::cylinder(5.0, DVec3::new(0.0, 0.0, 20.0)).translate(DVec3::new(20.0, 15.0, -5.0));
    let solid = (&plate - &hole).build().unwrap();
    let (fit, n, _) = import::convert(&[solid], 0.05).unwrap();
    assert_eq!(n, 1);
    let out = Kernel::new().rebuild(&part(fit.data), None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let round: Vec<f64> = out.faces.iter().filter_map(|f| f.radius).collect();
    assert!(!round.is_empty() && round.iter().all(|r| (r - 5.0).abs() < 0.05), "{round:?}");
    assert!(out.faces.len() <= 8, "{} faces", out.faces.len());
    let full = 40.0 * 30.0 * 10.0 - std::f64::consts::PI * 25.0 * 10.0;
    assert!((out.volume - full).abs() < 0.005 * full, "{} vs {full}", out.volume);
}

#[test]
fn convert_mesh_stops_when_told() {
    let plain = import::read("stl", &stl(&sphere(24, 15.0))).unwrap();
    let solids = import::solids(&plain.data).unwrap();
    let w = import::Watch::default();
    w.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(import::convert_watched(&solids, 0.05, &w).err().as_deref(), Some(import::CANCELLED));
    assert_eq!(import::read_watched("stl", &stl(&sphere(24, 15.0)), Some(0.05), &w).err().as_deref(), Some(import::CANCELLED));
    // Watched and not stopped, it tells how far it got.
    let w = import::Watch::default();
    let (_, n, _) = import::convert_watched(&solids, 0.05, &w).unwrap();
    assert_eq!(n, 1);
    assert!(w.now().starts_with("Building the solid"), "{}", w.now());
}

/// How long each way of turning an STL into surfaces takes:
/// MENDY_TIME_STL=file.stl cargo test -p mendy-kernel --test all mesh_fit::time -- --ignored --nocapture
#[test]
#[ignore]
fn time_an_stl() {
    let Ok(path) = std::env::var("MENDY_TIME_STL") else { return };
    let bytes = std::fs::read(path).unwrap();
    let t = std::time::Instant::now();
    let plain = mendy_kernel::import::read("stl", &bytes).unwrap();
    println!("read as facets: {:.2?} ({} faces)", t.elapsed(), plain.faces);
    let t = std::time::Instant::now();
    let fitted = mendy_kernel::import::read_with("stl", &bytes, Some(0.05)).unwrap();
    println!("read with surfaces: {:.2?} ({} faces)", t.elapsed(), fitted.faces);
    let t = std::time::Instant::now();
    let solids = mendy_kernel::import::solids(&plain.data).unwrap();
    println!("  solids of the facets: {:.2?}", t.elapsed());
    let t = std::time::Instant::now();
    let (made, n, why) = mendy_kernel::import::convert(&solids, 0.05).unwrap();
    println!("convert: {:.2?} ({} faces, {n} fitted, {why:?})", t.elapsed(), made.faces);
}
