//! A showcase made with the AI's own commands: the diesel engine of a
//! Philippine jeepney. Jeepneys mostly run on second-hand Japanese truck
//! diesels; the most common is the Isuzu 4BC2 (and its 4BA1 and 4BC1
//! cousins). This one is our own design, sized like a 4BC2: four cylinders
//! in line, 102 mm bore, 100 mm stroke (3,268 cc), direct injection, an
//! overhead-valve train with a camshaft in the block driven by gears, an
//! in-line injection pump on the left, both manifolds on the right, firing
//! order 1-3-4-2.
//!
//! Built in place: Y is up along the cylinders, the crank turns about Z,
//! cylinder 1 is at the front (−Z), where the timing gears and the fan are.
//!
//! `MENDY_JEEPNEY=<folder> cargo test -p mendy-cad --lib jeepney_engine -- --ignored`

use serde_json::{Value, json};

use super::showcase::{Ai, block_between, circle, closed, cyl, hull, on_face};
use crate::state::Cad;

pub(super) const BORE: f64 = 102.0;
pub(super) const R: f64 = 50.0;
pub(super) const ROD: f64 = 168.0;
/// Pin to crown.
pub(super) const CH: f64 = 60.0;
pub(super) const PIN_TDC: f64 = R + ROD;
pub(super) const CROWN: f64 = PIN_TDC + CH;
pub(super) const DECK: f64 = CROWN + 0.5;
pub(super) const HEAD_Y: f64 = DECK + 1.5;
pub(super) const HEAD_TOP: f64 = HEAD_Y + 90.0;
/// Cylinders from the front, and which way their throw points (+1 up at the start).
pub(super) const ZC: [f64; 4] = [-180.0, -60.0, 60.0, 180.0];
pub(super) const THROW: [f64; 4] = [1.0, -1.0, -1.0, 1.0];
/// Main bearings.
pub(super) const MAINS: [f64; 5] = [-240.0, -120.0, 0.0, 120.0, 240.0];
pub(super) const FRONT: f64 = -262.0;
pub(super) const REAR: f64 = 262.0;
/// Valves at z = zc ∓ VZ (intake, exhaust), x = 0.
pub(super) const VZ: f64 = 22.0;
/// The camshaft, the base circle of its cams and their lift.
pub(super) const CAM: [f64; 2] = [-68.0, 150.0];
pub(super) const CAM_BASE: f64 = 17.0;
pub(super) const LIFT: f64 = 8.0;
/// Tappets and pushrods stand over the cams.
pub(super) const TAPPET_LOW: f64 = CAM[1] + CAM_BASE;
/// The valves' tips (closed), the rocker shaft, the rockers' ends.
pub(super) const TIP: f64 = 412.0;
pub(super) const SHAFT: [f64; 2] = [-34.0, 432.0];
pub(super) const PUSH_END: f64 = 414.0;
/// Injectors at x = INJ, z = zc.
pub(super) const INJ: f64 = 32.0;
/// The ports leave the head on the right at this height.
pub(super) const PORT_Y: f64 = 330.0;
/// Gears in front of the block: crank, idler, cam, injection pump (centres and pitch radii).
pub(super) const GEAR_Z: f64 = -282.0;
pub(super) const GEAR_W: f64 = 18.0;
/// Pulleys and belt.
pub(super) const PULLEY_Z: f64 = -326.0;
pub(super) const WATER_PUMP: [f64; 2] = [0.0, 270.0];
pub(super) const ALTERNATOR: [f64; 2] = [165.0, 150.0];
/// Groove radii: the belt runs on them.
pub(super) const GROOVE: [f64; 3] = [70.0, 52.5, 30.0];
/// The injection pump's elements along z.
pub(super) const PUMP_Z: [f64; 4] = [-225.0, -185.0, -145.0, -105.0];

/// Where the idler and the pump gear must be for the gears to mesh.
pub(super) fn gear_centres() -> ([f64; 2], [f64; 2]) {
    let (rc, ri, rk) = (30.0, 45.0, 60.0);
    let d = (CAM[0] * CAM[0] + CAM[1] * CAM[1]).sqrt();
    let a = ((rc + ri) * (rc + ri) - (ri + rk) * (ri + rk) + d * d) / (2.0 * d);
    let h = ((rc + ri) * (rc + ri) - a * a).sqrt();
    let u = [CAM[0] / d, CAM[1] / d];
    // The one to the left and low, between the crank and the cam.
    let idler = [u[0] * a - u[1] * h, u[1] * a + u[0] * h];
    let idler = if idler[0] < 0.0 { idler } else { [u[0] * a + u[1] * h, u[1] * a - u[0] * h] };
    let pump = [idler[0] - (ri + rk), idler[1]];
    (idler, pump)
}

/// Teeth: (centre, pitch radius, count, angle of a tooth in degrees).
pub(super) fn gears() -> [([f64; 2], f64, usize, f64); 4] {
    let (idler, pump) = gear_centres();
    let ang = |a: [f64; 2], b: [f64; 2]| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    // The crank gear has a tooth towards the idler; each gear after it a gap
    // where the one before has a tooth, followed through the mesh.
    let crank = ([0.0, 0.0], 30.0, 20usize, ang([0.0, 0.0], idler));
    let follow = |(c, r, n, a0): ([f64; 2], f64, usize, f64), next: [f64; 2], r2: f64, n2: usize| -> f64 {
        let line = ang(c, next);
        let pitch = 360.0 / n as f64;
        let e = ((line - a0) % pitch + pitch * 1.5) % pitch - pitch * 0.5;
        let arc = e.to_radians() * r;
        line + 180.0 - (arc / r2).to_degrees() + 180.0 / n2 as f64
    };
    let i = (idler, 45.0, 30, follow(crank, idler, 45.0, 30));
    let k = (CAM, 60.0, 40, follow(i, CAM, 60.0, 40));
    let p = (pump, 60.0, 40, follow(i, pump, 60.0, 40));
    [crank, i, k, p]
}

fn plane(ai: &mut Ai, name: &str, base: &str, offset: f64) {
    ai.ok("reference_plane", json!({ "base": base, "offset": offset, "name": name }));
}

/// A closed outline on a plane parallel to Front at z, extruded `depth` towards +Z.
fn slab(ai: &mut Ai, name: &str, z: f64, depth: f64, shape: Value, cut: bool) {
    plane(ai, &format!("{name} plane"), "front", z);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [shape], "name": format!("{name} sketch") }));
    if cut {
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "cut": true, "reverse": true, "start_offset": depth, "name": name }));
    } else {
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "name": name }));
    }
}

