//! A cast housing after a tutorial drawing (exercise 266): an obround frame
//! with a pocket and a back wall, a bored boss along its foot, side lugs
//! with tapped holes, a square flange on top with a raised spigot and a
//! bore, and tapped holes all round. One part and its drawing, no
//! assembly: a test of the part tools and the drawing on a real sheet.
//!
//! Axes: Y up, the boss's axis along Z through the origin, the flange on
//! top at y 88..93, the pocket open towards +Z (the front view looks into
//! it). Read from the drawing:
//!
//! - The frame: an obround 52 across (R26) round centres at y 0 and 61,
//!   34 deep (z −17..17); the pocket 32 across (R16), 30 deep, leaving a
//!   back wall 4 thick.
//! - The boss: Ø52, 60 long (z −43..17), bored Ø30 H7 right through.
//! - The lugs: obround R12 round y 19 and 61, 92 across X, each end with
//!   2 x M10 ↓18 (drill Ø8.5 ↓22).
//! - On top: a neck to the flange, the flange 74 x 50 x 5 with R3 corners
//!   and 4 x M6 through on 60 x 32; a Ø50 x 4 disk with 3 x M6 ↓12 (drill
//!   Ø5 ↓16) on Ø40; a Ø31 x 3 spigot; the bore Ø17 H7 with a Ø19.5
//!   counterbore 2.25 deep and a face groove to Ø26.6.
//! - Holes elsewhere: 4 x M5 ↓12 (drill Ø4.2 ↓16) in the frame's face,
//!   M5 through the back wall, 4 x M4 ↓10 (drill Ø3.3 ↓14) on Ø40 at 45°
//!   in the boss's back end.
//! - Unspecified fillets R2 (not where the back wall meets the boss: see
//!   the fillets below).
//!
//! `MENDY_HOUSING=<folder> cargo test -p mendy-cad --lib housing -- --ignored --nocapture`
//! (MENDY_NO_DRAWINGS leaves the drawing out.)

use serde_json::{Value, json};

use super::rotary::{note, pdf, plane, snap, view, volume};
use super::showcase::Ai;
use crate::state::Cad;

/// The frame's arc centres, its outside and its pocket.
const LOW: f64 = 0.0;
const HIGH: f64 = 61.0;
const FRAME: f64 = 52.0;
const POCKET: f64 = 32.0;
const DEEP: f64 = 17.0;
const WALL: f64 = 4.0;
/// The boss: its back end and its bore.
const BOSS_BACK: f64 = -43.0;
const BORE: f64 = 30.0;
/// The lugs: arc centres, width, reach either side.
const LUG: [f64; 2] = [19.0, 61.0];
const LUG_W: f64 = 24.0;
const LUG_X: f64 = 46.0;
/// The flange: its underside, thickness, size; the disk and the spigot.
const FLANGE_Y: f64 = 88.0;
const FLANGE_T: f64 = 5.0;
const FLANGE: [f64; 2] = [74.0, 50.0];
const DISK: (f64, f64) = (50.0, 4.0);
const SPIGOT: (f64, f64) = (31.0, 3.0);
const TOP: f64 = FLANGE_Y + FLANGE_T + DISK.1 + SPIGOT.1;
/// The neck from the frame up to the flange, across X.
const NECK: f64 = 30.0;

/// What went wrong on the way, kept to report at the end rather than stop.
fn soft(ai: &mut Ai, found: &mut Vec<String>, tool: &str, args: Value) -> Option<Value> {
    let t = std::time::Instant::now();
    let v = super::perform(&mut ai.0, &mut ai.1, tool, &args);
    let ms = t.elapsed().as_millis();
    let text = v["content"][0]["text"].as_str().unwrap_or_default().to_string();
    if v.get("isError").is_some() {
        eprintln!("FAILED {tool} ({} ms): {text}", ms);
        found.push(format!("{tool} {}: {text}", args["name"].as_str().unwrap_or_default()));
        return None;
    }
    eprintln!("{tool} {}: {ms} ms", args["name"].as_str().unwrap_or_default());
    serde_json::from_str(&text).ok()
}

