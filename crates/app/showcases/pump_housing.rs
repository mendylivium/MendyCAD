//! A cast pump housing after a tutorial drawing (PUMP HOUSING, 1:1.7): one
//! part and its drawing, no assembly, to look for bugs on the way.
//!
//! Axes: X right, Y up, Z out of the open front (front face at z 0, the
//! spigot's end at z −162). Read from the drawing, rounded where it leaves
//! things open:
//!
//! - Front flange 150 x 140 (y −73..67), 20 thick, corners R15, 4 x M10
//!   through at 120 x 110, 2 x Ø5 ↓7.5 dowels 5 from the sides.
//! - The body behind it, 115 long: an octagon 135 wide (y −66..60), its
//!   corners cut 25 at 45°. Inside, open at the front, an octagonal cavity
//!   10 smaller all round, 105 deep; on its back wall a Ø68 recess 1 deep
//!   and a slot R6 below the bore.
//! - On top, along it, a boss R32.5 (centre y 62), 150 long, with a Ø40
//!   bore 140 deep from the front; two port bosses Ø30 on it, 21.5 and
//!   119.5 from the front, up to y 100 (173 high in all), M16 into the bore.
//! - Underneath, 21.5 from the front, a port boss Ø30 with M20 into the
//!   cavity. On each side, 60 from the front, a boss Ø50 to x ±82.5 (165
//!   over all) with Ø28 into the cavity and 6 x M5 (Ø4.2 ↓15, thread ↓12)
//!   on Ø40 (View C).
//! - Behind the body: a neck Ø106 to z −138, a rear flange Ø116 16 thick
//!   with lugs 146 x 58 and U-slots 16 wide, and a spigot Ø100 8 long
//!   (C2.5 to Ø95 at its end).
//! - The rear bore: Ø45 through into the cavity, Ø55 34 deep and Ø62 26
//!   deep from the back, a circlip groove Ø67 x 2 5 in.
//! - Fillets R2–R3 and chamfers C1 where the drawing leaves them.
//!
//! `MENDY_PUMP_HOUSING=<folder> cargo test -p mendy-cad --lib pump_housing -- --ignored --nocapture`
//! (MENDY_NO_DRAWINGS leaves the drawing out.)

use serde_json::{Value, json};

use super::rotary::{note, pdf, slab, snap, view, volume};
use super::showcase::Ai;
use crate::state::Cad;

const FLANGE: ([f64; 2], [f64; 2], f64) = ([-75.0, 75.0], [-73.0, 67.0], 20.0);
const BODY: (f64, [f64; 2], f64, f64) = (67.5, [-66.0, 60.0], 25.0, 115.0);
const CAVITY_DEPTH: f64 = 105.0;
const TOP: ([f64; 2], f64, f64) = ([0.0, 62.0], 32.5, 150.0);
const PORT_TOP: f64 = 100.0;
const PORTS_AT: [f64; 2] = [21.5, 119.5];
const SIDE: (f64, f64, f64) = (60.0, 82.5, 50.0);
const NECK: (f64, f64) = (106.0, 138.0);
const REAR: (f64, f64, [f64; 2]) = (116.0, 154.0, [146.0, 58.0]);
const SPIGOT: (f64, f64) = (100.0, 162.0);

