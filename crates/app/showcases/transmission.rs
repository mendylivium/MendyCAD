//! A five-speed manual transmission (with reverse), made with the AI's own
//! commands: its parts, assembly, a motion study of the gear shifts and
//! production drawings. Our own design, sized like a small car's gearbox.
//!
//! Layout: the shafts run along Z, the engine side at z = 0, the output at
//! the back (+Z); Y is up. Input shaft and mainshaft on the axis, the
//! countershaft 81 mm below it, the reverse idler beside them. Spur gears,
//! module 3, 20° (tooth sums of 54 for the constant 81 mm centre distance):
//!
//! | gear | main / counter | ratio |
//! |------|----------------|-------|
//! | drive | 21 / 33 | — |
//! | 1st | 38 / 16 | 3.73 |
//! | 2nd | 33 / 21 | 2.47 |
//! | 3rd | 27 / 27 | 1.57 |
//! | 4th | direct | 1.00 |
//! | 5th | 19 / 35 | 0.85 |
//! | R | 32 / idler 20 / 16 | 3.14 |
//!
//! Three synchronizers (1-2, 3-4, 5-R): a hub on the mainshaft, a sleeve
//! sliding on it into the dog teeth of a gear, blocker rings between. The
//! forks ride on three rails; the shift lever's finger picks a rail (H
//! pattern: left 1-2, middle 3-4, right 5-R) and pushes it.
//!
//! `MENDY_GEARBOX=<folder> cargo test -p mendy-cad --lib manual_transmission -- --ignored`
//! (MENDY_ONLY=Part,Part makes only those parts, "none" none;
//! MENDY_NO_ASSEMBLY, MENDY_NO_DRAWINGS.)

use std::f64::consts::PI;

use serde_json::{Value, json};

use super::rotary::{Asm, GENERAL, face, front, mat, note, pdf, plane, props, report_overlaps, slab, snap, view};
use super::showcase::{Ai, circle, closed, cyl, hull};
use crate::state::Cad;

const M: f64 = 3.0;
const PRESSURE: f64 = 20.0;
/// Each flank this much thinner than the true tooth: backlash.
const THIN: f64 = 0.08;
/// The countershaft's axis.
const C: [f64; 2] = [0.0, -81.0];
/// Teeth: (on the main axis, on the countershaft).
const DRIVE: (usize, usize) = (21, 33);
const FIRST: (usize, usize) = (38, 16);
const SECOND: (usize, usize) = (33, 21);
const THIRD: (usize, usize) = (27, 27);
const FIFTH: (usize, usize) = (19, 35);
/// Reverse: main, idler, counter.
const REV: (usize, usize, usize) = (32, 20, 16);

/// Along Z: gears (from, to) and dog rings.
const Z_INPUT: [f64; 2] = [26.0, 46.0];
const Z_THIRD: [f64; 2] = [100.0, 120.0];
const Z_SECOND: [f64; 2] = [126.0, 146.0];
const Z_FIRST: [f64; 2] = [200.0, 220.0];
const Z_REV: [f64; 2] = [254.0, 274.0];
const Z_FIFTH: [f64; 2] = [328.0, 348.0];
const DOG: f64 = 8.0;
/// Synchronizer hubs: their middles (22 wide).
const HUBS: [f64; 3] = [173.0, 73.0, 301.0];
const HUB_W: f64 = 22.0;
/// How far a sleeve slides into the dog teeth.
const TRAVEL: f64 = 14.0;
/// Shift rails: x of each (1-2, 3-4, 5-R), all at y = 70.
const RAILS: [f64; 3] = [-28.0, 0.0, 28.0];
const RAIL_Y: f64 = 70.0;
/// The rails' rear ends, where they are measured from.
const RAIL_END: f64 = 330.0;
/// The selector lugs, and the lever's pivot above them.
const LUG_Z: f64 = 120.0;
const PIVOT: [f64; 3] = [0.0, 150.0, 120.0];
/// From the pivot down to the middle of the lever's finger.
const FINGER: f64 = 66.0;
/// Walls along Z.
const FRONT_WALL: [f64; 2] = [0.0, 20.0];
const PLATE: [f64; 2] = [228.0, 246.0];
const REAR_WALL: [f64; 2] = [356.0, 376.0];
/// Input shaft speed in the film, RPM.
const RPM: f64 = 60.0;
/// The idler shaft's rear end, in a boss of the rear case short of 5th.
const IDLER_BOSS: [f64; 2] = [280.0, 296.0];
const IDLER_END: f64 = 292.0;

// ---------------------------------------------------------------- geometry

/// The reverse idler: at its pitch distances from the countershaft (a)
/// and the main axis (b), on the right.
fn idler() -> [f64; 2] {
    let (a, b) = (M * (REV.2 + REV.1) as f64 / 2.0, M * (REV.0 + REV.1) as f64 / 2.0);
    // |I − C| = a, |I| = b, C = (0, cy).
    let cy = C[1];
    let y = (b * b - a * a + cy * cy) / (2.0 * cy);
    [(b * b - y * y).sqrt(), y]
}

fn deg(p: [f64; 2], q: [f64; 2]) -> f64 {
    (q[1] - p[1]).atan2(q[0] - p[0]).to_degrees()
}

/// The outline of a spur gear of `z` teeth about `c`, a tooth's middle at
/// `phase` degrees: involute flanks from the base circle (radial below it),
/// each flank THIN thinner.
fn gear_outline(c: [f64; 2], z: usize, phase: f64) -> Vec<[f64; 2]> {
    let zf = z as f64;
    let rp = M * zf / 2.0;
    let rb = rp * PRESSURE.to_radians().cos();
    let (ra, rf) = (rp + M, rp - 1.25 * M);
    let inv = |r: f64| {
        let a = (rb / r).min(1.0).acos();
        a.tan() - a
    };
    // Half the tooth, as an angle from its middle, at radius r.
    let psi = PI / (2.0 * zf) - THIN / rp + inv(rp);
    let half = |r: f64| psi - inv(r.max(rb));
    let at = |r: f64, a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let r0 = rb.max(rf);
    let steps = 5;
    let flank: Vec<f64> = (0..=steps).map(|i| r0 + (ra - r0) * i as f64 / steps as f64).collect();
    let mut out = vec![];
    for k in 0..z {
        let m = (phase + 360.0 * k as f64 / zf).to_radians();
        out.push(at(rf, m - half(rf)));
        for r in &flank {
            out.push(at(*r, m - half(*r)));
        }
        out.push(at(ra, m));
        for r in flank.iter().rev() {
            out.push(at(*r, m + half(*r)));
        }
        out.push(at(rf, m + half(rf)));
        // The root between this tooth and the next.
        out.push(at(rf, m + PI / zf));
    }
    // Points that fell on each other (root below the base circle).
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3);
    out
}

/// Straight-sided teeth round a ring (splines, dog teeth): `n` teeth from
/// `r_root` out to `r_tip` (or in, for a sleeve), `half` degrees wide at
/// the tip, a degree wider at the root, the first in the middle at `phase`.
fn teeth_ring(n: usize, r_root: f64, r_tip: f64, half: f64, phase: f64) -> Vec<[f64; 2]> {
    let at = |r: f64, a: f64| [r * a.to_radians().cos(), r * a.to_radians().sin()];
    let mut out = vec![];
    let step = 360.0 / n as f64;
    for k in 0..n {
        let m = phase + step * k as f64;
        out.push(at(r_root, m - half - 1.0));
        out.push(at(r_tip, m - half));
        out.push(at(r_tip, m + half));
        out.push(at(r_root, m + half + 1.0));
    }
    out
}

/// Synchronizer splines: hub and dog teeth 24 of them, r 36 to 40.
fn dog_teeth() -> Vec<[f64; 2]> {
    teeth_ring(24, 36.0, 40.0, 3.5, 7.5)
}

/// The sleeve's inside: its teeth in the gaps of the hub's, 0.4 clear.
fn sleeve_inside() -> Vec<[f64; 2]> {
    teeth_ring(24, 40.4, 36.4, 1.8, 0.0)
}

/// Points evenly along a closed outline, half a step from its start.
fn along(poly: &[[f64; 2]], n: usize) -> Vec<[f64; 2]> {
    along_shifted(poly, n, 0.0)
}

/// The same, `shift` mm further along.
fn along_shifted(poly: &[[f64; 2]], n: usize, shift: f64) -> Vec<[f64; 2]> {
    let m = poly.len();
    let len: Vec<f64> = (0..m).map(|i| { let (a, b) = (poly[i], poly[(i + 1) % m]); (b[0] - a[0]).hypot(b[1] - a[1]) }).collect();
    let total: f64 = len.iter().sum();
    let mut out = vec![];
    let (mut walked, mut i) = (0.0, 0);
    for k in 0..n {
        let want = (total * (k as f64 + 0.5) / n as f64 + shift).rem_euclid(total);
        if want < walked {
            (walked, i) = (0.0, 0);
        }
        while walked + len[i] < want {
            walked += len[i];
            i += 1;
        }
        let f = (want - walked) / len[i];
        let (a, b) = (poly[i], poly[(i + 1) % m]);
        out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
    }
    out
}

