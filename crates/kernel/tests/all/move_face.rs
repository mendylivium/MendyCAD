//! Move Face: offset, translate and rotate.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::f64::consts::PI;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}
fn p(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
fn front() -> PlaneRef {
    PlaneRef::Std(StdPlane::Front)
}
/// A block 40 × 20 × 10 standing on the Front plane, with a hole of radius
/// 3 through it at (20, 10) if `hole`.
fn block(hole: bool) -> Document {
    let mut d = Document::new("t");
    let mut s = Sketch::new();
    let q = [v(0., 0.), v(40., 0.), v(40., 20.), v(0., 20.)].map(|x| s.add_point(x));
    for i in 0..4 {
        s.add_line(q[i], q[(i + 1) % 4], false);
    }
    let sketch = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10., ..Default::default() } });
    if hole {
        let mut s = Sketch::new();
        let center = s.add_point(v(20., 10.));
        s.add_entity(EntityKind::Circle { center, radius: 3. }, false);
        let h = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch: h, cut: true, params: ExtrudeParams { reverse: true, end: EndCondition::ThroughAll, ..Default::default() } });
    }
    d
}
fn out(d: &Document) -> BuildOutput {
    let o = Kernel::new().rebuild(d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o
}
fn top() -> FaceRef {
    FaceRef { point: p(20., 5., 10.), normal: DVec3::Z, radius: 0.0 }
}
fn hole_face() -> FaceRef {
    // As the app makes it for a curved face: its center, no normal.
    FaceRef { point: p(20., 10., 5.), normal: DVec3::ZERO, radius: 3.0 }
}
fn mv(faces: Vec<FaceRef>, how: FaceMove) -> Extra {
    mf(faces, how, 5.0, DVec3::ZERO, None, 0.0)
}
fn mf(faces: Vec<FaceRef>, how: FaceMove, distance: f64, delta: DVec3, axis: Option<AxisRef>, angle_deg: f64) -> Extra {
    Extra::MoveFace { faces, how, distance, reverse: false, delta, axis, angle_deg }
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} vs {b}");
}
/// The center of the cylindrical face of the hole.
fn hole_at(o: &BuildOutput) -> DVec3 {
    o.faces.iter().find(|f| f.radius.is_some_and(|r| (r - 3.0).abs() < 1e-6)).expect("the hole").center
}

#[test]
fn offset_pushes_and_pulls_a_face() {
    let mut d = block(false);
    let id = d.add_feature(FeatureKind::Extra(mv(vec![top()], FaceMove::Offset)));
    let o = out(&d);
    near(o.volume, 40. * 20. * 15., 1e-6);
    assert_eq!(o.faces.len(), 6);
    if let FeatureKind::Extra(Extra::MoveFace { reverse, .. }) = &mut d.get_mut(id).unwrap().kind {
        *reverse = true;
    }
    near(out(&d).volume, 40. * 20. * 5., 1e-6);
}

#[test]
fn offset_makes_a_hole_smaller() {
    let mut d = block(true);
    d.add_feature(FeatureKind::Extra(mf(vec![hole_face()], FaceMove::Offset, 1.0, DVec3::ZERO, None, 0.0)));
    let o = out(&d);
    // The hole's face looks into the hole: offsetting it fills the hole in.
    near(o.volume, 8000. - PI * 4. * 10., 1e-3);
    assert!(o.faces.iter().any(|f| f.radius.is_some_and(|r| (r - 2.0).abs() < 1e-6)));
}

#[test]
fn translate_moves_a_flat_face_and_a_hole() {
    let mut d = block(false);
    d.add_feature(FeatureKind::Extra(mf(vec![top()], FaceMove::Translate, 0.0, p(0., 0., 3.), None, 0.0)));
    near(out(&d).volume, 40. * 20. * 13., 1e-6);

    let mut d = block(true);
    d.add_feature(FeatureKind::Extra(mf(vec![hole_face()], FaceMove::Translate, 0.0, p(8., -2., 0.), None, 0.0)));
    let o = out(&d);
    near(o.volume, 8000. - PI * 9. * 10., 1e-3);
    let c = hole_at(&o);
    near(c.x, 28., 1e-6);
    near(c.y, 8., 1e-6);
    assert_eq!(o.solid_count, 1);
}

#[test]
fn rotate_turns_a_hole_about_an_axis() {
    let mut d = block(true);
    let a = 10f64.to_radians();
    d.add_feature(FeatureKind::Extra(mf(vec![hole_face()], FaceMove::Rotate, 0.0, DVec3::ZERO, Some(AxisRef::Std(StdAxis::Z)), 10.0)));
    let o = out(&d);
    near(o.volume, 8000. - PI * 9. * 10., 1e-3);
    let c = hole_at(&o);
    near(c.x, 20. * a.cos() - 10. * a.sin(), 1e-6);
    near(c.y, 20. * a.sin() + 10. * a.cos(), 1e-6);
}

