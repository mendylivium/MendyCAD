//! A geared hub motor for the rear wheel of a small e-bike (20-inch wheel,
//! 135 mm between the dropouts, 12 mm axle), made with the AI's own
//! commands: the parts, the assembly, a motion study and a drawing.
//!
//! How it works: the axle is held by the frame. On it sit the stator (18
//! teeth with their coils) and the planet carrier. The outer rotor (20
//! magnets in a steel bell) turns about the stator on a bearing; its hub is
//! the sun gear (24 teeth). Three nylon planets (36) turn on the carrier's
//! pins and drive the ring gear (96), which turns 24 / 96 = 1/4 as fast as
//! the rotor, the other way. A roller clutch (12 rollers on ramps) passes
//! the ring's turn to the shell when the motor drives, and lets the wheel
//! roll on freely when it does not (in the study it is engaged). The shell
//! carries two spoke flanges for 36 spokes, a cover held by eight M4
//! screws, and a 160 mm brake disc on the ISO six-bolt mount.
//!
//! Layout: the axle is Z, the hub's middle at z 0, the brake disc on the
//! −Z side. Gears are module 1, 20°, from z 8 to 18.
//!
//! `MENDY_EBIKE=<folder> cargo test -p mendy-cad --lib ebike_hub -- --ignored --nocapture`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none;
//! MENDY_NO_ASSEMBLY, MENDY_NO_DRAWINGS.)

use serde_json::{Value, json};

use super::planetary::{gear_outline, ring_outline};
use super::rotary::{Asm, face, front, mat, note, pdf, props, report_overlaps, slab, snap, view};
use super::showcase::{Ai, circle, closed, cyl, v3};
use crate::state::Cad;

const SUN: usize = 24;
const PLANET: usize = 36;
const RING: usize = 96;
const GEARS: [f64; 2] = [8.0, 18.0];
/// Sun to planet, centre to centre: m (24 + 36) / 2.
const ORBIT: f64 = 30.0;
const PLANETS: [f64; 3] = [90.0, 210.0, 330.0];
const RING_OD: f64 = 112.0;
/// The shell: outside, inside, and from z to z.
const SHELL_R: [f64; 2] = [74.0, 70.0];
const SHELL_Z: [f64; 2] = [-46.0, 36.0];
/// The brake disc's mount face: 15.1 from the dropout's inside face, as in
/// the ISO six-bolt standard; the dropouts are ±67.5.
const DISC_FACE: f64 = -52.4;
const OLD: f64 = 67.5;
/// The stator's stack, from z to z, and its outside.
const STACK: [f64; 2] = [-33.5, -13.5];
const STATOR_R: f64 = 55.0;
/// Magnets: inside and outside radius.
const MAGNET_R: [f64; 2] = [56.0, 59.0];
const ROLLER: f64 = 5.9;
const ROLLER_R: f64 = 59.0;
/// Rotor input speed in the film, RPM.
const RPM: f64 = 60.0;

// ---------------------------------------------------------------- geometry

fn polar(deg: f64, r: f64) -> [f64; 2] {
    let a = deg.to_radians();
    [r * a.cos(), r * a.sin()]
}

/// A body turned about the Z axis: `pts` are [z, radius]. The Right plane's
/// sketch X runs along −Z, its Y along Y.
fn turned(ai: &mut Ai, name: &str, pts: &[[f64; 2]], cut: bool) {
    let p: Vec<[f64; 2]> = pts.iter().map(|q| [-q[0], q[1]]).collect();
    let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[0]), a.1.max(q[0])));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&p), { "type": "line", "from": [-lo + 10.0, 0.0], "to": [-hi - 10.0, 0.0], "construction": true }], "name": format!("{name} sketch") }));
    ai.ok("revolve", json!({ "sketch": format!("{name} sketch"), "cut": cut, "name": name }));
}

/// Holes along Z: a cylinder cut at `r`, `deg`, then `count` of them round.
fn holes_round(ai: &mut Ai, name: &str, r: f64, deg: f64, d: f64, z: f64, depth: f64, count: u32) {
    let p = polar(deg, r);
    cyl(ai, name, [p[0], p[1], z], "z", d, depth, true);
    ai.ok("circular_pattern", json!({ "features": [name], "axis": "z", "count": count, "name": format!("{name} pattern") }));
}

