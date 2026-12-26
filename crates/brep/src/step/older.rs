//! Bodies in the binary form that OpenCASCADE gives them (`BinTools`), which is
//! how files made with it keep imported bodies. Read only: what they consist
//! of is handed to the reader of STEP files, which holds the same things.

use super::*;
use std::collections::hash_map::Entry;

const BEGIN: &[u8] = b"Open CASCADE Topology V";

/// Is it one of those?
pub(crate) fn is(b: &[u8]) -> bool {
    b.strip_prefix(b"\n").unwrap_or(b).starts_with(BEGIN)
}

struct Bytes<'a>(&'a [u8]);

/// Curves and surfaces, those that are ours as well as they are.
#[derive(Clone)]
enum Cv {
    Own(Curve),
    Parabola(Frame, f64),
    Hyperbola(Frame, f64, f64),
    Other,
}
#[derive(Clone)]
enum Sf {
    /// With whether it faces the other way than the file's.
    Own(Surf, bool),
    Along(DVec3, Cv),
    Round(DVec3, DVec3, Cv),
    Off(f64, Box<Sf>),
}

struct EdgeAt {
    v: [Option<usize>; 2],
    curve: Option<(usize, usize)>,
    none: bool,
}
struct FaceAt {
    surf: usize,
    loc: usize,
}
enum Own {
    Point(DVec3),
    Edge(EdgeAt),
    Face(FaceAt),
    Other,
}
/// Turned, which one, where to.
type Sub = (u8, usize, usize);
struct Shape {
    kind: u8,
    own: Own,
    of: Vec<Sub>,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn b(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i(&mut self) -> Option<usize> {
        let n = i32::from_le_bytes(self.take(4)?.try_into().ok()?);
        usize::try_from(n).ok()
    }
    fn short(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize)
    }
    fn f(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?)).filter(|x| !x.is_nan())
    }
    fn fs(&mut self, n: usize) -> Option<Vec<f64>> {
        (0..n).map(|_| self.f()).collect()
    }
    fn p(&mut self) -> Option<DVec3> {
        Some(DVec3::new(self.f()?, self.f()?, self.f()?))
    }
    /// A count of things of at least so many bytes each.
    fn count(&mut self, size: usize) -> Option<usize> {
        self.i().filter(|n| n.checked_mul(size).is_some_and(|x| x <= self.0.len()))
    }
    fn skip(&mut self, n: usize, size: usize) -> Option<()> {
        self.take(n.checked_mul(size)?).map(|_| ())
    }
    /// `name 12`, and the number.
    fn head(&mut self, name: &str) -> Option<usize> {
        while self.0.first() == Some(&b'\n') {
            self.0 = &self.0[1..];
        }
        self.0 = self.0.strip_prefix(name.as_bytes())?.strip_prefix(b" ")?;
        let n = self.0.iter().position(|c| *c == b'\n')?;
        let t = std::str::from_utf8(&self.0[..n]).ok()?.trim().parse::<usize>().ok()?;
        self.0 = &self.0[n + 1..];
        (t <= self.0.len()).then_some(t)
    }
    /// The points of a spline, and their weights.
    fn poles(&mut self, n: usize, rational: bool, flat: bool) -> Option<(Vec<DVec3>, Vec<f64>)> {
        let (mut p, mut w) = (vec![], vec![]);
        for _ in 0..n {
            p.push(if flat { DVec3::new(self.f()?, self.f()?, 0.0) } else { self.p()? });
            if rational {
                w.push(self.f()?);
            }
        }
        Some((p, w))
    }
    fn knots(&mut self, n: usize) -> Option<Vec<(f64, usize)>> {
        (0..n).map(|_| Some((self.f()?, self.i().filter(|m| *m < 40)?))).collect()
    }
    /// A curve, in space or in the plane of a surface's parameters.
    fn curve(&mut self, flat: bool, deep: usize) -> Option<Cv> {
        let kind = self.b()?;
        let dim = if flat { 2 } else { 3 };
        if flat && kind <= 5 {
            self.fs([0, 4, 7, 8, 7, 8][kind as usize])?;
            return (kind > 0).then_some(Cv::Other);
        }
        // (The conics: centre, axis, x, y.)
        let mut frame = || Some((self.p()?, self.p()?, self.p()?, self.p()?)).map(|(o, _, x, y)| Frame { o, x, y, z: x.cross(y) });
        Some(match kind {
            1 => {
                let (o, d) = (self.p()?, self.p()?);
                Cv::Own(Curve::Line { o, d: d.try_normalize()? })
            }
            2 => {
                let f = frame()?;
                Cv::Own(Curve::Circle { f, r: self.f()? })
            }
            3 => {
                let f = frame()?;
                Cv::Own(Curve::Ellipse { f, a: self.f()?, b: self.f()? })
            }
            4 => {
                let f = frame()?;
                Cv::Parabola(f, self.f()?)
            }
            5 => {
                let f = frame()?;
                Cv::Hyperbola(f, self.f()?, self.f()?)
            }
            6 => {
                let (rational, deg) = (self.b()? != 0, self.short()?);
                let (cps, w) = self.poles(deg + 1, rational, flat)?;
                if flat {
                    return Some(Cv::Other);
                }
                Cv::Own(Curve::Spline(In::tidy(Spline { deg, knots: [vec![0.0; deg + 1], vec![1.0; deg + 1]].concat(), cps, w }).ok()?))
            }
            7 => {
                let (rational, periodic, deg) = (self.b()? != 0, self.b()? != 0, self.short()?);
                let (n, k) = (self.count(8 * dim)?, self.count(12)?);
                let (cps, w) = self.poles(n, rational, flat)?;
                let k = self.knots(k)?;
                if flat {
                    return Some(Cv::Other);
                }
                let (knots, at) = unrolled(&k, deg, n, periodic)?;
                let w = at.iter().filter_map(|i| w.get(*i).copied()).collect();
                Cv::Own(Curve::Spline(In::tidy(Spline { deg, knots, cps: at.iter().map(|i| cps[*i]).collect(), w: even(w) }).ok()?))
            }
            8 if deep < 8 => {
                self.fs(2)?;
                self.curve(flat, deep + 1)?
            }
            9 if deep < 8 => {
                self.fs(if flat { 1 } else { 4 })?;
                self.curve(flat, deep + 1)?;
                Cv::Other
            }
            _ => return None,
        })
    }
    fn surface(&mut self, deep: usize) -> Option<Sf> {
        let kind = self.b()?;
        // The place of an elementary one; whether it is left-handed.
        let mut place = || {
            let (o, z, x, y) = (self.p()?, self.p()?, self.p()?, self.p()?);
            Some((Frame::with_x(o, z, x), z.cross(x).dot(y) < 0.0))
        };
        Some(match kind {
            1 => {
                let (f, left) = place()?;
                Sf::Own(Surf::Plane { f }, left)
            }
            2 => {
                let (f, left) = place()?;
                Sf::Own(Surf::Cylinder { f, r: self.f()? }, left)
            }
            3 => {
                let (f, left) = place()?;
                let (r, k) = (self.f()?, self.f()?.tan());
                Sf::Own(if k.abs() < 1e-12 { Surf::Cylinder { f, r } } else { Surf::Cone { f, r, k } }, left)
            }
            4 => {
                let (f, left) = place()?;
                Sf::Own(Surf::Sphere { f, r: self.f()? }, left)
            }
            5 => {
                let (f, left) = place()?;
                Sf::Own(Surf::Torus { f, r: self.f()?, t: self.f()? }, left)
            }
            6 => Sf::Along(self.p()?, self.curve(false, deep + 1)?),
            7 => Sf::Round(self.p()?, self.p()?, self.curve(false, deep + 1)?),
            8 | 9 => {
                let rational = self.b()? != 0 || { self.0.first()? != &0 };
                self.b()?;
                let periodic = if kind == 9 { [self.b()? != 0, self.b()? != 0] } else { [false; 2] };
                let (du, dv) = (self.short()?, self.short()?);
                let (nu, nv, k) = if kind == 9 { (self.i()?, self.i()?, [self.count(12)?, self.count(12)?]) } else { (du + 1, dv + 1, [0; 2]) };
                let n = nu.checked_mul(nv).filter(|n| *n * 24 <= self.0.len())?;
                let (cps, w) = self.poles(n, rational, false)?;
                let full = |d: usize| (0..=d).map(|_| 0.0).chain((0..=d).map(|_| 1.0)).collect::<Vec<f64>>();
                let ((ku, iu), (kv, iv)) = if kind == 9 {
                    let (ku, kv) = (self.knots(k[0])?, self.knots(k[1])?);
                    (unrolled(&ku, du, nu, periodic[0])?, unrolled(&kv, dv, nv, periodic[1])?)
                } else {
                    ((full(du), (0..nu).collect()), (full(dv), (0..nv).collect()))
                };
                let up = |k: &[f64], n: usize, d: usize| d >= 1 && d < crate::nurbs::MAX && n > d && k.windows(2).all(|w| w[1] >= w[0]) && k[n] > k[d];
                if !up(&ku, iu.len(), du) || !up(&kv, iv.len(), dv) {
                    return None;
                }
                let at: Vec<usize> = iu.iter().flat_map(|i| iv.iter().map(move |j| i * nv + j)).collect();
                let w = even(at.iter().filter_map(|i| w.get(*i).copied()).collect());
                let (s, turned) = super::laid(held(du, dv, ku, kv, at.iter().map(|i| cps[*i]).collect(), w));
                Sf::Own(s, turned)
            }
            10 if deep < 8 => {
                self.fs(4)?;
                self.surface(deep + 1)?
            }
            11 if deep < 8 => Sf::Off(self.f()?, Box::new(self.surface(deep + 1)?)),
            _ => return None,
        })
    }
    /// What an edge is: its curve in space is what counts.
    fn edge(&mut self) -> Option<Own> {
        self.f()?;
        self.take(2)?;
        let none = self.b()? != 0;
        let mut curve = None;
        loop {
            match self.b()? {
                0 => break,
                1 => {
                    let c = (self.i()?, self.i()?);
                    self.fs(2)?;
                    if c.0 > 0 {
                        curve = Some(c);
                    }
                }
                2 => {
                    self.take(12)?;
                    self.fs(2)?;
                }
                3 => {
                    self.take(17)?;
                    self.fs(2)?;
                }
                4 => {
                    self.take(17)?;
                }
                5 => {
                    self.take(8)?;
                }
                6 => {
                    self.take(12)?;
                }
                7 => {
                    self.take(16)?;
                }
                _ => return None,
            }
        }
        Some(Own::Edge(EdgeAt { v: [None; 2], curve, none }))
    }
    fn shape(&mut self) -> Option<Shape> {
        let kind = self.b()?;
        let own = match kind {
            7 => {
                self.f()?;
                let p = self.p()?;
                loop {
                    match self.b()? {
                        0 => break,
                        1 => self.take(16)?,
                        2 => self.take(20)?,
                        3 => self.take(24)?,
                        _ => return None,
                    };
                }
                Own::Point(p)
            }
            6 => self.edge()?,
            4 => {
                self.take(9)?;
                let f = FaceAt { surf: self.i()?, loc: self.i()? };
                if self.b()? == 2 {
                    self.i()?;
                }
                Own::Face(f)
            }
            0..=5 => Own::Other,
            _ => return None,
        };
        self.take(7)?;
        let mut of = vec![];
        loop {
            match self.b()? {
                b'*' => break,
                o if o < 4 => of.push((o, self.i()?, self.i()?)),
                _ => return None,
            }
        }
        Some(Shape { kind, own, of })
    }
    fn places(&mut self) -> Option<Vec<Tr>> {
        let n = self.head("Locations")?;
        let mut all = vec![Tr::translation(DVec3::ZERO)];
        for _ in 0..n {
            all.push(match self.b()? {
                1 => {
                    let v = self.fs(12)?;
                    let m = DMat3::from_cols(DVec3::new(v[0], v[4], v[8]), DVec3::new(v[1], v[5], v[9]), DVec3::new(v[2], v[6], v[10]));
                    let s = m.determinant().abs().cbrt();
                    if !(s > 1e-12) {
                        return None;
                    }
                    Tr { m: m * (1.0 / s), s, t: DVec3::new(v[3], v[7], v[11]) }
                }
                2 => {
                    let mut t = all[0];
                    loop {
                        let i = self.i()?;
                        if i == 0 {
                            break;
                        }
                        let k = i32::from_le_bytes(self.take(4)?.try_into().ok()?);
                        let one = *all.get(i)?;
                        let one = if k < 0 { back(&one) } else { one };
                        for _ in 0..k.unsigned_abs().min(1000) {
                            t = after(&t, &one);
                        }
                    }
                    t
                }
                _ => return None,
            });
        }
        Some(all)
    }
}

