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
fn spline(p: &[DVec2]) -> Sketch { let mut s = Sketch::new(); let ids: Vec<_> = p.iter().map(|q| s.add_point(*q)).collect(); s.add_spline(ids, false, false); s }
fn on(d: &mut Document, p: StdPlane, z: f64, s: Sketch) -> FeatureId {
    let plane = if z == 0. { PlaneRef::Std(p) } else { PlaneRef::Feature(d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(p), offset: z, flip: false })) };
    d.add_feature(FeatureKind::Sketch { plane, sketch: s })
}
fn surf(d: &mut Document, op: SurfOp, f: impl FnOnce(&mut Surf)) -> FeatureId { let mut s = Surf::new(op); f(&mut s); d.add_feature(FeatureKind::Extra(Extra::Surf(s))) }
#[track_caller] fn out(d: &Document) -> BuildOutput { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o }
#[track_caller] fn fails(d: &Document) { assert!(!Kernel::new().rebuild(d, None).errors.is_empty()) }
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn area(o: &BuildOutput) -> f64 { o.faces.iter().map(|f| f.area).sum() }
fn sheets(o: &BuildOutput) -> Vec<BodyMark> { o.bodies.iter().filter(|b| b.surface).map(|b| BodyMark { center: b.center, volume: b.volume, surface: true }).collect() }
fn edge(o: &BuildOutput, p: DVec3) -> EdgeRef { o.edges.iter().map(|e| e.edge_ref()).min_by(|a, b| a.mid.distance(p).total_cmp(&b.mid.distance(p))).unwrap() }
fn face(o: &BuildOutput, n: DVec3) -> FaceRef { o.faces.iter().find(|f| f.planar && f.normal.dot(n) > 0.99).unwrap().face_ref() }
fn cube(d: &mut Document, w: f64, h: f64, t: f64) { let s = on(d, StdPlane::Front, 0., rect(0., 0., w, h)); d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: t, ..Default::default() } }); }
fn plate(d: &mut Document, z: f64, s: Sketch) -> FeatureId { let i = on(d, StdPlane::Front, z, s); surf(d, SurfOp::Planar, |s| s.sketches = vec![i]) }

#[test] fn makes_them() {
    // Revolve
    for (angle, flip, both) in [(360., false, false), (90., true, false), (90., false, true)] {
        let mut d = Document::new("t");
        let mut s = poly(&[v(20., 0.), v(20., 30.)], false);
        let a = s.add_point(v(0., 0.)); let b = s.add_point(v(0., 10.)); s.add_line(a, b, true);
        let i = on(&mut d, StdPlane::Front, 0., s);
        surf(&mut d, SurfOp::Revolve, |s| { s.sketches = vec![i]; s.value = angle; s.flip = flip; s.option = both });
        near(area(&out(&d)), 2. * PI * 20. * 30. * angle / 360., 0.01);
    }
    // Sweep
    let mut d = Document::new("t");
    let p = on(&mut d, StdPlane::Right, 0., poly(&[v(-5., 0.), v(5., 0.)], false));
    let c = on(&mut d, StdPlane::Front, 0., poly(&[v(0., 0.), v(100., 0.)], false));
    surf(&mut d, SurfOp::Sweep, |s| { s.sketches = vec![p]; s.sketches2 = vec![c] });
    near(area(&out(&d)), 1000., 0.01);
    // Loft, open and closed
    for ruled in [false, true] {
        let mut d = Document::new("t");
        let a = on(&mut d, StdPlane::Front, 0., circle(0., 0., 20.));
        let b = on(&mut d, StdPlane::Front, 50., circle(0., 0., 20.));
        surf(&mut d, SurfOp::Loft, |s| { s.sketches = vec![a, b]; s.option = ruled });
        let o = out(&d);
        near(area(&o), 2. * PI * 20. * 50., 1.);
        assert_eq!(o.solid_count, 0);
        let mut d = Document::new("t");
        let all: Vec<_> = [0., 20., 40.].iter().map(|z| on(&mut d, StdPlane::Front, *z, spline(&[v(0., 0.), v(20., 5. + z / 4.), v(40., 0.)]))).collect();
        surf(&mut d, SurfOp::Loft, |s| { s.sketches = all; s.option = ruled });
        assert!(area(&out(&d)) > 1600.);
    }
    // Planar, with a hole, and from edges
    let mut d = Document::new("t");
    let mut s = rect(0., 0., 40., 30.); let c = s.add_point(v(20., 15.)); s.add_entity(EntityKind::Circle { center: c, radius: 5. }, false);
    plate(&mut d, 0., s);
    near(area(&out(&d)), 1200. - PI * 25., 0.01);
}

