//! A planetary gear set after a tutorial drawing (ring 60, three planets
//! 24, sun 12; module 1, 20°, face width 10), made with the AI's own
//! commands: the parts, the assembly with gear mates, a motion study and a
//! drawing with the bill of materials and the gear table.
//!
//! The ring is held, the sun is the input, the carrier the output: it turns
//! 12 / (12 + 60) = 1/6 as fast as the sun, the same way; each planet turns
//! a quarter as fast as the sun, the other way, about its own axis.
//!
//! Layout: the axis is Z, the gears from z 0 to 10, the sun's shaft out the
//! back (−Z), the carrier in front, its shaft out the front (+Z). The
//! planets stand at 90°, 210° and 330°, 18 mm out (the centre distance
//! m (12 + 24) / 2). Each planet's axle runs in a hole of the carrier on a
//! shoulder 0.1 longer than the plate is thick, held by an ISO 7040 M3
//! nylon insert lock nut that bears on the shoulder, not on the plate.
//!
//! `MENDY_PLANETARY=<folder> cargo test -p mendy-cad --lib planetary_gear -- --ignored --nocapture`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none;
//! MENDY_NO_ASSEMBLY, MENDY_NO_DRAWINGS.)

use std::f64::consts::PI;

use serde_json::{Value, json};

use super::rotary::{Asm, face, front, mat, note, pdf, props, report_overlaps, slab, snap, view};
use super::showcase::{Ai, circle, closed, cyl, v3};
use crate::state::Cad;

const M: f64 = 1.0;
const PRESSURE: f64 = 20.0;
/// Each flank this much thinner (a space this much wider): backlash.
const THIN: f64 = 0.04;
const SUN: usize = 12;
const PLANET: usize = 24;
const RING: usize = 60;
const FACE: f64 = 10.0;
/// Sun to planet, centre to centre.
const ORBIT: f64 = M * (SUN + PLANET) as f64 / 2.0;
const PLANETS: [f64; 3] = [90.0, 210.0, 330.0];
/// The ring's outside.
const RING_OD: f64 = 65.0;
/// The carrier plate, along Z.
const PLATE: [f64; 2] = [32.5, 36.0];
/// The planet's axle: Ø5 from the gear to the plate, a Ø4 shoulder through
/// it, an M3 end for the nut.
const AXLE: f64 = 5.0;
const SHOULDER: (f64, f64) = (4.0, 3.6);
const THREAD: f64 = 3.0;
const PLANET_END: f64 = 40.0;
/// The carrier's holes for the shoulders.
const HOLE: f64 = 4.1;
/// Sun input speed in the film, RPM.
const RPM: f64 = 30.0;

// ---------------------------------------------------------------- geometry

fn inv(rb: f64, r: f64) -> f64 {
    let a = (rb / r).min(1.0).acos();
    a.tan() - a
}

fn at(c: [f64; 2], r: f64, a: f64) -> [f64; 2] {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

fn polar(deg: f64, r: f64) -> [f64; 2] {
    at([0.0, 0.0], r, deg.to_radians())
}

/// A spur gear of `z` teeth about `c`, a tooth's middle at `phase` degrees:
/// involute flanks from the base circle, radial below it (the sun's 12
/// teeth reach below it), each flank THIN thinner.
pub(super) fn gear_outline(c: [f64; 2], z: usize, phase: f64) -> Vec<[f64; 2]> {
    let zf = z as f64;
    let rp = M * zf / 2.0;
    let rb = rp * PRESSURE.to_radians().cos();
    let (ra, rf) = (rp + M, rp - 1.25 * M);
    let psi = PI / (2.0 * zf) - THIN / rp + inv(rb, rp);
    let half = |r: f64| psi - inv(rb, r.max(rb));
    let r0 = rb.max(rf);
    let steps = 6;
    let flank: Vec<f64> = (0..=steps).map(|i| r0 + (ra - r0) * i as f64 / steps as f64).collect();
    let mut out = vec![];
    for k in 0..z {
        let m = (phase + 360.0 * k as f64 / zf).to_radians();
        out.push(at(c, rf, m - half(rf)));
        for r in &flank {
            out.push(at(c, *r, m - half(*r)));
        }
        out.push(at(c, ra, m));
        for r in flank.iter().rev() {
            out.push(at(c, *r, m + half(*r)));
        }
        out.push(at(c, rf, m + half(rf)));
        out.push(at(c, rf, m + PI / zf));
    }
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4);
    out
}