/// A cut or hole that must take something away.
#[track_caller]
fn takes(ai: &mut Ai, tool: &str, args: Value) {
    let before = volume(ai);
    let name = args["name"].as_str().unwrap_or(tool).to_string();
    ai.ok(tool, args);
    let after = volume(ai);
    eprintln!("{name}: {before:.0} → {after:.0} mm³");
    assert!(after < before - 0.5, "{name} took nothing away ({before} → {after})");
}

/// Tapped holes drilled at `at` on one plane, sized by the screw: the drill
/// it should get, its depth (None: through) and the thread's.
#[track_caller]
fn tapped(ai: &mut Ai, name: &str, at: &[[f64; 3]], size: &str, drill: f64, depth: Option<f64>, thread: Option<f64>) {
    let mut a = json!({ "positions": at, "size": size, "tapped": true, "name": name });
    if let Some(d) = depth {
        a["depth"] = json!(d);
    }
    if let Some(t) = thread {
        a["thread_depth"] = json!(t);
    }
    takes(ai, "hole", a);
    let got = ai.ok("get_feature", json!({ "name": name }));
    let d = got["kind"]["Hole"]["params"]["diameter"].as_f64().unwrap_or(0.0);
    assert!((d - drill).abs() < 1e-9, "{name}: the tap drill is {d}, not {drill}");
}