/// The inside of the case: round the gears, square at the top for the rails.
fn case_circles(grow: f64) -> Vec<([f64; 2], f64)> {
    vec![([0.0, 0.0], 70.0 + grow), (C, 62.0 + grow), (idler(), 40.0 + grow), ([-50.0, 95.0], 5.0 + grow), ([50.0, 95.0], 5.0 + grow)]
}

fn outline(grow: f64) -> Vec<[f64; 2]> {
    hull(&case_circles(grow))
}

/// Where the case's outside is at height y on the left (−X).
fn left_side_at(y: f64) -> f64 {
    let o = outline(8.0);
    let mut best: f64 = 0.0;
    for i in 0..o.len() {
        let (a, b) = (o[i], o[(i + 1) % o.len()]);
        if (a[1] - y) * (b[1] - y) <= 0.0 && (a[1] - b[1]).abs() > 1e-9 {
            let x = a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
            best = best.min(x);
        }
    }
    best
}

fn flange_bolts() -> Vec<[f64; 2]> {
    along(&outline(14.0), 12)
}

fn top_bolts() -> Vec<[f64; 2]> {
    // [x, z] on the case's top.
    [45.0, 95.0, 155.0, 205.0].iter().flat_map(|z| [[-46.0, *z], [46.0, *z]]).collect()
}

fn polar(c: [f64; 2], deg: f64, r: f64) -> [f64; 2] {
    [c[0] + r * deg.to_radians().cos(), c[1] + r * deg.to_radians().sin()]
}

/// Phases (degrees) so that the teeth mesh where the parts stand at the
/// start: a tooth of the gear on the main axis points down at the
/// countershaft, where the counter gear has a gap.
fn main_phase() -> f64 {
    -90.0
}

fn counter_phase(z: usize) -> f64 {
    90.0 + 180.0 / z as f64
}

/// Reverse: the counter gear's tooth toward the idler, the idler's gap
/// there; the main reverse gear's gap at whichever idler tooth faces it.
fn reverse_phases() -> (f64, f64, f64) {
    let i = idler();
    let beta = deg(C, i);
    let idler_phase = beta + 180.0 + 180.0 / REV.1 as f64;
    let gamma = deg(i, [0.0, 0.0]);
    let pitch = 360.0 / REV.1 as f64;
    let mut delta = (idler_phase - gamma).rem_euclid(pitch);
    if delta > pitch / 2.0 {
        delta -= pitch;
    }
    let main = gamma + 180.0 + 180.0 / REV.0 as f64 - delta * REV.1 as f64 / REV.0 as f64;
    (beta, idler_phase, main)
}

// ---------------------------------------------------------------- parts

fn gear_slab(ai: &mut Ai, name: &str, c: [f64; 2], z: usize, phase: f64, span: [f64; 2], bore: Option<f64>) {
    let mut shapes = vec![closed(&gear_outline(c, z, phase))];
    if let Some(d) = bore {
        shapes.push(circle(c, d));
    }
    slab(ai, name, span[0], span[1] - span[0], shapes, false);
}

fn dog_ring(ai: &mut Ai, name: &str, z0: f64) {
    slab(ai, name, z0, DOG, vec![closed(&dog_teeth())], false);
}

/// A gear that turns free on the mainshaft, its dog teeth toward its hub.
fn speed_gear(ai: &mut Ai, name: &str, teeth: usize, phase: f64, span: [f64; 2], dog_in_front: bool, number: &str, ratio: &str) {
    ai.part();
    gear_slab(ai, "Gear", [0.0, 0.0], teeth, phase, span, None);
    let dz = if dog_in_front { span[0] - DOG } else { span[1] };
    dog_ring(ai, "Dog teeth", dz);
    // A cone for the blocker ring, on the dog teeth's side.
    let cz = if dog_in_front { dz - 1.0 } else { dz + DOG };
    cyl(ai, "Cone", [0.0, 0.0, cz], "z", 60.0, 1.0, false);
    // Free on the shaft.
    let (lo, hi) = (span[0].min(cz) - 1.0, span[1].max(cz + 1.0) + 1.0);
    cyl(ai, "Bore", [0.0, 0.0, lo], "z", 40.1, hi - lo, true);
    // Oil holes through the web.
    let r = (M * teeth as f64 / 2.0 - 1.25 * M + 20.0) / 2.0;
    if r > 26.0 {
        let holes: Vec<Value> = (0..4).map(|k| circle(polar([0.0, 0.0], 45.0 + 90.0 * k as f64, r), 6.0)).collect();
        slab(ai, "Oil holes", span[0], span[1] - span[0], holes, true);
    }
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, number, &format!("{name}, {teeth} teeth m3, {ratio}"));
    ai.save(&format!("{name}.mendy"));
}

fn input_shaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Pilot", [0.0, 0.0, -120.0], "z", 15.0, 10.0, false);
    slab(ai, "Clutch splines", -110.0, 98.0, vec![closed(&teeth_ring(10, 11.0, 12.5, 6.0, 0.0))], false);
    cyl(ai, "Seal journal", [0.0, 0.0, -12.0], "z", 30.0, 12.0, false);
    cyl(ai, "Bearing journal", [0.0, 0.0, FRONT_WALL[0]], "z", 35.0, 20.0, false);
    cyl(ai, "Shoulder", [0.0, 0.0, 20.0], "z", 44.0, Z_INPUT[0] - 20.0, false);
    gear_slab(ai, "Drive gear", [0.0, 0.0], DRIVE.0, main_phase(), Z_INPUT, None);
    dog_ring(ai, "Dog teeth", Z_INPUT[1]);
    cyl(ai, "Pilot bore", [0.0, 0.0, 34.0], "z", 20.1, 21.0, true);
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, "MT-101", "Input shaft, drive gear 21 teeth m3, 4th dog teeth");
    ai.save("Input Shaft.mendy");
}

fn mainshaft(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Pilot nose", [0.0, 0.0, 36.0], "z", 20.0, 26.0, false);
    cyl(ai, "Shaft", [0.0, 0.0, 62.0], "z", 40.0, REAR_WALL[1] - 62.0, false);
    // The output: splines for the flange, a thread at the end.
    slab(ai, "Output splines", REAR_WALL[1], 129.0, vec![closed(&teeth_ring(16, 13.5, 15.0, 4.0, 0.0))], false);
    cyl(ai, "Thread", [0.0, 0.0, 505.0], "z", 20.0, 12.0, false);
    // An oil gallery along the shaft, holes out to each gear.
    cyl(ai, "Oil gallery", [0.0, 0.0, 36.0], "z", 6.0, 320.0, true);
    for (k, z) in [110.0, 136.0, 210.0, 264.0, 338.0].iter().enumerate() {
        ai.ok("cylinder", json!({ "base": [0.0, -21.0, z], "axis": "y", "diameter": 4.0, "height": 21.0, "cut": true, "name": format!("Oil hole {}", k + 1) }));
    }
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, "MT-102", "Mainshaft (output shaft), induction hardened journals");
    ai.save("Mainshaft.mendy");
}

fn countershaft(ai: &mut Ai) {
    ai.part();
    let c3 = |z: f64| [C[0], C[1], z];
    cyl(ai, "Front journal", c3(5.0), "z", 25.0, FRONT_WALL[1] - 5.0, false);
    cyl(ai, "Body", c3(FRONT_WALL[1]), "z", 34.0, PLATE[0] - FRONT_WALL[1], false);
    cyl(ai, "Middle journal", c3(PLATE[0]), "z", 25.0, PLATE[1] - PLATE[0], false);
    cyl(ai, "Rear body", c3(PLATE[1]), "z", 34.0, REAR_WALL[0] - PLATE[1], false);
    cyl(ai, "Rear journal", c3(REAR_WALL[0]), "z", 25.0, 17.0, false);
    let (rev_phase, _, _) = reverse_phases();
    for (name, z, span, phase) in [
        ("Drive", DRIVE.1, Z_INPUT, counter_phase(DRIVE.1)),
        ("Third", THIRD.1, Z_THIRD, counter_phase(THIRD.1)),
        ("Second", SECOND.1, Z_SECOND, counter_phase(SECOND.1)),
        ("First", FIRST.1, Z_FIRST, counter_phase(FIRST.1)),
        ("Reverse", REV.2, Z_REV, rev_phase),
        ("Fifth", FIFTH.1, Z_FIFTH, counter_phase(FIFTH.1)),
    ] {
        gear_slab(ai, &format!("{name} gear"), C, z, phase, span, None);
    }
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, "MT-103", "Countershaft cluster, 33/27/21/16/16/35 teeth m3");
    ai.save("Countershaft.mendy");
}

fn idler_gear(ai: &mut Ai) {
    ai.part();
    let (_, phase, _) = reverse_phases();
    gear_slab(ai, "Gear", idler(), REV.1, phase, Z_REV, Some(20.1));
    mat(ai, "20MnCr5 Case-Hardening Steel", "polished steel");
    props(ai, "MT-111", "Reverse idler gear, 20 teeth m3");
    ai.save("Reverse Idler Gear.mendy");
}

