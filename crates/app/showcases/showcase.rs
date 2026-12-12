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

pub(super) struct Ai(pub(super) Cad, pub(super) mendy_kernel::Kernel, pub(super) std::path::PathBuf);

impl Ai {
    #[track_caller]
    pub(super) fn ok(&mut self, tool: &str, args: Value) -> Value {
        let v = perform(&mut self.0, &mut self.1, tool, &args);
        assert!(v.get("isError").is_none(), "{tool} {args}: {v}");
        serde_json::from_str(v["content"][0]["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null)
    }
    pub(super) fn part(&mut self) {
        self.ok("new_document", json!({ "kind": "part", "discard_changes": true }));
    }
    pub(super) fn file(&self, name: &str) -> String {
        self.2.join(name).to_string_lossy().into_owned()
    }
    pub(super) fn save(&mut self, name: &str) {
        let f = self.file(name);
        self.ok("save_document", json!({ "path": f, "overwrite": true }));
    }

    pub(super) fn faces(&mut self) -> Vec<Value> {
        self.ok("list_faces", json!({}))["faces"].as_array().cloned().unwrap_or_default()
    }
    /// The faces for which `pick` says yes.
    pub(super) fn faces_where(&mut self, pick: impl Fn(&Value) -> bool) -> Vec<u64> {
        self.faces().iter().filter(|f| pick(f)).filter_map(|f| f["index"].as_u64()).collect()
    }
    /// The planar face whose normal is `n` and center is furthest along it.
    pub(super) fn top(&mut self, n: [f64; 3]) -> Value {
        let dot = |v: &Value, n: [f64; 3]| (0..3).map(|i| v[i].as_f64().unwrap_or(0.0) * n[i]).sum::<f64>();
        self.faces().into_iter().filter(|f| f["kind"] == "plane" && dot(&f["normal"], n) > 0.999).max_by(|a, b| dot(&a["center"], n).total_cmp(&dot(&b["center"], n))).unwrap()
    }
    pub(super) fn look(&mut self, appearance: &str, faces: Vec<u64>) {
        if faces.is_empty() {
            self.ok("set_appearance", json!({ "appearance": appearance }));
        } else {
            self.ok("set_appearance", json!({ "appearance": appearance, "faces": faces }));
        }
    }
}

pub(super) fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(0.0))
}

/// Where a world point is in the sketch of a planar face, and the angle of
/// the world's X axis there.
pub(super) fn on_face(face: &Value, p: [f64; 3]) -> ([f64; 2], f64) {
    let (o, x, y) = (v3(&face["sketch_origin"]), v3(&face["sketch_x"]), v3(&face["sketch_y"]));
    let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    ([dot(d, x), dot(d, y)], dot([1.0, 0.0, 0.0], y).atan2(dot([1.0, 0.0, 0.0], x)).to_degrees())
}

pub(super) fn circle(c: [f64; 2], d: f64) -> Value {
    json!({ "type": "circle", "center": c, "diameter": d })
}

