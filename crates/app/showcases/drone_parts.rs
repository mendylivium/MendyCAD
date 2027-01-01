//! The parts of a 5" FPV quad with the detail of the real ones, for the
//! Design Library: a 2306 motor with its windings and magnets, a micro
//! camera, a flight stack with what is soldered on it, a 6S pack with its
//! leads, an antenna, a propeller, and the frame. They take the places of
//! the plain ones of `showcase.rs`, in the same assembly; the design is our
//! own and carries no maker's names or marks.
//!
//! `MENDY_DRONE_PARTS=<folder> cargo test -p mendy-cad --lib drone_parts -- --ignored --nocapture`
//! (MENDY_ONLY=motor,camera makes only those, "none" none; MENDY_NO_ASSEMBLY.)

use std::f64::consts::PI;

use serde_json::{Value, json};

use super::rotary::{mat, plane, props, report_overlaps, snap, spline};
use super::showcase::{Ai, circle, closed, v3};
use crate::state::Cad;

const WHEELBASE: f64 = 226.0;
const ARM_HOLES: [f64; 2] = [38.0, 50.0];
const STANDOFFS: [[f64; 2]; 4] = [[18.0, 55.0], [-18.0, 55.0], [18.0, -55.0], [-18.0, -55.0]];
const STACK: f64 = 30.5;
const FOUR: [[f64; 2]; 4] = [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]];

// ---------------------------------------------------------------- shapes

fn polar(r: f64, deg: f64) -> [f64; 2] {
    let a = deg.to_radians();
    [r * a.cos(), r * a.sin()]
}

fn rect(c: [f64; 2], w: f64, h: f64) -> Value {
    json!({ "type": "rectangle", "center": c, "width": w, "height": h })
}

/// A sketch on a plane parallel to a base plane.
fn on(ai: &mut Ai, name: &str, base: &str, at: f64, shapes: Vec<Value>) -> String {
    let p = if at == 0.0 {
        json!(base)
    } else {
        plane(ai, &format!("{name} plane"), base, at);
        ai.ok("show_feature", json!({ "name": format!("{name} plane"), "visible": false }));
        json!({ "feature": format!("{name} plane") })
    };
    let sketch = format!("{name} sketch");
    ai.ok("create_sketch", json!({ "plane": p, "entities": shapes, "name": sketch }));
    sketch
}

/// Outlines seen from above (x, -z) made solid from y to y + depth, as a
/// body of its own or joined.
fn up(ai: &mut Ai, name: &str, y: f64, depth: f64, shapes: Vec<Value>, merge: bool) {
    let s = on(ai, name, "top", y, shapes);
    ai.ok("extrude", json!({ "sketch": s, "depth": depth, "merge": merge, "name": name }));
}

/// The same seen from the front (x, y), from z to z + depth.
fn out(ai: &mut Ai, name: &str, z: f64, depth: f64, shapes: Vec<Value>, merge: bool) {
    let s = on(ai, name, "front", z, shapes);
    ai.ok("extrude", json!({ "sketch": s, "depth": depth, "merge": merge, "name": name }));
}

/// Cut upwards from y, or forwards from z.
fn cut(ai: &mut Ai, name: &str, base: &str, at: f64, depth: f64, shapes: Vec<Value>) {
    let s = on(ai, name, base, at, shapes);
    ai.ok("extrude", json!({ "sketch": s, "depth": depth, "cut": true, "reverse": true, "name": name }));
}

/// An outline in (r, y) turned about Y; with `z`, in (r, z) about Z.
fn turn(ai: &mut Ai, name: &str, outline: &[[f64; 2]], about_z: bool, merge: bool) {
    let far = 200.0;
    // (The right plane's x is -Z.)
    let (base, pts, axis) = if about_z {
        ("right", outline.iter().map(|p| [-p[1], p[0]]).collect::<Vec<_>>(), [[-far, 0.0], [far, 0.0]])
    } else {
        ("front", outline.to_vec(), [[0.0, -far], [0.0, far]])
    };
    let s = on(ai, name, base, 0.0, vec![closed(&pts), json!({ "type": "line", "from": axis[0], "to": axis[1], "construction": true })]);
    ai.ok("revolve", json!({ "sketch": s, "merge": merge, "name": name }));
}

/// A block from its lowest to its highest corner, a body of its own.
fn block(ai: &mut Ai, name: &str, min: [f64; 3], max: [f64; 3]) {
    let size = [0, 1, 2].map(|i| max[i] - min[i]);
    ai.ok("box", json!({ "corner": min, "size": size, "merge": false, "name": name }));
}

/// A wire along points, rounded where it bends; a body of its own.
fn wire(ai: &mut Ai, name: &str, points: &[[f64; 3]], d: f64) {
    // In the plane x = constant: along Z, then up or down.
    let x = points[0][0];
    let pts: Vec<[f64; 2]> = points.iter().map(|p| [-p[2], p[1]]).collect();
    let path = on(ai, &format!("{name} path"), "right", x, vec![spline(pts, false)]);
    let ring = on(ai, &format!("{name} ring"), "front", points[0][2], vec![circle([x, points[0][1]], d)]);
    ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": ring, "path": path, "cut": false } }, "name": name }));
    // (Merge result off, which the tool does not ask for.)
    let f = ai.0.doc.features.last_mut().expect("the wire");
    f.scope.separate = true;
    ai.0.needs_rebuild = true;
}

fn ring(ai: &mut Ai, feature: &str, count: u32, name: &str) {
    ai.ok("circular_pattern", json!({ "features": [feature], "axis": "y", "count": count, "name": name }));
}

