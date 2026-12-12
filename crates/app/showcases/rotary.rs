//! A single-rotor Wankel engine, made with the AI's own commands, with its
//! assembly, motion study and production drawings. Our own design, sized
//! like the usual automotive rotor: generating radius R = 105 mm,
//! eccentricity e = 15 mm, rotor housing 80 mm wide (K = R/e = 7), so one
//! chamber sweeps 3·√3·R·e·B = 654 cm³.
//!
//! The shaft turns about Z (the engine's front is +Z), the trochoid's long
//! axis is vertical, spark plugs on the right (+X), ports on the left (−X).
//!
//! `MENDY_ROTARY=<folder> cargo test -p mendy-cad --lib rotary_engine -- --ignored`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none; MENDY_NO_DRAWINGS.)

use std::f64::consts::{PI, TAU};

use serde_json::{Value, json};

use super::showcase::{Ai, circle, closed, cyl, hull, v3};
use crate::state::Cad;

/// Generating radius, eccentricity, housing width.
const R: f64 = 105.0;
const E: f64 = 15.0;
const B: f64 = 80.0;
/// The rotor is drawn for a trochoid this much smaller: its flanks stay 2 mm
/// off the housing and the apex seals make up the rest.
const RP: f64 = 103.0;
/// The rotor's faces, 0.15 mm from the side housings.
const RZ: [f64; 2] = [0.15, 79.85];
/// Gears: module 3, the rotor's internal gear 30 teeth (pitch radius 3e),
/// the stationary gear 20 (2e): the rotor turns a third as fast as the shaft.
const MODULE: f64 = 3.0;
const RING_TEETH: usize = 30;
/// How much thinner each flank of the stationary gear's teeth is.
const BACKLASH: f64 = 0.15;
const STAT_TEETH: usize = 20;
/// Side housings: front from B to B + 40, rear from −40 to 0.
const SIDE: f64 = 40.0;
/// The outline of the housings.
const HALF: [f64; 2] = [140.0, 168.0];
/// Where the plugs are (Y), on the right.
const PLUGS: [f64; 2] = [16.0, -14.0];
/// The middle of the intake ports (Y) and the exhaust port (Y), on the left.
const INTAKE_Y: f64 = 35.0;
const EXHAUST_Y: f64 = -55.0;

// ---------------------------------------------------------------- geometry

/// A point of the epitrochoid of generating radius `r`, turned so that its
/// long axis is vertical: (x, y) of the usual form becomes (−y, x).
fn trochoid(t: f64, r: f64) -> [f64; 2] {
    let (x, y) = (E * (3.0 * t).cos() + r * t.cos(), E * (3.0 * t).sin() + r * t.sin());
    [-y, x]
}

/// The housing's running surface, `n` points.
fn trochoid_points(r: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n).map(|i| trochoid(TAU * i as f64 / n as f64, r)).collect()
}

/// The unit normal (outwards) of the trochoid at t.
fn trochoid_normal(t: f64, r: f64) -> [f64; 2] {
    let h = 1e-5;
    let (a, b) = (trochoid(t - h, r), trochoid(t + h, r));
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dy * dy).sqrt();
    // Counterclockwise: the outside is to the right.
    [dy / l, -dx / l]
}

/// The rotor's flank: the inner envelope of the trochoid of radius `rp` as
/// the rotor sees it, as the radius at each half degree from its first apex
/// (in the rotor's own frame, apex at angle 0).
fn flank(rp: f64) -> Vec<f64> {
    let bins = 720;
    let mut r = vec![f64::INFINITY; bins];
    let curve: Vec<[f64; 2]> = (0..2400).map(|i| {
        let t = TAU * i as f64 / 2400.0;
        [E * (3.0 * t).cos() + rp * t.cos(), E * (3.0 * t).sin() + rp * t.sin()]
    }).collect();
    let poses = 1080;
    for j in 0..poses {
        let phi = 3.0 * TAU * j as f64 / poses as f64;
        let (c, psi) = ([E * phi.cos(), E * phi.sin()], phi / 3.0);
        let (s, co) = (-psi).sin_cos();
        let polar: Vec<(f64, f64)> = curve.iter().map(|p| {
            let (x, y) = (p[0] - c[0], p[1] - c[1]);
            let (x, y) = (x * co - y * s, x * s + y * co);
            (y.atan2(x).rem_euclid(TAU), (x * x + y * y).sqrt())
        }).collect();
        for k in 0..polar.len() {
            let (a, b) = (polar[k], polar[(k + 1) % polar.len()]);
            let mut span = b.0 - a.0;
            if span > PI {
                span -= TAU;
            } else if span < -PI {
                span += TAU;
            }
            let (lo, hi) = if span >= 0.0 { (a.0, a.0 + span) } else { (a.0 + span, a.0) };
            let first = (lo / TAU * bins as f64).ceil() as i64;
            let last = (hi / TAU * bins as f64).floor() as i64;
            for m in first..=last {
                let ang = m as f64 / bins as f64 * TAU;
                let f = if span.abs() > 1e-12 { ((ang - a.0) / span).clamp(0.0, 1.0) } else { 0.0 };
                let f = if span >= 0.0 { f } else { ((a.0 - ang) / -span).clamp(0.0, 1.0) };
                let rr = a.1 + (b.1 - a.1) * f;
                let i = m.rem_euclid(bins as i64) as usize;
                r[i] = r[i].min(rr);
            }
        }
    }
    r
}

/// The flank radius at an angle (degrees) from an apex.
fn flank_at(f: &[f64], deg: f64) -> f64 {
    let x = deg.rem_euclid(360.0) * 2.0;
    let (i, t) = (x.floor() as usize % f.len(), x.fract());
    f[i] * (1.0 - t) + f[(i + 1) % f.len()] * t
}

/// The rotor's center at the start, and a point of the rotor at `deg` from
/// its top apex (counterclockwise) and radius r.
const ROTOR_C: [f64; 2] = [0.0, E];
fn on_rotor(deg: f64, r: f64) -> [f64; 2] {
    let a = (90.0 + deg).to_radians();
    [ROTOR_C[0] + r * a.cos(), ROTOR_C[1] + r * a.sin()]
}