pub(super) fn closed(points: &[[f64; 2]]) -> Value {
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

// ---------------------------------------------------------------------
// An Orange Pi One in a case of our own design: the board (69 × 48 mm, its
// connectors where the published drawings put them, sizes approximate),
// and a two-part case with feet, bosses, vents, port openings, a lip and
// groove, and an angular look. Y is up.
// `MENDY_OPI=<folder> cargo test -p mendy-cad --lib orange_pi -- --ignored`
// ---------------------------------------------------------------------

const PCB: f64 = 1.6;
/// Mounting holes, [x, z] from the middle of the board.
const OPI_HOLES: [[f64; 2]; 4] = [[31.5, 21.0], [-31.5, 21.0], [31.5, -21.0], [-31.5, -21.0]];
/// The case: half its outer size in x and z, how much its corners are cut,
/// the wall, and the heights of its two halves.
const CASE: [f64; 2] = [38.7, 28.2];
const CUT: f64 = 5.0;
const WALL: f64 = 2.2;
const LOW_H: f64 = 16.0;
const TOP_H: f64 = 12.0;
/// Where the board's underside is above the bottom of the case.
const BOARD_Y: f64 = WALL + 4.0;

/// The outline of the case, in the sketch of the top plane (its y is -z).
fn octagon() -> Value {
    let (x, z, c) = (CASE[0], CASE[1], CUT);
    closed(&[[-x, -z + c], [-x + c, -z], [x - c, -z], [x, -z + c], [x, z - c], [x - c, z], [-x + c, z], [-x, z - c]])
}

fn opi_board(ai: &mut Ai) {
    ai.part();
    ai.ok("box", json!({ "corner": [-34.5, 0, -24], "size": [69, PCB, 48], "name": "PCB" }));
    let holes: Vec<Value> = OPI_HOLES.iter().map(|h| json!([h[0], PCB, h[1]])).collect();
    ai.ok("hole", json!({ "positions": holes, "diameter": 3.0 }));
    let t = PCB;
    // [name, center, size, look]
    let parts: [(&str, [f64; 3], [f64; 3], &str); 12] = [
        ("H3 SoC", [-2.0, t + 0.6, 0.0], [14.0, 1.2, 14.0], "black low gloss plastic"),
        ("DDR3", [-18.0, t + 0.5, 2.0], [9.0, 1.0, 13.0], "black low gloss plastic"),
        ("RJ45", [25.25, t + 6.75, -10.0], [21.5, 13.5, 16.0], "polished steel"),
        ("USB A", [29.5, t + 3.5, 8.0], [14.0, 7.0, 13.0], "polished steel"),
        ("HDMI", [-20.0, t + 3.0, -19.25], [15.0, 6.0, 11.5], "polished steel"),
        ("Micro USB", [-3.0, t + 1.4, -21.5], [7.5, 2.8, 5.5], "polished steel"),
        ("DC Jack", [8.0, t + 3.25, -19.0], [9.0, 6.5, 11.0], "black high gloss plastic"),
        ("GPIO Header", [-2.0, t + 1.25, 20.5], [50.8, 2.5, 5.08], "black high gloss plastic"),
        ("MicroSD", [-27.5, -0.9, 0.0], [15.0, 1.8, 14.0], "brushed steel"),
        ("CSI", [-30.0, t + 1.5, -10.0], [4.0, 3.0, 16.0], "ivory low gloss plastic"),
        ("Power LED", [12.0, t + 0.4, 10.0], [1.6, 0.8, 0.8], "LED red"),
        ("Status LED", [12.0, t + 0.4, 12.0], [1.6, 0.8, 0.8], "LED green"),
    ];
    for (name, c, s, _) in parts {
        ai.ok("box", json!({ "center": c, "size": s, "merge": false, "name": name }));
    }
    // The 40 pins, 2.54 apart in two rows.
    ai.ok("box", json!({ "center": [-2.0 - 9.5 * 2.54, t + 4.0, 20.5 - 1.27], "size": [0.64, 6.0, 0.64], "merge": false, "name": "Pin" }));
    ai.ok("linear_pattern", json!({ "features": ["Pin"], "direction": "x", "spacing": 2.54, "count": 20, "direction2": "z", "spacing2": 2.54, "count2": 2 }));
    ai.look("black low gloss plastic", vec![]);
    let s = ai.ok("get_state", json!({}));
    let bodies = s["bodies"].as_array().map_or(0, |b| b.len());
    eprintln!("board bodies: {bodies}");
    for (i, (_, _, _, look)) in parts.iter().enumerate() {
        ai.ok("set_appearance", json!({ "appearance": look, "body": i + 1 }));
    }
    for b in parts.len() + 1..bodies {
        ai.ok("set_appearance", json!({ "appearance": "gold", "body": b }));
    }
    ai.ok("set_appearance", json!({ "appearance": "green high gloss plastic", "body": 0 }));
    ai.save("Orange Pi One.mendy");
}

fn case_bottom(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [octagon()], "name": "Outline" }));
    ai.ok("extrude", json!({ "sketch": "Outline", "depth": LOW_H, "name": "Body" }));
    ai.ok("shell", json!({ "thickness": WALL, "faces": [[0.0, LOW_H, 0.0]], "name": "Shell" }));
    // Bosses the board sits on.
    for (i, h) in OPI_HOLES.iter().enumerate() {
        ai.ok("add_feature", json!({ "kind": { "Extra": { "MountingBoss": { "face": [0.0, WALL, 0.0], "at": [h[0], WALL, h[1]], "diameter": 6.0, "height": 4.0, "hole": 2.5, "hole_depth": 4.0, "fins": 3, "fin_length": 2.5, "fin_height": 3.0, "fin_thickness": 1.0 } } }, "name": format!("Boss{}", i + 1) }));
    }
    // Openings for the connectors (world boxes through the walls).
    let y0 = BOARD_Y + PCB - 0.3;
    let cut = |ai: &mut Ai, name: &str, lo: [f64; 3], hi: [f64; 3]| {
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let s = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        ai.ok("box", json!({ "center": c, "size": s, "cut": true, "name": name }));
    };
    cut(ai, "RJ45 opening", [34.0, y0, -18.5], [41.0, LOW_H + 1.0, -1.5]);
    cut(ai, "USB opening", [34.0, y0, 1.0], [41.0, y0 + 7.8, 15.0]);
    cut(ai, "HDMI opening", [-28.0, y0, -31.0], [-12.0, y0 + 6.8, -25.0]);
    cut(ai, "Micro USB opening", [-7.5, y0, -31.0], [1.5, y0 + 3.6, -25.0]);
    cut(ai, "DC opening", [3.0, y0, -31.0], [13.0, y0 + 7.3, -25.0]);
    cut(ai, "MicroSD slot", [-41.0, BOARD_Y - 2.6, -8.5], [-35.0, BOARD_Y + 0.2, 8.5]);
    // Air in along the header side.
    ai.ok("add_feature", json!({ "kind": { "Extra": { "Vent": { "face": [0.0, 9.0, CASE[1]], "at": [-4.0, 10.0, CASE[1]], "angle_deg": 90, "width": 40, "length": 6, "slot": 2, "rib": 2, "depth": 0 } } }, "name": "Side Vent" }));
    // The lip the top fits over.
    ai.ok("add_feature", json!({ "kind": { "Extra": { "LipGroove": { "face": [-CASE[0] + WALL / 2.0, LOW_H, 0.0], "lip": true, "height": 1.5, "width": 1.0, "clearance": 0.1 } } }, "name": "Lip" }));
    // Angular feet under the corners, narrowing downwards.
    let under = ai.top([0.0, -1.0, 0.0]);
    let mut feet = vec![];
    for (sx, sz) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let pts: Vec<[f64; 2]> = [[24.0, 14.0], [34.0, 14.0], [34.0, 22.0], [28.0, 24.0], [24.0, 24.0]].iter().map(|p| on_face(&under, [p[0] * sx, 0.0, p[1] * sz]).0).collect();
        feet.push(closed(&pts));
    }
    ai.ok("create_sketch", json!({ "plane": { "face": [0.0, 0.0, 0.0] }, "entities": feet, "name": "Feet sketch" }));
    ai.ok("extrude", json!({ "sketch": "Feet sketch", "depth": 4.0, "draft_deg": 12.0, "name": "Feet" }));
    // An accent band around the side: split there, and colored.
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "line", "from": [-60, 5.5], "to": [60, 5.5] }, { "type": "line", "from": [-60, 7.5], "to": [60, 7.5] }], "name": "Band" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "SplitLine": { "sketch": "Band", "faces": [] } } }, "name": "Accent Split" }));
    ai.look("black high gloss plastic", vec![]);
    let band = ai.faces_where(|f| {
        let c = v3(&f["center"]);
        let n = v3(&f["normal"]);
        n[1].abs() < 0.1 && (c[1] - 6.5).abs() < 0.6 && (c[0].abs() > CASE[0] - 0.5 || c[2].abs() > CASE[1] - 0.5 || c[0].abs() + c[2].abs() > CASE[0] + CASE[1] - CUT - 1.0)
    });
    eprintln!("band faces: {}", band.len());
    ai.look("orange high gloss plastic", band);
    ai.save("Case Bottom.mendy");
}

