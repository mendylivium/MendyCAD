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
fn sk(d: &mut Document, s: Sketch) -> FeatureId { d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s }) }
fn x(d: &mut Document, e: Extra) -> FeatureId { d.add_feature(FeatureKind::Extra(e)) }
#[track_caller] fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
#[track_caller] fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
fn base(sketch: FeatureId) -> Extra { Extra::SheetBase { sketch, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: false, reverse: false, allow: Default::default() } }
fn edge(o: &BuildOutput, at: DVec3) -> EdgeRef { o.edges.iter().map(|e| e.edge_ref()).min_by(|a, b| a.mid.distance(at).total_cmp(&b.mid.distance(at))).unwrap() }
fn flange(edges: Vec<EdgeRef>, place: FlangePlace, angle_deg: f64, reverse: bool) -> Extra { Extra::EdgeFlange { edges, length: 25., angle_deg, radius: None, place, start: 0., end: 0., reverse, miter: None, relief: false, corner: 0., how: Default::default() } }
fn size(o: &BuildOutput) -> DVec3 {
    let (a, b) = o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| { let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64); (a.min(q), b.max(q)) });
    b - a
}

#[test] fn strip_with_bends_unrolls() {
    for reverse in [false, true] {
        let mut d = Document::new("t");
        let s = sk(&mut d, poly(&[v(0., 0.), v(50., 0.), v(50., 30.), v(90., 30.)], false));
        x(&mut d, Extra::SheetBase { sketch: s, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: true, reverse, allow: Default::default() });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        // A left and a right turn: one outside, one inside.
        let flat = 50. + 30. + 40. - 2. * 5. - 2. * 3.;
        let bends = 2. * PI / 2.;
        near(o.volume, 40. * (flat * 2. + bends * (25. - 9.) / 2.), 1e-3);
        x(&mut d, Extra::FlatPattern {});
        let f = out(&d);
        near(f.volume, 40. * 2. * (flat + bends * 4.), 1e-3);
        let s = size(&f);
        let mut s = [s.x, s.y, s.z]; s.sort_by(f64::total_cmp);
        near(s[0], 2., 1e-4); near(s[1], 40., 1e-4); near(s[2], flat + bends * 4., 1e-3);
        assert_eq!(f.curves.values().next().unwrap().len(), 2);
    }
}

#[test] fn flanges_round_a_plate() {
    for (place, side) in [(FlangePlace::BendOutside, 5.), (FlangePlace::MaterialInside, 0.), (FlangePlace::MaterialOutside, 2.)] {
        for far in [0., 2.] {
            let mut d = Document::new("t");
            let s = sk(&mut d, rect(0., 0., 100., 60.));
            x(&mut d, base(s));
            let o = out(&d);
            near(o.volume, 12000., 1e-6);
            let edges: Vec<EdgeRef> = [(50., 0.), (100., 30.), (50., 60.), (0., 30.)].iter().map(|p| edge(&o, DVec3::new(p.0, p.1, far))).collect();
            let id = x(&mut d, flange(edges, place, 90., false));
            let o = out(&d);
            assert_eq!(o.solid_count, 1, "{place:?}");
            let z = size(&o);
            near(z.x, 100. + 2. * side, 1e-3);
            near(z.y, 60. + 2. * side, 1e-3);
            near(z.z, 25., 1e-3);
            // A hole in the plate and one in a flange.
            let top = o.faces.iter().filter(|f| f.planar && f.normal.x > 0.9).max_by(|a, b| a.area.total_cmp(&b.area)).unwrap().face_ref();
            let mut h = Sketch::new();
            let frame = o.faces.iter().find(|f| f.planar && f.face_ref() == top).unwrap().frame();
            let c = h.add_point(frame.to_local(DVec3::new(0., 30., if far > 1. { 18. } else { -16. })));
            h.add_entity(EntityKind::Circle { center: c, radius: 2. }, false);
            let h = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: h });
            d.add_feature(FeatureKind::Extrude { sketch: h, cut: true, params: ExtrudeParams { end: EndCondition::Blind, depth: 10., ..Default::default() } });
            let holed = out(&d);
            near(o.volume - holed.volume, PI * 4. * 2., 1e-3);
            x(&mut d, Extra::FlatPattern {});
            let f = out(&d);
            assert_eq!(f.solid_count, 1);
            let z = size(&f);
            near(z.z, 2., 1e-4);
            let len = if place == FlangePlace::MaterialInside { 100. - 10. } else if place == FlangePlace::BendOutside { 100. } else { 94. };
            near(z.x, len + 2. * (20. + PI / 2. * 4.), 1e-3);
            assert_eq!(f.faces.iter().filter(|f| f.radius.is_some_and(|r| (r - 2.).abs() < 1e-6)).count(), 1, "the hole came along");
            let mut k = Kernel::new();
            d.get_mut(id).unwrap();
            d.features.pop();
            k.rebuild(&d, None);
            let p = k.flat_pattern().unwrap();
            assert_eq!(p.bends.len(), 4);
            assert!(p.outlines.len() >= 13);
        }
    }
}