/// A point at angle `deg` (from +X) and radius r about a center.
fn polar(c: [f64; 2], deg: f64, r: f64) -> [f64; 2] {
    let a = deg.to_radians();
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

/// A rectangle turned to angle `deg`, from radius r0 to r1 and `w` wide, about c.
fn radial_bar(c: [f64; 2], deg: f64, r0: f64, r1: f64, w: f64) -> Vec<[f64; 2]> {
    let a = deg.to_radians();
    let (u, n) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
    [(r0, -w / 2.0), (r1, -w / 2.0), (r1, w / 2.0), (r0, w / 2.0)].iter().map(|(r, t)| [c[0] + u[0] * r + n[0] * t, c[1] + u[1] * r + n[1] * t]).collect()
}

/// A tooth about c at angle `deg`: (radius, half width) at its foot and tip.
fn tooth(c: [f64; 2], deg: f64, foot: (f64, f64), tip: (f64, f64)) -> Vec<[f64; 2]> {
    let a = deg.to_radians();
    let (u, n) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
    [(foot.0, -foot.1), (tip.0, -tip.1), (tip.0, tip.1), (foot.0, foot.1)].iter().map(|(r, t)| [c[0] + u[0] * r + n[0] * t, c[1] + u[1] * r + n[1] * t]).collect()
}

/// Points along the outline offset `d` outside the trochoid of radius R,
/// evenly by arc length, `n` of them: (point, the trochoid's t there).
fn around(d: f64, n: usize) -> Vec<([f64; 2], f64)> {
    let m = 3600;
    let pts: Vec<([f64; 2], f64)> = (0..m).map(|i| {
        let t = TAU * i as f64 / m as f64;
        let (p, q) = (trochoid(t, R), trochoid_normal(t, R));
        ([p[0] + q[0] * d, p[1] + q[1] * d], t)
    }).collect();
    let len: Vec<f64> = (0..m).map(|i| { let (a, b) = (pts[i].0, pts[(i + 1) % m].0); ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() }).collect();
    let total: f64 = len.iter().sum();
    let (mut out, mut walked, mut i) = (vec![], 0.0, 0);
    for k in 0..n {
        // Half a step on, so that none sits on an axis.
        let at = total * (k as f64 + 0.5) / n as f64;
        while walked + len[i] < at {
            walked += len[i];
            i += 1;
        }
        out.push(pts[i]);
    }
    out
}

/// Kept clear of the plugs, the intake and the exhaust.
fn clear_of_ports(p: [f64; 2]) -> bool {
    let plugs = p[0] > 0.0 && p[1] > PLUGS[1] - 20.0 && p[1] < PLUGS[0] + 20.0;
    let intake = p[0] < 0.0 && (p[1] - INTAKE_Y).abs() < 26.0;
    let exhaust = p[0] < 0.0 && (p[1] - EXHAUST_Y).abs() < 28.0;
    !(plugs || intake || exhaust)
}

/// Tension bolts, dowels and coolant passages: the same in all three housings.
fn bolt_points() -> Vec<[f64; 2]> {
    around(34.0, 16).into_iter().map(|p| p.0).filter(|p| clear_of_ports(*p)).collect()
}

fn dowel_points() -> Vec<[f64; 2]> {
    // Between two bolts, high on the right and low on the left.
    let all: Vec<[f64; 2]> = around(34.0, 32).into_iter().map(|p| p.0).filter(|p| clear_of_ports(*p)).collect();
    let pick = |f: &dyn Fn(&[f64; 2]) -> f64| *all.iter().filter(|p| !bolt_points().iter().any(|b| (b[0] - p[0]).hypot(b[1] - p[1]) < 5.0)).max_by(|a, b| f(a).total_cmp(&f(b))).unwrap();
    vec![pick(&|p| p[0] + p[1]), pick(&|p| -p[0] - p[1])]
}

/// Coolant passages: slots along the trochoid, 15 mm outside it.
fn coolant() -> Vec<Value> {
    around(15.0, 22).into_iter().filter(|(p, _)| clear_of_ports(*p)).map(|(p, t)| {
        let (a, b) = (trochoid(t - 0.06, R), trochoid(t + 0.06, R));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let h = 9.0;
        json!({ "type": "slot", "from": [p[0] - dx / l * h, p[1] - dy / l * h], "to": [p[0] + dx / l * h, p[1] + dy / l * h], "width": 7 })
    }).collect()
}

/// Where the trochoid is on the right at height y.
fn trochoid_x_at(y: f64) -> f64 {
    (0..36000).map(|i| trochoid(TAU * i as f64 / 36000.0, R)).filter(|p| p[0] > 0.0).min_by(|a, b| (a[1] - y).abs().total_cmp(&(b[1] - y).abs())).unwrap()[0]
}

// ---------------------------------------------------------------- helpers

pub(super) fn spline(points: Vec<[f64; 2]>, closed: bool) -> Value {
    json!({ "type": "spline", "points": points, "closed": closed })
}

pub(super) fn plane(ai: &mut Ai, name: &str, base: &str, offset: f64) {
    ai.ok("reference_plane", json!({ "base": base, "offset": offset, "name": name }));
}

/// Outlines on a plane parallel to Front at z, made solid from z to z + depth.
pub(super) fn slab(ai: &mut Ai, name: &str, z: f64, depth: f64, shapes: Vec<Value>, cut: bool) {
    plane(ai, &format!("{name} plane"), "front", z);
    ai.ok("create_sketch", json!({ "plane": { "feature": format!("{name} plane") }, "entities": shapes, "name": format!("{name} sketch") }));
    if cut {
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "cut": true, "reverse": true, "name": name }));
    } else {
        ai.ok("extrude", json!({ "sketch": format!("{name} sketch"), "depth": depth, "name": name }));
    }
}

pub(super) fn volume(ai: &mut Ai) -> f64 {
    ai.ok("mass_properties", json!({}))["volume_mm3"].as_f64().unwrap_or(0.0)
}

/// A cut that must take something away.
#[track_caller]
pub(super) fn cut_checked(ai: &mut Ai, name: &str, z: f64, depth: f64, shapes: Vec<Value>) {
    let before = volume(ai);
    slab(ai, name, z, depth, shapes, true);
    let after = volume(ai);
    assert!(after < before - 1.0, "{name} took nothing away ({before} → {after})");
}

/// A picture by render_view (as the AI sees it), kept in Pictures/.
pub(super) fn snap(ai: &mut Ai, name: &str, view: &str) {
    let v = super::perform(&mut ai.0, &mut ai.1, "render_view", &json!({ "view": view, "width": 900, "height": 700 }));
    let Some(data) = v["content"][0]["data"].as_str() else { return eprintln!("{name}: no picture: {v}") };
    let abc = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = (0u32, 0u32);
    let mut out = vec![];
    for c in data.bytes().filter(|c| *c != b'=') {
        let Some(k) = abc.bytes().position(|x| x == c) else { continue };
        bits = ((bits.0 << 6) | k as u32, bits.1 + 6);
        if bits.1 >= 8 {
            bits.1 -= 8;
            out.push((bits.0 >> bits.1) as u8);
        }
    }
    let dir = ai.2.join("Pictures");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.png")), out).unwrap();
}

pub(super) fn mat(ai: &mut Ai, material: &str, look: &str) {
    ai.ok("set_appearance", json!({ "material": material }));
    ai.look(look, vec![]);
}

/// Custom properties for the bill of materials.
pub(super) fn props(ai: &mut Ai, number: &str, description: &str) {
    ai.ok("set_configurations", json!({ "properties": { "PartNo": number, "Description": description } }));
}

fn housing_outline() -> Value {
    json!({ "type": "rectangle", "center": [0.0, 0.0], "width": 2.0 * HALF[0], "height": 2.0 * HALF[1] })
}

fn round_corners(ai: &mut Ai, z0: f64, z1: f64, r: f64) {
    let zm = (z0 + z1) / 2.0;
    let corners: Vec<Value> = [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].iter().map(|s| json!([s[0] * HALF[0], s[1] * HALF[1], zm])).collect();
    ai.ok("fillet", json!({ "edges": corners, "radius": r, "name": "Corners" }));
}

// ---------------------------------------------------------------- parts

fn rotor_housing(ai: &mut Ai) {
    ai.part();
    slab(ai, "Housing", 0.0, B, vec![housing_outline()], false);
    round_corners(ai, 0.0, B, 24.0);
    cut_checked(ai, "Trochoid", -1.0, B + 2.0, vec![spline(trochoid_points(R, 240), true)]);
    cut_checked(ai, "Coolant passages", -1.0, B + 2.0, coolant());
    let bolts: Vec<Value> = bolt_points().iter().map(|p| circle(*p, 11.0)).collect();
    cut_checked(ai, "Tension bolt holes", -1.0, B + 2.0, bolts);
    for (face_z, n) in [(B, "front"), (0.0, "rear")] {
        let at: Vec<Value> = dowel_points().iter().map(|p| json!([p[0], p[1], face_z])).collect();
        ai.ok("hole", json!({ "positions": at, "diameter": 10.0, "depth": 10.5, "name": format!("Dowel holes {n}") }));
    }
    // The exhaust port, through the wall at the lower left, and its flange.
    let xw = -trochoid_x_at(EXHAUST_Y) + 10.0;
    ai.ok("box", json!({ "corner": [-HALF[0] - 1.0, EXHAUST_Y - 15.0, 22.0], "size": [HALF[0] + 1.0 + xw, 30.0, 36.0], "cut": true, "name": "Exhaust port" }));
    let studs: Vec<Value> = [8.0, 72.0].iter().map(|z| json!([-HALF[0], EXHAUST_Y, z])).collect();
    ai.ok("hole", json!({ "positions": studs, "diameter": 6.8, "depth": 18.0, "name": "Exhaust stud holes M8" }));
    // Two plugs on the right: a well for the plug's hex, the thread to the chamber.
    for (i, y) in PLUGS.iter().enumerate() {
        let xt = trochoid_x_at(*y);
        cyl(ai, &format!("Plug well {}", i + 1), [116.0, *y, B / 2.0], "x", 24.0, HALF[0] - 115.0, true);
        cyl(ai, &format!("Plug thread M14 {}", i + 1), [xt - 3.0, *y, B / 2.0], "x", 14.0, 120.0 - xt, true);
    }
    // Coolant in and out on top, the name on the left side.
    cyl(ai, "Coolant outlet", [30.0, HALF[1] - 30.0, B / 2.0], "y", 22.0, 31.0, true);
    let side = ai.top([-1.0, 0.0, 0.0]);
    let (at, _) = super::showcase::on_face(&side, [-HALF[0], 100.0, 6.0]);
    // Read from the left: the letters run along +Z.
    let (sx, sy) = (v3(&side["sketch_x"]), v3(&side["sketch_y"]));
    let turn = sy[2].atan2(sx[2]).to_degrees();
    ai.ok("create_sketch", json!({ "plane": { "face": [-HALF[0], 100.0, 40.0] }, "entities": [{ "type": "text", "text": "MENDY R1-654", "at": at, "height": 7.0, "angle_deg": turn }], "name": "Name" }));
    ai.ok("extrude", json!({ "sketch": "Name", "depth": 0.8, "name": "Name emboss" }));
    mat(ai, "A356-T6 Cast Aluminum", "brushed aluminum");
    // The running surface is chrome-plated.
    let running: Vec<u64> = ai.faces_where(|f| f["kind"] != "plane" && f["kind"] != "cylinder" && v3(&f["center"])[0].abs() < 95.0 && v3(&f["center"])[1].abs() < 125.0);
    ai.look("chrome", running);
    props(ai, "MR-100", "Rotor housing, trochoid chrome plated");
    ai.save("Rotor Housing.mendy");
}

