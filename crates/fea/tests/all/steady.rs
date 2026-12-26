//! Against what the books say.
use crate::shapes::*;
use glam::DMat3;
use mendy_fea::*;
use std::f64::consts::PI;

pub const STEEL: Material = Material { e: 210_000., nu: 0.3, density: 7.85e-9, expansion: 1.2e-5, conductivity: 50., heat: 460. };

pub fn meshed(s: Shape, size: f64) -> Mesh {
    divide(s, Fineness { size, least: size / 12., off: 0.12 }, 400_000, &|| false).unwrap()
}
pub fn fixed(faces: &[u32]) -> Hold {
    Hold { faces: faces.iter().map(|f| (0, *f)).collect(), frame: Frame::Space(DMat3::IDENTITY), to: [Some(0.); 3] }
}
pub fn roller(faces: &[u32]) -> Hold {
    Hold { faces: faces.iter().map(|f| (0, *f)).collect(), frame: Frame::Normal, to: [Some(0.), None, None] }
}
pub fn model(m: Mesh, holds: Vec<Hold>, loads: Vec<Load>) -> Model {
    Model { bodies: vec![(m, Some(STEEL))], holds, loads, ..Default::default() }
}
pub fn ask(name: &str, m: &Model) -> Answer {
    let t = std::time::Instant::now();
    let a = steady(m, &|_, _| false).unwrap();
    println!("{name}: {} nodes, {} turns, {:?}, error {:.3}", m.bodies[0].0.nodes.len(), a.turns, t.elapsed(), a.error);
    let back: DVec3 = a.reactions.iter().sum();
    assert!((back + a.pushed).length() < 1e-3 * (1. + a.pushed.length()), "{name}: {back} against {}", a.pushed);
    a
}
pub fn near(name: &str, a: f64, b: f64, by: f64) {
    println!("  {name}: {a:.6} against {b:.6} ({:+.2} %)", (a / b - 1.) * 100.);
    assert!((a / b - 1.).abs() < by, "{name}");
}

#[test] fn a_bar_is_pulled() {
    // Square at every place, so exact.
    let m = model(meshed(block(v(0., 0., 0.), v(50., 10., 10.)), 5.), vec![roller(&[0, 2, 4])], vec![Load::Force(vec![(0, 1)], v(1000., 0., 0.))]);
    let a = ask("bar", &m);
    let most = a.moves[0].iter().map(|u| u.x).fold(0., f64::max);
    near("stretch", most, 1000. * 50. / (210_000. * 100.), 1e-6);
    a.stress[0].iter().for_each(|s| assert!((s[0] - 10.).abs() < 1e-4 && (mises(s) - 10.).abs() < 1e-4));
}

#[test] fn a_beam_bends() {
    let (l, b, h, f) = (200., 10., 20., 500.);
    let m = model(meshed(block(v(0., 0., 0.), v(l, b, h)), 6.), vec![fixed(&[0])], vec![Load::Force(vec![(0, 1)], v(0., 0., -f))]);
    let a = ask("beam", &m);
    let i = b * h * h * h / 12.;
    let g = 210_000. / 2.6;
    near("bend", -a.moves[0].iter().map(|u| u.z).fold(0., f64::min), f * l * l * l / (3. * 210_000. * i) + 1.2 * f * l / (g * b * h), 0.01);
    // Its stress half way, on top.
    let (n, s) = m.bodies[0].0.nodes.iter().zip(&a.stress[0]).min_by(|x, y| x.0.distance(v(l / 2., 5., h)).total_cmp(&y.0.distance(v(l / 2., 5., h)))).unwrap();
    near("stress", s[0], f * (l - n.x) * (n.z - h / 2.) / i, 0.03);
}

#[test] fn a_hole_in_a_plate() {
    // Pulled along x; three times at the side of the hole (a little more in
    // a plate of this width: Heywood).
    let m = model(meshed(quarter(100., 10., 5., 48), 14.), vec![roller(&[0, 2, 4])], vec![Load::Force(vec![(0, 1)], v(100. * 100. * 5., 0., 0.))]);
    let a = ask("hole", &m);
    let d: f64 = 0.1;
    near("peak", a.stress[0].iter().map(|s| principal(s)[0]).fold(0., f64::max), 100. * (2. + (1. - d).powi(3)) / (1. - d), 0.05);
}

#[test] fn a_thick_pipe_under_pressure() {
    let (r, o, p) = (10., 20., 50.);
    let m = model(meshed(pipe(15., o, r, 96), 5.), vec![roller(&[0, 1]), Hold { faces: vec![(0, 2)], frame: Frame::Axis(v(0., 0., 0.), v(1., 0., 0.)), to: [None, Some(0.), None] }], vec![Load::Pressure(vec![(0, 3)], p)]);
    let a = ask("pipe", &m);
    let k = p * r * r / (o * o - r * r);
    let hoop = m.bodies[0].0.nodes.iter().zip(&a.stress[0]).filter(|x| (x.0.y.hypot(x.0.z) - r).abs() < 0.05).map(|x| principal(x.1)[0]);
    let (n, s) = hoop.fold((0., 0.), |a, h| (a.0 + 1., a.1 + h));
    near("hoop", s / n, k * (1. + o * o / (r * r)), 0.03);
}