#[test] fn other_angles_and_hems() {
    for angle in [30., 120., 180.] {
        for reverse in [false, true] {
            let mut d = Document::new("t");
            let s = sk(&mut d, rect(0., 0., 80., 50.));
            x(&mut d, base(s));
            let e = edge(&out(&d), DVec3::new(80., 25., 2.));
            x(&mut d, Extra::EdgeFlange { edges: vec![e], length: 25., angle_deg: angle, radius: Some(if angle > 170. { 0.5 } else { 3. }), place: FlangePlace::BendOutside, start: 5., end: 10., reverse, miter: None, relief: false, corner: 0., how: Default::default() });
            let o = out(&d);
            assert_eq!(o.solid_count, 1);
            let r = if angle > 170. { 0.5 } else { 3. };
            let a = f64::to_radians(angle);
            let l = 25. - (r + 2.) * (a / 2.).tan().min(1.);
            near(o.volume, 80. * 50. * 2. + 35. * (l * 2. + a * ((r + 2.).powi(2) - r * r) / 2.), 1e-2);
            x(&mut d, Extra::FlatPattern {});
            near(size(&out(&d)).x, 80. + l + a * (r + 1.), 1e-3);
        }
    }
}

#[test] fn bends_along_a_drawn_line() {
    let mut d = Document::new("t");
    let s = sk(&mut d, rect(0., 0., 100., 40.));
    x(&mut d, base(s));
    // A flange on the side that will move.
    let e = edge(&out(&d), DVec3::new(100., 20., 2.));
    x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
    let o = out(&d);
    let top = o.faces.iter().find(|f| f.planar && f.normal.z > 0.9 && (f.center.z - 2.).abs() < 1e-6 && f.area > 3000.).unwrap();
    let fr = top.frame();
    let line = poly(&[fr.to_local(DVec3::new(60., 0., 2.)), fr.to_local(DVec3::new(60., 40., 2.))], false);
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top.face_ref()), sketch: line });
    let mut fits = 0;
    for other_side in [false, true] {
        let mut t = d.clone();
        x(&mut t, Extra::SketchedBend { sketch, angle_deg: 90., radius: None, reverse: false, other_side });
        let b = out(&t);
        assert_eq!(b.solid_count, 1);
        near(b.volume, o.volume, 1.);
        fits += 1;
        x(&mut t, Extra::FlatPattern {});
        let f = out(&t);
        near(size(&f).x.max(size(&f).z), 100. + 20. + PI / 2. * 4., 1e-2);
        near(size(&f).x.min(size(&f).z), 2., 1e-3);
    }
    assert_eq!(fits, 2);
}

#[test] fn says_what_is_wrong() {
    let mut d = Document::new("t");
    let s = sk(&mut d, rect(0., 0., 80., 50.));
    let o = { x(&mut d, base(s)); out(&d) };
    let e = edge(&o, DVec3::new(80., 25., 2.));
    for bad in [flange(vec![], FlangePlace::BendOutside, 90., false), Extra::EdgeFlange { edges: vec![e], length: 2., angle_deg: 90., radius: None, place: FlangePlace::BendOutside, start: 0., end: 0., reverse: false, miter: None, relief: false, corner: 0., how: Default::default() }, Extra::EdgeFlange { edges: vec![e], length: 20., angle_deg: 90., radius: None, place: FlangePlace::BendOutside, start: 30., end: 30., reverse: false, miter: None, relief: false, corner: 0., how: Default::default() }] {
        let mut t = d.clone();
        x(&mut t, bad);
        assert_eq!(Kernel::new().rebuild(&t, None).errors.len(), 1);
    }
    // A line across the bend of a flange.
    let mut t = d.clone();
    x(&mut t, flange(vec![e], FlangePlace::BendOutside, 90., false));
    let k = out(&t);
    let top = k.faces.iter().filter(|f| f.planar && f.normal.z > 0.9).max_by(|a, b| a.area.total_cmp(&b.area)).unwrap();
    let fr = top.frame();
    let sketch = t.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top.face_ref()), sketch: poly(&[fr.to_local(DVec3::new(0., 25., 2.)), fr.to_local(DVec3::new(80., 25., 2.))], false) });
    x(&mut t, Extra::SketchedBend { sketch, angle_deg: 45., radius: None, reverse: false, other_side: false });
    assert_eq!(Kernel::new().rebuild(&t, None).errors.len(), 1);
    // Both edges of one side.
    let mut t = d.clone();
    let f = edge(&o, DVec3::new(80., 25., 0.));
    x(&mut t, flange(vec![e, f], FlangePlace::BendOutside, 90., false));
    assert_eq!(Kernel::new().rebuild(&t, None).errors.len(), 1);
    let mut t = Document::new("t");
    x(&mut t, Extra::FlatPattern {});
    assert_eq!(Kernel::new().rebuild(&t, None).errors.len(), 1);
}

