//! A showcase made with the AI's own commands: a 1/32 racing mini 4WD on a
//! mid-motor chassis with an "advanced pack" of carbon plates, aluminium
//! rollers, stabilizer poles and a mass damper. Sized after the published
//! figures of such a chassis (80 mm wheelbase, about 68 mm tread, 4 mm
//! ground clearance, 4:1 gears, two AA cells); the design is our own and
//! carries no maker's names or marks.
//!
//! Axes: Y up, the ground at y = 0, the car runs towards +Z, X across.
//! The double-shaft motor lies on the middle line between the two cells; a
//! pinion on each end of its shaft turns a crown gear on each axle. The
//! front crown sits left of the shaft and the rear one right of it, so that
//! both axles turn the same way. One gear unit part makes both ends: the
//! rear is the front turned half round about Y, and so are the plates.
//!
//! `MENDY_MINI4WD=<folder> cargo test -p mendy-cad --lib mini4wd -- --ignored --nocapture`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none;
//! MENDY_NO_ASSEMBLY.)

use std::f64::consts::PI;

use serde_json::{Value, json};

use super::rotary::{mat, plane, props, report_overlaps, snap, spline};
use super::showcase::{Ai, circle, closed};
use crate::state::Cad;

/// Axle height (low-profile tyres, 26 mm), and where the axles are.
const AXLE_Y: f64 = 13.0;
const AXLE_Z: f64 = 40.0;
/// The wheels' middles across.
const WHEEL_X: f64 = 34.0;
/// The underside of the chassis, and the top of its floor.
const FLOOR: [f64; 2] = [4.0, 5.5];
/// Where the cells lie across, and the height of their axes.
const CELL_X: f64 = 18.0;
const CELL_Y: f64 = 12.75;
/// The pinions' middles along the shaft, and the crown gears' pitch
/// planes from the shaft (front left, rear right).
const PINION_Z: f64 = 32.0;
const CROWN_X: f64 = 2.0;
/// The carbon plates lie on the bumpers, from y = 9 to 10.5.
const PLATE_Y: f64 = 9.0;
const PLATE_T: f64 = 1.5;
/// On the front plate (the rear one is it turned round): the rollers, the
/// stabilizer poles, the mass damper's holes and the bumper screws.
const ROLLER: [f64; 2] = [45.5, 60.0];
const POLE: [f64; 2] = [40.0, 62.0];
const DAMPER: [f64; 2] = [28.0, 62.0];
const BUMPER_SCREW: [f64; 2] = [15.0, 57.0];

// ---------------------------------------------------------------- shapes

/// A spur gear's outline: `n` teeth of module `m`, simple flanks.
fn spur(n: usize, m: f64) -> Vec<[f64; 2]> {
    let (rp, p) = (m * n as f64 / 2.0, 2.0 * PI / n as f64);
    let (ra, rf) = (rp + m, rp - 1.25 * m);
    let at = |r: f64, a: f64| [r * a.cos(), r * a.sin()];
    (0..n)
        .flat_map(|i| {
            let c = p * i as f64;
            [at(rf, c - 0.30 * p), at(ra, c - 0.13 * p), at(ra, c + 0.13 * p), at(rf, c + 0.30 * p)]
        })
        .collect()
}

/// A closed body section in a plane square to Z: half width `w`, from
/// `yb` to `yt`, with full shoulders.
fn section(w: f64, yb: f64, yt: f64) -> Value {
    let h = yt - yb;
    let pts = vec![
        [0.0, yb],
        [w * 0.85, yb],
        [w, yb + h * 0.30],
        [w * 0.93, yb + h * 0.66],
        [w * 0.62, yb + h * 0.93],
        [0.0, yt],
        [-w * 0.62, yb + h * 0.93],
        [-w * 0.93, yb + h * 0.66],
        [-w, yb + h * 0.30],
        [-w * 0.85, yb],
    ];
    spline(pts, true)
}

/// A rounded dome section (the canopy): half width `w`, from `yb` to `yt`.
fn dome(w: f64, yb: f64, yt: f64) -> Value {
    let h = yt - yb;
    spline(vec![[0.0, yb], [w, yb], [w * 0.92, yb + h * 0.45], [w * 0.55, yb + h * 0.9], [0.0, yt], [-w * 0.55, yb + h * 0.9], [-w * 0.92, yb + h * 0.45], [-w, yb]], true)
}