/// Bounding box of the part, as [min, max].
fn bbox(ai: &mut Ai) -> [[f64; 3]; 2] {
    let m = ai.ok("mass_properties", json!({}));
    [v3(&m["bounding_box"][0]), v3(&m["bounding_box"][1])]
}

#[track_caller]
fn near(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 0.05, "{what}: {a} is not {b}");
}

/// The stator's slot between the teeth at 0° and 20°: tooth sides 6 wide
/// from the yoke (r 40) to the shoes (r 52), an opening 2.5 wide.
fn slot_outline() -> Vec<[f64; 2]> {
    let side = |r: f64, upper: bool| {
        // A point on a tooth side at radius r: 3 from the tooth's middle
        // line, the tooth at 0° (upper side) or 20° (lower side).
        let x = (r * r - 9.0).sqrt();
        let (a, y) = if upper { (0.0f64, 3.0) } else { (20f64.to_radians(), -3.0) };
        [x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos()]
    };
    let open = |r: f64, s: f64| {
        let a = 10f64.to_radians();
        [r * a.cos() - s * 1.25 * a.sin(), r * a.sin() + s * 1.25 * a.cos()]
    };
    vec![side(40.0, true), side(52.0, true), open(52.0, -1.0), open(56.0, -1.0), open(56.0, 1.0), open(52.0, 1.0), side(52.0, false), side(40.0, false)]
}

/// The inside of the clutch's outer ring: a pocket at r 62 for each roller,
/// then a ramp in to r 57 and a land, twelve times. The rollers stand at
/// 15° + 30° k.
fn clutch_outline() -> Vec<[f64; 2]> {
    let mut out = vec![];
    for k in 0..12 {
        let f = 15.0 + 30.0 * k as f64;
        for d in [-3.5, -1.5, 0.5, 2.5, 4.0] {
            out.push(polar(f + d, 62.0));
        }
        for d in [14.0, 20.0, 26.0] {
            out.push(polar(f + d, 57.0));
        }
    }
    out
}

/// The carrier plate: lobes of R10 round the pins, joined by R25 hollows.
fn carrier_outline() -> Vec<Value> {
    let (lobe, hollow) = (10.0, 25.0);
    let k = lobe + hollow;
    let c = 60f64.to_radians().cos();
    let reach = ORBIT * c + (k * k - ORBIT * ORBIT * (1.0 - c * c)).sqrt();
    let lobes: Vec<[f64; 2]> = PLANETS.iter().map(|d| polar(*d, ORBIT)).collect();
    let hollows: Vec<[f64; 2]> = PLANETS.iter().map(|d| polar(d + 60.0, reach)).collect();
    let toward = |from: [f64; 2], to: [f64; 2], r: f64| {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let l = dx.hypot(dy);
        [from[0] + dx / l * r, from[1] + dy / l * r]
    };
    let mut out = vec![];
    for i in 0..3 {
        let (l, before, after) = (lobes[i], hollows[(i + 2) % 3], hollows[i]);
        out.push(json!({ "type": "arc", "center": l, "start": toward(l, before, lobe), "end": toward(l, after, lobe) }));
        let next = lobes[(i + 1) % 3];
        out.push(json!({ "type": "arc", "center": after, "start": toward(after, next, hollow), "end": toward(after, l, hollow) }));
    }
    out
}

// ---------------------------------------------------------------- parts

fn axle(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Axle", [0.0, 0.0, -87.5], "z", 12.0, 175.0, false);
    // Flats 10 across where the axle sits in the dropouts and the nuts.
    for (name, z) in [("Left flats", -87.5), ("Right flats", OLD - 5.0)] {
        ai.ok("box", json!({ "corner": [-8.0, 5.0, z], "size": [16.0, 3.0, 25.0], "cut": true, "name": format!("{name} top") }));
        ai.ok("box", json!({ "corner": [-8.0, -8.0, z], "size": [16.0, 3.0, 25.0], "cut": true, "name": format!("{name} bottom") }));
    }
    // Each end: two arcs (off the seam at 0°) and the two flats' lines.
    let (c, s) = (6.0 * 20f64.to_radians().cos(), 6.0 * 20f64.to_radians().sin());
    let ends: Vec<Value> = [-87.5, 87.5].iter().flat_map(|z| [json!([c, s, z]), json!([-c, s, z]), json!([0.0, 5.0, z]), json!([0.0, -5.0, z])]).collect();
    ai.ok("chamfer", json!({ "edges": ends, "distance": 0.8, "name": "End chamfers" }));
    let b = bbox(ai);
    near(b[0][2], -87.5, "axle start");
    near(b[1][2], 87.5, "axle end");
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "EH-010", "Axle, Ø12, 10 flats, 175 long");
    ai.save("Axle.mendy");
}

