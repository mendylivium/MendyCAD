//! A showcase made with the AI's own commands: the chassis of a jeepney,
//! without its body. Traditional jeepneys have no standard chassis; this
//! one is our own, in the manner of a light-truck ladder frame (front
//! engine, rear-wheel drive, leaf springs on solid axles): 3600 mm
//! wheelbase, 1560 mm track, 7.50-16 tyres, left-hand drive. The diesel
//! engine (jeepney.rs) goes in as a subassembly.
//!
//! The engine's axes: Y up, the crank along Z, the front (fan) towards −Z,
//! which is the way the jeepney goes. The ground is at y = GROUND.
//!
//! `MENDY_JEEPNEY=<dir> cargo test -p mendy-cad --lib jeepney_chassis -- --ignored`
//! (the engine's files must be in <dir> already).

use serde_json::{Value, json};

use super::showcase::{Ai, block_between, circle, closed, cyl, v3};
use crate::state::Cad;

const GROUND: f64 = -480.0;
/// Wheel centres: height, across, front and rear axles along Z.
const WY: f64 = -80.0;
const WX: f64 = 780.0;
const FA: f64 = -150.0;
const RA: f64 = 3450.0;
/// Frame rails: C channels, web outside at x = ±RAIL.
const RAIL: f64 = 420.0;
const RAIL_LO: f64 = 130.0;
const RAIL_HI: f64 = 310.0;
const FRAME_FRONT: f64 = -950.0;
const FRAME_REAR: f64 = 4550.0;
/// Kingpins.
const KX: f64 = 690.0;
/// The steering box, the pitman arm's ball and the knuckle's arm ball.
const BOX: [f64; 3] = [-490.0, 225.0, -700.0];
const PITMAN_BALL: [f64; 3] = [-575.0, -30.0, -700.0];
const ARM_BALL: [f64; 3] = [-540.0, 20.0, FA - 20.0];
/// Tie rod ends, ahead of the axle.
const TIE_Z: f64 = FA - 140.0;
const TIE_X: f64 = 640.0;
/// Steering column: base on the box and its direction (in the y-z plane).
const COLUMN_BASE: [f64; 3] = [-490.0, 310.0, -700.0];
const COLUMN_TILT: f64 = 59.74;
const COLUMN_LEN: f64 = 1390.0;
/// Differential: pinion on the propeller shaft's axis (y = 0), ring gear radius.
const RING_R: f64 = 130.0;
const PINION_R: f64 = 25.0;

fn plane(ai: &mut Ai, name: &str, base: &str, offset: f64) {
    ai.ok("reference_plane", json!({ "base": base, "offset": offset, "name": name }));
}

/// A closed outline on a plane parallel to `base` at `offset`, extruded `depth` along its normal.
fn slab(ai: &mut Ai, name: &str, base: &str, offset: f64, depth: f64, shape: Value) {
    plane(ai, &format!("{name} plane"), base, offset);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [shape], "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "name": name }));
}

fn mat(ai: &mut Ai, material: &str, look: &str) {
    ai.ok("set_appearance", json!({ "material": material }));
    ai.look(look, vec![]);
}

/// A body turned about the line along X at (y, z) = (WY, 0): `pts` are
/// [x, radius] on the Front plane.
fn turned_x(ai: &mut Ai, name: &str, pts: &[[f64; 2]], cut: bool) {
    let p: Vec<[f64; 2]> = pts.iter().map(|q| [q[0], WY + q[1]]).collect();
    let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[0]), a.1.max(q[0])));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&p), { "type": "line", "from": [lo - 20.0, WY], "to": [hi + 20.0, WY], "construction": true }], "name": format!("{name} sketch") }));
    ai.ok("revolve", json!({ "sketch": format!("{name} sketch"), "cut": cut, "name": name }));
}

// ---------------------------------------------------------------- frame

fn frame_rail(ai: &mut Ai) {
    ai.part();
    let (o, t, f) = (RAIL, 6.0, 70.0);
    // A C channel, open towards the middle.
    let c = closed(&[[o, RAIL_LO], [o, RAIL_HI], [o - f, RAIL_HI], [o - f, RAIL_HI - t], [o - t, RAIL_HI - t], [o - t, RAIL_LO + t], [o - f, RAIL_LO + t], [o - f, RAIL_LO]]);
    slab(ai, "Rail", "front", FRAME_FRONT, FRAME_REAR - FRAME_FRONT, c);
    // Rivet holes along the web, and the front horn turned up a little.
    let holes: Vec<Value> = (0..28).map(|k| json!([o, RAIL_LO + 40.0, FRAME_FRONT + 120.0 + 195.0 * k as f64])).collect();
    ai.ok("hole", json!({ "positions": holes, "diameter": 12.0, "name": "Rivet holes" }));
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Frame Rail.mendy");
}

/// A crossmember between the rails: a C channel across, with gussets.
fn crossmember(ai: &mut Ai) {
    ai.part();
    let w = RAIL - 70.0;
    block_between(ai, "Web", [-w, RAIL_LO + 20.0, -4.0], [w, RAIL_HI - 20.0, 4.0], false);
    block_between(ai, "Top flange", [-w, RAIL_HI - 26.0, -40.0], [w, RAIL_HI - 20.0, 4.0], false);
    block_between(ai, "Bottom flange", [-w, RAIL_LO + 20.0, -40.0], [w, RAIL_LO + 26.0, 4.0], false);
    for (n, s) in [("Gusset R", 1.0), ("Gusset L", -1.0)] {
        let x0 = s * w;
        block_between(ai, n, [x0.min(x0 - s * 6.0), RAIL_LO + 20.0, -60.0], [x0.max(x0 - s * 6.0), RAIL_HI - 20.0, 4.0], false);
    }
    cyl(ai, "Lightening hole", [0.0, (RAIL_LO + RAIL_HI) / 2.0, -5.0], "z", 80.0, 10.0, true);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Crossmember.mendy");
}

/// Two cheeks hanging from the rail with the eye's pin between, `drop` below it.
fn spring_hanger(ai: &mut Ai, name: &str, drop: f64) {
    ai.part();
    for (n, x) in [("Cheek out", 36.0), ("Cheek in", -44.0)] {
        ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&[[-40.0, RAIL_LO], [40.0, RAIL_LO], [16.0, RAIL_LO - drop - 18.0], [-16.0, RAIL_LO - drop - 18.0]])], "name": format!("{n} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{n} sketch"), "depth": 8, "start_offset": x, "name": n }));
    }
    cyl(ai, "Pin", [-50.0, RAIL_LO - drop, 0.0], "x", 20.0, 100.0, false);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save(&format!("{name}.mendy"));
}

/// Where a spring's eyes are: its top leaf's middle, the bend, half its length.
fn eye_height(top: f64, bend: f64, half: f64) -> f64 {
    top + bend - (bend * bend - half * half).sqrt() + 12.0
}

const FRONT_TOP: f64 = -20.0;
const REAR_TOP: f64 = 34.0;

