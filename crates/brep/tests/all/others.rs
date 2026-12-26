//! STEP as other programs write it.

use mendy_brep::*;

fn text(s: &[&Solid]) -> String {
    let mut b = vec![];
    Solid::write_step(s.iter().copied(), &mut b).unwrap();
    String::from_utf8(b).unwrap()
}

fn read(t: &str) -> Vec<Solid> {
    Solid::read_step(&mut t.as_bytes()).unwrap()
}

/// More lines at the end of the data.
fn with(t: &str, more: &str) -> String {
    let i = t.rfind("ENDSEC;").unwrap();
    format!("{}{more}\n{}", &t[..i], &t[i..])
}

/// The number of the first entity of a kind.
fn id(t: &str, kind: &str) -> String {
    let i = t.find(&format!("={kind}(")).unwrap_or_else(|| panic!("no {kind}"));
    let a = t[..i].rfind('#').unwrap();
    t[a..i].to_string()
}

fn holed() -> Solid {
    let rod = Solid::cylinder(5.0, DVec3::Z * 60.0).translate(DVec3::new(20.0, 15.0, -5.0));
    boolean::combine(Solid::cube(DVec3::ZERO, DVec3::new(40.0, 30.0, 20.0)).body(), rod.body(), boolean::Op::Cut).unwrap().body.into()
}

/// The same body in a second shape, which only says something of it.
#[test]
fn listed_twice() {
    let s = holed();
    let t = text(&[&s]);
    let (b, r) = (id(&t, "MANIFOLD_SOLID_BREP"), id(&t, "ADVANCED_BREP_SHAPE_REPRESENTATION"));
    let at = t.find(&format!("{r}=")).unwrap();
    let line = &t[at..at + t[at..].find(';').unwrap()];
    let cx = &line[line.rfind('#').unwrap()..line.rfind(')').unwrap()];
    let more = format!("#90001=SHAPE_REPRESENTATION('',({b}),{cx});\n#90002=SHAPE_ASPECT('','',$,.F.);\n#90003=PROPERTY_DEFINITION('','',#90002);\n#90004=SHAPE_DEFINITION_REPRESENTATION(#90003,#90001);");
    let v = read(&with(&t, &more));
    assert_eq!(v.len(), 1);
    assert!((v[0].volume() - s.volume()).abs() < 1e-6 * s.volume());
}

/// A plane drawn beside it and hidden.
#[test]
fn hidden() {
    let (s, side) = (holed(), Solid::cube(DVec3::new(100.0, 0.0, 0.0), DVec3::new(110.0, 10.0, 10.0)));
    let side = side.without_faces(&side.iter_face().skip(1).map(|f| f.id()).collect::<Vec<_>>()).unwrap().remove(0);
    let t = text(&[&s, &side]);
    assert_eq!(read(&t).len(), 2);
    let b = id(&t, "SHELL_BASED_SURFACE_MODEL");
    let v = read(&with(&t, &format!("#90001=STYLED_ITEM('',(),{b});\n#90002=INVISIBILITY((#90001));")));
    assert_eq!(v.len(), 1);
}

#[test]
fn short_names() {
    let s = holed();
    let mut t = text(&[&s]);
    for (long, short) in [("MANIFOLD_SOLID_BREP", "MNSLBR"), ("ADVANCED_BREP_SHAPE_REPRESENTATION", "ABSR"), ("CLOSED_SHELL", "CLSSHL"), ("ADVANCED_FACE", "ADVFC"), ("CARTESIAN_POINT", "CRTPNT"), ("DIRECTION", "DRCTN"), ("ORIENTED_EDGE", "ORNEDG"), ("CYLINDRICAL_SURFACE", "CYLSRF")] {
        t = t.replace(&format!("={long}("), &format!("={short}("));
    }
    let v = read(&t);
    assert_eq!(v.len(), 1);
    assert!((v[0].volume() - s.volume()).abs() < 1e-6 * s.volume());
}

/// Edges written a little beside their faces are brought back to them.
#[test]
fn loose_edges() {
    let s = holed();
    let t = text(&[&s]);
    let i = t.find("=CIRCLE(").unwrap();
    let e = i + t[i..].find(");").unwrap();
    let r = t[..e].rfind(',').unwrap();
    let t = format!("{},5.004{}", &t[..r], &t[e..]);
    let v = read(&t);
    assert!(v[0].is_closed());
    assert!((v[0].volume() - s.volume()).abs() < 1e-6 * s.volume(), "{} and {}", v[0].volume(), s.volume());
    let b = v[0].body();
    for (e, u) in b.edges().iter().map(|e| (e.clone(), b.uses()[&std::sync::Arc::as_ptr(e)].clone())) {
        for x in u {
            let off = b.faces[x.0].s.sd(e.mid()).abs();
            assert!(off < 1e-7, "an edge is {off} beside its face");
        }
    }
    // And it can be worked on.
    let slot = Solid::cube(DVec3::new(-1.0, 12.0, 15.0), DVec3::new(41.0, 18.0, 25.0));
    let cut = boolean::combine(b, slot.body(), boolean::Op::Cut).unwrap().body;
    assert!(cut.closed());
}