fn idler_shaft(ai: &mut Ai) {
    ai.part();
    let i = idler();
    cyl(ai, "Shaft", [i[0], i[1], PLATE[1] - 10.0], "z", 20.0, IDLER_END - (PLATE[1] - 10.0), false);
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "MT-112", "Reverse idler shaft, ground");
    ai.save("Reverse Idler Shaft.mendy");
}

fn hub(ai: &mut Ai) {
    ai.part();
    slab(ai, "Hub", -HUB_W / 2.0, HUB_W, vec![closed(&dog_teeth()), circle([0.0, 0.0], 40.0)], false);
    // Slots for the shifting keys, three of them.
    let keys: Vec<Value> = (0..3).map(|k| { let a = 90.0 + 120.0 * k as f64; closed(&[polar([0.0, 0.0], a - 3.0, 30.0), polar([0.0, 0.0], a - 4.0, 41.0), polar([0.0, 0.0], a + 4.0, 41.0), polar([0.0, 0.0], a + 3.0, 30.0)]) }).collect();
    slab(ai, "Key slots", -HUB_W / 2.0, HUB_W, keys, true);
    mat(ai, "AISI 4140 Steel", "brushed steel");
    props(ai, "MT-201", "Synchronizer hub, 24 splines");
    ai.save("Synchro Hub.mendy");
}

fn sleeve(ai: &mut Ai) {
    ai.part();
    slab(ai, "Sleeve", -HUB_W / 2.0, HUB_W, vec![circle([0.0, 0.0], 104.0), closed(&sleeve_inside())], false);
    // The fork's groove round the middle.
    slab(ai, "Fork groove", -4.0, 8.0, vec![circle([0.0, 0.0], 106.0), circle([0.0, 0.0], 90.0)], true);
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "MT-202", "Synchronizer sleeve, 24 internal splines");
    ai.save("Synchro Sleeve.mendy");
}

fn blocker(ai: &mut Ai) {
    ai.part();
    slab(ai, "Ring", -3.0, 6.0, vec![circle([0.0, 0.0], 71.0), circle([0.0, 0.0], 60.4)], false);
    // Three lugs for the shifting keys, and oil grooves.
    let lugs: Vec<Value> = (0..3).map(|k| { let a = 90.0 + 120.0 * k as f64; closed(&[polar([0.0, 0.0], a - 2.5, 35.0), polar([0.0, 0.0], a - 2.5, 30.0), polar([0.0, 0.0], a + 2.5, 30.0), polar([0.0, 0.0], a + 2.5, 35.0)]) }).collect();
    slab(ai, "Lug notches", -3.0, 6.0, lugs, true);
    mat(ai, "Leaded Bronze", "polished brass");
    props(ai, "MT-203", "Blocker ring (synchronizer ring), brass");
    ai.save("Blocker Ring.mendy");
}

/// A rail: its rear end at RAIL_END, a selector lug with a notch for the
/// lever's finger, detent notches.
fn rail(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Rail", [0.0, RAIL_Y, 18.0], "z", 16.0, RAIL_END - 18.0, false);
    ai.ok("box", json!({ "corner": [-11.0, RAIL_Y - 8.0, LUG_Z - 10.0], "size": [22.0, 30.0, 20.0], "name": "Selector lug" }));
    ai.ok("box", json!({ "corner": [-12.0, RAIL_Y + 4.0, LUG_Z - 5.0], "size": [24.0, 20.0, 10.0], "cut": true, "name": "Finger notch" }));
    // The bore of the lug round the rail is the rail itself.
    for (k, z) in [26.0, 40.0, 54.0].iter().enumerate() {
        ai.ok("box", json!({ "corner": [-10.0, RAIL_Y + 6.0, z - 1.5], "size": [20.0, 3.0, 3.0], "cut": true, "name": format!("Detent {}", k + 1) }));
    }
    mat(ai, "AISI 4140 Steel", "polished steel");
    props(ai, "MT-301", "Shift rail, Ø16, with selector lug");
    ai.save("Shift Rail.mendy");
}

/// A fork round its sleeve's groove, on the rail at x; drawn about its
/// middle (z = 0), as the sleeve is.
fn fork(ai: &mut Ai, name: &str, x: f64, number: &str) {
    ai.part();
    let pad: Vec<[f64; 2]> = (0..=26).map(|i| polar([0.0, 0.0], 25.0 + 5.0 * i as f64, 51.0)).chain((0..=26).rev().map(|i| polar([0.0, 0.0], 25.0 + 5.0 * i as f64, 46.0))).collect();
    slab(ai, "Pad", -3.5, 7.0, vec![closed(&pad)], false);
    // The leg up to the rail: from inside the pad (r ≥ 46) up to the boss.
    // Its lower corners no nearer the axis than the groove's bottom (45).
    let foot = (46.5f64.powi(2) - (x.abs() - 5.0).max(0.0).powi(2)).sqrt();
    ai.ok("box", json!({ "corner": [x - 5.0, foot, -3.5], "size": [10.0, RAIL_Y - foot, 7.0], "name": "Leg" }));
    cyl(ai, "Boss", [x, RAIL_Y, -12.0], "z", 28.0, 24.0, false);
    cyl(ai, "Rail bore", [x, RAIL_Y, -13.0], "z", 16.0, 26.0, true);
    // A roll pin through the boss into the rail.
    ai.ok("cylinder", json!({ "base": [x, RAIL_Y + 2.0, 6.0], "axis": "y", "diameter": 5.0, "height": 15.0, "cut": true, "name": "Pin hole" }));
    mat(ai, "Ductile Iron", "cast iron");
    props(ai, number, &format!("{name}, bronze-padded"));
    ai.save(&format!("{name}.mendy"));
}

fn main_case(ai: &mut Ai) {
    ai.part();
    let (inner, outer) = (outline(0.0), outline(8.0));
    slab(ai, "Case", FRONT_WALL[0], PLATE[0], vec![closed(&outer)], false);
    slab(ai, "Bell flange", FRONT_WALL[0], 12.0, vec![closed(&outline(22.0))], false);
    slab(ai, "Rear flange", PLATE[0] - 12.0, 12.0, vec![closed(&outline(20.0))], false);
    slab(ai, "Inside", FRONT_WALL[1], PLATE[0] - FRONT_WALL[1] + 1.0, vec![closed(&inner)], true);
    // Rail bosses on the front wall, blind bores for the rails.
    for x in RAILS {
        cyl(ai, &format!("Rail boss {x}"), [x, RAIL_Y, FRONT_WALL[1]], "z", 28.0, 20.0, false);
    }
    let rails: Vec<Value> = RAILS.iter().map(|x| circle([*x, RAIL_Y], 16.4)).collect();
    slab(ai, "Rail bores", 2.0, 39.0, rails, true);
    // Bearings: input (6207) through, countershaft (6205) blind from inside.
    cyl(ai, "Input bearing bore", [0.0, 0.0, -1.0], "z", 72.0, 22.0, true);
    cyl(ai, "Counter bearing bore", [C[0], C[1], 3.0], "z", 52.0, 18.0, true);
    // The opening for the top cover.
    ai.ok("box", json!({ "corner": [-36.0, 90.0, 40.0], "size": [72.0, 25.0, 170.0], "cut": true, "name": "Top opening" }));
    // Tapped holes: top cover (M8), bearing retainer (M8); bell housing holes.
    let top: Vec<Value> = top_bolts().iter().map(|p| json!([p[0], 108.0, p[1]])).collect();
    for (k, p) in top.iter().enumerate() {
        ai.ok("cylinder", json!({ "base": [p[0], 99.0, p[2]], "axis": "y", "diameter": 6.8, "height": 10.0, "cut": true, "name": format!("Cover thread {}", k + 1) }));
    }
    let retainer: Vec<Value> = (0..4).map(|k| circle(polar([0.0, 0.0], 45.0 + 90.0 * k as f64, 46.0), 6.8)).collect();
    slab(ai, "Retainer threads", 0.0, 16.0, retainer, true);
    let bell: Vec<Value> = along(&outline(16.0), 8).iter().map(|p| circle(*p, 11.0)).collect();
    slab(ai, "Bell holes", 0.0, 12.0, bell, true);
    let flange: Vec<Value> = flange_bolts().iter().map(|p| circle(*p, 9.0)).collect();
    slab(ai, "Flange holes", PLATE[0] - 12.0, 12.0, flange, true);
    // Drain plug under the countershaft, filler on the left side.
    let bottom = C[1] - 62.0 - 8.0;
    ai.ok("cylinder", json!({ "base": [0.0, bottom - 8.0, 120.0], "axis": "y", "diameter": 28.0, "height": 10.0, "name": "Drain boss" }));
    ai.ok("cylinder", json!({ "base": [0.0, bottom - 9.0, 120.0], "axis": "y", "diameter": 14.0, "height": 20.0, "cut": true, "name": "Drain thread" }));
    let left = left_side_at(-40.0);
    ai.ok("cylinder", json!({ "base": [left - 10.0, -40.0, 120.0], "axis": "x", "diameter": 28.0, "height": 14.0, "name": "Filler boss" }));
    ai.ok("cylinder", json!({ "base": [left - 11.0, -40.0, 120.0], "axis": "x", "diameter": 14.0, "height": 25.0, "cut": true, "name": "Filler thread" }));
    mat(ai, "A356-T6 Cast Aluminum", "brushed aluminum");
    props(ai, "MT-001", "Main case (clutch housing side), cast aluminium");
    ai.save("Main Case.mendy");
    eprintln!("left side at y −40: {left:.1}, drain boss at y {:.1}", bottom - 8.0);
}

