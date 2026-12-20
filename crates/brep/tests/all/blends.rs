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
