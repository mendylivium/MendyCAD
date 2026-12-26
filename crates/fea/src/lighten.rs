//! Where a solid can do without its material: every piece is given as much
//! as it earns by what it carries, until only so much is left, as stiff as
//! it can be (solid isotropic material with penalization).

use crate::element::{GAUSS, turn};
use crate::mesh::SIDES;
use crate::model::{Faces, Free, Joined, Model, Six, deep, flat, mises, stresses};
use crate::sparse::{Grids, dot, each, solve};
use glam::{DMat3, DVec3};
use crate::same::HashMap;

pub struct Lighten {
    /// How much of the volume stays, 0 to 1.
    pub keep: f64,
    /// Faces that stay as they are, besides those held and pushed.
    pub still: Faces,
    /// Nothing thinner than this is asked for, mm (0: as the mesh allows).
    pub thick: f64,
    /// Both sides of these planes are to be alike (a point, a direction).
    pub alike: Vec<(DVec3, DVec3)>,
    pub turns: usize,
}

pub struct Lighter {
    /// How much each piece is worth, in the order of the joined bodies.
    pub worth: Vec<f64>,
    /// The part of the volume that is left.
    pub left: f64,
    /// How many times as far it gives way as the full one.
    pub softer: f64,
    /// The surface of what is left.
    pub shape: Vec<[DVec3; 3]>,
    /// How what is left moves and what it bears, by body; zero where nothing
    /// is left.
    pub moves: Vec<Vec<DVec3>>,
    pub stress: Vec<Vec<Six>>,
    /// The highest von Mises stress in it.
    pub most: f64,
}

const NONE: f64 = 1e-4;

/// The work each piece takes, were it full.
fn work(m: &Model, j: &Joined, u: &[DVec3]) -> Vec<f64> {
    each(j.tets.len(), |t| {
        let v = j.tets[t];
        let x = v.map(|i| j.nodes[i as usize]);
        let k = m.material(j.of[t] as usize);
        let (l, g) = (k.e * k.nu / ((1.0 + k.nu) * (1.0 - 2.0 * k.nu)), k.e / (2.0 * (1.0 + k.nu)));
        GAUSS.iter().map(|q| {
            let (d, s) = turn(&x, *q);
            let mut a = DMat3::ZERO;
            for i in 0..10 {
                let u = u[v[i] as usize];
                a += DMat3::from_cols(u * s[i].x, u * s[i].y, u * s[i].z);
            }
            let e = (a + a.transpose()) * 0.5;
            let tr = e.x_axis.x + e.y_axis.y + e.z_axis.z;
            let own = e.x_axis.length_squared() + e.y_axis.length_squared() + e.z_axis.length_squared();
            (l * tr * tr + 2.0 * g * own) * d / 24.0
        }).sum()
    })
}

/// Which pieces are near each other, and what they count for each other.
fn near(at: &[DVec3], vol: &[f64], within: f64) -> Vec<Vec<(u32, f64)>> {
    let cell = |p: DVec3| (p / within).floor().as_ivec3().to_array();
    let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::default();
    at.iter().enumerate().for_each(|(i, p)| grid.entry(cell(*p)).or_default().push(i as u32));
    each(at.len(), |i| {
        let c = cell(at[i]);
        let mut out = vec![];
        for q in 0..27 {
            let d = [c[0] + q % 3 - 1, c[1] + q / 3 % 3 - 1, c[2] + q / 9 - 1];
            for o in grid.get(&d).into_iter().flatten() {
                let w = within - at[*o as usize].distance(at[i]);
                if w > 0.0 {
                    out.push((*o, w * vol[*o as usize]));
                }
            }
        }
        let all: f64 = out.iter().map(|x| x.1).sum();
        out.iter_mut().for_each(|x| x.1 /= all);
        out
    })
}

