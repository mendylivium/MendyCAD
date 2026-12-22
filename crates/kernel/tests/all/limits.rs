//! What once could not be done.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;
use std::sync::Arc;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn poly(p: &[DVec2], closed: bool) -> Sketch {
    let mut s = Sketch::new();
    let ids: Vec<_> = p.iter().map(|q| s.add_point(*q)).collect();
    for i in 0..ids.len() - if closed { 0 } else { 1 } { s.add_line(ids[i], ids[(i + 1) % ids.len()], false); }
    s
}
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch { poly(&[v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)], true) }
fn ngon(n: usize, r: f64) -> Sketch { poly(&(0..n).map(|i| { let a = 2. * PI * i as f64 / n as f64; v(r * a.cos(), r * a.sin()) }).collect::<Vec<_>>(), true) }
fn circle(x: f64, y: f64, r: f64) -> Sketch { let mut s = Sketch::new(); let c = s.add_point(v(x, y)); s.add_entity(EntityKind::Circle { center: c, radius: r }, false); s }
fn on(d: &mut Document, p: StdPlane, z: f64, s: Sketch) -> FeatureId {
    let plane = if z == 0. { PlaneRef::Std(p) } else { PlaneRef::Feature(d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(p), offset: z, flip: false })) };
    d.add_feature(FeatureKind::Sketch { plane, sketch: s })
}
fn x(d: &mut Document, e: Extra) -> FeatureId { d.add_feature(FeatureKind::Extra(e)) }
fn surf(d: &mut Document, op: SurfOp, f: impl FnOnce(&mut Surf)) -> FeatureId { let mut s = Surf::new(op); f(&mut s); x(d, Extra::Surf(s)) }
fn boss(d: &mut Document, s: FeatureId, depth: f64) { d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth, ..Default::default() } }); }
#[track_caller] fn out(d: &Document) -> BuildOutput { let o = Kernel::new().rebuild(d, None); assert!(o.errors.is_empty(), "{:?}", o.errors); o }
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn mass(d: &Document) -> f64 { let mut k = Kernel::new(); k.rebuild(d, None); k.body_props().iter().map(|b| b.volume).sum() }
fn bounds(o: &BuildOutput) -> (DVec3, DVec3) { o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| { let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64); (a.min(q), b.max(q)) }) }
fn edge(o: &BuildOutput, p: DVec3) -> EdgeRef { o.edges.iter().map(|e| e.edge_ref()).min_by(|a, b| a.mid.distance(p).total_cmp(&b.mid.distance(p))).unwrap() }
fn plate(d: &mut Document, s: Sketch) { let i = on(d, StdPlane::Front, 0., s); x(d, Extra::SheetBase { sketch: i, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: false, reverse: false, allow: Default::default() }); }
fn flange(e: Vec<EdgeRef>) -> Extra { Extra::EdgeFlange { edges: e, length: 25., angle_deg: 90., radius: None, place: FlangePlace::BendOutside, start: 0., end: 0., reverse: false, miter: None, relief: false, corner: 0., how: Default::default() } }
fn flat(d: &Document) -> BuildOutput { let mut d = d.clone(); x(&mut d, Extra::FlatPattern {}); out(&d) }
fn points(d: &mut Document, at: &[(f64, f64)]) -> FeatureId {
    let o = out(d);
    let top = o.faces.iter().filter(|f| f.planar && f.normal.z > 0.9).max_by(|a, b| a.area.total_cmp(&b.area)).unwrap();
    let fr = top.frame();
    let mut s = Sketch::new();
    for q in at { let p = s.add_point(fr.to_local(DVec3::new(q.0, q.1, 2.))); s.add_entity(EntityKind::Point { p }, false); }
    d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top.face_ref()), sketch: s })
}