/// The side port: a pocket in the face towards the rotor, and a runner out
/// to the left at the middle of the housing.
fn side_port(ai: &mut Ai, face_z: f64, into: f64) {
    let pocket = hull(&[([-74.0, INTAKE_Y + 10.0], 9.0), ([-72.0, INTAKE_Y - 12.0], 8.0), ([-64.0, INTAKE_Y], 6.0)]);
    let (z, depth) = if into > 0.0 { (face_z, 27.0) } else { (face_z - 27.0, 27.0) };
    cut_checked(ai, "Intake port", z, depth, vec![closed(&pocket)]);
    let mid = face_z + into * SIDE / 2.0;
    cyl(ai, "Intake runner", [-HALF[0] - 1.0, INTAKE_Y, mid], "x", 28.0, HALF[0] - 70.0, true);
    let studs: Vec<Value> = [INTAKE_Y + 24.0, INTAKE_Y - 24.0].iter().map(|y| json!([-HALF[0], *y, mid])).collect();
    ai.ok("hole", json!({ "positions": studs, "diameter": 6.8, "depth": 16.0, "name": "Intake stud holes M8" }));
}

fn front_housing(ai: &mut Ai) {
    ai.part();
    let z0 = B;
    slab(ai, "Housing", z0, SIDE, vec![housing_outline()], false);
    round_corners(ai, z0, z0 + SIDE, 24.0);
    cut_checked(ai, "Coolant passages", z0 - 1.0, SIDE + 2.0, coolant());
    let bolts: Vec<Value> = bolt_points().iter().map(|p| circle(*p, 11.0)).collect();
    cut_checked(ai, "Tension bolt holes", z0 - 1.0, SIDE + 2.0, bolts);
    let at: Vec<Value> = dowel_points().iter().map(|p| json!([p[0], p[1], z0])).collect();
    ai.ok("hole", json!({ "positions": at, "diameter": 10.0, "depth": 10.5, "name": "Dowel holes" }));
    // The stationary gear sits in a recess, its hub in the bore.
    cyl(ai, "Gear recess", [0.0, 0.0, z0 - 1.0], "z", 102.0, 13.0, true);
    cyl(ai, "Bore", [0.0, 0.0, z0 + 11.0], "z", 56.0, SIDE, true);
    let screws: Vec<Value> = (0..6).map(|k| { let p = polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 42.0); json!([p[0], p[1], z0 + SIDE]) }).collect();
    ai.ok("hole", json!({ "positions": screws, "diameter": 9.0, "depth": 28.0, "name": "Gear screw holes" }));
    side_port(ai, z0, 1.0);
    mat(ai, "Gray Cast Iron", "brushed steel");
    props(ai, "MR-110", "Front side housing, intake port");
    ai.save("Front Side Housing.mendy");
}

fn rear_housing(ai: &mut Ai) {
    ai.part();
    let z0 = -SIDE;
    slab(ai, "Housing", z0, SIDE, vec![housing_outline()], false);
    round_corners(ai, z0, 0.0, 24.0);
    cut_checked(ai, "Coolant passages", z0 - 1.0, SIDE + 2.0, coolant());
    let bolts: Vec<Value> = bolt_points().iter().map(|p| json!([p[0], p[1], 0.0])).collect();
    ai.ok("hole", json!({ "positions": bolts, "diameter": 8.5, "depth": 30.0, "name": "Tension bolt threads M10" }));
    let at: Vec<Value> = dowel_points().iter().map(|p| json!([p[0], p[1], 0.0])).collect();
    ai.ok("hole", json!({ "positions": at, "diameter": 10.0, "depth": 10.5, "name": "Dowel holes" }));
    cyl(ai, "Bearing bore", [0.0, 0.0, z0 - 1.0], "z", 44.0, SIDE + 2.0, true);
    cyl(ai, "Seal recess", [0.0, 0.0, z0 - 1.0], "z", 60.0, 7.0, true);
    side_port(ai, 0.0, -1.0);
    mat(ai, "Gray Cast Iron", "brushed steel");
    props(ai, "MR-120", "Rear side housing, intake port");
    ai.save("Rear Side Housing.mendy");
}

fn rotor(ai: &mut Ai, f: &[f64]) {
    ai.part();
    let rz = RZ[1] - RZ[0];
    // Three flanks, apex to apex.
    let flanks: Vec<Value> = (0..3).map(|k| {
        let a0 = 120.0 * k as f64;
        let pts: Vec<[f64; 2]> = (0..=60).map(|i| { let d = a0 + 2.0 * i as f64; let r = if i == 0 || i == 60 { RP } else { flank_at(f, d) }; on_rotor(d, r) }).collect();
        spline(pts, false)
    }).collect();
    slab(ai, "Rotor", RZ[0], rz, flanks, false);
    let c = ROTOR_C;
    // The bore for its bearing, and the internal gear's pocket in front.
    let pitch = MODULE * RING_TEETH as f64 / 2.0;
    let root = pitch + 1.25 * MODULE;
    cyl(ai, "Bearing bore", [c[0], c[1], RZ[0] - 1.0], "z", 80.0, 67.5, true);
    cyl(ai, "Gear pocket", [c[0], c[1], 65.9], "z", root * 2.0, 15.0, true);
    // The internal gear: teeth from the pocket's wall inwards, a gap where
    // the stationary gear's tooth is at the start (straight down).
    let step = 360.0 / RING_TEETH as f64;
    let first = -90.0 + step / 2.0;
    let t = tooth([c[0], c[1]], first, (root + 0.6, 3.0), (pitch - MODULE + 0.2, 1.55));
    slab(ai, "Ring tooth", 65.9, RZ[1] - 65.9, vec![closed(&t)], false);
    let gap = polar(c, first + step / 2.0, root);
    ai.ok("circular_pattern", json!({ "features": ["Ring tooth"], "axis": { "face": [gap[0], gap[1], 72.0] }, "count": RING_TEETH, "name": "Internal gear" }));
    // Apex seal slots and corner seal holes.
    let slots: Vec<Value> = (0..3).map(|k| closed(&radial_bar(c, 90.0 + 120.0 * k as f64, 93.8, RP + 4.0, 3.1))).collect();
    cut_checked(ai, "Apex seal slots", RZ[0] - 1.0, rz + 2.0, slots);
    let corners: Vec<Value> = (0..3).map(|k| circle(on_rotor(120.0 * k as f64, CORNER_R), 11.0)).collect();
    cut_checked(ai, "Corner seal holes rear", RZ[0] - 1.0, 5.0, corners.clone());
    cut_checked(ai, "Corner seal holes front", RZ[1] - 4.0, 5.0, corners);
    // Side seal grooves on both faces, 5.5 to 6.5 mm in from the flanks.
    let grooves: Vec<Value> = (0..3).map(|k| closed(&side_seal(f, k, 5.5, 6.5))).collect();
    cut_checked(ai, "Side seal grooves rear", RZ[0] - 1.0, 2.8, grooves.clone());
    cut_checked(ai, "Side seal grooves front", RZ[1] - 1.8, 2.8, grooves);
    // Oil seal grooves.
    let ring = |r: f64| vec![circle(c, 2.0 * (r + 1.2)), circle(c, 2.0 * r)];
    cut_checked(ai, "Oil seal groove rear", RZ[0] - 1.0, 3.0, ring(OIL_SEAL_R));
    cut_checked(ai, "Oil seal groove front", RZ[1] - 2.0, 3.0, ring(OIL_SEAL_R));
    // A combustion recess in the middle of each flank.
    let recesses: Vec<Value> = (0..3).map(|k| closed(&recess(f, k))).collect();
    cut_checked(ai, "Combustion recesses", B / 2.0 - 26.0, 52.0, recesses);
    mat(ai, "Ductile Iron", "cast iron");
    props(ai, "MR-200", "Rotor, nodular cast iron, balanced");
    ai.save("Rotor.mendy");
}

/// Corner seals: their middle's distance from the rotor's center.
const CORNER_R: f64 = 95.5;
const OIL_SEAL_R: f64 = 52.0;

