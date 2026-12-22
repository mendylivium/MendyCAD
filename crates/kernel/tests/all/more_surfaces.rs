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
fn on(d: &mut Document, plane: PlaneRef, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane, sketch: s }) }
fn front() -> PlaneRef { PlaneRef::Std(StdPlane::Front) }
fn x(d: &mut Document, e: Extra) -> FeatureId { d.add_feature(FeatureKind::Extra(e)) }
#[track_caller] fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn mass(d: &Document) -> f64 {
    let mut k = Kernel::new();
    let o = k.rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    k.body_props().iter().map(|b| b.volume).sum()
}
/// An L of two surfaces, 40 and 30 long and 20 high.
fn angle() -> (Document, FeatureId) {
    let mut d = Document::new("t");
    let s = on(&mut d, front(), poly(&[v(0., 0.), v(40., 0.), v(40., 30.)], false));
    let id = x(&mut d, Extra::SurfaceExtrude { sketch: s, depth: 20., mid_plane: false, reverse: false, second: false, depth2: 0., cap: false });
    (d, id)
}
fn area(o: &BuildOutput) -> f64 { o.faces.iter().map(|f| f.area).sum() }
fn sheet(o: &BuildOutput) -> BodyMark { let b = o.bodies.iter().find(|b| b.surface).unwrap(); BodyMark { center: b.center, volume: b.volume, surface: true } }

#[test] fn surfaces_are_rounded_and_thickened() {
    let (mut d, _) = angle();
    let o = out(&d);
    near(area(&o), 1400., 1e-6);
    let e = o.edges.iter().map(|e| e.edge_ref()).find(|e| e.mid.distance(DVec3::new(40., 0., 10.)) < 1e-6).unwrap();
    let mut c = d.clone();
    c.add_feature(FeatureKind::Chamfer { distance: 5., edges: vec![e], faces: vec![], more: Default::default() });
    near(area(&out(&c)), 20. * (35. + 25. + 50f64.sqrt()), 1e-3);
    d.add_feature(FeatureKind::Fillet { radius: 5., edges: vec![e], faces: vec![], more: Default::default() });
    let o = out(&d);
    near(area(&o), 20. * (35. + 25. + 2.5 * PI), 1e-3);
    for (reverse, both) in [(false, false), (true, false), (false, true)] {
        let mut t = d.clone();
        x(&mut t, Extra::Thicken { bodies: vec![sheet(&o)], thickness: 2., reverse, both });
        let o = out(&t);
        assert_eq!((o.solid_count, o.bodies.iter().filter(|b| b.surface).count()), (1, 0));
        let arc = |a: f64, b: f64| PI / 4. * (b * b - a * a);
        let want = [120. + arc(5., 7.), 120. + arc(3., 5.)].map(|a| a * 20.);
        if both { near(o.volume, want[0] + want[1], 0.1) } else { assert!(want.iter().any(|w| (o.volume - w).abs() < 0.1), "{} {want:?}", o.volume) }
    }
    x(&mut d, Extra::Thicken { bodies: vec![sheet(&o)], thickness: 0., reverse: false, both: false });
    assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1);
}

#[test] fn surfaces_are_repeated_and_exported() {
    let (mut d, id) = angle();
    let one = d.clone();
    d.add_feature(FeatureKind::LinearPattern { features: vec![id], dir: AxisRef::Std(StdAxis::Z), reverse: false, spacing: 30., count: 3, dir2: None, more: Default::default() });
    near(area(&out(&d)), 4200., 1e-6);
    let mut c = one.clone();
    c.add_feature(FeatureKind::CircularPattern { features: vec![id], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360., count: 4, equal_spacing: true, more: Default::default() });
    near(area(&out(&c)), 5600., 1e-6);
    for features in [vec![], vec![id]] {
        let mut m = one.clone();
        m.add_feature(FeatureKind::Mirror { features, plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() });
        assert_eq!(out(&m).bodies.iter().filter(|b| b.surface).count(), 2);
    }
    let mut k = Kernel::new();
    k.rebuild(&d, None);
    let mut step = vec![];
    k.write_step(&mut step).unwrap();
    let text = String::from_utf8_lossy(&step);
    assert!(text.contains("SHELL_BASED_SURFACE_MODEL") && text.matches("ADVANCED_FACE").count() == 6, "{}", text.matches("ADVANCED_FACE").count());
    let mut stl = vec![];
    k.write_stl(&mut stl).unwrap();
    assert!(stl.len() > 84 + 50 * 11);
}

