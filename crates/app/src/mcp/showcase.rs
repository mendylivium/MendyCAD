//! A showcase made with the AI's own commands: a 5" FPV quad copter, sized
//! after the open-source TBS Source One V5 frame (GPL-3.0; only its published
//! sizes are used, the design here is our own): 226 mm motor to motor, 6 mm
//! arms, 3 mm bottom and 2 mm top plate, 30 mm standoffs, 30.5 mm stack,
//! 2306 motors, 5" three-blade props, a 6S battery.
//!
//! `MENDY_SHOWCASE=<folder> cargo test -p mendy-cad --lib showcase -- --ignored`

use serde_json::{Value, json};

use super::perform;
use crate::state::Cad;

struct Ai(Cad, mendy_kernel::Kernel, std::path::PathBuf);

impl Ai {
    #[track_caller]
    fn ok(&mut self, tool: &str, args: Value) -> Value {
        let v = perform(&mut self.0, &mut self.1, tool, &args);
        assert!(v.get("isError").is_none(), "{tool} {args}: {v}");
        serde_json::from_str(v["content"][0]["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null)
    }
    fn part(&mut self) {
        self.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
    }
    fn file(&self, name: &str) -> String {
        self.2.join(name).to_string_lossy().into_owned()
    }
    fn save(&mut self, name: &str) {
        let f = self.file(name);
        self.ok("save_document", json!({ "path": f, "overwrite": true }));
    }

    fn faces(&mut self) -> Vec<Value> {
        self.ok("list_faces", json!({}))["faces"].as_array().cloned().unwrap_or_default()
    }
    /// The faces for which `pick` says yes.
    fn faces_where(&mut self, pick: impl Fn(&Value) -> bool) -> Vec<u64> {
        self.faces().iter().filter(|f| pick(f)).filter_map(|f| f["index"].as_u64()).collect()
    }
    /// The planar face whose normal is `n` and center is furthest along it.
    fn top(&mut self, n: [f64; 3]) -> Value {
        let dot = |v: &Value, n: [f64; 3]| (0..3).map(|i| v[i].as_f64().unwrap_or(0.0) * n[i]).sum::<f64>();
        self.faces().into_iter().filter(|f| f["kind"] == "plane" && dot(&f["normal"], n) > 0.999).max_by(|a, b| dot(&a["center"], n).total_cmp(&dot(&b["center"], n))).unwrap()
    }
    fn look(&mut self, appearance: &str, faces: Vec<u64>) {
        if faces.is_empty() {
            self.ok("set_appearance", json!({ "appearance": appearance }));
        } else {
            self.ok("set_appearance", json!({ "appearance": appearance, "faces": faces }));
        }
    }
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(0.0))
}

/// Where a world point is in the sketch of a planar face, and the angle of
/// the world's X axis there.
fn on_face(face: &Value, p: [f64; 3]) -> ([f64; 2], f64) {
    let (o, x, y) = (v3(&face["sketch_origin"]), v3(&face["sketch_x"]), v3(&face["sketch_y"]));
    let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    ([dot(d, x), dot(d, y)], dot([1.0, 0.0, 0.0], y).atan2(dot([1.0, 0.0, 0.0], x)).to_degrees())
}

fn circle(c: [f64; 2], d: f64) -> Value {
    json!({ "type": "circle", "center": c, "diameter": d })
}

fn closed(points: &[[f64; 2]]) -> Value {
    json!({ "type": "polyline", "points": points, "closed": true })
}

/// Motor to motor across, and where the arms meet the plates (from the middle).
const WHEELBASE: f64 = 226.0;
const ARM_HOLES: [f64; 2] = [38.0, 50.0];
const STANDOFFS: [[f64; 2]; 4] = [[18.0, 55.0], [-18.0, 55.0], [18.0, -55.0], [-18.0, -55.0]];
const STACK: f64 = 30.5;

fn arm(ai: &mut Ai) {
    ai.part();
    let r = WHEELBASE / 2.0;
    // The arm runs along +X; its motor sits at x = r.
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [closed(&[[30.0, -8.0], [r - 10.0, -6.5], [r - 10.0, 6.5], [30.0, 8.0]])] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 6 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([r, 0.0], 30.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 6 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([30.0, 0.0], 16.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 6 }));
    let mut holes = vec![circle([ARM_HOLES[0], 0.0], 3.2), circle([ARM_HOLES[1], 0.0], 3.2), circle([r, 0.0], 8.0)];
    // 16 × 16 mm motor screws.
    for (x, y) in [(8.0, 8.0), (-8.0, 8.0), (8.0, -8.0), (-8.0, -8.0)] {
        holes.push(circle([r + x, y], 3.2));
    }
    holes.push(json!({ "type": "slot", "from": [62.0, 0.0], "to": [92.0, 0.0], "width": 5 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": holes }));
    ai.ok("extrude", json!({ "sketch": "Sketch4", "cut": true, "end": "mid_plane", "depth": 40 }));
    ai.look("carbon fiber", vec![]);
    ai.save("Arm.mendy");
}

fn bottom_plate(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [closed(&[[-40.0, -60.0], [-24.0, -72.0], [24.0, -72.0], [40.0, -60.0], [40.0, 60.0], [24.0, 72.0], [-24.0, 72.0], [-40.0, 60.0]])] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 3 }));
    let mut holes = vec![];
    let h = STACK / 2.0;
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        holes.push(circle([h * sx, h * sy], 3.2));
        holes.push(circle([10.0 * sx, 10.0 * sy], 2.2));
        for d in ARM_HOLES {
            let k = d / 2f64.sqrt();
            holes.push(circle([k * sx, k * sy], 3.2));
        }
    }
    for s in STANDOFFS {
        holes.push(circle(s, 3.2));
    }
    // Strap slots, and lightening slots fore and aft.
    for y in [-40.0, 40.0] {
        holes.push(json!({ "type": "slot", "from": [-12.0, y], "to": [12.0, y], "width": 4 }));
    }
    ai.ok("create_sketch", json!({ "plane": "top", "entities": holes }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "cut": true, "end": "mid_plane", "depth": 40 }));
    ai.look("carbon fiber", vec![]);
    ai.save("Bottom Plate.mendy");
}

