//! Bodies that only touch, and bolts.
use crate::shapes::*;
use crate::steady::{STEEL, ask, meshed, near};
use glam::DMat3;
use mendy_fea::*;

/// One block fixed below, another above it (a gap between), meshed unlike.
fn two(gap: f64) -> Model {
    Model {
        bodies: vec![(meshed(block(v(0., 0., 0.), v(20., 20., 10.)), 4.), Some(STEEL)), (meshed(block(v(0., 0., 10. + gap), v(20., 20., 20. + gap)), 3.3), Some(STEEL))],
        holds: vec![Hold { faces: vec![(0, 4)], frame: Frame::Space(DMat3::IDENTITY), to: [Some(0.); 3] }],
        ..Default::default()
    }
}

fn top(a: &Answer) -> f64 {
    a.moves[1].iter().map(|u| u.z).fold(0., f64::min)
}

#[test] fn one_presses_on_the_other() {
    for (gap, friction) in [(0., 0.), (0., 0.3), (0.02, 0.)] {
        let mut m = two(gap);
        assert_eq!(m.touch(0.1, friction, &|_, _| true), vec![(0, 1)]);
        m.loads = vec![Load::Force(vec![(1, 5)], v(0., 0., -8000.))];
        let a = ask(&format!("gap {gap} friction {friction}"), &m);
        near("through", a.contacts.iter().map(|c| c.1.z.abs()).sum(), 8000., 0.01);
        // 20 MPa over 20 mm, the lowest part held from going wide.
        near("lower", -top(&a) - gap, 20. * 20. / 210_000., 0.06);
    }
}

#[test] fn they_come_apart() {
    let mut m = two(0.);
    m.touch(0.1, 0.3, &|_, _| true);
    m.loads = vec![Load::Force(vec![(1, 5)], v(0., 0., 500.))];
    let e = steady(&m, &|_, _| false).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(e.contains("Body 2 comes loose") || e.contains("not settle"));
}

/// The user's part: the body whose name is told is the one that is loose.
#[test] fn the_loose_body_is_named() {
    let mut m = two(0.2);
    m.holds[0].faces = vec![(1, 5)];
    m.names = vec!["Cut-Extrude3".into(), "Cut-Extrude6".into()];
    let e = steady(&m, &|_, _| false).err().unwrap();
    assert!(e.starts_with("Cut-Extrude3 is not held anywhere") && e.contains("not joined"), "{e}");
    let e = lighten(&m, &Lighten { keep: 0.5, still: vec![], thick: 0., alike: vec![], turns: 4 }, &|_, _| false).err().unwrap();
    assert!(e.starts_with("Cut-Extrude3 is not held anywhere"), "{e}");
}

#[test] fn rubbing_holds_until_it_slides() {
    for (part, holds) in [(0.2, true), (0.4, false)] {
        let mut m = two(0.);
        m.touch(0.1, 0.3, &|_, _| true);
        // (Low down, so that it does not tip.)
        m.loads = vec![Load::Pressure(vec![(1, 5)], 20.), Load::Remote(vec![(1, 5)], v(10., 10., 10.), v(8000. * part, 0., 0.), v(0., 0., 0.))];
        let t = std::time::Instant::now();
        let a = steady(&m, &|_, _| false);
        println!("{part}: {:?} {:?}", a.as_ref().map(|a| (a.turns, a.contacts.clone())).map_err(|e| e.clone()), t.elapsed());
        assert_eq!(a.is_ok(), holds);
        if let Ok(a) = a {
            near("sideways", a.contacts.iter().map(|c| c.1.x.abs()).sum(), 8000. * part, 0.01);
        }
    }
}

#[test] fn a_bolt_keeps_them_together() {
    let mut m = two(0.);
    m.touch(0.1, 0.2, &|_, _| true);
    m.bolts = vec![Bolt { head: vec![(1, 5)], nut: vec![(0, 4)], along: v(0., 0., -1.), near: Some((v(10., 10., 0.), 5.)), pull: 5000., stiff: 210_000. * 28. / 20. }];
    // Held by its side, so that the nut's face can move.
    m.holds[0].faces = vec![(0, 0)];
    let a = steady(&m, &|_, _| false).unwrap();
    println!("tight {:?} {:?}", a.bolts, a.contacts);
    near("tightened", a.bolts[0].0, 5000., 0.001);
    near("clamped", a.contacts.iter().map(|c| c.1.z.abs()).sum(), 5000., 0.02);
    m.loads = vec![Load::Force(vec![(1, 1)], v(0., 0., 2000.))];
    let a = steady(&m, &|_, _| false).unwrap();
    println!("pulled {:?} {:?}", a.bolts, a.contacts);
    assert!(a.bolts[0].0 > 5000. && a.bolts[0].0 < 6900., "it takes some of it");
    near("the rest", a.bolts[0].0 - a.contacts.iter().map(|c| c.1.z.abs()).sum::<f64>(), 2000., 0.02);
}