fn back(t: &Tr) -> Tr {
    let m = t.m.transpose();
    Tr { m, s: 1.0 / t.s, t: -(m * t.t) / t.s }
}

/// Weights that are all the same are none.
fn even(w: Vec<f64>) -> Vec<f64> {
    if w.iter().all(|x| (x - w[0]).abs() < 1e-12 * w[0].abs()) { vec![] } else { w }
}

/// All the knots one by one, and the point that goes with each piece of the
/// base. A periodic spline goes on round its beginning and its end.
fn unrolled(k: &[(f64, usize)], deg: usize, n: usize, periodic: bool) -> Option<(Vec<f64>, Vec<usize>)> {
    let flat = |k: &[(f64, usize)]| k.iter().flat_map(|(k, m)| std::iter::repeat_n(*k, *m)).collect::<Vec<f64>>();
    if !periodic {
        let k = flat(k);
        return (deg < 40 && k.len() == n + deg + 1).then(|| (k, (0..n).collect()));
    }
    let ((a, m), (b, _)) = (*k.first()?, *k.last()?);
    let round = flat(&k[..k.len() - 1]);
    if round.len() != n || n == 0 || m > deg + 1 || deg >= 40 || !(b > a) {
        return None;
    }
    // Knot number i, counted from the first that is at the beginning.
    let at = |i: isize| round[i.rem_euclid(n as isize) as usize] + (b - a) * i.div_euclid(n as isize) as f64;
    let more = (deg + 1 - m) as isize;
    let all: Vec<f64> = (-more..(n + m) as isize + more).map(at).collect();
    let many = all.len() - deg - 1;
    Some((all, (0..many).map(|i| i % n).collect()))
}

