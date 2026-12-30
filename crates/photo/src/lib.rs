//! A path tracer on the CPU: the model, its appearances, the scene around
//! it and a floor, rendered to a realistic picture that gets clearer pass
//! by pass. Our own, in the spirit of PhotoView 360.

use glam::{Vec2, Vec3};
use mendy_document::looks::{Pattern, Scene, shade};

/// How a surface reflects (colors are linear).
#[derive(Clone, Debug)]
pub struct Mat {
    pub color: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    pub transparency: f32,
    pub glow: f32,
    /// Pattern, size (mm) and turn (degrees).
    pub texture: Option<(Pattern, f32, f32)>,
}

/// How a place on a face maps onto a texture (see `looks::uv_of`).
#[derive(Clone, Copy, Debug)]
pub struct FaceMap {
    pub planar: bool,
    pub normal: Vec3,
    pub center: Vec3,
    pub axis: Option<(Vec3, Vec3)>,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub mat: u32,
    pub face: u32,
}

/// The view: as `ViewInfo`, for a picture of `size` pixels.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// mm per pixel of the picture.
    pub scale: f32,
    pub eye: Option<f32>,
    pub size: (usize, usize),
    /// Parallel view: how far in front the rays begin (beyond the model).
    pub back: f32,
}

impl Camera {
    fn ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let off = Vec2::new(x - self.size.0 as f32 / 2.0, y - self.size.1 as f32 / 2.0);
        let o = self.target + self.right * off.x * self.scale - self.up * off.y * self.scale;
        match self.eye {
            Some(e) => (o, (o - (self.target - self.forward * e)).normalize()),
            // In front of all of the model.
            None => (o - self.forward * self.back, self.forward),
        }
    }
}

/// Behind the model, as the viewport shows it: a gradient from top to bottom.
#[derive(Clone, Copy, Debug)]
pub struct Backdrop {
    pub top: Vec3,
    pub bottom: Vec3,
}

pub struct World {
    pub tris: Vec<Tri>,
    pub mats: Vec<Mat>,
    pub faces: Vec<FaceMap>,
    pub scene: Scene,
    pub backdrop: Backdrop,
    pub camera: Camera,
    /// Toward the key light (follows the view, as in the viewport), and how bright.
    pub key: Vec3,
    pub key_power: f32,
    /// Height of the floor, if there is one.
    pub floor: Option<f32>,
    /// Size of the model.
    reach: f32,
    nodes: Vec<Node>,
    order: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    /// A leaf: first of `order`, and how many; else the right child (left is next).
    start: u32,
    count: u32,
}