/// A closed outline resampled every `step` mm along it, so that a spline
/// through the points cannot sag between them.
fn dense(points: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let n = points.len();
    let len: Vec<f64> = (0..n).map(|i| { let (a, b) = (points[i], points[(i + 1) % n]); ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() }).collect();
    let total: f64 = len.iter().sum();
    let count = (total / step).ceil().max(8.0) as usize;
    let (mut out, mut i, mut walked) = (vec![], 0, 0.0);
    for k in 0..count {
        let at = total * k as f64 / count as f64;
        while walked + len[i] < at && i < n - 1 {
            walked += len[i];
            i += 1;
        }
        let t = if len[i] > 0.0 { (at - walked) / len[i] } else { 0.0 };
        let (a, b) = (points[i], points[(i + 1) % n]);
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out
}

fn spline(points: Vec<[f64; 2]>) -> Value {
    json!({ "type": "spline", "points": points, "closed": true })
}

fn mat(ai: &mut Ai, material: &str, look: &str) {
    ai.ok("set_appearance", json!({ "material": material }));
    ai.look(look, vec![]);
}

// ---------------------------------------------------------------- block

fn cylinder_block(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Cylinder section", [-95.0, 60.0, FRONT], [95.0, DECK, REAR], false);
    block_between(ai, "Crankcase", [-112.0, -75.0, FRONT], [112.0, 60.0, REAR], false);
    block_between(ai, "Cam gallery", [-102.0, 115.0, FRONT], [-80.0, 190.0, REAR], false);
    ai.ok("chamfer", json!({ "edges": [[-102.0, 190.0, 0.0], [-102.0, 115.0, 0.0]], "distance": 6, "name": "Gallery edges" }));
    // Pads: engine mounts on both sides, the injection pump's bracket, the oil filter.
    block_between(ai, "Mount pad", [112.0, -10.0, 60.0], [128.0, 50.0, 120.0], false);
    ai.ok("mirror", json!({ "features": ["Mount pad"], "plane": "right", "name": "Mount pad left" }));
    cyl(ai, "Oil filter boss", [112.0, 10.0, -20.0], "x", 80.0, 13.0, false);
    // The idler gear's stub.
    let (idler, _) = gear_centres();
    cyl(ai, "Idler stub", [idler[0], idler[1], FRONT - 22.0], "z", 30.0, 22.0, false);
    // Cylinders: the liners sit in these, with a step at the top for their flange.
    for (i, z) in ZC.iter().enumerate() {
        cyl(ai, &format!("Liner bore {}", i + 1), [0.0, 40.0, *z], "y", 108.2, DECK - 39.0, true);
        cyl(ai, &format!("Liner step {}", i + 1), [0.0, DECK - 4.0, *z], "y", 114.6, 5.0, true);
    }
    // The crank's room, bay by bay between the bulkheads, and open below.
    for (i, z) in ZC.iter().enumerate() {
        cyl(ai, &format!("Crank bay {}", i + 1), [0.0, 0.0, z - 48.0], "z", 200.0, 96.0, true);
    }
    block_between(ai, "Sump opening", [-100.0, -80.0, FRONT + 34.0], [100.0, 0.0, REAR - 34.0], true);
    block_between(ai, "Cap seats", [-52.0, -80.0, FRONT - 1.0], [52.0, 0.0, REAR + 1.0], true);
    cyl(ai, "Main bores", [0.0, 0.0, FRONT - 1.0], "z", 70.2, REAR - FRONT + 2.0, true);
    cyl(ai, "Cam bore", [CAM[0], CAM[1], FRONT - 1.0], "z", 52.0, REAR - FRONT + 2.0, true);
    // Tappets ride over the cams, up through the deck.
    for z in ZC {
        for v in [-VZ, VZ] {
            cyl(ai, &format!("Tappet bore {}", (z + v) as i64), [CAM[0], CAM[1], z + v], "y", 22.0, DECK - CAM[1] + 1.0, true);
        }
    }
    // Threads for the cap bolts and the head bolts.
    for (i, z) in MAINS.iter().enumerate() {
        for x in [-36.0, 36.0] {
            cyl(ai, &format!("Cap bolt hole {}{}", i + 1, if x < 0.0 { "L" } else { "R" }), [x, -1.0, *z], "y", 10.2, 41.0, true);
        }
    }
    for (i, z) in MAINS.iter().enumerate() {
        for x in [-80.0, 80.0] {
            cyl(ai, &format!("Head bolt hole {}{}", i + 1, if x < 0.0 { "L" } else { "R" }), [x, DECK - 50.0, *z], "y", 10.2, 51.0, true);
        }
    }
    // Water passages up into the head, and core plugs on the right.
    for (i, z) in ZC.iter().enumerate() {
        for (j, (x, dz)) in [(-70.0, -45.0), (70.0, -45.0), (-70.0, 45.0), (70.0, 45.0)].into_iter().enumerate() {
            cyl(ai, &format!("Water hole {}{}", i + 1, j + 1), [x, DECK - 30.0, z + dz], "y", 12.0, 31.0, true);
        }
        cyl(ai, &format!("Core plug {}", i + 1), [93.0, 180.0, *z], "x", 40.0, 3.0, true);
    }
    // Pan rail bolt holes.
    for (side, x) in [("left", -106.0), ("right", 106.0)] {
        let rail: Vec<Value> = (0..9).map(|k| json!([x, -75.0, -240.0 + 60.0 * k as f64])).collect();
        ai.ok("hole", json!({ "positions": rail, "diameter": 6.8, "depth": 18.0, "name": format!("Pan bolt holes {side}") }));
    }
    // A dipstick tube on the left.
    cyl(ai, "Dipstick tube", [-115.0, 20.0, 150.0], "y", 10.0, 320.0, false);
    cyl(ai, "Dipstick bore", [-115.0, 19.0, 150.0], "y", 6.0, 322.0, true);
    // The name on the right side.
    let side = ai.top([1.0, 0.0, 0.0]);
    let (at, turn) = on_face(&side, [95.0, 90.0, -80.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": [95.0, 100.0, 100.0] }, "entities": [{ "type": "text", "text": "MENDY 3.3 DIESEL", "at": at, "height": 12.0, "angle_deg": turn }], "name": "Name" }));
    ai.ok("extrude", json!({ "sketch": "Name", "depth": 1.2, "name": "Name emboss" }));
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Cylinder Block.mendy");
}

fn cylinder_liner(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Liner", [0.0, 70.0, 0.0], "y", 108.0, DECK - 4.0 - 70.0, false);
    cyl(ai, "Flange", [0.0, DECK - 4.0, 0.0], "y", 114.0, 4.0, false);
    cyl(ai, "Bore", [0.0, 69.0, 0.0], "y", BORE, DECK - 67.0, true);
    mat(ai, "Cast Iron", "brushed steel");
    ai.save("Cylinder Liner.mendy");
}

fn main_cap(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Cap", [-52.0, -55.0, -12.0], [52.0, 0.0, 12.0], false);
    cyl(ai, "Bearing bore", [0.0, 0.0, -13.0], "z", 70.2, 26.0, true);
    for (i, x) in [-36.0, 36.0].into_iter().enumerate() {
        cyl(ai, &format!("Bolt hole {}", i + 1), [x, -56.0, 0.0], "y", 13.0, 57.0, true);
    }
    ai.ok("chamfer", json!({ "edges": [[-52.0, -55.0, 0.0], [52.0, -55.0, 0.0]], "distance": 4.0, "name": "Lower edges" }));
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Main Bearing Cap.mendy");
}

// ---------------------------------------------------------------- head

fn cylinder_head(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Head", [-95.0, HEAD_Y, -255.0], [95.0, HEAD_TOP, 255.0], false);
    // Water outlet at the front, on top: the thermostat sits in it.
    cyl(ai, "Water outlet", [60.0, 345.0, -275.0], "z", 44.0, 20.0, false);
    cyl(ai, "Water outlet bore", [60.0, 345.0, -276.0], "z", 30.0, 40.0, true);
    for (i, z) in ZC.iter().enumerate() {
        let n = i + 1;
        // Ports: down to the valves, out to the right.
        cyl(ai, &format!("Intake port {n}"), [0.0, HEAD_Y + 2.0, z - VZ], "y", 32.0, PORT_Y - HEAD_Y - 2.0, true);
        cyl(ai, &format!("Intake runner {n}"), [0.0, PORT_Y, z - VZ], "x", 32.0, 96.0, true);
        cyl(ai, &format!("Exhaust port {n}"), [0.0, HEAD_Y + 2.0, z + VZ], "y", 28.0, PORT_Y - HEAD_Y - 2.0, true);
        cyl(ai, &format!("Exhaust runner {n}"), [0.0, PORT_Y, z + VZ], "x", 28.0, 96.0, true);
        // Valve seats and guides; spring seats on top.
        cyl(ai, &format!("Intake seat {n}"), [0.0, HEAD_Y - 0.5, z - VZ], "y", 44.0, 2.0, true);
        cyl(ai, &format!("Exhaust seat {n}"), [0.0, HEAD_Y - 0.5, z + VZ], "y", 38.0, 2.0, true);
        for v in [-VZ, VZ] {
            cyl(ai, &format!("Guide {n}{}", if v < 0.0 { "I" } else { "E" }), [0.0, PORT_Y, z + v], "y", 8.1, HEAD_TOP - PORT_Y + 3.0, true);
            cyl(ai, &format!("Spring seat {n}{}", if v < 0.0 { "I" } else { "E" }), [0.0, HEAD_TOP - 2.0, z + v], "y", 36.0, 5.0, true);
            // Pushrods pass up through the head.
            cyl(ai, &format!("Pushrod hole {n}{}", if v < 0.0 { "I" } else { "E" }), [CAM[0], HEAD_Y - 1.0, z + v], "y", 14.0, HEAD_TOP - HEAD_Y + 5.0, true);
        }
        // The injector, straight down into the bowl of the piston.
        cyl(ai, &format!("Injector bore {n}"), [INJ, HEAD_Y - 1.0, *z], "y", 9.5, HEAD_TOP - HEAD_Y + 5.0, true);
        cyl(ai, &format!("Injector seat {n}"), [INJ, HEAD_TOP - 6.0, *z], "y", 23.0, 10.0, true);
    }
    for (i, z) in MAINS.iter().enumerate() {
        for x in [-80.0, 80.0] {
            cyl(ai, &format!("Bolt hole {}{}", i + 1, if x < 0.0 { "L" } else { "R" }), [x, HEAD_Y - 1.0, *z], "y", 13.0, HEAD_TOP - HEAD_Y + 5.0, true);
        }
    }
    // Studs for the rocker pedestals.
    for (i, z) in MAINS.iter().enumerate() {
        cyl(ai, &format!("Pedestal hole {}", i + 1), [SHAFT[0], HEAD_TOP - 20.0, *z], "y", 6.8, 22.0, true);
    }
    // Manifold faces on the right.
    let m: Vec<Value> = ZC.iter().flat_map(|z| [json!([95.0, PORT_Y + 26.0, z - VZ]), json!([95.0, PORT_Y - 26.0, z + VZ])]).collect();
    ai.ok("hole", json!({ "positions": m, "diameter": 8.5, "depth": 16.0, "name": "Manifold stud holes" }));
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Cylinder Head.mendy");
}

fn head_gasket(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Gasket", [-95.0, DECK, -255.0], [95.0, HEAD_Y, 255.0], false);
    for (i, z) in ZC.iter().enumerate() {
        cyl(ai, &format!("Fire ring {}", i + 1), [0.0, DECK - 1.0, *z], "y", BORE + 2.0, 4.0, true);
        for v in [-VZ, VZ] {
            cyl(ai, &format!("Pushrod hole {}{}", i + 1, if v < 0.0 { "I" } else { "E" }), [CAM[0], DECK - 1.0, z + v], "y", 22.0, 4.0, true);
        }
        for (j, (x, dz)) in [(-70.0, -45.0), (70.0, -45.0), (-70.0, 45.0), (70.0, 45.0)].into_iter().enumerate() {
            cyl(ai, &format!("Water hole {}{}", i + 1, j + 1), [x, DECK - 1.0, z + dz], "y", 12.0, 4.0, true);
        }
    }
    for (i, z) in MAINS.iter().enumerate() {
        for x in [-80.0, 80.0] {
            cyl(ai, &format!("Bolt hole {}{}", i + 1, if x < 0.0 { "L" } else { "R" }), [x, DECK - 1.0, *z], "y", 13.0, 4.0, true);
        }
    }
    mat(ai, "Copper", "brushed steel");
    ai.save("Head Gasket.mendy");
}

fn rocker_cover(ai: &mut Ai) {
    ai.part();
    let base = HEAD_TOP;
    block_between(ai, "Cover", [-92.0, base, -252.0], [20.5, base + 86.0, 252.0], false);
    ai.ok("fillet", json!({ "edges": [[-92.0, base + 86.0, 0.0], [20.5, base + 86.0, 0.0]], "radius": 18, "name": "Top edges" }));
    ai.ok("shell", json!({ "thickness": 3, "faces": [[-36.0, base, 0.0]], "name": "Hollow" }));
    block_between(ai, "Flange", [-96.0, base, -256.0], [20.5, base + 6.0, 256.0], false);
    block_between(ai, "Flange opening", [-89.0, base - 1.0, -249.0], [17.5, base + 7.0, 249.0], true);
    // Oil filler and breather on top.
    cyl(ai, "Filler neck", [-36.0, base + 85.0, -150.0], "y", 46.0, 14.0, false);
    cyl(ai, "Filler cap", [-36.0, base + 99.0, -150.0], "y", 56.0, 10.0, false);
    cyl(ai, "Breather", [-36.0, base + 85.0, 150.0], "y", 18.0, 22.0, false);
    // Ribs across the top, and the word on it.
    block_between(ai, "Rib", [-60.0, base + 85.0, -102.0], [-12.0, base + 89.0, -98.0], false);
    ai.ok("linear_pattern", json!({ "features": ["Rib"], "direction": "z", "spacing": 25, "count": 4, "name": "Ribs" }));
    let top = ai.top([0.0, 1.0, 0.0]);
    let (at, turn) = on_face(&top, [-50.0, base + 86.0, -10.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": [-36.0, base + 86.0, 60.0] }, "entities": [{ "type": "text", "text": "DIESEL", "at": at, "height": 18.0, "angle_deg": turn - 90.0 }], "name": "Word" }));
    ai.ok("extrude", json!({ "sketch": "Word", "depth": 1.5, "name": "Word emboss" }));
    mat(ai, "Plain Carbon Steel", "car paint red");
    ai.save("Rocker Cover.mendy");
}

// ---------------------------------------------------------------- moving parts

/// Ring grooves above the pin: (bottom, height).
pub(super) const GROOVES: [(f64, f64); 3] = [(48.0, 2.5), (38.0, 2.5), (27.0, 4.0)];

fn piston(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Piston", [0.0, CROWN - 105.0, 0.0], "y", BORE - 0.2, 105.0, false);
    ai.ok("shell", json!({ "thickness": 6, "faces": [[0.0, CROWN - 105.0, 0.0]], "name": "Hollow" }));
    cyl(ai, "Pin bosses", [0.0, PIN_TDC, -40.0], "z", 52.0, 80.0, false);
    cyl(ai, "Pin bore", [0.0, PIN_TDC, -55.0], "z", 34.0, 110.0, true);
    block_between(ai, "Rod room", [-26.0, PIN_TDC - 40.0, -17.5], [26.0, PIN_TDC + 22.0, 17.5], true);
    // The combustion bowl, off centre towards the injector; reliefs for the valves.
    cyl(ai, "Bowl", [8.0, CROWN - 18.0, 0.0], "y", 62.0, 19.0, true);
    cyl(ai, "Bowl lip", [8.0, CROWN - 4.0, 0.0], "y", 68.0, 5.0, true);
    for v in [-VZ, VZ] {
        cyl(ai, &format!("Valve relief {}", if v < 0.0 { "I" } else { "E" }), [0.0, CROWN - 1.2, v], "y", 46.0, 2.0, true);
    }
    for (i, (y, h)) in GROOVES.iter().enumerate() {
        let name = format!("Groove {}", i + 1);
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], BORE + 4.0), circle([0.0, 0.0], BORE - 8.0)], "name": format!("{name} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "cut": true, "reverse": true, "depth": h, "start_offset": PIN_TDC + y, "name": name }));
    }
    mat(ai, "6061 Aluminum", "polished aluminum");
    ai.save("Piston.mendy");
}

fn piston_ring(ai: &mut Ai, name: &str, h: f64) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], BORE - 0.1), circle([0.0, 0.0], BORE - 7.6)], "name": "Ring sketch" }));
    ai.ok("extrude", json!({ "sketch": "Ring sketch", "depth": h, "name": "Ring" }));
    block_between(ai, "Gap", [46.0, -1.0, -0.25], [52.0, h + 1.0, 0.25], true);
    mat(ai, "Alloy Steel", "chrome");
    ai.save(&format!("{name}.mendy"));
}