/// The entities of a STEP file it would be.
struct Put {
    x: In,
    n: u64,
    known: HashMap<(usize, usize), u64>,
    /// Where things were put so far.
    places: Vec<Tr>,
}

impl Put {
    /// A thing in a place: the same place come to over different ways is one,
    /// though the numbers differ a hair.
    fn key(&mut self, i: usize, t: &Tr) -> (usize, usize) {
        let same = |o: &Tr| o.t.distance(t.t) < 1e-9 && (o.s - t.s).abs() < 1e-12 && (0..3).all(|c| o.m.col(c).distance(t.m.col(c)) < 1e-11);
        let k = self.places.iter().position(same).unwrap_or_else(|| {
            self.places.push(*t);
            self.places.len() - 1
        });
        (i, k)
    }
    fn next(&mut self) -> u64 {
        self.n += 1;
        self.n
    }
    fn put(&mut self, kind: &str, v: Vec<Val>) -> u64 {
        let i = self.next();
        self.x.all.insert(i, vec![(kind.into(), v)]);
        i
    }
    fn at(&mut self, p: DVec3) -> Val {
        let l = Val::List(p.to_array().map(Val::Num).to_vec());
        Val::Ref(self.put("CARTESIAN_POINT", vec![Val::None, l]))
    }
    fn frame(&mut self, f: &Frame) -> Val {
        let v = vec![Val::None, self.at(f.o), self.at(f.z), self.at(f.x)];
        Val::Ref(self.put("AXIS2_PLACEMENT_3D", v))
    }
    fn curve(&mut self, c: &Cv, t: &Tr) -> Res<u64> {
        Ok(match c {
            Cv::Own(c) => {
                let i = self.next();
                self.x.curves.insert(i, c.map(t));
                i
            }
            Cv::Parabola(f, p) => {
                let f = self.frame(&t.curve_frame(f));
                self.put("PARABOLA", vec![Val::None, f, Val::Num(p * t.s)])
            }
            Cv::Hyperbola(f, a, b) => {
                let f = self.frame(&t.curve_frame(f));
                self.put("HYPERBOLA", vec![Val::None, f, Val::Num(a * t.s), Val::Num(b * t.s)])
            }
            Cv::Other => return Err("a curve beside another is not read".into()),
        })
    }
    /// A surface, and whether it faces the other way than the file's.
    fn surface(&mut self, s: &Sf, t: &Tr) -> Res<(u64, bool)> {
        Ok(match s {
            Sf::Own(s, left) => {
                let (s, turned) = s.map(t);
                let i = self.next();
                self.x.known.insert(i, (s, false));
                (i, *left != turned)
            }
            Sf::Along(d, c) => {
                let (c, d) = (self.curve(c, t)?, self.at(t.d(*d)));
                let v = self.put("VECTOR", vec![Val::None, d]);
                (self.put("SURFACE_OF_LINEAR_EXTRUSION", vec![Val::None, Val::Ref(c), Val::Ref(v)]), false)
            }
            Sf::Round(o, d, c) => {
                // (Mirrored, it turns the other way.)
                let d = t.d(*d) * if t.mirrors() { -1.0 } else { 1.0 };
                let (c, o, d) = (self.curve(c, t)?, self.at(t.p(*o)), self.at(d));
                let a = self.put("AXIS1_PLACEMENT", vec![Val::None, o, d]);
                (self.put("SURFACE_OF_REVOLUTION", vec![Val::None, Val::Ref(c), Val::Ref(a)]), false)
            }
            Sf::Off(d, s) => {
                let (s, left) = self.surface(s, t)?;
                (self.put("OFFSET_SURFACE", vec![Val::None, Val::Ref(s), Val::Num(d * t.s * if left { -1.0 } else { 1.0 })]), left)
            }
        })
    }
}

