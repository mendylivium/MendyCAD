//! Lofts and sweeps, against what can be worked out by hand.

use crate::help::mesh_volume;
use mendy_brep::*;

/// It closes, and its triangles hold as much as it.
fn whole(name: &str, s: &Solid) {
    assert!(s.is_valid(), "{name}: not sound, volume {}", s.volume());
    let v = mesh_volume(s.body(), name);
    assert!((v - s.volume()).abs() < 0.02 * s.volume(), "{name}: triangles hold {v}, not {}", s.volume());
}

fn square(a: f64, z: f64) -> Vec<Edge> {
    let p = [(-a, -a), (a, -a), (a, a), (-a, a)].map(|p| DVec3::new(p.0, p.1, z));
    Edge::polygon(&p).unwrap()
}
fn ring(r: f64, z: f64) -> Vec<Edge> {
    vec![Edge::circle(r, DVec3::Z).unwrap().translate(DVec3::Z * z)]
}
/// A closed wave about a circle, in `n` spline pieces.
fn wave(r: f64, z: f64, n: usize) -> Vec<Edge> {
    let p: Vec<DVec3> = (0..64).map(|i| { let t = i as f64 / 64.0 * std::f64::consts::TAU; let r = r * (1.0 + 0.15 * (3.0 * t).cos()); DVec3::new(r * t.cos(), r * t.sin(), z) }).collect();
    if n == 1 {
        return vec![Edge::bspline(&p, BSplineEnd::Periodic).unwrap()];
    }
    let m = 64 / n;
    (0..n).map(|k| Edge::bspline(&(k * m..=(k + 1) * m).map(|i| p[i % 64]).collect::<Vec<_>>(), BSplineEnd::NotAKnot).unwrap()).collect()
}
fn check(name: &str, s: Result<Solid, Error>, volume: f64, off: f64, faces: usize) {
    let s = s.unwrap_or_else(|e| panic!("{name}: {e}"));
    whole(name, &s);
    assert!((s.volume() - volume).abs() <= off, "{name}: {} not {volume}", s.volume());
    assert_eq!(s.iter_face().count(), faces, "{name}");
}

