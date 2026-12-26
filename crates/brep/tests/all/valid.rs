//! What a solid is: bodies put together by hand that only look closed are
//! not, and those that are stay so. And half-spaces that reach as far as
//! need be.

use glam::DVec3;
use mendy_brep::topo::Body;
use mendy_brep::Solid;

fn cube() -> Solid {
    Solid::cube(DVec3::ZERO, DVec3::ONE)
}

/// The faces of both in one body, as they are.
fn both(a: &Solid, b: &Solid) -> Solid {
    Body::new(a.body().faces.iter().chain(&b.body().faces).cloned().collect()).into()
}

fn volume(r: Result<Vec<Solid>, mendy_brep::Error>) -> f64 {
    r.unwrap().iter().map(Solid::volume).sum()
}

#[test]
fn faces_twice_or_shells_in_each_other_are_no_solid() {
    let a = cube();
    // The same faces twice: each edge used four times.
    let twice = both(&a, &a);
    assert!(twice.is_closed() && !twice.is_valid() && twice.fixed().is_err());
    // A copy right on it, and one half way into it: each edge used twice.
    // Mended, they are joined: never given back as they were.
    for (x, joined) in [(0.0, 1.0), (0.5, 1.5)] {
        let s = both(&a, &a.share().translate(DVec3::X * x));
        assert!(s.is_closed(), "{x}");
        assert!(!s.is_valid(), "shells {x} apart pass");
        let m = s.fixed().unwrap();
        assert!(m.iter().all(Solid::is_valid), "{x}");
        assert!((m.iter().map(Solid::volume).sum::<f64>() - joined).abs() < 1e-9, "{x}");
    }
    // The shell turned inside out within the other, not as a hollow.
    let small = Solid::cube(DVec3::splat(0.25), DVec3::splat(0.75));
    assert!(!both(&a, &small).is_valid(), "a second shell within, not hollow");
}

#[test]
fn true_solids_stay_valid() {
    let a = cube();
    assert!(a.is_valid());
    // Apart: two pieces of one body.
    assert!(both(&a, &a.share().translate(DVec3::X * 2.0)).is_valid());
    // A hollow within.
    let small = Solid::cube(DVec3::splat(0.25), DVec3::splat(0.75));
    let hollow = (&a - &small).build_vec().unwrap();
    assert_eq!(hollow.len(), 1);
    assert!((hollow[0].volume() - (1.0 - 0.125)).abs() < 1e-9);
    assert!(hollow[0].is_valid(), "a body with a hollow");
    // Round faces with a seam, and a ring.
    assert!(Solid::cylinder(1.0, DVec3::Z * 2.0).is_valid());
    assert!(Solid::sphere(1.0).is_valid());
    assert!(Solid::torus(3.0, 1.0, DVec3::Z).is_valid());
    // A ball within a ball: faces without edges.
    let ball = (&Solid::sphere(2.0) - &Solid::sphere(1.0)).build_vec().unwrap();
    assert!(ball.iter().all(Solid::is_valid), "a hollow ball");
    assert!(!both(&Solid::sphere(1.0), &Solid::sphere(1.0)).is_valid(), "a ball twice");
    // Two that touch along an edge only.
    let edge = (&a + &a.share().translate(DVec3::new(1.0, 1.0, 0.0))).build_vec().unwrap();
    assert!((edge.iter().map(Solid::volume).sum::<f64>() - 2.0).abs() < 1e-9);
    assert!(edge.iter().all(Solid::is_valid), "touching along an edge");
    // The join of two that overlap.
    let u = (&a + &a.share().translate(DVec3::X * 0.5)).build_vec().unwrap();
    assert!((volume(Ok(u.clone())) - 1.5).abs() < 1e-9);
    assert!(u.iter().all(Solid::is_valid));
}

#[test]
fn half_spaces_reach_as_far_as_need_be() {
    let a = cube();
    // (Where the cube is, the plane, which way is in it, how much of the cube is.)
    let cases = [
        (DVec3::new(30000.0, 0.0, 1.0), DVec3::ZERO, DVec3::Z, 1.0),
        (DVec3::new(-5e5, 3e5, -0.5), DVec3::ZERO, DVec3::Z, 0.5),
        (DVec3::new(0.0, 0.0, -0.5), DVec3::ZERO, -DVec3::Z, 0.5),
        (DVec3::new(0.0, 0.0, 2.0), DVec3::ZERO, -DVec3::Z, 0.0),
        (DVec3::ZERO, DVec3::Z, DVec3::Z, 0.0),
        (DVec3::ZERO, DVec3::ZERO, DVec3::Z, 1.0),
        (DVec3::splat(1e6), DVec3::new(1e6 + 0.5, 1e6, 1e6), DVec3::new(1.0, 1.0, 0.0), 0.875),
        (DVec3::ZERO, DVec3::splat(0.5), DVec3::ONE, 0.5),
    ];
    for (at, o, n, want) in cases {
        let b = a.share().translate(at);
        let h = Solid::half_space(o, n);
        let (inside, rest) = (volume((&b * &h).build_vec()), volume((&b - &h).build_vec()));
        assert!((inside - want).abs() < 1e-9, "{at} {o} {n}: {inside} for {want}");
        assert!((inside + rest - 1.0).abs() < 1e-9, "{at} {o} {n}: {inside} and {rest}");
    }
    // Moved along with it.
    let h = Solid::half_space(DVec3::ZERO, DVec3::Z).translate(DVec3::Z * 0.25);
    assert!((volume((&a * &h).build_vec()) - 0.75).abs() < 1e-9);
}