fn case_top(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [octagon()], "name": "Outline" }));
    ai.ok("extrude", json!({ "sketch": "Outline", "depth": TOP_H, "name": "Body" }));
    // The upper edges bevelled.
    let (x, z, c) = (CASE[0], CASE[1], CUT);
    let edges = json!([[x, TOP_H, 0.0], [-x, TOP_H, 0.0], [0.0, TOP_H, z], [0.0, TOP_H, -z], [x - c / 2.0, TOP_H, z - c / 2.0], [-x + c / 2.0, TOP_H, z - c / 2.0], [x - c / 2.0, TOP_H, -z + c / 2.0], [-x + c / 2.0, TOP_H, -z + c / 2.0]]);
    ai.ok("chamfer", json!({ "edges": edges, "distance": 2.5, "name": "Bevel" }));
    ai.ok("shell", json!({ "thickness": WALL, "faces": [[0.0, 0.0, 0.0]], "name": "Shell" }));
    // The rest of the network socket's opening, and a window over the header.
    let rj_top = BOARD_Y + PCB + 13.5 - LOW_H + 0.4;
    ai.ok("box", json!({ "corner": [34.0, -1.0, -18.5], "size": [7.0, rj_top + 1.0, 17.0], "cut": true, "name": "RJ45 opening" }));
    ai.ok("box", json!({ "corner": [-28.5, TOP_H - WALL - 1.0, 17.0], "size": [53.0, 4.0, 7.0], "cut": true, "name": "Header window" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "Vent": { "face": [0.0, TOP_H, 0.0], "at": [-12.0, TOP_H, -6.0], "angle_deg": 90, "width": 26, "length": 22, "slot": 2, "rib": 2, "depth": 0 } } }, "name": "Top Vent" }));
    ai.ok("add_feature", json!({ "kind": { "Extra": { "LipGroove": { "face": [-CASE[0] + WALL / 2.0, 0.0, 0.0], "lip": false, "height": 1.5, "width": 1.0, "clearance": 0.1 } } }, "name": "Groove" }));
    // Two chevrons and the name on top.
    let top = ai.top([0.0, 1.0, 0.0]);
    let chevron = |dx: f64| -> Value {
        let p = [[12.0, -14.0], [20.0, -14.0], [28.0, -4.0], [20.0, 6.0], [12.0, 6.0], [20.0, -4.0]];
        closed(&p.iter().map(|q| on_face(&top, [q[0] + dx, TOP_H, q[1]]).0).collect::<Vec<_>>())
    };
    ai.ok("create_sketch", json!({ "plane": { "face": [10.0, TOP_H, 10.0] }, "entities": [chevron(0.0), chevron(-16.0)], "name": "Chevrons" }));
    ai.ok("extrude", json!({ "sketch": "Chevrons", "depth": 1.2, "name": "Chevron ridges" }));
    let (at, turn) = on_face(&top, [-30.0, TOP_H, 12.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": [10.0, TOP_H, 10.0] }, "entities": [{ "type": "text", "text": "ORANGE PI ONE", "at": at, "height": 4.0, "angle_deg": turn }], "name": "Name" }));
    ai.ok("extrude", json!({ "sketch": "Name", "depth": 0.6, "name": "Name emboss" }));
    ai.look("black high gloss plastic", vec![]);
    let raised = ai.faces_where(|f| v3(&f["normal"])[1] > 0.99 && v3(&f["center"])[1] > TOP_H + 0.3);
    ai.look("orange high gloss plastic", raised);
    ai.save("Case Top.mendy");
}

#[test]
#[ignore]
fn orange_pi() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_OPI").expect("MENDY_OPI=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    for make in [opi_board, case_bottom, case_top] {
        make(&mut ai);
        let s = ai.ok("mass_properties", json!({}));
        eprintln!("{}: volume {} (build {}), errors {:?}, bodies {}", ai.0.doc.name, s["volume_mm3"], ai.0.out.volume, ai.0.out.errors, ai.0.out.bodies.len());
    }
    for (name, file) in [("Case Bottom.mendy", "Case Bottom.3mf"), ("Case Top.mendy", "Case Top.3mf")] {
        let f = ai.file(name);
        ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
        let out = ai.file(file);
        ai.ok("export", json!({ "path": out, "overwrite": true }));
    }
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let put = |ai: &mut Ai, file: &str, at: [f64; 3]| {
        let f = ai.file(file);
        ai.ok("insert_component", json!({ "path": f, "position": at, "fixed": true }));
    };
    put(&mut ai, "Case Bottom.mendy", [0.0, 0.0, 0.0]);
    put(&mut ai, "Orange Pi One.mendy", [0.0, BOARD_Y, 0.0]);
    put(&mut ai, "Case Top.mendy", [0.0, LOW_H, 0.0]);
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Orange Pi Case.mendyasm");
    eprintln!("interference: {}", ai.ok("check_interference", json!({})));
    ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    ai.save("Orange Pi Case.mendydrw");
    let f = ai.file("Case Bottom.mendy");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "dimensions": true }));
    ai.save("Case Bottom.mendydrw");
}

// ---------------------------------------------------------------------
// A single-cylinder four-stroke engine, sized like the small engines of
// garden machines (68 mm bore, 45 mm stroke, 163 cc, as the Honda GX160
// is published; the design here is our own): crankcase and finned
// cylinder, head with a belt-driven overhead cam, two valves with springs,
// piston with rings and pin, connecting rod with cap and bolts, crankshaft
// with counterweights, flywheel with fan blades, spark plug, gasket, belt.
// Built in place: Y is up along the cylinder, the crank turns about Z.
// `MENDY_ENGINE=<folder> cargo test -p mendy-cad --lib single_cylinder_engine -- --ignored`
// ---------------------------------------------------------------------

const BORE: f64 = 68.0;
const CRANK_R: f64 = 22.5;
const ROD_L: f64 = 80.0;
/// The piston pin at top dead centre, the deck, the head's underside.
const PIN_Y: f64 = CRANK_R + ROD_L;
const DECK: f64 = 129.5;
const HEAD_Y: f64 = DECK + 1.0;
/// The camshaft's axis, the base circle of its cams and their lift.
const CAM_Y: f64 = 200.0;
const CAM_BASE: f64 = 13.0;
const LIFT: f64 = 6.0;
/// Valves along the cam, at z = ∓13 (intake, exhaust).
const VALVE_Z: f64 = 13.0;
/// Where the noses of the intake and exhaust cams point at the start (degrees from +x).
const NOSE_IN: f64 = 135.0;
const NOSE_EX: f64 = 45.0;

