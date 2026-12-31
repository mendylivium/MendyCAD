//! Sketch relations, tried in many made-up sketches: what is accepted holds,
//! what is refused could not have been, and what is shown as defined does
//! not move.

use bevy::math::DVec2;
use mendy_document::sketch::*;

use crate::sketch_mode::{add_checked, available_relations};
use crate::state::Sel;

/// The same numbers every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / ((1u64 << 31) as f64)
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
    fn place(&mut self) -> DVec2 {
        DVec2::new(self.next() * 100.0 - 50.0, self.next() * 100.0 - 50.0)
    }
}

/// A few lines (some end to end), circles, arcs and points.
fn made_up(d: &mut Dice) -> Sketch {
    let mut s = Sketch::new();
    let mut last = None;
    for _ in 0..3 + d.below(3) {
        let at = d.place();
        match d.below(6) {
            0..3 => {
                let a = match last {
                    Some(p) if d.below(2) == 0 => p,
                    _ => s.add_point(at),
                };
                let to = s.p(a) + DVec2::from_angle(d.next() * 6.28) * (10.0 + 30.0 * d.next());
                let b = s.add_point(to);
                let l = s.add_line(a, b, d.below(4) == 0);
                // Now and then one that is held, as an edge of the model is.
                if d.below(6) == 0 && a + 1 == b {
                    (s.points[a].fixed, s.points[b].fixed) = (true, true);
                }
                let _ = l;
                last = Some(b);
            }
            3 => {
                let center = s.add_point(at);
                s.add_entity(EntityKind::Circle { center, radius: 4.0 + 15.0 * d.next() }, false);
            }
            4 => {
                let r = 5.0 + 15.0 * d.next();
                let t = d.next() * 6.28;
                let center = s.add_point(at);
                let start = s.add_point(at + DVec2::from_angle(t) * r);
                let end = s.add_point(at + DVec2::from_angle(t + 0.6 + 3.0 * d.next()) * r);
                s.add_entity(EntityKind::Arc { center, start, end }, false);
                last = Some(end);
            }
            _ => {
                let p = s.add_point(at);
                s.add_entity(EntityKind::Point { p }, false);
            }
        }
    }
    s.solve();
    s
}

fn picked(s: &Sketch, d: &mut Dice) -> Vec<Sel> {
    let ents: Vec<usize> = s.live_entities().map(|x| x.0).collect();
    let mut sel = vec![];
    for _ in 0..1 + d.below(3) {
        let e = ents[d.below(ents.len())];
        let x = if d.below(3) == 0 {
            let p = s.entity_points(e);
            Sel::SkPoint(if d.below(8) == 0 { ORIGIN } else { p[d.below(p.len())] })
        } else {
            Sel::SkEntity(e)
        };
        if !sel.contains(&x) {
            sel.push(x);
        }
    }
    sel
}

fn places(s: &Sketch) -> Vec<DVec2> {
    s.points.iter().map(|p| p.pos).collect()
}

fn sizes(s: &Sketch) -> Vec<f64> {
    s.live_entities().filter_map(|(e, _)| s.line_points(e).map(|(a, b)| s.p(a).distance(s.p(b))).or_else(|| s.radius(e))).collect()
}

fn told(s: &Sketch) -> String {
    let have: Vec<_> = s.live_constraints().map(|x| x.1.kind.clone()).collect();
    let points: Vec<_> = s.points.iter().map(|p| ((p.pos.x * 1e3).round() / 1e3, (p.pos.y * 1e3).round() / 1e3, p.fixed)).collect();
    let kinds: Vec<_> = s.live_entities().map(|(e, x)| format!("{e} {:?}", x.kind)).collect();
    format!("{have:?}; points {points:?}, entities {kinds:?}")
}

