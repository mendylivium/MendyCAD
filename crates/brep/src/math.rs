//! Frames, similarity transforms, boxes and the few numerical tools that the
//! rest of the kernel is built from. Every tolerance is here.

use glam::{DMat3, DVec2, DVec3};
pub use std::f64::consts::{PI, TAU};

/// Two points nearer than this are the same point.
pub const TOL: f64 = 1e-6;
/// How far from an edge or a face a point may be and still count as on it,
/// when bodies are put together: imported shapes are no better than this.
pub const ON: f64 = 5e-6;
/// Two directions are parallel when the sine between them is below this.
pub const ANG: f64 = 1e-9;

/// A right-handed frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub o: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
}

/// A direction square to `z`, where round things start when nothing else says
/// where: files remember round edges by the point they start at, so this must
/// stay as it is. Square to the axis `z` leans to least.
pub fn beside(z: DVec3) -> DVec3 {
    let (x, y, w) = (z.x.abs(), z.y.abs(), z.z.abs());
    let d = if y <= x && y <= w {
        if x > w { DVec3::new(-z.z, 0.0, z.x) } else { DVec3::new(z.z, 0.0, -z.x) }
    } else if x <= y && x <= w {
        if y > w { DVec3::new(0.0, -z.z, z.y) } else { DVec3::new(0.0, z.z, -z.y) }
    } else if x > y {
        DVec3::new(-z.y, z.x, 0.0)
    } else {
        DVec3::new(z.y, -z.x, 0.0)
    };
    d.normalize()
}

impl Frame {
    pub const WORLD: Frame = Frame { o: DVec3::ZERO, x: DVec3::X, y: DVec3::Y, z: DVec3::Z };
    pub fn new(o: DVec3, z: DVec3) -> Frame {
        let z = z.normalize();
        Frame::with_x(o, z, beside(z))
    }
    /// `x` need not be square to `z`.
    pub fn with_x(o: DVec3, z: DVec3, x: DVec3) -> Frame {
        let z = z.normalize();
        let x = (x - z * x.dot(z)).try_normalize().unwrap_or_else(|| beside(z));
        Frame { o, x, y: z.cross(x), z }
    }
    /// In coordinates of the frame.
    pub fn local(&self, p: DVec3) -> DVec3 {
        let d = p - self.o;
        DVec3::new(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }
    pub fn world(&self, p: DVec3) -> DVec3 {
        self.o + self.x * p.x + self.y * p.y + self.z * p.z
    }
    /// The direction at an angle about z.
    pub fn at(&self, a: f64) -> DVec3 {
        let (s, c) = a.sin_cos();
        self.x * c + self.y * s
    }
    pub fn angle(&self, p: DVec3) -> f64 {
        let d = p - self.o;
        let a = d.dot(self.y).atan2(d.dot(self.x));
        if a < 0.0 { a + TAU } else { a }
    }
}

/// A similarity: a rotation or a mirroring, a scale and a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tr {
    /// Orthonormal; its determinant is -1 for a mirroring.
    pub m: DMat3,
    pub s: f64,
    pub t: DVec3,
}

