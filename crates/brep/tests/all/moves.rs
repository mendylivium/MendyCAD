//! Shell, offset, draft and faces taken away, against known volumes.

use crate::help::*;
use mendy_brep::*;
use std::f64::consts::PI;

fn mid(e: &Edge) -> DVec3 {
    e.project((e.start_point() + e.end_point()) * 0.5).0
}

fn is(bad: &mut Vec<String>, name: &str, s: Result<Solid, Error>, want: f64) -> Option<Solid> {
    match s {
        Err(e) => bad.push(format!("{name}: {e}")),
        Ok(s) => {
            let v = s.volume();
            if !s.is_valid() {
                bad.push(format!("{name}: not sound"));
            }
            if (v - want).abs() > 1e-7 * (1.0 + want.abs()) {
                bad.push(format!("{name}: volume {v} and not {want} ({} off)", v - want));
            }
            let body = s.body().clone();
            if let Err(e) = std::panic::catch_unwind(|| mesh_volume(&body, name)) {
                bad.push(e.downcast_ref::<String>().cloned().unwrap_or_default());
            }
            return Some(s);
        }
    }
    None
}

fn facing(s: &Solid, d: DVec3) -> Vec<&Face> {
    s.iter_face().filter(|f| f.project(f.center()).1.dot(d) > 0.999 && matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Plane))).collect()
}

fn one(v: Result<Vec<Solid>, Error>) -> Result<Solid, Error> {
    v.and_then(|mut v| if v.len() == 1 { Ok(v.remove(0)) } else { Err(Error::NotOne(v.len())) })
}

