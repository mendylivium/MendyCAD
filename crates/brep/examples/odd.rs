//! Odd shapes, and every face of them looked at: `odd <kind or *> <first> <count>`.
//! Each is measured in ways that do not know of each other: the exact sums,
//! the triangles, the profile it was turned from, its halves, its file.
//! `odd files <file>...` looks at the bodies of STEP files instead.
use mendy_brep::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

struct Dice(u64);
impl Dice {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn n(&mut self, n: usize) -> usize { (self.f() * n as f64) as usize % n }
    fn r(&mut self, a: f64, b: f64) -> f64 { a + (b - a) * self.f() }
    fn yes(&mut self, p: f64) -> bool { self.f() < p }
    fn dir(&mut self) -> DVec3 { loop { let v = v3(self.r(-1., 1.), self.r(-1., 1.), self.r(-1., 1.)); if v.length() > 0.2 && v.length() < 1.0 { return v.normalize(); } } }
}
fn v3(x: f64, y: f64, z: f64) -> DVec3 { DVec3::new(x, y, z) }
const Z: DVec3 = DVec3::Z;
const O: DVec3 = DVec3::ZERO;

const FINE: Tessellation = Tessellation { deflection_linear: 1e-4, deflection_angular: 0.05, relative_linear: true };
const SHOWN: [Tessellation; 3] = [Tessellation { deflection_linear: 0.0008, deflection_angular: 0.12, relative_linear: true }, Tessellation { deflection_linear: 0.003, deflection_angular: 0.25, relative_linear: true }, FINE];

fn name(f: &Face) -> String {
    match f.surface().map(|s| s.kind) {
        Some(k) => format!("{k:?}").replace(['{', '}', ' '], ""),
        None => "Sheet".into(),
    }
}

