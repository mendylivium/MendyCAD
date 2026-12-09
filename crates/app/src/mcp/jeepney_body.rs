//! A showcase made with the AI's own commands: the body of the jeepney
//! that goes on the chassis of jeepney_chassis.rs. Our own design in the
//! manner of the Philippine jeepney: a long stainless hood with chrome
//! horses and a wide chrome grille, flat front fenders with round
//! headlights, an open cab with a bench for the driver and two, and behind
//! it the long passenger room with a bench along each side, open windows,
//! the entrance at the rear and a route signboard on the roof.
//!
//! The chassis's axes: Y up, the jeepney goes towards −Z, +X is its right
//! side (left-hand drive: the driver sits at x < 0). The ground is at
//! y = −480. Every part is drawn where it goes, so the assembly puts them
//! all at the origin, fixed, with the chassis as a subassembly.
//!
//! `MENDY_JEEPNEY=<dir> cargo test -p mendy-cad --lib jeepney_body -- --ignored`
//! (the chassis's files must be in <dir> already). MENDY_ONLY=Part,Part
//! makes only these parts; MENDY_ASSEMBLE puts the assembly together after.

use serde_json::{Value, json};

use super::showcase::{Ai, block_between, closed, cyl};
use crate::state::Cad;

/// Rear wheel centres (from the chassis).
const WY: f64 = -80.0;
const FA: f64 = -150.0;
const RA: f64 = 3450.0;
const RAIL: f64 = 420.0;
/// The floor: its underside on the sills, its top.
const FLOOR_LO: f64 = 330.0;
const FLOOR: f64 = 345.0;
/// Half the body's width, outside its side panels.
const BW: f64 = 900.0;
/// The firewall (front of the cab) and the rear of the body.
const CAB: f64 = 340.0;
const REAR_END: f64 = 4600.0;
/// The window sills and the roof's underside at the sides.
const SILL: f64 = 1000.0;
const ROOF: f64 = 1700.0;
/// The grille's front and the hood's half width.
const NOSE: f64 = -900.0;
const HOOD_W: f64 = 560.0;
/// The windshield's frame, from its front to the firewall.
const SHIELD: f64 = 300.0;
/// The front fenders: inside, outside, top, front.
const FENDER_IN: f64 = 560.0;
const FENDER_OUT: f64 = 960.0;
const FENDER_TOP: f64 = 500.0;
const FENDER_FRONT: f64 = -980.0;
/// The steering column (from the chassis): where it comes through the firewall.
const COLUMN_X: f64 = -490.0;
const COLUMN_AT_CAB: f64 = 917.0;
/// The passenger benches, along the sides.
const BENCH_Z: [f64; 2] = [1500.0, 4450.0];
/// The roof: its crown above the sides, front and rear.
const CROWN: f64 = 80.0;
const ROOF_FRONT: f64 = 200.0;
const ROOF_REAR: f64 = 4700.0;
const ROOF_T: f64 = 30.0;

/// The hood's top at z: it climbs from the grille to the windshield.
fn hood_y(z: f64) -> f64 {
    740.0 + (z - NOSE) / (SHIELD - NOSE) * 220.0
}

/// The roof's outer (or inner, t below) curve at x.
fn roof_y(x: f64, t: f64) -> f64 {
    let top = ROOF + CROWN;
    // 10 mm lower at the sides' outside than the roof's underside is high.
    let h = CROWN - 10.0;
    let r = (BW * BW + h * h) / (2.0 * h);
    top - r + ((r - t).powi(2) - x * x).sqrt()
}

/// x from `a` to `b` on the right (s = 1), or the same on the left.
fn span(s: f64, a: f64, b: f64) -> (f64, f64) {
    if s > 0.0 { (a, b) } else { (-b, -a) }
}

fn bx(ai: &mut Ai, name: &str, s: f64, x: [f64; 2], y: [f64; 2], z: [f64; 2], cut: bool) {
    let (x0, x1) = span(s, x[0], x[1]);
    block_between(ai, name, [x0, y[0], z[0]], [x1, y[1], z[1]], cut);
}

/// A side view outline, given as [z, y], extruded across x from `x[0]` to
/// `x[1]` (on the left side mirrored).
fn side(ai: &mut Ai, name: &str, s: f64, x: [f64; 2], zy: &[[f64; 2]], cut: bool) {
    let (x0, x1) = span(s, x[0], x[1]);
    let pts: Vec<[f64; 2]> = zy.iter().map(|p| [-p[0], p[1]]).collect();
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&pts)], "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": x1 - x0, "start_offset": x0, "cut": cut, "name": name }));
}