#[test] fn network() {
    let mut d = Document::new("t");
    let f = |x: f64, y: f64| 10. * (x / 40. * PI).sin() * (1. + y / 40.);
    // Direction 1: along x, at y = 0, 20, 40 (Top planes look along y).
    let one: Vec<_> = [0., 20., 40.].iter().map(|z| on(&mut d, StdPlane::Front, *z, spline(&(0..=8).map(|i| { let x = i as f64 * 5.; v(x, f(x, *z)) }).collect::<Vec<_>>()))).collect();
    let two: Vec<_> = [0., 20., 40.].iter().map(|x| { let right = StdPlane::Right.frame(); let pts: Vec<DVec2> = (0..=4).map(|i| { let z = i as f64 * 10.; right.to_local(DVec3::new(*x, f(*x, z), z)) }).collect(); on(&mut d, StdPlane::Right, *x, if *x == 20. { spline(&pts) } else { poly(&[pts[0], pts[4]], false) }) }).collect();
    surf(&mut d, SurfOp::Boundary, |s| { s.sketches = one.clone(); s.sketches2 = two });
    let o = out(&d);
    assert!(area(&o) > 1700. && area(&o) < 2500., "{}", area(&o));
    let mut e = Document::new("t");
    let one: Vec<_> = [0., 20., 40.].iter().map(|z| on(&mut e, StdPlane::Front, *z, spline(&[v(0., 0.), v(20., 10.), v(40., 0.)]))).collect();
    surf(&mut e, SurfOp::Boundary, |s| s.sketches = one);
    out(&e);
}

#[test] fn fills_and_knits() {
    // The open top of a box, closed and made solid.
    for tangent in [false, true] {
        let mut d = Document::new("t");
        cube(&mut d, 40., 30., 20.);
        let o = out(&d);
        let top = face(&o, DVec3::Z);
        d.add_feature(FeatureKind::Extra(Extra::DeleteFace { faces: vec![top], patch: false }));
        let o = out(&d);
        assert_eq!(o.solid_count, 0);
        let rim: Vec<EdgeRef> = [(20., 0.), (40., 15.), (20., 30.), (0., 15.)].iter().map(|p| edge(&o, DVec3::new(p.0, p.1, 20.))).collect();
        let mut e = d.clone();
        surf(&mut e, SurfOp::Fill, |s| { s.edges = rim.clone(); s.option = tangent });
        let o2 = out(&e);
        assert_eq!(o2.bodies.len(), 2);
        let all = sheets(&o2);
        if tangent {
            // Up like the walls, over the middle, down again.
            let top = o2.mesh.positions.iter().map(|p| p[2]).fold(0., f32::max);
            assert!(top > 30. && top < 50., "{top}");
        }
        {
            surf(&mut e, SurfOp::Knit, |s| s.bodies = all);
            let o = out(&e);
            assert_eq!(o.solid_count, 1);
            if tangent { assert!(o.volume > 27000., "{}", o.volume) } else { near(o.volume, 24000., 0.5) }
        }
        surf(&mut d, SurfOp::Fill, |s| { s.edges = rim; s.option = tangent; s.merge = true });
        let o = out(&d);
        assert_eq!(o.solid_count, 1, "tangent {tangent}");
        if !tangent { near(o.volume, 24000., 0.5) }
    }
    // Smoothly over the end of a cone: a dome.
    for slope in [20., 45., 70., 85., 90f64] { for tangent in [false, true] {
        let mut d = Document::new("t");
        let mut s = poly(&[v(20. + 30. / slope.to_radians().tan(), 0.), v(20., 30.)], false);
        let a = s.add_point(v(0., 0.)); let b = s.add_point(v(0., 10.)); s.add_line(a, b, true);
        let c = on(&mut d, StdPlane::Front, 0., s);
        surf(&mut d, SurfOp::Revolve, |s| s.sketches = vec![c]);
        let o = out(&d);
        let rim = o.edges.iter().map(|e| e.edge_ref()).find(|e| (e.mid.y - 30.).abs() < 1e-6).unwrap();
        surf(&mut d, SurfOp::Fill, |s| { s.edges = vec![rim]; s.option = tangent });
        let o = Kernel::new().rebuild(&d, None);
        let top = o.mesh.positions.iter().map(|p| p[1]).fold(0., f32::max);
        if slope == 90. && tangent { near(top as f64, 50., 0.05); assert!(o.errors.is_empty()); continue }
        assert!(o.errors.is_empty());
        if tangent { assert!(top > 33.) } else { near(top as f64, 30., 0.01) }
    } }
    // Not touching
    let mut d = Document::new("t");
    plate(&mut d, 0., rect(0., 0., 10., 10.)); plate(&mut d, 5., rect(0., 0., 10., 10.));
    let m = sheets(&out(&d));
    surf(&mut d, SurfOp::Knit, |s| s.bodies = m);
    fails(&d);
}

