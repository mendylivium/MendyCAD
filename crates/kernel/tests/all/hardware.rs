//! Every piece of hardware in every size builds as one sound body of the
//! size its standard gives, with its cosmetic thread on the right face.

use mendy_document::hardware::{Kind, Spec, Standard};
use mendy_document::looks::{Pattern, Target};
use mendy_kernel::*;

fn check(spec: &Spec, kernel: &mut Kernel) {
    let doc = spec.document().unwrap();
    let out = kernel.rebuild(&doc, None);
    let name = spec.name();
    assert!(out.errors.is_empty(), "{name}: {:?}", out.errors);
    assert_eq!(out.bodies.len(), 1, "{name}: {} bodies", out.bodies.len());
    assert!(kernel.unsound_bodies().is_empty(), "{name} is not sound");
    let (lo, hi) = out.bbox.unwrap();
    // Seated at z = 0; the shank down, the head up.
    let tol = 1e-3;
    match spec.kind {
        k if k.is_screw() || k == Kind::DowelPin => {
            assert!((lo.z + spec.length).abs() < tol, "{name}: from z = {}", lo.z);
            let top = if k.flush() || k == Kind::DowelPin { 0.0 } else { spec.height() };
            // The socket takes the top of a domed head away.
            let ok = if k == Kind::ButtonHeadScrew { hi.z <= top + tol && hi.z > top * 0.8 } else { (hi.z - top).abs() < tol };
            assert!(ok, "{name}: up to z = {}, not {top}", hi.z);
        }
        _ => {
            assert!(lo.z.abs() < tol && (hi.z - spec.height()).abs() < tol, "{name}: z {} to {}", lo.z, hi.z);
        }
    }
    // As wide as the head, nut, washer or bearing.
    let wide = (hi.x - lo.x).max(hi.y - lo.y);
    assert!(wide <= spec.outside() + tol && wide > spec.outside() * 0.8, "{name}: {wide} wide, not {}", spec.outside());
    let (r, _) = spec.axis_face(true);
    // The face the mates hold: round, of that radius.
    assert!(out.faces.iter().any(|f| !f.planar && f.radius.is_some_and(|x| (x - r).abs() < 1e-6)), "{name}: no round face of radius {r}");
    // The cosmetic thread is on a round face of the thread's size.
    for p in doc.paints.iter().filter(|p| p.look.texture.is_some_and(|t| t.pattern == Pattern::Thread)) {
        let Target::Face(f) = &p.on else { panic!("{name}: thread on a body") };
        let hit = out.faces.iter().filter(|g| !g.planar).min_by(|a, b| face_gap(a, f).total_cmp(&face_gap(b, f))).unwrap();
        assert!(hit.radius.is_some_and(|x| (x - f.radius).abs() < 1e-6), "{name}: thread on a face of radius {:?}", hit.radius);
    }
    assert!(out.volume > 0.0);
}

#[test]
fn every_piece_builds() {
    let mut kernel = Kernel::new();
    let mut n = 0;
    for kind in Kind::ALL {
        for size in kind.sizes() {
            let probe = Spec::new(kind, size, 0.0);
            let lengths = probe.lengths();
            let pick: Vec<f64> = if kind.has_length() {
                assert!(!lengths.is_empty(), "{} {size} has no lengths", kind.label());
                vec![lengths[0], lengths[lengths.len() / 2], *lengths.last().unwrap()]
            } else {
                vec![0.0]
            };
            for l in pick {
                check(&Spec::new(kind, size, l), &mut kernel);
                n += 1;
            }
        }
    }
    assert!(n > 350, "{n}");
}