/// A side seal's groove (or the seal), between `d0` and `d1` mm in from flank k.
fn side_seal(f: &[f64], k: usize, d0: f64, d1: f64) -> Vec<[f64; 2]> {
    let a0 = 120.0 * k as f64 + 9.0;
    let n = 52;
    let deg = |i: usize| a0 + 102.0 * i as f64 / n as f64;
    let mut pts: Vec<[f64; 2]> = (0..=n).map(|i| on_rotor(deg(i), flank_at(f, deg(i)) - d0)).collect();
    pts.extend((0..=n).rev().map(|i| on_rotor(deg(i), flank_at(f, deg(i)) - d1)));
    pts
}

/// A combustion recess in flank k: 4 mm deep in its middle.
fn recess(f: &[f64], k: usize) -> Vec<[f64; 2]> {
    let a0 = 120.0 * k as f64 + 32.0;
    let n = 28;
    let deg = |i: usize| a0 + 56.0 * i as f64 / n as f64;
    let mut pts: Vec<[f64; 2]> = (0..=n).map(|i| on_rotor(deg(i), flank_at(f, deg(i)) + 2.0)).collect();
    pts.extend((0..=n).rev().map(|i| {
        let s = i as f64 / n as f64;
        on_rotor(deg(i), flank_at(f, deg(i)) - 4.0 * (PI * s).sin().powf(0.4))
    }));
    pts
}

fn apex_seal(ai: &mut Ai) {
    ai.part();
    let c = ROTOR_C;
    slab(ai, "Seal", RZ[0] + 0.1, RZ[1] - RZ[0] - 0.2, vec![closed(&radial_bar(c, 90.0, 94.0, RP + 1.6, 3.0))], false);
    // The tip is rounded so that it rides the trochoid at any lean.
    let top = c[1] + RP + 1.6;
    ai.ok("fillet", json!({ "edges": [[1.5, top, B / 2.0], [-1.5, top, B / 2.0]], "radius": 1.2, "name": "Tip" }));
    mat(ai, "Cast Iron", "polished steel");
    props(ai, "MR-210", "Apex seal, 3 mm, chilled cast iron");
    ai.save("Apex Seal.mendy");
}

fn corner_seal(ai: &mut Ai) {
    ai.part();
    let p = on_rotor(0.0, CORNER_R);
    cyl(ai, "Seal", [p[0], p[1], RZ[0] + 0.1], "z", 10.9, 3.8, false);
    // The apex seal's end goes in from the outside: the slot stops short
    // of the inner side, which holds the two halves together.
    let inner = ROTOR_C[1] + 93.8;
    ai.ok("box", json!({ "corner": [p[0] - 1.6, inner, RZ[0]], "size": [3.2, p[1] + 7.0 - inner, 5.0], "cut": true, "name": "Slot" }));
    mat(ai, "Alloy Steel", "polished steel");
    props(ai, "MR-220", "Corner seal");
    ai.save("Corner Seal.mendy");
}

fn side_seal_part(ai: &mut Ai, f: &[f64]) {
    ai.part();
    // In the groove of the first flank (from the top apex), 1.7 mm high.
    slab(ai, "Seal", RZ[0] + 0.1, 1.7, vec![closed(&side_seal(f, 0, 5.6, 6.4))], false);
    mat(ai, "Alloy Steel", "polished steel");
    props(ai, "MR-230", "Side seal, 0.8 mm");
    ai.save("Side Seal.mendy");
}

fn rotor_bearing(ai: &mut Ai) {
    ai.part();
    let c = ROTOR_C;
    slab(ai, "Bearing", 2.0, 62.0, vec![circle(c, 80.0), circle(c, 74.06)], false);
    mat(ai, "Leaded Bronze", "polished brass");
    props(ai, "MR-240", "Rotor bearing, steel-backed lead bronze");
    ai.save("Rotor Bearing.mendy");
}

fn main_bearing(ai: &mut Ai) {
    ai.part();
    slab(ai, "Bearing", 0.0, 36.0, vec![circle([0.0, 0.0], 44.0), circle([0.0, 0.0], 40.06)], false);
    mat(ai, "Leaded Bronze", "polished brass");
    props(ai, "MR-310", "Main bearing, steel-backed lead bronze");
    ai.save("Main Bearing.mendy");
}

fn stationary_gear(ai: &mut Ai) {
    ai.part();
    let pitch = MODULE * STAT_TEETH as f64 / 2.0;
    let root = pitch - 1.25 * MODULE;
    cyl(ai, "Flange", [0.0, 0.0, B], "z", 100.0, 12.0, false);
    cyl(ai, "Hub", [0.0, 0.0, B + 12.0], "z", 55.8, SIDE - 12.0, false);
    cyl(ai, "Gear body", [0.0, 0.0, 68.0], "z", root * 2.0, B - 68.0, false);
    // A tooth straight down, where the rotor's gear has a gap at the start;
    // 0.15 thinner on each flank than the rotor's for backlash (with the
    // straight flanks the teeth touched by 0.01 mm² at some angles).
    let t = tooth([0.0, 0.0], -90.0, (root - 0.6, 3.0 - BACKLASH), (pitch + MODULE - 0.2, 1.55 - BACKLASH));
    slab(ai, "Tooth", 68.0, B - 68.0, vec![closed(&t)], false);
    let step = 360.0 / STAT_TEETH as f64;
    let gap = polar([0.0, 0.0], -90.0 + step / 2.0, root);
    ai.ok("circular_pattern", json!({ "features": ["Tooth"], "axis": { "face": [gap[0], gap[1], 74.0] }, "count": STAT_TEETH, "name": "Teeth" }));
    cyl(ai, "Bore", [0.0, 0.0, 67.0], "z", 44.0, SIDE + 15.0, true);
    let threads: Vec<Value> = (0..6).map(|k| { let p = polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 42.0); json!([p[0], p[1], B + 12.0]) }).collect();
    ai.ok("hole", json!({ "positions": threads, "diameter": 6.8, "depth": 10.0, "name": "Screw threads M8" }));
    ai.ok("chamfer", json!({ "edges": [[0.0, -50.0, B + 12.0]], "distance": 1.0, "name": "Flange chamfer" }));
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, "MR-300", "Stationary gear, 20 teeth m3, case hardened");
    ai.save("Stationary Gear.mendy");
}

fn eccentric_shaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Main journals", [0.0, 0.0, -45.0], "z", 40.0, 187.0, false);
    cyl(ai, "Rotor journal", [0.0, E, 2.0], "z", 74.0, 62.0, false);
    cyl(ai, "Flange", [0.0, 0.0, -60.0], "z", 100.0, 15.0, false);
    cyl(ai, "Spigot", [0.0, 0.0, -70.0], "z", 30.0, 10.0, false);
    cyl(ai, "Nose", [0.0, 0.0, 142.0], "z", 32.0, 43.0, false);
    ai.ok("box", json!({ "corner": [-5.0, 12.0, 150.0], "size": [10.0, 5.0, 33.0], "cut": true, "name": "Keyway" }));
    let holes: Vec<Value> = (0..6).map(|k| { let p = polar([0.0, 0.0], 60.0 * k as f64, 38.0); json!([p[0], p[1], -60.0]) }).collect();
    ai.ok("hole", json!({ "positions": holes, "diameter": 8.5, "depth": 15.0, "name": "Flywheel bolt threads M10" }));
    // Oil: a gallery along the shaft, out through the rotor journal.
    cyl(ai, "Oil gallery", [0.0, 0.0, 25.0], "z", 10.0, 161.0, true);
    cyl(ai, "Journal oil hole", [0.0, -2.0, 33.0], "y", 6.0, 60.0, true);
    ai.ok("chamfer", json!({ "edges": [[0.0, 16.0, 185.0]], "distance": 1.5, "name": "Nose chamfer" }));
    ai.ok("fillet", json!({ "edges": [[0.0, E + 37.0, 2.0], [0.0, E + 37.0, 64.0]], "radius": 1.0, "name": "Journal edges" }));
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "MR-400", "Eccentric shaft, e = 15, induction hardened journals");
    ai.save("Eccentric Shaft.mendy");
}

fn counterweight(ai: &mut Ai) {
    ai.part();
    let shape = hull(&[([0.0, 0.0], 30.0), ([0.0, -36.0], 42.0)]);
    slab(ai, "Counterweight", 132.0, 9.0, vec![closed(&shape), circle([0.0, 0.0], 40.0)], false);
    mat(ai, "Alloy Steel", "brushed steel");
    props(ai, "MR-410", "Front counterweight");
    ai.save("Front Counterweight.mendy");
}

