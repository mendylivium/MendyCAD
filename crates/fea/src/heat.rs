//! How warm a solid gets: heat that comes in, goes through and leaves.

use crate::element::{GAUSS, shape, turn};
use crate::mesh::SIDES;
use crate::model::{Faces, Joined, Model};
use crate::sparse::{Grids, Matrix, each, solve};
use glam::DVec3;

/// Watts, degrees Celsius.
#[derive(Clone, Debug)]
pub enum Heat {
    /// Faces that stay this warm.
    Held(Faces, f64),
    /// Watts through the faces together.
    Power(Faces, f64),
    /// W/m2.
    Flux(Faces, f64),
    /// Into the air: W/(m2 K), and how warm that is.
    Air(Faces, f64, f64),
    /// By shining: how black, and how warm the surroundings are.
    Shine(Faces, f64, f64),
    /// Watts made all through a body.
    Inside(usize, f64),
}

/// Bodies that touch: nodes on both sides and how much goes over (W/K).
pub type Bridge = (Vec<(u32, f64)>, f64);

#[derive(Clone, Default)]
pub struct Warmth {
    /// By body, at each node: degrees, and W/m2.
    pub at: Vec<Vec<f64>>,
    pub flow: Vec<Vec<DVec3>>,
    /// What each heat load brings in, in watts.
    pub watts: Vec<f64>,
}

const ZERO: f64 = 273.15;
const SIGMA: f64 = 5.670_374e-14; // W/(mm2 K4)

struct Set {
    held: Vec<Option<f64>>,
    push: Vec<f64>,
}

fn first(j: &Joined, held: &[Option<f64>]) -> Matrix {
    let n = j.nodes.len();
    let mut from: Vec<Option<(u32, u32)>> = vec![None; n];
    let mut corner = vec![u32::MAX; n];
    for t in &j.tets {
        t[..4].iter().for_each(|v| corner[*v as usize] = 0);
        SIDES.iter().enumerate().for_each(|(k, (a, b))| from[t[4 + k] as usize] = Some((t[*a], t[*b])));
    }
    let mut m = 0;
    corner.iter_mut().filter(|c| **c == 0).for_each(|c| { *c = m; m += 1; });
    let lists = (0..n).map(|i| match from[i] {
        _ if corner[i] != u32::MAX => vec![corner[i]],
        Some((a, b)) => { let (a, b) = (corner[a as usize], corner[b as usize]); vec![a.min(b), a.max(b)] }
        None => vec![0],
    }).collect();
    let mut p = Matrix::zeros(m as usize, 1, 1, lists);
    for i in 0..n {
        for q in p.row(i) {
            p.val[q] = if held[i].is_some() { 0.0 } else if corner[i] != u32::MAX { 1.0 } else { 0.5 };
        }
    }
    p
}

