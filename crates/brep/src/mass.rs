//! Area, volume, centre and moments, from integrals along the edges of the
//! faces (Green and Gauss), so exact but for rounding where surfaces allow.

use crate::math::*;
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DVec2, DVec3};

/// What a face adds: area, its first moment, volume, the first moment of
/// volume, the second moments xx, yy, zz, xy, yz, zx, and the sum of its
/// outward normals, which for all faces of a closed body comes to nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Props(pub [f64; 17]);

impl Props {
    pub fn area(&self) -> f64 {
        self.0[0]
    }
    pub fn center(&self) -> DVec3 {
        DVec3::new(self.0[1], self.0[2], self.0[3]) / self.0[0]
    }
}

type Sum = [f64; 17];

fn at([p, su, sv]: [DVec3; 3]) -> Sum {
    let n = su.cross(sv);
    let a = n.length();
    let q = p * p;
    [
        a, p.x * a, p.y * a, p.z * a,
        p.dot(n) / 3.0,
        0.5 * q.x * n.x, 0.5 * q.y * n.y, 0.5 * q.z * n.z,
        q.x * p.x * n.x / 3.0, q.y * p.y * n.y / 3.0, q.z * p.z * n.z / 3.0,
        0.5 * q.x * p.y * n.x, 0.5 * q.y * p.z * n.y, 0.5 * q.z * p.x * n.z,
        n.x, n.y, n.z,
    ]
}

fn add(s: &mut Sum, o: &Sum, k: f64) {
    for i in 0..17 {
        s[i] += o[i] * k;
    }
}

/// Where to look in each span: many spans are short ones. (Not those of a
/// spline put together of arcs or patches, whose knots are double and more.)
fn rule(knots: &[f64]) -> &'static [(f64, f64)] {
    let spans = knots.windows(2).filter(|w| w[1] - w[0] > 1e-12).count();
    if knots.len() <= 24 || (spans <= 64 && knots.len() * 2 > spans * 3) {
        &GAUSS8
    } else if spans <= 40 {
        &GAUSS5
    } else {
        &GAUSS3
    }
}

/// Across from a fixed line to `(u, v)`, along `v` (or along `u`, `swap`).
fn across(s: &Surf, knots: &[f64], period: Option<f64>, from: f64, u: f64, v: f64, swap: bool) -> Sum {
    let (a, b) = if swap { (from, u) } else { (from, v) };
    let mut out = [0.0; 17];
    if a == b {
        return out;
    }
    let mut cut = vec![a];
    if knots.len() > 2 {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut k: Vec<f64> = vec![];
        let turns = period.map_or(0..=0, |m| ((lo - knots[0]) / m).floor() as i64..=((hi - knots[0]) / m).floor() as i64);
        for t in turns {
            k.extend(knots.iter().map(|k| k + t as f64 * period.unwrap_or(0.0)).filter(|k| *k > lo + 1e-12 && *k < hi - 1e-12));
        }
        if a > b {
            k.reverse();
        }
        cut.extend(k);
    } else if matches!(s, Surf::Sphere { .. } | Surf::Torus { .. }) || (swap && !matches!(s, Surf::Plane { .. })) {
        let n = ((b - a).abs() / (PI / 4.0)).ceil().max(1.0) as usize;
        cut.extend((1..n).map(|i| a + (b - a) * i as f64 / n as f64));
    }
    cut.push(b);
    let on: Vec<(f64, f64)> = cut.windows(2).flat_map(|w| rule(knots).iter().map(|(x, g)| (w[0] + (w[1] - w[0]) * x, g * (w[1] - w[0])))).collect();
    // On a spline all of them at once, if they are on it.
    if let Surf::Sheet(x) = s {
        let [(u0, u1), (v0, v1)] = x.range();
        let ts: Vec<f64> = on.iter().map(|o| o.0).collect();
        let (us, vs) = if swap { (&ts[..], &[v][..]) } else { (&[u][..], &ts[..]) };
        if us.iter().all(|u| *u >= u0 && *u <= u1) && vs.iter().all(|v| *v >= v0 && *v <= v1) {
            x.net(us, vs).into_iter().zip(&on).for_each(|(e, o)| add(&mut out, &at(e), o.1));
            return out;
        }
    }
    for (t, g) in on {
        add(&mut out, &at(if swap { s.eval(t, v) } else { s.eval(u, t) }), g);
    }
    out
}

