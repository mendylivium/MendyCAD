//! A double-wishbone front suspension with rack-and-pinion steering and
//! disc brakes, made with the AI's own commands: the parts, the assembly, a
//! motion study (steering, body roll and braking, with the coil springs
//! working) and a drawing.
//!
//! How it works: a steel subframe carries, on each side, a lower and an
//! upper wishbone on rubber bushings. Their ball joints hold the knuckle,
//! which carries the spindle, the hub with its disc and the caliper. The
//! knuckle turns about the line through the two ball joints (the kingpin
//! axis) when the rack, sliding in its housing, pushes a tie rod against
//! the steering arm. A coilover stands between the lower wishbone and the
//! top of the subframe's tower: a damper body on a pin, its rod in a ball
//! socket at the top, and a coil spring between the body's perch and the
//! rod's top seat, shorter and longer as the wheel moves up and down.
//!
//! Layout: X across the car (+X is the right side), Y up, Z forward. The
//! wheel's centre is at y 0, 640 mm out. The right side's parts are drawn
//! where they stand; the wishbones, hubs and discs of the left side are
//! the same parts turned half round Y, the knuckles, calipers and tie rods
//! are mirrored parts of their own. The damper's parts are drawn standing
//! on Y and turned into place.
//!
//! `MENDY_SUSPENSION=<folder> cargo test -p mendy-cad --lib suspension -- --ignored --nocapture`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none;
//! MENDY_NO_ASSEMBLY, MENDY_NO_DRAWINGS.)

use serde_json::{Value, json};

use super::rotary::{face, front, mat, note, pdf, plane, props, snap, view};
use super::showcase::{Ai, block_between, closed, cyl, v3};
use crate::state::Cad;

/// Lower wishbone: its pivot axis (x, y), along Z, bushings at z ±LZ; the
/// centre of its ball joint.
const LI: [f64; 2] = [275.0, -125.0];
const LZ: f64 = 170.0;
const LB: [f64; 3] = [575.0, -100.0, 0.0];
/// Upper wishbone, the same.
const UI: [f64; 2] = [338.0, 150.0];
const UZ: f64 = 120.0;
const UB: [f64; 3] = [555.0, 125.0, 0.0];
/// Tie rod: the ball at the rack's end and the one on the steering arm.
const TI: [f64; 3] = [270.0, -62.0, -140.0];
const TO: [f64; 3] = [560.0, -62.0, -140.0];
/// Coilover: the pin of its lower eye, and the centre of its top ball.
const EYE: [f64; 3] = [470.0, -95.0, 0.0];
const TOP: [f64; 3] = [392.0, 400.0, 0.0];
/// Damper: the body's spring perch and the rod's top seat, from the eye
/// along its axis.
const PERCH: f64 = 290.0;
const SEAT: f64 = 462.0;
/// The spindle's shoulder, where the hub starts.
const SHOULDER: f64 = 605.0;
const DISC_D: f64 = 280.0;
/// Rack travel either way, mm.
const RACK: f64 = 28.0;
const SPRING_YELLOW: [f64; 3] = [0.98, 0.76, 0.08];

/// How the damper leans in, and how long it is from eye to top ball.
fn strut() -> (f64, f64) {
    let (dx, dy) = (TOP[0] - EYE[0], TOP[1] - EYE[1]);
    ((-dx).atan2(dy).to_degrees(), dx.hypot(dy))
}

/// A point `u` along the right damper's axis from its eye, `z` off it.
fn on_strut(u: f64, z: f64) -> [f64; 3] {
    let (lean, _) = strut();
    let (s, c) = lean.to_radians().sin_cos();
    [EYE[0] - u * s, EYE[1] + u * c, z]
}

// ---------------------------------------------------------------- geometry

/// Lowest and highest of two numbers.
fn span(a: f64, b: f64) -> (f64, f64) {
    (a.min(b), a.max(b))
}

/// A box between two corners, the X of both times `s` (the side).
fn block(ai: &mut Ai, name: &str, s: f64, lo: [f64; 3], hi: [f64; 3], cut: bool) {
    let (x0, x1) = span(lo[0] * s, hi[0] * s);
    block_between(ai, name, [x0, lo[1], lo[2]], [x1, hi[1], hi[2]], cut);
}

/// A cylinder along X from x0 to x1 (times `s`), its axis at y, z.
fn cyl_x(ai: &mut Ai, name: &str, s: f64, x: [f64; 2], y: f64, z: f64, d: f64, cut: bool) {
    let (x0, x1) = span(x[0] * s, x[1] * s);
    cyl(ai, name, [x0, y, z], "x", d, x1 - x0, cut);
}

/// A cylinder along Y from y0 to y1, its axis at x (times `s`), z.
fn cyl_y(ai: &mut Ai, name: &str, s: f64, x: f64, y: [f64; 2], z: f64, d: f64, cut: bool) {
    cyl(ai, name, [x * s, y[0], z], "y", d, y[1] - y[0], cut);
}

/// A cylinder along Z from z0 to z1, its axis at x (times `s`), y.
fn cyl_z(ai: &mut Ai, name: &str, s: f64, x: f64, y: f64, z: [f64; 2], d: f64, cut: bool) {
    cyl(ai, name, [x * s, y, z[0]], "z", d, z[1] - z[0], cut);
}

/// A ball (or a round socket, with `cut`): half a disc turned about its
/// straight side.
fn ball(ai: &mut Ai, name: &str, s: f64, c: [f64; 3], r: f64, cut: bool) {
    let (x, y) = (c[0] * s, c[1]);
    let on = if c[2].abs() < 1e-9 {
        json!("front")
    } else {
        plane(ai, &format!("{name} plane"), "front", c[2]);
        json!({ "feature": format!("{name} plane") })
    };
    let arc = json!({ "type": "arc", "center": [x, y], "start": [x, y - r], "end": [x, y + r] });
    let side = json!({ "type": "line", "from": [x, y + r], "to": [x, y - r] });
    ai.ok("create_sketch", json!({ "plane": on, "entities": [arc, side], "name": format!("{name} sketch") }));
    ai.ok("revolve", json!({ "sketch": format!("{name} sketch"), "axis_line": 1, "cut": cut, "name": name }));
}