#[test] fn mirrored_and_scaled_sheets_unbend() {
    // Away from the plane: two sheets. On it: one.
    for x0 in [10., 0.] {
        let mut d = Document::new("t");
        plate(&mut d, rect(x0, 0., x0 + 60., 40.));
        let e = edge(&out(&d), DVec3::new(x0 + 60., 20., 2.));
        x(&mut d, flange(vec![e]));
        let e = edge(&out(&d), DVec3::new(x0 + 30., 40., 2.));
        x(&mut d, flange(vec![e]));
        let one = flat(&d).volume;
        d.add_feature(FeatureKind::Mirror { features: vec![], plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() });
        let o = out(&d);
        assert_eq!(o.solid_count, if x0 > 1. { 2 } else { 1 });
        let f = flat(&d);
        assert_eq!(f.solid_count, o.solid_count);
        near(f.volume, 2. * one, 0.5);
        near(bounds(&f).1.z - bounds(&f).0.z, 2., 1e-3);
        let (a, b) = bounds(&f);
        near(a.x, -b.x, 1e-3);
        assert_eq!({ let mut k = Kernel::new(); k.rebuild(&d, None); k.flat_pattern().unwrap().bends.len() }, 4);
    }
    let mut d = Document::new("t");
    plate(&mut d, rect(0., 0., 60., 40.));
    let e = edge(&out(&d), DVec3::new(60., 20., 2.));
    x(&mut d, flange(vec![e]));
    let one = flat(&d).volume;
    x(&mut d, Extra::Scale { bodies: vec![], factor: 1.5, about_center: true, each: None });
    let f = flat(&d);
    near(f.volume, one * 1.5f64.powi(3), 0.5);
    near(bounds(&f).1.z - bounds(&f).0.z, 3., 1e-3);
}

#[test] fn presses_a_part() {
    for (holes, reverse) in [(false, false), (true, false), (false, true)] {
        let mut tool = Document::new("tool");
        let s = on(&mut tool, StdPlane::Front, 0., rect(-15., -10., 15., 10.));
        boss(&mut tool, s, 6.);
        let o = out(&tool);
        let e = o.edges.iter().filter(|e| e.points.iter().all(|p| p.z > 5.9)).map(|e| e.edge_ref()).collect();
        tool.add_feature(FeatureKind::Fillet { radius: 3., edges: e, faces: vec![], more: Default::default() });
        if holes {
            let top = out(&tool).faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
            tool.paints.push(mendy_document::looks::Paint { on: mendy_document::looks::Target::Face(top), look: mendy_document::looks::Appearance { name: "red".into(), color: [1., 0., 0.], metallic: 0., roughness: 0.5, transparency: 0., glow: 0., texture: None } });
        }
        let mut d = Document::new("t");
        plate(&mut d, rect(0., 0., 120., 80.));
        let sketch = points(&mut d, &[(30., 40.), (90., 40.)]);
        let before = out(&d).volume;
        x(&mut d, Extra::Form { sketch, shape: FormShape::Own, length: 0., width: 0., height: 0., angle_deg: 30., reverse, part: Arc::new(tool), path: String::new() });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        let (a, b) = bounds(&o);
        near(b.z - a.z, 8., if holes { 2.1 } else { 0.02 });
        assert!(o.volume > before + 100. || holes, "{before} {}", o.volume);
        let f = flat(&d);
        near(f.volume, before, 1.);
    }
    let mut d = Document::new("t");
    plate(&mut d, rect(0., 0., 120., 80.));
    let sketch = points(&mut d, &[(30., 40.)]);
    x(&mut d, Extra::Form { sketch, shape: FormShape::Own, length: 0., width: 0., height: 0., angle_deg: 0., reverse: false, part: Default::default(), path: String::new() });
    assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1);
}

#[test] fn lofts_between_any_outlines() {
    let slot = || { let mut s = Sketch::new(); let p = [(-40., -20.), (40., -20.), (40., 20.), (-40., 20.)].map(|q| s.add_point(v(q.0, q.1))); let (a, b) = (s.add_point(v(40., 0.)), s.add_point(v(-40., 0.))); s.add_line(p[0], p[1], false); s.add_entity(EntityKind::Arc { center: a, start: p[1], end: p[2] }, false); s.add_line(p[2], p[3], false); s.add_entity(EntityKind::Arc { center: b, start: p[3], end: p[0] }, false); s };
    let egg = || { let mut s = Sketch::new(); let p: Vec<_> = (0..8).map(|i| { let a = 2. * PI * i as f64 / 8.; s.add_point(v(60. * a.cos(), 40. * a.sin())) }).collect(); s.add_spline(p, true, false); s };
    let all: [(&str, Sketch, Sketch); 6] = [("3 to 5", ngon(3, 60.), ngon(5, 40.)), ("4 to 6", rect(-60., -40., 60., 40.), ngon(6, 30.)), ("slot to square", slot(), rect(-25., -25., 25., 25.)), ("slot to circle", slot(), circle(0., 0., 25.)), ("egg to square", egg(), rect(-20., -20., 20., 20.)), ("rect to slot", rect(-80., -50., 80., 50.), slot())];
    for (name, one, two) in all {
        let mut d = Document::new("t");
        let a = on(&mut d, StdPlane::Front, 0., one);
        let b = on(&mut d, StdPlane::Front, 90., two);
        x(&mut d, Extra::LoftedBend { from: a, to: b, thickness: 1., radius: 1., k: 0.5, gap: 1., facets: 3., reverse: false });
        let o = Kernel::new().rebuild(&d, None);
        assert!(o.errors.is_empty(), "{name} {:?}", o.errors);
        assert_eq!(o.solid_count, 1, "{name}");
        x(&mut d, Extra::FlatPattern {});
        let f = Kernel::new().rebuild(&d, None);
        assert!(f.errors.is_empty(), "{name} {:?}", f.errors);
        assert!((f.volume / o.volume - 1.).abs() < 0.03, "{name}");
    }
}