/// The inside of an internal gear of `z` teeth: its spaces are shaped as
/// the teeth of a spur gear (involute, narrowing outwards), THIN wider each
/// side; the middle of a tooth at `phase` degrees. Tips on the circle
/// m (z − 2), roots on m (z + 2.5).
pub(super) fn ring_outline(z: usize, phase: f64) -> Vec<[f64; 2]> {
    let zf = z as f64;
    let rp = M * zf / 2.0;
    let rb = rp * PRESSURE.to_radians().cos();
    let (ri, ro) = (rp - M, rp + 1.25 * M);
    let psi = PI / (2.0 * zf) + THIN / rp + inv(rb, rp);
    let half = |r: f64| psi - inv(rb, r.max(rb));
    let steps = 5;
    let flank: Vec<f64> = (0..=steps).map(|i| ri + (ro - ri) * i as f64 / steps as f64).collect();
    let c = [0.0, 0.0];
    let mut out = vec![];
    for k in 0..z {
        // A space, between this tooth and the next.
        let s = (phase + 360.0 * (k as f64 + 0.5) / zf).to_radians();
        for r in &flank {
            out.push(at(c, *r, s - half(*r)));
        }
        out.push(at(c, ro, s));
        for r in flank.iter().rev() {
            out.push(at(c, *r, s + half(*r)));
        }
        // The next tooth's tip.
        out.push(at(c, ri, s + PI / zf));
    }
    out
}

const LOBE: f64 = 7.5;
const HOLLOW: f64 = 20.0;

/// How far out a hollow's centre is: on the bisector between two lobes,
/// LOBE + HOLLOW from each.
fn hollow_reach() -> f64 {
    let (r, k) = (ORBIT, LOBE + HOLLOW);
    let c = 60f64.to_radians().cos();
    r * c + (k * k - r * r * (1.0 - c * c)).sqrt()
}

/// The carrier plate: three lobes of R7.5 round the holes, joined by R20
/// hollows, as arcs.
fn carrier_outline() -> Vec<Value> {
    let (lobe, hollow, reach) = (LOBE, HOLLOW, hollow_reach());
    let lobes: Vec<[f64; 2]> = PLANETS.iter().map(|d| polar(*d, ORBIT)).collect();
    let hollows: Vec<[f64; 2]> = PLANETS.iter().map(|d| polar(d + 60.0, reach)).collect();
    let toward = |from: [f64; 2], to: [f64; 2], r: f64| {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let l = dx.hypot(dy);
        [from[0] + dx / l * r, from[1] + dy / l * r]
    };
    let mut out = vec![];
    for i in 0..3 {
        let (l, h_before, h_after) = (lobes[i], hollows[(i + 2) % 3], hollows[i]);
        // Round the lobe, counterclockwise from the hollow before it.
        let (a, b) = (toward(l, h_before, lobe), toward(l, h_after, lobe));
        out.push(json!({ "type": "arc", "center": l, "start": a, "end": b }));
        // The hollow, from this lobe to the next: clockwise about its centre,
        // so given the other way round.
        let next = lobes[(i + 1) % 3];
        let (p, q) = (toward(h_after, l, hollow), toward(h_after, next, hollow));
        out.push(json!({ "type": "arc", "center": h_after, "start": q, "end": p }));
    }
    out
}

/// A keyway as in the drawing: R0.75 ends, 5 between them, 0.5 deep, its
/// near end 2.75 from the shaft's end at `end` (along Z, `dir` outwards).
fn keyway(ai: &mut Ai, name: &str, end: f64, dir: f64) {
    // On a plane square to X, 0.5 inside the Ø5 shaft; Right Plane's
    // sketch X runs along −Z.
    ai.ok("reference_plane", json!({ "base": "right", "offset": AXLE / 2.0 - 0.5, "name": format!("{name} plane") }));
    let (a, b) = (end - dir * 2.75, end - dir * 7.75);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "name": format!("{name} sketch"), "entities": [{ "type": "slot", "from": [-a, 0.0], "to": [-b, 0.0], "width": 1.5 }] }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "cut": true, "end": "through_all", "reverse": true, "name": name }));
}

// ---------------------------------------------------------------- parts

fn ring_gear(ai: &mut Ai) {
    ai.part();
    slab(ai, "Ring", 0.0, FACE, vec![circle([0.0, 0.0], RING_OD), closed(&ring_outline(RING, 90.0))], false);
    let r = RING_OD / 2.0;
    ai.ok("fillet", json!({ "edges": [[0.0, -r, 0.0], [0.0, -r, FACE]], "radius": 0.25, "name": "Outer edges" }));
    mat(ai, "AISI 1020 Steel", "red high gloss plastic");
    props(ai, "PG-003", "Ring gear, 60 teeth m1, 20 deg, internal");
    ai.save("Ring Gear.mendy");
}