#[test] fn offsets_and_mid() {
    let mut d = Document::new("t");
    cube(&mut d, 40., 30., 20.);
    let o = out(&d);
    let (top, right, bottom) = (face(&o, DVec3::Z), face(&o, DVec3::X), face(&o, -DVec3::Z));
    let mut e = d.clone();
    surf(&mut e, SurfOp::Offset, |s| { s.faces = vec![top]; s.value = 7. });
    let p = out(&e);
    let f = p.faces.iter().filter(|f| (f.center.z - 27.).abs() < 1e-6).count();
    assert_eq!(f, 1);
    let mut e = d.clone();
    surf(&mut e, SurfOp::Offset, |s| { s.faces = vec![top, right]; s.value = 5. });
    let p = out(&e);
    near(area(&p) - area(&o), 30. * (45. + 25.), 0.01);
    let mut e = d.clone();
    surf(&mut e, SurfOp::Offset, |s| { s.faces = vec![top]; s.value = 0. });
    near(area(&out(&e)) - area(&o), 1200., 0.01);
    surf(&mut d, SurfOp::MidSurface, |s| s.faces = vec![top, bottom]);
    assert!(out(&d).faces.iter().any(|f| (f.center.z - 10.).abs() < 1e-6 && (f.area - 1200.).abs() < 1e-3));
    // Of a tube
    let mut d = Document::new("t");
    let mut s = circle(0., 0., 20.); let c = s.add_point(v(0., 0.)); s.add_entity(EntityKind::Circle { center: c, radius: 10. }, false);
    let s = on(&mut d, StdPlane::Front, 0., s);
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 30., ..Default::default() } });
    let o = out(&d);
    for flip in [false, true] {
        let mut f: Vec<FaceRef> = o.faces.iter().filter(|f| !f.planar).map(|f| f.face_ref()).collect();
        if flip { f.reverse() }
        let mut e = d.clone();
        surf(&mut e, SurfOp::MidSurface, |s| s.faces = f);
        assert!(out(&e).faces.iter().any(|f| f.radius.is_some_and(|r| (r - 15.).abs() < 1e-6)));
    }
}

#[test] fn ruled_and_extended() {
    let mut d = Document::new("t");
    cube(&mut d, 40., 30., 20.);
    let o = out(&d);
    let e = edge(&o, DVec3::new(20., 0., 20.));
    for (mode, flip) in [(0, false), (1, false), (2, false), (2, true)] {
        let mut t = d.clone();
        surf(&mut t, SurfOp::Ruled, |s| { s.edges = vec![e]; s.mode = mode; s.flip = flip; s.value = 12.; s.plane = Some(PlaneRef::Std(StdPlane::Right)) ; if mode == 2 { s.plane = Some(PlaneRef::Std(StdPlane::Top)) } });
        near(area(&out(&t)) - area(&o), 480., 0.01);
    }
    for (op, linear) in [(SurfOp::Extend, false), (SurfOp::Extend, true)] {
        let mut d = Document::new("t");
        plate(&mut d, 0., rect(0., 0., 40., 30.));
        let o = out(&d);
        let e = [edge(&o, DVec3::new(20., 0., 0.)), edge(&o, DVec3::new(40., 15., 0.))];
        let mut t = d.clone();
        surf(&mut t, op, |s| { s.edges = vec![e[0]]; s.option = linear; s.value = 5. });
        near(area(&out(&t)), 40. * 35., 0.01);
        if !linear {
            surf(&mut d, op, |s| { s.edges = e.to_vec(); s.value = 5. });
            let o = out(&d);
            near(area(&o), 45. * 35., 0.01);
            assert_eq!(o.faces.len(), 1, "they became one");
        }
    }
    // Along a cylinder, round it, and a free form.
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let (c, a, b) = (s.add_point(v(0., 0.)), s.add_point(v(20., 0.)), s.add_point(v(0., 20.)));
    s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
    let i = on(&mut d, StdPlane::Front, 0., s);
    d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 30., mid_plane: false, reverse: false, second: false, depth2: 0., cap: false }));
    let o = out(&d);
    let h = 20. / 2f64.sqrt();
    for (p, want) in [(DVec3::new(h, h, 30.), PI * 10. * 36.), (DVec3::new(20., 0., 15.), (PI * 10. + 6.) * 30.)] {
        let mut t = d.clone();
        let e = edge(&o, p);
        surf(&mut t, SurfOp::Extend, |s| { s.edges = vec![e]; s.value = 6. });
        near(area(&out(&t)), want, 0.05);
    }
    let mut d = Document::new("t");
    let all: Vec<_> = [0., 20., 40.].iter().map(|z| on(&mut d, StdPlane::Front, *z, spline(&[v(0., 0.), v(20., 5. + z / 4.), v(40., 0.)]))).collect();
    surf(&mut d, SurfOp::Loft, |s| s.sketches = all);
    let o = out(&d);
    let a0 = area(&o);
    let top = o.edges.iter().map(|e| e.edge_ref()).max_by(|a, b| a.mid.z.total_cmp(&b.mid.z)).unwrap();
    surf(&mut d, SurfOp::Extend, |s| { s.edges = vec![top]; s.value = 5. });
    let a1 = area(&out(&d));
    assert!(a1 > a0 + 180. && a1 < a0 + 320., "{a0} {a1}");
}