fn top_plate(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [closed(&[[-26.0, -50.0], [-18.0, -62.0], [18.0, -62.0], [26.0, -50.0], [26.0, 50.0], [18.0, 62.0], [-18.0, 62.0], [-26.0, 50.0]])] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 2 }));
    let mut holes: Vec<Value> = STANDOFFS.iter().map(|s| circle(*s, 3.2)).collect();
    // The battery strap goes through these, beside the battery.
    for x in [-19.0, 19.0] {
        holes.push(json!({ "type": "slot", "from": [x, -10.0], "to": [x, 10.0], "width": 3.5 }));
    }
    ai.ok("create_sketch", json!({ "plane": "top", "entities": holes }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "cut": true, "end": "mid_plane", "depth": 40 }));
    // The name, engraved behind the battery.
    let face = ai.top([0.0, 1.0, 0.0]);
    let (at, angle) = on_face(&face, [0.0, 2.0, 49.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": face["index"] }, "entities": [{ "type": "text", "text": "MENDY", "at": at, "height": 6, "align": "center", "angle_deg": angle }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "cut": true, "depth": 0.6 }));
    ai.look("carbon fiber", vec![]);
    ai.save("Top Plate.mendy");
}

fn standoff(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [0, 0], "diameter": 5.8, "sides": 6 }, circle([0.0, 0.0], 2.5)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 30 }));
    ai.look("anodized red aluminum", vec![]);
    ai.save("Standoff M3x30.mendy");
}

