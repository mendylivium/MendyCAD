//! Join, cut and common of two bodies: against formulas where there are
//! any, and always against each other.

use crate::help::*;
use glam::DVec3;
use mendy_brep::boolean::*;
use mendy_brep::make::*;
use mendy_brep::math::*;
use mendy_brep::nurbs::{End, Spline};
use mendy_brep::topo::*;
use mendy_brep::{BSplineEnd, Edge, ProfileOrient, Solid};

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

/// A wall that begins on the rim of a round hole and goes through the hole
/// for a little: it meets it twice, close together.
#[test]
fn a_wall_from_the_rim_of_a_hole() {
    let plate = op(&block(v3(-10.0, -10.0, 0.0), v3(30.0, 10.0, 6.0)), &cyl(v3(0.0, 0.0, -1.0), v3(0.0, 0.0, 8.0), 4.0), Op::Cut, "hole");
    for far in [3.0, 2.5, 3.6] {
        let p = [v3(0.0, -4.0, 5.0), v3(20.0, -far, 5.0), v3(20.0, far, 5.0), v3(0.0, 4.0, 5.0)];
        let e: Vec<_> = (0..4).map(|i| mendy_brep::Edge::line(p[i], p[(i + 1) % 4]).unwrap()).collect();
        let tool = Solid::extrude(&e, v3(0.0, 0.0, 3.0)).unwrap();
        trio("wall from a rim", &plate, tool.body());
    }
}

/// Long slots close together, more of them than a ray passes in doubt.
#[test]
fn between_many_slots() {
    let mut plate = block(v3(-350.0, 0.0, 0.0), v3(350.0, 400.0, 4.0));
    for i in 0..48 {
        plate = op(&plate, &block(v3(-310.0, 5.0 + 8.0 * i as f64, 2.0), v3(310.0, 8.0 + 8.0 * i as f64, 5.0)), Op::Cut, "slot");
    }
    let tool = block(v3(-5.0, 190.0, 1.0), v3(5.0, 201.0, 7.0));
    trio("between slots", &plate, &tool);
    trio("between slots, round", &plate, &cyl(v3(3.0, 197.0, -2.0), v3(0.0, 0.0, 9.0), 6.5));
}

/// Prisms into the end of a spring's wire, turned any way: what sticks out of
/// it is beside the first turn, not in it.
#[test]
fn into_the_end_of_a_coil() {
    use mendy_brep::{Edge, ProfileOrient};
    let path = [Edge::helix(15.0, 6.0, 12.0, DVec3::Z, DVec3::X).unwrap()];
    let lean = v3(0.0, 2.0 * PI * 15.0, 6.0).normalize();
    let coil = Solid::sweep(&[Edge::circle(1.8, lean).unwrap().translate(v3(15.0, 0.0, 0.0))], &path, ProfileOrient::Up(DVec3::Z)).unwrap();
    let f = Frame::new(v3(15.0, 0.0, 0.0), lean);
    for n in [3, 4, 6] {
        for turn in 0..7 {
            let p: Vec<DVec3> = (0..n).map(|i| (i as f64 * 2.0 * PI / n as f64 + turn as f64 * 0.26).sin_cos()).map(|(s, c)| f.o + f.x * c + f.y * s - f.z * 2.0).collect();
            let e: Vec<_> = (0..n).map(|i| Edge::line(p[i], p[(i + 1) % n]).unwrap()).collect();
            let tool = Solid::extrude(&e, f.z * 2.5).unwrap();
            let left = op(coil.body(), tool.body(), Op::Cut, "end of a coil").volume();
            let want = n as f64 * 0.5 * (2.0 * PI / n as f64).sin() * 0.5;
            assert!((coil.volume() - left - want).abs() < 1e-3, "{n} {turn}: {} not {want}", coil.volume() - left);
        }
    }
}

