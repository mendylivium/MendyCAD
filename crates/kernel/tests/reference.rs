//! Draft, Split Line, reference points, planes through references, and
//! coordinate systems.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}
fn p(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)].map(|q| s.add_point(q));
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    s
}
fn front() -> PlaneRef {
    PlaneRef::Std(StdPlane::Front)
}
/// A block 40 × 20 × 10 standing on the Front plane.
fn block() -> Document {
    let mut d = Document::new("t");
    let sketch = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: rect(0., 0., 40., 20.) });
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10., ..Default::default() } });
    d
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
fn face(point: DVec3, normal: DVec3) -> FaceRef {
    FaceRef { point, normal, radius: 0.0 }
}
fn edge(a: DVec3, b: DVec3) -> EdgeRef {
    EdgeRef { mid: (a + b) / 2.0, a, b }
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}");
}
#[track_caller]
fn near3(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-6, "{a} vs {b}");
}

#[test]
fn draft_tapers_the_sides() {
    let mut d = block();
    let sides = vec![face(p(0., 10., 5.), -DVec3::X), face(p(40., 10., 5.), DVec3::X), face(p(20., 0., 5.), -DVec3::Y), face(p(20., 20., 5.), DVec3::Y)];
    let id = d.add_feature(FeatureKind::Extra(Extra::Draft { neutral: Some(front()), faces: sides.clone(), angle_deg: 5.0, reverse: false }));
    let o = out(&d);
    // Each side turns about its bottom edge: the body is a frustum.
    let t = 10.0 * 5f64.to_radians().tan();
    let smaller = 10.0 / 3.0 * (800.0 + (40.0 - 2.0 * t) * (20.0 - 2.0 * t) + (800.0 * (40.0 - 2.0 * t) * (20.0 - 2.0 * t)).sqrt());
    let larger = 10.0 / 3.0 * (800.0 + (40.0 + 2.0 * t) * (20.0 + 2.0 * t) + (800.0 * (40.0 + 2.0 * t) * (20.0 + 2.0 * t)).sqrt());
    assert!((o.volume - smaller).abs() < 1.0 || (o.volume - larger).abs() < 1.0, "{} vs {smaller} or {larger}", o.volume);
    assert_eq!(o.faces.len(), 6);
    // Reverse pulls the other way: the other one of the two.
    if let FeatureKind::Extra(Extra::Draft { reverse, .. }) = &mut d.get_mut(id).unwrap().kind {
        *reverse = true;
    }
    let r = out(&d);
    assert!((r.volume - o.volume).abs() > 100.0, "{} {}", r.volume, o.volume);
    near(r.volume + o.volume, smaller + larger, 2.0);
    // Faces that the neutral plane does not cross the way a draft needs.
    let mut bad = block();
    bad.add_feature(FeatureKind::Extra(Extra::Draft { neutral: Some(front()), faces: vec![face(p(20., 10., 10.), DVec3::Z)], angle_deg: 5.0, reverse: false }));
    assert!(!Kernel::new().rebuild(&bad, None).errors.is_empty());
}

#[test]
fn split_line_divides_faces() {
    // A line across the block at x = 20, on the plane it stands on.
    let mut line = Sketch::new();
    let (a, b) = (line.add_point(v(20., -5.)), line.add_point(v(20., 25.)));
    line.add_line(a, b, false);
    let mut d = block();
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: line.clone() });
    d.add_feature(FeatureKind::Extra(Extra::SplitLine { sketch: s, faces: vec![] }));
    let o = out(&d);
    // Top, bottom and the two long sides are each cut in two.
    assert_eq!(o.faces.len(), 10);
    assert_eq!(o.solid_count, 1);
    near(o.volume, 8000.0, 1e-3);
    // Only the top face.
    let mut d = block();
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: line.clone() });
    d.add_feature(FeatureKind::Extra(Extra::SplitLine { sketch: s, faces: vec![face(p(20., 10., 10.), DVec3::Z)] }));
    assert_eq!(out(&d).faces.len(), 7);
    // A line that misses.
    let mut far = Sketch::new();
    let (a, b) = (far.add_point(v(100., -5.)), far.add_point(v(100., 25.)));
    far.add_line(a, b, false);
    let mut d = block();
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: far });
    d.add_feature(FeatureKind::Extra(Extra::SplitLine { sketch: s, faces: vec![] }));
    assert!(!Kernel::new().rebuild(&d, None).errors.is_empty());
}

