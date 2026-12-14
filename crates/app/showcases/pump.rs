//! A cast pump body after a tutorial drawing: one part and its drawing, no
//! assembly, to test the part tools and the drawing on another real sheet.
//!
//! Axes: X right, Y up, Z towards the front (the face with the Ø40 H8 bore
//! at z 0, the back at z −56). Read from the drawing:
//!
//! - The body, z −34..0: round the bore, three lobes R7 on Ø55 at 30°, 150°
//!   and 270° (3 x M6 ↓13, drill Ø5 ↓16, in the front), two port bosses
//!   Ø28 at (±29, −30) joined by R6, and up to the mounting plate's lugs R8
//!   at (±30, 66) with an R27 between them. Above y 26 only the plate stays
//!   (z −34..−24, 10 thick): 2 x Ø8 in the lugs, Ø16 K7 at (−8, 42). The
//!   flat at y 26 has an M5 into the bore, 10 from the front.
//! - The port bosses end 2 short of the front: Ø12 through, G3/8 12 deep
//!   (drawn as the Ø14.95 core of the thread).
//! - Behind the plate: a hub Ø32 (z −49..−34) and a flange Ø44, 7 thick,
//!   with three lobes R5 on Ø38 (top, and 120° apart), 3 x Ø5 through.
//! - The bore: Ø40 H8 20 deep from the front, Ø12 F7 through, Ø22 H8 15
//!   deep from the back.
//! - Fillets R2 and chamfers C1 where the drawing leaves them.
//!
//! `MENDY_PUMP=<folder> cargo test -p mendy-cad --lib pump_body -- --ignored --nocapture`
//! (MENDY_NO_DRAWINGS leaves the drawing out.)

use serde_json::{Value, json};

use super::rotary::{note, pdf, snap, view, volume};
use super::showcase::Ai;
use crate::state::Cad;

const FRONT: f64 = 0.0;
const PLATE: [f64; 2] = [-34.0, -24.0];
const BACK: f64 = -56.0;
const HUB: (f64, f64) = (32.0, -49.0);
const FLANGE: f64 = 44.0;
const LUG: ([f64; 2], f64) = ([30.0, 66.0], 8.0);
const LOBE_R: f64 = 7.0;
const PCD: f64 = 55.0;
const BOSS: ([f64; 2], f64) = ([29.0, -30.0], 14.0);
const FLAT: f64 = 26.0;
/// The body round the bore, and the block on it up to the flat.
const CORE: f64 = 24.0;
const BLOCK: f64 = 32.0;

