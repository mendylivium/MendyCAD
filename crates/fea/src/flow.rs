//! A wind tunnel around solids: air on a grid of cells, as shares that move
//! from cell to cell in nineteen ways and even out where they meet
//! (lattice Boltzmann, regularized, with what is smaller than a cell taken
//! as extra viscosity).

use crate::skin::{Shape, Skin};
use glam::DVec3;

pub struct Flow {
    /// Where the wind blows to, and how fast, mm/s.
    pub wind: DVec3,
    /// t/mm3 and mm2/s: of air 1.2e-12 and 15.
    pub density: f64,
    pub viscosity: f64,
    /// Cells across the solid, square to the wind.
    pub across: f64,
    /// Cells at most.
    pub most: usize,
    /// How often the tunnel is blown through.
    pub times: f64,
}

pub struct Blown {
    /// What the wind pushes with, N, in space: on average.
    pub force: DVec3,
    /// How far that swings along the wind, as a part of it.
    pub swing: f64,
    /// The area seen from the wind, mm2, and force / (density/2 speed2 area).
    pub area: f64,
    pub drag: f64,
    /// Speed x size / viscosity.
    pub reynolds: f64,
    /// MPa above that of the open air at the middle of each triangle.
    pub pressure: Vec<f64>,
    /// Ways of the air past it, with how fast it is at each point, mm/s.
    pub lines: Vec<Vec<(DVec3, f64)>>,
    pub cells: usize,
    pub steps: usize,
    /// How large a cell is, mm.
    pub cell: f64,
}

const Q: usize = 19;
const C: [[i32; 3]; Q] = [[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1], [1, 1, 0], [-1, -1, 0], [1, -1, 0], [-1, 1, 0], [1, 0, 1], [-1, 0, -1], [1, 0, -1], [-1, 0, 1], [0, 1, 1], [0, -1, -1], [0, 1, -1], [0, -1, 1]];
const W: [f32; Q] = {
    let (a, b, c) = (1.0 / 3.0, 1.0 / 18.0, 1.0 / 36.0);
    [a, b, b, b, b, b, b, c, c, c, c, c, c, c, c, c, c, c, c]
};
/// The way back.
const fn back(i: usize) -> usize {
    if i == 0 { 0 } else if i % 2 == 1 { i + 1 } else { i - 1 }
}

fn rest(rho: f32, u: [f32; 3]) -> [f32; Q] {
    let uu = 1.5 * (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]);
    std::array::from_fn(|i| {
        let c = C[i][0] as f32 * u[0] + C[i][1] as f32 * u[1] + C[i][2] as f32 * u[2];
        W[i] * rho * (1.0 + 3.0 * c + 4.5 * c * c - uu)
    })
}

/// How fast the wind is in cells a step.
const WIND: f32 = 0.1;

/// A place where the air meets the solid: the cell, the way into the wall,
/// how far that is.
struct Link {
    cell: u32,
    way: u8,
    far: f32,
}

/// Cells that are worked on at once.
const L: usize = 8;
type Many = [f32; L];

/// A row of cells evens out; what goes into it lies way by way. Writes how
/// dense and how fast the air is.
fn meet(v: &mut [f32], nx: usize, tau: f32, extra: f32, seen: &mut [[f32; 4]]) {
    let mut at = 0;
    while at < nx {
        // (The last few: some are done with those before them.)
        let many = L.min(nx - at);
        let mut f = [[0.0f32; L]; Q];
        for (q, f) in f.iter_mut().enumerate() {
            f[..many].copy_from_slice(&v[q * nx + at..][..many]);
            f[many..].fill(W[q]);
        }
        let mut air = [[0.0f32; L]; 4];
        some(&mut f, tau, extra, &mut air);
        for (q, f) in f.iter().enumerate() {
            v[q * nx + at..][..many].copy_from_slice(&f[..many]);
        }
        for i in 0..many {
            seen[at + i] = [air[0][i], air[1][i], air[2][i], air[3][i]];
        }
        at += L;
    }
}

