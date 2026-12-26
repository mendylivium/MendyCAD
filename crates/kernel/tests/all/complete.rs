use mendy_document::define::*;
use mendy_document::extra::*;
use mendy_document::shapes::{Shape, build};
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
fn circle(x: f64, y: f64, r: f64) -> Sketch {
    let mut s = Sketch::new();
    let center = s.add_point(v(x, y));
    s.add_entity(EntityKind::Circle { center, radius: r }, false);
    s
}
fn front() -> PlaneRef { PlaneRef::Std(StdPlane::Front) }
fn sk(d: &mut Document, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s }) }
fn boss(d: &mut Document, s: Sketch, depth: f64, merge: bool) -> FeatureId {
    let sketch = sk(d, s);
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth, merge, ..Default::default() } })
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
fn mark(o: &BuildOutput, i: usize) -> BodyMark { BodyMark { center: o.bodies[i].center, volume: o.bodies[i].volume, surface: o.bodies[i].surface } }
/// What Mass Properties shows; `BuildOutput::volume` is only approximate for splines.
fn mass(d: &Document) -> f64 {
    let mut k = Kernel::new();
    assert!(k.rebuild(d, None).errors.is_empty());
    k.body_props().iter().map(|b| b.volume).sum()
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }

#[test] fn combine_delete_scale() {
    for (op, want) in [(CombineOp::Add, 3. * 500.), (CombineOp::Subtract, 500.), (CombineOp::Common, 500.)] {
        let mut d = Document::new("t");
        boss(&mut d, rect(0., 0., 10., 10.), 10., true);
        boss(&mut d, rect(5., 0., 15., 10.), 10., false);
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        d.add_feature(FeatureKind::Extra(Extra::Combine { target: Some(mark(&o, 0)), tools: vec![mark(&o, 1)], op }));
        let p = out(&d);
        assert_eq!(p.solid_count, 1);
        near(p.volume, want, 1e-3);
    }
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 10., 10.), 10., true);
    boss(&mut d, rect(50., 0., 70., 10.), 10., true);
    let o = out(&d);
    d.add_feature(FeatureKind::Extra(Extra::DeleteBody { bodies: vec![mark(&o, 0)], keep: true }));
    d.add_feature(FeatureKind::Extra(Extra::Scale { bodies: vec![], factor: 2., about_center: false, each: None }));
    near(out(&d).volume, 8. * o.bodies[0].volume, 1e-2);
}
#[test] fn planes_and_axis() {
    let mut d = Document::new("t");
    let far = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 20., flip: false });
    let mid = d.add_feature(FeatureKind::Extra(Extra::PlaneMid { a: Some(front()), b: Some(PlaneRef::Feature(far)) }));
    let ax = d.add_feature(FeatureKind::Extra(Extra::Axis { along: None, planes: [Some(PlaneRef::Feature(far)), Some(PlaneRef::Std(StdPlane::Right))] }));
    let tilt = d.add_feature(FeatureKind::Extra(Extra::PlaneAngle { base: Some(PlaneRef::Feature(far)), axis: Some(AxisRef::Feature(ax)), angle_deg: 30. }));
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(v(0., 0.)), s.add_point(v(30., 0.)));
    s.add_line(a, b, false);
    let path = sk(&mut d, s);
    let n = d.add_feature(FeatureKind::Extra(Extra::PlaneNormal { curve: path, at_end: true, line: None }));
    let o = out(&d);
    near(o.frames[&mid].origin.z, 10., 1e-9);
    near(o.axes[&ax].1.y.abs(), 1., 1e-9);
    near(o.frames[&tilt].normal().z, 30f64.to_radians().cos(), 1e-9);
    near(o.frames[&n].normal().x.abs(), 1., 1e-9);
    near(o.frames[&n].origin.x, 30., 1e-9);
}
/// A plane square to the end of a spline is square to its tangent there,
/// not to the chord to the point before (through (0, 0), (10, 0) and
/// (20, 10), much like y = x²/20 - x/2: slope 1.5 at the end, 56°; the
/// chord is at 45°).
#[test] fn plane_normal_to_a_spline_follows_its_tangent() {
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let points = [v(0., 0.), v(10., 0.), v(20., 10.)].map(|q| s.add_point(q)).to_vec();
    s.splines.push(SplineData::new(points, false));
    let id = s.splines.len() - 1;
    s.add_entity(EntityKind::Spline { id }, false);
    let path = sk(&mut d, s);
    let n = d.add_feature(FeatureKind::Extra(Extra::PlaneNormal { curve: path, at_end: true, line: None }));
    let o = out(&d);
    let nn = o.frames[&n].normal();
    let deg = nn.y.atan2(nn.x).to_degrees().abs();
    let deg = if deg > 90. { 180. - deg } else { deg };
    assert!((deg - 56.3).abs() < 4., "{deg}° instead of about 56°");
    near(o.frames[&n].origin.x, 20., 1e-6);
}
#[test] fn patterns() {
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 100., 20.), 10., true);
    let h = sk(&mut d, circle(10., 10., 2.));
    let cut = d.add_feature(FeatureKind::Extrude { sketch: h, cut: true, params: ExtrudeParams { reverse: true, end: EndCondition::ThroughAll, ..Default::default() } });
    let mut s = Sketch::new();
    for x in [30., 50., 70.] {
        let p = s.add_point(v(x, 10.));
        s.add_entity(EntityKind::Point { p }, false);
    }
    let pts = sk(&mut d, s);
    d.add_feature(FeatureKind::Extra(Extra::SketchPattern { features: vec![cut], sketch: pts, bodies: vec![] }));
    near(out(&d).volume, 20000. - 4. * 40. * PI, 1e-2);
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(v(10., 5.)), s.add_point(v(90., 5.)));
    s.add_line(a, b, false);
    let line = sk(&mut d, s);
    d.features.pop();
    d.features.pop();
    d.features.pop();
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(v(10., 10.)), s.add_point(v(90., 10.)));
    s.add_line(a, b, false);
    let line2 = sk(&mut d, s);
    d.add_feature(FeatureKind::Extra(Extra::CurvePattern { features: vec![cut], sketch: line2, count: 5., bodies: vec![] }));
    near(out(&d).volume, 20000. - 5. * 40. * PI, 1e-2);
    let _ = line;
}
#[test] fn rib_fills_a_corner() {
    // L section 40 x 40 x 10 thick, 20 deep, rib across the inner corner
    let mut s = Sketch::new();
    let p = [v(0., 0.), v(40., 0.), v(40., 10.), v(10., 10.), v(10., 40.), v(0., 40.)].map(|q| s.add_point(q));
    for i in 0..6 { s.add_line(p[i], p[(i + 1) % 6], false); }
    let mut d = Document::new("t");
    let l = sk(&mut d, s);
    d.add_feature(FeatureKind::Extrude { sketch: l, cut: false, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 20., ..Default::default() } });
    let base = out(&d).volume;
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(v(30., 10.)), s.add_point(v(10., 30.)));
    s.add_line(a, b, false);
    let r = sk(&mut d, s);
    let ok = [false, true].into_iter().find(|flip| {
        let mut t = d.clone();
        t.add_feature(FeatureKind::Extra(Extra::Rib { sketch: r, thickness: 4., flip: *flip, how: Default::default() }));
        let o = Kernel::new().rebuild(&t, None);
        o.errors.is_empty() && (o.volume - base - 200. * 4.).abs() < 1e-2
    });
    assert!(ok.is_some());
}
#[test] fn thread_removes_material() {
    let mut d = Document::new("t");
    boss(&mut d, circle(0., 0., 5.), 30., true);
    let o = out(&d);
    let e = o.edges.iter().find(|e| e.points.iter().all(|p| (p.z - 30.).abs() < 1e-6)).unwrap().edge_ref();
    d.add_feature(FeatureKind::Extra(Extra::Thread { edge: Some(e), pitch: 1.5, length: 12., reverse: false, left_hand: false, how: Default::default() }));
    let p = out(&d);
    assert!(p.volume < o.volume - 20. && p.volume > o.volume - 400., "{} {}", p.volume, o.volume);
}
#[test] fn curves_build() {
    let mut d = Document::new("t");
    let c = d.add_feature(FeatureKind::Extra(ExtraKind::Curve.draft()));
    let s = sk(&mut d, circle(0., 0., 10.));
    let h = d.add_feature(FeatureKind::Extra(Extra::TaperHelix { sketch: s, pitch: 4., revolutions: 3., taper_deg: 10., spiral: false, clockwise: false, reverse: false }));
    let o = out(&d);
    assert!(o.curves[&c][0].len() > 5);
    let end = *o.curves[&h][0].last().unwrap();
    near(end.z, 12., 1e-6);
    near(v(end.x, end.y).length(), 10. + 12. * 10f64.to_radians().tan(), 1e-6);
}
#[test] fn ellipse_extrudes() {
    let mut s = Sketch::new();
    build(&mut s, Shape::Ellipse, &[(v(0., 0.), Some(ORIGIN)), (v(20., 0.), None), (v(0., 10.), None)], 6).unwrap();
    assert_eq!(s.report.dof, 3);
    let mut d = Document::new("t");
    boss(&mut d, s, 10., true);
    near(mass(&d), 10. * PI * 200., 0.05);
}
#[test] fn fully_define_and_repair() {
    let mut s = rect(3., 4., 43., 24.);
    assert!(fully_define(&mut s) > 0);
    assert_eq!(s.state(), DefinitionState::FullyDefined, "{:?}", s.report);
    let mut s = Sketch::new();
    let p = [v(0., 0.), v(10., 0.), v(10.1, 0.1), v(10., 10.)].map(|q| s.add_point(q));
    s.add_line(p[0], p[1], false);
    s.add_line(p[2], p[3], false);
    // Of its four ends, two nearly meet.
    let kinds: Vec<&str> = mendy_document::repair::find(&s, 0.5).iter().map(|p| p.title()).collect();
    assert_eq!(kinds, ["Two point gap", "Open end", "Open end"]);
    split_entity(&mut s, 0, v(4., 0.)).unwrap();
    assert_eq!(s.live_entities().count(), 3);
    let e = equation_curve(&mut s, "x ^ 2 / 10", 0., 10., &mut |n: &str| Err(n.to_string())).unwrap();
    assert!(s.distance_to_entity(e, v(5., 2.5)) < 0.01);
}
#[test] fn driven_dimension_measures() {
    let mut s = rect(0., 0., 40., 20.);
    let id = s.add_constraint(Constraint::Distance { a: 1, b: 2, value: 1., orient: DistOrient::Aligned }, v(0., 0.));
    s.constraints[id].driven = true;
    assert!(s.solve());
    assert_eq!(s.constraints[id].kind.display_value(), Some(40.));
}
#[test] fn evaluate_queries() {
    let mut d = Document::new("t");
    boss(&mut d, rect(-10., -10., 10., 10.), 10., true);
    boss(&mut d, rect(5., -10., 15., 10.), 10., false);
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    let p = k.body_props();
    near(p[0].volume, 4000., 1e-3);
    near(p[0].area, 2. * 400. + 4. * 200., 1e-3);
    near(p[0].inertia[2][2], 4000. / 12. * 800., 1.);
    let c = k.interference().unwrap();
    assert_eq!(c.len(), 1);
    near(c[0].volume, 1000., 1e-3);
    let c = k.section(&StdPlane::Right.frame(), &[]).unwrap();
    let (m, e) = (c.mesh, c.edges);
    assert!(!e.is_empty() && m.positions.iter().all(|p| p[0] < 1e-3));
    assert!(k.check().is_empty());
    assert!(o.times.len() == 4);
}
#[test] fn feature_scope() {
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 10., 10.), 10., true);
    boss(&mut d, rect(20., 0., 30., 10.), 10., false);
    let o = out(&d);
    // A boss that touches both merges only with the chosen one.
    let id = boss(&mut d, rect(5., 0., 25., 10.), 10., true);
    d.get_mut(id).unwrap().scope = Scope { all: false, auto: false, bodies: vec![mark(&o, 1)], separate: false };
    let t = out(&d);
    let mut vol: Vec<f64> = t.bodies.iter().map(|b| b.volume).collect();
    vol.sort_by(f64::total_cmp);
    assert_eq!(vol.len(), 2);
    near(vol[0], 1000., 1e-3);
    near(vol[1], 2500., 1e-3);
    // Nothing selected: an error, and the bodies stay as they were.
    d.get_mut(id).unwrap().scope.bodies.clear();
    let t = Kernel::new().rebuild(&d, None);
    assert!(t.errors.contains_key(&id) && t.solid_count == 2);
}

