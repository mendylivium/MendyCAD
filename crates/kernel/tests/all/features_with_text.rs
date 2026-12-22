//! Features on letters (their curves are where geometry breaks most often):
//! every result one sound body, of the volume it should have where that is
//! easy to say.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::text::{SketchText, TextAlign};
use mendy_document::*;
use mendy_kernel::*;

const WORDS: &str = "MENDY 8B";

fn text(at: DVec2, h: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = s.add_point(at);
    let anchor = s.add_entity(EntityKind::Point { p }, true);
    let mut t = SketchText::new(anchor);
    (t.text, t.resolved, t.height, t.align) = (WORDS.into(), WORDS.into(), h, TextAlign::Center);
    s.texts.push(t);
    s
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Sketch {
    let mut s = Sketch::new();
    let p: Vec<_> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| s.add_point(DVec2::new(x, y))).to_vec();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    s
}

fn mesh_volume(o: &BuildOutput) -> f64 {
    let m = &o.mesh;
    m.indices.chunks_exact(3).map(|t| { let p = |i: u32| DVec3::from(m.positions[i as usize].map(|v| v as f64)); p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.0 }).sum()
}

struct Built {
    volume: f64,
    out: BuildOutput,
    unsound: Vec<usize>,
}

fn build(d: &Document) -> Built {
    let mut k = Kernel::new();
    let out = k.rebuild(d, None);
    Built { volume: k.body_props().iter().map(|b| b.volume).sum(), unsound: k.unsound_bodies(), out }
}

/// A plate 200 × 100 × 10 on the front plane, and the text's plane on its top.
fn plate() -> (Document, FeatureId) {
    let mut d = Document::new("plate");
    let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect(-100., -50., 100., 50.) });
    d.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 10.0, ..Default::default() } });
    let top = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 10.0, flip: false });
    (d, top)
}

fn letters(d: &mut Document, plane: FeatureId) -> FeatureId {
    d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: text(DVec2::ZERO, 20.0) })
}

/// The area of the letters.
fn area() -> f64 {
    let (mut d, top) = plate();
    let was = build(&d).volume;
    let t = letters(&mut d, top);
    d.add_feature(FeatureKind::Extrude { sketch: t, cut: false, params: ExtrudeParams { depth: 1.0, ..Default::default() } });
    build(&d).volume - was
}

#[test]
fn features_on_letters_stay_sound() {
    let a = area();
    assert!(a > 300.0, "{a}");
    let mut report = vec![];
    let mut check = |name: &str, d: &Document, want: Option<(f64, f64)>| {
        let b = build(d);
        let ok = b.out.errors.is_empty() && b.unsound.is_empty() && want.is_none_or(|(w, tol)| (b.volume - w).abs() <= tol);
        eprintln!("{name}: volume {:.1}{}, errors {:?}, unsound {:?} {}", b.volume, want.map_or(String::new(), |w| format!(" (want {:.1})", w.0)), b.out.errors, b.unsound, if ok { "" } else { "<-- wrong" });
        if !ok {
            report.push(name.to_string());
        }
    };
    let base = 200.0 * 100.0 * 10.0;
    // Raised and cut letters.
    for (cut, sign) in [(false, 1.0), (true, -1.0)] {
        let (mut d, top) = plate();
        let t = letters(&mut d, top);
        d.add_feature(FeatureKind::Extrude { sketch: t, cut, params: ExtrudeParams { depth: 3.0, ..Default::default() } });
        check(if cut { "cut" } else { "boss" }, &d, Some((base + sign * 3.0 * a, a * 0.03)));
    }
    // With draft: less than straight, more than nothing.
    {
        let (mut d, top) = plate();
        let t = letters(&mut d, top);
        d.add_feature(FeatureKind::Extrude { sketch: t, cut: false, params: ExtrudeParams { depth: 3.0, draft_deg: 5.0, ..Default::default() } });
        check("draft", &d, Some((base + 3.0 * a * 0.85, 3.0 * a * 0.15)));
    }
    // Fillets and chamfers round the tops of the letters. (OCCT's chamfer
    // cannot turn the concave corners where two curves meet, as in 8 and B:
    // it says so. Those letters are filleted only.)
    for chamfer in [false, true] {
        let (mut d, top) = plate();
        let t = letters(&mut d, top);
        if chamfer {
            if let Some(FeatureKind::Sketch { sketch, .. }) = d.get_mut(t).map(|f| &mut f.kind) {
                (sketch.texts[0].text, sketch.texts[0].resolved) = ("ENDY".into(), "ENDY".into());
            }
        }
        d.add_feature(FeatureKind::Extrude { sketch: t, cut: false, params: ExtrudeParams { depth: 3.0, ..Default::default() } });
        let out = build(&d).out;
        let tops: Vec<FaceRef> = out.faces.iter().filter(|f| f.planar && f.normal.z > 0.99 && (f.center.z - 13.0).abs() < 1e-6).map(|f| f.face_ref()).collect();
        assert!(tops.len() >= 4, "{}", tops.len());
        d.add_feature(if chamfer { FeatureKind::Chamfer { distance: 0.4, edges: vec![], faces: tops, more: Default::default() } } else { FeatureKind::Fillet { radius: 0.5, edges: vec![], faces: tops, more: Default::default() } });
        check(if chamfer { "chamfer" } else { "fillet" }, &d, if chamfer { None } else { Some((base + 3.0 * a, 3.0 * a * 0.15)) });
    }
    // Patterned and mirrored.
    {
        let (mut d, top) = plate();
        let mut s = text(DVec2::new(0.0, 30.0), 10.0);
        s.texts[0].text = "8B".into();
        s.texts[0].resolved = "8B".into();
        let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(top), sketch: s });
        let e = d.add_feature(FeatureKind::Extrude { sketch: t, cut: true, params: ExtrudeParams { depth: 2.0, ..Default::default() } });
        let one = base - build(&d).volume;
        d.add_feature(FeatureKind::LinearPattern { features: vec![e], dir: AxisRef::Std(StdAxis::Y), reverse: true, spacing: 25.0, count: 3, dir2: None, more: Default::default() });
        check("pattern", &d, Some((base - 3.0 * one, one * 0.05)));
        d.add_feature(FeatureKind::Mirror { features: vec![e], plane: PlaneRef::Std(StdPlane::Top), alone: false, bodies: vec![], more: Default::default() });
        check("mirror", &d, Some((base - 4.0 * one, one * 0.05)));
    }
    // Wrapped onto a flat face and onto a cone.
    for deboss in [true, false] {
        let (mut d, top) = plate();
        let face = build(&d).out.faces.iter().find(|f| f.planar && f.normal.z > 0.99).unwrap().face_ref();
        let t = letters(&mut d, top);
        d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: t, face: Some(face), thickness: 1.0, deboss, scribe: false }));
        check(if deboss { "wrap on a plane, sunk" } else { "wrap on a plane, raised" }, &d, Some((base + if deboss { -a } else { a }, a * 0.03)));
    }
    for deboss in [true, false] {
        let mut d = Document::new("cone");
        let mut s = Sketch::new();
        let p: Vec<_> = [(0.0, 0.0), (80.0, 0.0), (60.0, 120.0), (0.0, 120.0)].map(|(x, y)| s.add_point(DVec2::new(x, y))).to_vec();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        let (a0, b0) = (s.add_point(DVec2::new(0.0, -10.0)), s.add_point(DVec2::new(0.0, 130.0)));
        s.add_line(a0, b0, true);
        let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 360.0, reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
        let b = build(&d);
        let (was, face) = (b.volume, b.out.faces.iter().find(|f| !f.planar).unwrap().face_ref());
        let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 100.0, flip: false });
        let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: text(DVec2::new(0.0, 60.0), 14.0) });
        d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: t, face: Some(face), thickness: 1.0, deboss, scribe: false }));
        let small = a * (14.0f64 / 20.0).powi(2);
        check(if deboss { "wrap on a cone, sunk" } else { "wrap on a cone, raised" }, &d, Some((was + if deboss { -small } else { small }, small * 0.08)));
    }
    assert!(report.is_empty(), "{report:?}");
}