/// Points around the convex hull of circles (center, radius).
pub(super) fn hull(circles: &[([f64; 2], f64)]) -> Vec<[f64; 2]> {
    let mut pts: Vec<[f64; 2]> = vec![];
    for (c, r) in circles {
        for i in 0..72 {
            let a = std::f64::consts::TAU * i as f64 / 72.0;
            pts.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    }
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<[f64; 2]> = vec![];
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 1e-9 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<[f64; 2]> = vec![];
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 1e-9 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// A box between two corners.
pub(super) fn block_between(ai: &mut Ai, name: &str, lo: [f64; 3], hi: [f64; 3], cut: bool) {
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    ai.ok("box", json!({ "corner": lo, "size": size, "cut": cut, "name": name }));
}

pub(super) fn cyl(ai: &mut Ai, name: &str, base: [f64; 3], axis: &str, d: f64, h: f64, cut: bool) {
    ai.ok("cylinder", json!({ "base": base, "axis": axis, "diameter": d, "height": h, "cut": cut, "name": name }));
}

fn engine_block(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Crankcase", [-60.0, -60.0, -42.0], [60.0, 40.0, 42.0], false);
    ai.ok("fillet", json!({ "edges": [[60.0, -10.0, 42.0], [-60.0, -10.0, 42.0], [60.0, -10.0, -42.0], [-60.0, -10.0, -42.0]], "radius": 10, "name": "Case corners" }));
    cyl(ai, "Barrel", [0.0, 30.0, 0.0], "y", 86.0, DECK - 30.0, false);
    block_between(ai, "Deck", [-50.0, 121.0, -50.0], [50.0, DECK, 50.0], false);
    block_between(ai, "Fin", [-58.0, 50.0, -50.0], [58.0, 52.5, 50.0], false);
    ai.ok("linear_pattern", json!({ "features": ["Fin"], "direction": "y", "spacing": 8, "count": 9, "name": "Fins" }));
    block_between(ai, "Base", [-90.0, -70.0, -55.0], [90.0, -60.0, 55.0], false);
    let feet: Vec<Value> = [[75.0, 42.0], [-75.0, 42.0], [75.0, -42.0], [-75.0, -42.0]].iter().map(|p| json!([p[0], -60.0, p[1]])).collect();
    ai.ok("hole", json!({ "positions": feet, "diameter": 10.0, "name": "Mounting holes" }));
    // Inside: room for the crank, the bore, the main bearings.
    cyl(ai, "Crank room", [0.0, 0.0, -32.0], "z", 108.0, 64.0, true);
    cyl(ai, "Bore", [0.0, 25.0, 0.0], "y", BORE, DECK - 25.0 + 1.0, true);
    cyl(ai, "Main bearings", [0.0, 0.0, -50.0], "z", 25.0, 100.0, true);
    let bolts: Vec<Value> = [[33.0, 33.0], [-33.0, 33.0], [33.0, -33.0], [-33.0, -33.0]].iter().map(|p| json!([p[0], DECK, p[1]])).collect();
    ai.ok("hole", json!({ "positions": bolts, "diameter": 6.8, "depth": 30.0, "name": "Head bolt holes" }));
    // Oil drain plug boss.
    cyl(ai, "Drain boss", [60.0, -48.0, 0.0], "x", 16.0, 6.0, false);
    cyl(ai, "Drain", [55.0, -48.0, 0.0], "x", 8.0, 12.0, true);
    // The name on the side of the crankcase.
    let side = ai.top([0.0, 0.0, 1.0]);
    let (at, turn) = on_face(&side, [-36.0, -30.0, 42.0]);
    ai.ok("create_sketch", json!({ "plane": { "face": [0.0, -30.0, 42.0] }, "entities": [{ "type": "text", "text": "MENDY 163", "at": at, "height": 9.0, "angle_deg": turn }], "name": "Name" }));
    ai.ok("extrude", json!({ "sketch": "Name", "depth": 0.8, "name": "Name emboss" }));
    ai.look("brushed aluminum", vec![]);
    ai.save("Engine Block.mendy");
}

fn cylinder_head(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Head", [-50.0, HEAD_Y, -50.0], [50.0, 170.0, 50.0], false);
    // Fins on both sides, and flanges for the ports.
    block_between(ai, "Head Fin", [50.0, HEAD_Y + 3.0, -43.25], [62.0, 167.0, -40.75], false);
    ai.ok("linear_pattern", json!({ "features": ["Head Fin"], "direction": "z", "spacing": 12, "count": 8, "name": "Head Fins" }));
    ai.ok("mirror", json!({ "features": ["Head Fin", "Head Fins"], "plane": "right", "name": "Fins other side" }));
    block_between(ai, "Intake flange", [-14.0, 140.0, -56.0], [14.0, 160.0, -50.0], false);
    block_between(ai, "Exhaust flange", [-14.0, 140.0, 50.0], [14.0, 160.0, 56.0], false);
    // Cam towers.
    for (n, z) in [("Tower front", -30.0), ("Tower middle", 0.0), ("Tower back", 30.0)] {
        let half = if z == 0.0 { 4.0 } else { 5.0 };
        block_between(ai, n, [-12.0, 170.0, z - half], [12.0, CAM_Y + 14.0, z + half], false);
    }
    cyl(ai, "Cam bore", [0.0, CAM_Y, -50.0], "z", 22.0, 100.0, true);
    cyl(ai, "Chamber", [0.0, HEAD_Y, 0.0], "y", 66.0, 7.0, true);
    cyl(ai, "Intake port", [0.0, HEAD_Y + 7.0, -VALVE_Z], "y", 23.0, 12.5, true);
    cyl(ai, "Intake runner", [0.0, 150.0, -60.0], "z", 23.0, 60.0 - VALVE_Z, true);
    cyl(ai, "Exhaust port", [0.0, HEAD_Y + 7.0, VALVE_Z], "y", 19.0, 12.5, true);
    cyl(ai, "Exhaust runner", [0.0, 150.0, VALVE_Z], "z", 19.0, 60.0 - VALVE_Z, true);
    for (n, z) in [("Intake guide", -VALVE_Z), ("Exhaust guide", VALVE_Z)] {
        cyl(ai, n, [0.0, HEAD_Y + 6.0, z], "y", 6.0, 40.0, true);
    }
    cyl(ai, "Spark plug hole", [27.0, HEAD_Y + 4.0, 0.0], "y", 14.2, 40.0, true);
    for (i, (x, z)) in [(33.0, 33.0), (-33.0, 33.0), (33.0, -33.0), (-33.0, -33.0)].into_iter().enumerate() {
        cyl(ai, &format!("Head bolt hole {}", i + 1), [x, HEAD_Y - 2.0, z], "y", 9.0, 45.0, true);
    }
    ai.look("brushed aluminum", vec![]);
    ai.save("Cylinder Head.mendy");
}

fn head_gasket(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Gasket", [-50.0, DECK, -50.0], [50.0, HEAD_Y, 50.0], false);
    cyl(ai, "Bore", [0.0, DECK - 1.0, 0.0], "y", BORE + 1.0, 3.0, true);
    for (i, (x, z)) in [(33.0, 33.0), (-33.0, 33.0), (33.0, -33.0), (-33.0, -33.0)].into_iter().enumerate() {
        cyl(ai, &format!("Bolt hole {}", i + 1), [x, DECK - 1.0, z], "y", 9.0, 3.0, true);
    }
    ai.look("polished copper", vec![]);
    ai.save("Head Gasket.mendy");
}

/// Ring grooves: (bottom, height) above the pin.
const GROOVES: [(f64, f64); 3] = [(22.0, 1.5), (18.0, 1.5), (12.5, 2.5)];

fn piston(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Piston", [0.0, PIN_Y - 19.0, 0.0], "y", BORE - 0.2, 45.0, false);
    ai.ok("shell", json!({ "thickness": 3, "faces": [[0.0, PIN_Y - 19.0, 0.0]], "name": "Hollow" }));
    cyl(ai, "Pin bosses", [0.0, PIN_Y, -30.0], "z", 26.0, 60.0, false);
    cyl(ai, "Pin bore", [0.0, PIN_Y, -40.0], "z", 16.0, 80.0, true);
    // Room for the rod's small end between the bosses.
    block_between(ai, "Rod room", [-14.0, PIN_Y - 20.0, -9.75], [14.0, PIN_Y + 14.0, 9.75], true);
    for (i, (y, h)) in GROOVES.iter().enumerate() {
        let name = format!("Groove {}", i + 1);
        ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 72.0), circle([0.0, 0.0], 64.6)], "name": format!("{name} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "cut": true, "reverse": true, "depth": h, "start_offset": PIN_Y + y, "name": name }));
    }
    ai.look("polished aluminum", vec![]);
    ai.save("Piston.mendy");
}

fn piston_ring(ai: &mut Ai, name: &str, h: f64) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], BORE - 0.1), circle([0.0, 0.0], 65.0)], "name": "Ring sketch" }));
    ai.ok("extrude", json!({ "sketch": "Ring sketch", "depth": h, "name": "Ring" }));
    // The end gap.
    block_between(ai, "Gap", [31.0, -1.0, -0.2], [36.0, h + 1.0, 0.2], true);
    ai.look("chrome", vec![]);
    ai.save(&format!("{name}.mendy"));
}