fn intermediate_plate(ai: &mut Ai) {
    ai.part();
    slab(ai, "Plate", PLATE[0], PLATE[1] - PLATE[0], vec![closed(&outline(20.0))], false);
    cyl(ai, "Main bearing bore", [0.0, 0.0, PLATE[0] - 1.0], "z", 80.0, 20.0, true);
    cyl(ai, "Counter bearing bore", [C[0], C[1], PLATE[0] - 1.0], "z", 52.0, 20.0, true);
    let i = idler();
    cyl(ai, "Idler shaft bore", [i[0], i[1], PLATE[1] - 10.0], "z", 20.0, 11.0, true);
    let rails: Vec<Value> = RAILS.iter().map(|x| circle([*x, RAIL_Y], 16.4)).collect();
    slab(ai, "Rail bores", PLATE[0], PLATE[1] - PLATE[0], rails, true);
    let flange: Vec<Value> = flange_bolts().iter().map(|p| circle(*p, 9.0)).collect();
    slab(ai, "Bolt holes", PLATE[0], PLATE[1] - PLATE[0], flange, true);
    // Oil passages between the halves.
    let holes: Vec<Value> = [[-40.0, -40.0], [45.0, 35.0], [-30.0, -110.0]].iter().map(|p| circle(*p, 14.0)).collect();
    slab(ai, "Oil passages", PLATE[0], PLATE[1] - PLATE[0], holes, true);
    mat(ai, "Gray Cast Iron", "cast iron");
    props(ai, "MT-002", "Intermediate plate, bearing carrier");
    ai.save("Intermediate Plate.mendy");
}

fn rear_case(ai: &mut Ai) {
    ai.part();
    let (inner, outer) = (outline(0.0), outline(8.0));
    slab(ai, "Case", PLATE[1], REAR_WALL[1] - PLATE[1], vec![closed(&outer)], false);
    slab(ai, "Front flange", PLATE[1], 12.0, vec![closed(&outline(20.0))], false);
    slab(ai, "Inside", PLATE[1] - 1.0, REAR_WALL[0] - PLATE[1] + 1.0, vec![closed(&inner)], true);
    cyl(ai, "Main bearing bore", [0.0, 0.0, REAR_WALL[0] - 1.0], "z", 80.0, 22.0, true);
    cyl(ai, "Counter bearing bore", [C[0], C[1], REAR_WALL[0] - 1.0], "z", 52.0, 18.0, true);
    let i = idler();
    // The idler shaft's rear support: a boss on a rib from the side wall.
    cyl(ai, "Idler boss", [i[0], i[1], IDLER_BOSS[0]], "z", 32.0, IDLER_BOSS[1] - IDLER_BOSS[0], false);
    let len = (i[0] * i[0] + i[1] * i[1]).sqrt();
    let (d, n) = ([i[0] / len, i[1] / len], [-i[1] / len, i[0] / len]);
    let at = |along: f64, side: f64| [i[0] + d[0] * along + n[0] * side, i[1] + d[1] * along + n[1] * side];
    let rib = vec![at(10.0, -6.0), at(41.0, -6.0), at(41.0, 6.0), at(10.0, 6.0)];
    slab(ai, "Idler rib", IDLER_BOSS[0], IDLER_BOSS[1] - IDLER_BOSS[0], vec![closed(&rib)], false);
    cyl(ai, "Idler shaft bore", [i[0], i[1], IDLER_BOSS[0] - 1.0], "z", 20.0, IDLER_END - IDLER_BOSS[0] + 1.0, true);
    let flange: Vec<Value> = flange_bolts().iter().map(|p| circle(*p, 6.8)).collect();
    slab(ai, "Flange threads", PLATE[1], 12.0, flange, true);
    let ext: Vec<Value> = (0..6).map(|k| circle(polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 62.0), 8.5)).collect();
    slab(ai, "Extension threads", REAR_WALL[1] - 18.0, 18.0, ext, true);
    mat(ai, "A356-T6 Cast Aluminum", "brushed aluminum");
    props(ai, "MT-003", "Rear case, cast aluminium");
    ai.save("Rear Case.mendy");
}

fn extension(ai: &mut Ai) {
    ai.part();
    let z0 = REAR_WALL[1];
    cyl(ai, "Flange", [0.0, 0.0, z0], "z", 144.0, 12.0, false);
    cyl(ai, "Tube", [0.0, 0.0, z0 + 12.0], "z", 76.0, 82.0, false);
    cyl(ai, "Inside", [0.0, 0.0, z0 - 1.0], "z", 52.0, 86.0, true);
    cyl(ai, "Seal bore", [0.0, 0.0, z0 + 84.0], "z", 31.0, 11.0, true);
    let holes: Vec<Value> = (0..6).map(|k| circle(polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 62.0), 11.0)).collect();
    slab(ai, "Bolt holes", z0, 12.0, holes, true);
    // The mount pad underneath, with two holes.
    ai.ok("box", json!({ "corner": [-35.0, -52.0, z0 + 40.0], "size": [70.0, 20.0, 35.0], "name": "Mount pad" }));
    ai.ok("cylinder", json!({ "base": [-22.0, -53.0, z0 + 57.5], "axis": "y", "diameter": 10.0, "height": 16.0, "cut": true, "name": "Mount hole 1" }));
    ai.ok("cylinder", json!({ "base": [22.0, -53.0, z0 + 57.5], "axis": "y", "diameter": 10.0, "height": 16.0, "cut": true, "name": "Mount hole 2" }));
    mat(ai, "A356-T6 Cast Aluminum", "brushed aluminum");
    props(ai, "MT-004", "Extension housing with rear seal and mount pad");
    ai.save("Extension Housing.mendy");
}

fn top_cover(ai: &mut Ai) {
    ai.part();
    ai.ok("box", json!({ "corner": [-56.0, 108.0, 32.0], "size": [112.0, 10.0, 182.0], "name": "Cover" }));
    ai.ok("cylinder", json!({ "base": [0.0, 118.0, LUG_Z], "axis": "y", "diameter": 68.0, "height": 47.0, "name": "Tower" }));
    ai.ok("cylinder", json!({ "base": [0.0, 107.0, LUG_Z], "axis": "y", "diameter": 64.0, "height": 11.0, "cut": true, "name": "Lever hole" }));
    // Room below the ball for the lever to swing; the socket round it.
    ai.ok("cylinder", json!({ "base": [0.0, 117.0, LUG_Z], "axis": "y", "diameter": 52.0, "height": 23.0, "cut": true, "name": "Swing room" }));
    ai.ok("cylinder", json!({ "base": [0.0, 139.0, LUG_Z], "axis": "y", "diameter": 30.4, "height": 27.0, "cut": true, "name": "Ball socket" }));
    for (k, p) in top_bolts().iter().enumerate() {
        ai.ok("cylinder", json!({ "base": [p[0], 107.0, p[1]], "axis": "y", "diameter": 9.0, "height": 12.0, "cut": true, "name": format!("Bolt hole {}", k + 1) }));
    }
    mat(ai, "A356-T6 Cast Aluminum", "anodized black aluminum");
    props(ai, "MT-005", "Top cover with shift tower");
    ai.save("Top Cover.mendy");
}

fn retainer(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Flange", [0.0, 0.0, -10.0], "z", 110.0, 10.0, false);
    cyl(ai, "Guide tube", [0.0, 0.0, -80.0], "z", 48.0, 70.0, false);
    cyl(ai, "Bore", [0.0, 0.0, -81.0], "z", 40.0, 82.0, true);
    cyl(ai, "Seal recess", [0.0, 0.0, -10.5], "z", 44.0, 6.0, true);
    let holes: Vec<Value> = (0..4).map(|k| circle(polar([0.0, 0.0], 45.0 + 90.0 * k as f64, 46.0), 9.0)).collect();
    slab(ai, "Bolt holes", -10.0, 10.0, holes, true);
    mat(ai, "Gray Cast Iron", "cast iron");
    props(ai, "MT-006", "Front bearing retainer, clutch release guide");
    ai.save("Front Bearing Retainer.mendy");
}

fn output_flange(ai: &mut Ai) {
    ai.part();
    cyl(ai, "Hub", [0.0, 0.0, 472.0], "z", 50.0, 33.0, false);
    cyl(ai, "Flange", [0.0, 0.0, 495.0], "z", 100.0, 10.0, false);
    slab(ai, "Splined bore", 471.0, 35.0, vec![closed(&teeth_ring(16, 15.2, 13.7, 4.6, 11.25))], true);
    let holes: Vec<Value> = (0..4).map(|k| circle(polar([0.0, 0.0], 45.0 + 90.0 * k as f64, 38.0), 11.0)).collect();
    slab(ai, "Bolt holes", 495.0, 10.0, holes, true);
    mat(ai, "AISI 4140 Steel", "brushed steel");
    props(ai, "MT-121", "Output (companion) flange, 4 x M10");
    ai.save("Output Flange.mendy");
}