fn arcs(p: &[(f64, f64)], c: &[(f64, f64)]) -> Sketch {
    let mut s = Sketch::new();
    let ids: Vec<_> = p.iter().map(|q| s.add_point(v(q.0, q.1))).collect();
    for (i, q) in c.iter().enumerate() { let m = s.add_point(v(q.0, q.1)); s.add_entity(EntityKind::Arc { center: m, start: ids[i], end: ids[i + 1] }, false); }
    s
}
fn up(d: &mut Document, z: f64, s: Sketch) -> FeatureId {
    let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: z, flip: false });
    d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(p), sketch: s })
}
fn circle(x: f64, y: f64, r: f64) -> Sketch { let mut s = Sketch::new(); let c = s.add_point(v(x, y)); s.add_entity(EntityKind::Circle { center: c, radius: r }, false); s }
fn opt(edges: Vec<EdgeRef>, place: FlangePlace, angle_deg: f64, reverse: bool, miter: Option<f64>, corner: f64, ends: f64, relief: bool) -> Extra { Extra::EdgeFlange { edges, length: 25., angle_deg, radius: None, place, start: ends, end: ends, reverse, miter, relief, corner, how: Default::default() } }
fn flat(d: &Document) -> BuildOutput { let mut d = d.clone(); x(&mut d, Extra::FlatPattern {}); let f = out(&d); assert_eq!(f.solid_count, 1); f }

#[test] fn miters() {
    for place in [FlangePlace::BendOutside, FlangePlace::MaterialInside, FlangePlace::MaterialOutside] {
        for angle in [45., 90., 120.] { for reverse in [false, true] {
            let mut d = Document::new("t");
            let s = sk(&mut d, rect(0., 0., 100., 60.));
            x(&mut d, base(s));
            let o = out(&d);
            let edges: Vec<EdgeRef> = [(50., 0.), (100., 30.), (50., 60.), (0., 30.)].iter().map(|p| edge(&o, DVec3::new(p.0, p.1, 2.))).collect();
            let mut plain = d.clone();
            x(&mut plain, opt(edges.clone(), place, angle, reverse, None, 0., 0., false));
            let plain = out(&plain).volume;
            let mut m = d.clone();
            x(&mut m, opt(edges.clone(), place, angle, reverse, Some(0.5), 0., 0., true));
            let f = out(&m);
            assert_eq!(f.solid_count, 1, "{place:?} {angle} {reverse}");
            let w = f.volume;
            // Open flanges grow towards each other, steep ones are cut back.
            if angle < 60. { assert!(w > plain + 100., "{place:?} {angle} {reverse} {w} {plain}") }
            if angle > 100. { assert!(w < plain, "{w} {plain}") }
            let fl = flat(&m);
            near(size(&fl).z, 2., 1e-3);
            // Along the whole corner they are as far apart as asked.
            if angle == 90. {
                let aslant = f.faces.iter().filter(|q| q.planar && q.normal.abs().max_element() < 0.999).count();
                assert_eq!(aslant, 0, "{place:?} {reverse}");
            }
            // Twice as symmetric: the middle of the mass stays.
            let mid = |o: &BuildOutput| { let (a, b) = o.mesh.positions.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| { let q = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64); (a.min(q), b.max(q)) }); (a + b) / 2. };
            let c = mid(&f); near(c.x, 50., 1e-3); near(c.y, 30., 1e-3);
            if place == FlangePlace::MaterialInside && angle == 90. {
                let mut h = d.clone();
                x(&mut h, opt(edges.clone(), place, angle, reverse, Some(0.5), 4., 0., true));
                let q = out(&h); assert_eq!(q.solid_count, 1);
                assert!(q.volume < w - 5., "{} {w}", q.volume);
                flat(&h);
            }
        } }
    }
}

