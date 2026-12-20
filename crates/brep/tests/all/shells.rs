//! Walls within a body: against what is known to be left, where the walls run
//! into each other too.

use crate::random::mesh;
use glam::DVec3;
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
