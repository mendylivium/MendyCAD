//! Surfaces joined, cut, carried on and made thick, against what can be
//! worked out by hand.

use crate::help::mesh_volume;
use mendy_brep::*;
use std::f64::consts::PI;

#[track_caller]
fn near(a: f64, b: f64, off: f64) {
    assert!((a - b).abs() <= off, "{a}, not {b}");
}
#[track_caller]
fn solid(s: &Solid, volume: f64, off: f64) {
    assert!(s.is_valid(), "not sound");
    near(s.volume(), volume, off);
    let m = mesh_volume(s.body(), "solid");
    assert!((m - volume).abs() < 0.02 * volume, "triangles hold {m}, not {volume}");
}
fn area(v: &[Solid]) -> f64 {
    v.iter().map(|s| s.body().area()).sum()
}
fn cube(a: [f64; 3], b: [f64; 3]) -> Solid {
    Solid::cube(a.into(), b.into())
}
fn face(s: &Solid, at: [f64; 3]) -> u64 {
    s.iter_face().min_by(|a, b| a.center().distance(at.into()).total_cmp(&b.center().distance(at.into()))).unwrap().id()
}
fn edge(s: &Solid, at: [f64; 3]) -> Edge {
    let at = DVec3::from(at);
    s.iter_edge().min_by(|a, b| a.project(at).0.distance(at).total_cmp(&b.project(at).0.distance(at))).unwrap().share()
}
/// A sheet `z = h(x)` over a square, along y.
fn wave(h: impl Fn(f64) -> f64) -> Solid {
    let p: Vec<DVec3> = (0..=12).map(|i| { let x = -30.0 + 5.0 * i as f64; DVec3::new(x, -30.0, h(x)) }).collect();
    Solid::extrude_surface(&[Edge::bspline(&p, BSplineEnd::NotAKnot).unwrap()], DVec3::Y * 60.0).unwrap().remove(0)
}

#[test]
fn cuts_and_trims() {
    let b = cube([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]);
    let plane = Solid::surf_plane(DVec3::Z * 5.0, DVec3::Z, 100.0).unwrap();
    for (other, want) in [(false, 6000.0), (true, 2000.0)] {
        let v = b.surf_cut(&plane, other).unwrap();
        assert_eq!((v.len(), v[0].iter_face().count()), (1, 6));
        solid(&v[0], want, 1e-9);
    }
    let w = wave(|x| 10.0 + x * x / 50.0);
    let (a, c) = (b.surf_cut(&w, false).unwrap(), b.surf_cut(&w, true).unwrap());
    // Under the parabola: 20 * (200 + 2 * 1000 / 150).
    solid(&c[0], 20.0 * (200.0 + 2000.0 / 150.0), 0.1);
    solid(&a[0], 8000.0 - c[0].volume(), 1e-4);
    // One that stops inside, or passes by, divides nothing.
    assert!(b.surf_cut(&Solid::surf_plane(DVec3::new(0.0, 0.0, 5.0), DVec3::Z, 3.0).unwrap(), false).is_err());
    assert!(b.surf_cut(&Solid::surf_plane(DVec3::Z * 30.0, DVec3::Z, 100.0).unwrap(), false).is_err());
    // A tube through it: a core and the rest.
    let tube = Solid::extrude_surface(&[Edge::circle(4.0, DVec3::Z).unwrap().translate(-DVec3::Z)], DVec3::Z * 30.0).unwrap();
    let mut v = b.surf_pieces(&tube).unwrap();
    v.sort_by(|a, b| a.volume().total_cmp(&b.volume()));
    assert_eq!(v.len(), 2);
    solid(&v[0], PI * 16.0 * 20.0, 1e-6);
    solid(&v[1], 8000.0 - PI * 320.0, 1e-6);
    // Surfaces by surfaces.
    let s = Solid::surf_plane(DVec3::ZERO, DVec3::Z, 20.0).unwrap();
    near(area(&s.surf_trim(&tube[0], false).unwrap()) + area(&s.surf_trim(&tube[0], true).unwrap()), 1600.0, 1e-6);
    near(area(&s.surf_trim(&cube([0.0, 0.0, -5.0], [10.0, 10.0, 5.0]), false).unwrap()), 1500.0, 1e-6);
    let holed = s.surf_trim(&cube([0.0, 0.0, -5.0], [10.0, 10.0, 5.0]), false).unwrap().remove(0);
    let f = holed.iter_face().next().unwrap().id();
    near(area(&holed.surf_untrim(&[f], true).unwrap()), 1600.0, 1e-6);
    near(area(&holed.surf_untrim(&[f], false).unwrap()), 1600.0, 1e-6);
}

