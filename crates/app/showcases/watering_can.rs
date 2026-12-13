//! A showcase for the loft: a 5-litre garden watering can, made almost
//! wholly of lofts.
//!
//! - The can's body: four oval sections held to four guide curves (the
//!   belly seen from the front and from the side), as a thin wall 2 mm
//!   thick closed at the floor and the top.
//! - The spout: two round sections along a centerline that leaves the body
//!   level and rises to the rose, as a thin tube open at both ends. Its tip
//!   section lies on a plane square to the end of the centerline.
//! - The handle: three sections round a D-shaped centerline at the back,
//!   leaving and meeting the body square to its sections.
//! - The rose: a loft from the spout's sleeve to a point, rounded there
//!   (Normal To Profile at a point makes a dome), hollowed by a cut loft
//!   of the same kind and pierced with holes.
//! - The fill cap: a loft to a point, rounded the same way.
//!
//! Axes: Y up, the floor at y = 0, the spout towards -X, the handle at +X.
//!
//! `MENDY_CAN=<folder> cargo test -p mendy-cad --lib watering_can -- --ignored --nocapture`
//! (MENDY_ONLY=Part,Part makes only those parts; MENDY_NO_ASSEMBLY.)

use serde_json::{Value, json};

use super::rotary::{mat, plane, props, report_overlaps, snap, spline, volume};
use super::showcase::{Ai, circle};
use crate::state::Cad;

/// The body's sections: height, half width across X and across Z.
const BODY: [(f64, f64, f64); 4] = [(0.0, 78.0, 58.0), (100.0, 92.0, 66.0), (190.0, 72.0, 54.0), (235.0, 46.0, 38.0)];
/// The belly's guides through those: (height, half width) across X, and
/// across Z.
const BELLY_X: [(f64, f64); 9] = [(0.0, 78.0), (40.0, 86.0), (80.0, 91.0), (100.0, 92.0), (130.0, 90.0), (165.0, 83.0), (190.0, 72.0), (215.0, 58.0), (235.0, 46.0)];
const BELLY_Z: [(f64, f64); 9] = [(0.0, 58.0), (40.0, 63.0), (80.0, 66.0), (100.0, 66.0), (140.0, 64.0), (170.0, 58.5), (190.0, 54.0), (215.0, 45.0), (235.0, 38.0)];
const WALL: f64 = 2.0;
/// The spout's centerline in the front plane (x, y): level out of the
/// body, rising to the rose.
const SPOUT: [[f64; 2]; 7] = [[-80.0, 48.0], [-100.0, 50.0], [-125.0, 64.0], [-150.0, 95.0], [-172.0, 140.0], [-190.0, 185.0], [-202.0, 225.0]];
/// The handle's centerline in the front plane: out of the body's back
/// near the top, round and down, back into it low down.
const HANDLE: [[f64; 2]; 11] = [[54.0, 205.0], [80.0, 208.0], [112.0, 208.0], [138.0, 195.0], [151.0, 170.0], [153.0, 150.0], [151.0, 128.0], [141.0, 102.0], [122.0, 82.0], [102.0, 72.0], [84.0, 70.0]];
/// The fill opening in the top: its middle across X, the neck's outside
/// and the hole.
const NECK_X: f64 = -10.0;
const NECK: [f64; 2] = [52.0, 44.0];
const NECK_TOP: f64 = 250.0;

/// A rounded oval (a superellipse) through `n` points, in sketch axes.
fn oval(c: [f64; 2], a: f64, b: f64) -> Value {
    let n = 24;
    let pts: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            let (cs, sn) = (t.cos(), t.sin());
            let e = 2.0 / 2.5;
            [c[0] + a * cs.signum() * cs.abs().powf(e), c[1] + b * sn.signum() * sn.abs().powf(e)]
        })
        .collect();
    spline(pts, true)
}

/// A sketch on a plane square to Y at `y` (sketch x = X, y = -Z).
fn at_y(ai: &mut Ai, name: &str, y: f64, entities: Vec<Value>) {
    plane(ai, &format!("{name} plane"), "top", y);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// A sketch on a plane square to X at `x` (sketch x = -Z, y = Y).
fn at_x(ai: &mut Ai, name: &str, x: f64, entities: Vec<Value>) {
    plane(ai, &format!("{name} plane"), "right", x);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// A sketch on a plane `s` along the spout's tip (square to it, its
/// middle on the spout's axis).
fn at_tip(ai: &mut Ai, name: &str, s: f64, entities: Vec<Value>) {
    ai.ok("reference_plane", json!({ "base": { "feature": "Tip Plane" }, "offset": s, "name": format!("{name} plane") }));
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": entities, "name": name }));
}

/// The spout's centerline and the plane square to its end, for parts made
/// in place round the tip.
fn tip_plane(ai: &mut Ai) {
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [spline(SPOUT.to_vec(), false)], "name": "Spout Path" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "PlaneNormal": { "curve": "Spout Path", "at_end": true } } }, "name": "Tip Plane" }));
}

