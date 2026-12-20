//! A build that is wanted no more, and parts built elsewhere. Alone in its program: the wish counts for
//! every build there is.

use glam::DVec2;
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::*;

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn block() -> Document {
    let mut d = Document::new("Block");
    let mut s = Sketch::new();
    let p: Vec<_> = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let c = s.add_point(DVec2::new(10.0, 5.0));
    s.add_entity(EntityKind::Circle { center: c, radius: 2.0 }, false);
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    d
}

#[test]
fn nothing_is_kept_of_it() {
    let _one = ONE.lock();
    let d = block();
    for e in [mendy_engine::Engine::OpenCascade, mendy_engine::Engine::Mendy] {
        mendy_engine::set_engine(e);
        let mut k = mendy_engine::Kernel::new();
        mendy_engine::stop(true);
        let out = k.preview(&d, 2);
        assert!(out.errors.values().any(|e| e == "Stopped."), "{:?}", out.errors);
        assert_eq!(k.warmed(&d), 0);
        mendy_engine::stop(false);
        let out = k.rebuild(&d, None);
        assert!(out.errors.is_empty() && out.solid_count == 1 && k.warmed(&d) == 2, "{:?}", out.errors);
        #[cfg(feature = "occt")]
        assert_eq!(k.by_own(), mendy_engine::engine() == mendy_engine::Engine::Mendy);
    }
}

/// A part built by one kernel and shown by another, as the parts of an
/// assembly are.
#[test]
fn parts_go_from_one_kernel_to_another() {
    let _one = ONE.lock();
    use mendy_document::assembly::Pose;
    let d = std::sync::Arc::new(block());
    let part = {
        let d = d.clone();
        std::thread::spawn(move || mendy_engine::Kernel::new().build_whole(&d)).join().unwrap().unwrap()
    };
    let mut k = mendy_engine::Kernel::new();
    k.take(part);
    assert!(k.has_whole(&d) && k.warmed(&d) == 2);
    let out = k.assembly_shape(&d, false);
    let again = k.assembly_shape(&d, false);
    assert!(out.faces.len() == 7 && again.faces.len() == 7 && (out.volume - again.volume).abs() < 1e-9);
    k.assembly_group(1, &[(d, Pose::default(), false)]);
    k.set_assembly(&[(1, Pose::default())]);
    assert_eq!(k.body_count(), 1);
}