fn stator_carrier(ai: &mut Ai) {
    ai.part();
    turned(ai, "Carrier body", &[[-41.0, 6.0], [-41.0, 40.0], [-38.0, 40.0], [-38.0, 30.0], [STACK[1], 30.0], [STACK[1], 6.0]], false);
    // The turned profile must sit where it was drawn: −41 to −13.5 along Z.
    let b = bbox(ai);
    near(b[0][2], -41.0, "stator carrier start");
    near(b[1][2], STACK[1], "stator carrier end");
    near(b[1][0], 40.0, "stator carrier radius");
    holes_round(ai, "Lightening hole", 35.0, 0.0, 5.0, -41.0, 3.0, 6);
    mat(ai, "6061 Aluminum", "brushed aluminum");
    props(ai, "EH-020", "Stator carrier");
    ai.save("Stator Carrier.mendy");
}

fn stator(ai: &mut Ai) {
    ai.part();
    let depth = STACK[1] - STACK[0];
    slab(ai, "Stack", STACK[0], depth, vec![circle([0.0, 0.0], 2.0 * STATOR_R), circle([0.0, 0.0], 60.0)], false);
    slab(ai, "Slot", STACK[0], depth, vec![closed(&slot_outline())], true);
    ai.ok("circular_pattern", json!({ "features": ["Slot"], "axis": "z", "count": 18, "name": "Slots" }));
    // A coil round the tooth at 0°: on a plane square to X at r 41, ten
    // deep, 3.3 thick, 3.5 past the stack at each end.
    ai.ok("reference_plane", json!({ "base": "right", "offset": 41.0, "name": "Coil plane" }));
    let mid = -(STACK[0] + STACK[1]) / 2.0;
    ai.ok("create_sketch", json!({ "plane": { "feature": "Coil plane" }, "name": "Coil sketch", "entities": [
        { "type": "rectangle", "center": [mid, 0.0], "width": depth + 7.0, "height": 13.0 },
        { "type": "rectangle", "center": [mid, 0.0], "width": depth + 0.6, "height": 6.4 },
    ] }));
    ai.ok("extrude", json!({ "sketch": "Coil sketch", "depth": 10.0, "merge": false, "name": "Coil" }));
    ai.ok("circular_pattern", json!({ "features": ["Coil"], "axis": "z", "count": 18, "name": "Coils" }));
    mat(ai, "Plain Carbon Steel", "grey medium gloss plastic");
    // The coils are the bodies after the stack.
    let coils = ai.faces_where(|f| f["body"].as_u64().is_some_and(|b| b > 0));
    ai.look("polished copper", coils);
    props(ai, "EH-030", "Stator, 18 slots, with coils");
    ai.save("Stator.mendy");
}

