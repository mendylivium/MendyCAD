//! The jeepney engine's assembly, its motion and its drawings.

use serde_json::{Value, json};

use super::jeepney::*;
use super::showcase::{Ai, v3};

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

struct Asm<'a>(&'a mut Ai);

impl Asm<'_> {
    fn put(&mut self, file: &str, at: [f64; 3], fixed: bool) {
        let f = self.0.file(&format!("{file}.mendy"));
        self.0.ok("insert_component", json!({ "path": f, "position": at, "fixed": fixed }));
    }
    fn put_turned(&mut self, file: &str, at: [f64; 3], deg: [f64; 3], fixed: bool) {
        let f = self.0.file(&format!("{file}.mendy"));
        self.0.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": deg, "fixed": fixed }));
    }
    fn faces(&mut self, c: &str) -> Vec<Value> {
        self.0.ok("list_faces", json!({ "component": c }))["faces"].as_array().cloned().unwrap_or_default()
    }
    /// The round face of this radius nearest to a point.
    #[track_caller]
    fn round(&mut self, c: &str, r: f64, near: [f64; 3]) -> Value {
        let found = self.0.ok("list_faces", json!({ "component": c, "radius": r, "near": near }));
        found["faces"][0]["index"].as_u64().map(Value::from).unwrap_or_else(|| panic!("{c}: no round face of radius {r}"))
    }
    #[track_caller]
    fn flat(&mut self, c: &str, n: [f64; 3], near: [f64; 3]) -> Value {
        self.faces(c).into_iter().filter(|f| f["kind"] == "plane" && (0..3).map(|i| v3(&f["normal"])[i] * n[i]).sum::<f64>() > 0.999).min_by(|a, b| dist(v3(&a["center"]), near).total_cmp(&dist(v3(&b["center"]), near))).unwrap_or_else(|| panic!("{c}: no flat face"))["index"].clone()
    }
    /// A face that is neither flat nor round (a spline or a sphere) nearest to a point.
    #[track_caller]
    fn curved(&mut self, c: &str, kind: Option<&str>, near: [f64; 3]) -> Value {
        self.faces(c).into_iter().filter(|f| f["kind"] != "plane" && f["kind"] != "cylinder" && kind.is_none_or(|k| f["kind"] == k)).min_by(|a, b| dist(v3(&a["center"]), near).total_cmp(&dist(v3(&b["center"]), near))).unwrap_or_else(|| panic!("{c}: no curved face"))["index"].clone()
    }
    fn mate(&mut self, kind: &str, a: Value, b: Value) {
        self.0.ok("add_mate", json!({ "kind": kind, "a": a, "b": b }));
    }
    fn lock(&mut self, a: &str, b: &str) {
        self.mate("lock", front(a), front(b));
    }
}

fn front(c: &str) -> Value {
    json!({ "component": c, "plane": "front" })
}

fn face(i: Value) -> Value {
    json!({ "face": i })
}

