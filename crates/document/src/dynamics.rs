//! Movement by forces: bodies with mass, held together by mates, moved by
//! motors, weight, springs and pushes, and stopped by what they touch.
//! Millimetres, seconds, newtons, tonnes.

use glam::{DMat3, DQuat, DVec3};

use crate::assembly::{Drive, HOLDS, MateKind, Pose, Rigid, System, Tie, reach};
use crate::motion::{Engine, Stuck, Track, Value};

/// What a body weighs, and how hard it is to turn about its middle of mass
/// (`Rigid::pivot`), in its own directions.
#[derive(Clone, Copy, Debug)]
pub struct Weight {
    pub mass: f64,
    pub turn: DMat3,
}

/// A place where two bodies touch, or nearly.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub a: usize,
    /// None: something that never moves.
    pub b: Option<usize>,
    pub at: DVec3,
    /// From b to a.
    pub up: DVec3,
    pub gap: f64,
}

#[derive(Clone, Debug)]
pub enum Act {
    /// A force at a place of a body, or a moment on it (`turn`), along a
    /// direction of its own or (`world`) of the space.
    Push { body: usize, at: DVec3, along: DVec3, world: bool, turn: bool, much: f64, start: f64, end: f64 },
    /// Between places of two bodies: the rate, its length without load, the
    /// shortest it can be, and N s/mm against its speed.
    Spring { a: (Option<usize>, DVec3), b: (Option<usize>, DVec3), rate: f64, free: f64, solid: f64, damping: f64 },
}

/// How much is needed over a stretch of time, on average.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needs {
    /// N, or N mm of those that turn, by motor.
    pub motors: Vec<f64>,
    /// What each mate bears, N.
    pub ties: Vec<f64>,
    /// What touching bodies press with, N, and the most in one step.
    pub touch: f64,
    pub peak: f64,
    /// N mm: of the movement, and of the height and the springs.
    pub energy: (f64, f64),
}

pub struct World {
    pub t: f64,
    pub bodies: Vec<Rigid>,
    pub weights: Vec<Weight>,
    /// Of the middle of mass, mm/s; and rad/s.
    pub speed: Vec<(DVec3, DVec3)>,
    pub ties: Vec<Tie>,
    pub engines: Vec<Engine>,
    pub values: Vec<Track>,
    pub acts: Vec<Act>,
    /// mm/s2
    pub gravity: DVec3,
    pub friction: f64,
    /// 0: nothing comes back, 1: all.
    pub bounce: f64,
    /// The longest step.
    pub step: f64,
    pub needs: Needs,
    running: Vec<Option<Drive>>,
    began: bool,
}

/// One row: what it is wrong by, and how it changes with six numbers of
/// each of the bodies it is about.
struct Row {
    off: f64,
    on: Vec<(usize, [f64; 6])>,
}

impl Row {
    fn of(&self, v: &[[f64; 6]]) -> f64 {
        self.on.iter().map(|(b, j)| (0..6).map(|k| j[k] * v[*b][k]).sum::<f64>()).sum()
    }
}

/// Inverse masses in space.
fn lightness(b: &Rigid, w: &Weight) -> (f64, DMat3) {
    if b.fixed {
        return (0.0, DMat3::ZERO);
    }
    let q = DMat3::from_quat(b.pose.q);
    (1.0 / w.mass, q * w.turn.inverse() * q.transpose())
}

fn eased((m, i): &(f64, DMat3), j: &[f64; 6]) -> [f64; 6] {
    let w = *i * DVec3::new(j[3], j[4], j[5]);
    [j[0] * m, j[1] * m, j[2] * m, w.x, w.y, w.z]
}

fn times(a: &Row, light: &[Vec<(usize, [f64; 6])>], b: usize) -> f64 {
    a.on.iter().map(|(x, j)| light[b].iter().filter(|y| y.0 == *x).map(|y| (0..6).map(|k| j[k] * y.1[k]).sum::<f64>()).sum::<f64>()).sum()
}

/// L of a positive matrix, in place (lower part).
fn split(a: &mut [f64], n: usize) {
    for j in 0..n {
        for k in 0..j {
            let f = a[j * n + k];
            if f != 0.0 {
                for i in j..n {
                    a[i * n + j] -= a[i * n + k] * f;
                }
            }
        }
        let d = a[j * n + j].max(1e-300).sqrt();
        (j..n).for_each(|i| a[i * n + j] /= d);
    }
}

fn down(l: &[f64], n: usize, x: &mut [f64]) {
    for i in 0..n {
        let s: f64 = (0..i).map(|k| l[i * n + k] * x[k]).sum();
        x[i] = (x[i] - s) / l[i * n + i];
    }
}

