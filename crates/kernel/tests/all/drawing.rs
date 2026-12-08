//! Hidden line removal.

use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::hlr::{self, Class, Projection};
use mendy_kernel::*;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)].map(|q| s.add_point(q));
    for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
    s
}
fn circle(x: f64, y: f64, radius: f64) -> Sketch {
    let mut s = Sketch::new();
    let center = s.add_point(v(x, y));
    s.add_entity(EntityKind::Circle { center, radius }, false);
    s
}
fn extrude(d: &mut Document, s: Sketch, depth: f64, cut: bool) {
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut, params: ExtrudeParams { depth, reverse: cut, ..Default::default() } });
}
/// A block of 40 x 20 x 10 with a hole of 10 through its middle.
fn block() -> (Kernel, BuildOutput) {
    let mut d = Document::new("t");
    extrude(&mut d, rect(0., 0., 40., 20.), 10., false);
    extrude(&mut d, circle(20., 10., 5.), 10., true);
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    (k, o)
}
fn length(p: &Projection, keep: impl Fn(&hlr::Piece) -> bool) -> f64 {
    p.pieces.iter().filter(|x| keep(x)).flat_map(|x| x.pts.windows(2)).map(|w| w[0].distance(w[1])).sum()
}
#[track_caller]
fn near(a: f64, b: f64, tol: f64) { assert!((a - b).abs() < tol, "{a} vs {b}") }

#[test] fn front_view() {
    let (_, o) = block();
    let p = hlr::project(&o, DVec3::X, DVec3::Y, &hlr::Cut::default(), &[]);
    near(p.lo.distance(v(0., 0.)), 0., 1e-6);
    near(p.hi.distance(v(40., 20.)), 0., 1e-6);
    // The outline and the rim of the hole show. Those at the back lie exactly
    // behind them, and may count as either.
    let want = 120. + 10. * std::f64::consts::PI;
    let (shown, hidden) = (length(&p, |x| !x.hidden), length(&p, |x| x.hidden));
    assert!(shown > want - 0.2, "{shown}");
    near(shown + hidden, 2. * want, 0.5);
    near(p.pieces.iter().filter(|x| x.hidden).flat_map(|x| &x.pts).map(|q| q.x).fold(20., f64::min).min(0.), 0., 1e-6);
    let rims = p.curves.iter().filter_map(|c| c.circle).filter(|c| c.full).count();
    assert_eq!(rims, 2);
}
#[test] fn side_view_hides_the_hole() {
    let (_, o) = block();
    // From above: 40 wide, 10 deep.
    let p = hlr::project(&o, DVec3::X, -DVec3::Z, &hlr::Cut::default(), &[]);
    let inside = |x: &hlr::Piece| x.pts.iter().all(|q| q.x > 1. && q.x < 39. && (q.x - x.pts[0].x).abs() < 1e-2);
    near(length(&p, |x| x.hidden && inside(x)), 20., 0.2);
    near(length(&p, |x| !x.hidden && inside(x)), 0., 0.1);
    let sides: Vec<_> = p.curves.iter().filter(|c| c.class == Class::Silhouette).collect();
    assert_eq!(sides.len(), 2);
    for c in sides {
        assert!(c.straight && c.round.is_some_and(|r| (r - 5.).abs() < 1e-6));
        near((c.pts[0].x - 20.).abs(), 5., 2e-3);
    }
}
#[test] fn isometric_hides_three_edges() {
    // Seen from the corner, one edge runs exactly along a side of triangles.
    let (_, o) = block();
    let n = DVec3::ONE.normalize();
    let r = DVec3::Y.cross(n).normalize();
    let p = hlr::project(&o, r, n.cross(r), &hlr::Cut::default(), &[]);
    for (i, c) in p.curves.iter().enumerate().filter(|(_, c)| c.straight && c.class == Class::Edge) {
        let far = c.pts[0].length().min(c.pts[c.pts.len() - 1].length()) < 1e-6;
        let shown = length(&p, |x| x.curve == i && !x.hidden);
        let total = length(&p, |x| x.curve == i);
        near(shown, if far { 0. } else { total }, 0.1);
    }
}
#[test] fn section_has_caps() {
    let (k, _) = block();
    let n = DVec3::Z;
    // Through the axis of the hole, looking along Y.
    let at = DVec3::new(0., 10., 0.);
    let cut = k.cut_away(&Frame::from_normal(at, DVec3::Y), &[]).unwrap();
    let p = hlr::project(&cut, DVec3::X, -n, &hlr::Cut { planes: vec![(at, DVec3::Y)], steps: vec![] }, &[]);
    let area: f64 = p.caps.iter().map(|(_, t)| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.).sum();
    near(area, 30. * 10., 0.5);
}
#[test] fn sphere_like_silhouette() {
    // A cylinder from the side: its outline is 20 x 30.
    let mut d = Document::new("t");
    extrude(&mut d, circle(0., 0., 10.), 30., false);
    let o = Kernel::new().rebuild(&d, None);
    let p = hlr::project(&o, DVec3::X, -DVec3::Z, &hlr::Cut::default(), &[]);
    let lines: Vec<_> = p.curves.iter().filter(|c| c.class == Class::Silhouette).collect();
    assert_eq!(lines.len(), 2);
    near(lines[0].pts[0].distance(lines[0].pts[1]), 30., 0.05);
    near(p.hi.x - p.lo.x, 20., 5e-3);
    near(length(&p, |x| !x.hidden && p.curves[x.curve].class == Class::Silhouette), 60., 0.2);
}
#[test] fn jogged_section() {
    let (k, o) = block();
    // Seen from the front: level at 15, down at 12, then level through the hole.
    let line = [v(0., 15.), v(12., 15.), v(12., 10.), v(40., 10.)];
    // Looking down on what is left below: the upper side goes.
    let cut = k.cut_along(DVec3::X, DVec3::Y, &line, DVec2::Y, &[]).unwrap();
    near(cut.volume, o.volume - (12. * 5. + 28. * 10.) * 10. + std::f64::consts::PI * 25. * 10. / 2., 1.);
    let plane = |y: f64| (DVec3::new(0., y, 0.), DVec3::Y);
    let c = hlr::Cut { planes: vec![plane(15.), plane(10.)], steps: vec![(DVec3::new(12., 0., 0.), DVec3::X)] };
    let p = hlr::project(&cut, DVec3::X, -DVec3::Z, &c, &[]);
    let area: f64 = p.caps.iter().map(|(_, t)| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.).sum();
    near(area, 30. * 10., 0.5);
    // The step leaves no line across.
    let across = length(&p, |x| x.pts.iter().all(|q| (q.x - 12.).abs() < 1e-6));
    near(across, 0., 1e-3);
}
#[test] fn half_section() {
    let (k, o) = block();
    let line = [v(0., 10.), v(20., 10.), v(20., 20.)];
    let cut = k.cut_along(DVec3::X, DVec3::Y, &line, DVec2::Y, &[]).unwrap();
    near(cut.volume, o.volume - 20. * 10. * 10. + std::f64::consts::PI * 25. * 10. / 4., 1.);
}
#[test] fn exploded_bodies() {
    let mut d = Document::new("t");
    extrude(&mut d, rect(0., 0., 10., 10.), 5., false);
    extrude(&mut d, rect(20., 0., 30., 10.), 5., false);
    let o = Kernel::new().rebuild(&d, None);
    assert_eq!(o.bodies.len(), 2);
    let p = hlr::project(&hlr::explode(&o, 1.), DVec3::X, DVec3::Y, &hlr::Cut::default(), &[]);
    near(p.hi.x - p.lo.x, 30. + 20., 1e-3);
}
