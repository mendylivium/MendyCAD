//! A part that falls on a hard floor: step by step through the moment in
//! which it hits it, as short as a sound needs to cross the smallest piece.

use crate::mesh::Mesh;
use crate::model::{Joined, Model, Six, deep, flat, mises, stresses};
use crate::sparse::{Matrix, dot, each, pieces};
use glam::DVec3;

pub struct Fall {
    /// Away from the floor, which lies where the part is lowest.
    pub up: DVec3,
    /// How fast it comes down, mm/s.
    pub speed: f64,
    /// Pulls it on, mm/s2.
    pub gravity: f64,
    /// Steps at most.
    pub most: usize,
}

#[derive(Default)]
pub struct Fallen {
    /// When, and what the floor pushes with.
    pub push: Vec<(f64, f64)>,
    /// The moment of the highest stress: when, how it is bent (without the
    /// way it went as a whole) and what it bears then.
    pub at: f64,
    pub moves: Vec<Vec<DVec3>>,
    pub stress: Vec<Vec<Six>>,
    /// The most each node bore in all that time (von Mises).
    pub worst: Vec<Vec<f64>>,
    /// How long it touched the floor; None: longer than was looked at.
    pub touched: Option<f64>,
    /// How fast it goes up again.
    pub back: f64,
    pub steps: usize,
}

/// How fast something falls after a height.
pub fn speed_after(height: f64, gravity: f64) -> f64 {
    (2.0 * gravity * height).max(0.0).sqrt()
}

/// The mass of every node (all of it on the nodes, none negative).
fn masses(m: &Model, j: &Joined) -> Vec<f64> {
    let mut out = vec![0.0; j.nodes.len()];
    for (t, b) in j.tets.iter().zip(&j.of) {
        let x = t.map(|i| j.nodes[i as usize]);
        let w: f64 = crate::element::GAUSS.iter().map(|g| crate::element::turn(&x, *g).0 / 24.0).sum::<f64>() * m.material(*b as usize).density;
        t.iter().enumerate().for_each(|(i, v)| out[*v as usize] += w * if i < 4 { 1.0 / 36.0 } else { 4.0 / 27.0 });
    }
    out
}

/// The masses with a little added where they make the steps too short, and
/// how long the steps may be.
fn step(k: &Matrix, mass: &mut [f64]) -> f64 {
    // No shape can swing faster than the strongest row says.
    let row: Vec<f64> = each(k.rows, |i| {
        let mut s = [0.0f64; 3];
        for q in k.row(i) {
            let b = k.block(q);
            (0..9).for_each(|e| s[e / 3] += b[e].abs());
        }
        s[0].max(s[1]).max(s[2])
    });
    let whole: f64 = mass.iter().sum();
    let mut fast: Vec<f64> = row.iter().zip(&*mass).map(|(k, m)| k / m).collect();
    fast.sort_by(|a, b| b.total_cmp(a));
    let more = |g: f64| row.iter().zip(&*mass).map(|(k, m)| (k / g - m).max(0.0)).sum::<f64>();
    // At most one part in a hundred more.
    let (mut lo, mut hi) = (fast[fast.len() / 2], fast[0]);
    for _ in 0..40 {
        let g = (lo * hi).sqrt();
        if more(g) > 0.01 * whole { lo = g } else { hi = g }
    }
    mass.iter_mut().zip(&row).for_each(|(m, k)| *m = m.max(k / hi));
    // The fastest one there really is.
    let n = mass.len() * 3;
    let mut x: Vec<f64> = (0..n).map(|i| ((i * 7919 + 13) % 1009) as f64 / 1009.0 - 0.5).collect();
    let mut y = vec![0.0; n];
    let mut most = 0.0;
    for _ in 0..40 {
        let l = dot(&x, &x).sqrt();
        x.iter_mut().for_each(|v| *v /= l);
        k.times(&x, &mut y);
        pieces(&mut y, 3, |i, v| v.iter_mut().for_each(|v| *v /= mass[i]));
        most = dot(&x, &y).max(dot(&y, &y).sqrt());
        std::mem::swap(&mut x, &mut y);
    }
    // (Found from below, and the damping takes some.)
    2.0 / (most * 1.1).min(hi).sqrt() * 0.72
}