/// A sketch on a plane square to Z at `z` (sketch x = X, y = Y).
fn at_z(ai: &mut Ai, name: &str, z: f64, entities: Vec<Value>) {
    plane(ai, &format!("{name} plane"), "front", z);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// A sketch on a plane square to X at `x` (sketch x = −Z, y = Y).
fn at_x(ai: &mut Ai, name: &str, x: f64, entities: Vec<Value>) {
    plane(ai, &format!("{name} plane"), "right", x);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// A sketch on a plane square to Y at `y` (sketch x = X, y = −Z).
fn at_y(ai: &mut Ai, name: &str, y: f64, entities: Vec<Value>) {
    plane(ai, &format!("{name} plane"), "top", y);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// A revolved part about the X axis from an outline in (x, r).
fn revolve_x(ai: &mut Ai, name: &str, outline: &[[f64; 2]]) {
    let x0 = outline.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - 2.0;
    let x1 = outline.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + 2.0;
    let sketch = format!("{name} profile");
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(outline), { "type": "line", "from": [x0, 0.0], "to": [x1, 0.0], "construction": true }], "name": sketch }));
    ai.ok("revolve", json!({ "sketch": sketch, "angle_deg": 360, "name": name }));
}

/// A groove turned round the X axis.
fn revolve_cut(ai: &mut Ai, name: &str, outline: &[[f64; 2]]) {
    let sketch = format!("{name} profile");
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(outline), { "type": "line", "from": [-50.0, 0.0], "to": [50.0, 0.0], "construction": true }], "name": sketch }));
    ai.ok("revolve", json!({ "sketch": sketch, "angle_deg": 360, "cut": true, "name": name }));
}

fn boxed(ai: &mut Ai, name: &str, min: [f64; 3], max: [f64; 3], cut: bool) {
    let c = [0, 1, 2].map(|i| (min[i] + max[i]) / 2.0);
    let s = [0, 1, 2].map(|i| max[i] - min[i]);
    ai.ok("box", json!({ "center": c, "size": s, "cut": cut, "name": name }));
}

fn cyl_x(ai: &mut Ai, name: &str, c: [f64; 3], x0: f64, x1: f64, d: f64, cut: bool) {
    ai.ok("cylinder", json!({ "base": [x0, c[1], c[2]], "axis": "x", "diameter": d, "height": x1 - x0, "cut": cut, "name": name }));
}

fn cyl_y(ai: &mut Ai, name: &str, x: f64, z: f64, y0: f64, y1: f64, d: f64, cut: bool) {
    ai.ok("cylinder", json!({ "base": [x, y0, z], "axis": "y", "diameter": d, "height": y1 - y0, "cut": cut, "name": name }));
}

fn cyl_z(ai: &mut Ai, name: &str, x: f64, y: f64, z0: f64, z1: f64, d: f64, cut: bool) {
    ai.ok("cylinder", json!({ "base": [x, y, z0], "axis": "z", "diameter": d, "height": z1 - z0, "cut": cut, "name": name }));
}

/// Faces of the part whose centre `keep` takes, painted.
fn paint(ai: &mut Ai, look: &str, keep: impl Fn([f64; 3]) -> bool) -> usize {
    let faces = ai.faces_where(|f| keep(super::showcase::v3(&f["center"])));
    let n = faces.len();
    if n > 0 {
        ai.look(look, faces);
    }
    n
}

// ---------------------------------------------------------------- parts

/// The double-shaft motor: a can with flat sides, end bells, the shaft
/// through it and the two terminals on top.
fn motor(ai: &mut Ai) {
    ai.part();
    boxed(ai, "Can", [-9.5, AXLE_Y - 7.5, -13.0], [9.5, AXLE_Y + 7.5, 13.0], false);
    // The can's long edges rounded as a can is.
    ai.ok("fillet", json!({ "edges": [[9.5, AXLE_Y + 7.5, 0.0], [-9.5, AXLE_Y + 7.5, 0.0], [9.5, AXLE_Y - 7.5, 0.0], [-9.5, AXLE_Y - 7.5, 0.0]], "radius": 3.5, "name": "Can Corners" }));
    for (name, z0, z1) in [("Front Bell", 13.0, 15.5), ("Rear Bell", -15.5, -13.0)] {
        cyl_z(ai, name, 0.0, AXLE_Y, z0, z1, 8.0, false);
    }
    cyl_z(ai, "Shaft", 0.0, AXLE_Y, -35.0, 35.0, 2.0, false);
    // Vents in the can's sides, and the terminals on top.
    for (k, x) in [(1, 9.5), (2, -9.5)] {
        boxed(ai, &format!("Vent {k}"), [x - 1.0, AXLE_Y - 1.0, -8.0], [x + 1.0, AXLE_Y + 1.0, -3.0], true);
    }
    for (k, x) in [(1, 4.5), (2, -4.5)] {
        boxed(ai, &format!("Terminal {k}"), [x - 1.2, AXLE_Y + 7.5, -1.0], [x + 1.2, AXLE_Y + 9.0, 1.0], false);
    }
    mat(ai, "Plain Carbon Steel", "polished steel");
    paint(ai, "polished copper", |c| c[1] > AXLE_Y + 7.6);
    props(ai, "M4-301", "Double-shaft motor");
    ai.save("Motor.mendy");
}