fn motor(ai: &mut Ai) {
    ai.part();
    // Base with its arms, bell, shaft and nut, from the bottom up.
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 28.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 3 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([8.0, 8.0], 3.0), circle([-8.0, 8.0], 3.0), circle([8.0, -8.0], 3.0), circle([-8.0, -8.0], 3.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "cut": true, "depth": 2, "reverse": true }));
    let base = ai.top([0.0, 1.0, 0.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": base["index"] }, "entities": [circle(on_face(&base, [0.0, 3.0, 0.0]).0, 27.5)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 14 }));
    let bell = ai.top([0.0, 1.0, 0.0]);
    let c = on_face(&bell, [0.0, 17.0, 0.0]).0;
    // Cooling holes in the top of the bell, six around.
    ai.ok("create_sketch", json!({ "plane": { "face": bell["index"] }, "entities": [circle([c[0] + 8.5, c[1]], 6.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch4", "cut": true, "depth": 1.5 }));
    ai.ok("circular_pattern", json!({ "features": ["Cut-Extrude2"], "axis": "y", "count": 6 }));
    let bell = ai.top([0.0, 1.0, 0.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": bell["index"] }, "entities": [circle(on_face(&bell, [0.0, 17.0, 0.0]).0, 5.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch5", "depth": 12 }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 24 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": [{ "type": "polygon", "center": [0, 0], "diameter": 9.2, "sides": 6 }, circle([0.0, 0.0], 5.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch6", "depth": 5 }));
    ai.ok("show_feature", json!({ "name": "Plane1", "visible": false }));
    ai.look("anodized blue aluminum", vec![]);
    let low = ai.faces_where(|f| f["center"][1].as_f64().unwrap_or(0.0) < 3.01);
    ai.look("anodized black aluminum", low);
    let shaft = ai.faces_where(|f| (f["radius"].as_f64().unwrap_or(0.0) - 2.5).abs() < 0.01 || f["center"][1].as_f64().unwrap_or(0.0) > 23.9);
    ai.look("polished steel", shaft);
    ai.save("Motor 2306.mendy");
}

fn prop(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 13.0), circle([0.0, 0.0], 5.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 7 }));
    // A twisted blade: airfoil sections across it, each turned to the pitch
    // of a 4.3" prop at its radius (steep at the hub, flat at the tip),
    // joined by a loft.
    let pitch = 4.3 * 25.4;
    let mut names = vec![];
    // Radius, chord, thickness, and the height of its middle: near the hub
    // the steep sections sit higher, clear of the motor bell under the hub.
    for (k, (r, chord, thick, mid)) in [(6.0, 8.0, 2.0, 4.0), (20.0, 14.5, 1.7, 5.8), (35.0, 15.0, 1.4, 5.4), (50.0, 11.5, 1.1, 5.0), (62.0, 6.0, 0.8, 4.8)].into_iter().enumerate() {
        let angle = (pitch / (2.0 * std::f64::consts::PI * r)).atan().min(55f64.to_radians());
        // Upper and lower side of the airfoil, from the leading to the trailing edge.
        let n = 5;
        let mut pts: Vec<[f64; 2]> = vec![];
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let x = (t - 0.5) * chord;
            pts.push([x, thick * 0.5 * (1.0 - (2.0 * t - 1.0).powi(2)).sqrt().max(0.05) + thick * 0.15]);
        }
        for i in (1..n).rev() {
            let t = i as f64 / n as f64;
            let x = (t - 0.5) * chord;
            pts.push([x, -thick * 0.25 * (1.0 - (2.0 * t - 1.0).powi(2)).sqrt()]);
        }
        // Turned by the pitch, about the middle of the hub's height. The
        // right plane's sketch x is -Z: the blade moves along it.
        let (c, sn) = (angle.cos(), angle.sin());
        let pts: Vec<[f64; 2]> = pts.iter().map(|p| [p[0] * c - p[1] * sn, p[0] * sn + p[1] * c + mid]).collect();
        let plane = ai.ok("reference_plane", json!({ "base": "right", "offset": r }));
        let _ = plane;
        let pname = format!("Plane{}", k + 1);
        let made = ai.ok("create_sketch", json!({ "plane": { "feature": pname }, "entities": [{ "type": "spline", "points": pts, "closed": true }] }));
        names.push(made["created"].as_str().map(String::from).unwrap_or_else(|| format!("Sketch{}", k + 2)));
    }
    let made = ai.ok("add_feature", json!({ "kind": { "Loft": { "sketches": names, "cut": false, "ruled": false } } }));
    let loft = made["created"].as_str().unwrap_or("Loft1").to_string();
    ai.ok("circular_pattern", json!({ "features": [loft], "axis": "y", "count": 3 }));
    for k in 1..=5 {
        ai.ok("show_feature", json!({ "name": format!("Plane{k}"), "visible": false }));
    }
    ai.look("translucent red plastic", vec![]);
    ai.save("Prop 5x4.3x3.mendy");
}

