use mendy_document::profile::{loop_polygon, regions, signed_area};
use mendy_document::sketch::*;
use mendy_document::sketch_ops::*;
use mendy_document::*;
use std::f64::consts::PI;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
/// Fully dimensioned w x h rectangle with a corner at the origin.
fn rect(w: f64, h: f64) -> (Sketch, [usize; 4]) {
    let mut s = Sketch::new();
    let p = [ORIGIN, s.add_point(v(w, 0.)), s.add_point(v(w, h)), s.add_point(v(0., h))];
    let l = [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4], false));
    for i in [0, 2] { s.add_constraint(Constraint::Horizontal(l[i]), v(0., 0.)); }
    for i in [1, 3] { s.add_constraint(Constraint::Vertical(l[i]), v(0., 0.)); }
    s.add_constraint(Constraint::Distance { a: p[0], b: p[1], value: w, orient: DistOrient::Aligned }, v(0., -5.));
    s.add_constraint(Constraint::Distance { a: p[1], b: p[2], value: h, orient: DistOrient::Aligned }, v(w + 5., 0.));
    s.solve();
    assert_eq!(s.state(), DefinitionState::FullyDefined);
    (s, l)
}
fn area(s: &Sketch) -> f64 { regions(s).iter().map(|r| signed_area(&loop_polygon(&r.outer)).abs() - r.holes.iter().map(|h| signed_area(&loop_polygon(h)).abs()).sum::<f64>()).sum() }
#[track_caller]
fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }
#[track_caller]
fn set_dim(s: &mut Sketch, pick: impl Fn(&Constraint) -> bool, val: f64) {
    let i = s.live_constraints().find(|(_, c)| pick(&c.kind)).expect("dimension").0;
    s.constraints[i].kind.set_display_value(val);
    assert!(s.solve(), "{:?}", s.report);
}