impl Tr {
    pub fn translation(t: DVec3) -> Tr {
        Tr { m: DMat3::IDENTITY, s: 1.0, t }
    }
    pub fn rotation(o: DVec3, axis: DVec3, angle: f64) -> Tr {
        let m = DMat3::from_axis_angle(axis.normalize(), angle);
        Tr { m, s: 1.0, t: o - m * o }
    }
    pub fn scaling(o: DVec3, s: f64) -> Tr {
        if s < 0.0 { Tr { m: DMat3::from_diagonal(DVec3::splat(-1.0)), s: -s, t: o * (1.0 - s) } } else { Tr { m: DMat3::IDENTITY, s, t: o * (1.0 - s) } }
    }
    pub fn mirroring(o: DVec3, n: DVec3) -> Tr {
        let n = n.normalize();
        let m = DMat3::IDENTITY - DMat3::from_cols(n * (2.0 * n.x), n * (2.0 * n.y), n * (2.0 * n.z));
        Tr { m, s: 1.0, t: o - m * o }
    }
    pub fn mirrors(&self) -> bool {
        self.m.determinant() < 0.0
    }
    pub fn p(&self, p: DVec3) -> DVec3 {
        self.m * p * self.s + self.t
    }
    /// A direction, its length kept.
    pub fn d(&self, d: DVec3) -> DVec3 {
        self.m * d
    }
    /// A frame whose x and y go where they go (for curves).
    pub fn curve_frame(&self, f: &Frame) -> Frame {
        let (x, y) = (self.d(f.x), self.d(f.y));
        Frame { o: self.p(f.o), x, y, z: x.cross(y) }
    }
    /// A frame whose x and z go where they go (for surfaces).
    pub fn surf_frame(&self, f: &Frame) -> Frame {
        let (x, z) = (self.d(f.x), self.d(f.z));
        Frame { o: self.p(f.o), x, y: z.cross(x), z }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bbox {
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Bbox {
    pub const EMPTY: Bbox = Bbox { lo: DVec3::INFINITY, hi: DVec3::NEG_INFINITY };
    pub fn of(pts: impl IntoIterator<Item = DVec3>) -> Bbox {
        pts.into_iter().fold(Bbox::EMPTY, |b, p| b.with(p))
    }
    pub fn with(self, p: DVec3) -> Bbox {
        Bbox { lo: self.lo.min(p), hi: self.hi.max(p) }
    }
    pub fn join(self, o: Bbox) -> Bbox {
        Bbox { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }
    pub fn meet(self, o: Bbox) -> Bbox {
        Bbox { lo: self.lo.max(o.lo), hi: self.hi.min(o.hi) }
    }
    pub fn grow(self, d: f64) -> Bbox {
        Bbox { lo: self.lo - DVec3::splat(d), hi: self.hi + DVec3::splat(d) }
    }
    pub fn touches(&self, o: &Bbox) -> bool {
        self.lo.cmple(o.hi).all() && o.lo.cmple(self.hi).all()
    }
    pub fn has(&self, p: DVec3) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }
    pub fn is_empty(&self) -> bool {
        self.lo.cmpgt(self.hi).any()
    }
    pub fn size(&self) -> f64 {
        if self.is_empty() { 0.0 } else { (self.hi - self.lo).length() }
    }
    pub fn mid(&self) -> DVec3 {
        (self.lo + self.hi) * 0.5
    }
    pub fn corners(&self) -> [DVec3; 8] {
        std::array::from_fn(|i| DVec3::new(if i & 1 == 0 { self.lo.x } else { self.hi.x }, if i & 2 == 0 { self.lo.y } else { self.hi.y }, if i & 4 == 0 { self.lo.z } else { self.hi.z }))
    }
    /// Distance from a point: zero inside.
    pub fn dist(&self, p: DVec3) -> f64 {
        (self.lo - p).max(p - self.hi).max(DVec3::ZERO).length()
    }
}

/// `x` moved by whole periods to be nearest to `to`.
pub fn near(x: f64, to: f64, period: f64) -> f64 {
    let n = (to - x) / period;
    if n.abs() < 0.5 {
        return x;
    }
    // (Rounded by hand: asked for millions of times.)
    x + ((n.abs() + 0.5) as i64 as f64).copysign(n) * period
}

/// `x` moved by whole periods into `[from, from + period)`.
pub fn wrap(x: f64, from: f64, period: f64) -> f64 {
    let r = from + (x - from).rem_euclid(period);
    if r >= from + period { from } else { r }
}

pub fn cross2(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// The angle from `a` to `b` about `n`, from 0 to a full turn.
pub fn angle_about(n: DVec3, a: DVec3, b: DVec3) -> f64 {
    let x = n.cross(a).dot(b).atan2(a.dot(b) - a.dot(n) * b.dot(n));
    if x < 0.0 { x + TAU } else { x }
}

/// The same with three, for many short pieces.
pub const GAUSS3: [(f64, f64); 3] = [(0.112701665379258311, 5.0 / 18.0), (0.5, 8.0 / 18.0), (0.887298334620741689, 5.0 / 18.0)];

/// Nodes and weights of the 8 point Gauss-Legendre rule on [0, 1].
pub const GAUSS5: [(f64, f64); 5] = [
    (0.046910077030668018, 0.118463442528094544),
    (0.230765344947158454, 0.239314335249683234),
    (0.5, 0.284444444444444444),
    (0.769234655052841546, 0.239314335249683234),
    (0.953089922969331982, 0.118463442528094544),
];
pub const GAUSS8: [(f64, f64); 8] = [
    (0.019855071751231884, 0.05061426814518813),
    (0.10166676129318664, 0.11119051722668724),
    (0.2372337950418355, 0.15685332293894363),
    (0.4082826787521751, 0.18134189168918100),
    (0.5917173212478249, 0.18134189168918100),
    (0.7627662049581645, 0.15685332293894363),
    (0.8983332387068134, 0.11119051722668724),
    (0.9801449282487682, 0.05061426814518813),
];

/// A root of `f` between `a` and `b`, where it has opposite signs.
pub fn bisect(mut a: f64, mut b: f64, mut fa: f64, f: impl Fn(f64) -> f64) -> f64 {
    let mut fb = f(b);
    let (mut side, mut m, mut last) = (0, a, f64::NAN);
    for i in 0..200 {
        if fa == 0.0 {
            return a;
        }
        if fb == 0.0 {
            return b;
        }
        // False position (Illinois), halved now and then to be sure.
        m = if i % 8 == 7 { 0.5 * (a + b) } else { (a * fb - b * fa) / (fb - fa) };
        if !m.is_finite() || m <= a.min(b) || m >= a.max(b) {
            m = 0.5 * (a + b);
        }
        let fm = f(m);
        // There, or no longer getting on.
        let still = (m - last).abs() <= 4e-16 * m.abs().max(1e-3);
        last = m;
        if fm == 0.0 || still || (b - a).abs() <= 1e-15 * (a.abs() + b.abs()).max(1e-3) {
            return m;
        }
        if (fm > 0.0) == (fb > 0.0) {
            (b, fb) = (m, fm);
            if side == -1 {
                fa *= 0.5;
            }
            side = -1;
        } else {
            (a, fa) = (m, fm);
            if side == 1 {
                fb *= 0.5;
            }
            side = 1;
        }
    }
    m
}

/// Where `f` is least between `a` and `b` (one valley).
pub fn least(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64) -> f64 {
    const G: f64 = 0.618_033_988_749_894_9;
    let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..80 {
        if (b - a).abs() < 1e-11 * (1.0 + a.abs() + b.abs()) {
            break;
        }
        if fc < fd {
            (b, d, fd) = (d, c, fc);
            c = b - G * (b - a);
            fc = f(c);
        } else {
            (a, c, fc) = (c, d, fd);
            d = a + G * (b - a);
            fd = f(d);
        }
    }
    0.5 * (a + b)
}

/// The shortest `x` with `n[i] . x = d[i]`, for one, two or three planes.
/// `None` when they do not meet well.
pub fn planes(n: &[DVec3], d: &[f64]) -> Option<DVec3> {
    match n {
        [a] => Some(*a * (d[0] / a.length_squared())),
        [a, b] => {
            let c = a.cross(*b);
            let l = c.length_squared();
            if l < 1e-18 * a.length_squared() * b.length_squared() {
                return None;
            }
            Some((b.cross(c) * d[0] + c.cross(*a) * d[1]) / l)
        }
        [a, b, c] => {
            let det = a.dot(b.cross(*c));
            if det.abs() < 1e-12 * a.length() * b.length() * c.length() {
                return None;
            }
            Some((b.cross(*c) * d[0] + c.cross(*a) * d[1] + a.cross(*b) * d[2]) / det)
        }
        _ => None,
    }
}

/// Solve a dense system with partial pivoting; several right-hand sides.
pub fn solve(a: &mut [Vec<f64>], b: &mut [DVec3]) -> bool {
    let n = a.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        if a[p][c].abs() < 1e-14 {
            return false;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] = b[r] - b[c] * f;
            }
        }
    }
    for c in (0..n).rev() {
        for k in c + 1..n {
            b[c] = b[c] - b[k] * a[c][k];
        }
        b[c] /= a[c][c];
    }
    true
}

/// A tridiagonal system (`lo[0]` and `up[n-1]` unused).
pub fn tridiagonal(lo: &[f64], di: &[f64], up: &[f64], b: &mut [DVec3]) {
    let n = di.len();
    let mut c = vec![0.0; n];
    let mut m = di[0];
    b[0] /= m;
    for i in 1..n {
        c[i - 1] = up[i - 1] / m;
        m = di[i] - lo[i] * c[i - 1];
        b[i] = (b[i] - b[i - 1] * lo[i]) / m;
    }
    for i in (0..n - 1).rev() {
        b[i] = b[i] - b[i + 1] * c[i];
    }
}
