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
        // The three, and one over each end of the fill, that fades.
        assert_eq!(m.iter_face().count(), s.iter_face().count() + 5, "{at:?}");
        let k = if round { 4.0 - PI } else { 2.0 };
        let more = m.volume() - s.volume() + k * (2.0 * 38.0 - 20.0);
        assert!(more < 0.0 && more > -2.0 * k * 8.0, "{more}");
    }
}

/// An edge that runs at a slant past a boss on one of its faces: where the
/// boss stands nearer than the round is wide the round stops at it, and past
/// it the round is whole again, though the edge goes on behind the line of
/// the boss's side.
#[test]
fn a_round_past_a_boss_at_a_slant() {
    let at = [DVec3::ZERO, DVec3::new(40.0, 8.0, 0.0), DVec3::new(40.0, 30.0, 0.0), DVec3::new(0.0, 30.0, 0.0)];
    let plate = Solid::extrude(&(0..4).map(|i| Edge::line(at[i], at[(i + 1) % 4]).unwrap()).collect::<Vec<_>>(), DVec3::Z * 10.0).unwrap();
    // Its corner is 0.2 up from the edge: at x = 20 that is at y = 4.
    let s = Solid::from(boolean::combine(plate.body(), &make::block(DVec3::new(10.0, 4.2, 10.0), DVec3::new(20.0, 20.0, 16.0)), boolean::Op::Join).unwrap().body).clean().unwrap();
    let e = picked(&s, &|e| mid(e).distance(DVec3::new(20.0, 4.0, 10.0)) < 1e-6);
    assert_eq!(e.len(), 1);
    let long = DVec3::new(40.0, 8.0, 0.0).length();
    // How far in the round goes and how deep it is there; its ends are where
    // the plate's sides cut it: at a slant, the same as much more as less.
    let slope = (1.0f64 + 0.04).sqrt();
    for r in [0.1, 0.5, 1.0, 2.0] {
        let m = s.fillet_edges(r, &e).unwrap_or_else(|e| panic!("{r}: {e}"));
        let bare = plate.fillet_edges(r, &picked(&plate, &|e| mid(e).distance(DVec3::new(20.0, 4.0, 10.0)) < 1e-6)).unwrap();
        // What the boss keeps: over its foot, up to the plate's top.
        let n = 2000;
        let kept: f64 = (0..n).map(|i| {
            let x = 10.0 + 10.0 * (i as f64 + 0.5) / n as f64;
            (0..n).map(|j| {
                let y = 4.2 + 3.0 * (j as f64 + 0.5) / n as f64;
                let d = (y - x * 0.2) / slope;
                if d < r { r - (r * r - (r - d) * (r - d)).sqrt() } else { 0.0 }
            }).sum::<f64>()
        }).sum::<f64>() * 10.0 * 3.0 / (n * n) as f64;
        let (got, want) = (s.volume() - m.volume(), plate.volume() - bare.volume() - kept);
        assert!(m.is_valid() && (got - want).abs() < 2e-3 * want, "{r}: {got}, not {want} of {long}");
        mesh_volume(m.body(), "past a boss");
    }
}