fn pulley(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Rim", [0.0, 0.0, 147.0], "z", 150.0, 28.0, false);
    cyl(ai, "Bore", [0.0, 0.0, 146.0], "z", 32.0, 40.0, true);
    ai.ok("box", json!({ "corner": [-5.0, 14.0, 146.0], "size": [10.0, 5.0, 40.0], "cut": true, "name": "Keyway" }));
    // Two V-grooves, turned about the shaft (the Right plane: x is −Z).
    let mut groove = vec![];
    for zc in [154.0, 168.0] {
        groove.push(closed(&[[-(zc - 5.5), 76.0], [-(zc - 1.6), 64.0], [-(zc + 1.6), 64.0], [-(zc + 5.5), 76.0]]));
    }
    groove.push(json!({ "type": "line", "from": [-140.0, 0.0], "to": [-180.0, 0.0], "construction": true }));
    ai.ok("create_sketch", json!({ "plane": "right", "entities": groove, "name": "Grooves" }));
    let before = volume(ai);
    ai.ok("revolve", json!({ "sketch": "Grooves", "cut": true, "name": "V-grooves" }));
    assert!(volume(ai) < before - 100.0, "the grooves cut nothing");
    // Lightening windows.
    cyl(ai, "Window", [44.0, 0.0, 146.0], "z", 26.0, 30.0, true);
    ai.ok("circular_pattern", json!({ "features": ["Window"], "axis": "z", "count": 5, "name": "Windows" }));
    mat(ai, "Gray Cast Iron", "cast iron");
    props(ai, "MR-420", "Front pulley, 2 x V-belt");
    ai.save("Front Pulley.mendy");
}

fn flywheel(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Disc", [0.0, 0.0, -80.0], "z", 300.0, 12.0, false);
    // The rim, standing out on both sides of the disc.
    slab(ai, "Rim", -84.0, 20.0, vec![circle([0.0, 0.0], 300.0), circle([0.0, 0.0], 260.0)], false);
    cyl(ai, "Pilot", [0.0, 0.0, -81.0], "z", 30.05, 14.0, true);
    let holes: Vec<Value> = (0..6).map(|k| { let p = polar([0.0, 0.0], 60.0 * k as f64, 38.0); json!([p[0], p[1], -68.0]) }).collect();
    ai.ok("hole", json!({ "positions": holes, "diameter": 11.0, "name": "Bolt holes" }));
    // The imbalance that answers the rotor's: material taken from the rotor's side.
    for (i, a) in [70.0, 90.0, 110.0].iter().enumerate() {
        let p = polar([0.0, 0.0], *a, 100.0);
        cyl(ai, &format!("Balance hole {}", i + 1), [p[0], p[1], -81.0], "z", 36.0, 14.0, true);
    }
    // Starter ring gear teeth.
    let t = tooth([0.0, 0.0], 0.0, (149.0, 2.4), (155.0, 1.2));
    slab(ai, "Ring tooth", -84.0, 12.0, vec![closed(&t)], false);
    ai.ok("circular_pattern", json!({ "features": ["Ring tooth"], "axis": "z", "count": 110, "name": "Starter ring" }));
    mat(ai, "Gray Cast Iron", "cast iron");
    props(ai, "MR-430", "Flywheel with counterweight and starter ring");
    ai.save("Flywheel.mendy");
}

fn spark_plug(ai: &mut Ai) {
    ai.part();
    let tip = PLUGS.iter().map(|y| trochoid_x_at(*y)).fold(0.0, f64::max) + 1.5;
    let z = B / 2.0;
    cyl(ai, "Thread", [tip, 0.0, z], "x", 13.9, 117.0 - tip, false);
    plane(ai, "Hex plane", "right", 117.0);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Hex plane" }, "entities": [{ "type": "polygon", "center": [-z, 0.0], "diameter": 18.4, "sides": 6 }], "name": "Hex sketch" }));
    ai.ok("extrude", json!({ "sketch": "Hex sketch", "depth": 11, "name": "Hex" }));
    ai.ok("cylinder", json!({ "base": [128.0, 0.0, z], "axis": "x", "diameter": 11.0, "height": 24.0, "merge": false, "name": "Insulator" }));
    ai.ok("cylinder", json!({ "base": [152.0, 0.0, z], "axis": "x", "diameter": 6.0, "height": 7.0, "merge": false, "name": "Terminal" }));
    ai.ok("box", json!({ "corner": [tip - 1.5, -0.8, z - 0.8], "size": [1.5, 1.6, 1.6], "name": "Electrode" }));
    mat(ai, "Plain Carbon Steel", "polished steel");
    let s = ai.ok("get_state", json!({}));
    let white = s["bodies"].as_array().into_iter().flatten().find(|b| b["center"][0].as_f64().is_some_and(|x| x > 130.0) && b["center"][0].as_f64().is_some_and(|x| x < 150.0)).and_then(|b| b["index"].as_u64());
    if let Some(i) = white {
        ai.ok("set_appearance", json!({ "appearance": "white high gloss plastic", "body": i }));
    }
    props(ai, "MR-500", "Spark plug M14 x 1.25, 19 mm reach");
    ai.save("Spark Plug.mendy");
}

fn intake_manifold(ai: &mut Ai) {
    ai.part();
    let x0 = -HALF[0];
    let (zf, zr) = (B + SIDE / 2.0, -SIDE / 2.0);
    // Flanges on both side housings, runners out to the plenum.
    for (n, z) in [("Front", zf), ("Rear", zr)] {
        ai.ok("box", json!({ "corner": [x0 - 12.0, INTAKE_Y - 34.0, z - 20.0], "size": [12.0, 68.0, 40.0], "name": format!("{n} flange") }));
        cyl(ai, &format!("{n} runner"), [x0 - 60.0, INTAKE_Y, z], "x", 34.0, 50.0, false);
    }
    cyl(ai, "Plenum", [x0 - 78.0, INTAKE_Y, zr - 20.0], "z", 64.0, zf - zr + 40.0, false);
    ai.ok("box", json!({ "corner": [x0 - 110.0, INTAKE_Y - 30.0, B / 2.0 - 30.0], "size": [12.0, 60.0, 60.0], "name": "Throttle flange" }));
    // Hollow.
    cyl(ai, "Plenum inside", [x0 - 78.0, INTAKE_Y, zr - 16.0], "z", 56.0, zf - zr + 32.0, true);
    for (n, z) in [("Front", zf), ("Rear", zr)] {
        cyl(ai, &format!("{n} passage"), [x0 - 80.0, INTAKE_Y, z], "x", 28.0, 81.0, true);
    }
    cyl(ai, "Throttle bore", [x0 - 111.0, INTAKE_Y, B / 2.0], "x", 50.0, 20.0, true);
    for (n, z) in [("Front", zf), ("Rear", zr)] {
        let holes: Vec<Value> = [INTAKE_Y + 24.0, INTAKE_Y - 24.0].iter().map(|y| json!([x0 - 12.0, *y, z])).collect();
        ai.ok("hole", json!({ "positions": holes, "diameter": 9.0, "name": format!("{n} flange holes") }));
    }
    mat(ai, "A356-T6 Cast Aluminum", "anodized black aluminum");
    props(ai, "MR-600", "Intake manifold, cast aluminium");
    ai.save("Intake Manifold.mendy");
}

fn exhaust_manifold(ai: &mut Ai) {
    ai.part();
    let x0 = -HALF[0];
    ai.ok("box", json!({ "corner": [x0 - 12.0, EXHAUST_Y - 26.0, 0.0], "size": [12.0, 52.0, B], "name": "Flange" }));
    // The pipe: a ring swept along a line out of the flange, a bend of 50
    // down and a line down (in the plane Z = B/2).
    let (bend, xs) = (50.0, x0 - 11.0);
    plane(ai, "Path plane", "front", B / 2.0);
    let (x1, y1) = (x0 - 60.0, EXHAUST_Y);
    let path = json!([
        { "type": "line", "from": [xs, y1], "to": [x1, y1] },
        { "type": "arc", "center": [x1, y1 - bend], "start": [x1, y1], "end": [x1 - bend, y1 - bend] },
        { "type": "line", "from": [x1 - bend, y1 - bend], "to": [x1 - bend, y1 - bend - 120.0] }
    ]);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Path plane" }, "entities": path, "name": "Pipe path" }));
    // The ring on a plane square to X (whose x is −Z) at the flange.
    plane(ai, "Pipe plane", "right", xs);
    ai.ok("create_sketch", json!({ "plane": { "feature": "Pipe plane" }, "entities": [circle([-B / 2.0, y1], 44.0), circle([-B / 2.0, y1], 38.0)], "name": "Pipe ring" }));
    let before = volume(ai);
    ai.ok("add_feature", json!({ "kind": { "Sweep": { "profile": "Pipe ring", "path": "Pipe path", "cut": false } }, "name": "Pipe" }));
    let grown = volume(ai) - before;
    // The ring's area times the path's length, about.
    let want = PI / 4.0 * (44.0f64.powi(2) - 38.0f64.powi(2)) * ((xs - x1).abs() + PI / 2.0 * bend + 120.0);
    eprintln!("exhaust pipe: {grown:.0} mm³ (about {want:.0})");
    assert!((grown - want).abs() < 0.2 * want, "the pipe is wrong: {grown} against {want}");
    ai.ok("box", json!({ "corner": [x0 - 13.0, EXHAUST_Y - 15.0, 22.0], "size": [14.0, 30.0, 36.0], "cut": true, "name": "Port" }));
    let holes: Vec<Value> = [8.0, 72.0].iter().map(|z| json!([x0 - 12.0, EXHAUST_Y, *z])).collect();
    ai.ok("hole", json!({ "positions": holes, "diameter": 9.0, "name": "Stud holes" }));
    mat(ai, "AISI 304 Stainless", "brushed steel");
    props(ai, "MR-610", "Exhaust manifold, stainless");
    ai.save("Exhaust Manifold.mendy");
}

