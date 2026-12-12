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
    s.splines.push(SplineData::new(points, true));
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


/// A car-body loft through closed splines, flat underneath, shelled with
/// the flat face open: OCCT's thick solid gave this back unchanged and said
/// it was done. The shell must hollow it or say it cannot, never leave the
/// body solid.
#[test]
fn shell_of_a_free_form_loft_is_hollow_or_refused() {
    let section = |w: f64, yb: f64, yt: f64| {
        let h = yt - yb;
        let pts = [[0.0, yb], [w * 0.85, yb], [w, yb + h * 0.30], [w * 0.93, yb + h * 0.66], [w * 0.62, yb + h * 0.93], [0.0, yt], [-w * 0.62, yb + h * 0.93], [-w * 0.93, yb + h * 0.66], [-w, yb + h * 0.30], [-w * 0.85, yb]];
        let mut s = Sketch::new();
        let points = pts.iter().map(|p| s.add_point(DVec2::new(p[0], p[1]))).collect();
        s.splines.push(SplineData::new(points, true));
        let id = s.splines.len() - 1;
        s.add_entity(EntityKind::Spline { id }, false);
        s
    };
    let mut d = Document::new("body");
    let mut sketches = vec![];
    for (z, w, t) in [(62.0, 22.0, 19.0), (50.0, 38.0, 26.5), (30.0, 39.0, 28.5), (0.0, 37.0, 30.5), (-30.0, 39.0, 29.5), (-50.0, 40.0, 28.0), (-58.0, 37.0, 26.0)] {
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: z, flip: false });
        sketches.push(d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: section(w, 8.0, t) }));
    }
    d.add_feature(FeatureKind::Loft { sketches, cut: false, ruled: false });
    let mut under = Sketch::new();
    let c = [(-50.0, -70.0), (50.0, -70.0), (50.0, 70.0), (-50.0, 70.0)].map(|(x, y)| under.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        under.add_entity(EntityKind::Line { a: c[i], b: c[(i + 1) % 4] }, false);
    }
    let u = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: under });
    d.add_feature(FeatureKind::Extrude { sketch: u, cut: true, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 22.0, ..Default::default() } });
    let solid = volume(&d);
    d.add_feature(FeatureKind::Shell { thickness: 1.2, faces: vec![FaceRef { point: DVec3::new(0.0, 11.0, 0.0), normal: -DVec3::Y, radius: 0.0 }], outward: false });
    let out = Kernel::new().rebuild(&d, None);
    if out.errors.is_empty() {
        assert!(out.volume < solid * 0.5, "shelled but still {} of {solid}", out.volume);
    }
}