#[test] fn indent_forms_a_pocket() {
    // Plate 40 x 40, z 0..2, and a block 10 x 10, z -8..5, through it.
    let make = |keep: bool, cut: bool, clearance: f64, bottom: bool, round: bool| {
        let mut d = Document::new("t");
        boss(&mut d, rect(0., 0., 40., 40.), 2., true);
        let sketch = sk(&mut d, if round { circle(20., 20., 5.) } else { rect(15., 15., 25., 25.) });
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 5., merge: false, dir2: Some((EndCondition::Blind, 8.)), ..Default::default() } });
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        let plate = (0..2).find(|i| (o.bodies[*i].volume - 3200.).abs() < 1.).unwrap();
        let f = o.faces.iter().find(|f| f.solid != plate && f.planar && (f.center.z - if bottom { -8. } else { 5. }).abs() < 1e-6).unwrap().face_ref();
        d.add_feature(FeatureKind::Extra(Extra::Indent { target: Some(mark(&o, plate)), faces: vec![f], keep, cut, thickness: 1., clearance }));
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        let tool = if round { 13. * 25. * PI } else { 1300. };
        (o.volume - tool, o.bbox.unwrap())
    };
    // Walls 12 x 12 outside, 10 x 10 inside, with a bottom or a top.
    let below = 3200. - 200. + (144. * 9. - 100. * 8.);
    let above = 3200. - 200. + (144. * 4. - 100. * 3.);
    let (got, (lo, hi)) = make(true, false, 0., true, false);
    near(got, below, 1e-3);
    near(lo.z, -9., 1e-6);
    near(hi.z, 5., 1e-6);
    near(make(false, false, 0., true, false).0, above, 1e-3);
    near(make(true, false, 0., false, false).0, above, 1e-3);
    // With clearance everything is wider; the cut has no walls.
    near(make(true, false, 0.5, true, false).0, 3200. - 121. * 2. + (169. * 9.5 - 121. * 8.5), 1e-3);
    near(make(true, true, 0.5, true, false).0, 3200. - 121. * 2., 1e-3);
    near(make(true, false, 0.5, true, true).0, 3200. + PI * (6.5f64.powi(2) * 9.5 - 5.5f64.powi(2) * 10.5), 0.1);
}
#[test] fn drafted_box_with_round_corners_shells() {
    // As it was found: draft, the slanted edges rounded, then the top, then hollow.
    let mut d = Document::new("t");
    let sketch = sk(&mut d, rect(-60., -45., 60., 45.));
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 20., draft_deg: 3., ..Default::default() } });
    let o = out(&d);
    assert!(o.faces.iter().all(|f| f.planar) && o.faces.len() == 6, "flat faces");
    let t = 20. * 3f64.to_radians().tan();
    let (a, b) = (120. * 90., (120. - 2. * t) * (90. - 2. * t));
    near(o.volume, 20. / 3. * (a + b + (a * b).sqrt()), 1.);
    let edges: Vec<_> = o.edges.iter().filter(|e| (e.points[0].z - e.points[e.points.len() - 1].z).abs() > 10.).map(|e| e.edge_ref()).collect();
    assert_eq!(edges.len(), 4);
    d.add_feature(FeatureKind::Fillet { radius: 10., edges, faces: vec![], more: Default::default() });
    let o = out(&d);
    // What is shown; the bounding box allows for control points.
    let (lo, hi) = o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| {
        let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        (a.min(q), b.max(q))
    });
    assert!(lo.min_element() > -60.001 && lo.z > -0.001 && hi.x < 60.001 && hi.y < 45.001 && hi.z < 20.001, "no spikes: {lo} {hi}");
    let top = o.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
    d.add_feature(FeatureKind::Fillet { radius: 3., edges: vec![], faces: vec![top], more: Default::default() });
    let o = out(&d);
    let open = o.faces.iter().find(|f| f.planar && f.normal.z < -0.9).unwrap().face_ref();
    d.add_feature(FeatureKind::Shell { thickness: 2., faces: vec![open], outward: false, thick: vec![] });
    let o = out(&d);
    assert!(o.volume > 30000. && o.volume < 45000., "{}", o.volume);
    // The other way, a notched outline and a hole.
    for reverse in [false, true] {
        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let p = [v(0., 0.), v(40., 0.), v(40., 30.), v(25., 30.), v(25., 15.), v(0., 15.)].map(|q| s.add_point(q));
        for i in 0..6 { s.add_line(p[i], p[(i + 1) % 6], false); }
        let sketch = sk(&mut d, s);
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10., draft_deg: 5., reverse, ..Default::default() } });
        let o = out(&d);
        assert!(o.faces.iter().all(|f| f.planar) && o.faces.len() == 8);
        assert!(o.volume > 0.8 * 8250. && o.volume < 8250.);
    }
}
#[test] fn a_body_is_copied_in_place_and_remembers_home() {
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 10., 10.), 10., true);
    let o = out(&d);
    let copy = |copy, delta| FeatureKind::CopyBody { bodies: vec![mark(&o, 0)], copy, count: 1, delta, origin: DVec3::ZERO, angles_deg: DVec3::ZERO };
    d.add_feature(copy(true, DVec3::ZERO));
    let o2 = out(&d);
    assert_eq!(o2.solid_count, 2);
    near(o2.volume, 2000., 1e-6);
    d.features.pop();
    let id = d.add_feature(copy(false, DVec3::new(50., 0., 0.)));
    for x in [50., 80.] {
        if let Some(FeatureKind::CopyBody { delta, .. }) = d.get_mut(id).map(|f| &mut f.kind) { delta.x = x; }
        let o3 = out(&d);
        near(o3.bodies[0].center.x, x + 5., 1e-9);
        near(o3.bodies[0].home.x, 5., 1e-9);
    }
    d.features.pop();
    d.add_feature(copy(false, DVec3::ZERO));
    assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1);
}
#[test] fn clearance_and_compare() {
    // Two blocks 3 mm apart, a third far away.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 10., 10.), 10., false);
    boss(&mut d, rect(13., 0., 23., 10.), 10., false);
    boss(&mut d, rect(100., 0., 110., 10.), 10., false);
    let mut k = Kernel::new();
    k.rebuild(&d, None);
    let g = k.clearances(5.0).unwrap();
    assert_eq!(g.len(), 1);
    assert_eq!((g[0].a, g[0].b), (0, 1));
    near(g[0].distance, 3.0, 1e-6);
    near(g[0].to.x - g[0].from.x, 3.0, 1e-6);
    assert!(k.clearances(2.0).unwrap().is_empty());
    // A version with a hole and a longer second block.
    let mut e = Document::new("t");
    boss(&mut e, rect(0., 0., 10., 10.), 10., false);
    boss(&mut e, rect(13., 0., 33., 10.), 10., false);
    boss(&mut e, rect(100., 0., 110., 10.), 10., false);
    let h = sk(&mut e, rect(102., 2., 104., 4.));
    e.add_feature(FeatureKind::Extrude { sketch: h, cut: true, params: ExtrudeParams { reverse: true, end: EndCondition::ThroughAll, ..Default::default() } });
    let mut other = Kernel::new();
    other.rebuild(&e, None);
    let diff = other.compare(&k).unwrap();
    assert_eq!(diff.added.len(), 1);
    near(diff.added[0].0, 1000., 1e-3);
    near(diff.added[0].1.x, 28., 1e-6);
    assert_eq!(diff.removed.len(), 1);
    near(diff.removed[0].0, 40., 1e-3);
}
#[test] fn checks_on_threads_find_the_same() {
    // Six blocks in a row, each 2 mm into the next, and one far away.
    let mut d = Document::new("t");
    for i in 0..6 {
        let x = i as f64 * 8.0;
        boss(&mut d, rect(x, 0., x + 10., 10.), 10., false);
    }
    boss(&mut d, rect(200., 0., 210., 10.), 10., false);
    let mut k = Kernel::new();
    k.rebuild(&d, None);
    let bodies = k.bodies();
    assert_eq!(bodies.len(), 7);
    let p = mendy_kernel::extra::Progress::default();
    let clashes = bodies.interference(&p).unwrap();
    // Only neighbours whose boxes touch are tried.
    assert_eq!(p.total.load(std::sync::atomic::Ordering::Relaxed), 5);
    assert_eq!(p.done.load(std::sync::atomic::Ordering::Relaxed), 5);
    let alone = k.interference().unwrap();
    assert_eq!(clashes.len(), 5);
    assert_eq!(clashes.iter().map(|c| (c.a, c.b)).collect::<Vec<_>>(), alone.iter().map(|c| (c.a, c.b)).collect::<Vec<_>>());
    for c in &clashes {
        near(c.volume, 200., 1e-6);
    }
    let gaps = bodies.clearances(1.0, &mendy_kernel::extra::Progress::default()).unwrap();
    assert_eq!(gaps.len(), k.clearances(1.0).unwrap().len());
    assert_eq!(bodies.check(&mendy_kernel::extra::Progress::default()).unwrap(), k.check());
    // Given up: no answer, rather than a part of one.
    let stop = mendy_kernel::extra::Progress::default();
    stop.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(bodies.interference(&stop).unwrap_err(), mendy_kernel::extra::STOPPED);
    // The kernel's own bodies were not touched.
    assert_eq!(out(&d).solid_count, 7);
}
#[test] fn pattern_of_a_separate_body() {
    // A block, and a pin of its own through it, repeated 4 times: 5 bodies.
    let mut d = Document::new("t");
    boss(&mut d, rect(0., 0., 40., 10.), 5., true);
    let pin = boss(&mut d, rect(2., 4., 4., 6.), 10., false);
    d.add_feature(FeatureKind::LinearPattern { features: vec![pin], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 8., count: 4, dir2: None, more: Default::default() });
    let o = out(&d);
    assert_eq!(o.solid_count, 5, "{:?}", o.bodies.len());
}
#[test] fn mirror_of_a_pattern_and_pattern_of_a_mirror() {
    // A plate, a fin on its right half repeated 3 times, then mirrored to the left.
    let mut d = Document::new("t");
    boss(&mut d, rect(-50., 0., 50., 10.), 10., true);
    let fin = boss(&mut d, rect(10., 10., 12., 20.), 10., true);
    let pat = d.add_feature(FeatureKind::LinearPattern { features: vec![fin], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 10., count: 3, dir2: None, more: Default::default() });
    d.add_feature(FeatureKind::Mirror { features: vec![fin, pat], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() });
    let o = out(&d);
    near(o.volume, 100. * 10. * 10. + 6. * 2. * 10. * 10., 1e-3);
}

