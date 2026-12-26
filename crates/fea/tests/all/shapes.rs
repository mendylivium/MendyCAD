//! Solids for the tests, as triangles with the edges between their faces.
use mendy_fea::{DVec3, Shape};
use std::f64::consts::TAU;

pub fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn quad(s: &mut Shape, p: [DVec3; 4], f: u32) {
    s.triangles.extend([[p[0], p[1], p[2]], [p[0], p[2], p[3]]]);
    s.face.extend([f, f]);
}

/// Faces: 0 x low, 1 x high, 2 y low, 3 y high, 4 z low, 5 z high.
pub fn block(lo: DVec3, hi: DVec3) -> Shape {
    let mut s = Shape::default();
    let p = |i: usize| v(if i & 1 > 0 { hi.x } else { lo.x }, if i & 2 > 0 { hi.y } else { lo.y }, if i & 4 > 0 { hi.z } else { lo.z });
    for (f, q) in [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]].into_iter().enumerate() {
        quad(&mut s, q.map(p), f as u32);
    }
    let of = |i: usize, k: usize| (2 * k + (i >> k & 1)) as u32;
    for i in 0..8usize {
        for k in 0..3 {
            let j = i | 1 << k;
            if j != i {
                s.edges.push((vec![p(i), p(j)], (0..3).filter(|m| *m != k).map(|m| of(i, m)).collect()));
            }
        }
    }
    s
}

/// A pipe or (inner 0) a rod along x. Faces: 0 start, 1 end, 2 outer, 3 inner.
pub fn pipe(length: f64, outer: f64, inner: f64, n: usize) -> Shape {
    let mut s = Shape::default();
    let at = |x: f64, r: f64, i: usize| { let a = TAU * (i % n) as f64 / n as f64; v(x, r * a.cos(), r * a.sin()) };
    for i in 0..n {
        quad(&mut s, [at(0., outer, i), at(length, outer, i), at(length, outer, i + 1), at(0., outer, i + 1)].map(|p| p), 2);
        if inner > 0. {
            quad(&mut s, [at(0., inner, i + 1), at(length, inner, i + 1), at(length, inner, i), at(0., inner, i)], 3);
        }
        for (x, f) in [(0., 0), (length, 1)] {
            quad(&mut s, [at(x, inner, i), at(x, outer, i), at(x, outer, i + 1), at(x, inner, i + 1)], f);
        }
    }
    // (Their way round does not matter.)
    for (x, f) in [(0., 0), (length, 1)] {
        s.edges.push(((0..=n).map(|i| at(x, outer, i)).collect(), vec![f, 2]));
        if inner > 0. {
            s.edges.push(((0..=n).map(|i| at(x, inner, i)).collect(), vec![f, 3]));
        }
    }
    s
}

pub fn globe(r: f64, n: usize) -> Shape {
    let mut s = Shape::default();
    let at = |i: usize, j: usize| { let (a, b) = (TAU * (i % n) as f64 / n as f64, std::f64::consts::PI * j as f64 / (n / 2) as f64); v(r * a.cos() * b.sin(), r * a.sin() * b.sin(), r * b.cos()) };
    for i in 0..n {
        for j in 0..n / 2 {
            quad(&mut s, [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)], 0);
        }
    }
    s
}

/// A quarter of a square plate (half its side w, thick t) with a hole of
/// radius r in its corner. Faces: 0 x = 0, 1 x = w, 2 y = 0, 3 y = w,
/// 4 below, 5 above, 6 the hole.
pub fn quarter(w: f64, r: f64, t: f64, n: usize) -> Shape {
    let mut s = Shape::default();
    let ang = |i: usize| TAU / 4. * i as f64 / n as f64;
    let inn = |i: usize, z: f64| v(r * ang(i).cos(), r * ang(i).sin(), z);
    let out = |i: usize, z: f64| { let (c, d) = (ang(i).cos(), ang(i).sin()); let k = w / c.max(d); v(if i == n { 0. } else { c * k }, if i == 0 { 0. } else { d * k }, z) };
    for i in 0..n {
        for (z, f) in [(0., 4), (t, 5)] {
            quad(&mut s, [inn(i, z), out(i, z), out(i + 1, z), inn(i + 1, z)], f);
        }
        quad(&mut s, [inn(i, 0.), inn(i, t), inn(i + 1, t), inn(i + 1, 0.)], 6);
        quad(&mut s, [out(i, 0.), out(i, t), out(i + 1, t), out(i + 1, 0.)], if i < n / 2 { 1 } else { 3 });
    }
    quad(&mut s, [inn(0, 0.), out(0, 0.), out(0, t), inn(0, t)], 2);
    quad(&mut s, [inn(n, 0.), out(n, 0.), out(n, t), inn(n, t)], 0);
    for (z, f) in [(0., 4), (t, 5)] {
        s.edges.push(((0..=n).map(|i| inn(i, z)).collect(), vec![f, 6]));
        for (p, q, g) in [(inn(0, z), out(0, z), 2), (out(0, z), v(w, w, z), 1), (v(w, w, z), out(n, z), 3), (out(n, z), inn(n, z), 0)] {
            s.edges.push((vec![p, q], vec![f, g]));
        }
    }
    for (p, f) in [(inn(0, 0.), [2, 6]), (inn(n, 0.), [0, 6]), (out(0, 0.), [1, 2]), (v(w, w, 0.), [1, 3]), (out(n, 0.), [0, 3])] {
        s.edges.push((vec![p, p + v(0., 0., t)], f.to_vec()));
    }
    s
}
