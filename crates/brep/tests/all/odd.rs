//! Odd shapes (see the example `odd`): turned, drilled, put through each
//! other, rounded, hollowed, lofted, swept. What comes out closes, its
//! triangles lie on it and hold as much, its halves add up.

#[path = "../../examples/odd.rs"]
#[allow(dead_code, clippy::all)]
mod shapes;

use mendy_brep::*;

fn all_right(kind: &str, seeds: impl IntoIterator<Item = u64>) {
    let bad: Vec<String> = seeds.into_iter().flat_map(|s| shapes::wrong(kind, s)).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn turned() {
    all_right("turn", 0..12);
}

#[test]
fn drilled() {
    all_right("drill", (0..13).chain([17, 32]));
}

#[test]
fn crossed() {
    all_right("cross", (0..12).chain([25]));
}

#[test]
fn dressed() {
    all_right("dress", [1, 2, 10, 14]);
}

#[test]
fn lofted() {
    all_right("loft", (2..9).chain([24]));
}

#[test]
fn swept() {
    all_right("sweep", [1, 2, 3, 4, 20, 24]);
}

#[test]
fn touching() {
    all_right("touch", (0..14).chain([39]));
}

/// A hole that touches the rim of a disc from within: its side and the rim go
/// the same way there, and their straight pieces lie in one line.
#[test]
fn a_hole_that_touches_the_rim() {
    let pi = std::f64::consts::PI;
    for r in [1.0, 0.4, 1.7] {
        let s = (&Solid::cylinder(2.0, DVec3::Z * 3.0) - &Solid::cylinder(r, DVec3::Z * 9.0).translate(DVec3::new(2.0 - r, 0.0, -3.0))).build().unwrap();
        assert!((s.volume() - 3.0 * pi * (4.0 - r * r)).abs() < 1e-9, "{}", s.volume());
        let v = crate::help::mesh_volume(s.body(), "crescent");
        assert!((v - s.volume()).abs() < 0.02 * s.volume(), "{r}: triangles hold {v}, not {}", s.volume());
    }
}

/// A path that bends about a place within the profile: what that would make
/// goes through itself.
#[test]
fn a_path_too_tight_for_the_profile() {
    let path = Edge::bspline(&[(0.0, 0.0), (0.5, 4.0), (2.0, 4.3), (2.5, 0.0)].map(|p| DVec3::new(p.0, 0.0, p.1)), BSplineEnd::NotAKnot).unwrap();
    let by = |r: f64| {
        let t = path.start_tangent();
        let a = DVec3::Z.cross(t);
        let e = Edge::circle(r, DVec3::Z).unwrap();
        Solid::sweep(&[e.rotate(DVec3::ZERO, a.normalize(), a.length().asin())], &[path.share()], ProfileOrient::Torsion)
    };
    assert!(by(0.2).unwrap().is_valid());
    let e = by(2.0).err().expect("a fold was accepted").to_string();
    assert!(e.to_lowercase().contains("bends more tightly"), "{e}");
}

/// A round along the foot of a rib that runs into a boss: as wide as the
/// boss's wall is thick, but nothing of it in the boss's hole.
#[test]
fn rounds_stop_behind_a_wall() {
    let at = DVec3::new(-8.0, 0.5, 0.0);
    let add = |hole: bool| {
        let plate = Solid::cube(DVec3::new(-20.0, -20.0, -2.0), DVec3::new(20.0, 20.0, 0.0));
        let rib = (&plate + &Solid::cube(DVec3::new(-12.0, -0.5, 0.0), DVec3::new(0.0, 0.5, 4.0))).build().unwrap();
        let mut s = (&rib + &Solid::cylinder(3.0, DVec3::Z * 5.0)).build().unwrap();
        if hole {
            s = (&s - &Solid::cylinder(1.25, DVec3::Z * 9.0)).build().unwrap();
        }
        let far = |e: &Edge| e.project(at).0.distance(at);
        let e = s.iter_edge().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap().share();
        s.fillet_edges(2.0, &[e]).unwrap().volume() - s.volume()
    };
    let (a, b) = (add(false), add(true));
    assert!(a > 5.0 && (a - b).abs() < 1e-6, "{a} with a solid boss, {b} with a hole in it");
}

/// The free part of a rim, half under a block that is level with it: the round
/// goes the whole way, not only where the block's planes go through it again.
#[test]
fn a_round_beside_a_block_goes_all_the_way() {
    let boss = Solid::cylinder(30.0, DVec3::Z * 40.0);
    let block = Solid::cube(DVec3::new(-60.0, -20.0, 40.0), DVec3::new(0.0, 20.0, 50.0));
    let plate = Solid::cube(DVec3::new(-62.0, -30.0, 40.0), DVec3::new(-54.0, 30.0, 100.0));
    let s = (&(&boss + &block).build().unwrap() + &plate).build().unwrap();
    let at = DVec3::new(30.0, 0.0, 40.0);
    let far = |e: &Edge| e.project(at).0.distance(at);
    let took = |r: f64| {
        let e = s.iter_edge().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap().share();
        s.volume() - s.fillet_edges(r, &[e]).unwrap().volume()
    };
    // By its length of 144.7 mm, less a little at the block.
    for r in [1.0, 3.0, 5.0] {
        let by = took(r) / (0.2146 * r * r * 144.7);
        assert!((0.9..1.02).contains(&by), "{r}: {by}");
    }
}

/// A plate that ends a little inside a cylinder: the notch beside it is too
/// sharp for the ball, which would fill the plate's narrow face up to its far
/// edge and leave that one sharp.
#[test]
fn a_round_that_buries_the_next_edge_is_refused() {
    let plate = Solid::cube(DVec3::new(23.0, -12.0, -20.0), DVec3::new(90.0, 12.0, 20.0));
    let s = (&plate + &Solid::cylinder(25.0, DVec3::Z * 60.0)).build().unwrap();
    let round = |r: f64| {
        let f = s.iter_face().find(|f| f.center().x < 23.001 && f.center().x > 22.999).unwrap();
        let e: Vec<Edge> = f.iter_edge().map(|e| e.share()).collect();
        s.fillet_edges(r, &e)
    };
    assert!(round(0.5).is_err());
    assert!(round(0.2).is_ok_and(|x| x.is_valid()));
}

/// A bevel deeper than the wall behind it is thick does not cut a box in two;
/// one that leaves some of the wall is made.
#[test]
fn a_bevel_does_not_cut_the_wall_through() {
    // A tray, 2 thick; its corners at the bottom.
    let s = (&Solid::cube(DVec3::ZERO, DVec3::new(60.0, 40.0, 30.0)) - &Solid::cube(DVec3::new(2.0, 2.0, 2.0), DVec3::new(58.0, 38.0, 31.0))).build().unwrap();
    let rim: Vec<Edge> = s.iter_edge().filter(|e| e.start_point().z.abs() < 1e-9 && e.end_point().z.abs() < 1e-9).map(|e| e.share()).collect();
    assert_eq!(rim.len(), 4);
    let two = s.chamfer_edges(2.0, &rim).unwrap();
    assert!(two.is_valid() && two.volume() < s.volume());
    // (The inner corner lies 2 * sqrt(2) in.)
    assert!(s.chamfer_edges(5.0, &rim).is_err());
}