#[test]
fn faces_move() {
    let bad = &mut vec![];
    let (a, b, c) = (10.0, 20.0, 30.0);
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(a, b, c));
    let v = a * b * c;
    let none = std::iter::empty::<&Face>;
    let all = |s: &Solid, by: f64| s.offset(by, s.iter_face());
    is(bad, "box larger", all(&cube, 1.0), 12.0 * 22.0 * 32.0);
    is(bad, "box smaller", all(&cube, -1.0), 8.0 * 18.0 * 28.0);
    is(bad, "box shelled, open above", cube.shell(-1.0, facing(&cube, DVec3::Z)), v - 8.0 * 18.0 * 29.0);
    is(bad, "box shelled, closed", cube.shell(-1.0, none()), v - 8.0 * 18.0 * 28.0);
    is(bad, "box shelled outward, open above", cube.shell(1.0, facing(&cube, DVec3::Z)), 12.0 * 22.0 * 31.0 - v);
    is(bad, "a side pushed", one(cube.offset_faces(&[facing(&cube, DVec3::X)[0].id()], 2.0)), 12.0 * 20.0 * 30.0);
    // Round corners.
    let up: Vec<Edge> = cube.iter_edge().filter(|e| e.start_tangent().z.abs() > 0.9).map(|e| e.share()).collect();
    let can = cube.fillet_edges(3.0, &up).unwrap();
    let flat = |a: f64, b: f64, r: f64| a * b - (4.0 - PI) * r * r;
    is(bad, "round box shelled", can.shell(-1.0, facing(&can, DVec3::Z)), flat(a, b, 3.0) * c - flat(8.0, 18.0, 2.0) * 29.0);
    is(bad, "round box shelled thicker than its corners", can.shell(-3.5, facing(&can, DVec3::Z)), flat(a, b, 3.0) * c - 3.0 * 13.0 * 26.5);
    is(bad, "round box larger", all(&can, 1.0), flat(12.0, 22.0, 4.0) * 32.0);
    let soft = cube.fillet_edges(2.0, cube.iter_edge()).unwrap();
    let round = |a: f64, b: f64, c: f64, r: f64| {
        let (x, y, z) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
        x * y * z + 2.0 * r * (x * y + y * z + z * x) + PI * r * r * (x + y + z) + 4.0 / 3.0 * PI * r * r * r
    };
    let vs = round(a, b, c, 2.0);
    is(bad, "soft box larger", all(&soft, 1.0), round(12.0, 22.0, 32.0, 3.0));
    is(bad, "soft box smaller", all(&soft, -1.0), round(8.0, 18.0, 28.0, 1.0));
    is(bad, "soft box shelled", soft.shell(-1.0, none()), vs - round(8.0, 18.0, 28.0, 1.0));
    is(bad, "soft box shelled thick", soft.shell(-3.0, none()), vs - 4.0 * 14.0 * 24.0);
    // Rounds taken off again.
    let rounds = |s: &Solid| s.iter_face().filter(|f| !matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Plane))).map(|f| f.id()).collect::<Vec<_>>();
    is(bad, "corners made sharp", one(can.delete_faces(&rounds(&can))), v);
    is(bad, "all made sharp", one(soft.delete_faces(&rounds(&soft))), v);
    // A round post and a hole.
    let post = Solid::cylinder(5.0, DVec3::Z * 12.0);
    is(bad, "post shelled", post.shell(-1.0, facing(&post, DVec3::Z)), PI * (25.0 * 12.0 - 16.0 * 11.0));
    is(bad, "post larger", all(&post, 1.0), PI * 36.0 * 14.0);
    let rim: Vec<Edge> = post.iter_edge().filter(|e| e.start_point().z > 11.0).map(|e| e.share()).collect();
    let soft = post.fillet_edges(2.0, &rim).unwrap();
    is(bad, "rim made sharp", one(soft.delete_faces(&[soft.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Torus { .. }))).unwrap().id()])), PI * 25.0 * 12.0);
    let dish = soft.shell(-1.0, facing(&soft, -DVec3::Z));
    let cap = |r: f64, h: f64, t: f64| {
        let q = t * t * (1.0 - PI / 4.0);
        let m = (t * t * t / 2.0 - PI * t * t / 4.0 * (t - 4.0 * t / (3.0 * PI))) / q;
        PI * r * r * h - 2.0 * PI * (r - m) * q
    };
    is(bad, "cup with a soft rim", dish, cap(5.0, 12.0, 2.0) - cap(4.0, 11.0, 1.0));
    let holed = (&cube - &Solid::cylinder(3.0, DVec3::Z * 40.0).translate(DVec3::new(5.0, 10.0, -5.0))).build().unwrap();
    is(bad, "hole filled", one(holed.delete_faces(&rounds(&holed))), v);
    is(bad, "hole made wider", one(holed.offset_faces(&rounds(&holed), -1.0)), v - PI * 16.0 * c);
    is(bad, "holed shelled", holed.shell(-1.0, facing(&holed, DVec3::Z)), v - PI * 9.0 * c - (8.0 * 18.0 - PI * 16.0) * 29.0);
    // Drafts.
    let sides: Vec<u64> = cube.iter_face().filter(|f| f.project(f.center()).1.z.abs() < 0.1).map(|f| f.id()).collect();
    let g = 0.1f64;
    let frustum = |a: f64, b: f64, h: f64, t: f64| {
        let (x, y) = (a - 2.0 * h * t, b - 2.0 * h * t);
        h / 3.0 * (a * b + x * y + (a * b * x * y).sqrt()).max(0.0) + 0.0 * t
    };
    // The middle of a tapered box is not of the same shape: by Simpson.
    let simpson = |f: &dyn Fn(f64) -> f64, h: f64| h / 6.0 * (f(0.0) + 4.0 * f(h / 2.0) + f(h));
    let _ = frustum;
    let t = g.tan();
    let want = simpson(&|z| (a - 2.0 * z * t) * (b - 2.0 * z * t), c);
    is(bad, "drafted box", one(cube.draft_faces(&sides, DVec3::Z, DVec3::ZERO, DVec3::Z, g)), want);
    let sides: Vec<u64> = can.iter_face().filter(|f| f.project(f.center()).1.z.abs() < 0.1).map(|f| f.id()).collect();
    let want = simpson(&|z| flat(a - 2.0 * z * 0.05f64.tan(), b - 2.0 * z * 0.05f64.tan(), 3.0 - z * 0.05f64.tan()), c);
    is(bad, "drafted box with round corners", one(can.draft_faces(&sides, DVec3::Z, DVec3::ZERO, DVec3::Z, 0.05)), want);
    let side: Vec<u64> = rounds(&post);
    let want = simpson(&|z| PI * (5.0 - z * t) * (5.0 - z * t), 12.0);
    is(bad, "drafted post", one(post.draft_faces(&side, DVec3::Z, DVec3::ZERO, DVec3::Z, g)), want);
    // Where two pipes meet, the edge is a spline.
    let pipes = (&Solid::cylinder(5.0, DVec3::Z * 30.0) + &Solid::cylinder(3.0, DVec3::X * 15.0).translate(DVec3::Z * 15.0)).build().unwrap();
    let same = (&Solid::cylinder(4.0, DVec3::Z * 28.0).translate(DVec3::Z) + &Solid::cylinder(2.0, DVec3::X * 14.0).translate(DVec3::Z * 15.0)).build().unwrap();
    is(bad, "pipes smaller", all(&pipes, -1.0), same.volume());
    // A chamfer taken off.
    let edge: Vec<Edge> = cube.iter_edge().filter(|e| (mid(e) - DVec3::new(5.0, 0.0, 30.0)).length() < 1e-6).map(|e| e.share()).collect();
    let cut = cube.chamfer_edges(2.0, &edge).unwrap();
    let slope: Vec<u64> = cut.iter_face().filter(|f| f.project(f.center()).1.abs().max_element() < 0.9).map(|f| f.id()).collect();
    is(bad, "chamfer taken off", one(cut.delete_faces(&slope)), v);
    if cube.offset(-6.0, cube.iter_face()).is_ok() {
        bad.push("a box offset to nothing was made".into());
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// Faces taken away where others stand on them: a clip on the floor of a cup,
/// round the foot of a rib on its wall, which goes down to the floor again.
#[test]
fn a_clip_round_a_rib() {
    let bad = &mut vec![];
    let cup = (&Solid::cylinder(15.0, DVec3::Z * 30.0) - &Solid::cylinder(10.0, DVec3::Z * 30.0).translate(DVec3::Z * 5.0)).build().unwrap();
    let ribbed = (&cup + &Solid::cylinder(1.0, DVec3::Z * 24.0).translate(DVec3::new(9.8, 0.0, 5.0))).build().unwrap();
    let ribbed = ribbed.clean().unwrap();
    let held = (&ribbed + &Solid::cube(DVec3::new(7.0, -3.0, 5.0), DVec3::new(11.0, 3.0, 7.0))).build().unwrap().clean().unwrap();
    let clip: Vec<u64> = held
        .iter_face()
        .filter(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Plane)))
        .filter(|f| { let c = f.center(); c.x > 6.9 && c.z > 5.1 && c.z < 7.1 })
        .map(|f| f.id())
        .collect();
    assert_eq!(clip.len(), 4);
    let made = is(bad, "clip taken off", one(held.delete_faces(&clip)), ribbed.volume());
    if let Some(m) = made {
        let n = [&ribbed, &m].map(|s| s.iter_face().count());
        if n[0] != n[1] {
            bad.push(format!("{} faces and not {}", n[1], n[0]));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// The flat end of a bent sheet taken away, where an arc comes into it
/// smoothly: the arc goes on, round the bend as well.
#[test]
fn an_arc_that_goes_on_round_a_bend() {
    let bad = &mut vec![];
    let bent = |x: f64, z: f64, r: f64| {
        let c = Solid::cube(DVec3::new(-20.0, 0.0, -25.0), DVec3::new(x, 50.0, z));
        let e: Vec<Edge> = c.iter_edge().filter(|e| mid(e).distance(DVec3::new(x, 25.0, z)) < 1e-9).map(|e| e.share()).collect();
        c.fillet_edges(r, &e).unwrap()
    };
    let sheet = (&bent(22.0, 0.0, 2.0) - &bent(21.0, -1.0, 1.0)).build().unwrap();
    let arc = Solid::cylinder(99.0, DVec3::Z * 60.0).translate(DVec3::new(0.0, -79.0, -40.0));
    let want = (&sheet - &arc).build().unwrap();
    let cut = (&want - &Solid::cube(DVec3::new(0.0, -5.0, -40.0), DVec3::new(30.0, 20.0, 10.0))).build().unwrap().clean().unwrap();
    let end = cut.iter_face().filter(|f| { let c = f.center(); (c.y - 20.0).abs() < 1e-9 && c.x > 0.0 }).map(|f| f.id()).collect::<Vec<_>>();
    assert_eq!(end.len(), 1);
    is(bad, "the end", one(cut.delete_faces(&end)), want.volume());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A bend taken away where a tab goes on beyond one of its ends: the corner
/// there belongs to the tab as well and stays, and the sharp one is new.
#[test]
fn a_bend_beside_a_tab() {
    let bad = &mut vec![];
    let r = 2.0;
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(40.0, 20.0, 20.0));
    let e: Vec<Edge> = cube.iter_edge().filter(|e| mid(e).distance(DVec3::new(20.0, 20.0, 20.0)) < 1e-9).map(|e| e.share()).collect();
    let round = cube.fillet_edges(r, &e).unwrap();
    for (name, to, y) in [("a tab", 50.0, 18.0), ("one at each end", 50.0, 18.0)] {
        let from = if name == "a tab" { 10.0 } else { -10.0 };
        let tab = Solid::cube(DVec3::new(from, 0.0, 0.0), DVec3::new(to, y, 20.0));
        let s: Solid = (&round.share() + &tab).build().unwrap();
        let want = s.volume() + (1.0 - PI / 4.0) * r * r * 40.0;
        let bend = s.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cylinder { .. }))).unwrap().id();
        is(bad, name, one(s.delete_faces(&[bend])), want);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A flat face between rounds: pushed toward them it is cut off by them,
/// pulled away from them it stands on its own.
#[test]
fn a_flat_top_between_rounds() {
    use std::f64::consts::PI;
    // A rod of 40 whose rim is round by 10, hollow from below to just under
    // where the round ends.
    let rod = |r: f64, z0: f64, z1: f64| Solid::cylinder(r, DVec3::Z * (z1 - z0)).translate(DVec3::Z * z0);
    let rim = |s: &Solid, z: f64, r: f64| -> Vec<Edge> { s.iter_edge().filter(|e| (mid(e).z - z).abs() < 1e-9 && (mid(e).truncate().length() - r).abs() < 1e-9).map(|e| e.share()).collect() };
    let post = (&rod(40.0, 0.0, 42.0) - &rod(20.0, 0.0, 30.0)).build().unwrap();
    let post = post.fillet_edges(10.0, &rim(&post, 42.0, 40.0)).unwrap();
    // What is above `10 - h` in the round, as rings of it.
    let over = |h: f64| {
        let (n, q) = (20000, h / 20000.0);
        (0..n).map(|i| { let d = (i as f64 + 0.5) * q; let r = 30.0 + (20.0 * d - d * d).sqrt(); PI * r * r * q }).sum::<f64>()
    };
    let top = |s: &Solid| s.iter_face().find(|f| f.center().z > 41.99).unwrap().id();
    let mut bad = vec![];
    for (by, want) in [(-2.0, -over(2.0)), (-0.1, -over(0.1)), (-11.0, -over(10.0) - 1600.0 * PI), (2.0, 1800.0 * PI)] {
        is(&mut bad, &format!("top by {by}"), one(post.offset_faces(&[top(&post)], by)), post.volume() + want);
    }
    // The floor of a pocket with a round foot: raised, and lowered.
    let cup = (&rod(40.0, 0.0, 30.0) - &rod(20.0, 10.0, 30.0)).build().unwrap();
    let cup = cup.fillet_edges(5.0, &rim(&cup, 10.0, 20.0)).unwrap();
    let floor = cup.iter_face().find(|f| (f.center().z - 10.0).abs() < 1e-9 && f.center().truncate().length() < 1e-6).unwrap().id();
    let up = |h: f64| { let (n, q) = (20000, h / 20000.0); (0..n).map(|i| { let d = (i as f64 + 0.5) * q; let r = 15.0 + (10.0 * d - d * d).sqrt(); PI * r * r * q }).sum::<f64>() };
    for (by, want) in [(3.0, up(3.0)), (-2.0, -PI * 225.0 * 2.0)] {
        is(&mut bad, &format!("floor by {by}"), one(cup.offset_faces(&[floor], by)), cup.volume() + want);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Faces slid and turned, with those around them reaching them there.
#[test]
fn faces_carried() {
    let bad = &mut vec![];
    let (a, b, c) = (10.0, 20.0, 30.0);
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(a, b, c));
    let v = a * b * c;
    let side = [facing(&cube, DVec3::X)[0].id()];
    // Along itself a flat face goes nowhere.
    is(bad, "a side slid askew", one(cube.place_faces(&side, None, DVec3::new(2.0, 3.0, 1.0))), 12.0 * b * c);
    let turn = |d: f64, at: DVec3| Some((at, DVec3::Y, d.to_radians()));
    is(bad, "a side turned", one(cube.place_faces(&side, turn(5.0, DVec3::new(a, 0.0, 0.0)), DVec3::ZERO)), v + b * c * c * 5f64.to_radians().tan() / 2.0);
    let hole = |x: f64, y: f64, r: f64| Solid::cylinder(r, DVec3::Z * 60.0).translate(DVec3::new(x, y, -10.0));
    let round = |s: &Solid, x: f64, y: f64| vec![s.iter_face().find(|f| f.center().truncate().distance(glam::DVec2::new(x, y)) < 1e-6 && matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cylinder { .. }))).unwrap().id()];
    let cut = |a: &Solid, b: Solid| -> Solid { boolean::combine(a.body(), b.body(), boolean::Op::Cut).unwrap().body.into() };
    let two = cut(&cut(&cube, hole(5.0, 5.0, 2.0)), hole(5.0, 14.0, 2.0));
    let left = v - 2.0 * PI * 4.0 * c;
    let first = round(&two, 5.0, 5.0);
    is(bad, "a hole slid", one(two.place_faces(&first, None, DVec3::new(1.0, 2.0, 0.0))), left);
    is(bad, "a hole leant", one(two.place_faces(&first, Some((DVec3::new(5.0, 5.0, 15.0), DVec3::X, 0.1)), DVec3::ZERO)), v - PI * 4.0 * c * (1.0 + 1.0 / 0.1f64.cos()));
    // Into the other one, through the side, and out of the body.
    for by in [DVec3::Y * 7.0, DVec3::X * 4.0, DVec3::X * 20.0] {
        if let Ok(m) = two.place_faces(&first, None, by) {
            bad.push(format!("a hole slid by {by} gave {}", m[0].volume()));
        }
    }
    // A wall of a groove turned on a lathe, slid sideways: its neighbours are
    // round, and stay where they are.
    let (k, r, q) = (2.5, 30.0, 39.0);
    let half = [DVec3::new(q, 0.0, 0.0), DVec3::new(q, 0.0, 5.4), DVec3::new(r, 0.0, 5.4 + (q - r) / k), DVec3::new(r, 0.0, 20.0), DVec3::new(0.0, 0.0, 20.0), DVec3::ZERO];
    let edges: Vec<Edge> = (0..6).map(|i| Edge::line(half[i], half[(i + 1) % 6]).unwrap()).collect();
    let pulley = Solid::revolve(&edges, DVec3::ZERO, DVec3::Z, 2.0 * PI).unwrap();
    let cone = pulley.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cone { .. }))).unwrap().id();
    let s = 1.0;
    // What it goes down by, over the ring: the mean distance from a point `s`
    // off the middle, less the distance from the middle.
    let n = 2000;
    let mut more = 0.0;
    for i in 0..n {
        let x = r + (q - r) * (i as f64 + 0.5) / n as f64;
        let mean = (0..720).map(|j| { let a = (j as f64 + 0.5) / 720.0 * 2.0 * PI; (x * x + s * s - 2.0 * x * s * a.cos()).sqrt() }).sum::<f64>() / 720.0;
        more += 2.0 * PI * x * (q - r) / n as f64 * (mean - x) / k;
    }
    match one(pulley.place_faces(&[cone], None, DVec3::X * s)) {
        Err(e) => bad.push(format!("a cone slid: {e}")),
        Ok(m) => if !m.is_valid() || (m.volume() - pulley.volume() + more).abs() > 1e-3 { bad.push(format!("a cone slid: {} and not {}", m.volume() - pulley.volume(), -more)) },
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A hole with many sides, one of them open: the walls around it meet in
/// corners. Those beside the open one end where it goes on straight, or, where
/// that would cut them to wedges longer than their faces, square to those.
#[test]
fn walls_round_a_hole_with_many_sides() {
    let (a, h, t) = (15.0, 10.0, 1.0);
    for n in [18usize, 24, 40] {
        let half = PI / n as f64;
        let at = |i: usize| DVec3::new((2.0 * half * i as f64).cos(), (2.0 * half * i as f64).sin(), 0.0) * (a / half.cos());
        let edges: Vec<Edge> = (0..n).map(|i| Edge::line(at(i), at((i + 1) % n)).unwrap()).collect();
        let tool = Solid::extrude(&edges, DVec3::Z * h).unwrap();
        let block = Solid::cube(DVec3::new(-30.0, -30.0, 0.0), DVec3::new(30.0, 30.0, h));
        let s: Solid = boolean::combine(block.body(), tool.body(), boolean::Op::Cut).unwrap().body.into();
        let side = s.iter_face().find(|f| (f.center().truncate().length() - a).abs() < 1e-6 && f.center().y.abs() < a).unwrap();
        let m = s.shell(-t, [side]).unwrap();
        let sides = |a: f64| n as f64 * a * a * half.tan();
        let wide = 2.0 * a * half.tan();
        let wedge = t / (2.0 * half).tan();
        let gone = (h - 2.0 * t) * (58.0 * 58.0 - sides(a + t) + wide * t + 2.0 * t * t * half.tan() + if wedge < wide { wedge * t } else { 0.0 });
        assert!(m.is_valid() && (s.volume() - m.volume() - gone).abs() < 1e-6 * gone, "{n}: {} and not {gone}", s.volume() - m.volume());
    }
}

/// One wall of a pocket or a side of a boss cannot go alone where those beside
/// it run on in parallel: the pocket is filled then, the boss taken off.
#[test]
fn a_wall_of_a_pocket_taken_away() {
    let bad = &mut vec![];
    let (cut, join) = (boolean::Op::Cut, boolean::Op::Join);
    let op = |a: &Solid, b: &Solid, o: boolean::Op| -> Solid { boolean::combine(a.body(), b.body(), o).unwrap().body.into() };
    let cube = |x: [f64; 3], y: [f64; 3]| Solid::cube(DVec3::from(x), DVec3::from(y));
    let block = cube([0.0; 3], [40.0, 30.0, 10.0]);
    let near = |s: &Solid, p: [f64; 3]| s.iter_face().min_by(|a, b| a.center().distance(DVec3::from(p)).total_cmp(&b.center().distance(DVec3::from(p)))).unwrap().id();
    let hole = cube([10.0, 10.0, -5.0], [20.0, 20.0, 15.0]);
    let through = op(&block, &hole, cut);
    is(bad, "a wall of a hole through", one(through.delete_faces(&[near(&through, [10.0, 15.0, 5.0])])), block.volume());
    let pocket = op(&block, &cube([10.0, 10.0, 4.0], [20.0, 20.0, 15.0]), cut);
    is(bad, "a wall of a pocket", one(pocket.delete_faces(&[near(&pocket, [15.0, 10.0, 7.0])])), block.volume());
    let up: Vec<Edge> = hole.iter_edge().filter(|e| e.start_tangent().z.abs() > 0.9).map(|e| e.share()).collect();
    let round = op(&block, &hole.fillet_edges(2.0, &up).unwrap(), cut);
    is(bad, "a wall of a hole with round corners", one(round.delete_faces(&[near(&round, [10.0, 15.0, 5.0])])), block.volume());
    let boss = op(&block, &cube([10.0, 10.0, 5.0], [20.0, 20.0, 15.0]), join);
    // A groove turned into a rod: one of its walls.
    let half = [[0.0, 0.0], [4.0, 0.0], [4.0, 10.0], [3.0, 11.0], [3.0, 15.0], [4.0, 16.0], [4.0, 30.0], [0.0, 30.0]].map(|p: [f64; 2]| DVec3::new(p[0], 0.0, p[1]));
    let edges: Vec<Edge> = (0..8).map(|i| Edge::line(half[i], half[(i + 1) % 8]).unwrap()).collect();
    let rod = Solid::revolve(&edges, DVec3::ZERO, DVec3::Z, 2.0 * PI).unwrap();
    let wall = rod.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cone { .. })) && f.center().z < 12.0).unwrap().id();
    is(bad, "a wall of a groove", one(rod.delete_faces(&[wall])), PI * 16.0 * 30.0);
    is(bad, "a side of a boss", one(boss.delete_faces(&[near(&boss, [10.0, 15.0, 12.5])])), block.volume());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A draft that makes a face thicker than the one beside it: a step of a
