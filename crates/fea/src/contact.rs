//! Bodies that only touch: they press on each other, rub, and come apart.
//! Which places press and which slide is found in turns.

use crate::model::{Free, Joined, Model, flat};
use crate::sparse::{Grids, Matrix, solve};
use glam::{DMat3, DVec3};

/// A place where a body can press on another.
#[derive(Clone, Debug)]
pub struct Touch {
    /// What each node counts in how far they go into each other.
    pub nodes: Vec<(u32, f64)>,
    /// Out of the first body.
    pub up: DVec3,
    pub stiff: f64,
    /// How far apart they are at first.
    pub gap: f64,
    pub friction: f64,
    /// The bodies.
    pub pair: (usize, usize),
}

/// A pull that keeps two sets of faces together: a bolt.
#[derive(Clone, Debug)]
pub struct Bolt {
    /// Under its head and under its nut (or its thread): body, face.
    pub head: Vec<(usize, u32)>,
    pub nut: Vec<(usize, u32)>,
    /// From the head to the nut.
    pub along: DVec3,
    /// How far out from its axis it presses (a point of that), if not on
    /// whole faces.
    pub near: Option<(DVec3, f64)>,
    /// Newtons it is tightened to.
    pub pull: f64,
    /// Newtons for each millimetre it gets longer.
    pub stiff: f64,
}

fn square(d: DVec3) -> DMat3 {
    DMat3::from_cols(d * d.x, d * d.y, d * d.z)
}

impl Model {
    /// The average of how a set of faces moves, by node.
    pub fn middle(&self, faces: &[(usize, u32)], near: Option<(DVec3, DVec3, f64)>) -> Vec<(u32, f64)> {
        let mut of: std::collections::BTreeMap<u32, f64> = Default::default();
        let mut whole = 0.0;
        for limited in [near, None] {
            self.over(&faces.to_vec(), |s, n, at, _, a| {
                if limited.is_some_and(|(o, d, r)| (at - o).cross(d).length() > r) {
                    return;
                }
                whole += a;
                for (i, n) in s.iter().zip(n) {
                    *of.entry(*i).or_default() += a * n;
                }
            });
            if whole > 0.0 {
                break;
            }
        }
        of.into_iter().map(|(i, x)| (i, x / whole.max(1e-300))).collect()
    }
}

/// How stiff they are along each other while nothing slides.
const ALONG: f64 = 0.3;
/// So much of what rubs may still be off at the end.
const STILL: f64 = 0.02;

