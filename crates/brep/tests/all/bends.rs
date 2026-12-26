//! Bodies bent, twisted and pushed, against what can be worked out by hand.

use crate::help::{FINE, mesh_volume};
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
            // Bent 300° over 130 (a radius of 25), ends 40 and 30 long come
            // round into each other: refused, not made.
            if angle == 300.0 && span[0] > -100.0 {
                let n = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, span[0], span[1], 0.0, angle.to_radians(), 1.0, 1.0];
                assert!(bar().flex(0, &n).is_err());
                continue;
            }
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

/// Bent in the middle only, the ends beyond it come round to each other.
#[test]
fn bends_into_itself() {
    let by = |turn: f64| bar().flex(0, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -40.0, 40.0, 0.0, turn, 1.0, 1.0]);
    assert!(by(3.0).is_ok());
    assert!(by(-3.0).is_ok());
    assert!(by(4.7).is_err_and(|e| e.to_string().contains("into itself")));
}

/// A disc whose rim begins anywhere: its flat faces go as far as the rim does,
/// not only as far as a few points on it.
#[test]
fn twists_a_disc() {
    for r in [10.0, 235.0] {
        for at in [0.3f64, 0.69, 2.2] {
            let p = |a: f64| DVec3::new(r * (at + a).cos(), r * (at + a).sin(), 0.0);
            let rim = [Edge::arc_3pts(p(0.0), p(0.2), p(0.4)).unwrap(), Edge::arc_3pts(p(0.4), p(3.0), p(2.0 * PI)).unwrap()];
            let disc = Solid::extrude(&rim, DVec3::Z * 8.0).unwrap();
            let v = disc.flex(1, &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, -r, r, -r, 0.35, 0.0, 0.0]).unwrap();
            near(v[0].volume(), disc.volume(), 2e-6 * disc.volume());
            for f in &v[0].body().faces {
                for c in f.cos() {
                    let off = (0..=200).map(|i| f.s.sd(c.e.c.p(c.e.a + (c.e.b - c.e.a) * i as f64 / 200.0)).abs()).fold(0.0, f64::max);
                    assert!(off < 1e-5, "a rim is {off} off its face");
                }
            }
        }
    }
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

#[test]
fn pushes_little_on_much() {
    // Within 3 of the middle of a strip 1800 long and 6 wide.
    let s = Solid::cube(DVec3::new(-900.0, -6.0, -10.0), DVec3::new(900.0, 0.0, 0.0));
    let face = s.iter_face().find(|f| f.center().z > -0.1).unwrap().id();
    let t = s.freeform(face, &[0.5, 0.5, 5.0, 0.0, f64::NAN, f64::NAN, f64::NAN]).unwrap().remove(0);
    assert!(t.is_valid());
    near(t.volume() - s.volume(), 5.0 * PI * 9.0 / 4.0, 1e-3);
    // Across the slit of a tube, its holes on the far side.
    let tube = Solid::cylinder(101.0, DVec3::Y * 160.0);
    let tube = crate::known::cut(&tube, &Solid::cylinder(100.0, DVec3::Y * 160.0)).unwrap();
    let tube = crate::known::cut(&tube, &Solid::cube(DVec3::new(99.0, -1.0, -0.5), DVec3::new(102.0, 161.0, 0.5))).unwrap();
    let holes = Solid::cylinder(6.0, DVec3::Z * 300.0).translate(DVec3::new(0.0, 80.0, -150.0));
    let tube = crate::known::cut(&tube, &holes).unwrap();
    let (c, by, r) = (DVec3::new(100.5, 0.0, 0.0), DVec3::new(10.0, 0.0, 0.0), 50.0);
    let t = tube.deform(0, &[c.x, c.y, c.z, by.x, by.y, by.z, r, 3.0]).unwrap().remove(0);
    assert!(t.is_valid());
    let to = |p: DVec3| p + by * (1.0 - (p.distance(c) / r).powi(2)).max(0.0).powi(3);
    let fine = mendy_brep::curve::Fine { chord: 1e-3, angle: 0.05, relative: true };
    for f in &tube.body().faces {
        for p in f.tris(fine).p.iter().copied() {
            let q = to(p);
            let off = t.body().faces.iter().map(|g| g.s.sd(q).abs()).fold(f64::INFINITY, f64::min);
            assert!(off < 1e-5, "{p} is {off} off");
        }
    }
}

