//! What is asked: meshed bodies of some material, what holds them, what
//! pushes on them; and what they answer to a steady load.

use crate::element::{GAUSS, TRIANGLE, shape, side, turn};
use crate::mesh::{Mesh, SIDES};
use crate::sparse::{Grids, Matrix, each, solve};
use glam::{DMat3, DVec3};

/// Megapascals, tonnes a cubic millimetre, per degree, W/(m K), J/(kg K).
#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub e: f64,
    pub nu: f64,
    pub density: f64,
    pub expansion: f64,
    pub conductivity: f64,
    pub heat: f64,
}

/// Outer faces: (body, face).
pub type Faces = Vec<(usize, u32)>;

/// By which directions something is held.
#[derive(Clone, Copy, Debug)]
pub enum Frame {
    /// Three directions, the same everywhere.
    Space(DMat3),
    /// Square to the face, and two along it.
    Normal,
    /// Away from an axis, around it, along it.
    Axis(DVec3, DVec3),
    /// Away from a point, and two around it.
    Center(DVec3),
}

#[derive(Clone, Debug)]
pub struct Hold {
    pub faces: Faces,
    pub frame: Frame,
    /// How far each of the three goes; None: free.
    pub to: [Option<f64>; 3],
}

#[derive(Clone, Debug)]
pub enum Load {
    /// Newtons on the faces together.
    Force(Faces, DVec3),
    /// Megapascals into the faces.
    Pressure(Faces, f64),
    /// N mm about an axis (a point, a direction) on the faces together.
    Torque(Faces, DVec3, DVec3, f64),
    /// A force and a moment that act somewhere else.
    Remote(Faces, DVec3, DVec3, DVec3),
    /// A shaft that presses on one half of its hole.
    Bearing(Faces, DVec3),
    /// Everywhere, mm/s2.
    Gravity(DVec3),
    /// About an axis, radians a second (and a second each second).
    Spin(DVec3, DVec3, f64, f64),
    /// A body warmer than it was made, for its expansion: by node.
    Warm(usize, Vec<f64>),
    /// Deep under a liquid: a point of its surface, down, MPa a mm.
    Liquid(Faces, DVec3, DVec3, f64),
    /// On nodes, by what each counts.
    Nodes(Vec<(u32, f64)>, DVec3),
}

#[derive(Clone, Default)]
pub struct Model {
    pub bodies: Vec<(Mesh, Option<Material>)>,
    pub holds: Vec<Hold>,
    pub loads: Vec<Load>,
    /// Points of one body tied to others: what each node counts in how far
    /// they come apart, and how stiff that is.
    pub springs: Vec<(Vec<(u32, f64)>, DMat3)>,
    /// Places where bodies only touch (see [`Model::touch`]).
    pub touches: Vec<crate::contact::Touch>,
    pub bolts: Vec<crate::contact::Bolt>,
    /// How much of its stiffness each piece has; empty: all of it.
    pub part: Vec<f64>,
    /// What the bodies are called, for what is told about them.
    pub names: Vec<String>,
}

/// All bodies in one row of nodes.
pub struct Joined {
    pub nodes: Vec<DVec3>,
    pub tets: Vec<[u32; 10]>,
    pub of: Vec<u32>,
    /// Where each body begins, and the end.
    pub first: Vec<u32>,
}

/// xx yy zz xy yz zx
pub type Six = [f64; 6];

#[derive(Clone, Default)]
pub struct Answer {
    /// By body: how far each node moves, and the stress there.
    pub moves: Vec<Vec<DVec3>>,
    pub stress: Vec<Vec<Six>>,
    /// What each of the holds pushes back with.
    pub reactions: Vec<DVec3>,
    pub pushed: DVec3,
    /// How far the stress jumps from piece to piece, as a part of all.
    pub error: f64,
    pub turns: usize,
    /// What the second body of each pair that touches does to the first.
    pub contacts: Vec<((usize, usize), DVec3)>,
    /// Along and across each bolt.
    pub bolts: Vec<(f64, f64)>,
}

pub fn mises(s: &Six) -> f64 {
    let [x, y, z, a, b, c] = *s;
    (((x - y).powi(2) + (y - z).powi(2) + (z - x).powi(2)) / 2.0 + 3.0 * (a * a + b * b + c * c)).sqrt()
}

/// The three pulls at right angles, the largest first.
pub fn principal(s: &Six) -> [f64; 3] {
    let m = (s[0] + s[1] + s[2]) / 3.0;
    let (x, y, z) = (s[0] - m, s[1] - m, s[2] - m);
    let j2 = (x * x + y * y + z * z) / 2.0 + s[3] * s[3] + s[4] * s[4] + s[5] * s[5];
    if j2 <= 0.0 {
        return [m; 3];
    }
    let j3 = x * (y * z - s[4] * s[4]) - s[3] * (s[3] * z - s[4] * s[5]) + s[5] * (s[3] * s[4] - y * s[5]);
    let r = 2.0 * (j2 / 3.0).sqrt();
    let t = (4.0 * j3 / r.powi(3)).clamp(-1.0, 1.0).acos() / 3.0;
    let third = std::f64::consts::TAU / 3.0;
    [m + r * t.cos(), m + r * (t - third).cos(), m + r * (t + third).cos()]
}

/// The stiffness of a material: stress = [l + 2g, l, g] by strain.
fn lame(m: &Material) -> (f64, f64) {
    (m.e * m.nu / ((1.0 + m.nu) * (1.0 - 2.0 * m.nu)), m.e / (2.0 * (1.0 + m.nu)))
}