#[test]
fn thickens_and_knits() {
    let b = cube([0.0; 3], [40.0, 30.0, 20.0]);
    let open = b.without_faces(&[face(&b, [20.0, 15.0, 20.0])]).unwrap().remove(0);
    let v = open.thicken(-2.0).unwrap();
    solid(&v[0], 24000.0 - 36.0 * 26.0 * 18.0, 1e-6);
    solid(&open.thicken(2.0).unwrap()[0], 44.0 * 34.0 * 22.0 - 24000.0, 1e-6);
    let tube = Solid::extrude_surface(&[Edge::circle(10.0, DVec3::Z).unwrap()], DVec3::Z * 30.0).unwrap().remove(0);
    solid(&tube.thicken(3.0).unwrap()[0], PI * 30.0 * if tube.thicken(3.0).unwrap()[0].volume() > PI * 30.0 * 60.0 { 69.0 } else { 51.0 }, 1e-6);
    let disc = Solid::surf_planar(&[Edge::circle(10.0, DVec3::Z).unwrap()]).unwrap().remove(0);
    solid(&disc.thicken(3.0).unwrap()[0], PI * 300.0, 1e-6);
    let w = wave(|x| 5.0 * (x / 20.0).sin());
    let t = w.thicken(1.0).unwrap().remove(0);
    // As much to one side as to the other: the length times the width.
    let u = w.thicken(-1.0).unwrap().remove(0);
    near(t.volume() + u.volume(), 2.0 * w.body().area(), 1e-2);
    assert!(t.is_valid() && u.is_valid());
    // Six faces, each on its own, are a box again; also from far apart.
    let all: Vec<Solid> = b.iter_face().map(|f| b.surf_offset(&[f.id()], 0.0).unwrap().remove(0)).collect();
    let v = Solid::surf_knit(&all, 1e-4).unwrap();
    assert_eq!((v.len(), v[0].iter_edge().count()), (1, 12));
    solid(&v[0], 24000.0, 1e-6);
    // An edge that meets two.
    let wall = |x: f64, y: f64| Solid::extrude_surface(&[Edge::line(DVec3::new(x, 0.0, 0.0), DVec3::new(y, 0.0, 0.0)).unwrap()], DVec3::Z * 5.0).unwrap().remove(0);
    let floor = Solid::extrude_surface(&[Edge::line(DVec3::ZERO, DVec3::X * 10.0).unwrap()], DVec3::Y * 5.0).unwrap().remove(0);
    let v = Solid::surf_knit(&[wall(0.0, 4.0), wall(4.0, 10.0), floor], 1e-4).unwrap();
    assert_eq!((v.len(), v[0].iter_edge().count()), (1, 10));
    near(area(&v), 100.0, 1e-9);
    // Offset faces and prisms.
    near(area(&b.surf_offset(&[face(&b, [20.0, 15.0, 20.0]), face(&b, [40.0, 15.0, 10.0])], 5.0).unwrap()), 30.0 * 70.0, 1e-6);
    solid(&tube_part().surf_prism(DVec3::X * 8.0).unwrap()[0], 8.0 * 30.0 * 10.0 * 2f64.sqrt(), 1e-6);
}