/// All that is wrong with a solid.
fn faults(s: &Solid) -> Vec<String> {
    let mut bad = vec![];
    let (v, a) = (s.volume(), s.area());
    if !s.is_closed() { bad.push("open".into()); }
    if !s.is_valid() { bad.push("not valid".into()); }
    let gap = s.body().unclosed();
    if gap > 1e-6 { bad.push(format!("GAP {gap:.1e}")); }
    let [lo, hi] = s.bounding_box();
    let size = (hi - lo).length();
    for (k, t) in SHOWN.into_iter().enumerate() {
        let what = ["shown", "coarse", "fine"][k];
        let m = match Solid::mesh([s], t) { Ok(m) => m, Err(e) => { bad.push(format!("{what}: no mesh {e:?}")); continue } };
        let mut of: HashMap<u64, (f64, usize, usize, f64)> = HashMap::new();
        let mut ids: HashMap<[u64; 3], usize> = HashMap::new();
        let mut sides: HashMap<(usize, usize), i32> = HashMap::new();
        let mut mv = 0.0;
        for (i, t) in m.indices.chunks_exact(3).enumerate() {
            let p = [0, 1, 2].map(|j| m.vertices[t[j]]);
            let c = (p[1] - p[0]).cross(p[2] - p[0]);
            let n: DVec3 = t.iter().map(|j| m.normals[*j]).sum();
            let e = of.entry(m.face_ids[i]).or_default();
            e.0 += c.length() / 2.0; e.1 += 1;
            if c.dot(n) < -1e-9 * size * size { e.2 += 1; e.3 += c.length() / 2.0 }
            mv += (p[0] - lo).dot((p[1] - lo).cross(p[2] - lo)) / 6.0;
            let q = p.map(|p| { let n = ids.len(); *ids.entry(p.to_array().map(|x| (x + 0.0).to_bits())).or_insert(n) });
            for j in 0..3 { *sides.entry((q[j], q[(j + 1) % 3])).or_default() += 1; }
        }
        let loose = sides.iter().filter(|((a, b), n)| sides.get(&(*b, *a)) != Some(n)).count();
        if loose > 0 { bad.push(format!("{what}: {loose} open sides of triangles")); }
        let room = [0.06, 0.15, 0.01][k];
        for f in s.iter_face() {
            let w = f.area();
            let (x, n, over, oa) = of.get(&f.id()).copied().unwrap_or_default();
            if w <= 0.0 { if k == 0 { bad.push(format!("area {w:.6} of {}", name(f))); } }
            else if n == 0 { if w > 1e-9 * size * size { bad.push(format!("{what}: HOLE, no triangles on {} of {w:.6} at {:.3}", name(f), f.center())); } }
            else if (x - w).abs() > room * w + 2e-6 * size * size + t.deflection_linear * size * f.iter_edge().map(Edge::length).sum::<f64>() { bad.push(format!("{what}: triangles {x:.5} for {w:.5} on {} at {:.3}", name(f), f.center())); }
            if over > 0 && oa > 1e-3 * w { bad.push(format!("{what}: {over} triangles turned over on {} ({oa:.5} of {w:.5})", name(f))); }
        }
        if (mv - v).abs() > [0.03, 0.08, 0.004][k] * v.abs() + 1e-3 * size * a * [0.2, 0.8, 0.02][k] { bad.push(format!("{what}: triangles hold {mv:.5} for {v:.5}")); }
        if k == 2 {
            let (l, h) = m.indices.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), i| (l.min(m.vertices[*i]), h.max(m.vertices[*i])));
            let (under, over) = ((lo - l).max(h - hi).max_element(), (l - lo).max(hi - h).max_element());
            if under > 1e-3 * size || over > 2e-3 * size { bad.push(format!("box off by {under:.5} {over:.5}: {:.5} {:.5}, triangles {:.5} {:.5}", lo, hi, l, h)); }
            // Do the triangles lie on their faces?
            let by: HashMap<u64, &Face> = s.iter_face().map(|f| (f.id(), f)).collect();
            let step = m.face_ids.len() / 400 + 1;
            let mut far = (0.0, String::new());
            for (i, t) in m.indices.chunks_exact(3).enumerate().step_by(step) {
                let p = (m.vertices[t[0]] + m.vertices[t[1]] + m.vertices[t[2]]) / 3.0;
                if let Some(f) = by.get(&m.face_ids[i]) { let d = f.project(p).0.distance(p); if d > far.0 { far = (d, format!("{} from {p:?} to {:?}, a corner at {:.5}", name(f), f.project(p).0, t.iter().map(|i| m.vertices[*i].distance(p)).fold(f64::INFINITY, f64::min))); } }
            }
            if far.0 > 2e-3 * size { bad.push(format!("triangles {:.4} off their {}", far.0, far.1)); }
        }
    }
    // Its files.
    let same = |t: &Solid, what: &str, bad: &mut Vec<String>| {
        if (t.volume() - v).abs() > 1e-5 * v.abs() + 1e-7 * size * a + 1e-8 * size.powi(3) { bad.push(format!("{what}: volume {:.6} for {v:.6}", t.volume())); }
        if (t.area() - a).abs() > 1e-5 * a { bad.push(format!("{what}: area {:.6} for {a:.6}", t.area())); }
        if s.is_valid() && !t.is_valid() { bad.push(format!("{what}: not valid")); }
    };
    let mut b = vec![];
    Solid::write_step([s], &mut b).unwrap();
    match Solid::read_step(&mut &b[..]) {
        Ok(r) if r.len() == s.body().solids().len() => {
            let all = Solid::new(mendy_brep::topo::Body::new(r.iter().flat_map(|s| s.body().faces.clone()).collect()));
            same(&all, "step", &mut bad);
            let (n, m) = (all.iter_face().count(), s.iter_face().count());
            if n != m { bad.push(format!("step: {n} faces for {m}")); }
        }
        Ok(r) => bad.push(format!("step: {} bodies", r.len())),
        Err(e) => bad.push(format!("step: {e:?}")),
    }
    same(&s.share().mirror(v3(1., 2., 3.), v3(1., 2., -1.).normalize()), "mirrored", &mut bad);
    same(&s.share().rotate(v3(3., 1., 2.), v3(1., 2., 3.).normalize(), 1.0), "turned", &mut bad);
    bad
}

