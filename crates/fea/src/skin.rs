//! The surface of a solid as triangles, asked for hits and nearest points.

use glam::DVec3;

/// What is to be divided: the triangles as they are shown, the face each
/// belongs to, and the edges between the faces.
#[derive(Clone, Default)]
pub struct Shape {
    pub triangles: Vec<[DVec3; 3]>,
    pub face: Vec<u32>,
    /// Each edge as a line of points, and the faces beside it.
    pub edges: Vec<(Vec<DVec3>, Vec<u32>)>,
}

struct Node {
    lo: DVec3,
    hi: DVec3,
    /// A leaf: from, to. Else the two below.
    a: u32,
    b: u32,
    leaf: bool,
}

pub struct Skin {
    pub shape: Shape,
    order: Vec<u32>,
    nodes: Vec<Node>,
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Skin {
    pub fn new(shape: Shape) -> Self {
        let n = shape.triangles.len();
        let mut s = Self { order: (0..n as u32).collect(), nodes: vec![], lo: DVec3::splat(f64::MAX), hi: DVec3::splat(f64::MIN), shape };
        for t in &s.shape.triangles {
            for p in t {
                s.lo = s.lo.min(*p);
                s.hi = s.hi.max(*p);
            }
        }
        if n > 0 {
            s.split(0, n);
        }
        s
    }

    fn split(&mut self, from: usize, to: usize) -> u32 {
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        let (mut ml, mut mh) = (lo, hi);
        for i in &self.order[from..to] {
            let t = &self.shape.triangles[*i as usize];
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            let m = (t[0] + t[1] + t[2]) / 3.0;
            ml = ml.min(m);
            mh = mh.max(m);
        }
        let me = self.nodes.len() as u32;
        self.nodes.push(Node { lo, hi, a: from as u32, b: to as u32, leaf: true });
        if to - from > 4 {
            let d = mh - ml;
            let k = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
            let mid = (from + to) / 2;
            let t = &self.shape.triangles;
            let at = |i: &u32| t[*i as usize].iter().map(|p| p[k]).sum::<f64>();
            self.order[from..to].select_nth_unstable_by(mid - from, |x, y| at(x).total_cmp(&at(y)));
            let a = self.split(from, mid);
            let b = self.split(mid, to);
            let n = &mut self.nodes[me as usize];
            (n.a, n.b, n.leaf) = (a, b, false);
        }
        me
    }

    /// All the places where the way from a to b goes through the surface, as
    /// (how far along, triangle).
    pub fn hits(&self, a: DVec3, b: DVec3, out: &mut Vec<(f64, u32)>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let d = b - a;
        let inv = DVec3::ONE / d;
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i as usize];
            let (t0, t1) = ((n.lo - a) * inv, (n.hi - a) * inv);
            let (mut from, mut to) = (0.0f64, 1.0f64);
            let mut miss = false;
            for k in 0..3 {
                if d[k] == 0.0 {
                    miss |= a[k] < n.lo[k] || a[k] > n.hi[k];
                } else {
                    from = from.max(t0[k].min(t1[k]) - 1e-12);
                    to = to.min(t0[k].max(t1[k]) + 1e-12);
                }
            }
            if miss || from > to {
                continue;
            }
            if !n.leaf {
                stack.extend([n.a, n.b]);
                continue;
            }
            for &t in &self.order[n.a as usize..n.b as usize] {
                let [p, q, r] = self.shape.triangles[t as usize];
                // By the side on which each edge passes: two triangles that
                // share an edge answer alike.
                let (p, q, r) = (p - a, q - a, r - a);
                let (u, v, w) = (d.dot(r.cross(q)), d.dot(p.cross(r)), d.dot(q.cross(p)));
                if (u < 0.0 || v < 0.0 || w < 0.0) && (u > 0.0 || v > 0.0 || w > 0.0) {
                    continue;
                }
                let det = u + v + w;
                if det == 0.0 {
                    continue;
                }
                let at = d.dot((p * u + q * v + r * w) / det) / d.length_squared();
                if (0.0..=1.0).contains(&at) {
                    out.push((at, t));
                }
            }
        }
    }

    /// Whether a point is in the solid: told by three rays.
    pub fn holds(&self, p: DVec3) -> bool {
        if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
            return false;
        }
        let far = (self.hi - self.lo).length() * 1.7;
        let mut hits = vec![];
        let mut yes = 0;
        for (i, d) in [DVec3::new(0.5773, 0.6113, 0.5413), DVec3::new(-0.7411, 0.2913, 0.6049), DVec3::new(0.1217, -0.8831, -0.4531)].into_iter().enumerate() {
            self.hits(p, p + d * far, &mut hits);
            // (An edge that is hit may count twice.)
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut n = 0;
            for k in 0..hits.len() {
                let side = |t: u32| {
                    let [a, b, c] = self.shape.triangles[t as usize];
                    (b - a).cross(c - a).dot(d) > 0.0
                };
                if k == 0 || hits[k].0 - hits[k - 1].0 > 1e-11 || side(hits[k].1) != side(hits[k - 1].1) {
                    n += 1;
                }
            }
            yes += n % 2;
            if i == 1 && yes != 1 {
                break;
            }
        }
        yes >= 2
    }

    /// The nearest point of the surface, of one face alone when asked, within
    /// a distance: (point, triangle).
    pub fn nearest(&self, p: DVec3, face: Option<u32>, within: f64) -> Option<(DVec3, u32)> {
        let mut best = (within * within, None);
        if self.nodes.is_empty() {
            return None;
        }
        let off = |n: &Node| (p.clamp(n.lo, n.hi) - p).length_squared();
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i as usize];
            if off(n) > best.0 {
                continue;
            }
            if n.leaf {
                for &t in &self.order[n.a as usize..n.b as usize] {
                    if face.is_some_and(|f| f != self.shape.face[t as usize]) {
                        continue;
                    }
                    let q = on_triangle(self.shape.triangles[t as usize], p);
                    let d = q.distance_squared(p);
                    if d <= best.0 {
                        best = (d, Some((q, t)));
                    }
                }
            } else {
                let (a, b) = (off(&self.nodes[n.a as usize]), off(&self.nodes[n.b as usize]));
                stack.extend(if a < b { [n.b, n.a] } else { [n.a, n.b] });
            }
        }
        best.1
    }

    pub fn normal(&self, t: u32) -> DVec3 {
        let [a, b, c] = self.shape.triangles[t as usize];
        (b - a).cross(c - a).normalize_or_zero()
    }
}

/// The nearest point of a triangle.
pub fn on_triangle([a, b, c]: [DVec3; 3], p: DVec3) -> DVec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let den = 1.0 / (va + vb + vc);
    a + ab * (vb * den) + ac * (vc * den)
}