/// An AA cell along Z, its + end towards +Z.
fn cell(ai: &mut Ai) {
    ai.part();
    cyl_z(ai, "Can", 0.0, 0.0, -25.25, 24.25, 14.5, false);
    cyl_z(ai, "Nub", 0.0, 0.0, 24.25, 25.25, 5.5, false);
    ai.ok("chamfer", json!({ "edges": [[0.0, 7.25, 24.25], [0.0, 7.25, -25.25]], "distance": 0.6, "name": "Rolled Ends" }));
    mat(ai, "Plain Carbon Steel", "car paint blue");
    paint(ai, "polished steel", |c| c[2].abs() > 24.0);
    props(ai, "M4-901", "AA cell, 1.5 V");
    ai.save("Cell.mendy");
}

/// A pinion of 8 teeth, module 0.5, on the motor shaft (along Z).
fn pinion(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&spur(8, 0.5)), circle([0.0, 0.0], 2.0)], "name": "Teeth" }));
    ai.ok("extrude", json!({ "sketch": "Teeth", "depth": 4, "end": "mid_plane", "name": "Pinion" }));
    mat(ai, "Brass", "polished brass");
    props(ai, "M4-411", "Pinion 8T m0.5");
    ai.save("Pinion.mendy");
}

/// A crown gear of 32 teeth on its axle (along X): its teeth face +X, its
/// pitch plane at x = 0.
fn crown(ai: &mut Ai) {
    ai.part();
    cyl_x(ai, "Disc", [0.0; 3], -2.1, -0.6, 18.0, false);
    cyl_x(ai, "Hub", [0.0; 3], -4.1, -2.1, 5.5, false);
    let n = 32;
    let teeth: Vec<Value> = (0..n)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / n as f64;
            let (d, p) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
            let pt = |r: f64, s: f64| [r * d[0] + s * p[0], r * d[1] + s * p[1]];
            closed(&[pt(6.4, -0.45), pt(8.9, -0.38), pt(8.9, 0.38), pt(6.4, 0.45)])
        })
        .collect();
    at_x(ai, "Teeth", -0.6, teeth);
    ai.ok("extrude", json!({ "sketch": "Teeth", "depth": 1.2, "name": "Crown Teeth" }));
    cyl_x(ai, "Bore", [0.0; 3], -6.0, 2.0, 2.0, true);
    mat(ai, "POM (Acetal)", "black low gloss plastic");
    props(ai, "M4-412", "Crown gear 32T");
    ai.save("Crown Gear.mendy");
}

/// The 2 mm axle, along X.
fn axle(ai: &mut Ai) {
    ai.part();
    cyl_x(ai, "Axle", [0.0; 3], -38.0, 38.0, 2.0, false);
    ai.ok("chamfer", json!({ "edges": [[38.0, 1.0, 0.0], [-38.0, 1.0, 0.0]], "distance": 0.2, "name": "Ends" }));
    mat(ai, "Plain Carbon Steel", "polished steel");
    props(ai, "M4-421", "Axle 2 x 76");
    ai.save("Axle.mendy");
}

/// A 620 ball bearing (2 x 6 x 2.5) along X.
fn bearing(ai: &mut Ai) {
    ai.part();
    revolve_x(ai, "Rings", &[[-1.25, 1.0], [1.25, 1.0], [1.25, 3.0], [-1.25, 3.0]]);
    // The shields between the rings, a little sunk.
    revolve_cut(ai, "Shield 1", &[[1.0, 1.7], [1.3, 1.7], [1.3, 2.3], [1.0, 2.3]]);
    revolve_cut(ai, "Shield 2", &[[-1.3, 1.7], [-1.0, 1.7], [-1.0, 2.3], [-1.3, 2.3]]);
    mat(ai, "Plain Carbon Steel", "polished steel");
    props(ai, "M4-431", "Ball bearing 620 (2 x 6 x 2.5)");
    ai.save("Bearing 620.mendy");
}

