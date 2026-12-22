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
        d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: Default::default() });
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
    d.add_feature(FeatureKind::Loft { sketches, cut: false, ruled: false, more: Default::default() });
    let mut under = Sketch::new();
    let c = [(-50.0, -70.0), (50.0, -70.0), (50.0, 70.0), (-50.0, 70.0)].map(|(x, y)| under.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        under.add_entity(EntityKind::Line { a: c[i], b: c[(i + 1) % 4] }, false);
    }
    let u = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: under });
    d.add_feature(FeatureKind::Extrude { sketch: u, cut: true, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 22.0, ..Default::default() } });
    let solid = volume(&d);
    d.add_feature(FeatureKind::Shell { thickness: 1.2, faces: vec![FaceRef { point: DVec3::new(0.0, 11.0, 0.0), normal: -DVec3::Y, radius: 0.0 }], outward: false, thick: vec![] });
    let out = Kernel::new().rebuild(&d, None);
    if out.errors.is_empty() {
        assert!(out.volume < solid * 0.5, "shelled but still {} of {solid}", out.volume);
    }
}

// ------------------------------------------------- guides, centerline, tips

/// An open spline through points, in a sketch.
fn open_spline(pts: &[[f64; 2]]) -> Sketch {
    let mut s = Sketch::new();
    let points = pts.iter().map(|p| s.add_point(DVec2::new(p[0], p[1]))).collect();
    s.splines.push(SplineData::new(points, false));
    let id = s.splines.len() - 1;
    s.add_entity(EntityKind::Spline { id }, false);
    s
}

/// The ellipse at z = 0 and at z = `far`, with a loft through them made by
/// `more`, and `extra` sketches added first. Gives the bounding box and the
/// volume.
fn two_ellipses(far: f64, extra: &[(StdPlane, Sketch)], more: impl FnOnce(&[FeatureId]) -> LoftMore) -> ((DVec3, DVec3), f64) {
    let mut d = Document::new("loft");
    let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ellipse(0, false, false) });
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: far, flip: false });
    let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: ellipse(0, false, false) });
    let ids: Vec<FeatureId> = extra.iter().map(|(p, s)| d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(*p), sketch: s.clone() })).collect();
    d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: more(&ids) });
    let mut k = Kernel::new();
    let out = k.rebuild(&d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    (mesh_box(&out), out.volume)
}

/// The box round the shown mesh (OCCT's box of B-spline faces is loose).
fn mesh_box(out: &mendy_kernel::BuildOutput) -> (DVec3, DVec3) {
    let p = out.mesh.positions.iter().map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
    p.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), q| (lo.min(q), hi.max(q)))
}

/// A guide on the Right plane (sketch x = −Z) bulges the top of a loft
/// between two equal ellipses (half height 8) up to 16.
#[test]
fn loft_follows_a_guide_curve() {
    let (plain, _) = two_ellipses(40.0, &[], |_| LoftMore::default());
    assert!((plain.1.y - 8.0).abs() < 0.1, "plain loft top {}", plain.1.y);
    let guide = open_spline(&[[0.0, 8.0], [-10.0, 13.0], [-20.0, 16.0], [-30.0, 13.0], [-40.0, 8.0]]);
    let (bb, _) = two_ellipses(40.0, &[(StdPlane::Right, guide)], |ids| LoftMore { guides: ids.to_vec(), ..Default::default() });
    assert!((bb.1.y - 16.0).abs() < 0.4, "guided loft top {} instead of 16", bb.1.y);
    // The bottom is not pulled with it.
    assert!((bb.0.y + 8.0).abs() < 0.2, "guided loft bottom {}", bb.0.y);
}

