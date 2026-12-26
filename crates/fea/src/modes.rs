//! The shapes a solid has of its own: those it shakes in, and those in
//! which it gives way sideways under a load.

use crate::element::{shape, turn};
use crate::model::{Free, Joined, Load, Model, deep, inner, steady};
use crate::sparse::{Grids, Matrix, dot, each, pieces};
use glam::DVec3;

/// How often a second (or by how much the load may grow), and the shape by
/// body, its largest move 1.
pub struct Mode {
    pub value: f64,
    pub shape: Vec<Vec<DVec3>>,
    /// Shaking: the part of the mass that goes along X, Y and Z.
    pub mass: DVec3,
}

/// The values and ways of a symmetric matrix, the smallest first.
fn eigen(mut a: Vec<f64>, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut v = vec![0.0; n * n];
    (0..n).for_each(|i| v[i * n + i] = 1.0);
    for _ in 0..60 {
        let mut off = 0.0;
        let mut all = 0.0;
        for i in 0..n {
            for j in 0..n {
                *if i == j { &mut all } else { &mut off } += a[i * n + j] * a[i * n + j];
            }
        }
        if off <= 1e-28 * all {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let x = a[p * n + q];
                if x.abs() < 1e-300 {
                    continue;
                }
                let t = (a[q * n + q] - a[p * n + p]) / (2.0 * x);
                let t = if t >= 0.0 { 1.0 } else { -1.0 } / (t.abs() + (t * t + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (x, y) = (a[k * n + p], a[k * n + q]);
                    (a[k * n + p], a[k * n + q]) = (c * x - s * y, s * x + c * y);
                }
                for k in 0..n {
                    let (x, y) = (a[p * n + k], a[q * n + k]);
                    (a[p * n + k], a[q * n + k]) = (c * x - s * y, s * x + c * y);
                    let (x, y) = (v[k * n + p], v[k * n + q]);
                    (v[k * n + p], v[k * n + q]) = (c * x - s * y, s * x + c * y);
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|x, y| a[x * n + x].total_cmp(&a[y * n + y]));
    let val = order.iter().map(|i| a[i * n + i]).collect();
    let vec = (0..n).flat_map(|r| order.iter().map(move |c| (r, *c))).map(|(r, c)| v[r * n + c]).collect();
    (val, vec)
}

type By<'a> = &'a dyn Fn(&[f64], &mut [f64]);

/// The smallest values of a x = l b x (b positive), some at once, each turn
/// the best within what is known and where it leads (LOBPCG).
fn smallest(a: By, b: By, near: &dyn Fn(&[f64]) -> Vec<f64>, start: Vec<Vec<f64>>, want: usize, tell: &dyn Fn(f64) -> bool) -> Result<(Vec<f64>, Vec<Vec<f64>>), String> {
    let n = start[0].len();
    let k = start.len();
    let on = |f: By, x: &[f64]| { let mut y = vec![0.0; n]; f(x, &mut y); y };
    // Three lists: the vectors, and what a and b make of them.
    let mut s: Vec<[Vec<f64>; 3]> = start.into_iter().map(|x| { let (p, q) = (on(a, &x), on(b, &x)); [x, p, q] }).collect();
    let mut val = vec![0.0; k];
    let mut first = true;
    for round in 0..200 {
        let m = s.len();
        // Each of length 1 first.
        for x in &mut s {
            let l = 1.0 / dot(&x[0], &x[2]).max(1e-300).sqrt();
            x.iter_mut().for_each(|v| v.iter_mut().for_each(|v| *v *= l));
        }
        let gram = |i: usize| each(m * m, |q| if q % m >= q / m { dot(&s[q / m][0], &s[q % m][i]) } else { 0.0 });
        let full = |g: Vec<f64>| (0..m * m).map(|q| g[(q / m).min(q % m) * m + (q / m).max(q % m)]).collect::<Vec<_>>();
        let (ga, gb) = (full(gram(1)), full(gram(2)));
        // What is nearly the same as others is left out.
        let (w, v) = eigen(gb, m);
        let good: Vec<usize> = (0..m).filter(|i| w[*i] > 1e-11 * w[m - 1]).collect();
        let r = good.len();
        if r < want {
            return Err("The shapes could not be found: the mesh is too coarse.".into());
        }
        let t = |i: usize, c: usize| v[i * m + good[c]] / w[good[c]].sqrt();
        let mut small = vec![0.0; r * r];
        for x in 0..r {
            let h: Vec<f64> = (0..m).map(|j| (0..m).map(|i| t(i, x) * ga[i * m + j]).sum()).collect();
            for y in 0..r {
                small[x * r + y] = (0..m).map(|j| h[j] * t(j, y)).sum();
            }
        }
        let (e, z) = eigen(small, r);
        let keep = k.min(r);
        let c: Vec<Vec<f64>> = (0..keep).map(|q| (0..m).map(|i| (0..r).map(|x| t(i, x) * z[x * r + q]).sum()).collect()).collect();
        let mix = |c: &[f64], from: usize, w: usize| {
            let mut y = vec![0.0; n];
            pieces(&mut y, 512, |p, y| {
                for i in from..m {
                    let x = &s[i][w][p * 512..];
                    y.iter_mut().zip(x).for_each(|(y, x)| *y += c[i] * x);
                }
            });
            y
        };
        let x: Vec<[Vec<f64>; 3]> = c.iter().map(|c| std::array::from_fn(|w| mix(c, 0, w))).collect();
        let p: Vec<[Vec<f64>; 3]> = if first { vec![] } else { c.iter().map(|c| std::array::from_fn(|w| mix(c, keep, w))).collect() };
        val = e[..keep].to_vec();
        let mut off = vec![];
        let mut more = vec![];
        for (l, x) in val.iter().zip(&x) {
            let r: Vec<f64> = x[1].iter().zip(&x[2]).map(|(a, b)| a - l * b).collect();
            let size = dot(&x[1], &x[1]).sqrt() + l.abs() * dot(&x[2], &x[2]).sqrt();
            off.push(dot(&r, &r).sqrt() / size.max(1e-300));
            more.push(r);
        }
        let worst = off[..want.min(keep)].iter().copied().fold(0.0, f64::max);
        if worst < 1e-5 || round == 199 {
            if worst > 1e-2 {
                return Err("The shapes could not be found well enough.".into());
            }
            return Ok((val, x.into_iter().map(|x| x[0].clone()).collect()));
        }
        if tell((worst.max(1e-5).ln() / 1e-5f64.ln()).clamp(0.0, 1.0)) {
            return Err("Stopped.".into());
        }
        s = x;
        for (r, o) in more.into_iter().zip(&off) {
            if *o > 1e-6 {
                let w = near(&r);
                let (p, q) = (on(a, &w), on(b, &w));
                s.push([w, p, q]);
            }
        }
        s.extend(p);
        first = false;
    }
    Ok((val, vec![]))
}

/// The mass between each two nodes.
fn mass(m: &Model, j: &Joined) -> Matrix {
    let mut out = Matrix::zeros(j.nodes.len(), 1, 1, m.pattern(j));
    let parts = each(j.tets.len(), |t| {
        let x = j.tets[t].map(|i| j.nodes[i as usize]);
        // (Fourteen would be exact; four points on each quarter do.)
        let mut e = [[0.0; 10]; 10];
        let v = turn(&x, [0.25; 3]).0;
        for (g, w) in FINE {
            let n = shape(g);
            for a in 0..10 {
                for b in 0..10 {
                    e[a][b] += n[a] * n[b] * w * v / 6.0;
                }
            }
        }
        let d = m.material(j.of[t] as usize).density;
        e.map(|r| r.map(|x| x * d))
    });
    for (t, e) in j.tets.iter().zip(parts) {
        for a in 0..10 {
            for b in 0..10 {
                let k = out.find(t[a] as usize, t[b]).unwrap();
                out.val[k] += e[a][b];
            }
        }
    }
    out
}

/// Eleven points that are exact for shapes times shapes (Keast), their parts
/// of the volume.
const FINE: [([f64; 3], f64); 11] = {
    const A: f64 = 0.399_403_576_166_799_2;
    const B: f64 = 0.100_596_423_833_200_8;
    const C: f64 = 0.785_714_285_714_285_7;
    const D: f64 = 0.071_428_571_428_571_43;
    const W0: f64 = -0.013_155_555_555_555_55 * 6.0;
    const W1: f64 = 0.007_622_222_222_222_222 * 6.0;
    const W2: f64 = 0.024_888_888_888_888_89 * 6.0;
    [([0.25; 3], W0), ([D, D, D], W1), ([C, D, D], W1), ([D, C, D], W1), ([D, D, C], W1), ([A, B, B], W2), ([B, A, B], W2), ([B, B, A], W2), ([A, A, B], W2), ([A, B, A], W2), ([B, A, A], W2)]
};

fn noise(n: usize, k: usize, free: &Free, j: &Joined) -> Vec<Vec<f64>> {
    // How a solid moves as one and bends a little, and something of everything.
    let m = j.nodes.iter().sum::<DVec3>() / j.nodes.len() as f64;
    let s = 1.0 / j.nodes.iter().map(|p| p.distance(m)).fold(1e-300, f64::max);
    (0..k).map(|q| {
        let mut x: Vec<f64> = (0..n).map(|i| {
            let p = (j.nodes[i / 3] - m) * s;
            let a = i % 3;
            let wave = match q { 0..3 => (a == q) as u8 as f64, 3..6 => DVec3::AXES[q - 3].cross(p)[a], _ => (p[q % 3] * 3.0).sin() * p[(q + 1 + a) % 3] };
            wave + 0.1 * (((i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15 ^ (q as u64 + 7).wrapping_mul(0xd6e8_feb8_6659_fd93)) >> 40) as f64 / 16_777_216.0 - 0.5)
        }).collect();
        free.clean(&mut x);
        x
    }).collect()
}

fn cut(m: &Model, j: &Joined, x: &[f64]) -> Vec<Vec<DVec3>> {
    let u = deep(x);
    let most = u.iter().map(|u| u.length()).fold(1e-300, f64::max);
    (0..m.bodies.len()).map(|b| u[j.first[b] as usize..j.first[b + 1] as usize].iter().map(|u| *u / most).collect()).collect()
}

/// What it rings at, the lowest first. With nothing that holds it the first
/// six are 0: how it flies.
pub fn frequencies(m: &Model, want: usize, tell: &dyn Fn(&str, f64) -> bool) -> Result<Vec<Mode>, String> {
    let j = m.joined();
    let held = m.held();
    if (0..m.bodies.len()).any(|b| m.material(b).density <= 0.0) {
        return Err("The material has no density.".into());
    }
    let loose = m.firm(&j, &held).is_err();
    if tell("Assembling", 0.0) {
        return Err("Stopped.".into());
    }
    let free = Free::new(j.nodes.len(), &held);
    let mut k = free.matrix(&m.stiffness(&j, None));
    let w = mass(m, &j);
    let n = j.nodes.len() * 3;
    let heavy = |x: &[f64], y: &mut [f64]| {
        pieces(y, 3, |i, y| {
            y.fill(0.0);
            for q in w.row(i) {
                let c = 3 * w.col[q] as usize;
                (0..3).for_each(|a| y[a] += w.val[q] * x[c + a]);
            }
        });
        free.clean(y);
    };
    // Something that flies stands on very soft springs meanwhile.
    let size = (j.nodes.iter().fold(DVec3::MIN, |a, p| a.max(*p)) - j.nodes.iter().fold(DVec3::MAX, |a, p| a.min(*p))).length();
    let soft = if loose { let q = m.material(0); 3e-2 * q.e / q.density / (size * size) } else { 0.0 };
    if loose {
        for i in 0..k.rows {
            for q in w.row(i) {
                (0..3).for_each(|a| k.val[q * 9 + 4 * a] += soft * w.val[q]);
            }
        }
    }
    let (p, at) = free.first(&j);
    let grids = Grids::new(k.clone(), Some(p), &at);
    let extra = want + if loose { 6 } else { 0 };
    let near = |r: &[f64]| { let mut z = grids.apply(r); free.clean(&mut z); z };
    let (val, x) = smallest(&|x, y| { k.times(x, y); free.clean(y) }, &heavy, &near, noise(n, extra + 4, &free, &j), extra, &|x| tell("Solving", x))?;
    let all: f64 = w.val.iter().sum();
    Ok(val.iter().zip(&x).take(extra).map(|(l, x)| {
        let mut y = vec![0.0; n];
        heavy(x, &mut y);
        let own = dot(x, &y).max(1e-300);
        let part = |a: usize| { let g: f64 = y.iter().skip(a).step_by(3).sum(); g * g / own / all };
        let f = (l - soft).max(0.0).sqrt() / std::f64::consts::TAU;
        Mode { value: if loose && l - soft < soft * 1e-3 { 0.0 } else { f }, shape: cut(m, &j, x), mass: DVec3::new(part(0), part(1), part(2)) }
    }).collect())
}

/// How many times the loads until it gives way sideways, the least first
/// (below 0: with the loads the other way round).
pub fn buckling(m: &Model, want: usize, tell: &dyn Fn(&str, f64) -> bool) -> Result<Vec<Mode>, String> {
    let a = steady(m, tell)?;
    let j = m.joined();
    let free = Free::new(j.nodes.len(), &m.held());
    let u: Vec<DVec3> = a.moves.concat();
    let mut warm = vec![0.0; j.nodes.len()];
    let mut any = false;
    for l in &m.loads {
        if let Load::Warm(b, by) = l {
            any = true;
            by.iter().enumerate().for_each(|(i, t)| warm[j.first[*b] as usize + i] += t);
        }
    }
    let s = each(j.tets.len(), |t| inner(m, &j, &u, any.then_some(&warm[..]), t));
    let g = free.matrix(&m.stiffness(&j, Some(&|t, q| s[t][q])));
    let k = free.matrix(&m.stiffness(&j, None));
    let (p, at) = free.first(&j);
    let grids = Grids::new(k.clone(), Some(p), &at);
    let near = |r: &[f64]| { let mut z = grids.apply(r); free.clean(&mut z); z };
    let n = j.nodes.len() * 3;
    let (val, x) = smallest(&|x, y| { let mut c = x.to_vec(); free.clean(&mut c); g.times(&c, y); free.clean(y) }, &|x, y| { k.times(x, y); free.clean(y) }, &near, noise(n, want + 4, &free, &j), want, &|x| tell("Solving", x))?;
    let out: Vec<Mode> = val.iter().zip(&x).take(want).filter(|x| *x.0 < 0.0).map(|(l, x)| Mode { value: -1.0 / l, shape: cut(m, &j, x), mass: DVec3::ZERO }).collect();
    if out.is_empty() {
        return Err("These loads only pull: it does not buckle.".into());
    }
    Ok(out)
}