impl Fac {
    pub fn props(&self) -> Props {
        *self.props.get_or_init(|| {
            let s = integrate(self);
            Props(s)
        })
    }
}

/// The same for a flat face, straight from its edges.
fn flat(f: &Fac, fr: &Frame) -> Sum {
    let mut out = [0.0; 17];
    let from = f.cos().next().map_or(0.0, |c| (c.e.c.p(c.e.a) - fr.o).dot(fr.y));
    let mut put = |p: DVec3, way: DVec3, g: f64| {
        let q = p - fr.o;
        let (u, v) = (q.dot(fr.x), q.dot(fr.y));
        let k = -way.dot(fr.x) * g;
        if k != 0.0 {
            // (Nothing in it is of more than the third degree.)
            for (y, h) in GAUSS3 {
                add(&mut out, &at(f.s.eval(u, from + (v - from) * y)), k * h * (v - from));
            }
        }
    };
    for l in &f.loops {
        for (i, c) in l.iter().enumerate() {
            let line = matches!(c.e.c, crate::curve::Curve::Line { .. });
            let turn = if c.fwd { 1.0 } else { -1.0 };
            for w in c.e.c.pieces(c.e.a, c.e.b).windows(2) {
                for &(x, g) in if line { &GAUSS3[..] } else { &GAUSS8[..] } {
                    let e = c.e.c.eval(w[0] + (w[1] - w[0]) * x);
                    put(e[0], e[1], turn * (w[1] - w[0]) * g);
                }
            }
            // Curves end a little beside their vertices: were that left open,
            // it would count as much as the face is wide.
            let next = &l[(i + 1) % l.len()];
            let (p, q) = (c.e.c.p(c.t().1), next.e.c.p(next.t().0));
            put((p + q) * 0.5, q - p, 1.0);
        }
    }
    if f.flip {
        out.iter_mut().take(4).for_each(|x| *x = -*x);
    }
    out
}