/// A leaf spring along Z, centred at x = 0, z = 0, its top leaf's middle at
/// `top`: leaves on arcs of radius `bend`, each shorter than the one above.
fn leaf_spring(ai: &mut Ai, name: &str, length: f64, leaves: usize, top: f64, bend: f64) {
    ai.part();
    let t = 9.0;
    let width = 70.0;
    for k in 0..leaves {
        let half = length / 2.0 - k as f64 * (length / 2.0 - 120.0) / leaves as f64;
        let (r_out, r_in) = (bend + (k as f64 + 1.0) * t, bend + k as f64 * t);
        let centre = top + bend;
        // On the Right plane: sketch x is −Z.
        let arc = |r: f64, s: f64| -> [f64; 2] { let a = (s / bend).asin(); [-(r * a.sin()), centre - r * a.cos()] };
        let n = 16;
        let mut pts: Vec<[f64; 2]> = (0..=n).map(|i| arc(r_out, -half + 2.0 * half * i as f64 / n as f64)).collect();
        pts.extend((0..=n).rev().map(|i| arc(r_in, -half + 2.0 * half * i as f64 / n as f64)));
        let leaf = format!("Leaf {}", k + 1);
        ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&pts)], "name": format!("{leaf} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{leaf} sketch"), "end": "mid_plane", "depth": width, "name": leaf }));
    }
    // Eyes at both ends of the top leaf, and the centre bolt.
    let half = length / 2.0;
    let rise = bend - (bend * bend - half * half).sqrt();
    for (n, z) in [("Front eye", -half), ("Rear eye", half)] {
        cyl(ai, n, [-width / 2.0, top + rise + 12.0, z], "x", 44.0, width, false);
        cyl(ai, &format!("{n} bore"), [-width / 2.0 - 1.0, top + rise + 12.0, z], "x", 20.4, width + 2.0, true);
    }
    cyl(ai, "Centre bolt", [0.0, top - leaves as f64 * t - 12.0, 0.0], "y", 12.0, leaves as f64 * t + 24.0, false);
    mat(ai, "Alloy Steel", "car paint black");
    ai.save(&format!("{name}.mendy"));
}

fn u_bolt(ai: &mut Ai, name: &str, span: f64) {
    ai.part();
    for (n, z) in [("Leg front", -50.0), ("Leg rear", 50.0)] {
        cyl(ai, n, [0.0, -span, z], "y", 16.0, span + 25.0, false);
    }
    block_between(ai, "Saddle", [-45.0, 0.0, -60.0], [45.0, 14.0, 60.0], false);
    block_between(ai, "Clamp plate", [-45.0, -span - 12.0, -60.0], [45.0, -span, 60.0], false);
    mat(ai, "Alloy Steel", "galvanized steel");
    ai.save(&format!("{name}.mendy"));
}

fn shock(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Body", [0.0, 0.0, 0.0], "y", 56.0, 200.0, false);
    cyl(ai, "Rod", [0.0, 200.0, 0.0], "y", 18.0, 70.0, false);
    cyl(ai, "Dust cover", [0.0, 230.0, 0.0], "y", 62.0, 30.0, false);
    for (n, y) in [("Lower eye", -14.0), ("Upper eye", 284.0)] {
        cyl(ai, n, [-25.0, y, 0.0], "x", 30.0, 50.0, false);
    }
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Shock Absorber.mendy");
}

// ---------------------------------------------------------------- front axle and steering

fn front_axle(ai: &mut Ai) {
    ai.part();
    // An I-beam dropped in the middle under the oil pan, on the Front plane.
    let half = [[0.0, -230.0], [300.0, -230.0], [380.0, -120.0], [460.0, -120.0], [KX - 30.0, -135.0], [KX - 30.0, -25.0], [460.0, -74.0], [380.0, -74.0], [300.0, -165.0], [0.0, -165.0]];
    let mut pts: Vec<[f64; 2]> = half.to_vec();
    pts.extend(half.iter().rev().map(|p| [-p[0], p[1]]));
    pts.dedup();
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&pts)], "name": "Beam sketch" }));
    ai.ok("extrude", json!({ "sketch": "Beam sketch", "end": "mid_plane", "depth": 70, "name": "Beam" }));
    for (n, s) in [("Boss R", 1.0), ("Boss L", -1.0)] {
        cyl(ai, n, [s * KX, -140.0, 0.0], "y", 70.0, 120.0, false);
        cyl(ai, &format!("{n} bore"), [s * KX, -141.0, 0.0], "y", 32.2, 122.0, true);
    }
    for (n, s) in [("Spring pad R", 1.0), ("Spring pad L", -1.0)] {
        block_between(ai, n, [s * RAIL - 45.0, -80.0, -60.0], [s * RAIL + 45.0, -74.0, 60.0], false);
    }
    mat(ai, "Alloy Steel", "car paint black");
    ai.save("Front Axle.mendy");
}

/// The steering knuckle on the right (s = 1) or the left (s = −1).
fn knuckle(ai: &mut Ai, s: f64) {
    ai.part();
    let x = |v: f64| s * v;
    // Yokes above and below the axle's boss, joined outside it, the kingpin through them.
    cyl(ai, "Upper yoke", [x(KX), -18.0, 0.0], "y", 64.0, 24.0, false);
    cyl(ai, "Lower yoke", [x(KX), -166.0, 0.0], "y", 64.0, 24.0, false);
    block_between(ai, "Web", [x(KX + 28.0).min(x(KX + 50.0)), -166.0, -32.0], [x(KX + 28.0).max(x(KX + 50.0)), 6.0, 32.0], false);
    cyl(ai, "Kingpin", [x(KX), -166.0, 0.0], "y", 32.0, 172.0, false);
    // The spindle the hub turns on.
    let (a, b) = (x(KX + 50.0), x(880.0));
    cyl(ai, "Spindle", [a.min(b), WY, 0.0], "x", 50.0, (b - a).abs(), false);
    cyl(ai, "Spindle nose", [a.min(b).min(x(910.0)), WY, 0.0], "x", 30.0, 910.0 - 880.0 + (b - a).abs(), false);
    // The tie rod arm reaches forward and in, to a pin standing up (z here is from the axle).
    let tz = TIE_Z - FA;
    block_between(ai, "Tie rod arm", [x(KX).min(x(TIE_X)) - 10.0, -150.0, tz - 10.0], [x(KX).max(x(TIE_X)) + 10.0, -125.0, -10.0], false);
    cyl(ai, "Tie rod pin", [x(TIE_X), -150.0, tz], "y", 20.0, 70.0, false);
    if s < 0.0 {
        // The left one also takes the drag link, on an arm from its top.
        let bz = ARM_BALL[2] - FA;
        block_between(ai, "Steering arm", [-KX - 12.0, -6.0, bz - 12.0], [ARM_BALL[0] + 12.0, 10.0, 12.0], false);
        block_between(ai, "Ball neck", [ARM_BALL[0] - 8.0, 4.0, bz - 8.0], [ARM_BALL[0] + 8.0, ARM_BALL[1], bz + 8.0], false);
        ball(ai, "Arm ball", [ARM_BALL[0], ARM_BALL[1], bz], 18.0);
    }
    mat(ai, "Alloy Steel", "polished steel");
    ai.save(if s > 0.0 { "Steering Knuckle Right.mendy" } else { "Steering Knuckle Left.mendy" });
}

/// A brake drum and hub on the right; the left one is the same turned round.
fn front_hub(ai: &mut Ai) {
    ai.part();
    turned_x(ai, "Drum", &[[740.0, 60.0], [740.0, 160.0], [836.0, 160.0], [836.0, 100.0], [846.0, 100.0], [846.0, 30.0], [826.0, 30.0], [826.0, 145.0], [750.0, 145.0], [750.0, 60.0]], false);
    turned_x(ai, "Hub", &[[760.0, 25.1], [760.0, 60.0], [846.0, 60.0], [846.0, 45.0], [878.0, 45.0], [878.0, 25.1]], false);
    for k in 0..6 {
        let a = (k as f64 * 60.0).to_radians();
        cyl(ai, &format!("Stud {}", k + 1), [846.0, WY + 75.0 * a.cos(), 75.0 * a.sin()], "x", 16.0, 26.0, false);
    }
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Front Hub.mendy");
}

fn tie_rod(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Tube", [-TIE_X + 30.0, -100.0, TIE_Z], "x", 30.0, 2.0 * TIE_X - 60.0, false);
    for (n, s) in [("End R", 1.0), ("End L", -1.0)] {
        let (a, b) = (s * (TIE_X - 45.0), s * TIE_X);
        block_between(ai, &format!("{n} arm"), [a.min(b), -112.0, TIE_Z - 14.0], [a.max(b), -88.0, TIE_Z + 14.0], false);
        cyl(ai, &format!("{n} eye"), [s * TIE_X, -112.0, TIE_Z], "y", 36.0, 24.0, false);
        cyl(ai, &format!("{n} bore"), [s * TIE_X, -113.0, TIE_Z], "y", 20.2, 26.0, true);
    }
    mat(ai, "Alloy Steel", "car paint black");
    ai.save("Tie Rod.mendy");
}