/// How warm it is once all has settled; or, with `time` (how long, steps, how
/// warm it begins), after each step.
pub fn warmth(m: &Model, heats: &[Heat], bridges: &[Bridge], time: Option<(f64, usize, f64)>, tell: &dyn Fn(&str, f64) -> bool) -> Result<Vec<Warmth>, String> {
    let j = m.joined();
    let n = j.nodes.len();
    if time.is_none() && !heats.iter().any(|h| matches!(h, Heat::Held(..) | Heat::Air(..) | Heat::Shine(..))) {
        return Err("Nothing takes the heat away: add a temperature or a convection.".into());
    }
    let whole = Model { springs: bridges.iter().map(|b| (b.0.clone(), glam::DMat3::ZERO)).collect(), bodies: vec![], ..Default::default() };
    let mut k = Matrix::zeros(n, 1, 1, whole.pattern(&j));
    let mut store = time.map(|_| k.clone());
    let parts = each(j.tets.len(), |t| {
        let x = j.tets[t].map(|i| j.nodes[i as usize]);
        let q = m.material(j.of[t] as usize);
        let (mut e, mut c) = ([[0.0; 10]; 10], [[0.0; 10]; 10]);
        for g in GAUSS {
            let (d, s) = turn(&x, g);
            let nn = shape(g);
            for a in 0..10 {
                for b in 0..10 {
                    e[a][b] += s[a].dot(s[b]) * q.conductivity * 1e-3 * d / 24.0;
                    // J/K: density in t/mm3 is 1e3 kg/mm3.
                    c[a][b] += nn[a] * nn[b] * q.density * 1e3 * q.heat * d / 24.0;
                }
            }
        }
        (e, c)
    });
    for (t, (e, c)) in j.tets.iter().zip(&parts) {
        for a in 0..10 {
            for b in 0..10 {
                let q = k.find(t[a] as usize, t[b]).unwrap();
                k.val[q] += e[a][b];
                if let Some(s) = &mut store {
                    // (All on the diagonal: no waves. The middles take most.)
                    if a == b {
                        s.val[q] += c[a][a] / c.iter().enumerate().map(|(i, r)| r[i]).sum::<f64>() * c.iter().flatten().sum::<f64>();
                    }
                }
            }
        }
    }
    for (s, w) in bridges {
        for (a, x) in s {
            for (b, y) in s {
                let q = k.find(*a as usize, *b).unwrap();
                k.val[q] += w * x * y;
            }
        }
    }
    let k = k;
    let bare = |faces: &Faces| m.area(faces);
    let shines = heats.iter().any(|h| matches!(h, Heat::Shine(..)));
    let begin = time.map_or(heats.iter().find_map(|h| match h { Heat::Held(_, t) | Heat::Air(_, _, t) | Heat::Shine(_, _, t) => Some(*t), _ => None }).unwrap_or(20.0), |t| t.2);
    let mut now = vec![begin; n];
    let mut out = vec![];
    let steps = time.map_or(1, |t| t.1.max(1));
    for step in 0..steps {
        let was = now.clone();
        for round in 0..if shines { 25 } else { 1 } {
            let mut a = k.clone();
            let mut s = Set { held: vec![None; n], push: vec![0.0; n] };
            for h in heats {
                match h {
                    Heat::Held(f, t) => m.over(f, |i, _, _, _, _| i.iter().for_each(|i| s.held[*i as usize] = Some(*t))),
                    Heat::Power(f, w) => {
                        let area = bare(f);
                        m.over(f, |i, n, _, _, da| (0..6).for_each(|x| s.push[i[x] as usize] += w / area * n[x] * da));
                    }
                    Heat::Flux(f, w) => m.over(f, |i, n, _, _, da| (0..6).for_each(|x| s.push[i[x] as usize] += w * 1e-6 * n[x] * da)),
                    Heat::Air(f, w, t) => m.over(f, |i, n, _, _, da| into(&mut a, &mut s.push, i, n, w * 1e-6 * da, *t)),
                    Heat::Shine(f, e, t) => m.over(f, |i, n, _, _, da| {
                        let here: f64 = (0..6).map(|x| now[i[x] as usize] * n[x]).sum::<f64>() + ZERO;
                        let there = t + ZERO;
                        into(&mut a, &mut s.push, i, n, e * SIGMA * (here * here + there * there) * (here + there) * da, *t);
                    }),
                    Heat::Inside(b, w) => {
                        let v = m.bodies[*b].0.volume();
                        for (t, _) in j.of.iter().enumerate().filter(|x| *x.1 as usize == *b) {
                            let x = j.tets[t].map(|i| j.nodes[i as usize]);
                            for g in GAUSS {
                                let (d, nn) = (turn(&x, g).0 / 24.0, shape(g));
                                (0..10).for_each(|i| s.push[j.tets[t][i] as usize] += w / v * nn[i] * d);
                            }
                        }
                    }
                }
            }
            if let (Some(c), Some((long, ..))) = (&store, time) {
                let dt = long / steps as f64;
                for i in 0..n {
                    let q = c.find(i, i as u32).unwrap();
                    a.val[q] += c.val[q] / dt;
                    s.push[i] += c.val[q] / dt * was[i];
                }
            }
            let set: Vec<f64> = s.held.iter().map(|h| h.unwrap_or(0.0)).collect();
            let mut y = vec![0.0; n];
            a.times(&set, &mut y);
            let r: Vec<f64> = (0..n).map(|i| if s.held[i].is_some() { 0.0 } else { s.push[i] - y[i] }).collect();
            for i in 0..n {
                for q in a.row(i) {
                    let c = a.col[q] as usize;
                    if (s.held[i].is_some() || s.held[c].is_some()) && i != c {
                        a.val[q] = 0.0;
                    }
                }
            }
            let grids = Grids::new(a.clone(), Some(first(&j, &s.held)), &[]);
            let mut x: Vec<f64> = (0..n).map(|i| now[i] - set[i]).map(|x| if x.is_finite() { x } else { 0.0 }).collect();
            (0..n).filter(|i| s.held[*i].is_some()).for_each(|i| x[i] = 0.0);
            let (_, off) = solve(&|x, y| a.times(x, y), &grids, &r, &mut x, 1e-9, 800, &|p| tell("Solving", (step as f64 + p) / steps as f64))?;
            if off > 1e-4 {
                return Err("The temperatures could not be found well enough.".into());
            }
            let next: Vec<f64> = (0..n).map(|i| x[i] + set[i]).collect();
            let change = next.iter().zip(&now).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            now = next;
            if change < 1e-3 && round > 0 {
                break;
            }
        }
        out.push(told(m, &j, heats, &k, &now));
    }
    Ok(out)
}