fn rotor(ai: &mut Ai) {
    ai.part();
    // The bearing's seat is open towards −Z (it goes in from there) and
    // stops at a shoulder at z 4.
    turned(ai, "Bell", &[[-38.0, 59.0], [-38.0, 62.0], [-4.0, 62.0], [-4.0, 18.0], [GEARS[0], 18.0], [GEARS[0], 7.0], [4.0, 7.0], [4.0, 14.0], [-8.0, 14.0], [-8.0, 59.0]], false);
    let b = bbox(ai);
    near(b[0][2], -38.0, "bell start");
    near(b[1][0], 62.0, "bell radius");
    // The sun gear on the hub.
    slab(ai, "Sun", GEARS[0], GEARS[1] - GEARS[0], vec![closed(&gear_outline([0.0, 0.0], SUN, 90.0)), circle([0.0, 0.0], 14.0)], false);
    // Twenty magnets, 15° wide, glued in the bell.
    let (a, b) = (-7.5f64, 7.5f64);
    // Arcs run counterclockwise from start to end.
    let arc = |r: f64| json!({ "type": "arc", "center": [0.0, 0.0], "start": polar(a, r), "end": polar(b, r) });
    let magnet = vec![arc(MAGNET_R[1]), json!({ "type": "line", "from": polar(b, MAGNET_R[1]), "to": polar(b, MAGNET_R[0]) }), arc(MAGNET_R[0]), json!({ "type": "line", "from": polar(a, MAGNET_R[0]), "to": polar(a, MAGNET_R[1]) })];
    slab(ai, "Magnet", STACK[0] + 0.5, STACK[1] - STACK[0] - 1.0, magnet, false);
    ai.ok("circular_pattern", json!({ "features": ["Magnet"], "axis": "z", "count": 20, "name": "Magnets" }));
    // Windows in the wall to let the air through.
    holes_round(ai, "Window", 38.0, 0.0, 12.0, -8.0, 4.0, 6);
    ai.ok("fillet", json!({ "edges": [[0.0, -62.0, -38.0], [0.0, -62.0, -4.0]], "radius": 1.0, "name": "Bell edges" }));
    mat(ai, "Plain Carbon Steel", "brushed steel");
    let magnets = ai.faces_where(|f| {
        let c = v3(&f["center"]);
        let r = c[0].hypot(c[1]);
        r < MAGNET_R[1] - 0.5 && r > MAGNET_R[0] - 0.5 && c[2] > STACK[0] && c[2] < STACK[1]
    });
    ai.look("black low gloss plastic", magnets);
    props(ai, "EH-040", "Outer rotor, 20 magnets, sun 24 teeth");
    ai.save("Rotor.mendy");
}

fn planet_gear(ai: &mut Ai) {
    ai.part();
    slab(ai, "Gear", GEARS[0], GEARS[1] - GEARS[0], vec![closed(&gear_outline([0.0, 0.0], PLANET, 180.0 / PLANET as f64)), circle([0.0, 0.0], 8.2)], false);
    let web = vec![circle([0.0, 0.0], 26.0), circle([0.0, 0.0], 12.0)];
    slab(ai, "Front recess", GEARS[1] - 1.0, 1.0, web.clone(), true);
    slab(ai, "Back recess", GEARS[0], 1.0, web, true);
    mat(ai, "Nylon", "ivory low gloss plastic");
    props(ai, "EH-050", "Planet gear, 36 teeth m1, 20 deg, nylon");
    ai.save("Planet Gear.mendy");
}

fn planet_carrier(ai: &mut Ai) {
    ai.part();
    let mut plate = carrier_outline();
    plate.push(circle([0.0, 0.0], 12.0));
    slab(ai, "Plate", 19.0, 4.0, plate, false);
    turned(ai, "Hub", &[[19.0, 6.0], [19.0, 12.0], [34.0, 12.0], [34.0, 6.0]], false);
    for (k, d) in PLANETS.iter().enumerate() {
        let p = polar(*d, ORBIT);
        cyl(ai, &format!("Pin {}", k + 1), [p[0], p[1], GEARS[0]], "z", 8.0, 19.0 - GEARS[0], false);
    }
    ai.ok("chamfer", json!({ "edges": PLANETS.iter().map(|d| { let p = polar(*d, ORBIT + 4.0); json!([p[0], p[1], GEARS[0]]) }).collect::<Vec<_>>(), "distance": 0.5, "name": "Pin chamfers" }));
    mat(ai, "AISI 4140 Steel", "galvanized steel");
    props(ai, "EH-060", "Planet carrier, three Ø8 pins");
    ai.save("Planet Carrier.mendy");
}

fn ring_gear(ai: &mut Ai) {
    ai.part();
    slab(ai, "Ring", GEARS[0], GEARS[1] - GEARS[0], vec![circle([0.0, 0.0], RING_OD), closed(&ring_outline(RING, 90.0))], false);
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "EH-070", "Ring gear, 96 teeth m1, internal");
    ai.save("Ring Gear.mendy");
}

