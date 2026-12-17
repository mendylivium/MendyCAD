//! Movements that have a formula.

use std::f64::consts::{PI, TAU};

use mendy_document::assembly::*;
use mendy_document::motion::*;
use mendy_document::{DQuat, DVec3};

fn body(t: DVec3, fixed: bool) -> Rigid {
    Rigid { pose: Pose { t, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed }
}

fn tie(a: usize, b: usize, kind: MateKind, ga: Geom, gb: Geom) -> Tie {
    Tie { a: Some(a), b: Some(b), ga, gb, kind, align: true, flip: false, value: 0.0, limit: None, held: None, more: None, misalign: None, teeth: (1.0, 1.0), from: Default::default(), outline: None }
}

fn pin(a: usize, p: DVec3, b: usize, q: DVec3) -> [Tie; 2] {
    let axis = |p| Geom::Cylinder(p, DVec3::Z, 2.0);
    let flat = |p| Geom::Plane(p, DVec3::Z);
    [tie(a, b, MateKind::Concentric, axis(p), axis(q)), tie(a, b, MateKind::Coincident, flat(DVec3::ZERO), flat(DVec3::ZERO))]
}

fn motor(rotary: bool, profile: Profile) -> Motor {
    Motor { id: 1, name: String::new(), rotary, on: MateRef { comp: Some(1), geo: Geo::Origin }, relative: None, reverse: false, profile, start: 0.0, end: None, suppressed: false }
}

fn x(v: f64) -> DVec3 {
    DVec3::new(v, 0.0, 0.0)
}

/// A crank of 20, a rod of 60, and a piston on the x axis.
fn crank(m: Motor, body_of: usize) -> Sim {
    let bodies = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(x(20.0), false), body(x(80.0), false)];
    let mut ties = vec![];
    ties.extend(pin(0, DVec3::ZERO, 1, DVec3::ZERO));
    ties.extend(pin(1, x(20.0), 2, DVec3::ZERO));
    ties.extend(pin(2, x(60.0), 3, DVec3::ZERO));
    ties.push(tie(0, 3, MateKind::Coincident, Geom::Plane(DVec3::ZERO, DVec3::Y), Geom::Plane(DVec3::ZERO, DVec3::Y)));
    let axis = if m.rotary { DVec3::Z } else { DVec3::X };
    let e = Engine::new(&m, body_of, None, (DVec3::ZERO, axis));
    Sim::new(bodies, ties, vec![e], vec![], vec![])
}

#[test]
fn slider_crank() {
    // Both dead centers, several times, from one of them.
    let mut s = crank(motor(true, Profile::Constant { speed: 30.0 }), 1);
    for k in 1..=180 {
        let t = k as f64 / 30.0;
        s.advance(t).unwrap_or_else(|e| panic!("{t} {e:?}"));
        let a = t * PI;
        let want = 20.0 * a.cos() + (3600.0 - (20.0 * a.sin()).powi(2)).sqrt();
        assert!((s.bodies[3].pose.t.x - want).abs() < 1e-6, "{t}: {} {want}", s.bodies[3].pose.t.x);
        assert!(s.bodies[1].pose.dir(DVec3::X).distance(DVec3::new(a.cos(), a.sin(), 0.0)) < 1e-7);
    }
}

/// The piston cannot be pushed farther than the rod reaches.
#[test]
fn stops_where_it_must() {
    let mut s = crank(motor(true, Profile::Constant { speed: 10.0 }), 1);
    s.advance(1.0).unwrap();
    let m = motor(false, Profile::Constant { speed: 10.0 });
    s.engines = vec![Engine::new(&Motor { start: 1.0, ..m }, 3, None, (DVec3::ZERO, DVec3::X))];
    let from = s.bodies[3].pose.t.x;
    assert!(s.advance(10.0).is_err());
    assert!(s.t > 1.0 && s.bodies[3].pose.t.x <= 80.0 + 1e-3, "{from} {} {}", s.t, s.bodies[3].pose.t.x);
}

