//! Rebuilding a long history: what did not change must not be built again.

use mendy_document::extra::Extra;
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;
use std::time::Instant;

fn v(x: f64, y: f64) -> DVec2 { DVec2::new(x, y) }
fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)].map(|q| s.add_point(q));
    for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
    s
}
fn extrude(d: &mut Document, s: Sketch, depth: f64, cut: bool) -> FeatureId {
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut, params: ExtrudeParams { depth, reverse: cut, ..Default::default() } })
}
/// A plate with `n` pockets, one feature each.
fn plate(n: usize) -> Document {
    let mut d = Document::new("t");
    extrude(&mut d, rect(0., 0., 10. * n as f64, 20.), 10., false);
    for i in 0..n {
        let x = 10. * i as f64 + 2.;
        extrude(&mut d, rect(x, 5., x + 5., 15.), 4., true);
    }
    d
}

#[test] fn only_what_changed_is_built() {
    let d = plate(8);
    let mut k = Kernel::new();
    let full = k.rebuild(&d, None);
    assert!(full.errors.is_empty(), "{:?}", full.errors);
    let want = 80. * 20. * 10. - 8. * 5. * 10. * 4.;
    assert!((full.volume - want).abs() < 1e-3, "{} {want}", full.volume);
    // Back in the history and forth again: nothing is lost, nothing differs.
    let early = k.rebuild(&d, Some(6));
    assert!((early.volume - (80. * 20. * 10. - 2. * 200.)).abs() < 1e-3);
    let again = k.rebuild(&d, None);
    assert_eq!(again.faces.len(), full.faces.len());
    assert_eq!(again.edges.len(), full.edges.len());
    assert_eq!(again.mesh.positions, full.mesh.positions);
    assert_eq!(again.mesh.tri_face, full.mesh.tri_face);
    assert_eq!(again.volume, full.volume);
    // The same as from scratch.
    let fresh = Kernel::new().rebuild(&d, None);
    assert_eq!(again.mesh.indices.len(), fresh.mesh.indices.len());
    assert!((again.volume - fresh.volume).abs() < 1e-6);
}
#[test] fn editing_and_undoing() {
    let mut d = plate(6);
    let mut k = Kernel::new();
    let before = k.rebuild(&d, None);
    let old = d.clone();
    let FeatureKind::Extrude { params, .. } = &mut d.features[3].kind else { panic!() };
    params.depth = 6.;
    let changed = k.rebuild(&d, None);
    assert!((before.volume - changed.volume - 100.).abs() < 1e-3);
    let back = k.rebuild(&old, None);
    assert_eq!(back.mesh.positions, before.mesh.positions);
}
#[test] fn names_do_not_matter() {
    let mut d = plate(3);
    let mut k = Kernel::new();
    let before = k.rebuild(&d, None);
    let ids: Vec<u64> = before.faces.iter().map(|f| f.id).collect();
    let id = d.features[1].id;
    d.rename_feature(id, "Plate");
    // The very same geometry, not a copy of it.
    assert_eq!(k.rebuild(&d, None).faces.iter().map(|f| f.id).collect::<Vec<_>>(), ids);
    d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: rect(0., 0., 5., 5.) });
    assert_eq!(k.rebuild(&d, None).faces.iter().map(|f| f.id).collect::<Vec<_>>(), ids);
}
#[test] fn a_failing_feature_leaves_the_rest_alone() {
    let mut d = plate(3);
    let mut k = Kernel::new();
    let before = k.rebuild(&d, None);
    let edges: Vec<EdgeRef> = before.edges.iter().take(1).map(|e| e.edge_ref()).collect();
    // Far too large.
    d.add_feature(FeatureKind::Fillet { radius: 500., edges, faces: vec![], more: Default::default() });
    let after = k.rebuild(&d, None);
    assert_eq!(after.errors.len(), 1);
    assert_eq!(after.mesh.positions, before.mesh.positions);
    assert_eq!(after.volume, before.volume);
}
/// cargo test -p mendy-kernel --test speed -- --ignored --nocapture
#[test] #[ignore] fn how_long_it_takes() {
    let mut d = plate(40);
    let mut k = Kernel::new();
    let time = |name: &str, k: &mut Kernel, d: &Document, upto| {
        let t = Instant::now();
        k.rebuild(d, upto);
        println!("{name}: {:.0} ms", t.elapsed().as_secs_f64() * 1000.);
    };
    time("everything", &mut k, &d, None);
    time("nothing changed", &mut k, &d, None);
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: rect(0., 0., 5., 5.) });
    time("a sketch added", &mut k, &d, None);
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    time("a boss added", &mut k, &d, None);
    time("rolled back to the middle", &mut k, &d, Some(40));
    time("to the end again", &mut k, &d, None);
    let rss = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    println!("{}", rss.lines().find(|l| l.starts_with("VmRSS")).unwrap_or(""));
}
#[test] fn built_a_feature_at_a_time() {
    // As a big file is opened: a few features each frame, then the rebuild.
    let d = plate(6);
    let mut k = Kernel::new();
    let n = d.active_len();
    for i in 1..=n {
        k.warm(&d, i);
        assert_eq!(k.warmed(&d), i);
    }
    let staged = k.rebuild(&d, None);
    let fresh = Kernel::new().rebuild(&d, None);
    assert!(staged.errors.is_empty(), "{:?}", staged.errors);
    assert_eq!(staged.mesh.positions, fresh.mesh.positions);
    assert_eq!(staged.faces.len(), fresh.faces.len());
    assert!((staged.volume - fresh.volume).abs() < 1e-9);
}