struct All {
    places: Vec<Tr>,
    curves: Vec<Cv>,
    surfs: Vec<Sf>,
    shapes: Vec<Shape>,
    root: Sub,
}

fn parse(b: &mut Bytes) -> Option<All> {
    b.0 = b.0.strip_prefix(b"\n").unwrap_or(b.0).strip_prefix(BEGIN)?;
    let version = b.0.first()?.saturating_sub(b'0');
    let n = b.0.iter().position(|c| *c == b'\n')?;
    b.0 = &b.0[n + 1..];
    let places = b.places()?;
    for _ in 0..b.head("Curve2ds")? {
        b.curve(true, 0)?;
    }
    let curves = (0..b.head("Curves")?).map(|_| b.curve(false, 0)).collect::<Option<_>>()?;
    // Triangles and lines along them may have been kept with it. They are
    // passed over: ours are made anew.
    for _ in 0..b.head("Polygon3D")? {
        let (n, more) = (b.i()?, b.b()? == 1);
        b.skip(1, 8)?;
        b.skip(n, if more { 32 } else { 24 })?;
    }
    for _ in 0..b.head("PolygonOnTriangulations")? {
        let n = b.i()?;
        b.skip(n, 4)?;
        b.skip(1, 8)?;
        if b.b()? == 1 {
            b.skip(n, 8)?;
        }
    }
    let surfs = (0..b.head("Surfaces")?).map(|_| b.surface(0)).collect::<Option<_>>()?;
    for _ in 0..b.head("Triangulations")? {
        let (n, tris, flat, normals) = (b.i()?, b.i()?, b.b()? == 1, version >= 4 && b.b()? == 1);
        b.skip(1, 8)?;
        b.skip(n, if flat { 40 } else { 24 })?;
        b.skip(tris, 12)?;
        b.skip(if normals { n } else { 0 }, 12)?;
    }
    let n = b.head("TShapes")?;
    let mut shapes: Vec<Shape> = (0..n).map(|_| b.shape()).collect::<Option<_>>()?;
    let root = (b.b()?, b.i()?, b.i()?);
    // They are numbered from the last.
    let right = |s: &Sub, before: usize| s.1 >= 1 && s.1 <= n && n - s.1 < before && s.2 < places.len();
    for i in 0..n {
        if !shapes[i].of.iter().all(|s| right(s, i)) {
            return None;
        }
        shapes[i].of.iter_mut().for_each(|s| s.1 = n - s.1);
        let s = &mut shapes[i];
        let ends = [0, 1].map(|o| s.of.iter().position(|s| s.0 == o));
        if let Own::Edge(e) = &mut s.own {
            e.v = ends;
        }
    }
    right(&root, n).then_some(All { places, curves, surfs, shapes, root: (root.0, n - root.1, root.2) })
}