type Out = Result<Vec<Solid>, String>;
thread_local! { static TOLD: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) }; }
fn tell(s: String) { println!("{s}"); TOLD.with(|t| t.borrow_mut().push(s)); }
/// All that is wrong with a case (what is refused and what is slow is not).
#[allow(dead_code)]
pub fn wrong(kind: &str, seed: u64) -> Vec<String> {
    TOLD.with(|t| t.borrow_mut().clear());
    case(kind, seed);
    TOLD.with(|t| t.borrow_mut().drain(..).filter(|s| s.contains("|BAD|")).collect())
}
struct Say { head: String, step: usize, quiet: bool, at: std::time::Instant }
impl Say {
    fn look(&mut self, what: &str, r: Out) -> Vec<Solid> {
        self.step += 1;
        let h = format!("{}.{}|{what}", self.head, self.step);
        let took = self.at.elapsed().as_secs_f64();
        if took > 1.5 { tell(format!("{h}|SLOW|{took:.1} s")); }
        match r {
            Err(e) => { tell(format!("{h}|FAILS|{}", e.replace('\n', " "))); vec![] }
            Ok(v) => {
                let t = std::time::Instant::now();
                let mut any = false;
                for s in &v { for b in faults(s) { any = true; tell(format!("{h}|BAD|{b}")); } }
                if !any && !self.quiet { println!("{h}|ok|{:.0}", t.elapsed().as_secs_f64() * 1e3); }
                if any && let Ok(d) = std::env::var("DUMP") { let f = std::fs::File::create(format!("{d}/{}.{}.brep", self.head.replace('|', "_"), self.step)).unwrap(); Solid::write_brep(&v, &mut &f).unwrap(); }
                let took = t.elapsed().as_secs_f64();
                if took > 10. { println!("{h}|SLOW|looking took {took:.0} s"); }
                self.at = std::time::Instant::now();
                v
            }
        }
    }
    fn note(&self, what: &str, t: String) { tell(format!("{}.{}|{what}|BAD|{t}", self.head, self.step)); }
}
fn some<T>(r: Result<T, Error>) -> Result<T, String> { r.map_err(|e| format!("{e:?}")) }
fn one(r: Result<Solid, Error>) -> Out { some(r).map(|s| vec![s]) }
fn vol(v: &[Solid]) -> f64 { v.iter().map(Solid::volume).sum() }

/// Points of a piece, thick enough to measure by.
fn along(e: &Edge) -> Vec<DVec3> {
    // Arcs by their own sums: three points of one give it.
    let n = 20000;
    let p = e.approximation_segments(FINE);
    let (a, m, b) = (p[0], p[p.len() / 2], p[p.len() - 1]);
    let (u, v) = (m - a, b - a);
    let w = u.cross(v);
    if p.len() > 2 && w.length() > 1e-9 && e.start_tangent().cross(u).length() > 1e-12 {
        let c = a + (w.cross(u) * v.length_squared() + v.cross(w) * u.length_squared()) / (2. * w.length_squared());
        let r = a.distance(c);
        if p.iter().all(|p| (p.distance(c) - r).abs() < 1e-9 * r) {
            let x = (a - c) / r;
            let y = w.normalize().cross(x);
            let t = (b - c).dot(y).atan2((b - c).dot(x)).rem_euclid(TAU);
            return (0..=n).map(|i| { let t = t * i as f64 / n as f64; c + (x * t.cos() + y * t.sin()) * r }).collect();
        }
    }
    e.approximation_segments(Tessellation { deflection_linear: 1e-9, deflection_angular: 0.0005, relative_linear: true })
}