/// The shift lever, drawn about its pivot (the part's origin).
fn lever(ai: &mut Ai) {
    ai.part();
    let s = (15.0f64 * 15.0 - 36.0).sqrt();
    // The finger: a ball r 4.5 at FINGER below the pivot, on a neck r 3.
    let (ball, neck) = (4.5f64, 3.0f64);
    let top = -FINGER + (ball * ball - neck * neck).sqrt();
    let entities = vec![
        json!({ "type": "arc", "center": [0.0, -FINGER], "start": [0.0, -FINGER - ball], "end": [neck, top] }),
        json!({ "type": "line", "from": [neck, top], "to": [neck, -52.0] }),
        json!({ "type": "line", "from": [neck, -52.0], "to": [6.0, -52.0] }),
        json!({ "type": "line", "from": [6.0, -52.0], "to": [6.0, -s] }),
        json!({ "type": "arc", "center": [0.0, 0.0], "start": [6.0, -s], "end": [6.0, s] }),
        json!({ "type": "line", "from": [6.0, s], "to": [6.0, 240.0] }),
        json!({ "type": "line", "from": [6.0, 240.0], "to": [0.0, 240.0] }),
        json!({ "type": "line", "from": [0.0, 240.0], "to": [0.0, -FINGER - ball] }),
        json!({ "type": "line", "from": [0.0, -80.0], "to": [0.0, 260.0], "construction": true }),
    ];
    ai.ok("create_sketch", json!({ "plane": "front", "entities": entities, "name": "Lever profile" }));
    ai.ok("revolve", json!({ "sketch": "Lever profile", "name": "Lever" }));
    mat(ai, "Plain Carbon Steel", "polished steel");
    props(ai, "MT-401", "Shift lever with ball pivot and selector finger");
    ai.save("Shift Lever.mendy");
}

fn knob(ai: &mut Ai) {
    ai.part();
    // A ball, flat on top, bored for the lever.
    let r: f64 = 22.0;
    let top = 268.0;
    let flat = (r * r - (top - 250.0f64).powi(2)).sqrt();
    let low = 250.0 - (r * r - 64.0).sqrt();
    let entities = vec![
        json!({ "type": "line", "from": [0.0, low], "to": [8.0, low] }),
        json!({ "type": "arc", "center": [0.0, 250.0], "start": [8.0, low], "end": [flat, top] }),
        json!({ "type": "line", "from": [flat, top], "to": [0.0, top] }),
        json!({ "type": "line", "from": [0.0, top], "to": [0.0, low] }),
        json!({ "type": "line", "from": [0.0, 215.0], "to": [0.0, 285.0], "construction": true }),
    ];
    ai.ok("create_sketch", json!({ "plane": "front", "entities": entities, "name": "Knob profile" }));
    ai.ok("revolve", json!({ "sketch": "Knob profile", "name": "Knob" }));
    ai.ok("cylinder", json!({ "base": [0.0, low - 1.0, 0.0], "axis": "y", "diameter": 12.0, "height": 240.0 - low + 1.0, "cut": true, "name": "Lever bore" }));
    // The shift pattern on top.
    plane(ai, "Knob top", "top", top);
    let text = |s: &str, y: f64| json!({ "type": "text", "text": s, "at": [0.0, y], "height": 3.2, "align": "center" });
    ai.ok("create_sketch", json!({ "plane": { "feature": "Knob top" }, "entities": [text("1 3 5", 1.5), text("2 4 R", -4.7)], "name": "Pattern" }));
    ai.ok("extrude", json!({ "sketch": "Pattern", "depth": 0.6, "cut": true, "name": "Pattern engraved" }));
    mat(ai, "ABS", "black high gloss plastic");
    props(ai, "MT-402", "Shift knob, shift pattern engraved");
    ai.save("Shift Knob.mendy");
}

/// A magnetic drain plug: hex head below the part's origin, thread up +Y.
fn plug(ai: &mut Ai) {
    ai.part();
    ai.ok("create_sketch", json!({ "plane": "top", "entities": [{ "type": "polygon", "center": [0.0, 0.0], "diameter": 24.0 / (PI / 6.0).cos(), "sides": 6 }], "name": "Hex" }));
    ai.ok("extrude", json!({ "sketch": "Hex", "depth": 10.0, "reverse": true, "name": "Head" }));
    ai.ok("cylinder", json!({ "base": [0.0, -2.0, 0.0], "axis": "y", "diameter": 28.0, "height": 2.0, "name": "Collar" }));
    ai.ok("cylinder", json!({ "base": [0.0, 0.0, 0.0], "axis": "y", "diameter": 14.0, "height": 12.0, "name": "Thread" }));
    ai.ok("cylinder", json!({ "base": [0.0, 12.0, 0.0], "axis": "y", "diameter": 10.0, "height": 3.0, "name": "Magnet" }));
    mat(ai, "Plain Carbon Steel", "galvanized steel");
    props(ai, "MT-501", "Drain / filler plug M16 x 1.5, magnetic");
    ai.save("Drain Plug.mendy");
}

// ---------------------------------------------------------------- assembly

fn flat_face(a: &mut Asm, c: &str, near: [f64; 3]) -> Value {
    let found = a.0.ok("list_faces", json!({ "component": c, "kind": "plane", "near": near }));
    found["faces"][0]["index"].as_u64().map(Value::from).unwrap_or_else(|| panic!("{c}: no flat face near {near:?}: {found}"))
}

fn on_main(a: &mut Asm, c: &str, r: f64, z: f64) -> Value {
    a.round(c, r, [0.0, -r, z])
}

/// Shift states: which rail (0 1-2, 1 3-4, 2 5-R) and which way (+1 back
/// along +Z, −1 forward), and the ratio: output turns per input turn.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gear {
    N,
    G(u8),
    R,
}

impl Gear {
    fn rail(self) -> Option<(usize, f64)> {
        match self {
            Gear::G(1) => Some((0, 1.0)),
            Gear::G(2) => Some((0, -1.0)),
            Gear::G(3) => Some((1, 1.0)),
            Gear::G(4) => Some((1, -1.0)),
            Gear::G(5) => Some((2, 1.0)),
            Gear::R => Some((2, -1.0)),
            _ => None,
        }
    }
    fn ratio(self) -> f64 {
        let k = DRIVE.0 as f64 / DRIVE.1 as f64;
        match self {
            Gear::G(1) => k * FIRST.1 as f64 / FIRST.0 as f64,
            Gear::G(2) => k * SECOND.1 as f64 / SECOND.0 as f64,
            Gear::G(3) => k * THIRD.1 as f64 / THIRD.0 as f64,
            Gear::G(4) => 1.0,
            Gear::G(5) => k * FIFTH.1 as f64 / FIFTH.0 as f64,
            Gear::R => -k * REV.2 as f64 / REV.0 as f64,
            _ => 0.0,
        }
    }
    fn label(self) -> String {
        match self {
            Gear::N => "N".into(),
            Gear::G(n) => n.to_string(),
            Gear::R => "R".into(),
        }
    }
    /// The gear the sleeve locks to.
    fn part(self) -> &'static str {
        match self {
            Gear::G(1) => "1st Gear<1>",
            Gear::G(2) => "2nd Gear<1>",
            Gear::G(3) => "3rd Gear<1>",
            Gear::G(4) => "Input Shaft<1>",
            Gear::G(5) => "5th Gear<1>",
            Gear::R => "Reverse Gear<1>",
            _ => "",
        }
    }
}

/// The film: (gear, when the shift to it starts). Each shift: 0.4 s out
/// to neutral, 0.4 s across the gate, 0.4 s in.
const PLAN: [(Gear, f64); 8] = [(Gear::G(1), 1.0), (Gear::G(2), 4.2), (Gear::G(3), 7.4), (Gear::G(4), 10.6), (Gear::G(5), 13.8), (Gear::N, 17.0), (Gear::R, 18.4), (Gear::N, 21.6)];
const DURATION: f64 = 23.0;

fn input_deg(t: f64) -> f64 {
    RPM * 6.0 * t
}

/// The lever's turn (about x, about z) for a gear.
fn lever_turn(g: Gear) -> [f64; 2] {
    match g.rail() {
        None => [0.0, 0.0],
        Some((r, way)) => {
            let beta = (RAILS[r] / FINGER).asin().to_degrees();
            // The finger goes along +Z when the lever's top goes forward (−Z).
            let alpha = -(way * TRAVEL / FINGER).asin().to_degrees();
            [alpha, beta]
        }
    }
}

fn select_turn(rail: usize) -> f64 {
    (RAILS[rail] / FINGER).asin().to_degrees()
}