impl All {
    fn vertex(&self, p: &mut Put, s: &Sub, at: &Tr) -> Res<u64> {
        let t = after(&self.places[s.2], at);
        let k = p.key(s.1, &t);
        if let Some(i) = p.known.get(&k) {
            return Ok(*i);
        }
        let Own::Point(q) = self.shapes[s.1].own else { return Err("an edge ends in no point".into()) };
        let i = p.next();
        p.x.vs.insert(i, vert(t.p(q)));
        p.known.insert(k, i);
        Ok(i)
    }
    /// An edge and its ends, if it has any length.
    fn edge(&self, p: &mut Put, s: &Sub, at: &Tr) -> Res<Option<(u64, [u64; 2])>> {
        let t = after(&self.places[s.2], at);
        let shape = &self.shapes[s.1];
        let Own::Edge(e) = &shape.own else { return Err("a ring holds something other than edges".into()) };
        if e.none {
            return Ok(None);
        }
        let [Some(v), Some(w)] = e.v else { return Err("an edge has no end".into()) };
        let ends = [self.vertex(p, &shape.of[v], &t)?, self.vertex(p, &shape.of[w], &t)?];
        let k = p.key(s.1, &t);
        if let Entry::Occupied(i) = p.known.entry(k) {
            return Ok(Some((*i.get(), ends)));
        }
        let (c, l) = e.curve.ok_or("an edge has no curve")?;
        let c = self.curves.get(c - 1).ok_or("a curve is missing")?;
        let c = p.curve(c, &after(self.places.get(l).ok_or("a place is missing")?, &t))?;
        let i = p.put("EDGE_CURVE", vec![Val::None, Val::Ref(ends[0]), Val::Ref(ends[1]), Val::Ref(c), word(true)]);
        p.known.insert(k, i);
        Ok(Some((i, ends)))
    }
    fn face(&self, p: &mut Put, s: &Sub, at: &Tr, turned: bool) -> Res<u64> {
        let t = after(&self.places[s.2], at);
        let shape = &self.shapes[s.1];
        let Own::Face(f) = &shape.own else { return Err("a shell holds something other than faces".into()) };
        let surf = f.surf.checked_sub(1).and_then(|i| self.surfs.get(i)).ok_or("a surface is missing")?;
        let (surf, left) = p.surface(surf, &after(self.places.get(f.loc).ok_or("a place is missing")?, &t))?;
        let mut bounds = vec![];
        for w in &shape.of {
            if self.shapes[w.1].kind != 5 {
                continue;
            }
            let u = after(&self.places[w.2], &t);
            let mut ring = vec![];
            for e in self.shapes[w.1].of.iter().filter(|e| e.0 < 2) {
                if let Some((i, [a, b])) = self.edge(p, e, &u)? {
                    ring.push(if e.0 == 0 { (i, true, a, b) } else { (i, false, b, a) });
                }
            }
            let v: Vec<Val> = in_turn(ring).into_iter().map(|(i, fwd, ..)| Val::Ref(p.put("ORIENTED_EDGE", vec![Val::None, Val::None, Val::None, Val::Ref(i), word(fwd)]))).collect();
            if v.is_empty() {
                continue;
            }
            let l = p.put("EDGE_LOOP", vec![Val::None, Val::List(v)]);
            bounds.push(Val::Ref(p.put("FACE_BOUND", vec![Val::None, Val::Ref(l), word((w.0 == 1) == turned)])));
        }
        Ok(p.put("ADVANCED_FACE", vec![Val::None, Val::List(bounds), Val::Ref(surf), word(turned == left)]))
    }
}

