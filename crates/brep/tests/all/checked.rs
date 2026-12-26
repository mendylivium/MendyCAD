//! Bodies told whole or not, and mended without losing any of them.
use mendy_brep::{topo::Body, DVec3 as V, Solid};

fn combined_faces(a: &Solid, b: &Solid) -> Solid {
    Body::new(a.body().faces.iter().chain(&b.body().faces).cloned().collect()).into()
}

#[test]
fn corner_overlap() {
    let a = Solid::cube(V::ZERO, V::ONE);
    let b = a.share().translate(V::splat(0.6));
    let union = (&a + &b).build_vec().unwrap();
    assert!((union.iter().map(Solid::volume).sum::<f64>() - 1.936).abs() < 1e-9);
    let malformed = combined_faces(&a, &b);
    assert!(!malformed.is_valid());
    if let Ok(parts) = malformed.fixed() {
        assert!((parts.iter().map(Solid::volume).sum::<f64>() - 1.936).abs() < 1e-9);
    }
}

#[test]
fn thin_cavity() {
    let outer = Solid::cube(V::ZERO, V::splat(1000.));
    let inner = Solid::cube(V::splat(0.01), V::splat(999.99));
    let v = (&outer - &inner).build_vec().unwrap();
    assert_eq!(v.len(), 1);
    assert!((v[0].volume() - 59998.800008).abs() < 1e-4);
    assert!(v[0].is_valid());
}

#[test]
fn distant_components() {
    let a = Solid::cube(V::ZERO, V::ONE);
    let b = a.share().translate(V::X * 100000.);
    assert!(combined_faces(&a, &b).is_valid());
}

#[test]
fn repair_preserves_unrelated_cube_or_refuses() {
    let a = Solid::cube(V::ZERO, V::splat(1000.));
    let b = a.share().translate(V::X * 500.);
    let c = Solid::cube(V::splat(2000.), V::splat(2001.));
    assert!(c.is_valid());
    let input = combined_faces(&combined_faces(&a, &b), &c);
    assert!(!input.is_valid());
    if let Ok(parts) = input.fixed() {
        assert!(parts.iter().all(Solid::is_valid));
        assert!((parts.iter().map(Solid::volume).sum::<f64>() - 1500000001.).abs() < 1e-4);
        assert!(parts.iter().any(|s| s.body().bbox().hi.x > 2000.9));
    }
}

/// Mended, not only turned down: and nothing lost.
#[test]
fn mended_keeps_all_of_it() {
    let a = Solid::cube(V::ZERO, V::ONE);
    let b = a.share().translate(V::splat(0.6));
    let v = combined_faces(&a, &b).fixed().unwrap();
    assert_eq!(v.len(), 1);
    assert!((v[0].volume() - 1.936).abs() < 1e-9 && v[0].is_valid());
    let a = Solid::cube(V::ZERO, V::splat(1000.));
    let b = a.share().translate(V::X * 500.);
    let c = Solid::cube(V::splat(2000.), V::splat(2001.));
    let v = combined_faces(&combined_faces(&a, &b), &c).fixed().unwrap();
    assert_eq!(v.len(), 2);
    let mut vols: Vec<f64> = v.iter().map(Solid::volume).collect();
    vols.sort_by(f64::total_cmp);
    assert!((vols[0] - 1.0).abs() < 1e-9 && (vols[1] - 1.5e9).abs() < 1e-3, "{vols:?}");
    // A crumb a billion times smaller than the rest is still a solid.
    let tiny = Solid::cube(V::splat(5000.), V::splat(5000.001));
    let v = combined_faces(&combined_faces(&a, &b), &tiny).fixed().unwrap();
    assert_eq!(v.len(), 2);
    assert!(v.iter().any(|s| (s.volume() - 1e-9).abs() < 1e-15));
    // A hollow in nothing cannot be placed: not mended.
    let hollow: Solid = a.body().turned().into();
    let lost = combined_faces(&combined_faces(&a, &b), &hollow.translate(V::X * 5000.));
    assert!(!lost.is_valid());
    assert!(lost.fixed().is_err());
}