fn assemble(ai: &mut Ai) {
    ai.ok("new_document", json!({ "kind": "assembly", "discard_changes": true }));
    let t = std::time::Instant::now();
    let mut a = Asm(ai);
    for f in ["Main Case", "Intermediate Plate", "Rear Case", "Extension Housing", "Top Cover", "Front Bearing Retainer", "Reverse Idler Shaft"] {
        a.put(f, [0.0; 3], 0.0, true);
    }
    for f in ["Input Shaft", "Mainshaft", "Countershaft", "3rd Gear", "2nd Gear", "1st Gear", "Reverse Gear", "5th Gear", "Reverse Idler Gear", "Output Flange"] {
        a.put(f, [0.0; 3], 0.0, false);
    }
    for z in HUBS {
        a.put("Synchro Hub", [0.0, 0.0, z], 0.0, false);
        a.put("Synchro Sleeve", [0.0, 0.0, z], 0.0, false);
        for dz in [-(HUB_W / 2.0 + 4.0), HUB_W / 2.0 + 4.0] {
            a.put("Blocker Ring", [0.0, 0.0, z + dz], 0.0, false);
        }
    }
    for x in RAILS {
        a.put("Shift Rail", [x, 0.0, 0.0], 0.0, false);
    }
    for (f, z) in [("Shift Fork 1-2", HUBS[0]), ("Shift Fork 3-4", HUBS[1]), ("Shift Fork 5-R", HUBS[2])] {
        a.put(f, [0.0, 0.0, z], 0.0, false);
    }
    a.put("Shift Lever", PIVOT, 0.0, false);
    a.put("Shift Knob", PIVOT, 0.0, false);
    let bottom = C[1] - 62.0 - 8.0 - 8.0;
    a.put("Drain Plug", [0.0, bottom, 120.0], 0.0, true);
    let left = left_side_at(-40.0) - 10.0;
    a.0.ok("insert_component", json!({ "path": a.0.file("Drain Plug.mendy"), "position": [left, -40.0, 120.0], "rotation_deg": [0.0, 0.0, -90.0], "fixed": true }));
    eprintln!("inserted in {:.1} s", t.elapsed().as_secs_f64());

    // Shafts in their bores, held along Z by their own front planes.
    let bore = a.round("Main Case<1>", 36.0, [0.0, -36.0, 10.0]);
    let j = a.round("Input Shaft<1>", 17.5, [0.0, -17.5, 10.0]);
    a.mate("concentric", face(j), face(bore));
    a.mate("coincident", front("Input Shaft<1>"), json!({ "plane": "front" }));
    let bore = a.round("Rear Case<1>", 40.0, [0.0, -40.0, 366.0]);
    let j = on_main(&mut a, "Mainshaft<1>", 20.0, 300.0);
    a.mate("concentric", face(j), face(bore));
    a.mate("coincident", front("Mainshaft<1>"), json!({ "plane": "front" }));
    let bore = a.round("Main Case<1>", 26.0, [C[0], C[1] - 26.0, 12.0]);
    let j = a.round("Countershaft<1>", 12.5, [C[0], C[1] - 12.5, 12.0]);
    a.mate("concentric", face(j), face(bore));
    a.mate("coincident", front("Countershaft<1>"), json!({ "plane": "front" }));
    // Gears free on the mainshaft.
    for (g, z) in [("3rd Gear<1>", Z_THIRD[0] + 10.0), ("2nd Gear<1>", Z_SECOND[0] + 10.0), ("1st Gear<1>", Z_FIRST[0] + 10.0), ("Reverse Gear<1>", Z_REV[0] + 10.0), ("5th Gear<1>", Z_FIFTH[0] + 10.0)] {
        let b = on_main(&mut a, g, 20.05, z);
        let s = on_main(&mut a, "Mainshaft<1>", 20.0, z);
        a.mate("concentric", face(b), face(s));
        a.mate("coincident", front(g), json!({ "plane": "front" }));
    }
    let i = idler();
    let b = a.round("Reverse Idler Gear<1>", 10.05, [i[0], i[1] - 10.05, Z_REV[0] + 10.0]);
    let s = a.round("Reverse Idler Shaft<1>", 10.0, [i[0], i[1] - 10.0, Z_REV[0] + 10.0]);
    a.mate("concentric", face(b), face(s));
    a.mate("coincident", front("Reverse Idler Gear<1>"), json!({ "plane": "front" }));
    // Hubs, blocker rings and the flange turn with the mainshaft.
    for n in a.names().into_iter().filter(|n| n.starts_with("Synchro Hub") || n.starts_with("Blocker Ring") || n.starts_with("Output Flange")) {
        a.lock(&n, "Mainshaft<1>");
    }
    // Sleeves slide on their hubs, turned with them, carried by the forks.
    for (k, z) in HUBS.iter().enumerate() {
        let sleeve = format!("Synchro Sleeve<{}>", k + 1);
        let fork = ["Shift Fork 1-2<1>", "Shift Fork 3-4<1>", "Shift Fork 5-R<1>"][k];
        let o = a.round(&sleeve, 52.0, [0.0, -52.0, z + 9.0]);
        let s = on_main(&mut a, "Mainshaft<1>", 20.0, *z);
        a.0.ok("add_mate", json!({ "kind": "concentric", "a": face(o), "b": face(s), "lock_rotation": true }));
        a.mate("coincident", front(&sleeve), front(fork));
    }
    // Rails in their bores, along Z by a distance (keyed in the film); the
    // forks pinned to them.
    let mut rail_mates = vec![];
    for (k, x) in RAILS.iter().enumerate() {
        let rail = format!("Shift Rail<{}>", k + 1);
        let r = a.round(&rail, 8.0, [*x, RAIL_Y - 8.0, 200.0]);
        let b = a.round("Intermediate Plate<1>", 8.2, [*x, RAIL_Y - 8.2, PLATE[0] + 9.0]);
        a.0.ok("add_mate", json!({ "kind": "concentric", "a": face(r), "b": face(b), "lock_rotation": true }));
        let end = flat_face(&mut a, &rail, [*x, RAIL_Y, RAIL_END]);
        let m = a.0.ok("add_mate", json!({ "kind": "distance", "a": face(end), "b": { "plane": "front" }, "value": RAIL_END }));
        rail_mates.push(m["created"].as_str().unwrap_or_default().to_string());
    }
    a.lock("Shift Fork 1-2<1>", "Shift Rail<1>");
    a.lock("Shift Fork 3-4<1>", "Shift Rail<2>");
    a.lock("Shift Fork 5-R<1>", "Shift Rail<3>");
    a.lock("Shift Knob<1>", "Shift Lever<1>");
    // The gear train: the second of each pair turns teeth(a)/teeth(b) as far.
    let counter = a.round("Countershaft<1>", 17.0, [C[0], C[1] - 17.0, 80.0]);
    let input = a.round("Input Shaft<1>", 17.5, [0.0, -17.5, 10.0]);
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(input), "b": face(counter.clone()), "ratio": [DRIVE.0, DRIVE.1] }));
    for (g, z, teeth) in [("3rd Gear<1>", Z_THIRD[0], THIRD), ("2nd Gear<1>", Z_SECOND[0], SECOND), ("1st Gear<1>", Z_FIRST[0], FIRST), ("5th Gear<1>", Z_FIFTH[0], FIFTH)] {
        let b = on_main(&mut a, g, 20.05, z + 10.0);
        a.0.ok("add_mate", json!({ "kind": "gear", "a": face(counter.clone()), "b": face(b), "ratio": [teeth.1, teeth.0] }));
    }
    let ib = a.round("Reverse Idler Gear<1>", 10.05, [i[0], i[1] - 10.05, Z_REV[0] + 10.0]);
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(counter), "b": face(ib.clone()), "ratio": [REV.2, REV.1] }));
    let rb = on_main(&mut a, "Reverse Gear<1>", 20.05, Z_REV[0] + 10.0);
    a.0.ok("add_mate", json!({ "kind": "gear", "a": face(ib), "b": face(rb), "ratio": [REV.1, REV.0] }));
    eprintln!("mated in {:.1} s; rail mates {rail_mates:?}", t.elapsed().as_secs_f64());
    std::fs::write(ai.file("rail mates.txt"), rail_mates.join("\n")).unwrap();
    hardware(ai);
    let s = ai.ok("get_state", json!({}));
    eprintln!("components {}, mates {}", s["components"].as_array().map_or(0, |c| c.len()), s["mates"].as_array().map_or(0, |m| m.len()));
    for m in s["mates"].as_array().into_iter().flatten().filter(|m| !m["error"].is_null()) {
        eprintln!("mate error: {m}");
    }
    report_overlaps(ai, "at the start");
    ai.ok("set_appearance", json!({ "scene": "3 Point Faded" }));
    ai.ok("set_view", json!({ "view": "isometric" }));
    ai.save("Manual Transmission.mendyasm");
    eprintln!("assembled in {:.1} s", t.elapsed().as_secs_f64());
}