fn steering_box(ai: &mut Ai) {
    ai.part();
    let [x, y, z] = BOX;
    block_between(ai, "Housing", [x - 60.0, y - 75.0, z - 80.0], [x + 70.0, y + 75.0, z + 80.0], false);
    cyl(ai, "Sector cover", [x - 70.0, y, z], "x", 120.0, 10.0, false);
    cyl(ai, "Sector bore", [x - 90.0, y, z], "x", 30.2, 120.0, true);
    cyl(ai, "Input boss", [COLUMN_BASE[0], y + 60.0, COLUMN_BASE[2]], "y", 50.0, COLUMN_BASE[1] - y - 60.0, false);
    // Mounting flange bolted to the outside of the left rail.
    block_between(ai, "Flange", [-RAIL - 10.0, y - 90.0, z - 100.0], [-RAIL, y + 80.0, z + 100.0], false);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Steering Box.mendy");
}

/// A ball on the Front plane through z, turned about its vertical line.
fn ball(ai: &mut Ai, name: &str, c: [f64; 3], r: f64) {
    plane(ai, &format!("{name} plane"), "front", c[2]);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [{ "type": "arc", "center": [c[0], c[1]], "start": [c[0], c[1] - r], "end": [c[0], c[1] + r] }, { "type": "line", "from": [c[0], c[1] + r], "to": [c[0], c[1] - r] }, { "type": "line", "from": [c[0], c[1] - r - 10.0], "to": [c[0], c[1] + r + 10.0], "construction": true }], "name": format!("{name} sketch") }));
    ai.ok("revolve", json!({ "sketch": format!("{name} sketch"), "name": name }));
}

fn pitman_arm_part(ai: &mut Ai) {
    ai.part();
    let [x, y, z] = BOX;
    cyl(ai, "Sector shaft", [x - 95.0, y, z], "x", 30.0, 120.0, false);
    cyl(ai, "Sector gear", [x - 20.0, y, z], "x", 144.0, 30.0, false);
    block_between(ai, "Arm", [PITMAN_BALL[0] - 10.0, PITMAN_BALL[1], z - 20.0], [PITMAN_BALL[0] + 10.0, y + 20.0, z + 20.0], false);
    ball(ai, "Ball", PITMAN_BALL, 18.0);
    mat(ai, "Alloy Steel", "car paint black");
    ai.save("Pitman Arm.mendy");
}

/// The drag link along +Z from its front ball (at the origin): it is put in
/// turned towards the knuckle's arm.
fn drag_link_len() -> f64 {
    ((ARM_BALL[0] - PITMAN_BALL[0]).powi(2) + (ARM_BALL[1] - PITMAN_BALL[1]).powi(2) + (ARM_BALL[2] - PITMAN_BALL[2]).powi(2)).sqrt()
}

fn drag_link(ai: &mut Ai) {
    ai.part();
    let l = drag_link_len();
    cyl(ai, "Tube", [0.0, 0.0, 10.0], "z", 28.0, l - 20.0, false);
    for (n, zz) in [("Front socket", 0.0), ("Rear socket", l)] {
        ball(ai, n, [0.0, 0.0, zz], 18.0);
    }
    mat(ai, "Alloy Steel", "car paint black");
    ai.save("Drag Link.mendy");
}

/// The column tube, along +Y from the origin; it is put in tilted.
fn steering_column(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Tube", [0.0, 40.0, 0.0], "y", 50.0, COLUMN_LEN - 140.0, false);
    cyl(ai, "Bracket", [0.0, COLUMN_LEN * 0.6, 0.0], "y", 80.0, 20.0, false);
    cyl(ai, "Bore", [0.0, 39.0, 0.0], "y", 24.4, COLUMN_LEN, true);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Steering Column.mendy");
}

