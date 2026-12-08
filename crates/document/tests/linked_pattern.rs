//! Sketch patterns whose copies follow their seed.

use mendy_document::sketch::*;
use mendy_document::sketch_ops::{Placement, duplicate_linked};
use mendy_document::DVec2;

fn near(a: DVec2, b: DVec2) {
    assert!(a.distance(b) < 1e-6, "{a} vs {b}");
}

#[test]
fn copies_follow_the_seed() {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(10.0, 5.0));
    let seed = s.add_entity(EntityKind::Circle { center: c, radius: 2.0 }, false);
    let dia = s.add_constraint(Constraint::Diameter { e: seed, value: 4.0 }, DVec2::ZERO);
    // Three to the right, 15 apart.
    let copies: Vec<EntityId> = (1..=3).flat_map(|i| duplicate_linked(&mut s, &[seed], &Placement { center: DVec2::ZERO, angle: 0.0, scale: 1.0, shift: DVec2::new(15.0 * i as f64, 0.0) }, None)).collect();
    assert!(s.solve());
    // The copies add nothing to define.
    let dof = s.report.dof;
    // Moved and made larger: the copies follow.
    s.points[c].pos = DVec2::new(20.0, 8.0);
    s.constraints[dia].kind = Constraint::Diameter { e: seed, value: 6.0 };
    assert!(s.solve());
    assert_eq!(s.report.dof, dof);
    for (i, e) in copies.iter().enumerate() {
        near(s.p(s.center(*e).unwrap()), DVec2::new(20.0 + 15.0 * (i + 1) as f64, 8.0));
        assert!((s.radius(*e).unwrap() - 3.0).abs() < 1e-6);
    }
    // Saved and read back, it still follows.
    let mut back: Sketch = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    back.points[c].pos = DVec2::new(0.0, 0.0);
    back.solve();
    near(back.p(back.center(copies[2]).unwrap()), DVec2::new(45.0, 0.0));
    // A deleted copy is forgotten; with the seed gone the rest are free.
    back.delete_entity(copies[0]);
    back.solve();
    assert_eq!(back.linked.len(), 2);
    back.delete_entity(seed);
    back.solve();
    assert!(back.linked.is_empty());
    assert!(!back.points[back.center(copies[1]).unwrap()].fixed);
}

#[test]
fn circular_copies_turn_about_a_center_point() {
    let mut s = Sketch::new();
    let o = s.add_point(DVec2::new(0.0, 0.0));
    s.add_entity(EntityKind::Point { p: o }, true);
    let a = s.add_point(DVec2::new(10.0, 0.0));
    let b = s.add_point(DVec2::new(12.0, 0.0));
    let seed = s.add_line(a, b, false);
    let quarter = Placement { center: DVec2::ZERO, angle: std::f64::consts::FRAC_PI_2, scale: 1.0, shift: DVec2::ZERO };
    let copy = duplicate_linked(&mut s, &[seed], &quarter, Some(o))[0];
    s.points[o].pos = DVec2::new(5.0, 0.0);
    s.solve();
    let (p, q) = s.line_points(copy).unwrap();
    near(s.p(p), DVec2::new(5.0, 5.0));
    near(s.p(q), DVec2::new(5.0, 7.0));
}
