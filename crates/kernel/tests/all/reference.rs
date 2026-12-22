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
    let id = d.add_feature(FeatureKind::Extra(Extra::Draft { neutral: Some(front()), faces: sides.clone(), angle_deg: 5.0, reverse: false, how: Default::default() }));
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
    bad.add_feature(FeatureKind::Extra(Extra::Draft { neutral: Some(front()), faces: vec![face(p(20., 10., 10.), DVec3::Z)], angle_deg: 5.0, reverse: false, how: Default::default() }));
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
    let three = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![at(p(0., 0., 10.)), at(p(40., 0., 10.)), at(p(0., 20., 10.))], offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
    let edge_point = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Edge(bottom), at(p(0., 20., 10.))], offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
    let parallel = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Point(PointRef::Feature(pt)), GeoRef::Plane(front())], offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
    let square = d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![GeoRef::Edge(bottom), GeoRef::Plane(front())], offset: 3.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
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
    bad.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs: vec![at(p(0., 0., 0.)), at(p(1., 0., 0.)), at(p(2., 0., 0.))], offset: 0.0, flip: false, rels: vec![], angle_deg: 45.0, other: false }));
    assert!(!Kernel::new().rebuild(&bad, None).errors.is_empty());
    assert!(plane_through_ready(&[at(p(0., 0., 0.))]).is_err());
}

/// Issue 13: planes on a sketch line that is tangent to a cylinder.
#[test]
fn planes_on_a_sketch_line() {
    use mendy_document::planes::PlaneRel;
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::ZERO);
    s.add_entity(EntityKind::Circle { center: c, radius: 10.0 }, false);
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 30., ..Default::default() } });
    // On the top face, touching its edge at x = 10.
    let mut t = Sketch::new();
    let (a, b) = (t.add_point(DVec2::new(10., -15.)), t.add_point(DVec2::new(10., 15.)));
    let l = t.add_line(a, b, false);
    let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(face(p(0., 0., 30.), DVec3::Z)), sketch: t });
    let wall = out(&d).faces.iter().find(|f| f.axis.is_some()).unwrap().face_ref();
    let line = GeoRef::Line(AxisRef::Sketch(t, l));
    let mut plane = |refs: Vec<GeoRef>, rels: Vec<Option<PlaneRel>>, offset: f64, angle_deg: f64| d.add_feature(FeatureKind::Extra(Extra::PlaneThrough { refs, offset, flip: false, rels, angle_deg, other: false }));
    let alone = plane(vec![line], vec![None], 0., 0.);
    let square = plane(vec![line], vec![Some(PlaneRel::Perpendicular)], 0., 0.);
    let end = plane(vec![line, GeoRef::Point(PointRef::Sketch(t, b))], vec![None, None], 0., 0.);
    let tangent = plane(vec![GeoRef::Round(wall), line], vec![None, None], 0., 0.);
    let off = plane(vec![GeoRef::Plane(front())], vec![None], 12., 0.);
    let tilted = plane(vec![GeoRef::Plane(PlaneRef::Face(face(p(0., 0., 30.), DVec3::Z))), line], vec![Some(PlaneRel::Angle), None], 0., 30.);
    let curve = plane(vec![GeoRef::Curve(t)], vec![None], 0., 0.);
    // And a sketch on one of them is built upon.
    let on = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(end), sketch: rect(-5., -5., 10., 10.) });
    d.add_feature(FeatureKind::Extrude { sketch: on, cut: false, params: ExtrudeParams { depth: 2., merge: false, ..Default::default() } });
    let o = out(&d);
    for (id, n, at) in [(alone, DVec3::X, p(10., 0., 0.)), (square, DVec3::Y, p(0., -15., 0.)), (end, DVec3::Y, p(0., 15., 0.)), (tangent, DVec3::X, p(10., 0., 0.)), (off, DVec3::Z, p(0., 0., 12.)), (curve, DVec3::Y, p(0., -15., 0.))] {
        let f = o.frames[&id];
        near(f.normal().dot(n).abs(), 1.0, 1e-9);
        near((at - f.origin).dot(n), 0.0, 1e-9);
    }
    let f = o.frames[&tilted];
    near(f.normal().z.abs(), 30f64.to_radians().cos(), 1e-9);
    near((p(10., 3., 30.) - f.origin).dot(f.normal()), 0.0, 1e-9);
    // Saved and opened again: the same. What goes with the sketch goes.
    let again: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    near3(out(&again).frames[&end].origin, o.frames[&end].origin);
    let (before, gone) = (d.features.len(), d.delete(t).len());
    assert!(gone >= 7 && d.features.len() == before - gone && d.get(off).is_some() && d.get(end).is_none(), "{gone}");
    // A plane from before relations could be chosen.
    let old: Extra = serde_json::from_str(r#"{"PlaneThrough":{"refs":[{"Point":"Origin"},{"Plane":{"Std":"Front"}}],"offset":4.0,"flip":false}}"#).unwrap();
    let mut d = block();
    let id = d.add_feature(FeatureKind::Extra(old));
    near(out(&d).frames[&id].origin.z, 4.0, 1e-9);
}