/// Options of revolves, holes, threads, chamfers, drafts, wraps, sheet metal
/// and weldments, each against a volume worked out by hand.
#[test]
fn options_of_many_features() {
    use mendy_document::extra::*;
    use std::f64::consts::PI;
    let std = PlaneRef::Std;
    let v = |x: f64, y: f64| DVec2::new(x, y);
    let p3 = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let mut s = Sketch::new();
        let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|q| s.add_point(v(q.0, q.1)));
        (0..4).for_each(|i| { s.add_line(p[i], p[(i + 1) % 4], false); });
        s
    };
    let sk = |d: &mut Document, plane, s: Sketch| d.add_feature(FeatureKind::Sketch { plane, sketch: s });
    let block = |x0, y0, x1, y1, depth: f64| {
        let mut d = Document::new("t");
        let sketch = sk(&mut d, std(StdPlane::Front), rect(x0, y0, x1, y1));
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth, ..Default::default() } });
        d
    };
    let round = |r: f64, depth: f64| {
        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::ZERO);
        s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
        let sketch = sk(&mut d, std(StdPlane::Front), s);
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth, ..Default::default() } });
        d
    };
    let build = |d: &Document| { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o };
    let vol = |d: &Document| build(d).bodies.iter().map(|b| b.volume).sum::<f64>();
    let near = |what: &str, got: f64, want: f64, by: f64| assert!((got - want).abs() < by, "{what}: {got}, not {want}");
    let face = |point: DVec3, normal: DVec3| FaceRef { point, normal, radius: 0. };

    // Revolve, Up To Surface: a square 10 to 14 from the Y axis, up to the
    // Right plane: a quarter turn; reversed, the same the other way; both.
    let ring = PI * (14. * 14. - 10. * 10.) * 4.;
    for (reverse, two, part) in [(false, false, 0.25), (true, false, 0.25), (false, true, 0.5)] {
        let mut d = Document::new("t");
        let sketch = sk(&mut d, std(StdPlane::Front), rect(10., 0., 14., 4.));
        let to = Some(UpTo::Surface(std(StdPlane::Right)));
        let more = RevolveMore { ends: [RevolveEnd::UpToSurface; 2], up_to: [to, to], angle2_deg: two.then_some(1.), ..Default::default() };
        d.add_feature(FeatureKind::Revolve { sketch, cut: false, angle_deg: 10., axis: None, reverse, mid_plane: false, edge_axis: Some(AxisRef::Std(StdAxis::Y)), more });
        near("revolve", vol(&d), ring * part, 1e-6);
    }

    // Holes in two plates 5 thick with 10 between them.
    let plates = || {
        let mut d = block(0., 0., 40., 20., 5.);
        let sketch = sk(&mut d, std(StdPlane::Front), rect(0., 0., 40., 20.));
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 5., start_offset: 15., ..Default::default() } });
        d
    };
    let holed = |params: HoleParams| {
        let mut d = plates();
        let mut s = Sketch::new();
        let c = s.add_point(v(20., 10.));
        s.add_entity(EntityKind::Point { p: c }, false);
        let sketch = sk(&mut d, PlaneRef::Face(face(p3(20., 10., 20.), DVec3::Z)), s);
        d.add_feature(FeatureKind::Hole { sketch, params });
        8000. - vol(&d)
    };
    let hole = HoleParams { kind: HoleType::Simple, diameter: 6., through_all: true, size: String::new(), ..Default::default() };
    near("through all", holed(hole.clone()), PI * 9. * 10., 1e-6);
    near("up to next", holed(HoleParams { up_to_next: true, ..hole.clone() }), PI * 9. * 5., 1e-6);
    // Countersunk 10 wide at 90 degrees: a cone frustum 2 high round the hole.
    let cone = PI * 2. / 3. * (25. + 15. + 9.) - PI * 9. * 2.;
    near("near side", holed(HoleParams { up_to_next: true, near_csk: Some([10., 90.]), ..hole.clone() }), PI * 45. + cone, 1e-6);
    near("far side", holed(HoleParams { up_to_next: true, near_csk: Some([10., 90.]), far_csk: Some([10., 90.]), ..hole.clone() }), PI * 45. + 2. * cone, 1e-6);
    near("head clearance", holed(HoleParams { kind: HoleType::Counterbore, cbore_diameter: 12., cbore_depth: 2., head_clearance: 1., up_to_next: true, ..hole }), PI * (36. * 3. + 9. * 2.), 1e-6);

    // The corner of a block cut off, 3, 4 and 5 along its edges.
    let mut d = block(0., 0., 40., 20., 10.);
    let vertex = Some((EdgeRef { mid: p3(20., 0., 10.), a: p3(0., 0., 10.), b: p3(40., 0., 10.) }, sketch::EdgeSpot::Start));
    d.add_feature(FeatureKind::Chamfer { distance: 3., edges: vec![], faces: vec![], more: ChamferMore { kind: ChamferKind::Vertex, second: 4., third: 5., vertex, ..Default::default() } });
    near("vertex", vol(&d), 8000. - 3. * 4. * 5. / 6., 1e-6);

    // Threads: put on, more is there than before; two starts of the same
    // pitch take as much away as one, give or take the ends.
    let rod = PI * 25. * 20.;
    let threaded = |how: ThreadHow| {
        let mut d = round(5., 20.);
        d.add_feature(FeatureKind::Extra(Extra::Thread { edge: Some(EdgeRef { mid: p3(-5., 0., 20.), a: p3(5., 0., 20.), b: p3(5., 0., 20.) }), pitch: 1.5, length: 12., reverse: false, left_hand: false, how }));
        vol(&d) - rod
    };
    let plain = threaded(Default::default());
    assert!(plain < -30., "{plain}");
    let two = threaded(ThreadHow { starts: 2, ..Default::default() });
    assert!((two / plain - 1.).abs() < 0.2, "{two} {plain}");
    let on = threaded(ThreadHow { extrude: true, offset: 2., ..Default::default() });
    assert!(on > 30., "{on}");

    // Draft of all the faces round the bottom of a block, 3 degrees.
    let mut d = block(0., 0., 40., 20., 10.);
    let bottom = Some(PlaneRef::Face(face(p3(20., 10., 0.), -DVec3::Z)));
    d.add_feature(FeatureKind::Extra(Extra::Draft { neutral: bottom, faces: vec![], angle_deg: 3., reverse: true, how: DraftHow::AllFaces }));
    let t = 3f64.to_radians().tan() * 10.;
    // Each side leans by t at the top: a frustum with rectangular ends.
    let end = |k: f64| (40. + 2. * k) * (20. + 2. * k);
    let frustum = |k: f64| 10. / 6. * (end(0.) + 4. * end(k / 2.) + end(k));
    let got = vol(&d);
    assert!((got - frustum(t)).abs() < 1e-4 || (got - frustum(-t)).abs() < 1e-4, "draft: {got}, not {} or {}", frustum(t), frustum(-t));

    // Scribe: a square on the top; as much volume, one face more.
    let mut d = block(0., 0., 40., 20., 10.);
    let faces = build(&d).faces.len();
    let s = sk(&mut d, std(StdPlane::Front), rect(10., 5., 20., 15.));
    d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: s, face: Some(face(p3(20., 10., 10.), DVec3::Z)), thickness: 1., deboss: false, scribe: true }));
    let o = build(&d);
    near("scribe", o.bodies[0].volume, 8000., 1e-6);
    assert_eq!(o.faces.len(), faces + 1);

    // Gussets where a floor and a wall meet, 40 long.
    let ell = || {
        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let p = [(0., 0.), (40., 0.), (40., 5.), (5., 5.), (5., 40.), (0., 40.)].map(|q| s.add_point(v(q.0, q.1)));
        (0..6).for_each(|i| { s.add_line(p[i], p[(i + 1) % 6], false); });
        let sketch = sk(&mut d, std(StdPlane::Front), s);
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 40., ..Default::default() } });
        d
    };
    let faces = [Some(face(p3(22., 5., 20.), DVec3::Y)), Some(face(p3(5., 22., 20.), DVec3::X))];
    let bare = vol(&ell());
    let gusset = |how: GussetHow| {
        let mut d = ell();
        d.add_feature(FeatureKind::Extra(Extra::Gusset { faces, d1: 20., d2: 20., thickness: 4., how }));
        let o = build(&d);
        let g = o.bodies.iter().min_by(|a, b| a.volume.total_cmp(&b.volume)).unwrap();
        (o.bodies.iter().map(|b| b.volume).sum::<f64>() - bare, g.center.z)
    };
    let (a, z) = gusset(Default::default());
    near("gusset", a, 800., 1e-6);
    near("gusset middle", z, 20., 1e-6);
    near("gusset chamfer", gusset(GussetHow { chamfer: Some(3.), ..Default::default() }).0, 800. - 18., 1e-6);
    // 20 x 20 less the triangle above the line from (20, 5) to (5, 20).
    near("polygon", gusset(GussetHow { polygon: Some([5., 5.]), ..Default::default() }).0, (400. - 112.5) * 4., 1e-6);
    let ends = [GussetAt::Start, GussetAt::End].map(|at| gusset(GussetHow { at, offset: 1., ..Default::default() }).1);
    assert!(ends.iter().any(|z| (z - 3.).abs() < 1e-6 || (z - 1.).abs() < 1e-6) && ends.iter().any(|z| (z - 39.).abs() < 1e-6 || (z - 37.).abs() < 1e-6), "{ends:?}");
}