/// The looks by the bodies, numbered as they were made.
fn paint_bodies(ai: &mut Ai, looks: &[(&str, std::ops::Range<u64>)]) {
    for (look, range) in looks {
        // (A body at a time: the list of all faces ends somewhere.)
        let faces: Vec<u64> = range.clone().flat_map(|b| ai.ok("list_faces", json!({ "body": b }))["faces"].as_array().cloned().unwrap_or_default()).filter_map(|f| f["index"].as_u64()).collect();
        assert!(!faces.is_empty(), "no body {range:?} for {look}");
        ai.look(look, faces);
    }
}

fn bodies(ai: &mut Ai) -> u64 {
    ai.ok("get_state", json!({}))["bodies"].as_array().map_or(0, |b| b.len() as u64)
}

/// Saved, with a picture to look at.
fn done(ai: &mut Ai, name: &str, view: &str) {
    ai.save(&format!("{name}.mcpart"));
    let s = ai.ok("get_state", json!({}));
    assert!(s["errors"].as_array().is_none_or(|e| e.is_empty()), "{name}: {}", s["errors"]);
    eprintln!("{name}: {} bodies", bodies(ai));
    snap(ai, name, view);
}

// ---------------------------------------------------------------- parts

/// A 2306 motor: 23 mm stator, 6 mm high. The windings show between the
/// base and the bell, and through the openings of the bell.
fn motor(ai: &mut Ai) {
    ai.part();
    let mut looks: Vec<(&str, std::ops::Range<u64>)> = vec![];
    let mut n = 0;
    let mut body = |ai: &mut Ai, look: &'static str| {
        let now = bodies(ai);
        eprintln!("  {look}: {n}..{now}");
        looks.push((look, n..now));
        n = now;
    };
    // The base: four arms with the screws, a hub, the tube of the bearings.
    let mut arms: Vec<Value> = vec![];
    for k in 0..2 {
        let (a, b) = (polar(11.3, 45.0 + 90.0 * k as f64), polar(11.3, 225.0 + 90.0 * k as f64));
        arms.push(json!({ "type": "slot", "from": a, "to": b, "width": 6.4 }));
    }
    up(ai, "Base", 0.0, 2.6, vec![arms.remove(0)], false);
    up(ai, "Base Arms", 0.0, 2.6, arms, true);
    up(ai, "Base Hub", 0.0, 2.9, vec![circle([0.0, 0.0], 15.0)], true);
    up(ai, "Bearing Tube", 2.5, 10.0, vec![circle([0.0, 0.0], 8.4)], true);
    cut(ai, "Bearing Bore", "top", 0.0, 13.0, vec![circle([0.0, 0.0], 5.4)]);
    cut(ai, "Screw Holes", "top", 0.0, 3.0, FOUR.iter().map(|s| circle([8.0 * s[0], 8.0 * s[1]], 3.0)).collect());
    body(ai, "anodized black aluminum");
    // The stack of laminations: twelve teeth with their shoes.
    let tooth = closed(&[[5.0, -0.8], [10.4, -0.8], [10.7, -1.9], [11.35, -1.9], [11.5, 0.0], [11.35, 1.9], [10.7, 1.9], [10.4, 0.8], [5.0, 0.8]]);
    up(ai, "Stator", 5.0, 6.0, vec![circle([0.0, 0.0], 12.4), circle([0.0, 0.0], 8.5)], false);
    up(ai, "Tooth", 5.0, 6.0, vec![tooth], true);
    ring(ai, "Tooth", 12, "Teeth");
    body(ai, "powder coat grey");
    // A winding around each tooth, its corners bevelled as wire lies.
    let bevelled = |w: f64, h: f64, b: f64| closed(&[[-w, -h + b], [-w + b, -h], [w - b, -h], [w, -h + b], [w, h - b], [w - b, h], [-w + b, h], [-w, h - b]].map(|p| [p[0], p[1] + 8.0]));
    let s = on(ai, "Winding", "right", 6.9, vec![bevelled(1.55, 4.0, 0.7), rect([0.0, 8.0], 1.62, 6.02)]);
    ai.ok("extrude", json!({ "sketch": s, "depth": 3.4, "merge": false, "name": "Winding" }));
    ring(ai, "Winding", 12, "Windings");
    body(ai, "polished copper");
    // The bell: the steel ring with the magnets in it, and its cap.
    turn(ai, "Flux Ring", &[[12.75, 4.3], [13.7, 4.3], [14.0, 4.6], [14.0, 12.6], [12.75, 12.6]], false, false);
    body(ai, "powder coat black");
    let arc = |r: f64, from: f64, to: f64| json!({ "type": "arc", "center": [0.0, 0.0], "start": polar(r, from), "end": polar(r, to) });
    let line = |a: [f64; 2], b: [f64; 2]| json!({ "type": "line", "from": a, "to": b });
    let magnet = vec![arc(12.7, -11.0, 11.0), line(polar(12.7, 11.0), polar(11.75, 11.0)), arc(11.75, -11.0, 11.0), line(polar(11.75, -11.0), polar(12.7, -11.0))];
    up(ai, "Magnet", 4.8, 7.2, magnet, false);
    ring(ai, "Magnet", 14, "Magnets");
    body(ai, "polished steel");
    turn(ai, "Bell", &[[2.6, 13.0], [4.6, 13.0], [5.4, 14.9], [12.0, 13.2], [12.3, 12.6], [14.0, 12.6], [14.0, 14.0], [13.3, 14.8], [6.6, 17.0], [2.6, 17.0]], false, false);
    // Openings between swept spokes.
    let mut opening = vec![];
    for (r, a) in [(6.9, 0.0), (8.4, 4.0), (9.9, 9.0), (11.6, 15.0)] {
        opening.push(polar(r, a + 16.0));
    }
    for a in [25.0, 11.0, -3.0] {
        opening.push(polar(11.6, a));
    }
    for (r, a) in [(9.9, 9.0), (8.4, 4.0), (6.9, 0.0)] {
        opening.push(polar(r, a - 20.0));
    }
    cut(ai, "Opening", "top", 12.9, 5.0, vec![closed(&opening)]);
    ring(ai, "Opening", 6, "Openings");
    body(ai, "anodized blue aluminum");
    // The shaft with its circlip, and the flanged nut with its nylon ring.
    turn(ai, "Shaft", &[[0.0, 0.6], [2.5, 0.6], [2.5, 29.5], [2.0, 30.0], [0.0, 30.0]], false, false);
    body(ai, "polished steel");
    up(ai, "Nut", 24.9, 3.3, vec![json!({ "type": "polygon", "center": [0.0, 0.0], "diameter": 9.2, "sides": 6 }), circle([0.0, 0.0], 5.05)], false);
    turn(ai, "Flange", &[[2.53, 24.0], [5.4, 24.0], [5.4, 24.5], [4.5, 24.95], [2.53, 24.95]], false, true);
    body(ai, "anodized black aluminum");
    turn(ai, "Nylon Ring", &[[2.53, 28.2], [3.9, 28.2], [3.9, 28.7], [3.5, 29.1], [2.53, 29.1]], false, false);
    body(ai, "blue high gloss plastic");
    // Three leads, out between two arms of the base.
    for (k, z) in [(1, -2.3), (2, 0.0), (3, 2.3)] {
        ai.ok("cylinder", json!({ "base": [-27.0, 1.2, z], "axis": "x", "diameter": 2.0, "height": 19.6, "merge": false, "name": format!("Lead {k}") }));
    }
    body(ai, "matte rubber");
    mat(ai, "6061 Aluminum", "anodized black aluminum");
    paint_bodies(ai, &looks);
    props(ai, "FQ-301", "Motor 2306, 12N14P, M5 shaft");
    done(ai, "Motor 2306", "isometric");
}

