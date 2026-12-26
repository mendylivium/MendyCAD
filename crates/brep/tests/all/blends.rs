//! Fillets and chamfers against volumes known from formulas.

use crate::help::*;
use mendy_brep::*;
use std::f64::consts::PI;

type Pick<'a> = &'a dyn Fn(&Edge) -> bool;

fn picked(s: &Solid, f: Pick) -> Vec<Edge> {
    s.iter_edge().filter(|e| f(e)).map(|e| e.share()).collect()
}

fn mid(e: &Edge) -> DVec3 {
    e.project((e.start_point() + e.end_point()) * 0.5).0
}

fn is(s: &Result<Solid, Error>, name: &str, want: f64, tol: f64, bad: &mut Vec<String>) {
    match s {
        Err(e) => bad.push(format!("{name}: {e}")),
        Ok(s) => {
            let v = s.volume();
            if !s.is_valid() {
                bad.push(format!("{name}: not sound"));
            }
            if (v - want).abs() > tol * (1.0 + want.abs()) {
                bad.push(format!("{name}: volume {v} and not {want} ({} off)", v - want));
            }
            let body = s.body().clone();
            if let Err(e) = std::panic::catch_unwind(|| mesh_volume(&body, name)) {
                bad.push(e.downcast_ref::<String>().cloned().unwrap_or_default());
            }
        }
    }
}

/// Volume of a ring with this area turned at this radius.
fn ring(area: f64, r: f64) -> f64 {
    2.0 * PI * r * area
}

/// The bit between a right corner and its round: area, and how far its
/// middle is from the corner's sides.
fn bit(r: f64) -> (f64, f64) {
    let a = r * r * (1.0 - PI / 4.0);
    let m = (r * r * r / 2.0 - PI * r * r / 4.0 * (r - 4.0 * r / (3.0 * PI))) / a;
    (a, m)
}