fn stack(ai: &mut Ai) {
    ai.part();
    let h = STACK / 2.0;
    let holes = |d: f64| [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(x, y)| circle([h * x, h * y], d));
    // ESC below, flight controller above, on soft grommets.
    let mut esc = vec![json!({ "type": "rectangle", "center": [0, 0], "width": 36, "height": 36 })];
    esc.extend(holes(3.2));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": esc }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 1.6 }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 9.6 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": esc.clone() }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 1.6, "merge": false }));
    let mut grommets: Vec<Value> = holes(6.0).to_vec();
    grommets.extend(holes(3.2));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 1.6 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane2" }, "entities": grommets }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 8, "merge": false }));
    // Chips: power stages on the ESC, the processor and gyro on the FC.
    let mut fets = vec![];
    for (x, y) in [(-9.0, -9.0), (9.0, -9.0), (-9.0, 9.0), (9.0, 9.0)] {
        fets.push(json!({ "type": "rectangle", "center": [x, y], "width": 8, "height": 6 }));
    }
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane2" }, "entities": fets }));
    ai.ok("extrude", json!({ "sketch": "Sketch4", "depth": 1.2, "merge": false }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 11.2 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane3" }, "entities": [{ "type": "rectangle", "center": [0, 0], "width": 10, "height": 10 }, { "type": "rectangle", "center": [-9, 9], "width": 4, "height": 4 }, { "type": "rectangle", "center": [0, -15.5], "width": 9, "height": 4 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch5", "depth": 1.4, "merge": false }));
    for k in 1..=3 {
        ai.ok("show_feature", json!({ "name": format!("Plane{k}"), "visible": false }));
    }
    ai.look("black high gloss plastic", vec![]);
    let soft = ai.faces_where(|f| f["kind"] == "cylinder" && (f["radius"].as_f64().unwrap_or(0.0) - 3.0).abs() < 0.01);
    ai.look("silicone", soft);
    let chips = ai.faces_where(|f| { let y = f["center"][1].as_f64().unwrap_or(0.0); (y > 1.61 && y < 2.9 && f["kind"] == "plane") || y > 11.21 });
    ai.look("black low gloss plastic", chips);
    ai.save("Flight Stack.mendy");
}

fn camera(ai: &mut Ai) {
    ai.part();
    // It looks along +Z here; the assembly turns it to the front.
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "center": [0, 0], "width": 19, "height": 19 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 18 }));
    let front = ai.top([0.0, 0.0, 1.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": front["index"] }, "entities": [circle(on_face(&front, [0.0, 0.0, 18.0]).0, 14.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 8 }));
    let lens = ai.top([0.0, 0.0, 1.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": lens["index"] }, "entities": [circle(on_face(&lens, [0.0, 0.0, 26.0]).0, 9.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 0.8, "merge": false }));
    ai.look("orange high gloss plastic", vec![]);
    let barrel = ai.faces_where(|f| f["center"][2].as_f64().unwrap_or(0.0) > 18.01);
    ai.look("black low gloss plastic", barrel);
    let glass = ai.faces_where(|f| f["center"][2].as_f64().unwrap_or(0.0) > 26.01);
    ai.look("blue glass", glass);
    ai.save("FPV Camera.mendy");
}

fn battery(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "rectangle", "center": [0, 0], "width": 35, "height": 75 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 38 }));
    let edges = ai.ok("list_edges", json!({}))["edges"].as_array().cloned().unwrap_or_default();
    let upright: Vec<u64> = edges.iter().filter(|e| (e["length"].as_f64().unwrap_or(0.0) - 38.0).abs() < 0.01).filter_map(|e| e["index"].as_u64()).collect();
    ai.ok("fillet", json!({ "edges": upright, "radius": 4 }));
    // Its label, raised on the side, before and behind the strap.
    let side = ai.top([1.0, 0.0, 0.0]);
    let at = |z: f64| on_face(&side, [17.5, 16.0, z]).0;
    let up = on_face(&side, [17.5, 17.0, 0.0]).0;
    let o = at(0.0);
    let turn = (up[1] - o[1]).atan2(up[0] - o[0]).to_degrees() - 90.0;
    ai.ok("create_sketch", json!({ "plane": { "face": side["index"] }, "entities": [
        { "type": "text", "text": "MENDY", "at": at(24.0), "height": 5, "align": "center", "angle_deg": turn },
        { "type": "text", "text": "6S 1100", "at": at(-25.0), "height": 4, "align": "center", "angle_deg": turn },
    ] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 0.4 }));
    // The XT60 plug at the back.
    let back = ai.top([0.0, 0.0, 1.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": back["index"] }, "entities": [{ "type": "rectangle", "center": on_face(&back, [0.0, 8.0, 37.5]).0, "width": 16, "height": 8 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 15, "merge": false }));
    ai.look("black low gloss plastic", vec![]);
    let label = ai.faces_where(|f| f["center"][0].as_f64().unwrap_or(0.0) > 17.51);
    ai.look("yellow high gloss plastic", label);
    let plug = ai.faces_where(|f| f["center"][2].as_f64().unwrap_or(0.0) > 37.51);
    ai.look("yellow high gloss plastic", plug);
    ai.save("Battery 6S 1100.mendy");
}

fn strap(ai: &mut Ai) {
    ai.part();
    // Around the top plate (y 39 to 41) and the battery on it, through the slots.
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [
        { "type": "rectangle", "corner": [-20.0, 38.0], "width": 40, "height": 43 },
        { "type": "rectangle", "corner": [-18.6, 39.0], "width": 37.2, "height": 41 },
    ] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 20, "end": "mid_plane" }));
    ai.look("black leather", vec![]);
    ai.save("Battery Strap.mendy");
}