/// A centerline lifts the middle of the sections: the whole section rises.
#[test]
fn loft_follows_a_centerline() {
    let line = open_spline(&[[0.0, 0.0], [-10.0, 7.5], [-20.0, 10.0], [-30.0, 7.5], [-40.0, 0.0]]);
    let (bb, _) = two_ellipses(40.0, &[(StdPlane::Right, line)], |ids| LoftMore { centerline: Some(ids[0]), ..Default::default() });
    assert!((bb.1.y - 18.0).abs() < 0.4, "top {} instead of 18", bb.1.y);
    assert!(bb.0.y > -8.2, "bottom {}", bb.0.y);
}

/// A loft from an ellipse to a point: a cone, or with Normal To Profile at
/// the point a rounded tip, fuller than the cone and no fuller than half
/// an ellipsoid.
#[test]
fn loft_to_a_point_is_a_cone_or_a_dome() {
    let build = |end: LoftEnd| {
        let mut d = Document::new("tip");
        let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ellipse(0, false, false) });
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 15.0, flip: false });
        let mut s = Sketch::new();
        let p = s.add_point(DVec2::new(0.0, 0.0));
        s.add_entity(EntityKind::Point { p }, false);
        let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: s });
        d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: LoftMore { end, ..Default::default() } });
        let out = Kernel::new().rebuild(&d, None);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        (mesh_box(&out), out.volume)
    };
    let area = std::f64::consts::PI * 20.0 * 8.0;
    let cone = area * 15.0 / 3.0;
    let (bb, v) = build(LoftEnd::default());
    assert!((bb.1.z - 15.0).abs() < 0.05, "tip at {}", bb.1.z);
    assert!((v - cone).abs() < cone * 0.03, "cone {v} instead of {cone}");
    let (bb, v) = build(LoftEnd { kind: LoftEndKind::NormalToProfile, length: 1.0, ..Default::default() });
    assert!((bb.1.z - 15.0).abs() < 0.05, "dome tip at {}", bb.1.z);
    assert!(v > cone * 1.2 && v < area * 15.0 * 2.0 / 3.0 * 1.05, "dome {v}: cone {cone}");
}

