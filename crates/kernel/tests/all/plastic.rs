//! Plastic part features on a shelled box: mounting boss, snap hook, vent,
//! lip and groove.

use mendy_document::extra::*;
use mendy_document::*;
use mendy_kernel::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}
fn p(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
fn face(point: DVec3, normal: DVec3) -> Option<FaceRef> {
    Some(FaceRef { point, normal, radius: 0.0 })
}
/// A box 100 × 60 × 40, open at the top, walls 2 thick.
fn housing() -> Document {
    let mut d = Document::new("t");
    let mut s = mendy_document::sketch::Sketch::new();
    let q = [v(0., 0.), v(100., 0.), v(100., 60.), v(0., 60.)].map(|x| s.add_point(x));
    for i in 0..4 {
        s.add_line(q[i], q[(i + 1) % 4], false);
    }
    let sk = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: sk, cut: false, params: ExtrudeParams { depth: 40., ..Default::default() } });
    d.add_feature(FeatureKind::Shell { thickness: 2.0, faces: vec![FaceRef { point: p(50., 30., 40.), normal: DVec3::Z, radius: 0.0 }], outward: false, thick: vec![] });
    d
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}");
}

#[test]
fn fastening_features() {
    let base = out(&housing()).volume;
    near(base, 100. * 60. * 40. - 96. * 56. * 38., 1e-3);
    let floor = face(p(50., 30., 2.), DVec3::Z);
    let with = |e: Extra| {
        let mut d = housing();
        d.add_feature(FeatureKind::Extra(e));
        out(&d)
    };
    // A boss on the floor: a cylinder 8 × 10, a hole 2.5 × 8 down it, fins.
    let plain = with(Extra::MountingBoss { face: floor, at: p(30., 20., 2.), diameter: 8.0, height: 10.0, hole: 2.5, hole_depth: 8.0, fins: 0.0, fin_length: 4.0, fin_height: 6.0, fin_thickness: 1.2 });
    let pi = std::f64::consts::PI;
    near(plain.volume - base, pi * 16.0 * 10.0 - pi * 1.25 * 1.25 * 8.0, 0.5);
    assert!(plain.bbox.unwrap().1.z >= 40.0);
    let finned = with(Extra::MountingBoss { face: floor, at: p(30., 20., 2.), diameter: 8.0, height: 10.0, hole: 2.5, hole_depth: 8.0, fins: 4.0, fin_length: 4.0, fin_height: 6.0, fin_thickness: 1.2 });
    let fin = finned.volume - plain.volume;
    assert!(fin > 4.0 * 0.5 * 4.0 * 6.0 * 1.2 * 0.9 && fin < 4.0 * 0.5 * 4.2 * 6.0 * 1.2 * 1.1, "{fin}");
    // A snap hook standing on the floor.
    let hook = with(Extra::SnapHook { face: floor, at: p(70., 30., 2.), angle_deg: 0.0, height: 10.0, thickness: 1.5, width: 6.0, overhang: 1.0, lip: 2.0 });
    near(hook.volume - base, (1.5 * 10.0 + 0.5 * 1.0 * 2.0) * 6.0, 0.2);
    // A vent through the side wall at x = 100: 8 slots 2 × 20.
    let vent = with(Extra::Vent { face: face(p(100., 30., 20.), DVec3::X), at: p(100., 30., 20.), angle_deg: 0.0, width: 30.0, length: 20.0, slot: 2.0, rib: 2.0, depth: 0.0 });
    near(base - vent.volume, 8.0 * 2.0 * 20.0 * 2.0, 1e-3);
    // A lip on the rim, inside; a groove there instead, a little larger.
    let rim = face(p(1., 30., 40.), DVec3::Z);
    let lip = with(Extra::LipGroove { face: rim, lip: true, height: 1.5, width: 1.0, clearance: 0.1 });
    near(lip.volume - base, (98.0 * 58.0 - 96.0 * 56.0) * 1.5, 1e-2);
    let groove = with(Extra::LipGroove { face: rim, lip: false, height: 1.5, width: 1.0, clearance: 0.1 });
    near(base - groove.volume, (98.2 * 58.2 - 96.0 * 56.0) * 1.6, 1e-2);
}
