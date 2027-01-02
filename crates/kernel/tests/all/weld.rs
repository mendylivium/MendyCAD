//! Weldments: structural members, corners, trim/extend, gussets, end caps.

use mendy_document::extra::*;
use mendy_document::weld::{Profile, Shape};
use mendy_document::*;
use mendy_kernel::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}
fn p(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
/// Lines between the points, open or closed.
fn lines(pts: &[DVec2], closed: bool) -> mendy_document::sketch::Sketch {
    let mut s = mendy_document::sketch::Sketch::new();
    let ids: Vec<_> = pts.iter().map(|q| s.add_point(*q)).collect();
    let n = if closed { ids.len() } else { ids.len() - 1 };
    for i in 0..n {
        s.add_line(ids[i], ids[(i + 1) % ids.len()], false);
    }
    s
}
fn front() -> PlaneRef {
    PlaneRef::Std(StdPlane::Front)
}
fn tube() -> Profile {
    Profile::new(Shape::SquareTube, "40 x 40 x 3")
}
fn frame(sketch: mendy_document::sketch::Sketch, corner: Corner) -> Document {
    let mut d = Document::new("t");
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch });
    d.add_feature(FeatureKind::Extra(Extra::Member { sketches: vec![s], profile: tube(), corner, angle_deg: 0.0, mirror: false, how: Default::default() }));
    d
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
/// Volumes of the bodies, smallest first.
fn volumes(o: &BuildOutput) -> Vec<f64> {
    let mut v: Vec<f64> = o.bodies.iter().map(|b| b.volume).collect();
    v.sort_by(f64::total_cmp);
    v
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}");
}

#[test]
fn mitered_and_butted_frames() {
    let rect = lines(&[v(0., 0.), v(400., 0.), v(400., 300.), v(0., 300.)], true);
    // The section, as OCCT makes it: a straight member 100 long.
    let one = out(&frame(lines(&[v(0., 0.), v(100., 0.)], false), Corner::Miter));
    let area = one.volume / 100.0;
    near(area, tube().area().unwrap(), 2.0);
    // Mitered: each member is as long as its line, measured on the middle.
    let m = out(&frame(rect.clone(), Corner::Miter));
    assert_eq!(m.solid_count, 4);
    near(m.volume, area * 1400.0, 1.0);
    let vm = volumes(&m);
    near(vm[0], area * 300.0, 1.0);
    near(vm[3], area * 400.0, 1.0);
    assert_eq!(m.members.len(), 4);
    assert_eq!(m.members[0].description, "SHS 40 x 40 x 3");
    // Butted: one runs past the corner by half a width, the other stops short.
    let b = out(&frame(rect, Corner::Butt));
    near(b.volume, area * 1400.0, 1.0);
    let vb = volumes(&b);
    for (got, want) in vb.iter().zip([260.0, 300.0, 400.0, 440.0]) {
        near(*got, area * want, 1.0);
    }
    // The members do not overlap.
    let mut k = Kernel::new();
    k.rebuild(&frame(lines(&[v(0., 0.), v(400., 0.), v(400., 300.), v(0., 300.)], true), Corner::Miter), None);
    assert!(k.interference().unwrap().iter().all(|c| c.volume < 1e-3));
}