/// A wheel along X, its face (and the spokes) towards +X: rim, barrel,
/// flanges, a hub and five spokes.
fn wheel(ai: &mut Ai) {
    ai.part();
    revolve_x(ai, "Rim", &[[-4.5, 1.0], [4.5, 1.0], [4.5, 11.0], [4.0, 11.0], [4.0, 10.3], [-4.0, 10.3], [-4.0, 11.0], [-4.5, 11.0], [-4.5, 9.3], [2.0, 9.3], [2.0, 2.8], [-4.5, 2.8]]);
    // Five windows between the spokes, through the disc.
    let windows: Vec<Value> = (0..5)
        .map(|k| {
            let c = 2.0 * PI * k as f64 / 5.0 + PI / 5.0;
            let half = PI / 5.0;
            let mut pts = vec![];
            for i in 0..=6 {
                let a = c - half + 2.0 * half * i as f64 / 6.0;
                // The spoke between is 1.8 wide: leave half of it each side.
                let s = (0.9f64 / 8.6).asin();
                let a = a.clamp(c - half + s, c + half - s);
                pts.push([8.6 * a.cos(), 8.6 * a.sin()]);
            }
            for i in (0..=6).rev() {
                let s = (0.9f64 / 3.6).asin();
                let a = (c - half + 2.0 * half * i as f64 / 6.0).clamp(c - half + s, c + half - s);
                pts.push([3.6 * a.cos(), 3.6 * a.sin()]);
            }
            pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
            closed(&pts)
        })
        .collect();
    at_x(ai, "Windows", 4.5, windows);
    ai.ok("extrude", json!({ "sketch": "Windows", "depth": 3.0, "cut": true, "name": "Spoke Windows" }));
    ai.ok("chamfer", json!({ "edges": [[4.5, 11.0, 0.0]], "distance": 0.3, "name": "Lip" }));
    mat(ai, "ABS", "red high gloss plastic");
    props(ai, "M4-441", "Wheel, low profile, 5 spokes");
    ai.save("Wheel.mendy");
}

/// A low-profile tyre on the wheel, two grooves round it.
fn tyre(ai: &mut Ai) {
    ai.part();
    revolve_x(ai, "Tyre", &[[-4.0, 10.3], [4.0, 10.3], [4.0, 12.0], [3.7, 12.6], [3.0, 13.0], [-3.0, 13.0], [-3.7, 12.6], [-4.0, 12.0]]);
    for (k, x) in [(1, 1.5), (2, -1.5)] {
        revolve_cut(ai, &format!("Groove {k}"), &[[x - 0.3, 12.6], [x + 0.3, 12.6], [x + 0.3, 13.5], [x - 0.3, 13.5]]);
    }
    mat(ai, "Natural Rubber", "matte rubber");
    props(ai, "M4-442", "Tyre, low profile 26 mm");
    ai.save("Tyre.mendy");
}

/// The chassis' middle: the floor, the walls round the cells and the
/// motor, the holes for the shaft.
fn center_unit(ai: &mut Ai) {
    ai.part();
    let (y0, top) = (FLOOR[0], 20.0);
    boxed(ai, "Floor", [-27.0, y0, -27.0], [27.0, FLOOR[1], 27.0], false);
    for (k, s) in [(1, 1.0), (2, -1.0)] {
        boxed(ai, &format!("Side Wall {k}"), [if s > 0.0 { 25.5 } else { -27.0 }, y0, -27.0], [if s > 0.0 { 27.0 } else { -25.5 }, top, 27.0], false);
        boxed(ai, &format!("End Wall {k}"), [-27.0, y0, if s > 0.0 { 25.5 } else { -27.0 }], [27.0, top, if s > 0.0 { 27.0 } else { -25.5 }], false);
        boxed(ai, &format!("Partition {k}"), [if s > 0.0 { 9.7 } else { -10.5 }, y0, -20.0], [if s > 0.0 { 10.5 } else { -9.7 }, 15.0, 20.0], false);
    }
    // The shaft through the end walls, and the cells' windows below.
    cyl_z(ai, "Shaft Holes", 0.0, AXLE_Y, -28.0, 28.0, 2.8, true);
    for (k, x) in [(1, CELL_X), (2, -CELL_X)] {
        boxed(ai, &format!("Window {k}"), [x - 4.0, y0 - 1.0, -16.0], [x + 4.0, FLOOR[1] + 1.0, 16.0], true);
    }
    // Lightening holes in the side walls.
    for (k, x) in [(1, 27.5), (2, -27.5)] {
        ai.ok("cylinder", json!({ "base": [x - 3.0, 13.0, -12.0], "axis": "x", "diameter": 6, "height": 6, "cut": true, "name": format!("Wall Hole {k}a") }));
        ai.ok("cylinder", json!({ "base": [x - 3.0, 13.0, 12.0], "axis": "x", "diameter": 6, "height": 6, "cut": true, "name": format!("Wall Hole {k}b") }));
    }
    mat(ai, "ABS", "red high gloss plastic");
    props(ai, "M4-101", "Center unit");
    ai.save("Center Unit.mendy");
}

