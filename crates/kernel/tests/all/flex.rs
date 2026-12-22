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
fn circle(x: f64, y: f64, r: f64) -> Sketch { let mut s = Sketch::new(); let c = s.add_point(v(x, y)); s.add_entity(EntityKind::Circle { center: c, radius: r }, false); s }
fn sk(d: &mut Document, p: StdPlane, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(p), sketch: s }) }
fn pull(d: &mut Document, sketch: FeatureId, depth: f64, cut: bool) { d.add_feature(FeatureKind::Extrude { sketch, cut, params: ExtrudeParams { end: EndCondition::MidPlane, depth, ..Default::default() } }); }
fn x(d: &mut Document, e: Extra) -> FeatureId { d.add_feature(FeatureKind::Extra(e)) }
#[track_caller] fn out(d: &Document) -> BuildOutput { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o }
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn mass(d: &Document) -> f64 { let mut k = Kernel::new(); k.rebuild(d, None); k.body_props().iter().map(|b| b.volume).sum() }
fn bar() -> Document { let mut d = Document::new("t"); let s = sk(&mut d, StdPlane::Right, rect(-10., -5., 10., 5.)); pull(&mut d, s, 200., false); d }
fn flex(kind: FlexKind, amount: f64) -> Extra {
    let Extra::Flex { bodies, axis, turn_deg, trim1, trim2, shift, hold, reverse, .. } = ExtraKind::Flex.draft() else { unreachable!() };
    Extra::Flex { bodies, kind, angle_deg: amount, factor: amount, distance: amount, axis, turn_deg, trim1, trim2, shift, hold, reverse }
}
fn bounds(o: &BuildOutput) -> (DVec3, DVec3) { o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| { let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64); (a.min(q), b.max(q)) }) }

#[test] fn bends_a_bar() {
    for angle in [30., 90., 180., -90., 300.] { for trims in [(0., 0.), (40., 30.)] { for turn in [0., 90., 37.] {
        let mut d = bar();
        let v0 = out(&d).volume;
        let mut e = flex(FlexKind::Bending, angle);
        if let Extra::Flex { trim1, trim2, turn_deg, .. } = &mut e { (*trim1, *trim2) = trims; *turn_deg = turn; }
        x(&mut d, e);
        // Bent 300° over 130 (a radius of 25), ends 40 and 30 long come round
        // into each other: a kernel that looks for that refuses it.
        if angle == 300. && trims == (40., 30.) {
            let o = Kernel::new().rebuild(&d, None);
            assert!(o.errors.iter().all(|e| e.1.to_string().contains("run into itself")), "{:?}", o.errors);
            continue;
        }
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        // The middle fibre keeps its length, and the volume goes by it.
        near(mass(&d), v0, v0 * 2e-5);
        assert!(o.faces.iter().filter(|f| f.planar).count() >= 2, "its ends stay flat");
        if angle == 180. && trims == (0., 0.) && turn == 0. {
            let r = 200. / PI;
            let (a, b) = bounds(&o);
            near(b.x - a.x, 2. * (r + 5.), 0.1);
            near(b.y - a.y, r + 5., 0.1);
            assert_eq!(o.faces.iter().filter(|f| f.planar).count(), 4, "and so do its sides");
        }
        // It can be worked on.
        if angle == 90. && turn == 0. {
            let s = sk(&mut d, StdPlane::Front, circle(0., 0., 3.));
            pull(&mut d, s, 100., true);
            let o = out(&d);
            assert!(o.volume < v0 - 100.);
        }
    } } }
}

#[test] fn twists() {
    for angle in [45., 180., 720.] { for trims in [(0., 0.), (50., 50.)] {
        let mut d = bar();
        let v0 = out(&d).volume;
        let mut e = flex(FlexKind::Twisting, angle);
        if let Extra::Flex { trim1, trim2, hold, .. } = &mut e { (*trim1, *trim2) = trims; *hold = FlexHold::First; }
        x(&mut d, e);
        let o = out(&d);
        near(mass(&d), v0, v0 * 5e-4);
        let (a, b) = bounds(&o);
        near(b.x - a.x, 200., 1e-3);
        let hyp = 10f64.hypot(5.);
        assert!(b.y - a.y <= 2. * hyp + 1e-3);
        if trims.0 > 0. && angle == 45. { near(o.faces.iter().filter(|f| f.planar).count() as f64, 10., 0.1); }
    } }
}