/// Points shown as defined stay under the mouse, the others can be moved.
fn check_colors(s: &Sketch, why: &str, wrong: &mut Vec<String>, stuck: &mut Vec<String>) {
    for p in 1..s.points.len() {
        let mut far: f64 = 0.0;
        let mut jumped = false;
        for by in [DVec2::X, DVec2::Y, DVec2::ONE, DVec2::new(1.0, -1.0)] {
            for sign in [0.02, -0.02] {
                let mut t = s.clone();
                t.solve_with_drag(&[(p, s.p(p) + by * sign)]);
                far = far.max(t.p(p).distance(s.p(p)));
                // (Where points lie on each other a sketch can flip over.)
                jumped |= places(&t).iter().zip(places(s)).any(|(a, b)| a.distance(b) > 1.0);
            }
        }
        let defined = s.report.point_defined[p];
        // A little: near the end of its way a point may give by a square.
        if defined && far > 2e-3 && !jumped {
            wrong.push(format!("{why}: point {p} is shown defined and moves {far:.4}; {}", told(s)));
        } else if !defined && far < 1e-5 {
            // (Free at first sight only: some sketches are, at one place.)
            stuck.push(format!("{why}: point {p} is shown free and does not move; {}", told(s)));
        }
    }
}

/// Whether the relation could be met after all, started from elsewhere.
fn could_be(before: &Sketch, c: &Constraint, d: &mut Dice) -> bool {
    (0..12).any(|k| {
        let mut t = before.clone();
        t.add_constraint(c.clone(), DVec2::ZERO);
        for p in t.points.iter_mut().filter(|p| !p.fixed).skip(1) {
            p.pos += (d.place()) * 0.1 * k as f64;
        }
        t.solve() && sizes(&t).iter().all(|l| *l > 0.5)
    })
}

