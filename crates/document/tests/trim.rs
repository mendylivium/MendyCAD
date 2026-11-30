use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::sketch_ops::*;
use mendy_document::DVec2;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(s: &mut Sketch, a: DVec2, b: DVec2) -> usize {
    let (a, b) = (s.add_point(a), s.add_point(b));
    s.add_line(a, b, false)
}

fn len(s: &Sketch) -> f64 {
    s.live_entities().filter_map(|(e, _)| s.line_points(e)).map(|(a, b)| s.p(a).distance(s.p(b))).sum()
}

/// A long line across two upright ones, at 3 and 7.
fn ladder() -> (Sketch, usize, [usize; 2]) {
    let mut s = Sketch::new();
    let e = line(&mut s, v(0., 0.), v(10., 0.));
    let b = [line(&mut s, v(3., -2.), v(3., 2.)), line(&mut s, v(7., -2.), v(7., 2.))];
    (s, e, b)
}

#[test]
fn inside_and_outside() {
    let (mut s, e, b) = ladder();
    trim_between(&mut s, e, b, true).unwrap();
    assert!((len(&s) - 8.0 - 6.0).abs() < 1e-9 && s.solve(), "{}", len(&s));
    let (mut s, e, b) = ladder();
    trim_between(&mut s, e, b, false).unwrap();
    assert!((len(&s) - 8.0 - 4.0).abs() < 1e-9 && s.solve(), "{}", len(&s));
    let (mut s, e, b) = ladder();
    let short = line(&mut s, v(0., 1.), v(5., 1.));
    assert!(trim_between(&mut s, short, b, true).unwrap_err().contains("both"));
    assert!(trim_between(&mut s, b[0], b, true).is_err());
    let _ = e;
    // An arc between the two.
    let (mut s, _, b) = ladder();
    let (c, p, q) = (s.add_point(v(5., 0.)), s.add_point(v(10., 0.)), s.add_point(v(0., 0.)));
    let a = s.add_entity(EntityKind::Arc { center: c, start: p, end: q }, false);
    for l in b {
        let (x, y) = s.line_points(l).unwrap();
        (s.points[x].pos.y, s.points[y].pos.y) = (-9.0, 9.0);
    }
    trim_between(&mut s, a, b, false).unwrap();
    let EntityKind::Arc { start, end, .. } = s.entities[a].kind else { panic!() };
    assert!((s.p(start).x - 7.0).abs() < 1e-9 && (s.p(end).x - 3.0).abs() < 1e-9);
}

#[test]
fn corners() {
    // Both too long, one too short, and which side stays.
    for (a, b, c1, c2, want) in [
        ((v(0., 0.), v(10., 0.)), (v(6., -3.), v(6., 5.)), v(1., 0.), v(6., 4.), 11.0),
        ((v(0., 0.), v(10., 0.)), (v(6., -3.), v(6., 5.)), v(9., 0.), v(6., -2.), 7.0),
        ((v(0., 0.), v(4., 0.)), (v(6., 2.), v(6., 5.)), v(1., 0.), v(6., 4.), 11.0),
    ] {
        let mut s = Sketch::new();
        let (x, y) = (line(&mut s, a.0, a.1), line(&mut s, b.0, b.1));
        trim_corner(&mut s, (x, c1), (y, c2)).unwrap();
        assert!((len(&s) - want).abs() < 1e-9, "{}", len(&s));
        let (p, q) = (s.line_points(x).unwrap(), s.line_points(y).unwrap());
        assert!([p.0, p.1].iter().any(|i| *i == q.0 || *i == q.1), "one point");
    }
    // A line and an arc.
    let mut s = Sketch::new();
    let (c, p, q) = (s.add_point(v(0., 0.)), s.add_point(v(5., 0.)), s.add_point(v(-5., 0.)));
    let arc = s.add_entity(EntityKind::Arc { center: c, start: p, end: q }, false);
    let l = line(&mut s, v(3., 0.), v(3., 9.));
    trim_corner(&mut s, (arc, v(-3., 4.)), (l, v(3., 1.))).unwrap();
    let EntityKind::Arc { start, .. } = s.entities[arc].kind else { panic!() };
    assert!(s.p(start).distance(v(3., 4.)) < 1e-6 && (len(&s) - 4.0).abs() < 1e-6, "{} {}", s.p(start), len(&s));
    let mut s = Sketch::new();
    let (x, y) = (line(&mut s, v(0., 0.), v(4., 0.)), line(&mut s, v(0., 1.), v(4., 1.)));
    assert!(trim_corner(&mut s, (x, v(1., 0.)), (y, v(1., 1.))).is_err() && trim_corner(&mut s, (x, v(1., 0.)), (x, v(1., 0.))).is_err());
}

#[test]
fn pieces_and_paths() {
    let (mut s, e, _) = ladder();
    let p = trim_piece(&s, e, v(5., 0.));
    assert!(p[0].distance(v(3., 0.)) < 1e-9 && p[1].distance(v(7., 0.)) < 1e-9, "{p:?}");
    assert_eq!(trim_piece(&s, e, v(1., 0.)), [v(0., 0.), v(3., 0.)]);
    // What the preview shows is what goes.
    let before = len(&s);
    trim(&mut s, e, v(5., 0.));
    assert!((before - len(&s) - 4.0).abs() < 1e-9);
    // A circle cut by a line: the half that was pointed at.
    let mut s = Sketch::new();
    let c = s.add_point(v(0., 0.));
    let o = s.add_entity(EntityKind::Circle { center: c, radius: 2.0 }, false);
    line(&mut s, v(-5., 0.), v(5., 0.));
    assert!(trim_piece(&s, o, v(0., -2.)).iter().all(|p| p.y < 1e-9) && trim_piece(&s, o, v(0., 2.)).iter().all(|p| p.y > -1e-9));
    // A path across everything.
    let hit = crossed(&s, v(1., 5.), v(1., -5.));
    assert_eq!(hit.iter().map(|h| h.0).collect::<Vec<_>>(), [o, 1, o]);
    assert!(crossed(&s, v(8., 5.), v(8., -5.)).is_empty());
}