/// The edge where a rod meets a round bar across it is no circle: no thread
/// begins there (one was cut somewhere in the bar).
#[test] fn no_thread_on_an_edge_that_is_no_circle() {
    let mut d = Document::new("t");
    boss(&mut d, circle(0., 0., 17.), 32., true);
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 0.0, flip: false });
    let rod = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: circle(0., -16., 10.) });
    d.add_feature(FeatureKind::Extrude { sketch: rod, cut: false, params: ExtrudeParams { depth: 40., ..Default::default() } });
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    let flat = |e: &EdgeInfo| { let p = &e.points; p.iter().all(|q| (q.y - p[0].y).abs() < 1e-3) || p.iter().all(|q| (q.z - p[0].z).abs() < 1e-3) };
    let bent = o.edges.iter().filter(|e| e.points.len() > 4 && !flat(e)).map(|e| e.edge_ref()).collect::<Vec<_>>();
    assert!(!bent.is_empty());
    for e in bent {
        let mut d = d.clone();
        d.add_feature(FeatureKind::Extra(Extra::Thread { edge: Some(e), pitch: 2., length: 10., reverse: false, left_hand: false, how: Default::default() }));
        let p = Kernel::new().rebuild(&d, None);
        assert!(!p.errors.is_empty(), "{}", p.volume);
    }
}