#[inline(always)]
fn some(f: &mut [Many; Q], tau: f32, extra: f32, air: &mut [Many; 4]) {
    // Ways there and back: together, and the difference.
    let mut s = [[0.0f32; L]; 9];
    let mut d = [[0.0f32; L]; 9];
    for n in 0..9 {
        for i in 0..L {
            s[n][i] = f[2 * n + 1][i] + f[2 * n + 2][i];
            d[n][i] = f[2 * n + 1][i] - f[2 * n + 2][i];
        }
    }
    let [mut xx, mut yy, mut zz, mut xy, mut yz, mut zx, mut keep] = [[0.0f32; L]; 7];
    let [mut rho, mut ux, mut uy, mut uz] = [[0.0f32; L]; 4];
    for i in 0..L {
        let r = f[0][i] + s[0][i] + s[1][i] + s[2][i] + s[3][i] + s[4][i] + s[5][i] + s[6][i] + s[7][i] + s[8][i];
        let one = 1.0 / r;
        let u = (d[0][i] + d[3][i] + d[4][i] + d[5][i] + d[6][i]) * one;
        let v = (d[1][i] + d[3][i] - d[4][i] + d[7][i] + d[8][i]) * one;
        let w = (d[2][i] + d[5][i] - d[6][i] + d[7][i] - d[8][i]) * one;
        // What is out of balance, as a strain.
        let third = r / 3.0;
        let a = s[0][i] + s[3][i] + s[4][i] + s[5][i] + s[6][i] - third - r * u * u;
        let b = s[1][i] + s[3][i] + s[4][i] + s[7][i] + s[8][i] - third - r * v * v;
        let c = s[2][i] + s[5][i] + s[6][i] + s[7][i] + s[8][i] - third - r * w * w;
        let p = s[3][i] - s[4][i] - r * u * v;
        let q = s[7][i] - s[8][i] - r * v * w;
        let t = s[5][i] - s[6][i] - r * w * u;
        let size = (a * a + b * b + c * c + 2.0 * (p * p + q * q + t * t)).sqrt();
        let time = 0.5 * (tau + (tau * tau + extra * size * one).sqrt());
        keep[i] = (1.0 - 1.0 / time) * 4.5;
        (rho[i], ux[i], uy[i], uz[i]) = (r, u, v, w);
        (xx[i], yy[i], zz[i], xy[i], yz[i], zx[i]) = (a, b, c, p, q, t);
    }
    let mut still = [0.0f32; L];
    for i in 0..L {
        still[i] = rho[i] * (1.0 - 1.5 * (ux[i] * ux[i] + uy[i] * uy[i] + uz[i] * uz[i])) - keep[i] * (xx[i] + yy[i] + zz[i]) / 3.0;
        f[0][i] = W[0] * still[i];
    }
    let mut both = |n: usize, w: f32, c: &Many, p: &Many| {
        for i in 0..L {
            let even = w * (still[i] + 4.5 * rho[i] * c[i] * c[i] + keep[i] * p[i]);
            let odd = w * 3.0 * rho[i] * c[i];
            f[2 * n + 1][i] = even + odd;
            f[2 * n + 2][i] = even - odd;
        }
    };
    both(0, W[1], &ux, &xx);
    both(1, W[1], &uy, &yy);
    both(2, W[1], &uz, &zz);
    let slant = |a: &Many, b: &Many, aa: &Many, bb: &Many, ab: &Many, k: f32| -> (Many, Many) {
        (std::array::from_fn(|i| a[i] + k * b[i]), std::array::from_fn(|i| aa[i] + bb[i] + 2.0 * k * ab[i]))
    };
    for (n, (a, b, aa, bb, ab)) in [(&ux, &uy, &xx, &yy, &xy), (&ux, &uz, &xx, &zz, &zx), (&uy, &uz, &yy, &zz, &yz)].into_iter().enumerate() {
        for (m, k) in [1.0, -1.0].into_iter().enumerate() {
            let (c, p) = slant(a, b, aa, bb, ab, k);
            both(3 + 2 * n + m, W[7], &c, &p);
        }
    }
    *air = [ux, uy, uz, rho];
}