/// A micro camera, 19 mm wide. It looks along +Z.
fn camera(ai: &mut Ai) {
    ai.part();
    // A square with rounded corners.
    let square = |w: f64| {
        let (h, r) = (w / 2.0, 1.8);
        let k = h - r;
        let corner = |c: [f64; 2], a: [f64; 2], b: [f64; 2]| json!({ "type": "arc", "center": c, "start": a, "end": b });
        let line = |a: [f64; 2], b: [f64; 2]| json!({ "type": "line", "from": a, "to": b });
        vec![
            line([-k, -h], [k, -h]), corner([k, -k], [k, -h], [h, -k]), line([h, -k], [h, k]), corner([k, k], [h, k], [k, h]),
            line([k, h], [-k, h]), corner([-k, k], [-k, h], [-h, k]), line([-h, k], [-h, -k]), corner([-k, -k], [-h, -k], [-k, -h]),
        ]
    };
    // The housing in two halves with a seam, and its rounded corners.
    out(ai, "Rear Shell", 0.0, 8.0, square(19.0), false);
    out(ai, "Seam", 8.0, 0.5, square(18.0), true);
    out(ai, "Front Shell", 8.5, 8.5, square(19.0), true);
    ai.ok("chamfer", json!({ "edges": [[0.0, 9.5, 17.0], [0.0, 9.5, 0.0]], "distance": 0.6, "name": "Bevels" }));
    // The sides: the threads it is held by, and cooling grooves behind.
    for (k, x) in [(1, 9.5), (2, -9.5)] {
        let (lo, hi) = if x > 0.0 { (x - 2.5, x) } else { (x, x + 2.5) };
        ai.ok("cylinder", json!({ "base": [lo, 0.0, 12.5], "axis": "x", "diameter": 2.0, "height": hi - lo, "cut": true, "name": format!("Side Thread {k}") }));
        for (i, z) in [2.2, 4.2, 6.2].into_iter().enumerate() {
            let c = if x > 0.0 { 9.15 } else { -9.15 };
            ai.ok("box", json!({ "center": [c, 0.0, z], "size": [0.9, 12.0, 0.9], "cut": true, "name": format!("Groove {k}{i}") }));
        }
    }
    let shell = bodies(ai);
    // The four screws, sunk in the front, with their sockets.
    cut(ai, "Screw Seats", "front", 15.8, 2.0, FOUR.iter().map(|s| circle([7.3 * s[0], 7.3 * s[1]], 2.7)).collect());
    out(ai, "Screws", 15.8, 0.9, FOUR.iter().flat_map(|s| [circle([7.3 * s[0], 7.3 * s[1]], 2.5), json!({ "type": "polygon", "center": [7.3 * s[0], 7.3 * s[1]], "diameter": 1.2, "sides": 6 })]).collect(), false);
    let screws = bodies(ai);
    // The lens: its seat, a knurled ring, the barrel and the hood.
    out(ai, "Lens Seat", 17.0, 1.8, vec![circle([0.0, 0.0], 14.0)], false);
    let knurl: Vec<[f64; 2]> = (0..72).map(|i| polar(if i % 2 == 0 { 7.5 } else { 7.1 }, 5.0 * i as f64)).collect();
    out(ai, "Lock Ring", 18.8, 1.8, vec![closed(&knurl)], true);
    turn(ai, "Barrel", &[[0.0, 20.5], [6.0, 20.5], [6.0, 22.8], [6.6, 23.4], [6.6, 26.3], [6.2, 26.7], [5.5, 26.7], [4.7, 25.3], [4.7, 24.6], [0.0, 24.6]], true, true);
    let lens = bodies(ai);
    // The front glass, a shallow dome.
    let dome: Vec<[f64; 2]> = (0..=6).map(|i| { let a = (i as f64 / 6.0) * 0.62; [8.0 * a.sin(), 24.65 + 8.0 * a.cos() - 8.0 * 0.62f64.cos()] }).collect();
    let mut glass = vec![[0.0, 24.62]];
    glass.extend(dome.iter().rev());
    glass.retain(|p| p[0] > 1e-6 || p[1] > 24.0);
    turn(ai, "Front Glass", &glass, true, false);
    let front = bodies(ai);
    // Behind: the board, its connector, and the leads.
    out(ai, "Board", -1.2, 1.2, vec![rect([0.0, 0.0], 17.0, 17.0)], false);
    let board = bodies(ai);
    block(ai, "Connector", [-3.8, -7.4, -4.4], [3.8, -3.4, -1.2]);
    let plug = bodies(ai);
    for (k, x) in [-2.2, 0.0, 2.2].into_iter().enumerate() {
        wire(ai, &format!("Lead {k}"), &[[x, -5.4, -4.45], [x, -5.6, -8.0], [x, -7.4, -11.0], [x, -10.5, -12.6]], 1.2);
    }
    mat(ai, "ABS", "orange high gloss plastic");
    paint_bodies(ai, &[
        ("orange high gloss plastic", 0..shell), ("polished steel", shell..screws), ("black low gloss plastic", screws..lens), ("blue glass", lens..front),
        ("green high gloss plastic", front..board), ("white high gloss plastic", board..plug), ("red high gloss plastic", plug..plug + 1), ("yellow high gloss plastic", plug + 1..plug + 2), ("black low gloss plastic", plug + 2..plug + 3),
    ]);
    // The rear half of the shell, the seam, and the bores are black.
    let rear = ai.faces_where(|f| f["body"].as_u64().is_some_and(|b| b < shell) && v3(&f["center"])[2] < 8.45);
    ai.look("black low gloss plastic", rear);
    props(ai, "FQ-401", "Micro FPV camera, 19 mm");
    done(ai, "FPV Camera", "isometric");
}