pub(super) fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let t = std::time::Instant::now();
    let mut a = Asm(ai);
    // What stands still.
    a.put("Cylinder Block", [0.0; 3], true);
    for z in ZC {
        a.put("Cylinder Liner", [0.0, 0.0, z], true);
    }
    for z in MAINS {
        a.put("Main Bearing Cap", [0.0, 0.0, z], true);
    }
    for f in ["Head Gasket", "Cylinder Head", "Rocker Shaft"] {
        a.put(f, [0.0; 3], true);
    }
    for z in MAINS {
        a.put("Rocker Pedestal", [0.0, 0.0, z], true);
    }
    for z in ZC {
        for v in [-VZ, VZ] {
            a.put("Valve Spring", [0.0, HEAD_TOP - 2.0 + 1.8, z + v], true);
        }
        a.put("Injector", [0.0, 0.0, z], true);
    }
    for f in ["Rocker Cover", "Injection Pump", "Fuel Injection Lines", "Intake Manifold", "Exhaust Manifold", "Timing Gear Cover", "Water Pump", "Alternator", "V-Belt", "Flywheel Housing", "Starter Motor", "Oil Pan", "Oil Filter", "Engine Mount"] {
        a.put(f, [0.0; 3], true);
    }
    a.put_turned("Engine Mount", [0.0, 0.0, 180.0], [0.0, 180.0, 0.0], true);
    // What turns: the crank and all it drives.
    for f in ["Crankshaft", "Flywheel", "Crankshaft Gear", "Crankshaft Pulley", "Idler Gear", "Camshaft", "Camshaft Gear", "Injection Pump Gear", "Water Pump Pulley", "Cooling Fan", "Alternator Pulley"] {
        a.put(f, [0.0; 3], false);
    }
    for (z, t) in ZC.iter().zip(THROW) {
        let dy = if t > 0.0 { 0.0 } else { -2.0 * R };
        for f in ["Piston", "Piston Pin", "Connecting Rod", "Rod Cap"] {
            a.put(f, [0.0, dy, *z], false);
        }
        for (i, (y, _)) in [(48.0, 0), (38.0, 1), (27.0, 2)].iter().enumerate() {
            a.put(if i < 2 { "Compression Ring" } else { "Oil Ring" }, [0.0, PIN_TDC + y + 0.05 + dy, *z], false);
        }
    }
    for z in ZC {
        for v in [-VZ, VZ] {
            for f in ["Tappet", "Pushrod", "Rocker Arm"] {
                a.put(f, [0.0, 0.0, z + v], false);
            }
            a.put(if v < 0.0 { "Intake Valve" } else { "Exhaust Valve" }, [0.0, 0.0, z + v], false);
            a.put("Valve Spring Retainer", [0.0, 404.0, z + v], false);
        }
    }
    eprintln!("inserted: {:.1} s", t.elapsed().as_secs_f64());

    // The crank turns in the main bearings and carries the flywheel, its gear and its pulley.
    let (j, b) = (a.round("Crankshaft<1>", 35.0, [0.0, 35.0, 0.0]), a.round("Cylinder Block<1>", 35.1, [0.0, 35.0, 0.0]));
    a.mate("concentric", face(j), face(b));
    a.mate("coincident", front("Crankshaft<1>"), json!({ "plane": "front" }));
    for f in ["Flywheel<1>", "Crankshaft Gear<1>", "Crankshaft Pulley<1>"] {
        a.lock(f, "Crankshaft<1>");
    }
    // The gear train: crank, idler, camshaft and injection pump.
    let (idler, pump) = gear_centres();
    let (ib, stub) = (a.round("Idler Gear<1>", 15.0, [idler[0], idler[1], GEAR_Z]), a.round("Cylinder Block<1>", 15.0, [idler[0], idler[1], GEAR_Z]));
    a.mate("concentric", face(ib), face(stub));
    a.mate("coincident", front("Idler Gear<1>"), json!({ "plane": "front" }));
    let (cj, cb) = (a.round("Camshaft<1>", 25.0, [CAM[0], CAM[1], 0.0]), a.round("Cylinder Block<1>", 26.0, [CAM[0], CAM[1], 0.0]));
    a.mate("concentric", face(cj), face(cb));
    a.mate("coincident", front("Camshaft<1>"), json!({ "plane": "front" }));
    a.lock("Camshaft Gear<1>", "Camshaft<1>");
    let (pb, ps) = (a.round("Injection Pump Gear<1>", 12.5, [pump[0], pump[1], GEAR_Z]), a.round("Injection Pump<1>", 12.4, [pump[0], pump[1], GEAR_Z]));
    a.mate("concentric", face(pb), face(ps));
    a.mate("coincident", front("Injection Pump Gear<1>"), json!({ "plane": "front" }));
    let g = gears();
    let root = |i: usize| g[i].1 * 0.875;
    let gz = GEAR_Z + GEAR_W / 2.0;
    let (cg, ig) = (a.round("Crankshaft Gear<1>", root(0), [0.0, 0.0, gz]), a.round("Idler Gear<1>", root(1), [idler[0], idler[1], gz]));
    a.mate("gear", face(cg), face(ig.clone()));
    let kg = a.round("Camshaft Gear<1>", root(2), [CAM[0], CAM[1], gz]);
    a.mate("gear", face(ig.clone()), face(kg));
    let pg = a.round("Injection Pump Gear<1>", root(3), [pump[0], pump[1], gz]);
    a.mate("gear", face(ig), face(pg));
    // The belt: the water pump with the fan, and the alternator.
    let (wb, ws) = (a.round("Water Pump Pulley<1>", 10.0, [WATER_PUMP[0], WATER_PUMP[1], PULLEY_Z]), a.round("Water Pump<1>", 10.0, [WATER_PUMP[0], WATER_PUMP[1], PULLEY_Z]));
    a.mate("concentric", face(wb), face(ws));
    a.mate("coincident", front("Water Pump Pulley<1>"), json!({ "plane": "front" }));
    a.lock("Cooling Fan<1>", "Water Pump Pulley<1>");
    let (ab, ash) = (a.round("Alternator Pulley<1>", 8.5, [ALTERNATOR[0], ALTERNATOR[1], PULLEY_Z]), a.round("Alternator<1>", 8.5, [ALTERNATOR[0], ALTERNATOR[1], PULLEY_Z]));
    a.mate("concentric", face(ab), face(ash));
    a.mate("coincident", front("Alternator Pulley<1>"), json!({ "plane": "front" }));
    let groove_z = PULLEY_Z + 13.0;
    let cp = a.round("Crankshaft Pulley<1>", GROOVE[0], [0.0, GROOVE[0], groove_z]);
    let wp = a.round("Water Pump Pulley<1>", GROOVE[1], [WATER_PUMP[0], WATER_PUMP[1] + GROOVE[1], groove_z]);
    let ap = a.round("Alternator Pulley<1>", GROOVE[2], [ALTERNATOR[0], ALTERNATOR[1] + GROOVE[2], groove_z]);
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(cp.clone()), "b": face(wp), "flip": true }));
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(cp), "b": face(ap), "flip": true }));
    eprintln!("drive mates: {:.1} s", t.elapsed().as_secs_f64());

    // Pistons, pins, rods and rings.
    for (i, (z, th)) in ZC.iter().zip(THROW).enumerate() {
        let n = i + 1;
        let dy = if th > 0.0 { 0.0 } else { -2.0 * R };
        let (pis, liner, rod) = (format!("Piston<{n}>"), format!("Cylinder Liner<{n}>"), format!("Connecting Rod<{n}>"));
        // Locks first, while all is still where it was put.
        a.lock(&format!("Piston Pin<{n}>"), &pis);
        a.lock(&format!("Rod Cap<{n}>"), &rod);
        for r in [format!("Compression Ring<{}>", 2 * i + 1), format!("Compression Ring<{}>", 2 * i + 2), format!("Oil Ring<{n}>")] {
            a.lock(&r, &pis);
        }
        let (skirt, bore) = (a.round(&pis, BORE / 2.0 - 0.1, [0.0, CROWN - 60.0 + dy, *z]), a.round(&liner, BORE / 2.0, [0.0, 200.0, *z]));
        a.mate("concentric", face(skirt), face(bore));
        let (pp, small) = (a.round(&format!("Piston Pin<{n}>"), 17.0, [0.0, PIN_TDC + dy, *z]), a.round(&rod, 17.05, [0.0, PIN_TDC + dy, *z]));
        a.mate("concentric", face(small), face(pp));
        let eye = a.round(&rod, 30.05, [0.0, R + dy, *z]);
        let pin = a.round("Crankshaft<1>", 30.0, [0.0, R * th, *z]);
        a.mate("concentric", face(eye), face(pin));
        a.mate("coincident", front(&rod), front(&liner));
    }
    eprintln!("piston mates: {:.1} s", t.elapsed().as_secs_f64());

    // The valve trains: cam, tappet, pushrod, rocker, valve.
    let mut k: usize = 0;
    for z in ZC {
        for v in [-VZ, VZ] {
            k += 1;
            let zv = z + v;
            let (tap, rodp, rock, ret) = (format!("Tappet<{k}>"), format!("Pushrod<{k}>"), format!("Rocker Arm<{k}>"), format!("Valve Spring Retainer<{k}>"));
            let valve = format!("{}<{}>", if v < 0.0 { "Intake Valve" } else { "Exhaust Valve" }, k.div_ceil(2));
            a.lock(&rodp, &tap);
            a.lock(&ret, &valve);
            let (body, bore) = (a.round(&tap, 10.9, [CAM[0], TAPPET_LOW + 20.0, zv]), a.round("Cylinder Block<1>", 11.0, [CAM[0], 230.0, zv]));
            a.mate("concentric", face(body), face(bore));
            let lobe = a.curved("Camshaft<1>", None, [CAM[0], CAM[1], zv]);
            let foot = a.flat(&tap, [0.0, -1.0, 0.0], [CAM[0], TAPPET_LOW, zv]);
            a.mate("cam", face(lobe), face(foot));
            let (rb, shaft) = (a.round(&rock, 10.1, [SHAFT[0], SHAFT[1], zv]), a.round("Rocker Shaft<1>", 10.0, [SHAFT[0], SHAFT[1], zv]));
            a.mate("concentric", face(rb), face(shaft));
            a.mate("coincident", front(&rock), front(&valve));
            let outline = a.curved(&rock, None, [SHAFT[0], SHAFT[1] - 15.0, zv]);
            let ball = a.curved(&rodp, Some("sphere"), [CAM[0], PUSH_END, zv]);
            a.mate("cam", face(outline.clone()), face(ball));
            let (stem, guide) = (a.round(&valve, 4.0, [0.0, 360.0, zv]), a.round("Cylinder Head<1>", 4.05, [0.0, 350.0, zv]));
            a.mate("concentric", face(stem), face(guide));
            let tip = a.flat(&valve, [0.0, 1.0, 0.0], [0.0, TIP, zv]);
            a.mate("cam", face(outline), face(tip));
        }
    }
    eprintln!("valve mates: {:.1} s", t.elapsed().as_secs_f64());
    let s = ai.ok("get_state", json!({}));
    eprintln!("mates: {}", s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Jeepney Diesel Engine.mendyasm");
    eprintln!("saved: {:.1} s", t.elapsed().as_secs_f64());
    if std::env::var("MENDY_NO_HW").is_err() {
        hardware(ai);
        ai.save("Jeepney Diesel Engine.mendyasm");
        eprintln!("hardware: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_MOTION").is_err() {
        motion(ai);
        eprintln!("motion: {:.1} s", t.elapsed().as_secs_f64());
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(ai);
        eprintln!("drawings: {:.1} s", t.elapsed().as_secs_f64());
    }
}

fn view(ai: &mut Ai, args: Value) -> String {
    ai.ok("drawing_view", args)["view"].as_str().unwrap_or_default().to_string()
}

fn note(ai: &mut Ai, text: &str, at: [f64; 2], size: f64) {
    ai.ok("drawing_note", json!({ "text": text, "at": at, "size": size }));
}

const SPECS: &str = "ENGINE DATA\nType: 4-stroke diesel, 4 cylinders in line\nCombustion: direct injection\nBore x stroke: 102 x 100 mm\nDisplacement: 3268 cm3\nConnecting rod: 168 mm between centres\nFiring order: 1-3-4-2 (No. 1 at the fan)\nValve train: OHV, 2 valves per cylinder,\n  camshaft in the block, driven by gears\nCam lift 8 mm, rocker ratio 1:1\nInjection: in-line pump, 4 elements\nRotation: clockwise, seen from the fan\nSized after the Isuzu 4BC2 of\nPhilippine jeepneys (own design)";

/// The assembly's drawing, and drawings of the main parts.
pub(super) fn drawings(ai: &mut Ai) {
    let tb = |title: &str, number: &str, material: &str| json!({ "title": title, "number": number, "company": "Mendy CAD", "drawn": "Mendy AI", "material": material });
    // 1: the general arrangement, with the bill of materials.
    let f = ai.file("Jeepney Diesel Engine.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    // The engine's front is the fan's side (−Z); the views are as seen from there.
    ai.ok("make_drawing", json!({ "paper": "A1" }));
    ai.ok("drawing_sheet", json!({ "name": "General Arrangement", "clear": true, "scale": [1, 4], "title_block": tb("JEEPNEY DIESEL ENGINE", "MJE-000", "See bill of materials") }));
    view(ai, json!({ "kind": "back", "at": [275, 165] }));
    view(ai, json!({ "kind": "top", "right": [-1, 0, 0], "up": [0, 0, 1], "at": [275, 445] }));
    view(ai, json!({ "kind": "left", "at": [475, 165] }));
    view(ai, json!({ "kind": "right", "at": [700, 175] }));
    view(ai, json!({ "kind": "isometric", "right": [-0.7071, 0, -0.7071], "up": [-0.4082, 0.8165, 0.4082], "at": [690, 420] }));
    let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    eprintln!("sheet 1: {}", d["drawing"]);
    // 2: sections and details.
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Sections", "paper": "A1", "scale": [1, 4], "title_block": tb("JEEPNEY DIESEL ENGINE - SECTIONS", "MJE-001", "See bill of materials") }));
    // One row: each section is lined up with the view it is cut from.
    let front = view(ai, json!({ "kind": "back", "at": [80, 405] }));
    view(ai, json!({ "kind": "section", "parent": front, "through": [0, 0, 0], "cut": "vertical", "at": [250, 405], "label": "B" }));
    let right = view(ai, json!({ "kind": "right", "at": [445, 405] }));
    let a = view(ai, json!({ "kind": "section", "parent": right, "through": [0, 0, ZC[0]], "cut": "vertical", "at": [612, 405], "label": "A" }));
    let e = view(ai, json!({ "kind": "section", "parent": right, "through": [0, 0, GEAR_Z + GEAR_W / 2.0], "cut": "vertical", "at": [752, 405], "label": "E" }));
    view(ai, json!({ "kind": "detail", "parent": a, "center": [-34, 395, ZC[0]], "radius": 70, "scale": [1, 2], "at": [95, 165], "label": "C" }));
    view(ai, json!({ "kind": "detail", "parent": a, "center": [0, 140, ZC[0]], "radius": 115, "scale": [1, 2], "at": [255, 165], "label": "D" }));
    view(ai, json!({ "kind": "detail", "parent": e, "center": [-60, 75, GEAR_Z], "radius": 110, "scale": [1, 2], "at": [430, 165], "label": "F" }));
    note(ai, SPECS, [560.0, 250.0], 4.0);
    // 3: exploded.
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Exploded View", "paper": "A1", "scale": [1, 5], "title_block": tb("JEEPNEY DIESEL ENGINE - EXPLODED VIEW", "MJE-002", "See bill of materials") }));
    view(ai, json!({ "kind": "exploded", "at": [400, 330], "explode": 1.2, "style": "shaded_edges" }));
    ai.ok("drawing_sheet", json!({ "name": "General Arrangement" }));
    ai.save("Jeepney Diesel Engine.mendydrw");

    // Parts: views, sections, details and their dimensions. A section is in
    // line with its parent: a vertical cut in its row, a horizontal one in
    // its column.
    let part = |ai: &mut Ai, file: &str, paper: &str, scale: [f64; 2], number: &str, material: &str, build: &dyn Fn(&mut Ai) -> Vec<String>| {
        let f = ai.file(&format!("{file}.mendy"));
        ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
        ai.ok("make_drawing", json!({ "paper": paper, "dimensions": false }));
        ai.ok("drawing_sheet", json!({ "clear": true, "scale": scale, "title_block": json!({ "title": file.to_uppercase(), "number": number, "company": "Mendy CAD", "drawn": "Mendy AI", "material": material }) }));
        let dims = build(ai);
        if !dims.is_empty() {
            let d = ai.ok("make_drawing", json!({ "dimensions": true, "dimension_views": dims }));
            eprintln!("{file}: {} dimensions", d["dimensions_added"]);
        }
        ai.save(&format!("{file}.mendydrw"));
    };
    part(ai, "Crankshaft", "A1", [1.0, 2.0], "MJE-110", "Alloy steel, nitrided", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [330, 420] }));
        view(ai, json!({ "kind": "back", "at": [600, 420] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, ZC[0]], "cut": "vertical", "at": [740, 420], "label": "A" }));
        view(ai, json!({ "kind": "detail", "parent": side, "center": [0, 0, -300], "radius": 50, "scale": [1, 1], "at": [110, 150], "label": "B" }));
        view(ai, json!({ "kind": "isometric", "at": [720, 220], "scale": [1, 5] }));
        vec![side]
    });
    part(ai, "Piston", "A2", [1.0, 1.0], "MJE-120", "Aluminium alloy, cast", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [110, 300] }));
        let top = view(ai, json!({ "kind": "top", "at": [110, 125] }));
        let s = view(ai, json!({ "kind": "section", "parent": f, "through": [0, 0, 0], "cut": "vertical", "at": [280, 300], "label": "A" }));
        view(ai, json!({ "kind": "detail", "parent": s, "center": [0, PIN_TDC + 38.0, 50], "radius": 16, "scale": [4, 1], "at": [470, 300], "label": "B" }));
        view(ai, json!({ "kind": "isometric", "at": [300, 120], "scale": [1, 2] }));
        vec![f, top]
    });
    part(ai, "Connecting Rod", "A2", [1.0, 1.0], "MJE-130", "Alloy steel, forged", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [150, 250] }));
        let side = view(ai, json!({ "kind": "right", "at": [310, 250] }));
        view(ai, json!({ "kind": "section", "parent": f, "through": [0, 140, 0], "cut": "horizontal", "at": [150, 60], "label": "A" }));
        view(ai, json!({ "kind": "isometric", "at": [470, 260], "scale": [1, 2] }));
        vec![f, side]
    });
    part(ai, "Camshaft", "A2", [1.0, 2.0], "MJE-140", "Alloy steel, lobes hardened", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [230, 300] }));
        view(ai, json!({ "kind": "back", "at": [430, 300] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, ZC[0] - VZ], "cut": "vertical", "at": [520, 300], "label": "A" }));
        view(ai, json!({ "kind": "isometric", "at": [250, 110], "scale": [1, 4] }));
        vec![side]
    });
    part(ai, "Cylinder Head", "A2", [1.0, 2.0], "MJE-020", "Cast iron", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [190, 350] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, ZC[0] - VZ], "cut": "vertical", "at": [400, 350], "label": "A" }));
        let b = view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, ZC[0]], "cut": "vertical", "at": [520, 350], "label": "B" }));
        view(ai, json!({ "kind": "top", "at": [110, 165], "scale": [1, 3] }));
        view(ai, json!({ "kind": "detail", "parent": b, "center": [INJ, HEAD_Y + 10.0, ZC[0]], "radius": 18, "scale": [2, 1], "at": [470, 190], "label": "C" }));
        view(ai, json!({ "kind": "isometric", "at": [290, 170], "scale": [1, 5] }));
        vec![]
    });
    part(ai, "Cylinder Block", "A1", [1.0, 2.0], "MJE-010", "Cast iron", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [190, 440] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, ZC[0]], "cut": "vertical", "at": [420, 440], "label": "A" }));
        view(ai, json!({ "kind": "back", "at": [570, 440] }));
        let top = view(ai, json!({ "kind": "top", "at": [110, 170] }));
        view(ai, json!({ "kind": "section", "parent": top, "through": [0, 0, 0], "cut": "vertical", "at": [300, 170], "label": "B" }));
        view(ai, json!({ "kind": "isometric", "at": [740, 440], "scale": [1, 5] }));
        vec![]
    });
}