/// Half a section beside the axis (XZ, x >= 0), any of lines, arcs whose
/// middle may lie past the axis, and free curves. The volume it sweeps in
/// all of a turn, too.
fn half(d: &mut Dice, size: f64) -> Option<(Vec<Edge>, f64)> {
    let on_axis = d.yes(0.7);
    let n = 2 + d.n(4);
    // Round a middle, so that it does not cross itself.
    let (a0, a1) = if on_axis { (-PI / 2., PI / 2.) } else { (-PI, PI) };
    let (cx, sq) = if on_axis { (0.0, d.r(0.3, 1.6)) } else { (size * d.r(1.05, 2.5), d.r(0.5, 1.5)) };
    let m = if on_axis { n + 1 } else { n + 2 };
    let mut p: Vec<DVec3> = (0..m).map(|i| {
        let t = a0 + (a1 - a0) * if on_axis { i as f64 / n as f64 } else { (i as f64 + d.r(-0.2, 0.2)) / m as f64 };
        let r = size * d.r(0.6, 1.0);
        v3(cx + r * t.cos(), 0., sq * r * t.sin())
    }).collect();
    if on_axis { p[0].x = 0.; let l = p.len() - 1; p[l].x = 0.; }
    // Now and then flat ends or straight sides.
    if on_axis && d.yes(0.4) { p[1].z = p[0].z; }
    if p.len() > 3 && d.yes(0.4) { p[2].x = p[1].x.max(0.1 * size); p[1].x = p[2].x; }
    let mut e = vec![];
    let last = if on_axis { p.len() - 1 } else { p.len() };
    for i in 0..last {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let l = a.distance(b);
        if l < 0.05 * size { return None; }
        let side = (b - a).cross(DVec3::Y).normalize();
        let x = match d.n(6) {
            0 | 1 => Edge::line(a, b),
            // Nearly flat up to nearly half a turn, either way.
            2..=4 => { let h = l * [0.03, 0.12, 0.25, 0.45][d.n(4)] * if d.yes(0.65) { 1. } else { -1. }; Edge::arc_3pts(a, (a + b) / 2. + side * h, b) }
            _ => { let (h, k) = (l * d.r(-0.2, 0.2), l * d.r(-0.2, 0.2)); Edge::bspline(&[a, a.lerp(b, 0.33) + side * h, a.lerp(b, 0.66) + side * k, b], BSplineEnd::NotAKnot) }
        }.ok()?;
        e.push(x);
    }
    // On the right side of the axis, and nowhere through itself?
    let q: Vec<Vec<DVec3>> = e.iter().map(|e| e.approximation_segments(Tessellation { deflection_linear: 1e-4, deflection_angular: 0.05, relative_linear: true })).collect();
    if q.iter().flatten().any(|p| p.x < -1e-9) || q.iter().any(|q| q[1..q.len() - 1].iter().any(|p| p.x < 1e-3 * size)) { return None; }
    let s: Vec<(usize, DVec3, DVec3)> = q.iter().enumerate().flat_map(|(i, q)| q.windows(2).map(move |w| (i, w[0], w[1]))).collect();
    let cr = |a: DVec3, b: DVec3, c: DVec3| (b.x - a.x) * (c.z - a.z) - (b.z - a.z) * (c.x - a.x);
    for (i, a) in s.iter().enumerate() { for b in &s[i + 1..] {
        if a.0 != b.0 && a.1.distance(b.1).min(a.1.distance(b.2)).min(a.2.distance(b.1)).min(a.2.distance(b.2)) > 1e-9 && cr(a.1, a.2, b.1) * cr(a.1, a.2, b.2) <= 0. && cr(b.1, b.2, a.1) * cr(b.1, b.2, a.2) <= 0. { return None; }
    } }
    let w: f64 = e.iter().map(|e| along(e).windows(2).map(|w| { let (a, b) = (w[0], w[1]); (b.z - a.z) * (a.x * a.x + a.x * b.x + b.x * b.x) / 6. }).sum::<f64>()).sum();
    if on_axis { e.push(Edge::line(*p.last()?, p[0]).ok()?); }
    Some((e, w.abs() * TAU))
}
/// What a section is made of, and what each face lacks: an exact face of a
/// turned piece has a known area and a known part of the volume.
fn told(e: &[Edge], s: &Solid) {
    for e in e { let q = along(e); let a: f64 = q.windows(2).map(|w| (w[0].x + w[1].x) / 2. * w[0].distance(w[1])).sum::<f64>() * TAU; eprintln!("  piece {:.3} - {:.3} - {:.3} turns over {a:.6}", q[0], q[q.len() / 2], q[q.len() - 1]); }
    if std::env::var("TELL").is_ok_and(|t| t == "2") { for f in &s.body().faces { if let mendy_brep::surf::Surf::Sheet(_) = f.s { eprintln!("  sheet ranges poles {:?} {:?}", f.trim().s.poles(), f.trim().s.period_u()); for r in &f.trim().rounds { for p in &r.pts { eprintln!("    {:?} co {} t {:.4} {:.4}", p.q, p.co, p.t, p.p); } } } } }
    for f in s.iter_face() { eprintln!("  face {} area {:.6} edges {}", name(f), f.area(), f.iter_edge().count()); }
}
fn turned(d: &mut Dice, size: f64, whole: bool) -> (Result<Solid, String>, f64) {
    loop {
        if let Some((e, v)) = half(d, size) {
            let a = if whole || d.yes(0.6) { TAU } else { d.r(0.2, 6.0) };
            let s = some(Solid::revolve(&e, O, Z, a));
            if let (Ok(s), Ok(_)) = (&s, std::env::var("TELL")) { eprintln!("  turned by {a}, {v:.6}"); told(&e, s); }
            return (s, v * a / TAU);
        }
    }
}
/// Something to cut or join with.
fn tool(d: &mut Dice, size: f64, r: f64) -> Solid {
    let h = 5. * size;
    // Along the axis, beside it, from the side or anyhow.
    let place = |d: &mut Dice, s: Solid| match d.n(5) {
        0 => s,
        1 => s.translate(v3(r, 0., 0.)),
        2 => s.translate(v3(size * d.r(-0.6, 0.6), size * d.r(-0.6, 0.6), 0.)),
        3 => s.rotate(O, DVec3::X, PI / 2.).translate(v3(size * [0., 0.3][d.n(2)], 0., size * d.r(-0.4, 0.4))),
        _ => { let (a, t) = (d.dir(), d.r(0., 6.)); s.rotate(O, a, t).translate(v3(size * d.r(-0.4, 0.4), size * d.r(-0.4, 0.4), size * d.r(-0.4, 0.4))) }
    };
    let s = match d.n(7) {
        0 | 1 => Solid::cylinder(r, Z * h).translate(Z * -h / 2.),
        2 => Solid::cube(v3(-r, -r * 0.7, -h / 2.), v3(r, r * 0.7, h / 2.)),
        3 => Solid::sphere(r * 1.5).translate(Z * size * d.r(-1., 1.)),
        4 => Solid::cone(r * 1.5, 0., Z * size).translate(Z * size * d.r(-1., 0.5)),
        5 => Solid::torus(size * 0.7, r * 0.6, Z).translate(Z * size * d.r(-0.6, 0.6)),
        _ => { let k = size * 3.; Solid::cube(v3(-k, -k, 0.), v3(k, k, k)).translate(Z * size * d.r(-0.4, 0.4)) }
    };
    place(d, s)
}
/// The four ways to put two together, and whether they agree.
fn mixed(l: &mut Say, a: &Solid, b: &Solid) -> Vec<Solid> {
    if let Ok(d) = std::env::var("PUT") { for (n, s) in [("a", a), ("b", b)] { Solid::write_brep([s], &mut std::fs::File::create(format!("{d}/{}.{}{n}.brep", l.head.replace('|', "_"), l.step + 1)).unwrap()).unwrap(); } }
    let j = l.look("a+b", some((a + b).build_vec()));
    let c = l.look("a*b", some((a * b).build_vec()));
    let x = l.look("a-b", some((a - b).build_vec()));
    let (va, vb, vj, vc, vx) = (a.volume(), b.volume(), vol(&j), vol(&c), vol(&x));
    let room = 1e-5 * (va + vb);
    if !x.is_empty() && (vx + vc - va).abs() > room { l.note("a-b", format!("SUM {vx:.6} + {vc:.6} is not {va:.6}")); }
    if !j.is_empty() && (vj + vc - va - vb).abs() > room { l.note("a+b", format!("SUM {vj:.6} + {vc:.6} is not {va:.6} + {vb:.6}")); }
    x
}
fn edges(d: &mut Dice, s: &Solid, n: usize) -> Vec<Edge> {
    let e: Vec<&Edge> = s.iter_edge().filter(|e| !s.iter_face().any(|f| f.is_seam(e))).collect();
    (0..n.min(e.len())).map(|_| e[d.n(e.len())].share()).collect()
}