/// Cone along Y, radius 30 below and 10 at height 40.
fn cone() -> Document {
    let mut d = Document::new("t");
    let mut s = poly(&[v(0., 0.), v(30., 0.), v(10., 40.), v(0., 40.)], true);
    let (a, b) = (s.add_point(v(0., -5.)), s.add_point(v(0., 50.)));
    s.add_line(a, b, true);
    let s = on(&mut d, front(), s);
    d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 360., reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
    d
}

#[test] fn wraps_on_cones() {
    for deboss in [false, true] {
        let mut d = cone();
        let o = out(&d);
        let was = mass(&d);
        let face = o.faces.iter().find(|f| !f.planar).unwrap().face_ref();
        let plane = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 60., flip: false });
        // With a hole in it, and a circle.
        let mut s = rect(-8., 14., 8., 26.);
        let c = s.add_point(v(0., 20.));
        s.add_entity(EntityKind::Circle { center: c, radius: 3. }, false);
        let s = on(&mut d, PlaneRef::Feature(plane), s);
        x(&mut d, Extra::Wrap { sketch: s, face: Some(face), thickness: 1., deboss, scribe: false });
        let now = mass(&d);
        let flat = 16. * 12. - 9. * PI;
        // Isometric: as large as in the sketch, a little more outside.
        let gain = if deboss { was - now } else { now - was };
        assert!((gain / flat - 1.).abs() < 0.06, "{gain} {flat}");
        assert_eq!(out(&d).solid_count, 1);
        if let Some(FeatureKind::Extra(Extra::Wrap { sketch, .. })) = d.features.last().map(|f| &f.kind) {
            let id = *sketch;
            *d.sketch_mut(id).unwrap() = rect(-300., 14., 300., 26.);
        }
        assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1, "all the way round");
    }
}

#[test] fn wraps_on_planes_and_balls() {
    for deboss in [false, true] {
        let mut d = Document::new("t");
        let s = on(&mut d, front(), rect(-30., -20., 30., 20.));
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 10., ..Default::default() } });
        let top = out(&d).faces.iter().find(|f| f.normal.z > 0.9).unwrap().face_ref();
        let plane = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 40., flip: false });
        let s = on(&mut d, PlaneRef::Feature(plane), rect(-5., -5., 5., 5.));
        x(&mut d, Extra::Wrap { sketch: s, face: Some(top), thickness: 2., deboss, scribe: false });
        near(out(&d).volume, 24000. + if deboss { -200. } else { 200. }, 1e-3);

        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let (a, b, c) = (s.add_point(v(0., -20.)), s.add_point(v(0., 20.)), s.add_point(v(0., 0.)));
        s.add_line(a, b, false);
        s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
        let (p, q) = (s.add_point(v(0., -30.)), s.add_point(v(0., 30.)));
        s.add_line(p, q, true);
        let s = on(&mut d, front(), s);
        d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 360., reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
        let o = out(&d);
        let was = o.volume;
        near(was, 4. / 3. * PI * 8000., 1.);
        let face = o.faces.iter().find(|f| !f.planar).unwrap().face_ref();
        let plane = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 40., flip: false });
        let s = on(&mut d, PlaneRef::Feature(plane), rect(-4., -4., 4., 4.));
        x(&mut d, Extra::Wrap { sketch: s, face: Some(face), thickness: 1., deboss, scribe: false });
        let o = out(&d);
        let gain = if deboss { was - o.volume } else { o.volume - was };
        assert!(gain > 60. && gain < 150., "{gain}: either one side or both");
        assert_eq!(o.solid_count, 1);
    }
}