/// shaft drafted from a plane far off, so that the flat between it and the
/// thicker step turns about (it faced down, and faces up now). And a draft
/// of a body made of two blocks that touch along an edge, which stays.
#[test]
fn drafts_past_and_beside() {
    let mut bad = vec![];
    let g = 3f64.to_radians();
    let shaft = (&Solid::cylinder(10.0, DVec3::Z * 26.0) + &Solid::cylinder(20.0, DVec3::Z * 14.0).translate(DVec3::Z * 26.0)).build().unwrap();
    // With a bore up the middle, as a gear shaft.
    let shaft = (&shaft - &Solid::cylinder(3.0, DVec3::Z * 30.0)).build().unwrap();
    let thin: Vec<u64> = shaft.iter_face().filter(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cylinder { radius }) if (radius - 10.0).abs() < 1e-9)).map(|f| f.id()).collect();
    assert!(!thin.is_empty());
    let r = |z: f64| 10.0 + (300.0 - z) * g.tan();
    let want = PI * 26.0 / 3.0 * (r(0.0) * r(0.0) + r(0.0) * r(26.0) + r(26.0) * r(26.0)) + PI * 400.0 * 14.0 - PI * 9.0 * 30.0;
    assert!(r(26.0) > 20.0);
    // (Each face stays one: nothing is cut off and put on to get there.)
    // The faces that did not move are the same faces still.
    let whole = |bad: &mut Vec<String>, name: &str, was: &Solid, s: Option<Solid>| {
        let Some(s) = s else { return };
        if s.iter_face().count() != was.iter_face().count() {
            bad.push(format!("{name}: {} faces, not {}", s.iter_face().count(), was.iter_face().count()));
        }
        let kept: Vec<u64> = s.iter_face().map(|f| f.id()).collect();
        let far = was.iter_face().filter(|f| f.center().z > 39.0 || f.center().x > 19.0).filter(|f| !kept.contains(&f.id())).count();
        if far > 0 {
            bad.push(format!("{name}: {far} faces that stayed where they were were made again"));
        }
    };
    let s = is(&mut bad, "a step drafted past the next", one(shaft.draft_faces(&thin, DVec3::Z, DVec3::Z * 300.0, DVec3::Z, g)), want);
    whole(&mut bad, "a step drafted past the next", &shaft, s);
    // Two blocks on one edge.
    // (Drawn out by hand, from an outline that comes back to the corner
    // where the blocks meet: one vertex, and one edge up from it.)
    let blocks = {
        use mendy_brep::{curve::Curve, make::prism, surf::Surf, topo::{edge, face, vert, Co}};
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0), (10.0, 10.0), (0.0, 10.0)].map(|(x, y)| DVec3::new(x, y, 0.0));
        let mut vs: Vec<_> = pts.iter().map(|p| vert(*p)).collect();
        vs[6] = vs[2].clone();
        let es: Vec<_> = (0..8).map(|i| { let (c, a, b) = Curve::line(pts[i], pts[(i + 1) % 8]).unwrap(); edge(c, a, b, vs[i].clone(), vs[(i + 1) % 8].clone()) }).collect();
        Solid::new(prism(&face(Surf::plane(pts[0], DVec3::Z), false, vec![es.iter().map(|e| Co::new(e, true)).collect()]), DVec3::Z * 10.0))
    };
    assert!(blocks.is_valid() && (blocks.volume() - 2000.0).abs() < 1e-9);
    let side: Vec<u64> = facing(&blocks, -DVec3::X).iter().filter(|f| f.center().x.abs() < 1e-9).map(|f| f.id()).collect();
    assert_eq!(side.len(), 1);
    let s = is(&mut bad, "a block drafted beside another on its edge", one(blocks.draft_faces(&side, DVec3::Z, DVec3::ZERO, DVec3::Z, g)), 2000.0 - 500.0 * g.tan());
    whole(&mut bad, "a block drafted beside another on its edge", &blocks, s);
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// A face split in two in its plane, one half drafted: a step wall goes
/// between the halves, square to them, and one face more is all.
#[test]
fn drafts_half_a_face() {
    let mut bad = vec![];
    let g = 3f64.to_radians();
    let low = Solid::cube(DVec3::ZERO, DVec3::new(10.0, 10.0, 5.0));
    let two = (&low + &low.clone().translate(DVec3::Z * 5.0)).build().unwrap();
    let halves = facing(&two, DVec3::X);
    assert_eq!(halves.len(), 2, "the side is two faces");
    let side: Vec<u64> = halves.iter().filter(|f| f.center().z < 5.0).map(|f| f.id()).collect();
    // Turned about the top: it leans out below when pulled up.
    let swept = 10.0 * g.tan() * (10.0 * 5.0 - 12.5);
    for (pull, want) in [(DVec3::Z, 1000.0 + swept), (-DVec3::Z, 1000.0 - swept)] {
        let name = format!("half a side drafted, pulled {pull}");
        if let Some(s) = is(&mut bad, &name, one(two.draft_faces(&side, pull, DVec3::Z * 10.0, DVec3::Z, g)), want) {
            if s.iter_face().count() != two.iter_face().count() + 1 {
                bad.push(format!("{name}: {} faces, not {}", s.iter_face().count(), two.iter_face().count() + 1));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// A round face that goes on smoothly into other round ones takes them with
/// it: a rod with a round end made thinner, or thicker, where its side is given.
#[test]
fn a_pipe_offset_whole() {
    let bad = &mut vec![];
    let pill = (&Solid::cylinder(10.0, DVec3::Z * 50.0) + &Solid::sphere(10.0).translate(DVec3::Z * 50.0)).build().unwrap();
    let side = pill.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cylinder { .. }))).unwrap().id();
    assert_eq!(pill.iter_face().count(), 3);
    for by in [-1.0, 1.0] {
        let r: f64 = 10.0 + by;
        is(bad, &format!("side by {by}"), one(pill.offset_faces(&[side], by)), PI * r * r * 50.0 + PI * r.powi(3) * 2.0 / 3.0);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The bottom of a blind hole taken away: its wall goes on through the body,
/// which changes it less than filling the hole would.
#[test]
fn bottom_of_a_hole() {
    let rod = Solid::cylinder(4.0, DVec3::Z * 30.0).translate(DVec3::new(20.0, 15.0, 5.0));
    let s: Solid = boolean::combine(Solid::cube(DVec3::ZERO, DVec3::new(40.0, 30.0, 20.0)).body(), rod.body(), boolean::Op::Cut).unwrap().body.into();
    let bottom = s.iter_face().find(|f| (f.center() - DVec3::new(20.0, 15.0, 5.0)).length() < 1e-6).unwrap().id();
    let v = s.delete_faces(&[bottom]).unwrap();
    assert_eq!(v.len(), 1);
    let gone = s.volume() - v[0].volume();
    assert!((gone - std::f64::consts::PI * 16.0 * 5.0).abs() < 1e-6 * s.volume(), "{gone}");
}

/// A tray made in a plate from below: its rim taken away, the plate would close
/// over the pocket, whose walls come through it from the other side. That is no
/// solid, and it is told so.
#[test]
fn a_face_does_not_close_over_what_comes_through_it() {
    let block = |x: [f64; 3], y: [f64; 3]| Solid::cube(DVec3::from_array(x), DVec3::from_array(y));
    let plate = block([-20.0, -20.0, 0.0], [20.0, 20.0, 1.0]);
    let tray = (&(&plate + &block([-10.0, -5.0, 0.5], [10.0, 5.0, 5.0])).build().unwrap() - &block([-9.0, -4.0, -1.0], [9.0, 4.0, 4.0])).build().unwrap();
    let side = tray.iter_face().find(|f| (f.center() - DVec3::new(0.0, -5.0, 3.0)).length() < 1e-6).unwrap().id();
    if let Ok(v) = tray.delete_faces(&[side]) {
        assert!(v.iter().all(Solid::is_valid));
    }
}

/// A rod between two balls made thicker than they are swallows them: nothing
/// ends it any more, so it cannot be done.
#[test]
fn a_rod_thicker_than_what_ends_it() {
    let ball = |x: f64| Solid::sphere(18.0).translate(DVec3::new(x, 0.0, 0.0));
    let rod = Solid::cylinder(14.0, DVec3::X * 200.0);
    let s = (&(&rod + &ball(0.0)).build().unwrap() + &ball(200.0)).build().unwrap();
    let side = s.iter_face().find(|f| (f.center() - DVec3::X * 100.0).length() < 1.0).unwrap().id();
    assert!(s.offset_faces(&[side], 2.0).is_ok());
    assert!(s.offset_faces(&[side], 5.0).is_err());
}

/// A sheet moved in by as much as it is thick is gone there: that is told, and
/// not what is left of the rest of it in pieces.
#[test]
fn a_sheet_moved_right_through() {
    let c = |a: [f64; 3], b: [f64; 3]| Solid::cube(DVec3::from(a), DVec3::from(b));
    let s = (&c([0.0, 0.0, 0.0], [100.0, 60.0, 1.0]) + &c([0.0, 0.0, 0.0], [1.0, 60.0, 40.0])).build().unwrap();
    let top = s.iter_face().find(|f| (f.center().z - 1.0).abs() < 1e-9 && f.area() > 5000.0).unwrap().id();
    let half = s.offset_faces(&[top], -0.5).unwrap();
    assert!((half[0].volume() - (s.volume() - 99.0 * 60.0 * 0.5)).abs() < 1e-6);
    assert!(s.offset_faces(&[top], -1.0).is_err());
    assert!(s.offset_faces(&[top], -1.5).is_err());
}

/// The bend of a rod or a pipe taken away: both ends go on to a mitre.
#[test]
fn a_bend_becomes_a_mitre() {
    let mut bad = vec![];
    let v3 = DVec3::new;
    for turn in [30.0f64, 90.0, 120.0] {
        let (a, big) = (turn.to_radians(), 12.0);
        // Along x, round, and on for 25.
        let at = |k: f64| v3(20.0 + big * k.sin(), big * (1.0 - k.cos()), 0.0);
        let on = v3(a.cos(), a.sin(), 0.0);
        let way = [Edge::line(DVec3::ZERO, at(0.0)).unwrap(), Edge::arc_3pts(at(0.0), at(a * 0.5), at(a)).unwrap(), Edge::line(at(a), at(a) + on * 25.0).unwrap()];
        let pipe = |r: f64| Solid::sweep(&[Edge::circle(r, DVec3::X).unwrap()], &way, ProfileOrient::Torsion).unwrap();
        let long = 45.0 + 2.0 * big * (a * 0.5).tan();
        let bend = |s: &Solid, r: f64| s.iter_face().filter(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Torus { minor_radius, .. }) if (minor_radius - r).abs() < 1e-9)).map(|f| f.id()).collect::<Vec<_>>();
        let rod = pipe(3.0);
        is(&mut bad, &format!("rod by {turn}"), rod.delete_faces(&bend(&rod, 3.0)).map(|mut v| v.remove(0)), PI * 9.0 * long);
        // Of a tube the outside alone would leave the inside coming through
        // the corner, but for a slight bend; both together go.
        let tube = Solid::from(boolean::combine(rod.body(), pipe(2.0).body(), boolean::Op::Cut).unwrap().body);
        let alone = tube.delete_faces(&bend(&tube, 3.0)).map(|mut v| v.remove(0));
        let room = (big - 3.0) / (a * 0.5).cos() < big - 2.0;
        if room {
            is(&mut bad, &format!("tube by {turn}"), alone, PI * 9.0 * long - PI * 4.0 * (45.0 + big * a));
        } else if alone.is_ok() {
            bad.push(format!("tube by {turn}: its inside comes through its side"));
        }
        let both: Vec<u64> = [2.0, 3.0].iter().flat_map(|r| bend(&tube, *r)).collect();
        is(&mut bad, &format!("both by {turn}"), tube.delete_faces(&both).map(|mut v| v.remove(0)), PI * 5.0 * long);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A floor that would lean farther than the plate under it is thick is not
/// drafted; one that does not is.
#[test]
fn a_draft_does_not_come_out_behind() {
    let cube = |a: [f64; 3], b: [f64; 3]| Solid::cube(DVec3::from_array(a), DVec3::from_array(b));
    let s = Solid::from(boolean::combine(cube([0.0, 0.0, 0.0], [100.0, 40.0, 3.0]).body(), cube([70.0, 10.0, 1.5], [90.0, 30.0, 5.0]).body(), boolean::Op::Cut).unwrap().body);
    let floor = s.iter_face().find(|f| f.center().distance(DVec3::new(80.0, 20.0, 1.5)) < 1e-9).unwrap().id();
    // Its pull along x: it turns about where it crosses the plane there.
    let lean = |x: f64, deg: f64| s.draft_faces(&[floor], DVec3::X, DVec3::new(x, 0.0, 0.0), DVec3::X, deg.to_radians());
    for deg in [3.0, -3.0] {
        let near = lean(80.0, deg).unwrap();
        assert!(near.len() == 1 && near[0].is_valid() && (near[0].volume() - s.volume()).abs() < 1e-6, "{deg}");
    }
    let far = [3.0, -3.0].map(|d| lean(0.0, d));
    for m in far.iter().flatten().flatten() {
        assert!(m.is_valid() && m.volume() > s.volume(), "it came out behind: {} of {}", m.volume(), s.volume());
    }
    assert!(far.iter().any(|m| m.is_err()));
}

/// A sleeve whose bore leans farther than its wall is thick comes out of its
/// outside near one end only: that is no body. One that leans less is.
#[test]
fn a_draft_does_not_come_out_at_one_end() {
    let round = |r: f64| Solid::cylinder(r, DVec3::Z * 62.0);
    let s = Solid::from(boolean::combine(round(40.0).body(), round(37.03).body(), boolean::Op::Cut).unwrap().body);
    let bore = s.iter_face().find(|f| f.iter_edge().all(|e| (e.start_point().truncate().length() - 37.03).abs() < 1e-6)).unwrap().id();
    let lean = |deg: f64| s.draft_faces(&[bore], DVec3::Z, DVec3::ZERO, DVec3::Z, deg.to_radians());
    for deg in [3.0, -3.0, 2.5, -2.5] {
        let Ok(m) = lean(deg) else { continue };
        // What a cone of that end, or the other, leaves of it.
        let to = 37.03 + 62.0 * deg.abs().to_radians().tan() * (m[0].volume() - s.volume()).signum() * -1.0;
        // (One that comes out: only as far as there is a wall, to a sharp end.)
        let (long, to) = if to > 40.0 { (62.0 * 2.97 / (to - 37.03), 40.0) } else { (62.0, to) };
        let want = PI * long * (1600.0 - (37.03 * 37.03 + 37.03 * to + to * to) / 3.0);
        assert!(m.len() == 1 && (m[0].volume() - want).abs() < 1e-6 * want, "{deg}: {} for {want}", m[0].volume());
    }
    assert!([2.5, -2.5].iter().all(|d| lean(*d).is_ok()));
}

/// A hole in a pipe with a slanted end, made wider than the end is: the ring
/// there must not turn inside out. A little less, and it is fine.
#[test]
fn a_hole_wider_than_the_end_of_its_pipe() {
    let pipe = Solid::cylinder(10.0, DVec3::Z * 40.0);
    let rim = pipe.iter_edge().find(|e| e.project(DVec3::new(10.0, 0.0, 40.0)).0.z > 39.9).unwrap().share();
    let s = (&pipe.chamfer_edges(2.0, &[rim]).unwrap() - &Solid::cylinder(7.0, DVec3::Z * 40.0)).build().unwrap();
    let wider = |by: f64| {
        let f = s.iter_face().find(|f| matches!(f.surface().map(|x| x.kind), Some(SurfaceKind::Cylinder { radius }) if (radius - 7.0).abs() < 1e-6)).unwrap().id();
        moved::offset(s.body(), &|g| if g.id == f { -by } else { 0.0 })
    };
    assert!(wider(0.8).is_ok_and(|m| m.body.volume() < s.volume()));
    assert!(wider(1.5).is_err());
}

/// A cut that begins a hair inside a face leaves no skin of it behind.
#[test]
fn a_cut_leaves_no_skin() {
    let s = Solid::cube(DVec3::ZERO, DVec3::new(20.0, 20.0, 10.0));
    let c = (&s - &Solid::cube(DVec3::new(-1.0, 5.0, 5.0), DVec3::new(21.0, 15.0, 9.99995))).build().unwrap();
    assert!(c.volume() > 0.0);
    let t = Solid::cube(DVec3::new(-1.0, -1.0, 5.0), DVec3::new(21.0, 21.0, 9.99995));
    let c = (&s - &t).build().unwrap();
    assert_eq!(c.iter_face().count(), 6, "{}", c.volume());
}

/// A pipe with a narrow groove inside, made thinner than the groove is wide,
/// though not than its bore: it falls in two there, or it is refused, but it
/// does not go through itself.
#[test]
fn a_pipe_thinner_than_the_groove_in_it() {
    let rod = |r: f64, z: f64, h: f64| Solid::cylinder(r, DVec3::Z * h).translate(DVec3::Z * z);
    let mut s = (&rod(55.0, 70.0, 10.0) + &rod(24.0, 0.0, 70.0)).build().unwrap();
    s = (&s - &rod(20.0, 0.0, 80.0)).build().unwrap();
    s = (&s - &rod(22.0, 69.5, 6.0)).build().unwrap();
    let f = s.iter_face().find(|f| matches!(f.surface().map(|x| x.kind), Some(SurfaceKind::Cylinder { radius }) if (radius - 24.0).abs() < 1e-6)).unwrap().id();
    let less = |by: f64| s.volume() - PI * (576.0 - (24.0 - by).powi(2)) * 70.0;
    let vol = |v: &[Solid]| v.iter().map(|s| s.volume()).sum::<f64>();
    let one = s.offset_faces(&[f], -1.0).unwrap();
    assert!(one.len() == 1 && (vol(&one) - less(1.0)).abs() < 1e-3);
    if let Ok(v) = s.offset_faces(&[f], -3.0) {
        // All of the ring beside the groove went, from 22 out.
        let want = less(3.0) + PI * (484.0 - 441.0) * 0.5;
        assert!(v.iter().all(|s| s.is_valid()) && (vol(&v) - want).abs() < 1e-3, "{} {} for {want}", v.len(), vol(&v));
    }
}

/// A groove round a rim whose sides would meet only past the bore behind them
/// is not taken away; one whose sides meet before it is.
#[test]
fn a_groove_deeper_than_its_wall_is_not_closed() {
    // Half of the section, turned about z: down along the groove.
    let ring = |bore: f64| {
        let cone = |a: f64, b: f64, z: f64, h: f64| Solid::cone(a, b, DVec3::Z * h).translate(DVec3::Z * z);
        let lower = (&cone(20.0, 18.0, 0.0, 10.0) + &Solid::cylinder(18.0, DVec3::Z * 10.0).translate(DVec3::Z * 10.0)).build().unwrap();
        let outside = (&lower + &cone(18.0, 20.0, 20.0, 10.0)).build().unwrap();
        (&outside - &Solid::cylinder(bore, DVec3::Z * 30.0)).build().unwrap()
    };
    let without = |bore: f64| {
        let s = ring(bore);
        let f = s.iter_face().find(|f| matches!(f.surface().map(|x| x.kind), Some(SurfaceKind::Cylinder { radius }) if (radius - 18.0).abs() < 1e-6)).unwrap().id();
        (s.volume(), s.heal_faces(&[f]))
    };
    // They meet at a radius of 17.
    let (was, made) = without(16.0);
    let (v, h) = (made.unwrap()[0].volume(), 15.0);
    let want = 2.0 * PI * h * ((400.0 + 340.0 + 289.0) / 3.0 - 256.0);
    assert!((v - want).abs() < 1e-6 * want && v < was, "{v} for {want}");
    let (was, made) = without(17.5);
    // (Or filled, but never less than nothing in the middle.)
    assert!(made.is_err() || made.is_ok_and(|m| m[0].volume() > was));
}

/// A side of a slot that leans past the slot beside it does not leave that
/// one hanging in the opening.
#[test]
fn a_slot_does_not_lean_over_the_next() {
    let cube = |a: [f64; 3], b: [f64; 3]| Solid::cube(DVec3::from_array(a), DVec3::from_array(b));
    let slots = [10.0, 30.0, 50.0].map(|x| cube([x, 10.0, -1.0], [x + 8.0, 40.0, 4.0]));
    let s = slots.iter().fold(cube([0.0, 0.0, 0.0], [100.0, 50.0, 3.0]), |s, t| (&s - t).build().unwrap());
    let side = s.iter_face().find(|f| f.center().distance(DVec3::new(18.0, 25.0, 1.5)) < 1e-9).unwrap().id();
    for (far, deg) in [(400.0, 3.0), (400.0, -3.0), (40.0, 3.0), (40.0, -3.0)] {
        let Ok(m) = s.draft_faces(&[side], DVec3::Z, DVec3::Z * far, DVec3::Z, f64::to_radians(deg)) else { continue };
        let at = |x: f64| 18.0 + x;
        // Where it is at half the height, and what goes with it.
        let to = [1.0, -1.0].map(|d| at(d * (far - 1.5) * f64::to_radians(3.0).tan()));
        let gone = |x: f64| if x < 18.0 { f64::NAN } else { (x - 18.0).min(12.0) + (x - 38.0).clamp(0.0, 12.0) };
        let wants = to.map(|x| if (30.0..38.0).contains(&x) { f64::NAN } else if x < 18.0 { 90.0 * (18.0 - x) } else { -90.0 * gone(x) });
        let d = m.iter().map(|m| m.volume()).sum::<f64>() - s.volume();
        assert!(wants.iter().any(|w| (w - d).abs() < 1e-3), "{far} {deg}: {d} for {wants:?}");
    }
}

/// The end of an arm leans out over the boss that comes through it: past the
/// top of the boss the end is whole again. Much of what it sweeps is boss
/// already, so less comes than the face is large.
#[test]
fn a_draft_grows_over_a_boss() {
    let g = 3f64.to_radians();
    let arm = Solid::cube(DVec3::new(0.0, -12.0, 0.0), DVec3::new(60.0, 12.0, 60.0));
    let boss = Solid::cylinder(25.0, DVec3::Z * 60.0).translate(DVec3::new(23.0, 0.0, 15.0));
    let s = (&arm + &boss).build().unwrap();
    let end = facing(&s, -DVec3::X).iter().filter(|f| f.center().z < 60.0).map(|f| f.id()).collect::<Vec<_>>();
    assert_eq!(end.len(), 1);
    let made = [DVec3::Z, -DVec3::Z].map(|pull| one(s.draft_faces(&end, pull, DVec3::ZERO, DVec3::Z, g)));
    // How far the boss stands out, and what lies between it and the new end.
    let out = |y: f64| ((625.0 - y * y).sqrt() - 23.0f64).max(0.0);
    let n = 4000;
    let want: f64 = (0..n).map(|i| {
        let c = out(-12.0 + 24.0 * (i as f64 + 0.5) / n as f64);
        // (Over the height, in one go: from 0 to 15 all of it, then what is more.)
        let (k, z) = (g.tan(), |z: f64| (z - c / g.tan()).max(0.0));
        24.0 / n as f64 * (0.5 * k * 225.0 + 0.5 * k * (z(60.0).powi(2) - z(15.0).powi(2)))
    }).sum();
    // Leaning in, it stops at the boss, whose side goes on under it.
    let m = 1000;
    let gone: f64 = (0..m * m).map(|i| {
        let (y, z) = (-12.0 + 24.0 * ((i % m) as f64 + 0.5) / m as f64, 60.0 * ((i / m) as f64 + 0.5) / m as f64);
        let under = if z < 15.0 { f64::INFINITY } else { (23.0 - (625.0 - y * y).sqrt()).max(0.0) };
        (24.0 / m as f64) * (60.0 / m as f64) * (z * g.tan()).min(under)
    }).sum();
    let came: Vec<f64> = made.iter().map(|m| { let m = m.as_ref().unwrap(); assert!(m.is_valid()); m.volume() - s.volume() }).collect();
    let (less, more) = (came[0].min(came[1]), came[0].max(came[1]));
    assert!((more - want).abs() < 1e-4 * want && (less + gone).abs() < 2e-3 * gone, "{came:?} for {want} and {gone}");
}

/// A narrow flat beside a slanted face leans in: the wedge under the slanted
/// one stays, and the hole in the flat runs into that face.
#[test]
fn a_draft_beside_a_slanted_face() {
    let (g, slope) = (3f64.to_radians(), 40f64.to_radians().tan());
    let p = [(10.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0), (0.0, 10.0 * slope)].map(|(x, z)| DVec3::new(x, 0.0, z));
    let bar = Solid::extrude(&Edge::polygon(&p).unwrap(), DVec3::Y * 18.0).unwrap();
    let drill = Solid::cylinder(4.0, DVec3::Z * 30.0).translate(DVec3::new(16.5, 9.0, -5.0));
    let s = (&bar - &drill).build().unwrap();
    let flat: Vec<u64> = facing(&s, -DVec3::Z).iter().map(|f| f.id()).collect();
    assert_eq!(flat.len(), 1);
    let made = [DVec3::X, -DVec3::X].map(|pull| one(s.draft_faces(&flat, pull, DVec3::X * 60.0, DVec3::X, g)));
    let n = 40000;
    let want: f64 = (0..n).map(|i| {
        let x = 30.0 * (i as f64 + 0.5) / n as f64;
        let high = ((60.0 - x) * g.tan() - ((10.0 - x) * slope).max(0.0)).max(0.0);
        let hole = 2.0 * (16.0 - (x - 16.5).powi(2)).max(0.0).sqrt();
        30.0 / n as f64 * high * (18.0 - hole)
    }).sum();
    let gone: Vec<f64> = made.iter().flatten().map(|m| { assert!(m.is_valid()); s.volume() - m.volume() }).collect();
    assert!(gone.iter().any(|v| (v - want).abs() < 1e-4 * want), "{gone:?} for {want}");
}

/// A round moved in by its own radius is nothing any more. The faces beside
/// it met then, and the body was larger than before.
#[test]
fn a_round_moved_in_by_its_radius() {
    let post = Solid::cylinder(20.0, DVec3::Z * 30.0);
    let edge = post.iter_edge().max_by(|a, b| a.start_point().z.total_cmp(&b.start_point().z)).unwrap();
    let s = post.fillet_edges(1.0, [edge]).unwrap();
    let round = s.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Torus { .. }))).unwrap().id();
    for by in [-0.5, -0.99, -1.0, -1.5] {
        if let Ok(m) = s.offset_faces(&[round], by) {
            let d = m.iter().map(|m| m.volume()).sum::<f64>() - s.volume();
            // No more than if all of it were moved in.
            let all: f64 = s.iter_face().map(|f| f.area()).sum();
            assert!(d < 0.0 && d > by * all, "by {by}: {d}");
        }
    }
    assert!(s.offset_faces(&[round], -0.5).is_ok());
    assert!(s.offset_faces(&[round], 0.5).unwrap()[0].volume() > s.volume());
}