fn case(kind: &str, seed: u64) {
    let mut d = Dice(seed * 1009 + kind.bytes().map(|b| b as u64).sum::<u64>() * 7919);
    let d = &mut d;
    let mut l = Say { head: format!("{kind}|{seed}"), step: 0, quiet: true, at: std::time::Instant::now() };
    let size = 10.0;
    match kind {
        // Turned from a section.
        "turn" => {
            let (s, v) = turned(d, size, false);
            let s = l.look("turned", s.map(|s| vec![s]));
            if let Some(s) = s.first() {
                if (s.volume() - v).abs() > 1e-5 * v { l.note("turned", format!("volume {:.6} for {v:.6}", s.volume())); }
                // The same very small, very large, and far away.
                for k in [0.01, 100.] { let t = s.share().scale(O, k); if (t.volume() / k.powi(3) - v).abs() > 1e-5 * v { l.note("scaled", format!("volume {} at {k}", t.volume())); } l.look(if k < 1. { "tiny" } else { "huge" }, Ok(vec![t])); }
                l.look("far", Ok(vec![s.share().translate(v3(3000., -2000., 500.))]));
            }
        }
        "drill" => {
            let (Ok(s), _) = turned(d, size, true) else { return };
            let t = { let r = d.r(0.8, 3.); tool(d, size, r) };
            let x = mixed(&mut l, &s, &t);
            if let Some(x) = x.iter().max_by(|a, b| a.volume().total_cmp(&b.volume())) { let t = { let r = d.r(0.8, 3.); tool(d, size, r) }; mixed(&mut l, x, &t); }
        }
        // Two turned ones through each other.
        "cross" => {
            let ((Ok(a), _), (Ok(b), _)) = (turned(d, size, true), turned(d, size * 0.7, true)) else { return };
            let (x, t) = (d.dir(), d.r(0., 6.));
            let b = match d.n(3) { 0 => b.translate(Z * 3.), 1 => b.rotate(O, DVec3::X, PI / 2.), _ => b.rotate(O, x, t).translate(v3(2., 3., 1.)) };
            mixed(&mut l, &a, &b);
        }
        // Rounds, bevels, walls on them.
        "dress" => {
            let (Ok(s), _) = turned(d, size, true) else { return };
            let s = if d.yes(0.5) { let r = d.r(0.8, 3.); match (&s - &tool(d, size, r)).build_vec() { Ok(v) => match v.into_iter().max_by(|a, b| a.volume().total_cmp(&b.volume())) { Some(s) => s, None => return }, Err(_) => return } } else { s };
            for n in [1, 2] { let e = edges(d, &s, n); let r = [0.1, 0.3, 0.8][d.n(3)]; if e.is_empty() { break; } l.look(&format!("fillet {r}"), one(s.fillet_edges(r, &e))); l.look(&format!("chamfer {r}"), one(s.chamfer_edges(r, &e))); }
            let f: Vec<&Face> = s.iter_face().collect();
            let k = d.n(f.len());
            l.look("shell", one(s.shell(-0.3, [f[k]])));
            l.look("shell closed", one(s.shell(-0.3, [] as [&Face; 0])));
            l.look("offset", one(s.offset(0.3, [] as [&Face; 0])));
        }
        "loft" => {
            let shape = |d: &mut Dice, r: f64| -> Vec<Edge> { match d.n(4) {
                0 => vec![Edge::circle(r, Z).unwrap()],
                1 => { let h = r * d.r(0.4, 1.); Edge::polygon(&[v3(-r, -h, 0.), v3(r, -h, 0.), v3(r, h, 0.), v3(-r, h, 0.)]).unwrap() }
                2 => { let n = 3 + d.n(5); Edge::polygon(&(0..n).map(|i| { let t = i as f64 * TAU / n as f64; v3(r * t.cos(), r * t.sin(), 0.) }).collect::<Vec<_>>()).unwrap() }
                _ => { let h = r * 0.5; vec![Edge::line(v3(-r, -h, 0.), v3(r, -h, 0.)).unwrap(), Edge::arc_3pts(v3(r, -h, 0.), v3(r + h, 0., 0.), v3(r, h, 0.)).unwrap(), Edge::line(v3(r, h, 0.), v3(-r, h, 0.)).unwrap(), Edge::arc_3pts(v3(-r, h, 0.), v3(-r - h, 0., 0.), v3(-r, -h, 0.)).unwrap()] }
            } };
            let n = 1 + d.n(3);
            let w: Vec<Vec<Edge>> = (0..n).map(|i| { let r = d.r(2., 5.); let (x, t) = (v3(d.r(-1., 1.), d.r(-1., 1.), 5. * i as f64), d.r(-0.2, 0.2)); shape(d, r).into_iter().map(|e| e.rotate(O, DVec3::X, t).translate(x)).collect() }).collect();
            let tip = |d: &mut Dice, z: f64| if n == 1 || d.yes(0.4) { Some(v3(d.r(-1., 1.), d.r(-1., 1.), z)) } else { None };
            let (a, b) = (if n == 1 { None } else { tip(d, -5.) }, tip(d, 5. * n as f64));
            let ruled = d.yes(0.4);
            let s = l.look("loft", one(Solid::loft_tips(&w, ruled, a, b)));
            if let Some(s) = s.first() { let r = d.r(0.5, 1.5); let t = tool(d, 5., r); mixed(&mut l, s, &t); }
        }
        "sweep" => {
            let r = d.r(0.3, 1.);
            let p = match d.n(3) { 0 => vec![Edge::circle(r, Z).unwrap()], 1 => Edge::polygon(&[v3(-r, -r, 0.), v3(r, -r, 0.), v3(r, r, 0.), v3(-r, r, 0.)]).unwrap(), _ => Edge::polygon(&[v3(-r, -r, 0.), v3(r, 0., 0.), v3(-r, r, 0.)]).unwrap() };
            let s = if d.yes(0.5) {
                // A coil.
                let (rr, pitch) = (d.r(3., 8.), d.r(2.4, 5.));
                let h = pitch * d.r(0.6, 4.);
                let c = Edge::helix(rr, pitch, h, Z, DVec3::X).unwrap();
                let (o, t) = (c.start_point(), c.start_tangent());
                let q = DVec3::X; let a = Z.cross(t).normalize(); let g = Z.dot(t).clamp(-1., 1.).acos(); let _ = q;
                let p: Vec<Edge> = p.into_iter().map(|e| e.rotate(O, a, g).translate(o)).collect();
                Solid::sweep(&p, &[c], ProfileOrient::Up(Z))
            } else {
                let q: Vec<DVec3> = (0..5).map(|i| v3(if i == 0 { 0. } else { d.r(-4., 4.) }, if i == 0 { 0. } else { d.r(-4., 4.) }, 5. * i as f64)).collect();
                let c = Edge::bspline(&q, BSplineEnd::Clamped { start: Z, end: Z }).unwrap();
                Solid::sweep(&p, &[c], ProfileOrient::Torsion)
            };
            let s = l.look("sweep", one(s));
            if let Some(s) = s.first() { let t = tool(d, 5., r); mixed(&mut l, s, &t); }
        }
        // Plain ones that just touch, or are just as large.
        "touch" => {
            let r = [2., 3., 5.][d.n(3)];
            let h = 8.;
            let make = |d: &mut Dice| match d.n(8) {
                0 => Solid::sphere(r),
                1 => Solid::cylinder(r, Z * h).translate(Z * -h / 2.),
                2 => Solid::cone(r, 0., Z * h),
                3 => Solid::cone(r, r / 2., Z * h),
                4 => Solid::torus(r, r * [0.3, 0.5, 0.98][d.n(3)], Z),
                5 => Solid::cube(v3(-r, -r, -r), v3(r, r, r)),
                // A ring that meets itself in the middle, and one that goes past.
                6 => { let e = [Edge::arc_3pts(v3(0., 0., -r), v3(r, 0., 0.), v3(0., 0., r)).unwrap(), Edge::line(v3(0., 0., r), v3(0., 0., -r)).unwrap()]; Solid::revolve(&e, O, Z, TAU).unwrap() }
                _ => { let k = r * 1.4; let e = [Edge::arc_3pts(v3(0., 0., -k), v3(k * [0.3, 1.5][d.n(2)], 0., 0.), v3(0., 0., k)).unwrap(), Edge::line(v3(0., 0., k), v3(0., 0., -k)).unwrap()]; Solid::revolve(&e, O, Z, TAU).unwrap() }
            };
            let (a, b) = (make(d), make(d));
            let q = [0., PI / 2., PI / 4.][d.n(3)];
            let ax = [DVec3::X, DVec3::Y][d.n(2)];
            let by = [O, v3(r, 0., 0.), v3(0., 0., r), v3(2. * r, 0., 0.), v3(r / 2., 0., 0.), v3(0., r / 2., r / 2.)][d.n(6)];
            let b = b.rotate(O, ax, q).translate(by);
            l.look("a", Ok(vec![a.share()])); l.look("b", Ok(vec![b.share()]));
            mixed(&mut l, &a, &b);
        }
        _ => panic!("no such kind"),
    }
}