#[test] fn shells_a_surface() {
    for outward in [false, true] {
        let mut d = Document::new("t");
        let s = on(&mut d, StdPlane::Front, 0., rect(0., 0., 40., 30.));
        boss(&mut d, s, 20.);
        let o = out(&d);
        let top = o.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
        x(&mut d, Extra::DeleteFace { faces: vec![top], patch: false });
        let o = out(&d);
        assert_eq!(o.solid_count, 0);
        let side = o.faces.iter().find(|f| f.planar && f.normal.x.abs() > 0.9 && f.center.x > 20.).unwrap().face_ref();
        d.add_feature(FeatureKind::Shell { thickness: 1., faces: vec![side], outward, thick: vec![] });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        assert!(o.volume > 2700. && o.volume < 3600., "{outward} {}", o.volume);
        assert!(o.bodies.iter().all(|b| !b.surface));
    }
}

#[test] fn wraps_by_length_on_a_ball() {
    for deboss in [false, true] { for hole in [false, true] {
        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let (a, b, c) = (s.add_point(v(0., -20.)), s.add_point(v(0., 20.)), s.add_point(v(0., 0.)));
        s.add_line(a, b, false);
        s.add_entity(EntityKind::Arc { center: c, start: a, end: b }, false);
        let (p, q) = (s.add_point(v(0., -30.)), s.add_point(v(0., 30.)));
        s.add_line(p, q, true);
        let s = on(&mut d, StdPlane::Front, 0., s);
        d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 360., reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
        let o = out(&d);
        let face = o.faces.iter().find(|f| !f.planar).unwrap().face_ref();
        let was = mass(&d);
        // As far round as a circle of this radius reaches when it is laid on.
        let mut s = circle(0., 0., 15.);
        if hole { let c = s.add_point(v(0., 0.)); s.add_entity(EntityKind::Circle { center: c, radius: 6. }, false); }
        let s = on(&mut d, StdPlane::Right, 40., s);
        x(&mut d, Extra::Wrap { sketch: s, face: Some(face), thickness: 1., deboss, scribe: false });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        let cap = |r: f64| 2. * PI * (1. - (r / 20.).cos()) / 3. * if deboss { 8000. - 19f64.powi(3) } else { 21f64.powi(3) - 8000. };
        let want = cap(15.) - if hole { cap(6.) } else { 0. };
        near((mass(&d) - was).abs(), want, want * 0.03);
    } }
}