#[test] fn fillet_every_corner_stays_fully_defined() {
    let (mut s, l) = rect(40., 20.);
    for i in 0..4 {
        fillet(&mut s, l[i], l[(i + 1) % 4], 3.).unwrap();
        assert_eq!(s.state(), DefinitionState::FullyDefined, "corner {i}: {:?}", s.report);
    }
    near(area(&s), 800. - (4. - PI) * 9., 0.2);
    // overall size is still driven by the original dimensions (virtual sharps)
    set_dim(&mut s, |c| matches!(c, Constraint::Distance { value, .. } if *value == 40.), 60.);
    near(area(&s), 1200. - (4. - PI) * 9., 0.2);
    set_dim(&mut s, |c| matches!(c, Constraint::Radius { .. }), 5.);
    near(area(&s), 1200. - (4. - PI) / 4. * (27. + 25.), 0.2);
}
#[test] fn fillet_rejects_big_radius_untouched() {
    let (mut s, l) = rect(40., 20.);
    let before = s.to_owned();
    assert!(fillet(&mut s, l[0], l[1], 25.).is_err());
    assert!(s == before);
}
#[test] fn fillet_joins_separate_lines() {
    let mut s = Sketch::new();
    let p = [v(0., 0.), v(8., 0.), v(10., 3.), v(10., 10.)].map(|q| s.add_point(q));
    let (a, b) = (s.add_line(p[0], p[1], false), s.add_line(p[2], p[3], false));
    let e = fillet(&mut s, a, b, 2.).unwrap();
    let (_, x) = s.line_points(a).unwrap();
    assert!(s.p(x).distance(v(8., 0.)) < 1e-6);
    near(s.radius(e).unwrap(), 2., 1e-6);
    assert_ne!(s.state(), DefinitionState::OverDefined);
}
#[test] fn offset_rectangle_both_sides_and_drive() {
    for (side, d, want) in [(v(20., -9.), 2., 44. * 24.), (v(20., 9.), 2., 36. * 16.)] {
        let (mut s, l) = rect(40., 20.);
        assert_eq!(offset(&mut s, l[0], d, side), Ok(true));
        assert_eq!(s.state(), DefinitionState::FullyDefined, "{:?}", s.report);
        near(area(&s), (800f64 - want).abs(), 1e-3);
        set_dim(&mut s, |c| matches!(c, Constraint::Offset { .. }), 5.);
        let w = if want > 800. { 50. * 30. } else { 30. * 10. };
        near(area(&s), (800f64 - w).abs(), 1e-3);
    }
}
#[test] fn offset_follows_resized_source() {
    let (mut s, l) = rect(40., 20.);
    offset(&mut s, l[0], 2., v(20., -9.)).unwrap();
    set_dim(&mut s, |c| matches!(c, Constraint::Distance { value, .. } if *value == 40.), 100.);
    near(area(&s), 104. * 24. - 2000., 1e-3);
}
#[test] fn offset_filleted_rectangle() {
    let (mut s, l) = rect(40., 20.);
    for i in 0..4 { fillet(&mut s, l[i], l[(i + 1) % 4], 5.).unwrap(); }
    assert_eq!(offset(&mut s, l[0], 2., v(20., 9.)), Ok(true));
    assert_eq!(s.state(), DefinitionState::FullyDefined, "{:?}", s.report);
    near(area(&s), (800. - (4. - PI) * 25.) - (36. * 16. - (4. - PI) * 9.), 0.3);
}
#[test] fn offset_open_chain_and_circle_and_errors() {
    let mut s = Sketch::new();
    let p = [ORIGIN, s.add_point(v(10., 0.)), s.add_point(v(10., 10.))];
    let a = s.add_line(p[0], p[1], false);
    s.add_line(p[1], p[2], false);
    s.solve();
    let dof = s.report.dof;
    assert_eq!(offset(&mut s, a, 1., v(5., 5.)), Ok(true));
    assert_eq!(s.report.dof, dof, "offset must add no freedom");
    let mut s = Sketch::new();
    let e = s.add_entity(EntityKind::Circle { center: ORIGIN, radius: 5. }, false);
    s.add_constraint(Constraint::Diameter { e, value: 10. }, v(0., 0.));
    assert_eq!(offset(&mut s, e, 2., v(1., 0.)), Ok(true));
    assert_eq!(s.state(), DefinitionState::FullyDefined);
    near(area(&s), 16. * PI, 0.1);
    assert!(offset(&mut s, e, 6., v(1., 0.)).is_err());
    let (mut s, l) = rect(40., 20.);
    assert!(offset(&mut s, l[0], 11., v(20., 9.)).is_err(), "inverted offset must be refused");
}
#[test] fn tangent_arc_slot_is_defined() {
    let mut s = Sketch::new();
    let b = s.add_point(v(20., 0.));
    let l = s.add_line(ORIGIN, b, false);
    s.add_constraint(Constraint::Horizontal(l), v(0., 0.));
    s.add_constraint(Constraint::Distance { a: ORIGIN, b, value: 20., orient: DistOrient::Aligned }, v(0., 0.));
    let c = s.add_point(v(20., 10.));
    let arc = tangent_arc(&mut s, b, c).unwrap();
    near(s.radius(arc).unwrap(), 5., 1e-6);
    assert!(s.distance_to_entity(arc, v(25., 5.)) < 1e-6, "bulges away from the line");
    let d = s.add_point(v(0., 10.));
    let l2 = s.add_line(c, d, false);
    s.add_constraint(Constraint::Tangent(arc, l2), v(0., 0.));
    s.add_constraint(Constraint::Parallel(l, l2), v(0., 0.));
    let arc2 = tangent_arc(&mut s, d, ORIGIN).unwrap();
    s.add_constraint(Constraint::Tangent(arc2, l), v(0., 0.));
    s.add_constraint(Constraint::Radius { e: arc, value: 5. }, v(0., 0.));
    s.solve();
    assert_eq!(s.state(), DefinitionState::FullyDefined, "{:?}", s.report);
    near(area(&s), 200. + 25. * PI, 0.3);
}
#[test] fn mirror_half_profile() {
    let mut s = Sketch::new();
    let top = s.add_point(v(0., 30.));
    let axis = s.add_line(ORIGIN, top, true);
    s.add_constraint(Constraint::Vertical(axis), v(0., 0.));
    let p = [ORIGIN, s.add_point(v(10., 0.)), s.add_point(v(10., 8.)), s.add_point(v(0., 18.))];
    let mut list = vec![s.add_line(p[0], p[1], false), s.add_line(p[1], p[2], false)];
    let c = s.add_point(v(0., 8.));
    list.push(s.add_entity(EntityKind::Arc { center: c, start: p[2], end: p[3] }, false));
    s.add_constraint(Constraint::PointOnLine(c, axis), v(0., 0.));
    let k = s.add_point(v(5., 4.));
    list.push(s.add_entity(EntityKind::Circle { center: k, radius: 1. }, false));
    s.solve();
    let dof = s.report.dof;
    list.push(axis);
    let made = mirror(&mut s, &list, axis).unwrap();
    assert_eq!(made.len(), 4);
    assert_ne!(s.state(), DefinitionState::OverDefined, "{:?}", s.report);
    assert!(s.report.dof <= dof, "mirror added freedom: {} > {dof}", s.report.dof);
    near(area(&s), 160. + 50. * PI - 2. * PI, 0.4);
    // dragging one side moves the other
    s.solve_with_drag(&[(k, v(6., 5.))]);
    let EntityKind::Circle { center, .. } = s.entities[*made.last().unwrap()].kind else { panic!() };
    assert!(s.p(center).distance(v(-6., 5.)) < 1e-3, "{}", s.p(center));
}
#[test] fn project_edges() {
    let f = StdPlane::Top.frame();
    let circ = |n: usize, sweep: f64| (0..=n).map(|i| { let a = sweep * i as f64 / n as f64; DVec3::new(3. * a.cos(), 7., 3. * a.sin()) }).collect::<Vec<_>>();
    assert!(matches!(project_edge(&circ(60, 2. * PI), &f), Ok(Projected::Circle(c, r)) if c.length() < 1e-6 && (r - 3.).abs() < 1e-6));
    let Ok(Projected::Arc(c, a, b)) = project_edge(&circ(20, PI / 2.), &f) else { panic!() };
    near((b - c).perp_dot(a - c), -9., 1e-6);
    assert!(matches!(project_edge(&circ(60, 2. * PI), &StdPlane::Front.frame()), Ok(Projected::Line(..))), "edge-on circle");
    let tilted = Frame { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::new(0., 1., -1.).normalize() };
    assert!(project_edge(&circ(60, 2. * PI), &tilted).is_ok_and(|g| g.is_spline()), "ellipse");
    assert!(project_edge(&[DVec3::ZERO, DVec3::Y], &f).is_err(), "perpendicular");
}
#[test] fn converted_curve_is_a_spline() {
    // An involute-like curve on the Top plane (y = -z there).
    let f = StdPlane::Top.frame();
    let inv = |r0: f64| (0..=80).map(|i| { let t = 0.9 * i as f64 / 80.; let (x, y) = (r0 * (t.cos() + t * t.sin()), r0 * (t.sin() - t * t.cos())); DVec3::new(x, 0., -y) }).collect::<Vec<_>>();
    let Ok(g) = project_edge(&inv(20.), &f) else { panic!() };
    assert!(g.is_spline());
    let r = EdgeRef { mid: DVec3::new(1., 2., 3.), a: DVec3::ZERO, b: DVec3::X };
    let mut s = Sketch::new();
    let e = add_converted(&mut s, g.clone(), r).unwrap();
    assert!(add_converted(&mut s, g, r).is_none(), "the same edge twice");
    let Projected::Spline(q, _) = project_edge(&inv(20.), &f).unwrap() else { panic!() };
    let off = |s: &Sketch, q: &[DVec2]| { let c = s.spline_samples(e); q.iter().map(|p| c.windows(2).map(|w| segment_distance(*p, w[0], w[1])).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max) };
    assert!(off(&s, &q) < 0.05, "{}", off(&s, &q));
    let n = s.spline(e).unwrap().points.len();
    assert!((4..=24).contains(&n), "{n} points");
    // The model grows: the spline follows with as many points.
    let g2 = project_edge(&inv(25.), &f).unwrap();
    let Projected::Spline(q2, _) = g2.clone() else { panic!() };
    assert!(update_converted(&mut s, e, g2, r).unwrap());
    assert_eq!(s.spline(e).unwrap().points.len(), n);
    assert!(off(&s, &q2) < 0.06, "{}", off(&s, &q2));
    s.solve();
    assert_ne!(s.state(), DefinitionState::OverDefined);
}
#[test] fn trimmed_converted_line_stays_put() {
    let mut s = Sketch::new();
    let r = EdgeRef { mid: DVec3::ZERO, a: DVec3::ZERO, b: DVec3::X };
    let e = add_converted(&mut s, Projected::Line(v(-10., 0.), v(10., 0.)), r).unwrap();
    assert!(add_converted(&mut s, Projected::Line(v(10., 0.), v(-10., 0.)), r).is_none());
    let (a, b) = (s.add_point(v(0., -5.)), s.add_point(v(0., 5.)));
    s.add_line(a, b, false);
    trim(&mut s, e, v(5., 0.));
    s.solve();
    assert!(s.entity_defined(e) && s.entities[e].converted.is_none());
    assert_ne!(s.state(), DefinitionState::OverDefined);
}