fn piston_pin(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Pin", [0.0, PIN_TDC, -44.0], "z", 34.0, 88.0, false);
    cyl(ai, "Hollow", [0.0, PIN_TDC, -45.0], "z", 20.0, 90.0, true);
    ai.ok("chamfer", json!({ "edges": [[17.0, PIN_TDC, 44.0], [17.0, PIN_TDC, -44.0]], "distance": 1.0, "name": "Ends" }));
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Piston Pin.mendy");
}

fn big_end(ai: &mut Ai, flange_lo: f64) {
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([0.0, R], 92.0)], "name": "Big end sketch" }));
    ai.ok("extrude", json!({ "sketch": "Big end sketch", "end": "mid_plane", "depth": 32, "name": "Big end" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-56.0, flange_lo], "width": 112, "height": 22 }], "name": "Flange sketch" }));
    ai.ok("extrude", json!({ "sketch": "Flange sketch", "end": "mid_plane", "depth": 32, "name": "Flange" }));
    cyl(ai, "Crank bore", [0.0, R, -20.0], "z", 60.1, 40.0, true);
    for (i, x) in [40.0, -40.0].into_iter().enumerate() {
        cyl(ai, &format!("Bolt hole {}", i + 1), [x, R - 30.0, 0.0], "y", 10.5, 60.0, true);
    }
}