#[track_caller]
fn loft(ai: &mut Ai, name: &str, sketches: &[&str], cut: bool, more: Value) {
    let t = std::time::Instant::now();
    let before = volume(ai);
    ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": sketches, "cut": cut, "ruled": false, "more": more } }, "name": name }));
    let after = volume(ai);
    eprintln!("{name}: {:.2} s, volume {before:.0} → {after:.0} mm³", t.elapsed().as_secs_f64());
    assert!(if cut { after < before - 1.0 } else { after > before + 1.0 }, "{name} changed nothing ({before} → {after})");
}

fn bodies(ai: &mut Ai) -> usize {
    ai.ok("mass_properties", json!({}))["bodies"].as_u64().unwrap_or(0) as usize
}


/// The nearest and the furthest the part comes to the spout tip's axis,
/// between `s0` and `s1` along it from the tip (from the shown mesh).
fn round_tip_axis(ai: &mut Ai, s0: f64, s1: f64) -> (f64, f64) {
    let id = ai.0.doc.features.iter().find(|f| f.name == "Tip Plane").map(|f| f.id).unwrap();
    let fr = ai.0.out.frames[&id];
    let (o, n) = (fr.origin, fr.normal());
    let mut out = (f64::INFINITY, 0.0f64);
    for p in &ai.0.out.mesh.positions {
        let q = glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64) - o;
        let s = q.dot(n);
        if s > s0 && s <= s1 {
            let r = (q - n * s).length();
            out = (out.0.min(r), out.1.max(r));
        }
    }
    out
}

// ---------------------------------------------------------------- parts