fn up(l: &[f64], n: usize, x: &mut [f64]) {
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| l[k * n + i] * x[k]).sum();
        x[i] = (x[i] - s) / l[i * n + i];
    }
}

impl World {
    /// Where everything is now must satisfy the mates.
    pub fn new(bodies: Vec<Rigid>, weights: Vec<Weight>, ties: Vec<Tie>, engines: Vec<Engine>) -> World {
        // (Next to no mass would need no force, and next to no step.)
        let most = weights.iter().map(|w| w.mass).fold(1e-12, f64::max);
        let weights = weights.into_iter().map(|w| {
            let mass = w.mass.max(most * 1e-7);
            // A ball of a hundredth of a millimetre at least.
            Weight { mass, turn: w.turn + DMat3::IDENTITY * (mass * 1e-4) }
        }).collect();
        let n = engines.len();
        World { t: 0.0, speed: vec![Default::default(); bodies.len()], bodies, weights, ties, engines, values: vec![], acts: vec![], gravity: DVec3::ZERO, friction: 0.0, bounce: 0.0, step: 5e-4, needs: Needs::default(), running: vec![None; n], began: false }
    }

    fn place(&self, bodies: &[Rigid], x: (Option<usize>, DVec3)) -> (DVec3, DVec3) {
        let Some(b) = x.0 else { return (x.1, DVec3::ZERO) };
        let p = bodies[b].pose.point(x.1);
        let (v, w) = self.speed[b];
        (p, v + w.cross(p - bodies[b].pose.point(bodies[b].pivot)))
    }

    /// Forces and moments on each body.
    fn forces(&self) -> Vec<(DVec3, DVec3)> {
        let mut f: Vec<(DVec3, DVec3)> = self.weights.iter().map(|w| (self.gravity * w.mass, DVec3::ZERO)).collect();
        let mut push = |b: Option<usize>, p: DVec3, x: DVec3| if let Some(b) = b {
            f[b].0 += x;
            f[b].1 += (p - self.bodies[b].pose.point(self.bodies[b].pivot)).cross(x);
        };
        for a in &self.acts {
            match a {
                Act::Push { body, at, along, world, turn: false, much, start, end } if self.t >= *start && self.t < *end => {
                    let d = if *world { *along } else { self.bodies[*body].pose.dir(*along) };
                    push(Some(*body), self.bodies[*body].pose.point(*at), d.normalize_or_zero() * *much);
                }
                Act::Spring { a, b, rate, free, solid, damping } => {
                    let ((p, v), (q, w)) = (self.place(&self.bodies, *a), self.place(&self.bodies, *b));
                    let l = p.distance(q);
                    let d = (q - p).normalize_or_zero();
                    // Coil on coil it is as good as solid.
                    let shut = (solid - l).max(0.0) * rate * 50.0;
                    let x = d * (rate * (free - l) + shut - damping * (w - v).dot(d));
                    push(a.0, p, -x);
                    push(b.0, q, x);
                }
                _ => {}
            }
        }
        for a in &self.acts {
            if let Act::Push { body, along, world, turn: true, much, start, end, .. } = a
                && self.t >= *start
                && self.t < *end
            {
                let d = if *world { *along } else { self.bodies[*body].pose.dir(*along) };
                f[*body].1 += d.normalize_or_zero() * *much;
            }
        }
        f
    }

    /// How long a step may be now.
    fn longest(&self) -> f64 {
        let mut h = self.step;
        for (i, s) in self.speed.iter().enumerate().filter(|x| !self.bodies[x.0].fixed) {
            let _ = i;
            h = h.min(0.05 / s.1.length().max(1e-9));
        }
        for a in &self.acts {
            if let Act::Spring { a, b, rate, damping, solid, .. } = a {
                let m = [a.0, b.0].into_iter().flatten().filter(|b| !self.bodies[*b].fixed).map(|b| self.weights[b].mass).fold(f64::MAX, f64::min);
                if m < f64::MAX {
                    let l = self.place(&self.bodies, *a).0.distance(self.place(&self.bodies, *b).0);
                    let k = if l < solid * 1.05 { rate * 50.0 } else { *rate };
                    h = h.min(0.3 * (m / k.max(1e-12)).sqrt()).min(0.3 * m / damping.max(1e-12));
                }
            }
        }
        h.max(2e-6)
    }