#[test] fn reliefs() {
    let mut d = Document::new("t");
    let s = sk(&mut d, rect(0., 0., 100., 60.));
    x(&mut d, base(s));
    let e = edge(&out(&d), DVec3::new(100., 30., 2.));
    let vol = |relief| { let mut t = d.clone(); x(&mut t, opt(vec![e], FlangePlace::MaterialInside, 90., false, None, 0., 10., relief)); let o = out(&t); assert_eq!(o.solid_count, 1); flat(&t); o.volume };
    // Two cuts, half a thickness wide, through the sheet, as deep as the bend and a little more.
    near(vol(false) - vol(true), 2. * 1. * 2. * 6., 1e-2);
}

#[test] fn jogs() {
    for angle in [45., 90.] { for reverse in [false, true] { for other_side in [false, true] {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 100., 40.));
        x(&mut d, base(s));
        let o = out(&d);
        let top = o.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap();
        let fr = top.frame();
        let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top.face_ref()), sketch: poly(&[fr.to_local(DVec3::new(60., 0., 2.)), fr.to_local(DVec3::new(60., 40., 2.))], false) });
        x(&mut d, Extra::Jog { sketch, offset: 15., angle_deg: angle, radius: None, reverse, other_side });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        near(size(&o).z, 17., 1e-3);
        near(o.volume, 8000., 2.);
        let f = flat(&d);
        let s = size(&f);
        near(s.x, 100., 1e-2); near(s.y, 40., 1e-3);
        near(f.volume, 8000., 1.);
    } } }
}

#[test] fn forms() {
    for (shape, reverse) in [(FormShape::Dimple, false), (FormShape::Bead, false), (FormShape::Louver, false), (FormShape::Louver, true), (FormShape::Dimple, true)] {
        for angle_deg in [0., 90., 30.] {
            let mut d = Document::new("t");
            let s = sk(&mut d, rect(0., 0., 100., 60.));
            x(&mut d, base(s));
            let o = out(&d);
            let top = o.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap();
            let fr = top.frame();
            let mut s = Sketch::new();
            for q in [(30., 30.), (70., 30.)] { let p = s.add_point(fr.to_local(DVec3::new(q.0, q.1, 2.))); s.add_entity(EntityKind::Point { p }, false); }
            let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top.face_ref()), sketch: s });
            x(&mut d, Extra::Form { sketch, shape, length: 30., width: 12., height: 5., angle_deg, reverse, part: Default::default(), path: String::new() });
            let o = out(&d);
            assert_eq!(o.solid_count, 1, "{shape:?}");
            near(size(&o).z, 7., 1e-2);
            assert!((o.volume - 12000.).abs() > 10. && o.volume < 18000., "{shape:?} {}", o.volume);
            let f = flat(&d);
            near(size(&f).z, 2., 1e-3);
            assert!((f.volume - 12000.).abs() < 1., "{shape:?} {reverse} {angle_deg} {}", f.volume);
            // And after the sheet is bent elsewhere.
            let e = edge(&o, DVec3::new(100., 30., 2.));
            x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
            near(flat(&d).volume, 12000. + 60. * 2. * (20. + PI * 2.), 1.);
        }
    }
}

#[test] fn cuts_across_a_bend() {
    let mut d = Document::new("t");
    let s = sk(&mut d, rect(0., 0., 100., 60.));
    x(&mut d, base(s));
    let e = edge(&out(&d), DVec3::new(100., 30., 2.));
    x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
    let whole = flat(&d).volume;
    // Straight through the bend, from the side of the plate to that of the flange.
    let s = sk(&mut d, rect(90., 20., 120., 35.));
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, dir2: Some((EndCondition::ThroughAll, 0.)), depth: 100., ..Default::default() } });
    let o = out(&d);
    let f = flat(&d);
    let gone = whole - f.volume;
    near(gone, 15. * 2. * (10. + 20. + PI * 2.), 1.);
    assert_eq!(o.solid_count, 1);
    // And a round one, only in the bend.
    d.features.truncate(d.features.len() - 2);
    let c = sk(&mut d, circle(103., 30., 1.5));
    d.add_feature(FeatureKind::Extrude { sketch: c, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, dir2: Some((EndCondition::ThroughAll, 0.)), depth: 100., ..Default::default() } });
    let g = whole - flat(&d).volume;
    assert!(g > 14. && g < 120., "{g}");
}