#[test]
fn trim_extend_gusset_and_end_cap() {
    // An L of two members, plain ends.
    let mut d = frame(lines(&[v(200., 0.), v(0., 0.), v(0., 200.)], false), Corner::Miter);
    let o = out(&d);
    let before = o.volume;
    // A gusset in the inside corner: faces of the two members that face each other.
    d.add_feature(FeatureKind::Extra(Extra::Gusset { faces: [Some(FaceRef { point: p(110., 20., 0.), normal: DVec3::Y, radius: 0.0 }), Some(FaceRef { point: p(20., 110., 0.), normal: DVec3::X, radius: 0.0 })], d1: 50.0, d2: 50.0, thickness: 5.0, how: Default::default() }));
    let g = out(&d);
    assert_eq!(g.solid_count, 3);
    near(g.volume - before, 0.5 * 50.0 * 50.0 * 5.0, 1e-3);
    // An end cap on the open end at x = 200.
    let mut c = d.clone();
    c.add_feature(FeatureKind::Extra(Extra::EndCap { face: Some(FaceRef { point: p(200., 0., 0.), normal: DVec3::X, radius: 0.0 }), thickness: 5.0, inset: 0.0, inward: false, how: Default::default() }));
    let e = out(&c);
    assert_eq!(e.solid_count, 4);
    let cap = e.volume - g.volume;
    // 40 × 40 × 5, less the round corners (radius 6).
    near(cap, 5.0 * (1600.0 - (4.0 - std::f64::consts::PI) * 36.0), 20.0);
    assert!(e.bbox.unwrap().1.x > 204.9);
    // Trim the long member back to x = 150, then run it on to x = 300.
    for (at, want) in [(150.0, 150.0), (300.0, 300.0)] {
        let mut t = frame(lines(&[v(0., 0.), v(200., 0.)], false), Corner::Miter);
        let o = out(&t);
        let plane = t.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: at, flip: false });
        let b = &o.bodies[0];
        t.add_feature(FeatureKind::Extra(Extra::TrimExtend { bodies: vec![BodyMark { center: b.center, volume: b.volume, surface: false }], boundary: Some(PlaneRef::Feature(plane)), how: Default::default() }));
        let r = out(&t);
        near(r.volume, o.volume / 200.0 * want, 2.0);
        near(r.bbox.unwrap().1.x, at, 1e-6);
    }
}

#[test]
fn three_d_sketch_paths_and_frames() {
    use std::f64::consts::PI;
    // A pipe bent three times in space, round at the corners.
    let mut d = Document::new("t");
    let path = d.add_feature(FeatureKind::Extra(Extra::Sketch3d { pts: vec![p(0., 0., 0.), p(100., 0., 0.), p(100., 100., 0.), p(100., 100., 100.)], breaks: vec![], closed: false, radius: 20.0, sketch: None }));
    let mut c = mendy_document::sketch::Sketch::new();
    let center = c.add_point(v(0., 0.));
    c.add_entity(mendy_document::sketch::EntityKind::Circle { center, radius: 5.0 }, false);
    let prof = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), sketch: c });
    d.add_feature(FeatureKind::Sweep { profile: prof, path, cut: false, more: Default::default() });
    let o = out(&d);
    let length = 300.0 - 2.0 * (40.0 - PI / 2.0 * 20.0);
    near(o.volume, PI * 25.0 * length, 2.0);
    assert!(o.curves.contains_key(&path));
    // A frame of members along a 3D sketch: a box's edges, two chains.
    let mut f = Document::new("t");
    let s = f.add_feature(FeatureKind::Extra(Extra::Sketch3d {
        pts: vec![p(0., 0., 0.), p(300., 0., 0.), p(300., 0., 200.), p(0., 0., 200.), p(0., 250., 0.), p(0., 0., 0.)],
        breaks: vec![4],
        closed: false,
        radius: 0.0,
        sketch: None,
    }));
    f.add_feature(FeatureKind::Extra(Extra::Member { sketches: vec![s], profile: tube(), corner: Corner::Miter, angle_deg: 0.0, mirror: false, how: Default::default() }));
    let m = out(&f);
    assert_eq!(m.solid_count, 4);
    assert_eq!(m.members.len(), 4);
}

