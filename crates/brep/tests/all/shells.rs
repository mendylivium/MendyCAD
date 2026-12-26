//! Walls within a body: against what is known to be left, where the walls run
//! into each other too.

use crate::random::mesh;
use glam::DVec3;
use mendy_brep::topo::Side;
use mendy_brep::*;

fn block(a: [f64; 3], b: [f64; 3]) -> Solid {
    Solid::cube(DVec3::from_array(a), DVec3::from_array(b))
}

/// Shell it with the top open, which must leave so much hollow.
fn hollow(name: &str, s: &Solid, t: f64, want: f64) {
    let r = s.shell(-t, s.iter_face().filter(|f| (f.center().z - 20.0).abs() < 1e-6)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let got = s.volume() - r.volume();
    assert!((got - want).abs() < 1e-6 * want, "{name}: {got} for {want}");
    assert!((mesh(&r) - r.volume()).abs() < 1e-3 * r.volume(), "{name}: the triangles hold {}", mesh(&r));
}

fn slab() -> Solid {
    block([0., 0., 0.], [40., 40., 20.])
}

#[test]
fn a_pocket_near_the_floor() {
    let p = (&slab() - &block([10., 10., 3.], [30., 30., 25.])).build().unwrap();
    hollow("pocket", &p, 2., 18. * (36. * 36. - 24. * 24.));
}

#[test]
fn ribs_no_thicker_than_the_walls() {
    for (name, w, l) in [("rib", 3., 20.), ("post", 3., 3.), ("wide", 6., 20.)] {
        let r = (&slab() + &block([39., 10., 5.], [55., 10. + l, 5. + w])).build().unwrap();
        hollow(name, &r, 2., 36. * 36. * 18. + if w > 4. { (w - 4.) * (l - 4.) * 15. } else { 0. });
    }
}

#[test]
fn chamfers_lost_within_the_wall() {
    let b = slab();
    for c in [2., 3., 4.] {
        let upright = |e: &&Edge| {
            let q = e.approximation_segments(Default::default());
            (q[0] - *q.last().unwrap()).truncate().length() < 1e-9
        };
        let s = b.chamfer_edges(c, b.iter_edge().filter(upright)).unwrap();
        let k = (c - 2. * (2. - 2f64.sqrt())).max(0.);
        hollow(&format!("chamfer {c}"), &s, 2., 18. * (36. * 36. - 2. * k * k));
    }
}

#[test]
fn two_pockets_with_a_thin_wall_between() {
    let q = [5., 21.].iter().fold(slab(), |s, x| (&s - &block([*x, 5., 10.], [x + 13., 35., 25.])).build().unwrap());
    hollow("apart", &q, 1., 19. * 38. * 38. - 2. * 15. * 32. * 11.);
    hollow("as one", &q, 2., 18. * 36. * 36. - 33. * 34. * 12.);
}

/// Where the walls of a shell are thinner than asked or not there at all, by
/// points: nearer than `t` to a kept face and not in the wall.
fn thin(s: &Solid, m: &Solid, t: f64, open: &Face) -> usize {
    let (b, w) = (s.body(), m.body());
    let x = b.bbox();
    let n = 20000;
    (0..n).filter(|i| {
        let i = *i as f64 + 0.5;
        let p = x.lo + (x.hi - x.lo) * DVec3::new(i * 0.819_172_513_4 % 1.0, i * 0.671_043_606_7 % 1.0, i * 0.549_700_477_9 % 1.0);
        let under = || s.iter_face().any(|f| f.id() != open.id() && { let (q, n) = f.project(p); let d = q.distance(p); d < t * 0.99 && (q - p).normalize_or_zero().dot(n) > 0.9999 });
        b.at(p) == Side::In && w.at(p) == Side::Out && under()
    }).count()
}

/// A strap round a tank lies on its round corner: the air between them runs
/// out to nothing, and the walls end about the edge there.
#[test]
fn a_strap_round_a_corner() {
    let tank = { let c = Solid::cube(DVec3::ZERO, DVec3::new(100.0, 80.0, 60.0)); let e: Vec<Edge> = c.iter_edge().filter(|e| (e.start_point() - DVec3::new(0.0, 0.0, e.start_point().z)).length() < 1e-9 && (e.end_point() - DVec3::new(0.0, 0.0, e.end_point().z)).length() < 1e-9).map(|e| e.share()).collect(); c.fillet_edges(15.0, &e).unwrap() };
    let strap = Solid::cube(DVec3::new(-4.0, -4.0, 20.0), DVec3::new(100.0, 0.0, 40.0));
    let s = (&tank + &strap).build().unwrap();
    let open = s.iter_face().find(|f| (f.center() - DVec3::new(100.0, 40.0, 30.0)).length() < 5.0).unwrap();
    let m = s.shell(-5.0, [open]).unwrap();
    assert!(m.is_valid());
    assert_eq!(thin(&s, &m, 5.0, open), 0);
}

/// The top of a tooth is narrower than its walls are thick: it has one too.
#[test]
fn walls_at_the_tops_of_teeth() {
    let n = 12;
    let p: Vec<DVec3> = (0..n).flat_map(|i| [(20.0, -0.17), (30.0, -0.05), (30.0, 0.05), (20.0, 0.17)].map(|(r, a)| { let a = a + std::f64::consts::TAU * i as f64 / n as f64; DVec3::new(r * a.cos(), r * a.sin(), 0.0) })).collect();
    let s = Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * 18.0).unwrap();
    let open = s.iter_face().find(|f| (f.center() - DVec3::Z * 18.0).length() < 1e-6).unwrap();
    let m = s.shell(-1.0, [open]).unwrap();
    assert!(m.is_valid());
    assert_eq!(thin(&s, &m, 1.0, open), 0);
}

