//! Bodies of files made with OpenCASCADE.

use mendy_brep::{Color, Solid};

fn read(b: &[u8]) -> Vec<Solid> {
    Solid::read_brep(&mut &b[..]).unwrap()
}

/// What OpenCASCADE says they measure: solids put together of others that
/// were moved about, with flat and round faces and cones.
#[test]
fn they_are_what_they_were() {
    for (b, volume, area) in [(&include_bytes!("older/made22.brep")[..], 517.985568, 443.986185), (include_bytes!("older/made48.brep"), 455.136780, 482.388468)] {
        let v = read(b);
        assert_eq!((v.len(), v[0].iter_face().count()), (1, 15));
        assert!(v[0].is_valid());
        assert!((v[0].volume() - volume).abs() < 1e-3 && (v[0].area() - area).abs() < 1e-3, "{} {}", v[0].volume(), v[0].area());
        // And ours say the same.
        let mut own = vec![];
        Solid::write_brep(&v, &mut own).unwrap();
        assert!((read(&own)[0].volume() - volume).abs() < 1e-3);
    }
}

/// Colors stand after the bodies: first of the solids, then of their faces.
#[test]
fn with_their_colors() {
    let mut b = include_bytes!("older/made22.brep").to_vec();
    b.extend(b"CDCL");
    b.extend(2u32.to_le_bytes());
    for (i, c) in [(0u32, [0.5f32, 0.25, 0.0]), (3, [0.0, 1.0, 0.0])] {
        b.extend(i.to_le_bytes());
        c.iter().for_each(|x| b.extend(x.to_le_bytes()));
    }
    let v = read(&b);
    let green = |c: &&Color| c.g == 1.0;
    assert_eq!(v[0].colormap().len(), 15);
    assert_eq!(v[0].colormap().values().filter(green).count(), 1);
}

/// A part of one is an error, not a crash.
#[test]
fn broken_ones() {
    let b = include_bytes!("older/made22.brep");
    for n in (0..b.len() - 1).step_by(97) {
        assert!(Solid::read_brep(&mut &b[..n]).is_err(), "{n}");
        // Nor is anything else in its place.
        let mut x = b.to_vec();
        x[n] ^= 0x5a;
        let _ = Solid::read_brep(&mut &x[..]);
    }
}

/// Triangles may have been kept with them (a block with a round hole and an
/// edge rounded, as two versions of the format put it).
#[test]
fn with_triangles() {
    for b in [&include_bytes!("older/meshed.brep")[..], include_bytes!("older/v1.brep")] {
        let v = read(b);
        assert!(v.len() == 1 && v[0].is_valid() && v[0].iter_face().count() == 8);
        assert!((v[0].volume() - 1497.75222).abs() < 1e-4, "{}", v[0].volume());
    }
}