fn connecting_rod(ai: &mut Ai) {
    ai.part();
    big_end(ai, R);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&[[-16.0, R + 38.0], [16.0, R + 38.0], [11.0, PIN_TDC - 22.0], [-11.0, PIN_TDC - 22.0]])], "name": "Shank sketch" }));
    ai.ok("extrude", json!({ "sketch": "Shank sketch", "end": "mid_plane", "depth": 26, "name": "Shank" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([0.0, PIN_TDC], 52.0)], "name": "Small end sketch" }));
    ai.ok("extrude", json!({ "sketch": "Small end sketch", "end": "mid_plane", "depth": 34, "name": "Small end" }));
    cyl(ai, "Pin bore", [0.0, PIN_TDC, -20.0], "z", 34.1, 40.0, true);
    block_between(ai, "Pocket front", [-7.0, R + 50.0, 7.5], [7.0, PIN_TDC - 32.0, 14.0], true);
    block_between(ai, "Pocket back", [-7.0, R + 50.0, -14.0], [7.0, PIN_TDC - 32.0, -7.5], true);
    block_between(ai, "Cap half", [-60.0, R - 50.0, -20.0], [60.0, R, 20.0], true);
    cyl(ai, "Oil hole", [0.0, PIN_TDC + 14.0, 0.0], "y", 4.0, 16.0, true);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Connecting Rod.mendy");
}

fn rod_cap(ai: &mut Ai) {
    ai.part();
    big_end(ai, R - 22.0);
    block_between(ai, "Rod half", [-60.0, R, -20.0], [60.0, R + 60.0, 20.0], true);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Rod Cap.mendy");
}

fn crankshaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Front journal", [0.0, 0.0, -252.0], "z", 70.0, 37.0, false);
    for (i, (z, t)) in ZC.iter().zip(THROW).enumerate() {
        let n = i + 1;
        let pin = [0.0, R * t];
        let web = hull(&[([0.0, 0.0], 42.0), (pin, 38.0)]);
        // Counterweights opposite the pin.
        let away = if t > 0.0 { 270.0 } else { 90.0 };
        let weight: Vec<[f64; 2]> = (0..=24).map(|k| {
            let a = (away - 60.0 + 120.0 * k as f64 / 24.0f64).to_radians();
            [88.0 * a.cos(), 88.0 * a.sin()]
        }).chain([[24.0 * t, -8.0 * t], [-24.0 * t, -8.0 * t]]).collect();
        for (side, z0) in [("front", z - 35.0), ("rear", z + 17.0)] {
            slab(ai, &format!("Web {n} {side}"), z0, 18.0, closed(&web), false);
            slab(ai, &format!("Counterweight {n} {side}"), z0, 18.0, closed(&weight), false);
        }
        cyl(ai, &format!("Crank pin {n}"), [pin[0], pin[1], z - 17.0], "z", 60.0, 34.0, false);
        cyl(ai, &format!("Oil way {n}"), [pin[0], pin[1] - 35.0, *z], "y", 6.0, 70.0, true);
        if i < 3 {
            cyl(ai, &format!("Journal {}", n + 1), [0.0, 0.0, z + 35.0], "z", 70.0, 50.0, false);
        }
    }
    cyl(ai, "Rear journal", [0.0, 0.0, 215.0], "z", 70.0, 37.0, false);
    cyl(ai, "Rear flange", [0.0, 0.0, 252.0], "z", 110.0, 14.0, false);
    cyl(ai, "Flywheel bolt hole", [40.0, 0.0, 251.0], "z", 10.0, 16.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Flywheel bolt hole"], "axis": "z", "count": 6, "name": "Flywheel bolt holes" }));
    cyl(ai, "Nose", [0.0, 0.0, -300.0], "z", 50.0, 48.0, false);
    cyl(ai, "Pulley seat", [0.0, 0.0, -340.0], "z", 40.0, 40.0, false);
    block_between(ai, "Keyway", [-3.0, 21.0, -296.0], [3.0, 26.0, -262.0], true);
    ai.ok("chamfer", json!({ "edges": [[20.0, 0.0, -340.0]], "distance": 1.5, "name": "Nose end" }));
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Crankshaft.mendy");
}

/// Where the nose of a cam points at the start (degrees from +x): straight
/// up at the top of its lift. `peak` is the crank angle of the most lift;
/// the crank and the cam turn clockwise, seen from the front (−Z… +Z).
fn nose(peak: f64) -> f64 {
    90.0 - SPIN * peak / 2.0
}

/// Which way the crank turns about +Z (−1: clockwise seen from +Z).
pub(super) const SPIN: f64 = -1.0;

/// Crank angles at which the cylinders begin their intake strokes (1-3-4-2).
pub(super) const CYCLE: [f64; 4] = [0.0, 540.0, 180.0, 360.0];

fn cam_lobe(deg: f64) -> Vec<[f64; 2]> {
    let (s, c) = deg.to_radians().sin_cos();
    let nose_r = 7.0;
    let at = CAM_BASE + LIFT - nose_r;
    dense(&hull(&[(CAM, CAM_BASE), ([CAM[0] + at * c, CAM[1] + at * s], nose_r)]), 1.5)
}

fn camshaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Shaft", [CAM[0], CAM[1], -252.0], "z", 30.0, 504.0, false);
    for (i, z) in MAINS.iter().enumerate() {
        cyl(ai, &format!("Journal {}", i + 1), [CAM[0], CAM[1], z - 10.0], "z", 50.0, 20.0, false);
    }
    for (i, z) in ZC.iter().enumerate() {
        for (kind, v, peak) in [("Intake", -VZ, CYCLE[i] + 110.0), ("Exhaust", VZ, CYCLE[i] + 610.0)] {
            slab(ai, &format!("{kind} cam {}", i + 1), z + v - 7.0, 14.0, spline(cam_lobe(nose(peak))), false);
        }
    }
    cyl(ai, "Gear seat", [CAM[0], CAM[1], -290.0], "z", 34.0, 38.0, false);
    // A thrust plate's groove, and the fuel feed pump's eccentric.
    cyl(ai, "Thrust collar", [CAM[0], CAM[1], -258.0], "z", 40.0, 4.0, false);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Camshaft.mendy");
}