#[test] fn rolls() {
    // A quarter, between two straight ends.
    for reverse in [false, true] {
        let mut s = Sketch::new();
        let p = [v(0., 0.), v(40., 0.), v(70., 30.), v(70., 60.)].map(|q| s.add_point(q));
        let c = s.add_point(v(40., 30.));
        s.add_line(p[0], p[1], false); s.add_entity(EntityKind::Arc { center: c, start: p[1], end: p[2] }, false); s.add_line(p[2], p[3], false);
        let mut d = Document::new("t");
        let s = sk(&mut d, s);
        x(&mut d, Extra::SheetBase { sketch: s, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: false, reverse, allow: Default::default() });
        let o = out(&d); assert_eq!(o.solid_count, 1);
        let r = if reverse { 30. } else { 28. };
        near(o.volume, 40. * (140. + PI / 4. * ((r + 2.) * (r + 2.) - r * r)), 1e-2);
        let f = flat(&d); let z = size(&f);
        near(z.x.max(z.y), 70. + PI / 2. * (r + 1.), 1e-2);
    }
    // A round duct with a narrow gap, in one arc or in two.
    for two in [false, true] { for reverse in [false, true] {
        let g = 0.01f64; let (r, e) = (75., 2. * PI - g);
        let at = |a: f64| (r * a.cos(), r * a.sin());
        let s = if two { arcs(&[at(0.), at(PI), at(e)], &[(0., 0.), (0., 0.)]) } else { arcs(&[at(0.), at(e)], &[(0., 0.)]) };
        let mut d = Document::new("t");
        let s = sk(&mut d, s);
        x(&mut d, Extra::SheetBase { sketch: s, thickness: 0.8, radius: 1., k: 0.5, depth: 300., mid_plane: false, reverse, allow: Default::default() });
        let o = out(&d); assert_eq!(o.solid_count, 1);
        let outer = size(&o); near(outer.x, if reverse { 151.6 } else { 150. }, 0.05); near(outer.z, 300., 1e-3);
        let f = flat(&d); let z = size(&f);
        let mut z = [z.x, z.y, z.z]; z.sort_by(f64::total_cmp);
        let mid = if reverse { 75.4 } else { 74.6 };
        near(z[0], 0.8, 1e-2); near(z[1], 300., 1e-2); near(z[2], mid * e, 0.05);
        // With a hole in it.
        let c = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), sketch: circle(150., 0., 10.) });
        for flip in [false, true] {
            let mut t = d.clone();
            t.add_feature(FeatureKind::Extrude { sketch: c, cut: true, params: ExtrudeParams { end: EndCondition::Blind, depth: 100., reverse: flip, ..Default::default() } });
            let k = Kernel::new().rebuild(&t, None);
            if k.errors.is_empty() && k.volume < o.volume - 100. {
                let (a, b) = (o.volume - k.volume, f.volume - flat(&t).volume);
                near(a, b, a * 0.03);
            }
        }
    } }
}

#[test] fn lofts() {
    let mut did = 0;
    for reverse in [false, true] {
        for gap in [0.5, 2.] {
            for kind in 0..6 {
                let mut d = Document::new("t");
                let (a, b) = match kind {
                    0 => (sk(&mut d, rect(-300., -200., 300., 200.)), up(&mut d, 250., rect(-100., -75., 100., 75.))),
                    1 => (sk(&mut d, rect(-100., -75., 100., 75.)), up(&mut d, 200., circle(0., 0., 75.))),
                    2 => (sk(&mut d, circle(0., 0., 75.)), up(&mut d, 150., circle(0., 0., 50.))),
                    3 => (sk(&mut d, circle(0., 0., 50.)), up(&mut d, 150., rect(-100., -100., 100., 100.))),
                    4 => (sk(&mut d, rect(-100., -75., 100., 75.)), up(&mut d, 200., rect(-40., -75., 160., 75.))),
                    _ => (sk(&mut d, circle(0., 0., 60.)), up(&mut d, 150., circle(40., 0., 60.))),
                };
                let e = Extra::LoftedBend { from: a, to: b, thickness: 1., radius: 1., k: 0.5, gap, facets: 4., reverse };
                x(&mut d, e);
                let o = Kernel::new().rebuild(&d, None);
                if !o.errors.is_empty() { eprintln!("{kind} {reverse} {gap}: {:?}", o.errors.values()); continue }
                if o.solid_count != 1 { eprintln!("{kind} {reverse}: solids {}", o.solid_count); continue }
                let mut t = d.clone(); x(&mut t, Extra::FlatPattern {});
                let f = Kernel::new().rebuild(&t, None);
                if !f.errors.is_empty() { eprintln!("{kind} {reverse} flat: {:?}", f.errors.values()); continue }
                eprintln!("{kind} {reverse} {gap} size {:?} v {:.1} flat {:?} {:.1}", size(&o), o.volume, size(&f), f.volume);
                assert!((f.volume / o.volume - 1.).abs() < 0.05);
                did += 1;
            }
        }
    }
    assert_eq!(did, 24);
}