fn oil_pan(ai: &mut Ai) {
    ai.part();
    let (x, z0, z1) = (110.0, -SIDE + 6.0, B + SIDE - 6.0);
    let y0 = -HALF[1];
    ai.ok("box", json!({ "corner": [-x, y0 - 70.0, z0], "size": [2.0 * x, 70.0, z1 - z0], "name": "Pan" }));
    ai.ok("shell", json!({ "thickness": 4, "faces": [[0.0, y0, (z0 + z1) / 2.0]], "name": "Hollow" }));
    ai.ok("box", json!({ "corner": [-x - 10.0, y0 - 6.0, z0 - 10.0], "size": [2.0 * x + 20.0, 6.0, z1 - z0 + 20.0], "name": "Lip" }));
    ai.ok("box", json!({ "corner": [-x + 4.0, y0 - 7.0, z0 + 4.0], "size": [2.0 * x - 8.0, 8.0, z1 - z0 - 8.0], "cut": true, "name": "Lip inside" }));
    cyl(ai, "Drain boss", [40.0, y0 - 76.0, B / 2.0], "y", 24.0, 8.0, false);
    cyl(ai, "Drain", [40.0, y0 - 77.0, B / 2.0], "y", 12.0, 12.0, true);
    mat(ai, "Plain Carbon Steel", "powder coat black");
    props(ai, "MR-700", "Oil pan, pressed steel");
    ai.save("Oil Pan.mendy");
}

// ---------------------------------------------------------------- assembly

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

pub(super) struct Asm<'a>(pub(super) &'a mut Ai);

impl Asm<'_> {
    pub(super) fn put(&mut self, file: &str, at: [f64; 3], turn_deg: f64, fixed: bool) {
        let f = self.0.file(&format!("{file}.mendy"));
        self.0.ok("insert_component", json!({ "path": f, "position": at, "rotation_deg": [0.0, 0.0, turn_deg], "fixed": fixed }));
    }
    /// Turned about the rotor's center at the start, and moved along Z.
    fn put_on_rotor(&mut self, file: &str, turn_deg: f64, dz: f64) {
        let (s, c) = turn_deg.to_radians().sin_cos();
        let rc = [ROTOR_C[0] * c - ROTOR_C[1] * s, ROTOR_C[0] * s + ROTOR_C[1] * c];
        self.put(file, [ROTOR_C[0] - rc[0], ROTOR_C[1] - rc[1], dz], turn_deg, false);
    }
    #[track_caller]
    pub(super) fn round(&mut self, c: &str, r: f64, near: [f64; 3]) -> Value {
        let found = self.0.ok("list_faces", json!({ "component": c, "radius": r, "near": near }));
        found["faces"][0]["index"].as_u64().map(Value::from).unwrap_or_else(|| panic!("{c}: no round face of radius {r} near {near:?}: {found}"))
    }
    pub(super) fn mate(&mut self, kind: &str, a: Value, b: Value) {
        self.0.ok("add_mate", json!({ "kind": kind, "a": a, "b": b }));
    }
    pub(super) fn lock(&mut self, a: &str, b: &str) {
        self.mate("lock", front(a), front(b));
    }
    pub(super) fn names(&mut self) -> Vec<String> {
        let s = self.0.ok("get_state", json!({}));
        s["components"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str().map(String::from)).collect()
    }
}

pub(super) fn front(c: &str) -> Value {
    json!({ "component": c, "plane": "front" })
}

pub(super) fn face(i: Value) -> Value {
    json!({ "face": i })
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let t = std::time::Instant::now();
    let mut a = Asm(ai);
    for f in ["Rotor Housing", "Front Side Housing", "Rear Side Housing", "Stationary Gear", "Oil Pan", "Intake Manifold", "Exhaust Manifold"] {
        a.put(f, [0.0; 3], 0.0, true);
    }
    a.put("Main Bearing", [0.0, 0.0, 74.0], 0.0, true);
    a.put("Main Bearing", [0.0, 0.0, -38.0], 0.0, true);
    for y in PLUGS {
        a.put("Spark Plug", [0.0, y, 0.0], 0.0, true);
    }
    // What turns: the shaft and what is on it, the rotor and its seals.
    for f in ["Eccentric Shaft", "Front Counterweight", "Front Pulley", "Flywheel", "Rotor", "Rotor Bearing"] {
        a.put(f, [0.0; 3], 0.0, false);
    }
    for k in 0..3 {
        let turn = 120.0 * k as f64;
        a.put_on_rotor("Apex Seal", turn, 0.0);
        // Rear face, and the front face (the grooves and holes are as deep).
        for (corner, side) in [(0.0, 0.0), (75.7, 77.85)] {
            a.put_on_rotor("Corner Seal", turn, corner);
            a.put_on_rotor("Side Seal", turn, side);
        }
    }
    eprintln!("inserted in {:.1} s", t.elapsed().as_secs_f64());
    // The shaft in its main bearings, held along Z.
    let (j, b) = (a.round("Eccentric Shaft<1>", 20.0, [0.0, -20.0, 100.0]), a.round("Main Bearing<1>", 20.03, [0.0, -20.0, 100.0]));
    a.mate("concentric", face(j), face(b));
    a.mate("coincident", front("Eccentric Shaft<1>"), json!({ "plane": "front" }));
    for p in ["Front Counterweight<1>", "Front Pulley<1>", "Flywheel<1>"] {
        a.lock(p, "Eccentric Shaft<1>");
    }
    // The rotor on the eccentric journal, turned by the gears: a third of
    // the shaft's turn, the same way (an internal gear).
    let (rb, lobe) = (a.round("Rotor<1>", 40.0, [0.0, E - 40.0, 30.0]), a.round("Eccentric Shaft<1>", 37.0, [0.0, E - 37.0, 30.0]));
    a.mate("concentric", face(rb.clone()), face(lobe));
    a.mate("coincident", front("Rotor<1>"), json!({ "plane": "front" }));
    a.lock("Rotor Bearing<1>", "Rotor<1>");
    let shaft = a.round("Eccentric Shaft<1>", 20.0, [0.0, -20.0, 100.0]);
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(shaft), "b": face(rb), "ratio": [1, 3], "flip": true }));
    for n in a.names().into_iter().filter(|n| ["Apex Seal", "Corner Seal", "Side Seal"].iter().any(|s| n.starts_with(s))) {
        a.lock(&n, "Rotor<1>");
    }
    eprintln!("mated in {:.1} s", t.elapsed().as_secs_f64());
    hardware(ai);
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    report_overlaps(ai, "at the start");
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Rotary Engine.mendyasm");
    eprintln!("assembled in {:.1} s", t.elapsed().as_secs_f64());
}

/// Tension bolts through the housings, the stationary gear's screws, the
/// flywheel's bolts, manifold studs as bolts, dowels.
fn hardware(ai: &mut Ai) {
    for p in bolt_points() {
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [p[0] + 7.0, p[1], B + SIDE], "size": "M10", "length": 150 }));
    }
    for k in 0..6 {
        let p = polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 42.0);
        let q = polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 48.0);
        let _ = p;
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [q[0], q[1], B + SIDE], "size": "M8", "length": 35 }));
    }
    for k in 0..6 {
        let q = polar([0.0, 0.0], 60.0 * k as f64, 45.0);
        ai.ok("insert_hardware", json!({ "kind": "hex screw", "hole": [q[0], q[1], -80.0], "size": "M10", "length": 25 }));
    }
    for p in dowel_points() {
        // On the walls of the rotor housing's holes: the faces at the joints are two.
        ai.ok("insert_hardware", json!({ "kind": "dowel pin", "hole": [p[0] + 5.0, p[1], B - 4.0], "from": [0.0, 0.0, 1.0], "size": "10", "length": 20 }));
        ai.ok("insert_hardware", json!({ "kind": "dowel pin", "hole": [p[0] + 5.0, p[1], 4.0], "from": [0.0, 0.0, -1.0], "size": "10", "length": 20 }));
    }
}