/// The volume of a bar with a spline all round it, plain and with struts
/// through its wall: found by triangles that run over the seam as well. (Such
/// a wing came out a tenth too heavy.)
#[test] fn a_wing_with_struts_weighs_what_it_should() {
    let n = 47;
    let at = |i: usize| { let a = std::f64::consts::TAU * i as f64 / n as f64; v(60. * a.cos() + 20. * (a.cos() * a.cos()), 9. * a.sin() * (1.2 + a.cos())) };
    let mut s = Sketch::new();
    let points: Vec<_> = (0..n).map(|i| s.add_point(at(i))).collect();
    s.add_spline(points, true, false);
    let mut d = Document::new("t");
    boss(&mut d, s, 300., true);
    let o = out(&d);
    // Its area by the shown edge of its end, drawn finely enough.
    let rim = &o.edges.iter().filter(|e| e.points.len() > 40).max_by(|a, b| a.points[0].z.total_cmp(&b.points[0].z)).unwrap().points;
    let area = (0..rim.len()).map(|i| { let (p, q) = (rim[i], rim[(i + 1) % rim.len()]); (p.x * q.y - q.x * p.y) / 2. }).sum::<f64>().abs();
    let plain = mass(&d);
    // (Its chords lie a little inside.)
    near(plain / (area * 300.), 1.004, 4e-3);
    // Struts that go into it from the side, where the seam is, and out of it.
    for z in [60., 200.] {
        let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), sketch: circle(-z, 0., 3.) });
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 200., ..Default::default() } });
    }
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    let more = mass(&d) - plain;
    // Each stands out from the nose by no less than 119 of the 200.
    assert!(more > 2. * PI * 9. * 119. && more < 2. * PI * 9. * 200., "{more}");
}