#[test] fn moved_and_copied() {
    for (copy, at) in [(false, 1.), (true, 1.)] {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 100., 60.));
        let b = x(&mut d, base(s));
        let e = edge(&out(&d), DVec3::new(100., 30., 2.));
        x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
        let f = flat(&d).volume;
        let k = out(&d); let b0 = &k.bodies[0]; let _ = (b, at);
        d.add_feature(FeatureKind::CopyBody { bodies: vec![BodyMark { center: b0.center, volume: b0.volume, surface: false }], copy, count: 1, delta: DVec3::new(200., 10., 5.), origin: DVec3::ZERO, angles_deg: DVec3::new(30., 20., 10.) });
        let g = Kernel::new().rebuild(&{ let mut t = d.clone(); x(&mut t, Extra::FlatPattern {}); t }, None);
        assert!(g.errors.is_empty(), "{:?}", g.errors);
        near(g.volume, if copy { 2. * f } else { f }, 1.);
    }
}

#[test] fn holes_across_a_round_duct() {
    for g in [0.01f64, 0.02] { for (reverse, l) in [(true, 160.), (false, 160.), (true, 300.)] { for h in [12.0f64, 20., 5.] {
        let r = 100.;
        let mut d = Document::new("t");
        let p = |a: f64| (r * a.cos(), r * a.sin());
        let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: arcs(&[p(g), p(-g)], &[(0., 0.)]) });
        x(&mut d, Extra::SheetBase { sketch: s, thickness: 1., radius: 1., k: 0.44, depth: l, mid_plane: false, reverse, allow: Default::default() });
        let mut k = Kernel::new();
        let whole = { let o = k.rebuild(&d, None); assert!(o.errors.is_empty()); o.volume };
        let c = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: circle(0., l / 2., h / 2.) });
        d.add_feature(FeatureKind::Extrude { sketch: c, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, dir2: Some((EndCondition::ThroughAll, 0.)), depth: 100., ..Default::default() } });
        k.rebuild(&d, None);
        let m = k.body_props()[0].volume;
        let gone = 2. * PI * h * h / 4.;
        near(whole - m, gone, gone * 0.01);
    } } }
}

