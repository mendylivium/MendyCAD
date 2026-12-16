//! Sketch text on a line or an arc follows it, and reads the right way.

use mendy_document::DVec2;
use mendy_document::sketch::{Constraint, EntityKind, Sketch};
use mendy_document::text::SketchText;

/// A text whose point is on a line from `a` to `b`.
fn on_line(a: (f64, f64), b: (f64, f64)) -> f64 {
    let mut s = Sketch::new();
    let (pa, pb) = (s.add_point(DVec2::new(a.0, a.1)), s.add_point(DVec2::new(b.0, b.1)));
    let line = s.add_line(pa, pb, false);
    let p = s.add_point(DVec2::new((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
    let anchor = s.add_entity(EntityKind::Point { p }, true);
    s.add_constraint(Constraint::PointOnLine(p, line), DVec2::ZERO);
    let t = SketchText::new(anchor);
    s.texts.push(t.clone());
    s.text_angle(&t)
}

#[test]
fn text_turns_with_its_line() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(near(on_line((0.0, 0.0), (0.0, 10.0)), 90.0));
    // Drawn the other way, it still reads upwards and left to right.
    assert!(near(on_line((0.0, 10.0), (0.0, 0.0)), 90.0));
    assert!(near(on_line((10.0, 0.0), (0.0, 0.0)), 0.0));
    let slope = 30f64.to_radians();
    assert!(near(on_line((0.0, 0.0), (10.0 * slope.cos(), 10.0 * slope.sin())), 30.0));
    assert!(near(on_line((10.0 * slope.cos(), 10.0 * slope.sin()), (0.0, 0.0)), 30.0));
}

#[test]
fn text_alone_keeps_its_angle() {
    let mut s = Sketch::new();
    let p = s.add_point(DVec2::new(3.0, 4.0));
    let anchor = s.add_entity(EntityKind::Point { p }, true);
    let mut t = SketchText::new(anchor);
    t.angle_deg = 12.0;
    s.texts.push(t.clone());
    assert_eq!(s.text_angle(&t), 12.0);
    // The outlines of a standing text are taller than wide.
    let mut s2 = Sketch::new();
    let (a, b) = (s2.add_point(DVec2::ZERO), s2.add_point(DVec2::new(0.0, 50.0)));
    let line = s2.add_line(a, b, false);
    let q = s2.add_point(DVec2::new(0.0, 5.0));
    let anchor = s2.add_entity(EntityKind::Point { p: q }, true);
    s2.add_constraint(Constraint::PointOnLine(q, line), DVec2::ZERO);
    let mut t2 = SketchText::new(anchor);
    t2.text = "WIDE TEXT".into();
    t2.resolved = t2.text.clone();
    let pts: Vec<DVec2> = s2.text_outlines(&t2).into_iter().flatten().collect();
    let (lo, hi) = pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    assert!(hi.y - lo.y > 3.0 * (hi.x - lo.x), "{lo} {hi}");
}

#[test]
fn fonts_given_by_their_contents() {
    use mendy_document::text::{DEFAULT_DATA, add_font_data, added_fonts, font_exists, sample};
    assert!(!font_exists("Uploaded Sans"));
    assert!(!add_font_data("Not A Font", b"hello".to_vec()));
    assert!(!font_exists("Not A Font"));
    assert!(add_font_data("Uploaded Sans", DEFAULT_DATA.to_vec()));
    assert!(font_exists("Uploaded Sans"));
    assert!(added_fonts().contains(&"Uploaded Sans".to_string()));
    assert!(!sample("Uploaded Sans", "A").is_empty());
}
