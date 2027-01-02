use mendy_document::shapes::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn rect(w: f64, h: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [v(-w / 2., -h / 2.), v(w / 2., -h / 2.), v(w / 2., h / 2.), v(-w / 2., h / 2.)].map(|q| s.add_point(q));
    for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
    s
}
fn circle(c: DVec2, r: f64) -> Sketch {
    let mut s = Sketch::new();
    let center = s.add_point(c);
    s.add_entity(EntityKind::Circle { center, radius: r }, false);
    s
}
fn sk(d: &mut Document, s: Sketch, plane: PlaneRef) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane, sketch: s }) }
fn front() -> PlaneRef { PlaneRef::Std(StdPlane::Front) }
fn extrude(d: &mut Document, s: Sketch, params: ExtrudeParams) -> FeatureId {
    let id = sk(d, s, front());
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params })
}
#[track_caller]
fn vol(d: &Document, want: f64, tol: f64) {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!((o.volume - want).abs() < tol, "{} expected {want}", o.volume);
}
#[test] fn every_shape_builds_clean() {
    let all = [Shape::MidpointLine, Shape::Rect3Corner, Shape::Rect3Center, Shape::Parallelogram, Shape::PerimeterCircle, Shape::Arc3, Shape::SlotCenter, Shape::SlotArc3, Shape::SlotArc, Shape::Polygon];
    let clicks = [(v(3., 2.), None), (v(23., 6.), None), (v(16., 19.), None), (v(19., 23.), None)];
    for s in all {
        let mut k = Sketch::new();
        build(&mut k, s, &clicks[..s.clicks()], 6).unwrap();
        assert_ne!(k.state(), DefinitionState::OverDefined, "{s:?} {:?}", k.report);
        let closed = !matches!(s, Shape::MidpointLine | Shape::Arc3);
        assert_eq!(profile::regions(&k).len(), closed as usize, "{s:?}");
    }
}
#[test] fn polygon_area() {
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    build(&mut s, Shape::Polygon, &[(v(0., 0.), Some(ORIGIN)), (v(10., 0.), None)], 6).unwrap();
    extrude(&mut d, s, Default::default());
    vol(&d, 10. * 1.5 * 3f64.sqrt() * 100., 1e-2);
}
#[test] fn draft_makes_a_frustum() {
    let mut d = Document::new("t");
    let t = 10f64.to_radians().tan() * 10.;
    extrude(&mut d, rect(40., 20.), ExtrudeParams { draft_deg: 10., ..Default::default() });
    let (a, b): (f64, f64) = (800., (40. - 2. * t) * (20. - 2. * t));
    let m = (40. - t) * (20. - t);
    vol(&d, 10. / 6. * (a + 4. * m + b), 1e-2);
}
#[test] fn thin_closed_and_open() {
    let thin = |mid_plane, reverse| ExtrudeParams { thin: Some(Thin { thickness: 2., mid_plane, reverse }), ..Default::default() };
    for (p, want) in [(thin(false, false), 44. * 24. - 800.), (thin(false, true), 800. - 36. * 16.), (thin(true, false), 42. * 22. - 38. * 18.)] {
        let mut d = Document::new("t");
        extrude(&mut d, rect(40., 20.), p);
        vol(&d, 10. * want, 1e-2);
    }
    let mut s = Sketch::new();
    let p = [v(0., 0.), v(20., 0.), v(20., 10.)].map(|q| s.add_point(q));
    s.add_line(p[0], p[1], false);
    s.add_line(p[1], p[2], false);
    let mut d = Document::new("t");
    extrude(&mut d, s, thin(false, false));
    vol(&d, 10. * (20. * 2. + 8. * 2.), 1e-2);
}
#[test] fn up_to_surface_and_vertex() {
    let mut d = Document::new("t");
    let p = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 17., flip: false });
    let e = extrude(&mut d, rect(40., 20.), ExtrudeParams { end: EndCondition::UpToSurface, up_to: Some(UpTo::Surface(PlaneRef::Feature(p))), ..Default::default() });
    vol(&d, 800. * 17., 1e-2);
    let o = Kernel::new().rebuild(&d, None);
    let top = o.edges.iter().find(|e| e.points.iter().all(|p| (p.z - 17.).abs() < 1e-6)).unwrap().edge_ref();
    let s = sk(&mut d, circle(v(100., 0.), 5.), front());
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { end: EndCondition::UpToVertex, up_to: Some(UpTo::Vertex(top, EdgeSpot::Start)), ..Default::default() } });
    vol(&d, 800. * 17. + 25. * PI * 17., 1e-2);
    let _ = e;
}
#[test] fn offset_start_and_no_merge() {
    let mut d = Document::new("t");
    extrude(&mut d, rect(40., 20.), Default::default());
    extrude(&mut d, rect(10., 10.), ExtrudeParams { start_offset: 10., merge: false, ..Default::default() });
    let o = Kernel::new().rebuild(&d, None);
    assert_eq!((o.solid_count, o.volume.round()), (2, 9000.));
}
#[test] fn loft_frustum() {
    let mut d = Document::new("t");
    let a = sk(&mut d, circle(v(0., 0.), 10.), front());
    let p = d.add_feature(FeatureKind::RefPlane { base: front(), offset: 30., flip: false });
    let b = sk(&mut d, circle(v(0., 0.), 5.), PlaneRef::Feature(p));
    d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: Default::default() });
    vol(&d, PI * 30. / 3. * (100. + 50. + 25.), 1.);
}
#[test] fn sweep_straight_and_along_a_helix() {
    let mut d = Document::new("t");
    let a = sk(&mut d, circle(v(0., 0.), 3.), front());
    let mut s = Sketch::new();
    let e = s.add_point(v(0., 25.));
    s.add_line(ORIGIN, e, false);
    // Top plane: local +y is world -z
    let b = sk(&mut d, s, PlaneRef::Std(StdPlane::Top));
    d.add_feature(FeatureKind::Sweep { profile: a, path: b, cut: false, more: Default::default() });
    vol(&d, 9. * PI * 25., 0.1);

    let mut d = Document::new("t");
    let c = sk(&mut d, circle(v(0., 0.), 20.), front());
    let h = d.add_feature(FeatureKind::Helix { sketch: c, pitch: 10., revolutions: 3., start_deg: 0., reverse: false, clockwise: false });
    // Profile where the helix starts, on a plane through the axis.
    let p = sk(&mut d, circle(v(20., 0.), 2.), PlaneRef::Std(StdPlane::Top));
    d.add_feature(FeatureKind::Sweep { profile: p, path: h, cut: false, more: Default::default() });
    let o = Kernel::new().rebuild(&d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    // One edge a turn: one long edge is approximated too loosely for booleans.
    assert_eq!(o.curves[&h].len(), 3);
    let length = 3. * ((40. * PI).powi(2) + 100.).sqrt();
    assert!((o.volume - 4. * PI * length).abs() < 0.03 * o.volume, "{} vs {}", o.volume, 4. * PI * length);
}
fn spring(r: f64, pitch: f64, turns: f64) -> Document {
    let mut d = Document::new("t");
    let c = sk(&mut d, circle(v(0., 0.), r), front());
    let h = d.add_feature(FeatureKind::Helix { sketch: c, pitch, revolutions: turns, start_deg: 0., reverse: false, clockwise: false });
    let p = sk(&mut d, circle(v(r, 0.), 2.), PlaneRef::Std(StdPlane::Top));
    d.add_feature(FeatureKind::Sweep { profile: p, path: h, cut: false, more: Default::default() });
    d
}
#[test] fn the_box_of_a_spring() {
    let o = Kernel::new().rebuild(&spring(20., 10., 5.), None);
    let (lo, hi) = o.bbox.unwrap();
    // The wire lies 2 round a helix of 20, as the section was drawn.
    assert!((lo - DVec3::new(-22., -22., -2.)).abs().max_element() < 0.03 && (hi - DVec3::new(22., 22., 52.)).abs().max_element() < 0.03, "{lo} {hi}");
}
/// A thin wire needs few triangles, and they close: each side of one is the
/// side of another.
#[test] fn the_triangles_of_a_spring() {
    let o = Kernel::new().rebuild(&spring(200., 50., 5.), None);
    let n = o.mesh.indices.len() / 3;
    assert!(n > 5000 && n < 60_000, "{n}");
    let at = |i: u32| o.mesh.positions[i as usize].map(|x| (x as f64 * 1e3).round() as i64);
    let mut sides = std::collections::HashMap::new();
    for t in o.mesh.indices.chunks(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (at(a), at(b));
            if a != b { *sides.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 }; }
        }
    }
    let open = sides.values().filter(|n| **n != 0).count();
    assert_eq!(open, 0, "of {}", sides.len());
    // And lie on it.
    let p = |i: u32| { let q = o.mesh.positions[i as usize]; DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64) };
    let v: f64 = o.mesh.indices.chunks(3).map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.).sum();
    assert!((v - o.volume).abs() < 0.02 * o.volume, "{v} {}", o.volume);
}
#[test] #[ignore] fn how_long_a_spring_takes() {
    for (r, pitch, turns) in [(20., 10., 5.), (20., 10., 20.), (200., 50., 5.)] {
        let t = std::time::Instant::now();
        let d = spring(r, pitch, turns);
        let mut k = Kernel::new();
        let o = k.rebuild(&d, None);
        eprintln!("== {r} {turns}: {:.2} s, {} faces, {} triangles, {} edges, fine {}", t.elapsed().as_secs_f64(), o.faces.len(), o.mesh.indices.len() / 3, o.edges.len(), o.edges.iter().map(|e| e.fine.len()).sum::<usize>());
        eprint!("{}", profile_report());
    }
}
#[test] fn chamfer_extend_and_copies() {
    let mut s = rect(40., 20.);
    sketch_ops::chamfer(&mut s, 0, 1, 4.).unwrap();
    assert_ne!(s.state(), DefinitionState::OverDefined);
    let area = profile::signed_area(&profile::loop_polygon(&profile::regions(&s)[0].outer));
    assert!((area - 792.).abs() < 1e-6, "{area}");

    let mut s = Sketch::new();
    let p = [v(0., 0.), v(10., 0.), v(30., -5.), v(30., 5.)].map(|q| s.add_point(q));
    let l = s.add_line(p[0], p[1], false);
    s.add_line(p[2], p[3], false);
    sketch_ops::extend(&mut s, l, v(9., 0.)).unwrap();
    assert!((s.line_dir(l).unwrap().length() - 30.).abs() < 1e-9);

    let mut s = rect(40., 20.);
    let t = sketch_ops::Placement { center: DVec2::ZERO, angle: 0., scale: 1., shift: v(50., 0.) };
    assert_eq!(sketch_ops::duplicate(&mut s, &[0, 1, 2, 3], &t).len(), 4);
    assert_eq!(profile::regions(&s).len(), 2);
    let turn = sketch_ops::Placement { center: DVec2::ZERO, angle: PI / 2., scale: 2., shift: DVec2::ZERO };
    sketch_ops::transform(&mut s, &[0, 1, 2, 3], &turn).unwrap();
    let b = s.entity_points(0).into_iter().map(|p| s.p(p)).collect::<Vec<_>>();
    assert!((b[0].distance(b[1]) - 80.).abs() < 1e-9);
}