#[test]
fn lofts() {
    let pi = std::f64::consts::PI;
    let two = |a: &[Edge], b: &[Edge], ruled| Solid::loft([a.iter(), b.iter()], ruled);
    let cut = |a: f64, b: f64, h: f64| h / 3.0 * (a * a + a * b + b * b);
    check("frustum", two(&square(5.0, 0.0), &square(3.0, 8.0), true), cut(10.0, 6.0, 8.0), 1e-9, 6);
    check("frustum, smooth", two(&square(5.0, 0.0), &square(3.0, 8.0), false), cut(10.0, 6.0, 8.0), 1e-9, 6);
    check("cone", two(&ring(5.0, 0.0), &ring(3.0, 8.0), true), pi * cut(5.0, 3.0, 8.0), 1e-9, 3);
    check("cylinder", two(&ring(5.0, 0.0), &ring(5.0, 8.0), false), pi * 200.0, 1e-9, 3);
    // Run the other way, and begun elsewhere.
    let mut s = square(3.0, 8.0);
    s.reverse();
    s.rotate_left(1);
    check("frustum, against", two(&square(5.0, 0.0), &s, true), cut(10.0, 6.0, 8.0), 1e-9, 6);
    let turned: Vec<Edge> = ring(3.0, 8.0).into_iter().map(|e| e.rotate(DVec3::ZERO, DVec3::X, pi).translate(DVec3::Z * 16.0).rotate(DVec3::ZERO, DVec3::Z, 1.0)).collect();
    check("cone, against", two(&ring(5.0, 0.0), &turned, true), pi * cut(5.0, 3.0, 8.0), 1e-7, 3);
    // Square to round: a mean of both for small steps.
    let s = two(&square(5.0, 0.0), &ring(5.0, 10.0), true).unwrap();
    whole("square to round", &s);
    assert!(s.volume() > pi * 250.0 && s.volume() < 1000.0, "{}", s.volume());
    assert_eq!(s.iter_face().count(), 6);
    // Three: straight, and smooth through a waist.
    let three = |ruled| Solid::loft([square(5.0, 0.0).iter(), square(3.0, 8.0).iter(), square(5.0, 16.0).iter()], ruled);
    check("waist", three(true), 2.0 * cut(10.0, 6.0, 8.0), 1e-9, 10);
    // Sides that are parabolas: 10 - 4 u (2 - u).
    let w: f64 = (0..4000).map(|i| { let u = (i as f64 + 0.5) / 2000.0; (10.0 - 4.0 * u * (2.0 - u)).powi(2) * 8.0 / 2000.0 }).sum();
    check("smooth waist", three(false), w, 1e-3, 6);
    let r = Solid::loft([ring(5.0, 0.0).iter(), ring(3.0, 8.0).iter(), ring(5.0, 16.0).iter()], false);
    check("smooth round waist", r, w * pi / 4.0, 1e-3, 3);
    // Points.
    check("pyramid", Solid::loft_tips(&[square(5.0, 0.0)], true, None, Some(DVec3::Z * 9.0)), 300.0, 1e-9, 5);
    check("tip", Solid::loft_tips(&[ring(5.0, 0.0)], true, None, Some(DVec3::Z * 9.0)), pi * 75.0, 1e-9, 2);
    check("tip first", Solid::loft_tips(&[ring(5.0, 0.0)], false, Some(DVec3::Z * 9.0), None), pi * 75.0, 1e-9, 2);
    check("two tips", Solid::loft_tips(&[ring(5.0, 0.0)], true, Some(DVec3::Z * -9.0), Some(DVec3::Z * 9.0)), pi * 150.0, 1e-9, 2);
    let s = Solid::loft_tips(&[ring(5.0, 0.0)], false, Some(DVec3::Z * -9.0), Some(DVec3::Z * 9.0)).unwrap();
    whole("spindle", &s);
    assert!(s.volume() > pi * 150.0 && s.volume() < pi * 450.0, "{}", s.volume());
    // Waves: the area goes with the square of the size.
    let a = { let s = two(&wave(5.0, 0.0, 4), &wave(5.0, 1.0, 4), true).unwrap(); s.volume() };
    for n in [1, 4] {
        check("wave", two(&wave(5.0, 0.0, n), &wave(3.0, 8.0, n), false), a * 8.0 * (1.0 + 0.6 + 0.36) / 3.0, 0.02, n + 2);
        let v = Solid::loft((0..6).map(|i| wave(5.0 - 0.4 * i as f64, 1.6 * i as f64, n)).collect::<Vec<_>>().iter(), false);
        check("waves", v, a * 8.0 * (1.0 + 0.6 + 0.36) / 3.0, 0.02, n + 2);
    }
    // Walls.
    let wall = |closed| Solid::thin_loft(&[square(5.0, 0.0), square(3.0, 8.0)], &[square(4.0, if closed { 1.0 } else { 0.0 }), square(2.0, if closed { 7.0 } else { 8.0 })], true, closed);
    check("open wall", wall(false), cut(10.0, 6.0, 8.0) - cut(8.0, 4.0, 8.0), 1e-9, 10);
    check("closed wall", wall(true), cut(10.0, 6.0, 8.0) - cut(8.0, 4.0, 6.0), 1e-9, 12);
    // Surfaces.
    let l = |y: f64, z: f64| vec![Edge::line(DVec3::new(0.0, y, z), DVec3::new(4.0, y, z)).unwrap()];
    let s = Solid::surf_loft(&[l(0.0, 0.0), l(3.0, 4.0)], false).unwrap();
    assert!((s[0].area() - 20.0).abs() < 1e-9 && s[0].iter_face().count() == 1);
    // What cannot be.
    assert!(two(&square(5.0, 0.0), &square(5.0, 0.0), true).is_err());
    assert!(Solid::loft([square(5.0, 0.0).iter()], true).is_err());
}