/// A fillet's preview: only the round it makes is shown, not the whole body,
/// and the faces it only cut shorter are not.
#[test] fn a_fillet_preview_shows_only_its_round() {
    let mut d = plate(4);
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    let e = o.edges.iter().find(|e| e.points.iter().all(|p| p.x.abs() < 1e-6 && p.z.abs() < 1e-6)).expect("the edge at x 0, z 0").edge_ref();
    d.add_feature(FeatureKind::Fillet { radius: 1., edges: vec![e], faces: vec![], more: Default::default() });
    let n = d.features.len();
    let full = k.preview(&d, n);
    assert!(full.errors.is_empty(), "{:?}", full.errors);
    let (mesh, lines) = k.changed(&d, n - 1).expect("the fillet changed faces");
    assert!(!mesh.indices.is_empty() && !lines.is_empty());
    assert!(mesh.tri_face.iter().all(|f| *f == usize::MAX));
    for p in &mesh.positions {
        assert!(p[0] < 1.0 + 1e-3 && p[2] < 1.0 + 1e-3, "{p:?} is not on the round");
    }
}

/// Two blocks in line, both beveled: what one of them gains or loses lies on
/// the same planes as faces of the other, and still only it is shown.
#[test] fn a_preview_beside_its_like_shows_only_what_changes() {
    let mut d = Document::new("two");
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: { let mut s = rect(0., 0., 20., 10.); let r = rect(50., 0., 70., 10.); s.points.extend(r.points.iter().skip(1).cloned()); s.entities.extend(r.entities.iter().cloned().map(|mut e| { if let EntityKind::Line { a, b } = &mut e.kind { *a += 4; *b += 4; } e })); s } });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let mut k = Kernel::new();
    let o = k.rebuild(&d, None);
    assert_eq!(o.solid_count, 2, "{:?}", o.errors);
    let bevel = |o: &BuildOutput, x: f64| {
        let e = o.edges.iter().find(|e| e.points.iter().all(|p| (p.y - 10.).abs() < 1e-6 && (p.z - 10.).abs() < 1e-6 && (p.x - x).abs() < 12.)).expect("an edge along the top").edge_ref();
        FeatureKind::Chamfer { distance: 2., edges: vec![e], faces: vec![], more: Default::default() }
    };
    d.add_feature(bevel(&o, 60.));
    let mut only_first = |d: &Document, of: usize| {
        let n = d.features.len();
        let full = k.preview(d, n);
        assert!(full.errors.is_empty(), "{:?}", full.errors);
        // What it was before may have been forgotten.
        if of == 1 {
            for i in 0..200 {
                let mut other = Document::new("other");
                other.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: rect(i as f64, 0., 5., 5.) });
                k.preview(&other, 1);
            }
            k.preview(d, n);
        }
        let (mesh, _) = k.changed(d, n - 1).expect("something changed");
        assert!(!mesh.indices.is_empty());
        for p in &mesh.positions {
            assert!(p[0] < 21. && p[1] > 7.9 && p[2] > 7.9, "{p:?} is not on the bevel");
        }
    };
    d.add_feature(bevel(&o, 10.));
    only_first(&d, 1);
    // And taken away again, by Delete and Patch.
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let f = FaceRef { point: DVec3::new(10., 9., 9.), normal: DVec3::new(0., q, q), radius: 0. };
    d.add_feature(FeatureKind::Extra(Extra::DeleteFace { faces: vec![f], patch: true }));
    only_first(&d, 2);
}

/// A mirrored part that joins the original: its sides run on in the planes
/// they were in, and are part of the preview all the same.
#[test] fn the_preview_of_a_mirror_is_whole() {
    let mut d = Document::new("m");
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect(0., 0., 20., 10.) });
    let boss = d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: Default::default() });
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect(5., 5., 10., 8.) });
    let cut = d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, reverse: true, ..Default::default() } });
    for features in [vec![], vec![boss, cut]] {
        let mut d = d.clone();
        let id = d.add_feature(FeatureKind::Mirror { features: features.clone(), plane: PlaneRef::Std(StdPlane::Right), alone: false, bodies: vec![], more: Default::default() });
        let mut k = Kernel::new();
        let full = k.preview(&d, d.features.len());
        assert!(full.errors.is_empty(), "{:?}", full.errors);
        let m = k.tool_mesh(id).expect("the copy itself");
        // The front of it is there, up to the plane and to its far end.
        let front: Vec<_> = (0..m.positions.len()).filter(|i| m.normals[*i][1] > 0.9 || m.normals[*i][1] < -0.9).map(|i| m.positions[i]).collect();
        let (lo, hi) = front.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        assert!((lo + 20.).abs() < 1e-3 && hi.abs() < 1e-3, "{features:?}: {lo} {hi}");
        assert!(!k.tool_lines(id).is_empty());
    }
}
