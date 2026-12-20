//! Bodies bent, twisted and pushed, against what can be worked out by hand.

use crate::help::mesh_volume;
use mendy_brep::math::Bbox;
use mendy_brep::*;
use std::f64::consts::PI;

fn bar() -> Solid {
    Solid::cube(DVec3::new(-5.0, -10.0, -100.0), DVec3::new(5.0, 10.0, 100.0))
}
/// About the z axis, between two planes; `x` is the way it bends.
fn flexed(s: &Solid, kind: u32, span: [f64; 2], hold: f64, amount: f64) -> Solid {
    let n = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, span[0], span[1], hold, amount, (span[0] > -100.0) as u32 as f64, (span[1] < 100.0) as u32 as f64];
    let mut v = s.flex(kind, &n).unwrap();
    assert_eq!(v.len(), 1);
    let s = v.remove(0);
    assert!(s.is_valid());
    let m = mesh_volume(s.body(), "flexed");
    assert!((m - s.volume()).abs() < 0.02 * s.volume(), "triangles hold {m}, not {}", s.volume());
    s
}
fn near(a: f64, b: f64, off: f64) {
    assert!((a - b).abs() <= off, "{a}, not {b}");
}

#[test]
fn flexes() {
    for angle in [45.0f64, 180.0, 720.0] {
        for span in [[-100.0, 100.0], [-50.0, 50.0]] {
            near(flexed(&bar(), 1, span, span[0], angle.to_radians()).volume(), 40000.0, 0.5);
        }
    }
    for angle in [30.0f64, 90.0, -90.0, 300.0] {
        for span in [[-100.0, 100.0], [-60.0, 70.0]] {
            near(flexed(&bar(), 0, span, 0.0, angle.to_radians()).volume(), 40000.0, 0.1);
        }
    }
    let want = 20.0 * 10.0 * 200.0 * (0.75f64.powi(2) + 0.75 * 1.25 + 1.25f64.powi(2)) / 3.0;
    near(flexed(&bar(), 2, [-100.0, 100.0], 0.0, 0.5).volume(), want, 1e-3);
    near(flexed(&bar(), 3, [-50.0, 50.0], 0.0, 60.0).volume(), 40000.0 + 12000.0, 1e-3);
    // A rod about its middle.
    let rod = Solid::cylinder(8.0, DVec3::Z * 200.0).translate(-DVec3::Z * 100.0);
    near(flexed(&rod, 0, [-100.0, 100.0], 0.0, PI).volume(), PI * 64.0 * 200.0, 0.2);
    near(flexed(&rod, 1, [-100.0, 100.0], 0.0, 3.0).volume(), PI * 64.0 * 200.0, 0.2);
}

#[test]
fn pushes() {
    // Up by 5 at the middle of a plate's top, within 30.
    let s = Solid::cube(DVec3::new(-50.0, -50.0, -10.0), DVec3::new(50.0, 50.0, 0.0));
    let mut v = s.deform(0, &[0.0, 0.0, 0.0, 0.0, 0.0, 5.0, 30.0, 3.0]).unwrap();
    let t = v.remove(0);
    assert!(t.is_valid());
    let bump = 5.0 * PI * 900.0 / 4.0 * (1.0 - (8.0f64 / 9.0).powi(4));
    near(t.volume(), 100000.0 + bump, 0.01 * bump);
    let top = |s: &Solid| s.body().faces.iter().fold(Bbox::EMPTY, |b, f| b.join(f.tight_bbox())).hi.z;
    near(top(&t), 5.0, 1e-3);
    let face = s.iter_face().find(|f| f.center().z > -0.1).unwrap().id();
    let mut v = s.freeform(face, &[0.0, 0.0, 4.0, 12.0, 20.0, 10.0, 0.0]).unwrap();
    let t = v.remove(0);
    near(t.volume(), 100000.0 + 4.0 * PI * 144.0 / 4.0, 1.0);
    near(top(&t), 4.0, 1e-3);
    // Divided along a plane.
    let v = s.split_faces(&[face], &Solid::surf_plane(DVec3::X * 10.0, DVec3::X, 100.0).unwrap()).unwrap();
    assert_eq!(v[0].iter_face().count(), 7);
    near(v[0].volume(), 100000.0, 1e-6);
}

#[test]
fn triangles() {
    let p: Vec<f64> = (0..8).flat_map(|i| [(i & 1) as f64 * 10.0, (i >> 1 & 1) as f64 * 20.0, (i >> 2) as f64 * 30.0]).collect();
    let q = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let t: Vec<u32> = q.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
    let v = Solid::from_triangles(&p, &t).unwrap();
    assert_eq!((v.len(), v[0].iter_face().count(), v[0].iter_edge().count()), (1, 6, 12));
    near(v[0].volume(), 6000.0, 1e-9);
}