#[test] fn trims() {
    let base = |d: &mut Document| { plate(d, 0., rect(-30., -20., 30., 20.)); };
    for flip in [false, true] {
        // By a plane
        let mut d = Document::new("t"); base(&mut d);
        let m = sheets(&out(&d));
        surf(&mut d, SurfOp::Trim, |s| { s.bodies = m; s.plane = Some(PlaneRef::Std(StdPlane::Right)); s.flip = flip });
        let o = out(&d);
        near(area(&o), 1200., 0.01);
        assert_eq!(o.bodies[0].center.x > 0., !flip);
        // By a closed sketch
        let mut d = Document::new("t"); base(&mut d);
        let m = sheets(&out(&d));
        let c = on(&mut d, StdPlane::Front, 30., circle(0., 0., 8.));
        surf(&mut d, SurfOp::Trim, |s| { s.bodies = m; s.sketches = vec![c]; s.flip = flip });
        near(area(&out(&d)), if flip { PI * 64. } else { 2400. - PI * 64. }, 0.01);
        // By another surface, and both by each other
        for both in [false, true] {
            let mut d = Document::new("t"); base(&mut d);
            let m = sheets(&out(&d));
            let l = on(&mut d, StdPlane::Top, 0., poly(&[v(10., -20.), v(10., 20.)], false));
            d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: l, depth: 40., mid_plane: true, reverse: false, second: false, depth2: 0., cap: false }));
            let o = out(&d);
            let t: Vec<BodyMark> = sheets(&o).into_iter().filter(|b| (b.center.x - 10.).abs() < 1e-6).collect();
            surf(&mut d, SurfOp::Trim, |s| { s.bodies = m; s.tools = t; s.flip = flip; s.option = both; s.merge = both });
            let o = out(&d);
            let kept = o.faces.iter().filter(|f| f.normal.z.abs() > 0.9).map(|f| f.area).sum::<f64>();
            assert!((kept - 800.).abs() < 0.01 || (kept - 1600.).abs() < 0.01, "{kept}");
            if both { near(area(&o) - kept, 800., 0.1); assert_eq!(o.bodies.len(), 1); }
        }
    }
    // Untrim: the hole, and all of it.
    let mut d = Document::new("t");
    let mut s = rect(0., 0., 40., 30.); let c = s.add_point(v(20., 15.)); s.add_entity(EntityKind::Circle { center: c, radius: 5. }, false);
    plate(&mut d, 0., s);
    let f = out(&d).faces[0].face_ref();
    surf(&mut d, SurfOp::Untrim, |s| s.faces = vec![f]);
    near(area(&out(&d)), 1200., 0.01);
    let mut d = Document::new("t");
    plate(&mut d, 0., circle(0., 0., 10.));
    let f = out(&d).faces[0].face_ref();
    surf(&mut d, SurfOp::Untrim, |s| { s.faces = vec![f]; s.option = false });
    near(area(&out(&d)), 400., 0.01);
}