/// A spur gear in the gear plane: its pitch radius, teeth, first tooth, bore.
/// Its root circle, 0.875 of the pitch radius, is what gear mates take.
fn gear(ai: &mut Ai, name: &str, (c, r, n, a0): ([f64; 2], f64, usize, f64), bore: f64, look: &str) {
    ai.part();
    let root = r * 0.875;
    cyl(ai, "Body", [c[0], c[1], GEAR_Z], "z", root * 2.0, GEAR_W, false);
    let (s, co) = a0.to_radians().sin_cos();
    let tooth: Vec<[f64; 2]> = [[root - 1.0, -2.4], [r + 3.0, -1.3], [r + 3.0, 1.3], [root - 1.0, 2.4]].iter().map(|p| [c[0] + p[0] * co - p[1] * s, c[1] + p[0] * s + p[1] * co]).collect();
    slab(ai, "Tooth", GEAR_Z, GEAR_W, closed(&tooth), false);
    // On the root circle, between two teeth.
    let gap = (a0 + 180.0 / n as f64).to_radians();
    let on_root = [c[0] + root * gap.cos(), c[1] + root * gap.sin(), GEAR_Z + GEAR_W / 2.0];
    ai.ok("circular_pattern", json!({ "features": ["Tooth"], "axis": { "face": on_root }, "count": n, "name": "Teeth" }));
    cyl(ai, "Hub", [c[0], c[1], GEAR_Z - 6.0], "z", bore + 16.0, 6.0, false);
    cyl(ai, "Bore", [c[0], c[1], GEAR_Z - 7.0], "z", bore, GEAR_W + 8.0, true);
    if r > 40.0 {
        cyl(ai, "Lightening hole", [c[0] + r * 0.5, c[1], GEAR_Z - 1.0], "z", r * 0.3, GEAR_W + 2.0, true);
        ai.ok("circular_pattern", json!({ "features": ["Lightening hole"], "axis": { "face": on_root }, "count": 5, "name": "Lightening holes" }));
    }
    mat(ai, "Alloy Steel", look);
    ai.save(&format!("{name}.mendy"));
}

fn tappet(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Tappet", [CAM[0], TAPPET_LOW, 0.0], "y", 21.8, 40.0, false);
    cyl(ai, "Cup", [CAM[0], TAPPET_LOW + 34.0, 0.0], "y", 11.0, 7.0, true);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Tappet.mendy");
}

fn pushrod(ai: &mut Ai) {
    ai.part();
    let (lo, hi) = (TAPPET_LOW + 39.0, PUSH_END - 5.0);
    let x = CAM[0];
    // A rod with a ball at each end (radius 5), turned about its axis: the
    // upper ball is what the rocker rides on.
    let entities = json!([
        { "type": "arc", "center": [x, lo], "start": [x, lo - 5.0], "end": [x + 4.0, lo + 3.0] },
        { "type": "line", "from": [x + 4.0, lo + 3.0], "to": [x + 4.0, hi - 3.0] },
        { "type": "arc", "center": [x, hi], "start": [x + 4.0, hi - 3.0], "end": [x, hi + 5.0] },
        { "type": "line", "from": [x, hi + 5.0], "to": [x, lo - 5.0] },
        { "type": "line", "from": [x, lo - 10.0], "to": [x, hi + 10.0], "construction": true },
    ]);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": entities, "name": "Profile" }));
    ai.ok("revolve", json!({ "sketch": "Profile", "name": "Pushrod" }));
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Pushrod.mendy");
}

/// The rocker's outline: one smooth convex curve round the boss on the
/// shaft and the two ends, the valve's end lowest.
fn rocker_outline() -> Vec<[f64; 2]> {
    dense(&hull(&[(SHAFT, 15.0), ([0.0, TIP + 6.0], 6.0), ([CAM[0], PUSH_END + 7.0], 7.0)]), 1.5)
}

fn rocker_arm(ai: &mut Ai) {
    ai.part();
    slab(ai, "Arm", -7.0, 14.0, spline(rocker_outline()), false);
    cyl(ai, "Shaft bore", [SHAFT[0], SHAFT[1], -8.0], "z", 20.2, 16.0, true);
    cyl(ai, "Oil hole", [SHAFT[0], SHAFT[1] + 8.0, 0.0], "y", 3.0, 10.0, true);
    // The adjusting screw and its lock nut over the pushrod.
    cyl(ai, "Adjuster", [CAM[0], PUSH_END + 10.0, 0.0], "y", 9.0, 24.0, false);
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [CAM[0], 0.0], "diameter": 16.0, "sides": 6 }], "name": "Nut sketch" }));
    ai.ok("extrude", json!({ "sketch": "Nut sketch", "depth": 6.0, "start_offset": PUSH_END + 20.0, "name": "Lock nut" }));
    mat(ai, "Alloy Steel", "brushed steel");
    ai.save("Rocker Arm.mendy");
}

fn rocker_shaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Shaft", [SHAFT[0], SHAFT[1], -250.0], "z", 20.0, 500.0, false);
    cyl(ai, "Oil gallery", [SHAFT[0], SHAFT[1], -251.0], "z", 8.0, 502.0, true);
    ai.ok("chamfer", json!({ "edges": [[SHAFT[0] + 10.0, SHAFT[1], -250.0], [SHAFT[0] + 10.0, SHAFT[1], 250.0]], "distance": 1.0, "name": "Ends" }));
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Rocker Shaft.mendy");
}

fn rocker_pedestal(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Foot", [SHAFT[0] - 16.0, HEAD_TOP, -11.0], [SHAFT[0] + 16.0, HEAD_TOP + 10.0, 11.0], false);
    block_between(ai, "Column", [SHAFT[0] - 12.0, HEAD_TOP + 10.0, -9.0], [SHAFT[0] + 12.0, SHAFT[1], 9.0], false);
    cyl(ai, "Head", [SHAFT[0], SHAFT[1], -9.0], "z", 28.0, 18.0, false);
    cyl(ai, "Shaft bore", [SHAFT[0], SHAFT[1], -10.0], "z", 20.1, 20.0, true);
    cyl(ai, "Stud hole", [SHAFT[0], HEAD_TOP - 1.0, 0.0], "y", 8.5, SHAFT[1] - HEAD_TOP - 12.0, true);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Rocker Pedestal.mendy");
}

fn valve(ai: &mut Ai, name: &str, head_d: f64) {
    ai.part();
    let y0 = HEAD_Y + 1.0;
    let r = head_d / 2.0;
    let profile = closed(&[[0.0, y0], [r, y0], [r, y0 + 2.0], [r - 9.0, y0 + 7.0], [4.0, y0 + 14.0], [4.0, TIP - 9.0], [3.3, TIP - 8.0], [3.3, TIP - 4.0], [4.0, TIP - 3.0], [4.0, TIP], [0.0, TIP]]);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [profile, { "type": "line", "from": [0.0, y0 - 5.0], "to": [0.0, TIP + 5.0], "construction": true }], "name": "Profile" }));
    ai.ok("revolve", json!({ "sketch": "Profile", "name": "Valve" }));
    mat(ai, "Alloy Steel", "polished steel");
    ai.save(&format!("{name}.mendy"));
}

fn valve_spring(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 30.0)], "name": "Coil" }));
    ai.ok("add_feature", json!({ "kind": { "Helix": { "sketch": "Coil", "pitch": 6.0, "revolutions": 5.4, "start_deg": 0.0, "reverse": false, "clockwise": false } }, "name": "Helix" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([15.0, 0.0], 3.6)], "name": "Wire" }));
    ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": "Wire", "path": "Helix", "cut": false } }, "name": "Spring" }));
    mat(ai, "Alloy Steel", "galvanized steel");
    ai.save("Valve Spring.mendy");
}

fn retainer(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Retainer", [0.0, 0.0, 0.0], "y", 32.0, 4.0, false);
    cyl(ai, "Collar", [0.0, -6.0, 0.0], "y", 20.0, 6.0, false);
    cyl(ai, "Bore", [0.0, -7.0, 0.0], "y", 8.1, 12.0, true);
    mat(ai, "Alloy Steel", "polished steel");
    ai.save("Valve Spring Retainer.mendy");
}

// ---------------------------------------------------------------- fuel