fn antenna(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 4.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 50 }));
    let tip = ai.top([0.0, 1.0, 0.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": tip["index"] }, "entities": [circle(on_face(&tip, [0.0, 50.0, 0.0]).0, 11.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 9 }));
    ai.look("red rubber", vec![]);
    ai.save("VTX Antenna.mendy");
}

#[test]
#[ignore]
fn showcase() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_SHOWCASE").expect("MENDY_SHOWCASE=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    for make in [arm, bottom_plate, top_plate, standoff, motor, prop, stack, camera, battery, strap, antenna] {
        make(&mut ai);
    }
    // The assembly: Y is up; the front is -Z.
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let put = |ai: &mut Ai, file: &str, at: [f64; 3], turn: [f64; 3]| {
        let f = ai.file(file);
        ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": turn, "fixed": true }));
    };
    put(&mut ai, "Bottom Plate.mendy", [0.0, 6.0, 0.0], [0.0; 3]);
    let r = WHEELBASE / 2.0 / 2f64.sqrt();
    for (k, a) in [45.0f64, 135.0, 225.0, 315.0].into_iter().enumerate() {
        put(&mut ai, "Arm.mendy", [0.0; 3], [0.0, a, 0.0]);
        let (x, z) = (a.to_radians().cos() * r * 2f64.sqrt(), -a.to_radians().sin() * r * 2f64.sqrt());
        put(&mut ai, "Motor 2306.mendy", [x, 6.0, z], [0.0, 15.0 * k as f64, 0.0]);
        put(&mut ai, "Prop 5x4.3x3.mendy", [x, 23.0, z], [0.0, 40.0 + 37.0 * k as f64, 0.0]);
    }
    for s in STANDOFFS {
        // Sketch y is -Z on the top plane.
        put(&mut ai, "Standoff M3x30.mendy", [s[0], 9.0, -s[1]], [0.0; 3]);
    }
    put(&mut ai, "Top Plate.mendy", [0.0, 39.0, 0.0], [0.0; 3]);
    put(&mut ai, "Flight Stack.mendy", [0.0, 13.0, 0.0], [0.0; 3]);
    put(&mut ai, "FPV Camera.mendy", [0.0, 24.0, -50.0], [-12.0, 180.0, 0.0]);
    put(&mut ai, "Battery 6S 1100.mendy", [0.0, 41.0, 0.0], [0.0; 3]);
    put(&mut ai, "Battery Strap.mendy", [0.0, 0.0, 0.0], [0.0; 3]);
    put(&mut ai, "VTX Antenna.mendy", [0.0, 10.4, 64.0], [35.0, 0.0, 0.0]);
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Quad Drone.mendyasm");
    let s = ai.ok("get_state", json!({}));
    eprintln!("{} components", s["components"].as_array().map_or(0, |c| c.len()));
    let clash = ai.ok("check_interference", json!({}));
    eprintln!("interference: {clash}");
}

// ---------------------------------------------------------------------
// A vertical-axis wind turbine (H-type Darrieus), as a small rooftop one
// is: a base plate with anchor bolts, a tubular tower with flanges and
// gussets, a generator with cooling fins and its name wrapped on, a shaft,
// and a rotor of three straight NACA 0018 blades on struts, 1.2 m across.
// `MENDY_TURBINE=<folder> cargo test -p mendy-cad --lib wind_turbine -- --ignored`
// ---------------------------------------------------------------------

const ROTOR_R: f64 = 600.0;
const BLADE_H: f64 = 1500.0;
const CHORD: f64 = 200.0;
const TOWER_H: f64 = 1500.0;
const BOLT_R: f64 = 120.0;

/// Points around a NACA 00xx airfoil, from the trailing edge over the top
/// and back under it; `x` along the chord, `y` across.
fn naca(chord: f64, t: f64, n: usize) -> Vec<[f64; 2]> {
    let half = |x: f64| 5.0 * t * chord * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3) - 0.1036 * x.powi(4));
    let at = |i: usize| 0.5 * (1.0 - (std::f64::consts::PI * i as f64 / n as f64).cos());
    let mut pts = vec![];
    for i in (1..n).rev() {
        let x = at(i);
        pts.push([x * chord, half(x)]);
    }
    pts.push([0.0, 0.0]);
    for i in 1..n {
        let x = at(i);
        pts.push([x * chord, -half(x)]);
    }
    pts
}