#[test] fn cuts_solids() {
    for flip in [false, true] {
        let mut d = Document::new("t");
        cube(&mut d, 40., 30., 20.);
        let i = on(&mut d, StdPlane::Front, 0., spline(&[v(-10., 10.), v(20., 20.), v(50., 10.)]));
        d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 60., mid_plane: true, reverse: false, second: false, depth2: 0., cap: false }));
        let m = sheets(&out(&d));
        surf(&mut d, SurfOp::CutWith, |s| { s.tools = m; s.flip = flip });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        assert!(o.volume > 5000. && o.volume < 19000., "{}", o.volume);
        // Both parts make the whole.
        static SUM: std::sync::Mutex<f64> = std::sync::Mutex::new(0.);
        let mut sum = SUM.lock().unwrap(); *sum += o.volume;
        if flip { near(*sum, 24000., 0.5) }
        // By a plane
        let mut d = Document::new("t");
        cube(&mut d, 40., 30., 20.);
        let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: 10., flip: false });
        surf(&mut d, SurfOp::CutWith, |s| { s.plane = Some(PlaneRef::Feature(p)); s.flip = flip });
        near(out(&d).volume, if flip { 6000. } else { 18000. }, 0.01);
    }
    // A plane that misses
    let mut d = Document::new("t"); cube(&mut d, 40., 30., 20.);
    surf(&mut d, SurfOp::CutWith, |s| s.plane = Some(PlaneRef::Std(StdPlane::Right)));
    fails(&d);
    // Thickened cut
    let mut d = Document::new("t"); cube(&mut d, 40., 30., 20.);
    plate(&mut d, 10., rect(-5., -5., 45., 15.));
    let m = sheets(&out(&d));
    surf(&mut d, SurfOp::ThickenCut, |s| { s.bodies = m; s.value = 4.; s.option = true });
    let o = out(&d);
    near(o.volume, 24000. - 40. * 15. * 8., 0.1);
    assert_eq!(o.bodies.len(), 1);
}

#[test] fn replaces_a_face() {
    // By one above it, one that cuts into it.
    for z in [35., 12.] {
        let mut d = Document::new("t"); cube(&mut d, 40., 30., 20.);
        let top = face(&out(&d), DVec3::Z);
        let i = on(&mut d, StdPlane::Top, 0., spline(&[v(-10., -z), v(20., -z - 4.), v(50., -z)]));
        d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 100., mid_plane: true, reverse: false, second: false, depth2: 0., cap: false }));
        let m = sheets(&out(&d));
        surf(&mut d, SurfOp::ReplaceFace, |s| { s.faces = vec![top]; s.tools = m });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        assert!(o.volume > 1200. * z && o.volume < 1200. * (z + 4.1), "{z} {}", o.volume);
    }
}
/// Radiate Surface: out from a top edge, parallel to the Front plane, away
/// from the body; and out from a round edge, as a flat ring.
#[test] fn radiates() {
    let mut d = Document::new("t");
    cube(&mut d, 40., 30., 20.);
    let o = out(&d);
    let e = edge(&o, DVec3::new(20., 0., 20.));
    let mut t = d.clone();
    surf(&mut t, SurfOp::Radiate, |s| { s.edges = vec![e]; s.value = 12.; s.plane = Some(PlaneRef::Std(StdPlane::Front)) });
    let r = out(&t);
    near(area(&r) - area(&o), 480., 0.01);
    assert!(r.faces.iter().any(|f| (f.center - DVec3::new(20., -6., 20.)).length() < 1e-6), "away from the body: {:?}", r.faces.iter().map(|f| (f.center, f.normal, f.area)).collect::<Vec<_>>());
    let mut d = Document::new("t");
    let s = on(&mut d, StdPlane::Front, 0., circle(0., 0., 10.));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let o = out(&d);
    let top: Vec<EdgeRef> = o.edges.iter().map(|e| e.edge_ref()).filter(|e| (e.mid.z - 10.).abs() < 1e-6 && e.a.z > 9.99).collect();
    assert!(!top.is_empty(), "{:?}", o.edges.iter().map(|e| e.edge_ref()).collect::<Vec<_>>());
    surf(&mut d, SurfOp::Radiate, |s| { s.edges = top; s.value = 5.; s.plane = Some(PlaneRef::Std(StdPlane::Front)) });
    near(area(&out(&d)) - area(&o), PI * (225. - 100.), 0.5);
}