fn word(yes: bool) -> Val {
    Val::Word(if yes { "T" } else { "F" }.into())
}

/// The edges of a ring in the order they are gone along: files have them in
/// any.
fn in_turn(v: Vec<(u64, bool, u64, u64)>) -> Vec<(u64, bool, u64, u64)> {
    let n = v.len();
    if (0..n).all(|i| v[i].3 == v[(i + 1) % n].2) {
        return v;
    }
    let mut left = v;
    let mut out: Vec<(u64, bool, u64, u64)> = vec![];
    while !left.is_empty() {
        // On from a point where something sets out that was not gone along
        // yet, and round until back there.
        let at = (0..out.len()).rev().find(|i| left.iter().any(|e| e.2 == out[*i].3));
        let first = at.map_or(left[0].2, |i| out[i].3);
        let mut now = first;
        let mut go = vec![];
        while let Some(k) = {
            let last: Option<u64> = go.last().map(|e: &(u64, bool, u64, u64)| e.0);
            left.iter().position(|e| e.2 == now && Some(e.0) != last).or_else(|| left.iter().position(|e| e.2 == now))
        } {
            let e = left.remove(k);
            now = e.3;
            go.push(e);
        }
        match at {
            Some(i) => drop(out.splice(i + 1..i + 1, go)),
            None if go.is_empty() => out.push(left.remove(0)),
            None => out.extend(go),
        }
    }
    out
}