impl World {
    /// Triangles, nodes, and the most triangles in a leaf.
    pub fn stats(&self) -> (usize, usize, u32) {
        (self.tris.len(), self.nodes.len(), self.nodes.iter().map(|n| n.count).max().unwrap_or(0))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(tris: Vec<Tri>, mats: Vec<Mat>, faces: Vec<FaceMap>, scene: Scene, backdrop: Backdrop, camera: Camera, key: Vec3, key_power: f32, floor: Option<f32>) -> World {
        let mut w = World { tris, mats, faces, scene, backdrop, camera, key: key.normalize_or(Vec3::Y), key_power, floor, reach: 1.0, nodes: vec![], order: vec![] };
        w.build();
        w.reach = w.nodes.first().map_or(1.0, |n| (n.hi - n.lo).length().max(1e-3));
        w
    }

    // -----------------------------------------------------------------
    // Bounding volume hierarchy (binned SAH)
    // -----------------------------------------------------------------

    fn build(&mut self) {
        let n = self.tris.len();
        self.order = (0..n as u32).collect();
        let cent: Vec<Vec3> = self.tris.iter().map(|t| (t.p[0] + t.p[1] + t.p[2]) / 3.0).collect();
        let bounds: Vec<(Vec3, Vec3)> = self.tris.iter().map(|t| (t.p[0].min(t.p[1]).min(t.p[2]), t.p[0].max(t.p[1]).max(t.p[2]))).collect();
        self.nodes.clear();
        if n > 0 {
            self.split(0, n, &cent, &bounds, 0);
        }
    }

    fn split(&mut self, start: usize, end: usize, cent: &[Vec3], bounds: &[(Vec3, Vec3)], depth: u32) -> usize {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let (mut clo, mut chi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for &i in &self.order[start..end] {
            let (a, b) = bounds[i as usize];
            lo = lo.min(a);
            hi = hi.max(b);
            clo = clo.min(cent[i as usize]);
            chi = chi.max(cent[i as usize]);
        }
        let me = self.nodes.len();
        self.nodes.push(Node { lo, hi, start: start as u32, count: (end - start) as u32 });
        let count = end - start;
        if count <= 4 || depth > 48 {
            return me;
        }
        // The best of a few cuts along the longest side.
        let ext = chi - clo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        if ext[axis] < 1e-9 {
            if count <= 12 {
                return me;
            }
            // All at one place: halve them anyway.
            let mid = start + count / 2;
            self.split(start, mid, cent, bounds, depth + 1);
            let right = self.split(mid, end, cent, bounds, depth + 1);
            self.nodes[me] = Node { lo, hi, start: right as u32, count: 0 };
            return me;
        }
        const BINS: usize = 12;
        let bin = |c: Vec3| (((c[axis] - clo[axis]) / ext[axis] * BINS as f32) as usize).min(BINS - 1);
        let mut boxes = [(Vec3::splat(f32::MAX), Vec3::splat(f32::MIN), 0usize); BINS];
        for &i in &self.order[start..end] {
            let b = &mut boxes[bin(cent[i as usize])];
            b.0 = b.0.min(bounds[i as usize].0);
            b.1 = b.1.max(bounds[i as usize].1);
            b.2 += 1;
        }
        let area = |lo: Vec3, hi: Vec3| {
            let d = (hi - lo).max(Vec3::ZERO);
            d.x * d.y + d.y * d.z + d.z * d.x
        };
        let mut best = (f32::MAX, 0);
        for cut in 1..BINS {
            let side = |r: std::ops::Range<usize>| r.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN), 0), |a, k| (a.0.min(boxes[k].0), a.1.max(boxes[k].1), a.2 + boxes[k].2));
            let (l, r) = (side(0..cut), side(cut..BINS));
            if l.2 == 0 || r.2 == 0 {
                continue;
            }
            let cost = area(l.0, l.1) * l.2 as f32 + area(r.0, r.1) * r.2 as f32;
            if cost < best.0 {
                best = (cost, cut);
            }
        }
        // A leaf when a cut does not pay, unless it would hold many.
        if best.1 != 0 && best.0 >= area(lo, hi) * count as f32 && count <= 12 {
            return me;
        }
        let mut mid = start;
        if best.1 != 0 {
            for k in start..end {
                if bin(cent[self.order[k] as usize]) < best.1 {
                    self.order.swap(k, mid);
                    mid += 1;
                }
            }
        }
        if mid == start || mid == end {
            // No good cut: halve them by where they lie.
            self.order[start..end].sort_unstable_by(|a, b| cent[*a as usize][axis].total_cmp(&cent[*b as usize][axis]));
            mid = start + count / 2;
        }
        self.split(start, mid, cent, bounds, depth + 1);
        let right = self.split(mid, end, cent, bounds, depth + 1);
        self.nodes[me] = Node { lo, hi, start: right as u32, count: 0 };
        me
    }

    /// The nearest triangle the ray meets: its number, distance, and where on it.
    fn hit(&self, o: Vec3, d: Vec3, far: f32) -> Option<(usize, f32, f32, f32)> {
        self.trace(o, d, far, false)
    }

    /// As `hit`; `any`: the first found will do (for shadows).
    fn trace(&self, o: Vec3, d: Vec3, far: f32, any: bool) -> Option<(usize, f32, f32, f32)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::ONE / d;
        let mut best: Option<(usize, f32, f32, f32)> = None;
        let mut far = far;
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let at = stack[top];
            let node = self.nodes[at as usize];
            if slab(o, inv, node.lo, node.hi) >= far {
                continue;
            }
            if node.count > 0 {
                for &i in &self.order[node.start as usize..(node.start + node.count) as usize] {
                    if let Some((t, u, v)) = tri_hit(o, d, &self.tris[i as usize].p) {
                        if t < far {
                            far = t;
                            best = Some((i as usize, t, u, v));
                            if any {
                                return best;
                            }
                        }
                    }
                }
            } else if top + 2 <= stack.len() {
                let (l, r) = (at + 1, node.start);
                // The nearer child first.
                let dl = slab(o, inv, self.nodes[l as usize].lo, self.nodes[l as usize].hi);
                let dr = slab(o, inv, self.nodes[r as usize].lo, self.nodes[r as usize].hi);
                let (a, b) = if dl <= dr { (r, l) } else { (l, r) };
                stack[top] = a;
                stack[top + 1] = b;
                top += 2;
            }
        }
        best
    }

    /// Is there anything between?
    fn blocked(&self, o: Vec3, d: Vec3, far: f32) -> bool {
        self.trace(o, d, far, true).is_some()
    }

    // -----------------------------------------------------------------
    // Light
    // -----------------------------------------------------------------

    /// What is seen all around (the scene's sky, lamps and walls).
    fn env(&self, d: Vec3) -> Vec3 {
        sky(&self.scene, d) * self.scene.ambient.max(0.05) * 0.38
    }

    fn background(&self, y: f32) -> Vec3 {
        let k = (y / self.camera.size.1 as f32).clamp(0.0, 1.0);
        self.backdrop.top.lerp(self.backdrop.bottom, k)
    }

    /// The light that comes back along a ray from pixel (x, y).
    fn radiance(&self, x: f32, y: f32, rng: &mut Rng, aux: &mut Aux) -> Vec3 {
        let (mut o, mut d) = self.camera.ray(x, y);
        let mut through = Vec3::ONE;
        let mut sum = Vec3::ZERO;
        // After the floor: only what the model shows in it counts.
        let mut mirror = false;
        for bounce in 0..6 {
            let model = self.hit(o, d, f32::MAX);
            let floor_t = self.floor.and_then(|h| {
                let t = (h - o.y) / d.y;
                (d.y.abs() > 1e-6 && t > 1e-4).then_some(t)
            });
            let on_floor = match (model, floor_t) {
                (Some(m), Some(f)) => f < m.1,
                (None, Some(_)) => true,
                _ => false,
            };
            if model.is_none() && !on_floor {
                if bounce == 0 {
                    let b = self.background(y);
                    aux.put(b, Vec3::ZERO, 1e9);
                    return b;
                }
                if !mirror {
                    sum += through * self.env(d);
                }
                break;
            }
            if on_floor {
                let t = floor_t.unwrap();
                let p = o + d * t;
                if bounce == 0 {
                    // The floor takes the color behind it, darkened where the
                    // model keeps the light off, and shows the model a little.
                    let b = self.background(y);
                    let up = Vec3::Y;
                    let sky = cosine(up, rng);
                    let mut lit = 1.0;
                    // Darker the nearer the model is (contact shadow).
                    if let Some((_, t, _, _)) = self.hit(p + up * 1e-3, sky, f32::MAX) {
                        lit -= 0.35 + 0.35 * (-t / self.reach * 6.0).exp();
                    }
                    if self.key.y > 0.0 && self.blocked(p + up * 1e-3, jitter(self.key, 0.03, rng), f32::MAX) {
                        lit -= 0.4 * self.key_power.min(1.0);
                    }
                    sum += b * lit.max(0.1) * 0.86;
                    aux.put(b, up, t);
                    through *= 0.14;
                    mirror = true;
                    o = p + up * 1e-3;
                    d = glossy(d, up, 0.04, rng);
                    continue;
                }
                if mirror {
                    break;
                }
                // Seen from the model: a grey floor.
                let g = Vec3::from(self.scene.ground).max(Vec3::splat(0.2));
                through *= g * 0.8;
                o = p + Vec3::Y * 1e-3;
                d = cosine(Vec3::Y, rng);
                continue;
            }
            mirror = false;
            let (i, t, u, v) = model.unwrap();
            let tri = &self.tris[i];
            let (p, off) = tri.at(u, v);
            let geo = (tri.p[1] - tri.p[0]).cross(tri.p[2] - tri.p[0]).normalize_or(Vec3::Y);
            let mut n = (tri.n[0] * (1.0 - u - v) + tri.n[1] * u + tri.n[2] * v).normalize_or(geo);
            let outside = geo.dot(d) < 0.0;
            let gn = if outside { geo } else { -geo };
            if n.dot(gn) < 0.0 {
                n = -n;
            }
            let m = &self.mats[tri.mat as usize];
            let mut color = m.color;
            if let Some((pat, size, angle)) = m.texture {
                let uv = Vec2::from_angle(angle.to_radians()).rotate(uv_of(&self.faces[tri.face as usize], p)) / size.max(1e-3);
                color *= shade(pat, uv.x.rem_euclid(1.0), uv.y.rem_euclid(1.0)).clamp(0.0, 1.5);
            }
            if bounce == 0 {
                aux.put(color, n, t);
            }
            if m.glow > 0.0 {
                sum += through * color * m.glow * 6.0;
            }
            let eps = gn * off;
            // Metal, glass, gloss or paint.
            let cos = (-d).dot(n).max(0.0);
            if rng.f() < m.metallic {
                let r = above(glossy(d, n, m.roughness, rng), gn);
                through *= color.lerp(Vec3::ONE, (1.0 - cos).powi(5));
                self.key_light(&mut sum, through * 0.5, p + eps, n, r, m.roughness);
                o = p + eps;
                d = r;
            } else {
                let f = 0.04 + 0.96 * (1.0 - cos).powi(5);
                let f = f * (1.0 - m.roughness * 0.6);
                if rng.f() < f {
                    let r = above(glossy(d, n, m.roughness, rng), gn);
                    self.key_light(&mut sum, through, p + eps, n, r, m.roughness);
                    o = p + eps;
                    d = r;
                } else if rng.f() < m.transparency {
                    // Glass: in or out, bent as by glass.
                    let eta = if outside { 1.0 / 1.5 } else { 1.5 };
                    d = refract(d, n, eta).unwrap_or_else(|| d - 2.0 * d.dot(n) * n);
                    through *= color.lerp(Vec3::ONE, 0.6);
                    o = p + d * 2e-3;
                } else {
                    through *= color;
                    // The key light, sought out (less noise).
                    if self.key.dot(n) > 0.0 && self.key.dot(gn) > 0.0 && !self.blocked(p + eps, jitter(self.key, 0.03, rng), f32::MAX) {
                        sum += through * self.key_power * self.key.dot(n);
                    }
                    o = p + eps;
                    d = above(cosine(n, rng), gn);
                }
            }
            // Paths that carry little end, the rest weigh more.
            if bounce >= 2 {
                let keep = through.max_element().clamp(0.05, 0.9);
                if rng.f() > keep {
                    break;
                }
                through /= keep;
            }
        }
        sum
    }

    /// The key light seen in a glossy reflection.
    fn key_light(&self, sum: &mut Vec3, through: Vec3, p: Vec3, _n: Vec3, r: Vec3, roughness: f32) {
        let k = r.dot(self.key);
        let width = 0.002 + roughness * roughness * 0.5;
        if k > 1.0 - width && !self.blocked(p, self.key, f32::MAX) {
            *sum += through * self.key_power * 0.6;
        }
    }

    /// One pass: a sample more in each pixel of the rows.
    pub fn pass(&self, pass: u32, rows: std::ops::Range<usize>, color: &mut [Vec3], aux: &mut [Aux]) {
        let w = self.camera.size.0;
        for (k, y) in rows.enumerate() {
            for x in 0..w {
                let mut rng = Rng::new((y * w + x) as u32, pass);
                let (jx, jy) = if pass == 0 { (0.5, 0.5) } else { (rng.f(), rng.f()) };
                let c = self.radiance(x as f32 + jx, y as f32 + jy, &mut rng, &mut aux[k * w + x]);
                // A firefly is not worth more than a bright pixel.
                let c = if c.is_finite() { c.min(Vec3::splat(20.0)) } else { Vec3::ZERO };
                color[k * w + x] += c;
            }
        }
    }
}