fn can_body(ai: &mut Ai) {
    ai.part();
    // Four sections, floor to top.
    let mut names = vec![];
    for (k, (y, a, b)) in BODY.iter().enumerate() {
        let n = format!("Section {}", k + 1);
        at_y(ai, &n, *y, vec![oval([0.0, 0.0], *a, *b)]);
        names.push(n);
    }
    // The belly: in the front plane at either side (sketch x = X), in the
    // right plane front and back (sketch x = -Z).
    let side = |s: f64, list: &[(f64, f64)]| -> Value { spline(list.iter().map(|(y, w)| [s * w, *y]).collect(), false) };
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [side(1.0, &BELLY_X)], "name": "Belly Back" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [side(-1.0, &BELLY_X)], "name": "Belly Front" }));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [side(1.0, &BELLY_Z)], "name": "Belly Left" }));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [side(-1.0, &BELLY_Z)], "name": "Belly Right" }));
    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    loft(
        ai,
        "Body Loft",
        &refs,
        false,
        json!({ "guides": ["Belly Back", "Belly Front", "Belly Left", "Belly Right"], "thin": { "thickness": WALL, "cap_ends": true } }),
    );
    // The spout: from inside the body, level out through its wall, rising
    // to the tip; a tube 2 mm thick, open at both ends.
    at_x(ai, "Spout Root", SPOUT[0][0], vec![circle([0.0, SPOUT[0][1]], 32.0)]);
    tip_plane(ai);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Tip Plane" }, "entities": [circle([0.0, 0.0], 14.0)], "name": "Spout Tip" }));
    loft(
        ai,
        "Spout",
        &["Spout Root", "Spout Tip"],
        false,
        json!({ "centerline": "Spout Path",
                "start": { "kind": "NormalToProfile", "length": 1.0 },
                "end": { "kind": "NormalToProfile", "length": 1.0 },
                "thin": { "thickness": WALL, "cap_ends": false } }),
    );
    // The rose's sleeve (16.4 inside) goes 12 back over the tip: the spout
    // must stay 14 across and on the tip's axis there.
    let (_, worst) = round_tip_axis(ai, -14.0, 0.0);
    eprintln!("spout: at most {worst:.2} from the tip's axis 14 back from the tip");
    assert!(worst < 7.5, "the spout swells or bends off the tip's axis behind the tip: {worst}");
    // Through the body's wall into the spout (the spout is 28 inside there).
    let before = volume(ai);
    ai.ok("cylinder", json!({ "base": [-97.0, SPOUT[0][1], 0.0], "axis": "x", "diameter": 26.0, "height": 20.0, "cut": true, "name": "Spout Bore" }));
    assert!(volume(ai) < before - 1.0, "the spout bore took nothing away");
    // The handle: three sections round the D at the back, each square to
    // it, leaving and meeting the body square to its sections.
    let grip = |c: [f64; 2], a: f64, b: f64| oval(c, a, b);
    at_x(ai, "Grip Top", HANDLE[0][0], vec![grip([0.0, HANDLE[0][1]], 12.0, 10.0)]);
    at_y(ai, "Grip Middle", 150.0, vec![grip([153.0, 0.0], 10.0, 12.0)]);
    at_x(ai, "Grip Bottom", HANDLE[10][0], vec![grip([0.0, HANDLE[10][1]], 12.0, 10.0)]);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [spline(HANDLE.to_vec(), false)], "name": "Handle Path" }));
    loft(
        ai,
        "Handle",
        &["Grip Top", "Grip Middle", "Grip Bottom"],
        false,
        json!({ "centerline": "Handle Path",
                "start": { "kind": "NormalToProfile", "length": 1.0 },
                "end": { "kind": "NormalToProfile", "length": 1.0 } }),
    );
    // The fill opening: a neck on the top and the hole through it.
    let top = BODY[3].0;
    ai.ok("cylinder", json!({ "base": [NECK_X, top - WALL / 2.0, 0.0], "axis": "y", "diameter": NECK[0], "height": NECK_TOP - top + WALL / 2.0, "name": "Neck" }));
    let before = volume(ai);
    ai.ok("cylinder", json!({ "base": [NECK_X, top - 10.0, 0.0], "axis": "y", "diameter": NECK[1], "height": NECK_TOP - top + 11.0, "cut": true, "name": "Fill Hole" }));
    assert!(volume(ai) < before - 1.0, "the fill hole took nothing away");
    let n = bodies(ai);
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("can body: {n} bodies, {} mm³, box {}", m["volume_mm3"], m["bounding_box"]);
    assert_eq!(n, 1, "the spout and the handle should join the body");
    mat(ai, "ABS", "green high gloss plastic");
    props(ai, "WC-001", "Can body with spout and handle");
    ai.save("Can Body.mendy");
    if std::env::var("MENDY_BODY_VIEWS").is_ok() {
        for v in ["front", "top", "right", "trimetric"] {
            snap(ai, &format!("Can Body {v}"), v);
        }
    }
}

/// The rose, made in place on the spout's tip: a sleeve over the tip
/// flaring to a domed face pierced with holes.
fn rose(ai: &mut Ai) {
    ai.part();
    tip_plane(ai);
    let point = || json!({ "type": "point", "at": [0.0, 0.0] });
    at_tip(ai, "Rose Sleeve", -12.0, vec![circle([0.0, 0.0], 20.0)]);
    at_tip(ai, "Rose Neck", 0.0, vec![circle([0.0, 0.0], 21.0)]);
    at_tip(ai, "Rose Flare", 18.0, vec![circle([0.0, 0.0], 42.0)]);
    at_tip(ai, "Rose Rim", 24.0, vec![circle([0.0, 0.0], 50.0)]);
    at_tip(ai, "Rose Crown", 29.0, vec![point()]);
    loft(ai, "Rose Loft", &["Rose Sleeve", "Rose Neck", "Rose Flare", "Rose Rim", "Rose Crown"], false, json!({ "start": { "kind": "NormalToProfile", "length": 1.0 }, "end": { "kind": "NormalToProfile", "length": 1.0 } }));
    // Hollowed by a loft of the same kind 2 mm inside; the sleeve fits
    // over the spout's tip (14 across there, a little more behind it).
    at_tip(ai, "Bore Sleeve", -13.0, vec![circle([0.0, 0.0], 16.4)]);
    at_tip(ai, "Bore Neck", 0.0, vec![circle([0.0, 0.0], 17.4)]);
    at_tip(ai, "Bore Flare", 18.0, vec![circle([0.0, 0.0], 38.0)]);
    at_tip(ai, "Bore Rim", 23.0, vec![circle([0.0, 0.0], 46.0)]);
    at_tip(ai, "Bore Crown", 27.0, vec![point()]);
    loft(ai, "Rose Hollow", &["Bore Sleeve", "Bore Neck", "Bore Flare", "Bore Rim", "Bore Crown"], true, json!({ "start": { "kind": "NormalToProfile", "length": 1.0 }, "end": { "kind": "NormalToProfile", "length": 1.0 } }));
    // The spout's tip goes in 12 (14 across, at most 7.5 from the axis
    // there): the sleeve must stay wider than that all along.
    let (inside, _) = round_tip_axis(ai, -11.5, 0.0);
    eprintln!("rose: at least {inside:.2} from the tip's axis inside the sleeve");
    assert!(inside > 7.6, "the rose's sleeve narrows onto the spout: {inside}");
    // The holes: one in the middle, rings of 8 and 14, cut back into the
    // dome from a plane in front of it.
    let mut holes = vec![circle([0.0, 0.0], 1.6)];
    for (r, k) in [(8.0, 8), (15.0, 14)] {
        for i in 0..k {
            let t = std::f64::consts::TAU * i as f64 / k as f64;
            holes.push(circle([r * t.cos(), r * t.sin()], 1.6));
        }
    }
    at_tip(ai, "Rose Holes", 40.0, holes);
    let before = volume(ai);
    ai.ok("extrude", json!({ "sketch": "Rose Holes", "depth": 16, "cut": true, "name": "Rose Holes Cut" }));
    let after = volume(ai);
    eprintln!("rose holes: {before:.0} → {after:.0} mm³ ({:.1} each)", (before - after) / 23.0);
    assert!(after < before - 10.0, "the rose's holes took nothing away");
    assert_eq!(bodies(ai), 1);
    mat(ai, "ABS", "yellow high gloss plastic");
    props(ai, "WC-002", "Rose");
    ai.save("Rose.mendy");
}

