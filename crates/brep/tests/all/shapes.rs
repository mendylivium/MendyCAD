//! Shapes whose volume and area follow from a formula: their exact sums, and
//! their triangles, which must close.

use crate::help::*;
use glam::DVec3;
use mendy_brep::curve::Curve;
use mendy_brep::make::*;
use mendy_brep::math::*;
use mendy_brep::nurbs::{End, Spline};
use mendy_brep::topo::*;
use mendy_brep::{Edge, Solid};

fn places() -> Vec<Tr> {
    vec![Tr::translation(DVec3::ZERO), Tr::rotation(DVec3::new(3.0, -2.0, 1.0), DVec3::new(0.3, 0.7, -0.5), 1.1), Tr::mirroring(DVec3::new(1.0, 0.0, 2.0), DVec3::new(0.2, 1.0, 0.4)), Tr::scaling(DVec3::new(5.0, 1.0, 0.0), 2.5)]
}

/// The same for the body moved, turned, mirrored and scaled.
fn all(name: &str, b: &Body, volume: f64, area: f64) {
    for (i, t) in places().iter().enumerate() {
        check(&format!("{name} {i}"), &b.map(t, false), volume * t.s.powi(3), area * t.s * t.s);
    }
}

#[test]
fn plain() {
    all("block", &block(DVec3::ZERO, DVec3::new(10.0, 20.0, 30.0)), 6000.0, 2200.0);
    all("ball", &sphere(DVec3::new(1.0, 2.0, 3.0), 5.0), 4.0 / 3.0 * PI * 125.0, 4.0 * PI * 25.0);
    let f = Frame::new(DVec3::new(1.0, 1.0, 1.0), DVec3::new(1.0, 2.0, 0.5));
    all("cylinder", &cone(f, 4.0, 4.0, 10.0), PI * 160.0, PI * 32.0 + PI * 80.0);
    let l = (9.0f64 + 100.0).sqrt();
    all("frustum", &cone(f, 5.0, 2.0, 10.0), PI * 10.0 / 3.0 * (25.0 + 10.0 + 4.0), PI * (25.0 + 4.0 + 7.0 * l));
    all("frustum up", &cone(f, 2.0, 5.0, 10.0), PI * 10.0 / 3.0 * (25.0 + 10.0 + 4.0), PI * (25.0 + 4.0 + 7.0 * l));
    let l = (25.0f64 + 100.0).sqrt();
    all("cone", &cone(f, 5.0, 0.0, 10.0), PI * 250.0 / 3.0, PI * (25.0 + 5.0 * l));
    all("cone down", &cone(f, 0.0, 5.0, 10.0), PI * 250.0 / 3.0, PI * (25.0 + 5.0 * l));
    all("ring", &torus(f, 10.0, 3.0), 2.0 * PI * PI * 90.0, 4.0 * PI * PI * 30.0);
}

#[test]
fn moments() {
    let m = block(DVec3::new(1.0, 2.0, 3.0), DVec3::new(3.0, 5.0, 7.0)).mass();
    assert!(m.center.distance(DVec3::new(2.0, 3.5, 5.0)) < 1e-9);
    // The integral of x^2 and of xy over the block.
    assert!((m.second[0][0] - 12.0 * (26.0 / 3.0)).abs() < 1e-8);
    assert!((m.second[0][1] - 24.0 * 2.0 * 3.5).abs() < 1e-8);
    let m = sphere(DVec3::ZERO, 2.0).mass();
    let i = 0.4 * m.volume * 4.0;
    assert!((m.inertia().x_axis.x - i).abs() < 1e-7 && (m.inertia().z_axis.z - i).abs() < 1e-7);
}

