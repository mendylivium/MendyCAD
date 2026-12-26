//! Bodies to STEP and back.

use mendy_brep::*;
use std::f64::consts::PI;

fn again(name: &str, s: &[&Solid]) -> Vec<Solid> {
    let mut b = vec![];
    Solid::write_step(s.iter().copied(), &mut b).unwrap();
    let v = Solid::read_step(&mut &b[..]).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(v.len(), s.len(), "{name}");
    for (a, b) in s.iter().zip(&v) {
        let size = a.volume().abs().max(a.body().area());
        assert!((a.volume() - b.volume()).abs() < 1e-7 * size, "{name}: {} and then {}", a.volume(), b.volume());
        assert!((a.body().area() - b.body().area()).abs() < 1e-7 * size, "{name}");
        assert_eq!((a.iter_face().count(), a.iter_edge().count(), a.is_closed()), (b.iter_face().count(), b.iter_edge().count(), b.is_closed()), "{name}");
        assert_eq!(a.is_valid(), b.is_valid(), "{name}");
    }
    v
}

#[test]
fn step() {
    let cube = Solid::cube(DVec3::ZERO, DVec3::new(40.0, 30.0, 20.0));
    let rod = |r: f64, h: f64| Solid::cylinder(r, DVec3::Z * h);
    again("box", &[&cube]);
    again("rod", &[&rod(5.0, 10.0)]);
    again("cone", &[&Solid::cone(5.0, 0.0, DVec3::Z * 10.0), &Solid::cone(2.0, 6.0, DVec3::X * 10.0)]);
    again("ball and ring", &[&Solid::sphere(7.0), &Solid::torus(10.0, 3.0, DVec3::Y)]);
    let holed = |s: &Solid, t: &Solid| -> Solid { mendy_brep::boolean::combine(s.body(), t.body(), mendy_brep::boolean::Op::Cut).unwrap().body.into() };
    let h = holed(&cube, &rod(6.0, 60.0).translate(DVec3::new(20.0, 15.0, -5.0)));
    again("holed", &[&h]);
    let void = holed(&cube, &Solid::sphere(5.0).translate(DVec3::new(20.0, 15.0, 10.0)));
    again("void", &[&void]);
    let e: Vec<Edge> = cube.iter_edge().map(Edge::share).collect();
    again("rounded", &[&cube.fillet_edges(3.0, &e).unwrap()]);
    let p: Vec<DVec3> = (0..24).map(|i| { let t = i as f64 / 24.0 * 2.0 * PI; DVec3::new((9.0 + (3.0 * t).cos()) * t.cos(), (9.0 + (3.0 * t).cos()) * t.sin(), 0.0) }).collect();
    let wave = [Edge::bspline(&p, BSplineEnd::Periodic).unwrap()];
    let s = Solid::extrude(&wave, DVec3::new(2.0, 0.0, 15.0)).unwrap();
    again("wave", &[&s]);
    let top: Vec<Edge> = wave.iter().map(|e| e.share().scale(DVec3::ZERO, 0.5).translate(DVec3::Z * 20.0)).collect();
    again("loft", &[&Solid::loft([wave.iter(), top.iter()], false).unwrap()]);
    let skin = cube.without_faces(&[cube.iter_face().next().unwrap().id()]).unwrap().remove(0);
    again("skin", &[&cube, &skin]);
    // Colors.
    let mut c = cube.share();
    let (a, b) = (c.iter_face().next().unwrap().id(), c.iter_face().nth(1).unwrap().id());
    c.colormap_mut().insert(a, Color { r: 1.0, g: 0.0, b: 0.0 });
    c.colormap_mut().insert(b, Color { r: 0.0, g: 0.5, b: 0.25 });
    let v = again("colors", &[&c]);
    assert_eq!(v[0].colormap().len(), 2);
}

