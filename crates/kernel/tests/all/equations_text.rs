use mendy_document::equation::*;
use mendy_document::sketch::*;
use mendy_document::text::*;
use mendy_document::*;
use mendy_kernel::Kernel;

fn var(name: &str, kind: VarKind, source: &str) -> GlobalVar { GlobalVar { name: name.into(), kind, source: source.into(), comment: String::new() } }
fn plain(s: &str) -> Result<Value, String> { eval(s, &mut |n: &str| Err(format!("No variable or dimension is named \"{n}\"."))) }
#[track_caller]
fn num(s: &str, v: f64) { let x = plain(s).unwrap().num().unwrap(); assert!((x - v).abs() < 1e-9, "{s} = {x}") }

/// Plate with width/height dimensions, extruded 10.
fn plate() -> (Document, FeatureId, FeatureId) {
    let mut s = Sketch::new();
    let p = [ORIGIN, s.add_point(DVec2::new(40., 0.)), s.add_point(DVec2::new(40., 20.)), s.add_point(DVec2::new(0., 20.))];
    let l = [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4], false));
    for i in [0, 2] { s.add_constraint(Constraint::Horizontal(l[i]), DVec2::ZERO); }
    for i in [1, 3] { s.add_constraint(Constraint::Vertical(l[i]), DVec2::ZERO); }
    s.add_constraint(Constraint::Distance { a: p[0], b: p[1], value: 40., orient: DistOrient::Aligned }, DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: p[1], b: p[2], value: 20., orient: DistOrient::Aligned }, DVec2::ZERO);
    s.solve();
    let mut d = Document::new("t");
    let sk = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let ex = d.add_feature(FeatureKind::Extrude { sketch: sk, cut: false, params: Default::default() });
    (d, sk, ex)
}