#[test]
fn blends_have_their_volume() {
    let mut bad = vec![];
    let (a, b, c) = (10.0, 20.0, 30.0);
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(a, b, c));
    let v = a * b * c;
    let up = |e: &Edge| e.start_tangent().z.abs() > 0.9;
    let (q, m) = bit(2.0);
    let one = picked(&cube, &|e| up(e) && mid(e).x < 1.0 && mid(e).y < 1.0);
    is(&cube.fillet_edges(2.0, &one), "one edge", v - q * c, 1e-9, &mut bad);
    is(&cube.chamfer_edges(2.0, &one), "one edge chamfered", v - 2.0 * c, 1e-9, &mut bad);
    is(&cube.chamfer_edges_two(2.0, 3.0, false, false, &one), "two distances", v - 3.0 * c, 1e-9, &mut bad);
    is(&cube.chamfer_edges_two(2.0, PI / 6.0, true, false, &one), "distance and angle", v - 2.0 * 2.0 * (PI / 6.0).tan() * 0.5 * c, 1e-9, &mut bad);
    is(&cube.fillet_edges(2.0, &picked(&cube, &up)), "four edges", v - 4.0 * q * c, 1e-9, &mut bad);
    let r = 2.0;
    let (x, y, z) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
    let round = x * y * z + 2.0 * r * (x * y + y * z + z * x) + PI * r * r * (x + y + z) + 4.0 / 3.0 * PI * r * r * r;
    is(&cube.fillet_edges(2.0, &picked(&cube, &|_| true)), "all edges", round, 1e-9, &mut bad);
    // Every edge chamfered: at a corner three wedges overlap.
    let d = 2.0f64;
    let wedges = d * d / 2.0 * 4.0 * (a + b + c);
    // Union of three wedges in a corner cube of side d against their sum.
    let union = corner_wedges(d);
    is(&cube.chamfer_edges(d, &picked(&cube, &|_| true)), "all edges chamfered", v - wedges + 8.0 * (3.0 * d * d / 2.0 * d - union), 1e-9, &mut bad);
    // Two edges that meet: they run into each other.
    let two = picked(&cube, &|e| mid(e).z > 29.0 && mid(e).y < 1.0 || up(e) && mid(e).x < 1.0 && mid(e).y < 1.0);
    is(&cube.chamfer_edges(d, &two), "two that meet chamfered", v - d * d / 2.0 * (a + c) + d * d * d / 3.0, 1e-9, &mut bad);
    // Round ends.
    let cyl = Solid::cylinder(5.0, DVec3::Z * 12.0);
    let vc = PI * 25.0 * 12.0;
    let rims = picked(&cyl, &|_| true);
    is(&cyl.fillet_edges(2.0, &rims), "both rims", vc - 2.0 * ring(q, 5.0 - m), 1e-9, &mut bad);
    is(&cyl.chamfer_edges(2.0, &rims), "both rims chamfered", vc - 2.0 * ring(2.0, 5.0 - 2.0 / 3.0), 1e-9, &mut bad);
    // A hole, and a boss.
    let hole = (&cube.share() - &Solid::cylinder(3.0, DVec3::Z * 40.0).translate(DVec3::new(5.0, 10.0, -5.0))).build();
    match hole {
        Err(e) => bad.push(format!("hole: {e}")),
        Ok(h) => {
            let rims = picked(&h, &|e| (e.start_point() - e.end_point()).length() < 1e-9);
            let (q, m) = bit(1.0);
            is(&h.fillet_edges(1.0, &rims), "hole", v - PI * 9.0 * c - 2.0 * ring(q, 3.0 + m), 1e-9, &mut bad);
            is(&h.chamfer_edges(1.0, &rims), "hole chamfered", v - PI * 9.0 * c - 2.0 * ring(0.5, 3.0 + 1.0 / 3.0), 1e-9, &mut bad);
        }
    }
    let boss = (&cube.share() + &Solid::cylinder(3.0, DVec3::Z * 10.0).translate(DVec3::new(5.0, 10.0, 28.0))).build();
    match boss {
        Err(e) => bad.push(format!("boss: {e}")),
        Ok(h) => {
            let foot = picked(&h, &|e| (e.start_point() - e.end_point()).length() < 1e-9 && e.start_point().z < 31.0);
            let (q, m) = bit(1.5);
            is(&h.fillet_edges(1.5, &foot), "foot of a boss", v + PI * 9.0 * 8.0 + ring(q, 3.0 + m), 1e-9, &mut bad);
            let (q1, m1) = bit(1.0);
            let both = picked(&h, &|e| (e.start_point() - e.end_point()).length() < 1e-9);
            is(&h.fillet_edges(1.0, &both), "foot and top of a boss", v + PI * 9.0 * 8.0 + ring(q1, 3.0 + m1) - ring(q1, 3.0 - m1), 1e-9, &mut bad);
        }
    }
    // An inner corner.
    let l = (&cube.share() - &Solid::cube(DVec3::new(4.0, -1.0, 12.0), DVec3::new(11.0, 21.0, 31.0))).build().unwrap();
    let inner = picked(&l, &|e| (mid(e) - DVec3::new(4.0, 10.0, 12.0)).length() < 1e-6);
    is(&l.fillet_edges(2.0, &inner), "inner corner", v - 6.0 * 20.0 * 18.0 + q * 20.0, 1e-9, &mut bad);
    is(&l.chamfer_edges(2.0, &inner), "inner corner chamfered", v - 6.0 * 20.0 * 18.0 + 2.0 * 20.0, 1e-9, &mut bad);
    // The top of a plate with round corners: one edge brings the rest.
    let plate = cube.fillet_edges(3.0, &picked(&cube, &up)).unwrap();
    let top = picked(&plate, &|e| mid(e).z > 29.9 && e.length() > 13.0);
    let (q, m) = bit(1.0);
    let vp = plate.volume();
    let around = q * 2.0 * ((a - 6.0) + (b - 6.0)) + ring(q, 3.0 - m);
    is(&plate.fillet_edges(1.0, &top[..1]), "round the top", vp - around, 1e-9, &mut bad);
    is(&plate.chamfer_edges(1.0, &top[..1]), "round the top chamfered", vp - 0.5 * 2.0 * ((a - 6.0) + (b - 6.0)) - ring(0.5, 3.0 - 1.0 / 3.0), 1e-9, &mut bad);
    is(&plate.fillet_edges(3.0, &top[..1]), "as round as the corners", vp - bit(3.0).0 * 2.0 * ((a - 6.0) + (b - 6.0)) - ring(bit(3.0).0, 3.0 - bit(3.0).1), 1e-9, &mut bad);
    // A radius that changes.
    let grows = cube.fillet_edges_radii(one.iter().map(|e| (e, 1.0, 3.0)));
    is(&grows, "grows", v - (1.0 - PI / 4.0) * c * (1.0 + 3.0 + 9.0) / 3.0, 1e-6, &mut bad);
    // Too big.
    if cube.fillet_edges(11.0, &one).is_ok() {
        bad.push("a fillet larger than the face was made".into());
    }
    // ... and it is told how large it may be: as wide as the narrower face.
    let least = a.min(b);
    match cube.fillet_edges(least * 1.7, &one) {
        Ok(_) => bad.push("a fillet wider than the face was made".into()),
        Err(e) => {
            let t = e.to_string();
            let most: Option<f64> = t.split("about ").nth(1).and_then(|t| t.trim_end_matches(" mm").parse().ok());
            if !most.is_some_and(|m| m <= least * 1.0001 && m > least * 0.98) {
                bad.push(format!("the largest radius for {least}: {t}"));
            }
        }
    }
    // Where two pipes meet.
    let pipes = (&Solid::cylinder(5.0, DVec3::Z * 30.0) + &Solid::cylinder(3.0, DVec3::X * 15.0).translate(DVec3::Z * 15.0)).build().unwrap();
    let meet = picked(&pipes, &|e| e.length() > 18.9 && e.length() < 25.0 && (e.start_point().z - 15.0).abs() < 4.0 && e.start_point().x < 6.0);
    if meet.len() != 1 {
        bad.push(format!("pipes: {} edges", meet.len()));
    }
    match pipes.fillet_edges(1.0, &meet) {
        Err(e) => bad.push(format!("pipes: {e}")),
        Ok(s) => {
            let grown = s.volume() - pipes.volume();
            if !(2.0..8.0).contains(&grown) {
                bad.push(format!("pipes: grew by {grown}"));
            }
            is(&Ok(s.share()), "pipes", s.volume(), 1e-9, &mut bad);
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Volume of `x+y<d` or `y+z<d` or `z+x<d` within a cube of side d.
fn corner_wedges(d: f64) -> f64 {
    // What is left: all pair sums at least d. With s = the smallest, above
    // d/2 all is in; the count by symmetry gives a quarter of the cube.
    d * d * d * (1.0 - 0.25)
}

/// Round the foot of a boss like a D. Its two corners are cut halfway, and
/// those planes go through the round side again: there nothing is cut.
#[test]
fn round_a_corner_and_back() {
    let (big, r) = (5.0f64, 1.0);
    let at = |deg: f64| DVec3::new(big * deg.to_radians().cos(), big * deg.to_radians().sin(), 5.0);
    let (a, b) = (at(60.0), at(300.0));
    // At each height the round reaches so far out.
    let grown = |w: f64| {
        let c = DVec2::new(a.x, a.y);
        let way = DVec2::new(30f64.to_radians().cos(), 0.5);
        let past = |q: f64| {
            let k = c.dot(way);
            let p = c + way * ((k * k + q * q - big * big).sqrt() - k);
            q * (60f64.to_radians() - p.y.atan2(p.x))
        };
        let arc = (0..200).map(|i| past(big + w * (i as f64 + 0.5) / 200.0)).sum::<f64>() * w / 200.0;
        2.0 * a.y * w + 240f64.to_radians() * (big * w + w * w / 2.0) + w * w * 30f64.to_radians().tan() + 2.0 * arc
    };
    let n = 4000;
    // (Evenly in the angle: the round is steep at its upper end.)
    let more: f64 = (0..n)
        .map(|i| {
            let t = (i as f64 + 0.5) / n as f64 * PI / 2.0;
            grown(r * (1.0 - t.cos())) * r * t.cos() * PI / 2.0 / n as f64
        })
        .sum();
    let plate = Solid::cube(DVec3::new(-15.0, -15.0, 0.0), DVec3::new(15.0, 15.0, 5.0));
    let mut bad = vec![];
    let way: Vec<DVec3> = (0..=24).map(|i| at(60.0 + 10.0 * i as f64)).collect();
    let round = [("arc", Edge::arc_3pts(a, at(180.0), b).unwrap(), 1e-7), ("spline", Edge::bspline(&way, BSplineEnd::NotAKnot).unwrap(), 2e-5)];
    for (name, arc, tol) in round {
        let boss = Solid::extrude(&[arc, Edge::line(b, a).unwrap()], DVec3::Z * 4.0).unwrap();
        let s = (&plate.share() + &boss).build().unwrap();
        let foot = picked(&s, &|e| [e.start_point(), e.end_point(), mid(e)].iter().all(|p| (p.z - 5.0).abs() < 1e-6 && p.length() < 8.0));
        assert_eq!(foot.len(), 2);
        // (Between the two rounds a face is left as thin as a hair, and with
        // it triangles that look any way: only the volume counts here.)
        let (want, made) = (s.volume() + more, s.fillet_edges(r, &foot).unwrap());
        if !made.is_valid() || (made.volume() - want).abs() > tol * want {
            bad.push(format!("{name}: {} and not {want}", made.volume()));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// All edges of one side of a many-sided prism: those to the sides next to it
/// are all but flat, and must not keep the others from being rounded.
#[test]
fn a_side_of_many() {
    let n = 160;
    let at = |i: usize, z: f64| { let a = i as f64 / n as f64 * std::f64::consts::TAU; DVec3::new(100.0 * a.cos(), 70.0 * a.sin(), z) };
    let rim: Vec<Edge> = (0..n).map(|i| Edge::line(at(i, 0.0), at((i + 1) % n, 0.0)).unwrap()).collect();
    let s = Solid::extrude(&rim, DVec3::Z * 2.0).unwrap();
    for i in [3, 20, 41, 77] {
        let m = (at(i, 1.0) + at(i + 1, 1.0)) * 0.5;
        let f = s.iter_face().min_by(|a, b| a.center().distance(m).total_cmp(&b.center().distance(m))).unwrap();
        let e: Vec<Edge> = f.iter_edge().map(|e| e.share()).collect();
        for r in [0.02, 0.1, 0.5] {
            for (what, t) in [("round", s.fillet_edges(r, &e)), ("chamfer", s.chamfer_edges(r, &e))] {
                let t = t.unwrap_or_else(|x| panic!("{what} {r} of side {i}: {x}"));
                assert!(t.is_valid() && t.volume() < s.volume(), "{what} {r} of side {i}");
                mesh_volume(t.body(), &format!("{what} {r} of side {i}"));
            }
        }
    }
}

/// A bar that ends in the side of a ring, rounded where the two meet: the
/// round lies in a narrow strip of the ring, which goes round both ways.
#[test]
fn a_bar_into_a_ring() {
    let ring = Solid::torus(225.0, 15.0, DVec3::Y);
    let bar = Solid::cube(DVec3::new(-10.0, -12.0, -215.0), DVec3::new(10.0, 10.0, 0.0));
    let s: Solid = (&ring + &bar).build().unwrap();
    let e = s.iter_edge().min_by(|a, b| { let p = DVec3::new(0.0, -11.384, -215.0); a.project(p).0.distance(p).total_cmp(&b.project(p).0.distance(p)) }).unwrap().share();
    for r in [0.05, 0.1, 0.2] {
        let t = s.fillet_edges(r, [&e]).unwrap_or_else(|x| panic!("{r}: {x}"));
        // Between two faces that stand 48 degrees apart.
        let a = 48.19f64.to_radians();
        let want = 20.0 * r * r * (1.0 / (a / 2.0).tan() - (std::f64::consts::PI - a) / 2.0);
        let v = t.volume() - s.volume();
        assert!((v / want - 1.0).abs() < 0.08, "{r}: {v} for {want}");
        mesh_volume(t.body(), &format!("{r}"));
    }
}

/// The end of a spring's wire, round by more than half of what the wire is:
/// the ball's centre goes round a smaller circle than the ball itself.
#[test]
fn the_end_of_a_wire() {
    let (big, w) = (15.0, 1.8);
    let path = [Edge::helix(big, 6.0, 6.0, DVec3::Z, DVec3::X).unwrap()];
    let ring = [Edge::circle(w, DVec3::Y).unwrap().translate(DVec3::X * big)];
    let s = Solid::sweep(&ring, &path, ProfileOrient::Up(DVec3::Z)).unwrap();
    let e = s.iter_edge().min_by(|a, b| { let p = DVec3::new(big + w, 0.0, 0.0); a.project(p).0.distance(p).total_cmp(&b.project(p).0.distance(p)) }).unwrap().share();
    for r in [0.5, 0.8, 1.0, 1.4, 1.7] {
        let t = s.fillet_edges(r, [&e]).unwrap_or_else(|x| panic!("{r}: {x}"));
        // What a ball leaves out of a square corner, gone round a rod: the
        // helix leans by less than four degrees.
        let (a, m) = ((1.0 - PI / 4.0) * r * r, r * (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI));
        let want = a * 2.0 * PI * (w - m);
        let v = s.volume() - t.volume();
        assert!((v / want - 1.0).abs() < 0.015, "{r}: {v} for {want}");
        mesh_volume(t.body(), &format!("{r}"));
    }
}

/// The outer edge of a slab whose corners with a wall are round already: it
/// flattens out between those, and bends there more than the ball does.
#[test]
fn an_edge_that_dies_out() {
    let wall = Solid::cube(DVec3::new(-30.0, 0.0, -30.0), DVec3::new(30.0, 10.0, 30.0));
    let slab = Solid::cube(DVec3::new(-10.0, -20.0, -10.0), DVec3::new(10.0, 0.0, 10.0));
    let s: Solid = (&wall + &slab).build().unwrap();
    let near = |s: &Solid, p: [f64; 3]| { let p = DVec3::from_array(p); s.iter_edge().min_by(|a, b| a.project(p).0.distance(p).total_cmp(&b.project(p).0.distance(p))).unwrap().share() };
    for big in [2.0, 5.0] {
        let s = s.fillet_edges(big, &[near(&s, [0.0, 0.0, 10.0]), near(&s, [10.0, 0.0, 0.0])]).unwrap();
        for r in [0.1, 0.5, 1.0, 1.9, 2.0, 3.0] {
            let t = s.fillet_edges(r, [&near(&s, [10.0, -12.0, 10.0])]).unwrap_or_else(|x| panic!("{r} between {big}: {x}"));
            let (gone, a) = (s.volume() - t.volume(), (1.0 - PI / 4.0) * r * r);
            // As on the straight part at least, and no more than if the edge
            // went on to the wall as it is there, which is a little longer.
            assert!(t.is_valid() && gone > a * (20.0 - big) && gone < a * (20.0 + big * 0.2), "{r} between {big}: {gone} of {}", a * (20.0 - big));
            mesh_volume(t.body(), &format!("{r} between {big}"));
        }
    }
}

/// A hole through a face lofted between two outlines: its rim rounded and cut
/// off, by next to nothing and by much.
#[test]
fn the_rim_of_a_hole_in_a_loft() {
    let ring = |r: f64, z: f64| -> Vec<Edge> { vec![Edge::circle(r, DVec3::X).unwrap().translate(DVec3::X * z)] };
    let (a, b) = (ring(60.0, 0.0), ring(58.0, 40.0));
    let arm = Solid::loft([&a, &b], false).unwrap();
    let hole = Solid::cylinder(1.5, DVec3::Z * 90.0).translate(DVec3::X * 20.0);
    let s: Solid = boolean::combine(arm.body(), hole.body(), boolean::Op::Cut).unwrap().body.into();
    let rim = s.iter_edge().filter(|e| e.start_point().z > 0.0 && (e.start_point().x - 20.0).abs() < 1.6 && e.start_point().distance(e.end_point()) < 1e-6).map(|e| e.share()).next().unwrap();
    for r in [0.02, 0.3, 1.0, 2.0] {
        for (what, m, most) in [("round", s.fillet_edges(r, [&rim]), 0.1), ("chamfer", s.chamfer_edges(r, [&rim]), 0.1)] {
            let m = m.unwrap_or_else(|e| panic!("{what} {r}: {e}"));
            let gone = s.volume() - m.volume();
            // As in a flat plate: the face bends only a little over the hole.
            let flat = r * r * 2.0 * PI * if what == "round" { (1.5 + r * 0.2234) * (1.0 - PI / 4.0) } else { (1.5 + r / 3.0) * 0.5 };
            assert!(m.is_valid() && (gone / flat - 1.0).abs() < most, "{what} {r}: {gone} and about {flat}");
        }
    }
}

/// Rings cut open by a narrow slit, as for a piston: their rims go all the way
/// to it.
#[test]
fn rims_up_to_a_slit() {
    let (a, b, h) = (32.5, 34.0, 2.4);
    let op = |a: &Solid, b: &Solid, o: boolean::Op| -> Solid { boolean::combine(a.body(), b.body(), o).unwrap().body.into() };
    let ring = op(&Solid::cylinder(b, DVec3::Z * h), &Solid::cylinder(a, DVec3::Z * h * 3.0).translate(-DVec3::Z * h), boolean::Op::Cut);
    for w in [0.1, 0.4, 2.0] {
        let s = op(&ring, &Solid::cube(DVec3::new(0.0, -w / 2.0, -1.0), DVec3::new(50.0, w / 2.0, 9.0)), boolean::Op::Cut);
        for (r, inner) in [(0.5, true), (0.5, false), (1.0, true)] {
            let at = if inner { a } else { b };
            let rim = s.iter_edge().find(|e| e.start_point().z > 1.0 && e.end_point().z > 1.0 && (e.start_point().length_squared() - h * h - at * at).abs() < 1e-3 && e.length() > 100.0).unwrap().share();
            // Turned about the axis, less what the slit takes: a chord of `w`.
            let turned = |area: f64, out: f64| { let x = if inner { at + out } else { at - out }; area * (2.0 * PI * x - w) };
            let m = s.fillet_edges(r, [&rim]).unwrap();
            let want = turned(r * r * (1.0 - PI / 4.0), r * 0.2234);
            assert!(m.is_valid() && (s.volume() - m.volume() - want).abs() < 1e-3 * want, "round {r} {inner} slit {w}: {} and not {want}", s.volume() - m.volume());
            let m = s.chamfer_edges(r, [&rim]).unwrap();
            let want = turned(r * r * 0.5, r / 3.0);
            assert!(m.is_valid() && (s.volume() - m.volume() - want).abs() < 1e-4 * want, "chamfer {r} {inner} slit {w}: {} and not {want}", s.volume() - m.volume());
        }
    }
}

/// Edges round a face where a wall stands at its end: what is filled in at the
/// wall goes first, and the outer round runs on over its end. No small flat
/// piece stays at the corner.
#[test]
fn a_round_goes_on_over_a_filled_corner() {
    // A plate 40 x 20 x 10, at its end a wall just as wide.
    let s = Solid::from(boolean::combine(&make::block(DVec3::ZERO, DVec3::new(40.0, 20.0, 10.0)), &make::block(DVec3::new(-5.0, 0.0, 0.0), DVec3::new(0.0, 20.0, 30.0)), boolean::Op::Join).unwrap().body).clean().unwrap();
    let top = s.iter_face().find(|f| f.center().distance(DVec3::new(20.0, 10.0, 10.0)) < 1e-6).unwrap();
    let e: Vec<Edge> = top.iter_edge().map(|e| e.share()).filter(|e| e.start_point().x.min(e.end_point().x) < 1.0).collect();
    assert_eq!(e.len(), 3);
    for round in [true, false] {
        let m = if round { s.fillet_edges(2.0, &e) } else { s.chamfer_edges(2.0, &e) }.unwrap().clean().unwrap();
        assert!(m.is_valid());
        let at: Vec<String> = m.iter_face().map(|f| format!("{:.3} {:.2}", f.center(), f.area())).collect();
        assert!(!m.iter_face().any(|f| f.area() < 5.0 && f.center().distance(DVec3::new(1.0, 1.0, 10.0)) < 0.5), "{at:?}");
        // The three, and one over each end of the fill (and where that stops).
        assert_eq!(m.iter_face().count(), s.iter_face().count() + if round { 7 } else { 5 }, "{at:?}");
        let k = if round { 4.0 - PI } else { 2.0 };
        let more = m.volume() - s.volume() + k * (2.0 * 38.0 - 20.0);
        assert!(more < 0.0 && more > -2.0 * k * 8.0, "{more}");
    }
}

/// The edge where two equal bores meet at a right angle comes to nothing at
/// both ends. A chamfer there goes no farther than its flat meets the bores.
#[test]
fn a_chamfer_that_comes_to_nothing() {
    let bore = |d: DVec3| Solid::cylinder(14.0, d * 60.0);
    let cut = |a: &Solid, b: &Solid| Solid::from(boolean::combine(a.body(), b.body(), boolean::Op::Cut).unwrap().body);
    // A quarter of a block with a bore along x and one along y.
    let s = Solid::cube(DVec3::new(0.0, 0.0, -20.0), DVec3::new(40.0, 40.0, 20.0));
    let s = cut(&cut(&s, &bore(DVec3::X)), &bore(DVec3::Y));
    let e: Vec<Edge> = picked(&s, &|e| e.project(DVec3::new(14.0, 14.0, 0.0)).0.distance(DVec3::new(14.0, 14.0, 0.0)) < 1e-6);
    assert_eq!(e.len(), 1);
    // Half of d x d x the sine of the turn, along the edge.
    let want: f64 = (0..2000).map(|i| {
        let at = |k: f64| { let a = k / 2000.0 * PI; DVec3::new(14.0 * a.sin(), 14.0 * a.sin(), 14.0 * a.cos()) };
        let (p, q) = (at(i as f64), at(i as f64 + 1.0));
        let m = (p + q) * 0.5;
        (p - q).length() * 0.5 * DVec3::new(0.0, m.y, m.z).normalize().angle_between(DVec3::new(m.x, 0.0, m.z).normalize()).sin()
    }).sum();
    for d in [0.1, 0.3, 0.5, 1.0, 2.0, 3.0] {
        let m = s.chamfer_edges(d, &e).unwrap_or_else(|e| panic!("{d}: {e}"));
        let got = (s.volume() - m.volume()) / (d * d);
        assert!(m.is_valid() && (got - want).abs() < want * (0.01 + 0.02 * d), "{d}: {got}, not {want}");
    }
}

/// The rim of a cap: straight, then round the bearing, then straight again.
/// Where they meet the two rounds go up to the line they truly share.
#[test]
fn a_straight_round_beside_a_bent_one() {
    let op = |a: &Solid, b: &Solid, o: boolean::Op| Solid::from(boolean::combine(a.body(), b.body(), o).unwrap().body);
    let s = op(&Solid::cube(DVec3::new(-28.0, 5.0, 0.0), DVec3::new(28.0, 22.5, 9.0)), &Solid::cylinder(23.0, DVec3::Z * 9.0).translate(DVec3::new(0.0, 22.5, 0.0)), boolean::Op::Join);
    let s = op(&s, &Solid::cube(DVec3::new(-40.0, 22.5, -5.0), DVec3::new(40.0, 60.0, 20.0)), boolean::Op::Cut).clean().unwrap();
    let e = picked(&s, &|e| e.start_point().z > 8.9 && e.end_point().z > 8.9 && e.start_point().y.min(e.end_point().y) < 22.4);
    assert_eq!(e.len(), 5);
    let long: f64 = e.iter().map(Edge::length).sum();
    for (d, round) in [(0.5, true), (1.0, true), (2.0, true), (0.5, false), (1.5, false)] {
        let m = if round { s.fillet_edges(d, &e) } else { s.chamfer_edges(d, &e) }.unwrap_or_else(|e| panic!("{d} {round}: {e}"));
        let (got, want) = (s.volume() - m.volume(), long * d * d * if round { 1.0 - PI / 4.0 } else { 0.5 });
        assert!(m.is_valid() && (got - want).abs() < want * 0.04 * d, "{d} {round}: {got}, not {want}");
    }
}

/// Past its edge a round runs out over the next facet, but not into a wall
/// that stands there (the next tooth of a wheel).
#[test]
fn a_round_ends_at_the_next_wall() {
    let p = [[0.0, 0.0], [2.0, 0.0], [4.0, -0.14], [4.0, 3.0], [9.0, 3.0], [9.0, -5.0], [0.0, -5.0]].map(|p| DVec3::new(p[0], p[1], 0.0));
    let s = Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * 6.0).unwrap();
    let e = picked(&s, &|e| mid(e).distance(DVec3::new(1.0, 0.0, 6.0)) < 1e-6);
    let m = s.fillet_edges(0.5, &e).unwrap();
    let less = s.volume() - m.volume();
    let whole = (1.0 - PI / 4.0) * 0.25;
    assert!(m.is_valid() && less > whole * 2.0 && less < whole * 4.0, "{less}");
}

/// What is put on along an edge ends with it: at a round wall that it all but
/// runs along, in the open, and at a hole narrower than it is.
#[test]
fn what_is_filled_in_ends_with_its_edge() {
    let op = |a: &Solid, b: &Solid, o: boolean::Op| Solid::from(boolean::combine(a.body(), b.body(), o).unwrap().body);
    let v = DVec3::new;
    let slab = Solid::cube(v(-10.0, -10.0, -20.0), v(0.0, 50.0, 40.0));
    // A boss whose side ends in a wide arc, a little under 7 degrees off it.
    let low = 5.0 - (3.0f64.powi(2) - 2.98f64.powi(2)).sqrt();
    let pin = Solid::cylinder(3.0, DVec3::X * 2.0).translate(v(0.0, 12.98, 5.0));
    let foot = op(&pin, &Solid::cube(v(-1.0, 0.0, -10.0), v(3.0, 40.0, low)), boolean::Op::Common);
    let boss = op(&Solid::cube(v(0.0, 10.0, low), v(2.0, 30.0, 20.0)), &foot, boolean::Op::Join);
    let s = op(&slab, &boss, boolean::Op::Join);
    let side = picked(&s, &|e| mid(e).distance(v(0.0, 10.0, (low + 20.0) * 0.5)) < 1e-6);
    assert_eq!(side.len(), 1);
    let mut bad = vec![];
    for r in [0.3, 1.0, 1.8] {
        is(&s.fillet_edges(r, &side), &format!("round {r}"), s.volume() + (1.0 - PI / 4.0) * r * r * (20.0 - low), 1e-7, &mut bad);
        is(&s.chamfer_edges(r, &side), &format!("slope {r}"), s.volume() + 0.5 * r * r * (20.0 - low), 1e-7, &mut bad);
    }
    // Into a round post, whose side it has to reach all along.
    let floor = Solid::cube(v(-10.0, -10.0, -20.0), v(20.0, 50.0, -10.0));
    let post = op(&op(&slab, &floor, boolean::Op::Join), &Solid::cylinder(5.0, DVec3::Z * 50.0).translate(v(0.0, 25.0, -15.0)), boolean::Op::Join);
    let into = picked(&post, &|e| mid(e).distance(v(0.0, 5.0, -10.0)) < 1e-6);
    assert_eq!(into.len(), 1);
    for r in [0.5, 2.0] {
        // Across the round, what lies between the end of the edge and the post.
        let n = 20000;
        let more = |h: &dyn Fn(f64) -> f64| (0..n).map(|i| { let x = r * (i as f64 + 0.5) / n as f64; h(x) * (5.0 - (25.0 - x * x).sqrt()) * r / n as f64 }).sum::<f64>();
        is(&post.fillet_edges(r, &into), &format!("round {r} to a post"), post.volume() + (1.0 - PI / 4.0) * r * r * 30.0 + more(&|x| r - (r * r - (r - x) * (r - x)).sqrt()), 1e-7, &mut bad);
        is(&post.chamfer_edges(r, &into), &format!("slope {r} to a post"), post.volume() + 0.5 * r * r * 30.0 + more(&|x| r - x), 1e-7, &mut bad);
    }
    // An angle with a hole through its corner.
    let angle = op(&slab, &Solid::cube(v(-10.0, -10.0, -20.0), v(20.0, 50.0, -10.0)), boolean::Op::Join);
    let holed = op(&angle, &Solid::cylinder(0.3, DVec3::Z * 60.0).translate(v(0.0, 20.0, -30.0)), boolean::Op::Cut);
    let part = picked(&holed, &|e| mid(e).distance(v(0.0, 35.15, -10.0)) < 1e-6);
    assert_eq!(part.len(), 1);
    for r in [0.2, 1.0, 3.0] {
        is(&holed.fillet_edges(r, &part), &format!("round {r} from a hole"), holed.volume() + (1.0 - PI / 4.0) * r * r * 29.7, 1e-7, &mut bad);
        is(&holed.chamfer_edges(r, &part), &format!("slope {r} from a hole"), holed.volume() + 0.5 * r * r * 29.7, 1e-7, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A hole nearer to an edge than its round is wide: the round goes over it, and
/// takes that much less.
#[test]
fn a_round_over_a_hole() {
    let mut bad = vec![];
    let v = DVec3::new;
    let plate = Solid::cube(DVec3::ZERO, v(60.0, 40.0, 20.0));
    for (r, hole) in [(8.0f64, 5.0f64), (10.0, 5.0), (6.0, 3.0)] {
        let at = v(30.0, 8.0, 0.0);
        let s = Solid::from(boolean::combine(plate.body(), Solid::cylinder(hole, DVec3::Z * 30.0).translate(at - DVec3::Z * 5.0).body(), boolean::Op::Cut).unwrap().body);
        let e = picked(&s, &|e| mid(e).distance(v(30.0, 0.0, 20.0)) < 1e-6);
        assert_eq!(e.len(), 1);
        // Across the round, over how long the hole already took it.
        let n = 200000;
        let gone: [f64; 2] = (0..n).map(|i| {
            let y = r * (i as f64 + 0.5) / n as f64;
            let w = 2.0 * (hole * hole - (y - 8.0).powi(2)).max(0.0).sqrt() * r / n as f64;
            [(r - (r * r - (r - y).powi(2)).sqrt()) * w, (r - y) * w]
        }).fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
        is(&s.fillet_edges(r, &e), &format!("round {r} over {hole}"), s.volume() - (1.0 - PI / 4.0) * r * r * 60.0 + gone[0], 1e-6, &mut bad);
        is(&s.chamfer_edges(r, &e), &format!("slope {r} over {hole}"), s.volume() - 0.5 * r * r * 60.0 + gone[1], 1e-6, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The side of a tooth whose top is round by facets, each a degree from the
/// next: its round goes over as many of them as it needs.
#[test]
fn a_round_over_facets() {
    // The top from the corner on, by facets one wide; the flank goes down.
    let deg = std::f64::consts::PI / 180.0;
    let mut top = vec![DVec3::ZERO];
    for k in 0..12 {
        let a = -(k as f64) * deg;
        let last = top[top.len() - 1];
        top.push(last + DVec3::new(-a.cos(), a.sin(), 0.0));
    }
    let end = top[top.len() - 1];
    top.extend([DVec3::new(end.x, -20.0, 0.0), DVec3::new(0.0, -20.0, 0.0)]);
    let s = Solid::extrude(&Edge::polygon(&top).unwrap(), DVec3::Z * 10.0).unwrap();
    let e = picked(&s, &|e| mid(e).distance(DVec3::Z * 5.0) < 1e-6);
    assert_eq!(e.len(), 1);
    for r in [0.8, 1.5, 2.5] {
        let m = s.fillet_edges(r, &e).unwrap_or_else(|e| panic!("{r}: {e}"));
        let (got, want) = (s.volume() - m.volume(), (1.0 - PI / 4.0) * r * r * 10.0);
        // (The top falls away a little: so much less is there to take.)
        assert!(m.is_valid() && got < want * 1.0001 && got > want * 0.96, "{r}: {got}, not {want}");
    }
    // Not over a corner that shows.
    let p = [[0.0, 0.0], [-1.0, 0.0], [-3.0, -0.4], [-3.0, -9.0], [0.0, -9.0]].map(|p| DVec3::new(p[0], p[1], 0.0));
    let s = Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * 6.0).unwrap();
    assert!(s.fillet_edges(2.0, &picked(&s, &|e| mid(e).distance(DVec3::Z * 3.0) < 1e-6)).is_err());
}

/// A bent sheet whose ends run out in a flat strip of a thousandth: a round
/// or chamfer there takes the strip for part of the round wall.
#[test]
fn an_edge_beside_a_strip_too_narrow_to_see() {
    let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
    let k = std::f64::consts::FRAC_1_SQRT_2;
    let line = |a, b| Edge::line(a, b).unwrap();
    let rim = [
        line(p(100.0, -0.001), p(101.0, -0.001)),
        line(p(101.0, -0.001), p(101.0, 0.0)),
        Edge::arc_3pts(p(101.0, 0.0), p(101.0 * k, 101.0 * k), p(0.0, 101.0)).unwrap(),
        line(p(0.0, 101.0), p(0.0, 100.0)),
        Edge::arc_3pts(p(0.0, 100.0), p(100.0 * k, 100.0 * k), p(100.0, 0.0)).unwrap(),
        line(p(100.0, 0.0), p(100.0, -0.001)),
    ];
    let s = Solid::extrude(&rim, DVec3::Z * 20.0).unwrap();
    let e = picked(&s, &|e| mid(e).distance(DVec3::new(101.0, -0.001, 10.0)) < 1e-6);
    assert_eq!(e.len(), 1);
    let mut bad = vec![];
    // (The wall falls away by a thousandth at most over half a millimetre.)
    is(&s.chamfer_edges(0.5, &e), "slope", s.volume() - 0.125 * 20.0, 1e-4, &mut bad);
    is(&s.fillet_edges(0.5, &e), "round", s.volume() - (1.0 - PI / 4.0) * 0.25 * 20.0, 1e-4, &mut bad);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A hollow of short facets, two degrees from each to the next: the edge that
/// was picked gets its whole blend and the others none.
#[test]
fn a_facet_of_a_shallow_hollow() {
    let deg = std::f64::consts::PI / 180.0;
    let made = |side: f64| {
        let mut p = vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 20.0, 0.0)];
        let mut at = DVec3::new(5.0, 15.0, 0.0);
        p.push(DVec3::new(5.0, 20.0, 0.0));
        p.push(at);
        for k in 0..6 {
            let a = (k as f64 * 2.0 - 5.0) * deg;
            at += DVec3::new(a.cos(), a.sin(), 0.0) * side;
            p.push(at);
        }
        p.extend([DVec3::new(at.x, 20.0, 0.0), DVec3::new(at.x + 5.0, 20.0, 0.0), DVec3::new(at.x + 5.0, 0.0, 0.0)]);
        let m = (p[5] + p[6]) / 2.0;
        (Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * 10.0).unwrap(), m + DVec3::Z * 10.0)
    };
    let (s, m) = made(0.5);
    let e = picked(&s, &|e| mid(e).distance(m) < 1e-6);
    assert_eq!(e.len(), 1);
    for (what, got, want) in [("slope", s.chamfer_edges(0.4, &e), 0.08 * 0.5), ("round", s.fillet_edges(0.4, &e), (1.0 - PI / 4.0) * 0.16 * 0.5)] {
        let got = got.unwrap_or_else(|x| panic!("{what}: {x}"));
        let gone = s.volume() - got.volume();
        assert!(got.is_valid() && (gone / want - 1.0).abs() < 1e-3, "{what}: {gone}, not {want}");
    }
    let (s, m) = made(60.0);
    let gone = s.volume() - s.chamfer_edges(0.4, &picked(&s, &|e| mid(e).distance(m) < 1e-6)).unwrap().volume();
    assert!(gone > 0.08 * 60.0 * 0.75 && gone < 0.08 * 60.0 * 1.01, "{gone}");
}

/// Six faces round a hole, or round a boss: one edge of them gets its whole
/// blend, which ends square, though the next faces would cut across it.
#[test]
fn one_side_of_a_faceted_hole() {
    let ring = |r: f64, n: usize| -> Vec<DVec3> { (0..n).map(|k| k as f64 / n as f64 * 2.0 * PI).map(|a| DVec3::new(a.cos(), a.sin(), 0.0) * r).collect() };
    let n = 40;
    let bar = |z: f64, h: f64| Solid::extrude(&Edge::polygon(&ring(10.0, n)).unwrap(), DVec3::Z * h).unwrap().translate(DVec3::Z * z);
    let block = Solid::cylinder(20.0, DVec3::Z * 10.0);
    let join = |a: &Solid, b: &Solid, op| Solid::from(boolean::combine(a.body(), b.body(), op).unwrap().body);
    let (hole, boss) = (join(&block, &bar(-1.0, 12.0), boolean::Op::Cut), join(&block, &bar(10.0, 5.0), boolean::Op::Join));
    let p = ring(10.0, n);
    let (at, side) = ((p[0] + p[1]) / 2.0 + DVec3::Z * 10.0, p[0].distance(p[1]));
    for (s, sign) in [(hole, -1.0), (boss, 1.0)] {
        let e = picked(&s, &|e| mid(e).distance(at) < 1e-6);
        assert_eq!(e.len(), 1);
        for (what, got, want) in [("slope", s.chamfer_edges(1.0, &e), 0.5 * side), ("round", s.fillet_edges(1.0, &e), (1.0 - PI / 4.0) * side)] {
            let m = got.unwrap_or_else(|x| panic!("{what} {sign}: {x}"));
            let d = (m.volume() - s.volume()) * sign;
            assert!(m.is_valid() && (d / want - 1.0).abs() < 1e-3, "{what} {sign}: {d}, not {want}");
        }
    }
}