/// Faces one by one, each a shell of its own.
#[test]
fn one_by_one() {
    let s = holed();
    let ids: Vec<u64> = s.iter_face().map(|f| f.id()).collect();
    let v: Vec<Solid> = ids.iter().map(|i| s.without_faces(&ids.iter().copied().filter(|j| j != i).collect::<Vec<_>>()).unwrap().remove(0)).collect();
    let v = read(&text(&v.iter().collect::<Vec<_>>()));
    assert_eq!(v.len(), 1);
    assert!(v[0].is_closed());
    assert!((v[0].volume() - s.volume()).abs() < 1e-6 * s.volume());
}

/// A cone as a spline whose side that is a point is at the end of its first
/// parameter, not the second.
#[test]
fn point_at_the_other_end() {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let p = |i: usize| [[5.0, 0.0], [5.0, 5.0], [0.0, 5.0]][i];
    let mut t = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));\nENDSEC;\nDATA;\n");
    for i in 0..3 {
        t += &format!("#{}=CARTESIAN_POINT('',({:?},{:?},0.));\n#{}=CARTESIAN_POINT('',(0.,0.,10.));\n", 10 + i, p(i)[0], p(i)[1], 20 + i);
    }
    t += &format!("#30=(BOUNDED_SURFACE() B_SPLINE_SURFACE(1,2,((#10,#11,#12),(#20,#21,#22)),.UNSPECIFIED.,.F.,.F.,.F.) B_SPLINE_SURFACE_WITH_KNOTS((2,2),(3,3),(0.,1.),(0.,1.),.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(((1.,{half:?},1.),(1.,{half:?},1.))) REPRESENTATION_ITEM('') SURFACE());\n");
    t += "#40=VERTEX_POINT('',#10);\n#41=VERTEX_POINT('',#12);\n#42=VERTEX_POINT('',#20);\n";
    t += "#50=CARTESIAN_POINT('',(0.,0.,0.));\n#51=DIRECTION('',(0.,0.,1.));\n#52=DIRECTION('',(1.,0.,0.));\n#53=AXIS2_PLACEMENT_3D('',#50,#51,#52);\n#54=CIRCLE('',#53,5.);\n";
    t += "#55=DIRECTION('',(0.,-5.,10.));\n#56=VECTOR('',#55,1.);\n#57=LINE('',#12,#56);\n#58=DIRECTION('',(5.,0.,-10.));\n#59=VECTOR('',#58,1.);\n#60=LINE('',#20,#59);\n";
    t += "#61=EDGE_CURVE('',#40,#41,#54,.T.);\n#62=EDGE_CURVE('',#41,#42,#57,.T.);\n#63=EDGE_CURVE('',#42,#40,#60,.T.);\n";
    t += "#64=ORIENTED_EDGE('',*,*,#61,.T.);\n#65=ORIENTED_EDGE('',*,*,#62,.T.);\n#66=ORIENTED_EDGE('',*,*,#63,.T.);\n#67=EDGE_LOOP('',(#64,#65,#66));\n#68=FACE_OUTER_BOUND('',#67,.T.);\n";
    t += "#69=ADVANCED_FACE('',(#68),#30,.F.);\n#70=OPEN_SHELL('',(#69));\n#71=SHELL_BASED_SURFACE_MODEL('',(#70));\n#72=SHAPE_REPRESENTATION('',(#71),#73);\n#73=(GEOMETRIC_REPRESENTATION_CONTEXT(3) REPRESENTATION_CONTEXT('',''));\nENDSEC;\nEND-ISO-10303-21;\n";
    let v = read(&t);
    // A quarter of a cone.
    let want = std::f64::consts::PI * 5.0 * 125f64.sqrt() / 4.0;
    let has = v[0].body().area().abs();
    assert!((has - want).abs() < 1e-6 * want, "{has}, should be {want}");
}

/// A placement beside the body, which puts it in no other shape.
#[test]
fn placed_by_itself() {
    let s = holed();
    let t = text(&[&s]);
    let i = t.find("=ADVANCED_BREP_SHAPE_REPRESENTATION(").unwrap();
    let j = i + t[i..].find("',(").unwrap() + 3;
    let t = format!("{}#90001,{}", &t[..j], &t[j..]);
    let v = read(&with(&t, "#90001=AXIS2_PLACEMENT_3D('',#90002,#90003,#90004);\n#90002=CARTESIAN_POINT('',(100.,0.,0.));\n#90003=DIRECTION('',(1.,0.,0.));\n#90004=DIRECTION('',(0.,1.,0.));"));
    // Its z is along x there, its x along y, its y along z.
    let b = v[0].body().bbox();
    assert!((b.lo - DVec3::new(100.0, 0.0, 0.0)).length() < 1e-6 && (b.hi - DVec3::new(120.0, 40.0, 30.0)).length() < 1e-6, "{b:?}");
}
