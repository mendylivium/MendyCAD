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

#[test] fn fillet_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Fillet { radius: 2., edges: vec![edge()], faces: vec![], more: Default::default() }); vol(&d, 8000. - (4. - PI) * 40.); }
#[test] fn chamfer_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Chamfer { distance: 1., edges: vec![edge()], faces: vec![], more: Default::default() }); vol(&d, 7980.); }
/// Walls outside a thick body hold less than it does. (Their corners may be
/// sharp or round.)
#[test] fn shell_outward() {
    let (mut d, _) = block();
    d.add_feature(FeatureKind::Shell { thickness: 1., faces: vec![top()], outward: true, thick: vec![] });
    let o = Kernel::new().rebuild(&d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    let sharp = 42. * 22. * 11. - 8000.;
    assert!(o.volume < sharp + 0.01 && o.volume > sharp - 45., "{} of {sharp}", o.volume);
}
#[test] fn shell_exact() { let (mut d, _) = block(); d.add_feature(FeatureKind::Shell { thickness: 1., faces: vec![top()], outward: false, thick: vec![] }); vol(&d, 8000. - 38. * 18. * 9.); }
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
    d.add_feature(FeatureKind::Hole { sketch: s, params: HoleParams { kind, diameter: 6., depth: 5., through_all: true, cbore_diameter: 10., cbore_depth: 4., csk_diameter: 12., csk_angle_deg: 90., drill_tip: false, size: String::new(), fit: 1, tapped: false, thread_depth: 0.0, inch: false, ..Default::default() } });
    vol(&d, want);
}
#[test] fn hole_simple() { hole(HoleType::Simple, 8000. - 90. * PI) }
#[test] fn hole_counterbore() { hole(HoleType::Counterbore, 8000. - 90. * PI - 64. * PI) }
#[test] fn hole_countersink() { hole(HoleType::Countersink, 8000. - 90. * PI - 36. * PI) }
#[test] fn mirror_feature() { let (mut d, _) = block(); let c = cut_hole(&mut d, 12., 3., 2.); d.add_feature(FeatureKind::Mirror { features: vec![c], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() }); vol(&d, 8000. - 80. * PI); }
#[test] fn mirror_body() { let (mut d, _) = block(); d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Front), alone: false, bodies: vec![], more: Default::default() }); vol(&d, 16000.); }
#[test] fn linear_pattern() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., -5., 2.);
    d.add_feature(FeatureKind::LinearPattern { features: vec![c], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10., count: 4, dir2: Some((AxisRef::Std(StdAxis::Y), false, 10., 2)), more: Default::default() });
    vol(&d, 8000. - 8. * 40. * PI);
}
#[test] fn circular_pattern() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, 6., 0., 1.);
    d.add_feature(FeatureKind::CircularPattern { features: vec![c], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360., count: 6, equal_spacing: true, more: Default::default() });
    vol(&d, 8000. - 60. * PI);
}
#[test] fn revolve_cut() {
    let (mut d, _) = block();
    let mut s = rect(1., 2., 3., 5.);
    let a = s.add_point(DVec2::ZERO); let b = s.add_point(DVec2::new(0., 5.));
    s.add_line(a, b, true);
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 5., flip: false });
    let s = sketch(&mut d, s, PlaneRef::Feature(plane));
    d.add_feature(FeatureKind::Revolve { sketch: s, cut: true, angle_deg: 360., axis: None, reverse: false, mid_plane: false, edge_axis: None, more: Default::default() });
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
    d.add_feature(FeatureKind::Fillet { radius: 500., edges: vec![edge()], faces: vec![], more: Default::default() });
    let o = Kernel::new().rebuild(&d, None);
    assert_eq!(o.errors.len(), 1);
    assert!((o.volume - 8000.).abs() < 1e-3);
}
/// An edge that no longer exists must be reported, not swapped for another.
#[test] fn missing_edge_is_an_error() {
    let (mut d, _) = block();
    let bogus = EdgeRef { mid: DVec3::new(0., 5., 400.), a: DVec3::new(-9., 5., 399.), b: DVec3::new(9., 5., 401.) };
    d.add_feature(FeatureKind::Fillet { radius: 1., edges: vec![bogus], faces: vec![], more: Default::default() });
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
        d.add_feature(FeatureKind::Fillet { radius: 5., edges: vec![EdgeRef { b: end, ..rim }], faces: vec![], more: Default::default() });
        filleted.push(build(&d).volume);
    }
    // An inside corner gains material.
    assert!(filleted.iter().all(|v| *v > plain + 100. && (v - filleted[0]).abs() < 1e-3), "{plain} {filleted:?}");
}

/// Mirrored bodies join what they touch, or stay apart with Merge solids off.
#[test] fn mirror_body_merges_or_not() {
    for separate in [false, true] {
        let (mut d, _) = block();
        let m = d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Front), alone: false, bodies: vec![], more: Default::default() });
        d.get_mut(m).unwrap().scope.separate = separate;
        let o = Kernel::new().rebuild(&d, None);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert!((o.volume - 16000.).abs() < 1e-6, "{}", o.volume);
        assert_eq!(o.solid_count, if separate { 2 } else { 1 });
    }
}

/// The opposite hand: a part mirrored about its Right Plane, nothing kept of
/// it as it was (Make Independent of an opposite-hand component).
#[test] fn mirror_opposite_hand() {
    let (mut d, _) = block();
    cut_hole(&mut d, 12., 3., 2.);
    let hole = |o: &BuildOutput| o.faces.iter().filter_map(|f| f.axis).map(|(p, _)| p).find(|p| p.x.abs() > 1.0).expect("the hole");
    let was = build(&d);
    d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Right), alone: true, bodies: vec![], more: Default::default() });
    let o = build(&d);
    assert!((o.volume - was.volume).abs() < 1e-6, "{} {}", o.volume, was.volume);
    assert_eq!(o.solid_count, 1);
    let (a, b) = (hole(&was), hole(&o));
    assert!((a.x - 12.).abs() < 1e-6 && (b.x + 12.).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6, "{a} {b}");
}