    /// Go on to the time `t`. `touch`: where bodies touch when they are so.
    pub fn advance(&mut self, t: f64, touch: &mut dyn FnMut(&[Rigid]) -> Vec<Touch>) -> Result<(), Stuck> {
        // (The jerk with which it all begins does not count.)
        let mut from = self.t;
        let mut sum = Needs { motors: vec![0.0; self.engines.len()], ties: vec![0.0; self.ties.len()], ..Default::default() };
        while self.t < t - 1e-10 {
            let next = self.engines.iter().flat_map(|e| [e.start, e.end]).chain([t]).filter(|x| *x > self.t + 1e-9).fold(t, f64::min);
            let left = next - self.t;
            let h = left / (left / self.longest() - 1e-6).ceil().max(1.0);
            let first = !self.began;
            let n = self.go(h, touch, 0)?;
            if first && t - self.t > 1e-10 {
                from = self.t;
                continue;
            }
            let h = h / (t - from);
            sum.motors.iter_mut().zip(&n.motors).chain(sum.ties.iter_mut().zip(&n.ties)).for_each(|(s, n)| *s += n * h);
            sum.touch += n.touch * h;
            sum.peak = sum.peak.max(n.peak);
        }
        self.t = t;
        sum.energy = self.energy();
        self.needs = sum;
        Ok(())
    }