fn injector(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Nozzle", [INJ, HEAD_Y + 2.0, 0.0], "y", 9.0, HEAD_TOP - HEAD_Y - 6.0, false);
    cyl(ai, "Body", [INJ, HEAD_TOP - 6.0, 0.0], "y", 22.0, 60.0, false);
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [INJ, 0.0], "diameter": 26.0, "sides": 6 }], "name": "Nut sketch" }));
    ai.ok("extrude", json!({ "sketch": "Nut sketch", "depth": 12.0, "start_offset": HEAD_TOP + 10.0, "name": "Nozzle nut" }));
    cyl(ai, "Inlet", [INJ, HEAD_TOP + 54.0, 0.0], "y", 12.0, 12.0, false);
    cyl(ai, "Leak-off", [INJ, HEAD_TOP + 40.0, 0.0], "x", 7.0, 18.0, false);
    mat(ai, "Plain Carbon Steel", "brushed steel");
    ai.save("Injector.mendy");
}

fn injection_pump(ai: &mut Ai) {
    ai.part();
    let (_, q) = gear_centres();
    block_between(ai, "Body", [q[0] - 34.0, q[1] - 34.0, FRONT + 8.0], [q[0] + 34.0, q[1] + 66.0, -70.0], false);
    cyl(ai, "Drive housing", [q[0], q[1], FRONT], "z", 70.0, 8.0, false);
    block_between(ai, "Governor", [q[0] - 40.0, q[1] - 40.0, -70.0], [q[0] + 40.0, q[1] + 50.0, -20.0], false);
    // Bracket to the block.
    block_between(ai, "Bracket", [q[0] + 34.0, q[1] - 25.0, -240.0], [-112.0, q[1] + 25.0, -90.0], false);
    // Delivery valve holders on top, with their outlets.
    for (i, z) in PUMP_Z.iter().enumerate() {
        cyl(ai, &format!("Holder {}", i + 1), [q[0], q[1] + 66.0, *z], "y", 20.0, 26.0, false);
        cyl(ai, &format!("Outlet {}", i + 1), [q[0], q[1] + 92.0, *z], "y", 10.0, 12.0, false);
    }
    // Feed pump and the throttle lever on the side.
    block_between(ai, "Feed pump", [q[0] - 58.0, q[1] - 10.0, -200.0], [q[0] - 34.0, q[1] + 40.0, -150.0], false);
    block_between(ai, "Lever", [q[0] - 46.0, q[1] + 20.0, -60.0], [q[0] - 40.0, q[1] + 90.0, -48.0], false);
    cyl(ai, "Drive shaft", [q[0], q[1], GEAR_Z - 2.0], "z", 24.8, FRONT - GEAR_Z + 2.0, false);
    mat(ai, "6061 Aluminum", "brushed aluminum");
    ai.save("Injection Pump.mendy");
}

/// The injection pump's shaft end, which its gear is on.
fn pump_gear_hub(ai: &mut Ai) {
    let g = gears()[3];
    gear(ai, "Injection Pump Gear", g, 25.0, "brushed steel");
}

/// High-pressure lines from the pump's outlets over the cover to the injectors.
fn fuel_lines(ai: &mut Ai) {
    ai.part();
    let (_, q) = gear_centres();
    let start = q[1] + 104.0;
    for (i, (zp, zc)) in PUMP_Z.iter().zip(ZC).enumerate() {
        let high = 470.0 + 12.0 * i as f64;
        let pts = [[q[0], start, *zp], [q[0], high, *zp], [INJ, high, *zp], [INJ, high, zc], [INJ, HEAD_TOP + 66.0, zc]];
        let name = format!("Line {} path", i + 1);
        ai.ok("add_feature", json!({ "kind": { "Extra": { "Sketch3d": { "pts": pts, "breaks": [], "closed": false, "radius": 14.0 } } }, "name": name }));
        plane(ai, &format!("Line {} start", i + 1), "top", start);
        ai.ok("create_sketch", json!({ "plane": { "feature": format!("Line {} start", i + 1) }, "entities": [circle([q[0], -zp], 6.0), circle([q[0], -zp], 2.0)], "name": format!("Line {} section", i + 1) }));
        ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": format!("Line {} section", i + 1), "path": name, "cut": false } }, "name": format!("Line {}", i + 1) }));
    }
    mat(ai, "Plain Carbon Steel", "galvanized steel");
    ai.save("Fuel Injection Lines.mendy");
}

// ---------------------------------------------------------------- manifolds

fn intake_manifold(ai: &mut Ai) {
    ai.part();
    let log = [140.0, 380.0];
    for (i, z) in ZC.iter().enumerate() {
        let z = z - VZ;
        block_between(ai, &format!("Flange {}", i + 1), [95.0, PORT_Y - 36.0, z - 22.0], [105.0, PORT_Y + 36.0, z + 22.0], false);
        cyl(ai, &format!("Runner {}", i + 1), [95.0, PORT_Y, z], "x", 40.0, log[0] - 95.0, false);
        cyl(ai, &format!("Riser {}", i + 1), [log[0], PORT_Y, z], "y", 40.0, log[1] - PORT_Y, false);
    }
    cyl(ai, "Plenum", [log[0], log[1], -235.0], "z", 56.0, 470.0, false);
    cyl(ai, "Air inlet", [log[0], log[1], -235.0], "y", 60.0, 80.0, false);
    for (i, z) in ZC.iter().enumerate() {
        let z = z - VZ;
        cyl(ai, &format!("Port {}", i + 1), [94.0, PORT_Y, z], "x", 32.0, log[0] - 94.0, true);
        cyl(ai, &format!("Riser bore {}", i + 1), [log[0], PORT_Y, z], "y", 32.0, log[1] - PORT_Y, true);
        cyl(ai, &format!("Stud hole {}", i + 1), [94.0, PORT_Y + 26.0, z], "x", 9.0, 12.0, true);
    }
    cyl(ai, "Plenum bore", [log[0], log[1], -225.0], "z", 46.0, 450.0, true);
    cyl(ai, "Inlet bore", [log[0], log[1], -235.0], "y", 50.0, 81.0, true);
    mat(ai, "6061 Aluminum", "brushed aluminum");
    ai.save("Intake Manifold.mendy");
}

fn exhaust_manifold(ai: &mut Ai) {
    ai.part();
    let log = [140.0, 280.0];
    for (i, z) in ZC.iter().enumerate() {
        let z = z + VZ;
        block_between(ai, &format!("Flange {}", i + 1), [95.0, PORT_Y - 36.0, z - 20.0], [105.0, PORT_Y + 36.0, z + 20.0], false);
        cyl(ai, &format!("Runner {}", i + 1), [95.0, PORT_Y, z], "x", 38.0, log[0] - 95.0, false);
        cyl(ai, &format!("Drop {}", i + 1), [log[0], log[1], z], "y", 38.0, PORT_Y - log[1], false);
    }
    cyl(ai, "Collector", [log[0], log[1], -215.0], "z", 56.0, 440.0, false);
    cyl(ai, "Outlet", [log[0], log[1] - 100.0, 170.0], "y", 56.0, 100.0, false);
    cyl(ai, "Outlet flange", [log[0], log[1] - 110.0, 170.0], "y", 90.0, 12.0, false);
    for (i, z) in ZC.iter().enumerate() {
        let z = z + VZ;
        cyl(ai, &format!("Port {}", i + 1), [94.0, PORT_Y, z], "x", 28.0, log[0] - 94.0, true);
        cyl(ai, &format!("Drop bore {}", i + 1), [log[0], log[1], z], "y", 28.0, PORT_Y - log[1], true);
        cyl(ai, &format!("Stud hole {}", i + 1), [94.0, PORT_Y - 26.0, z], "x", 9.0, 12.0, true);
    }
    cyl(ai, "Collector bore", [log[0], log[1], -205.0], "z", 44.0, 420.0, true);
    cyl(ai, "Outlet bore", [log[0], log[1] - 111.0, 170.0], "y", 44.0, 112.0, true);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Exhaust Manifold.mendy");
}