/// Steps round one axis: the middle of each ring lies in its hole, and any
/// point of its rim may stand for it (another kernel takes another one).
#[cfg(feature = "own")]
#[test] fn a_ring_is_found_by_any_point_of_its_rim() {
    let mut d = Document::new("t");
    for (r, h) in [(30., 10.), (22., 16.), (18., 20.)] { boss(&mut d, circle(0., 0., r), h, true); }
    let sketch = sk(&mut d, circle(0., 0., 14.));
    d.add_feature(FeatureKind::Extrude { sketch, cut: true, params: ExtrudeParams { depth: 40., reverse: true, ..Default::default() } });
    let o = out(&d);
    let up: Vec<_> = o.faces.iter().filter(|f| f.planar && f.normal.z > 0.9).collect();
    assert_eq!(up.len(), 3);
    for f in &up {
        let r = f.center.truncate().length();
        for i in 0..24 {
            let a = i as f64 * 15f64.to_radians() + 0.1;
            let at = FaceRef { point: DVec3::new(r * a.cos(), r * a.sin(), f.center.z), ..f.face_ref() };
            let hit = up.iter().min_by(|a, b| face_gap(a, &at).total_cmp(&face_gap(b, &at))).unwrap();
            assert_eq!(hit.id, f.id, "{i} of the ring at {}", f.center.z);
        }
    }
}