/// The controller of the motors below, the flight controller above, on
/// rubber grommets.
fn stack(ai: &mut Ai) {
    ai.part();
    let h = STACK / 2.0;
    let holes = |d: f64| FOUR.map(|s| circle([h * s[0], h * s[1]], d)).to_vec();
    let mut looks: Vec<(&'static str, std::ops::Range<u64>)> = vec![];
    let mut n = 0;
    let mut body = |ai: &mut Ai, look: &'static str| {
        let now = bodies(ai);
        eprintln!("  {look}: {n}..{now}");
        looks.push((look, n..now));
        n = now;
    };
    let board = |ai: &mut Ai, name: &str, y: f64| {
        // A square with its corners cut, as such boards are.
        let (a, b) = (18.0, 16.0);
        let mut shapes = vec![closed(&[[-a, -b], [-b, -a], [b, -a], [a, -b], [a, b], [b, a], [-b, a], [-a, b]])];
        shapes.extend(holes(3.6));
        up(ai, name, y, 1.6, shapes, false);
    };
    let many = |list: &[([f64; 2], f64, f64)]| list.iter().map(|(c, w, h)| rect(*c, *w, *h)).collect::<Vec<_>>();
    board(ai, "Motor Controller", 0.0);
    board(ai, "Flight Controller", 9.6);
    body(ai, "powder coat black");
    // Grommets: a waist where they sit in the boards.
    for (k, s) in FOUR.iter().enumerate() {
        let (x, z) = (h * s[0], h * s[1]);
        ai.ok("cylinder", json!({ "base": [x, 1.6, z], "axis": "y", "diameter": 6.0, "height": 8.0, "merge": false, "name": format!("Grommet {k}") }));
        ai.ok("cylinder", json!({ "base": [x, 11.2, z], "axis": "y", "diameter": 6.0, "height": 1.2, "merge": false, "name": format!("Grommet Top {k}") }));
        ai.ok("cylinder", json!({ "base": [x, 1.0, z], "axis": "y", "diameter": 3.1, "height": 12.0, "cut": true, "name": format!("Bore {k}") }));
    }
    ai.ok("fillet", json!({ "edges": FOUR.iter().map(|s| json!([h * s[0] + 3.0, 12.4, h * s[1]])).collect::<Vec<_>>(), "radius": 0.5, "name": "Grommet Edges" }));
    body(ai, "red rubber");
    // The motor controller: power stages in pairs along two sides, a driver
    // for each corner, the processor in the middle.
    let mut fets = vec![];
    for x in [-14.2, 14.2] {
        for i in 0..6 {
            fets.push(([x, -8.5 + 3.4 * i as f64], 5.0, 2.9));
        }
    }
    up(ai, "Power Stages", 1.6, 0.9, many(&fets), false);
    up(ai, "Drivers", 1.6, 0.8, many(&[([-8.0, -7.0], 3.0, 3.0), ([8.0, -7.0], 3.0, 3.0), ([-8.0, 7.0], 3.0, 3.0), ([8.0, 7.0], 3.0, 3.0), ([0.0, 0.0], 5.0, 5.0)]), false);
    // The flight controller: processor, gyro, memory, regulator.
    up(ai, "Chips", 11.2, 1.0, many(&[([0.0, 0.5], 8.0, 8.0), ([-8.5, 7.0], 3.0, 3.0), ([8.0, 7.5], 4.0, 5.0), ([-8.5, -5.0], 3.4, 3.0)]), false);
    body(ai, "powder coat grey");
    // Copper pads: three for each motor, two for the battery.
    let mut pads = vec![];
    for z in [-16.6, 16.6] {
        for x in [-9.5, -6.7, -3.9, 3.9, 6.7, 9.5] {
            pads.push(([x, z], 2.0, 2.2));
        }
    }
    up(ai, "Motor Pads", 1.6, 0.25, many(&pads), false);
    let small: Vec<_> = (0..8).flat_map(|i| [([-16.9, -7.0 + 2.0 * i as f64], 1.3, 1.1), ([16.9, -7.0 + 2.0 * i as f64], 1.3, 1.1)]).collect();
    up(ai, "Solder Pads", 11.2, 0.12, many(&small), false);
    body(ai, "gold");
    // The USB-C socket over the edge, and the can of the crystal.
    out(ai, "USB Socket", 12.0, 7.0, vec![json!({ "type": "slot", "from": [-2.9, 12.85], "to": [2.9, 12.85], "width": 3.2 }), json!({ "type": "slot", "from": [-2.9, 12.85], "to": [2.9, 12.85], "width": 2.6 })], false);
    out(ai, "USB Back", 12.0, 0.6, vec![json!({ "type": "slot", "from": [-2.9, 12.85], "to": [2.9, 12.85], "width": 2.7 })], true);
    up(ai, "Crystal", 11.2, 0.8, many(&[([-4.5, 8.0], 3.2, 2.5)]), false);
    body(ai, "polished steel");
    out(ai, "USB Tongue", 12.6, 5.8, vec![rect([0.0, 12.85], 6.4, 0.7)], false);
    body(ai, "black low gloss plastic");
    // The plugs: to the motor controller, the camera, the receiver.
    up(ai, "Plug", 11.2, 2.8, vec![rect([0.0, 14.6], 11.0, 4.2)], false);
    up(ai, "Plug Low", 1.6, 2.8, vec![rect([0.0, 11.5], 11.0, 4.2)], false);
    cut(ai, "Plug Mouth", "top", 11.9, 2.2, vec![rect([0.0, 14.9], 9.6, 2.4)]);
    body(ai, "white high gloss plastic");
    // Little parts: resistors and capacitors in rows.
    let mut bits = vec![];
    for i in 0..5 {
        bits.push(([-6.4 + 1.7 * i as f64, -6.0], 0.8, 1.6));
        bits.push(([7.0, -6.5 + 2.2 * i as f64], 1.6, 0.8));
    }
    up(ai, "Small Parts", 11.2, 0.6, many(&bits), false);
    let low: Vec<_> = (0..5).map(|i| ([-6.0 + 3.0 * i as f64, 4.6], 1.0, 1.8)).chain((0..5).map(|i| ([-6.0 + 3.0 * i as f64, -4.6], 1.0, 1.8))).collect();
    up(ai, "Small Parts Low", 1.6, 0.9, many(&low), false);
    body(ai, "ivory low gloss plastic");
    mat(ai, "ABS", "powder coat black");
    paint_bodies(ai, &looks);
    props(ai, "FQ-501", "Flight stack, 30.5 x 30.5");
    done(ai, "Flight Stack", "isometric");
}