/// The shaft in the column and the wheel on its top, along +Y.
fn steering_wheel(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Shaft", [0.0, 0.0, 0.0], "y", 24.0, COLUMN_LEN - 60.0, false);
    cyl(ai, "Hub", [0.0, COLUMN_LEN - 70.0, 0.0], "y", 70.0, 60.0, false);
    // The rim: a ring turned about the shaft, and four spokes.
    let r = 225.0;
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([r, COLUMN_LEN - 30.0], 30.0), { "type": "line", "from": [0.0, COLUMN_LEN - 100.0], "to": [0.0, COLUMN_LEN + 50.0], "construction": true }], "name": "Rim sketch" }));
    ai.ok("revolve", json!({ "sketch": "Rim sketch", "name": "Rim" }));
    block_between(ai, "Spoke", [30.0, COLUMN_LEN - 42.0, -10.0], [r - 10.0, COLUMN_LEN - 30.0, 10.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Spoke"], "axis": "y", "count": 4, "name": "Spokes" }));
    mat(ai, "ABS", "black low gloss plastic");
    ai.save("Steering Wheel.mendy");
}

// ---------------------------------------------------------------- wheels

fn rim(ai: &mut Ai) {
    ai.part();
    turned_x(ai, "Rim", &[[710.0, 203.0], [710.0, 222.0], [720.0, 222.0], [723.0, 200.0], [762.0, 182.0], [802.0, 182.0], [838.0, 200.0], [840.0, 222.0], [850.0, 222.0], [850.0, 203.0], [843.0, 194.0], [806.0, 176.0], [758.0, 176.0], [717.0, 194.0]], false);
    turned_x(ai, "Disc", &[[846.0, 46.0], [846.0, 200.0], [858.0, 200.0], [858.0, 46.0]], false);
    for k in 0..6 {
        let a = (k as f64 * 60.0).to_radians();
        cyl(ai, &format!("Stud hole {}", k + 1), [845.0, WY + 75.0 * a.cos(), 75.0 * a.sin()], "x", 18.0, 14.0, true);
        let b = a + 30f64.to_radians();
        cyl(ai, &format!("Hand hole {}", k + 1), [845.0, WY + 140.0 * b.cos(), 140.0 * b.sin()], "x", 46.0, 14.0, true);
    }
    mat(ai, "Plain Carbon Steel", "car paint silver");
    ai.save("Wheel Rim.mendy");
}

fn tire(ai: &mut Ai) {
    ai.part();
    turned_x(ai, "Tyre", &[[705.0, 203.0], [690.0, 240.0], [682.0, 300.0], [684.0, 360.0], [698.0, 388.0], [725.0, 400.0], [835.0, 400.0], [862.0, 388.0], [876.0, 360.0], [878.0, 300.0], [870.0, 240.0], [855.0, 203.0]], false);
    // Two grooves round it and lugs across.
    for (n, x) in [("Groove in", 752.0), ("Groove out", 808.0)] {
        turned_x(ai, n, &[[x - 4.0, 388.0], [x - 4.0, 402.0], [x + 4.0, 402.0], [x + 4.0, 388.0]], true);
    }
    block_between(ai, "Lug", [700.0, WY + 388.0, -6.0], [745.0, WY + 402.0, 6.0], true);
    block_between(ai, "Lug out", [815.0, WY + 388.0, 10.0], [860.0, WY + 402.0, 22.0], true);
    ai.ok("circular_pattern", json!({ "features": ["Lug", "Lug out"], "axis": { "face": [780.0, WY - 400.0, 0.0] }, "count": 40, "name": "Tread" }));
    mat(ai, "Nylon", "matte rubber");
    ai.save("Tyre 7.50-16.mendy");
}

// ---------------------------------------------------------------- rear axle and drive

fn rear_axle_housing(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Tube", [-720.0, WY, 0.0], "x", 110.0, 1440.0, false);
    cyl(ai, "Banjo", [0.0, WY, -70.0], "z", 330.0, 140.0, false);
    cyl(ai, "Carrier", [0.0, 0.0, -300.0], "z", 170.0, 240.0, false);
    cyl(ai, "Carrier nose", [0.0, 0.0, -340.0], "z", 110.0, 40.0, false);
    cyl(ai, "Cover", [0.0, WY, 70.0], "z", 280.0, 16.0, false);
    for (n, s) in [("Backing plate R", 1.0), ("Backing plate L", -1.0)] {
        cyl(ai, n, [s * 718.0 - 4.0, WY, 0.0], "x", 330.0, 8.0, false);
        cyl(ai, &format!("Spindle {}", if s > 0.0 { "R" } else { "L" }), [(s * 720.0).min(s * 820.0), WY, 0.0], "x", 70.0, 100.0, false);
    }
    for (n, s) in [("Spring seat R", 1.0), ("Spring seat L", -1.0)] {
        block_between(ai, n, [s * RAIL - 45.0, WY + 40.0, -60.0], [s * RAIL + 45.0, -20.0, 60.0], false);
    }
    // Hollow: the shafts and the gears inside.
    cyl(ai, "Shaft bore", [-881.0, WY, 0.0], "x", 46.0, 1762.0, true);
    cyl(ai, "Gear room", [-60.0, WY, -60.0], "x", 300.0, 120.0, true);
    cyl(ai, "Pinion bore", [0.0, 0.0, -341.0], "z", 60.4, 300.0, true);
    cyl(ai, "Drain plug", [0.0, WY - 165.0, 0.0], "y", 20.0, 12.0, false);
    mat(ai, "Cast Iron", "car paint black");
    ai.save("Rear Axle Housing.mendy");
}

/// The axle shafts with the ring gear, the drums and the hubs: they turn as one here.
fn rear_axle_shaft(ai: &mut Ai) {
    ai.part();
    // The ring gear, on the pinion's side of the axle.
    cyl(ai, "Ring gear", [PINION_R, WY, 0.0], "x", 2.0 * RING_R, 34.0, false);
    block_between(ai, "Tooth", [PINION_R - 4.0, WY + RING_R - 12.0, -4.0], [PINION_R + 1.0, WY + RING_R, 4.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Tooth"], "axis": { "face": [PINION_R + 17.0, WY - RING_R, 0.0] }, "count": 41, "name": "Teeth" }));
    for s in [1.0, -1.0] {
        let x0 = if s > 0.0 { 726.0 } else { -836.0 };
        cyl(ai, &format!("Drum {}", if s > 0.0 { "R" } else { "L" }), [x0, WY, 0.0], "x", 320.0, 110.0, false);
        cyl(ai, &format!("Hub flange {}", if s > 0.0 { "R" } else { "L" }), [if s > 0.0 { 836.0 } else { -846.0 }, WY, 0.0], "x", 200.0, 10.0, false);
    }
    cyl(ai, "Drum room R", [725.0, WY, 0.0], "x", 300.0, 100.0, true);
    cyl(ai, "Drum room L", [-826.0, WY, 0.0], "x", 300.0, 101.0, true);
    cyl(ai, "Shaft", [-880.0, WY, 0.0], "x", 44.0, 1760.0, false);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Rear Axle Shaft.mendy");
}

fn pinion(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Shaft", [0.0, 0.0, RA - 360.0], "z", 60.0, 290.0, false);
    cyl(ai, "Head", [0.0, 0.0, RA - 70.0], "z", 2.0 * PINION_R, 40.0, false);
    cyl(ai, "Flange", [0.0, 0.0, RA - 380.0], "z", 120.0, 20.0, false);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Differential Pinion.mendy");
}

/// From the gearbox's output to the pinion's flange, with its joints.
fn propeller_shaft(ai: &mut Ai) {
    ai.part();
    let (a, b) = (900.0, RA - 380.0);
    cyl(ai, "Slip yoke", [0.0, 0.0, a - 30.0], "z", 59.8, 80.0, false);
    cyl(ai, "Tube", [0.0, 0.0, a + 90.0], "z", 76.0, b - a - 180.0, false);
    // A flange as big as the crankshaft's, so the gear mate turns them as one (top gear: 1:1).
    cyl(ai, "Front flange", [0.0, 0.0, a + 50.0], "z", 110.0, 14.0, false);
    for (n, z) in [("Front joint", a + 64.0), ("Rear joint", b - 90.0)] {
        block_between(ai, &format!("{n} yoke"), [-45.0, -12.0, z], [45.0, 12.0, z + 26.0], false);
        cyl(ai, &format!("{n} cross"), [-50.0, 0.0, z + 13.0], "x", 22.0, 100.0, false);
    }
    cyl(ai, "Rear flange", [0.0, 0.0, b - 20.0], "z", 120.0, 20.0, false);
    cyl(ai, "Rear stub", [0.0, 0.0, b - 64.0], "z", 60.0, 44.0, false);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Propeller Shaft.mendy");
}

fn transmission(ai: &mut Ai) {
    ai.part();
    // Bolted to the flywheel housing: a bell, the case, the tail.
    cyl(ai, "Clutch housing", [0.0, 0.0, 337.0], "z", 330.0, 120.0, false);
    block_between(ai, "Case", [-130.0, -150.0, 450.0], [130.0, 140.0, 760.0], false);
    ai.ok("fillet", json!({ "edges": [[-130.0, 0.0, 760.0], [130.0, 0.0, 760.0]], "radius": 30, "name": "Case rear" }));
    cyl(ai, "Extension", [0.0, 0.0, 750.0], "z", 120.0, 150.0, false);
    cyl(ai, "Output bore", [0.0, 0.0, 860.0], "z", 60.2, 60.0, true);
    block_between(ai, "Top cover", [-110.0, 140.0, 480.0], [110.0, 160.0, 740.0], false);
    block_between(ai, "Mount foot", [-60.0, -70.0, 820.0], [60.0, -50.0, 860.0], false);
    // The long gear lever of a jeepney, with its knob.
    cyl(ai, "Lever boot", [0.0, 155.0, 600.0], "y", 80.0, 45.0, false);
    cyl(ai, "Lever", [0.0, 195.0, 600.0], "y", 22.0, 565.0, false);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Transmission.mendy");
}

fn transmission_crossmember(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Beam", [-390.0, -95.0, 815.0], [390.0, -70.0, 865.0], false);
    for (n, s) in [("Post R", 1.0f64), ("Post L", -1.0)] {
        block_between(ai, n, [(s * 352.0).min(s * 372.0), -95.0, 815.0], [(s * 352.0).max(s * 372.0), RAIL_LO, 865.0], false);
    }
    block_between(ai, "Rubber", [-50.0, -70.0, 820.0], [50.0, -60.0, 860.0], false);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Transmission Crossmember.mendy");
}

fn engine_bracket(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Seat", [140.0, -74.0, 40.0], [390.0, -62.0, 140.0], false);
    block_between(ai, "Web", [378.0, -74.0, 40.0], [390.0, RAIL_LO, 140.0], false);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&[[300.0, -62.0], [378.0, -62.0], [378.0, 60.0]])], "name": "Gusset sketch" }));
    ai.ok("extrude", json!({ "sketch": "Gusset sketch", "depth": 10, "start_offset": 85.0, "name": "Gusset" }));
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Engine Bracket.mendy");
}

// ---------------------------------------------------------------- cooling, fuel, exhaust, bumpers