#[test]
fn three_d_sketch_with_relations() {
    use mendy_document::sketch3d::{E3Kind, Rel3, Sketch3};
    use std::f64::consts::PI;
    // Drawn roughly, then held: Along X 100, Along Y 100, Along Z 100.
    let mut s = Sketch3::default();
    let pts = [p(0., 0., 0.), p(97., 2., 1.), p(99., 104., -3.), p(101., 98., 96.)];
    let ids: Vec<usize> = pts.iter().map(|q| s.add_point(*q)).collect();
    let lines: Vec<usize> = (0..3).map(|i| s.add_line(ids[i], ids[i + 1], false)).collect();
    s.add_relation(Rel3::Fix(ids[0], p(0., 0., 0.)));
    for (i, l) in lines.iter().enumerate() {
        s.add_relation(Rel3::Along(*l, i as u8));
        s.add_relation(Rel3::Length(*l, 100.0));
    }
    let r = s.solve(&[]);
    assert_eq!(r.state, mendy_document::sketch3d::State3::Full);
    let mut d = Document::new("t");
    let path = d.add_feature(FeatureKind::Extra(Extra::Sketch3d { pts: vec![], breaks: vec![], closed: false, radius: 20.0, sketch: Some(Box::new(s.clone())) }));
    let mut c = mendy_document::sketch::Sketch::new();
    let center = c.add_point(v(0., 0.));
    c.add_entity(mendy_document::sketch::EntityKind::Circle { center, radius: 5.0 }, false);
    let prof = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), sketch: c });
    d.add_feature(FeatureKind::Sweep { profile: prof, path, cut: false, more: Default::default() });
    // The same pipe as the old kind of 3D sketch makes.
    let length = 300.0 - 2.0 * (40.0 - PI / 2.0 * 20.0);
    near(out(&d).volume, PI * 25.0 * length, 2.0);
    // A spline is a path too; a centerline is not.
    let mut t = Sketch3::default();
    let sp: Vec<usize> = [p(0., 0., 0.), p(50., 20., 10.), p(100., 0., 40.)].iter().map(|q| t.add_point(*q)).collect();
    t.add_entity(E3Kind::Spline { pts: sp }, false);
    let (a, b) = (t.add_point(p(0., 0., 0.)), t.add_point(p(0., 0., 50.)));
    t.add_line(a, b, true);
    let mut e = Document::new("t");
    let id = e.add_feature(FeatureKind::Extra(Extra::Sketch3d { pts: vec![], breaks: vec![], closed: false, radius: 0.0, sketch: Some(Box::new(t)) }));
    let o = out(&e);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(o.curves[&id].len(), 1);
    // A line, a quarter arc tangent to it, and a line on: a pipe as long as
    // all three.
    let mut u = Sketch3::default();
    let q: Vec<usize> = [p(0., 0., 0.), p(100., 0., 0.), p(100., 0., 30.), p(130., 0., 30.), p(130., 0., 130.)].iter().map(|x| u.add_point(*x)).collect();
    let l1 = u.add_line(q[0], q[1], false);
    let arc = u.add_entity(E3Kind::Arc { c: q[2], a: q[1], b: q[3], n: p(0., -1., 0.) }, false);
    u.add_line(q[3], q[4], false);
    u.add_relation(Rel3::Tangent(l1, arc));
    assert_ne!(u.solve(&[]).state, mendy_document::sketch3d::State3::Over);
    let mut g = Document::new("t");
    let path = g.add_feature(FeatureKind::Extra(Extra::Sketch3d { pts: vec![], breaks: vec![], closed: false, radius: 0.0, sketch: Some(Box::new(u)) }));
    let mut c = mendy_document::sketch::Sketch::new();
    let center = c.add_point(v(0., 0.));
    c.add_entity(mendy_document::sketch::EntityKind::Circle { center, radius: 5.0 }, false);
    let prof = g.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Right), sketch: c });
    g.add_feature(FeatureKind::Sweep { profile: prof, path, cut: false, more: Default::default() });
    near(out(&g).volume, PI * 25.0 * (200.0 + 15.0 * PI), 2.0);
}