/// Let it fall. `tell`: how far it is; true stops it.
pub fn fall(m: &Model, how: &Fall, tell: &dyn Fn(&str, f64) -> bool) -> Result<Fallen, String> {
    let j = m.joined();
    let up = how.up.normalize_or(DVec3::Z);
    if tell("Assembling", 0.0) {
        return Err("Stopped.".into());
    }
    let k = m.stiffness(&j, None);
    let mut mass = masses(m, &j);
    let dt = step(&k, &mut mass);
    let n = j.nodes.len();
    let floor = j.nodes.iter().map(|p| p.dot(up)).fold(f64::MAX, f64::min);
    let over: Vec<f64> = j.nodes.iter().map(|p| p.dot(up) - floor).collect();
    let whole: f64 = mass.iter().sum();
    let size = j.nodes.iter().copied().fold(DVec3::MIN, DVec3::max).distance(j.nodes.iter().copied().fold(DVec3::MAX, DVec3::min));
    let sound = (0..m.bodies.len()).map(|b| m.material(b)).map(|m| (m.e / m.density).sqrt()).fold(f64::MAX, f64::min);
    let cross = size / sound;
    let look = ((cross / 10.0 / dt) as usize).max(1);
    // Softer parts stay on the floor for longer than a sound's way.
    let last = how.most.max(look * 20);
    let away = ((cross * 4.0 / dt) as usize).max(20);
    let mut u = vec![0.0; n * 3];
    let mut v = flat(&vec![-up * how.speed; n]);
    let mut w = vec![0.0; n * 3];
    let mut f = vec![0.0; n * 3];
    let mut out = Fallen::default();
    let mut worst = vec![0.0f64; n];
    let mut best = 0.0;
    let (mut sum, mut free, mut end) = (0.0, 0usize, 0.0);
    // (Enough for the ripples behind a wave, which are of the mesh only.)
    let keep = 0.3 * dt;
    let mut steps = 0;
    let mut touched = false;
    for s in 1..=last {
        steps = s;
        pieces(&mut w, 3, |i, x| (0..3).for_each(|c| x[c] = u[3 * i + c] + keep * v[3 * i + c]));
        k.times(&w, &mut f);
        let g = up * -how.gravity;
        pieces(&mut v, 3, |i, x| (0..3).for_each(|c| x[c] += dt * (g[c] - f[3 * i + c] / mass[i])));
        let mut push = 0.0;
        for i in 0..n {
            // Nothing goes through the floor.
            let to = over[i] + (DVec3::from_slice(&u[3 * i..]) + DVec3::from_slice(&v[3 * i..]) * dt).dot(up);
            if to < 0.0 {
                push += mass[i] * -to / (dt * dt);
                (0..3).for_each(|c| v[3 * i + c] -= up[c] * to / dt);
            }
        }
        pieces(&mut u, 3, |i, x| (0..3).for_each(|c| x[c] += dt * v[3 * i + c]));
        sum += push;
        if push > 0.0 {
            free = 0;
            end = s as f64 * dt;
            touched = true;
        } else {
            free += 1;
        }
        if s % look == 0 {
            let now = s as f64 * dt;
            out.push.push((now, sum / look as f64));
            sum = 0.0;
            let d = deep(&u);
            if d.iter().any(|d| !d.is_finite()) {
                return Err("The fall could not be followed: the mesh has pieces that are too thin.".into());
            }
            let (st, _) = stresses(m, &j, &d, None);
            let ms: Vec<f64> = st.iter().map(mises).collect();
            worst.iter_mut().zip(&ms).for_each(|(w, m)| *w = w.max(*m));
            let top = ms.iter().copied().fold(0.0, f64::max);
            if top > best {
                best = top;
                out.at = now;
                let mean = d.iter().zip(&mass).map(|(d, m)| *d * *m).sum::<DVec3>() / whole;
                let cut = |b: usize| j.first[b] as usize..j.first[b + 1] as usize;
                out.moves = (0..m.bodies.len()).map(|b| d[cut(b)].iter().map(|d| *d - mean).collect()).collect();
                out.stress = (0..m.bodies.len()).map(|b| st[cut(b)].to_vec()).collect();
            }
            if touched && free > away {
                break;
            }
            if tell("Falling", s as f64 / last as f64) {
                return Err("Stopped.".into());
            }
        }
    }
    out.touched = (free > away).then_some(end);
    out.back = deep(&v).iter().zip(&mass).map(|(v, m)| v.dot(up) * m).sum::<f64>() / whole;
    out.steps = steps;
    out.worst = (0..m.bodies.len()).map(|b| worst[j.first[b] as usize..j.first[b + 1] as usize].to_vec()).collect();
    Ok(out)
}

/// How many steps a mesh can be given in about a minute or two.
pub fn steps_for(meshes: &[Mesh]) -> usize {
    let n: usize = meshes.iter().map(|m| m.nodes.len()).sum();
    (600_000_000 / n.max(1)).clamp(2_000, 60_000)
}