fn base_plate(ai: &mut Ai) {
    ai.part();
    let mut e = vec![json!({ "type": "rectangle", "center": [0, 0], "width": 600, "height": 600 })];
    for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        e.push(circle([240.0 * x, 240.0 * y], 26.0));
        let k = BOLT_R / 2f64.sqrt();
        e.push(circle([k * x, k * y], 22.0));
    }
    ai.ok("create_sketch", json!({ "plane": "top", "entities": e }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 20 }));
    let edges = ai.ok("list_edges", json!({}))["edges"].as_array().cloned().unwrap_or_default();
    let corners: Vec<u64> = edges.iter().filter(|e| (e["length"].as_f64().unwrap_or(0.0) - 20.0).abs() < 0.01).filter_map(|e| e["index"].as_u64()).collect();
    ai.ok("fillet", json!({ "edges": corners, "radius": 30 }));
    ai.look("powder coat grey", vec![]);
    ai.save("Base Plate.mendy");
}

fn tower(ai: &mut Ai) {
    ai.part();
    // Bottom flange, tube, top flange.
    let mut flange = vec![circle([0.0, 0.0], 300.0), circle([0.0, 0.0], 102.0)];
    for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let k = BOLT_R / 2f64.sqrt();
        flange.push(circle([k * x, k * y], 22.0));
    }
    ai.ok("create_sketch", json!({ "plane": "top", "entities": flange }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 12 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 114.0), circle([0.0, 0.0], 102.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": TOWER_H }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": TOWER_H - 12.0 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": [circle([0.0, 0.0], 220.0), circle([0.0, 0.0], 102.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 12 }));
    // Gussets: four triangles between the tube and the bottom flange.
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&[[56.0, 12.0], [140.0, 12.0], [56.0, 180.0]])] }));
    ai.ok("extrude", json!({ "sketch": "Sketch4", "depth": 10, "end": "mid_plane" }));
    ai.ok("circular_pattern", json!({ "features": ["Boss-Extrude4"], "axis": "y", "count": 4 }));
    ai.ok("show_feature", json!({ "name": "Plane1", "visible": false }));
    ai.look("galvanized steel", vec![]);
    ai.save("Tower.mendy");
}

fn generator(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 300.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 180 }));
    // Its name, sunk into the side (a wrap onto the cylinder).
    ai.ok("reference_plane", json!({ "base": "right", "offset": 150 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": [{ "type": "text", "text": "MENDY 1kW", "at": [0, 80], "height": 28, "align": "center" }] }));
    let side = ai.faces_where(|f| f["kind"] == "cylinder" && (f["radius"].as_f64().unwrap_or(0.0) - 150.0).abs() < 0.01);
    ai.ok("add_feature", json!({ "kind": { "Extra": { "Wrap": { "sketch": "Sketch2", "face": side[0], "thickness": 1.5, "deboss": true } } } }));
    // A bearing boss on top, with the bore for the shaft.
    let top = ai.top([0.0, 1.0, 0.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": top["index"] }, "entities": [circle(on_face(&top, [0.0, 180.0, 0.0]).0, 110.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 30 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 40.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch4", "cut": true, "end": "mid_plane", "depth": 500 }));
    // Cooling fins all round, but for where the name is.
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "rectangle", "corner": [-166.0, -3.0], "width": 18, "height": 6 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch5", "depth": 170 }));
    ai.ok("circular_pattern", json!({ "features": ["Boss-Extrude3"], "axis": "y", "count": 24, "skip": [10, 11, 12, 13, 14, 15, 16] }));
    ai.ok("show_feature", json!({ "name": "Plane1", "visible": false }));
    ai.look("car paint blue", vec![]);
    let fins = ai.faces_where(|f| { let c = &f["center"]; (c[0].as_f64().unwrap_or(0.0).powi(2) + c[2].as_f64().unwrap_or(0.0).powi(2)).sqrt() > 150.5 });
    ai.look("brushed aluminum", fins);
    let boss = ai.faces_where(|f| f["center"][1].as_f64().unwrap_or(0.0) > 180.01);
    ai.look("brushed steel", boss);
    ai.save("Generator.mendy");
}

fn shaft(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 40.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 1700 }));
    ai.look("polished steel", vec![]);
    ai.save("Shaft.mendy");
}