/// Weld gaps at the corners, End Butt2, and end caps with their corners off.
#[test]
fn corner_gaps_and_cap_corners() {
    let ell = lines(&[v(400., 0.), v(0., 0.), v(0., 300.)], false);
    let area = out(&frame(lines(&[v(0., 0.), v(100., 0.)], false), Corner::Miter)).volume / 100.0;
    let made = |corner, how: MemberHow| {
        let mut d = frame(ell.clone(), corner);
        let id = d.features.last().unwrap().id;
        if let FeatureKind::Extra(Extra::Member { how: h, .. }) = &mut d.get_mut(id).unwrap().kind {
            *h = how;
        }
        out(&d)
    };
    let gap = MemberHow { gap: 2.0, ..Default::default() };
    let lost = |corner| made(corner, Default::default()).volume - made(corner, gap).volume;
    near(lost(Corner::Miter), area * 2f64.sqrt() * 2.0, 0.5);
    near(lost(Corner::Butt), area * 2.0, 0.5);
    // Butt1 or Butt2: the one along X runs to the outside, or the other.
    let long = |how| { let o = made(Corner::Butt, how); o.bodies.iter().map(|b| b.volume / area).fold(0.0, f64::max) };
    let (one, two) = (long(Default::default()), long(MemberHow { other_through: true, ..Default::default() }));
    assert!((one - 420.0).abs() < 1.0 && (two - 380.0).abs() < 1.0 || (one - 380.0).abs() < 1.0 && (two - 420.0).abs() < 1.0, "{one} {two}");
    // A cap 40 x 20 x 5 with its corners cut off by 4, or rounded by 4.
    let cap = |how: EndCapHow| {
        let mut d = Document::new("t");
        let sketch = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: lines(&[v(0., 0.), v(40., 0.), v(40., 20.), v(0., 20.)], true) });
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 30., ..Default::default() } });
        d.add_feature(FeatureKind::Extra(Extra::EndCap { face: Some(FaceRef { point: p(20., 10., 30.), normal: DVec3::Z, radius: 0.0 }), thickness: 5.0, inset: 0.0, inward: false, how }));
        out(&d).volume - 24000.0
    };
    near(cap(Default::default()), 4000.0, 1e-6);
    near(cap(EndCapHow { corner: 4.0, round: false }), 5.0 * (800.0 - 4.0 * 8.0), 1e-6);
    near(cap(EndCapHow { corner: 4.0, round: true }), 5.0 * (800.0 - (4.0 - std::f64::consts::PI) * 16.0), 1e-6);
}

/// Members made apart, joined by Trim/Extend: mitered, butted, or cut to
/// fit round another body.
#[test]
fn trim_extend_corners_and_bodies() {
    use mendy_document::extra::{TrimCorner, TrimHow};
    // One along X from 50, one along Y from 30: the corner is the origin.
    let lone = |corner: TrimCorner, gap: f64, swap: bool| {
        let mut d = frame(lines(&[v(50., 0.), v(250., 0.)], false), Corner::Miter);
        let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: lines(&[v(0., 30.), v(0., 330.)], false) });
        let profile = d.features.iter().find_map(|f| match &f.kind { FeatureKind::Extra(Extra::Member { profile, .. }) => Some(profile.clone()), _ => None }).unwrap();
        d.add_feature(FeatureKind::Extra(Extra::Member { sketches: vec![s], profile, corner: Corner::Miter, angle_deg: 0., mirror: false, how: Default::default() }));
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        let mark = |i: usize| BodyMark { center: o.bodies[i].center, volume: o.bodies[i].volume, surface: false };
        let (a, b) = if swap { (1, 0) } else { (0, 1) };
        let t = d.add_feature(FeatureKind::Extra(Extra::TrimExtend { bodies: vec![mark(a)], boundary: None, how: TrimHow { corner, tools: vec![mark(b)], gap } }));
        (d, t, o.volume / 500.)
    };
    for (corner, want) in [(TrimCorner::Miter, 250. + 330.), (TrimCorner::Butt1, 270. + 310.), (TrimCorner::Butt2, 230. + 350.)] {
        let (d, _, area) = lone(corner, 0., false);
        let o = out(&d);
        assert_eq!(o.solid_count, 2);
        near(o.volume, area * want, 2.);
        // Eight walls outside and inside each (four round corners in each
        // set), and the two ends: no seams.
        assert_eq!(o.faces.len(), 2 * 18, "{corner:?}");
        let (lo, hi) = o.bbox.unwrap();
        near(lo.x, -20., 1e-3);
        near(lo.y, -20., 1e-3);
        near(hi.x, 250., 1e-3);
        // The same again with a gap of 2 at the end of the one that stops.
        if corner != TrimCorner::Miter {
            near(out(&lone(corner, 2., false).0).volume, area * (want - 2.), 2.);
        }
        let mut k = Kernel::new();
        k.rebuild(&d, None);
        assert!(k.interference().unwrap().iter().all(|c| c.volume < 1e-3));
    }
    // The one along X runs on to the other, which stands at x = -20 to 20
    // from y = 30 on: past it. So the other way round nothing is met.
    let (d, t, _) = lone(TrimCorner::Trim, 0., false);
    assert!(Kernel::new().rebuild(&d, None).errors.iter().any(|e| *e.0 == t));
    // Two that cross: a tee, cut to the round of nothing but its flat side.
    let mut d = frame(lines(&[v(50., 100.), v(250., 100.)], false), Corner::Miter);
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: lines(&[v(0., 0.), v(0., 330.)], false) });
    let profile = d.features.iter().find_map(|f| match &f.kind { FeatureKind::Extra(Extra::Member { profile, .. }) => Some(profile.clone()), _ => None }).unwrap();
    d.add_feature(FeatureKind::Extra(Extra::Member { sketches: vec![s], profile, corner: Corner::Miter, angle_deg: 0., mirror: false, how: Default::default() }));
    let o = out(&d);
    let area = o.volume / 530.;
    let mark = |i: usize| BodyMark { center: o.bodies[i].center, volume: o.bodies[i].volume, surface: false };
    d.add_feature(FeatureKind::Extra(Extra::TrimExtend { bodies: vec![mark(0)], boundary: None, how: TrimHow { corner: TrimCorner::Trim, tools: vec![mark(1)], gap: 0. } }));
    let o = out(&d);
    assert_eq!(o.solid_count, 2);
    // (A little into the round corners of the other tube.)
    let more = o.volume - area * (230. + 330.);
    assert!(more > 0. && more < area * 2., "{more}");
}