/// A front view outline ([x, y]) extruded along +Z from z0 by `depth`.
fn front(ai: &mut Ai, name: &str, z0: f64, depth: f64, xy: Vec<Value>, reverse: bool) {
    ai.ok("reference_plane", json!({ "base": "front", "offset": z0, "name": format!("{name} plane") }));
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": xy, "name": format!("{name} sketch") }));
    ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "reverse": reverse, "name": name }));
}

/// The whole part in an appearance, `color` (0..1) over it if given.
fn look(ai: &mut Ai, material: &str, appearance: &str, color: Option<[f64; 3]>) {
    ai.ok("set_appearance", json!({ "material": material }));
    match color {
        Some(c) => ai.ok("set_appearance", json!({ "appearance": appearance, "color": c })),
        None => ai.ok("set_appearance", json!({ "appearance": appearance })),
    };
}

/// Faces chosen by `pick` in an appearance.
fn paint(ai: &mut Ai, appearance: &str, color: Option<[f64; 3]>, pick: impl Fn(&Value) -> bool) {
    let faces = ai.faces_where(pick);
    assert!(!faces.is_empty(), "no faces to paint {appearance}");
    let mut a = json!({ "appearance": appearance, "faces": faces });
    if let Some(c) = color {
        a["color"] = json!(c);
    }
    ai.ok("set_appearance", a);
}

fn c3(f: &Value, k: &str) -> [f64; 3] {
    [0, 1, 2].map(|i| f[k][i].as_f64().unwrap_or(0.0))
}

/// The jeepney's colors.
const RED: [f64; 3] = [0.78, 0.06, 0.08];
const YELLOW: [f64; 3] = [0.98, 0.74, 0.08];
const BLUE: [f64; 3] = [0.05, 0.25, 0.7];
const MAROON: [f64; 3] = [0.42, 0.06, 0.07];

// ---------------------------------------------------------------- front

/// The long hood: a top climbing to the windshield, louvred sides, a chrome ridge.
fn hood(ai: &mut Ai) {
    ai.part();
    let (a, b) = (hood_y(NOSE), hood_y(SHIELD));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&[[-NOSE, a - 6.0], [-NOSE, a], [-SHIELD, b], [-SHIELD, b - 6.0]])], "name": "Top sketch" }));
    ai.ok("extrude", json!({ "sketch": "Top sketch", "end": "mid_plane", "depth": 2.0 * HOOD_W, "name": "Top" }));
    for (n, s) in [("R", 1.0), ("L", -1.0)] {
        side(ai, &format!("Side {n}"), s, [HOOD_W - 6.0, HOOD_W], &[[NOSE, 400.0], [NOSE, a - 6.0], [SHIELD, b - 6.0], [SHIELD, 400.0]], false);
        // Louvres: rows of slots behind the radiator.
        bx(ai, &format!("Louvre {n}"), s, [HOOD_W - 20.0, HOOD_W + 10.0], [540.0, 690.0], [-260.0, -248.0], true);
        ai.ok("linear_pattern", json!({ "features": [format!("Louvre {n}")], "direction": "z", "spacing": 36, "count": 12, "name": format!("Louvres {n}") }));
    }
    look(ai, "AISI 304 Stainless", "polished steel", None);
    ai.save("Hood.mendy");
}