/// An octagon: half width `hw`, from `y0` to `y1`, its corners cut `c`.
fn octagon(hw: f64, [y0, y1]: [f64; 2], c: f64) -> Value {
    let pts = [[-hw + c, y0], [hw - c, y0], [hw, y0 + c], [hw, y1 - c], [hw - c, y1], [-hw + c, y1], [-hw, y1 - c], [-hw, y0 + c]];
    json!({ "type": "polyline", "points": pts, "closed": true })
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

/// A step that must change the volume the way it says (`more`: adds).
fn step(ai: &mut Ai, found: &mut Vec<String>, tool: &str, args: Value, more: bool) {
    let before = volume(ai);
    let name = args["name"].as_str().unwrap_or(tool).to_string();
    if soft(ai, found, tool, args).is_none() {
        return;
    }
    let after = volume(ai);
    eprintln!("{name}: {before:.0} → {after:.0} mm³");
    if (more && after <= before + 0.5) || (!more && after >= before - 0.5) {
        found.push(format!("{name} did not {} ({before:.0} → {after:.0} mm³)", if more { "add anything" } else { "take anything away" }));
    }
}

fn housing(ai: &mut Ai, found: &mut Vec<String>) {
    ai.part();
    // The front flange, its corners R15.
    let ([x0, x1], [y0, y1], t) = FLANGE;
    ai.ok("box", json!({ "corner": [x0, y0, -t], "size": [x1 - x0, y1 - y0, t], "name": "Front Flange" }));
    soft(ai, found, "fillet", json!({ "edges": [[x0, y0, -t / 2.0], [x1, y0, -t / 2.0], [x0, y1, -t / 2.0], [x1, y1, -t / 2.0]], "radius": 15, "name": "Flange Corners" }));
    // The octagonal body.
    let (hw, ys, c, long) = BODY;
    let before = volume(ai);
    slab(ai, "Body", -long, long, vec![octagon(hw, ys, c)], false);
    eprintln!("Body: {before:.0} → {:.0} mm³", volume(ai));
    // The boss on top, along it, and its port bosses.
    let ([tx, ty], tr, tl) = TOP;
    step(ai, found, "cylinder", json!({ "base": [tx, ty, -tl], "axis": "z", "diameter": 2.0 * tr, "height": tl, "name": "Top Boss" }), true);
    for (i, u) in PORTS_AT.iter().enumerate() {
        step(ai, found, "cylinder", json!({ "base": [0.0, ty, -u], "axis": "y", "diameter": 30, "height": PORT_TOP - ty, "name": format!("Top Port Boss {}", i + 1) }), true);
    }
    // Underneath and on the sides.
    step(ai, found, "cylinder", json!({ "base": [0.0, y0, -PORTS_AT[0]], "axis": "y", "diameter": 30, "height": ys[0] + 6.0 - y0, "name": "Bottom Port Boss" }), true);
    let (su, sx, sd) = SIDE;
    step(ai, found, "cylinder", json!({ "base": [-sx, 0.0, -su], "axis": "x", "diameter": sd, "height": 2.0 * sx, "name": "Side Bosses" }), true);
    // Behind: the neck, the rear flange with its lugs, the spigot.
    let (nd, nz) = NECK;
    step(ai, found, "cylinder", json!({ "base": [0.0, 0.0, -nz], "axis": "z", "diameter": nd, "height": nz - long, "name": "Neck" }), true);
    let (rd, rz, [lw, lh]) = REAR;
    step(ai, found, "cylinder", json!({ "base": [0.0, 0.0, -rz], "axis": "z", "diameter": rd, "height": rz - nz, "name": "Rear Flange" }), true);
    step(ai, found, "box", json!({ "corner": [-lw / 2.0, -lh / 2.0, -rz], "size": [lw, lh, rz - nz], "name": "Rear Lugs" }), true);
    let (spd, spz) = SPIGOT;
    step(ai, found, "cylinder", json!({ "base": [0.0, 0.0, -spz], "axis": "z", "diameter": spd, "height": spz - rz, "name": "Spigot" }), true);
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("solid: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    if m["bodies"] != 1 {
        found.push(format!("{} bodies before the cuts", m["bodies"]));
    }

    // The cavity, open at the front, and what is on its back wall.
    let before = volume(ai);
    slab(ai, "Cavity", -CAVITY_DEPTH, CAVITY_DEPTH, vec![octagon(hw - 10.0, [ys[0] + 10.0, ys[1] - 10.0], c - 3.0)], true);
    let after = volume(ai);
    eprintln!("Cavity: {before:.0} → {after:.0} mm³");
    if after >= before - 0.5 {
        found.push("Cavity took nothing away".into());
    }
    step(ai, found, "hole", json!({ "position": [0.0, -30.0, -CAVITY_DEPTH], "diameter": 68, "depth": 1, "name": "Back Wall Recess" }), false);
    let before = volume(ai);
    slab(ai, "Back Wall Slot", -CAVITY_DEPTH - 4.0, 4.0, vec![json!({ "type": "slot", "from": [0.0, -36.0], "to": [0.0, -46.0], "width": 12 })], true);
    if volume(ai) >= before - 0.5 {
        found.push("Back Wall Slot took nothing away".into());
    }
    // The top bore.
    step(ai, found, "hole", json!({ "position": [tx, ty, 0.0], "diameter": 40, "depth": tl - 10.0, "name": "Top Bore" }), false);
    // The rear bore: Ø55 and Ø62 from the back, Ø45 through, the groove.
    step(ai, found, "hole", json!({ "position": [0.0, 0.0, -spz], "kind": "counterbore", "diameter": 55, "depth": 34, "head_diameter": 62, "head_depth": 26, "name": "Rear Bore" }), false);
    step(ai, found, "hole", json!({ "position": [0.0, 0.0, -spz + 34.0], "diameter": 45, "name": "Bore 45" }), false);
    step(ai, found, "cylinder", json!({ "base": [0.0, 0.0, -spz + 5.0], "axis": "z", "diameter": 67, "height": 2, "cut": true, "name": "Circlip Groove" }), false);
    // The rear lugs' U-slots.
    let before = volume(ai);
    slab(ai, "Lug Slots", -rz, rz - nz, [1.0, -1.0].iter().map(|s| json!({ "type": "slot", "from": [s * 63.0, 0.0], "to": [s * 85.0, 0.0], "width": 16 })).collect(), true);
    if volume(ai) >= before - 0.5 {
        found.push("Lug Slots took nothing away".into());
    }

    // Holes: the flange's M10 and dowels, the ports, the side bosses.
    let m10: Vec<[f64; 3]> = [[-60.0, 52.0], [60.0, 52.0], [-60.0, -58.0], [60.0, -58.0]].iter().map(|p| [p[0], p[1], 0.0]).collect();
    step(ai, found, "hole", json!({ "positions": m10, "size": "M10", "tapped": true, "name": "Flange M10" }), false);
    step(ai, found, "hole", json!({ "positions": [[-70.0, -45.0, 0.0], [70.0, 45.0, 0.0]], "diameter": 5, "depth": 7.5, "name": "Dowel Holes" }), false);
    let top: Vec<[f64; 3]> = PORTS_AT.iter().map(|u| [0.0, PORT_TOP, -u]).collect();
    step(ai, found, "hole", json!({ "positions": top, "size": "M16", "tapped": true, "depth": 20, "thread_depth": 16, "name": "Top Ports M16" }), false);
    step(ai, found, "hole", json!({ "position": [0.0, y0, -PORTS_AT[0]], "size": "M20", "tapped": true, "depth": 18, "thread_depth": 16, "name": "Bottom Port M20" }), false);
    for (k, s) in [-1.0f64, 1.0].iter().enumerate() {
        let side = if k == 0 { "Left" } else { "Right" };
        step(ai, found, "hole", json!({ "position": [s * sx, 0.0, -su], "diameter": 28, "depth": sx - (hw - 10.0) + 1.0, "name": format!("{side} Port") }), false);
        let ring: Vec<[f64; 3]> = (0..6).map(|i| { let a = (30.0 + 60.0 * i as f64).to_radians(); [s * sx, 20.0 * a.sin(), -su + 20.0 * a.cos()] }).collect();
        step(ai, found, "hole", json!({ "positions": ring, "size": "M5", "tapped": true, "depth": 15, "thread_depth": 12, "name": format!("{side} Port M5") }), false);
    }

    // Fillets R2–R3 and chamfers C1.
    soft(ai, found, "fillet", json!({ "edges": [[0.0, ty + tr, -tl]], "radius": 2, "name": "Top Boss End" }));
    soft(ai, found, "fillet", json!({ "edges": [[0.0, -nd / 2.0, -long]], "radius": 3, "name": "Neck Into Body" }));
    soft(ai, found, "fillet", json!({ "edges": [[0.0, -nd / 2.0, -nz]], "radius": 2, "name": "Neck Into Flange" }));
    soft(ai, found, "chamfer", json!({ "edges": [[0.0, spd / 2.0, -spz]], "distance": 2.5, "name": "Spigot Chamfer" }));
    soft(ai, found, "chamfer", json!({ "edges": [[tx, ty + 20.0, 0.0]], "distance": 1, "name": "Top Bore Chamfer" }));
    soft(ai, found, "chamfer", json!({ "edges": [[0.0, 31.0, -spz]], "distance": 1, "name": "Rear Bore Chamfer" }));

    let m = ai.ok("mass_properties", json!({}));
    eprintln!("pump housing: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    if m["bodies"] != 1 {
        found.push(format!("{} bodies at the end", m["bodies"]));
    }
    let errors = ai.ok("get_state", json!({}));
    if let Some(e) = errors["errors"].as_array().filter(|e| !e.is_empty()) {
        found.push(format!("feature errors: {e:?}"));
    }
    ai.ok("set_appearance", json!({ "material": "Cast Alloy Steel" }));
    ai.ok("set_appearance", json!({ "appearance": "red high gloss plastic", "color": [0.85, 0.82, 0.1] }));
    ai.ok("set_configurations", json!({ "properties": { "PartNo": "PH-001", "Description": "Pump housing" } }));
    ai.save("Pump Housing.mendy");
    for v in ["isometric", "front", "top", "back", "left", "trimetric"] {
        snap(ai, &format!("Pump Housing {v}"), v);
    }
}

fn drawing(ai: &mut Ai, found: &mut Vec<String>) {
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "PUMP HOUSING", "number": "PH-001", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "Cast Alloy Steel", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Pump Housing", "scale": [1, 2], "title_block": tb }));
    view(ai, json!({ "kind": "back", "at": [70, 205] }));
    let fr = view(ai, json!({ "kind": "front", "at": [290, 205] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 0], "cut": "vertical", "at": [180, 205], "label": "A" }));
    view(ai, json!({ "kind": "top", "at": [180, 80] }));
    view(ai, json!({ "kind": "left", "at": [70, 80] }));
    view(ai, json!({ "kind": "isometric", "at": [370, 215], "scale": [1, 3], "style": "shaded_edges" }));
    note(ai, "NOTES\n1. All dimensions in mm.\n2. Unspecified fillets R2-R3.\n3. All chamfers C1.", [300.0, 125.0], 2.5);
    let d = soft(ai, found, "make_drawing", json!({ "dimensions": true }));
    eprintln!("drawing: {}", d.map(|d| format!("{} dimensions; {}", d["dimensions_added"], d["drawing"])).unwrap_or_default());
    ai.save("Pump Housing.mendydrw");
    pdf(ai, "Pump Housing");
}

#[test]
#[ignore]
fn pump_housing() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_PUMP_HOUSING").expect("MENDY_PUMP_HOUSING=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let mut found = vec![];
    let t = std::time::Instant::now();
    housing(&mut ai, &mut found);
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