#[test]
fn points_planes_and_coordinate_systems() {
    let mut d = block();
    let bottom = edge(p(0., 0., 0.), p(40., 0., 0.));
    let pt = d.add_feature(FeatureKind::Extra(Extra::RefPoint { at: Some(PointRef::Edge(bottom, EdgeSpot::Mid)), offset: p(0., 0., 5.) }));
    let end = d.add_feature(FeatureKind::Extra(Extra::RefPoint { at: Some(PointRef::Edge(bottom, EdgeSpot::End)), offset: DVec3::ZERO }));
    let top = d.add_feature(FeatureKind::Extra(Extra::RefPoint { at: Some(PointRef::Face(face(p(20., 10., 10.), DVec3::Z))), offset: DVec3::ZERO }));
    let at = |q: DVec3| GeoRef::Point(PointRef::At(q));
    let three = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![at(p(0., 0., 10.)), at(p(40., 0., 10.)), at(p(0., 20., 10.))], offset: 0.0, flip: false }));
    let edge_point = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Edge(bottom), at(p(0., 20., 10.))], offset: 0.0, flip: false }));
    let parallel = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Point(PointRef::Feature(pt)), GeoRef::Plane(front())], offset: 0.0, flip: false }));
    let square = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Edge(bottom), GeoRef::Plane(front())], offset: 3.0, flip: false }));
    let csys = d.add_feature(FeatureKind::Extra(Extra::CoordSys { origin: Some(PointRef::Feature(end)), x: Some(AxisRef::Edge(edge(p(0., 0., 0.), p(0., 20., 0.)))), z: None, flip_x: false, flip_z: false }));
    let o = out(&d);
    near3(o.points[&pt], p(20., 0., 5.));
    near3(o.points[&end], p(40., 0., 0.));
    near3(o.points[&top], p(20., 10., 10.));
    let f = o.frames[&three];
    near(f.normal().z.abs(), 1.0, 1e-9);
    near(f.origin.z, 10.0, 1e-9);
    let n = o.frames[&edge_point].normal();
    near(n.dot(p(0., -10., 20.).normalize()).abs(), 1.0, 1e-9);
    near(o.frames[&parallel].origin.z, 5.0, 1e-9);
    near(o.frames[&parallel].normal().z.abs(), 1.0, 1e-9);
    // Square to the Front plane through the bottom edge: y = 0, then 3 along its normal.
    let s = o.frames[&square];
    near(s.normal().y.abs(), 1.0, 1e-9);
    near(s.origin.y.abs(), 3.0, 1e-9);
    let c = o.triads[&csys];
    near3(c.origin, p(40., 0., 0.));
    near(c.x.y.abs(), 1.0, 1e-9);
    near3(c.normal(), DVec3::Z);
    // A sketch on the coordinate system, and on a plane through points, builds.
    let mut more = d.clone();
    let on = more.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(three), sketch: rect(5., 5., 10., 10.) });
    more.add_feature(FeatureKind::Extrude { sketch: on, cut: false, params: ExtrudeParams { depth: 4., ..Default::default() } });
    let on = more.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(csys), sketch: rect(2., 2., 6., 6.) });
    more.add_feature(FeatureKind::Extrude { sketch: on, cut: false, params: ExtrudeParams { depth: 2., merge: false, ..Default::default() } });
    let m = out(&more);
    near(m.volume, 8000.0 + 100.0 + 32.0, 1e-3);
    // Refused: points in a line, and too few references.
    let mut bad = block();
    bad.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![at(p(0., 0., 0.)), at(p(1., 0., 0.)), at(p(2., 0., 0.))], offset: 0.0, flip: false }));
    assert!(!Kernel::new().rebuild(&bad, None).errors.is_empty());
    assert!(plane_through_ready(&[at(p(0., 0., 0.))]).is_err());
}