pub(crate) fn read(bytes: &[u8]) -> Res<Vec<Solid>> {
    let mut b = Bytes(bytes);
    let all = parse(&mut b).ok_or("these bodies are not complete, or have triangles with them")?;
    // The solids, wherever they are, in the order they are found.
    let mut solids = vec![];
    let mut todo = vec![(all.root, Tr::translation(DVec3::ZERO), false)];
    while let Some((s, at, turned)) = todo.pop() {
        let turned = turned != (s.0 == 1);
        match all.shapes[s.1].kind {
            0 | 1 => {
                let t = after(&all.places[s.2], &at);
                todo.extend(all.shapes[s.1].of.iter().rev().map(|x| (*x, t, turned)));
            }
            2 => solids.push((s, at, turned)),
            _ => {}
        }
    }
    let none = In { all: HashMap::default(), len: 1.0, ang: 1.0, vs: HashMap::default(), es: HashMap::default(), curves: HashMap::default(), plain: HashMap::default(), rounds: vec![], known: HashMap::default() };
    let mut p = Put { x: none, n: 0, known: HashMap::default(), places: vec![] };
    let mut made: Vec<(Body, HashMap<u64, u64>, Vec<u64>)> = vec![];
    for (s, at, turned) in solids {
        let t = after(&all.places[s.2], &at);
        let (mut faces, mut from, mut ids) = (vec![], HashMap::default(), vec![]);
        let mut big = 0.0f64;
        for h in all.shapes[s.1].of.iter().filter(|h| all.shapes[h.1].kind == 3) {
            let u = after(&all.places[h.2], &t);
            let turned = turned != (h.0 == 1);
            let own: Vec<u64> = all.shapes[h.1].of.iter().filter(|f| all.shapes[f.1].kind == 4).map(|f| all.face(&mut p, f, &u, turned != (f.0 == 1))).collect::<Res<_>>()?;
            let b = Body::new(p.x.faces(&own, false, &mut from)?);
            let b = agreed(b, &mut from);
            let b = if b.closed() { b } else { mended(b, &mut from) };
            if b.closed() {
                let v = b.volume();
                if v.abs() > big.abs() {
                    big = v;
                }
            }
            ids.extend(own);
            faces.extend(b.faces);
        }
        let b = Body::new(faces);
        // What lies in it is inside it.
        let b = if big < 0.0 { renamed(b.turned(), &b, &mut from) } else { b };
        made.push((b, from, ids));
    }
    // After them, which colors: first of the solids, then of their faces.
    let mut color: HashMap<usize, Color> = HashMap::default();
    if let Some(n) = b.take(4).filter(|m| *m == b"CDCL").and_then(|_| b.count(16)) {
        for _ in 0..n {
            let (Some(i), Some(c)) = (b.i(), b.take(12)) else { break };
            let c: Vec<f32> = c.chunks(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect();
            color.insert(i, Color { r: c[0], g: c[1], b: c[2] });
        }
    }
    let mut k = made.len();
    let whole: Vec<Option<Color>> = (0..k).map(|i| color.get(&i).copied()).collect();
    let mut out = vec![];
    for ((b, from, ids), whole) in made.into_iter().zip(whole) {
        let of: HashMap<u64, Color> = ids.iter().enumerate().filter_map(|(i, id)| color.get(&(k + i)).map(|c| (*id, *c))).collect();
        k += ids.len();
        let mut s: Solid = b.into();
        s.paint(whole, |f| from.get(&f).and_then(|f| of.get(f)).copied());
        out.push(s);
    }
    Ok(out)
}