#[test]
fn extruded() {
    let l = poly(&[[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 5.0, 0.0], [5.0, 5.0, 0.0], [5.0, 15.0, 0.0], [0.0, 15.0, 0.0]]);
    all("L", &prism(&flat(&l), DVec3::Z * 4.0), 150.0 * 4.0, 300.0 + 70.0 * 4.0);
    all("L down", &prism(&flat(&l), DVec3::Z * -4.0), 150.0 * 4.0, 300.0 + 70.0 * 4.0);
    let mut p = poly(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 20.0, 0.0], [0.0, 20.0, 0.0]]);
    p.push(circle(DVec3::new(8.0, 10.0, 0.0), DVec3::Z, 4.0));
    p.push(circle(DVec3::new(22.0, 10.0, 0.0), -DVec3::Z, 3.0));
    let a = 600.0 - PI * 25.0;
    all("plate", &prism(&flat(&p), DVec3::Z * 6.0), a * 6.0, 2.0 * a + (100.0 + TAU * 7.0) * 6.0);
    all("plate down", &prism(&flat(&p), DVec3::Z * -6.0), a * 6.0, 2.0 * a + (100.0 + TAU * 7.0) * 6.0);
    // Half a disc moved askew: the round side is a spline.
    let f = Frame::WORLD;
    let h = vec![Piece { c: Curve::Circle { f, r: 5.0 }, a: 0.0, b: PI }, line(DVec3::new(-5.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 0.0))];
    let b = prism(&flat(&h), DVec3::new(3.0, 1.0, 8.0));
    assert!(b.closed() && (b.volume() - PI * 12.5 * 8.0).abs() < 1e-7);
    mesh_volume(&b, "askew");
}