/// A chrome ridge along the hood's middle, and a horse on each side of it.
fn hood_ornament(ai: &mut Ai) {
    ai.part();
    let (a, b) = (hood_y(NOSE), hood_y(SHIELD));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": [closed(&[[-NOSE + 20.0, a - 2.0], [-NOSE + 20.0, a + 10.0], [-SHIELD, b + 10.0], [-SHIELD, b - 2.0]])], "name": "Ridge sketch" }));
    ai.ok("extrude", json!({ "sketch": "Ridge sketch", "end": "mid_plane", "depth": 40, "name": "Ridge" }));
    // A rearing horse, our own outline: [forward, up] from its hooves.
    let horse = [
        [-100.0, 0.0], [-75.0, 0.0], [-62.0, 60.0], [-45.0, 62.0], [-40.0, 0.0], [-18.0, 0.0], [-20.0, 80.0], [20.0, 100.0],
        [45.0, 105.0], [95.0, 95.0], [102.0, 110.0], [60.0, 125.0], [110.0, 150.0], [112.0, 166.0], [68.0, 160.0], [75.0, 200.0],
        [115.0, 232.0], [125.0, 250.0], [108.0, 262.0], [88.0, 272.0], [84.0, 290.0], [70.0, 272.0], [45.0, 240.0], [10.0, 195.0],
        [-60.0, 185.0], [-95.0, 175.0], [-130.0, 150.0], [-135.0, 120.0], [-112.0, 140.0], [-102.0, 120.0],
    ];
    let (z0, y0) = (-720.0, 810.0);
    for (n, x) in [("Horse R", 200.0), ("Horse L", -200.0)] {
        let zy: Vec<[f64; 2]> = horse.iter().map(|p| [z0 - 1.4 * p[0], y0 + 1.4 * p[1]]).collect();
        side(ai, n, 1.0, [x - 8.0, x + 8.0], &zy, false);
        block_between(ai, &format!("{n} stand"), [x - 20.0, hood_y(z0 - 160.0) - 4.0, z0 - 160.0], [x + 20.0, y0, z0 + 160.0], false);
    }
    look(ai, "Alloy Steel", "chrome", None);
    ai.save("Hood Ornament.mendy");
}

/// The wide chrome grille: a frame, close vertical bars, a bar across, a badge.
fn grille(ai: &mut Ai) {
    ai.part();
    let top = hood_y(NOSE);
    block_between(ai, "Frame", [-HOOD_W, 320.0, NOSE - 15.0], [HOOD_W, top, NOSE + 5.0], false);
    block_between(ai, "Opening", [-HOOD_W + 50.0, 370.0, NOSE - 16.0], [HOOD_W - 50.0, top - 50.0, NOSE + 6.0], true);
    block_between(ai, "Bar", [-HOOD_W + 55.0, 370.0, NOSE - 10.0], [-HOOD_W + 63.0, top - 50.0, NOSE], false);
    ai.ok("linear_pattern", json!({ "features": ["Bar"], "direction": "x", "spacing": 25, "count": 40, "name": "Bars" }));
    block_between(ai, "Bar across", [-HOOD_W + 50.0, 520.0, NOSE - 12.0], [HOOD_W - 50.0, 535.0, NOSE + 2.0], false);
    cyl(ai, "Badge", [0.0, 600.0, NOSE - 25.0], "z", 120.0, 15.0, false);
    look(ai, "Alloy Steel", "chrome", None);
    ai.save("Grille.mendy");
}

/// A flat front fender on the right (s = 1) or the left, over the wheel.
fn fender(ai: &mut Ai, s: f64) {
    ai.part();
    bx(ai, "Top", s, [FENDER_IN, FENDER_OUT], [FENDER_TOP - 6.0, FENDER_TOP], [FENDER_FRONT, CAB], false);
    side(ai, "Skirt", s, [FENDER_OUT - 6.0, FENDER_OUT], &[[FENDER_FRONT, 250.0], [FENDER_FRONT, 470.0], [FENDER_FRONT + 30.0, FENDER_TOP], [CAB, FENDER_TOP], [CAB, 150.0], [-600.0, 150.0], [-760.0, 250.0]], false);
    bx(ai, "Front", s, [FENDER_IN, FENDER_OUT], [250.0, FENDER_TOP], [FENDER_FRONT - 6.0, FENDER_FRONT], false);
    // Room for the wheel as it turns.
    let (x0, _) = span(s, FENDER_IN - 10.0, FENDER_OUT + 10.0);
    cyl(ai, "Wheel arch", [x0, WY, FA], "x", 940.0, FENDER_OUT - FENDER_IN + 20.0, true);
    // A chrome strip along its edge.
    bx(ai, "Bead", s, [FENDER_OUT, FENDER_OUT + 4.0], [FENDER_TOP - 14.0, FENDER_TOP - 4.0], [FENDER_FRONT + 30.0, CAB], false);
    look(ai, "Plain Carbon Steel", "car paint red", Some(RED));
    paint(ai, "chrome", None, |f| c3(f, "center")[0] * s > FENDER_OUT + 1.0);
    ai.save(if s > 0.0 { "Front Fender Right.mendy" } else { "Front Fender Left.mendy" });
}