#[test] fn arithmetic() {
    num("2+3*4^2", 50.); num("-2^2", -4.); num("2^-1", 0.5); num("(1+2)*3", 9.); num("sin(30)", 0.5);
    num("1in + 1cm", 35.4); num("iif(2>1, 5, 6)", 5.); num("round(2.346, 2)", 2.35); num("= 7 / 2", 3.5);
    for bad in ["", "1+", "(1", "1/0", "foo(1)", "'a' + 1", "sqr(-1)", "1 2"] { assert!(plain(bad).is_err(), "{bad}"); }
}
#[test] fn text_values() {
    assert_eq!(plain("'W=' & 5 & 'mm'").unwrap(), Value::Text("W=5mm".into()));
    num("iif('PLA' = 'PLA', 2, 3)", 2.);
    assert!(plain("\"PLA\"").unwrap_err().contains("single quotes"));
    let mut get = |_: &str| -> Result<Value, String> { Ok(Value::Num(12.5)) };
    assert_eq!(eval_template("W {w}mm {w:2} {{x}}", &mut get).unwrap(), "W 12.5mm 12.50 {x}");
    assert!(eval_template("{w", &mut get).is_err());
}
#[test] fn variables_drive_dimensions() {
    let (mut d, sk, ex) = plate();
    d.globals = vec![var("width", VarKind::Number, "\"base\" * 2"), var("base", VarKind::Number, "30"), var("label", VarKind::Text, "W={width}")];
    d.set_link(DimKey { feature: sk, index: 1 }, "=\"width\"");
    d.set_link(DimKey { feature: ex, index: 1 }, "\"D2@Sketch1\" / 4");
    assert_eq!(d.apply_equations(), Vec::<String>::new());
    assert_eq!(d.eval_var("LABEL").unwrap(), Value::Text("W=60".into()));
    let o = Kernel::new().rebuild(&d, None);
    assert!((o.volume - 60. * 20. * 5.).abs() < 1e-2, "{}", o.volume);
    d.rename_feature(sk, "Base");
    assert!(d.apply_equations().is_empty());
    let back = Document::from_json(&d.to_json()).unwrap();
    assert!(back == d);
}
#[test] fn problems_are_reported_and_harmless() {
    let (mut d, sk, _) = plate();
    d.globals = vec![var("a", VarKind::Number, "\"b\""), var("b", VarKind::Number, "\"a\""), var("t", VarKind::Text, "abc")];
    d.set_link(DimKey { feature: sk, index: 1 }, "\"t\"");
    d.set_link(DimKey { feature: sk, index: 2 }, "0 - 5");
    let e = d.apply_equations();
    assert!(e.iter().any(|m| m.contains("Circular")), "{e:?}");
    assert!(e.iter().any(|m| m.contains("is text")), "{e:?}");
    assert!(e.iter().any(|m| m.contains("cannot be -5")), "{e:?}");
    assert!((Kernel::new().rebuild(&d, None).volume - 8000.).abs() < 1e-2);
}
fn add_text(s: &mut Sketch, text: &str, height: f64) {
    let p = s.add_point(DVec2::new(5., 5.));
    let anchor = s.add_entity(EntityKind::Point { p }, true);
    let mut t = SketchText::new(anchor);
    t.text = text.into();
    t.height = height;
    s.texts.push(t);
}
#[test] fn text_engraves_and_embosses() {
    for cut in [false, true] {
        let (mut d, ..) = plate();
        d.globals = vec![var("code", VarKind::Text, "B8")];
        let top = FaceRef { point: DVec3::new(20., 10., 10.), normal: DVec3::Z, radius: 0. };
        let mut s = Sketch::new();
        add_text(&mut s, "A{code}", 8.);
        let t = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch: t, cut, params: ExtrudeParams { depth: 1., ..Default::default() } });
        assert!(d.apply_equations().is_empty());
        let regions = profile::regions(d.sketch(t).unwrap());
        assert_eq!((regions.len(), regions.iter().map(|r| r.holes.len()).sum::<usize>()), (3, 5));
        let area: f64 = regions.iter().map(|r| profile::signed_area(&profile::loop_polygon(&r.outer)) - r.holes.iter().map(|h| profile::signed_area(&profile::loop_polygon(h))).sum::<f64>()).sum();
        let o = Kernel::new().rebuild(&d, None);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        let want = if cut { 8000. - area } else { 8000. + area };
        // The letters are built of curves now; `area` is that of the sampled
        // polygon, a little inside them.
        assert!((o.volume - want).abs() < 0.05 + 0.003 * area, "{} vs {want}", o.volume);
    }
}
#[test] fn old_files_still_open() {
    let (d, ..) = plate();
    let mut v: serde_json::Value = serde_json::from_str(&d.to_json()).unwrap();
    v.as_object_mut().unwrap().remove("globals");
    v.as_object_mut().unwrap().remove("links");
    v["features"][0]["kind"]["Sketch"]["sketch"].as_object_mut().unwrap().remove("texts");
    assert!(Document::from_json(&v.to_string()).is_ok());
}

#[test] fn suppression_equation() {
    let (mut d, _, ex) = plate();
    d.globals = vec![var("w", VarKind::Number, "5")];
    d.set_suppress_link(ex, "=IIF(\"w\" > 10, \"unsuppressed\", \"suppressed\")");
    assert!(d.apply_equations().is_empty());
    assert!(d.get(ex).unwrap().suppressed);
    d.globals[0].source = "20".into();
    assert!(d.apply_equations().is_empty());
    assert!(!d.get(ex).unwrap().suppressed);
    d.set_suppress_link(ex, "'maybe'");
    assert_eq!(d.apply_equations().len(), 1);
}
#[test] fn export_import_round_trip() {
    let (mut d, sk, ex) = plate();
    d.globals = vec![var("w", VarKind::Number, "5 * 8"), var("label", VarKind::Text, "It's {w}mm")];
    d.globals[0].comment = "overall".into();
    d.set_link(DimKey { feature: sk, index: 1 }, "\"w\"");
    d.set_suppress_link(ex, "1");
    let text = d.export_equations();
    let (mut e, ..) = plate();
    assert_eq!(e.import_equations(&text), (4, vec![]));
    assert_eq!((&e.globals, &e.links, &e.suppress), (&d.globals, &d.links, &d.suppress));
    assert_eq!(e.import_equations("\"D9@Nowhere\"= 4\nnonsense").1.len(), 2);
    e.rename_variable(0, "width");
    assert_eq!(e.globals[1].source, "It's {width}mm");
    assert_eq!(e.link(DimKey { feature: sk, index: 1 }), Some("\"width\""));
}