fn roller_clutch(ai: &mut Ai) {
    ai.part();
    slab(ai, "Outer ring", GEARS[0], GEARS[1] - GEARS[0], vec![circle([0.0, 0.0], 2.0 * SHELL_R[1]), closed(&clutch_outline())], false);
    // The rollers, each a body of its own, in their pockets.
    let p = polar(15.0, ROLLER_R);
    ai.ok("cylinder", json!({ "base": [p[0], p[1], GEARS[0] + 0.5], "axis": "z", "diameter": ROLLER, "height": 9.0, "merge": false, "name": "Roller" }));
    ai.ok("circular_pattern", json!({ "features": ["Roller"], "axis": "z", "count": 12, "name": "Rollers" }));
    mat(ai, "AISI 4140 Steel", "brushed steel");
    let rollers = ai.faces_where(|f| f["body"].as_u64().is_some_and(|b| b > 0));
    ai.look("chrome", rollers);
    props(ai, "EH-080", "Roller clutch, 12 rollers Ø5.9");
    ai.save("Roller Clutch.mendy");
}

fn shell(ai: &mut Ai) {
    ai.part();
    let [ro, ri] = SHELL_R;
    turned(ai, "Shell", &[[DISC_FACE, 14.0], [DISC_FACE, 29.0], [SHELL_Z[0], 29.0], [SHELL_Z[0], ro], [SHELL_Z[1], ro], [SHELL_Z[1], 68.0], [30.0, 68.0], [30.0, ri], [-42.0, ri], [-42.0, 12.0], [-44.0, 12.0], [-44.0, 14.0]], false);
    let b = bbox(ai);
    near(b[0][2], DISC_FACE, "shell disc face");
    near(b[1][2], SHELL_Z[1], "shell right end");
    // Spoke flanges, 18 holes each for 36 spokes, the right ones between
    // the left ones.
    turned(ai, "Left flange", &[[SHELL_Z[0], ro - 0.5], [SHELL_Z[0], 83.0], [SHELL_Z[0] + 3.0, 83.0], [SHELL_Z[0] + 3.0, ro - 0.5]], false);
    turned(ai, "Right flange", &[[30.0, ro - 0.5], [30.0, 83.0], [33.0, 83.0], [33.0, ro - 0.5]], false);
    holes_round(ai, "Left spoke hole", 79.0, 0.0, 2.6, SHELL_Z[0], 3.0, 18);
    holes_round(ai, "Right spoke hole", 79.0, 10.0, 2.6, 30.0, 3.0, 18);
    // M4 tapped holes for the cover, M5 for the brake disc.
    holes_round(ai, "Cover hole", 71.0, 22.5, 3.3, SHELL_Z[1] - 6.0, 6.0, 8);
    holes_round(ai, "Disc hole", 22.0, 0.0, 4.2, DISC_FACE, 8.0, 6);
    ai.ok("fillet", json!({ "edges": [[0.0, -83.0, SHELL_Z[0]], [0.0, -83.0, SHELL_Z[0] + 3.0], [0.0, -83.0, 30.0], [0.0, -83.0, 33.0]], "radius": 1.0, "name": "Flange edges" }));
    mat(ai, "A356-T6 Cast Aluminum", "powder coat black");
    props(ai, "EH-090", "Hub shell, 36 spoke holes, 6-bolt disc mount");
    ai.save("Shell.mendy");
}

fn cover(ai: &mut Ai) {
    ai.part();
    let z = SHELL_Z[1];
    turned(ai, "Cover", &[[z, 12.0], [z, SHELL_R[0]], [z + 4.0, SHELL_R[0]], [z + 4.0, 22.0], [z + 12.0, 22.0], [z + 12.0, 14.0], [z + 4.0, 14.0], [z + 4.0, 12.0]], false);
    holes_round(ai, "Screw hole", 71.0, 22.5, 4.5, z, 4.0, 8);
    ai.ok("fillet", json!({ "edges": [[0.0, -SHELL_R[0], z + 4.0]], "radius": 0.5, "name": "Rim" }));
    mat(ai, "A356-T6 Cast Aluminum", "powder coat black");
    props(ai, "EH-100", "Side cover with bearing seat");
    ai.save("Cover.mendy");
}