/// A hole that touches the rim of its plate: one loop that goes along the rim,
/// all the way round the hole and on.
#[test]
fn a_plate_with_a_hole_at_its_rim() {
    let p = |x: f64, y: f64| vert(v3(x, y, 0.0));
    let v = [p(-50.0, 10.0), p(-50.0, -15.0), p(50.0, -15.0), p(50.0, 10.0), p(0.0, 10.0), p(0.0, 10.0)];
    let line = |a: usize, b: usize| Co::new(&edge(mendy_brep::curve::Curve::Line { o: v[a].p, d: (v[b].p - v[a].p).normalize() }, 0.0, v[a].p.distance(v[b].p), v[a].clone(), v[b].clone()), true);
    let hole = edge(mendy_brep::curve::Curve::Circle { f: Frame { o: DVec3::ZERO, x: DVec3::Y, y: DVec3::X, z: DVec3::NEG_Z }, r: 10.0 }, 0.0, 2.0 * PI, v[4].clone(), v[5].clone());
    let base = face(mendy_brep::surf::Surf::Plane { f: Frame::new(DVec3::ZERO, DVec3::Z) }, false, vec![vec![line(0, 1), line(1, 2), line(2, 3), line(3, 4), Co::new(&hole, true), line(5, 0)]]);
    let plate = prism(&base, v3(0.0, 0.0, 16.0));
    near("the plate", plate.volume(), (2500.0 - PI * 100.0) * 16.0);
    // A great ball lies on one of its corners.
    let r = 625.0;
    let ball = sphere(v3(0.0, 0.0, 8.0 - r), r);
    let (a, b) = (op(&plate, &ball, Op::Common, "with a ball").volume(), op(&plate, &ball, Op::Cut, "less a ball").volume());
    near("both", a + b, plate.volume());
}

/// A drill whose tip ends on the wall of a bore, or a hair beside it: the
/// edge there turns sharply, and goes half round the cone in no time.
#[test]
fn drill_tip_on_a_wall() {
    let tube = op(&cyl(v3(0.0, 0.0, 0.0), DVec3::Z * 40.0, 8.0), &cyl(v3(0.0, 0.0, -1.0), DVec3::Z * 42.0, 6.0), Op::Cut, "tube");
    let whole = tube.volume();
    let mut last = 0.0;
    for off in [-1e-2, -1e-3, -3e-5, -8e-6, 0.0, 1e-7, 1e-6, 5e-6, 9e-6, 1.1e-5, 2e-5, 5e-5, 1e-4, 3e-4, 6e-4, 2.4e-3, 1e-2] {
        let (c, s) = (0.087f64.cos(), 0.087f64.sin());
        let at = v3((6.0 + off) * c, (6.0 + off) * s, 0.0);
        let tip = cone(Frame::new(at + DVec3::Z * 10.01, -DVec3::Z), 5.0, 0.0, 3.0043);
        let drill = op(&cyl(at + DVec3::Z * 10.0, DVec3::Z * 40.0, 5.0), &tip, Op::Join, "drill");
        let [a, b] = [Op::Cut, Op::Common].map(|o| op(&tube, &drill, o, &format!("tip {off}")).volume());
        assert!((a + b - whole).abs() < 2e-6 * whole, "{off}: {a} and {b} are not {whole}");
        assert!(last == 0.0 || (b - last).abs() < 1.0, "{off}: {b} after {last}");
        last = b;
    }
}

/// Are points all over `a` and `b` in what they have in common?
fn by_points(a: &Body, b: &Body, k: &Body, n: usize, name: &str) {
    let x = a.bbox().meet(b.bbox());
    let g = 1.2207440846057596f64;
    for i in 0..n {
        let i = i as f64 + 0.5;
        let p = x.lo + (x.hi - x.lo) * v3((i / g).fract(), (i / (g * g)).fract(), (i / (g * g * g)).fract());
        let (s, t) = (a.at(p), b.at(p));
        if s != Side::On && t != Side::On {
            assert_eq!(k.at(p) == Side::In, s == Side::In && t == Side::In, "{name}: {p}");
        }
    }
}

/// Coils through each other: each place where they cross has a closed curve
/// of its own, and none may be missed.
#[test]
fn coils_through_each_other() {
    let path = [Edge::helix(7.5, 6.0, 15.0, DVec3::Z, DVec3::X).unwrap()];
    let coil = Solid::sweep(&[Edge::circle(1.1, DVec3::Y).unwrap().translate(v3(7.5, 0.0, 0.0))], &path, ProfileOrient::Up(DVec3::Z)).unwrap();
    for (n, by) in [v3(0.0, 4.5, -1.5), v3(5.0, 1.0, 2.2), v3(-3.0, 7.0, 0.7)].into_iter().enumerate() {
        let other = coil.clone().translate(by);
        let k = op(coil.body(), other.body(), Op::Common, "coils");
        by_points(coil.body(), other.body(), &k, 4000, &format!("coils {n}"));
    }
}