/// A gear unit, drawn as the front one: the gear house round the pinion
/// and the crown gear, the bearing carriers, the floor and the bumper
/// with the plate's screw holes. Turned half round about Y it is the rear.
fn gear_unit(ai: &mut Ai) {
    ai.part();
    let y0 = FLOOR[0];
    boxed(ai, "Floor", [-29.0, y0, 27.5], [29.0, FLOOR[1], 51.0], false);
    boxed(ai, "Gear House", [-8.0, y0, 27.5], [4.5, 23.4, 51.0], false);
    boxed(ai, "Gear Room", [-6.6, FLOOR[1], 28.9], [3.1, 22.4, 49.6], true);
    // The crown gear reaches below the floor: a slot under it.
    boxed(ai, "Crown Slot", [-6.6, y0 - 1.0, 30.5], [-0.4, FLOOR[1] + 0.5, 49.6], true);
    for (k, s) in [(1, 1.0), (2, -1.0)] {
        let (a, b) = if s > 0.0 { (24.5, 29.0) } else { (-29.0, -24.5) };
        boxed(ai, &format!("Carrier {k}"), [a, y0, 33.0], [b, 19.0, 47.0], false);
        // The bearing's seat, open to the wheel.
        let (p0, p1) = if s > 0.0 { (26.0, 29.5) } else { (-29.5, -26.0) };
        cyl_x(ai, &format!("Bearing Seat {k}"), [0.0, AXLE_Y, AXLE_Z], p0, p1, 6.0, true);
        // Ribs from the carriers to the gear house.
        let (r0, r1) = if s > 0.0 { (4.5, 24.5) } else { (-24.5, -8.0) };
        boxed(ai, &format!("Rib {k}"), [r0, y0, 38.5], [r1, 15.0, 41.5], false);
    }
    cyl_x(ai, "Axle Hole", [0.0, AXLE_Y, AXLE_Z], -30.0, 30.0, 2.4, true);
    cyl_z(ai, "Shaft Hole", 0.0, AXLE_Y, 27.0, 29.5, 2.8, true);
    // The bumper, rounded at its front corners, with the plate's screws.
    boxed(ai, "Bumper", [-22.0, y0, 51.0], [22.0, PLATE_Y, 62.0], false);
    ai.ok("fillet", json!({ "edges": [[22.0, 6.5, 62.0], [-22.0, 6.5, 62.0]], "radius": 4.0, "name": "Bumper Corners" }));
    for s in [1.0, -1.0] {
        cyl_y(ai, &format!("Bumper Screw {}", if s > 0.0 { 1 } else { 2 }), s * BUMPER_SCREW[0], BUMPER_SCREW[1], y0 - 1.0, PLATE_Y + 1.0, 2.2, true);
    }
    mat(ai, "ABS", "red high gloss plastic");
    props(ai, "M4-102", "Gear unit (front and rear)");
    ai.save("Gear Unit.mendy");
}

/// The carbon plate on the front bumper (turned round, the rear one).
fn plate(ai: &mut Ai) {
    ai.part();
    let z = |p: &[[f64; 2]]| p.iter().map(|q| [q[0], -q[1]]).collect::<Vec<_>>();
    let outline = z(&[[-22.0, 51.0], [22.0, 51.0], [26.0, 55.0], [47.0, 56.5], [48.5, 58.5], [48.5, 63.5], [46.5, 66.5], [-46.5, 66.5], [-48.5, 63.5], [-48.5, 58.5], [-47.0, 56.5], [-26.0, 55.0]]);
    let mut holes = vec![closed(&outline)];
    for s in [1.0, -1.0] {
        for (p, d) in [(ROLLER, 2.2), (POLE, 2.2), (DAMPER, 2.2), (BUMPER_SCREW, 2.2)] {
            holes.push(circle([s * p[0], -p[1]], d));
        }
        holes.push(json!({ "type": "slot", "from": [s * 6.0, -61.5], "to": [s * 20.0, -61.5], "width": 3.0 }));
        holes.push(json!({ "type": "slot", "from": [s * 34.0, -58.5], "to": [s * 34.0, -64.0], "width": 2.5 }));
    }
    at_y(ai, "Plate Outline", PLATE_Y, holes);
    ai.ok("extrude", json!({ "sketch": "Plate Outline", "depth": PLATE_T, "name": "Plate" }));
    mat(ai, "Carbon Fiber Composite", "carbon fiber");
    props(ai, "M4-201", "Carbon plate 1.5 mm");
    ai.save("Carbon Plate.mendy");
}