/// Head bolts, main bearing cap bolts, rod bolts and nuts.
fn hardware(ai: &mut Ai) {
    for z in MAINS {
        for x in [-80.0, 80.0] {
            ai.ok("insert_hardware", json!({ "kind": "hex bolt", "hole": [x + 7.5, HEAD_TOP, z], "size": "M12", "length": 140 }));
        }
        for x in [-36.0, 36.0] {
            ai.ok("insert_hardware", json!({ "kind": "hex bolt", "hole": [x + 7.5, -55.0, z], "size": "M12", "length": 80 }));
        }
    }
    // Rod bolts from below through the cap, nuts on top: found on the walls
    // of the holes, wherever the rods are now.
    for n in 1..=4 {
        let holes = |ai: &mut Ai, c: &str| -> Vec<[f64; 3]> {
            ai.ok("list_faces", json!({ "component": c }))["faces"].as_array().into_iter().flatten().filter(|f| f["radius"].as_f64().is_some_and(|r| (r - 5.25).abs() < 0.01)).map(|f| v3(&f["center"])).collect()
        };
        let (cap, rod) = (holes(ai, &format!("Rod Cap<{n}>")), holes(ai, &format!("Connecting Rod<{n}>")));
        for c in cap {
            ai.ok("insert_hardware", json!({ "kind": "hex bolt", "hole": [45.25 * c[0].signum(), c[1], c[2]], "from": [0.0, -1.0, 0.0], "size": "M10", "length": 55 }));
        }
        for c in rod {
            ai.ok("insert_hardware", json!({ "kind": "hex nut", "hole": [45.25 * c[0].signum(), c[1], c[2]], "from": [0.0, 1.0, 0.0], "size": "M10" }));
        }
    }
}