// ---------------------------------------------------------------- front and rear

fn timing_cover(ai: &mut Ai) {
    ai.part();
    let g = gears();
    let circles: Vec<([f64; 2], f64)> = g.iter().map(|(c, r, _, _)| (*c, r + 12.0)).collect();
    slab(ai, "Cover", FRONT - 36.0, 36.0, closed(&hull(&circles)), false);
    ai.ok("shell", json!({ "thickness": 4, "faces": [[0.0, -30.0, FRONT]], "name": "Hollow" }));
    cyl(ai, "Seal boss", [0.0, 0.0, FRONT - 44.0], "z", 76.0, 10.0, false);
    cyl(ai, "Crank hole", [0.0, 0.0, FRONT - 50.0], "z", 52.0, 60.0, true);
    mat(ai, "6061 Aluminum", "brushed aluminum");
    ai.save("Timing Gear Cover.mendy");
}

fn pulley(ai: &mut Ai, name: &str, c: [f64; 2], groove: f64, bore: f64) {
    ai.part();
    cyl(ai, "Rim", [c[0], c[1], PULLEY_Z], "z", (groove + 9.0) * 2.0, 26.0, false);
    // A V groove, turned about the axis: its flat bottom carries the belt.
    // On a plane through the axis, parallel to Right: sketch x is −Z.
    plane(ai, "Axis plane", "right", c[0]);
    let u = |z: f64| -z;
    let g = closed(&[[u(PULLEY_Z + 5.0), c[1] + groove + 10.0], [u(PULLEY_Z + 9.0), c[1] + groove], [u(PULLEY_Z + 17.0), c[1] + groove], [u(PULLEY_Z + 21.0), c[1] + groove + 10.0]]);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Axis plane" }, "entities": [g, { "type": "line", "from": [u(PULLEY_Z - 5.0), c[1]], "to": [u(PULLEY_Z + 30.0), c[1]], "construction": true }], "name": "Groove sketch" }));
    ai.ok("revolve", json!({ "sketch": "Groove sketch", "cut": true, "name": "Groove" }));
    if groove > 40.0 {
        cyl(ai, "Web", [c[0], c[1], PULLEY_Z + 5.0], "z", groove * 1.4, 16.0, true);
        cyl(ai, "Hub", [c[0], c[1], PULLEY_Z], "z", bore + 24.0, 26.0, false);
    }
    cyl(ai, "Bore", [c[0], c[1], PULLEY_Z - 1.0], "z", bore, 28.0, true);
    mat(ai, "Cast Iron", "cast iron");
    ai.save(&format!("{name}.mendy"));
}

fn v_belt(ai: &mut Ai) {
    ai.part();
    let centres = [[0.0, 0.0], WATER_PUMP, ALTERNATOR];
    let outer: Vec<([f64; 2], f64)> = centres.iter().zip(GROOVE).map(|(c, r)| (*c, r + 8.0)).collect();
    let inner: Vec<([f64; 2], f64)> = centres.iter().zip(GROOVE).map(|(c, r)| (*c, r)).collect();
    plane(ai, "Belt plane", "front", PULLEY_Z + 9.0);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Belt plane" }, "entities": [closed(&hull(&outer)), closed(&hull(&inner))], "name": "Belt sketch" }));
    ai.ok("extrude", json!({ "sketch": "Belt sketch", "depth": 8, "name": "Belt" }));
    mat(ai, "Nylon", "matte rubber");
    ai.save("V-Belt.mendy");
}

fn water_pump(ai: &mut Ai) {
    ai.part();
    let c = WATER_PUMP;
    cyl(ai, "Volute", [c[0], c[1], FRONT - 30.0], "z", 110.0, 30.0, false);
    block_between(ai, "Mount", [-50.0, c[1] - 30.0, FRONT - 12.0], [50.0, c[1] + 30.0, FRONT], false);
    cyl(ai, "Inlet", [c[0] + 50.0, c[1] - 40.0, FRONT - 20.0], "x", 38.0, 40.0, false);
    cyl(ai, "Snout", [c[0], c[1], PULLEY_Z + 26.0], "z", 40.0, FRONT - 30.0 - PULLEY_Z - 26.0, false);
    cyl(ai, "Shaft", [c[0], c[1], PULLEY_Z - 2.0], "z", 20.0, 30.0, false);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Water Pump.mendy");
}

fn fan(ai: &mut Ai) {
    ai.part();
    let c = WATER_PUMP;
    let z = PULLEY_Z - 24.0;
    cyl(ai, "Hub", [c[0], c[1], z], "z", 80.0, 12.0, false);
    // Blades, each turned a little about its own length.
    let blade = closed(&[[c[0] + 35.0, c[1] - 18.0], [c[0] + 185.0, c[1] - 34.0], [c[0] + 190.0, c[1] + 30.0], [c[0] + 35.0, c[1] + 18.0]]);
    slab(ai, "Blade", z + 4.0, 4.0, blade, false);
    ai.ok("circular_pattern", json!({ "features": ["Blade"], "axis": { "face": [c[0] + 40.0, c[1], z + 6.0] }, "count": 6, "name": "Blades" }));
    cyl(ai, "Bore", [c[0], c[1], z - 1.0], "z", 20.0, 14.0, true);
    mat(ai, "ABS", "black low gloss plastic");
    ai.save("Cooling Fan.mendy");
}