fn integrate(f: &Fac) -> Sum {
    if let Surf::Plane { f: fr } = &f.s {
        return flat(f, fr);
    }
    let t = f.trim();
    let s = &t.s;
    let k = s.knots();
    let poles = s.poles();
    // Across the way that has fewer spans, if there is a choice.
    let turns = if f.flip { -1.0 } else { 1.0 };
    let free = matches!(s, Surf::Sheet(_)) && poles.is_empty() && t.rounds.iter().all(|r| r.wind == DVec2::ZERO) && ((s.period_u().is_none() && s.period_v().is_none()) || t.rounds.iter().any(|r| r.area() * turns > 0.0));
    let swap = t.rounds.iter().any(|r| r.wind.y != 0.0) || (free && k[0].len() < k[1].len());
    let (ku, kv) = (&k[0], &k[1]);
    let (kn, per) = if swap { (ku, s.period_u()) } else { (kv, s.period_v()) };
    let mut out = [0.0; 17];
    // Rings that bound the face only in its parameters: see mesh::close.
    let (low, high) = s.ends();
    let sign = if f.flip { -1.0 } else { 1.0 };
    let net: f64 = t.rounds.iter().map(|r| if r.wind.x == 0.0 { 0.0 } else { r.wind.x.signum() * sign }).sum();
    let mut from = t.rounds.first().map_or(0.0, |r| if swap { r.pts[0].q.x } else { r.pts[0].q.y });
    // Close by the tip of a cone an edge goes half round it in no time: from
    // the tip on, what is counted there is next to nothing.
    if let (Surf::Cone { .. }, [tip], true) = (s, &poles[..], t.rounds.iter().all(|r| r.wind == DVec2::ZERO)) {
        let (lo, hi) = t.rounds.iter().flat_map(|r| &r.pts).fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p.q.y), m.1.max(p.q.y)));
        if (tip - lo).abs().max((tip - hi).abs()) < 4.0 * (hi - lo) {
            from = *tip;
        }
    }
    let mut top = None;
    if let (Some(m), false) = (s.period_u(), swap) {
        let whole = net == 0.0 && !t.sliver && t.rounds.iter().all(|r| r.wind == DVec2::ZERO && r.area() * sign <= 0.0);
        if net < 0.0 {
            from = low.unwrap_or(from);
        } else if net > 0.0 {
            from = high.unwrap_or(from);
        } else if whole {
            if let (Some(a), Some(b)) = (low, high) {
                from = a;
                top = Some((b, m));
            } else if let Some(mv) = s.period_v() {
                top = Some((from + mv, m));
            }
        }
    }
    // Of two loops that go round, the one the face begins at, going to larger
    // parameters, is as it is; the other comes after it.
    let mut moved = vec![DVec2::ZERO; t.rounds.len()];
    let two: Vec<usize> = (0..t.rounds.len()).filter(|i| t.rounds[*i].wind != DVec2::ZERO).collect();
    let mut across_to = None;
    if let (Some(mu), Some(mv), [i, j]) = (s.period_u(), s.period_v(), &two[..]) {
        // On a surface that closes both ways: the strip between the two, cut
        // open, has an area between nothing and all of it.
        let (a, b) = (&t.rounds[*i], &t.rounds[*j]);
        let (p, q, w) = (a.pts[0].q, b.pts[0].q, a.wind);
        let mut best = (f64::INFINITY, DVec2::ZERO);
        for k in -4i32..=4 {
            for l in -4i32..=4 {
                let d = DVec2::new(k as f64 * mu, l as f64 * mv);
                let c = q + d;
                let twice = a.area() + cross2(w, c - p) + b.area() + cross2(c - p, -w);
                let x = twice * 0.5 * sign;
                // Of those alike, the nearest.
                let off = if x > 0.0 && x < mu * mv { 0.0 } else { 1e6 } + (c - w - p).length();
                if off < best.0 {
                    best = (off, d);
                }
            }
        }
        moved[*j] = best.1;
        from = if swap { p.x } else { p.y };
        if w.x != 0.0 && w.y != 0.0 {
            across_to = Some((p, q + best.1 - w, w));
        }
    } else if let Some(m) = if swap { s.period_u() } else { s.period_v() } {
        let w = |r: &crate::trim::Round| if swap { -r.wind.y * sign } else { r.wind.x * sign };
        let x = |r: &crate::trim::Round| if swap { r.pts[0].q.x } else { r.pts[0].q.y };
        if let Some(a) = t.rounds.iter().find(|r| w(r) > 0.0) {
            from = x(a);
            for (d, r) in moved.iter_mut().zip(&t.rounds).filter(|(_, r)| w(r) < 0.0) {
                let by = wrap(x(r), from + 1e-9, m) - x(r);
                *d = if swap { DVec2::new(by, 0.0) } else { DVec2::new(0.0, by) };
            }
        }
    }
    for (li, r) in t.rounds.iter().enumerate() {
        let o = moved[li];
        for (a, b, bq) in r.segs() {
            let d = bq - a.q;
            let c = &f.loops[li][a.co];
            // At the knots it passes.
            let mut cut = vec![0.0];
            let (kk, pp, x0, dx) = if swap { (kv, s.period_v(), a.q.y + o.y, d.y) } else { (ku, s.period_u(), a.q.x + o.x, d.x) };
            if kk.len() > 2 && dx.abs() > 1e-12 {
                let mut v: Vec<f64> = vec![];
                for n in -2..=2 {
                    if n != 0 && pp.is_none() {
                        continue;
                    }
                    v.extend(kk.iter().map(|k| (k + n as f64 * pp.unwrap_or(0.0) - x0) / dx).filter(|x| *x > 1e-9 && *x < 1.0 - 1e-9));
                }
                v.sort_by(f64::total_cmp);
                cut.extend(v);
            }
            cut.push(1.0);
            if a.p == b.p && r.pts.len() > 1 {
                // Round a pole, a long way for one step.
                for w in cut.windows(2) {
                    let n = if kk.len() > 2 { 1 } else { ((dx * (w[1] - w[0])).abs() / (PI / 4.0)).ceil().max(1.0) as usize };
                    let l = (w[1] - w[0]) / n as f64;
                    for i in 0..n {
                        for (x, g) in GAUSS8 {
                            let q = a.q + o + d * (w[0] + (i as f64 + x) * l);
                            let k = if swap { d.y } else { -d.x };
                            add(&mut out, &across(s, kn, per, from, q.x, q.y, swap), g * l * k);
                        }
                    }
                }
                continue;
            }
            // The loop may begin anywhere along an edge.
            let t1 = if b.co == a.co && (b.t - a.t) * (c.t().1 - c.t().0) > 0.0 { b.t } else { c.t().1 };
            // Where the edge turns sharply within the piece, its knots lie close
            // together: it is taken from knot to knot there.
            if let (crate::curve::Curve::Spline(x), true) = (&c.e.c, t1 != a.t) {
                let mut v: Vec<f64> = x.breaks().into_iter().map(|t| (t - a.t) / (t1 - a.t)).filter(|x| *x > 1e-9 && *x < 1.0 - 1e-9).collect();
                if v.len() > 1 {
                    v.sort_by(f64::total_cmp);
                    let least = v.windows(2).map(|w| w[1] - w[0]).fold(v[0].min(1.0 - v[v.len() - 1]), f64::min);
                    if least * ((v.len() + 1) as f64) < 0.25 {
                        cut.extend(v);
                        cut.sort_by(f64::total_cmp);
                    }
                }
            }
            for w in cut.windows(2) {
                let mut on: [(f64, DVec2); 8] = [(0.0, DVec2::ZERO); 8];
                let (mut n, mut off, mut goes) = (0, 0.0f64, 0.0);
                // (On the plain round ones the pieces are short.)
                for &(x, g) in if r.pts.len() > 500 { &GAUSS3[..] } else if matches!(s, Surf::Sheet(_)) { rule(kk) } else { &GAUSS5 } {
                    let x = w[0] + (w[1] - w[0]) * x;
                    let tt = a.t + (t1 - a.t) * x;
                    let e = c.e.c.eval(tt);
                    let q = s.uv_near(e[0], a.q + o + d * x);
                    let [p, su, sv] = s.eval(q.x, q.y);
                    let way = e[1] * ((t1 - a.t) * (w[1] - w[0]));
                    let (aa, ab, bb) = (su.dot(su), su.dot(sv), sv.dot(sv));
                    let det = aa * bb - ab * ab;
                    if det <= 1e-24 * aa.max(bb).powi(2) {
                        continue;
                    }
                    let (x, y) = (way.dot(su), way.dot(sv));
                    let k = if swap { (y * aa - x * ab) / det } else { -(x * bb - y * ab) / det };
                    off = off.max(p.distance_squared(e[0]));
                    goes += g * k;
                    on[n] = (g * k, q);
                    n += 1;
                }
                // An edge beside the surface, as other programs write them,
                // goes along it by a little less than its own way, or more.
                let mut by = 1.0;
                if off > 1e-12 && goes != 0.0 {
                    let [x, y] = [w[0], w[1]].map(|x| s.uv_near(c.e.c.p(a.t + (t1 - a.t) * x), a.q + o + d * x));
                    let real = if swap { y.y - x.y } else { x.x - y.x };
                    if (0.9..1.1).contains(&(real / goes)) {
                        by = real / goes;
                    }
                }
                for (k, q) in &on[..n] {
                    add(&mut out, &across(s, kn, per, from, q.x, q.y, swap), k * by);
                }
            }
            // (Curves end a little beside their vertices: see `flat`.)
            if b.co != a.co {
                let n = &f.loops[li][b.co];
                let [x, y] = [c.e.c.p(c.t().1), n.e.c.p(n.t().0)].map(|p| s.uv_near(p, bq + o));
                let (m, w) = ((x + y) * 0.5, y - x);
                if w != DVec2::ZERO && c.e.c.p(c.t().1).distance(n.e.c.p(n.t().0)) < 0.05 && (x - bq - o).length() + (y - bq - o).length() < 0.1 {
                    add(&mut out, &across(s, kn, per, from, m.x, m.y, swap), if swap { w.y } else { -w.x });
                }
            }
        }
    }
    if let Some((p, q, w)) = across_to {
        // Along the cut the two sides are a turn of the other parameter apart.
        let n = ((q.y - p.y).abs() / (PI / 8.0)).ceil().max(1.0) as usize;
        for i in 0..n {
            for (x, g) in GAUSS8 {
                let r = p + (q - p) * ((i as f64 + x) / n as f64);
                add(&mut out, &across(s, kn, per, r.x, r.x + w.x, r.y, true), g * (q.y - p.y) / n as f64);
            }
        }
    }
    if f.flip {
        out.iter_mut().for_each(|x| *x = -*x);
    }
    if let Some((v, m)) = top {
        let mut cut: Vec<f64> = if ku.len() > 2 { ku.clone() } else { (0..=8).map(|i| m * i as f64 / 8.0).collect() };
        if cut.len() < 2 {
            cut = vec![0.0, m];
        }
        for w in cut.windows(2) {
            for &(x, g) in rule(ku) {
                add(&mut out, &across(s, kn, per, from, w[0] + (w[1] - w[0]) * x, v, false), g * (w[1] - w[0]));
            }
        }
    }
    // The volume is by the outward normal.
    if f.flip {
        out.iter_mut().skip(4).for_each(|x| *x = -*x);
    }
    out
}