fn radiator(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Core", [-320.0, 40.0, -470.0], [320.0, 520.0, -420.0], false);
    block_between(ai, "Top tank", [-330.0, 520.0, -480.0], [330.0, 575.0, -410.0], false);
    block_between(ai, "Bottom tank", [-330.0, -15.0, -480.0], [330.0, 40.0, -410.0], false);
    // Fins: thin slots across the core, front and back.
    block_between(ai, "Fin slot", [-310.0, 50.0, -471.0], [310.0, 53.0, -466.0], true);
    ai.ok("linear_pattern", json!({ "features": ["Fin slot"], "direction": "y", "spacing": 8, "count": 58, "name": "Fin slots" }));
    cyl(ai, "Filler neck", [0.0, 575.0, -445.0], "y", 40.0, 30.0, false);
    cyl(ai, "Cap", [0.0, 605.0, -445.0], "y", 60.0, 10.0, false);
    cyl(ai, "Upper inlet", [60.0, 545.0, -415.0], "z", 44.0, 15.0, false);
    cyl(ai, "Lower outlet", [150.0, 0.0, -415.0], "z", 44.0, 15.0, false);
    for (n, s) in [("Bracket R", 1.0f64), ("Bracket L", -1.0)] {
        block_between(ai, n, [(s * 315.0).min(s * (RAIL - 70.0)), 200.0, -470.0], [(s * 315.0).max(s * (RAIL - 70.0)), 240.0, -420.0], false);
    }
    mat(ai, "Copper", "polished brass");
    ai.save("Radiator.mendy");
}

/// Pipes along 3D sketches: (name, points, outer and inner diameters).
fn pipes(ai: &mut Ai, list: &[(&str, Vec<[f64; 3]>, f64, f64)], radius: f64) {
    for (name, pts, d, inner) in list {
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Sketch3d": { "pts": pts, "breaks": [], "closed": false, "radius": radius } } }, "name": format!("{name} path") }));
        // The section on a plane square to the first leg, through its start.
        let (a, b) = (pts[0], pts[1]);
        let d3 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let (base, off, at) = if d3[0].abs() > d3[1].abs().max(d3[2].abs()) {
            ("right", a[0], [-a[2], a[1]])
        } else if d3[1].abs() > d3[2].abs() {
            ("top", a[1], [a[0], -a[2]])
        } else {
            ("front", a[2], [a[0], a[1]])
        };
        plane(ai, &format!("{name} start"), base, off);
        let mut ents = vec![circle(at, *d)];
        if *inner > 0.0 {
            ents.push(circle(at, *inner));
        }
        ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} start") }, "entities": ents, "name": format!("{name} section") }));
        ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": format!("{name} section"), "path": format!("{name} path"), "cut": false } }, "name": name }));
    }
}

fn radiator_hoses(ai: &mut Ai) {
    ai.part();
    pipes(ai, &[
        ("Upper hose", vec![[60.0, 545.0, -400.0], [60.0, 545.0, -320.0], [60.0, 345.0, -320.0], [60.0, 345.0, -276.0]], 40.0, 30.0),
        ("Lower hose", vec![[150.0, 0.0, -400.0], [150.0, 0.0, -360.0], [250.0, 0.0, -360.0], [250.0, 0.0, -282.0], [250.0, 230.0, -282.0], [91.0, 230.0, -282.0]], 40.0, 30.0),
    ], 30.0);
    mat(ai, "Nylon", "matte rubber");
    ai.save("Radiator Hoses.mendy");
}

fn exhaust(ai: &mut Ai) {
    ai.part();
    // From the manifold's outlet down, out and back; the muffler; the tail out to the side.
    pipes(ai, &[("Down pipe", vec![[140.0, 169.0, 170.0], [140.0, -60.0, 170.0], [290.0, -60.0, 170.0], [290.0, -60.0, 2550.0]], 56.0, 48.0)], 60.0);
    cyl(ai, "Muffler", [290.0, -60.0, 2530.0], "z", 180.0, 540.0, false);
    pipes(ai, &[("Tail pipe", vec![[290.0, -60.0, 3050.0], [290.0, -60.0, 3150.0], [560.0, -60.0, 3150.0]], 56.0, 48.0)], 60.0);
    for (n, z) in [("Hanger front", 1500.0), ("Hanger rear", 2800.0)] {
        block_between(ai, n, [285.0, -40.0, z - 10.0], [295.0, RAIL_LO, z + 10.0], false);
    }
    mat(ai, "Plain Carbon Steel", "brushed steel");
    ai.save("Exhaust System.mendy");
}

fn fuel_tank(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Tank", [-345.0, -140.0, 1150.0], [-70.0, 120.0, 1750.0], false);
    ai.ok("fillet", json!({ "edges": [[-345.0, -140.0, 1450.0], [-70.0, -140.0, 1450.0]], "radius": 25, "name": "Lower edges" }));
    cyl(ai, "Filler neck", [-500.0, 60.0, 1300.0], "x", 60.0, 160.0, false);
    cyl(ai, "Filler cap", [-520.0, 60.0, 1300.0], "x", 80.0, 20.0, false);
    for (n, z) in [("Strap front", 1250.0), ("Strap rear", 1650.0)] {
        block_between(ai, n, [-350.0, -146.0, z - 20.0], [-64.0, -140.0, z + 20.0], false);
        block_between(ai, &format!("{n} hanger"), [-350.0, -146.0, z - 20.0], [-344.0, RAIL_LO, z + 20.0], false);
    }
    mat(ai, "Plain Carbon Steel", "galvanized steel");
    ai.save("Fuel Tank.mendy");
}

fn battery(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Tray", [RAIL, 140.0, 1000.0], [RAIL + 320.0, 150.0, 1300.0], false);
    block_between(ai, "Battery", [RAIL + 20.0, 150.0, 1020.0], [RAIL + 300.0, 380.0, 1200.0], false);
    for (n, z) in [("Terminal +", 1050.0), ("Terminal -", 1170.0)] {
        cyl(ai, n, [RAIL + 60.0, 380.0, z], "y", 18.0, 20.0, false);
    }
    mat(ai, "ABS", "black high gloss plastic");
    ai.save("Battery.mendy");
}

fn front_bumper(ai: &mut Ai) {
    ai.part();
    // The wide chrome bar of a jeepney, with its two guard posts.
    block_between(ai, "Bar", [-950.0, 20.0, -1010.0], [950.0, 190.0, -960.0], false);
    ai.ok("fillet", json!({ "edges": [[0.0, 190.0, -1010.0], [0.0, 20.0, -1010.0]], "radius": 20, "name": "Bar edges" }));
    for (n, x) in [("Post R", 260.0), ("Post L", -260.0)] {
        cyl(ai, n, [x, 190.0, -985.0], "y", 50.0, 330.0, false);
        cyl(ai, &format!("{n} cap"), [x, 520.0, -985.0], "y", 64.0, 16.0, false);
    }
    for (n, x) in [("Mount R", RAIL - 40.0), ("Mount L", -RAIL + 40.0)] {
        block_between(ai, n, [x - 30.0, RAIL_LO, -960.0], [x + 30.0, RAIL_HI, FRAME_FRONT], false);
    }
    mat(ai, "Plain Carbon Steel", "chrome");
    ai.save("Front Bumper.mendy");
}

fn rear_step(ai: &mut Ai) {
    ai.part();
    // The rear entrance's step and bumper.
    block_between(ai, "Step", [-800.0, 60.0, FRAME_REAR], [800.0, 80.0, FRAME_REAR + 300.0], false);
    block_between(ai, "Bumper", [-820.0, 20.0, FRAME_REAR + 300.0], [820.0, 140.0, FRAME_REAR + 340.0], false);
    block_between(ai, "Tread", [-780.0, 80.0, FRAME_REAR + 20.0], [780.0, 84.0, FRAME_REAR + 30.0], false);
    ai.ok("linear_pattern", json!({ "features": ["Tread"], "direction": "z", "spacing": 30, "count": 9, "name": "Treads" }));
    for (n, x) in [("Arm R", RAIL - 40.0), ("Arm L", -RAIL + 40.0)] {
        block_between(ai, n, [x - 25.0, 80.0, FRAME_REAR - 200.0], [x + 25.0, RAIL_LO, FRAME_REAR + 300.0], false);
    }
    mat(ai, "Plain Carbon Steel", "chrome");
    ai.save("Rear Step Bumper.mendy");
}