/// Round headlights on the fenders' fronts, with chrome buckets.
fn headlights(ai: &mut Ai) {
    ai.part();
    for (n, x) in [("R", 760.0), ("L", -760.0)] {
        cyl(ai, &format!("Bucket {n}"), [x, 590.0, FENDER_FRONT - 20.0], "z", 180.0, 80.0, false);
        cyl(ai, &format!("Bezel {n}"), [x, 590.0, FENDER_FRONT - 28.0], "z", 196.0, 8.0, false);
        cyl(ai, &format!("Lens {n}"), [x, 590.0, FENDER_FRONT - 32.0], "z", 160.0, 4.0, false);
        block_between(ai, &format!("Stand {n}"), [x - 30.0, FENDER_TOP, FENDER_FRONT + 10.0], [x + 30.0, 520.0, FENDER_FRONT + 50.0], false);
        // A small parking lamp under it.
        cyl(ai, &format!("Parking lamp {n}"), [x, 380.0, FENDER_FRONT - 18.0], "z", 70.0, 12.0, false);
    }
    look(ai, "Alloy Steel", "chrome", None);
    paint(ai, "LED white", None, |f| c3(f, "center")[2] < FENDER_FRONT - 31.0);
    paint(ai, "translucent red plastic", Some([1.0, 0.55, 0.05]), |f| { let c = c3(f, "center"); c[2] < FENDER_FRONT - 17.0 && c[1] < 420.0 });
    ai.save("Headlights.mendy");
}

// ---------------------------------------------------------------- cab

/// The firewall across the front of the cab, the cowl over it and the
/// cheeks that close the hood's sides to it.
fn cowl(ai: &mut Ai) {
    ai.part();
    let top = hood_y(SHIELD);
    block_between(ai, "Firewall", [-BW, FLOOR_LO, CAB], [BW, top, CAB + 6.0], false);
    block_between(ai, "Cowl top", [-BW, top - 6.0, SHIELD], [BW, top, CAB + 6.0], false);
    for (n, s) in [("Cheek R", 1.0), ("Cheek L", -1.0)] {
        bx(ai, n, s, [HOOD_W - 6.0, HOOD_W], [400.0, top], [SHIELD, CAB], false);
    }
    // The steering column comes through it.
    cyl(ai, "Column hole", [COLUMN_X, COLUMN_AT_CAB, CAB - 20.0], "z", 70.0, 40.0, true);
    look(ai, "Plain Carbon Steel", "car paint blue", Some(BLUE));
    ai.save("Cowl.mendy");
}

/// The windshield's chrome frame: a post at each side and in the middle.
fn windshield_frame(ai: &mut Ai) {
    ai.part();
    let bottom = hood_y(SHIELD);
    for (n, x) in [("Post R", BW - 20.0), ("Post L", -BW + 20.0), ("Post middle", 0.0)] {
        block_between(ai, n, [x - 20.0, bottom, SHIELD], [x + 20.0, ROOF, CAB], false);
    }
    block_between(ai, "Header", [-BW, ROOF - 40.0, SHIELD], [BW, ROOF, CAB], false);
    block_between(ai, "Sill", [-BW, bottom, SHIELD], [BW, bottom + 40.0, CAB], false);
    // The groove the glass sits in.
    block_between(ai, "Groove", [-BW + 40.0, bottom + 30.0, 317.0], [BW - 40.0, ROOF - 30.0, 323.0], true);
    look(ai, "Alloy Steel", "chrome", None);
    ai.save("Windshield Frame.mendy");
}

fn windshield_glass(ai: &mut Ai) {
    ai.part();
    let bottom = hood_y(SHIELD);
    for (n, a, b) in [("Pane R", 20.0, BW - 40.0), ("Pane L", -BW + 40.0, -20.0)] {
        block_between(ai, n, [a, bottom + 30.0, 317.0], [b, ROOF - 30.0, 323.0], false);
    }
    look(ai, "Acrylic", "clear glass", None);
    ai.save("Windshield Glass.mendy");
}

fn dashboard(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Panel", [-BW + 20.0, 800.0, CAB + 6.0], [BW - 20.0, 960.0, 480.0], false);
    block_between(ai, "Pad", [-BW + 20.0, 960.0, CAB + 6.0], [BW - 20.0, 985.0, 500.0], false);
    // Room for the steering column, and the driver's gauges.
    block_between(ai, "Column room", [COLUMN_X - 50.0, 880.0, CAB], [COLUMN_X + 50.0, 990.0, 510.0], true);
    for (n, x) in [("Speedometer", -640.0), ("Gauges", -340.0)] {
        cyl(ai, n, [x, 880.0, 470.0], "z", 100.0, 11.0, true);
    }
    cyl(ai, "Radio", [250.0, 880.0, 470.0], "z", 60.0, 11.0, true);
    look(ai, "ABS", "black low gloss plastic", None);
    ai.save("Dashboard.mendy");
}