// Parameters added after comparing with SolidCraft and SolidWorks.
fn edge2() -> EdgeRef { EdgeRef { mid: DVec3::new(0., -10., 10.), a: DVec3::new(-20., -10., 10.), b: DVec3::new(20., -10., 10.) } }
fn chamfer(kind: ChamferKind, d: f64, second: f64, flip: bool) -> Document {
    let (mut doc, _) = block();
    doc.add_feature(FeatureKind::Chamfer { distance: d, edges: vec![edge()], faces: vec![], more: ChamferMore { kind, second, flip, ..Default::default() } });
    doc
}
#[test] fn chamfer_two_distances() {
    // A right triangle of 1 by 3 along 40 mm, on either side.
    vol(&chamfer(ChamferKind::DistanceDistance, 1., 3., false), 8000. - 60.);
    vol(&chamfer(ChamferKind::DistanceDistance, 1., 3., true), 8000. - 60.);
}
#[test] fn chamfer_angle_distance() {
    vol(&chamfer(ChamferKind::AngleDistance, 2., 45., false), 8000. - 80.);
    vol(&chamfer(ChamferKind::AngleDistance, 2., 30., false), 8000. - 0.5 * 2. * 2. * 30f64.to_radians().tan() * 40.);
}
#[test] fn fillet_multiple_radius() {
    let (mut d, _) = block();
    d.add_feature(FeatureKind::Fillet { radius: 2., edges: vec![edge(), edge2()], faces: vec![], more: FilletMore { radii: vec![2., 1.], end_radius: None, ..Default::default() } });
    vol(&d, 8000. - (4. - PI) * 40. - (1. - PI / 4.) * 40.);
}
#[test] fn fillet_variable_size() {
    let (mut d, _) = block();
    d.add_feature(FeatureKind::Fillet { radius: 1., edges: vec![edge()], faces: vec![], more: FilletMore { radii: vec![], end_radius: Some(3.), ..Default::default() } });
    // From 1 to 3 along the edge: between the two constant ones, near their mean of r².
    let removed = 8000. - build(&d).volume;
    let linear = (1. - PI / 4.) * 40. * 13. / 3.;
    assert!((removed - linear).abs() < 0.1 * linear, "removed {removed}, about {linear}");
}
fn revolve_doc(s: Sketch, angle: f64, more: RevolveMore, mid_plane: bool) -> Document {
    let mut d = Document::new("t");
    let s = sketch(&mut d, s, PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: angle, axis: None, reverse: false, mid_plane, edge_axis: None, more });
    d
}
fn ring() -> Sketch {
    let mut s = rect(5., 0., 10., 20.);
    let a = s.add_point(DVec2::ZERO);
    let b = s.add_point(DVec2::new(0., 10.));
    s.add_line(a, b, true);
    s
}
#[test] fn revolve_two_directions() {
    let full = PI * 75. * 20.;
    vol(&revolve_doc(ring(), 90., RevolveMore { angle2_deg: Some(90.), thin: None, contours: vec![], ..Default::default() }, false), full / 2.);
    vol(&revolve_doc(ring(), 60., RevolveMore { angle2_deg: Some(30.), thin: None, contours: vec![], ..Default::default() }, false), full / 4.);
}
#[test] fn revolve_thin() {
    // An open line, made a wall of 1 mm around x = 5: a tube.
    let mut s = Sketch::new();
    let (p, q) = (s.add_point(DVec2::new(5., 0.)), s.add_point(DVec2::new(5., 20.)));
    s.add_line(p, q, false);
    let (a, b) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(0., 10.)));
    s.add_line(a, b, true);
    vol(&revolve_doc(s, 360., RevolveMore { angle2_deg: None, thin: Some(Thin { thickness: 1., mid_plane: true, reverse: false }), contours: vec![], ..Default::default() }, false), PI * (5.5f64.powi(2) - 4.5f64.powi(2)) * 20.);
}
#[test] fn patterns_skip_instances() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., -5., 2.);
    d.add_feature(FeatureKind::LinearPattern { features: vec![c], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10., count: 4, dir2: Some((AxisRef::Std(StdAxis::Y), false, 10., 2)), more: PatternMore { skip: vec![(1, 0), (3, 1)], ..Default::default() } });
    vol(&d, 8000. - 6. * 40. * PI);
    let (mut d, _) = block(); let c = cut_hole(&mut d, 6., 0., 1.);
    d.add_feature(FeatureKind::CircularPattern { features: vec![c], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360., count: 6, equal_spacing: true, more: PatternMore { skip: vec![(2, 0), (4, 0)], ..Default::default() } });
    vol(&d, 8000. - 40. * PI);
}
#[test] fn extrude_offset_from_surface() {
    // A cut from the top toward the bottom face, stopping 3 mm before it.
    let (mut d, _) = block();
    let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Face(top()));
    let bottom = FaceRef { point: DVec3::ZERO, normal: -DVec3::Z, radius: 0. };
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::UpToSurface, up_to: Some(UpTo::Surface(PlaneRef::Face(bottom))), up_to_offset: 3., ..Default::default() } });
    vol(&d, 8000. - 9. * PI * 7.);
}

/// Offset From Surface: flat, slanted and round, short of it and beyond, in
/// both directions, against volumes worked out by hand.
#[test] fn offset_from_surface() {
    let end = EndCondition::OffsetFromSurface;
    let near = |got: f64, want: f64, what: &str| assert!((got - want).abs() < 1e-3 * want.max(1.), "{what}: {got}, not {want}");
    let total = |d: &Document| build(d).bodies.iter().map(|b| b.volume).sum::<f64>();
    // A cut into the block that leaves 3 of its 10; or goes 2 past it.
    for (beyond, deep) in [(false, 7.), (true, 10.)] {
        let (mut d, _) = block();
        let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Face(top()));
        let bottom = FaceRef { point: DVec3::ZERO, normal: -DVec3::Z, radius: 0. };
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end, up_to: Some(UpTo::Surface(PlaneRef::Face(bottom))), up_to_offset: 3., beyond: [beyond, false], ..Default::default() } });
        near(total(&d), 8000. - 9. * PI * deep, "cut");
    }
    // Both directions: up to 4 short of a plane at 20, down to 1 beyond one
    // at -10.
    let mut d = Document::new("t");
    let up = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 20., flip: false });
    let down = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 10., flip: true });
    let s = sketch(&mut d, rect(0., 0., 4., 4.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end, up_to: Some(UpTo::Surface(PlaneRef::Feature(up))), up_to_offset: 4., dir2: Some((end, 1.)), up_to2: Some(UpTo::Surface(PlaneRef::Feature(down))), beyond: [false, true], ..Default::default() } });
    near(total(&d), 16. * (16. + 11.), "both directions");
    // A plane at 45 degrees: 2 square to it are 2.83 along; moved, 2.
    for (moved, less) in [(false, 2. * 2f64.sqrt()), (true, 2.)] {
        let mut d = Document::new("t");
        let slope = d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::PlaneAngle { base: Some(PlaneRef::Std(StdPlane::Front)), axis: Some(AxisRef::Std(StdAxis::Y)), angle_deg: -45. }));
        let s = sketch(&mut d, rect(10., 3., 14., 7.), PlaneRef::Std(StdPlane::Front));
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end, up_to: Some(UpTo::Surface(PlaneRef::Feature(slope))), up_to_offset: 2., translate: [moved, false], ..Default::default() } });
        near(total(&d), 16. * (12. - less), "slope");
    }

    // A rod of radius 10 along Y, 30 up, and a post of 4 x 4 below it.
    // The height at x of the lower side of a circle about (0, 30).
    let under = |r: f64, up: f64| { let n = 2000; (0..n).map(|i| -2. + 4. * (i as f64 + 0.5) / n as f64).map(|x| up - (r * r - x * x).sqrt()).sum::<f64>() / n as f64 };
    let rod = || {
        let mut d = Document::new("t");
        // (The Top plane looks along -Y or Y: the rod is made to both sides.)
        let s = sketch(&mut d, { let mut s = Sketch::new(); let c = s.add_point(StdPlane::Top.frame().to_local(DVec3::new(0., 0., 30.))); s.add_entity(EntityKind::Circle { center: c, radius: 10. }, false); s }, PlaneRef::Std(StdPlane::Top));
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 40., ..Default::default() } });
        d
    };
    let wall = |d: &Document| { let o = build(d); let f = o.faces.iter().find(|f| f.radius.is_some_and(|r| (r - 10.).abs() < 1e-6)).unwrap().face_ref(); Some(UpTo::Surface(PlaneRef::Face(f))) };
    let whole = PI * 100. * 40.;
    for (end, short, beyond, moved, tall) in [
        (EndCondition::UpToSurface, 0., false, false, under(10., 30.)),
        (end, 3., false, false, under(13., 30.)),
        (end, 3., false, true, under(10., 27.)),
        // Beyond: into the rod, as a body of its own.
        (end, 3., true, false, under(7., 30.)),
        (end, 3., true, true, under(10., 33.)),
    ] {
        let mut d = rod();
        let up_to = wall(&d);
        let s = sketch(&mut d, rect(-2., -2., 2., 2.), PlaneRef::Std(StdPlane::Front));
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end, up_to, up_to_offset: short, beyond: [beyond, false], translate: [moved, false], merge: false, ..Default::default() } });
        near(total(&d) - whole, 16. * tall, &format!("rod {short} {beyond} {moved}"));
    }
    // From the middle of the rod outward: a cut that leaves a wall of 3, the
    // sketch inside the surface.
    let mut d = rod();
    let up_to = wall(&d);
    let mid = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 30., flip: false });
    let s = sketch(&mut d, rect(-2., -2., 2., 2.), PlaneRef::Feature(mid));
    let e = d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end, up_to, up_to_offset: 3., ..Default::default() } });
    near(whole - total(&d), 16. * (30. - under(7., 30.)), "from inside");
    // Both ways from there.
    if let Some(FeatureKind::Extrude { params, .. }) = d.get_mut(e).map(|f| &mut f.kind) {
        (params.dir2, params.up_to2) = (Some((end, 5.)), params.up_to);
    }
    near(whole - total(&d), 16. * (60. - under(7., 30.) - under(5., 30.)), "from inside, both ways");
    // A post beside the rod is not stopped by it.
    let mut d = rod();
    let up_to = wall(&d);
    let s = sketch(&mut d, rect(8., -2., 14., 2.), PlaneRef::Std(StdPlane::Front));
    let e = d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end, up_to, up_to_offset: 3., ..Default::default() } });
    assert!(Kernel::new().rebuild(&d, None).errors[&e].contains("does not stop all"));
}