pub fn flow(shape: &Shape, how: &Flow, tell: &dyn Fn(&str, f64) -> bool) -> Result<Blown, String> {
    let speed = how.wind.length();
    if !(speed > 0.0) {
        return Err("The air does not move: give the wind a speed.".into());
    }
    if shape.triangles.is_empty() {
        return Err("There is nothing in the wind.".into());
    }
    // The tunnel lies along x.
    let x = how.wind / speed;
    let y = x.any_orthonormal_vector();
    let y = [DVec3::Z, DVec3::Y, DVec3::X].into_iter().find(|d| x.dot(*d).abs() < 1e-6).unwrap_or(y);
    let z = x.cross(y);
    let into = |p: DVec3| DVec3::new(p.dot(x), p.dot(y), p.dot(z));
    let skin = Skin::new(Shape { triangles: shape.triangles.iter().map(|t| t.map(into)).collect(), face: shape.face.clone(), edges: vec![] });
    let size = skin.hi - skin.lo;
    let wide = size.y.max(size.z).max(size.x * 0.25);
    // Room around it, more behind than in front.
    let room = DVec3::new(size.x + wide * 5.0, size.y + wide * 5.0, size.z + wide * 5.0);
    let mut cell = wide / how.across.max(4.0);
    let count = |c: f64| room.x * room.y * room.z / (c * c * c);
    if count(cell) > how.most as f64 {
        cell = (room.x * room.y * room.z / how.most as f64).cbrt();
    }
    let [nx, ny, nz] = (room / cell).ceil().max(DVec3::splat(8.0)).to_array().map(|n| n as usize);
    let n = nx * ny * nz;
    let from = DVec3::new(skin.lo.x - wide * 2.0, (skin.lo.y + skin.hi.y) / 2.0 - ny as f64 * cell / 2.0, (skin.lo.z + skin.hi.z) / 2.0 - nz as f64 * cell / 2.0);
    let place = |i: usize, j: usize, k: usize| from + DVec3::new(i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5) * cell;
    let at = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    if tell("Placing it in the wind", 0.0) {
        return Err("Stopped.".into());
    }
    // Which cells are in the solid: by lines along the wind.
    let rows = crate::sparse::each(ny * nz, |r| {
        let (j, k) = (r % ny, r / ny);
        let mut full = vec![false; nx];
        let p = place(0, j, k);
        if p.y < skin.lo.y || p.y > skin.hi.y || p.z < skin.lo.z || p.z > skin.hi.z {
            return full;
        }
        let mut hits = vec![];
        // (A little off, so as not to run along an edge.)
        let off = DVec3::new(-cell, 1.3e-5 * cell, 1.7e-5 * cell);
        let long = (nx + 2) as f64 * cell;
        skin.hits(p + off, p + off + DVec3::X * long, &mut hits);
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut h = 0;
        for (i, f) in full.iter_mut().enumerate() {
            let t = (i as f64 + 1.0) * cell / long;
            while h < hits.len() && hits[h].0 < t {
                h += 1;
            }
            *f = h % 2 == 1;
        }
        full
    });
    let solid: Vec<bool> = rows.concat();
    if !solid.iter().any(|s| *s) {
        return Err("The part is thinner than the cells of the air: use a finer grid.".into());
    }
    let links: Vec<Link> = crate::sparse::each(ny * nz, |r| {
        let (j, k) = (r % ny, r / ny);
        let mut out = vec![];
        let mut hits = vec![];
        for i in 1..nx - 1 {
            let me = at(i, j, k);
            if solid[me] || j == 0 || k == 0 || j == ny - 1 || k == nz - 1 {
                continue;
            }
            for (q, c) in C.iter().enumerate().skip(1) {
                let to = at((i as i32 + c[0]) as usize, (j as i32 + c[1]) as usize, (k as i32 + c[2]) as usize);
                if solid[to] {
                    let p = place(i, j, k);
                    let d = DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) * cell;
                    skin.hits(p, p + d, &mut hits);
                    let far = hits.iter().map(|h| h.0).fold(f64::MAX, f64::min);
                    out.push(Link { cell: me as u32, way: q as u8, far: if far <= 1.0 { far.clamp(0.02, 1.0) as f32 } else { 0.5 } });
                }
            }
        }
        out
    }).into_iter().flatten().collect();
    // What the wind sees of it.
    let area = (0..ny * nz).filter(|r| solid[r * nx..(r + 1) * nx].iter().any(|s| *s)).count() as f64 * cell * cell;
    let exact = seen(&skin, cell);
    let area = if exact > 0.0 { exact } else { area };
    let long = area.sqrt();
    let reynolds = speed * long / how.viscosity;
    let dt = WIND as f64 * cell / speed;
    let nu = (how.viscosity * dt / (cell * cell)) as f32;
    let tau = 3.0 * nu + 0.5;
    if tau > 3.0 {
        return Err("The air is too slow, or the part too small, for this calculation.".into());
    }
    // (Smagorinsky, 0.12)
    let extra = 18.0 * std::f32::consts::SQRT_2 * 0.12 * 0.12;
    let blown = rest(1.0, [WIND, 0.0, 0.0]);
    // Row by row along the wind, and in each way by way.
    let row = nx * Q;
    let slab = ny * row;
    let mut f = vec![0.0f32; n * Q];
    slabs(&mut f, slab, |_, out| out.chunks_exact_mut(row).for_each(|r| r.chunks_exact_mut(nx).zip(blown).for_each(|(v, b)| v.fill(b))));
    let mut g = f.clone();
    // The links and the cells of the solid of each row.
    let mut first = vec![0usize; ny * nz + 1];
    links.iter().for_each(|l| first[l.cell as usize / nx + 1] += 1);
    (0..ny * nz).for_each(|i| first[i + 1] += first[i]);
    let spans: Vec<Vec<std::ops::Range<usize>>> = solid.chunks_exact(nx).map(|r| {
        let mut out: Vec<std::ops::Range<usize>> = vec![];
        for i in (0..nx).filter(|i| r[*i]) {
            match out.last_mut() {
                Some(o) if o.end == i => o.end += 1,
                _ => out.push(i..i + 1),
            }
        }
        out
    }).collect();
    let deep = (nx / 8).max(2);
    let ends: Vec<(usize, f32)> = (1..deep).flat_map(|i| {
        let soft = 0.3 * (1.0 - i as f32 / deep as f32).powi(2);
        [(i, soft), (nx - 1 - i, soft)]
    }).collect();
    let steps = (nx as f64 / WIND as f64 * how.times) as usize;
    let half = steps / 2;
    let mut mean = vec![0.0f32; n * 4];
    let mut push = DVec3::ZERO;
    // The push while the air goes half as far as the solid is wide: what is
    // quicker is only sound.
    let breath = ((wide / cell / WIND as f64 / 2.0) as usize).max(1);
    let mut breaths: Vec<f64> = vec![];
    let mut kept = 0usize;
    for s in 0..steps {
        let old = &f;
        let late = s >= half;
        let look = late && (s - half) % 4 == 0;
        let hit = both(&mut g, slab, &mut mean, nx * ny * 4, |k, out, mean| {
            let mut hit = DVec3::ZERO;
            let mut seen = vec![[0.0f32; 4]; nx];
            for (j, out) in out.chunks_exact_mut(row).enumerate() {
                // What comes from the neighbours; the sides slide.
                for (q, c) in C.iter().enumerate() {
                    let (mut a, mut b, mut o) = (j as i32 - c[1], k as i32 - c[2], q);
                    if a < 0 || a >= ny as i32 {
                        (a, o) = (j as i32, mirrored(o, 1));
                    }
                    if b < 0 || b >= nz as i32 {
                        (b, o) = (k as i32, mirrored(o, 2));
                    }
                    let from = &old[(b as usize * ny + a as usize) * row + o * nx..][..nx];
                    let to = &mut out[q * nx..][..nx];
                    match c[0] {
                        0 => to.copy_from_slice(from),
                        1 => to[1..].copy_from_slice(&from[..nx - 1]),
                        _ => to[..nx - 1].copy_from_slice(&from[1..]),
                    }
                }
                // Where it meets the solid it comes back (Bouzidi).
                let r = k * ny + j;
                for l in &links[first[r]..first[r + 1]] {
                    let (i, q) = (l.cell as usize - r * nx, l.way as usize);
                    let b = back(q);
                    let c = C[q];
                    let mine = |q: usize| old[r * row + q * nx + i];
                    let went = mine(q);
                    let (y, z) = ((j as i32 - c[1]) as usize, (k as i32 - c[2]) as usize);
                    let behind = (z * ny + y) * nx + (i as i32 - c[0]) as usize;
                    let v = if l.far < 0.5 && !solid[behind] {
                        2.0 * l.far * went + (1.0 - 2.0 * l.far) * old[(z * ny + y) * row + q * nx + (i as i32 - c[0]) as usize]
                    } else {
                        let k = 0.5 / l.far.max(0.5);
                        k * went + (1.0 - k) * mine(b)
                    };
                    out[b * nx + i] = v;
                    hit += DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) * (went + v) as f64;
                }
                // Then it evens out.
                meet(out, nx, tau, extra, &mut seen);
                // Both ends swallow what sounds in the tunnel: towards the
                // wind in front, towards the open air's pressure behind.
                for (i, soft) in &ends {
                    let [x, y, z, r] = seen[*i];
                    let (is, want) = (rest(r, [x, y, z]), if *i < nx / 2 { blown } else { rest(1.0, [x, y, z]) });
                    (0..Q).for_each(|q| out[q * nx + i] += soft * (want[q] - is[q]));
                }
                for (q, v) in out.chunks_exact_mut(nx).enumerate() {
                    // In front the wind, at the far end what comes goes.
                    v[0] = blown[q];
                    v[nx - 1] = v[nx - 2];
                    spans[r].iter().for_each(|s| v[s.clone()].fill(W[q]));
                }
                if look {
                    mean[j * nx * 4..][..nx * 4].chunks_exact_mut(4).zip(&seen).for_each(|(m, s)| (0..4).for_each(|a| m[a] += s[a]));
                }
            }
            hit
        });
        if late {
            kept += 1;
            push += hit;
            if (kept - 1) % breath == 0 {
                breaths.push(0.0);
            }
            *breaths.last_mut().unwrap() += hit.x / breath as f64;
        }
        std::mem::swap(&mut f, &mut g);
        if s % 16 == 0 {
            if !hit.is_finite() {
                return Err("The flow could not be followed: use a finer grid or a lower speed.".into());
            }
            if tell("Blowing", s as f64 / steps as f64) {
                return Err("Stopped.".into());
            }
        }
    }
    let k = 1.0 / kept.max(1) as f64;
    let share = 1.0 / kept.div_ceil(4).max(1) as f32;
    mean.iter_mut().for_each(|m| *m *= share);
    let push = push * k;
    // (The last one may be cut short.)
    if breaths.len() > 1 {
        breaths.pop();
    }
    let mid = breaths.iter().sum::<f64>() / breaths.len().max(1) as f64;
    let swing = (breaths.iter().map(|b| (b - mid).powi(2)).sum::<f64>() / breaths.len().max(1) as f64).sqrt() / push.x.abs().max(1e-300);
    let unit = cell / dt;
    let force = push * how.density * unit * unit * cell * cell;
    let force = x * force.x + y * force.y + z * force.z;
    // At a place: speed and density of the air cells around.
    let look = |p: DVec3| -> Option<[f32; 4]> {
        let q = (p - from) / cell - 0.5;
        let b = q.floor();
        let r = (q - b).as_vec3();
        let (mut s, mut w) = ([0.0f32; 4], 0.0);
        for c in 0..8 {
            let o = [c & 1, c >> 1 & 1, c >> 2];
            let i = [b.x as i64 + o[0], b.y as i64 + o[1], b.z as i64 + o[2]];
            if i[0] < 0 || i[1] < 0 || i[2] < 0 || i[0] >= nx as i64 || i[1] >= ny as i64 || i[2] >= nz as i64 {
                return None;
            }
            let i = at(i[0] as usize, i[1] as usize, i[2] as usize);
            if solid[i] {
                continue;
            }
            let v: f32 = (0..3).map(|a| if o[a] == 1 { r[a] } else { 1.0 - r[a] }).product::<f32>().max(1e-6);
            (0..4).for_each(|a| s[a] += v * mean[i * 4 + a]);
            w += v;
        }
        (w > 1e-5).then(|| s.map(|s| s / w))
    };
    // Far from it all, the air is as in front.
    let open = { let (mut a, mut b) = (0.0f64, 0.0); for k in 0..nz { for j in 0..ny { a += mean[at(2, j, k) * 4 + 3] as f64; b += 1.0; } } a / b };
    let stress = how.density * unit * unit / 3.0;
    let pressure = crate::sparse::each(skin.shape.triangles.len(), |t| {
        let [a, b, c] = skin.shape.triangles[t];
        let (m, up) = ((a + b + c) / 3.0, skin.normal(t as u32));
        [0.6, 1.2, 2.0].into_iter().find_map(|d| look(m + up * (d * cell))).map_or(0.0, |v| (v[3] as f64 - open) * stress)
    });
    // Smoke from in front of it.
    let seeds: Vec<DVec3> = {
        let m = 9;
        (0..m * m).map(|i| {
            let (a, b) = ((i % m) as f64 / (m - 1) as f64 - 0.5, (i / m) as f64 / (m - 1) as f64 - 0.5);
            DVec3::new(skin.lo.x - wide * 1.2, (skin.lo.y + skin.hi.y) / 2.0 + a * (size.y + wide * 0.5), (skin.lo.z + skin.hi.z) / 2.0 + b * (size.z + wide * 0.5))
        }).collect()
    };
    let lines = crate::sparse::each(seeds.len(), |i| {
        let mut p = seeds[i];
        let mut line = vec![];
        for _ in 0..(nx * 6) {
            let Some(v) = look(p) else { break };
            let v = DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64);
            if v.length() < 1e-4 {
                break;
            }
            let half = p + v.normalize() * cell * 0.25;
            let Some(w) = look(half) else { break };
            let w = DVec3::new(w[0] as f64, w[1] as f64, w[2] as f64);
            line.push((x * p.x + y * p.y + z * p.z, v.length() * unit));
            p += w.normalize_or_zero() * cell * 0.5;
            if p.x > skin.hi.x + wide * 2.8 {
                break;
            }
        }
        line
    }).into_iter().filter(|l| l.len() > 2).collect();
    Ok(Blown { force, swing, area, drag: push.x * how.density * unit * unit * cell * cell / (0.5 * how.density * speed * speed * area), reynolds, pressure, lines, cells: n, steps, cell })
}