/// A 6S pack: the wrapped cells, its label, the balance plug, and the
/// heavy leads down to an XT60.
fn battery(ai: &mut Ai) {
    ai.part();
    block(ai, "Pack", [-17.5, 0.0, -37.5], [17.5, 38.0, 37.5]);
    ai.ok("fillet", json!({ "edges": [[17.5, 0.0, 0.0], [17.5, 38.0, 0.0], [-17.5, 0.0, 0.0], [-17.5, 38.0, 0.0]], "radius": 3.0, "name": "Long Edges" }));
    ai.ok("fillet", json!({ "edges": [[0.0, 38.0, 37.5], [0.0, 38.0, -37.5]], "radius": 1.6, "name": "End Edges" }));
    // The cells show a little through the wrap: a groove between each two.
    for (k, y) in [6.3, 12.6, 18.9, 25.2, 31.5].into_iter().enumerate() {
        for (s, z) in [(1, 37.5), (2, -37.5)] {
            ai.ok("cylinder", json!({ "base": [-14.5, y, z], "axis": "x", "diameter": 0.8, "height": 29.0, "cut": true, "name": format!("Cell {k}{s}") }));
        }
    }
    let pack = bodies(ai);
    // The label around both sides and the top.
    for (k, x) in [(1, 17.5), (2, -17.8)] {
        block(ai, &format!("Label {k}"), [x, 5.0, -34.0], [x + 0.3, 33.0, 34.0]);
    }
    let label = bodies(ai);
    // Written on both, upright and readable from outside.
    for (k, x, sign) in [(1, 17.8, 1.0), (2, -17.8, -1.0)] {
        let face = ai.top([sign, 0.0, 0.0]);
        let at = |y: f64, z: f64| super::showcase::on_face(&face, [x, y, z]).0;
        let (o, u) = (at(16.0, 0.0), at(17.0, 0.0));
        let angle = (u[1] - o[1]).atan2(u[0] - o[0]).to_degrees() - 90.0;
        let s = format!("Print {k} sketch");
        ai.ok("create_sketch", json!({ "plane": { "face": face["index"] }, "name": s, "entities": [
            { "type": "text", "text": "MENDY", "at": at(18.0, 22.0 * sign), "height": 4.6, "align": "center", "angle_deg": angle },
            { "type": "text", "text": "6S 1100", "at": at(21.0, -22.0 * sign), "height": 3.8, "align": "center", "angle_deg": angle },
            { "type": "text", "text": "22.2 V  120C", "at": at(13.0, -22.0 * sign), "height": 2.3, "align": "center", "angle_deg": angle },
        ] }));
        ai.ok("extrude", json!({ "sketch": s, "depth": 0.15, "merge": false, "name": format!("Print {k}") }));
    }
    let print = bodies(ai);
    // XT60: two corners bevelled, a step where it is gripped.
    let d = |w: f64, h: f64| closed(&[[-w, -h], [w - 2.2, -h], [w, -h + 2.2], [w, h - 2.2], [w - 2.2, h], [-w, h]].map(|p| [p[0], p[1] - 46.0]));
    up(ai, "Plug", 2.0, 9.0, vec![d(7.9, 4.1)], false);
    up(ai, "Plug Grip", 11.0, 7.5, vec![d(7.3, 3.5)], true);
    // The leads out of the end, bent down to the plug (made first: what joins
    // it would take them in).
    for (name, x) in [("Plus", 3.6), ("Minus", -3.6)] {
        wire(ai, name, &[[x, 29.0, 37.55], [x, 28.8, 41.0], [x, 25.5, 45.2], [x, 18.55, 46.0]], 3.4);
    }
    let plug = bodies(ai);
    cut(ai, "Plug Pins", "top", 2.0, 7.0, vec![circle([-3.6, -46.0], 4.6), circle([3.6, -46.0], 4.6)]);
    up(ai, "Contacts", 3.0, 6.0, vec![circle([-3.6, -46.0], 3.5), circle([3.6, -46.0], 3.5)], false);
    let pins = bodies(ai);
    // The balance leads, flat side by side, and their white plug.
    for i in 0..7 {
        let x = 7.0 + 1.3 * i as f64;
        wire(ai, &format!("Balance {i}"), &[[x, 33.0, 37.55], [x, 32.8, 41.0], [x, 29.0, 43.5], [x, 23.0, 43.8]], 1.1);
    }
    let leads = bodies(ai);
    block(ai, "Balance Plug", [6.0, 16.5, 41.2], [15.8, 23.5, 46.4]);
    let end = bodies(ai);
    mat(ai, "ABS", "black low gloss plastic");
    paint_bodies(ai, &[
        ("black high gloss plastic", 0..pack), ("yellow high gloss plastic", pack..label), ("black low gloss plastic", label..print),
        ("yellow high gloss plastic", print..print + 1), ("red high gloss plastic", print + 1..print + 2), ("black low gloss plastic", print + 2..plug), ("gold", plug..pins),
        ("black low gloss plastic", pins..leads), ("red high gloss plastic", leads - 1..leads), ("white high gloss plastic", leads..end),
    ]);
    props(ai, "FQ-601", "Battery 6S 1100 mAh, XT60");
    done(ai, "Battery 6S 1100", "isometric");
}