fn hardware(ai: &mut Ai) {
    let bearing = |ai: &mut Ai, at: [f64; 3], size: &str| {
        ai.ok("insert_hardware", json!({ "kind": "deep groove ball bearing", "hole": at, "size": size }));
    };
    // Outside the bearing retainer, which lies on the same face.
    bearing(ai, [0.0, -58.0, FRONT_WALL[0]], "6207");
    bearing(ai, [C[0], C[1] - 33.0, FRONT_WALL[1]], "6205");
    bearing(ai, [-30.0, -30.0, PLATE[0]], "6208");
    bearing(ai, [C[0], C[1] - 30.0, PLATE[0]], "6205");
    bearing(ai, [-30.0, -30.0, REAR_WALL[0]], "6208");
    bearing(ai, [C[0], C[1] - 30.0, REAR_WALL[0]], "6205");
    // Beside each hole, along the flange.
    for p in along_shifted(&outline(14.0), 12, 7.0) {
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [p[0], p[1], PLATE[0] - 12.0], "size": "M8", "length": 40 }));
    }
    for p in top_bolts() {
        ai.ok("insert_hardware", json!({ "kind": "socket head cap screw", "hole": [p[0] + 6.0, 118.0, p[1]], "size": "M8", "length": 20 }));
    }
    for k in 0..4 {
        let p = polar([0.0, 0.0], 45.0 + 90.0 * k as f64, 46.0);
        ai.ok("insert_hardware", json!({ "kind": "hex screw", "hole": [p[0] + 7.0, p[1], -10.0], "size": "M8", "length": 25 }));
    }
    for k in 0..6 {
        let p = polar([0.0, 0.0], 30.0 + 60.0 * k as f64, 62.0);
        ai.ok("insert_hardware", json!({ "kind": "hex screw", "hole": [p[0] + 8.0, p[1], REAR_WALL[1] + 12.0], "size": "M10", "length": 30 }));
    }
}

/// The rail positions (mm from neutral) and the lever's turn over the film.
fn keys(ai: &mut Ai, mates: &[String]) {
    let mut rails = [vec![(0.0, 0.0)], vec![(0.0, 0.0)], vec![(0.0, 0.0)]];
    let mut lever = vec![(0.0, [0.0, 0.0])];
    let mut now = Gear::N;
    for (g, t0) in PLAN {
        // Out to neutral.
        if let Some((r, way)) = now.rail() {
            rails[r].push((t0, way * TRAVEL));
            rails[r].push((t0 + 0.4, 0.0));
            lever.push((t0, lever_turn(now)));
        }
        let from = now.rail().map_or(0.0, |(r, _)| select_turn(r));
        lever.push((t0 + 0.4, [0.0, from]));
        if let Some((r, way)) = g.rail() {
            lever.push((t0 + 0.8, [0.0, select_turn(r)]));
            rails[r].push((t0 + 0.8, 0.0));
            rails[r].push((t0 + 1.2, way * TRAVEL));
            lever.push((t0 + 1.2, lever_turn(g)));
        } else {
            lever.push((t0 + 0.8, [0.0, 0.0]));
        }
        now = g;
    }
    for (k, list) in rails.iter().enumerate() {
        for (t, d) in list {
            ai.ok("add_motion_key", json!({ "time": t, "mate": mates[k], "value": RAIL_END + d }));
        }
    }
    for (t, [ax, az]) in lever {
        ai.ok("add_motion_key", json!({ "time": t, "component": "Shift Lever<1>", "position": PIVOT, "rotation_deg": [ax, 0.0, az] }));
    }
}

/// The mainshaft's angle over the film: locked to the engaged gear's turn
/// from a little before the sleeve reaches its dog teeth until it has left
/// them; straight between.
fn output_table() -> Vec<[f64; 2]> {
    let mut pts = vec![[0.0, 0.0]];
    for (k, (g, t0)) in PLAN.iter().enumerate() {
        if *g == Gear::N {
            continue;
        }
        let from = t0 + 0.95;
        let to = PLAN.get(k + 1).map_or(DURATION, |n| n.1 + 0.1);
        for t in [from, to] {
            pts.push([t, input_deg(t) * g.ratio()]);
        }
    }
    let last = pts[pts.len() - 1];
    pts.push([DURATION, last[1]]);
    pts
}

fn motion(ai: &mut Ai) {
    let mut a = Asm(ai);
    let input = a.round("Input Shaft<1>", 17.5, [0.0, -17.5, 10.0]);
    let main = on_main(&mut a, "Mainshaft<1>", 20.0, 300.0);
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": input }, "profile": "constant", "value": RPM }));
    ai.ok("add_motor", json!({ "kind": "rotary", "on": { "face": main }, "profile": "table", "points": output_table(), "smooth": false }));
    let mates: Vec<String> = std::fs::read_to_string(ai.file("rail mates.txt")).unwrap().lines().map(String::from).collect();
    keys(ai, &mates);
    let mut times = vec![];
    for (k, (g, t0)) in PLAN.iter().enumerate() {
        if *g != Gear::N {
            let end = PLAN.get(k + 1).map_or(DURATION, |n| n.1);
            times.push((*g, (t0 + 1.2 + end) / 2.0));
        }
    }
    let m = ai.ok("run_motion", json!({ "duration": DURATION, "fps": 30, "times": times.iter().map(|x| x.1).collect::<Vec<_>>() }));
    assert!(m["stopped"].is_null(), "{m}");
    // About +Z, in degrees, of a component at a time.
    let turn = |at: &Value, name: &str| -> f64 {
        let c = at["components"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("{name} not in {at}"));
        let q = &c["rotation"];
        let (z, w) = (q[2].as_f64().unwrap(), q[3].as_f64().unwrap());
        2.0 * z.atan2(w).to_degrees()
    };
    let wrap = |d: f64, p: f64| { let x = d.rem_euclid(p); if x > p / 2.0 { x - p } else { x } };
    for ((g, t), at) in times.iter().zip(m["at"].as_array().unwrap()) {
        let (main_deg, gear_deg, input_deg_now) = (turn(at, "Mainshaft<1>"), turn(at, g.part()), turn(at, "Input Shaft<1>"));
        let off = wrap(main_deg - gear_deg, 15.0);
        eprintln!("gear {} at {t:.2} s: input {input_deg_now:.1}°, mainshaft {main_deg:.1}°, {} {gear_deg:.1}°, dog teeth off by {off:.3}°", g.label(), g.part());
        assert!(off.abs() < 0.2, "the sleeve's teeth miss the dog teeth of {}", g.part());
    }
    for (g, t) in &times {
        ai.ok("run_motion", json!({ "duration": DURATION, "fps": 30, "times": [], "show_at": t }));
        report_overlaps(ai, &format!("in {} at {t:.2} s", g.label()));
    }
    for t in [1.6, 4.55, 17.2] {
        ai.ok("run_motion", json!({ "duration": DURATION, "fps": 30, "times": [], "show_at": t }));
        report_overlaps(ai, &format!("shifting at {t:.2} s"));
    }
    ai.ok("run_motion", json!({ "duration": DURATION, "fps": 30, "times": [], "show_at": 0 }));
    ai.save("Manual Transmission.mendyasm");
    // For the film: the case see-through, the bolts out of the way.
    let names = Asm(ai).names();
    for n in &names {
        if ["Main Case", "Rear Case", "Intermediate Plate", "Top Cover", "Extension Housing"].iter().any(|c| n.starts_with(c)) {
            ai.ok("move_component", json!({ "component": n, "transparent": true }));
        }
        if ["Socket Head", "Hex Screw", "Drain Plug", "Front Bearing Retainer"].iter().any(|c| n.starts_with(c)) {
            ai.ok("move_component", json!({ "component": n, "hidden": true }));
        }
    }
    ai.save("Manual Transmission Motion.mendyasm");
}

// ---------------------------------------------------------------- drawings

const SPECS: &str = "TRANSMISSION DATA\nType: 5-speed manual, all synchronized, reverse by idler\nGears: spur, module 3, 20 deg pressure angle\nCentre distance main to countershaft: 81 mm\nConstant mesh: 21 / 33\nRatios: 1st 3.73  2nd 2.47  3rd 1.57\n        4th 1.00 (direct)  5th 0.85  R 3.14\nSynchronizers: 1-2, 3-4, 5-R, brass blocker rings\nShift: H pattern, 3 rails, lever ratio 1 : 3.5\nInput torque: 160 N.m max, 6500 rpm max\nOil: 1.8 L GL-4 75W-90\nDry mass: see title block";