/// Two bent tubes that share a straight stretch: where the one turns off, the
/// curve between them leaves its face across a rim that lies on the other.
#[test]
fn tubes_that_part() {
    let tube = |long: f64, r: f64| {
        let bend = torus(Frame { o: v3(0.0, long, 14.0), x: -DVec3::Z, y: DVec3::Y, z: DVec3::X }, 14.0, r);
        let quarter = op(&bend, Solid::cube(v3(-20.0, long, -10.0), v3(20.0, long + 40.0, 14.0)).body(), Op::Common, "elbow");
        let a = op(&cyl(DVec3::ZERO, DVec3::Y * long, r), &quarter, Op::Join, "tube");
        op(&a, &cyl(v3(0.0, long + 14.0, 14.0), DVec3::Z * 20.0, r), Op::Join, "tube")
    };
    for r in [1.0, 3.0] {
        let (a, b) = (tube(32.0, r), tube(44.0, r));
        trio("tubes", &a, &b);
        let k = op(&a, &b, Op::Common, "tubes");
        assert!(k.volume() > PI * r * r * 32.0);
        by_points(&a, &b, &k, 3000, "tubes");
    }
}

/// A thread of a wide ring through blocks on it: an edge that goes far past
/// one flank comes near the next turn of it.
#[test]
fn thread_through_blocks() {
    let wire = [v3(300.0, 0.0, 0.0), v3(316.0, 0.0, 9.0), v3(316.0, 0.0, -9.0)];
    let profile: Vec<Edge> = (0..3).map(|i| Edge::line(wire[i], wire[(i + 1) % 3]).unwrap()).collect();
    let thread = Solid::sweep(&profile, &[Edge::helix(300.0, 20.0, 60.0, DVec3::Z, DVec3::X).unwrap()], ProfileOrient::Up(DVec3::Z)).unwrap();
    for (i, turn) in [0.05f64, 1.1, 2.9, 4.4].into_iter().enumerate() {
        let block = Solid::cube(v3(290.0, -6.0, 5.0), v3(330.0, 6.0, 50.0)).rotate(DVec3::ZERO, DVec3::Z, turn);
        let k = op(block.body(), thread.body(), Op::Common, "thread");
        by_points(block.body(), thread.body(), &k, 500, &format!("thread {i}"));
    }
}

/// A pipe up, round a bend and on along x.
pub fn elbow(r: f64, up: f64, bend: f64, on: f64) -> Solid {
    let (a, m, b) = (DVec3::Z * up, DVec3::new(bend * (1.0 - 0.5f64.sqrt()), 0.0, up + bend * 0.5f64.sqrt()), DVec3::new(bend, 0.0, up + bend));
    let path = [Edge::line(DVec3::ZERO, a).unwrap(), Edge::arc_3pts(a, m, b).unwrap(), Edge::line(b, b + DVec3::X * on).unwrap()];
    Solid::sweep(&[Edge::circle(r, DVec3::Z).unwrap()], &path, ProfileOrient::Torsion).unwrap()
}

/// What two share and what both take up together are as much as the two.
fn adds_up(name: &str, a: &Solid, b: &Solid, off: f64) {
    let [j, c, m] = [Op::Join, Op::Cut, Op::Common].map(|op| combine(a.body(), b.body(), op).unwrap_or_else(|e| panic!("{name}: {e}")).body);
    assert!([&j, &c, &m].iter().all(|b| valid(b).is_ok()), "{name}");
    let (v, w) = (j.volume() + m.volume(), a.volume() + b.volume());
    assert!((v - w).abs() < off && (c.volume() + m.volume() - a.volume()).abs() < off, "{name}: {v}, not {w}");
}

/// A bar whose edge runs in the wall of a pipe and leaves it where the pipe
/// bends away: two curves set out from there all but on top of each other.
#[test]
fn an_edge_in_the_wall_of_a_pipe() {
    let bar = |x: f64, y: f64, w: f64, l: f64| {
        let p = [[x, y - w], [x + w, y], [x, y + w], [x - w, y]].map(|p| DVec3::new(p[0], p[1], -1.0));
        Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * l).unwrap()
    };
    let pipe = elbow(1.0, 20.0, 14.0, 17.0);
    for l in [15.0, 21.0, 25.0, 60.0] {
        adds_up(&format!("beside, {l} long"), &pipe, &bar(0.0, -1.0, 2.0, l), 1e-4);
    }
    adds_up("on the outside", &pipe, &bar(-1.0, 0.0, 1.0, 60.0), 1e-4);
}