fn piston_pin(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Pin", [0.0, PIN_Y, -29.0], "z", 16.0, 58.0, false);
    cyl(ai, "Hollow", [0.0, PIN_Y, -30.0], "z", 10.0, 60.0, true);
    ai.ok("chamfer", json!({ "edges": [[8.0, PIN_Y, 29.0], [8.0, PIN_Y, -29.0]], "distance": 0.8, "name": "Ends" }));
    ai.look("polished steel", vec![]);
    ai.save("Piston Pin.mendy");
}

fn eye_and_flange(ai: &mut Ai, flange_lo: f64) {
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([0.0, CRANK_R], 46.0)], "name": "Big end sketch" }));
    ai.ok("extrude", json!({ "sketch": "Big end sketch", "end": "mid_plane", "depth": 18, "name": "Big end" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-28.0, flange_lo], "width": 56, "height": 17.5 }], "name": "Flange sketch" }));
    ai.ok("extrude", json!({ "sketch": "Flange sketch", "end": "mid_plane", "depth": 18, "name": "Flange" }));
    cyl(ai, "Crank bore", [0.0, CRANK_R, -20.0], "z", 30.0, 40.0, true);
    for (i, x) in [20.5, -20.5].into_iter().enumerate() {
        cyl(ai, &format!("Bolt hole {}", i + 1), [x, CRANK_R - 20.0, 0.0], "y", 8.5, 40.0, true);
    }
}

fn connecting_rod(ai: &mut Ai) {
    ai.part();
    eye_and_flange(ai, CRANK_R);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [closed(&[[-8.0, 39.0], [8.0, 39.0], [5.5, 93.0], [-5.5, 93.0]])], "name": "Shank sketch" }));
    ai.ok("extrude", json!({ "sketch": "Shank sketch", "end": "mid_plane", "depth": 14, "name": "Shank" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([0.0, PIN_Y], 24.0)], "name": "Small end sketch" }));
    ai.ok("extrude", json!({ "sketch": "Small end sketch", "end": "mid_plane", "depth": 18, "name": "Small end" }));
    cyl(ai, "Pin bore", [0.0, PIN_Y, -20.0], "z", 16.0, 40.0, true);
    // I-beam pockets on both faces, the cap's half cut away, an oil hole.
    block_between(ai, "Pocket front", [-3.5, 47.0, 4.5], [3.5, 87.0, 8.0], true);
    block_between(ai, "Pocket back", [-3.5, 47.0, -8.0], [3.5, 87.0, -4.5], true);
    block_between(ai, "Cap half", [-30.0, -5.0, -15.0], [30.0, CRANK_R, 15.0], true);
    cyl(ai, "Oil hole", [0.0, PIN_Y + 6.0, 0.0], "y", 3.0, 10.0, true);
    ai.look("polished steel", vec![]);
    ai.save("Connecting Rod.mendy");
}

fn rod_cap(ai: &mut Ai) {
    ai.part();
    eye_and_flange(ai, CRANK_R - 17.5);
    block_between(ai, "Rod half", [-30.0, CRANK_R, -15.0], [30.0, 60.0, 15.0], true);
    ai.look("polished steel", vec![]);
    ai.save("Rod Cap.mendy");
}