pub fn stress_of(m: &Material, grad: DMat3, warm: f64) -> Six {
    let (l, g) = lame(m);
    let e = |i: usize, j: usize| (grad.col(j)[i] + grad.col(i)[j]) / 2.0;
    let t = l * (e(0, 0) + e(1, 1) + e(2, 2)) - (3.0 * l + 2.0 * g) * m.expansion * warm;
    [t + 2.0 * g * e(0, 0), t + 2.0 * g * e(1, 1), t + 2.0 * g * e(2, 2), 2.0 * g * e(0, 1), 2.0 * g * e(1, 2), 2.0 * g * e(2, 0)]
}

impl Load {
    /// The faces it is on.
    pub fn faces(&self) -> Faces {
        match self {
            Load::Force(f, _) | Load::Pressure(f, _) | Load::Torque(f, ..) | Load::Remote(f, ..) | Load::Bearing(f, _) | Load::Liquid(f, ..) => f.clone(),
            _ => vec![],
        }
    }
}

impl Model {
    pub fn joined(&self) -> Joined {
        let mut j = Joined { nodes: vec![], tets: vec![], of: vec![], first: vec![0] };
        for (b, (m, _)) in self.bodies.iter().enumerate() {
            let at = j.nodes.len() as u32;
            j.nodes.extend(&m.nodes);
            j.tets.extend(m.tets.iter().map(|t| t.map(|i| i + at)));
            j.of.extend(std::iter::repeat_n(b as u32, m.tets.len()));
            j.first.push(j.nodes.len() as u32);
        }
        j
    }

    pub fn material(&self, body: usize) -> Material {
        self.bodies[body].1.expect("a body without a material")
    }

    /// The outer triangles of some faces: (first node of the body, nodes).
    fn sides<'a>(&'a self, faces: &'a Faces) -> impl Iterator<Item = (u32, [u32; 6])> + 'a {
        let mut at = 0;
        let starts: Vec<u32> = self.bodies.iter().map(|b| { let x = at; at += b.0.nodes.len() as u32; x }).collect();
        faces.iter().flat_map(move |(b, f)| {
            let first = starts[*b];
            let m = &self.bodies[*b].0;
            m.skin.iter().zip(&m.face).filter(move |(_, g)| *g == f).map(move |(s, _)| (first, *s))
        })
    }

    /// `f` at the places where a face is measured: the nodes there, what
    /// each counts, where it is, the way out, the area it stands for.
    pub fn over(&self, faces: &Faces, mut f: impl FnMut([u32; 6], [f64; 6], DVec3, DVec3, f64)) {
        let nodes: Vec<&Mesh> = self.bodies.iter().map(|b| &b.0).collect();
        for (first, s) in self.sides(faces) {
            let body = {
                let mut at = 0;
                nodes.iter().position(|m| { let me = at == first && !m.nodes.is_empty(); at += m.nodes.len() as u32; me }).unwrap()
            };
            let x = s.map(|i| nodes[body].nodes[i as usize]);
            for (at, w) in TRIANGLE {
                let (n, a) = side(&x, at);
                let p = (0..6).map(|i| x[i] * n[i]).sum();
                f(s.map(|i| i + first), n, p, a.normalize_or_zero(), a.length() * w / 2.0);
            }
        }
    }

    pub fn area(&self, faces: &Faces) -> f64 {
        let mut a = 0.0;
        self.over(faces, |_, _, _, _, w| a += w);
        a
    }