#[test]
fn gears() {
    let bodies = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(x(45.0), false)];
    let mut ties = vec![];
    ties.extend(pin(0, DVec3::ZERO, 1, DVec3::ZERO));
    ties.extend(pin(0, x(45.0), 2, DVec3::ZERO));
    let axis = Geom::Cylinder(DVec3::ZERO, DVec3::Z, 5.0);
    ties.push(Tie { teeth: (20.0, 70.0), ..tie(1, 2, MateKind::Gear, axis, axis) });
    let e = Engine::new(&motor(true, Profile::Constant { speed: 600.0 }), 1, None, (DVec3::ZERO, DVec3::Z));
    let mut s = Sim::new(bodies, ties, vec![e], vec![], vec![]);
    for k in 1..=90 {
        let t = k as f64 / 30.0;
        s.advance(t).unwrap();
        let a = -TAU * 10.0 * t * 20.0 / 70.0;
        assert!(s.bodies[2].pose.dir(DVec3::X).distance(DVec3::new(a.cos(), a.sin(), 0.0)) < 1e-6, "{t}");
    }
}

/// All four bars in line twice a turn: it must stay a parallelogram.
#[test]
fn parallelogram() {
    let bodies = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(DVec3::new(0.0, 20.0, 0.0), false), body(x(50.0), false)];
    let mut bodies = bodies;
    bodies[1].pose.q = DQuat::from_rotation_z(PI / 2.0);
    bodies[3].pose.q = DQuat::from_rotation_z(PI / 2.0);
    let mut ties = vec![];
    ties.extend(pin(0, DVec3::ZERO, 1, DVec3::ZERO));
    ties.extend(pin(0, x(50.0), 3, DVec3::ZERO));
    ties.extend(pin(1, x(20.0), 2, DVec3::ZERO));
    ties.extend(pin(3, x(20.0), 2, x(50.0)));
    let e = Engine::new(&motor(true, Profile::Constant { speed: 30.0 }), 1, None, (DVec3::ZERO, DVec3::Z));
    let mut s = Sim::new(bodies, ties, vec![e], vec![], vec![]);
    for k in 1..=150 {
        let t = k as f64 / 30.0;
        s.advance(t).unwrap();
        assert!(s.bodies[2].pose.dir(DVec3::X).distance(DVec3::X) < 1e-4, "{t}: {:?}", s.bodies[2].pose);
    }
}

/// A motor on an arm that another motor turns.
#[test]
fn relative_motor_and_a_free_part() {
    let bodies = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(x(30.0), false), body(DVec3::new(0.0, 100.0, 0.0), false)];
    let mut ties = vec![];
    ties.extend(pin(0, DVec3::ZERO, 1, DVec3::ZERO));
    ties.extend(pin(1, x(30.0), 2, DVec3::ZERO));
    let m = motor(true, Profile::Constant { speed: 10.0 });
    let z = (DVec3::ZERO, DVec3::Z);
    let free = Engine::new(&Motor { start: 0.5, end: Some(1.5), ..m.clone() }, 3, None, (x(10.0), DVec3::Z));
    let mut s = Sim::new(bodies, ties, vec![Engine::new(&m, 1, None, z), Engine::new(&Motor { reverse: true, ..m.clone() }, 2, Some(1), z), free], vec![], vec![]);
    s.advance(2.0).unwrap();
    let a: f64 = 120f64.to_radians();
    assert!(s.bodies[1].pose.dir(DVec3::X).distance(DVec3::new(a.cos(), a.sin(), 0.0)) < 1e-6);
    assert!(s.bodies[2].pose.dir(DVec3::X).distance(DVec3::X) < 1e-6);
    // For one second, about an axis that is not its middle.
    assert!(s.bodies[3].pose.point(x(10.0)).distance(DVec3::new(10.0, 100.0, 0.0)) < 1e-6, "{:?}", s.bodies[3].pose);
    let b: f64 = 60f64.to_radians();
    assert!(s.bodies[3].pose.dir(DVec3::X).distance(DVec3::new(b.cos(), b.sin(), 0.0)) < 1e-6);
}