/// What bodies that touch answer to a steady load. In turns: with what
/// pressed last time pressing now, and where more than friction can bear
/// rubbed, made as much softer along the face.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find(m: &Model, j: &Joined, k: &Matrix, free: &Free, push: &[DVec3], set: &[f64], u: &mut Vec<f64>, tell: &dyn Fn(&str, f64) -> bool) -> Result<(usize, Vec<DVec3>), String> {
    let n = j.nodes.len() * 3;
    let (p, at) = free.first(j);
    // How stiff along the face; None: apart.
    let mut now: Vec<Option<f64>> = m.touches.iter().map(|t| (t.gap <= 1e-9).then_some(if t.friction > 0.0 { ALONG } else { 0.0 })).collect();
    let mut force = vec![DVec3::ZERO; m.touches.len()];
    let mut grids: Option<Grids> = None;
    let (mut turns, mut usual, mut last) = (0, 0, 0);
    // Roughly at first.
    let mut near = 1e-4;
    let few = m.touches.len() / 1000;
    const ROUNDS: usize = 80;
    for round in 0..ROUNDS {
        let say = || tell(&format!("Contact, round {}", round + 1), (round as f64 / 20.0).min(0.95));
        if say() {
            return Err("Stopped.".into());
        }
        let mut a = k.clone();
        let mut f = flat(push);
        for (t, s) in m.touches.iter().zip(&now) {
            let Some(s) = s else { continue };
            let c = (square(t.up) + (DMat3::IDENTITY - square(t.up)) * *s) * t.stiff;
            for (i, x) in &t.nodes {
                let v = t.up * (t.stiff * t.gap * x);
                let i = *i as usize;
                (0..3).for_each(|q| f[3 * i + q] += v[q]);
                for (l, y) in &t.nodes {
                    a.add3(i, *l, c * (x * y));
                }
            }
        }
        let mut y = vec![0.0; n];
        a.times(set, &mut y);
        let mut r: Vec<f64> = f.iter().zip(&y).map(|(f, y)| f - y).collect();
        free.clean(&mut r);
        let own = free.matrix(&a);
        // (What was made for nearly the same matrix does for a while.)
        let new = grids.is_none() || last > usual * 2 + 10;
        if new {
            grids = Some(Grids::new(own.clone(), Some(p.clone()), &at));
        }
        let mut x: Vec<f64> = u.iter().zip(set).map(|(u, s)| u - s).collect();
        free.clean(&mut x);
        let (taken, off) = solve(&|x, y| own.times(x, y), grids.as_ref().unwrap(), &r, &mut x, near, 1500, &|_| say())?;
        turns += taken;
        last = taken;
        if new {
            usual = taken;
        }
        if off > 1e-3 {
            return Err("The contact could not be solved: hold the bodies better, or bond some of them.".into());
        }
        free.clean(&mut x);
        *u = x.iter().zip(set).map(|(x, s)| x + s).collect();
        // What each place does now.
        let (mut changed, mut over, mut whole) = (0, 0.0, 0.0);
        for (i, t) in m.touches.iter().enumerate() {
            let w: DVec3 = t.nodes.iter().map(|(v, c)| DVec3::from_slice(&u[3 * *v as usize..]) * *c).sum();
            let press = t.stiff * (w.dot(t.up) - t.gap);
            let along = w - t.up * w.dot(t.up);
            let next = if press <= 0.0 {
                None
            } else if t.friction <= 0.0 {
                Some(0.0)
            } else {
                // (A step farther than it asks for: it gets there sooner.)
                let to = t.friction * press / (along.length() * t.stiff).max(1e-300);
                Some(match now[i] {
                    Some(s) if s > 0.0 => (s * (to / s).powf(1.4)).min(ALONG),
                    _ => to.min(ALONG),
                })
            };
            // (What was reckoned with, so that it all adds up.)
            force[i] = now[i].map_or(DVec3::ZERO, |s| -t.up * press - along * (t.stiff * s));
            changed += (next.is_some() != now[i].is_some()) as usize;
            if let Some(a) = now[i].filter(|_| press > 0.0) {
                let to = (t.friction * press / (along.length() * t.stiff).max(1e-300)).min(ALONG);
                over += along.length() * t.stiff * (a - to).abs();
                whole += t.friction * press;
            }
            now[i] = next;
        }
        if changed <= few && over <= STILL * whole {
            if near <= 1e-7 {
                return Ok((turns, force));
            }
            near = 1e-7;
        } else if round >= 6 && over > 0.2 * whole {
            // Is one of them on its way?
            for b in 0..m.bodies.len() {
                let of = j.first[b] as usize..j.first[b + 1] as usize;
                let far = of.clone().map(|i| DVec3::from_slice(&u[3 * i..])).sum::<DVec3>().length() / of.len().max(1) as f64;
                if far > 0.1 * m.bodies[b].0.volume().max(0.0).cbrt() {
                    return Err(format!("Body {} slides away: friction alone does not hold it against the loads. Add a fixture or a bolt, or bond it.", b + 1));
                }
            }
        }
    }
    Err("The contact did not settle: the bodies slide off each other, or hardly touch. Try more friction, a bolt, or bond some of them.".into())
}

/// What each pair of bodies presses with, on the first.
pub fn pressed(m: &Model, force: &[DVec3]) -> Vec<((usize, usize), DVec3)> {
    let mut by: std::collections::BTreeMap<(usize, usize), DVec3> = Default::default();
    m.touches.iter().zip(force).for_each(|(t, f)| *by.entry(t.pair).or_default() += *f);
    by.into_iter().collect()
}