/// The antenna of the video transmitter: its screwed connector, the coax,
/// and the cap over the lobes.
fn antenna(ai: &mut Ai) {
    ai.part();
    up(ai, "Nut", 0.0, 5.0, vec![json!({ "type": "polygon", "center": [0.0, 0.0], "diameter": 8.0, "sides": 6 }), circle([0.0, 0.0], 5.2)], false);
    turn(ai, "Ferrule", &[[0.0, 1.5], [2.5, 1.5], [2.5, 5.0], [3.4, 5.0], [3.4, 6.4], [2.6, 7.0], [2.6, 9.0], [0.0, 9.0]], false, true);
    turn(ai, "Sleeve", &[[1.3, 8.0], [2.75, 8.0], [2.75, 16.5], [2.3, 17.5], [1.3, 17.5]], false, false);
    turn(ai, "Coax", &[[0.0, 9.0], [1.3, 9.0], [1.3, 46.0], [0.0, 46.0]], false, false);
    turn(ai, "Cap", &[[1.4, 45.0], [2.4, 45.0], [2.8, 48.5], [7.2, 50.0], [7.6, 50.4], [7.6, 57.0], [7.0, 58.6], [5.0, 59.6], [0.0, 60.0], [0.0, 46.1], [1.4, 46.1]], false, false);
    mat(ai, "ABS", "red high gloss plastic");
    paint_bodies(ai, &[("gold", 0..1), ("matte rubber", 1..2), ("black low gloss plastic", 2..3), ("red high gloss plastic", 3..4)]);
    props(ai, "FQ-701", "Antenna 5.8 GHz, circular");
    done(ai, "VTX Antenna", "isometric");
}