pub fn lighten(m: &Model, how: &Lighten, tell: &dyn Fn(&str, f64) -> bool) -> Result<Lighter, String> {
    let mut m = Model { bolts: vec![], touches: vec![], ..m.clone() };
    let j = m.joined();
    let held = m.held();
    m.firm(&j, &held).map_err(|(b, why)| format!("Body {} {why}. Add a fixture.", b + 1))?;
    let free = Free::new(j.nodes.len(), &held);
    let mut f = flat(&m.pushes(&j)?);
    free.clean(&mut f);
    if dot(&f, &f) == 0.0 {
        return Err("Nothing pushes on the part. Add a load.".into());
    }
    let n = j.tets.len();
    let vol = each(n, |t| { let x = j.tets[t].map(|i| j.nodes[i as usize]); GAUSS.iter().map(|g| turn(&x, *g).0 / 24.0).sum::<f64>() });
    let mid: Vec<DVec3> = j.tets.iter().map(|t| t[..4].iter().map(|i| j.nodes[*i as usize]).sum::<DVec3>() / 4.0).collect();
    let whole: f64 = vol.iter().sum();
    let side = (whole / n as f64 * 8.485).cbrt();
    let by = near(&mid, &vol, side.max(how.thick));
    // The pieces at the faces that are held, pushed or to be kept.
    let mut on = vec![false; j.nodes.len()];
    let mut faces: Faces = how.still.clone();
    m.holds.iter().for_each(|h| faces.extend(&h.faces));
    m.loads.iter().for_each(|l| faces.extend(l.faces()));
    m.over(&faces, |s, _, _, _, _| s.iter().for_each(|i| on[*i as usize] = true));
    let stay: Vec<bool> = j.tets.iter().map(|t| t.iter().any(|i| on[*i as usize])).collect();
    let must: f64 = vol.iter().zip(&stay).filter(|x| *x.1).map(|x| x.0).sum::<f64>() / whole;
    let keep = how.keep.clamp(0.02, 1.0);
    if must > keep * 0.95 {
        return Err(format!("The faces that are held, pushed or kept take {:.0} % of the part already. Keep more of it, or use a finer mesh.", must * 100.0));
    }
    // Which one stands for the other on the other side.
    let twins: Vec<Vec<u32>> = how.alike.iter().map(|(o, d)| {
        let d = d.normalize_or(DVec3::X);
        let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::default();
        let cell = |p: DVec3| (p / side).floor().as_ivec3().to_array();
        mid.iter().enumerate().for_each(|(i, p)| grid.entry(cell(*p)).or_default().push(i as u32));
        each(n, |i| {
            let p = mid[i] - d * (2.0 * (mid[i] - *o).dot(d));
            let c = cell(p);
            (0..27).flat_map(|q| grid.get(&[c[0] + q % 3 - 1, c[1] + q / 3 % 3 - 1, c[2] + q / 9 - 1]).into_iter().flatten()).copied().min_by(|a, b| mid[*a as usize].distance_squared(p).total_cmp(&mid[*b as usize].distance_squared(p))).unwrap_or(i as u32)
        })
    }).collect();
    let real = |x: &[f64]| -> Vec<f64> { each(n, |t| if stay[t] { 1.0 } else { by[t].iter().map(|(o, w)| x[*o as usize] * w).sum() }) };
    let mut x: Vec<f64> = stay.iter().map(|s| if *s { 1.0 } else { (keep - must) / (1.0 - must) }).collect();
    let mut u = vec![0.0; f.len()];
    let find = |m: &Model, u: &mut Vec<f64>, near: f64, tell: &dyn Fn(f64) -> bool| -> Result<(), String> {
        let a = free.matrix(&m.stiffness(&j, None));
        let (p, at) = free.first(&j);
        let own = a.clone();
        let grids = Grids::new(a, Some(p), &at);
        let (_, off) = solve(&|x, y| own.times(x, y), &grids, &f, u, near, 800, tell)?;
        if off > near.max(1e-3) * 20.0 {
            return Err("The equations could not be solved well enough: the mesh is too coarse.".into());
        }
        free.clean(u);
        Ok(())
    };
    // The full one, to compare with.
    find(&m, &mut u, 1e-6, &|_| tell("Lightening", 0.0))?;
    let full = dot(&f, &u);
    let turns = how.turns.max(5);
    let mut last = f64::MAX;
    for round in 0..turns {
        // The price for being half there grows, for clear walls at the end.
        let p = (1.0 + round as f64 / 5.0).min(3.0);
        let r = real(&x);
        m.part = r.iter().map(|r| NONE + (1.0 - NONE) * r.powf(p)).collect();
        find(&m, &mut u, 1e-4, &|_| tell("Lightening", round as f64 / turns as f64))?;
        let e = work(&m, &j, &deep(&u));
        // What each is worth, by itself and through those it is felt in.
        let own: Vec<f64> = (0..n).map(|t| if stay[t] { 0.0 } else { p * r[t].powf(p - 1.0) * e[t] }).collect();
        let mut worth = vec![0.0; n];
        let mut cost = vec![0.0; n];
        for t in (0..n).filter(|t| !stay[*t]) {
            for (o, w) in &by[t] {
                worth[*o as usize] += own[t] * w;
                cost[*o as usize] += vol[t] * w;
            }
        }
        for twin in &twins {
            let (a, b) = (worth.clone(), cost.clone());
            for t in 0..n {
                let o = twin[t] as usize;
                worth[t] = (a[t] / b[t].max(1e-300) + a[o] / b[o].max(1e-300)) / 2.0 * b[t];
            }
        }
        let next = |price: f64| -> Vec<f64> {
            each(n, |t| if stay[t] { 1.0 } else if cost[t] <= 0.0 { x[t] } else { (x[t] * (worth[t] / (cost[t] * price)).sqrt()).clamp((x[t] - 0.2).max(1e-3), (x[t] + 0.2).min(1.0)) })
        };
        let much = |x: &[f64]| real(x).iter().zip(&vol).map(|(r, v)| r * v).sum::<f64>() / whole;
        let top = worth.iter().zip(&cost).filter(|x| *x.1 > 0.0).map(|(w, c)| w / c).fold(0.0, f64::max).max(1e-300);
        let (mut lo, mut hi) = (top * 1e-12, top * 1e6);
        for _ in 0..60 {
            let c = (lo * hi).sqrt();
            if much(&next(c)) > keep { lo = c } else { hi = c }
            if hi / lo < 1.0 + 1e-5 {
                break;
            }
        }
        let new = next(hi);
        let was = std::mem::replace(&mut x, new);
        let moved = x.iter().zip(&was).zip(&vol).map(|((a, b), v)| (a - b).abs() * v).sum::<f64>() / whole;
        let now = dot(&f, &u);
        if round > 14 && moved < 0.004 && (now / last - 1.0).abs() < 0.002 {
            break;
        }
        last = now;
    }
    let mut worth = real(&x);
    for twin in &twins {
        let a = worth.clone();
        (0..n).for_each(|t| worth[t] = (a[t] + a[twin[t] as usize]) / 2.0);
    }
    // The same at the corners, and where it ends.
    let mut val = vec![0.0; j.nodes.len()];
    let mut all = vec![0.0; j.nodes.len()];
    for (t, v) in j.tets.iter().enumerate() {
        for i in &v[..4] {
            val[*i as usize] += worth[t] * vol[t];
            all[*i as usize] += vol[t];
        }
    }
    val.iter_mut().zip(&all).filter(|x| *x.1 > 0.0).for_each(|(v, a)| *v /= a);
    (0..val.len()).filter(|i| on[*i]).for_each(|i| val[i] = val[i].max(1.0));
    let mut order: Vec<usize> = (0..n).collect();
    let own: Vec<f64> = j.tets.iter().map(|t| t[..4].iter().map(|i| val[*i as usize]).sum::<f64>() / 4.0).collect();
    order.sort_by(|a, b| own[*b].total_cmp(&own[*a]));
    // Cut off there it may hang together by a thread, on a coarse mesh: then
    // a little more stays.
    let val0 = val;
    let mut more = 1.0;
    let (val, limit, there, softer) = loop {
        let mut val = val0.clone();
        let mut sum = 0.0;
        let limit = order.iter().find(|t| { sum += vol[**t]; sum >= (keep * more).min(1.0) * whole }).map_or(0.5, |t| own[*t]).clamp(0.02, 0.95);
        // Crumbs that hang on nothing are left out.
        let mut root: Vec<u32> = (0..val.len() as u32).collect();
        fn top(r: &mut [u32], i: u32) -> u32 {
            let mut i = i;
            while r[i as usize] != i {
                r[i as usize] = r[r[i as usize] as usize];
                i = r[i as usize];
            }
            i
        }
        for t in &j.tets {
            for (a, b) in SIDES {
                let (a, b) = (t[a], t[b]);
                if val[a as usize] >= limit && val[b as usize] >= limit {
                    let (a, b) = (top(&mut root, a), top(&mut root, b));
                    root[a.max(b) as usize] = a.min(b);
                }
            }
        }
        for s in m.springs.iter().map(|s| &s.0) {
            for w in s.windows(2) {
                let (a, b) = (top(&mut root, w[0].0), top(&mut root, w[1].0));
                root[a.max(b) as usize] = a.min(b);
            }
        }
        let good: crate::same::HashSet<u32> = (0..val.len() as u32).filter(|i| on[*i as usize]).map(|i| top(&mut root, i)).collect();
        for i in 0..val.len() as u32 {
            if val[i as usize] >= limit && !good.contains(&top(&mut root, i)) {
                val[i as usize] = 0.0;
            }
        }
        // What is left, by itself: as much of each piece as is inside.
        let there: Vec<f64> = each(n, |t| inside(std::array::from_fn(|i| val[j.tets[t][i] as usize] - limit)));
        m.part = there.iter().map(|t| t.max(1e-6)).collect();
        find(&m, &mut u, 1e-5, &|_| tell("Checking what is left", 1.0))?;
        let softer = dot(&f, &u) / full;
        if softer < 1.7 * last / full {
            break (val, limit, there, softer);
        }
        more += 0.08;
        if more > 1.5 {
            return Err("What is left does not hang together: use a finer mesh, or keep more of the material.".into());
        }
    };
    let shape = surface(&m, &j, &val, limit);
    let left = volume(&shape) / whole;
    let mut d = deep(&u);
    let (stress, _) = stresses(&m, &j, &d, None);
    let mut used = vec![false; j.nodes.len()];
    j.tets.iter().zip(&there).filter(|x| *x.1 >= 0.5).for_each(|(t, _)| t.iter().for_each(|i| used[*i as usize] = true));
    d.iter_mut().zip(&used).filter(|x| !*x.1).for_each(|(d, _)| *d = DVec3::ZERO);
    let most = stress.iter().zip(&used).filter(|x| *x.1).map(|(s, _)| mises(s)).fold(0.0, f64::max);
    let cut = |b: usize| j.first[b] as usize..j.first[b + 1] as usize;
    Ok(Lighter {
        worth,
        left,
        softer,
        shape,
        moves: (0..m.bodies.len()).map(|b| d[cut(b)].to_vec()).collect(),
        stress: (0..m.bodies.len()).map(|b| cut(b).map(|i| if used[i] { stress[i] } else { [0.0; 6] }).collect()).collect(),
        most,
    })
}