/// Normal To Profile at both ends of three sections builds, and a loft
/// without options keeps no options in the file.
#[test]
fn loft_end_constraints_build_and_plain_lofts_stay_plain() {
    let (bb, _) = two_ellipses(40.0, &[], |_| LoftMore { start: LoftEnd { kind: LoftEndKind::NormalToProfile, length: 1.5, ..Default::default() }, end: LoftEnd { kind: LoftEndKind::NormalToProfile, length: 1.0, ..Default::default() }, ..Default::default() });
    assert!((bb.1.z - 40.0).abs() < 0.05);
    let plain = FeatureKind::Loft { sketches: vec![], cut: false, ruled: false, more: LoftMore::default() };
    let json = serde_json::to_string(&plain).unwrap();
    assert!(!json.contains("more"), "{json}");
    let back: FeatureKind = serde_json::from_str(r#"{"Loft":{"sketches":[],"cut":false,"ruled":false}}"#).unwrap();
    assert_eq!(back, plain);
}

/// The mini 4WD body of the showcase: eight sections with fender humps and
/// a canopy, three guides, the nose square to its profile, a thin wall
/// closed at the ends; cut open flat underneath. (Shell cannot offset this
/// loft: OCCT ran for minutes on it.)
#[test]
fn car_body_with_guides_as_a_thin_wall() {
    // (z, w, xf, yf, yv, cw, yc)
    let cuts = [
        (66.0, 24.0, 16.0, 14.0, 14.4, 8.0, 14.6),
        (56.0, 33.0, 26.0, 21.5, 18.0, 9.0, 18.4),
        (40.0, 40.0, 32.0, 29.5, 21.5, 10.0, 22.0),
        (22.0, 39.0, 31.0, 27.5, 23.0, 12.0, 27.5),
        (4.0, 36.5, 30.0, 26.0, 24.0, 13.0, 34.0),
        (-16.0, 37.5, 30.5, 27.0, 25.0, 11.0, 31.0),
        (-40.0, 40.5, 32.0, 30.0, 26.0, 8.0, 26.4),
        (-58.0, 39.0, 31.0, 27.0, 25.5, 8.0, 25.8),
    ];
    let closed = |pts: Vec<[f64; 2]>, closed: bool| {
        let mut s = Sketch::new();
        let points = pts.iter().map(|p| s.add_point(DVec2::new(p[0], p[1]))).collect();
        s.splines.push(SplineData::new(points, closed));
        let id = s.splines.len() - 1;
        s.add_entity(EntityKind::Spline { id }, false);
        s
    };
    let mut d = Document::new("body");
    let mut sketches = vec![];
    for (z, w, xf, yf, yv, cw, yc) in cuts {
        let yb = 8.0;
        let h = yf - yb;
        let xv = (xf + cw) / 2.0;
        let right = [[0.82 * w, yb], [w, yb + 0.42 * h], [xf + 0.55 * (w - xf), yf - 0.14 * h], [xf, yf], [xv, yv], [cw, yv + 0.55 * (yc - yv)]];
        let mut pts = vec![[0.0, yb]];
        pts.extend(right);
        pts.push([0.0, yc]);
        pts.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: z, flip: false });
        sketches.push(d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: closed(pts, true) }));
    }
    let roof = [(66.0, 14.6), (61.0, 16.8), (56.0, 18.4), (48.0, 20.4), (40.0, 22.0), (31.0, 24.0), (22.0, 27.5), (13.0, 31.6), (4.0, 34.0), (-6.0, 33.3), (-16.0, 31.0), (-28.0, 28.0), (-40.0, 26.4), (-50.0, 26.0), (-58.0, 25.8)];
    let crest = [(66.0, 14.0), (61.0, 18.0), (56.0, 21.5), (48.0, 27.2), (40.0, 29.5), (31.0, 28.6), (22.0, 27.5), (13.0, 26.4), (4.0, 26.0), (-6.0, 26.2), (-16.0, 27.0), (-28.0, 28.9), (-40.0, 30.0), (-50.0, 29.2), (-58.0, 27.0)];
    let mut guides = vec![];
    for (x, line) in [(0.0, &roof), (31.0, &crest), (-31.0, &crest)] {
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: x, flip: false });
        guides.push(d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: closed(line.iter().map(|(z, y)| [-z, *y]).collect(), false) }));
    }
    let thin = Some(LoftThin { thickness: 1.0, outward: false, cap_ends: true });
    let more = LoftMore { guides, start: LoftEnd { kind: LoftEndKind::NormalToProfile, length: 0.6, ..Default::default() }, thin, ..Default::default() };
    d.add_feature(FeatureKind::Loft { sketches, cut: false, ruled: false, more });
    let mut under = Sketch::new();
    let c = [(-50.0, -75.0), (50.0, -75.0), (50.0, 75.0), (-50.0, 75.0)].map(|(x, y)| under.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        under.add_entity(EntityKind::Line { a: c[i], b: c[(i + 1) % 4] }, false);
    }
    let u = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: under });
    d.add_feature(FeatureKind::Extrude { sketch: u, cut: true, params: ExtrudeParams { end: EndCondition::MidPlane, depth: 22.0, ..Default::default() } });
    let n = d.features.len();
    let mut k = Kernel::new();
    let t = std::time::Instant::now();
    let walled = k.rebuild(&d, Some(n - 2));
    eprintln!("thin body loft {:.2} s, volume {:.0}", t.elapsed().as_secs_f64(), walled.volume);
    assert!(walled.errors.is_empty(), "{:?}", walled.errors);
    // About its area, 24000, by 1.
    assert!((20000.0..27000.0).contains(&walled.volume), "wall {}", walled.volume);
    let open = k.rebuild(&d, None);
    assert!(open.errors.is_empty(), "{:?}", open.errors);
    assert!(open.volume < walled.volume * 0.8 && open.volume > walled.volume * 0.4, "open underneath {} of {}", open.volume, walled.volume);
    assert!(k.unsound_bodies().is_empty(), "unsound");
    // The roof follows the guide: 34 over the canopy.
    let top = mesh_box(&open).1.y;
    assert!((top - 34.0).abs() < 0.3, "top {top}");
}