fn sun_gear(ai: &mut Ai) {
    ai.part();
    slab(ai, "Gear", 0.0, FACE, vec![closed(&gear_outline([0.0, 0.0], SUN, 90.0))], false);
    cyl(ai, "Shaft", [0.0, 0.0, -30.0], "z", AXLE, 30.0, false);
    cyl(ai, "Collar", [0.0, 0.0, -20.0], "z", 8.0, 1.5, false);
    // The front: a Ø7.5 recess 1 deep and a Ø3 centre.
    cyl(ai, "Recess", [0.0, 0.0, FACE - 1.0], "z", 7.5, 1.0, true);
    cyl(ai, "Centre", [0.0, 0.0, FACE - 4.0], "z", 3.0, 3.0, true);
    ai.ok("chamfer", json!({ "edges": [[0.0, -AXLE / 2.0, -30.0]], "distance": 0.5, "name": "End chamfer" }));
    keyway(ai, "Keyway", -30.0, -1.0);
    mat(ai, "AISI 1020 Steel", "yellow high gloss plastic");
    props(ai, "PG-002", "Sun gear, 12 teeth m1, 20 deg, with Ø5 input shaft");
    ai.save("Sun Gear.mendy");
}

fn planet_gear(ai: &mut Ai) {
    ai.part();
    // A tooth's middle at 7.5°: at each of the three places its gap faces
    // the sun's tooth and the ring's.
    slab(ai, "Gear", 0.0, FACE, vec![closed(&gear_outline([0.0, 0.0], PLANET, 180.0 / PLANET as f64))], false);
    // Hub style B: a web, recessed 1 each side between Ø7.5 and Ø18.75.
    let web = vec![circle([0.0, 0.0], 18.75), circle([0.0, 0.0], 7.5)];
    slab(ai, "Front recess", FACE - 1.0, 1.0, web.clone(), true);
    slab(ai, "Back recess", 0.0, 1.0, web, true);
    cyl(ai, "Axle", [0.0, 0.0, FACE - 1.0], "z", AXLE, PLATE[0] - FACE + 1.0, false);
    cyl(ai, "Shoulder", [0.0, 0.0, PLATE[0]], "z", SHOULDER.0, SHOULDER.1, false);
    let thread_from = PLATE[0] + SHOULDER.1;
    cyl(ai, "Thread M3", [0.0, 0.0, thread_from], "z", THREAD, PLANET_END - thread_from, false);
    mat(ai, "AISI 1020 Steel", "blue high gloss plastic");
    props(ai, "PG-004", "Planet gear, 24 teeth m1, 20 deg, with axle");
    ai.save("Planet Gear.mendy");
}

fn carrier(ai: &mut Ai) {
    ai.part();
    let mut shapes = carrier_outline();
    shapes.extend(PLANETS.iter().map(|d| circle(polar(*d, ORBIT), HOLE)));
    slab(ai, "Plate", PLATE[0], PLATE[1] - PLATE[0], shapes, false);
    let end = PLATE[1] + 50.0;
    cyl(ai, "Shaft", [0.0, 0.0, PLATE[1]], "z", AXLE, 50.0, false);
    cyl(ai, "Collar", [0.0, 0.0, end - 11.5], "z", 8.0, 1.5, false);
    // The plate's rim, both sides: a point on each lobe and each hollow.
    let mut rim = vec![];
    for d in PLANETS {
        let lobe = polar(d, ORBIT + LOBE);
        let hollow = polar(d + 60.0, hollow_reach() - HOLLOW);
        for z in PLATE {
            rim.push(json!([lobe[0], lobe[1], z]));
            rim.push(json!([hollow[0], hollow[1], z]));
        }
    }
    ai.ok("fillet", json!({ "edges": rim, "radius": 0.5, "name": "Rim" }));
    ai.ok("fillet", json!({ "edges": [[0.0, -4.0, end - 10.0]], "radius": 0.2, "name": "Collar edge" }));
    ai.ok("chamfer", json!({ "edges": [[0.0, -AXLE / 2.0, end]], "distance": 0.5, "name": "End chamfer" }));
    keyway(ai, "Keyway", end, 1.0);
    mat(ai, "AISI 1020 Steel", "green high gloss plastic");
    props(ai, "PG-001", "Planet carrier with Ø5 output shaft");
    ai.save("Carrier.mendy");
}