/// A ring with a tube wider than it goes round: what is outside, and what is
/// inside where it goes through itself.
#[test]
fn step_wide_rings() {
    let a = Solid::torus(3.0, 5.0, DVec3::Z);
    again("wide ring", &[&a]);
    let half = mendy_brep::boolean::combine(a.body(), Solid::cube(DVec3::new(-20.0, 0.0, -20.0), DVec3::splat(20.0)).body(), mendy_brep::boolean::Op::Common).unwrap().body.into();
    again("half of it", &[&half]);
    let mut b = vec![];
    Solid::write_step([&a], &mut b).unwrap();
    let t = String::from_utf8(b).unwrap();
    assert!(t.contains("DEGENERATE_TOROIDAL_SURFACE"));
    // By another name, as some write it.
    let plain = t.replace("DEGENERATE_TOROIDAL_SURFACE", "TOROIDAL_SURFACE").replace(",5.,.T.)", ",5.)");
    let v = Solid::read_step(&mut plain.as_bytes()).unwrap();
    assert!((v[0].volume() - a.volume()).abs() < 1e-6 * a.volume());
    let inner = Solid::read_step(&mut t.replace(",5.,.T.)", ",5.,.F.)").as_bytes()).unwrap();
    let w = (3.0f64 / 5.0).acos();
    let n = 200_000;
    let want: f64 = (0..n).map(|i| { let x = -w + (i as f64 + 0.5) * 2.0 * w / n as f64; PI * (5.0 * x.cos() - 3.0).powi(2) * 5.0 * x.cos() * 2.0 * w / n as f64 }).sum();
    assert!((inner[0].volume().abs() - want).abs() < 1e-5 * want, "{} for {want}", inner[0].volume());
}