/// What the first hit of a pixel was: its color, normal and distance, summed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Aux {
    pub albedo: Vec3,
    pub normal: Vec3,
    pub depth: f32,
    pub n: f32,
}

impl Aux {
    fn put(&mut self, albedo: Vec3, normal: Vec3, depth: f32) {
        self.albedo += albedo;
        self.normal += normal;
        self.depth += depth.min(1e9);
        self.n += 1.0;
    }
}

impl Tri {
    /// The point of a hit, and how far off the surface the next ray has to
    /// start. From the corners, not along the ray: from a camera far away
    /// that is rounded to a place below the surface, and long thin triangles
    /// of a large model came to lie in their own shadow.
    fn at(&self, u: f32, v: f32) -> (Vec3, f32) {
        let p = self.p[0] + (self.p[1] - self.p[0]) * u + (self.p[2] - self.p[0]) * v;
        (p, 1e-3 + p.abs().max_element() * 1e-6)
    }
}

fn slab(o: Vec3, inv: Vec3, lo: Vec3, hi: Vec3) -> f32 {
    let (a, b) = ((lo - o) * inv, (hi - o) * inv);
    let (near, far) = (a.min(b).max_element().max(0.0), a.max(b).min_element());
    if near <= far { near } else { f32::MAX }
}