/// A thin loft between two ellipses (20 by 8, 40 apart): a tube 1 thick,
/// or closed at both ends.
#[test]
fn thin_loft_is_a_wall() {
    // The inside: the ellipse less a band 1 wide round it (its perimeter,
    // Ramanujan's, less the corners' overlap).
    let (a, b) = (20.0f64, 8.0f64);
    let perimeter = std::f64::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
    let area = std::f64::consts::PI * a * b;
    let inside = area - perimeter + std::f64::consts::PI;
    for (cap_ends, want) in [(false, (area - inside) * 40.0), (true, area * 40.0 - inside * 38.0)] {
        let (_, v) = two_ellipses(40.0, &[], |_| LoftMore { thin: Some(LoftThin { thickness: 1.0, outward: false, cap_ends }), ..Default::default() });
        assert!((v - want).abs() < want * 0.01, "cap ends {cap_ends}: {v} instead of {want}");
    }
}

/// A U-bend: three flat ellipses a right angle apart round a half circle
/// (as a handle's sections are), on a centerline, square to their profiles
/// at both ends. The rings must turn the same way about the loft at each
/// section (by their planes alone, square to one another, the way round is
/// unknown, and a ring turned the other way twists the loft through
/// itself). The volume is the section's area along the centerline.
#[test]
fn loft_bends_a_right_angle_between_sections() {
    let at = |c: [f64; 2]| {
        let mut s = Sketch::new();
        let points = (0..24)
            .map(|i| {
                let a = i as f64 / 24.0 * std::f64::consts::TAU;
                s.add_point(DVec2::new(c[0] + 20.0 * a.cos(), c[1] + 8.0 * a.sin()))
            })
            .collect();
        s.splines.push(SplineData::new(points, true));
        let id = s.splines.len() - 1;
        s.add_entity(EntityKind::Spline { id }, false);
        s
    };
    let mut d = Document::new("bend");
    // From the origin up +Z, round a half circle of radius 40 about
    // (40, 0, 0) in the top plane (sketch x = X, y = -Z), back down at x = 80.
    let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: at([0.0, 0.0]) });
    let mid = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: 40.0, flip: false });
    let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(mid), sketch: at([-40.0, 0.0]) });
    let c = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: at([80.0, 0.0]) });
    let path: Vec<[f64; 2]> = (0..=12)
        .map(|i| {
            let t = i as f64 / 12.0 * std::f64::consts::PI;
            [40.0 - 40.0 * t.cos(), -40.0 * t.sin()]
        })
        .collect();
    let line = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: open_spline(&path) });
    let normal = LoftEnd { kind: LoftEndKind::NormalToProfile, length: 1.0, ..Default::default() };
    d.add_feature(FeatureKind::Loft { sketches: vec![a, b, c], cut: false, ruled: false, more: LoftMore { centerline: Some(line), start: normal, end: normal, ..Default::default() } });
    let mut k = Kernel::new();
    let out = k.rebuild(&d, None);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let want = std::f64::consts::PI * 20.0 * 8.0 * std::f64::consts::PI * 40.0;
    assert!((out.volume - want).abs() < want * 0.05, "volume {} instead of {want}", out.volume);
    let bb = mesh_box(&out);
    assert!(bb.1.y < 8.6 && bb.0.y > -8.6, "twisted: y from {} to {}", bb.0.y, bb.1.y);
    assert!((bb.1.z - 60.0).abs() < 2.0, "outside of the bend at z = {}", bb.1.z);
}

fn ring_at(x: f64, y: f64, r: f64) -> Sketch {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(x, y));
    s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    s
}