/// A chamfer along edges that a round boss only touches (its rim tangent to
/// two sides of the plate): OCCT made a body that looked whole but was not,
/// and the next feature on it turned to nothing (the user's "test 1 bug").
#[test] fn chamfer_where_a_boss_only_touches() {
    let (w, h, t) = (88.636, 45.437, 18.5);
    let mut d = Document::new("t");
    let s = sketch(&mut d, rect(-w / 2., -h / 2., w / 2., h / 2.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: t, ..Default::default() } });
    let r = 9.36;
    let (cx, cy) = (-w / 2. + r, h / 2. - r);
    let top_face = FaceRef { point: DVec3::new(0., 0., t), normal: DVec3::Z, radius: 0. };
    let boss = sketch(&mut d, circle(cx, cy, r), PlaneRef::Face(top_face));
    d.add_feature(FeatureKind::Extrude { sketch: boss, cut: false, params: ExtrudeParams { depth: 10., ..Default::default() } });
    let (x, y) = (w / 2., h / 2.);
    let e = |a: DVec3, b: DVec3| EdgeRef { mid: (a + b) / 2., a, b };
    let edges = vec![e(DVec3::new(x, -y, t), DVec3::new(x, y, t)), e(DVec3::new(-x, -y, t), DVec3::new(x, -y, t)), e(DVec3::new(-x, cy, t), DVec3::new(-x, -y, t)), e(DVec3::new(cx, y, t), DVec3::new(x, y, t))];
    d.add_feature(FeatureKind::Chamfer { distance: 1., edges, faces: vec![], more: Default::default() });
    let before = Kernel::new().rebuild(&d, None);
    // Either the chamfer is made soundly, or it says why: never a broken body.
    if let Some(err) = before.errors.values().next() {
        assert!(err.contains("soundly"), "{err}");
        return;
    }
    let plate_and_boss = w * h * t + PI * r * r * 10.;
    assert!(before.volume < plate_and_boss && before.volume > plate_and_boss - 0.5 * (2. * (w + h)), "{}", before.volume);
    // Something on the chamfered face adds what it should.
    let pin = sketch(&mut d, circle(20., 0., 3.), PlaneRef::Face(top_face));
    d.add_feature(FeatureKind::Extrude { sketch: pin, cut: false, params: ExtrudeParams { depth: 2., ..Default::default() } });
    vol(&d, before.volume + PI * 9. * 2.);
}

/// 3D Printing takes each face's appearance: each triangle knows its face, the faces
/// numbered in the body's order (a block's six, a hole's wall a seventh).
#[test]
fn each_triangle_knows_its_face() {
    let (mut d, _) = block();
    cut_hole(&mut d, 0.0, 0.0, 3.0);
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    let bodies = k.mesh_bodies_faces(&|_| "b".into()).unwrap();
    let (mesh, faces) = &bodies[0];
    assert_eq!(mesh.triangles.len(), faces.len());
    let mut seen: Vec<u32> = faces.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen, (0..7).collect::<Vec<u32>>());
    // The top's triangles (z = 10) are all of one face.
    let top: Vec<u32> = mesh.triangles.iter().zip(faces).filter(|(t, _)| t.iter().all(|&i| (mesh.points[i].z - 10.0).abs() < 1e-6)).map(|x| *x.1).collect();
    assert!(!top.is_empty() && top.iter().all(|f| *f == top[0]));
}