fn crankshaft(ai: &mut Ai) {
    ai.part();
    let web = hull(&[([0.0, 0.0], 20.0), ([0.0, CRANK_R], 18.0)]);
    let weight: Vec<[f64; 2]> = (0..=24).map(|i| {
        let a = (210.0 + 120.0 * i as f64 / 24.0f64).to_radians();
        [42.0 * a.cos(), 42.0 * a.sin()]
    }).chain([[10.0, 4.0], [-10.0, 4.0]]).collect();
    for (n, z) in [("Web front", -21.0), ("Web back", 10.0)] {
        ai.ok("reference_plane", json!({ "base": "front", "offset": z, "name": format!("{n} plane") }));
        ai.ok("create_sketch", json!({ "plane": { "feature": format!("{n} plane") }, "entities": [closed(&web)], "name": format!("{n} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{n} sketch"), "depth": 11, "name": n }));
        ai.ok("create_sketch", json!({ "plane": { "feature": format!("{n} plane") }, "entities": [closed(&weight)], "name": format!("{n} weight sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{n} weight sketch"), "depth": 11, "name": format!("{n} counterweight") }));
    }
    cyl(ai, "Crank pin", [0.0, CRANK_R, -10.0], "z", 29.8, 20.0, false);
    cyl(ai, "Flywheel end", [0.0, 0.0, -90.0], "z", 24.8, 69.0, false);
    cyl(ai, "Drive end", [0.0, 0.0, 21.0], "z", 24.8, 90.0, false);
    cyl(ai, "Sprocket", [0.0, 0.0, 60.0], "z", 30.0, 12.0, false);
    block_between(ai, "Keyway", [-2.5, 9.4, 85.0], [2.5, 13.0, 107.0], true);
    cyl(ai, "Oil way", [0.0, CRANK_R - 20.0, 0.0], "y", 4.0, 40.0, true);
    ai.ok("chamfer", json!({ "edges": [[12.4, 0.0, 111.0], [12.4, 0.0, -90.0]], "distance": 1.0, "name": "Shaft ends" }));
    ai.ok("fillet", json!({ "edges": [[14.9, CRANK_R, 10.0], [14.9, CRANK_R, -10.0]], "radius": 0.8, "name": "Pin fillets" }));
    ai.look("polished steel", vec![]);
    ai.save("Crankshaft.mendy");
}

/// A cam's outline: base circle and nose, the nose at `deg` from +x.
fn cam_lobe(deg: f64) -> Vec<[f64; 2]> {
    let (s, c) = deg.to_radians().sin_cos();
    let nose = 6.0;
    let at = CAM_BASE + LIFT - nose;
    hull(&[([0.0, CAM_Y], CAM_BASE), ([at * c, CAM_Y + at * s], nose)])
}

fn camshaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Shaft", [0.0, CAM_Y, -40.0], "z", 21.6, 112.0, false);
    for (n, z, deg) in [("Intake cam", -VALVE_Z - 5.0, NOSE_IN), ("Exhaust cam", VALVE_Z - 5.0, NOSE_EX)] {
        ai.ok("reference_plane", json!({ "base": "front", "offset": z, "name": format!("{n} plane") }));
        let pts: Vec<[f64; 2]> = cam_lobe(deg).into_iter().step_by(3).collect();
        ai.ok("create_sketch", json!({ "plane": { "feature": format!("{n} plane") }, "entities": [{ "type": "spline", "points": pts, "closed": true }], "name": format!("{n} sketch") }));
        ai.ok("extrude", json!({ "sketch": format!("{n} sketch"), "depth": 10, "name": n }));
    }
    cyl(ai, "Sprocket", [0.0, CAM_Y, 60.0], "z", 60.0, 12.0, false);
    cyl(ai, "Lightening hole", [18.0, CAM_Y, 55.0], "z", 10.0, 22.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Lightening hole"], "axis": { "face": [0.0, CAM_Y + 30.0, 66.0] }, "count": 4, "name": "Lightening holes" }));
    ai.look("polished steel", vec![]);
    ai.save("Camshaft.mendy");
}

fn valve(ai: &mut Ai, name: &str, r: f64) {
    ai.part();
    let y0 = HEAD_Y + 4.5;
    let tip = CAM_Y - CAM_BASE;
    let profile = closed(&[[0.0, y0], [r, y0], [r, y0 + 1.2], [r - 7.0, y0 + 4.0], [2.75, y0 + 8.0], [2.75, tip - 1.5], [8.0, tip - 1.5], [8.0, tip], [0.0, tip]]);
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [profile, { "type": "line", "from": [0.0, y0 - 5.0], "to": [0.0, tip + 5.0], "construction": true }], "name": "Profile" }));
    ai.ok("revolve", json!({ "sketch": "Profile", "name": "Valve" }));
    ai.look("polished steel", vec![]);
    ai.save(&format!("{name}.mendy"));
}

fn valve_spring(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [circle([0.0, 0.0], 15.0)], "name": "Coil" }));
    ai.ok("add_feature", json!({ "kind": { "Helix": { "sketch": "Coil", "pitch": 4.5, "revolutions": 2.8, "start_deg": 0.0, "reverse": false, "clockwise": false } }, "name": "Helix" }));
    ai.ok("create_sketch", json!({ "plane": "front", "entities": [circle([7.5, 0.0], 2.2)], "name": "Wire" }));
    ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": "Wire", "path": "Helix", "cut": false } }, "name": "Spring" }));
    ai.look("polished steel", vec![]);
    ai.save("Valve Spring.mendy");
}

fn spark_plug(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [0.0, 0.0], "diameter": 24.0, "sides": 6 }], "name": "Hex sketch" }));
    ai.ok("extrude", json!({ "sketch": "Hex sketch", "depth": 10, "name": "Hex" }));
    cyl(ai, "Thread", [0.0, -19.0, 0.0], "y", 14.0, 19.0, false);
    block_between(ai, "Electrode", [-1.0, -21.0, -1.0], [1.0, -19.0, 1.0], false);
    ai.ok("cylinder", json!({ "base": [0.0, 10.0, 0.0], "axis": "y", "diameter": 11.0, "height": 22.0, "merge": false, "name": "Insulator" }));
    ai.ok("cylinder", json!({ "base": [0.0, 32.0, 0.0], "axis": "y", "diameter": 6.0, "height": 6.0, "merge": false, "name": "Terminal" }));
    ai.look("polished steel", vec![]);
    ai.ok("set_appearance", json!({ "appearance": "white high gloss plastic", "body": 1 }));
    ai.save("Spark Plug.mendy");
}