/// A quarter of a tube, open along z.
fn tube_part() -> Solid {
    let h = 10.0 / 2f64.sqrt();
    Solid::extrude_surface(&[Edge::arc_3pts(DVec3::new(h, -h, 0.0), DVec3::new(10.0, 0.0, 0.0), DVec3::new(h, h, 0.0)).unwrap()], DVec3::Z * 30.0).unwrap().remove(0)
}

#[test]
fn goes_on_and_fills() {
    let s = cube([0.0; 3], [40.0, 30.0, 20.0]);
    let top = s.surf_offset(&[face(&s, [20.0, 15.0, 20.0])], 0.0).unwrap().remove(0);
    let (x, y) = (edge(&top, [20.0, 0.0, 20.0]), edge(&top, [40.0, 15.0, 20.0]));
    near(area(&top.surf_extend([&x], 5.0).unwrap()), 40.0 * 35.0, 1e-6);
    let v = top.surf_extend([&x, &y], 5.0).unwrap();
    near(area(&v), 45.0 * 35.0, 1e-6);
    assert_eq!(v[0].iter_edge().count(), 4);
    let t = tube_part();
    near(area(&t.surf_extend([&edge(&t, [10.0, 0.0, 30.0])], 6.0).unwrap()), PI * 5.0 * 36.0, 1e-6);
    let h = 10.0 / 2f64.sqrt();
    near(area(&t.surf_extend([&edge(&t, [h, h, 15.0])], 6.0).unwrap()), (PI * 5.0 + 6.0) * 30.0, 1e-6);
    let w = wave(|x| x * x / 50.0);
    let e = edge(&w, [30.0, 0.0, 18.0]);
    let v = w.surf_extend([&e], 5.0).unwrap();
    near(area(&v), w.body().area() + 300.0, 0.5);
    for mode in 0..3 {
        near(area(&s.surf_ruled([&edge(&s, [20.0, 0.0, 20.0])], 12.0, mode, DVec3::Y).unwrap()), 480.0, 1e-6);
    }
    // Flat, and smoothly over the end of a tube: half a ball.
    let tube = Solid::extrude_surface(&[Edge::circle(10.0, DVec3::Z).unwrap()], DVec3::Z * 30.0).unwrap().remove(0);
    let rim = edge(&tube, [10.0, 0.0, 30.0]);
    let low = edge(&tube, [10.0, 0.0, 0.0]);
    let lid = |tangent| Solid::surf_fill([&rim], &[tube.share()], tangent, 0.0).unwrap().remove(0);
    near(lid(false).body().area(), PI * 100.0, 1e-6);
    near(lid(true).body().area(), PI * 200.0, 1e-2);
    let floor = Solid::surf_fill([&low], &[], false, 0.0).unwrap().remove(0);
    let v = Solid::surf_knit(&[tube.share(), floor, lid(true)], 1e-3).unwrap();
    solid(&v[0], PI * 3000.0 + PI * 2000.0 / 3.0, 1e-2);
    // Over the open end of a box, and over the hole in a ball.
    let open = s.without_faces(&[face(&s, [20.0, 15.0, 20.0])]).unwrap().remove(0);
    let rim: Vec<Edge> = [[20.0, 0.0], [40.0, 15.0], [20.0, 30.0], [0.0, 15.0]].iter().map(|p| edge(&open, [p[0], p[1], 20.0])).collect();
    let lid = Solid::surf_fill(&rim, &[open.share()], true, 0.0).unwrap().remove(0);
    let v = Solid::surf_knit(&[open, lid], 1e-3).unwrap();
    assert!(v.len() == 1 && v[0].is_valid() && v[0].volume() > 27000.0);
    mesh_volume(v[0].body(), "box with a dome");
    let ball = Solid::sphere(20.0);
    let skin = ball.surf_offset(&[ball.iter_face().next().unwrap().id()], 0.0).unwrap().remove(0);
    let cup = skin.surf_trim(&Solid::surf_plane(DVec3::Z * 15.0, -DVec3::Z, 100.0).unwrap(), false).unwrap().remove(0);
    let rim = cup.iter_edge().next().unwrap().share();
    let lid = Solid::surf_fill([&rim], &[cup.share()], true, 0.0).unwrap().remove(0);
    let v = Solid::surf_knit(&[cup, lid], 1e-3).unwrap();
    solid(&v[0], ball.volume(), 0.01 * ball.volume());
}