fn into(a: &mut Matrix, push: &mut [f64], i: [u32; 6], n: [f64; 6], w: f64, t: f64) {
    for x in 0..6 {
        push[i[x] as usize] += w * t * n[x];
        for y in 0..6 {
            let q = a.find(i[x] as usize, i[y]).unwrap();
            a.val[q] += w * n[x] * n[y];
        }
    }
}

fn told(m: &Model, j: &Joined, heats: &[Heat], k: &Matrix, now: &[f64]) -> Warmth {
    let flows = each(j.tets.len(), |t| {
        let v = j.tets[t];
        let x = v.map(|i| j.nodes[i as usize]);
        let k = m.material(j.of[t] as usize).conductivity;
        crate::element::CHECK.map(|at| { let (_, s) = turn(&x, at); -(0..10).map(|i| s[i] * now[v[i] as usize]).sum::<DVec3>() * k * 1e3 })
    });
    let mut flow = vec![(DVec3::ZERO, 0.0f64); j.nodes.len()];
    for (v, f) in j.tets.iter().zip(flows) {
        (0..10).for_each(|i| { let x = &mut flow[v[i] as usize]; x.0 += f[i]; x.1 += 1.0; });
    }
    let mut y = vec![0.0; now.len()];
    k.times(now, &mut y);
    let watts = heats.iter().map(|h| match h {
        Heat::Held(f, _) => {
            let mut on = std::collections::BTreeSet::new();
            m.over(f, |i, _, _, _, _| on.extend(i));
            on.iter().map(|i| y[*i as usize]).sum()
        }
        Heat::Power(_, w) | Heat::Inside(_, w) => *w,
        Heat::Flux(f, w) => w * 1e-6 * m.area(f),
        Heat::Air(f, w, t) => { let mut s = 0.0; m.over(f, |i, n, _, _, da| s += w * 1e-6 * da * (t - (0..6).map(|x| now[i[x] as usize] * n[x]).sum::<f64>())); s }
        Heat::Shine(f, e, t) => { let mut s = 0.0; m.over(f, |i, n, _, _, da| s += e * SIGMA * da * ((t + ZERO).powi(4) - ((0..6).map(|x| now[i[x] as usize] * n[x]).sum::<f64>() + ZERO).powi(4))); s }
    }).collect();
    let cut = |b: usize| j.first[b] as usize..j.first[b + 1] as usize;
    Warmth {
        at: (0..m.bodies.len()).map(|b| now[cut(b)].to_vec()).collect(),
        flow: (0..m.bodies.len()).map(|b| flow[cut(b)].iter().map(|f| f.0 / f.1.max(1.0)).collect()).collect(),
        watts,
    }
}