/// The same few cases at sizes from a thousandth to a hundred thousand,
/// turned every way and moved far off: the answer must not change.
#[test]
fn the_same_at_every_size_place_and_turn() {
    let turns = [(V::Z, 0.0), (V::new(1., 2., 3.).normalize(), 0.7), (V::new(-3., 1., 0.5).normalize(), 2.3)];
    for s in [1e-3, 1.0, 1e3, 1e5] {
        for (axis, t) in turns {
            for off in [V::ZERO, V::new(1e5, -3e4, 7e3)] {
                let put = |x: Solid| x.rotate(V::ZERO, axis, t).translate(off);
                let cube = |lo: V, hi: V| put(Solid::cube(lo * s, hi * s));
                let both = |a: &Solid, b: &Solid| combined_faces(a, b).is_valid();
                let at = format!("size {s} turned {t} by {off}");
                let a = cube(V::ZERO, V::ONE);
                // Corners in each other.
                assert!(!both(&a, &cube(V::splat(0.6), V::splat(1.6))), "corner, {at}");
                // One within the other.
                assert!(!both(&a, &cube(V::splat(0.3), V::splat(0.6))), "within, {at}");
                // Face on face: the place between is nothing, the two one.
                assert!(!both(&a, &cube(V::X, V::new(2., 1., 1.))), "face on face, {at}");
                // (What is smaller than the tolerance cannot be told apart:
                // gaps, walls and pieces are held above it at every size.)
                let least = |k: f64| k.max(1e-4 / s);
                // Twenty times the tolerance apart, or far apart.
                assert!(both(&a, &cube(V::new(1. + 1e-4 / s, 0., 0.), V::new(2., 1., 1.))), "near, {at}");
                assert!(both(&a, &cube(V::X * 1e5, V::X * 1e5 + V::ONE)), "far, {at}");
                // A thousand times smaller beside it.
                assert!(both(&a, &cube(V::splat(1.5), V::splat(1.5 + least(1e-3)))), "small, {at}");
                // Walls of a thousandth of the size.
                let w = least(1e-3);
                let hollow = (&a - &cube(V::splat(w), V::splat(1. - w))).build_vec().unwrap();
                assert!(hollow.len() == 1 && hollow[0].is_valid(), "thin walls, {at}");
                // An island in the hollow, and one put through its wall.
                let island = cube(V::splat(0.4), V::splat(0.6));
                assert!(combined_faces(&hollow[0], &island).is_valid(), "island, {at}");
                assert!(!combined_faces(&hollow[0], &cube(V::new(0.4, 0.4, -0.5), V::new(0.6, 0.6, 0.5))).is_valid(), "through the wall, {at}");
            }
        }
    }
}

/// Where a round that is cut in (filled) ends at one that stands out (taken
/// off), the filling must not be left floating beside the body (it was, as
/// specks of 1e-5 mm³ that no repair should have to throw away): a rod's cap,
/// a half ring on a block with a hole by each end, all edges of the face
/// between block and ring rounded. The faces made one, as in a part.
#[test]
fn round_leaves_no_floating_fill() {
    let one = |v: Vec<Solid>| v.into_iter().next().unwrap();
    let block = Solid::cube(V::new(-56., 28., -16.), V::new(56., 50., 16.));
    let ring = Solid::cylinder(46., V::Z * 32.).translate(V::new(0., 50., -16.));
    let cap = one((&one((&block + &ring).build_vec().unwrap()) * &Solid::cube(V::new(-60., 0., -20.), V::new(60., 50., 20.))).build_vec().unwrap());
    let bore = Solid::cylinder(30.05, V::Z * -40.).translate(V::new(0., 50., 20.));
    let mut s = one((&cap - &bore).build_vec().unwrap());
    for x in [-40., 40.] {
        s = one((&s - &Solid::cylinder(5.25, V::Y * 40.).translate(V::new(x, 20., 0.))).build_vec().unwrap());
    }
    let s = s.clean().unwrap();
    let face = s.iter_face().find(|f| (f.center().y - 28.).abs() < 1e-9 && f.center().x < -40.).expect("the face");
    let edges: Vec<_> = face.iter_edge().map(|e| e.share()).collect();
    let r = s.fillet_edges(0.5, &edges).unwrap();
    assert!(r.is_valid());
    assert_eq!(r.body().shells().len(), 1, "pieces of filling left beside it");
    // As much as before, with what the rounds take off and fill in.
    assert!((r.volume() - s.volume() + 4.0).abs() < 0.01, "{}", r.volume() - s.volume());
}