/// The part of a piece that is inside, of how far its corners are.
fn inside(v: [f64; 4]) -> f64 {
    let (inn, not): (Vec<f64>, Vec<f64>) = v.iter().partition(|v| **v >= 0.0);
    let cut = |a: f64, b: f64| a / (a - b).max(1e-300);
    match inn.len() {
        0 => 0.0,
        1 => not.iter().map(|b| cut(inn[0], *b)).product(),
        3 => 1.0 - inn.iter().map(|a| cut(-not[0], -*a)).product::<f64>(),
        4 => 1.0,
        _ => {
            let (t, s, p, q) = (cut(inn[0], not[0]), cut(inn[0], not[1]), cut(inn[1], not[0]), cut(inn[1], not[1]));
            t * s + q * t * (1.0 - s) + (1.0 - t) * p * q
        }
    }
}

pub fn volume(s: &[[DVec3; 3]]) -> f64 {
    let o = s.first().map_or(DVec3::ZERO, |t| t[0]);
    s.iter().map(|t| (t[0] - o).dot((t[1] - o).cross(t[2] - o)) / 6.0).sum()
}

/// The closed surface around where the value is `limit` or more.
fn surface(m: &Model, j: &Joined, val: &[f64], limit: f64) -> Vec<[DVec3; 3]> {
    let mut out: Vec<[DVec3; 3]> = vec![];
    // (Always from the lower number to the higher, so that both sides of a
    // wall between pieces say the same.)
    let cut = |a: u32, b: u32| {
        let (a, b) = (a.min(b) as usize, a.max(b) as usize);
        j.nodes[a].lerp(j.nodes[b], ((limit - val[a]) / (val[b] - val[a])).clamp(0.02, 0.98))
    };
    let mut put = |t: [DVec3; 3]| if (t[1] - t[0]).cross(t[2] - t[0]).length_squared() > 0.0 { out.push(t) };
    for t in &j.tets {
        let (inn, not): (Vec<u32>, Vec<u32>) = t[..4].iter().partition(|i| val[**i as usize] >= limit);
        if inn.is_empty() || not.is_empty() {
            continue;
        }
        let away = not.iter().map(|i| j.nodes[*i as usize]).sum::<DVec3>() / not.len() as f64 - inn.iter().map(|i| j.nodes[*i as usize]).sum::<DVec3>() / inn.len() as f64;
        let ring: Vec<DVec3> = match (inn.len(), not.len()) {
            (1, _) => not.iter().map(|b| cut(inn[0], *b)).collect(),
            (_, 1) => inn.iter().map(|a| cut(*a, not[0])).collect(),
            _ => vec![cut(inn[0], not[0]), cut(inn[0], not[1]), cut(inn[1], not[1]), cut(inn[1], not[0])],
        };
        let n = (ring[1] - ring[0]).cross(ring[2] - ring[0]);
        let ring: Vec<DVec3> = if n.dot(away) < 0.0 { ring.into_iter().rev().collect() } else { ring };
        (1..ring.len() - 1).for_each(|i| put([ring[0], ring[i], ring[i + 1]]));
    }
    for (b, (mesh, _)) in m.bodies.iter().enumerate() {
        for s in &mesh.skin {
            let s = [s[0], s[1], s[2]].map(|i| i + j.first[b]);
            let mut ring = vec![];
            for i in 0..3 {
                let (a, b) = (s[i], s[(i + 1) % 3]);
                let (x, y) = (val[a as usize] >= limit, val[b as usize] >= limit);
                if x {
                    ring.push(j.nodes[a as usize]);
                }
                if x != y {
                    ring.push(cut(a, b));
                }
            }
            (1..ring.len().max(1) - 1).for_each(|i| put([ring[0], ring[i], ring[i + 1]]));
        }
    }
    out
}