/// A 13 mm aluminium roller with its two bearings, origin at its foot.
fn roller(ai: &mut Ai) {
    ai.part();
    cyl_y(ai, "Roller", 0.0, 0.0, 0.0, 6.0, 13.0, false);
    ai.ok("chamfer", json!({ "edges": [[6.5, 6.0, 0.0], [6.5, 0.0, 0.0]], "distance": 0.6, "name": "Edges" }));
    for (k, y0, y1) in [(1, 5.5, 6.5), (2, -0.5, 0.5)] {
        cyl_y(ai, &format!("Bearing Seat {k}"), 0.0, 0.0, y0, y1, 8.0, true);
    }
    cyl_y(ai, "Bore", 0.0, 0.0, -1.0, 7.0, 2.2, true);
    // Two grooves round it.
    for (k, y) in [(1, 2.0), (2, 4.0)] {
        ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&[[6.0, y - 0.25], [7.0, y - 0.25], [7.0, y + 0.25], [6.0, y + 0.25]]), { "type": "line", "from": [0.0, -2.0], "to": [0.0, 8.0], "construction": true }], "name": format!("Groove {k} profile") }));
        ai.ok("revolve", json!({ "sketch": format!("Groove {k} profile"), "angle_deg": 360, "cut": true, "name": format!("Groove {k}") }));
    }
    mat(ai, "6061 Aluminum", "anodized red aluminum");
    props(ai, "M4-341", "Aluminium roller 13 mm");
    ai.save("Roller.mendy");
}

/// A stabilizer pole: a red collar, a steel post, a black ball on top.
fn pole(ai: &mut Ai) {
    ai.part();
    cyl_y(ai, "Collar", 0.0, 0.0, 0.0, 3.0, 8.0, false);
    ai.ok("chamfer", json!({ "edges": [[4.0, 3.0, 0.0]], "distance": 0.6, "name": "Collar Edge" }));
    cyl_y(ai, "Post", 0.0, 0.0, 3.0, 18.0, 3.0, false);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "arc", "center": [0.0, 19.5], "start": [0.0, 16.5], "end": [0.0, 22.5] }, { "type": "line", "from": [0.0, 16.5], "to": [0.0, 22.5], "construction": true }], "name": "Ball profile" }));
    ai.ok("revolve", json!({ "sketch": "Ball profile", "angle_deg": 360, "name": "Ball" }));
    cyl_y(ai, "Thread", 0.0, 0.0, -PLATE_T + 0.1, 0.0, 2.0, false);
    mat(ai, "Plain Carbon Steel", "polished steel");
    paint(ai, "anodized red aluminum", |c| c[1] < 3.2 && c[1] > -0.1);
    paint(ai, "black high gloss plastic", |c| c[1] > 16.4);
    props(ai, "M4-311", "Stabilizer pole");
    ai.save("Stabilizer Pole.mendy");
}

/// A brass mass damper, origin at its foot.
fn damper(ai: &mut Ai) {
    ai.part();
    cyl_y(ai, "Weight", 0.0, 0.0, 0.0, 7.0, 8.0, false);
    ai.ok("chamfer", json!({ "edges": [[4.0, 7.0, 0.0]], "distance": 0.8, "name": "Top Edge" }));
    cyl_y(ai, "Bore", 0.0, 0.0, -1.0, 8.0, 2.2, true);
    mat(ai, "Brass", "polished brass");
    props(ai, "M4-321", "Mass damper, brass");
    ai.save("Mass Damper.mendy");
}

/// The brake sponge under the front plate's leading edge.
fn sponge(ai: &mut Ai) {
    ai.part();
    boxed(ai, "Sponge", [-34.0, PLATE_Y - 1.0, 62.5], [34.0, PLATE_Y, 65.5], false);
    mat(ai, "Silicone Rubber", "blue high gloss plastic");
    props(ai, "M4-331", "Brake sponge 1 mm");
    ai.save("Brake Sponge.mendy");
}

/// A battery terminal, drawn at the front of the right cell; mirrored by
/// being turned round about Y for the rear.
fn terminal(ai: &mut Ai) {
    ai.part();
    boxed(ai, "Plate", [-7.2, FLOOR[1] + 0.5, 25.25], [7.2, 19.5, 25.5], false);
    mat(ai, "Copper", "polished copper");
    props(ai, "M4-902", "Battery terminal");
    ai.save("Terminal.mendy");
}

