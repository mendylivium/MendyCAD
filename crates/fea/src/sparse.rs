//! Large sparse equations: matrices of small blocks, and conjugate gradients
//! with several ever coarser copies of the problem to speed it up (smoothed
//! aggregation, which knows how a solid moves as one).

use glam::{DMat3, DVec3};

/// `f` for every index, on all the cores where there are any.
pub fn each<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        if n > 256 {
            return (0..n).into_par_iter().map(f).collect();
        }
    }
    (0..n).map(f).collect()
}

/// `f` on every piece of `step` values.
pub fn pieces(v: &mut [f64], step: usize, f: impl Fn(usize, &mut [f64]) + Sync + Send) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        if v.len() > 4096 {
            v.par_chunks_mut(step).enumerate().with_min_len(256).for_each(|(i, x)| f(i, x));
            return;
        }
    }
    v.chunks_mut(step).enumerate().for_each(|(i, x)| f(i, x));
}

pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        if a.len() > 20_000 {
            // (Always the same parts, so that the sum is always the same.)
            return a.par_chunks(8192).zip(b.par_chunks(8192)).map(|(a, b)| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>()).collect::<Vec<_>>().iter().sum();
        }
    }
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Rows of blocks, r high and c wide.
#[derive(Clone, Default)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub r: usize,
    pub c: usize,
    pub start: Vec<usize>,
    pub col: Vec<u32>,
    pub val: Vec<f64>,
}

impl Matrix {
    /// Zeros where the lists of columns say; each sorted.
    pub fn zeros(cols: usize, r: usize, c: usize, lists: Vec<Vec<u32>>) -> Self {
        let mut start = Vec::with_capacity(lists.len() + 1);
        start.push(0);
        let mut n = 0;
        for l in &lists {
            n += l.len();
            start.push(n);
        }
        let mut col = Vec::with_capacity(n);
        let rows = lists.len();
        lists.into_iter().for_each(|l| col.extend(l));
        Self { rows, cols, r, c, start, col, val: vec![0.0; n * r * c] }
    }

    pub fn row(&self, i: usize) -> std::ops::Range<usize> {
        self.start[i]..self.start[i + 1]
    }

    pub fn find(&self, i: usize, j: u32) -> Option<usize> {
        let r = self.row(i);
        self.col[r.clone()].binary_search(&j).ok().map(|k| r.start + k)
    }

    pub fn block(&self, k: usize) -> &[f64] {
        &self.val[k * self.r * self.c..(k + 1) * self.r * self.c]
    }

    pub fn add3(&mut self, i: usize, j: u32, m: DMat3) {
        let k = self.find(i, j).expect("a block that is not there") * 9;
        for a in 0..3 {
            for b in 0..3 {
                self.val[k + 3 * a + b] += m.col(b)[a];
            }
        }
    }

    pub fn times(&self, x: &[f64], y: &mut [f64]) {
        let (r, c) = (self.r, self.c);
        if r == 3 && c == 3 {
            pieces(y, 3, |i, y| {
                let mut s = [0.0; 3];
                for k in self.row(i) {
                    let v: &[f64; 9] = self.val[9 * k..9 * k + 9].try_into().unwrap();
                    let j = 3 * self.col[k] as usize;
                    let x: &[f64; 3] = x[j..j + 3].try_into().unwrap();
                    s[0] += v[0] * x[0] + v[1] * x[1] + v[2] * x[2];
                    s[1] += v[3] * x[0] + v[4] * x[1] + v[5] * x[2];
                    s[2] += v[6] * x[0] + v[7] * x[1] + v[8] * x[2];
                }
                y.copy_from_slice(&s);
            });
            return;
        }
        pieces(y, r, |i, y| {
            y.fill(0.0);
            for k in self.row(i) {
                let (v, x) = (self.block(k), &x[c * self.col[k] as usize..]);
                for a in 0..r {
                    y[a] += (0..c).map(|b| v[a * c + b] * x[b]).sum::<f64>();
                }
            }
        });
    }