fn top_cap(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 80.0), circle([0.0, 0.0], 40.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 30 }));
    let top = ai.top([0.0, 1.0, 0.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": top["index"] }, "entities": [circle(on_face(&top, [0.0, 30.0, 0.0]).0, 80.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 12 }));
    let edges = ai.ok("list_edges", json!({}))["edges"].as_array().cloned().unwrap_or_default();
    let rim: Vec<u64> = edges.iter().filter(|e| e["kind"] == "circle" && e["middle"][1].as_f64().unwrap_or(0.0) > 41.9).filter_map(|e| e["index"].as_u64()).collect();
    ai.ok("fillet", json!({ "edges": rim, "radius": 10 }));
    ai.look("chrome", vec![]);
    ai.save("Top Cap.mendy");
}

fn rotor(ai: &mut Ai) {
    ai.part();
    // A blade at +X, its chord along the way it turns (Z), a quarter of it ahead.
    let pts: Vec<[f64; 2]> = naca(CHORD, 0.18, 24).into_iter().map(|p| [ROTOR_R + p[1], -(p[0] - CHORD / 4.0)]).collect();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "spline", "points": pts, "closed": true }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": BLADE_H }));
    // Struts: flat bars from the hub to the blade, low and high.
    let mut planes = vec![];
    for (k, y) in [300.0, 1200.0].into_iter().enumerate() {
        ai.ok("reference_plane", json!({ "base": "top", "offset": y - 6.0 }));
        planes.push(format!("Plane{}", k + 1));
    }
    for (k, p) in planes.iter().enumerate() {
        ai.ok("create_sketch", json!({ "plane": { "feature": p }, "entities": [{ "type": "rectangle", "corner": [40.0, -22.0], "width": ROTOR_R - 40.0, "height": 44 }] }));
        let _ = k;
    }
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 12 }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 12 }));
    ai.ok("circular_pattern", json!({ "features": ["Boss-Extrude1", "Boss-Extrude2", "Boss-Extrude3"], "axis": "y", "count": 3 }));
    // Hubs on the shaft.
    for (k, y) in [300.0, 1200.0].into_iter().enumerate() {
        ai.ok("reference_plane", json!({ "base": "top", "offset": y - 40.0 }));
        let plane = format!("Plane{}", k + 3);
        ai.ok("create_sketch", json!({ "plane": { "feature": plane }, "entities": [circle([0.0, 0.0], 130.0), circle([0.0, 0.0], 40.0)] }));
    }
    ai.ok("extrude", json!({ "sketch": "Sketch4", "depth": 80 }));
    ai.ok("extrude", json!({ "sketch": "Sketch5", "depth": 80 }));
    for k in 1..=4 {
        ai.ok("show_feature", json!({ "name": format!("Plane{k}"), "visible": false }));
    }
    ai.look("white high gloss plastic", vec![]);
    let metal = ai.faces_where(|f| { let c = &f["center"]; (c[0].as_f64().unwrap_or(0.0).powi(2) + c[2].as_f64().unwrap_or(0.0).powi(2)).sqrt() < ROTOR_R - 30.0 });
    ai.look("brushed aluminum", metal);
    ai.save("Rotor.mendy");
}

fn anchor_bolt(ai: &mut Ai) {
    ai.part();
    // A rod set in concrete below the plate, a washer and a nut above.
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 24.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 160 }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 120 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane1" }, "entities": [circle([0.0, 0.0], 50.0), circle([0.0, 0.0], 24.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 4, "merge": false }));
    ai.ok("reference_plane", json!({ "base": "top", "offset": 124 }));
    ai.ok("create_sketch", json!({ "plane": { "feature": "Plane2" }, "entities": [{ "type": "polygon", "center": [0, 0], "diameter": 41.6, "sides": 6 }, circle([0.0, 0.0], 24.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch3", "depth": 22, "merge": false }));
    ai.ok("show_feature", json!({ "name": "Plane1", "visible": false }));
    ai.ok("show_feature", json!({ "name": "Plane2", "visible": false }));
    ai.look("galvanized steel", vec![]);
    ai.save("Anchor Bolt M24.mendy");
}

fn flange_bolt(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [0, 0], "diameter": 34.6, "sides": 6 }] }));
    ai.ok("extrude", json!({ "sketch": "Sketch1", "depth": 13 }));
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 20.0)] }));
    ai.ok("extrude", json!({ "sketch": "Sketch2", "depth": 45, "reverse": true }));
    ai.look("galvanized steel", vec![]);
    ai.save("Hex Bolt M20.mendy");
}

