//! Dome, Tab and Slot, Swept Flange, Closed Corner, Convert to Sheet Metal,
//! and the bend table of a flat pattern.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn poly(p: &[DVec2], closed: bool) -> Sketch {
    let mut s = Sketch::new();
    let ids: Vec<_> = p.iter().map(|q| s.add_point(*q)).collect();
    for i in 0..ids.len() - if closed { 0 } else { 1 } { s.add_line(ids[i], ids[(i + 1) % ids.len()], false); }
    s
}
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch { poly(&[v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)], true) }
fn circle(r: f64) -> Sketch { let mut s = Sketch::new(); let c = s.add_point(DVec2::ZERO); s.add_entity(EntityKind::Circle { center: c, radius: r }, false); s }
fn on(d: &mut Document, plane: PlaneRef, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane, sketch: s }) }
fn front() -> PlaneRef { PlaneRef::Std(StdPlane::Front) }
fn extrude(d: &mut Document, s: FeatureId, depth: f64, merge: bool) -> FeatureId {
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth, merge, ..Default::default() } })
}
fn x(d: &mut Document, e: Extra) -> FeatureId { d.add_feature(FeatureKind::Extra(e)) }
#[track_caller] fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn size(o: &BuildOutput) -> DVec3 {
    let (a, b) = o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| { let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64); (a.min(q), b.max(q)) });
    b - a
}
fn face(o: &BuildOutput, n: DVec3, at: DVec3) -> FaceRef {
    o.faces.iter().filter(|f| f.planar && f.normal.dot(n) > 0.999).min_by(|a, b| a.center.distance(at).total_cmp(&b.center.distance(at))).unwrap().face_ref()
}
fn edge(o: &BuildOutput, at: DVec3) -> EdgeRef { o.edges.iter().map(|e| e.edge_ref()).min_by(|a, b| a.mid.distance(at).total_cmp(&b.mid.distance(at))).unwrap() }

#[test] fn domes() {
    let mut d = Document::new("t");
    let s = on(&mut d, front(), circle(10.));
    extrude(&mut d, s, 20., true);
    let o = out(&d);
    let top = face(&o, DVec3::Z, DVec3::new(0., 0., 20.));
    let cyl = PI * 100. * 20.;
    let cap = PI * 25. * (3. * 12.5 - 5.) / 3.;
    for (reverse, elliptical, want) in [(false, false, cyl + cap), (true, false, cyl - cap), (false, true, cyl + 2. / 3. * PI * 100. * 5.)] {
        let mut d = d.clone();
        x(&mut d, Extra::Dome { faces: vec![top], height: 5., reverse, elliptical });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        near(o.volume, want, if elliptical { 2.0 } else { 1e-3 });
    }
    // Round a hole: about the axis, not about a place on the face. What
    // stands on the ring is the cap less what would be over the hole.
    let (big, low) = (12.5f64, 7.5f64);
    for (elliptical, over) in [(false, 2. / 3. * PI * ((big * big - 16.).powf(1.5) - low.powi(3)) - PI * low * 84.), (true, 2. / 3. * PI * 500. * 0.84f64.powf(1.5))] {
        let mut d = Document::new("t");
        let mut two = circle(10.);
        let c = two.add_point(DVec2::ZERO);
        two.add_entity(EntityKind::Circle { center: c, radius: 4. }, false);
        let s = on(&mut d, front(), two);
        extrude(&mut d, s, 20., true);
        let top = face(&out(&d), DVec3::Z, DVec3::new(7., 0., 20.));
        x(&mut d, Extra::Dome { faces: vec![top], height: 5., reverse: false, elliptical });
        near(out(&d).volume, PI * 84. * 20. + over, if elliptical { 2.0 } else { 1e-3 });
    }
    // A square face: as high as asked, no wider than the face.
    let mut d = Document::new("t");
    let s = on(&mut d, front(), rect(0., 0., 40., 40.));
    extrude(&mut d, s, 20., true);
    let o = out(&d);
    x(&mut d, Extra::Dome { faces: vec![face(&o, DVec3::Z, DVec3::new(20., 20., 20.))], height: 5., reverse: false, elliptical: false });
    let o = out(&d);
    let z = size(&o);
    near(z.z, 25., 1e-2);
    near(z.x, 40., 1e-6);
    let bad = Extra::Dome { faces: vec![], height: 5., reverse: false, elliptical: false };
    let mut d2 = d.clone();
    x(&mut d2, bad);
    assert!(!Kernel::new().rebuild(&d2, None).errors.is_empty());
}