/// One wall of a channel deleted, and the foot of the other is rounded: the
/// channel is filled, and no tunnel stays where the round was.
#[test]
fn a_wall_of_a_channel_with_a_round() {
    let v = DVec3::new;
    let cut = |a: &Solid, b: &Solid| Solid::from(boolean::combine(a.body(), b.body(), boolean::Op::Cut).unwrap().body);
    // (With holes in its lip, so that the lip is not what goes.)
    for r in [0.0, 1.0] {
        let s = cut(&Solid::cube(v(0.0, 0.0, 0.0), v(60.0, 40.0, 20.0)), &Solid::cube(v(-1.0, 10.0, 10.0), v(61.0, 30.0, 21.0)));
        let s = [10.0, 30.0, 50.0].iter().fold(s, |s, x| cut(&s, &Solid::cube(v(x - 2.0, 3.0, 15.0), v(x + 2.0, 7.0, 21.0))));
        let s = if r > 0.0 {
            let e: Vec<Edge> = s.iter_edge().filter(|e| [e.start_point(), e.end_point()].iter().all(|p| (p.y - 30.0).abs() < 1e-6 && (p.z - 10.0).abs() < 1e-6)).map(|e| e.share()).collect();
            assert_eq!(e.len(), 1);
            s.fillet_edges(r, &e).unwrap()
        } else { s };
        let f = s.iter_face().find(|f| f.center().distance(v(30.0, 10.0, 15.0)) < 1e-6).unwrap();
        let m = s.delete_faces(&[f.id()]).unwrap_or_else(|e| panic!("{r}: {e}"));
        assert_eq!(m.len(), 1);
        assert!(m[0].is_valid());
        assert!((m[0].volume() - 60.0 * 40.0 * 20.0 + 3.0 * 80.0).abs() < 1e-6, "{r}: {}", m[0].volume());
        assert_eq!(m[0].iter_face().count(), 21, "{r}");
    }
}