#[test] fn tapers_and_stretches() {
    let mut d = bar();
    x(&mut d, flex(FlexKind::Tapering, 0.5));
    // Between 0.75 and 1.25 of it.
    let want = 20. * 10. * 200. * (0.75f64.powi(2) + 0.75 * 1.25 + 1.25f64.powi(2)) / 3.;
    near(mass(&d), want, 0.1);
    for by in [60., -60.] {
        let mut d = bar();
        // With a hole in the middle, which becomes long.
        let s = sk(&mut d, StdPlane::Front, circle(0., 0., 3.));
        pull(&mut d, s, 60., true);
        let v0 = out(&d).volume;
        let mut e = flex(FlexKind::Stretching, by);
        if let Extra::Flex { trim1, trim2, .. } = &mut e { (*trim1, *trim2) = (50., 50.); }
        x(&mut d, e);
        let (a, b) = bounds(&out(&d));
        near(b.x - a.x, 200. + by, 1e-3);
        near(mass(&d), v0 + by * 200. - PI * 9. * 20. * (by / 100.), 1.);
    }
}

#[test] fn round_bodies_and_rounded_ones() {
    // A rod, a tube, a filleted bar, and one of two bodies.
    for kind in [FlexKind::Bending, FlexKind::Twisting] { for shape in 0..3 {
        let mut d = Document::new("t");
        let s = sk(&mut d, StdPlane::Right, circle(0., 0., 8.));
        pull(&mut d, s, 200., false);
        if shape == 1 { let s = sk(&mut d, StdPlane::Right, circle(0., 0., 5.)); pull(&mut d, s, 300., true); }
        if shape == 2 { d = bar(); let o = out(&d); let e = o.edges.iter().filter(|e| (e.points[0].x - e.points[e.points.len() - 1].x).abs() > 100.).map(|e| e.edge_ref()).collect(); d.add_feature(FeatureKind::Fillet { radius: 3., edges: e, faces: vec![], more: Default::default() }); }
        let v0 = mass(&d);
        let mut e = flex(kind, 120.);
        if let Extra::Flex { trim1, trim2, .. } = &mut e { (*trim1, *trim2) = (20., 20.); }
        x(&mut d, e);
        let o = out(&d);
        assert_eq!(o.solid_count, 1, "{kind:?} {shape}");
        near(mass(&d), v0, v0 * 1e-3);
        assert!(o.mesh.indices.len() > 100);
    } }
}

#[test] fn refuses() {
    for (k, a) in [(FlexKind::Bending, 0.), (FlexKind::Tapering, 5.), (FlexKind::Stretching, -250.), (FlexKind::Bending, 500.)] {
        let mut d = bar();
        x(&mut d, flex(k, a));
        assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1, "{k:?} {a}");
    }
}

/// A blade: a thin section of splines with its tip cut round.
#[test] fn a_blade() {
    let mut d = Document::new("t");
    let up: Vec<DVec2> = (0..=24).map(|i| { let t = (1. - (PI * i as f64 / 24.).cos()) / 2.; v(34. * (t - 0.5), 8. * t * (1. - t) + 3.4 * (0.2969 * t.sqrt() - 0.126 * t - 0.3516 * t * t + 0.2843 * t * t * t) * 5. / 2. + 0.4) }).collect();
    let lo: Vec<DVec2> = up.iter().map(|p| v(p.x, p.y - 1. - 4. * (0.25 - (p.x / 34.).powi(2)))).collect();
    let mut s = Sketch::new();
    let a: Vec<_> = up.iter().map(|q| s.add_point(*q)).collect();
    let b: Vec<_> = lo.iter().map(|q| s.add_point(*q)).collect();
    s.add_spline(a.clone(), false, false); s.add_spline(b.clone(), false, false);
    s.add_line(a[0], b[0], false); s.add_line(a[24], b[24], false);
    let s = sk(&mut d, StdPlane::Right, s);
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 120., ..Default::default() } });
    let (w, v0) = (std::time::Instant::now(), mass(&d));
    println!("built {:?} {} triangles", w.elapsed(), out(&d).mesh.indices.len() / 3);
    for (k, a) in [(FlexKind::Twisting, 24.), (FlexKind::Tapering, -0.25), (FlexKind::Bending, 14.)] {
        let mut e = flex(k, a);
        if let Extra::Flex { hold, .. } = &mut e { *hold = FlexHold::First; }
        x(&mut d, e);
        let w = std::time::Instant::now();
        assert_eq!(out(&d).solid_count, 1);
        println!("{k:?} {:?}", w.elapsed());
        if k == FlexKind::Twisting { near(mass(&d), v0, v0 * 1e-3) }
    }
}