/// A hole through a plate leans, and still goes through it: it is not left
/// closed by a skin where the flat ends of what filled it leaned as well.
#[test]
fn a_leaning_hole_stays_open() {
    let mut d = block(true);
    let a = 10f64.to_radians();
    d.add_feature(FeatureKind::Extra(mf(vec![hole_face()], FaceMove::Rotate, 0.0, DVec3::ZERO, Some(AxisRef::Std(StdAxis::X)), 10.0)));
    let o = out(&d);
    near(o.volume, 8000. - PI * 9. * 10. / a.cos(), 1e-3);
    assert_eq!((o.solid_count, o.faces.len()), (1, 7));
}

/// The inside of a pipe leans, farther than its wall is thick: it comes out
/// on one side, and the ends stay open.
#[test]
fn the_inside_of_a_pipe_leans() {
    let (big, small, long, a) = (20.0f64, 19.0f64, 60.0f64, 2f64.to_radians());
    let mut d = Document::new("pipe");
    let mut s = Sketch::new();
    for r in [big, small] {
        let center = s.add_point(v(0., 0.));
        s.add_entity(EntityKind::Circle { center, radius: r }, false);
    }
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: long, ..Default::default() } });
    let inside = FaceRef { point: p(0., 0., long / 2.), normal: DVec3::ZERO, radius: small };
    d.add_feature(FeatureKind::Extra(mf(vec![inside], FaceMove::Rotate, 0.0, DVec3::ZERO, Some(AxisRef::Std(StdAxis::X)), 2.0)));
    let o = Kernel::new().rebuild(&d, None);
    if !o.errors.is_empty() {
        // Better none than one that is wrong.
        near(o.volume, PI * (big * big - small * small) * long, 1e-3);
        return;
    }
    // What is left at each height, by strips.
    let (n, m) = (400, 2000);
    let want: f64 = (0..n)
        .map(|i| {
            let z = (i as f64 + 0.5) / n as f64 * long;
            let shift = z * a.tan();
            let hole: f64 = (0..m)
                .map(|j| {
                    let x = small * ((j as f64 + 0.5) / m as f64 * 2.0 - 1.0);
                    let (h, g) = ((small * small - x * x).sqrt() / a.cos(), (big * big - x * x).sqrt());
                    ((shift + h).min(g) - (shift - h).max(-g)).max(0.0) * 2.0 * small / m as f64
                })
                .sum();
            (PI * big * big - hole) * long / n as f64
        })
        .sum();
    near(o.volume, want, want * 1e-3);
}

#[test]
fn move_face_explains_what_it_cannot_do() {
    // No axis to turn about.
    let mut d = block(true);
    d.add_feature(FeatureKind::Extra(mf(vec![hole_face()], FaceMove::Rotate, 0.0, DVec3::ZERO, None, 10.0)));
    assert!(!Kernel::new().rebuild(&d, None).errors.is_empty());
    // The top face cannot slide sideways: nothing closes the gap it leaves.
    let mut d = block(false);
    d.add_feature(FeatureKind::Extra(mf(vec![top()], FaceMove::Translate, 0.0, p(5., 0., 0.), None, 0.0)));
    let o = Kernel::new().rebuild(&d, None);
    assert!(o.errors.values().any(|m| m.contains("cannot")), "{:?}", o.errors);
    // The body stays as it was.
    assert_eq!(o.bodies.len(), 1);
    near(o.bodies[0].volume, 40. * 20. * 10., 1e-6);
}



#[test]
fn projected_curve_and_plane_curves() {
    // A circle on the Front plane, carried up onto the top face (z = 10).
    let mut d = block(false);
    let mut s = Sketch::new();
    let c = s.add_point(v(20., 10.));
    s.add_entity(EntityKind::Circle { center: c, radius: 5. }, false);
    let sk = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
    let id = d.add_feature(FeatureKind::Extra(Extra::ProjectedCurve { sketch: sk, faces: vec![top()], how: Default::default() }));
    let o = out(&d);
    let curves = &o.curves[&id];
    assert!(!curves.is_empty());
    let pts: Vec<DVec3> = curves.iter().flatten().copied().collect();
    assert!(pts.iter().all(|p| (p.z - 10.0).abs() < 1e-6), "{pts:?}");
    let len: f64 = curves.iter().map(|c| c.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()).sum();
    near(len, 2.0 * PI * 5.0, 0.2);
    // The plane z = 5 cuts the block in a 40 × 20 rectangle.
    let mut k = Kernel::new();
    assert!(k.rebuild(&block(false), None).errors.is_empty());
    let f = Frame { origin: p(0., 0., 5.), x: DVec3::X, y: DVec3::Y };
    let cut = k.plane_curves(&f).unwrap();
    let len: f64 = cut.iter().map(|c| c.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()).sum();
    near(len, 120.0, 1e-6);
    // The plane of the top face: its outline.
    let f = Frame { origin: p(0., 0., 10.), x: DVec3::X, y: DVec3::Y };
    let cut = k.plane_curves(&f).unwrap();
    let len: f64 = cut.iter().map(|c| c.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()).sum();
    near(len, 120.0, 1e-6);
}