fn body_mark(o: &BuildOutput, i: usize) -> BodyMark { BodyMark { center: o.bodies[i].center, volume: o.bodies[i].volume, surface: false } }
/// Bodies to Pattern: copies of the whole block, each a body of its own.
#[test] fn pattern_bodies() {
    let (mut d, _) = block();
    let m = body_mark(&build(&d), 0);
    let lin = d.add_feature(FeatureKind::LinearPattern { features: vec![], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 50., count: 3, dir2: None, more: PatternMore { bodies: vec![m], ..Default::default() } });
    let o = build(&d);
    assert_eq!(o.bodies.len(), 3);
    vol(&d, 24000.);
    d.delete(lin);
    d.add_feature(FeatureKind::CircularPattern { features: vec![], axis: AxisRef::Std(StdAxis::Y), reverse: false, angle_deg: 360., count: 4, equal_spacing: true, more: PatternMore { bodies: vec![m], ..Default::default() } });
    // Turned about Y through the block's middle: all four overlap but stay apart.
    assert_eq!(build(&d).bodies.len(), 4);
}
/// Up to reference: the last instance's middle on the plane, less the offset.
#[test] fn pattern_up_to_reference() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., 0., 1.);
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: 17., flip: false });
    let reach = Reach { to: Some(PlaneRef::Feature(plane)), offset: 2., flip: false };
    d.add_feature(FeatureKind::LinearPattern { features: vec![c], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 1., count: 4, dir2: None, more: PatternMore { reach: [Some(reach), None], ..Default::default() } });
    let o = build(&d);
    vol(&d, 8000. - 4. * 10. * PI);
    let mut xs: Vec<f64> = o.faces.iter().filter_map(|f| f.axis).map(|(p, _)| p.x).collect();
    xs.sort_by(f64::total_cmp); xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    assert!(xs.iter().any(|x| (x - 15.).abs() < 1e-6), "{xs:?}");
    assert!(xs.iter().any(|x| (x + 5.).abs() < 1e-6), "{xs:?}");
}
/// Pattern seed only: Direction 2 repeats the seed and not the row.
#[test] fn pattern_seed_only() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., -5., 2.);
    d.add_feature(FeatureKind::LinearPattern { features: vec![c], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10., count: 4, dir2: Some((AxisRef::Std(StdAxis::Y), false, 10., 2)), more: PatternMore { seed_only: true, ..Default::default() } });
    vol(&d, 8000. - 5. * 40. * PI);
}
/// Circular Direction 2, its own and symmetric.
#[test] fn circular_direction_two() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, 6., 0., 1.);
    let r2 = Round2 { angle_deg: 120., count: 3, equal_spacing: true, symmetric: false };
    let p = d.add_feature(FeatureKind::CircularPattern { features: vec![c], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 60., count: 2, equal_spacing: true, more: PatternMore { round2: Some(r2), ..Default::default() } });
    // Seed, +60, -60, -120.
    vol(&d, 8000. - 40. * PI);
    if let FeatureKind::CircularPattern { more, .. } = &mut d.get_mut(p).unwrap().kind { more.round2.as_mut().unwrap().symmetric = true; }
    // Seed, +60, -60.
    vol(&d, 8000. - 30. * PI);
}
/// Bodies to Mirror, with no features.
#[test] fn mirror_bodies() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, rect(5., -10., 25., 10.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let m = body_mark(&build(&d), 0);
    d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![m], more: Default::default() });
    let o = build(&d);
    assert_eq!(o.bodies.len(), 2);
    vol(&d, 8000.);
}
/// Table Driven Pattern: holes at X Y points, by the part origin.
#[test] fn table_pattern() {
    let (mut d, _) = block(); let c = cut_hole(&mut d, -15., 0., 1.);
    let t = mendy_document::extra::Extra::TablePattern { features: vec![c], bodies: vec![], coords: None, points: vec![[-5., 0.], [5., 5.], [15., -5.]] };
    d.add_feature(FeatureKind::Extra(t));
    let o = build(&d);
    vol(&d, 8000. - 40. * PI);
    let at = |x: f64, y: f64| o.faces.iter().filter_map(|f| f.axis).any(|(p, _)| (p.x - x).abs() < 1e-6 && (p.y - y).abs() < 1e-6);
    assert!(at(5., 5.) && at(15., -5.) && at(-5., 0.));
}
/// Variable Pattern: each instance the seed with its own dimensions.
#[test] fn variable_pattern() {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(30., 0.));
    let circle = s.add_entity(EntityKind::Circle { center: c, radius: 2. }, false);
    s.add_constraint(Constraint::HorizontalPoints(ORIGIN, c), DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: ORIGIN, b: c, value: 30., orient: DistOrient::Aligned }, DVec2::ZERO);
    s.add_constraint(Constraint::Diameter { e: circle, value: 4. }, DVec2::ZERO);
    s.solve();
    let mut d = Document::new("t");
    let sk = sketch(&mut d, s, PlaneRef::Std(StdPlane::Front));
    let ex = d.add_feature(FeatureKind::Extrude { sketch: sk, cut: false, params: Default::default() });
    let dims = vec![mendy_document::equation::DimKey { feature: sk, index: 1 }, mendy_document::equation::DimKey { feature: sk, index: 2 }, mendy_document::equation::DimKey { feature: ex, index: 1 }];
    d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::VariablePattern { features: vec![ex], dims, rows: vec![vec![50., 6., 10.], vec![70., 8., 5.]] }));
    let o = build(&d);
    assert_eq!(o.bodies.len(), 3);
    vol(&d, PI * (4. * 10. + 9. * 10. + 16. * 5.));
}
fn face(x: f64, y: f64, z: f64, n: DVec3) -> FaceRef { FaceRef { point: DVec3::new(x, y, z), normal: n, radius: 0. } }
/// Face Fillet: where the top meets one side, as a fillet of that edge.
#[test] fn face_fillet() {
    let (mut d, _) = block();
    let more = FilletMore { kind: FilletKind::Face, faces2: vec![face(0., 10., 5., DVec3::Y)], ..Default::default() };
    d.add_feature(FeatureKind::Fillet { radius: 2., edges: vec![], faces: vec![top()], more });
    vol(&d, 8000. - (4. - PI) * 40.);
}
/// Full Round: a rib 4 wide gets a half round top of radius 2.
#[test] fn full_round_fillet() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, rect(-20., -2., 20., 2.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let more = FilletMore { kind: FilletKind::FullRound, faces2: vec![face(0., 2., 5., DVec3::Y)], center: vec![face(0., 0., 10., DVec3::Z)], ..Default::default() };
    d.add_feature(FeatureKind::Fillet { radius: 1., edges: vec![], faces: vec![face(0., -2., 5., -DVec3::Y)], more });
    let v = build(&d).volume;
    assert!((v - 40. * (32. + 2. * PI)).abs() < 0.5, "volume {v}");
}
/// Cavity: the design body, 10 % larger, out of the mold; the design stays.
#[test] fn cavity() {
    let (mut d, _) = block();
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 2., flip: false });
    let s = sketch(&mut d, circle(0., 0., 3.), PlaneRef::Feature(plane));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 5., merge: false, ..Default::default() } });
    let o = build(&d);
    assert_eq!(o.bodies.len(), 2);
    let big = (0..2).max_by(|a, b| o.bodies[*a].volume.total_cmp(&o.bodies[*b].volume)).unwrap();
    let (mold, design) = (body_mark(&o, big), body_mark(&o, 1 - big));
    d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::Cavity { target: Some(mold), tools: vec![design], scale_pct: 10., about_center: true }));
    vol(&d, 8000. - 45. * PI * 1.331 + 45. * PI);
}
fn line_sketch(d: &mut Document, a: (f64, f64), b: (f64, f64)) -> FeatureId {
    let mut s = Sketch::new();
    let (p, q) = (s.add_point(DVec2::new(a.0, a.1)), s.add_point(DVec2::new(b.0, b.1)));
    s.add_line(p, q, false);
    sketch(d, s, PlaneRef::Std(StdPlane::Front))
}
/// A round bar swept along a path of 30.
fn swept_on(d: &mut Document, path: FeatureId) {
    let prof = sketch(d, circle(0., 0., 1.), PlaneRef::Std(StdPlane::Right));
    d.add_feature(FeatureKind::Sweep { profile: prof, path, cut: false, more: Default::default() });
    let v = build(d).volume;
    assert!((v - 30. * PI).abs() < 0.05, "volume {v}");
}
#[test] fn curve_through_reference_points() {
    use mendy_document::extra::{Extra, PointRef};
    let mut d = Document::new("t");
    let c = d.add_feature(FeatureKind::Extra(Extra::CurveRefs { points: vec![PointRef::Origin, PointRef::At(DVec3::new(30., 0., 0.))], closed: false }));
    swept_on(&mut d, c);
}
/// Composite Curve from two sketches, one drawn the other way.
#[test] fn composite_curve() {
    let mut d = Document::new("t");
    let a = line_sketch(&mut d, (0., 0.), (15., 0.));
    let b = line_sketch(&mut d, (30., 0.), (15., 0.));
    let c = d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::Composite { curves: vec![a, b], edges: vec![] }));
    swept_on(&mut d, c);
}
/// Boundary Boss: from a circle of 10 to one of 5, 30 up: a frustum.
#[test] fn boundary_boss() {
    let mut d = Document::new("t");
    let a = sketch(&mut d, circle(0., 0., 10.), PlaneRef::Std(StdPlane::Front));
    let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 30., flip: false });
    let b = sketch(&mut d, circle(0., 0., 5.), PlaneRef::Feature(p));
    d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::Boundary { one: vec![a, b], two: vec![], cut: false }));
    let v = build(&d).volume;
    assert!((v - PI * 30. / 3. * (100. + 50. + 25.)).abs() < 1., "volume {v}");
}
/// Intersect: two bodies make three regions; the shared one left out.
#[test] fn intersect_regions() {
    use mendy_document::extra::Extra;
    let (mut d, _) = block();
    let s = sketch(&mut d, rect(0., -5., 30., 5.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { merge: false, ..Default::default() } });
    let o = build(&d);
    let picks = vec![body_mark(&o, 0), body_mark(&o, 1)];
    let x = d.add_feature(FeatureKind::Extra(Extra::Intersect { picks: picks.clone(), planes: vec![], exclude: vec![], merge: true, consume: true }));
    vol(&d, 9000.);
    if let Some(FeatureKind::Extra(Extra::Intersect { exclude, .. })) = d.get_mut(x).map(|f| &mut f.kind) { exclude.push(0); }
    vol(&d, 7000.);
    // A body and a plane: two halves, one kept.
    let (mut d, _) = block();
    let a = body_mark(&build(&d), 0);
    d.add_feature(FeatureKind::Extra(Extra::Intersect { picks: vec![a], planes: vec![PlaneRef::Std(StdPlane::Right)], exclude: vec![1], merge: true, consume: true }));
    vol(&d, 4000.);
}
/// Insert Part, moved; Mirror Part, about the Right plane.
#[test] fn insert_and_mirror_part() {
    use mendy_document::extra::Extra;
    let mut src = Document::new("src");
    let s = sketch(&mut src, rect(5., 0., 25., 10.), PlaneRef::Std(StdPlane::Front));
    src.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let part = std::sync::Arc::new(src);
    for (mirror, at, lo_x) in [(None, DVec3::new(100., 0., 0.), 105.), (Some([DVec3::ZERO, DVec3::X]), DVec3::ZERO, -25.)] {
        let mut d = Document::new("t");
        d.add_feature(FeatureKind::Extra(Extra::InsertPart { part: part.clone(), path: None, at, angles_deg: DVec3::ZERO, mirror, surfaces: true }));
        let o = build(&d);
        assert!((o.volume - 2000.).abs() < 1e-3, "volume {}", o.volume);
        let (lo, _) = o.bbox.unwrap();
        assert!((lo.x - lo_x).abs() < 1e-3, "{lo:?}");
    }
}
/// Weld Bead: a wall standing on a plate, as separate bodies, welded where
/// one side of the wall meets the top of the plate.
#[test] fn weld_bead() {
    let (mut d, _) = block();
    let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 10., flip: false });
    let s = sketch(&mut d, rect(-20., -10., -15., 10.), PlaneRef::Feature(p));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 20., merge: false, ..Default::default() } });
    let wall = face(-15., 0., 20., DVec3::X);
    d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::WeldBead { faces1: vec![wall], faces2: vec![top()], size: 4. }));
    let o = build(&d);
    assert_eq!(o.bodies.len(), 3);
    assert!((o.volume - (8000. + 2000. + 8. * 20.)).abs() < 1e-3, "volume {}", o.volume);
}