#[test] fn tabs_and_slots() {
    let mut d = Document::new("t");
    let s = on(&mut d, front(), rect(0., 0., 100., 60.));
    extrude(&mut d, s, 5., true);
    let p = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 5., flip: false });
    let s = on(&mut d, PlaneRef::Feature(p), rect(10., 28., 90., 31.));
    extrude(&mut d, s, 40., false);
    let o = out(&d);
    assert_eq!(o.solid_count, 2);
    let before = o.volume;
    let e = edge(&o, DVec3::new(50., 28., 5.));
    let f = face(&o, DVec3::Z, DVec3::new(50., 15., 5.));
    for through in [true, false] {
        let mut d = d.clone();
        x(&mut d, Extra::TabSlot { edge: Some(e), face: Some(f), count: 2., length: 10., height: 0., clearance: 0.1, through });
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        // The tabs fill the slots but for the clearance; the slots go through.
        near(o.volume, before + 2. * 10. * 3. * 5. - 2. * 10.2 * 3.2 * 5. - if through { 0. } else { 2. * 10.2 * 3.2 * -0.0 }, 1e-3);
    }
    let mut d2 = d.clone();
    x(&mut d2, Extra::TabSlot { edge: Some(e), face: Some(f), count: 9., length: 10., height: 0., clearance: 0.1, through: true });
    assert!(Kernel::new().rebuild(&d2, None).errors.iter().any(|e| e.1.contains("do not fit")), "nine tabs of 10 on 80");
}

fn base(d: &mut Document) {
    let s = on(d, front(), rect(0., 0., 100., 60.));
    x(d, Extra::SheetBase { sketch: s, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: false, reverse: false, allow: Default::default() });
}

#[test] fn swept_flanges() {
    let mut d = Document::new("t");
    base(&mut d);
    let o = out(&d);
    let e = edge(&o, DVec3::new(50., 0., 0.));
    // On the Right Plane (x = 0): up 20, then 15 out from the plate.
    let right = PlaneRef::Std(StdPlane::Right);
    let s = on(&mut d, right, poly(&[v(0., 0.), v(-20., 0.), v(-20., -15.)], false));
    x(&mut d, Extra::SweptFlange { sketch: s, edges: vec![e], radius: None, place: FlangePlace::MaterialInside, reverse: false });
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    let z = size(&o);
    near(z.z, 20., 1e-3);
    // Each line is as long as its flange to the outer virtual sharps: the
    // second bend turns the other way, so its outside is the inner face.
    near(z.y, 60. + 15. - 2., 1e-3);
    x(&mut d, Extra::FlatPattern {});
    let f = out(&d);
    assert_eq!(f.solid_count, 1);
    let z = size(&f);
    let bend = PI / 2. * 4.;
    near(z.y, 55. + bend + 10. + bend + 10., 1e-3);
    near(z.x, 100., 1e-3);
    d.features.pop();
    let mut k = Kernel::new();
    k.rebuild(&d, None);
    let p = k.flat_pattern().unwrap();
    assert_eq!(p.table.len(), 2);
    assert!(p.table.iter().all(|b| (b.angle_deg - 90.).abs() < 1e-6 && (b.radius - 3.).abs() < 1e-9));
    assert_ne!(p.table[0].up, p.table[1].up, "up, then over the other way");
}

#[test] fn closed_corners() {
    let mut d = Document::new("t");
    base(&mut d);
    let o = out(&d);
    let edges: Vec<EdgeRef> = [(50., 0.), (100., 30.)].iter().map(|p| edge(&o, DVec3::new(p.0, p.1, 0.))).collect();
    x(&mut d, Extra::EdgeFlange { edges, length: 25., angle_deg: 90., radius: None, place: FlangePlace::MaterialInside, start: 0., end: 0., reverse: false, miter: None, relief: false, corner: 0., how: Default::default() });
    let o = out(&d);
    let before = o.volume;
    let f = face(&o, -DVec3::Y, DVec3::new(50., 0., 15.));
    x(&mut d, Extra::ClosedCorner { faces: vec![f], gap: 0.1 });
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    assert!(o.volume > before + 2. * 2. * 15., "{} vs {before}", o.volume);
    x(&mut d, Extra::FlatPattern {});
    assert_eq!(out(&d).solid_count, 1);
}

#[test] fn converts_a_shelled_box() {
    let mut d = Document::new("t");
    let s = on(&mut d, front(), rect(0., 0., 100., 60.));
    extrude(&mut d, s, 40., true);
    let o = out(&d);
    let top = face(&o, DVec3::Z, DVec3::new(50., 30., 40.));
    d.add_feature(FeatureKind::Shell { thickness: 2., faces: vec![top], outward: false, thick: vec![] });
    let o = out(&d);
    let bottom = face(&o, -DVec3::Z, DVec3::new(50., 30., 0.));
    x(&mut d, Extra::ConvertSheet { face: Some(bottom), radius: 1., k: 0.5, gap: 0.1 });
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    let z = size(&o);
    near(z.x, 100., 1e-3);
    near(z.y, 60., 1e-3);
    near(z.z, 40., 1e-3);
    let mut k = Kernel::new();
    k.rebuild(&d, None);
    let p = k.flat_pattern().unwrap();
    assert_eq!(p.table.len(), 4);
    x(&mut d, Extra::FlatPattern {});
    let f = out(&d);
    assert_eq!(f.solid_count, 1);
    let z = size(&f);
    let bend = PI / 2. * 2.;
    near(z.z, 2., 1e-4);
    near(z.x, 94. + 2. * (bend + 37.), 1e-3);
    near(z.y, 54. + 2. * (bend + 37.), 1e-3);
}