#[test]
fn relations_in_made_up_sketches() {
    let cases: usize = std::env::var("MENDY_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let mut wrong: Vec<String> = vec![];
    let mut stuck: Vec<String> = vec![];
    let (mut yes, mut no, mut missed) = (0, 0, 0);
    for case in 0..cases {
        let mut d = Dice(7919 * case as u64 + 13);
        let mut s = made_up(&mut d);
        for step in 0..8 {
            let sel = picked(&s, &mut d);
            let rels = available_relations(&s, &sel);
            if rels.is_empty() {
                continue;
            }
            let (name, cs) = rels[d.below(rels.len())].clone();
            let before = s.clone();
            let why = format!("case {case} step {step} {name} {cs:?}");
            let mut ok = true;
            for c in &cs {
                let was = s.clone();
                if add_checked(&mut s, c.clone()) {
                    continue;
                }
                ok = false;
                if places(&was).iter().zip(places(&s)).any(|(a, b)| a.distance(b) > 1e-9) || was.constraints.len() != s.constraints.len() {
                    wrong.push(format!("{why}: refused, and the sketch changed"));
                }
                if could_be(&was, c, &mut d) {
                    missed += 1;
                    println!("{why}: refused, though it can be; there are {}", told(&was));
                }
                break;
            }
            if !ok {
                no += 1;
                s = before;
                continue;
            }
            yes += 1;
            if s.state() == DefinitionState::OverDefined || !s.report.bad_constraints.is_empty() {
                wrong.push(format!("{why}: accepted, and over defined"));
            }
            if let Some(small) = sizes(&s).into_iter().find(|l| *l < 1e-3) {
                wrong.push(format!("{why}: something shrank to {small:.1e}"));
            }
            let far = places(&s).iter().fold(0.0f64, |m, p| m.max(p.length()));
            if far > 2000.0 {
                wrong.push(format!("{why}: thrown {far:.0} away"));
            }
            // Solved again, nothing moves.
            let at = places(&s);
            s.solve();
            if at.iter().zip(places(&s)).any(|(a, b)| a.distance(b) > 1e-6) {
                wrong.push(format!("{why}: moves when solved again"));
            }
            check_colors(&s, &why, &mut wrong, &mut stuck);
            // Taken away again: nothing jumps, and nothing is held more.
            let id = s.constraints.len() - 1;
            let mut t = s.clone();
            t.delete_constraint(id);
            t.solve();
            if t.report.dof < s.report.dof || t.state() == DefinitionState::OverDefined {
                wrong.push(format!("{why}: deleted, and {} free became {}", s.report.dof, t.report.dof));
            }
        }
    }
    println!("{yes} accepted, {no} refused, {missed} of them could be, {} wrong", wrong.len());
    wrong.iter().chain(&stuck).take(60).for_each(|w| println!("  {w}"));
    assert!(wrong.is_empty(), "{} wrong", wrong.len());
    // A few can only be met from far off.
    assert!(stuck.len() * 500 <= yes, "{} shown free that are not", stuck.len());
    assert!(missed * 100 <= no, "{missed} of {no} refused for nothing");
}

/// The simple cases, by name: each is accepted, and nothing shrinks.
#[test]
fn plain_relations_are_accepted() {
    let v = DVec2::new;
    let long = |s: &Sketch, l: usize| s.line_points(l).map(|(a, b)| s.p(a).distance(s.p(b))).unwrap();
    let two = |a: [f64; 4], b: [f64; 4]| {
        let mut s = Sketch::new();
        let l = [a, b].map(|[ax, ay, bx, by]| {
            let (p, q) = (s.add_point(v(ax, ay)), s.add_point(v(bx, by)));
            s.add_line(p, q, false)
        });
        (s, l)
    };
    let level = [0.0, 10.0, 40.0, 10.0];
    let below = [5.0, -10.0, 45.0, -10.0];
    let slant = [-20.0, 5.0, 10.0, 30.0];
    // Straight across: from lying to standing, and square to its parallel.
    let (mut s, [l, _]) = two(level, below);
    assert!(add_checked(&mut s, Constraint::Vertical(l)));
    assert!(s.line_dir(l).unwrap().x.abs() < 1e-6 && long(&s, l) > 20.0, "{}", long(&s, l));
    let (mut s, [l, m]) = two(level, below);
    assert!(add_checked(&mut s, Constraint::Perpendicular(l, m)));
    assert!(s.line_dir(l).unwrap().dot(s.line_dir(m).unwrap()).abs() < 1e-6 && long(&s, l) > 20.0 && long(&s, m) > 20.0);
    // What follows from the others may be said too, in any order.
    let (mut s, [l, m]) = two(level, slant);
    for c in [Constraint::Horizontal(l), Constraint::Horizontal(m), Constraint::Parallel(l, m), Constraint::Equal(l, m), Constraint::Equal(m, l)] {
        assert!(add_checked(&mut s, c.clone()), "{c:?}");
        assert_ne!(s.state(), DefinitionState::OverDefined);
    }
    // What contradicts them may not, and nothing is changed by trying.
    let at = places(&s);
    assert!(!add_checked(&mut s, Constraint::Perpendicular(l, m)));
    assert!(!add_checked(&mut s, Constraint::Vertical(l)));
    assert_eq!(at, places(&s));
    // Two sides of a rectangle about a centerline, and round ones that are
    // equal already on one place.
    let (mut s, [l, m]) = two([-20.0, 0.0, -22.0, 30.0], [21.0, 1.0, 20.0, 33.0]);
    let (a, b) = (s.add_point(v(0.0, -10.0)), s.add_point(v(0.0, 40.0)));
    let axis = s.add_line(a, b, true);
    for c in [Constraint::Vertical(l), Constraint::Vertical(m), Constraint::Vertical(axis)] {
        assert!(add_checked(&mut s, c));
    }
    let sel = [l, m, axis].map(Sel::SkEntity);
    for (name, cs) in available_relations(&s, &sel) {
        if name == "Symmetric" || name == "Parallel" || name == "Equal" {
            assert!(cs.into_iter().all(|c| add_checked(&mut s, c)), "{name}");
        }
    }
    assert!((s.p(s.line_points(l).unwrap().0).x + s.p(s.line_points(m).unwrap().0).x - 2.0 * s.p(a).x).abs() < 1e-6);
}