/// A 5 x 4.3 propeller of three blades with rounded tips.
fn prop(ai: &mut Ai) {
    ai.part();
    turn(ai, "Hub", &[[2.52, 0.0], [6.2, 0.0], [6.6, 0.4], [6.6, 6.2], [5.8, 7.0], [2.52, 7.0]], false, true);
    let pitch = 4.3 * 25.4;
    let mut names = vec![];
    // Radius, chord, thickness, height of the middle, how far it sweeps.
    for (k, (r, chord, thick, mid, sweep)) in [(5.0, 8.0, 2.2, 3.6, 0.0), (11.0, 11.0, 2.0, 4.4, 0.3), (20.0, 14.8, 1.7, 5.2, 0.9), (35.0, 15.0, 1.4, 5.2, 1.0), (50.0, 12.0, 1.1, 4.9, -0.4), (59.0, 8.6, 0.9, 4.8, -2.0), (62.6, 5.0, 0.7, 4.8, -3.4)].into_iter().enumerate() {
        let angle = (pitch / (2.0 * PI * r)).atan().min(52f64.to_radians());
        let n = 6;
        let arch = |t: f64| (1.0 - (2.0 * t - 1.0f64).powi(2)).max(0.0).sqrt();
        let x = |t: f64| (t - 0.5) * chord + sweep;
        // A cambered section: round before, thin behind.
        let mut pts: Vec<[f64; 2]> = (0..=n).map(|i| { let t = i as f64 / n as f64; [x(t), thick * (0.62 * arch(t) * (1.15 - 0.4 * t) + 0.12)] }).collect();
        pts.extend((1..n).rev().map(|i| { let t = i as f64 / n as f64; [x(t), thick * (0.10 * arch(t) - 0.12)] }));
        let (c, s) = (angle.cos(), angle.sin());
        let pts = pts.iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c + mid]).collect();
        names.push(on(ai, &format!("Section {}", k + 1), "right", r, vec![spline(pts, true)]));
    }
    ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": names, "cut": false, "ruled": false } }, "name": "Blade" }));
    ring(ai, "Blade", 3, "Blades");
    mat(ai, "Polycarbonate", "translucent red plastic");
    props(ai, "FQ-302", "Propeller 5 x 4.3, 3 blades");
    done(ai, "Prop 5x4.3x3", "isometric");
}

fn standoff(ai: &mut Ai) {
    ai.part();
    let (r, g) = (2.75, 2.35);
    turn(ai, "Body", &[[1.25, 0.0], [r - 0.4, 0.0], [r, 0.4], [r, 4.0], [g, 4.4], [g, 5.6], [r, 6.0], [r, 24.0], [g, 24.4], [g, 25.6], [r, 26.0], [r, 29.6], [r - 0.4, 30.0], [1.25, 30.0]], false, true);
    mat(ai, "6061 Aluminum", "anodized red aluminum");
    props(ai, "FQ-104", "Standoff M3 x 30");
    done(ai, "Standoff M3x30", "isometric");
}

/// The edges up through a plate at these places (x, -z) rounded.
fn round(ai: &mut Ai, at: &[[f64; 2]], y: f64, r: f64, name: &str) {
    let edges: Vec<Value> = at.iter().map(|p| json!([p[0], y, -p[1]])).collect();
    ai.ok("fillet", json!({ "edges": edges, "radius": r, "name": name }));
}

fn arm(ai: &mut Ai) {
    ai.part();
    let r = WHEELBASE / 2.0;
    up(ai, "Arm", 0.0, 6.0, vec![closed(&[[30.0, -8.0], [60.0, -6.5], [r - 10.0, -6.5], [r - 10.0, 6.5], [60.0, 6.5], [30.0, 8.0]])], true);
    up(ai, "Motor Pad", 0.0, 6.0, vec![circle([r, 0.0], 31.0)], true);
    up(ai, "Root", 0.0, 6.0, vec![circle([30.0, 0.0], 16.0)], true);
    // The pad runs into the arm in a curve.
    let x = r - (15.5f64 * 15.5 - 6.5 * 6.5).sqrt();
    round(ai, &[[x, 6.5], [x, -6.5]], 3.0, 9.0, "Pad Blends");
    let mut holes = vec![circle([ARM_HOLES[0], 0.0], 3.2), circle([ARM_HOLES[1], 0.0], 3.2), circle([r, 0.0], 8.0)];
    holes.extend(FOUR.iter().map(|s| circle([r + 8.0 * s[0], 8.0 * s[1]], 3.2)));
    holes.push(json!({ "type": "slot", "from": [62.0, 0.0], "to": [90.0, 0.0], "width": 5 }));
    cut(ai, "Holes", "top", -1.0, 10.0, holes);
    mat(ai, "Carbon Fiber Composite", "carbon fiber");
    props(ai, "FQ-101", "Arm, 6 mm carbon");
    done(ai, "Arm", "isometric");
}

fn bottom_plate(ai: &mut Ai) {
    ai.part();
    let outline = [[-40.0, -60.0], [-24.0, -72.0], [24.0, -72.0], [40.0, -60.0], [40.0, -34.0], [33.0, -24.0], [33.0, 24.0], [40.0, 34.0], [40.0, 60.0], [24.0, 72.0], [-24.0, 72.0], [-40.0, 60.0], [-40.0, 34.0], [-33.0, 24.0], [-33.0, -24.0], [-40.0, -34.0]];
    up(ai, "Plate", 0.0, 3.0, vec![closed(&outline)], true);
    round(ai, &outline, 1.5, 5.0, "Corners");
    let mut holes = vec![];
    for s in FOUR {
        holes.push(circle([STACK / 2.0 * s[0], STACK / 2.0 * s[1]], 3.2));
        holes.push(circle([10.0 * s[0], 10.0 * s[1]], 2.2));
        holes.extend(ARM_HOLES.iter().map(|d| circle([d / 2f64.sqrt() * s[0], d / 2f64.sqrt() * s[1]], 3.2)));
    }
    holes.extend(STANDOFFS.iter().map(|s| circle(*s, 3.2)));
    for y in [-44.0, 44.0] {
        holes.push(json!({ "type": "slot", "from": [-9.0, y], "to": [9.0, y], "width": 8 }));
    }
    for y in [-62.0, 62.0] {
        holes.push(json!({ "type": "slot", "from": [-8.0, y], "to": [8.0, y], "width": 4 }));
    }
    cut(ai, "Holes", "top", -1.0, 6.0, holes);
    mat(ai, "Carbon Fiber Composite", "carbon fiber");
    props(ai, "FQ-102", "Bottom plate, 3 mm carbon");
    done(ai, "Bottom Plate", "isometric");
}