#[allow(dead_code)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "look" {
        // `look <file> <shown: 0, 1 or 2>`: face by face.
        let b = std::fs::read(&a[2]).unwrap();
        let t = SHOWN[a[3].parse::<usize>().unwrap()];
        for s in Solid::read_brep(&mut &b[..]).unwrap() {
            println!("solid {:.6} valid {} closed {}", s.volume(), s.is_valid(), s.is_closed());
            for (i, (f, g)) in s.iter_face().zip(&s.body().faces).enumerate() {
                let m = Solid::mesh_faces([f], t).unwrap();
                let x: f64 = m.indices.chunks_exact(3).map(|t| { let p = [0, 1, 2].map(|j| m.vertices[t[j]]); (p[1] - p[0]).cross(p[2] - p[0]).length() / 2. }).sum();
                let w: f64 = m.indices.chunks_exact(3).map(|t| { let p = [0, 1, 2].map(|j| m.vertices[t[j]]); p[0].dot(p[1].cross(p[2])) / 6. }).sum();
                println!("{i}: {} area {:.6} triangles {} {x:.6} flip {} holds {:.5} {w:.5}", name(f), f.area(), m.indices.len() / 3, g.flip, g.props().0[4]);
                for (k, l) in g.loops.iter().enumerate() { for c in l { println!("    loop {k} {} {:.4} - {:.4} - {:.4} long {:.4} points {} t {:.4} {:.4}", format!("{:?}", c.e.c).split([' ', '(']).next().unwrap(), c.from().p, c.e.mid(), c.to().p, c.e.length(), c.e.sample(mendy_brep::curve::Fine { chord: t.deflection_linear, angle: t.deflection_angular, relative: true }).len(), c.e.a, c.e.b); } }
            }
        }
        return;
    }
    if a[1] == "files" {
        for p in &a[2..] {
            let b = std::fs::read(p).unwrap();
            let r = if p.ends_with(".brep") { Solid::read_brep(&mut &b[..]) } else { Solid::read_step(&mut &b[..]) };
            let mut l = Say { head: p.rsplit('/').next().unwrap().into(), step: 0, quiet: true, at: std::time::Instant::now() };
            l.look("file", some(r));
        }
        return;
    }
    let (first, count): (u64, u64) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    for kind in ["turn", "drill", "cross", "dress", "loft", "sweep", "touch"] {
        if a[1] != "*" && !a[1].split(',').any(|k| k == kind) { continue; }
        for seed in first..first + count {
            let t = std::time::Instant::now();
            if let Err(e) = std::panic::catch_unwind(|| case(kind, seed)) { println!("{kind}|{seed}.9|-|PANIC|{}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().replace('\n', " ")); }
            let t = t.elapsed().as_secs_f64();
            let _ = t;
        }
    }
}