    pub fn turned(&self) -> Self {
        let mut n = vec![0usize; self.cols + 1];
        self.col.iter().for_each(|j| n[*j as usize + 1] += 1);
        for i in 0..self.cols {
            n[i + 1] += n[i];
        }
        let start = n.clone();
        let (r, c) = (self.r, self.c);
        let mut col = vec![0u32; self.col.len()];
        let mut val = vec![0.0; self.val.len()];
        for i in 0..self.rows {
            for k in self.row(i) {
                let to = &mut n[self.col[k] as usize];
                col[*to] = i as u32;
                let v = self.block(k);
                for a in 0..r {
                    for b in 0..c {
                        val[*to * r * c + b * r + a] = v[a * c + b];
                    }
                }
                *to += 1;
            }
        }
        Self { rows: self.cols, cols: self.rows, r: c, c: r, start, col, val }
    }

    pub fn mul(&self, o: &Self) -> Self {
        let (r, m, c) = (self.r, self.c, o.c);
        let rows = each(self.rows, |i| {
            let mut col: Vec<u32> = self.row(i).flat_map(|k| o.col[o.row(self.col[k] as usize)].iter().copied()).collect();
            col.sort_unstable();
            col.dedup();
            let mut val = vec![0.0; col.len() * r * c];
            for k in self.row(i) {
                let v = self.block(k);
                for l in o.row(self.col[k] as usize) {
                    let to = col.binary_search(&o.col[l]).unwrap() * r * c;
                    let (w, out) = (o.block(l), &mut val[to..to + r * c]);
                    for a in 0..r {
                        for x in 0..m {
                            let q = v[a * m + x];
                            if q != 0.0 {
                                for b in 0..c {
                                    out[a * c + b] += q * w[x * c + b];
                                }
                            }
                        }
                    }
                }
            }
            (col, val)
        });
        let mut out = Self { rows: self.rows, cols: o.cols, r, c, start: vec![0], ..Default::default() };
        for (col, val) in rows {
            out.col.extend(col);
            out.val.extend(val);
            out.start.push(out.col.len());
        }
        out
    }

    /// The blocks on the diagonal, turned round (what cannot be is left 0).
    fn diagonal(&self) -> Vec<f64> {
        let r = self.r;
        each(self.rows, |i| self.find(i, i as u32).map_or_else(|| vec![0.0; r * r], |k| inverse(self.block(k), r))).concat()
    }
}

/// The inverse of a small symmetric block; rows that hold nothing stay 0.
fn inverse(m: &[f64], n: usize) -> Vec<f64> {
    let most = (0..n).map(|i| m[i * n + i].abs()).fold(0.0, f64::max);
    let mut a = m.to_vec();
    let mut b = vec![0.0; n * n];
    let dead: Vec<bool> = (0..n).map(|i| m[i * n + i] <= 1e-13 * most).collect();
    for i in 0..n {
        for j in 0..n {
            if dead[i] || dead[j] {
                a[i * n + j] = (i == j) as u8 as f64;
            }
            b[i * n + j] = (i == j) as u8 as f64;
        }
    }
    for i in 0..n {
        let p = (i..n).max_by(|x, y| a[x * n + i].abs().total_cmp(&a[y * n + i].abs())).unwrap();
        for j in 0..n {
            a.swap(i * n + j, p * n + j);
            b.swap(i * n + j, p * n + j);
        }
        let d = a[i * n + i];
        if d.abs() < 1e-300 {
            return vec![0.0; n * n];
        }
        for j in 0..n {
            a[i * n + j] /= d;
            b[i * n + j] /= d;
        }
        for k in 0..n {
            let f = a[k * n + i];
            if k != i && f != 0.0 {
                for j in 0..n {
                    a[k * n + j] -= f * a[i * n + j];
                    b[k * n + j] -= f * b[i * n + j];
                }
            }
        }
    }
    for i in 0..n {
        if dead[i] {
            b[i * n + i] = 0.0;
        }
    }
    b
}

fn blocks(d: &[f64], r: usize, x: &[f64], y: &mut [f64]) {
    pieces(y, r, |i, y| {
        let (d, x) = (&d[i * r * r..], &x[i * r..]);
        for a in 0..r {
            y[a] = (0..r).map(|b| d[a * r + b] * x[b]).sum();
        }
    });
}

/// A small dense one, solved outright (Cholesky).
pub struct Dense {
    pub n: usize,
    l: Vec<f64>,
}

impl Dense {
    pub fn new(mut a: Vec<f64>, n: usize) -> Self {
        let most = (0..n).map(|i| a[i * n + i]).fold(0.0, f64::max);
        for i in 0..n {
            for j in 0..=i {
                let s = a[i * n + j] - (0..j).map(|k| a[i * n + k] * a[j * n + k]).sum::<f64>();
                a[i * n + j] = if i == j { if s > 1e-12 * most { s.sqrt() } else { 1e150 } } else { s / a[j * n + j] };
            }
        }
        Self { n, l: a }
    }