/// Extend up to a point or a surface, Trim that keeps every piece, and a
/// surface extruded with its ends capped.
#[test] fn surface_end_conditions() {
    let line = |a: DVec2, b: DVec2| poly(&[a, b], false);
    let wall = |d: &mut Document, s: Sketch| { let i = on(d, StdPlane::Front, 0., s); d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 40., mid_plane: true, reverse: false, second: false, depth2: 0., cap: false })) };
    for linear in [false, true] {
        let mut d = Document::new("t");
        plate(&mut d, 0., rect(0., 0., 40., 30.));
        let e = edge(&out(&d), DVec3::new(20., 0., 0.));
        let mut t = d.clone();
        surf(&mut t, SurfOp::Extend, |s| { s.edges = vec![e]; s.option = linear; s.mode = 2; s.point = Some(PointRef::At(DVec3::new(20., -7., 0.))) });
        near(area(&out(&t)), 40. * 37., 0.01);
        // To a plane, and to a wall that stands askew.
        let mut t = d.clone();
        let p = t.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 12., flip: true });
        surf(&mut t, SurfOp::Extend, |s| { s.edges = vec![e]; s.option = linear; s.mode = 3; s.plane = Some(PlaneRef::Feature(p)) });
        near(area(&out(&t)), 40. * 42., 0.01);
        let mut t = d.clone();
        wall(&mut t, line(v(-10., -5.), v(60., -20.)));
        let o = out(&t);
        let m = sheets(&o).into_iter().max_by(|a, b| b.center.y.total_cmp(&a.center.y)).unwrap();
        surf(&mut t, SurfOp::Extend, |s| { s.edges = vec![e]; s.option = linear; s.mode = 3; s.tools = vec![m] });
        let long = 40. * (70f64 * 70. + 15. * 15.).sqrt();
        near(area(&out(&t)) - long, 40. * 30. + 40. * (5. + 15. / 70. * 30.), 0.01);
        // It cannot be reached.
        let mut t = d.clone();
        surf(&mut t, SurfOp::Extend, |s| { s.edges = vec![e]; s.option = linear; s.mode = 3; s.plane = Some(PlaneRef::Std(StdPlane::Front)) });
        fails(&t);
    }
    // Round a cylinder to a point on it, 30 degrees on.
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let (c, a, b) = (s.add_point(v(0., 0.)), s.add_point(v(20., 0.)), s.add_point(v(0., 20.)));
    s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
    let i = on(&mut d, StdPlane::Front, 0., s);
    d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 30., mid_plane: false, reverse: false, second: false, depth2: 0., cap: false }));
    let e = edge(&out(&d), DVec3::new(20., 0., 15.));
    let q = -PI / 6.;
    surf(&mut d, SurfOp::Extend, |s| { s.edges = vec![e]; s.mode = 2; s.point = Some(PointRef::At(DVec3::new(20. * q.cos(), 20. * q.sin(), 10.))) });
    near(area(&out(&d)), 30. * 20. * (PI / 2. + PI / 6.), 0.1);
    // Both pieces stay.
    let mut d = Document::new("t");
    plate(&mut d, 0., rect(-30., -20., 30., 20.));
    let m = sheets(&out(&d));
    surf(&mut d, SurfOp::Trim, |s| { s.bodies = m; s.plane = Some(PlaneRef::Std(StdPlane::Right)); s.mode = 2 });
    let o = out(&d);
    near(area(&o), 2400., 0.01);
    assert_eq!(o.bodies.len(), 2);
    // Caps: a solid, with the hole in it. An open contour has no ends to close.
    let mut d = Document::new("t");
    let mut s = rect(0., 0., 40., 30.);
    let c = s.add_point(v(20., 15.));
    s.add_entity(EntityKind::Circle { center: c, radius: 5. }, false);
    let i = on(&mut d, StdPlane::Front, 0., s);
    d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 10., mid_plane: false, reverse: false, second: false, depth2: 0., cap: true }));
    let o = out(&d);
    near(o.volume, (1200. - PI * 25.) * 10., 1e-3);
    assert!(o.bodies.iter().all(|b| !b.surface));
    let mut d = Document::new("t");
    let i = on(&mut d, StdPlane::Front, 0., line(v(0., 0.), v(10., 0.)));
    d.add_feature(FeatureKind::Extra(Extra::SurfaceExtrude { sketch: i, depth: 10., mid_plane: false, reverse: false, second: false, depth2: 0., cap: true }));
    fails(&d);
}