#[test]
fn rounds_and_weaves() {
    // An L rounded along its edge.
    let b = cube([0.0; 3], [40.0, 30.0, 20.0]);
    let l = b.surf_offset(&[face(&b, [20.0, 15.0, 20.0]), face(&b, [40.0, 15.0, 10.0])], 0.0).unwrap();
    let l = Solid::surf_knit(&l, 1e-4).unwrap().remove(0);
    let e = edge(&l, [40.0, 15.0, 20.0]);
    let r = l.surface_fillet(5.0, false, [&e]).unwrap();
    near(r.body().area(), 30.0 * (35.0 + 15.0 + 2.5 * PI), 1e-6);
    let c = l.surface_fillet(5.0, true, [&e]).unwrap();
    near(c.body().area(), 30.0 * (35.0 + 15.0 + 50f64.sqrt()), 1e-6);
    // Two families of parabolas: z = x (40 - x) / 40 + y (40 - y) / 80.
    let z = |x: f64, y: f64| x * (40.0 - x) / 40.0 + y * (40.0 - y) / 80.0;
    let run = |f: &dyn Fn(f64) -> DVec3| vec![Edge::bspline(&(0..=8).map(|i| f(5.0 * i as f64)).collect::<Vec<_>>(), BSplineEnd::NotAKnot).unwrap()];
    let one: Vec<Vec<Edge>> = [0.0, 20.0, 40.0].iter().map(|y| run(&|x| DVec3::new(x, *y, z(x, *y)))).collect();
    let two: Vec<Vec<Edge>> = [40.0, 0.0, 20.0].iter().map(|x| run(&|y| DVec3::new(*x, 40.0 - y, z(*x, 40.0 - y)))).collect();
    let s = Solid::surf_network(&one, &two).unwrap().remove(0);
    for (x, y) in [(7.0, 9.0), (31.0, 12.0), (22.0, 37.0)] {
        let p = DVec3::new(x, y, z(x, y));
        near(s.body().nearest(p).0.distance(p), 0.0, 0.01);
    }
    // A square on a cylinder, and a sketch onto a round face.
    let sq = |a: f64, h: f64| vec![2.0, 1.0, 0.0, 1.0 + a, 0.0, 2.0, 1.0 + a, 0.0, 1.0 + a, h, 2.0, 1.0 + a, h, 1.0, h, 2.0, 1.0, h, 1.0, 0.0];
    let s = Solid::wrapped(DVec3::ZERO, DVec3::Z, DVec3::X, 10.0, 12.0, &sq(0.5, 8.0)).unwrap();
    solid(&s, 0.25 * 44.0 * 8.0, 1e-6);
    let s = Solid::wrapped_cone(DVec3::ZERO, DVec3::Z, DVec3::X, 10.0, 0.2, -0.5, 0.5, &sq(0.5, 8.0)).unwrap();
    // Its face times its thickness, on the middle.
    solid(&s, 0.5 * 8.0 * (10.0 + 4.0 * 0.2f64.sin()), 1e-6);
    let rod = Solid::cylinder(10.0, DVec3::Z * 40.0);
    let side = rod.iter_face().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap().id();
    let c = Edge::circle(3.0, DVec3::X).unwrap().translate(DVec3::new(30.0, 0.0, 20.0));
    let v = rod.project_edges([&c], &[side], DVec3::X).unwrap();
    assert_eq!(v.len(), 2, "both sides");
}