/// Overlaps; the tool lists those of fasteners (threads in tapped holes)
/// apart.
pub(super) fn report_overlaps(ai: &mut Ai, when: &str) {
    let r = ai.ok("check_interference", json!({}));
    let threads = r["fasteners"].as_array().map_or(0, |v| v.len());
    let other: Vec<String> = r["overlaps"].as_array().into_iter().flatten().map(|o| format!("{} / {}: {} mm³", o["a"].as_str().unwrap_or(""), o["b"].as_str().unwrap_or(""), o["volume_mm3"])).collect();
    eprintln!("overlaps {when}: {threads} of fasteners; others: {other:?}");
}

fn motion(ai: &mut Ai) {
    let mut a = Asm(ai);
    let journal = a.round("Eccentric Shaft<1>", 20.0, [0.0, -20.0, 100.0]);
    // 30 RPM: three turns of the shaft, one of the rotor, in 6 s.
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": journal }, "profile": "constant", "value": 30 }));
    let times: Vec<f64> = (0..=12).map(|i| i as f64 * 0.5).collect();
    let m = ai.ok("run_motion", json!({ "duration": 6, "fps": 30, "times": times }));
    assert!(m["stopped"].is_null(), "{m}");
    let mut worst: f64 = 0.0;
    for t in m["at"].as_array().into_iter().flatten() {
        let find = |n: &str| t["components"].as_array().and_then(|c| c.iter().find(|c| c["name"] == n)).cloned().unwrap_or(Value::Null);
        let turn = |n: &str| { let c = find(n); (2.0 * c["rotation"][2].as_f64().unwrap_or(0.0).atan2(c["rotation"][3].as_f64().unwrap_or(1.0))).to_degrees() };
        let rotor = find("Rotor<1>");
        // Where the rotor's center (0, e) went: its pose moves the part's origin.
        let (q, p) = (&rotor["rotation"], v3(&rotor["position"]));
        let (x, y, z, w) = (q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0), q[2].as_f64().unwrap_or(0.0), q[3].as_f64().unwrap_or(1.0));
        let _ = (x, y);
        let ang = 2.0 * z.atan2(w);
        let c = [p[0] - E * ang.sin(), p[1] + E * ang.cos()];
        let shaft = turn("Eccentric Shaft<1>").to_radians();
        let want = [-E * shaft.sin(), E * shaft.cos()];
        worst = worst.max((c[0] - want[0]).hypot(c[1] - want[1]));
        eprintln!("t {:>4}: shaft {:7.1}°, rotor {:7.1}°, rotor center ({:6.2}, {:6.2})", t["time"], turn("Eccentric Shaft<1>"), turn("Rotor<1>"), c[0], c[1]);
    }
    eprintln!("rotor center off its circle by at most {worst:.3} mm");
    // The rotor must clear the housings all the way round.
    for t in [0.7, 0.75, 2.05, 4.4, 5.65] {
        ai.ok("run_motion", json!({ "duration": 6, "fps": 30, "times": [], "show_at": t }));
        report_overlaps(ai, &format!("at {t} s"));
    }
    ai.save("Rotary Engine.mendyasm");
    // For the film: the front side housing and what is on it out of the way.
    let s = ai.ok("get_state", json!({}));
    let hide: Vec<String> = s["components"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).filter(|n| ["Front Side Housing", "Socket Head", "Hex Bolt", "Intake Manifold", "Front Counterweight", "Front Pulley", "Dowel"].iter().any(|h| n.starts_with(h))).map(String::from).collect();
    for n in hide {
        ai.ok("move_component", json!({ "component": n, "hidden": true }));
    }
    ai.ok("run_motion", json!({ "duration": 6, "fps": 30, "times": [] }));
    ai.save("Rotary Engine Motion.mendyasm");
}

// ---------------------------------------------------------------- drawings

pub(super) fn view(ai: &mut Ai, args: Value) -> String {
    ai.ok("drawing_view", args)["view"].as_str().unwrap_or_default().to_string()
}

pub(super) fn note(ai: &mut Ai, text: &str, at: [f64; 2], size: f64) {
    ai.ok("drawing_note", json!({ "text": text, "at": at, "size": size }));
}

const SPECS: &str = "ENGINE DATA\nType: Wankel rotary, 1 rotor, 4-stroke cycle\nGenerating radius R: 105 mm\nEccentricity e: 15 mm (K = R/e = 7)\nRotor housing width B: 80 mm\nChamber displacement: 3 x sqrt(3) x R x e x B = 654 cm3\nCompression ratio (theoretical): 9.4 : 1\nPhasing gears: 30 / 20 teeth, module 3\nRotor speed: 1/3 of shaft speed, same sense\nPorts: side intake (both side housings),\n  peripheral exhaust\nIgnition: leading and trailing plugs, M14 x 1.25\nRotation: clockwise, seen from the front\nOwn design, sized like a common 654 cm3 rotor";

pub(super) const GENERAL: &str = "GENERAL NOTES\n1. Dimensions in mm. Do not scale the drawing.\n2. General tolerances ISO 2768-mK.\n3. Break sharp edges 0.3 x 45 deg unless shown.\n4. Surface finish Ra 3.2 unless shown.\n5. Remove all burrs, clean before assembly.";

/// The drawing in front, as a PDF for the shop, in Drawings PDF/.
pub(super) fn pdf(ai: &mut Ai, name: &str) {
    let dir = std::path::PathBuf::from(ai.file("Drawings PDF"));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(format!("{name}.pdf"));
    ai.ok("export", json!({ "path": to.to_string_lossy(), "overwrite": true }));
}

