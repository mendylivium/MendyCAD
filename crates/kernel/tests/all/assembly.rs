use mendy_document::assembly::Pose;
use mendy_document::sketch::Sketch;
use mendy_document::*;
use mendy_kernel::Kernel;
use mendy_kernel::assembly::{Label, compose};

fn block() -> Document {
    let mut d = Document::new("Block");
    let mut s = Sketch::new();
    sketch_rect(&mut s, 20.0, 10.0);
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    d
}

fn sketch_rect(s: &mut Sketch, w: f64, h: f64) {
    let p: Vec<_> = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
}

fn label(comp: u32) -> Label {
    Label { part: 1, comp, name: format!("Block<{comp}>"), material: None }
}

#[test]
fn placed_shown_and_measured() {
    let mut k = Kernel::new();
    let part = k.assembly_shape(&block(), false);
    k.assembly_group(1, &[(std::sync::Arc::new(block()), Pose::default(), false)]);
    assert!(part.errors.is_empty(), "{:?}", part.errors);
    // Standing on its side, far from the first one.
    let pose = Pose { t: DVec3::new(100.0, 0.0, 0.0), q: DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2) };
    let out = compose([(&part, Pose::default(), label(1)), (&part, pose, label(2))]);
    assert_eq!((out.bodies.len(), out.faces.len(), out.edges.len()), (2, 12, 24));
    let (lo, hi) = out.bbox.unwrap();
    assert!(lo.distance(DVec3::ZERO) < 1e-4 && hi.distance(DVec3::new(100.0, 20.0, 5.0)) < 1e-4, "{lo} {hi}");
    assert!(out.mesh.tri_face.iter().all(|f| *f < 12));
    // The kernel puts the solids where the picture shows them.
    k.set_assembly(&[(1, Pose::default()), (1, pose)]);
    let props = k.body_props();
    assert_eq!(props.len(), 2);
    for (p, b) in props.iter().zip(&out.bodies) {
        assert!((p.volume - 1000.0).abs() < 1e-6);
        assert!(p.center.distance(b.center) < 1e-6, "{} {}", p.center, b.center);
    }
    assert!(k.interference().unwrap().is_empty());
    k.set_assembly(&[(1, Pose::default()), (1, Pose { t: DVec3::new(15.0, 0.0, 0.0), ..Default::default() })]);
    let clash = k.interference().unwrap();
    assert_eq!(clash.len(), 1);
    assert!((clash[0].volume - 250.0).abs() < 1e-6, "{}", clash[0].volume);
    let mut step = vec![];
    k.write_step(&mut step).unwrap();
    assert!(step.len() > 1000);
}

/// The picture of a mirrored part, and the solids of a group that holds it.
#[test]
fn mirrored_and_grouped() {
    let mut k = Kernel::new();
    let part = k.assembly_shape(&block(), true);
    let (lo, hi) = part.bbox.unwrap();
    assert!(lo.distance(DVec3::new(-20.0, 0.0, 0.0)) < 1e-4 && hi.distance(DVec3::new(0.0, 10.0, 5.0)) < 1e-4, "{lo} {hi}");
    let doc = std::sync::Arc::new(block());
    let away = Pose { t: DVec3::new(0.0, 50.0, 0.0), q: DQuat::from_rotation_z(0.3) };
    k.assembly_group(7, &[(doc.clone(), Pose::default(), false), (doc, away, true)]);
    k.set_assembly(&[(7, Pose { t: DVec3::X * 5.0, ..Default::default() })]);
    let p = k.body_props();
    assert_eq!(p.len(), 2);
    assert!(p.iter().all(|b| (b.volume - 1000.0).abs() < 1e-6), "{} {}", p[0].volume, p[1].volume);
    assert!(p[1].center.distance(away.point(DVec3::new(-10.0, 5.0, 2.5)) + DVec3::X * 5.0) < 1e-6, "{}", p[1].center);
    // Faces of a mirrored part still look outwards.
    assert!(part.faces.iter().all(|f| (f.center - DVec3::new(-10.0, 5.0, 2.5)).dot(f.normal) > 0.0));
}

/// Two blocks in one part; a part made of the second one follows it.
#[test]
fn stock_body() {
    use mendy_document::extra::Extra;
    let mut whole = block();
    let mut s = Sketch::new();
    let p: Vec<_> = [(50.0, 0.0), (60.0, 0.0), (60.0, 10.0), (50.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let id = whole.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let boss = whole.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    let mut k = Kernel::new();
    let o = k.rebuild(&whole, None);
    assert_eq!(o.bodies.len(), 2);
    let b = *o.bodies.iter().find(|b| b.feature == boss).unwrap();
    whole.counters.clear();
    let body = BodyMark { center: b.center, volume: b.volume, surface: false };
    let part = |whole: &Document| {
        let mut d = Document::new("Second");
        d.add_feature(FeatureKind::Extra(Extra::Stock { part: std::sync::Arc::new(whole.clone()), path: None, body, from: boss }));
        Document::from_json(&d.to_json()).unwrap()
    };
    let o = k.rebuild(&part(&whole), None);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(o.bodies.len(), 1);
    assert!(o.bodies[0].center.distance(b.center) < 1e-9 && (o.volume - 500.0).abs() < 1e-6);
    // Three times as deep, it is still the one.
    if let Some(FeatureKind::Extrude { params, .. }) = whole.get_mut(boss).map(|f| &mut f.kind) {
        params.depth = 15.0;
    }
    let o = k.rebuild(&part(&whole), None);
    assert!((o.volume - 1500.0).abs() < 1e-6, "{}", o.volume);
    // Features can follow it.
    whole.features.retain(|f| f.id != boss);
    let o = k.rebuild(&part(&whole), None);
    assert_eq!(o.errors.len(), 1);
}

/// Parts built on other threads wait until they are used, however many there
/// are and however little is to be kept.
#[test]
fn parts_taken_over_are_not_forgotten() {
    mendy_kernel::set_cache_budget(0);
    let parts: Vec<Document> = (0..205)
        .map(|i| {
            let mut d = block();
            if let FeatureKind::Extrude { params, .. } = &mut d.features[1].kind {
                params.depth = 1.0 + i as f64;
            }
            d
        })
        .collect();
    let mut k = Kernel::new();
    for d in &parts {
        k.take(Kernel::new().build_whole(d).unwrap());
    }
    assert!(parts.iter().all(|d| k.has_whole(d) && k.warmed(d) == 2));
    for (i, d) in parts.iter().enumerate() {
        assert!((k.assembly_shape(d, false).volume - 200.0 * (1.0 + i as f64)).abs() < 1e-6);
    }
    // Used, they are kept only as far as there is room.
    k.take(Kernel::new().build_whole(&block()).unwrap());
    assert!(!k.has_whole(&parts[0]) && k.has_whole(&parts[204]));
    mendy_kernel::set_cache_budget(1);
}