#[test]
#[ignore]
fn jeepney_chassis() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_JEEPNEY").expect("MENDY_JEEPNEY=<folder>"));
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Frame Rail", Box::new(frame_rail)),
        ("Crossmember", Box::new(crossmember)),
        ("Front Spring Hanger", Box::new(|ai: &mut Ai| spring_hanger(ai, "Front Spring Hanger", RAIL_LO - eye_height(FRONT_TOP, 3000.0, 650.0)))),
        ("Rear Spring Hanger", Box::new(|ai: &mut Ai| spring_hanger(ai, "Rear Spring Hanger", RAIL_LO - eye_height(REAR_TOP, 6000.0, 700.0)))),
        ("Front Leaf Spring", Box::new(|ai: &mut Ai| leaf_spring(ai, "Front Leaf Spring", 1300.0, 6, FRONT_TOP, 3000.0))),
        ("Rear Leaf Spring", Box::new(|ai: &mut Ai| leaf_spring(ai, "Rear Leaf Spring", 1400.0, 6, REAR_TOP, 6000.0))),
        ("Front U-Bolt", Box::new(|ai: &mut Ai| u_bolt(ai, "Front U-Bolt", 130.0))),
        ("Rear U-Bolt", Box::new(|ai: &mut Ai| u_bolt(ai, "Rear U-Bolt", 190.0))),
        ("Shock Absorber", Box::new(shock)),
        ("Front Axle", Box::new(front_axle)),
        ("Steering Knuckle Right", Box::new(|ai: &mut Ai| knuckle(ai, 1.0))),
        ("Steering Knuckle Left", Box::new(|ai: &mut Ai| knuckle(ai, -1.0))),
        ("Front Hub", Box::new(front_hub)),
        ("Tie Rod", Box::new(tie_rod)),
        ("Steering Box", Box::new(steering_box)),
        ("Pitman Arm", Box::new(pitman_arm_part)),
        ("Drag Link", Box::new(drag_link)),
        ("Steering Column", Box::new(steering_column)),
        ("Steering Wheel", Box::new(steering_wheel)),
        ("Wheel Rim", Box::new(rim)),
        ("Tyre 7.50-16", Box::new(tire)),
        ("Rear Axle Housing", Box::new(rear_axle_housing)),
        ("Rear Axle Shaft", Box::new(rear_axle_shaft)),
        ("Differential Pinion", Box::new(pinion)),
        ("Propeller Shaft", Box::new(propeller_shaft)),
        ("Transmission", Box::new(transmission)),
        ("Transmission Crossmember", Box::new(transmission_crossmember)),
        ("Engine Bracket", Box::new(engine_bracket)),
        ("Radiator", Box::new(radiator)),
        ("Radiator Hoses", Box::new(radiator_hoses)),
        ("Exhaust System", Box::new(exhaust)),
        ("Fuel Tank", Box::new(fuel_tank)),
        ("Battery", Box::new(battery)),
        ("Front Bumper", Box::new(front_bumper)),
        ("Rear Step Bumper", Box::new(rear_step)),
    ];
    for (name, make) in &parts {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|x| x == *name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        let s = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {:.0} mm³, bodies {}, errors {:?}, {:.1} s", s["volume_mm3"].as_f64().unwrap_or(0.0), ai.0.out.bodies.len(), ai.0.out.errors, t.elapsed().as_secs_f64());
    }
    if only.is_some() && std::env::var("MENDY_ASSEMBLE").is_err() {
        return;
    }
    assemble(&mut ai);
}

// ---------------------------------------------------------------- assembly

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn put(ai: &mut Ai, file: &str, at: [f64; 3], deg: [f64; 3], fixed: bool) {
    let f = ai.file(file);
    ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": deg, "fixed": fixed }));
}

/// The same part on the left: turned half round about Y. A part drawn
/// round its own z = 0 goes to z; one drawn in place about z goes back there.
fn put_left(ai: &mut Ai, file: &str, z: f64, fixed: bool) {
    put(ai, file, [0.0, 0.0, z], [0.0, 180.0, 0.0], fixed);
}

fn put_left_in_place(ai: &mut Ai, file: &str, z: f64, fixed: bool) {
    put(ai, file, [0.0, 0.0, 2.0 * z], [0.0, 180.0, 0.0], fixed);
}

#[track_caller]
fn round(ai: &mut Ai, c: &str, r: f64, near: [f64; 3]) -> Value {
    let found = ai.ok("list_faces", json!({ "component": c, "radius": r, "near": near }));
    if let Some(i) = found["faces"][0]["index"].as_u64() {
        return i.into();
    }
    let all = ai.ok("list_faces", json!({ "component": c, "kind": "cylinder", "near": near }));
    let radii: Vec<String> = all["faces"].as_array().into_iter().flatten().take(12).map(|f| format!("{} at {}", f["radius"], f["center"])).collect();
    panic!("{c}: no round face of radius {r} near {near:?}; nearest: {}", radii.join(", "))
}

#[track_caller]
fn sphere(ai: &mut Ai, c: &str, near: [f64; 3]) -> Value {
    let found = ai.ok("list_faces", json!({ "component": c, "kind": "sphere", "near": near }));
    let f = &found["faces"][0];
    assert!(dist(v3(&f["center"]), near) < 30.0, "{c}: no ball near {near:?}: {found}");
    f["index"].clone()
}

fn face(i: Value) -> Value {
    json!({ "face": i })
}

fn std_plane(c: &str, p: &str) -> Value {
    json!({ "component": c, "plane": p })
}

fn mate(ai: &mut Ai, kind: &str, a: Value, b: Value) {
    ai.ok("add_mate", json!({ "kind": kind, "a": a, "b": b }));
}