#[test]
fn keys_move_parts_and_mates() {
    let bodies = vec![body(DVec3::ZERO, true), body(DVec3::ZERO, false), body(x(50.0), false)];
    let flat = |n| Geom::Plane(DVec3::ZERO, n);
    let ties = vec![tie(0, 1, MateKind::Coincident, flat(DVec3::Z), flat(DVec3::Z)), tie(0, 1, MateKind::Coincident, flat(DVec3::Y), flat(DVec3::Y)), tie(0, 1, MateKind::Distance, flat(DVec3::X), flat(DVec3::X))];
    let key = |on, t, ease, value| Key { id: 1, on, t, ease, value };
    let values = vec![Track { on: 2, base: Value::Number(0.0), keys: vec![key(Target::Mate(1), 2.0, Ease::Linear, Value::Number(40.0)), key(Target::Mate(1), 3.0, Ease::Snap, Value::Number(10.0))] }];
    let to = Pose { t: DVec3::new(50.0, 80.0, 0.0), q: DQuat::from_rotation_z(1.5) };
    let places = vec![Track { on: 2, base: Value::Pose(Pose { t: x(50.0), q: DQuat::IDENTITY }), keys: vec![key(Target::Place(2), 2.0, Ease::InOut, Value::Pose(to))] }];
    let mut s = Sim::new(bodies, ties, vec![], values, places);
    s.advance(1.0).unwrap();
    assert!((s.bodies[1].pose.t.x.abs() - 20.0).abs() < 1e-6, "{:?}", s.bodies[1].pose);
    assert!(s.bodies[2].pose.t.distance(DVec3::new(50.0, 40.0, 0.0)) < 1e-6, "{:?}", s.bodies[2].pose);
    s.advance(2.0).unwrap();
    assert!((s.bodies[1].pose.t.x.abs() - 40.0).abs() < 1e-6);
    assert!(s.bodies[2].pose.t.distance(to.t) < 1e-6 && s.bodies[2].pose.q.angle_between(to.q) < 1e-6);
    s.advance(2.9).unwrap();
    assert!((s.bodies[1].pose.t.x.abs() - 40.0).abs() < 1e-6);
    s.advance(3.0).unwrap();
    assert!((s.bodies[1].pose.t.x.abs() - 10.0).abs() < 1e-6);
}

#[test]
fn profiles() {
    let p = Profile::Distance { amount: 90.0, start: 1.0, duration: 2.0 };
    assert_eq!([0.0, 2.0, 3.0, 9.0].map(|t| p.at(t, true)), [0.0, 45.0, 90.0, 90.0]);
    let p = Profile::Oscillating { amplitude: 10.0, hz: 0.5, phase: 0.0 };
    assert!((p.at(0.5, false) - 10.0).abs() < 1e-9 && (p.at(1.5, false) + 10.0).abs() < 1e-9);
    for smooth in [true, false] {
        let p = Profile::Table { points: vec![(2.0, 0.0), (0.0, 0.0), (1.0, 8.0)], smooth };
        assert_eq!([-1.0, 1.0, 5.0].map(|t| p.at(t, true)), [0.0, 8.0, 0.0]);
        assert!((p.at(0.5, true) - 4.0).abs() < 1e-9);
    }
}

#[test]
fn view_keys_and_cleaning() {
    let mut s = Study::new(1, "Motion Study 1".into());
    let view = |a: f64| Value::View { target: DVec3::ZERO, rot: DQuat::from_rotation_y(a), scale: 1.0 };
    s.put(1, Target::View, 1.0, view(0.0));
    s.put(2, Target::View, 3.0, view(1.0));
    s.put(3, Target::View, 3.001, view(2.0));
    s.put(4, Target::Look(7), 9.0, Value::Look { color: None, hidden: true });
    assert_eq!((s.keys.len(), s.duration), (3, 9.0));
    let Some(Value::View { rot, .. }) = s.value(Target::View, None, 2.0) else { panic!() };
    assert!(rot.angle_between(DQuat::from_rotation_y(1.0)) < 1e-6);
    assert_eq!(s.value(Target::View, None, 0.0), Some(view(0.0)));
    s.motors.push(motor(true, Profile::Constant { speed: 1.0 }));
    let mut a = Assembly::new("A");
    a.studies.push(s);
    let mut b = Assembly::from_json(&a.to_json()).unwrap();
    assert_eq!(a, b);
    b.clean_studies();
    assert_eq!((b.studies[0].keys.len(), b.studies[0].motors.len()), (2, 0));
}