#[test] fn a_shaft_is_twisted() {
    let (l, r, t) = (80., 8., 20_000.);
    let m = model(meshed(pipe(l, r, 0., 96), 4.), vec![fixed(&[0])], vec![Load::Torque(vec![(0, 1)], v(0., 0., 0.), v(1., 0., 0.), t)]);
    let a = ask("shaft", &m);
    let j = PI * r.powi(4) / 2.;
    let g = 210_000. / 2.6;
    let turn = m.bodies[0].0.nodes.iter().zip(&a.moves[0]).filter(|x| x.0.x > l - 1e-6 && x.0.y.hypot(x.0.z) > 0.9 * r).map(|(p, u)| (p.y * u.z - p.z * u.y) / (p.y * p.y + p.z * p.z)).fold((0., 0.), |a, x| (a.0 + 1., a.1 + x));
    near("turn", turn.1 / turn.0, t * l / (g * j), 0.01);
}

#[test] fn its_own_weight_spin_and_warmth() {
    // Hanging: the top bears all of it.
    let m = model(meshed(block(v(0., 0., 0.), v(100., 10., 10.)), 5.), vec![roller(&[1, 2, 4])], vec![Load::Gravity(v(-9806.65, 0., 0.))]);
    let a = ask("weight", &m);
    near("pull", a.pushed.x, -7.85e-9 * 10_000. * 9806.65, 1e-9);
    near("down", -a.moves[0].iter().map(|u| u.x).fold(0., f64::min), 7.85e-9 * 9806.65 * 100. * 100. / 2. / 210_000., 0.01);
    let m = model(m.bodies[0].0.clone(), vec![roller(&[0, 2, 4])], vec![Load::Spin(v(0., 0., 0.), v(0., 0., 1.), 100., 0.)]);
    let a = ask("spin", &m);
    near("out", a.moves[0].iter().map(|u| u.x).fold(0., f64::max), 7.85e-9 * 1e4 * 1e6 / 3. / 210_000., 0.02);
    // Warm and free: no stress; warm and held: a lot.
    let n = m.bodies[0].0.nodes.len();
    let m = model(m.bodies[0].0.clone(), vec![roller(&[0, 2, 4])], vec![Load::Warm(0, vec![50.; n])]);
    let a = ask("warm", &m);
    near("longer", a.moves[0].iter().map(|u| u.x).fold(0., f64::max), 1.2e-5 * 50. * 100., 1e-6);
    assert!(a.stress[0].iter().all(|s| mises(s) < 1e-3));
    let m = Model { holds: vec![roller(&[0, 1, 2, 4])], ..m };
    near("held", -ask("warm", &m).stress[0][0][0], 1.2e-5 * 50. * 210_000., 1e-6);
}

#[test] fn what_is_not_held_is_told() {
    let mesh = meshed(block(v(0., 0., 0.), v(20., 10., 10.)), 5.);
    let push = || vec![Load::Force(vec![(0, 1)], v(1., 0., 0.))];
    for (h, says) in [(vec![], "not held"), (vec![roller(&[0, 2])], "slide along Z"), (vec![roller(&[0])], "can still")] {
        let e = steady(&model(mesh.clone(), h, push()), &|_, _| false).err().unwrap();
        println!("{e}");
        assert!(e.contains(says), "{e}");
    }
}

#[test] fn a_large_one_is_fast() {
    let m = model(meshed(block(v(0., 0., 0.), v(200., 100., 20.)), 8.), vec![fixed(&[0])], vec![Load::Force(vec![(0, 1)], v(0., 0., -100.))]);
    let a = ask("large", &m);
    assert!(a.turns < 60, "{}", a.turns);
}

#[test] fn two_bars_as_one() {
    // One of steel, one of aluminium, with meshes that do not fit.
    let alu = Material { e: 70_000., ..STEEL };
    let mut m = Model { bodies: vec![(meshed(block(v(0., 0., 0.), v(50., 10., 10.)), 5.), Some(STEEL)), (meshed(block(v(50., 0., 0.), v(100., 10., 10.)), 3.7), Some(alu))], holds: vec![roller(&[0, 2, 4])], loads: vec![Load::Force(vec![(1, 1)], v(1000., 0., 0.))], ..Default::default() };
    assert_eq!(m.bond(1e-3), vec![(0, 1)]);
    let a = ask("bonded", &m);
    let end = m.bodies[1].0.nodes.iter().zip(&a.moves[1]).filter(|x| x.0.x > 99.99).map(|x| x.1.x).fold((0., 0.), |a, x| (a.0 + 1., a.1 + x));
    near("both", end.1 / end.0, 10. * 50. / 210_000. + 10. * 50. / 70_000., 0.01);
}