    pub fn solve(&self, x: &mut [f64]) {
        let n = self.n;
        for i in 0..n {
            x[i] = (x[i] - (0..i).map(|k| self.l[i * n + k] * x[k]).sum::<f64>()) / self.l[i * n + i];
        }
        for i in (0..n).rev() {
            x[i] /= self.l[i * n + i];
            let v = x[i];
            for k in 0..i {
                x[k] -= self.l[i * n + k] * v;
            }
        }
    }
}

struct Level {
    a: Matrix,
    /// The inverse of its diagonal, and how much that amplifies at most.
    d: Vec<f64>,
    most: f64,
    down: Option<(Matrix, Matrix)>,
}

/// Coarser and coarser copies of a matrix.
pub struct Grids {
    levels: Vec<Level>,
    last: Dense,
}

impl Grids {
    /// `first`: how the points of the first coarser one give those of the
    /// finest; `at` where those are. Without places the unknowns are
    /// single numbers (temperatures).
    pub fn new(a: Matrix, first: Option<Matrix>, at: &[DVec3]) -> Self {
        let mut levels = vec![];
        let solid = a.r == 3;
        let mut a = a;
        let mut ways: Vec<f64> = vec![];
        let mut k = 0;
        if let Some(p) = first {
            let next = Level::with(a, p);
            a = next.1;
            levels.push(next.0);
        }
        // How a solid moves as one, at the points of this level.
        if solid {
            let m = at.iter().sum::<DVec3>() / at.len().max(1) as f64;
            let s = 1.0 / at.iter().map(|p| p.distance(m)).fold(1e-300, f64::max);
            k = 6;
            ways = at.iter().flat_map(|p| {
                let p = (*p - m) * s;
                [1.0, 0.0, 0.0, 0.0, p.z, -p.y, 0.0, 1.0, 0.0, -p.z, 0.0, p.x, 0.0, 0.0, 1.0, p.y, -p.x, 0.0]
            }).collect();
        } else {
            k += 1;
            ways.resize(a.rows, 1.0);
        }
        while a.rows * a.r > 700 && levels.len() < 12 {
            let (t, coarse) = gathered(&a, &ways, k);
            if t.cols * k > a.rows * a.r * 9 / 10 {
                break;
            }
            // Smoothed once: P = (1 - w D^-1 A) T.
            let d = a.diagonal();
            let w = 4.0 / 3.0 / largest(&a, &d);
            let mut s = a.clone();
            let r = a.r;
            for i in 0..a.rows {
                for q in a.row(i) {
                    let b = a.block(q);
                    for x in 0..r {
                        for y in 0..r {
                            let v: f64 = (0..r).map(|z| d[i * r * r + x * r + z] * b[z * r + y]).sum();
                            s.val[q * r * r + x * r + y] = -w * v + if a.col[q] as usize == i && x == y { 1.0 } else { 0.0 };
                        }
                    }
                }
            }
            let next = Level::with(a, s.mul(&t));
            a = next.1;
            levels.push(next.0);
            ways = coarse;
        }
        let n = a.rows * a.r;
        let mut full = vec![0.0; n * n];
        for i in 0..a.rows {
            for q in a.row(i) {
                for x in 0..a.r {
                    for y in 0..a.r {
                        full[(i * a.r + x) * n + a.col[q] as usize * a.r + y] = a.block(q)[x * a.r + y];
                    }
                }
            }
        }
        if n > 6000 {
            // (Cannot be made smaller: left to the smoothing alone.)
            let d = a.diagonal();
            let most = largest(&a, &d);
            levels.push(Level { a, d, most, down: None });
            return Self { levels, last: Dense { n: 0, l: vec![] } };
        }
        Self { levels, last: Dense::new(full, n) }
    }

    pub fn apply(&self, f: &[f64]) -> Vec<f64> {
        self.cycle(0, f)
    }