/// Sketch on Faces to one side only, reversed; and Sketch on Sketch.
#[test]
fn projected_curve_ways() {
    let len = |o: &BuildOutput, id| o.curves[&id].iter().map(|c| c.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()).sum::<f64>();
    let circle = |d: &mut Document, plane: PlaneRef, at: DVec2, r: f64| {
        let mut s = Sketch::new();
        let c = s.add_point(at);
        s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
        d.add_feature(FeatureKind::Sketch { plane, sketch: s })
    };
    let curve = |d: &mut Document, sketch, faces, how| d.add_feature(FeatureKind::Extra(Extra::ProjectedCurve { sketch, faces, how }));
    let one = Projection { both: false, ..Default::default() };
    // The top is in front of the Front plane: that way it is met, not the other.
    for (reverse, met) in [(false, true), (true, false)] {
        let mut d = block(false);
        let sk = circle(&mut d, front(), v(20., 10.), 5.);
        let id = curve(&mut d, sk, vec![top()], Projection { reverse, ..one.clone() });
        let o = Kernel::new().rebuild(&d, None);
        assert_eq!(o.errors.is_empty(), met, "{:?}", o.errors);
        if met {
            near(len(&o, id), 2.0 * PI * 5.0, 0.2);
        } else {
            assert!(o.errors[&id].contains("Reverse Projection"), "{:?}", o.errors);
        }
    }
    // A circle seen from the front, a slanted line seen from above: the
    // circle's cylinder cut by a plane at 45 degrees, an ellipse.
    let mut d = Document::new("curve");
    let a = circle(&mut d, PlaneRef::Std(StdPlane::Front), v(0., 0.), 10.);
    let mut s = Sketch::new();
    let (p, q) = (s.add_point(v(-20., -20.)), s.add_point(v(20., 20.)));
    s.add_line(p, q, false);
    let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    let id = curve(&mut d, a, vec![], Projection { on_sketch: true, onto: Some(b), ..one.clone() });
    let o = out(&d);
    // Half axes 10 and 10√2 (Ramanujan).
    let (m, n) = (10.0 * 2f64.sqrt(), 10.0);
    near(len(&o, id), PI * (3.0 * (m + n) - ((3.0 * m + n) * (m + 3.0 * n)).sqrt()), 0.3);
    assert!(o.curves[&id].iter().flatten().all(|p| (p.x.hypot(p.y) - 10.0).abs() < 1e-3 && (p.x.abs() - p.z.abs()).abs() < 1e-3));
    // The same both ways round.
    let mut e = d.clone();
    e.get_mut(id).unwrap().kind = FeatureKind::Extra(Extra::ProjectedCurve { sketch: b, faces: vec![], how: Projection { on_sketch: true, onto: Some(a), ..one.clone() } });
    near(len(&out(&e), id), len(&o, id), 0.05);
    // Two sketches on one plane have no such curve.
    let c = circle(&mut d, PlaneRef::Std(StdPlane::Front), v(0., 0.), 5.);
    let id = curve(&mut d, a, vec![], Projection { on_sketch: true, onto: Some(c), ..one });
    assert!(Kernel::new().rebuild(&d, None).errors[&id].contains("parallel"));
}

/// The underside of a plate between two walls, slid past one of them: nothing
/// may stand out farther than the face goes (it stood out once more as far).
#[test]
fn a_plate_slid_past_a_thin_wall() {
    let mut d = Document::new("channel");
    let mut s = Sketch::new();
    let at = [v(0., 0.), v(6., 0.), v(6., 40.), v(94., 40.), v(94., 0.), v(100., 0.), v(100., 46.), v(0., 46.)].map(|p| s.add_point(p));
    for i in 0..8 {
        s.add_line(at[i], at[(i + 1) % 8], false);
    }
    let s = d.add_feature(FeatureKind::Sketch { plane: front(), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 30.0, ..Default::default() } });
    let was = Kernel::new().rebuild(&d, None).volume;
    for by in [20.0, 3.0] {
        let mut d = d.clone();
        let under = FaceRef { point: p(50., 40., 15.), normal: p(0., -1., 0.), radius: 0.0 };
        d.add_feature(FeatureKind::Extra(mf(vec![under], FaceMove::Translate, 0.0, p(by, 0., 0.), None, 0.0)));
        let o = Kernel::new().rebuild(&d, None);
        if !o.errors.is_empty() {
            // Better none than one that is wrong.
            near(o.volume, was, 1e-3);
            continue;
        }
        let far = o.mesh.positions.iter().map(|p| p[0]).fold(0.0, f32::max);
        assert!(far as f64 <= 94.0 + by.max(6.0) + 1e-3, "{by}: out to {far}");
    }
}