/// Two walls that meet just where the gap between them closes are one.
#[test]
fn a_gap_of_two_walls() {
    let c = |r: f64, a: f64, b: f64| Solid::cylinder(r, DVec3::Z * (b - a)).translate(DVec3::Z * a);
    // A drum with a hole in its lid, and a post under that as wide.
    let drum = (&(&c(50.0, 0.0, 40.0) - &c(45.0, 5.0, 35.0)).build().unwrap() - &c(20.0, 30.0, 45.0)).build().unwrap();
    let s = (&drum + &c(20.0, 0.0, 25.0)).build().unwrap();
    let open = s.iter_face().find(|f| (f.center() - DVec3::ZERO).length() < 1e-6).unwrap();
    let m = s.shell(5.0, [open]).unwrap();
    assert!(m.is_valid());
    // At that height only the ends of the two rooms are left: from 25 to 40,
    // and within 15; not what lies between them as well, twice.
    let area: f64 = m.iter_face().filter(|f| (f.center() - DVec3::Z * 30.0).length() < 1e-6).map(|f| f.area()).sum();
    let want = std::f64::consts::PI * (40.0 * 40.0 - 25.0 * 25.0 + 15.0 * 15.0);
    assert!((area - want).abs() < 1e-6 * want, "{area}, not {want}");
}

/// A pipe through a plate as wide as the plate goes on one side: what is left
/// of its underside are two faces that meet in a point. One is opened, the
/// other gets a wall.
#[test]
fn one_of_two_faces_that_meet_in_a_point() {
    let pipe = Solid::cylinder(32.0, DVec3::Z * 160.0).translate(DVec3::Z * -40.0);
    let plain = (&pipe + &block([-32.0, -30.0, 10.0], [-20.0, 30.0, 70.0])).build().unwrap();
    // With a slot in the top, which the walls close: it takes the other way.
    let slot = (&plain - &block([-10.0, -40.0, 100.0], [-7.0, 40.0, 130.0])).build().unwrap();
    for (s, y, t) in [(&plain, 1.0, 2.0), (&plain, -1.0, 2.0), (&plain, 1.0, -2.0), (&slot, 1.0, 2.0), (&slot, -1.0, 2.0)] {
        let under = s.iter_face().find(|f| (f.center().z - 10.0).abs() < 1e-6 && f.center().y * y > 0.0).unwrap();
        let m = s.shell(t, [under]).unwrap();
        assert!(m.is_valid());
        let at = |y: f64, z: f64| m.contains(DVec3::new(-26.0, y, z));
        if t > 0.0 {
            assert!(!at(27.0 * y, 9.0) && at(-27.0 * y, 9.0), "{y}: the wall is under the wrong one");
        } else {
            assert!(!at(27.0 * y, 10.5) && at(-27.0 * y, 10.5), "{y}: the wall is over the wrong one");
        }
    }
}

/// One of many narrow sides that turn only slightly from each other is opened:
/// the wall of the next one ends beside it, and does not run on under it.
#[test]
fn one_of_many_narrow_sides() {
    let n = 36;
    let round = |r: f64| (0..n).map(move |i| { let a = std::f64::consts::TAU * (i as f64 + 0.5) / n as f64; DVec3::new(r * a.cos(), r * a.sin(), 0.0) }).collect::<Vec<_>>();
    let plain = Solid::extrude(&Edge::polygon(&round(30.0)).unwrap(), DVec3::Z * 20.0).unwrap();
    // (With a rib on top that the walls fill, it takes the other way.)
    let ribbed = (&plain + &block([-10.0, -0.8, 15.0], [10.0, 0.8, 30.0])).build().unwrap();
    for s in [&plain, &ribbed] {
        let r = 30.0 * (std::f64::consts::PI / n as f64).cos();
        let open = s.iter_face().find(|f| (f.center() - DVec3::new(r, 0.0, 10.0)).length() < 1e-6).unwrap();
        let m = s.shell(-1.0, [open]).unwrap();
        assert!(m.is_valid());
        assert!(!m.contains(DVec3::new(r - 0.5, 0.0, 10.0)), "it is still shut");
        assert!(m.contains(DVec3::new((r - 0.5) * 0.5, (r - 0.5) * 0.75f64.sqrt(), 10.0)));
        assert_eq!(thin(s, &m, 1.0, open), 0);
    }
}