#[test]
#[ignore]
fn letters_on_a_cone() {
    let words = std::env::var("CONE_WORDS").unwrap_or("A,O".into());
    for w in words.split(',') {
        for deboss in [true, false] {
            let mut d = Document::new("cone");
            let mut s = Sketch::new();
            let p: Vec<_> = [(0.0, 0.0), (80.0, 0.0), (60.0, 120.0), (0.0, 120.0)].map(|(x, y)| s.add_point(DVec2::new(x, y))).to_vec();
            for i in 0..4 {
                s.add_line(p[i], p[(i + 1) % 4], false);
            }
            let (a0, b0) = (s.add_point(DVec2::new(0.0, -10.0)), s.add_point(DVec2::new(0.0, 130.0)));
            s.add_line(a0, b0, true);
            let s = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
            d.add_feature(FeatureKind::Revolve { sketch: s, cut: false, angle_deg: 360.0, reverse: false, mid_plane: false, axis: None, edge_axis: None, more: Default::default() });
            let b = build(&d);
            let (was, face) = (b.volume, b.out.faces.iter().find(|f| !f.planar).unwrap().face_ref());
            let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 100.0, flip: false });
            let mut t = text(DVec2::new(0.0, 60.0), 14.0);
            (t.texts[0].text, t.texts[0].resolved) = (w.into(), w.into());
            let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: t });
            d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: t, face: Some(face), thickness: 1.0, deboss, scribe: false }));
            let was_mesh = mesh_volume(&build(&{ let mut e = d.clone(); e.rollback = Some(2); e }).out);
            let b = build(&d);
            eprintln!("{w} deboss {deboss}: change {:.1}, by the mesh {:.1}, errors {:?}, unsound {:?}", b.volume - was, mesh_volume(&b.out) - was_mesh, b.out.errors, b.unsound);
        }
    }
}

#[test]
#[ignore]
fn chamfer_each_letter() {
    for w in std::env::var("LETTERS").unwrap_or("M,E,N,D,Y,8,B".into()).split(',') {
        for size in [0.2, 0.4] {
            let (mut d, top) = plate();
            let mut s = text(DVec2::ZERO, 20.0);
            (s.texts[0].text, s.texts[0].resolved) = (w.into(), w.into());
            let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(top), sketch: s });
            d.add_feature(FeatureKind::Extrude { sketch: t, cut: false, params: ExtrudeParams { depth: 3.0, ..Default::default() } });
            let out = build(&d).out;
            let tops: Vec<FaceRef> = out.faces.iter().filter(|f| f.planar && f.normal.z > 0.99 && (f.center.z - 13.0).abs() < 1e-6).map(|f| f.face_ref()).collect();
            d.add_feature(FeatureKind::Chamfer { distance: size, edges: vec![], faces: tops, more: Default::default() });
            let b = build(&d);
            eprintln!("{w} chamfer {size}: errors {:?}, unsound {:?}", b.out.errors.values().collect::<Vec<_>>(), b.unsound);
        }
    }
}