/// A bend as tight as the pipe is thick: it touches itself in a point there.
#[test]
fn a_bend_no_wider_than_its_pipe() {
    let pipe = elbow(20.0, 20.0, 20.0, 50.0);
    adds_up("beside the point", &pipe, &Solid::cylinder(10.0, DVec3::Z * 60.0).translate(DVec3::new(15.0, 0.0, -10.0)), 0.02);
    adds_up("through it", &pipe, &Solid::cylinder(4.0, DVec3::Y * 60.0).translate(DVec3::new(20.0, -30.0, 20.0)), 0.02);
    adds_up("above it", &pipe, &Solid::cylinder(4.0, DVec3::Y * 60.0).translate(DVec3::new(20.0, -30.0, 27.0)), 0.02);
    // Another like it, that begins in the very place where this one touches
    // itself.
    for by in [DVec3::Z * 20.0, DVec3::Z * 40.0, DVec3::new(-20.0, 0.0, 20.0)] {
        adds_up(&format!("one more, {by} on"), &pipe, &elbow(20.0, 20.0, 20.0, 50.0).translate(by), 0.05);
    }
}

/// A rod within a pipe that touches its wall from inside all along, and leaves
/// it where the pipe bends away: the curve it leaves by begins and ends in the
/// place where they last touch.
#[test]
fn a_rod_along_the_inside_of_a_pipe() {
    let pipe = elbow(3.0, 20.0, 14.0, 17.0);
    for (x, y) in [(0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 0.0)] {
        for (from, long) in [(0.0, 60.0), (-5.0, 60.0), (3.0, 25.0)] {
            adds_up(&format!("at {x}, {y} from {from}"), &pipe, &Solid::cylinder(2.0, DVec3::Z * long).translate(DVec3::new(x, y, from)), 1e-3);
        }
    }
}

/// Three pipes with a bend as tight as they are thick, one beside the other:
/// the curves they part along end in places where one of them touches itself.
#[test]
fn three_tight_bends_side_by_side() {
    for by in [DVec3::Z * 20.0, DVec3::X * 20.0] {
        let one = elbow(20.0, 20.0, 20.0, 50.0);
        let two = (&one + &one.clone().translate(by)).build().unwrap();
        let last = one.clone().translate(by * 2.0);
        adds_up(&format!("the third, {by} on"), &two, &last, 0.1);
        adds_up(&format!("to the third, {by} on"), &last, &two, 0.1);
    }
}

/// Two bent pipes that lie in each other, one a little way beside the other:
/// their bends touch in places where the curves they part along cross.
#[test]
fn a_bent_pipe_in_another() {
    let pipe = |r: f64, up: f64| elbow(r, up, 14.0, 17.0);
    for (r, up) in [(3.0, 20.0), (3.0, 32.0), (2.0, 20.0), (2.0, 24.0)] {
        for by in [DVec3::Y * 4.0, DVec3::Y * 1.0, DVec3::X * 4.0, DVec3::Z * 4.0, DVec3::new(2.0, 0.0, 2.0), DVec3::new(2.0, 1.0, 0.0), DVec3::new(-2.0, 0.0, 12.0)] {
            adds_up(&format!("{r} thick, {up} up, {by} on"), &pipe(3.0, 20.0), &pipe(r, up).translate(by), 2e-3);
        }
    }
}

/// A blade beside its like, with struts that run into both: the holes of the
/// struts are in the side they go in by, not in the one round the bend.
#[test]
fn blades_with_struts() {
    let n = 40;
    let at = |i: usize| { let a = 2.0 * PI * i as f64 / n as f64; DVec3::new(9.0 * a.sin() * (1.2 + a.cos()), 0.0, 60.0 * a.cos() + 20.0 * a.cos() * a.cos()) };
    let rim: Vec<DVec3> = (0..n).map(at).collect();
    let blade = Solid::extrude(&[Edge::bspline(&rim, BSplineEnd::Periodic).unwrap()], DVec3::Y * 500.0).unwrap();
    let mut s = blade.clone();
    for y in [100.0, 400.0] {
        s = (&s + &Solid::cube(DVec3::new(-200.0, y, -20.0), DVec3::new(0.0, y + 12.0, 24.0))).build().unwrap();
    }
    for x in [-8.0, -20.0, 5.0] {
        adds_up(&format!("a blade {x} on"), &s, &blade.clone().translate(DVec3::X * x), 1.0);
    }
}