fn housing(ai: &mut Ai, found: &mut Vec<String>) {
    ai.part();
    // The frame and the boss along its foot.
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "slot", "from": [0.0, LOW], "to": [0.0, HIGH], "width": FRAME }], "name": "Frame Sketch" }));
    ai.ok("extrude", json!({ "sketch": "Frame Sketch", "depth": 2.0 * DEEP, "end": "mid_plane", "name": "Frame" }));
    ai.ok("cylinder", json!({ "base": [0.0, LOW, BOSS_BACK], "axis": "z", "diameter": FRAME, "height": DEEP - BOSS_BACK, "name": "Boss" }));
    // The lugs right across, on the right plane (sketch x = −Z).
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [{ "type": "slot", "from": [0.0, LUG[0]], "to": [0.0, LUG[1]], "width": LUG_W }], "name": "Lug Sketch" }));
    ai.ok("extrude", json!({ "sketch": "Lug Sketch", "depth": 2.0 * LUG_X, "end": "mid_plane", "name": "Lugs" }));
    // The neck, the flange, the disk and the spigot.
    ai.ok("box", json!({ "corner": [-NECK / 2.0, HIGH, -DEEP], "size": [NECK, FLANGE_Y - HIGH, 2.0 * DEEP], "name": "Neck" }));
    ai.ok("box", json!({ "corner": [-FLANGE[0] / 2.0, FLANGE_Y, -FLANGE[1] / 2.0], "size": [FLANGE[0], FLANGE_T, FLANGE[1]], "name": "Flange" }));
    let (fx, fz, fy) = (FLANGE[0] / 2.0, FLANGE[1] / 2.0, FLANGE_Y + FLANGE_T / 2.0);
    ai.ok("fillet", json!({ "edges": [[fx, fy, fz], [-fx, fy, fz], [fx, fy, -fz], [-fx, fy, -fz]], "radius": 3, "name": "Flange Corners" }));
    ai.ok("cylinder", json!({ "base": [0.0, FLANGE_Y + FLANGE_T, 0.0], "axis": "y", "diameter": DISK.0, "height": DISK.1, "name": "Disk" }));
    ai.ok("cylinder", json!({ "base": [0.0, TOP - SPIGOT.1, 0.0], "axis": "y", "diameter": SPIGOT.0, "height": SPIGOT.1, "name": "Spigot" }));
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("solid: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    assert_eq!(m["bodies"], 1, "the frame, boss, lugs, neck and flange should be one body");

    // The pocket from the front, leaving the back wall; the bore through.
    plane(ai, "Pocket Plane", "front", DEEP);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Pocket Plane" }, "entities": [{ "type": "slot", "from": [0.0, LOW], "to": [0.0, HIGH], "width": POCKET }], "name": "Pocket Sketch" }));
    takes(ai, "extrude", json!({ "sketch": "Pocket Sketch", "depth": 2.0 * DEEP - WALL, "cut": true, "name": "Pocket" }));
    takes(ai, "cylinder", json!({ "base": [0.0, LOW, BOSS_BACK - 1.0], "axis": "z", "diameter": BORE, "height": DEEP - BOSS_BACK + 2.0, "cut": true, "name": "Boss Bore" }));

    // Fillets R2 where the drawing leaves them: the lugs into the frame,
    // the neck under the flange.
    let r2 = |pts: Vec<[f64; 3]>| json!(pts);
    // Not where the back wall meets the boss: that inside corner runs on
    // smoothly into the outside corner of the wall and the frame's side (the
    // frame is as wide as the boss), which no fillet can follow.
    soft(ai, found, "fillet", json!({ "edges": r2(vec![[FRAME / 2.0, 40.0, LUG_W / 2.0], [FRAME / 2.0, 40.0, -LUG_W / 2.0], [-FRAME / 2.0, 40.0, LUG_W / 2.0], [-FRAME / 2.0, 40.0, -LUG_W / 2.0]]), "radius": 2, "name": "Lug Roots" }));
    soft(ai, found, "fillet", json!({ "edges": r2(vec![[NECK / 2.0, FLANGE_Y, 0.0], [-NECK / 2.0, FLANGE_Y, 0.0], [0.0, FLANGE_Y, DEEP], [0.0, FLANGE_Y, -DEEP]]), "radius": 2, "name": "Under Flange" }));

    // The bore through the top with its counterbore, and the face groove.
    let before = volume(ai);
    ai.ok("hole", json!({ "position": [0.0, TOP, 0.0], "diameter": 17.0, "depth": TOP - HIGH - 6.0, "kind": "counterbore", "head_diameter": 19.5, "head_depth": 2.25, "name": "Top Bore" }));
    assert!(volume(ai) < before - 1.0, "the top bore took nothing away");
    ai.ok(
        "create_sketch",
        json!({ "plane": "front", "entities": [
            { "type": "line", "from": [0.0, TOP - 10.0], "to": [0.0, TOP + 5.0], "construction": true },
            { "type": "rectangle", "corner": [11.3, TOP - 2.25], "width": 2.0, "height": 2.25 + 1.0 }
        ], "name": "Groove Sketch" }),
    );
    takes(ai, "revolve", json!({ "sketch": "Groove Sketch", "cut": true, "name": "Face Groove" }));

    // Tapped holes.
    let (hx, hz) = (30.0, 16.0);
    let fy = FLANGE_Y + FLANGE_T;
    tapped(ai, "Flange Holes", &[[hx, fy, hz], [-hx, fy, hz], [hx, fy, -hz], [-hx, fy, -hz]], "M6", 5.0, None, None);
    let disk_y = FLANGE_Y + FLANGE_T + DISK.1;
    let on40: Vec<[f64; 3]> = [180.0f64, 300.0, 60.0].iter().map(|a| [20.0 * a.to_radians().sin(), disk_y, 20.0 * a.to_radians().cos()]).collect();
    tapped(ai, "Disk Holes", &on40, "M6", 5.0, Some(16.0), Some(12.0));
    tapped(ai, "Lug Holes Right", &[[LUG_X, LUG[0], 0.0], [LUG_X, LUG[1], 0.0]], "M10", 8.5, Some(22.0), Some(18.0));
    tapped(ai, "Lug Holes Left", &[[-LUG_X, LUG[0], 0.0], [-LUG_X, LUG[1], 0.0]], "M10", 8.5, Some(22.0), Some(18.0));
    tapped(ai, "Face Holes", &[[20.0, 20.0, DEEP], [-20.0, 20.0, DEEP], [20.0, 40.0, DEEP], [-20.0, 40.0, DEEP]], "M5", 4.2, Some(16.0), Some(12.0));
    tapped(ai, "Wall Hole", &[[0.0, 50.0, DEEP - (2.0 * DEEP - WALL)]], "M5", 4.2, None, None);
    let back: Vec<[f64; 3]> = [45.0f64, 135.0, 225.0, 315.0].iter().map(|a| [20.0 * a.to_radians().cos(), 20.0 * a.to_radians().sin(), BOSS_BACK]).collect();
    tapped(ai, "Boss End Holes", &back, "M4", 3.3, Some(14.0), Some(10.0));

    let m = ai.ok("mass_properties", json!({}));
    eprintln!("housing: {} bodies, {} mm³, box {}", m["bodies"], m["volume_mm3"], m["bounding_box"]);
    assert_eq!(m["bodies"], 1);
    let holes = ai.faces().iter().filter(|f| f["kind"] == "cylinder").count();
    eprintln!("cylindrical faces: {holes}");
    ai.ok("set_appearance", json!({ "material": "Cast Alloy Steel" }));
    ai.ok("set_appearance", json!({ "appearance": "red high gloss plastic", "color": [0.62, 0.30, 0.78] }));
    ai.ok("set_configurations", json!({ "properties": { "PartNo": "EX-266", "Description": "Obround housing" } }));
    ai.save("Housing.mendy");
    for v in ["isometric", "front", "top", "left", "back", "trimetric"] {
        snap(ai, &format!("Housing {v}"), v);
    }
}