/// The driver's bench, for two more beside him: cushion, back and legs.
fn front_seat(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Cushion", [-BW + 20.0, 650.0, 880.0], [BW - 20.0, 760.0, 1330.0], false);
    ai.ok("fillet", json!({ "edges": [[0.0, 760.0, 880.0]], "radius": 30, "name": "Cushion edge" }));
    block_between(ai, "Back", [-BW + 20.0, 760.0, 1300.0], [BW - 20.0, 1250.0, 1400.0], false);
    ai.ok("fillet", json!({ "edges": [[0.0, 1250.0, 1300.0]], "radius": 30, "name": "Back edge" }));
    for (n, x) in [("Leg R", 820.0), ("Leg L", -850.0), ("Leg middle", -20.0)] {
        for (m, z) in [("front", 900.0), ("rear", 1280.0)] {
            block_between(ai, &format!("{n} {m}"), [x, FLOOR, z], [x + 30.0, 650.0, z + 30.0], false);
        }
    }
    look(ai, "Nylon", "brown leather", Some(MAROON));
    paint(ai, "brushed steel", None, |f| c3(f, "center")[1] < 649.0);
    ai.save("Front Seat.mendy");
}

/// The cover over the battery, under the front seat on the right.
fn battery_box(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Box", [RAIL, FLOOR, 980.0], [RAIL + 320.0, 430.0, 1320.0], false);
    block_between(ai, "Inside", [RAIL + 10.0, FLOOR - 1.0, 990.0], [RAIL + 310.0, 420.0, 1310.0], true);
    look(ai, "Plain Carbon Steel", "powder coat black", None);
    ai.save("Battery Box.mendy");
}

// ---------------------------------------------------------------- floor and sides

fn floor(ai: &mut Ai) {
    ai.part();
    block_between(ai, "Plate", [-BW, FLOOR_LO, CAB], [BW, FLOOR, REAR_END], false);
    // The gear lever and the battery come through it.
    cyl(ai, "Lever hole", [0.0, FLOOR_LO - 1.0, 600.0], "y", 90.0, 20.0, true);
    block_between(ai, "Battery opening", [RAIL + 10.0, FLOOR_LO - 1.0, 990.0], [RAIL + 310.0, FLOOR + 1.0, 1310.0], true);
    // Sills on the frame rails carry it.
    for (n, s) in [("Sill R", 1.0), ("Sill L", -1.0)] {
        bx(ai, n, s, [RAIL - 70.0, RAIL], [310.0, FLOOR_LO], [CAB, REAR_END], false);
    }
    look(ai, "6061 Aluminum", "brushed aluminum", None);
    ai.save("Floor.mendy");
}

/// A side of the body: the stainless panel with its pressed lines and the
/// painted band, the cab's open entrance, the rear wheel's arch, and above
/// the sill the posts of the open windows.
fn body_side(ai: &mut Ai, s: f64) {
    ai.part();
    bx(ai, "Panel", s, [BW - 6.0, BW], [150.0, SILL], [CAB, REAR_END], false);
    // Pressed lines and the painted band, from behind the entrance.
    for (k, y) in [240.0, 300.0, 790.0, 860.0, 930.0].iter().enumerate() {
        bx(ai, &format!("Line {}", k + 1), s, [BW, BW + 3.0], [*y, y + 10.0], [960.0, REAR_END], false);
    }
    bx(ai, "Band", s, [BW, BW + 2.0], [420.0, 740.0], [960.0, REAR_END - 40.0], false);
    // A wheel house over the rear wheel, under the bench.
    bx(ai, "Wheel house", s, [680.0, BW - 6.0], [FLOOR_LO, 410.0], [RA - 470.0, RA + 470.0], false);
    // The cab's entrance and the wheel's arch.
    bx(ai, "Entrance", s, [BW - 20.0, BW + 10.0], [FLOOR, SILL + 1.0], [420.0, 880.0], true);
    let (x0, _) = span(s, 680.0, BW + 10.0);
    cyl(ai, "Wheel arch", [x0 - 1.0, WY, RA], "x", 920.0, BW + 12.0 - 680.0, true);
    // The sill's rail, the posts and the header of the windows.
    let (r0, _) = span(s, BW - 3.0, BW - 3.0);
    cyl(ai, "Sill rail", [r0, SILL, CAB], "z", 30.0, REAR_END - CAB, false);
    for (k, z) in [380.0, 880.0, 1400.0, 1900.0, 2400.0, 2900.0, 3400.0, 3900.0, 4400.0].iter().enumerate() {
        bx(ai, &format!("Post {}", k + 1), s, [BW - 20.0, BW], [SILL, ROOF], [z - 20.0, z + 20.0], false);
    }
    bx(ai, "Rear post", s, [BW - 20.0, BW], [SILL, ROOF], [REAR_END - 40.0, REAR_END], false);
    bx(ai, "Header", s, [BW - 20.0, BW], [ROOF - 50.0, ROOF], [CAB, REAR_END], false);
    let (g0, _) = span(s, BW - 10.0, BW - 10.0);
    cyl(ai, "Window rail", [g0, 1300.0, 880.0], "z", 20.0, REAR_END - 880.0, false);
    look(ai, "Alloy Steel", "polished steel", None);
    paint(ai, "car paint red", Some(RED), |f| { let c = c3(f, "center"); c[0] * s > BW + 1.5 && c[0] * s < BW + 2.5 && (420.0..=740.0).contains(&c[1]) });
    ai.save(if s > 0.0 { "Body Side Right.mendy" } else { "Body Side Left.mendy" });
}