pub(super) fn drawings(ai: &mut Ai) {
    let tb = |title: &str, number: &str, material: &str| json!({ "title": title, "number": number, "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": material, "revision": "A" });
    let f = ai.file("Rotary Engine.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    // 1: general arrangement with the bill of materials.
    ai.ok("make_drawing", json!({ "paper": "A1", "dimensions": false }));
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "General Arrangement", "scale": [1, 4], "title_block": tb("ROTARY ENGINE 654 - GENERAL ARRANGEMENT", "MR-000", "See bill of materials") }));
    let fr = view(ai, json!({ "kind": "front", "at": [170, 420] }));
    view(ai, json!({ "kind": "right", "at": [330, 420] }));
    view(ai, json!({ "kind": "top", "at": [170, 220] }));
    view(ai, json!({ "kind": "isometric", "at": [480, 390], "style": "shaded_edges" }));
    let _ = fr;
    let d = ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    eprintln!("sheet 1: {}", d["drawing"]);
    // 2: sections.
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Sections", "paper": "A1", "scale": [1, 2], "title_block": tb("ROTARY ENGINE 654 - SECTIONS", "MR-001", "See bill of materials") }));
    let side = view(ai, json!({ "kind": "right", "at": [90, 400] }));
    let a = view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, 74], "cut": "vertical", "at": [290, 400], "label": "A" }));
    let fr = view(ai, json!({ "kind": "front", "at": [520, 400] }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 40], "cut": "vertical", "at": [720, 400], "label": "B" }));
    // A cuts through the phasing gears (z 74): a section is lined up with its
    // parent, so another one of the side view would lie on top of A.
    view(ai, json!({ "kind": "detail", "parent": a, "center": [0, -30, 74], "radius": 30, "scale": [2, 1], "at": [520, 150], "label": "C" }));
    view(ai, json!({ "kind": "detail", "parent": a, "center": [0, 120, 40], "radius": 16, "scale": [4, 1], "at": [700, 170], "label": "D" }));
    note(ai, SPECS, [60.0, 260.0], 3.5);
    // 3: exploded.
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Exploded View", "paper": "A1", "scale": [1, 4], "title_block": tb("ROTARY ENGINE 654 - EXPLODED VIEW", "MR-002", "See bill of materials") }));
    view(ai, json!({ "kind": "exploded", "at": [420, 320], "explode": 1.0, "style": "shaded_edges" }));
    ai.ok("drawing_sheet", json!({ "name": "General Arrangement" }));
    ai.save("Rotary Engine.mendydrw");
    pdf(ai, "Rotary Engine");

    let part = |ai: &mut Ai, file: &str, paper: &str, scale: [f64; 2], number: &str, material: &str, finish: &str, notes: &str, build: &dyn Fn(&mut Ai) -> Vec<String>| {
        let f = ai.file(&format!("{file}.mendy"));
        ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
        ai.ok("make_drawing", json!({ "paper": paper, "dimensions": false }));
        ai.ok("drawing_sheet", json!({ "clear": true, "scale": scale, "title_block": json!({ "title": file.to_uppercase(), "number": number, "company": "Mendy CAD", "drawn": "Mendy AI", "material": material, "finish": finish, "revision": "A" }) }));
        let dims = build(ai);
        if !dims.is_empty() {
            let d = ai.ok("make_drawing", json!({ "dimensions": true, "dimension_views": dims }));
            eprintln!("{file}: {} dimensions", d["dimensions_added"]);
        }
        let size = match paper { "A1" => [841.0, 594.0], "A2" => [594.0, 420.0], "A3" => [420.0, 297.0], _ => [297.0, 210.0] };
        note(ai, &format!("{GENERAL}\n{notes}"), [12.0, size[1] * 0.30], 3.0);
        ai.save(&format!("{file}.mendydrw"));
        pdf(ai, file);
    };
    part(ai, "Rotor Housing", "A1", [1.0, 2.0], "MR-100", "Al-Si alloy casting (A356-T6)", "Trochoid: hard chrome 0.15, honed Ra 0.2", "6. Trochoid profile to 0.02 of the curve x = e cos 3t + R cos t,\n   y = e sin 3t + R sin t (R 105, e 15), long axis vertical.\n7. Side faces flat to 0.02, parallel to 0.02.\n8. Pressure test coolant passages at 2 bar.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [250, 330] }));
        let side = view(ai, json!({ "kind": "right", "at": [430, 330] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, 40], "cut": "vertical", "at": [640, 330], "label": "A" }));
        view(ai, json!({ "kind": "section", "parent": f, "through": [0, PLUGS[0], 40], "cut": "horizontal", "at": [250, 100], "label": "B" }));
        view(ai, json!({ "kind": "isometric", "at": [700, 140], "scale": [1, 4] }));
        vec![f, side]
    });
    part(ai, "Rotor", "A2", [1.0, 2.0], "MR-200", "Nodular cast iron (EN-GJS-600-3)", "Flanks shot-peened, gear teeth induction hardened", "6. Apex seal slots 3.10 +0.02/0, square to the faces to 0.01.\n7. Internal gear 30 teeth, module 3, 20 deg pressure angle.\n8. Balance to 5 g.mm with bearing fitted.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [150, 270] }));
        let side = view(ai, json!({ "kind": "right", "at": [310, 270] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, E, 40], "cut": "vertical", "at": [440, 270], "label": "A" }));
        view(ai, json!({ "kind": "detail", "parent": f, "center": [0, E + 98.0, 80], "radius": 12, "scale": [2, 1], "at": [550, 270], "label": "B" }));
        view(ai, json!({ "kind": "isometric", "at": [480, 125], "scale": [1, 3] }));
        vec![f, side]
    });
    part(ai, "Eccentric Shaft", "A2", [1.0, 2.0], "MR-400", "42CrMo4, quenched and tempered", "Journals induction hardened 55 HRC, ground Ra 0.4", "6. Eccentricity 15.000 +/-0.005.\n7. Main and rotor journals round to 0.005, coaxial to 0.01.\n8. Oil gallery clean, plugged at the front with M12 plug.", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [260, 300] }));
        let f = view(ai, json!({ "kind": "front", "at": [480, 300] }));
        // Along the axis, below the side view, so it stays on the sheet.
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, 0], "cut": "horizontal", "at": [260, 115], "label": "A" }));
        view(ai, json!({ "kind": "isometric", "at": [490, 150], "scale": [1, 4] }));
        vec![side, f]
    });
    part(ai, "Front Side Housing", "A1", [1.0, 2.0], "MR-110", "Cast iron (EN-GJL-250), nitrided face", "Rotor face lapped flat to 0.02", "6. Intake port edges to template MR-110-T1.\n7. Gear recess concentric to the bore to 0.02.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "back", "at": [250, 330] }));
        let side = view(ai, json!({ "kind": "right", "at": [430, 330] }));
        view(ai, json!({ "kind": "section", "parent": f, "through": [0, INTAKE_Y, 100], "cut": "horizontal", "at": [250, 100], "label": "A" }));
        view(ai, json!({ "kind": "isometric", "at": [640, 330], "scale": [1, 4] }));
        vec![f, side]
    });
    part(ai, "Stationary Gear", "A3", [1.0, 1.0], "MR-300", "20MnCr5, case hardened 0.6", "Teeth ground", "6. 20 teeth, module 3, 20 deg, profile shift 0.\n7. Bore concentric to the pitch circle to 0.015.\n8. Teeth 0.15 thinner each flank: backlash 0.3 with the rotor gear.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [110, 170] }));
        let side = view(ai, json!({ "kind": "right", "at": [240, 170] }));
        view(ai, json!({ "kind": "isometric", "at": [340, 220], "scale": [1, 2] }));
        vec![f, side]
    });
    part(ai, "Apex Seal", "A4", [2.0, 1.0], "MR-210", "Chilled cast iron, electron-beam hardened", "Ground all over", "6. Tip radius 1.2 polished Ra 0.1.\n7. Supplied in sets of 3, matched in height to 0.01.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [70, 120] }));
        let side = view(ai, json!({ "kind": "right", "at": [150, 120] }));
        view(ai, json!({ "kind": "isometric", "at": [230, 150], "scale": [1, 1] }));
        vec![f, side]
    });
}

// ---------------------------------------------------------------- the test

#[test]
#[ignore]
fn rotary_engine() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_ROTARY").expect("MENDY_ROTARY=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let f = flank(RP);
    let least = f.iter().copied().fold(f64::INFINITY, f64::min);
    eprintln!("flank: apex {:.2}, least {:.2}, at ±3.5° {:.2}/{:.2}", f[0], least, flank_at(&f, 3.5), flank_at(&f, -3.5));
    eprintln!("bolts {}, coolant {}, dowels {:?}, plug thread tips {:?}", bolt_points().len(), coolant().len(), dowel_points(), PLUGS.map(trochoid_x_at));
    let only = std::env::var("MENDY_ONLY").ok();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Rotor Housing", Box::new(rotor_housing)),
        ("Front Side Housing", Box::new(front_housing)),
        ("Rear Side Housing", Box::new(rear_housing)),
        ("Rotor", Box::new(|ai: &mut Ai| rotor(ai, &flank(RP)))),
        ("Apex Seal", Box::new(apex_seal)),
        ("Corner Seal", Box::new(corner_seal)),
        ("Side Seal", Box::new(|ai: &mut Ai| side_seal_part(ai, &flank(RP)))),
        ("Rotor Bearing", Box::new(rotor_bearing)),
        ("Main Bearing", Box::new(main_bearing)),
        ("Stationary Gear", Box::new(stationary_gear)),
        ("Eccentric Shaft", Box::new(eccentric_shaft)),
        ("Front Counterweight", Box::new(counterweight)),
        ("Front Pulley", Box::new(pulley)),
        ("Flywheel", Box::new(flywheel)),
        ("Spark Plug", Box::new(spark_plug)),
        ("Intake Manifold", Box::new(intake_manifold)),
        ("Exhaust Manifold", Box::new(exhaust_manifold)),
        ("Oil Pan", Box::new(oil_pan)),
    ];
    for (name, make) in &parts {
        if only.as_ref().is_some_and(|o| !o.split(',').any(|x| x.trim() == *name)) {
            continue;
        }
        let t = std::time::Instant::now();
        make(&mut ai);
        snap(&mut ai, name, "isometric");
        let s = ai.ok("mass_properties", json!({}));
        eprintln!("{name}: {:.0} mm³, {:.0} g, bodies {}, errors {:?}, {:.1} s", s["volume_mm3"].as_f64().unwrap_or(0.0), s["mass_g"].as_f64().unwrap_or(0.0), ai.0.out.bodies.len(), ai.0.out.errors, t.elapsed().as_secs_f64());
        assert!(ai.0.out.errors.is_empty(), "{name}: {:?}", ai.0.out.errors);
    }
    if std::env::var("MENDY_NO_ASSEMBLY").is_err() {
        assemble(&mut ai);
        snap(&mut ai, "Rotary Engine", "isometric");
        snap(&mut ai, "Rotary Engine front", "front");
        motion(&mut ai);
        snap(&mut ai, "Rotary Engine Motion", "front");
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(&mut ai);
    }
}