fn brake_disc(ai: &mut Ai) {
    ai.part();
    let z = DISC_FACE - 1.8;
    slab(ai, "Disc", z, 1.8, vec![circle([0.0, 0.0], 160.0), circle([0.0, 0.0], 34.0)], false);
    holes_round(ai, "Bolt hole", 22.0, 0.0, 5.3, z, 1.8, 6);
    holes_round(ai, "Window", 47.0, 30.0, 16.0, z, 1.8, 6);
    holes_round(ai, "Vent", 72.0, 0.0, 5.0, z, 1.8, 24);
    mat(ai, "AISI 304 Stainless", "brushed steel");
    props(ai, "EH-110", "Brake disc 160 mm, ISO 6-bolt");
    ai.save("Brake Disc.mendy");
}

fn spacer(ai: &mut Ai, name: &str, number: &str, z: [f64; 2]) {
    ai.part();
    turned(ai, "Spacer", &[[z[0], 6.05], [z[0], 9.0], [z[1], 9.0], [z[1], 6.05]], false);
    mat(ai, "6061 Aluminum", "anodized black aluminum");
    props(ai, number, &format!("{name}, Ø18 x Ø12.1 x {}", z[1] - z[0]));
    ai.save(&format!("{name}.mendy"));
}

fn locknut(ai: &mut Ai, name: &str, z: f64) {
    ai.part();
    let corners = 17.0 / 30f64.to_radians().cos();
    slab(ai, "Hex", z, 5.0, vec![json!({ "type": "polygon", "center": [0.0, 0.0], "diameter": corners, "sides": 6 }), circle([0.0, 0.0], 12.0)], false);
    mat(ai, "Alloy Steel", "galvanized steel");
    props(ai, "EH-130", "Locknut M12x1, 17 across flats");
    ai.save(&format!("{name}.mendy"));
}

// ---------------------------------------------------------------- assembly