/// Half a ball out of the top of a block, shelled outward: what is left of the
/// ball between its walls opens through the new top, whichever face comes
/// first. (The two caps of a ball and the disc between have one rim.)
#[test]
fn a_dimple_stays_open() {
    let v = DVec3::new;
    let op = |a: &Solid, b: &Solid, o: boolean::Op| Solid::from(boolean::combine(a.body(), b.body(), o).unwrap().body);
    let s = op(&Solid::cube(v(-30.0, -30.0, -30.0), v(30.0, 30.0, 0.0)), &Solid::sphere(12.7), boolean::Op::Cut);
    let (r, t) = (12.7f64, 5.0f64);
    let low = r - t;
    // Of the smaller ball all that lies under the new top.
    let ball = std::f64::consts::PI * (low + t).powi(2) * (3.0 * low - (low + t)) / 3.0;
    let half = 2.0 / 3.0 * std::f64::consts::PI * r.powi(3);
    let want = 70.0 * 70.0 * 35.0 - ball - (60.0 * 60.0 * 30.0 - half);
    let n = s.body().faces.len();
    for k in 0..n {
        for back in [false, true] {
            let mut f: Vec<_> = (0..n).map(|i| s.body().faces[(i + k) % n].clone()).collect();
            if back {
                f.reverse();
            }
            let b = Solid::from(topo::Body::new(f));
            let open: Vec<&Face> = b.iter_face().filter(|f| f.center().z < -29.9).collect();
            let m = b.shell(t, open).unwrap();
            assert!(m.is_valid() && (m.volume() - want).abs() < 1e-6 * want, "{k} {back}: {} and not {want}", m.volume());
        }
    }
}

/// A thin sheet with a flange bent up along one side, its large flat face
/// open: the wall beside that ends in its plane where the bend falls away from
/// it, and the sheet itself is what is hollow.
#[test]
fn a_flanged_sheet_is_hollow() {
    let p = |x: f64, z: f64| DVec3::new(x, 0.0, z);
    // Its outline: 1 thick, bent round 1 inside and 2 outside.
    let at = |r: f64, a: f64| p(-r * a.sin(), 2.0 - r * a.cos());
    let mid = std::f64::consts::FRAC_PI_4;
    let end = std::f64::consts::FRAC_PI_2;
    let e = [Edge::line(p(100.0, 0.0), p(0.0, 0.0)), Edge::arc_3pts(at(2.0, 0.0), at(2.0, mid), at(2.0, end)), Edge::line(p(-2.0, 2.0), p(-2.0, 25.0)), Edge::line(p(-2.0, 25.0), p(-1.0, 25.0)), Edge::line(p(-1.0, 25.0), p(-1.0, 2.0)), Edge::arc_3pts(at(1.0, end), at(1.0, mid), at(1.0, 0.0)), Edge::line(p(0.0, 1.0), p(100.0, 1.0)), Edge::line(p(100.0, 1.0), p(100.0, 0.0))].map(|e| e.unwrap());
    let s = Solid::extrude(&e, DVec3::Y * 80.0).unwrap();
    for t in [2.0, 5.0] {
        let open = s.iter_face().find(|f| f.center().z.abs() < 1e-9).unwrap();
        let m = s.shell(t, [open]).unwrap();
        assert!(m.is_valid());
        for i in 0..4000 {
            let r = |k: u64| ((i as f64 + 0.5) * [0.7548776662466927, 0.5698402909980532, 0.8191725133961645][k as usize]).fract();
            let q = DVec3::new(-2.0 - t + (103.0 + 2.0 * t) * r(0), -t + (80.0 + 2.0 * t) * r(1), -t + (26.0 + 2.0 * t) * r(2));
            assert!(!(s.contains(q) && m.contains(q)), "{t}: the sheet itself is not hollow at {q}");
            // Straight under the open face there is no wall.
            let under = q.z < -1e-3 && q.x > 3.0 && q.x < 100.0 && q.y > 0.0 && q.y < 80.0;
            assert!(!(under && m.contains(q)), "{t}: it is shut at {q}");
        }
    }
}