/// A part used twice in an assembly, in inches, with seams, its faces each
/// with edges of their own.
#[test]
fn step_from_elsewhere() {
    let mut t = String::from("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA; /* a comment */\n");
    let mut put = |i: u32, s: &str| t.push_str(&format!("#{i}={s};\n"));
    put(1, "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    put(2, "(CONVERSION_BASED_UNIT('INCH',#3)LENGTH_UNIT()NAMED_UNIT(#4))");
    put(3, "LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1)");
    put(4, "DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)");
    put(5, "(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    put(6, "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#2,#5))REPRESENTATION_CONTEXT('',''))");
    // A cylinder of radius 1, height 2, with a seam.
    for (i, p) in [(10, "0.,0.,0."), (11, "0.,0.,2."), (12, "1.,0.,0."), (13, "1.,0.,2."), (14, "5.,0.,0.")] {
        put(i, &format!("CARTESIAN_POINT('',({p}))"));
    }
    for (i, p) in [(20, "0.,0.,1."), (21, "1.,0.,0."), (22, "0.,0.,-1.")] {
        put(i, &format!("DIRECTION('',({p}))"));
    }
    for (i, p, z) in [(30, 10, 20), (31, 11, 20), (32, 10, 22), (33, 14, 20)] {
        put(i, &format!("AXIS2_PLACEMENT_3D('',#{p},#{z},#21)"));
    }
    put(40, "VERTEX_POINT('',#12)");
    put(41, "VERTEX_POINT('',#13)");
    put(42, "CIRCLE('',#30,1.)");
    put(43, "CIRCLE('',#31,1.)");
    put(44, "VECTOR('',#20,1.)");
    put(45, "LINE('',#12,#44)");
    put(46, "EDGE_CURVE('',#40,#40,#42,.T.)");
    put(47, "EDGE_CURVE('',#41,#41,#43,.T.)");
    put(48, "EDGE_CURVE('',#40,#41,#45,.T.)");
    for (i, e, w) in [(50, 46, 'T'), (51, 48, 'T'), (52, 47, 'F'), (53, 48, 'F'), (54, 46, 'F'), (55, 47, 'T')] {
        put(i, &format!("ORIENTED_EDGE('',*,*,#{e},.{w}.)"));
    }
    put(60, "EDGE_LOOP('',(#50,#51,#52,#53))");
    put(61, "EDGE_LOOP('',(#54))");
    put(62, "EDGE_LOOP('',(#55))");
    for i in 0..3 {
        put(63 + i, &format!("FACE_OUTER_BOUND('',#{},.T.)", 60 + i));
    }
    put(70, "CYLINDRICAL_SURFACE('',#30,1.)");
    put(71, "PLANE('',#32)");
    put(72, "PLANE('',#31)");
    for i in 0..3 {
        put(73 + i, &format!("ADVANCED_FACE('',(#{}),#{},.T.)", 63 + i, 70 + i));
    }
    put(80, "CLOSED_SHELL('',(#73,#74,#75))");
    put(81, "MANIFOLD_SOLID_BREP('it''s a rod',#80)");
    put(82, "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#30,#81),#6)");
    put(83, "SHAPE_REPRESENTATION('',(#30,#33),#6)");
    put(84, "ITEM_DEFINED_TRANSFORMATION('','',#30,#33)");
    put(85, "ITEM_DEFINED_TRANSFORMATION('','',#30,#30)");
    put(86, "(REPRESENTATION_RELATIONSHIP('','',#82,#83)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#84)SHAPE_REPRESENTATION_RELATIONSHIP())");
    put(87, "(REPRESENTATION_RELATIONSHIP('','',#82,#83)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#85)SHAPE_REPRESENTATION_RELATIONSHIP())");
    t.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    let v = Solid::read_step(&mut t.as_bytes()).unwrap();
    assert_eq!(v.len(), 2);
    for s in &v {
        assert!(s.is_valid());
        assert_eq!((s.iter_face().count(), s.iter_edge().count()), (3, 2));
        assert!((s.volume() - PI * 2.0 * 25.4f64.powi(3)).abs() < 1e-6);
    }
    let x: Vec<f64> = v.iter().map(|s| s.center().x).collect();
    assert!((x[0] - x[1]).abs() > 126.9 && (x[0] + x[1] - 127.0).abs() < 1e-6, "{x:?}");
    for bad in ["hello", "ISO-10303-21; nonsense", "DATA;#1=PLANE(;ENDSEC;", "DATA;#1=MANIFOLD_SOLID_BREP('',#2);ENDSEC;", "DATA;ENDSEC;"] {
        assert!(Solid::read_step(&mut bad.as_bytes()).is_err(), "{bad}");
    }
}

/// One solid in two pieces, each with an empty room in it.
#[test]
fn pieces_with_rooms_in_them() {
    let room = |x: f64| { let c = |a: f64, b: f64| Solid::cube(DVec3::new(x + a, a, a), DVec3::new(x + b, b, b)); (&(&c(0.0, 10.0) - &c(2.0, 4.0)).build().unwrap() - &c(5.0, 8.0)).build().unwrap() };
    let both = mendy_brep::boolean::combine(room(0.0).body(), room(20.0).body(), mendy_brep::boolean::Op::Join).unwrap().body;
    let s = Solid::new(both);
    let mut w = vec![];
    Solid::write_step([&s], &mut w).unwrap();
    let v = Solid::read_step(&mut &w[..]).unwrap();
    assert_eq!(v.len(), 2);
    for x in &v {
        assert!(x.is_valid() && (x.volume() - (1000.0 - 8.0 - 27.0)).abs() < 1e-6, "{}", x.volume());
    }
}

/// A round hole in two halves, each written as a spline that is round only
/// nearly, as some programs do: both are the one round face they are meant as.
#[test]
fn nearly_round_splines_are_round() {
    use mendy_brep::{nurbs::*, plain, surf::Surf};
    let half = |from: f64, z: f64| -> Sheet {
        let n = 25;
        let ts: Vec<f64> = (0..=n).map(|i| i as f64 / n as f64).collect();
        let row = |z: f64| {
            let p: Vec<DVec3> = ts.iter().map(|t| { let a = from + std::f64::consts::PI * t; DVec3::new(200.0 + 25.0 * a.cos(), 100.0 + 25.0 * a.sin(), z) }).collect();
            let d: Vec<DVec3> = ts.iter().map(|t| { let a = from + std::f64::consts::PI * t; DVec3::new(-a.sin(), a.cos(), 0.0) * (25.0 * std::f64::consts::PI) }).collect();
            Spline::hermite(&ts, &p, &d)
        };
        Sheet::skinned(&[row(z), row(z + 60.0)], &[0.0, 1.0], false, false).unwrap()
    };
    let (one, two) = (half(0.3, 0.0), half(0.3 + std::f64::consts::PI, 17.0));
    let (s, _) = plain::plain(&one).expect("it is round");
    assert!(matches!(&s, Surf::Cylinder { f, r } if *r == 25.0 && f.o.truncate().distance(glam::DVec2::new(200.0, 100.0)) < 1e-12 && f.z.z.abs() == 1.0), "{s:?}");
    let (t, _) = plain::plain_like(&two, &[s.clone()]).expect("so is the other half");
    assert_eq!(format!("{s:?}"), format!("{t:?}"));
    // Not one that is oval by a hundredth.
    let mut oval = one.clone();
    oval.cps.iter_mut().for_each(|p| p.x = 200.0 + (p.x - 200.0) * 1.0004);
    assert!(plain::plain(&oval).is_none());
    // Nor one all but flat that bends less one way than the other: it is no
    // ball of twelve metres, though it strays from one by little.
    let ts: Vec<f64> = (0..=4).map(|i| i as f64 * 2.0).collect();
    let row = |y: f64| Spline::hermite(&ts, &ts.iter().map(|x| DVec3::new(*x, y, x * x / 24000.0 + y * y / 27000.0)).collect::<Vec<_>>(), &ts.iter().map(|x| DVec3::new(1.0, 0.0, x / 12000.0)).collect::<Vec<_>>());
    let dish = Sheet::skinned(&ts.iter().map(|y| row(*y)).collect::<Vec<_>>(), &ts, false, false).unwrap();
    assert!(plain::plain(&dish).is_none(), "{:?}", plain::plain(&dish));
}
