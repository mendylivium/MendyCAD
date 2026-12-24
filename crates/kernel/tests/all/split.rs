use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::Kernel;

fn sketch_of(pts: &[(f64, f64)], closed: bool) -> Sketch {
    let mut s = Sketch::new();
    let p: Vec<_> = pts.iter().map(|(x, y)| s.add_point(DVec2::new(*x, *y))).collect();
    let n = p.len();
    for i in 0..if closed { n } else { n - 1 } {
        s.add_line(p[i], p[(i + 1) % n], false);
    }
    s
}
/// 40 x 20 x 10 block centered on the origin, z 0..10.
fn block() -> Document {
    let mut d = Document::new("t");
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: sketch_of(&[(-20., -10.), (20., -10.), (20., 10.), (-20., 10.)], true) });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    d
}
fn split(d: &mut Document, pts: &[(f64, f64)], closed: bool, remove: Vec<usize>) -> FeatureId {
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: sketch_of(pts, closed) });
    d.add_feature(FeatureKind::Split { tool: SplitTool::Sketch(s), remove, marks: vec![] })
}
#[track_caller]
fn check(d: &Document, bodies: usize, volume: f64) {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(o.solid_count, bodies);
    assert!((o.volume - volume).abs() < 0.01, "{}", o.volume);
}
const ZIGZAG: [(f64, f64); 4] = [(-5., -15.), (-5., 0.), (5., 0.), (5., 15.)];