fn timing_belt(ai: &mut Ai) {
    ai.part();
    ai.ok("reference_plane", json!({ "base": "front", "offset": 61.0, "name": "Belt plane" }));
    let outer = hull(&[([0.0, 0.0], 16.4), ([0.0, CAM_Y], 31.4)]);
    let inner = hull(&[([0.0, 0.0], 15.4), ([0.0, CAM_Y], 30.4)]);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Belt plane" }, "entities": [closed(&outer), closed(&inner)], "name": "Belt sketch" }));
    ai.ok("extrude", json!({ "sketch": "Belt sketch", "depth": 10, "name": "Belt" }));
    ai.look("matte rubber", vec![]);
    ai.save("Timing Belt.mendy");
}

fn flywheel(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Disc", [0.0, 0.0, -72.0], "z", 150.0, 10.0, false);
    cyl(ai, "Hub", [0.0, 0.0, -78.0], "z", 40.0, 22.0, false);
    cyl(ai, "Bore", [0.0, 0.0, -80.0], "z", 24.8, 30.0, true);
    block_between(ai, "Blade", [28.0, -2.0, -82.0], [72.0, 2.0, -72.0], false);
    ai.ok("circular_pattern", json!({ "features": ["Blade"], "axis": "z", "count": 12, "name": "Fan" }));
    cyl(ai, "Window", [50.0, 0.0, -75.0], "z", 18.0, 20.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Window"], "axis": "z", "count": 6, "name": "Windows" }));
    ai.look("cast iron", vec![]);
    ai.save("Flywheel.mendy");
}

#[test]
#[ignore]
fn single_cylinder_engine() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_ENGINE").expect("MENDY_ENGINE=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Engine Block", Box::new(engine_block)),
        ("Cylinder Head", Box::new(cylinder_head)),
        ("Head Gasket", Box::new(head_gasket)),
        ("Piston", Box::new(piston)),
        ("Compression Ring", Box::new(|ai: &mut Ai| piston_ring(ai, "Compression Ring", 1.4))),
        ("Oil Ring", Box::new(|ai: &mut Ai| piston_ring(ai, "Oil Ring", 2.4))),
        ("Piston Pin", Box::new(piston_pin)),
        ("Connecting Rod", Box::new(connecting_rod)),
        ("Rod Cap", Box::new(rod_cap)),
        ("Crankshaft", Box::new(crankshaft)),
        ("Camshaft", Box::new(camshaft)),
        ("Intake Valve", Box::new(|ai: &mut Ai| valve(ai, "Intake Valve", 13.0))),
        ("Exhaust Valve", Box::new(|ai: &mut Ai| valve(ai, "Exhaust Valve", 11.0))),
        ("Valve Spring", Box::new(valve_spring)),
        ("Spark Plug", Box::new(spark_plug)),
        ("Timing Belt", Box::new(timing_belt)),
        ("Flywheel", Box::new(flywheel)),
    ];
    let material = |n: &str| match n {
        "Engine Block" | "Cylinder Head" | "Piston" => "6061 Aluminum",
        "Head Gasket" => "Copper",
        "Flywheel" => "Cast Iron",
        "Spark Plug" => "Plain Carbon Steel",
        "Timing Belt" => "Nylon",
        _ => "Alloy Steel",
    };
    for (name, make) in &parts {
        make(&mut ai);
        ai.ok("set_appearance", json!({ "material": material(name) }));
        ai.save(&format!("{name}.mendy"));
        let s = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {} mm³, bodies {}, errors {:?}", s["volume_mm3"], ai.0.out.bodies.len(), ai.0.out.errors);
    }
    engine_assembly(&mut ai);
}