/// The same way, seen in a mirror across an axis.
const MIRROR: [[u8; Q]; 3] = {
    let mut out = [[0u8; Q]; 3];
    let mut a = 0;
    while a < 3 {
        let mut i = 0;
        while i < Q {
            let mut c = C[i];
            c[a] = -c[a];
            let mut k = 0;
            while k < Q {
                if C[k][0] == c[0] && C[k][1] == c[1] && C[k][2] == c[2] {
                    out[a][i] = k as u8;
                }
                k += 1;
            }
            i += 1;
        }
        a += 1;
    }
    out
};

fn mirrored(q: usize, axis: usize) -> usize {
    MIRROR[axis][q] as usize
}

fn slabs(v: &mut [f32], step: usize, f: impl Fn(usize, &mut [f32]) + Sync + Send) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        v.par_chunks_mut(step).enumerate().for_each(|(i, x)| f(i, x));
    }
    #[cfg(target_arch = "wasm32")]
    v.chunks_mut(step).enumerate().for_each(|(i, x)| f(i, x));
}

/// Two lists slab by slab at once, and the sum of what each says.
fn both(a: &mut [f32], sa: usize, b: &mut [f32], sb: usize, f: impl Fn(usize, &mut [f32], &mut [f32]) -> DVec3 + Sync + Send) -> DVec3 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        let all: Vec<DVec3> = a.par_chunks_mut(sa).zip(b.par_chunks_mut(sb)).enumerate().map(|(i, (a, b))| f(i, a, b)).collect();
        all.into_iter().sum()
    }
    #[cfg(target_arch = "wasm32")]
    a.chunks_mut(sa).zip(b.chunks_mut(sb)).enumerate().map(|(i, (a, b))| f(i, a, b)).sum()
}

/// The area a solid shows along x, by lines through it.
fn seen(skin: &Skin, cell: f64) -> f64 {
    let d = cell / 4.0;
    let (a, b) = (((skin.hi.y - skin.lo.y) / d).ceil() as usize, ((skin.hi.z - skin.lo.z) / d).ceil() as usize);
    let (da, db) = ((skin.hi.y - skin.lo.y) / a.max(1) as f64, (skin.hi.z - skin.lo.z) / b.max(1) as f64);
    let long = skin.hi.x - skin.lo.x + 2.0;
    crate::sparse::each(b, |k| {
        let mut hits = vec![];
        (0..a).filter(|j| {
            let p = DVec3::new(skin.lo.x - 1.0, skin.lo.y + (*j as f64 + 0.5) * da, skin.lo.z + (k as f64 + 0.5) * db);
            skin.hits(p, p + DVec3::X * long, &mut hits);
            !hits.is_empty()
        }).count()
    }).into_iter().sum::<usize>() as f64 * da * db
}