/// One wall of a groove round a rod that has a flat along it, so that the
/// groove is open at its ends: the whole groove is filled.
/// The neck between a knob and a block: each would close without it, but the
/// body must not come apart. The knob goes with it, or nothing.
#[test]
fn a_neck_taken_away() {
    let v = DVec3::new;
    let join = |a: &Solid, b: &Solid| -> Solid { boolean::combine(a.body(), b.body(), boolean::Op::Join).unwrap().body.into() };
    let block = Solid::cube(v(-10.0, -10.0, -20.0), v(10.0, 10.0, 0.0));
    let neck = Solid::cylinder(3.0, DVec3::Z * 12.0).translate(DVec3::Z * -1.0);
    let ball = Solid::sphere(5.0).translate(DVec3::Z * 12.0);
    let end = Solid::cylinder(5.0, DVec3::Z * 6.0).translate(DVec3::Z * 9.0);
    for knob in [&ball, &end] {
        let s = join(&join(&block, &neck), knob);
        let f = s.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Cylinder { .. })) && f.center().z < 8.0).unwrap().id();
        for made in [s.delete_faces(&[f]), s.heal_faces(&[f])] {
            if let Ok(m) = made {
                assert_eq!(m.len(), 1);
                assert!(m[0].is_valid() && (m[0].volume() - block.volume()).abs() < 1e-6 * block.volume(), "{}", m[0].volume());
            }
        }
        // With all of the knob it is a boss.
        let all: Vec<u64> = s.iter_face().filter(|f| f.center().z > 1.0).map(|f| f.id()).collect();
        let m = s.delete_faces(&all).unwrap();
        assert!(m.len() == 1 && (m[0].volume() - block.volume()).abs() < 1e-6 * block.volume());
    }
}
#[test]
fn a_wall_of_a_groove_cut_open() {
    let v = DVec3::new;
    let rod = |r: f64, a: f64, b: f64| Solid::cylinder(r, DVec3::Z * (b - a)).translate(DVec3::Z * a);
    let ring = boolean::combine(rod(20.0, 10.0, 12.0).body(), rod(17.0, 9.0, 13.0).body(), boolean::Op::Cut).unwrap().body;
    let flat = Solid::cube(v(10.0, -30.0, -1.0), v(30.0, 30.0, 31.0));
    let plain = boolean::combine(rod(20.0, 0.0, 30.0).body(), flat.body(), boolean::Op::Cut).unwrap().body;
    let s = Solid::from(boolean::combine(&plain, &ring, boolean::Op::Cut).unwrap().body);
    let wall = s.iter_face().find(|f| (f.center().z - 10.0).abs() < 1e-6).unwrap();
    let m = s.delete_faces(&[wall.id()]).unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].is_valid() && (m[0].volume() - plain.volume()).abs() < 1e-6 * plain.volume(), "{} and not {}", m[0].volume(), plain.volume());
}