#[test] fn domes_and_free_forms() {
    // Smoothly up from a tube: half a ball, or lower.
    for (height, want) in [(0., 20.), (8., 8.)] {
        let mut d = Document::new("t");
        let c = on(&mut d, StdPlane::Front, 0., circle(0., 0., 20.));
        x(&mut d, Extra::SurfaceExtrude { sketch: c, depth: 30., mid_plane: false, reverse: false, second: false, depth2: 0., cap: false });
        let rim = edge(&out(&d), DVec3::new(-20., 0., 30.));
        surf(&mut d, SurfOp::Fill, |s| { s.edges = vec![rim]; s.option = true; s.value = height });
        let o = out(&d);
        near(bounds(&o).1.z, 30. + want, 0.05);
        let cap = o.faces.iter().find(|f| f.center.z > 30.5).unwrap();
        if height == 0. { near(cap.area, 2. * PI * 400., 2.) }
        // And closed below, it is a solid.
        let low = edge(&o, DVec3::new(-20., 0., 0.));
        surf(&mut d, SurfOp::Fill, |s| s.edges = vec![low]);
        let m = out(&d).bodies.iter().map(|b| BodyMark { center: b.center, volume: b.volume, surface: true }).collect();
        surf(&mut d, SurfOp::Knit, |s| s.bodies = m);
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        near(mass(&d), PI * 400. * 30. + 2. / 3. * PI * 400. * want, 60.);
    }
    // Over a box
    let mut d = Document::new("t");
    let s = on(&mut d, StdPlane::Front, 0., rect(0., 0., 40., 30.));
    boss(&mut d, s, 20.);
    let top = out(&d).faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
    x(&mut d, Extra::DeleteFace { faces: vec![top], patch: false });
    let o = out(&d);
    let rim: Vec<EdgeRef> = [(20., 0.), (40., 15.), (20., 30.), (0., 15.)].iter().map(|p| edge(&o, DVec3::new(p.0, p.1, 20.))).collect();
    surf(&mut d, SurfOp::Fill, |s| { s.edges = rim; s.option = true; s.merge = true; s.value = 10. });
    let o = out(&d);
    assert_eq!(o.solid_count, 1);
    near(bounds(&o).1.z, 30., 0.05);
    // Freeform
    for (h, flip) in [(5., false), (4., true)] {
        let mut d = Document::new("t");
        let s = on(&mut d, StdPlane::Front, 0., rect(0., 0., 60., 40.));
        boss(&mut d, s, 20.);
        let was = mass(&d);
        let top = out(&d).faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
        surf(&mut d, SurfOp::Freeform, |s| { s.faces = vec![top]; s.flip = flip; s.bumps = vec![[50., 50., h, 0.]] });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        // A hill of this shape holds a quarter of its cylinder.
        near((mass(&d) - was) * if flip { -1. } else { 1. }, PI * 400. * h / 4., 4.);
        if !flip { near(bounds(&o).1.z, 25., 0.05) }
        // It can be shelled and cut.
        let c = on(&mut d, StdPlane::Front, 0., circle(30., 20., 4.));
        d.add_feature(FeatureKind::Extrude { sketch: c, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, reverse: true, dir2: Some((EndCondition::ThroughAll, 0.)), ..Default::default() } });
        assert!(out(&d).volume < was + 2000.);
    }
    // On a cylinder
    let mut d = Document::new("t");
    let s = on(&mut d, StdPlane::Front, 0., circle(0., 0., 20.));
    boss(&mut d, s, 60.);
    let side = out(&d).faces.iter().find(|f| !f.planar).unwrap().face_ref();
    let was = mass(&d);
    surf(&mut d, SurfOp::Freeform, |s| { s.faces = vec![side]; s.bumps = vec![[50., 50., 3., 12.], [20., 30., 2., 8.]] });
    assert!(mass(&d) > was + 200.);
}

#[test] fn replaces_a_round_face() {
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let (a, b, c, e) = (s.add_point(v(-20., 0.)), s.add_point(v(20., 0.)), s.add_point(v(20., 20.)), s.add_point(v(-20., 20.)));
    let m = s.add_point(v(0., 0.));
    s.add_line(a, b, false); s.add_line(b, c, false); s.add_line(e, a, false);
    let _ = m;
    let o = s.add_point(v(0., 0.));
    s.add_entity(EntityKind::Arc { center: o, start: c, end: e }, false);
    let i = on(&mut d, StdPlane::Front, 0., s);
    boss(&mut d, i, 30.);
    let round = out(&d).faces.iter().find(|f| !f.planar).unwrap().face_ref();
    let l = on(&mut d, StdPlane::Front, 0., poly(&[v(-50., 40.), v(50., 50.)], false));
    x(&mut d, Extra::SurfaceExtrude { sketch: l, depth: 100., mid_plane: true, reverse: false, second: false, depth2: 0., cap: false });
    let m = out(&d).bodies.iter().find(|b| b.surface).map(|b| BodyMark { center: b.center, volume: b.volume, surface: true }).unwrap();
    surf(&mut d, SurfOp::ReplaceFace, |s| { s.faces = vec![round]; s.tools = vec![m] });
    let o = out(&d);
    near(o.volume, 40. * 45. * 30., 1.);
    assert_eq!(o.solid_count, 1);
}