/// Vary sketch, Geometry pattern, Instances to Vary; Mirror about two planes.
#[test]
fn pattern_and_mirror_options() {
    use mendy_document::equation::DimKey;
    let build = |d: &Document| { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o };
    let vol = |d: &Document| build(d).bodies.iter().map(|b| b.volume).sum::<f64>();
    let pt = |s: &mut Sketch, x: f64, y: f64| s.add_point(DVec2::new(x, y));
    let boss = |d: &mut Document, s: Sketch, params: ExtrudeParams| {
        let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        (sketch, d.add_feature(FeatureKind::Extrude { sketch, cut: false, params }))
    };
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let mut s = Sketch::new();
        let p = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|q| s.add_point(DVec2::new(q.0, q.1)));
        (0..4).for_each(|i| { s.add_line(p[i], p[(i + 1) % 4], false); });
        s
    };
    let line = |d: &mut Document, features, spacing, count, more| d.add_feature(FeatureKind::LinearPattern { features, dir: AxisRef::Std(StdAxis::X), reverse: false, spacing, count, dir2: None, more });

    // Instances to Vary: 5 x 5 posts, 10 high, each 2 higher than the last,
    // the gaps growing by 5: at 0, 10, 25 and 45.
    let mut d = Document::new("t");
    let (_, e) = boss(&mut d, rect(0., 0., 5., 5.), ExtrudeParams { depth: 10., ..Default::default() });
    let p = line(&mut d, vec![e], 10., 4, PatternMore { grow: [5., 0.], dims: vec![(DimKey { feature: e, index: 1 }, [2., 0.])], ..PatternMore::new() });
    let o = build(&d);
    let mut b: Vec<(f64, f64)> = o.bodies.iter().map(|b| (b.center.x, b.volume)).collect();
    b.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (got, want) in b.iter().zip([(2.5, 250.), (12.5, 300.), (27.5, 350.), (47.5, 400.)]) {
        assert!((got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6, "{b:?}");
    }
    assert_eq!(b.len(), 4);
    // The gaps alone: plain copies.
    if let FeatureKind::LinearPattern { more, .. } = &mut d.get_mut(p).unwrap().kind { more.dims.clear(); }
    assert!((vol(&d) - 1000.).abs() < 1e-6);

    // Vary sketch: a post between x = 0 and a corner held on a sloping line;
    // as its width grows by 10, so does its height by half as much.
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let (o0, a, b1, c) = (ORIGIN, pt(&mut s, 10., 0.), pt(&mut s, 10., 5.), pt(&mut s, 0., 5.));
    let lines = [(o0, a), (a, b1), (b1, c), (c, o0)].map(|(p, q)| s.add_line(p, q, false));
    let far = pt(&mut s, 100., 50.);
    let slope = s.add_line(o0, far, true);
    s.add_constraint(Constraint::Horizontal(lines[0]), DVec2::ZERO);
    s.add_constraint(Constraint::Vertical(lines[1]), DVec2::ZERO);
    s.add_constraint(Constraint::Horizontal(lines[2]), DVec2::ZERO);
    s.add_constraint(Constraint::Vertical(lines[3]), DVec2::ZERO);
    s.add_constraint(Constraint::FixPoint(far, DVec2::new(100., 50.)), DVec2::ZERO);
    s.add_constraint(Constraint::PointOnLine(b1, slope), DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: o0, b: a, value: 10., orient: DistOrient::Horizontal }, DVec2::new(5., -5.));
    assert!(s.solve());
    let (sk, e) = boss(&mut d, s, ExtrudeParams { depth: 10., merge: false, ..Default::default() });
    line(&mut d, vec![e], 10., 3, PatternMore { vary: Some(DimKey { feature: sk, index: 1 }), ..PatternMore::new() });
    let mut v: Vec<f64> = build(&d).bodies.iter().map(|b| b.volume).collect();
    v.sort_by(f64::total_cmp);
    for (got, want) in v.iter().zip([500., 2000., 4500.]) {
        assert!((got - want).abs() < 1e-3, "{v:?}");
    }

    // Geometry pattern: a post, 4 x 4, that ends at a plane at 45 degrees.
    // Off, the next one, 10 further, ends there as well, 10 higher; on, it is
    // as the first.
    for (solve, want) in [(false, 2. * 16. * 12.), (true, 16. * (12. + 22.))] {
        let mut d = Document::new("t");
        let slope = d.add_feature(FeatureKind::Extra(mendy_document::extra::Extra::PlaneAngle { base: Some(PlaneRef::Std(StdPlane::Front)), axis: Some(AxisRef::Std(StdAxis::Y)), angle_deg: -45. }));
        let (_, e) = boss(&mut d, rect(10., 3., 4., 4.), ExtrudeParams { end: EndCondition::UpToSurface, up_to: Some(UpTo::Surface(PlaneRef::Feature(slope))), merge: false, ..Default::default() });
        line(&mut d, vec![e], 10., 2, PatternMore { solve, ..PatternMore::new() });
        let v = vol(&d);
        assert!((v - want).abs() < 1e-3, "solve {solve}: {v}, not {want}");
    }

    // Mirror about two planes: a post in one quarter, then in all four; the
    // seed only, in three.
    for (seed_only, n) in [(false, 4), (true, 3)] {
        let mut d = Document::new("t");
        let (_, e) = boss(&mut d, rect(10., 10., 5., 5.), ExtrudeParams { depth: 10., ..Default::default() });
        d.add_feature(FeatureKind::Mirror { features: vec![e], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: MirrorMore { second: Some(PlaneRef::Std(StdPlane::Top)), seed_only, ..Default::default() } });
        let o = build(&d);
        assert_eq!(o.bodies.len(), n);
        assert!((o.bodies.iter().map(|b| b.volume).sum::<f64>() - n as f64 * 250.).abs() < 1e-6);
    }
}