#[test]
fn sweeps() {
    let pi = std::f64::consts::PI;
    let v = DVec3::new;
    let line = |a: DVec3, b: DVec3| Edge::line(a, b).unwrap();
    let up = ProfileOrient::Up(DVec3::Y);
    // A square and a tube along the path's start, which goes up z.
    let sq = square(1.0, 0.0);
    let pipe = ring(1.0, 0.0);
    let l = [line(DVec3::ZERO, v(0.0, 0.0, 10.0))];
    check("straight", Solid::sweep(&sq, &l, up), 40.0, 1e-9, 6);
    check("straight pipe", Solid::sweep(&pipe, &l, up), 10.0 * pi, 1e-9, 3);
    // Round an arc in the xz plane.
    let bend = |r: f64, a: f64| Edge::arc_3pts(v(0.0, 0.0, 10.0), v(r - r * (a / 2.0).cos(), 0.0, 10.0 + r * (a / 2.0).sin()), v(r - r * a.cos(), 0.0, 10.0 + r * a.sin())).unwrap();
    let arc = bend(5.0, pi / 2.0);
    let on = line(v(5.0, 0.0, 15.0), v(12.0, 0.0, 15.0));
    let long = 17.0 + 2.5 * pi;
    for (name, o) in [("up", up), ("with", ProfileOrient::Torsion)] {
        check(name, Solid::sweep(&sq, [&l[0], &arc, &on], o), 4.0 * long, 1e-9, 14);
        check(name, Solid::sweep(&pipe, [&l[0], &arc, &on], o), pi * long, 1e-9, 5);
    }
    // Corners between lines: mitres keep the length of the middle.
    let a = line(v(0.0, 0.0, 10.0), v(7.0, 0.0, 10.0));
    let b = line(v(7.0, 0.0, 10.0), v(7.0, 5.0, 3.0));
    check("corner", Solid::sweep(&sq, [&l[0], &a], up), 4.0 * 17.0, 1e-9, 10);
    check("pipe corner", Solid::sweep(&pipe, [&l[0], &a], up), pi * 17.0, 1e-7, 4);
    check("corners in space", Solid::sweep(&pipe, [&l[0], &a, &b], ProfileOrient::Torsion), pi * (17.0 + 74f64.sqrt()), 1e-7, 5);
    // A corner beside an arc.
    let c = line(v(5.0, 0.0, 15.0), v(5.0, 0.0, 22.0));
    let s = Solid::sweep(&sq, [&l[0], &arc, &c], up).unwrap();
    whole("arc and corner", &s);
    assert!((s.volume() - 4.0 * long).abs() < 0.5, "{}", s.volume());
    // All round: a frame and a ring.
    let p = [v(0.0, 0.0, -5.0), v(0.0, 0.0, 5.0), v(8.0, 0.0, 5.0), v(8.0, 0.0, -5.0)];
    let mut e = Edge::polygon(&p).unwrap();
    let small = |p: &[Edge]| p.iter().map(|e| e.clone().scale(DVec3::ZERO, 0.5).translate(DVec3::Z * -5.0)).collect::<Vec<_>>();
    check("frame", Solid::sweep(&small(&sq), &e, up), 36.0, 1e-9, 16);
    let round = [Edge::circle(6.0, DVec3::Y).unwrap()];
    let at = round[0].start_point();
    let t = round[0].start_tangent();
    let there = |p: &[Edge]| p.iter().map(|e| e.clone().rotate(DVec3::ZERO, DVec3::Z.cross(t).normalize_or(DVec3::X), DVec3::Z.angle_between(t)).translate(at)).collect::<Vec<_>>();
    check("ring", Solid::sweep(&there(&pipe), &round, up), 12.0 * pi * pi, 1e-7, 1);
    e.truncate(3);
    // A screw: the area of the profile in the axis' plane, gone round.
    let coil = [Edge::helix(6.0, 4.0, 4.0, DVec3::Z, DVec3::X).unwrap(), Edge::helix(6.0, 4.0, 2.0, DVec3::Z, DVec3::X).unwrap().translate(DVec3::Z * 4.0)];
    let tri = Edge::polygon(&[v(5.0, 0.0, -0.9), v(7.0, 0.0, 0.0), v(5.0, 0.0, 0.9)]).unwrap();
    // Its middle is at 5 2/3 from the axis.
    let tv = 1.8 * 2.0 * pi * (17.0 / 3.0) * 1.5;
    check("thread", Solid::sweep(&tri, &coil, ProfileOrient::Up(DVec3::Z)), tv, 1e-3, 8);
    let wire = ring(0.8, 0.0).into_iter().map(|e| e.rotate(DVec3::ZERO, DVec3::X, pi / 2.0).translate(v(6.0, 0.0, 0.0))).collect::<Vec<_>>();
    check("spring", Solid::sweep(&wire, &coil, ProfileOrient::Up(DVec3::Z)), pi * 0.64 * 2.0 * pi * 6.0 * 1.5, 1e-3, 4);
    // Along a spline in space: as long as that is, if it goes square to it.
    let c = Edge::bspline(&[DVec3::ZERO, v(1.0, 2.0, 8.0), v(6.0, 3.0, 14.0), v(12.0, -2.0, 16.0)], BSplineEnd::NotAKnot).unwrap();
    let t = c.start_tangent();
    let there = |p: &[Edge]| p.iter().map(|e| e.clone().rotate(DVec3::ZERO, DVec3::Z.cross(t).normalize(), DVec3::Z.angle_between(t))).collect::<Vec<_>>();
    check("hose", Solid::sweep(&there(&pipe), [&c], ProfileOrient::Torsion), pi * c.length(), 1e-3, 3);
    check("square hose", Solid::sweep(&there(&sq), [&c], ProfileOrient::Torsion), 4.0 * c.length(), 1e-3, 6);
    // Round a closed spline that is not flat.
    let p: Vec<DVec3> = (0..12).map(|i| { let a = i as f64 / 6.0 * pi; v(10.0 * a.cos(), 8.0 * a.sin(), 2.0 * (2.0 * a).sin()) }).collect();
    let c = Edge::bspline(&p, BSplineEnd::Periodic).unwrap();
    let (o, t) = (c.start_point(), c.start_tangent());
    let there = |p: &[Edge]| p.iter().map(|e| e.clone().rotate(DVec3::ZERO, DVec3::Z.cross(t).normalize(), DVec3::Z.angle_between(t)).translate(o)).collect::<Vec<_>>();
    check("closed hose", Solid::sweep(&there(&sq), [&c], ProfileOrient::Torsion), 4.0 * c.length(), 1e-2, 8);
    check("closed pipe", Solid::sweep(&there(&pipe), [&c], ProfileOrient::Torsion), pi * c.length(), 1e-2, 2);
    // Surfaces.
    let one = [line(v(-1.0, 0.0, 0.0), v(1.0, 0.0, 0.0))];
    let s = Solid::surf_sweep(&one, [&l[0], &arc, &on], DVec3::Y).unwrap();
    assert!((s[0].area() - 2.0 * long).abs() < 1e-9 && s[0].iter_face().count() == 3 && !s[0].is_closed());
    let s = Solid::extrude_surface([&one[0]], v(0.0, 3.0, 4.0)).unwrap();
    assert!((s[0].area() - 10.0).abs() < 1e-9);
    let s = Solid::surf_revolve([&line(v(2.0, 0.0, 0.0), v(5.0, 0.0, 4.0))], DVec3::ZERO, DVec3::Z, pi).unwrap();
    assert!((s[0].area() - pi * 3.5 * 5.0).abs() < 1e-9);
    let s = Solid::surf_revolve([&line(v(2.0, 0.0, 0.0), v(5.0, 0.0, 4.0))], DVec3::ZERO, DVec3::Z, 2.0 * pi).unwrap();
    assert!((s[0].area() - pi * 7.0 * 5.0).abs() < 1e-9 && !s[0].is_closed());
    // What cannot be.
    assert!(Solid::sweep(&ring(6.0, 0.0), [&l[0], &arc], up).is_err(), "wider than the bend");
    assert!(Solid::sweep(&sq, std::iter::empty::<&Edge>(), up).is_err());
}