    fn go(&mut self, h: f64, touch: &mut dyn FnMut(&[Rigid]) -> Vec<Touch>, depth: u32) -> Result<Needs, Stuck> {
        match self.one(h, touch, depth >= 5) {
            Err(_) if depth < 5 => {
                let a = self.go(h / 2.0, touch, depth + 1)?;
                let b = self.go(h / 2.0, touch, depth + 1)?;
                let mid = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| (a + b) / 2.0).collect();
                Ok(Needs { motors: mid(&a.motors, &b.motors), ties: mid(&a.ties, &b.ties), touch: (a.touch + b.touch) / 2.0, peak: a.peak.max(b.peak), energy: b.energy })
            }
            x => x,
        }
    }

    pub fn energy(&self) -> (f64, f64) {
        let mut e = (0.0, 0.0);
        for ((b, w), (v, r)) in self.bodies.iter().zip(&self.weights).zip(&self.speed).filter(|x| !x.0.0.fixed) {
            let r = b.pose.q.conjugate() * *r;
            e.0 += (w.mass * v.length_squared() + r.dot(w.turn * r)) / 2.0;
            e.1 -= w.mass * self.gravity.dot(b.pose.point(b.pivot));
        }
        for a in &self.acts {
            if let Act::Spring { a, b, rate, free, .. } = a {
                e.1 += rate * (free - self.place(&self.bodies, *a).0.distance(self.place(&self.bodies, *b).0)).powi(2) / 2.0;
            }
        }
        e
    }

    fn one(&mut self, h: f64, touch: &mut dyn FnMut(&[Rigid]) -> Vec<Touch>, last: bool) -> Result<Needs, Stuck> {
        let nb = self.bodies.len();
        let to = self.t + h;
        let size = reach(&self.bodies, &self.ties);
        // The motors, as far as they should be then.
        let mut running = self.running.clone();
        for (e, r) in self.engines.iter().zip(&mut running) {
            if self.t < e.start - 1e-9 || self.t >= e.end - 1e-9 {
                *r = None;
                continue;
            }
            let at = e.at(to.min(e.end));
            match r {
                Some(d) => d.at = at - d.base,
                None => {
                    let rel = e.relative.map_or(Pose::default(), |r| self.bodies[r].pose);
                    let here = self.bodies[e.body].pose.within(&rel);
                    let was = e.at(self.t);
                    *r = Some(Drive { body: e.body, relative: e.relative, rotary: e.rotary, axis: (here.point(e.axis.0), here.dir(e.axis.1)), from: here, at: at - was, base: was });
                }
            }
        }
        for v in &self.values {
            if let Value::Number(x) = v.at(to) {
                self.ties[v.on].value = x;
            }
        }
        for k in &mut self.ties {
            let at = |i: Option<usize>| i.map_or(Pose::default(), |i| self.bodies[i].pose);
            k.from = (at(k.a), at(k.b));
        }
        let drives: Vec<Drive> = running.iter().flatten().copied().collect();
        // Mates with a range: at its one end and at its other.
        let mut ties: Vec<Tie> = self.ties.iter().map(|t| Tie { limit: None, value: t.limit.map_or(t.value, |l| l.0.min(l.1)), ..t.clone() }).collect();
        let ranged: Vec<usize> = (0..self.ties.len()).filter(|i| self.ties[*i].limit.is_some()).collect();
        ties.extend(ranged.iter().map(|i| { let t = &self.ties[*i]; let l = t.limit.unwrap(); Tie { limit: None, value: l.0.max(l.1), ..t.clone() } }));
        let plain = self.ties.len();
        let slot: Vec<Option<usize>> = (0..nb).map(|i| (!self.bodies[i].fixed).then_some(i * 6)).collect();
        let sys = System { ties: &ties, pulls: &[], drives: &drives, start: vec![], l: size, slot, n: nb * 6 };
        // Rows: what must be nothing, and what must not be less than that.
        let raw = sys.rows(&self.bodies);
        let mut same: Vec<Row> = vec![];
        let mut whose: Vec<usize> = vec![];
        let mut least: Vec<(Row, f64)> = vec![];
        let row = |k: usize, c: usize, s: f64| -> Row {
            let mut on: Vec<(usize, [f64; 6])> = vec![];
            for (i, x) in &raw[k].1 {
                let (b, d) = (i / 6, i % 6);
                if on.last().is_none_or(|x| x.0 != b) {
                    on.push((b, [0.0; 6]));
                }
                on.last_mut().unwrap().1[d] = x[c] * s * if d > 2 { size } else { 1.0 };
            }
            Row { off: raw[k].0[c] * s, on }
        };
        // Where a residual of a tie or drive is among the rows.
        let mut from: Vec<(usize, usize)> = vec![];
        for k in 0..raw.len() {
            if k >= plain && k < ties.len() {
                continue;
            }
            for c in 0..raw[k].0.len() {
                if let Some(q) = ranged.iter().position(|i| *i == k) {
                    let (lo, hi) = (raw[k].0[c], raw[plain + q].0[c]);
                    if (lo - hi).abs() > 1e-9 {
                        // The value grows from the low end to the high one.
                        let s = if lo > hi { 1.0 } else { -1.0 };
                        for r in [row(k, c, s), row(plain + q, c, -s)] {
                            let to = if r.off > 0.0 { -r.off / h } else { -0.3 * r.off / h };
                            least.push((r, to));
                        }
                        continue;
                    }
                }
                let r = row(k, c, 1.0);
                // (Where it hardly changes, that is only what the numbers are off by.)
                if r.on.iter().all(|x| (0..6).all(|d| x.1[d].abs() < 1e-5 * if d > 2 { size } else { 1.0 })) {
                    continue;
                }
                whose.push(if k < plain { k } else { k - ties.len() + plain });
                from.push((k, c));
                same.push(r);
            }
        }
        // Freely: where weight and springs would take them.
        let light: Vec<(f64, DMat3)> = self.bodies.iter().zip(&self.weights).map(|(b, w)| lightness(b, w)).collect();
        let force = self.forces();
        let free: Vec<[f64; 6]> = (0..nb).map(|i| {
            if self.bodies[i].fixed {
                return [0.0; 6];
            }
            let (v, w) = self.speed[i];
            let (m, l) = light[i];
            // (What turns freely keeps its swing, not its speed.)
            let own = { let q = DMat3::from_quat(self.bodies[i].pose.q); q * self.weights[i].turn * q.transpose() };
            let (v, w) = (v + force[i].0 * m * h, w + l * ((force[i].1 - w.cross(own * w)) * h));
            [v.x, v.y, v.z, w.x, w.y, w.z]
        }).collect();
        // What touches.
        let calm = 2.0 * self.gravity.length() * self.step + 5.0;
        let began = least.len();
        let mut rough: Vec<(usize, f64)> = vec![];
        let found = touch(&self.bodies);
        for t in &found {
            let mids = [Some(t.a), t.b].map(|b| b.map(|b| (b, self.bodies[b].pose.point(self.bodies[b].pivot))));
            let line = |d: DVec3| -> Row {
                let mut on = vec![];
                for (k, m) in mids.iter().enumerate() {
                    if let Some((b, m)) = m.filter(|x| !self.bodies[x.0].fixed) {
                        let d = if k == 0 { d } else { -d };
                        let r = (t.at - m).cross(d);
                        on.push((b, [d.x, d.y, d.z, r.x, r.y, r.z]));
                    }
                }
                Row { off: t.gap, on }
            };
            let r = line(t.up);
            if r.on.is_empty() {
                continue;
            }
            let was: Vec<[f64; 6]> = self.speed.iter().map(|(v, w)| [v.x, v.y, v.z, w.x, w.y, w.z]).collect();
            let v = r.of(&was);
            // Comes back, if it came fast enough; pushed out gently where
            // it is inside already.
            let to = if v < -calm && t.gap + h * v < 0.0 { -v * self.bounce } else if t.gap > 0.0 { -t.gap / h } else { (-0.1 * t.gap / h).min(50.0) };
            let to = if t.gap > 0.0 { to.max(-t.gap / h) } else { to };
            rough.push((least.len(), 0.0));
            least.push((r, to));
            let x = t.up.any_orthonormal_vector();
            for d in [x, t.up.cross(x)] {
                least.push((line(d), 0.0));
            }
        }
        // All of it in one: first what must hold, then the rest within that.
        let ease = |r: &Row| -> Vec<(usize, [f64; 6])> { r.on.iter().map(|(b, j)| (*b, eased(&light[*b], j))).collect() };
        let (n, m) = (same.len(), least.len());
        let ls: Vec<_> = same.iter().map(&ease).collect();
        let lg: Vec<_> = least.iter().map(|r| ease(&r.0)).collect();
        let mut a = vec![0.0; n * n];
        for i in 0..n {
            for j in 0..=i {
                a[i * n + j] = times(&same[i], &ls, j);
            }
        }
        for i in 0..n {
            a[i * n + i] *= 1.0 + 1e-10;
            a[i * n + i] += 1e-300;
        }
        split(&mut a, n);
        let y: Vec<Vec<f64>> = (0..m).map(|g| { let mut x: Vec<f64> = (0..n).map(|i| times(&same[i], &lg, g)).collect(); down(&a, n, &mut x); x }).collect();
        let mut s = vec![0.0; m * m];
        for i in 0..m {
            for j in 0..=i {
                let v = times(&least[i].0, &lg, j) - y[i].iter().zip(&y[j]).map(|(a, b)| a * b).sum::<f64>();
                (s[i * m + j], s[j * m + i]) = (v, v);
            }
        }
        let mut want: Vec<f64> = same.iter().map(|r| -r.off / h).collect();
        let mut q = vec![0.0; m];
        let mut p = vec![];
        let mut speed = free.clone();
        let mut next = self.bodies.clone();
        let mut bad = None;
        for round in 0..8 {
            // Without the rest.
            let mut z: Vec<f64> = same.iter().zip(&want).map(|(r, w)| w - r.of(&free)).collect();
            down(&a, n, &mut z);
            let need: Vec<f64> = least.iter().zip(&y).map(|((r, to), y)| to - r.of(&free) - y.iter().zip(&z).map(|(a, b)| a * b).sum::<f64>()).collect();
            for turn in 0..if m == 0 { 0 } else if round == 0 { 400 } else { 60 } {
                let mut moved = 0.0f64;
                let mut i = 0;
                while i < m {
                    let d = s[i * m + i];
                    let now = |q: &[f64], i: usize| (0..m).map(|j| s[i * m + j] * q[j]).sum::<f64>();
                    let was = q[i];
                    if d > 1e-14 * light.iter().map(|l| l.0).fold(0.0, f64::max) {
                        q[i] = (q[i] + (need[i] - now(&q, i)) / d).max(0.0);
                    }
                    moved = moved.max((q[i] - was).abs());
                    if i < began {
                        i += 1;
                        continue;
                    }
                    let most = self.friction * q[i];
                    let was = (q[i + 1], q[i + 2]);
                    for k in [i + 1, i + 2] {
                        let d = s[k * m + k];
                        if d > 0.0 && most > 0.0 {
                            q[k] += (need[k] - now(&q, k)) / d;
                        }
                    }
                    let l = q[i + 1].hypot(q[i + 2]);
                    if l > most {
                        (q[i + 1], q[i + 2]) = (q[i + 1] * most / l, q[i + 2] * most / l);
                    }
                    moved = moved.max((q[i + 1] - was.0).abs()).max((q[i + 2] - was.1).abs());
                    i += 3;
                }
                let all = q.iter().fold(0.0f64, |a, b| a.max(b.abs()));
                if moved <= 1e-6 * all && turn > 1 {
                    break;
                }
            }
            p = z;
            for (y, q) in y.iter().zip(&q) {
                p.iter_mut().zip(y).for_each(|(p, y)| *p -= y * q);
            }
            up(&a, n, &mut p);
            speed.clone_from(&free);
            for (l, k) in ls.iter().zip(&p).chain(lg.iter().zip(&q)) {
                for (b, j) in l {
                    (0..6).for_each(|c| speed[*b][c] += j[c] * k);
                }
            }
            for (i, b) in next.iter_mut().enumerate().filter(|x| !x.1.fixed) {
                let v = speed[i];
                let was = &self.bodies[i];
                b.pose = was.pose.moved(was.pose.point(was.pivot), DQuat::from_scaled_axis(DVec3::new(v[3], v[4], v[5]) * h), DVec3::new(v[0], v[1], v[2]) * h);
                b.pose.q = b.pose.q.normalize();
            }
            // What is still wrong there, is asked for on top.
            let off = |k: usize, out: &mut Vec<f64>| {
                out.clear();
                match ties.get(k) {
                    Some(t) => sys.tie(t, t.a.map(|i| &next[i].pose), t.b.map(|i| &next[i].pose), out),
                    None => { let d = &drives[k - ties.len()]; sys.drive(d, &next[d.body].pose, d.relative.map(|r| &next[r].pose), out) }
                }
            };
            let mut worst = 0.0f64;
            let mut at = usize::MAX;
            let mut r = vec![];
            bad = None;
            for (i, (k, c)) in from.iter().enumerate() {
                if *k != at {
                    off(*k, &mut r);
                    at = *k;
                }
                let x = r.get(*c).copied().unwrap_or(0.0);
                want[i] -= x / h;
                if !x.is_finite() || x.abs() > worst {
                    worst = if x.is_finite() { x.abs() } else { f64::INFINITY };
                    bad = Some(whose[i]);
                }
            }
            if worst < 1e-7 || worst == f64::INFINITY {
                if worst < 1e-7 {
                    bad = None;
                }
                break;
            }
            if round == 7 && worst < if last { HOLDS } else { HOLDS * 0.02 } {
                bad = None;
            }
        }
        if let Some(k) = bad {
            return Err(match k.checked_sub(plain) {
                Some(d) => Stuck::Motor(self.engines.iter().zip(&running).filter(|e| e.1.is_some()).nth(d).map_or(0, |e| e.0.motor)),
                None => Stuck::Tie(k),
            });
        }
        // What all this took.
        let mut needs = Needs { motors: vec![0.0; self.engines.len()], ties: vec![0.0; plain], ..Default::default() };
        let mut pull = vec![DVec3::ZERO; plain];
        let on: Vec<usize> = (0..running.len()).filter(|i| running[*i].is_some()).collect();
        for ((r, k), p) in same.iter().zip(&whose).zip(&p) {
            match k.checked_sub(plain) {
                Some(d) => needs.motors[on[d]] += p / h * if drives[d].rotary { size } else { 1.0 },
                None => if let Some((_, j)) = r.on.last() { pull[*k] += DVec3::new(j[0], j[1], j[2]) * (p / h) },
            }
        }
        needs.ties.iter_mut().zip(&pull).for_each(|(n, p)| *n = p.length());
        needs.touch = rough.iter().map(|r| q[r.0] / h).sum();
        needs.peak = needs.touch;
        self.bodies = next;
        self.speed = speed.iter().map(|v| (DVec3::new(v[0], v[1], v[2]), DVec3::new(v[3], v[4], v[5]))).collect();
        self.running = running;
        self.t = to;
        self.began = true;
        Ok(needs)
    }
}