#[test]
fn turned() {
    // A washer, whole and in part.
    let p = poly(&[[4.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 3.0], [4.0, 0.0, 3.0]]);
    let (v, a) = (PI * 84.0 * 3.0, 2.0 * PI * 84.0 + TAU * 14.0 * 3.0);
    all("washer", &turn(&flat(&p), DVec3::ZERO, DVec3::Z, TAU).unwrap(), v, a);
    for ang in [0.5, 2.0, 4.0, 6.0, -1.0, -5.0] {
        let k = f64::abs(ang) / TAU;
        all(&format!("washer {ang}"), &turn(&flat(&p), DVec3::ZERO, DVec3::Z, ang).unwrap(), v * k, a * k + 36.0);
    }
    // A half disc on the axis is a ball, or a wedge of one.
    let f = Frame { o: DVec3::ZERO, x: -DVec3::Z, y: DVec3::X, z: -DVec3::Y };
    let h = vec![Piece { c: Curve::Circle { f, r: 5.0 }, a: 0.0, b: PI }, line(DVec3::new(0.0, 0.0, -5.0), DVec3::new(0.0, 0.0, 5.0))];
    let (v, a) = (4.0 / 3.0 * PI * 125.0, 100.0 * PI);
    all("ball", &turn(&flat(&h), DVec3::ZERO, DVec3::Z, TAU).unwrap(), v, a);
    for ang in [1.0, 4.0, -2.0] {
        let k = f64::abs(ang) / TAU;
        all(&format!("slice {ang}"), &turn(&flat(&h), DVec3::ZERO, DVec3::Z, ang).unwrap(), v * k, a * k + 25.0 * PI);
    }
    // A triangle on the axis: a cone, whole and cut.
    let t = poly(&[[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [0.0, 0.0, 8.0]]);
    let (v, a) = (PI * 36.0 * 8.0 / 3.0, PI * 36.0 + PI * 6.0 * 10.0);
    all("cone", &turn(&flat(&t), DVec3::ZERO, DVec3::Z, TAU).unwrap(), v, a);
    for ang in [1.0, 4.5, -3.0] {
        let k = f64::abs(ang) / TAU;
        all(&format!("cone {ang}"), &turn(&flat(&t), DVec3::ZERO, DVec3::Z, ang).unwrap(), v * k, a * k + 48.0);
    }
    // A circle off the axis.
    let c = [circle(DVec3::new(10.0, 0.0, 0.0), DVec3::Y, 3.0)];
    all("ring", &turn(&flat(&c), DVec3::ZERO, DVec3::Z, TAU).unwrap(), 2.0 * PI * PI * 90.0, 4.0 * PI * PI * 30.0);
    for ang in [1.5, 5.0, -2.5] {
        let k = f64::abs(ang) / TAU;
        all(&format!("bend {ang}"), &turn(&flat(&c), DVec3::ZERO, DVec3::Z, ang).unwrap(), 2.0 * PI * PI * 90.0 * k, 4.0 * PI * PI * 30.0 * k + 18.0 * PI);
    }
}

#[test]
fn splines() {
    // A closed spline through points of a circle is nearly that circle.
    let p: Vec<DVec3> = (0..48).map(|i| Frame::WORLD.at(TAU * i as f64 / 48.0) * 7.0).collect();
    let s = Spline::through(&p, End::Periodic).unwrap();
    let (a, b) = s.range();
    let b = prism(&flat(&[Piece { c: Curve::Spline(s), a, b }]), DVec3::Z * 5.0);
    assert!(b.closed());
    assert!((b.volume() - PI * 49.0 * 5.0).abs() < 1e-2, "{}", b.volume());
    mesh_volume(&b, "spline");
    // A vase: a spline turned about the axis.
    let p: Vec<DVec3> = [(5.0, 0.0), (7.0, 4.0), (4.0, 9.0), (6.0, 14.0)].iter().map(|p| DVec3::new(p.0, 0.0, p.1)).collect();
    let s = Spline::through(&p, End::NotAKnot).unwrap();
    let (a, b) = s.range();
    let side = Curve::Spline(s);
    // Pappus by numbers.
    let v: f64 = (0..4000).map(|i| { let e = side.eval(a + (b - a) * (i as f64 + 0.5) / 4000.0); PI * e[0].x * e[0].x * e[1].z * (b - a) / 4000.0 }).sum();
    let prof = [Piece { c: side, a, b }, line(DVec3::new(6.0, 0.0, 14.0), DVec3::new(0.0, 0.0, 14.0)), line(DVec3::new(0.0, 0.0, 14.0), DVec3::ZERO), line(DVec3::ZERO, DVec3::new(5.0, 0.0, 0.0))];
    for ang in [TAU, 2.0, 5.0] {
        let b = turn(&flat(&prof), DVec3::ZERO, DVec3::Z, ang).unwrap();
        assert!(b.closed());
        assert!((b.volume() - v * ang / TAU).abs() < 1e-3, "{} {}", b.volume(), v * ang / TAU);
        let m = mesh_volume(&b, "vase");
        assert!((m - b.volume()).abs() < 0.02 * b.volume());
    }
}

/// A hole that touches the outline in one point is a hole, whichever way its
/// curve runs, also where both are told edge by edge.
#[test]
fn a_hole_that_touches_the_outline() {
    let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let rim = |at: f64| vec![Edge::line(p(0.0, 0.0), p(30.0, 0.0)).unwrap(), Edge::line(p(30.0, 0.0), p(30.0, 20.0)).unwrap(), Edge::line(p(30.0, 20.0), p(at, 20.0)).unwrap(), Edge::line(p(at, 20.0), p(0.0, 20.0)).unwrap(), Edge::line(p(0.0, 20.0), p(0.0, 0.0)).unwrap()];
    for turn in [1.0, -1.0] {
        // Round (12, 14), beginning at (12, 20) on the outline.
        let h = Edge::circle(6.0, DVec3::Z * turn).unwrap();
        let at = h.start_point();
        let h = h.rotate(DVec3::ZERO, DVec3::Z, PI / 2.0 - at.y.atan2(at.x)).translate(p(12.0, 14.0));
        assert!(h.start_point().distance(p(12.0, 20.0)) < 1e-9);
        for k in 0..6 {
            let mut e = rim(12.0);
            e.insert(k, h.share());
            let s = Solid::extrude(&e, DVec3::Z * 5.0).unwrap();
            assert!((s.volume() - (600.0 - PI * 36.0) * 5.0).abs() < 1e-6, "{turn} {k}: {}", s.volume());
            assert!(s.is_valid());
            // And what is made with it goes on being so.
            let bar = Solid::cube(p(-5.0, 9.0) + DVec3::Z, DVec3::new(35.0, 25.0, 3.0));
            let (cut, both) = ((&s - &bar).build_vec().unwrap(), (&s * &bar).build_vec().unwrap());
            let v = |v: &[Solid]| v.iter().map(|s| s.volume()).sum::<f64>();
            assert!((v(&cut) + v(&both) - s.volume()).abs() < 1e-3, "{} {}", v(&cut), v(&both));
        }
    }
}