#[test]
#[ignore]
fn wind_turbine() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_TURBINE").expect("MENDY_TURBINE=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    for make in [base_plate, tower, generator, shaft, top_cap, rotor, anchor_bolt, flange_bolt] {
        make(&mut ai);
    }
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let put = |ai: &mut Ai, file: &str, at: [f64; 3], fixed: bool| {
        let f = ai.file(file);
        ai.ok("insert_component", json!({ "path": f, "position": at, "fixed": fixed }));
    };
    // From the ground up (Y is up).
    put(&mut ai, "Base Plate.mendy", [0.0, 0.0, 0.0], true);
    for (x, z) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        put(&mut ai, "Anchor Bolt M24.mendy", [240.0 * x, -100.0, 240.0 * z], true);
        let k = BOLT_R / 2f64.sqrt();
        put(&mut ai, "Hex Bolt M20.mendy", [k * x, 32.0, k * z], true);
    }
    put(&mut ai, "Tower.mendy", [0.0, 20.0, 0.0], true);
    let gen_y = 20.0 + TOWER_H;
    put(&mut ai, "Generator.mendy", [0.0, gen_y, 0.0], true);
    let shaft_y = gen_y + 60.0;
    put(&mut ai, "Shaft.mendy", [0.0, shaft_y, 0.0], true);
    let rotor_y = gen_y + 260.0;
    put(&mut ai, "Rotor.mendy", [0.0, rotor_y, 0.0], false);
    put(&mut ai, "Top Cap.mendy", [0.0, shaft_y + 1700.0 - 30.0, 0.0], true);
    // The rotor turns about the shaft.
    let list = |ai: &mut Ai, c: &str| ai.ok("list_faces", json!({ "component": c, "kind": "cylinder" }))["faces"].as_array().cloned().unwrap_or_default();
    let hub = list(&mut ai, "Rotor<1>").into_iter().find(|f| (f["radius"].as_f64().unwrap_or(0.0) - 65.0).abs() < 0.01).expect("the hub")["index"].clone();
    let bore = list(&mut ai, "Shaft<1>").into_iter().next().expect("the shaft")["index"].clone();
    ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": hub }, "b": { "face": bore } }));
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": hub }, "profile": "constant", "value": 30 }));
    let m = ai.ok("run_motion", json!({ "duration": 6, "fps": 30, "times": [0, 1] }));
    eprintln!("motion: {m}");
    ai.ok("set_appearance", json!({ "scene": "Courtyard" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Wind Turbine.mendyasm");
    let s = ai.ok("get_state", json!({}));
    eprintln!("{} components, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"]);
    eprintln!("interference: {}", ai.ok("check_interference", json!({})));
}

/// The drone with its props turning, for a video: each prop on its motor's
/// shaft, driven by a motor. `MENDY_SHOWCASE=<folder>` as above.
#[test]
#[ignore]
fn drone_motion() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_SHOWCASE").expect("MENDY_SHOWCASE=<folder>"));
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let f = ai.file("Quad Drone.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    let cyl = |ai: &mut Ai, c: &str| ai.ok("list_faces", json!({ "component": c, "kind": "cylinder" }))["faces"].as_array().cloned().unwrap_or_default();
    for k in 1..=4 {
        let (prop, motor) = (format!("Prop 5x4.3x3<{k}>"), format!("Motor 2306<{k}>"));
        ai.ok("move_component", json!({ "component": prop, "fixed": false }));
        let r = |f: &Value| f["radius"].as_f64().unwrap_or(0.0);
        let hub = cyl(&mut ai, &prop).into_iter().find(|f| (r(f) - 6.5).abs() < 0.01).expect("the hub")["index"].clone();
        let shaft = cyl(&mut ai, &motor).into_iter().find(|f| (r(f) - 2.5).abs() < 0.01).expect("the shaft")["index"].clone();
        ai.ok("add_mate", json!({ "kind": "concentric", "a": { "face": hub }, "b": { "face": shaft } }));
        let hub = cyl(&mut ai, &prop).into_iter().find(|f| (r(f) - 6.5).abs() < 0.01).unwrap()["index"].clone();
        // Neighbouring props turn opposite ways, as on a real quad.
        ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": hub }, "profile": "constant", "value": 90, "reverse": k % 2 == 0, "relative_to": motor }));
    }
    let m = ai.ok("run_motion", json!({ "duration": 6, "fps": 30, "times": [1] }));
    assert!(m["stopped"].is_null(), "{m}");
    ai.save("Quad Drone Motion.mendyasm");
}