fn top_plate(ai: &mut Ai) {
    ai.part();
    let outline = [[-26.0, -50.0], [-18.0, -62.0], [18.0, -62.0], [26.0, -50.0], [26.0, 50.0], [18.0, 62.0], [-18.0, 62.0], [-26.0, 50.0]];
    up(ai, "Plate", 0.0, 2.0, vec![closed(&outline)], true);
    round(ai, &outline, 1.0, 4.0, "Corners");
    let mut holes: Vec<Value> = STANDOFFS.iter().map(|s| circle(*s, 3.2)).collect();
    for x in [-19.0, 19.0] {
        holes.push(json!({ "type": "slot", "from": [x, -10.0], "to": [x, 10.0], "width": 3.5 }));
    }
    for y in [-30.0, 30.0] {
        holes.push(json!({ "type": "slot", "from": [-7.0, y], "to": [7.0, y], "width": 9 }));
    }
    cut(ai, "Holes", "top", -1.0, 6.0, holes);
    let face = ai.top([0.0, 1.0, 0.0]);
    let (at, angle) = super::showcase::on_face(&face, [0.0, 2.0, 50.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": face["index"] }, "entities": [{ "type": "text", "text": "MENDY", "at": at, "height": 6, "align": "center", "angle_deg": angle }], "name": "Name sketch" }));
    ai.ok("extrude", json!({ "sketch": "Name sketch", "cut": true, "depth": 0.4, "name": "Name" }));
    mat(ai, "Carbon Fiber Composite", "carbon fiber");
    props(ai, "FQ-103", "Top plate, 2 mm carbon");
    done(ai, "Top Plate", "isometric");
}

/// The strap of the battery, with its buckle on the top.
fn strap(ai: &mut Ai) {
    ai.part();
    let band = |w: f64, lo: f64, hi: f64, r: f64| {
        let k = r * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
        closed(&[[-w, lo], [w, lo], [w, hi - r], [w - k, hi - k], [w - r, hi], [-w + r, hi], [-w + k, hi - k], [-w, hi - r]])
    };
    let s = on(ai, "Band", "front", 0.0, vec![band(19.8, 37.6, 80.6, 4.0), band(18.5, 38.9, 79.3, 3.2)]);
    ai.ok("extrude", json!({ "sketch": s, "depth": 20, "end": "mid_plane", "name": "Band" }));
    block(ai, "Buckle", [-9.0, 80.6, -12.0], [9.0, 82.0, 12.0]);
    ai.ok("fillet", json!({ "edges": [[9.0, 81.3, 12.0], [-9.0, 81.3, 12.0], [9.0, 81.3, -12.0], [-9.0, 81.3, -12.0]], "radius": 2.0, "name": "Buckle Corners" }));
    mat(ai, "Nylon", "blue cotton");
    paint_bodies(ai, &[("blue cotton", 0..1), ("black low gloss plastic", 1..2)]);
    props(ai, "FQ-602", "Battery strap, 20 mm");
    done(ai, "Battery Strap", "isometric");
}

// ---------------------------------------------------------------- all of it

fn assembly(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let put = |ai: &mut Ai, name: &str, at: [f64; 3], turn: [f64; 3]| {
        let f = ai.file(&format!("{name}.mcpart"));
        ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": turn, "fixed": true }));
    };
    put(ai, "Bottom Plate", [0.0, 6.0, 0.0], [0.0; 3]);
    let r = WHEELBASE / 2.0;
    for (k, a) in [45.0f64, 135.0, 225.0, 315.0].into_iter().enumerate() {
        put(ai, "Arm", [0.0; 3], [0.0, a, 0.0]);
        let (x, z) = (a.to_radians().cos() * r, -a.to_radians().sin() * r);
        // (The leads run back along the arm.)
        put(ai, "Motor 2306", [x, 6.0, z], [0.0, a, 0.0]);
        put(ai, "Prop 5x4.3x3", [x, 23.0, z], [0.0, 40.0 + 37.0 * k as f64, 0.0]);
    }
    for s in STANDOFFS {
        put(ai, "Standoff M3x30", [s[0], 9.0, -s[1]], [0.0; 3]);
    }
    put(ai, "Top Plate", [0.0, 39.0, 0.0], [0.0; 3]);
    put(ai, "Flight Stack", [0.0, 13.0, 0.0], [0.0; 3]);
    put(ai, "FPV Camera", [0.0, 24.0, -50.0], [-12.0, 180.0, 0.0]);
    put(ai, "Battery 6S 1100", [0.0, 41.0, 0.0], [0.0; 3]);
    put(ai, "Battery Strap", [0.0; 3], [0.0; 3]);
    put(ai, "VTX Antenna", [0.0, 12.0, 64.0], [35.0, 0.0, 0.0]);
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.save("Quad Drone.mcasm");
    report_overlaps(ai, "in the drone");
    snap(ai, "Quad Drone", "isometric");
}

#[test]
#[ignore]
fn drone_parts() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_DRONE_PARTS").expect("MENDY_DRONE_PARTS=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let all: [(&str, fn(&mut Ai)); 11] = [
        ("motor", motor), ("camera", camera), ("stack", stack), ("battery", battery), ("antenna", antenna), ("prop", prop),
        ("standoff", standoff), ("arm", arm), ("bottom", bottom_plate), ("top", top_plate), ("strap", strap),
    ];
    // (All are tried, to see everything that is wrong at once.)
    let mut wrong = vec![];
    for (name, make) in all {
        if only.as_ref().is_none_or(|o| o.split(',').any(|x| x == name)) && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&mut ai))).is_err() {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    if std::env::var("MENDY_NO_ASSEMBLY").is_err() {
        assembly(&mut ai);
    }
}