#[test] fn chain_of_lines() { let mut d = block(); split(&mut d, &ZIGZAG, false, vec![]); check(&d, 2, 8000.); }
#[test] fn short_chain_is_extended() { let mut d = block(); split(&mut d, &[(0., -2.), (0., 3.)], false, vec![]); check(&d, 2, 8000.); }
#[test] fn pieces_have_the_right_size() {
    let mut d = block();
    let id = split(&mut d, &[(-10., -15.), (-10., 15.)], false, vec![]);
    let o = Kernel::new().rebuild(&d, None);
    let mut v: Vec<f64> = o.split[&id].iter().map(|p| p.1.round()).collect();
    v.sort_by(f64::total_cmp);
    assert_eq!(v, vec![2000., 6000.]);
}
#[test] fn closed_contour() { let mut d = block(); split(&mut d, &[(-5., -5.), (5., -5.), (5., 5.), (-5., 5.)], true, vec![]); check(&d, 2, 8000.); }
#[test] fn plane() { let mut d = block(); d.add_feature(FeatureKind::Split { tool: SplitTool::Plane(PlaneRef::Std(StdPlane::Right)), remove: vec![], marks: vec![] }); check(&d, 2, 8000.); }
#[test] fn removed_body_is_gone() { let mut d = block(); d.add_feature(FeatureKind::Split { tool: SplitTool::Plane(PlaneRef::Std(StdPlane::Right)), remove: vec![0], marks: vec![] }); check(&d, 1, 4000.); }
/// The numbers of the pieces may change: what is discarded is found by where
/// it was.
#[test] fn the_same_piece_goes_whatever_its_number() {
    for side in [-1.0, 1.0] {
        let mut d = block();
        let id = split(&mut d, &[(10., -15.), (10., 15.)], false, vec![]);
        let o = Kernel::new().rebuild(&d, None);
        let n = o.split[&id].iter().position(|p| (p.0.x - 10.0) * side > 0.0).unwrap();
        let set = |d: &mut Document, n: usize| if let FeatureKind::Split { remove, .. } = &mut d.get_mut(id).unwrap().kind { *remove = vec![n]; };
        set(&mut d, n);
        let left = Kernel::new().rebuild(&d, None).volume;
        assert!((left - if side > 0.0 { 6000.0 } else { 2000.0 }).abs() < 0.01, "{left}");
        d.note_split(&o.split);
        let noted = d.clone();
        d.note_split(&o.split);
        assert!(d == noted && !serde_json::to_string(&d).unwrap().contains("\"marks\":[]"));
        // Numbered the other way round (as by another kernel).
        set(&mut d, 1 - n);
        assert_eq!(Kernel::new().rebuild(&d, None).volume, left);
        d.note_split(&o.split);
        assert!(d == noted);
    }
}
#[test] fn cut_and_boss_keep_bodies_apart() {
    let mut d = block();
    split(&mut d, &ZIGZAG, false, vec![]);
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: sketch_of(&[(-15., -2.), (-11., -2.), (-11., 2.), (-15., 2.)], true) });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, dir2: Some((EndCondition::ThroughAll, 0.)), ..Default::default() } });
    check(&d, 2, 8000. - 160.);
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: sketch_of(&[(12., -2.), (16., -2.), (16., 2.), (12., 2.)], true) });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 15., ..Default::default() } });
    check(&d, 2, 8000. - 160. + 80.);
}
#[test] fn misses_and_branches_are_errors() {
    for pts in [&[(100., -15.), (100., 15.)][..]] {
        let mut d = block();
        split(&mut d, pts, false, vec![]);
        let o = Kernel::new().rebuild(&d, None);
        assert_eq!((o.errors.len(), o.solid_count), (1, 1));
    }
    let mut s = sketch_of(&[(0., -15.), (0., 0.), (0., 15.)], false);
    let p = s.add_point(DVec2::new(9., 0.));
    s.add_line(2, p, false);
    assert!(profile::open_chains(&s).is_err());
}
#[test] fn model_reference_follows_the_edge() {
    let mut d = block();
    let mut s = Sketch::new();
    let o = Kernel::new().rebuild(&d, None);
    let e = o.edges.iter().find(|e| e.points.iter().all(|p| (p.z - 10.).abs() < 1e-6 && (p.x - 20.).abs() < 1e-6)).unwrap();
    let f = mendy_kernel::face_frame(DVec3::new(0., 0., 10.), DVec3::Z);
    let Some(sketch_ops::RefHit::Point(p)) = sketch_ops::add_reference(&mut s, EdgeSpot::Mid, e.edge_ref(), &e.fine, &f) else { panic!() };
    let q = s.add_point(DVec2::ZERO);
    s.add_line(q, p, false);
    assert!(!sketch_ops::drop_unused_references(&mut s));
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(FaceRef { point: DVec3::new(0., 0., 10.), normal: DVec3::Z, radius: 0. }), sketch: s });
    if let FeatureKind::Sketch { sketch, .. } = &mut d.features[0].kind {
        for pt in &mut sketch.points { pt.pos.x *= 1.5; }
    }
    assert!(Kernel::new().sync_converted(&mut d, None).is_empty());
    assert!(d.sketch(id).unwrap().p(p).distance(DVec2::new(30., 0.)) < 1e-6);
}
#[test] fn a_remembered_reference_still_follows_its_edge() {
    // One kernel throughout: a sketch found right is skipped while nothing
    // above it changes, and followed again once something does.
    let mut d = block();
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    let e = o.edges.iter().find(|e| e.points.iter().all(|p| (p.z - 10.).abs() < 1e-6 && (p.x - 20.).abs() < 1e-6)).unwrap();
    let f = mendy_kernel::face_frame(DVec3::new(0., 0., 10.), DVec3::Z);
    let mut s = Sketch::new();
    let Some(sketch_ops::RefHit::Point(p)) = sketch_ops::add_reference(&mut s, EdgeSpot::Mid, e.edge_ref(), &e.fine, &f) else { panic!() };
    let q = s.add_point(DVec2::ZERO);
    s.add_line(q, p, false);
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(FaceRef { point: DVec3::new(0., 0., 10.), normal: DVec3::Z, radius: 0. }), sketch: s });
    let at = |d: &Document| d.sketch(id).unwrap().p(p);
    assert!(k.sync_converted(&mut d, None).is_empty());
    let first = at(&d);
    assert!(first.distance(DVec2::new(20., 0.)) < 1e-6, "{first}");
    assert!(k.sync_converted(&mut d, None).is_empty());
    assert_eq!(at(&d), first);
    let old = d.clone();
    if let FeatureKind::Sketch { sketch, .. } = &mut d.features[0].kind {
        for pt in &mut sketch.points { pt.pos.x *= 1.5; }
    }
    assert!(k.sync_converted(&mut d, None).is_empty());
    assert!(at(&d).distance(DVec2::new(30., 0.)) < 1e-6, "{}", at(&d));
    // Back as it was (an undo): back where it was.
    let mut d = old;
    assert!(k.sync_converted(&mut d, None).is_empty());
    assert!(at(&d).distance(first) < 1e-6);
    // Up to a feature only: what comes after it is left alone.
    if let FeatureKind::Sketch { sketch, .. } = &mut d.features[0].kind {
        for pt in &mut sketch.points { pt.pos.x *= 1.5; }
    }
    assert!(k.sync_converted_upto(&mut d, None, Some(2)).is_empty());
    assert!(at(&d).distance(first) < 1e-6);
}