/// The rear of the body: a panel each side of the entrance, the posts and the signboard over it.
fn rear_panel(ai: &mut Ai) {
    ai.part();
    for (n, s) in [("Panel R", 1.0), ("Panel L", -1.0)] {
        bx(ai, n, s, [350.0, BW - 6.0], [150.0, SILL], [REAR_END - 6.0, REAR_END], false);
        bx(ai, &format!("{n} band"), s, [380.0, BW - 30.0], [420.0, 740.0], [REAR_END, REAR_END + 2.0], false);
        bx(ai, &format!("Entrance post {}", if s > 0.0 { "R" } else { "L" }), s, [350.0, 390.0], [SILL, ROOF], [REAR_END - 20.0, REAR_END], false);
    }
    block_between(ai, "Signboard", [-BW, ROOF - 140.0, REAR_END - 10.0], [BW, ROOF, REAR_END + 10.0], false);
    look(ai, "Alloy Steel", "polished steel", None);
    paint(ai, "car paint blue", Some(BLUE), |f| { let c = c3(f, "center"); c[2] > REAR_END + 1.5 && c[2] < REAR_END + 2.5 });
    paint(ai, "powder coat white", None, |f| { let c = c3(f, "center"); c[2] > REAR_END + 9.0 && c[1] > ROOF - 140.0 });
    ai.save("Rear Panel.mendy");
}

fn tail_lights(ai: &mut Ai) {
    ai.part();
    for (n, x) in [("R", 760.0), ("L", -760.0)] {
        block_between(ai, &format!("Lamp {n}"), [x - 60.0, 780.0, REAR_END], [x + 60.0, 880.0, REAR_END + 20.0], false);
        block_between(ai, &format!("Reflector {n}"), [x - 60.0, 250.0, REAR_END], [x + 60.0, 280.0, REAR_END + 8.0], false);
    }
    look(ai, "ABS", "translucent red plastic", None);
    ai.save("Tail Lights.mendy");
}

/// A long bench along the right side; the left one is the same turned round.
fn bench(ai: &mut Ai) {
    ai.part();
    let [z0, z1] = BENCH_Z;
    block_between(ai, "Cushion", [540.0, 650.0, z0], [880.0, 740.0, z1], false);
    ai.ok("fillet", json!({ "edges": [[540.0, 740.0, (z0 + z1) / 2.0]], "radius": 25, "name": "Cushion edge" }));
    block_between(ai, "Back", [860.0, 740.0, z0], [880.0, 1150.0, z1], false);
    block_between(ai, "Front board", [540.0, FLOOR, z0], [560.0, 650.0, z1], false);
    look(ai, "Nylon", "brown leather", Some(MAROON));
    paint(ai, "polished steel", None, |f| { let c = c3(f, "center"); c[1] < 649.0 });
    ai.save("Passenger Bench.mendy");
}

// ---------------------------------------------------------------- roof and fittings