/// Free forms differ by some hundredths between kernels: the edge a document
/// made with another one names is the one all along it, though not exactly.
#[cfg(feature = "own")]
#[test] fn an_edge_a_little_off_is_found() {
    let mut d = Document::new("t");
    boss(&mut d, rect(-10., -10., 10., 10.), 5., true);
    boss(&mut d, circle(0., 0., 3.), 12., true);
    let whole = mass(&d);
    let named = |k: f64, z: f64| EdgeRef { a: DVec3::new(3. * k, 0., z), mid: DVec3::new(0., 3. * k, z), b: DVec3::new(-3. * k, 0., z) };
    for k in [1., 1.01, 0.985] {
        let mut e = d.clone();
        e.add_feature(FeatureKind::Chamfer { distance: 0.5, edges: vec![named(k, 12.)], faces: vec![], more: Default::default() });
        let o = out(&e);
        // (A straight edge of the block would lose 2.5.)
        let ring = PI * 0.25 * (3. - 0.5 / 3.);
        assert!((whole - o.volume - ring).abs() < 0.02, "{k}: {} and not {ring}", whole - o.volume);
    }
}

/// A pin that ends level with the collar round it: both ends have one middle,
/// and the one that was picked is meant.
#[cfg(feature = "own")]
#[test] fn a_disc_in_a_ring_is_not_the_ring() {
    let mut d = Document::new("t");
    let mut s = circle(0., 0., 10.);
    let center = s.add_point(v(0., 0.));
    s.add_entity(EntityKind::Circle { center, radius: 4. }, false);
    boss(&mut d, s, 5., false);
    boss(&mut d, circle(0., 0., 4.), 5., false);
    let o = out(&d);
    let ends: Vec<_> = o.faces.iter().filter(|f| f.planar && f.normal.z > 0.9).collect();
    assert_eq!(ends.len(), 2);
    let disc = ends.iter().find(|f| (f.area - PI * 16.).abs() < 1e-6).unwrap();
    for f in &ends {
        let at = f.face_ref();
        let hit = ends.iter().min_by(|a, b| face_gap(a, &at).total_cmp(&face_gap(b, &at))).unwrap();
        assert_eq!(hit.id, f.id, "area {}", f.area);
    }
    // (Whichever comes first.)
    assert!(ends.iter().filter(|f| f.id != disc.id).all(|f| face_gap(f, &disc.face_ref()) > 3.9));
}