#[test] fn repeats_a_flex() {
    let mut d = Document::new("t");
    let s = on(&mut d, StdPlane::Right, 20., rect(-4., -2., 4., 2.));
    boss(&mut d, s, 80.);
    let Extra::Flex { bodies, axis, factor, distance, turn_deg, trim1, trim2, shift, hold, reverse, .. } = ExtraKind::Flex.draft() else { unreachable!() };
    let f = x(&mut d, Extra::Flex { bodies, kind: FlexKind::Twisting, angle_deg: 40., factor, distance, axis, turn_deg, trim1, trim2, shift, hold, reverse });
    assert!(d.get(f).unwrap().kind.is_tool_feature());
    let one = mass(&d);
    d.add_feature(FeatureKind::CircularPattern { features: vec![f], axis: AxisRef::Std(StdAxis::Z), reverse: false, angle_deg: 360., count: 3, equal_spacing: true, more: Default::default() });
    let o = out(&d);
    assert_eq!(o.solid_count, 3);
    near(mass(&d), 3. * one, 1.);
    assert!(o.flexed.contains_key(&f));
}

/// A gear made smaller that keeps its width: what is round stays round, what
/// is across becomes elliptic, and more can be built on it.
#[test] fn scales_each_way() {
    let mut d = Document::new("t");
    let mut s = ngon(24, 30.);
    let c = s.add_point(v(0., 0.));
    s.add_entity(EntityKind::Circle { center: c, radius: 8. }, false);
    let s = on(&mut d, StdPlane::Front, 0., s);
    boss(&mut d, s, 20.);
    let one = out(&d).volume;
    let scaled = |each: [f64; 3], about_center: bool| {
        let mut d = d.clone();
        x(&mut d, Extra::Scale { bodies: vec![], factor: 1., about_center, each: Some(each) });
        d
    };
    let mut small = scaled([0.3, 0.3, 1.], false);
    let o = out(&small);
    near(o.volume, one * 0.09, 1e-2);
    let (a, b) = bounds(&o);
    near(b.z - a.z, 20., 1e-6);
    near(b.x - a.x, 18., 1e-6);
    // The bore can still be mated and dimensioned.
    let bore = o.faces.iter().find(|f| !f.planar).unwrap();
    near(bore.radius.unwrap(), 2.4, 1e-6);
    near(bore.axis.unwrap().1.z.abs(), 1., 1e-9);
    let e = o.edges.iter().filter(|e| e.points.iter().all(|p| p.z > 19.9 && p.truncate().length() < 2.5)).map(|e| e.edge_ref()).collect::<Vec<_>>();
    assert_eq!(e.len(), 1);
    small.add_feature(FeatureKind::Fillet { radius: 0.5, edges: e, faces: vec![], more: Default::default() });
    assert!(out(&small).volume < o.volume - 0.1);
    for (each, center) in [([2., 1., 1.], true), ([1.5, 0.5, 2.], true), ([1., 1., 0.25], true), ([2., 2., 2.], false)] {
        let o = out(&scaled(each, center));
        let (a, b) = bounds(&o);
        near(o.volume, one * each[0] * each[1] * each[2], 0.5);
        near(b.x - a.x, 60. * each[0], 1e-3);
        near(b.z - a.z, 20. * each[2], 1e-3);
    }
    // Round ones of every kind: a ball, a ring and a cone.
    let mut s = Sketch::new();
    let p = [v(0., -10.), v(10., 0.), v(0., 10.)].map(|q| s.add_point(q));
    let c = s.add_point(v(0., 0.));
    s.add_entity(EntityKind::Arc { center: c, start: p[0], end: p[2] }, false);
    s.add_line(p[2], p[0], false);
    let (low, high) = (s.add_point(v(0., -20.)), s.add_point(v(0., 20.)));
    s.add_line(low, high, true);
    let mut d = Document::new("t");
    let f = on(&mut d, StdPlane::Front, 0., s);
    d.add_feature(FeatureKind::Revolve { sketch: f, cut: false, angle_deg: 360., reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
    let one = out(&d).volume;
    x(&mut d, Extra::Scale { bodies: vec![], factor: 1., about_center: true, each: Some([1., 1.5, 0.5]) });
    let o = out(&d);
    near(o.volume, one * 0.75, 0.5);
    let (a, b) = bounds(&o);
    near(b.y - a.y, 30., 0.02);
    near(b.z - a.z, 10., 0.1);
    // Not a number, or nothing left of it.
    let mut d = scaled([1., 0., 1.], true);
    assert_eq!(Kernel::new().rebuild(&d, None).errors.len(), 1);
    // As equations see it.
    let Some(FeatureKind::Extra(e)) = d.features.last_mut().map(|f| &mut f.kind) else { panic!() };
    assert_eq!(e.numbers().iter().map(|n| n.0).collect::<Vec<_>>(), ["X", "Y", "Z"]);
}