fn roof(ai: &mut Ai) {
    ai.part();
    let n = 24;
    let w = BW + 60.0;
    let mut pts: Vec<[f64; 2]> = (0..=n).map(|i| { let x = -w + 2.0 * w * i as f64 / n as f64; [x, roof_y(x, 0.0)] }).collect();
    pts.extend((0..=n).rev().map(|i| { let x = -w + 2.0 * w * i as f64 / n as f64; [x, roof_y(x, ROOF_T)] }));
    front(ai, "Roof", ROOF_FRONT, ROOF_REAR - ROOF_FRONT, vec![closed(&pts)], false);
    look(ai, "Plain Carbon Steel", "car paint black", Some(YELLOW));
    ai.save("Roof.mendy");
}

/// The rails on the roof, for luggage.
fn roof_rack(ai: &mut Ai) {
    ai.part();
    for (n, x) in [("R", 820.0), ("L", -820.0)] {
        let y = roof_y(x, 0.0);
        cyl(ai, &format!("Rail {n}"), [x, y + 40.0, 400.0], "z", 30.0, 4100.0, false);
        for k in 0..6 {
            let z = 420.0 + k as f64 * 800.0;
            block_between(ai, &format!("Stand {n}{}", k + 1), [x - 10.0, y - 10.0, z], [x + 10.0, y + 40.0, z + 20.0], false);
        }
    }
    look(ai, "Alloy Steel", "chrome", None);
    ai.save("Roof Rack.mendy");
}

/// The lit signboard of the route on the roof's front.
fn signboard(ai: &mut Ai) {
    ai.part();
    let y0 = roof_y(0.0, 0.0) - 20.0;
    block_between(ai, "Board", [-650.0, y0, ROOF_FRONT], [650.0, y0 + 150.0, ROOF_FRONT + 30.0], false);
    // The letters face the front (−Z): drawn mirrored on the Front plane.
    front(ai, "Route", ROOF_FRONT, 4.0, vec![json!({ "type": "text", "text": "CUBAO - QUIAPO", "at": [0.0, y0 + 45.0], "height": 70.0, "align": "center", "mirrored": true })], true);
    look(ai, "ABS", "powder coat white", None);
    paint(ai, "car paint red", Some(RED), |f| c3(f, "center")[2] < ROOF_FRONT - 1.0);
    ai.save("Route Signboard.mendy");
}

/// Rails to hold on to along the ceiling, and the handles at the entrance.
fn hand_rails(ai: &mut Ai) {
    ai.part();
    for (n, x) in [("R", 400.0), ("L", -400.0)] {
        cyl(ai, &format!("Ceiling rail {n}"), [x, 1600.0, BENCH_Z[0]], "z", 30.0, BENCH_Z[1] - BENCH_Z[0], false);
        for k in 0..5 {
            let z = BENCH_Z[0] + 50.0 + k as f64 * 700.0;
            block_between(ai, &format!("Hanger {n}{}", k + 1), [x - 8.0, 1600.0, z], [x + 8.0, roof_y(x, ROOF_T) + 5.0, z + 16.0], false);
        }
        let xh = if x > 0.0 { 330.0 } else { -330.0 };
        cyl(ai, &format!("Handle {n}"), [xh, 450.0, REAR_END + 30.0], "y", 30.0, 900.0, false);
        for (m, y) in [("low", 500.0), ("high", 1300.0)] {
            block_between(ai, &format!("Handle {n} {m}"), [xh - 8.0, y, REAR_END], [xh + 8.0, y + 16.0, REAR_END + 30.0], false);
        }
    }
    look(ai, "Alloy Steel", "chrome", None);
    ai.save("Hand Rails.mendy");
}

/// A mirror on an arm from each windshield post.
fn side_mirrors(ai: &mut Ai) {
    ai.part();
    for (n, s) in [("R", 1.0), ("L", -1.0)] {
        let (a, _) = span(s, BW, BW + 200.0);
        cyl(ai, &format!("Arm {n}"), [a, 1300.0, 320.0], "x", 20.0, 200.0, false);
        bx(ai, &format!("Head {n}"), s, [BW + 180.0, BW + 320.0], [1180.0, 1400.0], [305.0, 330.0], false);
    }
    look(ai, "Alloy Steel", "chrome", None);
    paint(ai, "mirror", None, |f| c3(f, "center")[2] > 329.0);
    ai.save("Side Mirrors.mendy");
}

/// The steps under the cab's entrances.
fn running_boards(ai: &mut Ai) {
    ai.part();
    for (n, s) in [("R", 1.0), ("L", -1.0)] {
        bx(ai, &format!("Board {n}"), s, [BW, BW + 110.0], [140.0, 160.0], [CAB + 20.0, 900.0], false);
        for (m, z) in [("front", 420.0), ("rear", 820.0)] {
            bx(ai, &format!("Bracket {n} {m}"), s, [RAIL, BW + 110.0], [120.0, 140.0], [z, z + 40.0], false);
        }
    }
    look(ai, "6061 Aluminum", "brushed aluminum", None);
    ai.save("Running Boards.mendy");
}