    fn cycle(&self, at: usize, f: &[f64]) -> Vec<f64> {
        let Some(l) = self.levels.get(at) else {
            let mut x = f.to_vec();
            self.last.solve(&mut x);
            return x;
        };
        let mut x = vec![0.0; f.len()];
        l.smooth(f, &mut x, true);
        if let Some((up, down)) = &l.down {
            let mut r = vec![0.0; f.len()];
            l.a.times(&x, &mut r);
            r.iter_mut().zip(f).for_each(|(r, f)| *r = f - *r);
            let mut c = vec![0.0; down.rows * down.r];
            down.times(&r, &mut c);
            let e = self.cycle(at + 1, &c);
            up.times(&e, &mut r);
            x.iter_mut().zip(&r).for_each(|(x, r)| *x += r);
            l.smooth(f, &mut x, false);
        }
        x
    }
}

impl Level {
    fn with(a: Matrix, p: Matrix) -> (Self, Matrix) {
        let q = p.turned();
        let mut c = q.mul(&a.mul(&p));
        // What nothing holds gets something to stand on.
        for i in 0..c.rows {
            if let Some(k) = c.find(i, i as u32) {
                let r = c.r;
                let most = (0..r).map(|x| c.val[k * r * r + x * r + x]).fold(0.0, f64::max).max(1e-300);
                for x in 0..r {
                    let v = &mut c.val[k * r * r + x * r + x];
                    if *v <= 1e-12 * most {
                        *v = most;
                    }
                }
            }
        }
        let d = a.diagonal();
        let most = largest(&a, &d);
        (Self { a, d, most, down: Some((p, q)) }, c)
    }

    /// Chebyshev's way: the short waves are taken out.
    fn smooth(&self, f: &[f64], x: &mut [f64], fresh: bool) {
        let n = f.len();
        let (hi, lo) = (1.1 * self.most, 1.1 * self.most / 12.0);
        let (mid, half) = ((hi + lo) / 2.0, (hi - lo) / 2.0);
        let mut r = f.to_vec();
        let mut y = vec![0.0; n];
        if !fresh {
            self.a.times(x, &mut y);
            r.iter_mut().zip(&y).for_each(|(r, y)| *r -= y);
        }
        let mut z = vec![0.0; n];
        blocks(&self.d, self.a.r, &r, &mut z);
        let mut p: Vec<f64> = z.iter().map(|z| z / mid).collect();
        let mut rho = half / mid;
        for i in 0..3 {
            x.iter_mut().zip(&p).for_each(|(x, p)| *x += p);
            if i == 2 {
                break;
            }
            self.a.times(&p, &mut y);
            r.iter_mut().zip(&y).for_each(|(r, y)| *r -= y);
            blocks(&self.d, self.a.r, &r, &mut z);
            let next = 1.0 / (2.0 * mid / half - rho);
            p.iter_mut().zip(&z).for_each(|(p, z)| *p = next * rho * *p + 2.0 * next / half * z);
            rho = next;
        }
    }
}

