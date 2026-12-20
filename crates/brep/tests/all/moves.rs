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
    is(bad, "corners made sharp", one(can.heal_faces(&rounds(&can))), v);
    is(bad, "all made sharp", one(soft.heal_faces(&rounds(&soft))), v);
    // A round post and a hole.
    let post = Solid::cylinder(5.0, DVec3::Z * 12.0);
    is(bad, "post shelled", post.shell(-1.0, facing(&post, DVec3::Z)), PI * (25.0 * 12.0 - 16.0 * 11.0));
    is(bad, "post larger", all(&post, 1.0), PI * 36.0 * 14.0);
    let rim: Vec<Edge> = post.iter_edge().filter(|e| e.start_point().z > 11.0).map(|e| e.share()).collect();
    let soft = post.fillet_edges(2.0, &rim).unwrap();
    is(bad, "rim made sharp", one(soft.heal_faces(&[soft.iter_face().find(|f| matches!(f.surface().map(|s| s.kind), Some(SurfaceKind::Torus { .. }))).unwrap().id()])), PI * 25.0 * 12.0);
    let dish = soft.shell(-1.0, facing(&soft, -DVec3::Z));
    let cap = |r: f64, h: f64, t: f64| {
        let q = t * t * (1.0 - PI / 4.0);
        let m = (t * t * t / 2.0 - PI * t * t / 4.0 * (t - 4.0 * t / (3.0 * PI))) / q;
        PI * r * r * h - 2.0 * PI * (r - m) * q
    };
    is(bad, "cup with a soft rim", dish, cap(5.0, 12.0, 2.0) - cap(4.0, 11.0, 1.0));
    let holed = (&cube - &Solid::cylinder(3.0, DVec3::Z * 40.0).translate(DVec3::new(5.0, 10.0, -5.0))).build().unwrap();
    is(bad, "hole filled", one(holed.heal_faces(&rounds(&holed))), v);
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
    is(bad, "chamfer taken off", one(cut.heal_faces(&slope)), v);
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
    let made = is(bad, "clip taken off", one(held.heal_faces(&clip)), ribbed.volume());
    if let Some(m) = made {
        let n = [&ribbed, &m].map(|s| s.iter_face().count());
        if n[0] != n[1] {
            bad.push(format!("{} faces and not {}", n[1], n[0]));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}
