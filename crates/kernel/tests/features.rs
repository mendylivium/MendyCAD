//! Every feature checked against a hand-computed volume.
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
    s
}
fn circle(x: f64, y: f64, r: f64) -> Sketch {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(x, y));
    s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    s
}
fn sketch(d: &mut Document, s: Sketch, plane: PlaneRef) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane, sketch: s }) }
/// 40 x 20 x 10 block, z = 0..10
fn block() -> (Document, FeatureId) {
    let mut d = Document::new("t");
    let s = sketch(&mut d, rect(-20., -10., 20., 10.), PlaneRef::Std(StdPlane::Front));
    let e = d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    (d, e)
}
fn top() -> FaceRef { FaceRef { point: DVec3::new(0., 0., 10.), normal: DVec3::Z, radius: 0. } }
fn build(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
#[track_caller]
fn vol(d: &Document, want: f64) {
    let v = build(d).volume;
    assert!((v - want).abs() < 1e-2, "volume {v}, expected {want}");
}
fn edge() -> EdgeRef { EdgeRef { mid: DVec3::new(0., 10., 10.), a: DVec3::new(-20., 10., 10.), b: DVec3::new(20., 10., 10.) } }
fn cut_hole(d: &mut Document, x: f64, y: f64, r: f64) -> FeatureId {
    let s = sketch(d, circle(x, y, r), PlaneRef::Face(top()));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, ..Default::default() } })
}