/// An outline on a plane parallel to Top at y, made solid from y up to
/// y + depth. Points are [x, z].
fn plate_y(ai: &mut Ai, name: &str, y: f64, depth: f64, pts: &[[f64; 2]], cut: bool) {
    plane(ai, &format!("{name} plane"), "top", y);
    // The Top plane's sketch: X along X, Y along −Z.
    let p: Vec<[f64; 2]> = pts.iter().map(|q| [q[0], -q[1]]).collect();
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [closed(&p)], "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "cut": cut, "reverse": cut, "name": name }));
}

/// An outline on a plane parallel to Right at x, made solid from x out to
/// x + depth. Points are [z, y].
fn plate_x(ai: &mut Ai, name: &str, x: f64, depth: f64, pts: &[[f64; 2]], cut: bool) {
    plane(ai, &format!("{name} plane"), "right", x);
    // The Right plane's sketch: X along −Z, Y along Y.
    let p: Vec<[f64; 2]> = pts.iter().map(|q| [-q[0], q[1]]).collect();
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [closed(&p)], "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "cut": cut, "reverse": cut, "name": name }));
}

/// An outline on a plane parallel to Front at z, from z to z + depth.
/// Points are [x, y], x times `s`.
fn plate_z(ai: &mut Ai, name: &str, s: f64, z: f64, depth: f64, pts: &[[f64; 2]], cut: bool) {
    plane(ai, &format!("{name} plane"), "front", z);
    let p: Vec<[f64; 2]> = pts.iter().map(|q| [q[0] * s, q[1]]).collect();
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": [closed(&p)], "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "cut": cut, "reverse": cut, "name": name }));
}

/// A wishbone seen from above ([x, z]): two legs `half` wide either side
/// of the lines from the bushings (inner x, ±z) to the ball joint (tip x,
/// 0), starting at `from` x, open between them up to `notch` x.
fn wishbone(inner: [f64; 2], tip: f64, half: f64, from: f64, notch: f64) -> Vec<[f64; 2]> {
    let (dx, dz) = (tip - inner[0], -inner[1]);
    let l = dx.hypot(dz);
    let (d, n) = ([dx / l, dz / l], [-dz / l, dx / l]);
    // Where an edge `off` from the front leg's line reaches x.
    let at = |off: f64, x: f64| {
        let o = [inner[0] + n[0] * off, inner[1] + n[1] * off];
        let s = (x - o[0]) / d[0];
        [x, o[1] + d[1] * s]
    };
    let end = [tip + n[0] * half, n[1] * half];
    let flip = |p: [f64; 2]| [p[0], -p[1]];
    let (out0, in0, cut) = (at(half, from), at(-half, from), at(-half, notch));
    vec![out0, end, [tip + half, 0.0], flip(end), flip(out0), flip(in0), flip(cut), cut, in0]
}

// ---------------------------------------------------------------- parts

fn subframe(ai: &mut Ai) {
    ai.part();
    let one = 1.0;
    // The right half, mirrored at the end. A rail along the car.
    block(ai, "Rail", one, [185.0, -170.0, -280.0], [245.0, -90.0, 280.0], false);
    // The lower wishbone's brackets, a pair at each bushing.
    for (k, z) in [LZ, -LZ].iter().enumerate() {
        for (j, side) in [-1.0, 1.0].iter().enumerate() {
            let z0 = z + side * 25.0 + if *side > 0.0 { 0.0 } else { -10.0 };
            block(ai, &format!("Lower Bracket {}{}", k + 1, j + 1), one, [238.0, -145.0, z0], [295.0, -105.0, z0 + 10.0], false);
        }
        cyl_z(ai, &format!("Lower Pivot {}", k + 1), one, LI[0], LI[1], [z - 40.0, z + 40.0], 14.0, true);
    }
    // The tower: a cast wall from the rail up to the top mount, hollowed
    // from the inside.
    let tower = [[-90.0, -170.0], [90.0, -170.0], [150.0, 100.0], [150.0, 180.0], [70.0, 420.0], [-70.0, 420.0], [-150.0, 180.0], [-150.0, 100.0]];
    plate_x(ai, "Tower", 245.0, 70.0, &tower, false);
    let pocket = [[-78.0, -158.0], [78.0, -158.0], [138.0, 100.0], [138.0, 176.0], [62.0, 408.0], [-62.0, 408.0], [-138.0, 176.0], [-138.0, 100.0]];
    plate_x(ai, "Tower Pocket", 245.0, 63.0, &pocket, true);
    // The upper wishbone's lugs.
    for (k, z) in [UZ, -UZ].iter().enumerate() {
        for (j, side) in [-1.0, 1.0].iter().enumerate() {
            let z0 = z + side * 20.0 + if *side > 0.0 { 0.0 } else { -10.0 };
            block(ai, &format!("Upper Lug {}{}", k + 1, j + 1), one, [300.0, UI[1] - 16.0, z0], [UI[0] + 12.0, UI[1] + 16.0, z0 + 10.0], false);
        }
        cyl_z(ai, &format!("Upper Pivot {}", k + 1), one, UI[0], UI[1], [z - 35.0, z + 35.0], 12.0, true);
    }
    // The top mount over the spring, with the socket for the damper's ball.
    block(ai, "Top Mount", one, [300.0, 390.0, -70.0], [460.0, 420.0, 70.0], false);
    ball(ai, "Top Socket", one, TOP, 15.5, true);
    cyl_y(ai, "Top Opening", one, TOP[0], [380.0, TOP[1]], 0.0, 44.0, true);
    let half = ["Rail", "Lower Bracket 11", "Lower Bracket 12", "Lower Bracket 21", "Lower Bracket 22", "Lower Pivot 1", "Lower Pivot 2", "Tower", "Tower Pocket", "Upper Lug 11", "Upper Lug 12", "Upper Lug 21", "Upper Lug 22", "Upper Pivot 1", "Upper Pivot 2", "Top Mount", "Top Socket", "Top Opening"];
    ai.ok("mirror", json!({ "features": half, "plane": "right" }));
    // Across: a cross member at each end, an X between them.
    block(ai, "Front Cross Member", one, [-185.0, -160.0, 210.0], [185.0, -100.0, 250.0], false);
    block(ai, "Rear Cross Member", one, [-185.0, -160.0, -250.0], [185.0, -100.0, -210.0], false);
    let bar = |a: [f64; 2], b: [f64; 2], w: f64| {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dz);
        let n = [-dz / l * w / 2.0, dx / l * w / 2.0];
        vec![[a[0] + n[0], a[1] + n[1]], [b[0] + n[0], b[1] + n[1]], [b[0] - n[0], b[1] - n[1]], [a[0] - n[0], a[1] - n[1]]]
    };
    plate_y(ai, "Brace 1", -150.0, 30.0, &bar([-190.0, -215.0], [190.0, 215.0], 44.0), false);
    plate_y(ai, "Brace 2", -150.0, 30.0, &bar([-190.0, 215.0], [190.0, -215.0], 44.0), false);
    // Box sections: 6 mm walls.
    for k in [1.0, -1.0] {
        block(ai, &format!("Rail Inside {k}"), k, [191.0, -164.0, -274.0], [239.0, -96.0, 274.0], true);
    }
    block(ai, "Front Cross Inside", one, [-179.0, -154.0, 216.0], [179.0, -106.0, 244.0], true);
    block(ai, "Rear Cross Inside", one, [-179.0, -154.0, -244.0], [179.0, -106.0, -216.0], true);
    mat(ai, "Plain Carbon Steel", "powder coat grey");
    props(ai, "SU-100", "Front subframe, welded steel");
    ai.save("Subframe.mendy");
}

