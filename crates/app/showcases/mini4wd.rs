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

/// One cross-section of the body, in a plane square to Z.
#[derive(Clone, Copy)]
struct Cut {
    z: f64,
    /// Half width at the sills.
    w: f64,
    /// The fender crest: across and up.
    xf: f64,
    yf: f64,
    /// The valley between the fenders, and the middle: above the valley
    /// where the canopy is, at it elsewhere. `cw` is the canopy's half
    /// width.
    yv: f64,
    cw: f64,
    yc: f64,
}

/// The bottom of every section (cut away flat at y = 11 later).
const BODY_YB: f64 = 8.0;

/// The section's outline: the same points everywhere, so the loft matches
/// them: sill, fender shoulder, crest, valley, canopy flank, middle.
fn car_section(c: &Cut) -> Value {
    let (w, yb) = (c.w, BODY_YB);
    let h = c.yf - yb;
    let xv = (c.xf + c.cw) / 2.0;
    let right = [
        [0.82 * w, yb],
        [w, yb + 0.42 * h],
        [c.xf + 0.55 * (w - c.xf), c.yf - 0.14 * h],
        [c.xf, c.yf],
        [xv, c.yv],
        [c.cw, c.yv + 0.55 * (c.yc - c.yv)],
    ];
    let mut pts = vec![[0.0, yb]];
    pts.extend(right);
    pts.push([0.0, c.yc]);
    pts.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
    spline(pts, true)
}

/// The body's sections from the nose to the tail. Low nose, fenders over
/// the wheels with a valley between, the canopy in the middle of the
/// roof, a Kamm tail.
const CUTS: [Cut; 8] = [
    Cut { z: 66.0, w: 24.0, xf: 16.0, yf: 15.0, yv: 15.4, cw: 8.0, yc: 15.6 },
    Cut { z: 56.0, w: 33.0, xf: 26.0, yf: 25.5, yv: 24.2, cw: 9.0, yc: 24.6 },
    Cut { z: 40.0, w: 40.0, xf: 33.0, yf: 31.0, yv: 25.6, cw: 10.0, yc: 26.0 },
    Cut { z: 22.0, w: 39.0, xf: 31.0, yf: 28.5, yv: 26.0, cw: 12.0, yc: 28.5 },
    Cut { z: 4.0, w: 36.5, xf: 30.0, yf: 26.0, yv: 24.0, cw: 13.0, yc: 34.0 },
    Cut { z: -16.0, w: 37.5, xf: 30.5, yf: 27.0, yv: 25.0, cw: 11.0, yc: 31.0 },
    Cut { z: -40.0, w: 40.5, xf: 33.0, yf: 31.5, yv: 26.0, cw: 8.0, yc: 26.4 },
    Cut { z: -58.0, w: 39.0, xf: 31.0, yf: 27.0, yv: 25.5, cw: 8.0, yc: 25.8 },
];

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

