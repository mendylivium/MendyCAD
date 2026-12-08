use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::Kernel;
use std::f64::consts::PI;

fn extruded(s: Sketch) -> Document {
    let mut d = Document::new("t");
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: Default::default() });
    d
}
fn slot() -> Sketch {
    let mut s = Sketch::new();
    let b = s.add_point(DVec2::new(20., 0.));
    let top = s.add_slot(ORIGIN, b, 5.);
    s.add_constraint(Constraint::Horizontal(top), DVec2::ZERO);
    assert!(s.solve());
    s
}
#[test] fn slot_shape_and_freedom() {
    let s = slot();
    // length and radius remain
    assert_eq!((s.state(), s.report.dof), (DefinitionState::UnderDefined, 2), "{:?}", s.report);
    let o = Kernel::new().rebuild(&extruded(s), None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!((o.volume - 10. * (200. + 25. * PI)).abs() < 0.01, "{}", o.volume);
}
#[test] fn copies_and_move() {
    for (copy, count, n) in [(true, 1, 2), (true, 3, 4), (false, 1, 1)] {
        let mut d = extruded(slot());
        let o = Kernel::new().rebuild(&d, None);
        let b = o.bodies[0];
        d.add_feature(FeatureKind::CopyBody { bodies: vec![BodyMark { center: b.center, volume: b.volume, surface: false }], copy, count, delta: DVec3::new(0., 50., 0.), origin: DVec3::ZERO, angles_deg: DVec3::ZERO });
        let p = Kernel::new().rebuild(&d, None);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert_eq!(p.solid_count, n);
        assert!((p.volume - n as f64 * o.volume).abs() < 0.01);
        let far = p.bodies.iter().map(|x| x.center.y).fold(0., f64::max);
        assert!((far - b.center.y - 50. * count as f64).abs() < 1e-6);
    }
}
#[test] fn touching_copies_stay_separate() {
    let mut d = extruded(slot());
    let b = Kernel::new().rebuild(&d, None).bodies[0];
    d.add_feature(FeatureKind::CopyBody { bodies: vec![BodyMark { center: b.center, volume: b.volume, surface: false }], copy: true, count: 1, delta: DVec3::new(0., 10., 0.), origin: DVec3::ZERO, angles_deg: DVec3::ZERO });
    assert_eq!(Kernel::new().rebuild(&d, None).solid_count, 2);
}
#[test] fn splines_extrude() {
    // open spline closed by a line
    let mut s = Sketch::new();
    let p: Vec<_> = [(0., 0.), (10., 8.), (20., 8.), (30., 0.)].iter().map(|(x, y)| s.add_point(DVec2::new(*x, *y))).collect();
    s.add_spline(p.clone(), false, false);
    s.add_line(p[3], p[0], false);
    let area: f64 = profile::signed_area(&profile::loop_polygon(&profile::regions(&s)[0].outer));
    let o = Kernel::new().rebuild(&extruded(s), None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!((o.volume - 10. * area).abs() < 0.02 * o.volume);
    // closed, roughly a circle
    let mut s = Sketch::new();
    let p: Vec<_> = (0..8).map(|i| s.add_point(DVec2::from_angle(i as f64 * PI / 4.) * 10.)).collect();
    s.add_spline(p, true, false);
    let back = Document::from_json(&extruded(s).to_json()).unwrap();
    let o = Kernel::new().rebuild(&back, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!((o.volume - 1000. * PI).abs() < 0.02 * 1000. * PI, "{}", o.volume);
}