fn lower_arm(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    let outline = wishbone([LI[0], LZ], LB[0], 16.0, LI[0] + 23.0, 430.0);
    plate_y(ai, "Arm", -137.0, 24.0, &outline, false);
    for (k, z) in [LZ, -LZ].iter().enumerate() {
        cyl_z(ai, &format!("Bushing {}", k + 1), s, LI[0], LI[1], [z - 25.0, z + 25.0], 50.0, false);
    }
    cyl_z(ai, "Bushing Bore", s, LI[0], LI[1], [-LZ - 30.0, LZ + 30.0], 14.0, true);
    // The ball joint: its housing, and the ball the knuckle sits on.
    cyl_y(ai, "Joint Housing", s, LB[0], [-140.0, -110.0], 0.0, 44.0, false);
    ball(ai, "Ball", s, LB, 14.0, false);
    // The clevis for the damper's eye.
    for z in [17.0, -27.0] {
        block(ai, &format!("Clevis {z}"), s, [EYE[0] - 18.0, -120.0, z], [EYE[0] + 18.0, -80.0, z + 10.0], false);
    }
    cyl_z(ai, "Clevis Pin Hole", s, EYE[0], EYE[1], [-30.0, 30.0], 12.0, true);
    cyl_y(ai, "Lightening Hole", s, 525.0, [-145.0, -105.0], 0.0, 30.0, true);
    mat(ai, "Plain Carbon Steel", "powder coat black");
    props(ai, "SU-110", "Lower wishbone, with ball joint");
    ai.save("Lower Arm.mendy");
}

fn upper_arm(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    let outline = wishbone([UI[0], UZ], UB[0], 14.0, UI[0] + 17.0, 480.0);
    plate_y(ai, "Arm", 140.0, 20.0, &outline, false);
    for (k, z) in [UZ, -UZ].iter().enumerate() {
        cyl_z(ai, &format!("Bushing {}", k + 1), s, UI[0], UI[1], [z - 20.0, z + 20.0], 36.0, false);
    }
    cyl_z(ai, "Bushing Bore", s, UI[0], UI[1], [-UZ - 25.0, UZ + 25.0], 12.0, true);
    cyl_y(ai, "Joint Housing", s, UB[0], [135.0, 165.0], 0.0, 40.0, false);
    ball(ai, "Ball", s, UB, 13.0, false);
    mat(ai, "Plain Carbon Steel", "powder coat black");
    props(ai, "SU-120", "Upper wishbone, with ball joint");
    ai.save("Upper Arm.mendy");
}

fn knuckle(ai: &mut Ai, s: f64) {
    ai.part();
    let name = if s > 0.0 { "Knuckle Right" } else { "Knuckle Left" };
    // The upright between the two ball joints, seen from the front.
    // It stays behind the spindle's shoulder, where the hub starts.
    let upright = [[548.0, -72.0], [594.0, -72.0], [SHOULDER - 5.0, -40.0], [SHOULDER - 5.0, 40.0], [582.0, 92.0], [538.0, 92.0], [555.0, 40.0], [555.0, -40.0]];
    plate_z(ai, "Upright", s, -18.0, 36.0, &upright, false);
    cyl_y(ai, "Lower Eye", s, LB[0], [-102.0, -66.0], 0.0, 44.0, false);
    cyl_y(ai, "Upper Eye", s, UB[0], [88.0, 127.0], 0.0, 40.0, false);
    cyl_x(ai, "Spindle Boss", s, [560.0, SHOULDER], 0.0, 0.0, 80.0, false);
    cyl_x(ai, "Spindle", s, [SHOULDER, 660.0], 0.0, 0.0, 30.0, false);
    // The steering arm back to the tie rod, with its ball stud.
    block(ai, "Steering Arm", s, [TO[0] - 15.0, -44.0, TO[2] - 18.0], [TO[0] + 15.0, -20.0, -10.0], false);
    cyl_y(ai, "Stud", s, TO[0], [TO[1], -38.0], TO[2], 14.0, false);
    ball(ai, "Stud Ball", s, TO, 10.0, false);
    // Ears for the caliper, behind the spindle.
    for y in [30.0, -50.0] {
        block(ai, &format!("Caliper Ear {y}"), s, [580.0, y, -128.0], [598.0, y + 20.0, -10.0], false);
    }
    // Sockets for the wishbones' balls.
    ball(ai, "Lower Socket", s, LB, 14.3, true);
    ball(ai, "Upper Socket", s, UB, 13.3, true);
    mat(ai, "Ductile Iron", "cast iron");
    props(ai, if s > 0.0 { "SU-130R" } else { "SU-130L" }, if s > 0.0 { "Steering knuckle, right" } else { "Steering knuckle, left" });
    ai.save(&format!("{name}.mendy"));
}