/// ISO 7040 M3: hex 5.5 across flats, 4.5 high with the nylon collar.
fn lock_nut(ai: &mut Ai) {
    ai.part();
    let corners = 5.5 / 30f64.to_radians().cos();
    slab(ai, "Hex", 0.0, 3.0, vec![json!({ "type": "polygon", "center": [0.0, 0.0], "diameter": corners, "sides": 6 }), circle([0.0, 0.0], THREAD)], false);
    slab(ai, "Collar", 3.0, 1.5, vec![circle([0.0, 0.0], 5.2), circle([0.0, 0.0], THREAD)], false);
    mat(ai, "Alloy Steel", "polished steel");
    let collar = ai.faces_where(|f| v3(&f["center"])[2] > 3.05);
    ai.look("white high gloss plastic", collar);
    props(ai, "ISO 7040-M3", "Prevailing torque hexagon nut, nylon insert, M3, class 8");
    ai.save("ISO 7040-M3.mendy");
}

// ---------------------------------------------------------------- assembly

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let mut a = Asm(ai);
    a.put("Ring Gear", [0.0; 3], 0.0, true);
    a.put("Sun Gear", [0.0; 3], 0.0, false);
    a.put("Carrier", [0.0; 3], 0.0, false);
    for d in PLANETS {
        let p = polar(d, ORBIT);
        a.put("Planet Gear", [p[0], p[1], 0.0], 0.0, false);
    }
    for d in PLANETS {
        let p = polar(d, ORBIT);
        a.put("ISO 7040-M3", [p[0], p[1], PLATE[0] + SHOULDER.1], 0.0, false);
    }
    let ring = a.round("Ring Gear<1>", RING_OD / 2.0, [0.0, -RING_OD / 2.0, 5.0]);
    let sun = a.round("Sun Gear<1>", AXLE / 2.0, [0.0, -AXLE / 2.0, -10.0]);
    let shaft = a.round("Carrier<1>", AXLE / 2.0, [0.0, -AXLE / 2.0, 60.0]);
    a.mate("concentric", face(sun.clone()), face(ring.clone()));
    a.mate("coincident", front("Sun Gear<1>"), json!({ "plane": "front" }));
    a.mate("concentric", face(shaft), face(ring.clone()));
    a.mate("coincident", front("Carrier<1>"), json!({ "plane": "front" }));
    for (k, d) in PLANETS.iter().enumerate() {
        let p = polar(*d, ORBIT);
        let name = format!("Planet Gear<{}>", k + 1);
        let near = |r: f64, z: f64| [p[0], p[1] - r, z];
        let (shoulder, hole) = (a.round(&name, SHOULDER.0 / 2.0, near(SHOULDER.0 / 2.0, 34.0)), a.round("Carrier<1>", HOLE / 2.0, near(HOLE / 2.0, 34.0)));
        a.mate("concentric", face(shoulder), face(hole));
        a.mate("coincident", front(&name), json!({ "plane": "front" }));
        a.lock(&format!("ISO 7040-M3<{}>", k + 1), &name);
        // The teeth: the sun's 12 roll on the planet's 24 (the other way
        // round), the planet's 24 inside the ring's 60 (the same way).
        let axle = a.round(&name, AXLE / 2.0, near(AXLE / 2.0, 20.0));
        a.0.ok("add_mate", json!({ "kind": "gear", "a": face(sun.clone()), "b": face(axle.clone()), "ratio": [SUN, PLANET] }));
        a.0.ok("add_mate", json!({ "kind": "gear", "a": face(axle), "b": face(ring.clone()), "ratio": [PLANET, RING], "flip": true }));
    }
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    report_overlaps(ai, "at the start");
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Planetary Gear.mendyasm");
}

/// A component's turn about Z, in degrees, from the pose run_motion gives.
fn turn_of(t: &Value, name: &str) -> f64 {
    let c = t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == name)).cloned().unwrap_or(Value::Null);
    (2.0 * c["rotation"][2].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees()
}