/// A flange stays on its side when the sheet is made larger or smaller,
/// as if it had been put there on the new sheet.
#[test] fn flanges_follow_when_sizes_change() {
    let build = |w: f64, pick_after: bool| {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 100., 60.));
        x(&mut d, base(s));
        let picked = edge(&out(&d), DVec3::new(100., 30., 0.));
        // The sketch made wider afterwards.
        if let Some(FeatureKind::Sketch { sketch, .. }) = d.get_mut(s).map(|f| &mut f.kind) {
            for p in sketch.points.iter_mut() {
                if p.pos.x > 50. {
                    p.pos.x = w;
                }
            }
        }
        let e = if pick_after { edge(&out(&d), DVec3::new(w, 30., 0.)) } else { picked };
        x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
        out(&d)
    };
    for w in [80., 130.] {
        let moved = build(w, false);
        let fresh = build(w, true);
        near(moved.volume, fresh.volume, 1e-6);
        near(size(&moved).x, size(&fresh).x, 1e-6);
    }
}
/// Hem: closed (flat on the sheet) and open (a gap from it).
#[test] fn hems() {
    for (open, r) in [(false, 0.01), (true, 0.5)] {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 80., 50.));
        x(&mut d, base(s));
        let e = edge(&out(&d), DVec3::new(80., 25., 2.));
        x(&mut d, Extra::Hem { edges: vec![e], open, length: 10., gap: 1., place: FlangePlace::BendOutside, reverse: false, how: Default::default() });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        let l = 10. - (r + 2.);
        near(o.volume, 80. * 50. * 2. + 50. * (l * 2. + PI * ((r + 2f64).powi(2) - r * r) / 2.), 1e-2);
    }
}
/// Tear drop and rolled hems; where a flange's length is measured from; and
/// the shapes of its relief.
#[test] fn hem_kinds_and_flange_options() {
    let plate = || { let mut d = Document::new("t"); let s = sk(&mut d, rect(0., 0., 80., 50.)); x(&mut d, base(s)); let e = edge(&out(&d), DVec3::new(80., 25., 2.)); (d, e) };
    let bare = 80. * 50. * 2.;
    let bend = |r: f64, deg: f64| f64::to_radians(deg) / 2. * ((r + 2.) * (r + 2.) - r * r);
    for (kind, angle_deg, long) in [(HemKind::TearDrop, 225., 6.), (HemKind::Rolled, 270., 0.02)] {
        let (mut d, e) = plate();
        x(&mut d, Extra::Hem { edges: vec![e], open: false, length: 6., gap: 1., place: FlangePlace::BendOutside, reverse: false, how: HemHow { kind, angle_deg, radius: 3. } });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        near(o.volume, bare + 50. * (long * 2. + bend(3., angle_deg)), 1e-2);
        x(&mut d, Extra::FlatPattern {});
        near(out(&d).volume, bare + 50. * 2. * (long + f64::to_radians(angle_deg) * 4.), 1e-2);
    }
    let made = |start: f64, relief: bool, how: FlangeHow| {
        let (mut d, e) = plate();
        x(&mut d, Extra::EdgeFlange { edges: vec![e], length: 25., angle_deg: 90., radius: None, place: FlangePlace::MaterialInside, start, end: start, reverse: false, miter: None, relief, corner: 0., how });
        let o = out(&d);
        assert_eq!(o.solid_count, 1);
        o.volume
    };
    for (measure, off) in [(FlangeMeasure::OuterVirtualSharp, 5.), (FlangeMeasure::InnerVirtualSharp, 3.), (FlangeMeasure::TangentBend, 0.)] {
        near(made(0., false, FlangeHow { measure, ..Default::default() }), bare + 50. * ((25. - off - 5.) * 2. + bend(3., 90.)), 1e-3);
    }
    // Ten short of both ends: a notch beside each, as wide as deep.
    let none = made(10., false, Default::default());
    let square = none - made(10., true, FlangeHow { ratio: 1., ..Default::default() });
    let round = none - made(10., true, FlangeHow { ratio: 1., relief: ReliefShape::Obround, ..Default::default() });
    let tear = none - made(10., true, FlangeHow { relief: ReliefShape::Tear, ..Default::default() });
    // 2 wide, and from 2 inside of the bend (which begins 5 in) to the edge.
    near(square, 2. * 2. * (5. + 2.) * 2., 1e-3);
    near(round - square, 2. * (PI / 2.) * 2., 1e-3);
    assert!(tear > 0. && tear < 2., "{tear}");
}

fn meshed(o: &BuildOutput) -> f64 {
    let p = |i: u32| { let q = o.mesh.positions[i as usize]; DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64) };
    o.mesh.indices.chunks(3).map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.).sum()
}

