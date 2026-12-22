//! Text wrapped onto a cylinder: every letter, holes and all, sunk or
//! raised by as much as its area says, and the body stays one sound solid.

use mendy_document::extra::*;
use mendy_document::sketch::*;
use mendy_document::text::{SketchText, TextAlign};
use mendy_document::*;
use mendy_kernel::*;

fn text(words: &str, at: DVec2, h: f64) -> Sketch {
    let mut s = Sketch::new();
    let p = s.add_point(at);
    let anchor = s.add_entity(EntityKind::Point { p }, true);
    let mut t = SketchText::new(anchor);
    (t.text, t.resolved, t.height, t.align) = (words.into(), words.into(), h, TextAlign::Center);
    s.texts.push(t);
    s
}

fn circle(r: f64) -> Sketch {
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::ZERO);
    s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
    s
}

fn volume(d: &Document) -> (f64, BuildOutput) {
    let mut k = Kernel::new();
    let o = k.rebuild(d, None);
    (k.body_props().iter().map(|b| b.volume).sum(), o)
}

/// The area of the letters: cut 1 mm into a plate.
fn flat_area(words: &str) -> f64 {
    let mut d = Document::new("flat");
    let mut s = Sketch::new();
    let p: Vec<_> = [(-200., -100.), (200., -100.), (200., 100.), (-200., 100.)].map(|(x, y)| s.add_point(DVec2::new(x, y))).to_vec();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let a = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: a, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    let before = volume(&d).0;
    let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 5.0, flip: false });
    let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: text(words, DVec2::ZERO, 28.0) });
    d.add_feature(FeatureKind::Extrude { sketch: t, cut: true, params: ExtrudeParams { depth: 1.0, ..Default::default() } });
    let (after, o) = volume(&d);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    before - after
}

#[test]
fn letters_wrap_whole() {
    let only = std::env::var("WRAP_WORDS").ok();
    let words: Vec<String> = only.map(|w| w.split(',').map(String::from).collect()).unwrap_or_else(|| ["D", "O", "B", "8", "e", "A", "MENDY 1kW"].map(String::from).to_vec());
    let mut bad = vec![];
    for w in &words {
        let area = flat_area(w);
        for deboss in [true, false] {
            let mut d = Document::new("can");
            let c = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: circle(150.0) });
            d.add_feature(FeatureKind::Extrude { sketch: c, cut: false, params: ExtrudeParams { depth: 180.0, ..Default::default() } });
            let face = Kernel::new().rebuild(&d, None).faces.iter().find(|f| !f.planar).unwrap().face_ref();
            let was = volume(&d).0;
            let plane = d.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Right), offset: 150.0, flip: false });
            let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: text(w, DVec2::new(0.0, 80.0), 28.0) });
            d.add_feature(FeatureKind::Extra(Extra::Wrap { sketch: t, face: Some(face), thickness: 1.5, deboss, scribe: false }));
            let began = std::time::Instant::now();
            let (now, o) = volume(&d);
            let ms = began.elapsed().as_millis();
            let gain = if deboss { was - now } else { now - was } / 1.5;
            let ok = o.errors.is_empty() && o.solid_count == 1 && (gain / area - 1.0).abs() < 0.03;
            eprintln!("{w:?} deboss {deboss}: area {area:.1}, wrapped {gain:.1}, bodies {}, errors {:?}, {ms} ms {}", o.solid_count, o.errors, if ok { "" } else { "<-- wrong" });
            if !ok {
                bad.push(format!("{w} deboss {deboss}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