fn alternator(ai: &mut Ai) {
    ai.part();
    let c = ALTERNATOR;
    cyl(ai, "Body", [c[0], c[1], -300.0], "z", 120.0, 120.0, false);
    block_between(ai, "Vent rib", [c[0] - 2.0, c[1] + 50.0, -298.0], [c[0] + 2.0, c[1] + 62.0, -182.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Vent rib"], "axis": { "face": [c[0] + 60.0, c[1], -240.0] }, "count": 12, "name": "Vent ribs" }));
    block_between(ai, "Bracket", [95.0, c[1] - 20.0, -260.0], [c[0] - 50.0, c[1] + 20.0, -220.0], false);
    cyl(ai, "Terminal", [c[0], c[1] - 70.0, -200.0], "y", 14.0, 10.0, false);
    cyl(ai, "Shaft", [c[0], c[1], PULLEY_Z - 2.0], "z", 17.0, 28.0, false);
    mat(ai, "6061 Aluminum", "brushed aluminum");
    ai.save("Alternator.mendy");
}

fn flywheel(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Disc", [0.0, 0.0, 266.0], "z", 360.0, 40.0, false);
    cyl(ai, "Clutch face", [0.0, 0.0, 300.0], "z", 300.0, 7.0, true);
    block_between(ai, "Tooth", [-1.8, 178.0, 272.0], [1.8, 187.0, 300.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Tooth"], "axis": "z", "count": 96, "name": "Ring gear" }));
    cyl(ai, "Pilot bore", [0.0, 0.0, 265.0], "z", 52.0, 50.0, true);
    cyl(ai, "Bolt hole", [40.0, 0.0, 265.0], "z", 10.5, 50.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Bolt hole"], "axis": "z", "count": 6, "name": "Bolt holes" }));
    cyl(ai, "Clutch hole", [140.0, 0.0, 280.0], "z", 8.5, 30.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Clutch hole"], "axis": "z", "count": 6, "name": "Clutch holes" }));
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Flywheel.mendy");
}

fn flywheel_housing(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Bell", [0.0, 0.0, REAR], "z", 470.0, 75.0, false);
    cyl(ai, "Inside", [0.0, 0.0, REAR + 8.0], "z", 410.0, 70.0, true);
    cyl(ai, "Crank hole", [0.0, 0.0, REAR - 1.0], "z", 130.0, 10.0, true);
    cyl(ai, "Bolt boss", [220.0, 0.0, REAR + 65.0], "z", 26.0, 10.0, false);
    ai.ok("circular_pattern", json!({ "features": ["Bolt boss"], "axis": "z", "count": 10, "name": "Bolt bosses" }));
    let s = starter_axis();
    cyl(ai, "Starter hole", [s[0], s[1], REAR - 1.0], "z", 70.0, 12.0, true);
    mat(ai, "Cast Iron", "cast iron");
    ai.save("Flywheel Housing.mendy");
}

fn starter_axis() -> [f64; 2] {
    let a = 215.0f64.to_radians();
    [205.0 * a.cos(), 205.0 * a.sin()]
}

fn starter(ai: &mut Ai) {
    ai.part();
    let s = starter_axis();
    cyl(ai, "Motor", [s[0], s[1], 60.0], "z", 90.0, 170.0, false);
    cyl(ai, "Nose", [s[0], s[1], 230.0], "z", 64.0, 32.0, false);
    cyl(ai, "Pinion", [s[0], s[1], 262.0], "z", 26.0, 14.0, false);
    // The solenoid rides on top.
    let up = [s[0] * 0.78, s[1] * 0.78];
    cyl(ai, "Solenoid", [up[0], up[1], 120.0], "z", 50.0, 110.0, false);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Starter Motor.mendy");
}

fn oil_pan(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Pan", [-104.0, -150.0, -250.0], [104.0, -75.0, 250.0], false);
    block_between(ai, "Sump", [-90.0, -225.0, 40.0], [90.0, -150.0, 240.0], false);
    ai.ok("shell", json!({ "thickness": 3, "faces": [[0.0, -75.0, 0.0]], "name": "Hollow" }));
    block_between(ai, "Rail", [-114.0, -85.0, -258.0], [114.0, -75.0, 258.0], false);
    block_between(ai, "Rail opening", [-101.0, -86.0, -247.0], [101.0, -74.0, 247.0], true);
    let rail: Vec<Value> = (0..9).flat_map(|k| { let z = -240.0 + 60.0 * k as f64; [json!([-106.0, -75.0, z]), json!([106.0, -75.0, z])] }).collect();
    ai.ok("hole", json!({ "positions": rail, "diameter": 7.0, "name": "Bolt holes" }));
    cyl(ai, "Drain boss", [-20.0, -238.0, 200.0], "y", 30.0, 14.0, false);
    cyl(ai, "Drain", [-20.0, -239.0, 200.0], "y", 14.0, 16.0, true);
    mat(ai, "Plain Carbon Steel", "car paint black");
    ai.save("Oil Pan.mendy");
}

fn oil_filter(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Can", [125.0, 10.0, -20.0], "x", 95.0, 115.0, false);
    ai.ok("fillet", json!({ "edges": [[240.0, 10.0 + 47.5, -20.0]], "radius": 8, "name": "End" }));
    block_between(ai, "Grip", [180.0, 55.5, -24.0], [235.0, 58.5, -16.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Grip"], "axis": { "face": [200.0, 10.0 + 47.5, -20.0] }, "count": 16, "name": "Grips" }));
    mat(ai, "Plain Carbon Steel", "car paint blue");
    ai.save("Oil Filter.mendy");
}

fn engine_mount(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Plate", [128.0, -10.0, 60.0], [136.0, 50.0, 120.0], false);
    block_between(ai, "Arm", [136.0, -10.0, 70.0], [190.0, 0.0, 110.0], false);
    cyl(ai, "Rubber", [190.0, -50.0, 90.0], "y", 60.0, 40.0, false);
    cyl(ai, "Base", [190.0, -62.0, 90.0], "y", 90.0, 12.0, false);
    mat(ai, "Plain Carbon Steel", "car paint black");
    let rubber = ai.faces_where(|f| f["radius"].as_f64().is_some_and(|r| (r - 30.0).abs() < 0.01));
    ai.ok("set_appearance", json!({ "appearance": "matte rubber", "faces": rubber }));
    ai.save("Engine Mount.mendy");
}

#[test]
#[ignore]
fn jeepney_engine() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_JEEPNEY").expect("MENDY_JEEPNEY=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let g = gears();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Cylinder Block", Box::new(cylinder_block)),
        ("Cylinder Liner", Box::new(cylinder_liner)),
        ("Main Bearing Cap", Box::new(main_cap)),
        ("Cylinder Head", Box::new(cylinder_head)),
        ("Head Gasket", Box::new(head_gasket)),
        ("Rocker Cover", Box::new(rocker_cover)),
        ("Piston", Box::new(piston)),
        ("Compression Ring", Box::new(|ai: &mut Ai| piston_ring(ai, "Compression Ring", 2.4))),
        ("Oil Ring", Box::new(|ai: &mut Ai| piston_ring(ai, "Oil Ring", 3.9))),
        ("Piston Pin", Box::new(piston_pin)),
        ("Connecting Rod", Box::new(connecting_rod)),
        ("Rod Cap", Box::new(rod_cap)),
        ("Crankshaft", Box::new(crankshaft)),
        ("Camshaft", Box::new(camshaft)),
        ("Crankshaft Gear", Box::new(move |ai: &mut Ai| gear(ai, "Crankshaft Gear", g[0], 50.0, "polished steel"))),
        ("Idler Gear", Box::new(move |ai: &mut Ai| gear(ai, "Idler Gear", g[1], 30.0, "polished steel"))),
        ("Camshaft Gear", Box::new(move |ai: &mut Ai| gear(ai, "Camshaft Gear", g[2], 34.0, "polished steel"))),
        ("Injection Pump Gear", Box::new(pump_gear_hub)),
        ("Tappet", Box::new(tappet)),
        ("Pushrod", Box::new(pushrod)),
        ("Rocker Arm", Box::new(rocker_arm)),
        ("Rocker Shaft", Box::new(rocker_shaft)),
        ("Rocker Pedestal", Box::new(rocker_pedestal)),
        ("Intake Valve", Box::new(|ai: &mut Ai| valve(ai, "Intake Valve", 43.0))),
        ("Exhaust Valve", Box::new(|ai: &mut Ai| valve(ai, "Exhaust Valve", 37.0))),
        ("Valve Spring", Box::new(valve_spring)),
        ("Valve Spring Retainer", Box::new(retainer)),
        ("Injector", Box::new(injector)),
        ("Injection Pump", Box::new(injection_pump)),
        ("Fuel Injection Lines", Box::new(fuel_lines)),
        ("Intake Manifold", Box::new(intake_manifold)),
        ("Exhaust Manifold", Box::new(exhaust_manifold)),
        ("Timing Gear Cover", Box::new(timing_cover)),
        ("Crankshaft Pulley", Box::new(|ai: &mut Ai| pulley(ai, "Crankshaft Pulley", [0.0, 0.0], GROOVE[0], 40.0))),
        ("Water Pump Pulley", Box::new(|ai: &mut Ai| pulley(ai, "Water Pump Pulley", WATER_PUMP, GROOVE[1], 20.0))),
        ("Alternator Pulley", Box::new(|ai: &mut Ai| pulley(ai, "Alternator Pulley", ALTERNATOR, GROOVE[2], 17.0))),
        ("V-Belt", Box::new(v_belt)),
        ("Water Pump", Box::new(water_pump)),
        ("Cooling Fan", Box::new(fan)),
        ("Alternator", Box::new(alternator)),
        ("Flywheel", Box::new(flywheel)),
        ("Flywheel Housing", Box::new(flywheel_housing)),
        ("Starter Motor", Box::new(starter)),
        ("Oil Pan", Box::new(oil_pan)),
        ("Oil Filter", Box::new(oil_filter)),
        ("Engine Mount", Box::new(engine_mount)),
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
    if std::env::var("MENDY_DRAWINGS_ONLY").is_ok() {
        super::jeepney_asm::drawings(&mut ai);
        return;
    }
    if only.is_some() && std::env::var("MENDY_ASSEMBLE").is_err() {
        return;
    }
    super::jeepney_asm::assemble(&mut ai);
}