/// The weight of a body from the integrals over its volume: that itself,
/// of x y z, and of xx yy zz xy yz zx.
pub fn weight(density: f64, volume: f64, first: DVec3, second: [f64; 6]) -> (Weight, DVec3) {
    let c = first / volume;
    let [xx, yy, zz, xy, yz, zx] = second;
    let (xx, yy, zz) = (xx - volume * c.x * c.x, yy - volume * c.y * c.y, zz - volume * c.z * c.z);
    let (xy, yz, zx) = (xy - volume * c.x * c.y, yz - volume * c.y * c.z, zx - volume * c.z * c.x);
    let turn = DMat3::from_cols(DVec3::new(yy + zz, -xy, -zx), DVec3::new(-xy, zz + xx, -yz), DVec3::new(-zx, -yz, xx + yy));
    (Weight { mass: density * volume, turn: turn * density }, c)
}

/// The integrals [`weight`] needs, over what triangles enclose.
pub fn integrals(triangles: impl Iterator<Item = [DVec3; 3]>) -> (f64, DVec3, [f64; 6]) {
    let (mut v, mut m, mut s) = (0.0, DVec3::ZERO, [0.0; 6]);
    for [a, b, c] in triangles {
        let d = a.dot(b.cross(c));
        v += d / 6.0;
        m += (a + b + c) * (d / 24.0);
        let w = a + b + c;
        let of = |i: usize, j: usize| (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + w[i] * w[j]) * d / 120.0;
        for (k, (i, j)) in [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
            s[k] += of(i, j);
        }
    }
    (v, m, s)
}