/// A piece of an outline: a circle it wraps round, or how it gets from one
/// such circle to the next (a concave arc round this centre, touching both,
/// or a fillet of this radius); straight lines where nothing is given.
#[derive(Clone, Copy)]
enum Step {
    Round([f64; 2], f64),
    Fillet(f64),
    Concave([f64; 2]),
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: [f64; 2], b: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
fn len(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: [f64; 2]) -> [f64; 2] {
    let l = len(a);
    [a[0] / l, a[1] / l]
}

/// The outline round `steps` (circles counterclockwise, the part on the
/// left), as sketch lines and arcs.
fn outline(steps: &[Step]) -> Vec<Value> {
    let rounds: Vec<(usize, [f64; 2], f64)> = steps.iter().enumerate().filter_map(|(i, s)| if let Step::Round(c, r) = s { Some((i, *c, *r)) } else { None }).collect();
    let n = rounds.len();
    // Per circle: where the outline comes in and goes out.
    let mut arrive = vec![[0.0; 2]; n];
    let mut leave = vec![[0.0; 2]; n];
    let mut out = vec![];
    for k in 0..n {
        let (i, a, ra) = rounds[k];
        let (_, b, rb) = rounds[(k + 1) % n];
        let link = steps.get(i + 1).copied().filter(|s| !matches!(s, Step::Round(..)));
        match link {
            None => {
                // The outer tangent, the part on its left.
                let d = sub(b, a);
                let l = len(d);
                let u = unit(d);
                let right = [u[1], -u[0]];
                let c = (ra - rb) / l;
                let s = (1.0 - c * c).max(0.0).sqrt();
                let nrm = [c * u[0] + s * right[0], c * u[1] + s * right[1]];
                let (p, q) = (add(a, nrm, ra), add(b, nrm, rb));
                leave[k] = p;
                arrive[(k + 1) % n] = q;
                out.push(json!({ "type": "line", "from": p, "to": q }));
            }
            Some(step) => {
                let c = match step {
                    Step::Concave(c) => c,
                    Step::Fillet(r) => {
                        // Touching both from outside, on the outer side.
                        let (r1, r2) = (ra + r, rb + r);
                        let d = sub(b, a);
                        let l = len(d);
                        let x = (r1 * r1 - r2 * r2 + l * l) / (2.0 * l);
                        let h = (r1 * r1 - x * x).max(0.0).sqrt();
                        let u = unit(d);
                        let right = [u[1], -u[0]];
                        add(add(a, u, x), right, h)
                    }
                    Step::Round(..) => unreachable!(),
                };
                let (p, q) = (add(a, unit(sub(c, a)), ra), add(b, unit(sub(c, b)), rb));
                leave[k] = p;
                arrive[(k + 1) % n] = q;
                // Counterclockwise round its own centre: from q back to p.
                out.push(json!({ "type": "arc", "center": c, "start": q, "end": p }));
            }
        }
    }
    for k in 0..n {
        let (_, c, _) = rounds[k];
        out.push(json!({ "type": "arc", "center": c, "start": arrive[k], "end": leave[k] }));
    }
    out
}

fn lobe(angle_deg: f64) -> [f64; 2] {
    let a = angle_deg.to_radians();
    [PCD / 2.0 * a.cos(), PCD / 2.0 * a.sin()]
}

/// What went wrong on the way, kept to report at the end rather than stop.
fn soft(ai: &mut Ai, found: &mut Vec<String>, tool: &str, args: Value) -> Option<Value> {
    let v = super::perform(&mut ai.0, &mut ai.1, tool, &args);
    let text = v["content"][0]["text"].as_str().unwrap_or_default().to_string();
    if v.get("isError").is_some() {
        eprintln!("FAILED {tool}: {text}");
        found.push(format!("{tool} {}: {text}", args["name"].as_str().unwrap_or_default()));
        return None;
    }
    serde_json::from_str(&text).ok()
}

#[track_caller]
fn takes(ai: &mut Ai, tool: &str, args: Value) {
    let before = volume(ai);
    let name = args["name"].as_str().unwrap_or(tool).to_string();
    ai.ok(tool, args);
    let after = volume(ai);
    eprintln!("{name}: {before:.0} → {after:.0} mm³");
    assert!(after < before - 0.5, "{name} took nothing away ({before} → {after})");
}

#[track_caller]
fn adds(ai: &mut Ai, tool: &str, args: Value) {
    let before = volume(ai);
    let name = args["name"].as_str().unwrap_or(tool).to_string();
    ai.ok(tool, args);
    let after = volume(ai);
    eprintln!("{name}: {before:.0} → {after:.0} mm³");
    assert!(after > before + 0.5, "{name} added nothing ({before} → {after})");
}

fn pump(ai: &mut Ai, found: &mut Vec<String>) {
    ai.part();
    let (lug, lr) = LUG;
    let (boss, br) = BOSS;
    let mirror = |p: [f64; 2]| [-p[0], p[1]];
    // The plate: the lugs and the port bosses, R27 between the lugs, R6
    // from the bosses to the lobe at the bottom. Counterclockwise from the
    // bottom.
    let plate = [
        Step::Round(lobe(270.0), LOBE_R),
        Step::Fillet(6.0),
        Step::Round(boss, br),
        Step::Round(lug, lr),
        Step::Concave([0.0, 84.0]),
        Step::Round(mirror(lug), lr),
        Step::Round(mirror(boss), br),
        Step::Fillet(6.0),
    ];
    ai.ok("reference_plane", json!({ "base": "front", "offset": PLATE[0], "name": "Plate Back" }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plate Back" }, "entities": outline(&plate), "name": "Plate Sketch" }));
    ai.ok("extrude", json!({ "sketch": "Plate Sketch", "depth": PLATE[1] - PLATE[0], "name": "Plate" }));
    // The body in front of it: round the bore, the three lobes R7 joined by
    // R2, and the block up to the flat.
    let core = Step::Round([0.0, 0.0], CORE);
    let front = [
        Step::Round(lobe(270.0), LOBE_R),
        Step::Fillet(2.0),
        core,
        Step::Fillet(2.0),
        Step::Round(lobe(30.0), LOBE_R),
        Step::Fillet(2.0),
        core,
        Step::Fillet(2.0),
        Step::Round(lobe(150.0), LOBE_R),
        Step::Fillet(2.0),
        core,
        Step::Fillet(2.0),
    ];
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plate Back" }, "entities": outline(&front), "name": "Body Sketch" }));
    adds(ai, "extrude", json!({ "sketch": "Body Sketch", "depth": FRONT - PLATE[0], "name": "Body" }));
    adds(ai, "box", json!({ "corner": [-BLOCK / 2.0, 0.0, PLATE[0]], "size": [BLOCK, FLAT, FRONT - PLATE[0]], "name": "Block" }));
    // The port bosses, 2 short of the front.
    for (i, x) in [boss[0], -boss[0]].iter().enumerate() {
        adds(ai, "cylinder", json!({ "base": [*x, boss[1], PLATE[0]], "axis": "z", "diameter": 2.0 * br, "height": FRONT - 2.0 - PLATE[0], "name": format!("Port Boss {}", i + 1) }));
    }
    // Behind the plate: the hub and the flange with its lobes.
    adds(ai, "cylinder", json!({ "base": [0.0, 0.0, HUB.1], "axis": "z", "diameter": HUB.0, "height": PLATE[0] - HUB.1, "name": "Hub" }));
    adds(ai, "cylinder", json!({ "base": [0.0, 0.0, BACK], "axis": "z", "diameter": FLANGE, "height": HUB.1 - BACK, "name": "Rear Flange" }));
    for (i, a) in [90.0f64, 210.0, 330.0].iter().enumerate() {
        let (s, c) = a.to_radians().sin_cos();
        adds(ai, "cylinder", json!({ "base": [19.0 * c, 19.0 * s, BACK], "axis": "z", "diameter": 10.0, "height": HUB.1 - BACK, "name": format!("Flange Lobe {}", i + 1) }));
    }
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("solid: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    assert_eq!(m["bodies"], 1);

    // The bore, front to back.
    takes(ai, "hole", json!({ "position": [0.0, 0.0, FRONT], "diameter": 40.0, "depth": 20.0, "name": "Bore 40H8" }));
    takes(ai, "cylinder", json!({ "base": [0.0, 0.0, BACK - 1.0], "axis": "z", "diameter": 12.0, "height": FRONT - BACK, "cut": true, "name": "Bore 12F7" }));
    takes(ai, "hole", json!({ "position": [0.0, 0.0, BACK], "diameter": 22.0, "depth": 15.0, "name": "Bore 22H8" }));
    // The plate's holes.
    takes(ai, "hole", json!({ "positions": [[lug[0], lug[1], PLATE[1]], [-lug[0], lug[1], PLATE[1]]], "diameter": 8.0, "name": "Lug Holes" }));
    takes(ai, "hole", json!({ "position": [-8.0, 42.0, PLATE[1]], "diameter": 16.0, "name": "Hole 16K7" }));
    // Tapped holes: M6 in the front lobes, M5 down into the bore.
    let lobes: Vec<[f64; 3]> = [30.0, 150.0, 270.0].iter().map(|a| { let p = lobe(*a); [p[0], p[1], FRONT] }).collect();
    takes(ai, "hole", json!({ "positions": lobes, "size": "M6", "tapped": true, "depth": 16.0, "thread_depth": 13.0, "name": "Front M6" }));
    takes(ai, "hole", json!({ "position": [0.0, FLAT, -10.0], "size": "M5", "tapped": true, "depth": FLAT - 20.0 + 1.0, "thread_depth": FLAT - 20.0, "name": "Top M5" }));
    // The ports: Ø12 through, the G3/8 thread's core 12 deep.
    takes(ai, "hole", json!({ "positions": [[boss[0], boss[1], FRONT - 2.0], [-boss[0], boss[1], FRONT - 2.0]], "diameter": 12.0, "kind": "counterbore", "head_diameter": 14.95, "head_depth": 12.0, "name": "Ports G3/8" }));
    // The rear flange's holes.
    let rear: Vec<[f64; 3]> = [90.0f64, 210.0, 330.0].iter().map(|a| { let (s, c) = a.to_radians().sin_cos(); [19.0 * c, 19.0 * s, BACK] }).collect();
    takes(ai, "hole", json!({ "positions": rear, "diameter": 5.0, "depth": HUB.1 - BACK + 1.0, "name": "Rear Holes" }));

    // Fillets R2 and chamfers C1 where the drawing leaves them.
    soft(ai, found, "fillet", json!({ "edges": [[0.0, FLAT, PLATE[1]]], "radius": 2, "name": "Flat Into Plate" }));
    soft(ai, found, "fillet", json!({ "edges": [[0.0, HUB.0 / 2.0, PLATE[0]]], "radius": 2, "name": "Hub Into Plate" }));
    soft(ai, found, "chamfer", json!({ "edges": [[20.0, 0.0, FRONT]], "distance": 1, "name": "Bore Chamfer" }));
    soft(ai, found, "chamfer", json!({ "edges": [[11.0, 0.0, BACK]], "distance": 1, "name": "Rear Bore Chamfer" }));

    let m = ai.ok("mass_properties", json!({}));
    eprintln!("pump body: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    assert_eq!(m["bodies"], 1);
    ai.ok("set_appearance", json!({ "material": "Cast Alloy Steel" }));
    ai.ok("set_appearance", json!({ "appearance": "red high gloss plastic", "color": [0.05, 0.55, 0.58] }));
    ai.ok("set_configurations", json!({ "properties": { "PartNo": "PB-001", "Description": "Pump body" } }));
    ai.save("Pump Body.mendy");
    for v in ["isometric", "front", "top", "back", "trimetric"] {
        snap(ai, &format!("Pump Body {v}"), v);
    }
}

fn drawing(ai: &mut Ai, found: &mut Vec<String>) {
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "PUMP BODY", "number": "PB-001", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "Cast Alloy Steel", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Pump Body", "scale": [1, 1], "title_block": tb }));
    let fr = view(ai, json!({ "kind": "front", "at": [75, 190] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 0], "cut": "vertical", "at": [175, 190], "label": "A" }));
    view(ai, json!({ "kind": "top", "at": [75, 62] }));
    view(ai, json!({ "kind": "back", "at": [255, 190] }));
    view(ai, json!({ "kind": "isometric", "at": [360, 205], "scale": [2, 3], "style": "shaded_edges" }));
    note(ai, "NOTES\n1. All dimensions in mm.\n2. Unspecified fillets R2.\n3. Undefined chamfers C1.\n4. Ports G3/8 x 12 deep.\n5. Geometric tolerances to DIN ISO 1101.", [282.0, 100.0], 2.5);
    let d = soft(ai, found, "make_drawing", json!({ "dimensions": true }));
    eprintln!("drawing: {}", d.map(|d| format!("{} dimensions; {}", d["dimensions_added"], d["drawing"])).unwrap_or_default());
    ai.save("Pump Body.mendydrw");
    pdf(ai, "Pump Body");
}

#[test]
#[ignore]
fn pump_body() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_PUMP").expect("MENDY_PUMP=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let mut found = vec![];
    let t = std::time::Instant::now();
    pump(&mut ai, &mut found);
    eprintln!("part: {:.1} s", t.elapsed().as_secs_f64());
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        let t = std::time::Instant::now();
        drawing(&mut ai, &mut found);
        eprintln!("drawing: {:.1} s", t.elapsed().as_secs_f64());
    }
    eprintln!("{} problem(s):", found.len());
    for f in &found {
        eprintln!("  - {f}");
    }
}
