//! A loft through closed splines: the sections are matched point to point
//! along their length, whatever point they begin at, which way they run,
//! and how their points are spread.

use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::Kernel;

/// A closed spline through points of an ellipse, from point `first` on,
/// backwards if `reverse`; `extra` adds points on one half only.
fn ellipse(first: usize, reverse: bool, extra: bool) -> Sketch {
    let mut s = Sketch::new();
    let mut at: Vec<f64> = (0..24).map(|i| i as f64 / 24.0).collect();
    if extra {
        at.extend((0..12).map(|i| (i as f64 + 0.5) / 24.0));
        at.sort_by(f64::total_cmp);
    }
    let mut pts: Vec<DVec2> = at.iter().map(|t| { let a = t * std::f64::consts::TAU; DVec2::new(20.0 * a.cos(), 8.0 * a.sin()) }).collect();
    pts.rotate_left(first);
    if reverse {
        pts.reverse();
    }
    let points = pts.into_iter().map(|p| s.add_point(p)).collect();
    s.splines.push(SplineData { points, closed: true });
    let id = s.splines.len() - 1;
    s.add_entity(EntityKind::Spline { id }, false);
    s
}

/// Its volume as Mass Properties gives it.
fn volume(d: &Document) -> f64 {
    let mut k = Kernel::new();
    let out = k.rebuild(d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    k.body_props().iter().map(|b| b.volume).sum()
}

#[test]
fn loft_through_closed_splines_is_not_twisted() {
    let mut prism = Document::new("prism");
    let s = prism.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ellipse(0, false, false) });
    prism.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 20.0, ..Default::default() } });
    let want = volume(&prism);
    for (first, reverse, extra) in [(0, false, false), (0, false, true), (7, false, false), (5, true, false), (11, true, true)] {
        let mut d = Document::new("loft");
        let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ellipse(0, false, false) });
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 20.0, flip: false });
        let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: ellipse(first, reverse, extra) });
        d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false });
        let got = volume(&d);
        assert!((got - want).abs() < want * 0.003, "first {first}, reverse {reverse}, extra {extra}: {got} instead of {want}");
    }
}