/// Unfold, a cut across the bend, Fold: the hole goes round the bend. (With
/// a K-factor of one half a bend has as much material as its flat.)
#[test] fn unfold_cut_and_fold() {
    let l = PI / 2. * 4.;
    let cut = |d: &mut Document, s: Sketch| { let h = sk(d, s); d.add_feature(FeatureKind::Extrude { sketch: h, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAllBoth, ..Default::default() } }) };
    let round = |x: f64, y: f64, r: f64| { let mut s = Sketch::new(); let c = s.add_point(v(x, y)); s.add_entity(EntityKind::Circle { center: c, radius: r }, false); s };
    for reverse in [false, true] {
        for (shape, area) in [(round(100. + l / 2., 30., 2.), PI * 4.), (round(100. + l / 2., 30., 8.), PI * 64.), (rect(101., -5., 104., 6.), 3. * 6.), (round(103., 30., 3.), PI * 9.), (round(97., 30., 3.), PI * 9.), (rect(80., 20., 115., 30.), 35. * 10.)] {
            let mut d = Document::new("t");
            let s = sk(&mut d, rect(0., 0., 100., 60.));
            x(&mut d, base(s));
            let e = edge(&out(&d), DVec3::new(100., 30., 2.));
            x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., reverse));
            let e = edge(&out(&d), DVec3::new(0., 30., 2.));
            x(&mut d, flange(vec![e], FlangePlace::BendOutside, 60., reverse));
            let folded = out(&d);
            // One bend alone, by its round face; the other stays bent.
            let bend = folded.faces.iter().filter(|f| f.radius.is_some_and(|r| (r - 3.).abs() < 1e-6)).max_by(|a, b| a.center.x.total_cmp(&b.center.x)).unwrap().face_ref();
            let u = x(&mut d, Extra::Unfold { fixed: None, bends: vec![bend] });
            let flat = out(&d);
            near(flat.volume, folded.volume, 1e-3);
            near(size(&flat).x - size(&folded).x, l + 20. - 5., 1e-3);
            cut(&mut d, shape);
            let holed = out(&d);
            near(flat.volume - holed.volume, area * 2., 1e-2);
            x(&mut d, Extra::Fold { fixed: None });
            let again = out(&d);
            assert_eq!(again.solid_count, 1);
            // (By the mesh: the exact integral over round faces trimmed by
            // splines is a little off.)
            assert!((meshed(&again) - meshed(&holed)).abs() < 1.5 + area * 0.01, "{area} {reverse}: {} and {}", meshed(&again), meshed(&holed));
            assert!((size(&again) - size(&folded)).length() < 1e-3);
            // And its flat pattern is the same with the hole in it.
            x(&mut d, Extra::FlatPattern {});
            near(meshed(&out(&d)), meshed(&holed), 1.5 + area * 0.01);
            d.features.pop();
            // All of the bends, the flange staying where it is.
            let side = folded.faces.iter().filter(|f| f.planar && f.normal.x > 0.99).max_by(|a, b| a.area.total_cmp(&b.area)).unwrap().face_ref();
            d.get_mut(u).unwrap().kind = FeatureKind::Extra(Extra::Unfold { fixed: Some(side), bends: vec![] });
            d.features.truncate(d.features.iter().position(|f| f.id == u).unwrap() + 1);
            let flat = out(&d);
            near(flat.volume, folded.volume, 1e-3);
            near(size(&flat).x, 2., 1e-3);
        }
    }
    // Nothing is flat: there is nothing to fold.
    let mut d = Document::new("t");
    let s = sk(&mut d, rect(0., 0., 100., 60.));
    x(&mut d, base(s));
    let f = x(&mut d, Extra::Fold { fixed: None });
    assert!(Kernel::new().rebuild(&d, None).errors.iter().any(|e| *e.0 == f));
}

/// Bends by their allowance or deduction, and the two other flange positions.
#[test] fn bend_allowance_and_more_positions() {
    let long = |allow: BendAllow| {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 100., 60.));
        x(&mut d, Extra::SheetBase { sketch: s, thickness: 2., radius: 3., k: 0.5, depth: 40., mid_plane: false, reverse: false, allow });
        let e = edge(&out(&d), DVec3::new(100., 30., 2.));
        x(&mut d, flange(vec![e], FlangePlace::BendOutside, 90., false));
        x(&mut d, Extra::FlatPattern {});
        size(&out(&d)).x
    };
    near(long(BendAllow::KFactor), 100. + PI / 2. * 4. + 20., 1e-3);
    near(long(BendAllow::Allowance(7.)), 100. + 7. + 20., 1e-3);
    // Both sides to the outer sharp are 105 and 25 long, less the deduction.
    near(long(BendAllow::Deduction(4.)), 105. + 25. - 4., 1e-3);
    let wide = |place: FlangePlace, angle: f64| {
        let mut d = Document::new("t");
        let s = sk(&mut d, rect(0., 0., 100., 60.));
        x(&mut d, base(s));
        let e = edge(&out(&d), DVec3::new(100., 30., 2.));
        x(&mut d, flange(vec![e], place, angle, false));
        let o = out(&d);
        o.faces.iter().filter(|f| f.radius.is_some_and(|r| (r - 5.).abs() < 1e-6)).count()
            + if (size(&o).x - 100.).abs() < 0.03 { 10 } else { 0 }
    };
    // The outside touches the plane of the old edge.
    assert_eq!(wide(FlangePlace::TangentToBend, 120.), 11);
    assert_eq!(wide(FlangePlace::VirtualSharp, 90.), 11);
}