fn drawing(ai: &mut Ai, found: &mut Vec<String>) {
    ai.ok("make_drawing", json!({ "paper": "A3", "dimensions": false }));
    let tb = json!({ "title": "OBROUND HOUSING", "number": "EX-266", "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": "Cast Alloy Steel", "revision": "A" });
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "Housing", "scale": [1, 1], "title_block": tb }));
    let fr = view(ai, json!({ "kind": "front", "at": [70, 190] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 50, 0], "cut": "vertical", "at": [170, 190], "label": "A" }));
    view(ai, json!({ "kind": "top", "at": [70, 62] }));
    view(ai, json!({ "kind": "left", "at": [255, 190] }));
    view(ai, json!({ "kind": "isometric", "at": [355, 200], "scale": [2, 3], "style": "shaded_edges" }));
    note(ai, "NOTES\n1. All dimensions in mm.\n2. Unspecified fillets R2.\n3. Geometric tolerances to DIN ISO 1101.\n4. Tapped holes: M10 x 18, M6 x 12, M5 x 12, M4 x 10 deep.", [140.0, 75.0], 2.5);
    let d = soft(ai, found, "make_drawing", json!({ "dimensions": true }));
    eprintln!("drawing: {}", d.map(|d| format!("{} dimensions; {}", d["dimensions_added"], d["drawing"])).unwrap_or_default());
    ai.ok("drawing_sheet", json!({ "new": true, "name": "View B", "paper": "A3", "scale": [1, 1], "title_block": json!({ "title": "OBROUND HOUSING", "number": "EX-266", "material": "Cast Alloy Steel", "drawn": "Mendy AI" }) }));
    view(ai, json!({ "kind": "back", "at": [90, 180] }));
    view(ai, json!({ "kind": "right", "at": [200, 180] }));
    view(ai, json!({ "kind": "bottom", "at": [320, 190] }));
    ai.save("Housing.mendydrw");
    pdf(ai, "Housing");
}

#[test]
#[ignore]
fn housing_part() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_HOUSING").expect("MENDY_HOUSING=<folder>"));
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