/// A section drawn by the user: its line through the origin of its sketch,
/// which is at a corner of it, or through its middle.
#[test]
fn members_of_a_drawn_profile() {
    use mendy_document::sketch::EntityKind;
    // An L of 30 x 20, 5 thick, with a round hole in its foot.
    let mut k = lines(&[v(0., 0.), v(30., 0.), v(30., 5.), v(5., 5.), v(5., 20.), v(0., 20.)], true);
    let c = k.add_point(v(20., 2.5));
    k.add_entity(EntityKind::Circle { center: c, radius: 1. }, false);
    let area = 30. * 5. + 15. * 5. - std::f64::consts::PI;
    let rect = || lines(&[v(0., 0.), v(400., 0.), v(400., 300.), v(0., 300.)], true);
    let with = |sketch, corner, centered| {
        let mut d = frame(sketch, corner);
        let own = Profile::drawn(&k, "Mine", "Ell", "30 x 20", centered).unwrap();
        if let Some(FeatureKind::Extra(Extra::Member { profile, .. })) = d.features.last_mut().map(|f| &mut f.kind) { *profile = own }
        // Kept with the part.
        let d: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        out(&d)
    };
    for centered in [false, true] {
        let one = with(lines(&[v(0., 0.), v(100., 0.)], false), Corner::Miter, centered);
        near(one.volume, area * 100., 1e-2);
        let (lo, hi) = one.bbox.unwrap();
        // Its height is out of the plane of the frame.
        near(hi.z - lo.z, 20., 1e-6);
        near(lo.z, if centered { -10. } else { 0. }, 1e-6);
        near((hi.y - lo.y).abs(), 30., 1e-6);
        for corner in [Corner::Miter, Corner::Butt, Corner::None] {
            let o = with(rect(), corner, centered);
            assert_eq!(o.solid_count, 4);
            assert_eq!(o.members[0].description, "Ell 30 x 20");
            let (a, b) = o.bbox.unwrap();
            assert!(b.x - a.x < 400. + 60. + 1e-6 && b.y - a.y < 300. + 60. + 1e-6, "{corner:?} {a} {b}");
            // A corner leaves no more than one foot of a member out or over.
            near(o.volume / area, 1400., 4. * 30. + 1.);
        }
    }
    assert!(Profile::drawn(&lines(&[v(0., 0.), v(9., 0.)], false), "", "", "", false).unwrap_err().contains("no closed outline"));
}