fn assemble(ai: &mut Ai) {
    let t = std::time::Instant::now();
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let z0 = [0.0; 3];
    // The frame.
    put(ai, "Frame Rail.mendy", z0, z0, true);
    put_left_in_place(ai, "Frame Rail.mendy", (FRAME_FRONT + FRAME_REAR) / 2.0, true);
    for z in [-600.0, 1000.0, 1950.0, 2800.0, RA + 300.0, FRAME_REAR - 20.0] {
        put(ai, "Crossmember.mendy", [0.0, 0.0, z], z0, true);
    }
    put(ai, "Transmission Crossmember.mendy", z0, z0, true);
    put(ai, "Engine Bracket.mendy", z0, z0, true);
    put_left_in_place(ai, "Engine Bracket.mendy", 90.0, true);
    // Springs, their hangers, U-bolts and shocks.
    let springs = [("Front", FA, FRONT_TOP), ("Rear", RA, REAR_TOP)];
    for (which, z, top) in springs {
        let half = if which == "Front" { 650.0 } else { 700.0 };
        for s in [1.0, -1.0] {
            put(ai, &format!("{which} Leaf Spring.mendy"), [s * RAIL, 0.0, z], z0, true);
            for e in [-half, half] {
                put(ai, &format!("{which} Spring Hanger.mendy"), [s * RAIL, 0.0, z + e], z0, true);
            }
            put(ai, &format!("{which} U-Bolt.mendy"), [s * RAIL, top, z], z0, true);
            put(ai, "Shock Absorber.mendy", [s * (RAIL - 70.0), RAIL_LO - 300.0, z + 130.0], z0, true);
        }
    }
    // Engine (a flexible subassembly), gearbox, cooling, fuel, exhaust, bumpers.
    put(ai, "Jeepney Diesel Engine.mendyasm", z0, z0, true);
    for f in ["Transmission", "Radiator", "Radiator Hoses", "Exhaust System", "Fuel Tank", "Battery", "Front Bumper", "Rear Step Bumper", "Steering Box"] {
        put(ai, &format!("{f}.mendy"), z0, z0, true);
    }
    put(ai, "Front Axle.mendy", [0.0, 0.0, FA], z0, true);
    put(ai, "Rear Axle Housing.mendy", [0.0, 0.0, RA], z0, true);
    let col_deg = [COLUMN_TILT, 0.0, 0.0];
    put(ai, "Steering Column.mendy", COLUMN_BASE, col_deg, true);
    eprintln!("fixed in: {:.1} s", t.elapsed().as_secs_f64());

    // What moves: steering, front hubs and wheels, the drive line.
    put(ai, "Steering Wheel.mendy", COLUMN_BASE, col_deg, false);
    put(ai, "Pitman Arm.mendy", z0, z0, false);
    let d = [ARM_BALL[0] - PITMAN_BALL[0], ARM_BALL[1] - PITMAN_BALL[1], ARM_BALL[2] - PITMAN_BALL[2]];
    let l = drag_link_len();
    let rx = -(d[1] / l).asin().to_degrees();
    let ry = (d[0] / l / (-(rx.to_radians())).cos()).asin().to_degrees();
    put(ai, "Drag Link.mendy", PITMAN_BALL, [rx, ry, 0.0], false);
    put(ai, "Steering Knuckle Right.mendy", [0.0, 0.0, FA], z0, false);
    put(ai, "Steering Knuckle Left.mendy", [0.0, 0.0, FA], z0, false);
    put(ai, "Tie Rod.mendy", z0, z0, false);
    put(ai, "Front Hub.mendy", [0.0, 0.0, FA], z0, false);
    put_left(ai, "Front Hub.mendy", FA, false);
    put(ai, "Rear Axle Shaft.mendy", [0.0, 0.0, RA], z0, false);
    put(ai, "Differential Pinion.mendy", z0, z0, false);
    put(ai, "Propeller Shaft.mendy", z0, z0, false);
    for z in [FA, RA] {
        put(ai, "Wheel Rim.mendy", [0.0, 0.0, z], z0, false);
        put(ai, "Tyre 7.50-16.mendy", [0.0, 0.0, z], z0, false);
        put_left(ai, "Wheel Rim.mendy", z, false);
        put_left(ai, "Tyre 7.50-16.mendy", z, false);
    }
    if std::env::var("MENDY_FLEX_EARLY").is_ok() {
        ai.ok("move_component", json!({ "component": "Jeepney Diesel Engine<1>", "flexible": true }));
    }
    eprintln!("all in: {:.1} s", t.elapsed().as_secs_f64());

    // Wheels and tyres on their rims, rims on their hubs: locks first.
    for (n, hub) in [(1, "Front Hub<1>"), (2, "Front Hub<2>"), (3, "Rear Axle Shaft<1>"), (4, "Rear Axle Shaft<1>")] {
        mate(ai, "lock", std_plane(&format!("Tyre 7.50-16<{n}>"), "front"), std_plane(&format!("Wheel Rim<{n}>"), "front"));
        mate(ai, "lock", std_plane(&format!("Wheel Rim<{n}>"), "front"), std_plane(hub, "front"));
    }
    mate(ai, "lock", std_plane("Differential Pinion<1>", "front"), std_plane("Propeller Shaft<1>", "front"));
    // Steering: the wheel's shaft in the column; the sector turned by it.
    let shaft = round(ai, "Steering Wheel<1>", 12.0, [COLUMN_BASE[0], COLUMN_BASE[1] + 200.0, COLUMN_BASE[2] + 340.0]);
    let bore = round(ai, "Steering Column<1>", 12.2, [COLUMN_BASE[0], COLUMN_BASE[1] + 200.0, COLUMN_BASE[2] + 340.0]);
    mate(ai, "concentric", face(shaft.clone()), face(bore));
    mate(ai, "coincident", std_plane("Steering Wheel<1>", "top"), std_plane("Steering Column<1>", "top"));
    let sector = round(ai, "Pitman Arm<1>", 15.0, [BOX[0] - 60.0, BOX[1], BOX[2]]);
    let sbore = round(ai, "Steering Box<1>", 15.1, [BOX[0] - 60.0, BOX[1], BOX[2]]);
    mate(ai, "concentric", face(sector), face(sbore));
    mate(ai, "coincident", std_plane("Pitman Arm<1>", "right"), std_plane("Steering Box<1>", "right"));
    let sgear = round(ai, "Pitman Arm<1>", 72.0, [BOX[0] - 5.0, BOX[1] + 72.0, BOX[2]]);
    if std::env::var("MENDY_NO_STEER_GEAR").is_err() {
        mate(ai, "gear", face(shaft), face(sgear));
    }
    // Knuckles on their kingpins, at the axle's height.
    for (k, s) in [("Steering Knuckle Right<1>", 1.0), ("Steering Knuckle Left<1>", -1.0)] {
        let pin = round(ai, k, 16.0, [s * KX, -80.0, FA]);
        let boss = round(ai, "Front Axle<1>", 16.1, [s * KX, -80.0, FA]);
        mate(ai, "concentric", face(pin), face(boss));
        mate(ai, "coincident", std_plane(k, "top"), std_plane("Front Axle<1>", "top"));
    }
    // The tie rod joins the knuckles' arms; the drag link the pitman arm and the left knuckle.
    for (k, s) in [("Steering Knuckle Right<1>", 1.0), ("Steering Knuckle Left<1>", -1.0)] {
        let pin = round(ai, k, 10.0, [s * TIE_X, -140.0, TIE_Z]);
        let eye = round(ai, "Tie Rod<1>", 10.1, [s * TIE_X, -100.0, TIE_Z]);
        mate(ai, "concentric", face(eye), face(pin));
    }
    mate(ai, "coincident", std_plane("Tie Rod<1>", "top"), std_plane("Front Axle<1>", "top"));
    let (pb, pa) = (sphere(ai, "Pitman Arm<1>", PITMAN_BALL), sphere(ai, "Drag Link<1>", PITMAN_BALL));
    mate(ai, "concentric", face(pa), face(pb));
    let (kb, ka) = (sphere(ai, "Steering Knuckle Left<1>", ARM_BALL), sphere(ai, "Drag Link<1>", ARM_BALL));
    mate(ai, "concentric", face(ka), face(kb));
    // Front hubs on the spindles, square to them.
    for (h, k, s) in [("Front Hub<1>", "Steering Knuckle Right<1>", 1.0), ("Front Hub<2>", "Steering Knuckle Left<1>", -1.0)] {
        let (hb, sp) = (round(ai, h, 25.1, [s * 800.0, WY, FA]), round(ai, k, 25.0, [s * 800.0, WY, FA]));
        mate(ai, "concentric", face(hb), face(sp));
        mate(ai, "coincident", std_plane(h, "right"), std_plane(k, "right"));
    }
    // The drive line: crank to propeller shaft 1:1 (top gear), the pinion
    // in its carrier, the ring gear on the axle.
    let (ps, ob) = (round(ai, "Propeller Shaft<1>", 29.9, [0.0, 0.0, 900.0]), round(ai, "Transmission<1>", 30.1, [0.0, 0.0, 890.0]));
    mate(ai, "concentric", face(ps), face(ob));
    mate(ai, "coincident", std_plane("Propeller Shaft<1>", "front"), json!({ "plane": "front" }));
    let (axle, hb) = (round(ai, "Rear Axle Shaft<1>", 22.0, [400.0, WY, RA]), round(ai, "Rear Axle Housing<1>", 23.0, [400.0, WY, RA]));
    mate(ai, "concentric", face(axle), face(hb));
    mate(ai, "coincident", std_plane("Rear Axle Shaft<1>", "right"), json!({ "plane": "right" }));
    let (pinion, ring) = (round(ai, "Differential Pinion<1>", PINION_R, [0.0, 0.0, RA - 50.0]), round(ai, "Rear Axle Shaft<1>", RING_R, [PINION_R + 17.0, WY + RING_R, RA]));
    mate(ai, "gear", face(pinion), face(ring));
    let s = ai.ok("get_state", json!({}));
    eprintln!("mates: {}, {:.1} s", s["mates"].as_array().map_or(0, |m| m.len()), t.elapsed().as_secs_f64());
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Jeepney Chassis.mendyasm");
    // Two studies, in two files: driving (the engine running in top gear,
    // all wheels rolling) and steering. All of it at once is more than the
    // solver holds together in one step with the engine's 130 mates moving.
    ai.save("Jeepney Chassis Steering.mendyasm");
    if std::env::var("MENDY_NO_MOTION").is_err() {
        if std::env::var("MENDY_MOTORS").is_ok() {
            motion(ai, "Jeepney Chassis.mendyasm");
        } else {
            let f = ai.file("Jeepney Chassis.mendyasm");
            ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
            unsafe { std::env::set_var("MENDY_MOTORS", "drive,roll") };
            motion(ai, "Jeepney Chassis.mendyasm");
            let f = ai.file("Jeepney Chassis Steering.mendyasm");
            ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
            unsafe { std::env::set_var("MENDY_MOTORS", "steer,rigid") };
            motion(ai, "Jeepney Chassis Steering.mendyasm");
            unsafe { std::env::remove_var("MENDY_MOTORS") };
        }
    }
    eprintln!("done: {:.1} s", t.elapsed().as_secs_f64());
}