/// Mates that cannot be followed with forces.
pub fn odd(t: &Tie) -> bool {
    matches!(t.kind, MateKind::Cam) && t.outline.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::Geom;
    use crate::motion::{Motor, Profile};

    const G: DVec3 = DVec3::new(0.0, 0.0, -9810.0);

    fn v(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }
    /// A steel bar of these sizes, its middle at the origin of its space.
    fn bar(x: f64, y: f64, z: f64) -> Weight {
        let m = 7.85e-9 * x * y * z;
        Weight { mass: m, turn: DMat3::from_diagonal(v(y * y + z * z, x * x + z * z, x * x + y * y) * m / 12.0) }
    }
    fn at(p: DVec3) -> Rigid {
        Rigid { pose: Pose { t: p, q: DQuat::IDENTITY }, pivot: DVec3::ZERO, fixed: false }
    }
    /// It turns about a line along y, at a place of the space and of the body.
    fn hinge(a: Option<usize>, pa: DVec3, b: usize, pb: DVec3) -> Tie {
        let mut t = crate::assembly::Tie { a, b: Some(b), ga: Geom::Line(pa, DVec3::Y), gb: Geom::Line(pb, DVec3::Y), kind: MateKind::Concentric, align: true, flip: false, value: 0.0, limit: None, held: None, more: None, misalign: None, teeth: (1.0, 1.0), from: Default::default(), outline: None };
        t.held = None;
        t
    }
    fn none(_: &[Rigid]) -> Vec<Touch> {
        vec![]
    }

    #[test]
    fn a_pendulum_swings_as_the_books_say() {
        let w = bar(200.0, 10.0, 10.0);
        let mut x = World::new(vec![at(v(100.0, 0.0, 0.0))], vec![w], vec![hinge(None, DVec3::ZERO, 0, v(-100.0, 0.0, 0.0))], vec![]);
        // From level: a quarter less than the time for little swings / 1.18.
        x.gravity = G;
        let whole = x.energy();
        let mut back = 0.0;
        let mut far = 0.0f64;
        for i in 1..=4000 {
            x.advance(i as f64 * 5e-4, &mut none).unwrap();
            let e = x.energy();
            far = far.max((e.0 + e.1 - whole.0 - whole.1).abs());
            if back == 0.0 && x.bodies[0].pose.t.x < 0.0 && x.speed[0].1.y < 0.0 {
                back = x.t;
            }
        }
        let i = w.turn.y_axis.y + w.mass * 1e4;
        let small = std::f64::consts::TAU * (i / (w.mass * 9810.0 * 100.0)).sqrt();
        println!("back through the middle {back}, energy off {:.4}", far / (w.mass * 981_000.0));
        // From 90 degrees the period is 1.18034 times that; it turns back
        // after half of it.
        assert!((back / (0.5 * 1.18034 * small) - 1.0).abs() < 0.005, "{back} {}", 0.5 * 1.18034 * small);
        assert!(far < 0.01 * w.mass * 9810.0 * 100.0);
    }

    #[test]
    fn a_motor_carries_a_weight() {
        let w = bar(200.0, 10.0, 10.0);
        let m = Motor { id: 7, name: String::new(), rotary: true, on: crate::assembly::MateRef { comp: None, geo: crate::assembly::Geo::Origin }, relative: None, reverse: false, profile: Profile::Constant { speed: 60.0 }, start: 0.0, end: None, suppressed: false };
        let e = Engine::new(&m, 0, None, (v(-100.0, 0.0, 0.0), DVec3::Y));
        let mut x = World::new(vec![at(v(100.0, 0.0, 0.0))], vec![w], vec![hinge(None, DVec3::ZERO, 0, v(-100.0, 0.0, 0.0))], vec![e]);
        x.gravity = G;
        for i in 1..=50 {
            x.advance(i as f64 * 0.02, &mut none).unwrap();
            let mid = std::f64::consts::TAU * (x.t - 0.01);
            // About +y it goes down first: the weight helps.
            let want = -w.mass * 9810.0 * 100.0 * mid.cos();
            assert!((x.needs.motors[0] - want).abs() < 0.02 * w.mass * 981_000.0, "{}: {} {want}", x.t, x.needs.motors[0]);
            let out = v(want.abs() * 0.0 - w.mass * 100.0 * std::f64::consts::TAU.powi(2) * mid.cos(), 0.0, w.mass * 9810.0 + w.mass * 100.0 * std::f64::consts::TAU.powi(2) * mid.sin()).length();
            assert!((x.needs.ties[0] - out).abs() < 0.02 * out, "{} {out}", x.needs.ties[0]);
        }
        assert!((x.bodies[0].pose.t - v(100.0, 0.0, 0.0)).length() < 1e-3);
    }

    /// The corners of a cube on the floor.
    fn floor(size: f64) -> impl FnMut(&[Rigid]) -> Vec<Touch> {
        move |b| (0..8).map(|i| b[0].pose.point(v(if i & 1 > 0 { size } else { -size }, if i & 2 > 0 { size } else { -size }, if i & 4 > 0 { size } else { -size }))).filter(|p| p.z < 5.0).map(|p| Touch { a: 0, b: None, at: p, up: DVec3::Z, gap: p.z }).collect()
    }

    #[test]
    fn it_falls_and_comes_back() {
        for bounce in [0.0, 0.6] {
            let mut x = World::new(vec![at(v(0.0, 0.0, 110.0))], vec![bar(20.0, 20.0, 20.0)], vec![], vec![]);
            x.gravity = G;
            x.bounce = bounce;
            let mut touch = floor(10.0);
            let mut high = 0.0f64;
            let falls = (2.0 * 100.0 / 9810.0f64).sqrt();
            for i in 1..=2000 {
                x.advance(i as f64 * 1e-3, &mut touch).unwrap();
                if x.t > falls * 1.02 {
                    high = high.max(x.bodies[0].pose.t.z - 10.0);
                }
            }
            println!("bounce {bounce}: {high} up again; rests at {}, pressed with {}", x.bodies[0].pose.t.z, x.needs.touch);
            assert!((high - 100.0 * bounce * bounce).abs() < 2.0);
            assert!((x.bodies[0].pose.t.z - 10.0).abs() < 0.02);
            assert!((x.needs.touch - x.weights[0].mass * 9810.0).abs() < 1e-3 * x.needs.touch);
        }
    }

    #[test]
    fn it_slides_down_a_slope() {
        for (mu, slides) in [(0.2, true), (0.5, false)] {
            let mut x = World::new(vec![at(v(0.0, 0.0, 10.0))], vec![bar(20.0, 20.0, 20.0)], vec![], vec![]);
            let a = 20f64.to_radians();
            x.gravity = v(a.sin(), 0.0, -a.cos()) * 9810.0;
            x.friction = mu;
            x.advance(0.2, &mut floor(10.0)).unwrap();
            let want = if slides { 9810.0 * (a.sin() - mu * a.cos()) * 0.02 } else { 0.0 };
            println!("{mu}: {} against {want}", x.bodies[0].pose.t.x);
            assert!((x.bodies[0].pose.t.x - want).abs() < 0.01 * want + 0.05);
        }
    }

    #[test]
    fn a_weight_on_a_spring() {
        let w = bar(20.0, 20.0, 20.0);
        let rate = 0.05;
        let mut x = World::new(vec![at(v(0.0, 0.0, -100.0))], vec![w], vec![], vec![]);
        x.acts = vec![Act::Spring { a: (None, DVec3::ZERO), b: (Some(0), DVec3::ZERO), rate, free: 80.0, solid: 10.0, damping: 0.0 }];
        // Pulled out by 20 mm, without weight.
        let period = std::f64::consts::TAU * (w.mass / rate).sqrt();
        x.advance(period * 3.0, &mut none).unwrap();
        println!("{} after three", x.bodies[0].pose.t.z);
        assert!((x.bodies[0].pose.t.z + 100.0).abs() < 0.2);
        x.advance(period * 3.5, &mut none).unwrap();
        assert!((x.bodies[0].pose.t.z + 60.0).abs() < 0.2, "{}", x.bodies[0].pose.t.z);
    }

    #[test]
    fn a_door_stops_at_its_limit() {
        let mut t = hinge(None, DVec3::ZERO, 0, v(-100.0, 0.0, 0.0));
        t.kind = MateKind::Concentric;
        let mut range = Tie { kind: MateKind::Distance, ga: Geom::Plane(v(0.0, 0.0, -60.0), DVec3::Z), gb: Geom::Point(DVec3::ZERO), limit: Some((0.0, 200.0)), ..t.clone() };
        range.align = true;
        let mut x = World::new(vec![at(v(100.0, 0.0, 0.0))], vec![bar(200.0, 10.0, 10.0)], vec![t, range], vec![]);
        x.gravity = G;
        let mut low = 0.0f64;
        for i in 1..=100 {
            x.advance(i as f64 * 0.01, &mut none).unwrap();
            low = low.min(x.bodies[0].pose.t.z);
        }
        println!("lowest {low}, bears {:?}", x.needs.ties);
        assert!((low + 60.0).abs() < 0.05);
    }

    #[test]
    fn integrals_of_a_box() {
        let p = |i: usize| v(if i & 1 > 0 { 30.0 } else { 10.0 }, if i & 2 > 0 { 7.0 } else { -3.0 }, if i & 4 > 0 { 5.0 } else { 0.0 });
        let t = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]].into_iter().flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]]);
        let (vol, m, s) = integrals(t);
        let (w, c) = weight(7.85e-9, vol, m, s);
        let want = bar(20.0, 10.0, 5.0);
        assert!((c - v(20.0, 2.0, 2.5)).length() < 1e-9 && (w.mass / want.mass - 1.0).abs() < 1e-9);
        assert!((w.turn.x_axis - want.turn.x_axis).length() < 1e-9 * want.turn.x_axis.x && (w.turn.y_axis - want.turn.y_axis).length() < 1e-9 * want.turn.y_axis.y);
    }
}