/// The body: one loft through eight sections, held to a roofline and two
/// fender crests by guide curves, leaving the nose square to it, as a thin
/// wall open underneath; the wheel arches cut, a wing on two stays, the
/// canopy, stripes and intakes split out of the faces for their paint.
fn body(ai: &mut Ai) {
    ai.part();
    let mut names = vec![];
    for (k, c) in CUTS.iter().enumerate() {
        let n = format!("Section {}", k + 1);
        at_z(ai, &n, c.z, vec![car_section(c)]);
        names.push(n);
    }
    // Guides on planes square to X (sketch x = -Z): the roofline in the
    // middle, and the height of each fender crest, rising over the wheels
    // and dipping between them. Each passes through the sections and says
    // what happens between them.
    let roof: Vec<[f64; 2]> = [(66.0, 15.6), (61.0, 21.0), (56.0, 24.6), (48.0, 25.6), (40.0, 26.0), (31.0, 26.6), (22.0, 28.5), (13.0, 31.8), (4.0, 34.0), (-6.0, 33.3), (-16.0, 31.0), (-28.0, 28.0), (-40.0, 26.4), (-50.0, 26.0), (-58.0, 25.8)]
        .iter()
        .map(|(z, y)| [-z, *y])
        .collect();
    at_x(ai, "Roofline", 0.0, vec![spline(roof, false)]);
    let crest: Vec<[f64; 2]> = [(66.0, 15.0), (61.0, 20.5), (56.0, 25.5), (48.0, 29.0), (40.0, 31.0), (31.0, 29.8), (22.0, 28.5), (13.0, 26.8), (4.0, 26.0), (-6.0, 26.2), (-16.0, 27.0), (-28.0, 29.6), (-40.0, 31.5), (-50.0, 30.2), (-58.0, 27.0)]
        .iter()
        .map(|(z, y)| [-z, *y])
        .collect();
    at_x(ai, "Crest Right", 32.0, vec![spline(crest.clone(), false)]);
    at_x(ai, "Crest Left", -32.0, vec![spline(crest, false)]);
    let t = std::time::Instant::now();
    ai.ok(
        "add_feature",
        json!({ "kind": { "Loft": { "sketches": names, "cut": false, "ruled": false, "more": {
            "guides": ["Roofline", "Crest Right", "Crest Left"],
            "start": { "kind": "NormalToProfile", "length": 0.6 },
            // A wall 1 mm thick, closed at the nose and the tail. (Shell
            // cannot offset a free-form loft like this one.)
            "thin": { "thickness": 1.0, "cap_ends": true },
        } } }, "name": "Body Loft" }),
    );
    eprintln!("body loft: {:.2} s", t.elapsed().as_secs_f64());
    // Open underneath, at the top of the bumpers.
    boxed(ai, "Underside", [-50.0, 0.0, -75.0], [50.0, 11.0, 75.0], true);
    // Wheel arches: 2.5 round the tyres (x 30 to 38), through the fenders'
    // sides only.
    for (k, z) in [(1, AXLE_Z), (2, -AXLE_Z)] {
        cyl_x(ai, &format!("Arch {k}R"), [0.0, AXLE_Y, z], 29.5, 46.0, 31.0, true);
        cyl_x(ai, &format!("Arch {k}L"), [0.0, AXLE_Y, z], -46.0, -29.5, 31.0, true);
    }
    // The rear wing: a thin aerofoil across, a gurney lip, two stays down
    // to the deck and end plates.
    let foil = spline(vec![[47.0, 36.0], [49.5, 37.1], [53.0, 37.4], [57.0, 36.9], [60.0, 36.3], [57.0, 36.0], [53.0, 35.8], [49.5, 35.7]], true);
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [foil], "name": "Wing Section" }));
    ai.ok("extrude", json!({ "sketch": "Wing Section", "depth": 70, "end": "mid_plane", "name": "Wing" }));
    boxed(ai, "Gurney", [-35.0, 36.2, -60.4], [35.0, 37.6, -59.8], false);
    for (k, x) in [(1, 18.0), (2, -18.0)] {
        let n = format!("Stay {k}");
        at_x(ai, &format!("{n} Profile"), x, vec![closed(&[[45.0, 24.0], [55.0, 24.0], [55.5, 36.2], [50.0, 36.2]])]);
        ai.ok("extrude", json!({ "sketch": format!("{n} Profile"), "depth": 1.2, "end": "mid_plane", "name": n }));
    }
    // The end plates clear the rear stabilizer balls (x 37 to 43).
    for (k, x) in [(1, 35.0), (2, -36.0)] {
        boxed(ai, &format!("End Plate {k}"), [x, 31.0, -62.0], [x + 1.0, 39.5, -45.5], false);
    }
    // Paint lines split out of the faces from above (top sketch: x = X,
    // y = -Z): the canopy, two stripes nose to tail either side of it, and
    // the intakes on the nose and ahead of the rear wheels; a stripe along
    // each sill from the side.
    let mut canopy: Vec<[f64; 2]> = vec![[0.0, -25.0], [6.0, -21.0], [10.5, -12.0], [12.0, -2.0], [11.0, 9.0], [7.5, 18.0], [0.0, 24.0]];
    let back: Vec<[f64; 2]> = canopy[1..canopy.len() - 1].iter().rev().map(|p| [-p[0], p[1]]).collect();
    canopy.extend(back);
    at_y(ai, "Canopy Line", 40.0, vec![spline(canopy, true)]);
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Canopy Line", "faces": [] } } }, "name": "Canopy Split" }));
    let band = |x0: f64, x1: f64, z0: f64, z1: f64| closed(&[[x0, -z1], [x1, -z1], [x1, -z0], [x0, -z0]]);
    at_y(ai, "Stripe Lines", 40.0, vec![band(3.5, 6.5, 26.0, 67.0), band(-6.5, -3.5, 26.0, 67.0), band(3.5, 6.5, -59.0, -27.0), band(-6.5, -3.5, -59.0, -27.0)]);
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Stripe Lines", "faces": [] } } }, "name": "Stripes Split" }));
    at_y(ai, "Intake Lines", 40.0, vec![band(9.0, 17.0, 52.0, 60.0), band(-17.0, -9.0, 52.0, 60.0)]);
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Intake Lines", "faces": [] } } }, "name": "Intakes Split" }));
    // From the side (right sketch: x = -Z, y = Y): the sill stripe and the
    // side intakes ahead of the rear wheels.
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&[[-52.0, 15.0], [24.0, 15.0], [24.0, 16.6], [-52.0, 16.6]]), closed(&[[8.0, 18.5], [21.0, 18.5], [21.0, 23.0], [10.0, 23.0]])], "name": "Side Lines" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Side Lines", "faces": [] } } }, "name": "Side Split" }));
    mat(ai, "Polycarbonate", "car paint blue");
    let c = paint(ai, "smoked glass", |c| c[1] > 27.0 && c[0].abs() < 12.5 && c[2] > -25.0 && c[2] < 24.0);
    let st = paint(ai, "powder coat white", |c| (c[0].abs() > 3.4 && c[0].abs() < 6.6 && c[1] > 12.0 && c[1] < 33.0 && (c[2] > 25.0 || c[2] < -26.0)) || (c[0].abs() > 30.0 && c[1] > 14.8 && c[1] < 16.8 && c[2] > -24.5 && c[2] < 52.5));
    let i = paint(ai, "black low gloss plastic", |c| (c[0].abs() > 8.8 && c[0].abs() < 17.2 && c[2] > 51.8 && c[2] < 60.2 && c[1] > 12.0) || (c[0].abs() > 30.0 && c[1] > 18.3 && c[1] < 23.2 && c[2] > -21.2 && c[2] < -7.8));
    let w = paint(ai, "carbon fiber", |c| c[2] < -44.0 && c[1] > 34.0 && c[0].abs() < 34.9);
    let e = paint(ai, "car paint red", |c| c[2] < -44.0 && (c[0].abs() > 34.9 || (c[0].abs() > 16.0 && c[0].abs() < 20.0 && c[1] > 24.0)));
    eprintln!("body: canopy faces {c}, stripe faces {st}, intake faces {i}, wing faces {w}, red faces {e}");
    props(ai, "M4-001", "Body shell with canopy and wing");
    ai.save("Body.mendy");
    if std::env::var("MENDY_BODY_VIEWS").is_ok() {
        for v in ["front", "top", "right", "trimetric"] {
            snap(ai, &format!("Body {v}"), v);
        }
    }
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