/// Driving at idle in top gear, or the wheel turned to and fro.
fn motion(ai: &mut Ai, file: &str) {
    // Only now the engine moves inside: its crank turns the propeller shaft
    // 1:1 (top gear). Flexible all along, every mate above would have
    // solved the engine's too.
    let t = std::time::Instant::now();
    let rpm: f64 = std::env::var("MENDY_RPM").ok().and_then(|v| v.parse().ok()).unwrap_or(60.0);
    let want = |m: &str| std::env::var("MENDY_MOTORS").map_or(m != "hubs", |v| v.split(',').any(|x| x == m));
    if !want("drive") {
    } else if std::env::var("MENDY_RIGID_ENGINE").is_ok() || want("rigid") {
        let p = round(ai, "Propeller Shaft<1>", 55.0, [0.0, 55.0, 957.0]);
        ai.ok("add_motor", json!({ "kind": "rotary", "on": face(p), "profile": "constant", "value": 60 }));
    } else {
        ai.ok("move_component", json!({ "component": "Jeepney Diesel Engine<1>", "flexible": true }));
        let crank = ai.ok("list_faces", json!({ "radius": 55.0, "near": [0.0, 55.0, 259.0] }));
        eprintln!("crank flange: {}", crank["faces"][0]);
        let flange = round(ai, "Propeller Shaft<1>", 55.0, [0.0, 55.0, 957.0]);
        ai.ok("add_mate", json!({ "kind": "gear", "a": { "face": crank["faces"][0]["index"] }, "b": face(flange), "flip": true }));
        eprintln!("engine flexible: {:.1} s", t.elapsed().as_secs_f64());
        if std::env::var("MENDY_CRANK_MOTOR").is_err() {
            let p = round(ai, "Propeller Shaft<1>", 55.0, [0.0, 55.0, 957.0]);
            ai.ok("add_motor", json!({ "kind": "rotary", "on": face(p), "profile": "constant", "value": rpm }));
        } else {
            let crank = ai.ok("list_faces", json!({ "radius": 35.0, "near": [0.0, 35.0, 0.0] }));
            eprintln!("crank journal: {}", crank["faces"][0]);
            ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": crank["faces"][0]["index"] }, "profile": "constant", "value": 60 }));
        }
    }
    // The front wheels roll with the rear ones (not driven: a motor each, on its knuckle).
    let ratio = RING_R / PINION_R;
    // The front wheels roll as the rear ones do: tied to the rear axle 1:1
    // (the road does that; a motor each would be two more to solve).
    if want("roll") {
        for (h, s) in [("Front Hub<1>", 1.0), ("Front Hub<2>", -1.0)] {
            let drum = round(ai, h, 160.0, [s * 790.0, WY + 160.0, FA]);
            let rear = round(ai, "Rear Axle Shaft<1>", 160.0, [s * 780.0, WY + 160.0, RA]);
            // Both turn the same way round, like wheels on one road.
            ai.ok("add_mate", json!({ "kind": "gear", "a": face(rear), "b": face(drum), "flip": true }));
        }
    }
    for (h, k, s) in [("Front Hub<1>", "Steering Knuckle Right<1>", 1.0), ("Front Hub<2>", "Steering Knuckle Left<1>", -1.0)].into_iter().filter(|_| want("hubs")) {
        let hb = round(ai, h, 25.1, [s * 800.0, WY, FA]);
        ai.ok("add_motor", json!({ "kind": "rotary", "on": face(hb), "profile": "constant", "value": rpm / ratio, "relative_to": k, "reverse": s < 0.0 }));
    }
    let shaft = round(ai, "Steering Wheel<1>", 12.0, [COLUMN_BASE[0], COLUMN_BASE[1] + 200.0, COLUMN_BASE[2] + 340.0]);
    if want("pitman") {
        let sector = round(ai, "Pitman Arm<1>", 15.0, [BOX[0] - 60.0, BOX[1], BOX[2]]);
        ai.ok("add_motor", json!({ "kind": "rotary", "on": face(sector), "profile": "oscillating", "value": 20, "hz": 0.25 }));
    }
    if want("steer") {
        ai.ok("add_motor", json!({ "kind": "rotary", "on": face(shaft), "profile": "oscillating", "value": 90, "hz": 0.25 }));
    }
    let secs: f64 = std::env::var("MENDY_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(8.0);
    let fps: f64 = std::env::var("MENDY_FPS").ok().and_then(|v| v.parse().ok()).unwrap_or(20.0);
    let m = ai.ok("run_motion", json!({ "duration": secs, "fps": fps, "times": [0, 1, 2, 3, 4] }));
    assert!(m["stopped"].is_null(), "{}", m["stopped"]);
    for t in m["at"].as_array().into_iter().flatten() {
        let find = |n: &str| t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == n)).cloned().unwrap_or(Value::Null);
        let turn = |n: &str, i: usize| { let c = find(n); (2.0 * c["rotation"][i].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees() };
        eprintln!("t {}: front R {:.1}° L {:.1}°, rear wheel {:.1}°, prop {:.1}°, knuckle R {:.1}°, knuckle L {:.1}°, pitman {:.1}°", t["time"], turn("Front Hub<1>", 0), turn("Front Hub<2>", 0), turn("Rear Axle Shaft<1>", 0), turn("Propeller Shaft<1>", 2), turn("Steering Knuckle Right<1>", 1), turn("Steering Knuckle Left<1>", 1), turn("Pitman Arm<1>", 0));
    }
    ai.save(file);
}

/// Where the time of one mate goes, in the chassis with the engine flexible.
#[test]
#[ignore]
fn chassis_mate_time() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_JEEPNEY").expect("MENDY_JEEPNEY=<folder>"));
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let t = std::time::Instant::now();
    let f = ai.file("Jeepney Chassis.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    eprintln!("TIME open {:.1} s", t.elapsed().as_secs_f64());
    let t = std::time::Instant::now();
    ai.ok("move_component", json!({ "component": "Jeepney Diesel Engine<1>", "flexible": true }));
    eprintln!("TIME flexible {:.1} s", t.elapsed().as_secs_f64());
    let t = std::time::Instant::now();
    let a = round(&mut ai, "Battery<1>", 9.0, [RAIL + 60.0, 390.0, 1050.0]);
    eprintln!("TIME list_faces {:.1} s", t.elapsed().as_secs_f64());
    let _ = a;
    let t = std::time::Instant::now();
    mate(&mut ai, "lock", std_plane("Battery<1>", "front"), std_plane("Fuel Tank<1>", "front"));
    eprintln!("TIME whole add_mate {:.1} s", t.elapsed().as_secs_f64());
}