/// insert_hardware, said when it is refused, and its components.
fn hardware(ai: &mut Ai, args: Value) -> Vec<String> {
    let v = super::perform(&mut ai.0, &mut ai.1, "insert_hardware", &args);
    if v.get("isError").is_some() {
        eprintln!("insert_hardware {args}: {v}");
        return vec![];
    }
    let v: Value = serde_json::from_str(v["content"][0]["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null);
    v["components"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let mut a = Asm(ai);
    a.put("Axle", [0.0; 3], 0.0, true);
    for p in ["Stator Carrier", "Stator", "Planet Carrier", "Left Spacer", "Right Spacer", "Left Locknut", "Right Locknut", "Rotor", "Ring Gear", "Roller Clutch", "Shell", "Cover", "Brake Disc"] {
        a.put(p, [0.0; 3], 0.0, false);
    }
    for d in PLANETS {
        let p = polar(d, ORBIT);
        a.put("Planet Gear", [p[0], p[1], 0.0], 0.0, false);
    }
    // Held with the axle.
    for p in ["Stator Carrier<1>", "Planet Carrier<1>", "Left Spacer<1>", "Right Spacer<1>", "Left Locknut<1>", "Right Locknut<1>"] {
        a.lock(p, "Axle<1>");
    }
    a.lock("Stator<1>", "Stator Carrier<1>");
    // Turning about the axle: the rotor, the ring, the shell.
    let axle = a.round("Axle<1>", 6.0, [0.0, -6.0, 20.0]);
    for (c, r, at) in [("Rotor<1>", 62.0, [0.0, -62.0, -20.0]), ("Ring Gear<1>", RING_OD / 2.0, [0.0, -RING_OD / 2.0, 13.0]), ("Shell<1>", SHELL_R[0], [0.0, -SHELL_R[0], 0.0])] {
        let f = a.round(c, r, at);
        a.mate("concentric", face(f), face(axle.clone()));
        a.mate("coincident", front(c), front("Axle<1>"));
    }
    // The clutch engaged: ring, clutch and shell turn as one.
    a.lock("Roller Clutch<1>", "Shell<1>");
    a.lock("Ring Gear<1>", "Roller Clutch<1>");
    a.lock("Cover<1>", "Shell<1>");
    a.lock("Brake Disc<1>", "Shell<1>");
    // The planets on their pins, meshing with the sun and the ring.
    let sun = a.round("Rotor<1>", 62.0, [0.0, -62.0, -20.0]);
    let ring = a.round("Ring Gear<1>", RING_OD / 2.0, [0.0, -RING_OD / 2.0, 13.0]);
    for (k, d) in PLANETS.iter().enumerate() {
        let p = polar(*d, ORBIT);
        let name = format!("Planet Gear<{}>", k + 1);
        let bore = a.round(&name, 4.1, [p[0], p[1] - 4.1, 13.0]);
        let pin = a.round("Planet Carrier<1>", 4.0, [p[0], p[1] - 4.0, 18.5]);
        a.mate("concentric", face(bore.clone()), face(pin));
        a.mate("coincident", front(&name), front("Axle<1>"));
        a.0.ok("add_mate", json!({ "kind": "gear", "a": face(sun.clone()), "b": face(bore.clone()), "ratio": [SUN, PLANET] }));
        a.0.ok("add_mate", json!({ "kind": "gear", "a": face(bore), "b": face(ring.clone()), "ratio": [PLANET, RING], "flip": true }));
    }
    // Bearings: 6001 (12 x 28 x 8) in the shell, the rotor and the cover.
    let mut bearings = vec![];
    for (hole, from) in [([0.0, -14.0, -48.0], [0.0, 0.0, -1.0]), ([0.0, -14.0, 0.0], [0.0, 0.0, -1.0]), ([0.0, -14.0, 44.0], [0.0, 0.0, 1.0])] {
        bearings.extend(hardware(ai, json!({ "kind": "deep groove ball bearing", "size": "6001", "hole": hole, "from": from })));
    }
    eprintln!("bearings: {bearings:?}");
    // Screws: M4 button heads for the cover, M5 for the disc.
    let mut screws = vec![];
    for k in 0..8 {
        let p = polar(22.5 + 45.0 * k as f64, 71.0);
        screws.extend(hardware(ai, json!({ "kind": "button head screw", "size": "M4", "hole": [p[0], p[1], SHELL_Z[1] + 4.0], "from": [0.0, 0.0, 1.0] })));
    }
    for k in 0..6 {
        let p = polar(60.0 * k as f64, 22.0);
        screws.extend(hardware(ai, json!({ "kind": "button head screw", "size": "M5", "hole": [p[0], p[1], DISC_FACE - 1.8], "from": [0.0, 0.0, -1.0] })));
    }
    eprintln!("screws: {}", screws.len());
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    report_overlaps(ai, "at the start");
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("mass {} g, centre {}", m["mass_g"], m["center_of_mass"]);
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("E-Bike Hub Motor.mendyasm");
}

/// A component's turn about Z, in degrees, from the pose run_motion gives.
fn turn_of(t: &Value, name: &str) -> f64 {
    let c = t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == name)).cloned().unwrap_or(Value::Null);
    (2.0 * c["rotation"][2].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees()
}

fn motion(ai: &mut Ai) {
    let mut a = Asm(ai);
    let bell = a.round("Rotor<1>", 62.0, [0.0, -62.0, -20.0]);
    // 60 RPM in for 8 s: eight turns of the rotor, two of the wheel.
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": bell }, "profile": "constant", "value": RPM }));
    // Every quarter second: 90° of the rotor, less than half a turn, so that
    // the turns can be counted on.
    let times: Vec<f64> = (0..=32).map(|i| i as f64 * 0.25).collect();
    let m = ai.ok("run_motion", json!({ "duration": 8, "fps": 30, "times": times }));
    assert!(m["stopped"].is_null(), "{m}");
    let wrap = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
    let names = ["Rotor<1>", "Shell<1>", "Planet Gear<1>"];
    let mut last = [0.0; 3];
    let mut total = [0.0; 3];
    let mut worst: f64 = 0.0;
    for t in m["at"].as_array().into_iter().flatten() {
        for (i, n) in names.iter().enumerate() {
            let now = turn_of(t, n);
            total[i] += wrap(now - last[i]);
            last[i] = now;
        }
        worst = worst.max((total[1] + total[0] / 4.0).abs());
        eprintln!("t {:>4}: rotor {:8.1}°, shell {:7.1}°, planet 1 {:7.1}°", t["time"], total[0], total[1], total[2]);
    }
    eprintln!("shell off -1/4 of the rotor by at most {worst:.3}°");
    for t in [1.3, 4.7] {
        ai.ok("run_motion", json!({ "duration": 8, "fps": 30, "times": [], "show_at": t }));
        report_overlaps(ai, &format!("at {t} s"));
    }
    ai.ok("run_motion", json!({ "duration": 8, "fps": 30, "times": [] }));
    ai.save("E-Bike Hub Motor.mendyasm");
    // For the film: the cover, its screws and the disc out of the way, the
    // shell seen through.
    let names = Asm(ai).names();
    for n in names.iter().filter(|n| n.starts_with("Cover") || n.contains("M4")) {
        ai.ok("move_component", json!({ "component": n, "hidden": true }));
    }
    ai.ok("move_component", json!({ "component": "Shell<1>", "transparent": true }));
    ai.save("E-Bike Hub Motor Motion.mendyasm");
}

// ---------------------------------------------------------------- drawing

const NOTES: &str = "NOTES\n1. All dimensions in millimetres.\n2. Rear hub, 20 in wheel, 135 mm dropouts,\n   axle M12 with 10 mm flats.\n3. Motor: outer rotor, 18 slots / 20 poles, 36 V.\n4. Planetary 24 / 36 / 96, m1, 20 deg; carrier\n   held: 4 : 1, ring turns against the rotor.\n5. Roller clutch drives the shell; it freewheels\n   when coasting.\n6. Bearings 6001-2RS x 3; disc 160 mm, ISO 6-bolt.\n7. Spokes 36 x 2.6 mm.";

fn drawings(ai: &mut Ai) {
    let f = ai.file("E-Bike Hub Motor.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "E-BIKE GEARED HUB MOTOR", "number": "EH-000", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "See BOM", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Assembly", "scale": [1, 2], "title_block": tb }));
    let fr = view(ai, json!({ "kind": "front", "at": [70, 205] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 0], "cut": "vertical", "at": [165, 205], "label": "A" }));
    view(ai, json!({ "kind": "exploded", "at": [310, 200], "scale": [1, 3], "explode": 0.6, "style": "shaded_edges" }));
    let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    eprintln!("drawing: {}", d["drawing"]);
    note(ai, NOTES, [262.0, 132.0], 2.5);
    ai.save("E-Bike Hub Motor.mendydrw");
    pdf(ai, "E-Bike Hub Motor");
}