fn wheel_hub(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    cyl_x(ai, "Hub", s, [SHOULDER, 640.0], 0.0, 0.0, 70.0, false);
    cyl_x(ai, "Flange", s, [632.0, 640.0], 0.0, 0.0, 150.0, false);
    cyl_x(ai, "Nose", s, [640.0, 668.0], 0.0, 0.0, 60.0, false);
    cyl_x(ai, "Bore", s, [SHOULDER, 662.0], 0.0, 0.0, 30.0, true);
    // Five wheel studs on a 114.3 circle.
    cyl_x(ai, "Stud", s, [636.0, 684.0], 57.15, 0.0, 12.0, false);
    ai.ok("circular_pattern", json!({ "features": ["Stud"], "axis": "x", "count": 5, "name": "Studs" }));
    mat(ai, "Plain Carbon Steel", "polished steel");
    props(ai, "SU-140", "Wheel hub, 5 x 114.3");
    ai.save("Wheel Hub.mendy");
}

fn brake_disc(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    cyl_x(ai, "Ring", s, [612.0, 640.0], 0.0, 0.0, DISC_D, false);
    cyl_x(ai, "Ring Bore", s, [611.0, 641.0], 0.0, 0.0, 176.0, true);
    cyl_x(ai, "Hat", s, [612.0, 646.0], 0.0, 0.0, 180.0, false);
    cyl_x(ai, "Hat Inside", s, [611.0, 640.0], 0.0, 0.0, 168.0, true);
    cyl_x(ai, "Centre Hole", s, [638.0, 648.0], 0.0, 0.0, 72.0, true);
    cyl_x(ai, "Stud Hole", s, [638.0, 648.0], 57.15, 0.0, 13.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Stud Hole"], "axis": "x", "count": 5, "name": "Stud Holes" }));
    // Cross-drilled ring.
    cyl_x(ai, "Drill", s, [610.0, 642.0], 112.0, 0.0, 8.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Drill"], "axis": "x", "count": 30, "name": "Drillings" }));
    let (c, sn) = 6f64.to_radians().sin_cos();
    cyl_x(ai, "Drill 2", s, [610.0, 642.0], 126.0 * sn, 126.0 * c, 8.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Drill 2"], "axis": "x", "count": 30, "name": "Drillings 2" }));
    mat(ai, "Ductile Iron", "cast iron");
    props(ai, "SU-150", "Brake disc 280 x 28, drilled");
    ai.save("Brake Disc.mendy");
}

fn caliper(ai: &mut Ai, s: f64) {
    ai.part();
    let name = if s > 0.0 { "Caliper Right" } else { "Caliper Left" };
    block(ai, "Body", s, [598.0, -48.0, -158.0], [654.0, 48.0, -100.0], false);
    block(ai, "Disc Slot", s, [609.0, -60.0, -146.0], [643.0, 60.0, -90.0], true);
    for y in [-22.0, 22.0] {
        cyl_x(ai, &format!("Piston Cap {y}"), s, [654.0, 662.0], y, -124.0, 36.0, false);
    }
    mat(ai, "6061 Aluminum", "car paint red");
    props(ai, if s > 0.0 { "SU-160R" } else { "SU-160L" }, if s > 0.0 { "Brake caliper, right" } else { "Brake caliper, left" });
    ai.save(&format!("{name}.mendy"));
}

fn tie_rod(ai: &mut Ai, s: f64) {
    ai.part();
    let name = if s > 0.0 { "Tie Rod Right" } else { "Tie Rod Left" };
    cyl_x(ai, "Inner Housing", s, [256.0, 300.0], TI[1], TI[2], 34.0, false);
    cyl_x(ai, "Rod", s, [298.0, 545.0], TI[1], TI[2], 18.0, false);
    cyl_y(ai, "Outer Housing", s, TO[0], [-75.0, -50.0], TO[2], 36.0, false);
    ball(ai, "Inner Socket", s, TI, 12.3, true);
    cyl_x(ai, "Inner Opening", s, [240.0, TI[0]], TI[1], TI[2], 22.0, true);
    ball(ai, "Outer Socket", s, TO, 10.3, true);
    cyl_y(ai, "Outer Opening", s, TO[0], [TO[1], -45.0], TO[2], 20.0, true);
    mat(ai, "Plain Carbon Steel", "powder coat black");
    props(ai, if s > 0.0 { "SU-170R" } else { "SU-170L" }, if s > 0.0 { "Tie rod, right" } else { "Tie rod, left" });
    ai.save(&format!("{name}.mendy"));
}

fn rack(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    cyl_x(ai, "Rack", s, [-240.0, 240.0], TI[1], TI[2], 24.0, false);
    for k in [1.0, -1.0] {
        cyl_x(ai, &format!("Neck {k}"), k, [235.0, TI[0]], TI[1], TI[2], 14.0, false);
        ball(ai, &format!("Ball {k}"), k, TI, 12.0, false);
    }
    mat(ai, "Plain Carbon Steel", "polished steel");
    props(ai, "SU-180", "Steering rack with inner balls");
    ai.save("Steering Rack.mendy");
}

fn rack_housing(ai: &mut Ai) {
    ai.part();
    let s = 1.0;
    cyl_x(ai, "Tube", s, [-200.0, 200.0], TI[1], TI[2], 50.0, false);
    for k in [1.0, -1.0] {
        block(ai, &format!("Foot {k}"), k, [190.0, -90.0, TI[2] - 25.0], [220.0, TI[1], TI[2] + 25.0], false);
        // A bellows boot at each end.
        cyl_x(ai, &format!("Boot {k}"), k, [200.0, 222.0], TI[1], TI[2], 38.0, false);
        for (j, x) in [204.0, 211.0, 218.0].iter().enumerate() {
            cyl_x(ai, &format!("Boot Ring {k} {j}"), k, [*x - 2.0, *x + 2.0], TI[1], TI[2], 46.0, false);
        }
    }
    // The pinion's housing and the steering shaft's stub.
    cyl_y(ai, "Pinion Housing", s, -120.0, [TI[1], 10.0], TI[2], 44.0, false);
    cyl_y(ai, "Input Shaft", s, -120.0, [10.0, 70.0], TI[2], 20.0, false);
    cyl_x(ai, "Bore", s, [-230.0, 230.0], TI[1], TI[2], 26.0, true);
    mat(ai, "A356-T6 Cast Aluminum", "brushed aluminum");
    for k in [1, -1] {
        ai.ok("set_appearance", json!({ "appearance": "matte rubber", "feature": format!("Boot {k}") }));
        for j in 0..3 {
            ai.ok("set_appearance", json!({ "appearance": "matte rubber", "feature": format!("Boot Ring {k} {j}") }));
        }
    }
    props(ai, "SU-190", "Rack housing with boots");
    ai.save("Rack Housing.mendy");
}

/// Drawn standing on Y with its eye at the origin; turned into place.
fn damper_body(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Eye", [0.0, 0.0, -16.0], "z", 34.0, 32.0, false);
    cyl(ai, "Eye Bore", [0.0, 0.0, -20.0], "z", 12.0, 40.0, true);
    cyl(ai, "Neck", [0.0, 10.0, 0.0], "y", 20.0, 20.0, false);
    cyl(ai, "Tube", [0.0, 28.0, 0.0], "y", 50.0, 272.0, false);
    cyl(ai, "Collar", [0.0, PERCH - 28.0, 0.0], "y", 60.0, 20.0, false);
    cyl(ai, "Perch", [0.0, PERCH - 8.0, 0.0], "y", 120.0, 8.0, false);
    cyl(ai, "Rod Bore", [0.0, 60.0, 0.0], "y", 21.0, 241.0, true);
    mat(ai, "Plain Carbon Steel", "powder coat black");
    ai.ok("set_appearance", json!({ "appearance": "anodized red aluminum", "feature": "Perch" }));
    ai.ok("set_appearance", json!({ "appearance": "anodized red aluminum", "feature": "Collar" }));
    props(ai, "SU-200", "Damper body with spring perch");
    ai.save("Damper Body.mendy");
}

/// Drawn hanging down Y from its top ball at the origin.
fn damper_rod(ai: &mut Ai) {
    ai.part();
    let (_, l) = strut();
    let seat = SEAT - l;
    ball(ai, "Ball", 1.0, [0.0; 3], 15.0, false);
    cyl(ai, "Neck", [0.0, seat + 8.0, 0.0], "y", 16.0, -(seat + 8.0), false);
    cyl(ai, "Seat", [0.0, seat, 0.0], "y", 120.0, 8.0, false);
    cyl(ai, "Seat Hat", [0.0, seat - 8.0, 0.0], "y", 70.0, 9.0, false);
    cyl(ai, "Bump Stop", [0.0, seat - 52.0, 0.0], "y", 40.0, 46.0, false);
    cyl(ai, "Rod", [0.0, 150.0 - l, 0.0], "y", 20.0, seat + 4.0 - (150.0 - l), false);
    mat(ai, "AISI 4140 Steel", "chrome");
    ai.ok("set_appearance", json!({ "appearance": "anodized red aluminum", "feature": "Seat" }));
    ai.ok("set_appearance", json!({ "appearance": "black low gloss plastic", "feature": "Bump Stop" }));
    props(ai, "SU-210", "Damper rod with top mount");
    ai.save("Damper Rod.mendy");
}

// ---------------------------------------------------------------- assembly

fn put(ai: &mut Ai, file: &str, at: [f64; 3], turn: [f64; 3], fixed: bool) {
    let f = ai.file(&format!("{file}.mendy"));
    ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": turn, "fixed": fixed }));
}

/// A face of a component near a point: of this kind and radius, if given.
#[track_caller]
fn pick(ai: &mut Ai, c: &str, kind: Option<&str>, r: Option<f64>, near: [f64; 3]) -> Value {
    let mut q = json!({ "component": c, "near": near });
    if let Some(k) = kind {
        q["kind"] = json!(k);
    }
    if let Some(r) = r {
        q["radius"] = json!(r);
    }
    let found = ai.ok("list_faces", q.clone());
    found["faces"][0]["index"].as_u64().map(Value::from).unwrap_or_else(|| panic!("no face {q}: {found}"))
}

#[track_caller]
fn mate(ai: &mut Ai, kind: &str, a: Value, b: Value) {
    let args = json!({ "kind": kind, "a": face(a.clone()), "b": face(b.clone()) });
    let v = super::perform(&mut ai.0, &mut ai.1, "add_mate", &args);
    if v.get("isError").is_some() {
        let all = ai.faces();
        let show = |i: &Value| all.iter().find(|f| f["index"] == *i).map(|f| format!("{} {} {} centre {} normal {}", f["component"], f["kind"], f["radius"], f["center"], f["normal"])).unwrap_or_default();
        panic!("{kind} mate: {v}\n  a: {}\n  b: {}", show(&a), show(&b));
    }
}

fn lock(ai: &mut Ai, a: &str, b: &str) {
    ai.ok("add_mate", json!({ "kind": "lock", "a": front(a), "b": front(b) }));
}

fn hardware(ai: &mut Ai, args: Value) -> Vec<String> {
    let v = super::perform(&mut ai.0, &mut ai.1, "insert_hardware", &args);
    if v.get("isError").is_some() {
        eprintln!("insert_hardware {args}: {v}");
        return vec![];
    }
    let v: Value = serde_json::from_str(v["content"][0]["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null);
    v["components"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
}

/// Component names of a side: right is <1>, left <2> for shared parts.
fn side(name: &str, s: f64) -> String {
    match name {
        "Knuckle" | "Caliper" | "Tie Rod" => format!("{name} {}<1>", if s > 0.0 { "Right" } else { "Left" }),
        _ => format!("{name}<{}>", if s > 0.0 { 1 } else { 2 }),
    }
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let t = std::time::Instant::now();
    let (lean, length) = strut();
    put(ai, "Subframe", [0.0; 3], [0.0; 3], true);
    put(ai, "Rack Housing", [0.0; 3], [0.0; 3], false);
    put(ai, "Steering Rack", [0.0; 3], [0.0; 3], false);
    for s in [1.0, -1.0] {
        let turn = if s > 0.0 { [0.0; 3] } else { [0.0, 180.0, 0.0] };
        let own = if s > 0.0 { "Right" } else { "Left" };
        for p in ["Lower Arm", "Upper Arm", "Wheel Hub", "Brake Disc"] {
            put(ai, p, [0.0; 3], turn, false);
        }
        for p in ["Knuckle", "Caliper", "Tie Rod"] {
            put(ai, &format!("{p} {own}"), [0.0; 3], [0.0; 3], false);
        }
        put(ai, "Damper Body", [EYE[0] * s, EYE[1], 0.0], [0.0, 0.0, lean * s], false);
        put(ai, "Damper Rod", [TOP[0] * s, TOP[1], 0.0], [0.0, 0.0, lean * s], false);
    }
    lock(ai, "Rack Housing<1>", "Subframe<1>");
    let bar = pick(ai, "Steering Rack<1>", Some("cylinder"), Some(12.0), [0.0, TI[1] + 12.0, TI[2]]);
    let bore = pick(ai, "Rack Housing<1>", Some("cylinder"), Some(13.0), [0.0, TI[1] + 13.0, TI[2]]);
    ai.ok("add_mate", json!({ "kind": "concentric", "a": face(bar), "b": face(bore), "lock_rotation": true }));
    for s in [1.0, -1.0] {
        let x = |v: f64| v * s;
        // z of the front bushing of a part turned half round: its rear one.
        let lower = side("Lower Arm", s);
        let upper = side("Upper Arm", s);
        let knuckle = side("Knuckle", s);
        let hub = side("Wheel Hub", s);
        let body = side("Damper Body", s);
        let rod = side("Damper Rod", s);
        // The wishbones on their pivots, held between the brackets.
        let a = pick(ai, &lower, Some("cylinder"), Some(7.0), [x(LI[0]), LI[1] + 7.0, LZ]);
        let b = pick(ai, "Subframe<1>", Some("cylinder"), Some(7.0), [x(LI[0]), LI[1] + 7.0, LZ + 30.0]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &lower, Some("plane"), None, [x(LI[0] + 15.0), LI[1], LZ + 25.0]);
        let b = pick(ai, "Subframe<1>", Some("plane"), None, [x(LI[0] + 15.0), LI[1], LZ + 25.0]);
        mate(ai, "coincident", a, b);
        let a = pick(ai, &upper, Some("cylinder"), Some(6.0), [x(UI[0]), UI[1] + 6.0, UZ]);
        let b = pick(ai, "Subframe<1>", Some("cylinder"), Some(6.0), [x(UI[0]), UI[1] + 6.0, UZ + 25.0]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &upper, Some("plane"), None, [x(UI[0] + 5.0), UI[1] + 10.0, UZ + 20.0]);
        let b = pick(ai, "Subframe<1>", Some("plane"), None, [x(UI[0] + 5.0), UI[1] + 10.0, UZ + 20.0]);
        mate(ai, "coincident", a, b);
        // The knuckle on the two ball joints and the tie rod.
        let a = pick(ai, &knuckle, Some("sphere"), Some(14.3), [x(LB[0]), LB[1] + 14.3, 0.0]);
        let b = pick(ai, &lower, Some("sphere"), Some(14.0), [x(LB[0]), LB[1] + 14.0, 0.0]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &knuckle, Some("sphere"), Some(13.3), [x(UB[0]), UB[1] - 13.3, 0.0]);
        let b = pick(ai, &upper, Some("sphere"), Some(13.0), [x(UB[0]), UB[1] - 13.0, 0.0]);
        mate(ai, "concentric", a, b);
        let tie = side("Tie Rod", s);
        let a = pick(ai, &tie, Some("sphere"), Some(10.3), [x(TO[0]), TO[1] - 10.3, TO[2]]);
        let b = pick(ai, &knuckle, Some("sphere"), Some(10.0), [x(TO[0]), TO[1] - 10.0, TO[2]]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &tie, Some("sphere"), Some(12.3), [x(TI[0]), TI[1] - 12.3, TI[2]]);
        let b = pick(ai, "Steering Rack<1>", Some("sphere"), Some(12.0), [x(TI[0]), TI[1] - 12.0, TI[2]]);
        mate(ai, "concentric", a, b);
        // Hub on the spindle against its shoulder; disc and caliper with it.
        let a = pick(ai, &hub, Some("cylinder"), Some(15.0), [x(620.0), 15.0, 0.0]);
        let b = pick(ai, &knuckle, Some("cylinder"), Some(15.0), [x(620.0), 15.0, 0.0]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &hub, Some("plane"), None, [x(SHOULDER), 25.0, 0.0]);
        let b = pick(ai, &knuckle, Some("plane"), None, [x(SHOULDER), 25.0, 0.0]);
        mate(ai, "coincident", a, b);
        lock(ai, &side("Brake Disc", s), &hub);
        lock(ai, &side("Caliper", s), &knuckle);
        // The coilover: its eye on the clevis pin, the rod in the body, the
        // top ball in the tower's socket.
        let a = pick(ai, &body, Some("cylinder"), Some(6.0), [x(EYE[0]), EYE[1] + 6.0, 0.0]);
        let b = pick(ai, &lower, Some("cylinder"), Some(6.0), [x(EYE[0]), EYE[1] + 6.0, 22.0]);
        mate(ai, "concentric", a, b);
        let p = on_strut(200.0, 10.0);
        let a = pick(ai, &rod, Some("cylinder"), Some(10.0), [x(p[0]), p[1], p[2]]);
        let b = pick(ai, &body, Some("cylinder"), Some(10.5), [x(p[0]), p[1], p[2]]);
        mate(ai, "concentric", a, b);
        let a = pick(ai, &rod, Some("sphere"), Some(15.0), [x(TOP[0]), TOP[1] + 15.0, 0.0]);
        let b = pick(ai, "Subframe<1>", Some("sphere"), Some(15.5), [x(TOP[0]), TOP[1] + 15.5, 0.0]);
        mate(ai, "concentric", a, b);
    }
    let _ = length;
    eprintln!("mates: {:.1} s", t.elapsed().as_secs_f64());
    // Pivot bolts through the brackets, with lock nuts.
    let mut bolts = vec![];
    for s in [1.0, -1.0] {
        for z in [LZ, -LZ] {
            bolts.extend(hardware(ai, json!({ "kind": "hex bolt", "size": "M12", "hole": [LI[0] * s, LI[1] + 12.0, z + 35.0 * z.signum()], "from": [0.0, 0.0, z.signum()], "nut": "nylon lock nut" })));
        }
        for z in [UZ, -UZ] {
            bolts.extend(hardware(ai, json!({ "kind": "hex bolt", "size": "M10", "hole": [UI[0] * s, UI[1] + 10.0, z + 30.0 * z.signum()], "from": [0.0, 0.0, z.signum()], "nut": "nylon lock nut" })));
        }
    }
    eprintln!("bolts: {}", bolts.len());
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    overlaps(ai, "at the start");
    for c in s["components"].as_array().into_iter().flatten().filter(|c| ["Wheel Hub<1>", "Brake Disc<1>", "Knuckle Right<1>"].contains(&c["name"].as_str().unwrap_or(""))) {
        eprintln!("component {c}");
    }
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("mass {} g, centre {}", m["mass_g"], m["center_of_mass"]);
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Double Wishbone Suspension.mendyasm");
}

// ---------------------------------------------------------------- motion

/// Overlaps other than the fasteners', and where they are.
fn overlaps(ai: &mut Ai, when: &str) {
    let r = ai.ok("check_interference", json!({}));
    let threads = r["fasteners"].as_array().map_or(0, |v| v.len());
    let other: Vec<String> = r["overlaps"].as_array().into_iter().flatten().map(|o| format!("{} / {}: {} mm³ at {} box {}", o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or(""), o["volume_mm3"], o["center"], o["box"])).collect();
    eprintln!("overlaps {when}: {threads} of fasteners; others: {other:?}");
}

/// Where a point of a component is at a time of run_motion's answer.
fn moved(t: &Value, name: &str, p: [f64; 3]) -> [f64; 3] {
    let c = t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == name)).cloned().unwrap_or(Value::Null);
    let q = [0, 1, 2, 3].map(|i| c["rotation"][i].as_f64().unwrap_or(if i == 3 { 1.0 } else { 0.0 }));
    let o = v3(&c["position"]);
    // p turned by the quaternion (x, y, z, w), then moved.
    let (u, w) = ([q[0], q[1], q[2]], q[3]);
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let t1 = cross(u, p).map(|v| v * 2.0);
    let t2 = cross(u, t1);
    [0, 1, 2].map(|i| p[i] + w * t1[i] + t2[i] + o[i])
}

/// The time table of the film: steering, then body roll, then a turn with
/// roll, while the wheels spin and are braked to a stop.
const STEER: &[[f64; 2]] = &[[0.0, 0.0], [0.8, RACK], [2.0, -RACK], [2.8, 0.0], [6.6, 0.0], [7.4, RACK * 0.7], [8.8, RACK * 0.7], [9.6, 0.0], [10.0, 0.0]];
const ROLL: &[[f64; 2]] = &[[0.0, 0.0], [2.8, 0.0], [3.6, 6.0], [4.8, -6.0], [5.6, 4.0], [6.2, 0.0], [6.6, 0.0], [7.4, -5.0], [8.8, -5.0], [9.6, 0.0], [10.0, 0.0]];

fn motion(ai: &mut Ai) {
    // The springs first: yellow coils between perch and top seat.
    let (lean, l) = strut();
    let _ = lean;
    for s in [1.0f64, -1.0] {
        let low = on_strut(PERCH, 60.0);
        let high = on_strut(SEAT, 60.0);
        let a = json!({ "edge": [low[0] * s, low[1], low[2]] });
        let b = json!({ "edge": [high[0] * s, high[1], high[2]] });
        let made = ai.ok("add_spring", json!({ "a": a, "b": b, "diameter": 104, "wire": 12, "coils": 5.5, "free_length": SEAT - PERCH + 25.0, "stiffness": 45, "color": SPRING_YELLOW }));
        eprintln!("spring: {made}");
    }
    let _ = l;
    // The wishbones up and down: the right one by ROLL, the left the other
    // way (body roll).
    for s in [1.0, -1.0] {
        let lower = side("Lower Arm", s);
        let bush = pick(ai, &lower, Some("cylinder"), Some(25.0), [LI[0] * s, LI[1] + 25.0, LZ]);
        let pts: Vec<[f64; 2]> = ROLL.iter().map(|p| [p[0], p[1]]).collect();
        // Body roll: the left wheel goes the other way.
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": bush }, "profile": "table", "points": pts, "reverse": s < 0.0 }));
    }
    let bar = pick(ai, "Steering Rack<1>", Some("cylinder"), Some(12.0), [0.0, TI[1] + 12.0, TI[2]]);
    ai.ok("add_motor", json!({ "kind": "linear", "on": { "face": bar }, "profile": "table", "points": STEER }));
    // The wheels spin at half a turn a second and are braked to a stop.
    let mut spin = vec![];
    for i in 0..=20 {
        let t = i as f64 * 0.5;
        let a = if t <= 8.0 { 180.0 * t } else { 1440.0 + 180.0 * (t - 8.0).min(1.0) - 90.0 * (t - 8.0).min(1.0).powi(2) };
        spin.push([t, a]);
    }
    for s in [1.0, -1.0] {
        let hub = side("Wheel Hub", s);
        let f = pick(ai, &hub, Some("cylinder"), Some(35.0), [620.0 * s, 35.0, 0.0]);
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": f }, "profile": "table", "points": spin, "relative_to": side("Knuckle", s) }));
    }
    let times: Vec<f64> = (0..=40).map(|i| i as f64 * 0.25).collect();
    let m = ai.ok("run_motion", json!({ "duration": 10, "fps": 30, "times": times }));
    assert!(m["stopped"].is_null(), "{m}");
    // Check: the wheels' travel, the steer angle and the springs.
    let mut most = [0.0f64; 4];
    for t in m["at"].as_array().into_iter().flatten() {
        let r = moved(t, "Knuckle Right<1>", LB);
        let lft = moved(t, "Knuckle Left<1>", [-LB[0], LB[1], 0.0]);
        // Steer: where the spindle's end points, seen from above.
        let a = moved(t, "Knuckle Right<1>", [SHOULDER, 0.0, 0.0]);
        let b = moved(t, "Knuckle Right<1>", [660.0, 0.0, 0.0]);
        let steer = (b[2] - a[2]).atan2(b[0] - a[0]).to_degrees();
        let springs: Vec<String> = t["springs"].as_array().into_iter().flatten().map(|s| format!("{:.1}", s["length"].as_f64().unwrap_or(0.0))).collect();
        eprintln!("t {:>5}: right ball joint y {:7.1}, left {:7.1}, steer {:6.2}°, springs {:?}", t["time"], r[1], lft[1], steer, springs);
        most[0] = most[0].max(r[1] - LB[1]);
        most[1] = most[1].min(r[1] - LB[1]);
        most[2] = most[2].max(steer.abs());
        // Both ball joints and the tie rod's ball stay where their mates say.
        let ball = moved(t, "Lower Arm<1>", LB);
        most[3] = most[3].max((0..3).map(|i| (ball[i] - r[i]).powi(2)).sum::<f64>().sqrt());
    }
    eprintln!("wheel travel {:.1} up, {:.1} down; steer up to {:.2}°; lower ball joint off its socket by at most {:.3} mm", most[0], most[1], most[2], most[3]);
    if let Some(sp) = m["springs"].as_array() {
        eprintln!("springs: {sp:?}");
    }
    for t in [0.8, 2.0, 3.6, 4.8, 8.0] {
        ai.ok("run_motion", json!({ "duration": 10, "fps": 30, "times": [], "show_at": t }));
        overlaps(ai, &format!("at {t} s"));
    }
    ai.ok("run_motion", json!({ "duration": 10, "fps": 30, "times": [] }));
    ai.save("Double Wishbone Suspension.mendyasm");
}

// ---------------------------------------------------------------- drawing

const NOTES: &str = "NOTES\n1. All dimensions in millimetres.\n2. Double wishbone front suspension, track 1280\n   at the hub faces, steering by rack and pinion.\n3. Kingpin inclination 5 deg; wheel travel +/-37.\n4. Coilover: spring 45 N/mm, 104 mean dia.,\n   wire 12, 5.5 active coils.\n5. Brake disc 280 x 28, drilled; 5 x 114.3 studs.\n6. Bushings: rubber, pivot bolts M12 / M10\n   with nylon lock nuts.";

fn drawings(ai: &mut Ai) {
    let f = ai.file("Double Wishbone Suspension.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "DOUBLE WISHBONE FRONT SUSPENSION", "number": "SU-000", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "See BOM", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Assembly", "scale": [1, 8], "title_block": tb }));
    let fr = view(ai, json!({ "kind": "front", "at": [110, 228] }));
    view(ai, json!({ "kind": "top", "parent": fr, "at": [110, 120] }));
    view(ai, json!({ "kind": "isometric", "at": [312, 230], "scale": [1, 10], "style": "shaded_edges" }));
    let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    eprintln!("drawing: {}", d["drawing"]);
    note(ai, NOTES, [16.0, 64.0], 2.5);
    ai.save("Double Wishbone Suspension.mendydrw");
    pdf(ai, "Double Wishbone Suspension");
}

// ---------------------------------------------------------------- the test

#[test]
#[ignore]
fn suspension() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_SUSPENSION").expect("MENDY_SUSPENSION=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Subframe", Box::new(subframe)),
        ("Lower Arm", Box::new(lower_arm)),
        ("Upper Arm", Box::new(upper_arm)),
        ("Knuckle Right", Box::new(|ai: &mut Ai| knuckle(ai, 1.0))),
        ("Knuckle Left", Box::new(|ai: &mut Ai| knuckle(ai, -1.0))),
        ("Wheel Hub", Box::new(wheel_hub)),
        ("Brake Disc", Box::new(brake_disc)),
        ("Caliper Right", Box::new(|ai: &mut Ai| caliper(ai, 1.0))),
        ("Caliper Left", Box::new(|ai: &mut Ai| caliper(ai, -1.0))),
        ("Tie Rod Right", Box::new(|ai: &mut Ai| tie_rod(ai, 1.0))),
        ("Tie Rod Left", Box::new(|ai: &mut Ai| tie_rod(ai, -1.0))),
        ("Steering Rack", Box::new(rack)),
        ("Rack Housing", Box::new(rack_housing)),
        ("Damper Body", Box::new(damper_body)),
        ("Damper Rod", Box::new(damper_rod)),
    ];
    for (name, make) in parts {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|n| n == name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        snap(&mut ai, name, "isometric");
        let m = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {:.1} s, {} g, box {}", t.elapsed().as_secs_f64(), m["mass_g"], m["bounding_box"]);
    }
    if std::env::var("MENDY_NO_ASSEMBLY").is_err() {
        let t = std::time::Instant::now();
        assemble(&mut ai);
        snap(&mut ai, "Double Wishbone Suspension", "isometric");
        motion(&mut ai);
        snap(&mut ai, "Double Wishbone Suspension Motion", "isometric");
        eprintln!("assembly and motion: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(&mut ai);
    }
}
