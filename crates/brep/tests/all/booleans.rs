//! Join, cut and common of two bodies: against formulas where there are
//! any, and always against each other.

use crate::help::*;
use glam::DVec3;
use mendy_brep::boolean::*;
use mendy_brep::make::*;
use mendy_brep::math::*;
use mendy_brep::nurbs::{End, Spline};
use mendy_brep::topo::*;
use mendy_brep::Solid;

fn v3(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn cyl(o: DVec3, d: DVec3, r: f64) -> Body {
    cone(Frame::new(o, d), r, r, d.length())
}

fn op(a: &Body, b: &Body, o: Op, name: &str) -> Body {
    let m = combine(a, b, o).unwrap_or_else(|e| panic!("{name} {o:?}: {e}"));
    if !m.body.faces.is_empty() {
        let v = mesh_volume(&m.body, &format!("{name} {o:?}"));
        let w = m.body.volume();
        assert!((v - w).abs() < 0.03 * w.abs().max(1.0), "{name} {o:?}: triangles hold {v}, not {w}");
    }
    m.body
}

/// All three, which must add up, and points in and out of each. Gives the
/// volume of what is common.
fn trio(name: &str, a: &Body, b: &Body) -> f64 {
    let [j, c, k] = [Op::Join, Op::Cut, Op::Common].map(|o| op(a, b, o, name));
    let d = op(b, a, Op::Cut, name);
    let (va, vb) = (a.volume(), b.volume());
    let [vj, vc, vk, vd] = [&j, &c, &k, &d].map(|b| b.volume());
    let e = 1e-5 * (va + vb);
    assert!((vc + vk - va).abs() < e, "{name}: cut {vc} and common {vk} are not {va}");
    assert!((vd + vk - vb).abs() < e, "{name}: cut back {vd} and common {vk} are not {vb}");
    assert!((vj - va - vb + vk).abs() < e, "{name}: join {vj}, of {va} and {vb} with {vk} common");
    let x = a.bbox().join(b.bbox()).grow(0.5);
    let mut s = 1234567u64;
    let mut r = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 33) as f64 / (1u64 << 31) as f64
    };
    for _ in 0..150 {
        let p = x.lo + (x.hi - x.lo) * v3(r(), r(), r());
        let (ia, ib) = (a.at(p), b.at(p));
        if ia == Side::On || ib == Side::On {
            continue;
        }
        let (ia, ib) = (ia == Side::In, ib == Side::In);
        for (body, want, n) in [(&j, ia || ib, "join"), (&c, ia && !ib, "cut"), (&k, ia && ib, "common")] {
            assert_eq!(!body.faces.is_empty() && body.at(p) == Side::In, want, "{name} {n}: {p}");
        }
    }
    vk
}

fn near(name: &str, a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5 * b.abs().max(1.0), "{name}: {a} for {b}");
}