/// The same where the post leans, so that its foot is no circle but an
/// ellipse: a smooth face, and no crumbs. And the same of what is left of a
/// block when that is taken from it, which must lose what the other gains.
#[test]
fn a_fill_that_fades_round_a_leaning_bend() {
    let floor = make::block(DVec3::new(-40.0, -40.0, -10.0), DVec3::new(60.0, 60.0, 0.0));
    let all = make::block(DVec3::new(-40.0, -40.0, -10.0), DVec3::new(60.0, 60.0, 40.0));
    let mut bad = vec![];
    for lean in [-12.0, -6.0, 6.0, 12.0] {
        // Its side over the x axis stands upright; the edge up its corner leans
        // along that.
        let c = [DVec3::ZERO, DVec3::X * 30.0, DVec3::new(30.0, 20.0, 0.0), DVec3::Y * 20.0].map(|p| p - DVec3::new(lean, 0.0, 20.0));
        let post = Solid::extrude(&(0..4).map(|i| Edge::line(c[i], c[(i + 1) % 4]).unwrap()).collect::<Vec<_>>(), DVec3::new(lean, 0.0, 20.0) * 2.0).unwrap();
        let post = Solid::from(boolean::combine(post.body(), &make::block(DVec3::new(-60.0, -60.0, -5.0), DVec3::new(60.0, 60.0, 20.0)), boolean::Op::Common).unwrap().body);
        let s = Solid::from(boolean::combine(&floor, post.body(), boolean::Op::Join).unwrap().body).clean().unwrap();
        let hollow = Solid::from(boolean::combine(&all, s.body(), boolean::Op::Cut).unwrap().body).clean().unwrap();
        for r in [1.0, 2.0] {
            let mut moved = vec![];
            for (s, solid) in [(&s, true), (&hollow, false)] {
                let name = format!("{lean} {r} {solid}");
                let e = picked(s, &|e| { let m = mid(e); m.distance(DVec3::new(lean * 0.5, 0.0, 10.0)) < 1e-6 || m.distance(DVec3::X * 15.0) < 1e-6 });
                assert_eq!(e.len(), 2, "{name}");
                let m = match s.fillet_edges(r, &e) { Ok(m) => m.clean().unwrap(), Err(e) => { bad.push(format!("{name}: {e}")); continue } };
                if !m.is_valid() {
                    bad.push(format!("{name}: not sound"));
                }
                let got = m.iter_face().count() as i64 - s.iter_face().count() as i64;
                if got != 3 {
                    bad.push(format!("{name}: {got} more faces and not 3"));
                }
                mesh_volume_but(&m.body().clone(), &name, 2e-2);
                moved.push(m.volume() - s.volume());
            }
            if let [x, y] = moved[..] && (x + y).abs() > 1e-4 {
                bad.push(format!("{lean} {r}: {x} and {y}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// What is filled in or cut along an inner edge ends in the walls it runs to:
/// one face more, and no small piece left on its own at either end.
#[test]
fn a_fill_is_one_with_the_walls_at_its_ends() {
    let l = make::block(DVec3::ZERO, DVec3::new(30.0, 20.0, 5.0));
    let s = Solid::from(boolean::combine(&l, &make::block(DVec3::ZERO, DVec3::new(5.0, 20.0, 25.0)), boolean::Op::Join).unwrap().body).clean().unwrap();
    let e = picked(&s, &|e| mid(e).distance(DVec3::new(5.0, 10.0, 5.0)) < 1e-6);
    assert_eq!((s.iter_face().count(), e.len()), (8, 1));
    for (m, more) in [(s.fillet_edges(2.0, &e).unwrap(), 4.0 - std::f64::consts::PI), (s.chamfer_edges(2.0, &e).unwrap(), 2.0)] {
        assert!(m.is_valid());
        assert_eq!(m.iter_face().count(), 9);
        assert!((m.volume() - s.volume() - more * 20.0).abs() < 1e-6);
    }
}

/// A wall's upright edge rounded and the foot of one side of it filled in, the
/// foot of the other left sharp: the fill fades round the bend, with no flat
/// end. And the same of what is left of a block when that is taken from it.
#[test]
fn a_fill_that_fades_round_a_bend() {
    let floor = make::block(DVec3::new(-30.0, -30.0, -10.0), DVec3::new(30.0, 30.0, 0.0));
    let all = make::block(DVec3::new(-30.0, -30.0, -10.0), DVec3::new(30.0, 30.0, 40.0));
    for turn in [60.0f64, 90.0, 120.0] {
        // A post with one edge up the z axis, its sides this far from straight on.
        let a = (180.0 - turn).to_radians();
        let far = [DVec3::X * 20.0, DVec3::new(a.cos(), a.sin(), 0.0) * 20.0];
        let c = [DVec3::ZERO, far[0], far[0] + DVec3::Y * far[1].y, far[1]];
        let post = Solid::extrude(&(0..4).map(|i| Edge::line(c[i], c[(i + 1) % 4]).unwrap()).collect::<Vec<_>>(), DVec3::Z * 20.0).unwrap();
        let s = Solid::from(boolean::combine(&floor, post.body(), boolean::Op::Join).unwrap().body).clean().unwrap();
        let hollow = Solid::from(boolean::combine(&all, s.body(), boolean::Op::Cut).unwrap().body).clean().unwrap();
        for (r, solid) in [(2.0, true), (3.0, true), (2.0, false)] {
            let s = if solid { &s } else { &hollow };
            let e = picked(s, &|e| { let m = mid(e); m.distance(DVec3::Z * 10.0) < 1e-6 || m.distance(DVec3::X * 10.0) < 1e-6 });
            assert_eq!(e.len(), 2);
            let m = s.fillet_edges(r, &e).unwrap_or_else(|e| panic!("{turn} {r}: {e}")).clean().unwrap();
            let name = format!("{turn} {r} {solid}");
            assert!(m.is_valid(), "{name}");
            // The two, and the one between them.
            let at: Vec<String> = m.iter_face().map(|f| format!("{:.3} {:.3}", f.center(), f.area())).collect();
            assert_eq!(m.iter_face().count(), s.iter_face().count() + 3, "{name} {at:?}");
            // What the round takes off, what the fill puts in along its side
            // from the bend on, and the fading bit: at each angle that much of
            // a square, and as far out as its middle is.
            let t = turn.to_radians();
            let k = 1.0 - PI / 4.0;
            let off = r * r * ((t / 2.0).tan() - t / 2.0) * 20.0;
            let along = r * r * k * (20.0 - r * (t / 2.0).tan());
            let out = bit(1.0).1;
            let n = 4000;
            let bend: f64 = (0..n).map(|i| { let q = r * (((i as f64 + 0.5) / n as f64 * t).cos() - t.cos()) / (1.0 - t.cos()); k * q * q * (r + out * q) * t / n as f64 }).sum();
            let want = (along + bend - off) * if solid { 1.0 } else { -1.0 };
            let got = m.volume() - s.volume();
            assert!((got - want).abs() < 1e-5 * want.abs().max(1.0), "{name}: {got} and not {want}");
            let body = m.body().clone();
            // (Slivers at the point it comes to.)
            mesh_volume_but(&body, &name, 2e-2);
        }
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

/// The mouth of a bore in a round bar, cut in two by a groove across it: the
/// two parts of its rim lie along one line, and their bands, longer than they
/// are, must not lie over each other in the groove's gap.
#[test]
fn two_parts_of_one_rim() {
    let cut = |a: &Solid, b: &topo::Body| Solid::from(boolean::combine(a.body(), b, boolean::Op::Cut).unwrap().body);
    let bar = Solid::cylinder(30.0, DVec3::Z * 60.0).translate(DVec3::Z * -30.0);
    let bored = cut(&bar, Solid::cylinder(8.0, DVec3::X * 40.0).body());
    let s = cut(&bored, &make::block(DVec3::new(27.0, -20.0, -3.0), DVec3::new(35.0, 20.0, 3.0)));
    // On both round faces, above the groove and below it.
    let on = |p: DVec3| (p.truncate().length() - 30.0).abs() < 1e-4 && (p.y.hypot(p.z) - 8.0).abs() < 1e-4 && p.x > 0.0;
    let e = picked(&s, &|e| on(mid(e)));
    // (One of them comes in two pieces, where the bore's seam is.)
    assert!((2..=4).contains(&e.len()), "{}", e.len());
    let r = 1.0;
    let both = s.fillet_edges(r, &e).unwrap();
    let gone = s.volume() - both.volume();
    // The share of the whole rim's round: by the wedge between the two walls
    // along what the groove leaves of it.
    let whole = bored.volume() - bored.fillet_edges(r, &picked(&bored, &|e| on(mid(e)))).unwrap().volume();
    let n = 100_000;
    let rim = |a: f64| DVec3::new((900.0 - 64.0 * a.cos().powi(2)).sqrt(), 8.0 * a.cos(), 8.0 * a.sin());
    let [left, all] = (0..n).map(|k| [k, k + 1].map(|k| rim(k as f64 / n as f64 * 2.0 * PI))).fold([0.0; 2], |s, [p, q]| {
        let turn = (p.truncate().extend(0.0) / 30.0).angle_between(-DVec3::new(0.0, p.y, p.z) / 8.0);
        let w = p.distance(q) * ((turn / 2.0).tan() - turn / 2.0);
        [s[0] + if p.z.abs() < 3.0 { 0.0 } else { w }, s[1] + w]
    });
    let want = whole * left / all;
    assert!(both.is_valid() && (gone / want - 1.0).abs() < 0.02, "{gone}, about {want}");
}

/// The end of a boss, a segment of a circle on a wall: round where it stands
/// out and filled in where it meets the wall. The round runs out over the end
/// of what is filled in, and each is as it is without the other but there.
#[test]
fn a_segment_on_a_wall() {
    let join = |a: &Solid, b: &topo::Body| Solid::from(boolean::combine(a.body(), b, boolean::Op::Join).unwrap().body);
    let wall = Solid::from(make::block(DVec3::new(-130.0, -150.0, 300.0), DVec3::new(130.0, -20.0, 520.0)));
    let s = join(&wall, Solid::cylinder(165.0, DVec3::Z * 120.0).translate(DVec3::Z * 337.0).body());
    let on = |e: &Edge| { let p = mid(e); (p.z - 457.0).abs() < 1e-6 && p.y < -149.0 && p.x.abs() < 1.0 };
    let e = picked(&s, &on);
    assert_eq!(e.len(), 2);
    let by = |e: &[Edge]| s.fillet_edges(1.0, e).unwrap().volume() - s.volume();
    let (one, two, both) = (by(&e[..1]), by(&e[1..]), by(&e));
    assert!(one * two < 0.0 && (one + two - both).abs() < 0.05, "{one} and {two}, but {both}");
}

/// A hole in a free-form wall that comes in halves or quarters (its wall was
/// put together of several bodies): the round over its rim takes off what it
/// does where the hole is whole, and leaves no skin where the parts meet. (The
/// fault this was written after shows only on the parts of a file.)
#[test]
fn a_hole_in_parts() {
    let ring = |z: f64| -> Vec<Edge> {
        let at: Vec<DVec3> = (0..24).map(|i| { let a = 2.0 * PI * i as f64 / 24.0; DVec3::new(a.cos() * (14.0 + z * z * 0.02), a.sin() * (9.0 + z * 0.1), z) }).collect();
        vec![Edge::bspline(&at, BSplineEnd::Periodic).unwrap()]
    };
    let k = Solid::loft([0.0, 4.0, 8.0, 12.0, 16.0].map(ring).iter().map(|r| r.iter()), false).unwrap();
    let way = DVec3::new(0.3, 1.0, 0.1).normalize();
    let o = DVec3::new(0.0, 0.0, 8.0);
    let hole = Solid::cylinder(0.8, way * 40.0).translate(o);
    let k = Solid::from(boolean::combine(k.body(), hole.body(), boolean::Op::Cut).unwrap().body);
    let rim = |e: &Edge| { let p = self::mid(e) - o; let l = (p - way * p.dot(way)).length(); (l - 0.8).abs() < 1e-4 && p.dot(way) > 5.0 };
    let by = |s: &Solid| {
        let e: Vec<Edge> = s.iter_edge().filter(|e| rim(e) && e.length() < 6.0).map(|e| e.share()).collect();
        let m = s.fillet_edges(1.0, &e).unwrap();
        (e.len(), s.volume() - m.volume(), m.area() - s.area(), m.iter_face().count() as i32 - s.iter_face().count() as i32)
    };
    let whole = by(&k);
    let up = way.cross(DVec3::X).normalize();
    for planes in [vec![up], vec![up, way.cross(up)]] {
        let mut parts = vec![k.body().clone()];
        for n in &planes {
            let half = |n: DVec3| Solid::half_space(o, n);
            parts = parts.iter().flat_map(|p| [*n, -*n].map(|n| boolean::combine(p, half(n).body(), boolean::Op::Common).unwrap().body)).collect();
        }
        let s = parts.into_iter().reduce(|a, b| boolean::combine(&a, &b, boolean::Op::Join).unwrap().body).unwrap();
        let s = Solid::from(s);
        let now = by(&s);
        assert!(now.0 >= 2 * planes.len(), "{now:?}");
        assert!((now.1 - whole.1).abs() < 2e-3 && (now.2 - whole.2).abs() < 2e-3, "{now:?}, but whole {whole:?}");
    }
}

/// All of the top of a box whose upright edges are rounded, rounded or
/// bevelled by more than they are: the small rounds end in it. By slices: the
/// rectangle drawn in, but for the corners the small rounds took before.
#[test]
fn more_than_the_corner_is_rounded_by() {
    let v = DVec3::new;
    let (a, b, h, c) = (40.0, 30.0, 20.0, 2.0);
    // What a slice drawn in by `d` has: the rounded corners reach (1 - 1/√2)
    // of `c` along the diagonal; by strips where both are in play.
    let slice = |d: f64| {
        let (w, l) = (a / 2.0 - d, b / 2.0 - d);
        let n = 4000;
        (0..n).map(|i| {
            let x = w * (i as f64 + 0.5) / n as f64;
            let u = x - (a / 2.0 - c);
            let y = if u > 0.0 { b / 2.0 - c + (c * c - u * u).sqrt() } else { b / 2.0 };
            y.min(l) * w / n as f64
        }).sum::<f64>() * 4.0
    };
    // (Last with a round at the other end of the small ones, which they go on into.)
    for (pocket, foot) in [(false, false), (true, false), (false, true)] {
        let x = Solid::cube(v(-a / 2.0, -b / 2.0, 0.0), v(a / 2.0, b / 2.0, h));
        let up: Vec<Edge> = x.iter_edge().filter(|e| (e.start_point().z - e.end_point().z).abs() > 1.0).map(|e| e.share()).collect();
        let x = x.fillet_edges(c, &up).unwrap();
        let low: Vec<Edge> = x.iter_edge().filter(|e| e.start_point().z < 1e-6 && e.end_point().z < 1e-6).map(|e| e.share()).collect();
        let x = if foot { x.fillet_edges(1.5, &low).unwrap() } else { x };
        // The same as a pocket, its floor where the top was.
        let s = if pocket { Solid::from(boolean::combine(Solid::cube(v(-40.0, -40.0, 1.0), v(40.0, 40.0, 50.0)).body(), x.body(), boolean::Op::Cut).unwrap().body) } else { x };
        let top: Vec<Edge> = s.iter_edge().filter(|e| (e.start_point().z - h).abs() < 1e-6 && (e.end_point().z - h).abs() < 1e-6).map(|e| e.share()).collect();
        assert_eq!(top.len(), 8);
        for r in [2.5, 3.0, 5.0] {
            for round in [true, false] {
                let m = if round { s.fillet_edges(r, &top) } else { s.chamfer_edges(r, &top) }.unwrap_or_else(|e| panic!("{r} {round} {pocket} {foot}: {e}"));
                assert!(m.is_valid());
                let n = 400;
                let less: f64 = (0..n).map(|i| {
                    let z = r * (i as f64 + 0.5) / n as f64;
                    let d = if round { r - (r * r - (r - z) * (r - z)).sqrt() } else { r - z };
                    (slice(0.0) - slice(d)) * r / n as f64
                }).sum();
                let got = (m.volume() - s.volume()) * if pocket { 1.0 } else { -1.0 };
                assert!((got - less).abs() < 2e-3 * less, "{r} {round} {pocket} {foot}: {got} for {less}");
            }
        }
    }
}

/// The same where the corner is of narrow flat faces, not of one round one,
/// and just as large as the round: whichever edge comes first.
#[test]
fn as_much_as_a_corner_of_flat_faces() {
    let (n, r) = (12, 5.0f64);
    let mut p = vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(40.0, 0.0, 0.0)];
    p.extend((0..=n).map(|i| { let a = PI / 2.0 * i as f64 / n as f64; DVec3::new(40.0 - r + r * a.cos(), 30.0 - r + r * a.sin(), 0.0) }));
    p.push(DVec3::new(0.0, 30.0, 0.0));
    let s = Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Z * 20.0).unwrap();
    let top = picked(&s, &|e| e.start_point().z > 19.9 && e.end_point().z > 19.9);
    assert_eq!(top.len(), n + 4);
    let mut first: Option<f64> = None;
    for step in [1, 3, 5, 15] {
        let e: Vec<Edge> = (0..top.len()).map(|i| top[(i * step) % top.len()].share()).collect();
        for r in [r, 7.0] {
            let m = s.fillet_edges(r, &e).unwrap_or_else(|e| panic!("{step} {r}: {e}"));
            assert!(m.is_valid());
            let less = s.volume() - m.volume();
            if r == 5.0 {
                assert!((less - *first.get_or_insert(less)).abs() < 0.02 * less, "{step}: {less} and {first:?}");
            }
        }
    }
}

/// An edge that ends between two smaller rounds, on top of a box or at the
/// foot of a post: the same comes of it as when it had been done before them.
/// (A chamfer, or one that fades out in a foot, may take a little less there.)
#[test]
fn a_large_one_after_the_small_ones() {
    let v = DVec3::new;
    let post = boolean::combine(Solid::cube(v(-10.0, -10.0, 0.0), v(20.0, 20.0, 5.0)).body(), Solid::cube(v(0.0, 0.0, 0.0), v(20.0, 20.0, 25.0)).body(), boolean::Op::Join).unwrap().body;
    for (name, s, z) in [("top", Solid::cube(v(0.0, 0.0, 0.0), v(20.0, 20.0, 20.0)), 20.0), ("foot", Solid::from(post), 5.0)] {
        let up = |s: &Solid| picked(s, &|e| e.project(v(0.0, 0.0, 12.0)).0.distance(v(0.0, 0.0, 12.0)) < 1e-6);
        // The two that meet there, and what goes on from them.
        let low = |s: &Solid| picked(s, &|e| {
            let m = mid(e);
            (m.z - z).abs() < 1e-6 && (e.start_point().z - e.end_point().z).abs() < 1e-6 && m.x < 19.0 && m.y < 19.0 && m.x > -1e-6 && m.y > -1e-6
        });
        for big in [2.0, 5.0] {
            for round in [true, false] {
                let large = |s: &Solid| { let e = up(s); assert_eq!(e.len(), 1); if round { s.fillet_edges(big, &e) } else { s.chamfer_edges(big, &e) } };
                let first = large(&s).unwrap();
                let first = first.fillet_edges(1.0, &low(&first)).unwrap();
                let small = s.fillet_edges(1.0, &low(&s)).unwrap();
                let then = large(&small).unwrap_or_else(|e| panic!("{name} {big} {round}: {e}"));
                assert!(then.is_valid());
                let off = if name == "top" && round { 1e-3 } else { 0.05 };
                assert!((then.volume() - first.volume()).abs() < off * (first.volume() - small.volume()).abs(), "{name} {big} {round}: {} and not {}", then.volume() - s.volume(), first.volume() - s.volume());
            }
        }
    }
}

/// A small face at the tip of a gear's tooth: what is taken off goes straight on
/// past its ends, and would come upon the next tooth, which is left alone. The
/// same goes as from that tooth by itself.
#[test]
fn nothing_beyond_a_gap() {
    let gear = |p: &[[f64; 2]]| Solid::extrude(&Edge::polygon(&p.iter().map(|q| DVec3::new(q[0], q[1], 0.0)).collect::<Vec<_>>()).unwrap(), DVec3::Z * 10.0).unwrap();
    let tooth = [
        [-5.239, 21.91], [-5.29, 22.066], [-5.354, 22.411], [-5.379, 22.768], [-5.376, 23.133], [-5.351, 23.505], [-5.305, 23.882], [-5.24, 24.263], [-4.918, 24.353],
        [-4.594, 24.436], [-4.347, 24.139], [-4.118, 23.836], [-3.911, 23.526], [-3.726, 23.211], [-3.569, 22.889], [-3.451, 22.559], [-3.418, 22.398],
    ];
    let next = [
        [-8.82, 20.24], [-8.375, 20.506], [-7.922, 20.758], [-8.0, 20.903], [-8.122, 21.232], [-8.209, 21.579], [-8.27, 21.94], [-8.31, 22.31], [-8.33, 22.689], [-8.331, 23.076], [-8.03, 23.22],
        [-7.726, 23.358], [-7.43, 23.109], [-7.153, 22.849], [-6.895, 22.581], [-6.658, 22.302], [-6.447, 22.013], [-6.274, 21.708], [-6.213, 21.555], [-5.729, 21.74],
    ];
    let alone = gear(&[&[[-5.239, 15.0]][..], &tooth, &[[-3.418, 15.0]]].concat());
    let both = gear(&[&[[-8.82, 15.0]][..], &next, &tooth, &[[-3.418, 15.0]]].concat());
    let gone = [alone, both].map(|s| {
        let e = picked(&s, &|e| mid(e).distance(DVec3::new(-4.756, 24.3945, 10.0)) < 1e-6);
        assert_eq!(e.len(), 1);
        let m = s.chamfer_edges(2.0, &e).unwrap();
        assert!(m.is_valid());
        s.volume() - m.volume()
    });
    assert!(gone[0] > 2.0 && (gone[0] - gone[1]).abs() < 1e-6, "{gone:?}");
}

/// Two tubes of one size that cross: the edge between them flattens out where
/// they touch at the sides, and what is made of it ends there, in one piece.
#[test]
fn where_two_tubes_of_one_size_cross() {
    let r = 8.0;
    let tube = |d: DVec3| Solid::cylinder(r, d * 80.0).translate(-d * 40.0);
    let (a, b) = (DVec3::Y, DVec3::new(0.0, 36f64.to_radians().cos(), 36f64.to_radians().sin()));
    let s = Solid::from(boolean::combine(tube(a).body(), tube(b).body(), boolean::Op::Join).unwrap().body);
    // Between the two at the wide angle.
    let q = (a - b).normalize() * r / 18f64.to_radians().cos();
    let wide = picked(&s, &|e| e.project(q).0.distance(q) < 1e-6);
    assert!(!wide.is_empty());
    for (size, round) in [(0.5, true), (1.0, true), (0.2, false), (0.5, false)] {
        let m = if round { s.fillet_edges(size, &wide[..1]) } else { s.chamfer_edges(size, &wide[..1]) }.unwrap_or_else(|e| panic!("{size} {round}: {e}"));
        assert!(m.is_valid());
        assert!(m.volume() > s.volume());
        let was: Vec<f64> = s.iter_face().map(|f| f.area()).collect();
        let large = m.body().faces.iter().filter(|f| was.iter().all(|a| (a - f.props().area()).abs() > 1e-6) && !matches!(f.s, surf::Surf::Cylinder { .. })).max_by(|x, y| x.props().area().total_cmp(&y.props().area())).unwrap();
        assert!(large.cos().count() <= 6, "{size} {round}: {} edges", large.cos().count());
    }
}

/// A rib with a round top over a bend, set on it at a slant: the sides of the
/// rib are lower at the bend than the ball touches, so that it goes from the
/// side of the rib to its top on one hand before it goes from the flange to the
/// bend on the other. Begun at any edge of its foot; also as a hollow, where
/// as much is taken off as is filled in here.
#[test]
fn from_face_to_face_on_one_side_first() {
    let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
    let (turn, depth, half, r) = (120f64.to_radians(), 10.0, 5.0, 3.0);
    let (last, ahead) = (p(turn.sin(), -turn.cos(), 0.0), p(turn.cos(), turn.sin(), 0.0));
    let middle = p((turn / 2.0).sin(), -(turn / 2.0).cos(), 0.0);
    let line = |a: DVec3, b: DVec3| Edge::line(a, b).unwrap();
    // The room inside of a bent sheet whose inner radius is so large.
    let room = |rho: f64, high: f64, big: f64| {
        let z = DVec3::Z * high;
        let (a, m, b) = (-DVec3::Y * rho - z, middle * rho - z, last * rho - z);
        let (x, v) = (-DVec3::X * big, ahead * big);
        Solid::extrude(&[line(a + x, a), Edge::arc_3pts(a, m, b).unwrap(), line(b, b + v), line(b + v, a + x)], z * 2.0).unwrap()
    };
    let sharp = p(r * (turn / 2.0).tan(), -r, 0.0);
    let l = depth / (turn / 2.0).sin();
    let (from, to) = (sharp - DVec3::X * l, sharp + ahead * l);
    let g = (to - from).normalize();
    let up = { let n = p(-g.y, g.x, 0.0); if n.dot(from - sharp) < 0.0 { -n } else { n } };
    let beam = {
        let (o, z, d) = (from - g * 40.0, DVec3::Z * half, up * 40.0);
        Solid::extrude(&[line(o - z - d, o + z - d), line(o + z - d, o + z - up * half), Edge::arc_3pts(o + z - up * half, o, o - z - up * half).unwrap(), line(o - z - up * half, o - z - d)], g * 120.0).unwrap()
    };
    let b = |s: &Solid| Boolean::<Solid>::from(s);
    let one = |v: Boolean<Solid>| { let mut v = v.build_vec().unwrap(); assert_eq!(v.len(), 1); v.remove(0) };
    let inside = room(r, 12.0, 60.0);
    // The hollow, less the rib; and what is around it, with the rib.
    let hollow = one(b(&inside) - b(&beam));
    let block = one(b(&Solid::cube(p(-80.0, -30.0, -20.0), p(60.0, 90.0, 20.0))) - b(&hollow));
    let foot = |s: &Solid| -> Vec<Edge> {
        let on = |q: DVec3| {
            let high = if q.x < 0.0 { r + q.y } else if last.x * q.y - last.y * q.x < 0.0 { r - q.truncate().length() } else { r - q.dot(last) };
            let d = (from - q).dot(up);
            let off = if d < half { q.z.hypot(half - d) - half } else { q.z.abs() - half };
            high.abs() < 1e-4 && off.abs() < 1e-4
        };
        s.iter_edge().filter(|e| { let v = e.approximation_segments(Tessellation::default()); v.iter().all(|q| on(*q)) && (v.len() > 2 || on((v[0] + v[1]) * 0.5)) }).map(|e| e.share()).collect()
    };
    for (s, sign) in [(&block, 1.0), (&hollow, -1.0)] {
        let edges = foot(s);
        assert!(edges.len() >= 6, "{}", edges.len());
        for r in [0.3, 0.6, 1.0, 1.2] {
            // About a fifth of its square, all along the foot.
            let made = s.fillet_edges(r, &edges).unwrap();
            assert!(boolean::valid(made.body()).is_ok());
            let v = sign * (made.volume() - s.volume());
            assert!((v / (r * r) - 6.5).abs() < 0.2, "{sign} {r}: {v}");
        }
        let all = s.fillet_edges(1.0, &edges).unwrap().volume();
        for e in &edges {
            let x = s.fillet_edges(1.0, [e]).unwrap().volume();
            assert!((x - all).abs() < 1e-3, "{sign}: {x} {all}");
        }
    }
}