// ---------------------------------------------------------------- the test

#[test]
#[ignore]
fn ebike_hub() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_EBIKE").expect("MENDY_EBIKE=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Axle", Box::new(axle)),
        ("Stator Carrier", Box::new(stator_carrier)),
        ("Stator", Box::new(stator)),
        ("Rotor", Box::new(rotor)),
        ("Planet Gear", Box::new(planet_gear)),
        ("Planet Carrier", Box::new(planet_carrier)),
        ("Ring Gear", Box::new(ring_gear)),
        ("Roller Clutch", Box::new(roller_clutch)),
        ("Shell", Box::new(shell)),
        ("Cover", Box::new(cover)),
        ("Brake Disc", Box::new(brake_disc)),
        ("Left Spacer", Box::new(|ai: &mut Ai| spacer(ai, "Left Spacer", "EH-120", [-OLD + 5.0, -52.0]))),
        ("Right Spacer", Box::new(|ai: &mut Ai| spacer(ai, "Right Spacer", "EH-121", [48.0, OLD - 5.0]))),
        ("Left Locknut", Box::new(|ai: &mut Ai| locknut(ai, "Left Locknut", -OLD))),
        ("Right Locknut", Box::new(|ai: &mut Ai| locknut(ai, "Right Locknut", OLD - 5.0))),
    ];
    for (name, make) in parts {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|n| n == name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        snap(&mut ai, name, "isometric");
        let m = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {:.1} s, {} g", t.elapsed().as_secs_f64(), m["mass_g"]);
    }
    if std::env::var("MENDY_NO_ASSEMBLY").is_err() {
        let t = std::time::Instant::now();
        assemble(&mut ai);
        snap(&mut ai, "E-Bike Hub Motor", "isometric");
        motion(&mut ai);
        snap(&mut ai, "E-Bike Hub Motor Motion", "isometric");
        eprintln!("assembly and motion: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(&mut ai);
    }
}