/// One shell that runs through itself: a four-sided outline whose sides
/// cross, one side of the crossing larger than the other so that it has a
/// volume (drawn out by hand, for extruding refuses it), at sizes from a
/// thousandth to a thousand and far from the origin. The same outline with
/// its corners in order is sound.
#[test]
fn one_shell_through_itself() {
    use mendy_brep::{curve::Curve, make::prism, surf::Surf, topo::{edge, face, vert, Co}};
    let drawn = |pts: [V; 4], by: V| {
        let vs: Vec<_> = pts.iter().map(|p| vert(*p)).collect();
        let es: Vec<_> = (0..4).map(|i| { let (c, a, b) = Curve::line(pts[i], pts[(i + 1) % 4]).unwrap(); edge(c, a, b, vs[i].clone(), vs[(i + 1) % 4].clone()) }).collect();
        Solid::new(prism(&face(Surf::plane(pts[0], V::Z), false, vec![es.iter().map(|e| Co::new(e, true)).collect()]), by))
    };
    for size in [1e-3, 1.0, 1e3] {
        for at in [V::ZERO, V::new(1e5, -3e4, 7e3)] {
            let p = |x: f64, y: f64| at + V::new(x, y, 0.0) * size;
            let crossed = drawn([p(0., 0.), p(0., 1.), p(4., 0.), p(4., 3.)], V::Z * size);
            assert!(crossed.volume() > 0.0);
            assert!(!crossed.is_valid(), "size {size} at {at}: a shell through itself passed");
            let plain = drawn([p(0., 0.), p(4., 0.), p(4., 3.), p(0., 1.)], V::Z * size);
            assert!(plain.is_valid(), "size {size} at {at}: a plain block failed");
            // Such an outline is no profile: drawing it out is refused.
            let outline = mendy_brep::Edge::polygon(&[p(0., 0.), p(0., 1.), p(4., 0.), p(4., 3.)]).unwrap();
            assert!(Solid::extrude(&outline, V::Z * size).is_err(), "size {size} at {at}: a crossed outline was drawn out");
            let outline = mendy_brep::Edge::polygon(&[p(0., 0.), p(4., 0.), p(4., 3.), p(0., 1.)]).unwrap();
            assert!(Solid::extrude(&outline, V::Z * size).is_ok_and(|s| s.is_valid()), "size {size} at {at}: a plain outline was refused");
        }
    }
}

/// Centre and moments of a block far from the origin, against what they are
/// by hand: about its own centre a block of side `a` has `V a²/12` along
/// each axis and nothing across.
#[test]
fn mass_far_off() {
    for (a, far) in [(1.0, 1e3), (1e-3, 1e5), (10.0, 1e4)] {
        let at = V::new(1.0, -0.3, 0.7) * far;
        let s = Solid::cube(at, at + V::splat(a));
        let (v, _, c, _) = s.mass().unwrap();
        let want = at + V::splat(a / 2.0);
        // The corners themselves can be put no closer than the rounding of
        // numbers as large as `far`.
        let placed = 1e-14 * far;
        assert!((v - a * a * a).abs() <= (1e-9 + 3.0 * placed / a) * a * a * a, "side {a} at {far}: volume {v}");
        assert!(c.distance(want) <= 1e-9 * a + placed, "side {a} at {far}: centre {c}, not {want}");
        let m = s.body().mass();
        for i in 0..3 {
            for j in 0..3 {
                let own = m.second[i][j] - v * c[i] * c[j];
                let by_hand = if i == j { v * a * a / 12.0 } else { 0.0 };
                // (What is left after taking off V c c is known no better than
                // the rounding of V c c itself.)
                let room = 1e-12 * v * c[i].abs().max(a) * c[j].abs().max(a) + (1e-9 + 3.0 * placed / a) * v * a * a;
                assert!((own - by_hand).abs() <= room, "side {a} at {far}: moment {i}{j} {own}, not {by_hand}");
            }
        }
    }
}