/// Extrude, sweep, shell and rib options.
#[test]
fn more_end_conditions_and_walls() {
    use mendy_document::extra::{Extra, RibHow, RibSide};
    let errors = |d: &Document| Kernel::new().rebuild(d, None).errors;
    let vol = |d: &Document| { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o.bodies.iter().map(|b| b.volume).sum::<f64>() };
    let std = PlaneRef::Std;
    let boss = |d: &mut Document, s: Sketch, cut: bool, params: ExtrudeParams| {
        let sketch = d.add_feature(FeatureKind::Sketch { plane: std(StdPlane::Front), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch, cut, params })
    };
    let near = |got: f64, want: f64, by: f64| assert!((got - want).abs() < by, "{got}, not {want}");
    // Two slabs, 40 x 20 x 5, from z = 20 and from z = 40.
    let slabs = || {
        let mut d = Document::new("t");
        for z in [20., 40.] {
            boss(&mut d, rect(0., 0., 40., 20.), false, ExtrudeParams { depth: 5., start_offset: z, ..Default::default() });
        }
        d
    };
    let both = 2. * 40. * 20. * 5.;
    // Up To Next: a post from the sketch to the first slab.
    let mut d = slabs();
    boss(&mut d, rect(5., 5., 9., 9.), false, ExtrudeParams { end: EndCondition::UpToNext, ..Default::default() });
    near(vol(&d), both + 16. * 20., 1e-6);
    // One that is wider than the slab is not stopped by it.
    let mut d = slabs();
    let wide = boss(&mut d, rect(30., 5., 50., 9.), false, ExtrudeParams { end: EndCondition::UpToNext, ..Default::default() });
    assert!(errors(&d)[&wide].contains("do not stop all"));
    // As a cut: through the first slab only.
    let mut d = slabs();
    boss(&mut d, rect(5., 5., 9., 9.), true, ExtrudeParams { end: EndCondition::UpToNext, reverse: true, ..Default::default() });
    near(vol(&d), both - 16. * 5., 1e-6);
    // Up To Body: past the first, to the second.
    let mut d = slabs();
    let m = Kernel::new().rebuild(&d, None).bodies.iter().find(|b| b.center.z > 40.).map(|b| BodyMark { center: b.center, volume: b.volume, surface: false }).unwrap();
    boss(&mut d, rect(5., 5., 9., 9.), false, ExtrudeParams { end: EndCondition::UpToBody, up_to: Some(UpTo::Body(m)), merge: false, ..Default::default() });
    near(vol(&d), both + 16. * 40., 1e-6);
    // Through All - Both, from the middle.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 40., 20.), false, ExtrudeParams { end: EndCondition::MidPlane, depth: 30., ..Default::default() });
    boss(&mut d, rect(5., 5., 9., 9.), true, ExtrudeParams { end: EndCondition::ThroughAllBoth, ..Default::default() });
    near(vol(&d), 40. * 20. * 30. - 16. * 30., 1e-6);
    // From a face, 5 up, by 7; and Direction 2 back down to the Front plane.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 40., 20.), false, ExtrudeParams { depth: 5., ..Default::default() });
    let top = UpTo::Surface(PlaneRef::Face(FaceRef { point: DVec3::new(20., 10., 5.), normal: DVec3::Z, radius: 0. }));
    boss(&mut d, rect(50., 0., 54., 4.), false, ExtrudeParams { depth: 7., from: Some(top), ..Default::default() });
    near(vol(&d), 4000. + 16. * 7., 1e-6);
    boss(&mut d, rect(60., 0., 64., 4.), false, ExtrudeParams { depth: 7., from: Some(top), dir2: Some((EndCondition::UpToSurface, 0.)), up_to2: Some(UpTo::Surface(std(StdPlane::Front))), ..Default::default() });
    near(vol(&d), 4000. + 16. * 7. + 16. * 12., 1e-6);
    // Cap ends: a box 20 x 20 x 10 with walls 2 inward and lids of 1.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 20., 20.), false, ExtrudeParams { depth: 10., thin: Some(Thin { thickness: 2., mid_plane: false, reverse: true }), cap: Some(1.), ..Default::default() });
    near(vol(&d), 20. * 20. * 10. - 16. * 16. * 8., 1e-6);

    // Multi-thickness: a box 40 x 20 x 10 open at the top, walls 1, floor 3,
    // the wall at x = 0 of 2.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 40., 20.), false, ExtrudeParams { depth: 10., ..Default::default() });
    let face = |p: DVec3, n: DVec3| FaceRef { point: p, normal: n, radius: 0. };
    let shell = |thick, outward| FeatureKind::Shell { thickness: 1., faces: vec![face(DVec3::new(20., 10., 10.), DVec3::Z)], outward, thick };
    let walls = vec![(face(DVec3::new(20., 10., 0.), -DVec3::Z), 3.), (face(DVec3::new(0., 10., 5.), -DVec3::X), 2.)];
    let mut e = d.clone();
    e.add_feature(shell(walls.clone(), false));
    near(vol(&e), 8000. - 37. * 18. * 7., 1e-6);

    // Ribs: a floor and a wall, a slanting line between them, 4 thick, on
    // either side of the sketch.
    let mut centers = vec![];
    for side in [RibSide::First, RibSide::Both, RibSide::Second] {
        let mut d = Document::new("t");
        boss(&mut d, rect(0., 0., 40., 5.), false, ExtrudeParams { end: EndCondition::MidPlane, depth: 30., ..Default::default() });
        boss(&mut d, rect(0., 0., 5., 40.), false, ExtrudeParams { end: EndCondition::MidPlane, depth: 30., ..Default::default() });
        let bare = vol(&d);
        let mut s = Sketch::new();
        let (p, q) = (s.add_point(DVec2::new(25., 5.)), s.add_point(DVec2::new(5., 25.)));
        s.add_line(p, q, false);
        let sketch = d.add_feature(FeatureKind::Sketch { plane: std(StdPlane::Front), sketch: s });
        let r = d.add_feature(FeatureKind::Extra(Extra::Rib { sketch, thickness: 4., flip: false, how: RibHow { side, normal: false } }));
        if errors(&d).contains_key(&r) {
            if let FeatureKind::Extra(Extra::Rib { flip, .. }) = &mut d.get_mut(r).unwrap().kind { *flip = true; }
        }
        near(vol(&d), bare + 20. * 20. / 2. * 4., 1e-6);
        centers.push(Kernel::new().rebuild(&d, None).bodies[0].center.z);
    }
    assert!(centers[0] * centers[2] < 0. && centers[1].abs() < 1e-9, "{centers:?}");
    // Normal to sketch: over a tray, a wall down to its floor.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 40., 20.), false, ExtrudeParams { depth: 10., ..Default::default() });
    d.add_feature(shell(vec![], false));
    let bare = vol(&d);
    let plane = d.add_feature(FeatureKind::RefPlane { base: std(StdPlane::Front), offset: 8., flip: false });
    let mut s = Sketch::new();
    let (p, q) = (s.add_point(DVec2::new(20., 0.5)), s.add_point(DVec2::new(20., 19.5)));
    s.add_line(p, q, false);
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: s });
    d.add_feature(FeatureKind::Extra(Extra::Rib { sketch, thickness: 2., flip: false, how: RibHow { side: RibSide::Both, normal: true } }));
    near(vol(&d), bare + 2. * 18. * 7., 1e-6);
}