thread_local!(static FAILED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

/// All cases are tried before the test fails.
fn done() {
    assert_eq!(FAILED.with(|f| f.get()), 0, "some cases failed");
}

/// The same in several places and turns.
fn turns(name: &str, a: &Body, b: &Body, common: Option<f64>) {
    for (i, t) in [Tr::translation(DVec3::ZERO), Tr::rotation(v3(1.0, 2.0, 3.0), v3(0.4, -0.3, 0.8), 0.9), Tr::mirroring(v3(0.5, 0.0, 0.0), v3(1.0, 0.3, 0.2))].iter().enumerate() {
        let r = std::panic::catch_unwind(|| {
            let k = trio(&format!("{name} {i}"), &a.map(t, false), &b.map(t, false));
            if let Some(c) = common {
                near(name, k, c);
            }
        });
        if r.is_err() {
            FAILED.with(|f| f.set(f.get() + 1));
        }
    }
}

#[test]
fn blocks() {
    let a = block(DVec3::ZERO, v3(10.0, 10.0, 10.0));
    turns("corner", &a, &block(v3(5.0, 6.0, 7.0), v3(15.0, 15.0, 15.0)), Some(60.0));
    turns("through", &a, &block(v3(3.0, 3.0, -5.0), v3(6.0, 7.0, 15.0)), Some(120.0));
    turns("inside", &a, &block(v3(3.0, 3.0, 3.0), v3(6.0, 7.0, 8.0)), Some(60.0));
    turns("apart", &a, &block(v3(30.0, 3.0, 3.0), v3(36.0, 7.0, 8.0)), Some(0.0));
    // Faces in the same plane.
    turns("flush", &a, &block(v3(3.0, 3.0, 0.0), v3(6.0, 7.0, 10.0)), Some(120.0));
    turns("flush one", &a, &block(v3(3.0, 3.0, 4.0), v3(6.0, 7.0, 10.0)), Some(72.0));
    turns("flush side", &a, &block(v3(0.0, 2.0, 2.0), v3(4.0, 10.0, 6.0)), Some(128.0));
    turns("same", &a, &a.clone(), Some(1000.0));
    turns("half", &a, &block(DVec3::ZERO, v3(10.0, 10.0, 4.0)), Some(400.0));
    turns("on top", &a, &block(v3(2.0, 2.0, 10.0), v3(5.0, 5.0, 14.0)), Some(0.0));
    turns("beside", &a, &block(v3(10.0, 0.0, 0.0), v3(15.0, 10.0, 10.0)), Some(0.0));
    let t = Tr::rotation(v3(5.0, 5.0, 5.0), v3(1.0, 1.0, 1.0), 1.0);
    turns("askew", &a, &a.map(&t, false), None);
    let t = Tr::rotation(v3(5.0, 5.0, 5.0), DVec3::Z, PI / 4.0);
    turns("star", &a, &a.map(&t, false), Some(1000.0 * 2.0 * (2f64.sqrt() - 1.0)));
    done();
}

#[test]
fn round_holes() {
    let a = block(DVec3::ZERO, v3(20.0, 20.0, 10.0));
    turns("hole", &a, &cyl(v3(10.0, 10.0, -5.0), v3(0.0, 0.0, 20.0), 4.0), Some(PI * 160.0));
    turns("blind", &a, &cyl(v3(10.0, 10.0, 4.0), v3(0.0, 0.0, 20.0), 4.0), Some(PI * 96.0));
    turns("boss", &a, &cyl(v3(10.0, 10.0, 10.0), v3(0.0, 0.0, 5.0), 4.0), Some(0.0));
    turns("flush", &a, &cyl(v3(10.0, 10.0, 0.0), v3(0.0, 0.0, 10.0), 4.0), Some(PI * 160.0));
    turns("notch", &a, &cyl(v3(0.0, 10.0, -1.0), v3(0.0, 0.0, 12.0), 4.0), Some(PI * 80.0));
    turns("corner", &a, &cyl(v3(0.0, 0.0, -1.0), v3(0.0, 0.0, 12.0), 4.0), Some(PI * 40.0));
    turns("slant", &a, &cyl(v3(4.0, 10.0, -5.0), v3(10.0, 0.0, 20.0), 3.0), None);
    turns("countersink", &a, &cone(Frame::new(v3(10.0, 10.0, 10.0), -DVec3::Z), 6.0, 0.0, 6.0), Some(PI * 72.0));
    turns("cone across", &a, &cone(Frame::new(v3(-5.0, 10.0, 8.0), DVec3::X), 6.0, 2.0, 30.0), None);
    turns("ball in", &a, &sphere(v3(10.0, 10.0, 10.0), 6.0), Some(2.0 / 3.0 * PI * 216.0));
    turns("ball corner", &a, &sphere(v3(20.0, 20.0, 10.0), 6.0), Some(PI * 216.0 / 6.0));
    turns("ball off", &a, &sphere(v3(19.0, 18.0, 8.0), 6.0), None);
    done();
}

#[test]
fn rings_in_blocks() {
    let a = block(DVec3::ZERO, v3(20.0, 20.0, 10.0));
    turns("ring in", &a, &torus(Frame::new(v3(10.0, 10.0, 10.0), DVec3::Z), 6.0, 2.0), Some(PI * PI * 2.0 * 6.0 * 2.0));
    turns("ring across", &a, &torus(Frame::new(v3(10.0, 10.0, 10.0), v3(0.3, 0.2, 1.0)), 7.0, 2.0), None);
    done();
}

#[test]
fn round_on_round() {
    let a = cyl(v3(0.0, 0.0, -10.0), v3(0.0, 0.0, 20.0), 5.0);
    turns("equal", &a, &cyl(v3(-10.0, 0.0, 0.0), v3(20.0, 0.0, 0.0), 5.0), Some(16.0 / 3.0 * 125.0));
    turns("cross", &a, &cyl(v3(-10.0, 0.0, 0.0), v3(20.0, 0.0, 0.0), 3.0), None);
    turns("off centre", &a, &cyl(v3(-10.0, 3.0, 0.0), v3(20.0, 0.0, 0.0), 3.0), None);
    turns("askew", &a, &cyl(v3(-10.0, 1.0, -4.0), v3(20.0, 2.0, 9.0), 3.0), None);
    turns("to the middle", &a, &cyl(v3(0.0, 0.0, 0.0), v3(20.0, 0.0, 0.0), 3.0), None);
    turns("beside", &a, &cyl(v3(6.0, 0.0, -10.0), v3(0.0, 0.0, 20.0), 5.0), None);
    turns("coaxial", &a, &cyl(v3(0.0, 0.0, -12.0), v3(0.0, 0.0, 30.0), 3.0), Some(PI * 180.0));
    turns("one in line", &a, &cyl(v3(0.0, 0.0, 5.0), v3(0.0, 0.0, 30.0), 5.0), Some(PI * 125.0));
    done();
}

#[test]
fn balls_and_cones() {
    let a = cyl(v3(0.0, 0.0, -10.0), v3(0.0, 0.0, 20.0), 5.0);
    turns("ball on rod", &a, &sphere(DVec3::ZERO, 7.0), None);
    turns("balls", &sphere(DVec3::ZERO, 5.0), &sphere(v3(6.0, 0.0, 0.0), 5.0), Some(PI * (4.0 * 5.0 + 6.0) * 16.0 / 12.0));
    turns("ball and cone", &sphere(DVec3::ZERO, 5.0), &cone(Frame::new(v3(1.0, 0.5, -8.0), DVec3::Z), 4.0, 1.0, 16.0), None);
    turns("cones", &cone(Frame::new(DVec3::ZERO, DVec3::Z), 6.0, 2.0, 12.0), &cone(Frame::new(v3(-8.0, 1.0, 5.0), DVec3::X), 3.0, 1.0, 16.0), None);
    done();
}

#[test]
fn rings() {
    turns("ring and rod", &torus(Frame::WORLD, 10.0, 3.0), &cyl(v3(10.0, 0.5, -6.0), v3(0.0, 0.0, 12.0), 2.0), None);
    turns("ring and ball", &torus(Frame::WORLD, 10.0, 3.0), &sphere(v3(10.0, 0.0, 1.0), 4.0), None);
    turns("rings", &torus(Frame::WORLD, 10.0, 2.0), &torus(Frame::new(v3(10.0, 0.0, 0.0), DVec3::Y), 10.0, 2.0), None);
    done();
}

/// Volume and area of a tube wider than its ring, from below (with the dimple
/// it has on its axis left out) to this angle round the tube.
fn wide(r: f64, t: f64, to: f64) -> (f64, f64) {
    let from = -(-r / t).acos();
    let n = 400_000;
    let d = (to - from) / n as f64;
    (0..n).map(|i| from + (i as f64 + 0.5) * d).fold((0.0, 0.0), |(vol, area), v| {
        let rho = r + t * v.cos();
        (vol + PI * rho * rho * t * v.cos() * d, area + TAU * rho * t * d)
    })
}

/// A ring whose tube goes over its axis has two points there, as a ball has:
/// the domes of many caps are made so.
#[test]
fn rings_wider_than_they_go_round() {
    for (r, t) in [(1.3f64, 32.0f64), (3.0, 5.0), (4.9, 5.0)] {
        let a = torus(Frame::WORLD, r, t);
        let top: f64 = (t * t - r * r).sqrt();
        let (vol, area) = wide(r, t, (-r / t).acos());
        check(&format!("wide ring {r} {t}"), &a, vol, area);
        assert_eq!(a.at(DVec3::ZERO), Side::In);
        assert_eq!(a.at(v3(0.0, 0.0, top + 0.01)), Side::Out);
        let b = a.bbox();
        assert!((b.hi.x - r - t).abs() < 1e-3 * t && (b.hi.z - t).abs() < 1e-2 * t, "{b:?}");
    }
    // A dome of it, with the point on the axis in it, or on its rim.
    let a = torus(Frame::WORLD, 1.3, 32.0);
    let slab = |lo: DVec3, hi: DVec3| Solid::cube(lo, hi).body().clone();
    let dome = op(&a, &slab(v3(-50.0, -50.0, -50.0), v3(50.0, 50.0, -30.0)), Op::Common, "dome");
    let half = op(&dome, &slab(v3(-50.0, 0.0, -50.0), v3(50.0, 50.0, 0.0)), Op::Common, "half a dome");
    near("half a dome", half.volume() * 2.0, dome.volume());
    let v = wide(1.3, 32.0, (-30.0f64 / 32.0).asin()).0;
    assert!((dome.volume() - v).abs() < 1e-5 * v, "{} for {v}", dome.volume());
    let quarter = op(&dome, &slab(v3(0.0, 0.0, -50.0), v3(50.0, 50.0, 0.0)), Op::Common, "quarter of a dome");
    near("quarter of a dome", quarter.volume() * 4.0, dome.volume());
    turns("wide ring and block", &a, &slab(v3(-40.0, -40.0, -40.0), v3(40.0, 40.0, -20.0)), None);
    turns("wide ring, halved", &torus(Frame::WORLD, 3.0, 5.0), &slab(v3(-40.0, 0.0, -40.0), v3(40.0, 40.0, 40.0)), None);
    turns("dome and rod beside the middle", &dome, &cyl(v3(0.0, -6.0, -40.0), v3(0.0, 0.0, 20.0), 3.0), None);
    turns("dome and rod over the middle", &dome, &cyl(v3(0.0, -1.0, -40.0), v3(0.0, 0.0, 20.0), 3.0), None);
    turns("half a dome and a rod", &half, &cyl(v3(0.0, 6.0, -40.0), v3(0.0, 0.0, 20.0), 3.0), None);
    done();
}

#[test]
fn splined() {
    let p: Vec<DVec3> = [(0.0, 0.0), (12.0, -2.0), (16.0, 8.0), (7.0, 12.0), (-3.0, 9.0)].iter().map(|p| v3(p.0, p.1, 0.0)).collect();
    let s = Spline::through(&p, End::Periodic).unwrap();
    let (a, b) = s.range();
    let k = prism(&flat(&[Piece { c: mendy_brep::curve::Curve::Spline(s), a, b }]), DVec3::Z * 10.0);
    turns("block", &k, &block(v3(5.0, 3.0, 4.0), v3(30.0, 30.0, 30.0)), None);
    turns("rod", &k, &cyl(v3(6.0, 5.0, -3.0), v3(0.0, 0.0, 20.0), 3.0), Some(PI * 90.0));
    turns("rod across", &k, &cyl(v3(-10.0, 5.0, 5.0), v3(40.0, 1.0, 0.0), 2.0), None);
    turns("ball", &k, &sphere(v3(16.0, 6.0, 10.0), 5.0), None);
    let t = Tr::rotation(v3(6.0, 5.0, 5.0), v3(0.0, 1.0, 0.1), 1.2);
    turns("itself", &k, &k.map(&t, false), None);
    done();
}

/// Put together from pieces, a body has no more faces than made at once.
#[test]
fn cleaned() {
    let a = block(DVec3::ZERO, v3(10.0, 10.0, 10.0));
    let count = |b: &Body, f: usize, e: usize, v: usize, vol: f64, name: &str| {
        let c = mendy_brep::clean::clean(b).0;
        sound(&c).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((c.faces.len(), c.edges().len(), c.verts().len()), (f, e, v), "{name}");
        near(name, c.volume(), vol);
        near(name, mesh_volume(&c, name) / vol, 1.0 + (mesh_volume(&c, name) / vol - 1.0).clamp(-0.03, 0.03));
    };
    let j = op(&a, &block(v3(10.0, 0.0, 0.0), v3(15.0, 10.0, 10.0)), Op::Join, "two blocks");
    count(&j, 6, 12, 8, 1500.0, "two blocks");
    let l = op(&a, &block(v3(0.0, 0.0, 10.0), v3(4.0, 10.0, 15.0)), Op::Join, "an L");
    count(&l, 8, 18, 12, 1200.0, "an L");
    let c = cyl(v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 10.0), 5.0);
    let d = op(&c, &cyl(v3(0.0, 0.0, 6.0), v3(0.0, 0.0, 10.0), 5.0), Op::Join, "two rods");
    count(&d, 3, 2, 2, PI * 400.0, "two rods");
    // A ball cut in two and put together again.
    let s = sphere(DVec3::ZERO, 5.0);
    let h = block(v3(-9.0, -9.0, 0.0), v3(9.0, 9.0, 9.0));
    let (x, y) = (op(&s, &h, Op::Cut, "half"), op(&s, &h, Op::Common, "half"));
    count(&op(&x, &y, Op::Join, "ball"), 1, 0, 0, PI * 500.0 / 3.0, "ball");
    // A rod in quarters.
    let q = |x: f64, y: f64| op(&c, &block(v3(x, y, -1.0), v3(x + 6.0, y + 6.0, 11.0)), Op::Common, "quarter");
    let p = [q(0.0, 0.0), q(-6.0, 0.0), q(-6.0, -6.0), q(0.0, -6.0)].into_iter().reduce(|a, b| op(&a, &b, Op::Join, "quarters")).unwrap();
    count(&p, 3, 2, 2, PI * 250.0, "quarters");
}

/// A face ten times as long as it is wide is no sliver: its hole stays in it.
#[test]
fn a_hole_through_a_long_bar() {
    let bar = block(v3(-50., -10., 0.), v3(50., 10., 10.));
    for long in [40., 500.] {
        for x in [0., 1.] {
            let r = op(&bar, &cyl(v3(x, long, 5.), v3(0., -2. * long, 0.), 2.), Op::Cut, "bar");
            let want = 20000. - std::f64::consts::PI * 4. * 20.;
            assert!((r.volume() - want).abs() < 1e-6, "{}", r.volume());
        }
    }
}