/// Between sections with not as many corners each: every one divided where
/// any of them has a corner, so that none is pulled aside.
#[test]
fn lofts_between_unlike_corners() {
    let pi = std::f64::consts::PI;
    let many = |n: usize, r: f64, turn: f64, z: f64| {
        let p: Vec<DVec3> = (0..n).map(|i| (turn + i as f64 * 2.0 * pi / n as f64).sin_cos()).map(|(s, c)| DVec3::new(r * c, r * s, z)).collect();
        Edge::polygon(&p).unwrap()
    };
    let area = |n: usize, r: f64| n as f64 * 0.5 * r * r * (2.0 * pi / n as f64).sin();
    for (n, m) in [(6, 4), (3, 4), (5, 3), (8, 3), (4, 6)] {
        for turn in [0.0, 0.1, 0.3, 0.7] {
            for ruled in [false, true] {
                let s = Solid::loft([&many(n, 3.0, 0.0, 0.0), &many(m, 2.1, turn, 7.5)], ruled).unwrap();
                whole("unlike", &s);
                let (a, b) = (area(n, 3.0), area(m, 2.1));
                let like = 7.5 * (a + b + (a * b).sqrt()) / 3.0;
                assert!((s.volume() - like).abs() < 0.035 * like, "{n} to {m} turned {turn}: {} for {like}", s.volume());
                assert!(s.iter_face().count() < n + m + 2, "{n} to {m}: {} faces", s.iter_face().count());
            }
        }
    }
    // A round one between them, and an open row.
    let s = Solid::loft([&many(6, 3.0, 0.0, 0.0), &ring(2.5, 4.0), &many(4, 2.1, 0.2, 8.0)], false).unwrap();
    whole("by a circle", &s);
    let row = |p: &[(f64, f64)], z: f64| p.windows(2).map(|w| Edge::line(DVec3::new(w[0].0, w[0].1, z), DVec3::new(w[1].0, w[1].1, z)).unwrap()).collect::<Vec<_>>();
    let s = Solid::surf_loft(&[row(&[(0.0, 0.0), (4.0, 3.0), (9.0, 0.0)], 0.0), row(&[(0.0, 0.0), (3.0, 3.0), (6.0, 3.0), (9.0, 0.0)], 5.0)], false).unwrap();
    assert!(s[0].iter_face().count() >= 3);
}

/// A surface drawn out at a side where it stands still at some places, and not
/// between them: by as much as was asked, not for miles.
#[test]
fn a_side_that_stands_still_here_and_there() {
    let wide = |j: usize| if j % 2 == 1 { 1.0 } else { 0.0 };
    let cps = (0..2).flat_map(|i| (0..9).map(move |j| glam::DVec3::new(i as f64 * wide(j), j as f64, 0.0))).collect();
    let mut kv = vec![0.0];
    kv.extend((0..9).map(|j| j as f64 / 8.0));
    kv.push(1.0);
    let s = mendy_brep::nurbs::Sheet::new(1, 1, vec![0.0, 0.0, 1.0, 1.0], kv, cps, vec![]);
    for end in [false, true] {
        let x: Vec<f64> = s.longer_at(false, end, 0.1).cps.iter().map(|p| p.x).collect();
        let (lo, hi) = (x.iter().copied().fold(f64::INFINITY, f64::min), x.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        assert!(if end { hi > 1.09 && hi < 1.11 && lo > -0.01 } else { lo < -0.09 && lo > -0.11 && hi < 1.01 }, "{end}: {lo} to {hi}");
    }
}