    /// The pushes on the nodes.
    pub fn pushes(&self, j: &Joined) -> Result<Vec<DVec3>, String> {
        let mut out = vec![DVec3::ZERO; j.nodes.len()];
        for l in &self.loads {
            match l {
                Load::Force(faces, _) | Load::Pressure(faces, _) | Load::Torque(faces, ..) | Load::Remote(faces, ..) | Load::Bearing(faces, _) | Load::Liquid(faces, ..) => {
                    let area = self.area(faces);
                    if area <= 0.0 {
                        return Err("A load has no face.".into());
                    }
                    // A push that is the same everywhere, and one that grows
                    // away from the middle, together as much as asked.
                    let spread = |f: DVec3, m: DVec3, at: DVec3| {
                        let mut c = DVec3::ZERO;
                        self.over(faces, |_, _, p, _, w| c += p * w);
                        let c = c / area;
                        let mut i = DMat3::ZERO;
                        self.over(faces, |_, _, p, _, w| {
                            let r = p - c;
                            i += (DMat3::from_diagonal(DVec3::splat(r.length_squared())) - DMat3::from_cols(r * r.x, r * r.y, r * r.z)) * w;
                        });
                        let m = m + (at - c).cross(f);
                        let w = if m.length() > 0.0 { i.inverse() * m } else { DVec3::ZERO };
                        move |p: DVec3| f / area + w.cross(p - c)
                    };
                    let mut push = |t: &dyn Fn(DVec3, DVec3) -> DVec3| self.over(faces, |s, n, p, up, w| {
                        let t = t(p, up) * w;
                        (0..6).for_each(|i| out[s[i] as usize] += t * n[i]);
                    });
                    match l {
                        Load::Force(_, f) => push(&|_, _| *f / area),
                        Load::Pressure(_, q) => push(&|_, up| -up * *q),
                        Load::Liquid(_, o, down, q) => push(&|p, up| -up * *q * (p - *o).dot(*down).max(0.0)),
                        Load::Torque(_, o, d, m) => {
                            // Around the axis, more the farther away.
                            let d = d.normalize();
                            let mut i = 0.0;
                            self.over(faces, |_, _, p, _, w| i += (p - *o).cross(d).length_squared() * w);
                            push(&|p, _| d.cross(p - *o) * (*m / i));
                        }
                        Load::Remote(_, at, f, m) => {
                            let t = spread(*f, *m, *at);
                            push(&|p, _| t(p));
                        }
                        Load::Bearing(_, f) => {
                            let d = f.normalize();
                            // (Only where the shaft goes into the wall.)
                            let much = |up: DVec3| (-up.dot(d)).max(0.0);
                            let mut whole = 0.0;
                            self.over(faces, |_, _, _, up, w| whole += much(up) * much(up) * w);
                            if whole <= 0.0 {
                                return Err("A bearing load points along its face.".into());
                            }
                            push(&|_, up| -up * much(up) * (f.length() / whole));
                        }
                        _ => {}
                    }
                }
                Load::Gravity(_) | Load::Spin(..) => {
                    let each_of = each(j.tets.len(), |t| {
                        let (v, m) = (j.tets[t], self.material(j.of[t] as usize));
                        let x = v.map(|i| j.nodes[i as usize]);
                        let mut f = [DVec3::ZERO; 10];
                        for g in GAUSS {
                            let n = shape(g);
                            let w = turn(&x, g).0 / 24.0 * m.density;
                            let p: DVec3 = (0..10).map(|i| x[i] * n[i]).sum();
                            let a = match l {
                                Load::Gravity(a) => *a,
                                Load::Spin(o, d, w, up) => {
                                    let d = d.normalize();
                                    let r = (p - *o) - d * (p - *o).dot(d);
                                    r * w * w - d.cross(r) * *up
                                }
                                _ => DVec3::ZERO,
                            };
                            (0..10).for_each(|i| f[i] += a * n[i] * w);
                        }
                        f
                    });
                    for (t, f) in j.tets.iter().zip(each_of) {
                        (0..10).for_each(|i| out[t[i] as usize] += f[i]);
                    }
                }
                Load::Nodes(w, f) => w.iter().for_each(|(i, c)| out[*i as usize] += *f * *c),
                Load::Warm(b, by) => {
                    let first = j.first[*b] as usize;
                    let (l, g) = lame(&self.material(*b));
                    let k = (3.0 * l + 2.0 * g) * self.material(*b).expansion;
                    for (t, v) in j.tets.iter().enumerate().filter(|x| j.of[x.0] as usize == *b) {
                        let _ = t;
                        let x = v.map(|i| j.nodes[i as usize]);
                        for q in GAUSS {
                            let n = shape(q);
                            let (d, s) = turn(&x, q);
                            let warm: f64 = (0..10).map(|i| by[v[i] as usize - first] * n[i]).sum();
                            (0..10).for_each(|i| out[v[i] as usize] += s[i] * (k * warm * d / 24.0));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// How warm above its making a place of a body is.
    fn warmth(&self, j: &Joined) -> Option<Vec<f64>> {
        let mut w = vec![0.0; j.nodes.len()];
        let mut any = false;
        for l in &self.loads {
            if let Load::Warm(b, by) = l {
                any = true;
                by.iter().enumerate().for_each(|(i, t)| w[j.first[*b] as usize + i] += t);
            }
        }
        any.then_some(w)
    }

    /// The columns of the matrix of all nodes.
    pub fn pattern(&self, j: &Joined) -> Vec<Vec<u32>> {
        let mut around: Vec<Vec<u32>> = vec![vec![]; j.nodes.len()];
        for (i, t) in j.tets.iter().enumerate() {
            t.iter().for_each(|v| around[*v as usize].push(i as u32));
        }
        let mut more: crate::same::HashMap<u32, Vec<u32>> = Default::default();
        for s in self.springs.iter().map(|s| &s.0).chain(self.touches.iter().map(|t| &t.nodes)) {
            for (i, _) in s {
                more.entry(*i).or_default().extend(s.iter().map(|x| x.0));
            }
        }
        each(j.nodes.len(), |i| {
            let mut c: Vec<u32> = around[i].iter().flat_map(|t| j.tets[*t as usize]).collect();
            if let Some(m) = more.get(&(i as u32)) {
                c.extend(m);
            }
            c.push(i as u32);
            c.sort_unstable();
            c.dedup();
            c
        })
    }

    /// How stiff everything is, node by node. `stress`: also how a load that
    /// is there already stiffens it (that part alone).
    pub fn stiffness(&self, j: &Joined, stress: Option<&dyn Fn(usize, usize) -> Six>) -> Matrix {
        let mut k = Matrix::zeros(j.nodes.len(), 3, 3, self.pattern(j));
        // (In turns, so that the pieces do not fill the memory.)
        const TURN: usize = 20_000;
        let held: Vec<Six> = stress.map_or(vec![], |s| (0..j.tets.len()).flat_map(|t| (0..4).map(move |g| s(t, g))).collect());
        for from in (0..j.tets.len()).step_by(TURN) {
            let n = TURN.min(j.tets.len() - from);
            let parts = each(n, |t| {
                let t = t + from;
                let x = j.tets[t].map(|i| j.nodes[i as usize]);
                let (l, g) = lame(&self.material(j.of[t] as usize));
                let c = self.part.get(t).copied().unwrap_or(1.0);
                let (l, g) = (l * c, g * c);
                let mut e = vec![DMat3::ZERO; 55];
                for (q, at) in GAUSS.iter().enumerate() {
                    let (d, s) = turn(&x, *at);
                    let w = d / 24.0;
                    let sig = held.get(t * 4 + q).map(|s| DMat3::from_cols(DVec3::new(s[0], s[3], s[5]), DVec3::new(s[3], s[1], s[4]), DVec3::new(s[5], s[4], s[2])));
                    let mut i = 0;
                    for a in 0..10 {
                        for b in a..10 {
                            let (p, r) = (s[a], s[b]);
                            e[i] += match &sig {
                                Some(m) => DMat3::from_diagonal(DVec3::splat(p.dot(*m * r) * w)),
                                // l p r' + g r p' + g (p.r) 1
                                None => DMat3::from_cols(p * (l * r.x) + r * (g * p.x), p * (l * r.y) + r * (g * p.y), p * (l * r.z) + r * (g * p.z)) * w + DMat3::from_diagonal(DVec3::splat(g * p.dot(r) * w)),
                            };
                            i += 1;
                        }
                    }
                }
                e
            });
            for (t, e) in parts.into_iter().enumerate() {
                let v = j.tets[t + from];
                let mut i = 0;
                for a in 0..10 {
                    for b in a..10 {
                        k.add3(v[a] as usize, v[b], e[i]);
                        if a != b {
                            k.add3(v[b] as usize, v[a], e[i].transpose());
                        }
                        i += 1;
                    }
                }
            }
        }
        if stress.is_none() {
            for (s, c) in &self.springs {
                for (a, x) in s {
                    for (b, y) in s {
                        k.add3(*a as usize, *b, *c * (x * y));
                    }
                }
            }
        }
        k
    }

    /// The ways in which nodes are held: (node, direction, how far, by which).
    pub fn held(&self) -> Vec<(u32, DVec3, f64, usize)> {
        let mut out: Vec<(u32, DVec3, f64, usize)> = vec![];
        for (h, hold) in self.holds.iter().enumerate() {
            let mut up: std::collections::BTreeMap<u32, (DVec3, DVec3)> = Default::default();
            // (By face: at an edge between two flat ones both count.)
            for one in &hold.faces {
                let mut own: std::collections::BTreeMap<u32, (DVec3, DVec3)> = Default::default();
                self.over(&vec![*one], |s, n, _, u, w| (0..6).for_each(|i| own.entry(s[i]).or_default().0 += u * (n[i].abs() * w)));
                let mut first = 0;
                for (b, (m, _)) in self.bodies.iter().enumerate() {
                    if b == one.0 {
                        own.iter_mut().for_each(|(i, x)| x.1 = m.nodes[(*i - first) as usize]);
                    }
                    first += m.nodes.len() as u32;
                }
                if matches!(hold.frame, Frame::Normal) {
                    for (i, (u, _)) in own {
                        let u = u.normalize_or_zero();
                        let v = u.any_orthonormal_vector();
                        for (d, to) in [u, v, u.cross(v)].into_iter().zip(hold.to) {
                            to.into_iter().for_each(|t| out.push((i, d, t, h)));
                        }
                    }
                } else {
                    up.extend(own);
                }
            }
            for (i, (_, p)) in up {
                let ways = match hold.frame {
                    Frame::Space(m) => [m.x_axis, m.y_axis, m.z_axis],
                    Frame::Axis(o, d) => {
                        let d = d.normalize();
                        let r = ((p - o) - d * (p - o).dot(d)).normalize_or(d.any_orthonormal_vector());
                        [r, d.cross(r), d]
                    }
                    Frame::Center(o) => {
                        let r = (p - o).normalize_or(DVec3::X);
                        let v = r.any_orthonormal_vector();
                        [r, v, r.cross(v)]
                    }
                    Frame::Normal => continue,
                };
                for (d, to) in ways.into_iter().zip(hold.to) {
                    to.into_iter().for_each(|t| out.push((i, d, t, h)));
                }
            }
        }
        out
    }

    /// Tie bodies together where their faces touch (nearer than `within`):
    /// the pairs that do.
    pub fn bond(&mut self, within: f64) -> Vec<(usize, usize)> {
        self.tie(within, &|_, _| true)
    }

    /// The same, for some pairs of bodies only.
    pub fn tie(&mut self, within: f64, which: &dyn Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
        let (pairs, found) = self.meet(within, 0.02, which);
        self.springs.extend(found.into_iter().map(|t| (t.nodes, DMat3::from_diagonal(DVec3::splat(t.stiff)))));
        pairs
    }

    /// Bodies press on each other and rub where their faces look at each
    /// other, nearer than `within`; the pairs that can.
    pub fn touch(&mut self, within: f64, friction: f64, which: &dyn Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
        let (pairs, found) = self.meet(within, 0.3, which);
        self.touches.extend(found.into_iter().map(|t| crate::contact::Touch { friction, ..t }));
        pairs
    }

    /// Where faces of different bodies look at each other. `slack`: farther
    /// apart by this part of a side, where round faces are divided unlike.
    fn meet(&self, within: f64, slack: f64, which: &dyn Fn(usize, usize) -> bool) -> (Vec<(usize, usize)>, Vec<crate::contact::Touch>) {
        let skins: Vec<crate::skin::Skin> = self.bodies.iter().map(|(m, _)| crate::skin::Skin::new(crate::skin::Shape {
            triangles: m.skin.iter().map(|s| [s[0], s[1], s[2]].map(|i| m.nodes[i as usize])).collect(),
            // (Which triangle it is.)
            face: (0..m.skin.len() as u32).collect(),
            edges: vec![],
            up: vec![],
        })).collect();
        let first: Vec<u32> = self.bodies.iter().scan(0, |at, b| { let x = *at; *at += b.0.nodes.len() as u32; Some(x) }).collect();
        let side_of = |b: usize| { let m = &self.bodies[b].0; let a: f64 = m.skin.iter().map(|s| { let p = [s[0], s[1], s[2]].map(|i| m.nodes[i as usize]); (p[1] - p[0]).cross(p[2] - p[0]).length() / 2.0 }).sum(); (a / m.skin.len().max(1) as f64).sqrt() };
        let size: Vec<f64> = (0..self.bodies.len()).map(side_of).collect();
        let mut pairs = vec![];
        let mut out = vec![];
        for a in 0..self.bodies.len() {
            for b in a + 1..self.bodies.len() {
                let (x, y) = (&skins[a], &skins[b]);
                if !which(a, b) || x.lo.cmpgt(y.hi + within).any() || y.lo.cmpgt(x.hi + within).any() {
                    continue;
                }
                // From the finer one to the other.
                let (f, c) = if size[a] <= size[b] { (a, b) } else { (b, a) };
                let (m, o) = (&self.bodies[f].0, &self.bodies[c].0);
                let e = [f, c].map(|i| self.bodies[i].1.map_or(1.0, |m| m.e)).into_iter().fold(f64::MAX, f64::min);
                let stiff = 60.0 * e / size[f].max(1e-9);
                // Finer ones are looked at in full, round places too.
                let near = within + slack * size[c];
                let mut any = false;
                for s in &m.skin {
                    let p = s.map(|i| m.nodes[i as usize]);
                    if p.iter().copied().fold(DVec3::MAX, DVec3::min).cmpgt(skins[c].hi + near).any() || p.iter().copied().fold(DVec3::MIN, DVec3::max).cmplt(skins[c].lo - near).any() {
                        continue;
                    }
                    for (at, w) in TRIANGLE {
                        let (n, up) = side(&p, at);
                        let q: DVec3 = (0..6).map(|i| p[i] * n[i]).sum();
                        let Some((r, t)) = skins[c].nearest(q, None, near) else { continue };
                        // (Faces that look at each other.)
                        if skins[c].normal(t).dot(up.normalize_or_zero()) > -0.7 {
                            continue;
                        }
                        any = true;
                        let area = up.length() * w / 2.0;
                        let v = o.skin[t as usize];
                        let k = [v[0], v[1], v[2]].map(|i| o.nodes[i as usize]);
                        let full = (k[1] - k[0]).cross(k[2] - k[0]);
                        let u = (k[2] - k[0]).cross(k[0] - r).dot(full) / full.length_squared();
                        let z = (k[0] - r).cross(k[1] - k[0]).dot(full) / full.length_squared();
                        let (g, _) = side(&v.map(|i| o.nodes[i as usize]), [u.clamp(0.0, 1.0), z.clamp(0.0, 1.0)]);
                        let nodes = (0..6).map(|i| (first[f] + s[i], n[i])).chain((0..6).map(|i| (first[c] + v[i], -g[i]))).collect();
                        let up = up.normalize_or_zero();
                        // (Less than the round faces are off by is nothing.)
                        let gap = (r - q).dot(up);
                        let gap = if gap < within.min(1e-3 * size[c]) { 0.0 } else { gap };
                        out.push(crate::contact::Touch { nodes, up, stiff: stiff * area, gap, friction: 0.0, pair: (f, c) });
                    }
                }
                if any {
                    pairs.push((a, b));
                }
            }
        }
        (pairs, out)
    }

    /// What a body is called.
    pub fn name(&self, b: usize) -> String {
        match self.names.get(b).filter(|n| !n.is_empty()) {
            Some(n) => n.clone(),
            None if self.bodies.len() == 1 => "The part".into(),
            None => format!("Body {}", b + 1),
        }
    }

    /// What is wrong, and what to do, if something can move off as a whole.
    pub fn firmly(&self, j: &Joined, held: &[(u32, DVec3, f64, usize)]) -> Result<(), String> {
        self.firm(j, held).map_err(|(b, how)| match self.bodies.len() {
            1 => format!("{} {how}. Add a fixture.", self.name(b)),
            _ if how.ends_with("held anywhere") => format!("{} {how}, and it is not joined to a body that is. Add a fixture or a connection.", self.name(b)),
            _ => format!("{} {how}. Add a fixture or a connection.", self.name(b)),
        })
    }

    /// Whether nothing can move off as a whole: else what can, in words.
    pub fn firm(&self, j: &Joined, held: &[(u32, DVec3, f64, usize)]) -> Result<(), (usize, String)> {
        // Bodies that are tied together count as one.
        let mut group: Vec<usize> = (0..self.bodies.len()).collect();
        fn root(g: &mut [usize], i: usize) -> usize {
            let mut i = i;
            while g[i] != i {
                g[i] = g[g[i]];
                i = g[i];
            }
            i
        }
        let body = |v: u32| j.first.partition_point(|x| *x <= v) - 1;
        for s in self.springs.iter().map(|s| &s.0).chain(self.touches.iter().map(|t| &t.nodes)) {
            for w in s.windows(2) {
                let (a, b) = (root(&mut group, body(w[0].0)), root(&mut group, body(w[1].0)));
                group[a.max(b)] = a.min(b);
            }
        }
        for g in 0..self.bodies.len() {
            if root(&mut group, g) != g {
                continue;
            }
            let of: Vec<usize> = (0..self.bodies.len()).filter(|b| root(&mut group, *b) == g).collect();
            let nodes = || of.iter().flat_map(|b| &j.nodes[j.first[*b] as usize..j.first[*b + 1] as usize]);
            let n = nodes().count().max(1) as f64;
            let m = nodes().sum::<DVec3>() / n;
            let size = nodes().map(|p| p.distance(m)).fold(1e-300, f64::max);
            let mut a = [[0.0; 6]; 6];
            for (i, d, _, _) in held.iter().filter(|x| of.contains(&body(x.0))) {
                let r = (j.nodes[*i as usize] - m).cross(*d) / size;
                let w = [d.x, d.y, d.z, r.x, r.y, r.z];
                for x in 0..6 {
                    for y in 0..6 {
                        a[x][y] += w[x] * w[y];
                    }
                }
            }
            let (val, vec) = turned_straight(a);
            let k = (0..6).min_by(|x, y| val[*x].total_cmp(&val[*y])).unwrap();
            let most = val.iter().copied().fold(0.0, f64::max);
            if val[k] > 1e-9 * most.max(1e-300) && most > 0.0 {
                continue;
            }
            let v: Vec<f64> = (0..6).map(|i| vec[i][k]).collect();
            let (move_, turn) = (DVec3::new(v[0], v[1], v[2]), DVec3::new(v[3], v[4], v[5]));
            let way = |d: DVec3| {
                let a = d.abs();
                let i = if a.x >= a.y && a.x >= a.z { 0 } else if a.y >= a.z { 1 } else { 2 };
                ["X", "Y", "Z"][i]
            };
            let how = if most == 0.0 { "is not held anywhere".to_string() } else if turn.length() > 0.3 * move_.length().max(1e-9) { format!("can still turn about {}", way(turn)) } else { format!("can still slide along {}", way(move_)) };
            return Err((of[0], how));
        }
        Ok(())
    }
}

/// The values and ways of a small symmetric matrix (Jacobi).
pub fn turned_straight<const N: usize>(mut a: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut v = [[0.0; N]; N];
    (0..N).for_each(|i| v[i][i] = 1.0);
    for _ in 0..60 {
        let off: f64 = (0..N).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        let all: f64 = (0..N).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1e-30 * all {
            break;
        }
        for p in 0..N {
            for q in p + 1..N {
                if a[p][q] == 0.0 {
                    continue;
                }
                let t = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = t.signum() / (t.abs() + (t * t + 1.0).sqrt());
                let t = if t == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..N {
                    (a[k][p], a[k][q]) = (c * a[k][p] - s * a[k][q], s * a[k][p] + c * a[k][q]);
                }
                for k in 0..N {
                    (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                }
                for k in 0..N {
                    (v[k][p], v[k][q]) = (c * v[k][p] - s * v[k][q], s * v[k][p] + c * v[k][q]);
                }
            }
        }
    }
    (std::array::from_fn(|i| a[i][i]), v)
}

/// What is left free at each node, and where the held ones are.
pub struct Free {
    pub keep: Vec<Option<DMat3>>,
    pub at: Vec<DVec3>,
}

impl Free {
    pub fn new(n: usize, held: &[(u32, DVec3, f64, usize)]) -> Self {
        let mut ways: Vec<Vec<(DVec3, f64)>> = vec![vec![]; n];
        for (i, d, to, _) in held {
            // At right angles to those that are there.
            let own = &mut ways[*i as usize];
            let (mut e, mut t) = (*d, *to);
            for (x, s) in own.iter() {
                let c = e.dot(*x);
                e -= *x * c;
                t -= s * c;
            }
            let l = e.length();
            // (Round faces: the ways of two sides that meet differ a little.)
            if l > 0.05 {
                own.push((e / l, t / l));
            }
        }
        let keep = ways.iter().map(|w| (!w.is_empty()).then(|| w.iter().fold(DMat3::IDENTITY, |m, (d, _)| m - DMat3::from_cols(*d * d.x, *d * d.y, *d * d.z)))).collect();
        Self { keep, at: ways.iter().map(|w| w.iter().map(|(d, t)| *d * *t).sum()).collect() }
    }

    pub fn clean(&self, x: &mut [f64]) {
        for (i, k) in self.keep.iter().enumerate() {
            if let Some(m) = k {
                let v = *m * DVec3::from_slice(&x[3 * i..]);
                v.write_to_slice(&mut x[3 * i..]);
            }
        }
    }

    /// The matrix with what is held taken out (and something plain there).
    pub fn matrix(&self, k: &Matrix) -> Matrix {
        let mut a = k.clone();
        let load = |v: &[f64]| DMat3::from_cols(DVec3::new(v[0], v[3], v[6]), DVec3::new(v[1], v[4], v[7]), DVec3::new(v[2], v[5], v[8]));
        for i in 0..a.rows {
            for q in a.row(i) {
                let j = a.col[q] as usize;
                if self.keep[i].is_none() && self.keep[j].is_none() {
                    continue;
                }
                let was = load(a.block(q));
                let mut m = was;
                if let Some(p) = &self.keep[i] {
                    m = *p * m;
                }
                if let Some(p) = &self.keep[j] {
                    m *= *p;
                }
                if i == j {
                    let t = (was.x_axis.x + was.y_axis.y + was.z_axis.z) / 3.0;
                    m += (DMat3::IDENTITY - self.keep[i].unwrap()) * t;
                }
                for x in 0..3 {
                    for y in 0..3 {
                        a.val[q * 9 + 3 * x + y] = m.col(y)[x];
                    }
                }
            }
        }
        a
    }

    /// How the corners of the pieces give all nodes.
    pub fn first(&self, j: &Joined) -> (Matrix, Vec<DVec3>) {
        let n = j.nodes.len();
        let mut number = vec![u32::MAX; n];
        let mut from: Vec<Option<(u32, u32)>> = vec![None; n];
        for t in &j.tets {
            t[..4].iter().for_each(|v| number[*v as usize] = 0);
            for (k, (a, b)) in SIDES.iter().enumerate() {
                from[t[4 + k] as usize] = Some((t[*a], t[*b]));
            }
        }
        let mut at = vec![];
        for i in 0..n {
            if number[i] == 0 {
                number[i] = at.len() as u32;
                at.push(j.nodes[i]);
            }
        }
        let lists: Vec<Vec<u32>> = (0..n).map(|i| match from[i] {
            _ if number[i] != u32::MAX => vec![number[i]],
            Some((a, b)) => { let (a, b) = (number[a as usize], number[b as usize]); vec![a.min(b), a.max(b)] }
            None => vec![0],
        }).collect();
        let mut p = Matrix::zeros(at.len(), 3, 3, lists);
        for i in 0..n {
            let m = self.keep[i].unwrap_or(DMat3::IDENTITY) * if number[i] != u32::MAX { 1.0 } else { 0.5 };
            for q in p.row(i) {
                for x in 0..3 {
                    for y in 0..3 {
                        p.val[q * 9 + 3 * x + y] = m.col(y)[x];
                    }
                }
            }
        }
        (p, at)
    }
}

pub fn flat(v: &[DVec3]) -> Vec<f64> {
    v.iter().flat_map(|p| p.to_array()).collect()
}

pub fn deep(v: &[f64]) -> Vec<DVec3> {
    v.chunks_exact(3).map(DVec3::from_slice).collect()
}

/// A steady load: how it bends and what it bears. `tell`: how far it is, in
/// words and from 0 to 1; true stops it.
pub fn steady(m: &Model, tell: &dyn Fn(&str, f64) -> bool) -> Result<Answer, String> {
    if m.bolts.is_empty() {
        return settle(m, tell);
    }
    // First they are only tightened; what that takes up is not lost from
    // their pull when the loads come.
    let j = m.joined();
    let ends: Vec<(Vec<(u32, f64)>, Vec<(u32, f64)>)> = m.bolts.iter().map(|b| {
        let near = b.near.map(|(o, r)| (o, b.along, r));
        (m.middle(&b.head, near), m.middle(&b.nut, near))
    }).collect();
    if ends.iter().any(|e| e.0.is_empty() || e.1.is_empty()) {
        return Err("A bolt has no face to press on.".into());
    }
    let part = |a: &Answer, w: &[(u32, f64)]| -> DVec3 {
        w.iter().map(|(i, c)| { let b = j.first.partition_point(|x| x <= i) - 1; a.moves[b][(*i - j.first[b]) as usize] * *c }).sum()
    };
    // How much nearer the head comes to the nut, and how far aside.
    let closer = |a: &Answer| -> Vec<DVec3> { ends.iter().map(|(h, n)| part(a, h) - part(a, n)).collect() };
    let pulls = |with: &dyn Fn(usize) -> f64| -> Vec<Load> {
        m.bolts.iter().enumerate().flat_map(|(i, b)| [Load::Nodes(ends[i].0.clone(), b.along * with(i)), Load::Nodes(ends[i].1.clone(), -b.along * with(i))]).collect()
    };
    let across = 0.4;
    let square = |d: DVec3| DMat3::from_cols(d * d.x, d * d.y, d * d.z);
    let mut n = Model { bolts: vec![], ..m.clone() };
    for (i, b) in m.bolts.iter().enumerate() {
        let w = ends[i].0.iter().copied().chain(ends[i].1.iter().map(|(v, c)| (*v, -*c))).collect();
        n.springs.push((w, (DMat3::IDENTITY - square(b.along)) * (b.stiff * across)));
    }
    n.loads = pulls(&|i| m.bolts[i].pull);
    let first = if m.bolts.iter().any(|b| b.pull != 0.0) { closer(&settle(&n, tell)?) } else { vec![DVec3::ZERO; ends.len()] };
    let at = n.springs.len() - m.bolts.len();
    for (i, b) in m.bolts.iter().enumerate() {
        n.springs[at + i].1 += square(b.along) * b.stiff;
    }
    n.loads = m.loads.iter().cloned().chain(pulls(&|i| m.bolts[i].pull + m.bolts[i].stiff * first[i].dot(m.bolts[i].along))).collect();
    let mut a = settle(&n, tell)?;
    let now = closer(&a);
    a.bolts = m.bolts.iter().enumerate().map(|(i, b)| {
        let d = now[i].dot(b.along);
        (b.pull - b.stiff * (d - first[i].dot(b.along)), (now[i] - b.along * d).length() * b.stiff * across)
    }).collect();
    Ok(a)
}

fn settle(m: &Model, tell: &dyn Fn(&str, f64) -> bool) -> Result<Answer, String> {
    let j = m.joined();
    let held = m.held();
    m.firmly(&j, &held)?;
    if tell("Assembling", 0.0) {
        return Err("Stopped.".into());
    }
    let mut k = m.stiffness(&j, None);
    let free = Free::new(j.nodes.len(), &held);
    let mut push = m.pushes(&j)?;
    // Bodies that nothing but others hold are kept by next to nothing until
    // these are found.
    let soft: Vec<f64> = if m.touches.is_empty() { vec![] } else { m.bodies.iter().enumerate().map(|(b, (x, _))| 1e-6 * m.material(b).e * x.volume().max(0.0).cbrt() / x.nodes.len().max(1) as f64).collect() };
    for (b, s) in soft.iter().enumerate() {
        (j.first[b]..j.first[b + 1]).for_each(|i| k.add3(i as usize, i, DMat3::IDENTITY * *s));
    }
    let pushed = push.iter().sum();
    let n = j.nodes.len() * 3;
    let f = flat(&push);
    // What the holds move by themselves goes to the other side.
    let set = flat(&free.at);
    let mut y = vec![0.0; n];
    let mut u = vec![0.0; n];
    let mut contacts = vec![];
    let turns;
    if m.touches.is_empty() {
        k.times(&set, &mut y);
        let mut r: Vec<f64> = f.iter().zip(&y).map(|(f, y)| f - y).collect();
        free.clean(&mut r);
        if tell("Preparing", 0.0) {
            return Err("Stopped.".into());
        }
        let a = free.matrix(&k);
        let (p, at) = free.first(&j);
        let own = a.clone();
        let grids = Grids::new(a, Some(p), &at);
        let (taken, off) = solve(&|x, y| own.times(x, y), &grids, &r, &mut u, 1e-8, 1500, &|x| tell("Solving", x))?;
        if off > 1e-4 {
            return Err("The equations could not be solved well enough: something is hardly held, or the mesh is too coarse.".into());
        }
        free.clean(&mut u);
        u.iter_mut().zip(&set).for_each(|(u, s)| *u += s);
        turns = taken;
    } else {
        u.clone_from(&set);
        let (taken, force) = crate::contact::find(m, &j, &k, &free, &push, &set, &mut u, tell)?;
        turns = taken;
        let all: f64 = push.iter().map(|p| p.length()).sum::<f64>().max(force.iter().map(|p| p.length()).sum::<f64>() * 0.1);
        for (b, s) in soft.iter().enumerate() {
            let kept: DVec3 = (j.first[b] as usize..j.first[b + 1] as usize).map(|i| DVec3::from_slice(&u[3 * i..]) * *s).sum();
            if kept.length() > 0.02 * all {
                return Err(format!("{} comes loose: nothing holds it against the loads. Add a fixture, a bolt or friction, or bond it.", m.name(b)));
            }
        }
        for (t, f) in m.touches.iter().zip(&force) {
            t.nodes.iter().for_each(|(i, c)| push[*i as usize] += *f * *c);
        }
        contacts = crate::contact::pressed(m, &force);
    }
    // What the holds push back with.
    k.times(&u, &mut y);
    let back: Vec<DVec3> = deep(&y).into_iter().zip(&push).map(|(k, f)| k - *f).collect();
    let mut reactions = vec![DVec3::ZERO; m.holds.len()];
    let mut by: Vec<Vec<usize>> = vec![vec![]; j.nodes.len()];
    held.iter().for_each(|h| if !by[h.0 as usize].contains(&h.3) { by[h.0 as usize].push(h.3) });
    for (i, b) in by.iter().enumerate().filter(|x| !x.1.is_empty()) {
        b.iter().for_each(|h| reactions[*h] += back[i] / b.len() as f64);
    }
    tell("Stresses", 1.0);
    let u = deep(&u);
    let warm = m.warmth(&j);
    let (stress, error) = stresses(m, &j, &u, warm.as_deref());
    let cut = |b: usize| j.first[b] as usize..j.first[b + 1] as usize;
    Ok(Answer {
        moves: (0..m.bodies.len()).map(|b| u[cut(b)].to_vec()).collect(),
        stress: (0..m.bodies.len()).map(|b| stress[cut(b)].to_vec()).collect(),
        reactions,
        pushed,
        error,
        turns,
        contacts,
        bolts: vec![],
    })
}

/// The stress at the places inside a piece where it is measured best.
pub fn inner(m: &Model, j: &Joined, u: &[DVec3], warm: Option<&[f64]>, t: usize) -> [Six; 4] {
    let v = j.tets[t];
    let x = v.map(|i| j.nodes[i as usize]);
    GAUSS.map(|g| {
        let (_, s) = turn(&x, g);
        let mut d = DMat3::ZERO;
        for i in 0..10 {
            let u = u[v[i] as usize];
            d += DMat3::from_cols(u * s[i].x, u * s[i].y, u * s[i].z);
        }
        let w = warm.map_or(0.0, |w| { let n = shape(g); (0..10).map(|i| w[v[i] as usize] * n[i]).sum() });
        stress_of(&m.material(j.of[t] as usize), d, w)
    })
}

/// At the nodes, the middle of what the pieces around say, and how far they
/// disagree.
pub(crate) fn stresses(m: &Model, j: &Joined, u: &[DVec3], warm: Option<&[f64]>) -> (Vec<Six>, f64) {
    let own = each(j.tets.len(), |t| {
        let s = inner(m, j, u, warm, t);
        let x = j.tets[t].map(|i| j.nodes[i as usize]);
        (corners(&s), if m.part.get(t).is_some_and(|c| *c < 0.5) { 0.0 } else { turn(&x, GAUSS[0]).0 / 6.0 })
    });
    let mut out = vec![[0.0; 6]; j.nodes.len()];
    let mut much = vec![0.0; j.nodes.len()];
    for (t, (s, w)) in j.tets.iter().zip(&own) {
        for i in 0..10 {
            let v = t[i] as usize;
            much[v] += w;
            (0..6).for_each(|k| out[v][k] += s[i][k] * w);
        }
    }
    out.iter_mut().zip(&much).filter(|x| *x.1 > 0.0).for_each(|(s, w)| s.iter_mut().for_each(|s| *s /= w));
    let (mut off, mut all) = (0.0, 0.0);
    for (t, (s, w)) in j.tets.iter().zip(&own) {
        for i in 0..4 {
            let b = &out[t[i] as usize];
            let d: Six = std::array::from_fn(|k| s[i][k] - b[k]);
            off += mises(&d).powi(2) * w;
            all += mises(b).powi(2) * w;
        }
    }
    (out, if all > 0.0 { (off / all).sqrt() } else { 0.0 })
}

/// From the four places inside out to the nodes, straight.
fn corners(s: &[Six; 4]) -> [Six; 10] {
    const A: f64 = 1.927_050_983_124_842;
    const B: f64 = -0.309_016_994_374_947;
    let c: [Six; 4] = std::array::from_fn(|i| std::array::from_fn(|k| (0..4).map(|g| s[g][k] * if g == i { A } else { B }).sum()));
    std::array::from_fn(|i| if i < 4 { c[i] } else { let (a, b) = SIDES[i - 4]; std::array::from_fn(|k| (c[a][k] + c[b][k]) / 2.0) })
}