/// Tangency To Face goes on as the wall below does, Direction Vector along
/// what is picked, and a draft angle opens the end.
#[test]
fn loft_ends_by_face_direction_and_draft() {
    // On a round post, straight (0) or drafted, up to a small circle.
    let build = |lean: f64, start: LoftEnd| {
        let mut d = Document::new("ends");
        let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ring_at(0., 0., 10.) });
        let params = ExtrudeParams { depth: 20.0, draft_deg: lean.abs(), draft_outward: lean > 0.0, ..Default::default() };
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params });
        let below = volume(&d);
        let mut at = |z: f64, r: f64| {
            let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: z, flip: false });
            d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(p), sketch: ring_at(0., 0., r) })
        };
        let (a, b) = (at(20., 10. + 20. * lean.to_radians().tan()), at(50., 5.));
        d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: LoftMore { start, ..Default::default() } });
        volume(&d) - below
    };
    let end = |kind: LoftEndKind| LoftEnd { kind, length: 1.0, ..Default::default() };
    let close = |a: f64, b: f64| assert!((a - b).abs() < 0.004 * b.abs(), "{a} and {b}");
    let free = build(0., Default::default());
    let square = build(0., end(LoftEndKind::NormalToProfile));
    assert!(square > free * 1.02, "{free} {square}");
    close(build(0., end(LoftEndKind::TangencyToFace)), square);
    close(build(0., LoftEnd { along: Some(AxisRef::Std(StdAxis::Z)), ..end(LoftEndKind::DirectionVector) }), square);
    for lean in [15., -10.] {
        let by_face = build(lean, end(LoftEndKind::TangencyToFace));
        close(by_face, build(lean, LoftEnd { draft_deg: lean, ..end(LoftEndKind::NormalToProfile) }));
        let straight = build(lean, end(LoftEndKind::NormalToProfile));
        assert_eq!(by_face > straight, lean > 0., "{by_face} {straight}");
    }
    // A direction in the plane of the profile is refused, and one not given.
    let fails = |start: LoftEnd| {
        let mut d = Document::new("ends");
        let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: ring_at(0., 0., 10.) });
        let p = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 30., flip: false });
        let b = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(p), sketch: ring_at(0., 0., 5.) });
        d.add_feature(FeatureKind::Loft { sketches: vec![a, b], cut: false, ruled: false, more: LoftMore { start, ..Default::default() } });
        assert!(!Kernel::new().rebuild(&d, None).errors.is_empty());
    };
    fails(LoftEnd { along: Some(AxisRef::Std(StdAxis::X)), ..end(LoftEndKind::DirectionVector) });
    fails(end(LoftEndKind::DirectionVector));
    // No body there to be tangent to.
    fails(end(LoftEndKind::TangencyToFace));
}

/// Four circles round the Z axis: nearly a torus.
#[test]
fn closed_loft() {
    for more in [2usize, 3, 4] {
        let mut d = Document::new("ring");
        let all = [(StdPlane::Top, 30., 0.), (StdPlane::Right, 0., 30.), (StdPlane::Top, -30., 0.), (StdPlane::Right, 0., -30.)];
        let ids: Vec<FeatureId> = all[..more].iter().map(|(p, x, y)| d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(*p), sketch: ring_at(*x, *y, 5.) })).collect();
        d.add_feature(FeatureKind::Loft { sketches: ids, cut: false, ruled: false, more: LoftMore { closed: true, ..Default::default() } });
        let o = Kernel::new().rebuild(&d, None);
        if more == 2 {
            assert!(!o.errors.is_empty());
            continue;
        }
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert_eq!(o.solid_count, 1);
        let torus = 2. * std::f64::consts::PI.powi(2) * 30. * 25.;
        assert!((o.volume - torus).abs() < 0.03 * torus, "{more}: {} and {torus}", o.volume);
        // It goes all the way round.
        let (lo, hi) = mesh_box(&o);
        assert!(lo.x < -34. && hi.x > 34. && hi.y > 34., "{lo} {hi}");
        assert!(more < 4 || lo.y < -34.);
    }
}