fn drawings(ai: &mut Ai) {
    let tb = |title: &str, number: &str, material: &str| json!({ "title": title, "number": number, "company": "Mendy CAD", "drawn": "Mendy AI", "checked": "", "material": material, "revision": "A" });
    let f = ai.file("Manual Transmission.mendyasm");
    ai.ok("open_document", json!({ "path": f, "discard_changes": true }));
    ai.ok("make_drawing", json!({ "paper": "A1", "dimensions": false }));
    ai.ok("drawing_sheet", json!({ "clear": true, "name": "General Arrangement", "scale": [1, 3], "title_block": tb("5-SPEED MANUAL TRANSMISSION - GENERAL ARRANGEMENT", "MT-000", "See bill of materials") }));
    view(ai, json!({ "kind": "front", "at": [130, 420] }));
    view(ai, json!({ "kind": "right", "at": [330, 420] }));
    view(ai, json!({ "kind": "top", "at": [330, 200] }));
    view(ai, json!({ "kind": "isometric", "at": [560, 330], "style": "shaded_edges" }));
    ai.ok("make_drawing", json!({ "bill_of_materials": true }));
    // Sections through the shafts.
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Sections", "paper": "A1", "scale": [1, 2], "title_block": tb("5-SPEED MANUAL TRANSMISSION - SECTIONS", "MT-001", "See bill of materials") }));
    let fr = view(ai, json!({ "kind": "front", "at": [110, 420] }));
    let a = view(ai, json!({ "kind": "section", "parent": fr, "through": [0, 0, 0], "cut": "vertical", "at": [480, 420], "label": "A" }));
    view(ai, json!({ "kind": "section", "parent": fr, "through": [0, C[1], 0], "cut": "horizontal", "at": [745, 330], "label": "B", "aligned": false }));
    view(ai, json!({ "kind": "detail", "parent": a, "center": [0, 45, HUBS[1]], "radius": 30, "scale": [1, 1], "at": [470, 140], "label": "C" }));
    note(ai, SPECS, [540.0, 150.0], 3.5);
    ai.ok("drawing_sheet", json!({ "new": true, "name": "Exploded View", "paper": "A1", "scale": [1, 3], "title_block": tb("5-SPEED MANUAL TRANSMISSION - EXPLODED VIEW", "MT-002", "See bill of materials") }));
    view(ai, json!({ "kind": "exploded", "at": [420, 320], "explode": 1.0, "style": "shaded_edges" }));
    ai.ok("drawing_sheet", json!({ "name": "General Arrangement" }));
    ai.save("Manual Transmission.mendydrw");
    pdf(ai, "Manual Transmission");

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
    let gear_data = |name: &str, z: usize, x: &str| format!("6. Gear data: {z} teeth, module 3, 20 deg, spur, x = 0,\n   pitch dia {:.1}, tip dia {:.1}, root dia {:.2},\n   tooth thickness at pitch {:.3} -0.05 (backlash), {x}.\n7. {name}: carburize, case 0.6-0.9, 58-62 HRC.\n8. Teeth to ISO 1328 grade 7.", M * z as f64, M * (z as f64 + 2.0), M * (z as f64 - 2.5), PI * M / 2.0 - 2.0 * THIN);
    part(ai, "Mainshaft", "A2", [1.0, 2.0], "MT-102", "20MnCr5", "Journals ground Ra 0.4", "6. Journals Ø40 g6, run-out 0.01 to A-B.\n7. Induction harden journals 55-60 HRC.\n8. Output splines 16 x 30 to DIN 5480.", &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [270, 290] }));
        view(ai, json!({ "kind": "front", "at": [520, 290] }));
        view(ai, json!({ "kind": "section", "parent": side, "through": [0, 0, 0], "cut": "horizontal", "at": [270, 130], "label": "A" }));
        vec![side]
    });
    part(ai, "Countershaft", "A2", [1.0, 2.0], "MT-103", "20MnCr5", "Teeth ground", &gear_data("Countershaft", DRIVE.1, "with 27, 21, 16, 16, 35 teeth"), &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [270, 270] }));
        let f = view(ai, json!({ "kind": "front", "at": [500, 270] }));
        view(ai, json!({ "kind": "isometric", "at": [480, 120], "scale": [1, 3] }));
        vec![side, f]
    });
    part(ai, "Input Shaft", "A3", [1.0, 2.0], "MT-101", "20MnCr5", "Teeth ground", &gear_data("Input shaft", DRIVE.0, "dog teeth 24"), &|ai: &mut Ai| {
        let side = view(ai, json!({ "kind": "right", "at": [180, 190] }));
        let f = view(ai, json!({ "kind": "back", "at": [340, 190] }));
        vec![side, f]
    });
    part(ai, "1st Gear", "A3", [1.0, 1.0], "MT-131", "20MnCr5", "Teeth ground, bore honed", &gear_data("1st gear", FIRST.0, "dog teeth 24"), &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [110, 180] }));
        let side = view(ai, json!({ "kind": "right", "at": [230, 180] }));
        view(ai, json!({ "kind": "isometric", "at": [340, 220], "scale": [1, 2] }));
        vec![f, side]
    });
    part(ai, "Synchro Sleeve", "A3", [1.0, 1.0], "MT-202", "AISI 4140", "Splines nitrided", "6. 24 internal splines, to suit hub MT-201 with 0.4 clearance.\n7. Fork groove 8 H9, faces Ra 0.8.\n8. Chamfer spline ends 15 deg both sides.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [120, 170] }));
        let side = view(ai, json!({ "kind": "right", "at": [250, 170] }));
        view(ai, json!({ "kind": "isometric", "at": [340, 220], "scale": [1, 2] }));
        vec![f, side]
    });
    part(ai, "Shift Fork 3-4", "A3", [1.0, 2.0], "MT-312", "EN-GJS-500-7", "Pads bronze-faced", "6. Pad width 7 -0.1, to run in the sleeve's groove 8.\n7. Rail bore Ø16 H8, roll pin 5 x 24.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [130, 170] }));
        let side = view(ai, json!({ "kind": "right", "at": [260, 170] }));
        view(ai, json!({ "kind": "isometric", "at": [345, 220], "scale": [1, 3] }));
        vec![f, side]
    });
    part(ai, "Main Case", "A1", [1.0, 2.0], "MT-001", "A356-T6", "Bearing bores machined Ra 1.6", "6. Bearing bores to H7, coaxial to 0.02.\n7. Pressure test 1 bar, no leaks.\n8. Mating faces flat to 0.05.", &|ai: &mut Ai| {
        let f = view(ai, json!({ "kind": "front", "at": [200, 380] }));
        let side = view(ai, json!({ "kind": "right", "at": [430, 380] }));
        view(ai, json!({ "kind": "top", "at": [200, 125] }));
        view(ai, json!({ "kind": "isometric", "at": [690, 330], "scale": [1, 4] }));
        vec![f, side]
    });
}

// ---------------------------------------------------------------- the test

#[test]
#[ignore]
fn manual_transmission() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_GEARBOX").expect("MENDY_GEARBOX=<folder>"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ai = Ai(Cad { home: false, ..Cad::default() }, mendy_kernel::Kernel::new(), dir);
    let i = idler();
    eprintln!("idler at ({:.2}, {:.2}): {:.2} from the countershaft, {:.2} from the main axis; phases {:?}", i[0], i[1], (i[0] - C[0]).hypot(i[1] - C[1]), i[0].hypot(i[1]), reverse_phases());
    for g in [Gear::G(1), Gear::G(2), Gear::G(3), Gear::G(4), Gear::G(5), Gear::R] {
        eprintln!("{}: {:.3}", g.label(), 1.0 / g.ratio());
    }
    let only = std::env::var("MENDY_ONLY").ok();
    let (_, _, rev_main) = reverse_phases();
    let parts: Vec<(&str, Box<dyn Fn(&mut Ai)>)> = vec![
        ("Input Shaft", Box::new(input_shaft)),
        ("Mainshaft", Box::new(mainshaft)),
        ("Countershaft", Box::new(countershaft)),
        ("3rd Gear", Box::new(|ai: &mut Ai| speed_gear(ai, "3rd Gear", THIRD.0, main_phase(), Z_THIRD, true, "MT-133", "3rd speed"))),
        ("2nd Gear", Box::new(|ai: &mut Ai| speed_gear(ai, "2nd Gear", SECOND.0, main_phase(), Z_SECOND, false, "MT-132", "2nd speed"))),
        ("1st Gear", Box::new(|ai: &mut Ai| speed_gear(ai, "1st Gear", FIRST.0, main_phase(), Z_FIRST, true, "MT-131", "1st speed"))),
        ("Reverse Gear", Box::new(move |ai: &mut Ai| speed_gear(ai, "Reverse Gear", REV.0, rev_main, Z_REV, false, "MT-136", "reverse"))),
        ("5th Gear", Box::new(|ai: &mut Ai| speed_gear(ai, "5th Gear", FIFTH.0, main_phase(), Z_FIFTH, true, "MT-135", "5th speed (overdrive)"))),
        ("Reverse Idler Gear", Box::new(idler_gear)),
        ("Reverse Idler Shaft", Box::new(idler_shaft)),
        ("Synchro Hub", Box::new(hub)),
        ("Synchro Sleeve", Box::new(sleeve)),
        ("Blocker Ring", Box::new(blocker)),
        ("Shift Rail", Box::new(rail)),
        ("Shift Fork 1-2", Box::new(|ai: &mut Ai| fork(ai, "Shift Fork 1-2", RAILS[0], "MT-311"))),
        ("Shift Fork 3-4", Box::new(|ai: &mut Ai| fork(ai, "Shift Fork 3-4", RAILS[1], "MT-312"))),
        ("Shift Fork 5-R", Box::new(|ai: &mut Ai| fork(ai, "Shift Fork 5-R", RAILS[2], "MT-313"))),
        ("Main Case", Box::new(main_case)),
        ("Intermediate Plate", Box::new(intermediate_plate)),
        ("Rear Case", Box::new(rear_case)),
        ("Extension Housing", Box::new(extension)),
        ("Top Cover", Box::new(top_cover)),
        ("Front Bearing Retainer", Box::new(retainer)),
        ("Output Flange", Box::new(output_flange)),
        ("Shift Lever", Box::new(lever)),
        ("Shift Knob", Box::new(knob)),
        ("Drain Plug", Box::new(plug)),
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
        snap(&mut ai, "Manual Transmission", "isometric");
        motion(&mut ai);
        snap(&mut ai, "Manual Transmission Motion", "isometric");
    }
    if std::env::var("MENDY_NO_DRAWINGS").is_err() {
        drawings(&mut ai);
    }
}