/// Sweep: Circular Profile, thin, Keep Normal Constant, twist, guide curves.
#[test]
fn sweep_options() {
    let sk = |d: &mut Document, plane, s: Sketch| d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(plane), sketch: s });
    let line = |pts: &[(f64, f64)]| {
        let mut s = Sketch::new();
        let p: Vec<_> = pts.iter().map(|q| s.add_point(DVec2::new(q.0, q.1))).collect();
        p.windows(2).for_each(|w| { s.add_line(w[0], w[1], false); });
        s
    };
    let arc = |r: f64| {
        let mut s = Sketch::new();
        let (c, a, b) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(r, 0.)), s.add_point(DVec2::new(0., r)));
        s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
        s
    };
    let vol = |d: &Document| { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o.bodies.iter().map(|b| b.volume).sum::<f64>() };
    let near = |got: f64, want: f64, part: f64| assert!((got / want - 1.).abs() < part, "{got}, not {want}");
    let none = FeatureId(0);
    // A pipe of diameter 4 along a quarter of a circle of 30, and its wall.
    let mut d = Document::new("t");
    let path = sk(&mut d, StdPlane::Front, arc(30.));
    let s = d.add_feature(FeatureKind::Sweep { profile: none, path, cut: false, more: SweepMore { circle: Some(4.), ..Default::default() } });
    let long = PI * 15.;
    near(vol(&d), PI * 4. * long, 1e-3);
    if let FeatureKind::Sweep { more, .. } = &mut d.get_mut(s).unwrap().kind { more.thin = Some(Thin { thickness: 0.5, mid_plane: false, reverse: false }); }
    near(vol(&d), PI * (4. - 2.25) * long, 1e-3);
    // Keep Normal Constant: a square moved along a slanting line stays level,
    // so it is as tall as the line climbs.
    let mut d = Document::new("t");
    let profile = sk(&mut d, StdPlane::Front, rect(-2., -2., 2., 2.));
    let path = sk(&mut d, StdPlane::Right, line(&[(0., 0.), (-20., 20.)]));
    d.add_feature(FeatureKind::Sweep { profile, path, cut: false, more: SweepMore { keep_normal: true, ..Default::default() } });
    near(vol(&d), 16. * 20., 1e-6);
    // Twisted a quarter turn along 40: as much volume, but it turns: the
    // corners reach 2√2 to the sides halfway up.
    let mut d = Document::new("t");
    let profile = sk(&mut d, StdPlane::Front, rect(-2., -2., 2., 2.));
    let path = sk(&mut d, StdPlane::Right, line(&[(0., 0.), (-40., 0.)]));
    d.add_feature(FeatureKind::Sweep { profile, path, cut: false, more: SweepMore { twist_deg: 90., ..Default::default() } });
    near(vol(&d), 16. * 40., 2e-3);
    let o = Kernel::new().rebuild(&d, None);
    let wide = o.edges.iter().flat_map(|e| &e.points).map(|p| p.x.abs()).fold(0., f64::max);
    assert!((wide - 8f64.sqrt()).abs() < 0.02, "{wide}");
    // A guide that leans away: a circle of 5 that is one of 10 after 40.
    let mut d = Document::new("t");
    let profile = sk(&mut d, StdPlane::Front, circle(0., 0., 5.));
    let path = sk(&mut d, StdPlane::Right, line(&[(0., 0.), (-40., 0.)]));
    let guide = sk(&mut d, StdPlane::Right, line(&[(0., 5.), (-40., 10.)]));
    d.add_feature(FeatureKind::Sweep { profile, path, cut: false, more: SweepMore { guides: vec![guide], ..Default::default() } });
    near(vol(&d), PI * 40. / 3. * (25. + 50. + 100.), 1e-3);
}

/// Triangles for toolpaths: closed, and within the asked distance of the
/// true shape, however big it is.
#[test]
fn triangles_as_fine_as_asked() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, circle(0., 0., 40.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, params: ExtrudeParams { depth: 10., ..Default::default() }, cut: false });
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    for off in [0.1, 0.01] {
        let t = k.mesh_fine(&[0], off).unwrap();
        let volume: f64 = t.iter().map(|(t, _)| t[0].dot(t[1].cross(t[2])) / 6.).sum();
        let want = PI * 1600. * 10.;
        assert!(volume < want + 1e-6 && want - volume < 2. * PI * 40. * 10. * off, "{off}: {volume} of {want}");
        let mut round = 0;
        for (t, id) in &t {
            assert!(o.faces.iter().any(|f| f.id == *id));
            // The flat ends are exact, however their triangles lie.
            if (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero().z.abs() > 0.5 {
                continue;
            }
            round += 1;
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let m = (a + b) / 2.;
                let on_rim = [a, b].iter().all(|p| (p.truncate().length() - 40.).abs() < 1e-6) && a.truncate().distance(b.truncate()) < 20.;
                assert!(!on_rim || 40. - m.truncate().length() < off * 1.01, "{off}: {}", 40. - m.truncate().length());
            }
        }
        assert!(round > 20, "{round}");
    }
    assert!(k.mesh_fine(&[], 0.1).unwrap().is_empty());
}

/// Issue 39: a disc on another, drawn on its face or the other way from the
/// same plane, in the middle or not: they are one body, and the round at the
/// foot of the upper one fills the corner in; it does not cut into its rim.
#[test] fn a_fillet_at_the_foot_of_a_disc_on_a_disc() {
    for (x, reverse, how) in [(0., false, "middle, on the face"), (12., false, "aside, on the face"), (0., true, "middle, from the plane"), (12., true, "aside, from the plane")] {
        let mut d = Document::new("t");
        let s = sketch(&mut d, circle(0., 0., 40.), PlaneRef::Std(StdPlane::Front));
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
        let (on, z) = if reverse { (PlaneRef::Std(StdPlane::Front), 0.) } else { (PlaneRef::Face(top()), 10.) };
        let s = sketch(&mut d, circle(x, 0., 18.), on);
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { reverse, ..Default::default() } });
        let was = build(&d);
        assert_eq!(was.bodies.len(), 1, "{how}");
        let mut at = was.edges.iter().filter(|e| e.points.iter().all(|p| (p.z - z).abs() < 1e-6 && (p.truncate().distance(DVec2::new(x, 0.)) - 18.).abs() < 1e-3));
        let e = at.next().expect(how);
        assert!(at.next().is_none(), "{how}");
        let r = 3.;
        d.add_feature(FeatureKind::Fillet { radius: r, edges: vec![e.edge_ref()], faces: vec![], more: Default::default() });
        // (By Pappus: the square of the corner less the quarter disc in it.)
        let fill = 2. * PI * (r * r * (18. + r / 2.) - PI * r * r / 4. * (18. + r - 4. * r / (3. * PI)));
        vol(&d, was.volume + fill);
    }
}

