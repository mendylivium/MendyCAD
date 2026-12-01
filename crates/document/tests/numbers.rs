//! Equations that drive the values of features.

use mendy_document::equation::{DimKey, GlobalVar, VarKind};
use mendy_document::extra::ExtraKind;
use mendy_document::*;

fn extrude() -> FeatureKind {
    let params = ExtrudeParams { dir2: Some((EndCondition::Blind, 7.0)), draft_deg: 3.0, thin: Some(Thin { thickness: 2.0, mid_plane: false, reverse: false }), ..Default::default() };
    FeatureKind::Extrude { sketch: FeatureId(0), cut: false, params }
}

#[test]
fn a_variable_drives_all_of_an_extrude() {
    let mut doc = Document::new("t");
    doc.globals.push(GlobalVar { name: "w".into(), kind: VarKind::Number, source: "12".into(), comment: String::new() });
    let id = doc.add_feature(extrude());
    for (n, e) in [(1, "\"w\""), (2, "\"w\" / 2"), (3, "\"w\" / 4"), (4, "\"w\" / 8")] {
        doc.set_link(DimKey { feature: id, index: n }, e);
    }
    assert!(doc.apply_equations().is_empty());
    let values = |d: &Document| d.dims().iter().map(|x| (x.key.index, x.value)).collect::<Vec<_>>();
    assert_eq!(values(&doc), [(1, 12.0), (2, 6.0), (3, 3.0), (4, 1.5)]);
    doc.globals[0].source = "40".into();
    assert!(doc.apply_equations().is_empty());
    assert_eq!(values(&doc), [(1, 40.0), (2, 20.0), (3, 10.0), (4, 5.0)]);
    // Without Direction 2 the others keep their numbers and equations.
    if let Some(FeatureKind::Extrude { params, .. }) = doc.get_mut(id).map(|f| &mut f.kind) {
        params.dir2 = None;
    }
    doc.globals[0].source = "8".into();
    assert!(doc.apply_equations().is_empty());
    assert_eq!(values(&doc), [(1, 8.0), (3, 2.0), (4, 1.0)]);
    // What cannot be is refused.
    doc.globals[0].source = "-1".into();
    assert!(!doc.apply_equations().is_empty());
}

#[test]
fn numbers_stay_what_they_were() {
    use ExtraKind::*;
    for k in [Scale, EdgeFlange, MiterFlange, SketchedBend, Jog, Form, LoftedBend, Flex, SheetBase, Thicken, Indent] {
        let mut e = k.draft();
        let old: Vec<String> = e.numbers().iter().map(|n| n.0.to_string()).collect();
        let new: Vec<(usize, String)> = e.all_numbers().iter().map(|n| (n.0, n.1.to_string())).collect();
        for (i, name) in old.iter().enumerate() {
            assert!(new.contains(&(i + 1, name.clone())), "{k:?} {name}");
        }
        let mut seen = std::collections::HashSet::new();
        assert!(new.iter().all(|n| seen.insert(n.0)), "{k:?}");
    }
}

#[test]
fn places_are_those_of_the_fields() {
    let mut k = extrude();
    let places = k.number_places();
    let FeatureKind::Extrude { params, .. } = &mut k else { unreachable!() };
    assert!(places.contains(&(&params.depth as *const f64 as usize, 1)));
    assert!(places.contains(&(&params.draft_deg as *const f64 as usize, 3)));
    assert!(k.set_number(5, -4.0) && !k.set_number(1, 0.0) && !k.set_number(9, 1.0));
    assert_eq!(k.number_name(5), Some("From offset"));
}