/// The flat strip between a round and a wall, just as wide as the round: the
/// round goes on over it to the wall.
#[test]
fn a_strip_as_wide_as_the_round() {
    let v = DVec3::new;
    let s = Solid::cube(v(0.0, 0.0, 0.0), v(6.0, 40.0, 30.0));
    let e: Vec<Edge> = s.iter_edge().filter(|e| (e.start_point() + e.end_point()).abs_diff_eq(v(0.0, 40.0, 0.0), 1e-9)).map(|e| e.share()).collect();
    let one = s.fillet_edges(3.0, &e).unwrap();
    let strip = one.iter_face().find(|f| f.center().z < 1e-9).unwrap();
    assert!((strip.area() - 120.0).abs() < 1e-6);
    let m = one.delete_faces(&[strip.id()]).unwrap();
    let want = s.volume() - 2.0 * (1.0 - std::f64::consts::PI / 4.0) * 9.0 * 40.0;
    assert!(m[0].is_valid() && (m[0].volume() - want).abs() < 1e-6 * want, "{} and not {want}", m[0].volume());
}

/// The bore of a thin bush moved aside until it breaks through the wall: what
/// is put on one side and what is taken off the other, whichever way it goes.
#[test]
fn a_bore_moved_through_a_thin_wall() {
    let (big, r, h, d) = (22.0f64, 20.03f64, 36.0, 2.0f64);
    let bush = (&Solid::cylinder(big, DVec3::Z * h) - &Solid::cylinder(r, DVec3::Z * h)).build().unwrap();
    let bore = vec![bush.iter_face().find(|f| (f.area() - 2.0 * PI * r * h).abs() < 1e-3).unwrap().id()];
    // What two circles have in common.
    let part = |a: f64, b: f64| { let x = (d * d + a * a - b * b) / (2.0 * d); a * a * (x / a).acos() - x * (a * a - x * x).sqrt() };
    let want = h * (PI * big * big - part(big, r) - part(r, big));
    let mut bad = vec![];
    for k in 0..8 {
        let way = DVec3::new((k as f64 * PI / 4.0).cos(), (k as f64 * PI / 4.0).sin(), 0.0);
        let s = match one(bush.place_faces(&bore, None, way * d)) {
            Ok(s) => s,
            Err(e) => { bad.push(format!("way {k}: {e}")); continue }
        };
        if !s.is_valid() || (s.volume() - want).abs() > 1e-6 * want {
            bad.push(format!("way {k}: volume {} and not {want}", s.volume()));
        }
        // (The mesh of the whole body, which divides its edges finer where
        // they would cross in the sharp ends of the wall.)
        let m = Solid::mesh([&s], Tessellation { deflection_linear: 0.002, deflection_angular: 0.15, relative_linear: true }).unwrap();
        let (mut v, mut wrong) = (0.0, 0);
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| m.vertices[t[i]]);
            v += a.dot(b.cross(c)) / 6.0;
            let up = m.normals[t[0]] + m.normals[t[1]] + m.normals[t[2]];
            if (b - a).cross(c - a).dot(up) < -1e-6 { wrong += 1 }
        }
        if wrong > 0 || (v - want).abs() > 0.02 * want {
            bad.push(format!("way {k}: {wrong} triangles look the wrong way, they hold {v} and not {want}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