/// The largest factor of D^-1 A.
fn largest(a: &Matrix, d: &[f64]) -> f64 {
    let n = a.rows * a.r;
    let mut x: Vec<f64> = (0..n).map(|i| 1.0 + ((i as u64).wrapping_mul(2_654_435_761) % 1000) as f64 / 1000.0 * if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
    let (mut y, mut z) = (vec![0.0; n], vec![0.0; n]);
    let mut most = 1.0;
    for _ in 0..12 {
        let l = dot(&x, &x).sqrt().max(1e-300);
        x.iter_mut().for_each(|x| *x /= l);
        a.times(&x, &mut y);
        blocks(d, a.r, &y, &mut z);
        most = dot(&z, &z).sqrt();
        std::mem::swap(&mut x, &mut z);
    }
    most * 1.05
}

/// Points taken together by neighbourhoods: how the groups move them, and
/// the ways of moving as one for the groups.
fn gathered(a: &Matrix, ways: &[f64], k: usize) -> (Matrix, Vec<f64>) {
    let (n, r) = (a.rows, a.r);
    let size = |q: usize| a.block(q).iter().map(|v| v * v).sum::<f64>();
    let own: Vec<f64> = (0..n).map(|i| a.find(i, i as u32).map_or(0.0, size).sqrt()).collect();
    let strong = |i: usize, q: usize| { let j = a.col[q] as usize; j != i && size(q) > 4e-4 * own[i] * own[j] };
    let mut of = vec![u32::MAX; n];
    let mut groups = 0u32;
    for i in 0..n {
        if of[i] == u32::MAX && a.row(i).all(|q| !strong(i, q) || of[a.col[q] as usize] == u32::MAX) && a.row(i).filter(|q| strong(i, *q)).count() > 1 {
            of[i] = groups;
            a.row(i).filter(|q| strong(i, *q)).for_each(|q| of[a.col[q] as usize] = groups);
            groups += 1;
        }
    }
    let first = of.clone();
    for i in 0..n {
        if of[i] == u32::MAX && let Some(q) = a.row(i).filter(|q| strong(i, *q) && first[a.col[*q] as usize] != u32::MAX).max_by(|x, y| size(*x).total_cmp(&size(*y))) {
            of[i] = first[a.col[q] as usize];
        }
    }
    for i in 0..n {
        if of[i] == u32::MAX {
            of[i] = groups;
            a.row(i).filter(|q| strong(i, *q)).for_each(|q| {
                let j = a.col[q] as usize;
                if of[j] == u32::MAX {
                    of[j] = groups;
                }
            });
            groups += 1;
        }
    }
    let mut list = vec![vec![]; groups as usize];
    of.iter().enumerate().for_each(|(i, g)| list[*g as usize].push(i));
    let mut t = Matrix::zeros(groups as usize, r, k, of.iter().map(|g| vec![*g]).collect());
    let mut coarse = vec![0.0; groups as usize * k * k];
    for (g, l) in list.iter().enumerate() {
        // The ways of the group at right angles to each other (twice, for
        // good measure).
        let m = l.len() * r;
        let mut q: Vec<Vec<f64>> = (0..k).map(|c| l.iter().flat_map(|i| (0..r).map(move |x| ways[(i * r + x) * k + c])).collect()).collect();
        for c in 0..k {
            let was = q[c].iter().map(|x| x * x).sum::<f64>().sqrt();
            for _ in 0..2 {
                for b in 0..c {
                    let s: f64 = (0..m).map(|x| q[b][x] * q[c][x]).sum();
                    coarse[g * k * k + b * k + c] += s;
                    for x in 0..m {
                        q[c][x] -= s * q[b][x];
                    }
                }
            }
            let len = q[c].iter().map(|x| x * x).sum::<f64>().sqrt();
            if len > 1e-8 * was.max(1e-300) {
                coarse[g * k * k + c * k + c] = len;
                q[c].iter_mut().for_each(|x| *x /= len);
            } else {
                q[c].fill(0.0);
            }
        }
        for (e, i) in l.iter().enumerate() {
            for x in 0..r {
                for c in 0..k {
                    t.val[(i * r + x) * k + c] = q[c][e * r + x];
                }
            }
        }
    }
    (t, coarse)
}

/// Conjugate gradients. The answer, how many turns, and how far off it is
/// still; `stop` is asked every turn, with how far it is (0 to 1).
pub fn solve(a: &dyn Fn(&[f64], &mut [f64]), grids: &Grids, f: &[f64], x: &mut [f64], near: f64, most: usize, stop: &dyn Fn(f64) -> bool) -> Result<(usize, f64), String> {
    let n = f.len();
    let whole = dot(f, f).sqrt();
    if whole == 0.0 {
        x.fill(0.0);
        return Ok((0, 0.0));
    }
    let mut y = vec![0.0; n];
    a(x, &mut y);
    let mut r: Vec<f64> = f.iter().zip(&y).map(|(f, y)| f - y).collect();
    let mut z = grids.apply(&r);
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut off = dot(&r, &r).sqrt() / whole;
    for i in 0..most {
        if off < near {
            return Ok((i, off));
        }
        if stop((off.max(near).ln() / near.ln()).clamp(0.0, 1.0)) {
            return Err("Stopped.".into());
        }
        a(&p, &mut y);
        let s = dot(&p, &y);
        if s.is_nan() || s <= 0.0 {
            return Err("The equations could not be solved: something is not held firmly enough.".into());
        }
        let s = rz / s;
        x.iter_mut().zip(&p).for_each(|(x, p)| *x += s * p);
        r.iter_mut().zip(&y).for_each(|(r, y)| *r -= s * y);
        z = grids.apply(&r);
        let next = dot(&r, &z);
        let b = next / rz;
        rz = next;
        p.iter_mut().zip(&z).for_each(|(p, z)| *p = z + b * *p);
        off = dot(&r, &r).sqrt() / whole;
    }
    Ok((most, off))
}