/// The fill cap, made in place on the neck: a skirt rounded over the top
/// by a loft to a point, ribbed round the outside for the fingers.
fn fill_cap(ai: &mut Ai) {
    ai.part();
    let c = [NECK_X, 0.0];
    at_y(ai, "Cap Base", NECK_TOP - 8.0, vec![circle(c, 58.0)]);
    at_y(ai, "Cap Shoulder", NECK_TOP + 2.0, vec![circle(c, 56.0)]);
    at_y(ai, "Cap Crown", NECK_TOP + 12.0, vec![json!({ "type": "point", "at": c })]);
    loft(ai, "Cap Loft", &["Cap Base", "Cap Shoulder", "Cap Crown"], false, json!({ "start": { "kind": "NormalToProfile", "length": 1.0 }, "end": { "kind": "NormalToProfile", "length": 1.0 } }));
    let before = volume(ai);
    ai.ok("cylinder", json!({ "base": [NECK_X, NECK_TOP - 9.0, 0.0], "axis": "y", "diameter": NECK[0] + 0.6, "height": 10.0, "cut": true, "name": "Cap Bore" }));
    assert!(volume(ai) < before - 1.0, "the cap bore took nothing away");
    let before = volume(ai);
    for i in 0..24 {
        let t = std::f64::consts::TAU * i as f64 / 24.0;
        ai.ok("cylinder", json!({ "base": [NECK_X + 30.0 * t.cos(), NECK_TOP - 7.0, 30.0 * t.sin()], "axis": "y", "diameter": 2.4, "height": 7.5, "name": format!("Rib {}", i + 1) }));
    }
    let m = ai.ok("mass_properties", json!({}));
    eprintln!("cap: {} bodies, {} mm³ ({:.0} of ribs)", m["bodies"], m["volume_mm3"], volume(ai) - before);
    assert_eq!(bodies(ai), 1);
    mat(ai, "ABS", "yellow high gloss plastic");
    props(ai, "WC-003", "Fill cap");
    ai.save("Fill Cap.mendy");
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    for name in ["Can Body", "Rose", "Fill Cap"] {
        let f = ai.file(&format!("{name}.mendy"));
        ai.ok("insert_component", json!({ "path": f, "position": [0.0, 0.0, 0.0], "rotation_deg": [0.0, 0.0, 0.0], "fixed": true }));
    }
    report_overlaps(ai, "assembled");
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Watering Can.mendyasm");
    for v in ["isometric", "front", "top", "right"] {
        snap(ai, &format!("Watering Can {v}"), v);
    }
}

#[test]
#[ignore]
fn watering_can() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_CAN").expect("MENDY_CAN=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, fn(&mut Ai))> = vec![("Can Body", can_body), ("Rose", rose), ("Fill Cap", fill_cap)];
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
