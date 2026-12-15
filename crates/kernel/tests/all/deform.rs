use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let ids: Vec<_> = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)].iter().map(|q| s.add_point(*q)).collect();
    for i in 0..4 { s.add_line(ids[i], ids[(i + 1) % 4], false); }
    s
}
fn line(a: DVec2, b: DVec2) -> Sketch { let mut s = Sketch::new(); let (p, q) = (s.add_point(a), s.add_point(b)); s.add_line(p, q, false); s }
fn sk(d: &mut Document, p: StdPlane, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(p), sketch: s }) }
#[track_caller] fn out(d: &Document) -> BuildOutput { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o }
fn top(o: &BuildOutput) -> f64 { o.mesh.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max) }
fn bottom(o: &BuildOutput) -> f64 { o.mesh.positions.iter().map(|p| p[1] as f64).fold(f64::MAX, f64::min) }

/// 100 × 100, 10 thick, from y = -5 to 5.
fn plate() -> Document {
    let mut d = Document::new("t");
    let s = sk(&mut d, StdPlane::Top, rect(-50., -50., 50., 50.));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 10., ..Default::default() } });
    d
}

fn push(at: DVec3, distance: f64, radius: f64, reverse: bool) -> Extra {
    let Extra::Deform { kind, bodies, face, dir, stiffness, from, to, .. } = ExtraKind::Deform.draft() else { unreachable!() };
    Extra::Deform { kind, bodies, point: Some(PointRef::At(at)), face, dir, distance, radius, reverse, stiffness, from, to }
}

#[test] fn pushes_a_plate_at_a_point() {
    let mut d = plate();
    let v0 = out(&d).volume;
    d.add_feature(FeatureKind::Extra(push(DVec3::new(0., 5., 0.), 5., 30., false)));
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    // Up by the distance at the point (the mesh need not have a corner at
    // the very top); the corners stay down.
    assert!((top(&o) - 10.).abs() < 0.15, "top {}", top(&o));
    assert!((bottom(&o) + 5.).abs() < 1e-3);
    // Everything within the radius moves, the bottom under the point too:
    // the top gains 5 · 2π R² ∫(1 − s²)³ s ds = 5 · π · 900 / 4, the bottom,
    // 10 below, rises by that times (1 − 100/900)⁴.
    let bump = 5. * std::f64::consts::PI * 900. / 4. * (1. - (8f64 / 9.).powi(4));
    assert!((o.volume - v0 - bump).abs() < bump * 0.03, "{} vs {}", o.volume - v0, bump);
    // Outside the radius nothing moves: the four sides stay flat.
    assert_eq!(o.faces.iter().filter(|f| f.planar).count(), 4, "the sides stay flat");
}

#[test] fn pushes_in_when_reversed_and_follows_a_direction() {
    let mut d = plate();
    let v0 = out(&d).volume;
    d.add_feature(FeatureKind::Extra(push(DVec3::new(10., 5., 10.), 3., 20., true)));
    let o = out(&d);
    assert!((top(&o) - 5.).abs() < 1e-3);
    assert!(o.volume < v0 - 100., "{} < {}", o.volume, v0);
    // A direction given: pushed along it, here sideways at the edge.
    let mut d = plate();
    let mut e = push(DVec3::new(50., 0., 0.), 4., 15., false);
    if let Extra::Deform { dir, .. } = &mut e { *dir = Some(AxisRef::Std(StdAxis::X)); }
    d.add_feature(FeatureKind::Extra(e));
    let o = out(&d);
    let right = o.mesh.positions.iter().map(|p| p[0] as f64).fold(f64::MIN, f64::max);
    assert!((right - 54.).abs() < 0.05, "{right}");
}

#[test] fn carries_a_curve_onto_another() {
    let mut d = plate();
    let v0 = out(&d).volume;
    // Along the top, in the middle, raised by 5.
    let a = sk(&mut d, StdPlane::Front, line(v(-30., 5.), v(30., 5.)));
    let b = sk(&mut d, StdPlane::Front, line(v(30., 10.), v(-30., 10.)));
    let Extra::Deform { bodies, point, face, dir, distance, stiffness, .. } = ExtraKind::Deform.draft() else { unreachable!() };
    d.add_feature(FeatureKind::Extra(Extra::Deform { kind: DeformKind::CurveToCurve, bodies, point, face, dir, distance, radius: 25., reverse: false, stiffness, from: vec![a], to: vec![b] }));
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    assert!((top(&o) - 10.).abs() < 0.1, "top {}", top(&o));
    assert!(o.volume > v0 + 1000.);
    // Without a target for each curve it says so.
    let mut d2 = plate();
    let a = sk(&mut d2, StdPlane::Front, line(v(-30., 5.), v(30., 5.)));
    d2.add_feature(FeatureKind::Extra(Extra::Deform { kind: DeformKind::CurveToCurve, bodies: vec![], point: None, face: None, dir: None, distance: 0., radius: 25., reverse: false, stiffness: Stiffness::Medium, from: vec![a], to: vec![] }));
    let o = Kernel::new().rebuild(&d2, None);
    assert!(!o.errors.is_empty());
}

#[test] fn freeform_points_go_where_the_face_was_clicked() {
    let mut d = plate();
    let top = out(&d).faces.iter().find(|f| f.planar && f.normal.y > 0.9).unwrap().face_ref();
    let mut s = Surf::new(SurfOp::Freeform);
    s.faces = vec![top];
    s.bumps = vec![];
    s.add_bump_at(DVec3::new(20., 5., 10.));
    s.bumps[0][2] = 4.;
    s.bumps[0][3] = 12.;
    d.add_feature(FeatureKind::Extra(Extra::Surf(s)));
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    // The highest place is at the click, not in the middle of the face.
    let peak = o.mesh.positions.iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
    assert!((peak[1] as f64 - 9.).abs() < 0.15, "{peak:?}");
    assert!((peak[0] as f64 - 20.).abs() < 2. && (peak[2] as f64 - 10.).abs() < 2., "{peak:?}");
}
