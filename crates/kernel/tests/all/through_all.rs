//! Through All: how far it goes, and how much of it is shown.
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    s
}

fn circle(x: f64, y: f64, r: f64) -> Sketch {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(x, y));
    s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    s
}

fn extrude(d: &mut Document, s: Sketch, plane: PlaneRef, cut: bool, params: ExtrudeParams) -> FeatureId {
    let sketch = d.add_feature(FeatureKind::Sketch { plane, sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut, params })
}

/// 100 x 20 x 10, z = 0..10.
fn bar() -> Document {
    let mut d = Document::new("t");
    extrude(&mut d, rect(-50., -10., 50., 10.), PlaneRef::Std(StdPlane::Front), false, ExtrudeParams { depth: 10., ..Default::default() });
    d
}

fn top() -> PlaneRef {
    PlaneRef::Face(FaceRef { point: DVec3::new(0., 0., 10.), normal: DVec3::Z, radius: 0. })
}

fn through() -> ExtrudeParams {
    ExtrudeParams { end: EndCondition::ThroughAll, ..Default::default() }
}

#[track_caller]
fn build(d: &Document, want: f64) -> Kernel {
    let mut k = Kernel::new();
    let o = k.rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!((o.volume - want).abs() < 1e-2, "volume {}, expected {want}", o.volume);
    k
}

/// What is shown of a feature, from the least to the most along z.
fn shown(k: &Kernel, id: FeatureId) -> (f64, f64) {
    let m = k.tool_mesh(id).unwrap();
    m.positions.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[2] as f64), b.max(p[2] as f64)))
}

#[track_caller]
fn near((a, b): (f64, f64), x: f64, y: f64) {
    assert!(a <= x + 1e-3 && a > x - 1. && b >= y - 1e-3 && b < y + 1., "shown from {a} to {b}, the model from {x} to {y}");
}

#[test]
fn a_cut_is_shown_as_long_as_the_model() {
    let mut d = bar();
    let c = extrude(&mut d, circle(0., 0., 3.), top(), true, through());
    let k = build(&d, 20000. - 90. * PI);
    near(shown(&k, c), 0., 10.);
    assert!(k.tool_lines(c).iter().flatten().all(|p| p.z > -1. && p.z < 11.));
}

#[test]
fn both_ways_from_inside_the_model() {
    let mut d = bar();
    let c = extrude(&mut d, circle(0., 0., 3.), PlaneRef::Std(StdPlane::Front), true, ExtrudeParams { start_offset: 4., dir2: Some((EndCondition::ThroughAll, 0.)), ..through() });
    near(shown(&build(&d, 20000. - 90. * PI), c), 0., 10.);
}

#[test]
fn a_tapered_cut_that_closes_past_the_model() {
    let mut d = bar();
    // 10 degrees in from a radius of 3: closed 17 mm down.
    let c = extrude(&mut d, circle(0., 0., 3.), top(), true, ExtrudeParams { draft_deg: 10., ..through() });
    let r = 3. - 10. * 10f64.to_radians().tan();
    let k = build(&d, 20000. - PI * 10. / 3. * (9. + 3. * r + r * r));
    near(shown(&k, c), 0., 10.);
}

#[test]
fn a_boss_ends_flush_with_the_model() {
    let mut d = bar();
    // A post 35 high, then a wall beside it up to the same height.
    extrude(&mut d, rect(-50., -10., -40., 10.), top(), false, ExtrudeParams { depth: 25., ..Default::default() });
    let b = extrude(&mut d, rect(-40., -10., -20., 10.), top(), false, through());
    let k = build(&d, 20000. + 5000. + 10000.);
    let (a, z) = shown(&k, b);
    assert!((a - 10.).abs() < 1e-4 && (z - 35.).abs() < 1e-4, "{a} {z}");
}

#[test]
fn a_hole_and_its_copies() {
    let mut d = bar();
    let mut s = Sketch::new();
    let at = DVec2::new(-30., 0.);
    let p = s.add_point(at);
    s.add_entity(EntityKind::Point { p }, false);
    let sketch = d.add_feature(FeatureKind::Sketch { plane: top(), sketch: s });
    let h = d.add_feature(FeatureKind::Hole { sketch, params: HoleParams { diameter: 6., through_all: true, kind: HoleType::Simple, ..Default::default() } });
    let p = d.add_feature(FeatureKind::LinearPattern { features: vec![h], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 20., count: 3, dir2: None, more: Default::default() });
    let m = d.add_feature(FeatureKind::Mirror { features: vec![h], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() });
    let k = build(&d, 20000. - 4. * 90. * PI);
    for id in [h, p, m] {
        near(shown(&k, id), 0., 10.);
    }
}

/// A copy turned to lie along the bar still goes all the way through.
#[test]
fn a_copy_goes_through_where_the_model_is_longer() {
    let mut d = bar();
    let c = extrude(&mut d, circle(0., -5., 2.), PlaneRef::Std(StdPlane::Top), true, ExtrudeParams { dir2: Some((EndCondition::ThroughAll, 0.)), ..through() });
    let before = Kernel::new().rebuild(&d, None).volume;
    d.add_feature(FeatureKind::CircularPattern { features: vec![c], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 90., count: 2, equal_spacing: true, more: Default::default() });
    let out = Kernel::new().rebuild(&d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    // Two holes of radius 2 across each other share 16/3 r^3.
    let want = 100. * 4. * PI - 16. / 3. * 8.;
    assert!((before - out.volume - want).abs() < 0.5, "{} {want}", before - out.volume);
}