/// Volume, area, centre of mass, second moments about the world's origin.
#[derive(Clone, Copy, Debug)]
pub struct Mass {
    pub volume: f64,
    pub area: f64,
    pub center: DVec3,
    /// `m[i][j]` is the integral of `x_i x_j`.
    pub second: [[f64; 3]; 3],
}

impl Mass {
    /// The same of the body moved by `c`.
    fn moved(self, c: DVec3) -> Mass {
        let (v, m) = (self.volume, self.center * self.volume);
        let mut second = self.second;
        for i in 0..3 {
            for j in 0..3 {
                second[i][j] += c[i] * m[j] + c[j] * m[i] + v * c[i] * c[j];
            }
        }
        Mass { center: self.center + c, second, ..self }
    }
    /// The inertia tensor about the world's origin.
    pub fn inertia(&self) -> DMat3 {
        let s = self.second;
        let t = s[0][0] + s[1][1] + s[2][2];
        let c = |i: usize| DVec3::new(-s[i][0], -s[i][1], -s[i][2]) + DVec3::AXES[i] * t;
        DMat3::from_cols(c(0), c(1), c(2))
    }
}

impl Body {
    /// Volume, area, centre and second moments (about the world's origin).
    /// A body farther off than it is large is summed about its middle and
    /// the moments moved back: summed about the origin, what its faces leave
    /// open by rounding counts as many times over as the square of how far
    /// off it is.
    pub fn mass(&self) -> Mass {
        let b = self.bbox();
        if !b.is_empty() && b.mid().length() > b.size() {
            let c = b.mid();
            let here = self.map(&Tr::translation(-c), true).mass_about_origin();
            return here.moved(c);
        }
        self.mass_about_origin()
    }
    fn mass_about_origin(&self) -> Mass {
        self.summed();
        let mut s = [0.0; 17];
        for f in &self.faces {
            add(&mut s, &f.props().0, 1.0);
        }
        let v = self.volume_from(&s);
        Mass { volume: v, area: s[0], center: if v.abs() > 1e-12 { DVec3::new(s[5], s[6], s[7]) / v } else { DVec3::new(s[1], s[2], s[3]) / s[0].max(1e-300) }, second: [[s[8], s[11], s[13]], [s[11], s[9], s[12]], [s[13], s[12], s[10]]] }
    }
    /// The sums of all faces, made on all cores if there are many to make.
    fn summed(&self) {
        let left: Vec<&F> = self.faces.iter().filter(|f| f.props.get().is_none() && !matches!(f.s, Surf::Plane { .. })).collect();
        if left.len() > 3 {
            crate::many::spread(&left, |f| f.props());
        }
    }
    /// How much of its surface is not answered by the rest of it, for all its
    /// area: next to nothing if its faces together close.
    pub fn unclosed(&self) -> f64 {
        self.summed();
        let (mut n, mut a) = (DVec3::ZERO, 0.0);
        for f in &self.faces {
            let p = f.props().0;
            n += DVec3::new(p[14], p[15], p[16]);
            a += p[0].abs();
        }
        n.length() / a.max(1e-300)
    }
    pub fn volume(&self) -> f64 {
        self.summed();
        let mut s = [0.0; 17];
        for f in &self.faces {
            add(&mut s, &f.props().0, 1.0);
        }
        self.volume_from(&s)
    }
    /// The volume from the sums of the faces, about the middle of the body
    /// rather than the world's origin. The faces of a closed body meet only
    /// to within rounding, and what they leave open counts against the
    /// volume as many times as the body is far off: a body of a thousandth
    /// of a millimetre a hundred metres away came out turned inside out.
    /// About its middle (the same sums, less the middle times the normals'
    /// sum) that goes.
    fn volume_from(&self, s: &Sum) -> f64 {
        let c = self.bbox();
        let c = if c.is_empty() { DVec3::ZERO } else { (c.lo + c.hi) * 0.5 };
        s[4] - c.dot(DVec3::new(s[14], s[15], s[16])) / 3.0
    }
    pub fn area(&self) -> f64 {
        self.summed();
        self.faces.iter().map(|f| f.props().0[0]).sum()
    }
}