fn engine_assembly(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let put = |ai: &mut Ai, file: &str, at: [f64; 3], fixed: bool| {
        let f = ai.file(&format!("{file}.mendy"));
        ai.ok("insert_component", json!({ "path": f, "position": at, "fixed": fixed }));
    };
    for f in ["Engine Block", "Cylinder Head", "Head Gasket", "Spark Plug", "Timing Belt"] {
        let at = if f == "Spark Plug" { [27.0, 170.0, 0.0] } else { [0.0; 3] };
        put(ai, f, at, true);
    }
    for z in [-VALVE_Z, VALVE_Z] {
        put(ai, "Valve Spring", [0.0, 171.2, z], true);
    }
    for f in ["Crankshaft", "Flywheel", "Connecting Rod", "Rod Cap", "Piston", "Piston Pin", "Camshaft"] {
        put(ai, f, [0.0; 3], false);
    }
    put(ai, "Intake Valve", [0.0, 0.0, -VALVE_Z], false);
    put(ai, "Exhaust Valve", [0.0, 0.0, VALVE_Z], false);
    for (i, (y, _)) in GROOVES.iter().enumerate() {
        put(ai, if i < 2 { "Compression Ring" } else { "Oil Ring" }, [0.0, PIN_Y + y + 0.05, 0.0], false);
    }
    let faces = |ai: &mut Ai, c: &str| ai.ok("list_faces", json!({ "component": c }))["faces"].as_array().cloned().unwrap_or_default();
    let round = |ai: &mut Ai, c: &str, r: f64| -> Value {
        faces(ai, c).into_iter().find(|f| f["radius"].as_f64().is_some_and(|x| (x - r).abs() < 0.01)).unwrap_or_else(|| panic!("{c}: no round face of radius {r}"))["index"].clone()
    };
    let flat = |ai: &mut Ai, c: &str, n: [f64; 3], at: [f64; 3]| -> Value {
        let d = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        faces(ai, c).into_iter().filter(|f| f["kind"] == "plane" && (0..3).map(|i| v3(&f["normal"])[i] * n[i]).sum::<f64>() > 0.999).min_by(|a, b| d(v3(&a["center"]), at).total_cmp(&d(v3(&b["center"]), at))).expect("a flat face")["index"].clone()
    };
    let mate = |ai: &mut Ai, kind: &str, a: Value, b: Value| {
        ai.ok("add_mate", json!({ "kind": kind, "a": a, "b": b }));
    };
    let front = |c: &str| json!({ "component": c, "plane": "front" });
    let asm_front = json!({ "plane": "front" });
    // The crankshaft turns in the main bearings.
    let (j, b) = (round(ai, "Crankshaft<1>", 12.4), round(ai, "Engine Block<1>", 12.5));
    mate(ai, "concentric", json!({ "face": j }), json!({ "face": b }));
    mate(ai, "coincident", front("Crankshaft<1>"), asm_front.clone());
    mate(ai, "lock", front("Flywheel<1>"), front("Crankshaft<1>"));
    // The rod on the crank pin and the piston pin, in the middle plane.
    let (pin, eye) = (round(ai, "Crankshaft<1>", 14.9), round(ai, "Connecting Rod<1>", 15.0));
    mate(ai, "concentric", json!({ "face": eye }), json!({ "face": pin }));
    mate(ai, "coincident", front("Connecting Rod<1>"), asm_front.clone());
    mate(ai, "lock", front("Rod Cap<1>"), front("Connecting Rod<1>"));
    let (skirt, bore) = (round(ai, "Piston<1>", BORE / 2.0 - 0.1), round(ai, "Engine Block<1>", BORE / 2.0));
    mate(ai, "concentric", json!({ "face": skirt }), json!({ "face": bore }));
    mate(ai, "lock", front("Piston Pin<1>"), front("Piston<1>"));
    let (pp, small) = (round(ai, "Piston Pin<1>", 8.0), round(ai, "Connecting Rod<1>", 8.0));
    mate(ai, "concentric", json!({ "face": small }), json!({ "face": pp }));
    for r in ["Compression Ring<1>", "Compression Ring<2>", "Oil Ring<1>"] {
        mate(ai, "lock", front(r), front("Piston<1>"));
    }
    // The camshaft in its towers, driven 2:1 by the belt.
    let (cj, tower) = (round(ai, "Camshaft<1>", 10.8), round(ai, "Cylinder Head<1>", 11.0));
    mate(ai, "concentric", json!({ "face": cj }), json!({ "face": tower }));
    mate(ai, "coincident", front("Camshaft<1>"), asm_front.clone());
    let (small_s, big_s) = (round(ai, "Crankshaft<1>", 15.0), round(ai, "Camshaft<1>", 30.0));
    // A belt: both turn the same way.
    ai.ok("add_mate", json!({ "kind": "gear", "a": { "face": small_s }, "b": { "face": big_s }, "flip": true }));
    // The valves slide in their guides, pushed by the cams.
    for (v, z) in [("Intake Valve<1>", -VALVE_Z), ("Exhaust Valve<1>", VALVE_Z)] {
        let small: Vec<Value> = faces(ai, "Cylinder Head<1>").into_iter().filter(|f| f["radius"].as_f64().is_some_and(|x| x < 4.0)).collect();
        let (stem, guide) = (round(ai, v, 2.75), small.into_iter().find(|f| f["radius"].as_f64().is_some_and(|x| (x - 3.0).abs() < 0.01) && (v3(&f["center"])[2] - z).abs() < 2.0).expect("the guide")["index"].clone());
        mate(ai, "concentric", json!({ "face": stem }), json!({ "face": guide }));
        let lobe = faces(ai, "Camshaft<1>").into_iter().find(|f| f["kind"] != "plane" && f["radius"].is_null() && (v3(&f["center"])[2] - z).abs() < 0.6).expect("the cam")["index"].clone();
        let tip = flat(ai, v, [0.0, 1.0, 0.0], [0.0, CAM_Y - CAM_BASE, z]);
        mate(ai, "cam", json!({ "face": lobe }), json!({ "face": tip }));
    }
    // Fasteners: head bolts from above, rod bolts from below with nuts.
    for (x, z) in [(33.0, 33.0), (-33.0, 33.0), (33.0, -33.0), (-33.0, -33.0)] {
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [x + 6.0, 170.0, z], "size": "M8", "length": 70 }));
    }
    for x in [20.5, -20.5] {
        // On the holes' walls, going in from below and from above.
        let wall: f64 = x + 4.25 * f64::signum(x);
        ai.ok("insert_hardware", json!({ "kind": "hex bolt", "hole": [wall, CRANK_R - 5.0, 0.0], "from": [0.0, -1.0, 0.0], "size": "M8", "length": 45 }));
        ai.ok("insert_hardware", json!({ "kind": "hex nut", "hole": [wall, CRANK_R + 5.0, 0.0], "from": [0.0, 1.0, 0.0], "size": "M8" }));
    }
    let s = ai.ok("get_state", json!({}));
    eprintln!("mates: {}", s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    eprintln!("interference: {}", ai.ok("check_interference", json!({})));
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Single Cylinder Engine.mendyasm");
    // The motion: the crank at 60 RPM for two turns (one working cycle).
    let journal = round(ai, "Crankshaft<1>", 12.4);
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": journal }, "profile": "constant", "value": 60 }));
    let m = ai.ok("run_motion", json!({ "duration": 2, "fps": 30, "times": [0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0] }));
    assert!(m["stopped"].is_null(), "{m}");
    for t in m["at"].as_array().into_iter().flatten() {
        let y = |n: &str| t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == n)).map_or(f64::NAN, |c| c["position"][1].as_f64().unwrap_or(f64::NAN));
        let turn = |n: &str| t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == n)).map_or(f64::NAN, |c| (2.0 * c["rotation"][2].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees());
        eprintln!("t {}: crank {:.1}°, cam {:.1}°, piston {:.2}, intake {:.2}, exhaust {:.2}", t["time"], turn("Crankshaft<1>"), turn("Camshaft<1>"), y("Piston<1>"), y("Intake Valve<1>"), y("Exhaust Valve<1>"));
    }
    ai.save("Single Cylinder Engine.mendyasm");
    ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    ai.save("Single Cylinder Engine.mendydrw");
    // For the film: the block and the head out of the way, the works seen.
    let f = ai.file("Single Cylinder Engine.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    let s = ai.ok("get_state", json!({}));
    let hide: Vec<String> = s["components"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).filter(|n| ["Engine Block", "Cylinder Head", "Head Gasket", "Socket Head"].iter().any(|h| n.starts_with(h))).map(String::from).collect();
    for n in hide {
        ai.ok("move_component", json!({ "component": n, "hidden": true }));
    }
    ai.ok("run_motion", json!({ "duration": 4, "fps": 30, "times": [] }));
    ai.save("Engine Motion.mendyasm");
    let f = ai.file("Crankshaft.mendy");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "dimensions": true }));
    ai.save("Crankshaft.mendydrw");
}