#[test] fn fillet_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Fillet { radius: 2., edges: vec![edge()], faces: vec![] }); vol(&d, 8000. - (4. - PI) * 40.); }
#[test] fn chamfer_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Chamfer { distance: 1., edges: vec![edge()], faces: vec![] }); vol(&d, 7980.); }
#[test] fn shell_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Shell { thickness: 1., faces: vec![top()], outward: false }); vol(&d, 8000. - 38. * 18. * 9.); }
#[test] fn blind_cut() {
    let (mut d, _) = block();
    let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Face(top()));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { depth: 4., ..Default::default() } });
    vol(&d, 8000. - 36. * PI);
}
#[test] fn flip_side_cut() {
    let (mut d, _) = block();
    let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Face(top()));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, flip_side: true, ..Default::default() } });
    vol(&d, 90. * PI);
}
#[test] fn midplane_and_dir2() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, rect(0., 0., 10., 10.), PlaneRef::Std(StdPlane::Top));
    let e = d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 8., ..Default::default() } });
    let (lo, hi) = build(&d).bbox.unwrap();
    assert!((lo.y + 4.).abs() < 1e-3 && (hi.y - 4.).abs() < 1e-3, "{lo} {hi}");
    d.get_mut(e).unwrap().kind = FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 8., dir2: Some((EndCondition::Blind, 3.)), ..Default::default() } };
    vol(&d, 1100.);
}
#[test] fn disjoint_profiles_and_island() {
    let mut d = Document::new("t");
    let mut s = rect(0., 0., 20., 20.);
    for (x, r) in [(10., 6.), (10., 2.), (40., 3.)] {
        let c = s.add_point(DVec2::new(x, 10.));
        s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    }
    let s = sketch(&mut d, s, PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    vol(&d, 10. * (400. - 36. * PI + 4. * PI + 9. * PI));
}
fn hole(kind: HoleType, want: f64) {
    let (mut d, _) = block();
    let mut s = Sketch::new();
    let p = s.add_point(DVec2::new(2., 1.));
    s.add_entity(EntityKind::Point { p }, false);
    let s = sketch(&mut d, s, PlaneRef::Face(top()));
    d.add_feature(FeatureKind::Hole { sketch: s, params: HoleParams { kind, diameter: 6., depth: 5., through_all: true, cbore_diameter: 10., cbore_depth: 4., csk_diameter: 12., csk_angle_deg: 90., drill_tip: false } });
    vol(&d, want);
}
#[test] fn hole_simple() { hole(HoleType::Simple, 8000. - 90. * PI) }
#[test] fn hole_counterbore() { hole(HoleType::Counterbore, 8000. - 90. * PI - 64. * PI) }
#[test] fn hole_countersink() { hole(HoleType::Countersink, 8000. - 90. * PI - 36. * PI) }
#[test] fn mirror_feature() { let (mut d, _) = block(); let c = cut_hole(&mut d, 12., 3., 2.); d.add_feature(FeatureKind::Mirror { features: vec![c], plane: PlaneRef::Std(StdPlane::Right) }); vol(&d, 8000. - 80. * PI); }
#[test] fn mirror_body() { let (mut d, _) = block(); d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Front) }); vol(&d, 16000.); }
#[test] fn linear_pattern() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., -5., 2.);
    d.add_feature(FeatureKind::LinearPattern { features: vec![c], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10., count: 4, dir2: Some((AxisRef::Std(StdAxis::Y), false, 10., 2)) });
    vol(&d, 8000. - 8. * 40. * PI);
}
#[test] fn circular_pattern() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, 6., 0., 1.);
    d.add_feature(FeatureKind::CircularPattern { features: vec![c], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360., count: 6, equal_spacing: true });
    vol(&d, 8000. - 60. * PI);
}
#[test] fn revolve_cut() {
    let (mut d, _) = block();
    let mut s = rect(1., 2., 3., 5.);
    let a = s.add_point(DVec2::ZERO); let b = s.add_point(DVec2::new(0., 5.));
    s.add_line(a, b, true);
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 5., flip: false });
    let s = sketch(&mut d, s, PlaneRef::Feature(plane));
    d.add_feature(FeatureKind::Revolve { sketch: s, cut: true, angle_deg: 360., axis: None, reverse: false, mid_plane: false });
    vol(&d, 8000. - 24. * PI);
}
#[test] fn sketch_on_face_follows_depth() {
    let (mut d, e) = block();
    let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Face(top()));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 5., ..Default::default() } });
    vol(&d, 8000. + 45. * PI);
    if let FeatureKind::Extrude { params, .. } = &mut d.get_mut(e).unwrap().kind { params.depth = 25.; }
    vol(&d, 20000. + 45. * PI);
    assert!((build(&d).bbox.unwrap().1.z - 30.).abs() < 1e-3);
}
#[test] fn failing_feature_keeps_body() {
    let (mut d, _) = block();
    d.add_feature(FeatureKind::Fillet { radius: 500., edges: vec![edge()], faces: vec![] });
    let o = Kernel::new().rebuild(&d, None);
    assert_eq!(o.errors.len(), 1);
    assert!((o.volume - 8000.).abs() < 1e-3);
}
/// An edge that no longer exists must be reported, not swapped for another.
#[test] fn missing_edge_is_an_error() {
    let (mut d, _) = block();
    let bogus = EdgeRef { mid: DVec3::new(0., 5., 400.), a: DVec3::new(-9., 5., 399.), b: DVec3::new(9., 5., 401.) };
    d.add_feature(FeatureKind::Fillet { radius: 1., edges: vec![bogus], faces: vec![] });
    assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1);
}
#[test] fn seam_hidden_rims_kept() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, circle(0., 0., 5.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    assert_eq!(build(&d).edges.len(), 2);
}
#[test] fn save_load_and_export() {
    let (mut d, _) = block();
    cut_hole(&mut d, 0., 0., 3.);
    let d2 = Document::from_json(&d.to_json()).unwrap();
    vol(&d2, 8000. - 90. * PI);
    let mut k = Kernel::new(); k.rebuild(&d2, None);
    let dir = std::env::temp_dir().join(format!("mendy-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    k.export_step(&dir.join("a.step")).unwrap(); k.export_stl(&dir.join("a.stl")).unwrap();
    let back = cadrum::Solid::read_step(&mut std::fs::File::open(dir.join("a.step")).unwrap()).unwrap();
    let v: f64 = back.iter().map(|s| s.volume()).sum();
    assert!((v - (8000. - 90. * PI)).abs() < 1e-2);
    assert!(std::fs::metadata(dir.join("a.stl")).unwrap().len() > 84);
    std::fs::remove_dir_all(dir).unwrap();
}
/// A closed edge has no direction: rounding between its two ends must not
/// keep it from being found, nor send the fillet to another circle.
#[test] fn round_edges_are_found() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, circle(0., 0., 55.), PlaneRef::Std(StdPlane::Top));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 12., ..Default::default() } });
    let face = FaceRef { point: DVec3::new(0., 12., 0.), normal: DVec3::Y, radius: 0. };
    let s = sketch(&mut d, circle(0., 0., 24.), PlaneRef::Face(face));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 30., ..Default::default() } });
    let plain = build(&d).volume;
    let rim = build(&d).edges.iter().map(|e| e.edge_ref()).find(|r| (r.a.y - 12.).abs() < 1e-6 && (r.a.length_squared() - 144. - 576.).abs() < 1e-3).unwrap();
    assert!(rim.a.distance(rim.b) < 1e-6);
    let mut filleted = vec![];
    // As picked, exactly closed, and with a rounding error either way.
    for end in [rim.b, rim.a, rim.a + DVec3::X * 1e-13, rim.a - DVec3::Z * 1e-13] {
        let mut d = d.clone();
        d.add_feature(FeatureKind::Fillet { radius: 5., edges: vec![EdgeRef { b: end, ..rim }], faces: vec![] });
        filleted.push(build(&d).volume);
    }
    // An inside corner gains material.
    assert!(filleted.iter().all(|v| *v > plain + 100. && (v - filleted[0]).abs() < 1e-3), "{plain} {filleted:?}");
}

/// Mirrored bodies join what they touch, or stay apart with Merge solids off.
#[test] fn mirror_body_merges_or_not() {
    for separate in [false, true] {
        let (mut d, _) = block();
        let m = d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Front) });
        d.get_mut(m).unwrap().scope.separate = separate;
        let o = Kernel::new().rebuild(&d, None);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert!((o.volume - 16000.).abs() < 1e-6, "{}", o.volume);
        assert_eq!(o.solid_count, if separate { 2 } else { 1 });
    }
}