#[test]
fn sizes_for_holes() {
    // Clearance, tapped and nominal holes all find their screw.
    assert_eq!(Spec::size_for_hole(Kind::SocketHeadCapScrew, 5.5).unwrap().0, "M5");
    assert_eq!(Spec::size_for_hole(Kind::SocketHeadCapScrew, 6.8).unwrap().0, "M8");
    assert_eq!(Spec::size_for_hole(Kind::HexNut, 10.0).unwrap().0, "M10");
    assert_eq!(Spec::size_for_hole(Kind::BallBearing, 22.0).unwrap().0, "608");
    assert_eq!(Spec::bearing_for_shaft(8.0).unwrap().0, "608");
    assert_eq!(Spec::size_for_hole(Kind::DowelPin, 6.0).unwrap().0, "6");
    let s = Spec::new(Kind::SocketHeadCapScrew, "M5", 0.0);
    assert_eq!(s.length_for(17.0, false), Some(18.0));
    assert_eq!(s.length_for(17.0, true), Some(16.0));
    assert!(Spec::new(Kind::SocketHeadCapScrew, "M5", 13.0).valid().is_err());
    assert!(Spec::new(Kind::ButtonHeadScrew, "M24", 20.0).valid().is_err());
    // Inch: clearance and tap drills of 1/4-20, an R8 bearing, a 1/4 pin.
    let ansi = Some(Standard::Ansi);
    assert_eq!(Spec::size_for_hole_in(Kind::SocketHeadCapScrew, 0.266 * 25.4, ansi).unwrap().0, "1/4-20");
    // 0.201 is both the tap drill of 1/4-20 and the clearance of #10-24.
    assert_eq!(Spec::size_for(Kind::SocketHeadCapScrew, 0.201 * 25.4, ansi, Some(true)).unwrap().0, "1/4-20");
    assert_eq!(Spec::size_for(Kind::SocketHeadCapScrew, 0.201 * 25.4, ansi, Some(false)).unwrap().0, "#10-24");
    assert_eq!(Spec::size_for_hole_in(Kind::SocketHeadCapScrew, 0.144 * 25.4, ansi).unwrap().0, "#6-32");
    assert_eq!(Spec::size_for_hole_in(Kind::BallBearing, 1.125 * 25.4, ansi).unwrap().0, "R8");
    assert_eq!(Spec::size_for_hole_in(Kind::DowelPin, 6.35, ansi).unwrap().0, "1/4");
    // Metric holes stay metric when either will do.
    assert_eq!(Spec::size_for_hole(Kind::SocketHeadCapScrew, 6.6).unwrap().0, "M6");
    let s = Spec::new(Kind::SocketHeadCapScrew, "1/4-20", 25.4);
    assert!(s.valid().is_ok());
    assert_eq!(s.standard(), Standard::Ansi);
    assert_eq!(s.name(), "Socket Head Cap Screw ASME B18.3 1/4-20 x 1");
    assert_eq!(Spec::new(Kind::HexScrew, "1/2-13", 1.25 * 25.4).name(), "Hex Screw ASME B18.2.1 1/2-13 x 1-1/4");
    assert_eq!(Spec::default_in(Kind::HexNut, Standard::Ansi).name(), "Hex Nut ASME B18.2.2 1/4-20");
    assert_eq!(s.length_text(0.75 * 25.4), "3/4 in");
}

#[test]
#[ignore]
fn dump_faces() {
    let s = Spec::new(Kind::SocketHeadCapScrew, "M2.5", 35.0);
    let out = Kernel::new().rebuild(&s.document().unwrap(), None);
    for f in &out.faces {
        println!("planar {} center {:?} radius {:?} axis {:?} area {}", f.planar, f.center, f.radius, f.axis, f.area);
    }
    for p in &s.document().unwrap().paints {
        println!("{:?}", p.on);
    }
}

/// Writes one of each kind to MENDY_HW=<folder>, to look at.
#[test]
#[ignore]
fn write_samples() {
    let dir = std::path::PathBuf::from(std::env::var("MENDY_HW").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    for kind in Kind::ALL {
        let mut s = Spec::default_of(kind);
        if kind.has_length() {
            s.length = s.length_for(30.0, false).unwrap();
        }
        let doc = s.document().unwrap();
        std::fs::write(dir.join(format!("{:?}.mendy", kind)), doc.to_json()).unwrap();
    }
}
