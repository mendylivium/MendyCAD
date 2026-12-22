use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)].map(|q| s.add_point(q));
    for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
    s
}
fn circle(x: f64, y: f64, radius: f64) -> Sketch {
    let mut s = Sketch::new();
    let center = s.add_point(v(x, y));
    s.add_entity(EntityKind::Circle { center, radius }, false);
    s
}
fn sk(d: &mut Document, p: StdPlane, sketch: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(p), sketch }) }
fn boss(d: &mut Document, p: StdPlane, s: Sketch, depth: f64, cut: bool) -> FeatureId {
    let sketch = sk(d, p, s);
    let end = if cut { EndCondition::ThroughAll } else { EndCondition::Blind };
    d.add_feature(FeatureKind::Extrude { sketch, cut, params: ExtrudeParams { depth, end, reverse: cut, ..Default::default() } })
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
/// What Mass Properties shows; `BuildOutput::volume` is only approximate for splines.
fn mass(d: &Document) -> f64 {
    let mut k = Kernel::new();
    assert!(k.rebuild(d, None).errors.is_empty());
    k.body_props().iter().map(|b| b.volume).sum()
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }

#[test] fn surface_extrude() {
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let p = [v(0., 0.), v(10., 0.), v(10., 10.)].map(|q| s.add_point(q));
    s.add_line(p[0], p[1], false);
    s.add_line(p[1], p[2], false);
    let sketch = sk(&mut d, StdPlane::Front, s);
    d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch, depth: 20., mid_plane: false, reverse: false, second: false, depth2: 0., cap: false }));
    let o = out(&d);
    assert_eq!((o.solid_count, o.bodies.len(), o.faces.len(), o.edges.len()), (0, 1, 2, 7));
    assert!(o.bodies[0].surface && !o.mesh.indices.is_empty());
    near(o.bodies[0].volume, 400., 1e-6);
}

#[test] fn delete_face() {
    let mut d = Document::new("t");
    boss(&mut d, StdPlane::Front, rect(0., 0., 20., 20.), 10., false);
    let top = out(&d).faces.iter().find(|f| f.normal.z > 0.99).unwrap().face_ref();
    let mut open = d.clone();
    open.add_feature(FeatureKind::Extra(Extra::DeleteFace { faces: vec![top], patch: false }));
    let o = out(&open);
    assert_eq!((o.solid_count, o.bodies.len(), o.faces.len()), (0, 1, 5));
    boss(&mut d, StdPlane::Front, circle(10., 10., 3.), 10., true);
    let o = out(&d);
    near(o.volume, 4000. - PI * 90., 0.1);
    let hole = o.faces.iter().find(|f| !f.planar).unwrap().face_ref();
    d.add_feature(FeatureKind::Extra(Extra::DeleteFace { faces: vec![hole], patch: true }));
    near(out(&d).volume, 4000., 1e-3);
}

#[test] fn wrap() {
    for (sketch, area) in [(rect(-5., 5., 5., 11.), 60.), (circle(0., 10., 3.), PI * 9.)] {
        for deboss in [false, true] {
            let mut d = Document::new("t");
            boss(&mut d, StdPlane::Top, circle(0., 0., 10.), 20., false);
            let o = out(&d);
            let f = o.faces.iter().find(|f| !f.planar).unwrap();
            let (face, vol, y) = (f.face_ref(), o.volume, f.center.y.signum());
            // The boss may run either way from the plane.
            let mut s = sketch.clone();
            for p in &mut s.points { p.pos.y *= y; }
            let id = sk(&mut d, StdPlane::Front, s);
            d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: id, face: Some(face), thickness: 1., deboss, scribe: false }));
            let want = if deboss { -(100. - 81.) } else { 121. - 100. } / 2. * area / 10.;
            near(mass(&d) - vol, want, 0.1);
        }
    }
}

#[test] fn fill_pattern() {
    let mut d = Document::new("t");
    boss(&mut d, StdPlane::Front, rect(0., 0., 40., 40.), 5., false);
    let o = out(&d);
    let face = Some(o.faces.iter().find(|f| f.normal.z > 0.99).unwrap().face_ref());
    let Extra::FillPattern { layout: _, .. } = ExtraKind::FillPattern.draft() else { panic!() };
    for layout in [FillLayout::Perforation, FillLayout::Circular, FillLayout::Square, FillLayout::Polygon] {
        let mut t = d.clone();
        t.add_feature(FeatureKind::Extra(Extra::FillPattern { face, sketch: FeatureId(0), features: vec![], create: true, shape: SeedShape::Circle, size: 4., sides: 6., through: true, depth: 0., reverse: false, layout, spacing: 10., loop_spacing: 10., stagger_deg: 60., angle_deg: 0., margin: 0. }));
        let holes = (o.volume - out(&t).volume) / (PI * 4. * 5.);
        assert!(holes > 4. && (holes - holes.round()).abs() < 1e-3, "{layout:?}: {holes}");
        if layout == FillLayout::Square {
            near(holes, 9., 1e-3);
        }
    }
}