#[test]
#[ignore]
fn jeepney_body() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_JEEPNEY").expect("MENDY_JEEPNEY=<folder>"));
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Hood", Box::new(hood)),
        ("Hood Ornament", Box::new(hood_ornament)),
        ("Grille", Box::new(grille)),
        ("Front Fender Right", Box::new(|ai: &mut Ai| fender(ai, 1.0))),
        ("Front Fender Left", Box::new(|ai: &mut Ai| fender(ai, -1.0))),
        ("Headlights", Box::new(headlights)),
        ("Cowl", Box::new(cowl)),
        ("Windshield Frame", Box::new(windshield_frame)),
        ("Windshield Glass", Box::new(windshield_glass)),
        ("Dashboard", Box::new(dashboard)),
        ("Front Seat", Box::new(front_seat)),
        ("Battery Box", Box::new(battery_box)),
        ("Floor", Box::new(floor)),
        ("Body Side Right", Box::new(|ai: &mut Ai| body_side(ai, 1.0))),
        ("Body Side Left", Box::new(|ai: &mut Ai| body_side(ai, -1.0))),
        ("Rear Panel", Box::new(rear_panel)),
        ("Tail Lights", Box::new(tail_lights)),
        ("Passenger Bench", Box::new(bench)),
        ("Roof", Box::new(roof)),
        ("Roof Rack", Box::new(roof_rack)),
        ("Route Signboard", Box::new(signboard)),
        ("Hand Rails", Box::new(hand_rails)),
        ("Side Mirrors", Box::new(side_mirrors)),
        ("Running Boards", Box::new(running_boards)),
    ];
    for (name, make) in &parts {
        if only.as_deref().is_some_and(|o| !o.split(',').any(|x| x == *name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        let s = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {:.0} mm³, bodies {}, errors {:?}, {:.1} s", s["volume_mm3"].as_f64().unwrap_or(0.0), ai.0.out.bodies.len(), ai.0.out.errors, t.elapsed().as_secs_f64());
        assert!(ai.0.out.errors.is_empty(), "{name}: {:?}", ai.0.out.errors);
    }
    if only.is_some() && std::env::var("MENDY_ASSEMBLE").is_err() {
        return;
    }
    assemble(&mut ai, parts.iter().map(|p| p.0).collect());
}

fn assemble(ai: &mut Ai, parts: Vec<&str>) {
    let t = std::time::Instant::now();
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let z0 = [0.0; 3];
    let put = |ai: &mut Ai, file: &str, at: [f64; 3], deg: [f64; 3]| {
        let f = ai.file(file);
        ai.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": deg, "fixed": true }));
    };
    put(ai, "Jeepney Chassis.mendyasm", z0, z0);
    eprintln!("chassis in: {:.1} s", t.elapsed().as_secs_f64());
    for p in parts {
        put(ai, &format!("{p}.mendy"), z0, z0);
    }
    // The left bench: the right one turned half round about its middle.
    put(ai, "Passenger Bench.mendy", [0.0, 0.0, BENCH_Z[0] + BENCH_Z[1]], [0.0, 180.0, 0.0]);
    eprintln!("all in: {:.1} s", t.elapsed().as_secs_f64());
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Jeepney.mendyasm");
    eprintln!("done: {:.1} s", t.elapsed().as_secs_f64());
}

/// Where the time of opening the jeepney's chassis goes (MENDY_PROFILE=1 for the kernel's part).
#[test]
#[ignore]
fn jeepney_open_time() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_JEEPNEY").expect("MENDY_JEEPNEY=<folder>"));
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let files = std::env::var("MENDY_FILES").unwrap_or_else(|_| "Jeepney Diesel Engine.mendyasm,Jeepney Chassis.mendyasm".into());
    for f in files.split(',') {
        let t = std::time::Instant::now();
        let path = ai.file(f);
        ai.ok("open_document", json!({ "path": path, "discard_changes": true }));
        eprintln!("TIME open {f}: {:.1} s", t.elapsed().as_secs_f64());
        eprintln!("{}", mendy_kernel::profile_report().lines().take(15).collect::<Vec<_>>().join("\n"));
    }
}