/// The body: a lofted shell over the chassis with the canopy and the rear
/// wing on it, the wheel arches cut out.
fn body(ai: &mut Ai) {
    ai.part();
    // (z, half width, top): from the nose to the tail.
    let outer = [(62.0, 22.0, 19.0), (50.0, 38.0, 26.5), (30.0, 39.0, 28.5), (0.0, 37.0, 30.5), (-30.0, 39.0, 29.5), (-50.0, 40.0, 28.0), (-58.0, 37.0, 26.0)];
    let mut names = vec![];
    for (k, (z, w, t)) in outer.iter().enumerate() {
        let n = format!("Section {}", k + 1);
        at_z(ai, &n, *z, vec![section(*w, 8.0, *t)]);
        names.push(n);
    }
    ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": names, "cut": false, "ruled": false } }, "name": "Body Loft" }));
    // Flat underneath. The shell command cannot hollow this free-form loft
    // (OCCT's offset finds no solid at any thickness), so the inside is
    // lofted 1.2 smaller and cut out after the wing (below).
    boxed(ai, "Underside", [-50.0, 0.0, -70.0], [50.0, 11.0, 70.0], true);
    // The canopy on the roof.
    let canopy = [(20.0, 5.0, 29.0, 30.5), (10.0, 11.5, 28.0, 36.5), (-6.0, 12.0, 28.0, 37.5), (-20.0, 7.0, 28.0, 32.0)];
    let mut cn = vec![];
    for (k, (z, w, b, t)) in canopy.iter().enumerate() {
        let n = format!("Canopy {}", k + 1);
        at_z(ai, &n, *z, vec![dome(*w, *b, *t)]);
        cn.push(n);
    }
    ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": cn, "cut": false, "ruled": false } }, "name": "Canopy" }));
    // The rear wing: an aerofoil across, on two end plates.
    let foil = spline(vec![[50.0, 34.0], [52.0, 35.3], [55.0, 35.6], [58.0, 35.0], [61.0, 34.5], [58.0, 34.2], [55.0, 33.8], [52.0, 33.6]], true);
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [foil], "name": "Wing Section" }));
    ai.ok("extrude", json!({ "sketch": "Wing Section", "depth": 70, "end": "mid_plane", "name": "Wing" }));
    for (k, s) in [(1, 1.0), (2, -1.0)] {
        let x0 = if s > 0.0 { 34.3 } else { -35.5 };
        boxed(ai, &format!("End Plate {k}"), [x0, 18.0, -62.0], [x0 + 1.2, 37.5, -48.0], false);
    }
    let inner = [(60.8, 20.8, 17.8), (50.0, 36.8, 25.3), (30.0, 37.8, 27.3), (0.0, 35.8, 29.3), (-30.0, 37.8, 28.3), (-50.0, 38.8, 26.8), (-56.8, 36.0, 24.8)];
    let mut inn = vec![];
    for (k, (z, w, t)) in inner.iter().enumerate() {
        let n = format!("Inner {}", k + 1);
        at_z(ai, &n, *z, vec![section(*w, 6.0, *t)]);
        inn.push(n);
    }
    ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": inn, "cut": true, "ruled": false } }, "name": "Hollow" }));
    // Wheel arches.
    for (k, z) in [(1, AXLE_Z), (2, -AXLE_Z)] {
        cyl_x(ai, &format!("Arch {k}R"), [0.0, AXLE_Y, z], 27.5, 46.0, 31.0, true);
        cyl_x(ai, &format!("Arch {k}L"), [0.0, AXLE_Y, z], -46.0, -27.5, 31.0, true);
    }
    // Intakes in the nose and the side pods.
    for (k, x) in [(1, 8.0), (2, -8.0)] {
        boxed(ai, &format!("Nose Intake {k}"), [x - 4.0, 15.0, 44.0], [x + 4.0, 30.0, 52.0], true);
    }
    for (k, s) in [(1, 1.0), (2, -1.0)] {
        boxed(ai, &format!("Side Intake {k}"), [if s > 0.0 { 34.0 } else { -41.0 }, 16.0, -8.0], [if s > 0.0 { 41.0 } else { -34.0 }, 21.0, 16.0], true);
    }
    // Stripes: a band down each side and one along the bonnet, split out
    // of the faces they cross so they take their own paint.
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&[[-48.0, 20.5], [45.0, 22.4], [45.0, 25.2], [-48.0, 22.0]])], "name": "Side Stripe" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Side Stripe", "faces": [] } } }, "name": "Side Stripe Split" }));
    at_y(ai, "Bonnet Stripe", 40.0, vec![closed(&[[-2.5, -64.0], [2.5, -64.0], [2.5, -22.0], [-2.5, -22.0]])]);
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Bonnet Stripe", "faces": [] } } }, "name": "Bonnet Stripe Split" }));
    mat(ai, "Polycarbonate", "car paint black");
    let st = paint(ai, "car paint red", |c| (c[0].abs() > 30.0 && c[1] > 20.0 && c[1] < 26.0 && c[2].abs() < 52.0) || (c[0].abs() < 2.6 && c[1] > 18.0 && c[2] > 21.0));
    let c = paint(ai, "smoked glass", |c| c[1] > 30.0 && c[2].abs() < 21.0 && c[0].abs() < 13.0);
    let w = paint(ai, "car paint red", |c| c[2] < -47.0 && c[1] > 31.0);
    eprintln!("body: canopy faces {c}, wing faces {w}, stripe faces {st}");
    props(ai, "M4-001", "Body shell with canopy and wing");
    ai.save("Body.mendy");
}

// ---------------------------------------------------------------- assembly

fn put(ai: &mut Ai, file: &str, at: [f64; 3], turn_y: f64) {
    put_turned(ai, file, at, [0.0, turn_y, 0.0]);
}