/// Larger along one way than along another: what is round becomes the spline
/// that it exactly is, and not one that only follows it.
#[test]
fn scaled_unevenly() {
    let (x, z) = (DVec3::new(0.6, 0.8, 0.0), DVec3::Z);
    let n = |by: DVec3| { let mut n = [0.0; 15]; n[..12].copy_from_slice(&[1.0, 2.0, 3.0, x.x, x.y, x.z, z.x, z.y, z.z, by.x, by.y, by.z]); n };
    let plate = Solid::cube(DVec3::new(-10.0, -8.0, 0.0), DVec3::new(10.0, 8.0, 4.0));
    let parts = [
        ("ball", Solid::sphere(5.0)),
        ("ring", Solid::torus(8.0, 2.0, DVec3::Z)),
        ("cone", Solid::cone(6.0, 2.0, DVec3::Z * 9.0)),
        ("plate", (&(&plate - &Solid::cylinder(3.0, DVec3::Z * 4.0)).build().unwrap() - &Solid::cylinder(1.0, DVec3::X * 40.0).translate(DVec3::new(-20.0, 5.0, 2.0))).build().unwrap()),
        ("rounded", { let c = Solid::cube(DVec3::ZERO, DVec3::new(9.0, 7.0, 5.0)); let e: Vec<Edge> = c.iter_edge().map(|e| e.share()).collect(); c.fillet_edges(1.0, &e).unwrap() }),
        // (It meets itself in a point.)
        ("tight bend", crate::booleans::elbow(20.0, 20.0, 20.0, 50.0)),
    ];
    for (name, s) in parts {
        let by = DVec3::new(1.0, 1.7, 0.8);
        let m = s.flex(4, &n(by)).unwrap().remove(0);
        assert!(m.is_valid(), "{name}");
        near(m.volume(), s.volume() * by.element_product(), 1e-8 * s.volume());
        // The same wherever it lies.
        let far = m.share().translate(DVec3::new(-70.0, 900.0, 15.0));
        near(far.mass().unwrap().0, m.volume(), 1e-7 * m.volume());
        near(far.volume(), m.volume(), 1e-7 * m.volume());
        // (Where it meets itself its triangles are thinner than rounding: which
        // way those look is not asked there.)
        let held = if name == "tight bend" { m.body().faces.iter().map(|f| f.tris(FINE)).map(|t| t.t.iter().map(|k| { let p = k.map(|i| t.p[i as usize]); p[0].dot(p[1].cross(p[2])) / 6.0 }).sum::<f64>()).sum() } else { mesh_volume(m.body(), name) };
        near(held, m.volume(), 1e-2 * m.volume());
        let most = m.body().faces.iter().map(|f| if let mendy_brep::surf::Surf::Sheet(s) = &f.s { s.cps.len() } else { 0 }).max().unwrap();
        assert!(most <= 81, "{name}: {most} control points");
    }
}

/// A round bar bent is part of a ring, and joins another as that does.
#[test]
fn a_bar_bent_is_a_ring() {
    let bar = || Solid::cylinder(5.0, DVec3::Z * 60.0);
    let n = |amount: f64| [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 20.0, 60.0, 20.0, amount, 1.0, 0.0];
    let bent = bar().flex(0, &n(PI / 2.0)).unwrap().remove(0);
    near(bent.volume(), PI * 25.0 * 60.0, 1e-3);
    assert!(bent.body().faces.iter().all(|f| !matches!(f.s, mendy_brep::surf::Surf::Sheet(_))));
    let both = (&bent + &bar()).build().unwrap();
    let shared = (&bent * &bar()).build().unwrap();
    assert!(both.is_valid());
    near(both.volume() + shared.volume(), 2.0 * PI * 25.0 * 60.0, 0.02);
}

/// The seal of a rotary engine, stretched: the edges where its round corners
/// begin come to lie a little beside its flat top. A point under it is in it
/// all the same.
#[test]
fn a_seal_stretched() {
    let p = |x: f64, y: f64| DVec3::new(x, 109.0 + y, 0.25);
    let (a, c) = (1.2, 1.2 * 0.5f64.sqrt());
    let rim = [
        Edge::line(p(-1.5, 0.0), p(1.5, 0.0)).unwrap(),
        Edge::line(p(1.5, 0.0), p(1.5, 9.4)).unwrap(),
        Edge::arc_3pts(p(1.5, 9.4), p(0.3 + c, 9.4 + c), p(0.3, 9.4 + a)).unwrap(),
        Edge::line(p(0.3, 9.4 + a), p(-0.3, 9.4 + a)).unwrap(),
        Edge::arc_3pts(p(-0.3, 9.4 + a), p(-0.3 - c, 9.4 + c), p(-1.5, 9.4)).unwrap(),
        Edge::line(p(-1.5, 9.4), p(-1.5, 0.0)).unwrap(),
    ];
    let seal = Solid::extrude(&rim, DVec3::Z * 79.5).unwrap();
    let long = flexed_along(&seal, 4.0127);
    assert!((long.volume() / seal.volume() - 1.0 - 4.0127 / 79.5).abs() < 1e-6);
    for f in &long.body().faces {
        // Wherever a face is, its box is too.
        assert!(f.inners(20).into_iter().all(|q| f.bbox().grow(1e-7).has(q)), "{:?}", f.s);
    }
    for i in 0..400 {
        let k = i as f64 * 0.618;
        let q = p(-0.29 + 0.58 * k.fract(), 10.6 - 10.0 * (k * 7.3).fract().powi(3) - 1e-4) + DVec3::Z * (1.0 + 77.0 * (k * 3.7).fract());
        assert_eq!(long.body().at(q), topo::Side::In, "{q}");
    }
}

/// Stretched along z from end to end.
fn flexed_along(s: &Solid, by: f64) -> Solid {
    let b = s.bounding_box();
    let mid = (b[0].z + b[1].z) * 0.5;
    s.flex(3, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, b[0].z, b[1].z, mid, by, 0.0, 0.0]).unwrap().remove(0)
}