fn motion(ai: &mut Ai) {
    let mut a = Asm(ai);
    let sun = a.round("Sun Gear<1>", AXLE / 2.0, [0.0, -AXLE / 2.0, -10.0]);
    // 30 RPM in for 12 s: six turns of the sun, one of the carrier.
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": sun }, "profile": "constant", "value": RPM }));
    let times: Vec<f64> = (0..=24).map(|i| i as f64 * 0.5).collect();
    let m = ai.ok("run_motion", json!({ "duration": 12, "fps": 30, "times": times }));
    assert!(m["stopped"].is_null(), "{m}");
    // Counted on from step to step, so that whole turns add up.
    let wrap = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
    let names = ["Sun Gear<1>", "Carrier<1>", "Planet Gear<1>", "Planet Gear<2>", "Planet Gear<3>"];
    let mut last = [0.0; 5];
    let mut total = [0.0; 5];
    let (mut worst_carrier, mut worst_planet): (f64, f64) = (0.0, 0.0);
    for t in m["at"].as_array().into_iter().flatten() {
        for (i, n) in names.iter().enumerate() {
            let now = turn_of(t, n);
            total[i] += wrap(now - last[i]);
            last[i] = now;
        }
        worst_carrier = worst_carrier.max((total[1] - total[0] / 6.0).abs());
        for p in 2..5 {
            worst_planet = worst_planet.max((total[p] + total[0] / 4.0).abs());
        }
        eprintln!("t {:>4}: sun {:8.1}°, carrier {:7.1}°, planets {:7.1}° {:7.1}° {:7.1}°", t["time"], total[0], total[1], total[2], total[3], total[4]);
    }
    eprintln!("carrier off 1/6 of the sun by at most {worst_carrier:.3}°, planets off -1/4 by at most {worst_planet:.3}°");
    for t in [1.0, 3.3, 7.7, 11.0] {
        ai.ok("run_motion", json!({ "duration": 12, "fps": 30, "times": [], "show_at": t }));
        report_overlaps(ai, &format!("at {t} s"));
    }
    ai.ok("run_motion", json!({ "duration": 12, "fps": 30, "times": [] }));
    ai.save("Planetary Gear.mendyasm");
}

// ---------------------------------------------------------------- drawing

/// The gear table, a column a note so that the rows line up.
const GEAR_TABLE: [&str; 4] = [
    "SPUR & RING GEAR TABLE\nModule\nNumber of teeth\nPressure angle\nFace width\nPitch circle diameter\nTip circle diameter\nRoot circle diameter\nBacklash per flank",
    "RING\n1\n60\n20 deg\n10\n60\n58 (inside)\n62.5\n0.04",
    "PLANET\n1\n24\n20 deg\n10\n24\n26\n21.5\n0.04",
    "SUN\n1\n12\n20 deg\n10\n12\n14\n9.5\n0.04",
];

const NOTES: &str = "NOTES\n1. All dimensions in millimetres.\n2. Gears to the gear table; involute, profile shift 0.\n3. Ring held; sun input, carrier output: ratio 6 : 1, same sense.\n4. Planets turn -1/4 of the sun's speed about their axles.\n5. Planet shoulders 0.1 proud of the carrier: lock nuts\n   bear on the shoulders, the planets turn free.\n6. Break sharp edges 0.2 unless shown.";

fn drawings(ai: &mut Ai) {
    let f = ai.file("Planetary Gear.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "PLANETARY GEAR ASSEMBLY", "number": "PG-000", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "AISI 1020 Steel", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Assembly", "scale": [1, 1], "title_block": tb }));
    let fr = view(ai, json!({ "kind": "front", "at": [75, 200] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 5], "cut": "vertical", "at": [190, 200], "label": "A" }));
    view(ai, json!({ "kind": "isometric", "at": [330, 195], "scale": [1, 1], "style": "shaded_edges" }));
    let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    eprintln!("drawing: {}", d["drawing"]);
    for (text, x) in GEAR_TABLE.iter().zip([20.0, 90.0, 118.0, 140.0]) {
        note(ai, text, [x, 105.0], 2.5);
    }
    note(ai, NOTES, [200.0, 105.0], 2.5);
    ai.save("Planetary Gear.mendydrw");
    pdf(ai, "Planetary Gear");
}

// ---------------------------------------------------------------- the test

#[test]
#[ignore]
fn planetary_gear() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_PLANETARY").expect("MENDY_PLANETARY=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, fn(&mut Ai))> = vec![("Ring Gear", ring_gear), ("Sun Gear", sun_gear), ("Planet Gear", planet_gear), ("Carrier", carrier), ("ISO 7040-M3", lock_nut)];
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
        let t = std::time::Instant::now();
        assemble(&mut ai);
        motion(&mut ai);
        snap(&mut ai, "Planetary Gear", "isometric");
        eprintln!("assembly and motion: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(&mut ai);
    }
}