fn put_turned(ai: &mut Ai, file: &str, at: [f64; 3], turn: [f64; 3]) {
    let f = ai.file(&format!("{file}.mendy"));
    ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": turn, "fixed": true }));
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    put(ai, "Center Unit", [0.0; 3], 0.0);
    put(ai, "Gear Unit", [0.0; 3], 0.0);
    put(ai, "Gear Unit", [0.0; 3], 180.0);
    put(ai, "Motor", [0.0; 3], 0.0);
    put(ai, "Cell", [CELL_X, CELL_Y, 0.0], 0.0);
    put(ai, "Cell", [-CELL_X, CELL_Y, 0.0], 180.0);
    for (x, t) in [(CELL_X, 0.0), (-CELL_X, 0.0), (CELL_X, 180.0), (-CELL_X, 180.0)] {
        put(ai, "Terminal", [x, 0.0, 0.0], t);
    }
    // Half a tooth round, so a gap of the pinion meets a crown tooth.
    put_turned(ai, "Pinion", [0.0, AXLE_Y, PINION_Z], [0.0, 0.0, 22.5]);
    put_turned(ai, "Pinion", [0.0, AXLE_Y, -PINION_Z], [0.0, 0.0, 22.5]);
    put(ai, "Crown Gear", [-CROWN_X, AXLE_Y, AXLE_Z], 0.0);
    put(ai, "Crown Gear", [CROWN_X, AXLE_Y, -AXLE_Z], 180.0);
    for z in [AXLE_Z, -AXLE_Z] {
        put(ai, "Axle", [0.0, AXLE_Y, z], 0.0);
        for x in [27.25, -27.25] {
            put(ai, "Bearing 620", [x, AXLE_Y, z], 0.0);
        }
        put(ai, "Wheel", [WHEEL_X, AXLE_Y, z], 0.0);
        put(ai, "Wheel", [-WHEEL_X, AXLE_Y, z], 180.0);
        put(ai, "Tyre", [WHEEL_X, AXLE_Y, z], 0.0);
        put(ai, "Tyre", [-WHEEL_X, AXLE_Y, z], 180.0);
    }
    put(ai, "Carbon Plate", [0.0; 3], 0.0);
    put(ai, "Carbon Plate", [0.0; 3], 180.0);
    put(ai, "Brake Sponge", [0.0; 3], 0.0);
    for (zs, t) in [(1.0, 0.0), (-1.0, 180.0)] {
        for s in [1.0, -1.0] {
            put(ai, "Roller", [s * ROLLER[0], PLATE_Y - 6.0, zs * ROLLER[1]], t);
            put(ai, "Stabilizer Pole", [s * POLE[0], PLATE_Y + PLATE_T, zs * POLE[1]], t);
        }
    }
    put(ai, "Mass Damper", [DAMPER[0], PLATE_Y + PLATE_T, -DAMPER[1]], 0.0);
    put(ai, "Body", [0.0; 3], 0.0);
    // M2 screws and nuts: the rollers, the bumpers, the damper.
    for zs in [1.0, -1.0] {
        for s in [1.0, -1.0] {
            ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [s * ROLLER[0] + 1.6, PLATE_Y + PLATE_T, zs * ROLLER[1]], "size": "M2", "nut": "hex nut" }));
            ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [s * BUMPER_SCREW[0] + 1.6, PLATE_Y + PLATE_T, zs * BUMPER_SCREW[1]], "size": "M2", "nut": "hex nut" }));
        }
    }
    ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [DAMPER[0] + 1.6, PLATE_Y + PLATE_T + 7.0, -DAMPER[1]], "size": "M2", "nut": "hex nut" }));
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}", s["components"].as_array().map_or(0, |c| c.len()));
    report_overlaps(ai, "assembled");
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Mini 4WD.mendyasm");
    for v in ["isometric", "front", "top", "right"] {
        snap(ai, &format!("Mini 4WD {v}"), v);
    }
}

#[test]
#[ignore]
fn mini4wd() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_MINI4WD").expect("MENDY_MINI4WD=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, fn(&mut Ai))> = vec![
        ("Motor", motor),
        ("Cell", cell),
        ("Pinion", pinion),
        ("Crown Gear", crown),
        ("Axle", axle),
        ("Bearing 620", bearing),
        ("Wheel", wheel),
        ("Tyre", tyre),
        ("Center Unit", center_unit),
        ("Gear Unit", gear_unit),
        ("Carbon Plate", plate),
        ("Roller", roller),
        ("Stabilizer Pole", pole),
        ("Mass Damper", damper),
        ("Brake Sponge", sponge),
        ("Terminal", terminal),
        ("Body", body),
    ];
    for (name, make) in parts {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|n| n == name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        snap(&mut ai, name, "isometric");
        eprintln!("{name}: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_ASSEMBLY").is_err() {
        assemble(&mut ai);
    }
}