fn tri_hit(o: Vec3, d: Vec3, p: &[Vec3; 3]) -> Option<(f32, f32, f32)> {
    let (e1, e2) = (p[1] - p[0], p[2] - p[0]);
    let h = d.cross(e2);
    let a = e1.dot(h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = o - p[0];
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * d.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * e2.dot(q);
    (t > 1e-5).then_some((t, u, v))
}

/// A direction around `n`, more often near it.
fn cosine(n: Vec3, rng: &mut Rng) -> Vec3 {
    let (a, r) = (rng.f() * std::f32::consts::TAU, rng.f().sqrt());
    let (x, y) = n.any_orthonormal_pair();
    (x * a.cos() * r + y * a.sin() * r + n * (1.0 - r * r).max(0.0).sqrt()).normalize()
}

/// A direction that goes off the surface, not into it (the smooth normal
/// differs from the flat triangle).
fn above(d: Vec3, gn: Vec3) -> Vec3 {
    let k = d.dot(gn);
    if k > 1e-4 { d } else { (d - gn * (2.0 * k - 1e-3)).normalize() }
}

/// The mirror direction, blurred by how rough the surface is (GGX).
fn glossy(d: Vec3, n: Vec3, roughness: f32, rng: &mut Rng) -> Vec3 {
    let alpha = (roughness * roughness).max(1e-4);
    let (u1, u2) = (rng.f(), rng.f());
    let t = ((1.0 - u1) / (1.0 + (alpha * alpha - 1.0) * u1)).sqrt();
    let s = (1.0 - t * t).max(0.0).sqrt();
    let a = u2 * std::f32::consts::TAU;
    let (x, y) = n.any_orthonormal_pair();
    let h = (x * s * a.cos() + y * s * a.sin() + n * t).normalize();
    d - 2.0 * d.dot(h) * h
}

fn jitter(d: Vec3, spread: f32, rng: &mut Rng) -> Vec3 {
    let (x, y) = d.any_orthonormal_pair();
    (d + (x * (rng.f() - 0.5) + y * (rng.f() - 0.5)) * spread * 2.0).normalize()
}

fn refract(d: Vec3, n: Vec3, eta: f32) -> Option<Vec3> {
    let c = -n.dot(d);
    let k = 1.0 - eta * eta * (1.0 - c * c);
    (k >= 0.0).then(|| (d * eta + n * (eta * c - k.sqrt())).normalize())
}

fn uv_of(f: &FaceMap, p: Vec3) -> Vec2 {
    match (f.planar, f.axis) {
        (false, Some((o, d))) => {
            let z = d.normalize_or(Vec3::Z);
            let x = z.any_orthonormal_vector();
            let q = p - o;
            let a = q.dot(z.cross(x)).atan2(q.dot(x));
            Vec2::new(a * f.radius.max(1e-3), q.dot(z))
        }
        _ => {
            let n = if f.planar { f.normal } else { (p - f.center).normalize_or(Vec3::Z) };
            let a = n.abs();
            if a.y >= a.x && a.y >= a.z { Vec2::new(p.x, -p.z) } else if a.x >= a.z { Vec2::new(p.z, p.y) } else { Vec2::new(p.x, p.y) }
        }
    }
}

/// Small and quick random numbers, the same for a pixel and pass every time.
pub struct Rng(u32);

impl Rng {
    fn new(pixel: u32, pass: u32) -> Rng {
        let mut r = Rng(pixel.wrapping_mul(9781).wrapping_add(pass.wrapping_mul(6271)).wrapping_add(0x9e37_79b9) | 1);
        r.next();
        r.next();
        r
    }
    fn next(&mut self) -> u32 {
        // PCG-like hash step.
        self.0 = self.0.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let w = ((self.0 >> ((self.0 >> 28) + 4)) ^ self.0).wrapping_mul(277_803_737);
        (w >> 22) ^ w
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

// ---------------------------------------------------------------------
// From light to a picture
// ---------------------------------------------------------------------

/// Smooths the grain away, keeping edges: where the normal, the color of
/// the surface or the distance changes, nothing is mixed (à-trous filter).
pub fn denoise(color: &[Vec3], aux: &[Aux], w: usize, h: usize, strength: f32) -> Vec<Vec3> {
    let alb: Vec<Vec3> = aux.iter().map(|a| a.albedo / a.n.max(1.0)).collect();
    let nor: Vec<Vec3> = aux.iter().map(|a| (a.normal / a.n.max(1.0)).normalize_or_zero()).collect();
    let dep: Vec<f32> = aux.iter().map(|a| a.depth / a.n.max(1.0)).collect();
    // The light alone, without the color of the surface.
    let mut cur: Vec<Vec3> = color.iter().zip(&alb).map(|(c, a)| *c / a.max(Vec3::splat(0.02))).collect();
    // A quick stand-in for exp(-x), x >= 0.
    let fall = |x: f32| 1.0 / (1.0 + x + 0.5 * x * x);
    let lum = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    const KERNEL: [f32; 3] = [0.25, 0.5, 0.25];
    for level in 0..5 {
        let step = 1i32 << level;
        let sigma = strength * 0.5 / (1 << level) as f32 + 0.02;
        let prev = cur.clone();
        let light: Vec<f32> = prev.iter().map(|c| lum(*c)).collect();
        let row = |y: usize, out: &mut [Vec3]| {
            let y = y as i32;
            for x in 0..w as i32 {
                let i = y as usize * w + x as usize;
                let (n0, a0, z0, l0) = (nor[i], alb[i], dep[i], light[i]);
                let (mut sum, mut wsum) = (Vec3::ZERO, 0.0);
                for (ky, wy) in KERNEL.iter().enumerate() {
                    let yy = y + (ky as i32 - 1) * step;
                    if yy < 0 || yy >= h as i32 {
                        continue;
                    }
                    for (kx, wx) in KERNEL.iter().enumerate() {
                        let xx = x + (kx as i32 - 1) * step;
                        if xx < 0 || xx >= w as i32 {
                            continue;
                        }
                        let j = yy as usize * w + xx as usize;
                        let wn = n0.dot(nor[j]).max(0.0).powi(32);
                        if wn < 1e-3 {
                            continue;
                        }
                        let x2 = (a0 - alb[j]).length() * 12.0 + (z0 - dep[j]).abs() / (z0.abs() * 0.02 * step as f32 + 1e-3) + (l0 - light[j]).abs() / (sigma * (l0 + 0.05));
                        let k = wx * wy * wn * fall(x2);
                        sum += prev[j] * k;
                        wsum += k;
                    }
                }
                out[x as usize] = if wsum > 1e-9 { sum / wsum } else { prev[i] };
            }
        };
        rows(&mut cur, w, h, &row);
    }
    cur.iter().zip(&alb).map(|(c, a)| *c * a.max(Vec3::splat(0.02))).collect()
}

/// Each row of `out` made by `f`, on all the cores there are.
fn rows(out: &mut [Vec3], w: usize, h: usize, f: &(dyn Fn(usize, &mut [Vec3]) + Sync)) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let per = h.div_ceil(cores).max(1);
        std::thread::scope(|s| {
            for (k, part) in out.chunks_mut(per * w).enumerate() {
                s.spawn(move || {
                    for (r, line) in part.chunks_mut(w).enumerate() {
                        f(k * per + r, line);
                    }
                });
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    for (y, line) in out.chunks_mut(w).enumerate().take(h) {
        f(y, line);
    }
}

/// To 8-bit sRGB, with a filmic curve so that bright light does not clip.
pub fn to_rgba(color: &[Vec3], exposure: f32) -> Vec<u8> {
    let film = |x: f32| {
        let x = x * exposure;
        ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
    };
    let srgb = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let mut out = Vec::with_capacity(color.len() * 4);
    for c in color {
        for v in [c.x, c.y, c.z] {
            out.push((srgb(film(v)) * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        out.push(255);
    }
    out
}

/// What is seen of a scene in a direction (as `looks::sky` in the app,
/// which makes the viewport's reflections from it).
pub fn sky(s: &Scene, d: Vec3) -> Vec3 {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| Vec3::from(a).lerp(Vec3::from(b), k);
    let mut c = if d.y >= 0.0 { mix(s.horizon, s.sky, d.y.sqrt()) } else { mix(s.horizon, s.ground, (-d.y * 5.0).min(1.0)) };
    let wall = (d.z.atan2(d.x) * 3.0 + 0.6).sin() * 0.5 + (d.z.atan2(d.x) * 7.0).sin() * 0.14;
    c *= 1.0 + 0.62 * wall * (1.0 - d.y * d.y);
    for (dir, size, bright) in &s.lamps {
        let k = d.dot(Vec3::from(*dir).normalize_or_zero());
        let edge = ((k - size) / (1.0 - size).max(1e-3) * 4.0).clamp(0.0, 1.0);
        c += Vec3::splat(*bright * edge);
    }
    c
}

/// sRGB color to linear light.
pub fn linear(c: [f32; 3]) -> Vec3 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    Vec3::new(f(c[0]), f(c[1]), f(c[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box of 10 mm, its top and a side, lit from above.
    fn cube() -> World {
        let c = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * 10.0;
        let quads = [
            ([c(0., 1., 0.), c(0., 1., 1.), c(1., 1., 1.), c(1., 1., 0.)], Vec3::Y),
            ([c(0., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(0., 1., 1.)], Vec3::Z),
            ([c(1., 0., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., 0., 1.)], Vec3::X),
            ([c(0., 0., 0.), c(1., 0., 0.), c(1., 0., 1.), c(0., 0., 1.)], -Vec3::Y),
            ([c(0., 0., 0.), c(0., 1., 0.), c(1., 1., 0.), c(1., 0., 0.)], -Vec3::Z),
            ([c(0., 0., 0.), c(0., 0., 1.), c(0., 1., 1.), c(0., 1., 0.)], -Vec3::X),
        ];
        let mut tris = vec![];
        for (q, n) in quads {
            for t in [[0, 1, 2], [0, 2, 3]] {
                let mut p = t.map(|i| q[i]);
                if (p[1] - p[0]).cross(p[2] - p[0]).dot(n) < 0.0 {
                    p.swap(1, 2);
                }
                tris.push(Tri { p, n: [n; 3], mat: 0, face: 0 });
            }
        }
        let mat = Mat { color: Vec3::splat(0.6), metallic: 0.0, roughness: 0.5, transparency: 0.0, glow: 0.0, texture: None };
        let face = FaceMap { planar: true, normal: Vec3::Y, center: Vec3::ZERO, axis: None, radius: 1.0 };
        let fwd = Vec3::new(-1.0, -1.0, -1.0).normalize();
        let right = Vec3::Y.cross(-fwd).normalize();
        let up = (-fwd).cross(right);
        let camera = Camera { target: Vec3::splat(5.0), right, up, forward: fwd, scale: 0.1, eye: None, size: (200, 200), back: 100.0 };
        let scene = Scene::default();
        World::new(tris, vec![mat], vec![face], scene, Backdrop { top: Vec3::ONE, bottom: Vec3::ONE }, camera, Vec3::new(0.3, 1.0, 0.2), 1.25, None)
    }

    /// The light on a face, seen from the camera through the pixel at `at`.
    fn seen(w: &World, at: (f32, f32)) -> f32 {
        let mut sum = 0.0;
        for i in 0..200 {
            let mut rng = Rng::new(7, i);
            sum += w.radiance(at.0, at.1, &mut rng, &mut Aux::default()).x;
        }
        sum / 200.0
    }

    /// A lid far from the origin, in thin triangles from one point of its rim
    /// as the kernel makes them, seen from far away: the light reaches all.
    #[test]
    fn a_large_flat_lid_is_not_in_its_own_shadow() {
        use std::f32::consts::TAU;
        let mut w = cube();
        let c = Vec3::new(1900.0, 1523.7, -700.0);
        let rim: Vec<Vec3> = (0..96).map(|k| c + Vec3::new((k as f32 * TAU / 96.0).cos(), 0.0, (k as f32 * TAU / 96.0).sin()) * 210.0).collect();
        let tris: Vec<Tri> = (1..95).map(|k| Tri { p: [rim[0], rim[k + 1], rim[k]], n: [Vec3::Y; 3], mat: 0, face: 0 }).collect();
        let key = Vec3::new(0.3, 1.0, 0.2).normalize();
        w = World::new(tris, std::mem::take(&mut w.mats), std::mem::take(&mut w.faces), w.scene, w.backdrop, w.camera, key, 1.0, None);
        let d = Vec3::new(-1.0, -0.8, -1.0).normalize();
        let (mut met, mut dark, mut before) = (0, 0, 0);
        for k in 0..40000 {
            let a = c + Vec3::new((k % 200) as f32 - 100.0, 0.0, (k / 200) as f32 - 100.0) * 1.37;
            let o = a - d * 7000.0;
            let Some((i, t, u, v)) = w.hit(o, d, f32::MAX) else { continue };
            let (p, off) = w.tris[i].at(u, v);
            met += 1;
            dark += w.blocked(p + Vec3::Y * off, key, f32::MAX) as u32;
            before += w.blocked(o + d * t + Vec3::Y * 1e-3, key, f32::MAX) as u32;
        }
        assert!(met > 20000 && before > 0 && dark == 0, "{met} met, {dark} dark, {before} before");
    }

    #[test]
    fn tops_and_sides_differ() {
        let w = cube();
        // Above the middle: the top; below it: the sides.
        let (top, side) = (seen(&w, (100.0, 70.0)), seen(&w, (80.0, 130.0)));
        eprintln!("top {top}, side {side}");
        assert!(top > side * 1.3, "top {top}, side {side}");
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    /// Leaves stay small, whatever the triangles are like.
    #[test]
    fn leaves_are_small() {
        let tris: Vec<Tri> = (0..5000).map(|i| {
            let x = (i % 50) as f32 * 0.01;
            let p = [Vec3::new(x, 0.0, 0.0), Vec3::new(x, 1.0, 0.0), Vec3::new(x, 0.0, 100.0)];
            Tri { p, n: [Vec3::X; 3], mat: 0, face: 0 }
        }).collect();
        let cam = Camera { target: Vec3::ZERO, right: Vec3::X, up: Vec3::Y, forward: -Vec3::Z, scale: 1.0, eye: None, size: (4, 4), back: 10.0 };
        let w = World::new(tris, vec![], vec![], Scene::default(), Backdrop { top: Vec3::ONE, bottom: Vec3::ONE }, cam, Vec3::Y, 1.0, None);
        let most = w.nodes.iter().filter(|n| n.count > 0).map(|n| n.count).max().unwrap();
        assert!(most <= 12, "{most}");
    }

    #[test]
    #[ignore]
    fn ray_speed() {
        let mut rng = Rng::new(3, 3);
        let tris: Vec<Tri> = (0..20000).map(|_| {
            let c = Vec3::new(rng.f(), rng.f(), rng.f()) * 100.0;
            let p = [c, c + Vec3::new(rng.f(), rng.f(), rng.f()) * 3.0, c + Vec3::new(rng.f(), rng.f(), rng.f()) * 3.0];
            Tri { p, n: [Vec3::Y; 3], mat: 0, face: 0 }
        }).collect();
        let cam = Camera { target: Vec3::ZERO, right: Vec3::X, up: Vec3::Y, forward: -Vec3::Z, scale: 1.0, eye: None, size: (4, 4), back: 10.0 };
        let t = std::time::Instant::now();
        let w = World::new(tris, vec![], vec![], Scene::default(), Backdrop { top: Vec3::ONE, bottom: Vec3::ONE }, cam, Vec3::Y, 1.0, None);
        eprintln!("build {:?} {:?}", t.elapsed(), w.stats());
        let t = std::time::Instant::now();
        let mut hits = 0;
        for _ in 0..1_000_000 {
            let o = Vec3::new(rng.f(), rng.f(), rng.f()) * 100.0;
            let d = Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5).normalize();
            hits += w.hit(o, d, f32::MAX).is_some() as u32;
        }
        eprintln!("1M rays in {:?}, {hits} hits", t.elapsed());
    }

    #[test]
    #[ignore]
    fn denoise_time() {
        let (w, h) = (1330, 812);
        let mut rng = Rng::new(1, 1);
        let color: Vec<Vec3> = (0..w * h).map(|_| Vec3::splat(rng.f())).collect();
        let aux: Vec<Aux> = (0..w * h).map(|i| Aux { albedo: Vec3::splat(0.5), normal: if i % w < w / 2 { Vec3::Y } else { Vec3::X }, depth: 10.0, n: 1.0 }).collect();
        let t = std::time::Instant::now();
        let d = denoise(&color, &aux, w, h, 1.0);
        let a = t.elapsed();
        let t = std::time::Instant::now();
        let _ = to_rgba(&d, 1.0);
        eprintln!("denoise {:?}, to_rgba {:?}", a, t.elapsed());
    }
}