fn motion(ai: &mut Ai) {
    let mut a = Asm(ai);
    let journal = a.round("Crankshaft<1>", 35.0, [0.0, 35.0, 0.0]);
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": journal }, "profile": "constant", "value": 60 }));
    let m = ai.ok("run_motion", json!({ "duration": 2, "fps": 24, "times": [0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0] }));
    assert!(m["stopped"].is_null(), "{m}");
    for t in m["at"].as_array().into_iter().flatten() {
        let find = |n: &str| t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == n)).cloned().unwrap_or(Value::Null);
        let y = |n: &str| find(n)["position"][1].as_f64().unwrap_or(f64::NAN);
        let turn = |n: &str| { let c = find(n); (2.0 * c["rotation"][2].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees() };
        let valves: Vec<String> = (1..=4).map(|i| format!("{:.1}/{:.1}", y(&format!("Intake Valve<{i}>")), y(&format!("Exhaust Valve<{i}>")))).collect();
        eprintln!("t {}: crank {:.1}°, cam {:.1}°, fan {:.1}°, pistons {:.0} {:.0} {:.0} {:.0}, valves (in/ex) {}", t["time"], turn("Crankshaft<1>"), turn("Camshaft<1>"), turn("Cooling Fan<1>"), y("Piston<1>"), y("Piston<2>"), y("Piston<3>"), y("Piston<4>"), valves.join(" "));
    }
    ai.save("Jeepney Diesel Engine.mendyasm");
}