/// The triangles of extruded splines keep to them: from one end to the other,
/// not in fans round a point in the middle, which cut the curve off and let
/// what is behind a thin wall show through.
#[test]
fn the_mesh_of_an_extruded_spline_keeps_to_it() {
    // How far the plane of a triangle is turned from the surface at its corners, at most.
    let turned = |o: &BuildOutput| {
        let at = |v: &[[f32; 3]], i: u32| glam::Vec3::from(v[i as usize]).as_dvec3();
        let tris = o.mesh.indices.chunks(3).filter_map(|t| {
            let [p, q, r] = [0, 1, 2].map(|k| at(&o.mesh.positions, t[k]));
            let n = (q - p).cross(r - p);
            let long = (q - p).length_squared().max((r - p).length_squared()).max((r - q).length_squared());
            (n.length() > 1e-3 * long).then(|| t.iter().map(|i| n.normalize().dot(at(&o.mesh.normals, *i)).clamp(-1.0, 1.0).acos()).fold(0.0, f64::max))
        });
        tris.fold(0.0, f64::max)
    };
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let ids: Vec<_> = [(30., 0.), (12., 14.), (0., 34.), (-20., 18.), (-28., -6.), (-4., -14.), (16., -24.)].iter().map(|(x, y)| s.add_point(DVec2::new(*x, *y))).collect();
    s.add_spline(ids, true, false);
    let s = sketch(&mut d, s, PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 40., ..Default::default() } });
    let o = build(&d);
    assert!(turned(&o) < 0.25, "{}", turned(&o));
    // With a hole through its side.
    let hole = sketch(&mut d, circle(0., 20., 5.), PlaneRef::Std(StdPlane::Right));
    d.add_feature(FeatureKind::Extrude { sketch: hole, cut: true, params: ExtrudeParams { depth: 100., end: EndCondition::MidPlane, ..Default::default() } });
    let o = build(&d);
    assert!(turned(&o) < 0.25, "{}", turned(&o));
}

/// Lettering: a body a tenth of a millimetre proud of an arm with a waist.
/// The triangles of the arm, which cut its hollow short, stay under it.
#[test]
fn thin_bodies_show_on_round_ones() {
    let mut d = Document::new("arm");
    let (deep, half) = (1878.0f64, 150.0f64);
    let mid = 34.0 + deep;
    // Right of the waist, from y0 to y1, `out` from the arm's own line.
    let at = |y: f64, out: f64| DVec2::new(mid - ((deep - out).powi(2) - (y - half).powi(2)).sqrt(), y);
    let arc = |s: &mut Sketch, a: DVec2, b: DVec2| -> [PointId; 2] {
        let (c, a, b) = (s.add_point(DVec2::new(mid, half)), s.add_point(a), s.add_point(b));
        // (Counterclockwise from its start: down along the left of the circle.)
        s.add_entity(EntityKind::Arc { center: c, start: b, end: a }, false);
        [a, b]
    };
    let mut s = Sketch::new();
    let [a, b] = arc(&mut s, at(0.0, 0.0), at(300.0, 0.0));
    let (o, t) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(0.0, 300.0)));
    s.add_line(o, a, false);
    s.add_line(b, t, false);
    s.add_line(t, o, false);
    let mut turn = |s: Sketch, angle_deg: f64| {
        let sketch = sketch(&mut d, s, PlaneRef::Std(StdPlane::Front));
        d.add_feature(FeatureKind::Revolve { sketch, cut: false, angle_deg, axis: None, reverse: false, mid_plane: true, edge_axis: Some(AxisRef::Std(StdAxis::Y)), more: Default::default() });
    };
    turn(s, 360.0);
    let mut s = Sketch::new();
    let [a, b] = arc(&mut s, at(60.0, 0.02), at(100.0, 0.02));
    let [e, f] = arc(&mut s, at(60.0, 0.12), at(100.0, 0.12));
    s.add_line(a, e, false);
    s.add_line(b, f, false);
    turn(s, 30.0);
    let o = build(&d);
    assert_eq!(o.bodies.len(), 2);
    // How far out each reaches, seen from the axis.
    let reach = |body: usize, y: f64, turn: f64| -> f64 {
        let (from, dir) = (DVec3::new(0.0, y, 0.0), DVec3::new(turn.cos(), 0.0, turn.sin()));
        let p = |i: u32| DVec3::from(o.mesh.positions[i as usize].map(f64::from));
        let mut far = 0.0f64;
        for (t, f) in o.mesh.indices.chunks_exact(3).zip(&o.mesh.tri_face) {
            if o.faces[*f].solid != body {
                continue;
            }
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let (u, v) = (b - a, c - a);
            let h = dir.cross(v);
            let k = u.dot(h);
            if k.abs() < 1e-12 {
                continue;
            }
            let (s, q) = (from - a, (from - a).cross(u));
            let (x, y) = (s.dot(h) / k, dir.dot(q) / k);
            if x >= -1e-9 && y >= -1e-9 && x + y <= 1.0 + 1e-9 {
                far = far.max(v.dot(q) / k);
            }
        }
        far
    };
    let small = usize::from(o.bodies[0].volume > o.bodies[1].volume);
    let mut least = f64::INFINITY;
    for i in 1..40 {
        for j in -6..=6 {
            let (y, t) = (60.0 + i as f64, j as f64 * 0.035);
            least = least.min(reach(small, y, t) - reach(1 - small, y, t));
        }
    }
    assert!(least > 0.03, "the arm comes within {least} of the lettering");
    assert!(o.mesh.indices.len() / 3 < 60_000, "{} triangles", o.mesh.indices.len() / 3);
    println!("{least} {} triangles", o.mesh.indices.len() / 3);
}

/// Lengths are those of the curves, not of the points they are drawn with.
#[test]
fn edges_know_their_length() {
    let mut d = Document::new("t");
    let s = sketch(&mut d, circle(0., 0., 50.), PlaneRef::Std(StdPlane::Front));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let o = build(&d);
    let round: Vec<f64> = o.edges.iter().map(|e| e.length()).collect();
    assert_eq!(round.len(), 2);
    assert!(round.iter().all(|l| (l - 100. * PI).abs() < 1e-6), "{round:?}");
    let (b, _) = block();
    let o = build(&b);
    let mut l: Vec<f64> = o.edges.iter().map(|e| e.length()).collect();
    l.sort_by(f64::total_cmp);
    assert!(l.iter().zip([[10.; 4], [20.; 4], [40.; 4]].concat()).all(|(a, b)| (a - b).abs() < 1e-9), "{l:?}");
}

/// Another Image Quality: every body is meshed with it, finer or coarser, and
/// not only the first.
#[test]
fn every_body_follows_the_quality() {
    let mut d = Document::new("t");
    for x in [0., 100., 200.] {
        let s = sketch(&mut d, circle(x, 0., 40.), PlaneRef::Std(StdPlane::Front));
        d.add_feature(FeatureKind::Extrude { sketch: s, params: ExtrudeParams { depth: 10., ..Default::default() }, cut: false });
    }
    let mut k = Kernel::new();
    let mut of = |q: u8| -> Vec<usize> {
        mendy_kernel::set_image_quality(q);
        let o = k.rebuild(&d, None);
        (0..3).map(|b| o.mesh.tri_face.iter().filter(|f| o.faces[**f].solid == b).count()).collect()
    };
    let (high, low, medium) = (of(2), of(0), of(1));
    for b in 0..3 {
        assert!(low[b] < medium[b] && medium[b] < high[b], "{low:?} {medium:?} {high:?}");
    }
    assert_eq!(of(0), low);
    of(1);
}
